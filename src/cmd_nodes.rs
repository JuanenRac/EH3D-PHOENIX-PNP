// =============================================================================
// EH3D-PHOENIX-PNP - src/cmd_nodes.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// EH3D-PHOENIX-PNP - the commands of the banks of feeders, of the composition of a panel and of the link to the nodes: slot-bank, panel-compose, node-sim, node-order and node-job.
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D). GPL-3.0-or-later.
//
// Each one reads its files, calls the library and prints; a file named by --out that exists is never written over. They end with the exit code 1 when a check of theirs is not passed (a bank
// that is not ready, a panel that does not fit, a link that was held), and with 1 when the arguments or the files are wrong. Only node-order and node-job talk to nodes that are not made up, and
// they send nothing that moves unless node_orders is on (off by default) and the command says --confirm. No axis of a machine is moved by any of them.

use crate::cli_args::{finish, flag, num, switch};
use crate::cmd_drive::{job_catalog, job_lots, job_of, job_options, load_profile};
use crate::cmd_tools::language_and_config;
use crate::commands::read_text;
use eh3d_phoenix_pnp::config::MachineConfig;
use eh3d_phoenix_pnp::error::Lang;
use eh3d_phoenix_pnp::msg8::{pick, say};
use eh3d_phoenix_pnp::nodelink::{
    beat_period_ms, one_lost_question_is_enough, Feeders, Head, Hold, LinkError, NodeLink,
    NodeTimes, ScNodeLink, StopHandle,
};
use eh3d_phoenix_pnp::nodesim::{Injection, SimFeeders, SimHead};
use eh3d_phoenix_pnp::panelcomp::Composition;
use eh3d_phoenix_pnp::report;
use eh3d_phoenix_pnp::revision;
use eh3d_phoenix_pnp::slotbank::{self, Bank, Geometry, Layout, State};
use eh3d_phoenix_pnp::toolpath;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

static CHECK_FAILED: AtomicBool = AtomicBool::new(false);

/// The error of a check that was not passed: the message, and the exit code of the program is 1 (the code of a check that is not passed, whatever the check).
pub fn not_passed(message: impl Into<String>) -> String {
    CHECK_FAILED.store(true, Ordering::SeqCst);
    message.into()
}

/// The result of a command whose check was not passed: an error with the message, and the exit code of the program is 1.
pub fn fail<T>(message: String) -> Result<T, String> {
    Err(not_passed(message))
}

/// The exit code of the convention of the suite for a run that ended badly: 1 when a check was not passed or the work itself failed (a file that is not there or cannot be read),
/// and 2 when the command line was used wrongly (an unknown command or option, an option without its value, an argument too many or one that is missing). Which check failed is
/// said in the message, not in the code.
pub fn exit_code(message: &str) -> u8 {
    const USAGE: [&str; 5] = [
        "unknown command",
        "unknown option",
        " needs ",
        "(usage:",
        "(see help)",
    ];
    // an error that carries a code of the program is about the data, whatever words it uses
    if !CHECK_FAILED.load(Ordering::SeqCst)
        && !message.contains("PHOENIX-PNP-")
        && USAGE.iter().any(|m| message.contains(m))
    {
        2
    } else {
        1
    }
}

fn bounded(text: &str, what: &str, lo: f64, hi: f64) -> Result<f64, String> {
    let v = num(text, what)?;
    if !(lo..=hi).contains(&v) {
        return Err(format!("{what} {text} is not from {lo} to {hi}"));
    }
    Ok(v)
}

fn refuse_existing(out: Option<&str>) -> Result<(), String> {
    match out {
        Some(o) if std::path::Path::new(o).exists() => {
            Err(format!("{o}: exists and is never written over"))
        }
        _ => Ok(()),
    }
}

/// `table-revision FILE`: the revision of a table, to hold a later write to it (`feeder-refill --out FILE --revision TOKEN`).
pub fn table_revision(mut args: Vec<String>) -> Result<(), String> {
    let (lang, cfg) = language_and_config(&mut args)?;
    finish(&args, 1)?;
    let path = args.first().ok_or("table-revision needs a table")?;
    let (_, token) = revision::read(path, cfg.max_file_bytes).map_err(|e| e.localized(lang))?;
    println!("{token}");
    Ok(())
}

/// `slot-bank TABLE [--tape MM] [--out F]`: the banks of feeders as the table `id,bank,first_slot,tape_mm,state,chain` puts them: a picture of each bank, the slots each feeder takes, and
/// where a tape of `--tape` millimetres would fit. The sizes of the slots are the `slot_*` settings. The exit code is 1 when a feeder is depleted or jammed.
pub fn slot_bank(mut args: Vec<String>) -> Result<(), String> {
    let (lang, cfg) = language_and_config(&mut args)?;
    let tape = flag(&mut args, "--tape")?
        .map(|v| bounded(&v, "--tape", 2.0, 104.0))
        .transpose()?;
    let out = flag(&mut args, "--out")?;
    let held_to = flag(&mut args, "--revision")?;
    let mut events: Vec<(String, slotbank::Event)> = Vec::new();
    while let Some(v) = flag(&mut args, "--event")? {
        let (id, name) = v
            .split_once('=')
            .ok_or_else(|| format!("--event {v} is not ID=EVENT"))?;
        let event = slotbank::Event::ALL
            .into_iter()
            .find(|e| e.name() == name)
            .ok_or_else(|| {
                format!("--event {v}: '{name}' is not load, exhaust, jam, clear, reload or remove")
            })?;
        events.push((id.to_string(), event));
    }
    finish(&args, 1)?;
    if held_to.is_some() && out.is_none() {
        return Err("--revision needs --out: it holds the file that is replaced".into());
    }
    if held_to.is_none() {
        refuse_existing(out.as_deref())?;
    }
    let path = args.first().ok_or("slot-bank needs a table of the banks")?;
    let geo = Geometry::from_config(&cfg);
    let mut layout = Layout::from_csv(&read_text(path, cfg.max_file_bytes)?, geo)
        .map_err(|e| e.localized(lang))?;
    for (id, event) in &events {
        let to = layout.apply(id, *event).map_err(|e| e.localized(lang))?;
        println!("{id}: {} -> {}", event.name(), to.name());
    }
    print!("{}", layout.text());
    if let Some(mm) = tape {
        let width = geo.slots_for(mm).map_err(|e| e.localized(lang))?;
        println!("a tape of {mm} mm takes {width} slots");
        for bank in Bank::ALL {
            match layout.first_fit(bank, mm) {
                Some(first) => println!(
                    "{} bank: it fits from slot {first} to {}",
                    bank.name(),
                    first + width - 1
                ),
                None => println!("{} bank: it does not fit", bank.name()),
            }
        }
    }
    if let Some(o) = &out {
        match &held_to {
            // with a revision the file named may be replaced, the table that was read included, but only if it is still as it was when the revision was taken
            Some(token) => {
                let new = revision::replace(o, token, &layout.to_csv(), cfg.max_file_bytes)
                    .map_err(|e| e.localized(lang))?;
                println!("written to {o} (revision {new})");
            }
            None => {
                report::write_new(o, &layout.to_csv()).map_err(|e| e.localized(lang))?;
                println!("written to {o}");
            }
        }
    }
    let stopped = layout
        .entries()
        .iter()
        .filter(|e| matches!(e.state, State::Depleted | State::Jammed))
        .count();
    match stopped {
        0 => Ok(()),
        n => Err(not_passed(format!("{n} feeders are depleted or jammed"))),
    }
}

/// `panel-compose SPEC [--clearance MM] [--out F]`: checks the composition of a panel (the sheet, its rails, the outlines of the boards and where each unit goes and how it is turned) and
/// writes the panel file that the other commands read to `--out`. Nothing is written when a unit goes out of the area between the rails, two units overlap or two are closer than
/// `--clearance` (`panel_clearance_mm`). The exit code is 1 then.
pub fn panel_compose(mut args: Vec<String>) -> Result<(), String> {
    let (lang, mut cfg) = language_and_config(&mut args)?;
    if let Some(v) = flag(&mut args, "--clearance")? {
        cfg.panel_clearance_mm = bounded(&v, "--clearance", 0.0, 50.0)?;
    }
    let out = flag(&mut args, "--out")?;
    finish(&args, 1)?;
    refuse_existing(out.as_deref())?;
    let path = args
        .first()
        .ok_or("panel-compose needs a file of the composition")?;
    let comp =
        Composition::parse(&read_text(path, cfg.max_file_bytes)?).map_err(|e| e.localized(lang))?;
    print!("{}", comp.text(cfg.panel_clearance_mm));
    let findings = comp.check(cfg.panel_clearance_mm);
    if !findings.is_empty() {
        return Err(not_passed(format!(
            "{} problems: no panel file is written",
            findings.len()
        )));
    }
    match &out {
        Some(o) => {
            report::write_new(o, &comp.to_panel_json()).map_err(|e| e.localized(lang))?;
            println!("written to {o}");
        }
        None => print!("{}", comp.to_panel_json()),
    }
    Ok(())
}

/// The link of `node-sim`: the link of the common client, with an advance of a feeder that takes `order_ms` of real time and, when the step of the stop has come, the stop that is asked for
/// in the middle of it. An advance that the node was asked to stop in the meantime ends with the refusal `stopped`, as a node would answer it.
struct StepLink {
    inner: ScNodeLink,
    order_ms: u64,
    /// The stops that the node has been asked for so far.
    stops: Box<dyn Fn() -> u32 + Send>,
    /// Set for the step of the stop: while the advance is waited for, the stop of every node is asked for, once.
    press: Option<(Arc<AtomicBool>, Vec<StopHandle>)>,
}

impl NodeLink for StepLink {
    fn call(&mut self, method: &str, path: &str, auth: bool) -> Result<String, LinkError> {
        if method == "POST" && path.starts_with("/api/feeder/advance") {
            // counted before the stop is pressed: the second link can deliver it before this thread runs again
            let before = (self.stops)();
            if let Some((armed, handles)) = &self.press {
                if armed.swap(false, Ordering::SeqCst) {
                    for handle in handles {
                        handle.request();
                    }
                }
            }
            let start = Instant::now();
            while start.elapsed() < Duration::from_millis(self.order_ms) {
                if (self.stops)() > before {
                    return Err(LinkError::Refused {
                        status: 409,
                        why: Some("stopped".to_string()),
                    });
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        self.inner.call(method, path, auth)
    }
}

/// `node-sim [--steps N] [--seed S] [--silence PM] [--unauthorized PM] [--interlock PM] [--pause-ms N] [--second-link] [--order-ms N] [--watch-ms N] [--stop-at-step N] [--dispense]`: a job on a head node and a feeder node that are made up, with faults drawn from the
/// seed (per thousand requests). `--pause-ms` is the time that passes between two steps: longer than the watch of a node, the node is safe when it is asked again. The last line says the
/// watches the nodes gave. Each step asks the head whether the machine may move, asks for the permission to move, advances a feeder, picks and places with a nozzle, and lets the permission go. It says
/// what the link saw. The same seed gives the same text. The exit code is 1 when the link was held. `--order-ms` makes the advance of a feeder take that long (real time) and `--watch-ms` sets the
/// watch of both nodes; `--second-link` gives each node a second link on which it is asked while an order is waited for (and says how many times it was asked); `--stop-at-step` asks, in the
/// middle of the advance of that step, for the stop of both nodes: with the second link it arrives at once and the advance ends, without it as soon as the advance is over; the nodes end held and
/// the exit code is 1. `--dispense` names a paste dispenser on the made-up head and asks one pulse at each step that moves.
pub fn node_sim(mut args: Vec<String>) -> Result<(), String> {
    let (lang, cfg) = language_and_config(&mut args)?;
    let steps = flag(&mut args, "--steps")?
        .map(|v| crate::cmd_flow::whole(&v, "--steps", 1.0, 10_000.0))
        .transpose()?
        .unwrap_or(20);
    let seed = flag(&mut args, "--seed")?
        .map(|v| crate::cmd_flow::whole(&v, "--seed", 1.0, 1e15))
        .transpose()?
        .unwrap_or(1);
    let mut rate = |name: &str| -> Result<u32, String> {
        Ok(flag(&mut args, name)?
            .map(|v| crate::cmd_flow::whole(&v, name, 0.0, 1000.0))
            .transpose()?
            .unwrap_or(0) as u32)
    };
    let (silence, unauthorized, interlock) = (
        rate("--silence")?,
        rate("--unauthorized")?,
        rate("--interlock")?,
    );
    let pause = flag(&mut args, "--pause-ms")?
        .map(|v| crate::cmd_flow::whole(&v, "--pause-ms", 0.0, 600_000.0))
        .transpose()?
        .unwrap_or(0) as u32;
    let second_link = switch(&mut args, "--second-link");
    let dispense = switch(&mut args, "--dispense");
    let order_ms = flag(&mut args, "--order-ms")?
        .map(|v| crate::cmd_flow::whole(&v, "--order-ms", 0.0, 60_000.0))
        .transpose()?
        .unwrap_or(0);
    let watch_ms = flag(&mut args, "--watch-ms")?
        .map(|v| crate::cmd_flow::whole(&v, "--watch-ms", 1.0, 600_000.0))
        .transpose()?;
    let stop_at = flag(&mut args, "--stop-at-step")?
        .map(|v| crate::cmd_flow::whole(&v, "--stop-at-step", 1.0, 10_000.0))
        .transpose()?;
    if stop_at.is_some_and(|n| n > steps) {
        return Err("--stop-at-step is after the last step".to_string());
    }
    finish(&args, 0)?;
    let head_sim = SimHead::new(2, "t");
    let feed_sim = SimFeeders::new(4, Some(1000), "t");
    if let Some(ms) = watch_ms {
        head_sim.set_link_lost_ms(ms as u32);
        feed_sim.set_server_lost_ms(ms as u32);
    }
    if dispense {
        // the pulse and the priming of the settings of the head are 100 ms and none
        head_sim.set_dispenser(100, 0);
    }
    head_sim.set_injection(Injection::seeded(seed, silence, unauthorized, interlock));
    feed_sim.set_injection(Injection::seeded(seed ^ 0x9E37, silence, unauthorized, 0));
    let retries = 0;
    let link = |s: Box<dyn eh3d_serverclient::Transport>| {
        let times = NodeTimes {
            question_s: cfg.node_timeout_s,
            order_s: cfg.node_order_timeout_s,
        };
        ScNodeLink::new("sim:1", "t", times, retries, s).without_waiting()
    };
    let (head_stop, feed_stop) = (StopHandle::new(), StopHandle::new());
    let armed = Arc::new(AtomicBool::new(false));
    let (head_stops, feed_stops) = (head_sim.clone(), feed_sim.clone());
    let mut head = Head::new(
        StepLink {
            inner: link(Box::new(head_sim.clone())),
            order_ms: 0,
            stops: Box::new(move || head_stops.stops()),
            press: None,
        },
        cfg.node_silence_limit,
    );
    let mut feeders = Feeders::new(
        StepLink {
            inner: link(Box::new(feed_sim.clone())),
            order_ms,
            stops: Box::new(move || feed_stops.stops()),
            press: stop_at.map(|_| (armed.clone(), vec![head_stop.clone(), feed_stop.clone()])),
        },
        cfg.node_silence_limit,
    );
    if second_link {
        head = head.keep_alive(Box::new(head_sim.clone()));
        feeders = feeders.keep_alive(Box::new(feed_sim.clone()));
    }
    if stop_at.is_some() {
        head = head.with_stop(head_stop.clone());
        feeders = feeders.with_stop(feed_stop.clone());
    }
    let (mut moved, mut refused, mut skipped) = (0u32, 0u32, 0u32);
    for step in 1..=steps {
        if step > 1 {
            head_sim.elapse(pause);
            feed_sim.elapse(pause);
        }
        if stop_at == Some(step) {
            armed.store(true, Ordering::SeqCst);
        }
        // the state of the chain is read at every step, which also keeps the feeder node hearing the program
        let _ = feeders.refresh();
        if !head.xy_clear() {
            skipped += 1;
            let row: [&str; 8] = [
                "step {step}: the head is not clear or cannot be heard: the machine does not move",
                "paso {step}: el cabezal no está libre o no se le oye: la máquina no se mueve",
                "Schritt {step}: der Kopf ist nicht frei oder nicht erreichbar: die Maschine bewegt sich nicht",
                "étape {step} : la tête n'est pas dégagée ou ne répond pas : la machine ne bouge pas",
                "passo {step}: la testa non è libera o non risponde: la macchina non si muove",
                "手順 {step}：ヘッドが退避していないか応答がないため、機械は動きません",
                "第 {step} 步：机头未让开或无法联系，机器不移动",
                "passo {step}: a cabeça não está livre ou não se ouve: a máquina não se move",
            ];
            println!("{}", say(lang, &row, &[("step", step.to_string())]));
            continue;
        }
        match head.set_xy_moving(true) {
            Ok(()) => {
                moved += 1;
                let advanced = feeders.advance(1, 1);
                let _ = head.set_xy_moving(false);
                // a part is picked only when the feeder said its tape moved
                if let Err(e) = advanced {
                    let row: [&str; 8] = [
                        "step {step}: moved; the feeder did not advance and nothing is picked: {why}",
                        "paso {step}: movido; el alimentador no avanzó y no se toma nada: {why}",
                        "Schritt {step}: bewegt; der Feeder hat nicht vorgeschoben, nichts wird aufgenommen: {why}",
                        "étape {step} : déplacé ; le chargeur n'a pas avancé, rien n'est pris : {why}",
                        "passo {step}: mosso; l'alimentatore non è avanzato e non si preleva nulla: {why}",
                        "手順 {step}：移動しました。フィーダが送られなかったため、何も取りません：{why}",
                        "第 {step} 步：已移动；供料器未进给，不拾取任何元件：{why}",
                        "passo {step}: movido; o alimentador não avançou e nada é apanhado: {why}",
                    ];
                    println!(
                        "{}",
                        say(
                            lang,
                            &row,
                            &[("step", step.to_string()), ("why", e.localized(lang))]
                        )
                    );
                    continue;
                }
                if dispense {
                    head_sim.elapse(100);
                    let row: [&str; 8] = [
                        "step {step}: paste pulse {ok}",
                        "paso {step}: pulso de pasta {ok}",
                        "Schritt {step}: Pastenimpuls {ok}",
                        "étape {step} : impulsion de pâte {ok}",
                        "passo {step}: impulso di pasta {ok}",
                        "手順 {step}：ペーストのパルス {ok}",
                        "第 {step} 步：焊膏脉冲 {ok}",
                        "passo {step}: impulso de pasta {ok}",
                    ];
                    let ok = head.dispenser_pulse().is_ok();
                    println!(
                        "{}",
                        say(
                            lang,
                            &row,
                            &[("step", step.to_string()), ("ok", ok.to_string())]
                        )
                    );
                }
                let picked = head.pick(1);
                let placed = head.place(1);
                let row: [&str; 8] = [
                    "step {step}: moved; pick {pick}, place {place}",
                    "paso {step}: movido; toma {pick}, colocación {place}",
                    "Schritt {step}: bewegt; Aufnahme {pick}, Absetzen {place}",
                    "étape {step} : déplacé ; prise {pick}, pose {place}",
                    "passo {step}: mosso; presa {pick}, posa {place}",
                    "手順 {step}：移動しました。ピック {pick}、プレース {place}",
                    "第 {step} 步：已移动；拾取 {pick}，贴放 {place}",
                    "passo {step}: movido; recolha {pick}, colocação {place}",
                ];
                println!(
                    "{}",
                    say(
                        lang,
                        &row,
                        &[
                            ("step", step.to_string()),
                            ("pick", picked.is_ok().to_string()),
                            ("place", placed.is_ok().to_string())
                        ]
                    )
                );
            }
            Err(e) => {
                refused += 1;
                let row: [&str; 8] = [
                    "step {step}: the permission was refused: {why}",
                    "paso {step}: se denegó el permiso: {why}",
                    "Schritt {step}: die Erlaubnis wurde verweigert: {why}",
                    "étape {step} : l'autorisation a été refusée : {why}",
                    "passo {step}: il permesso è stato negato: {why}",
                    "手順 {step}：許可が拒否されました：{why}",
                    "第 {step} 步：许可被拒绝：{why}",
                    "passo {step}: a autorização foi recusada: {why}",
                ];
                println!(
                    "{}",
                    say(
                        lang,
                        &row,
                        &[("step", step.to_string()), ("why", e.localized(lang))]
                    )
                );
            }
        }
    }
    if stop_at.is_some() {
        // a stop that nothing has asked the nodes since goes out now
        let _ = head.refresh();
        let _ = feeders.refresh();
    }
    let row: [&str; 8] = [
        "{steps} steps: {moved} moved, {refused} refused, {skipped} not clear; the head answered {head_n} requests, the feeders {feed_n}; head {head}, feeders {feed}",
        "{steps} pasos: {moved} movidos, {refused} denegados, {skipped} no libres; el cabezal respondió {head_n} peticiones, los alimentadores {feed_n}; cabezal {head}, alimentadores {feed}",
        "{steps} Schritte: {moved} bewegt, {refused} verweigert, {skipped} nicht frei; der Kopf beantwortete {head_n} Anfragen, die Feeder {feed_n}; Kopf {head}, Feeder {feed}",
        "{steps} étapes : {moved} déplacées, {refused} refusées, {skipped} non dégagées ; la tête a répondu à {head_n} requêtes, les chargeurs à {feed_n} ; tête {head}, chargeurs {feed}",
        "{steps} passi: {moved} mossi, {refused} negati, {skipped} non liberi; la testa ha risposto a {head_n} richieste, gli alimentatori a {feed_n}; testa {head}, alimentatori {feed}",
        "{steps} 手順：移動 {moved}、拒否 {refused}、未退避 {skipped}。ヘッドは {head_n} 件、フィーダは {feed_n} 件に応答。ヘッド {head}、フィーダ {feed}",
        "{steps} 步：移动 {moved}，拒绝 {refused}，未让开 {skipped}；机头应答 {head_n} 次请求，供料器 {feed_n} 次；机头 {head}，供料器 {feed}",
        "{steps} passos: {moved} movidos, {refused} recusados, {skipped} não livres; a cabeça respondeu a {head_n} pedidos, os alimentadores a {feed_n}; cabeça {head}, alimentadores {feed}",
    ];
    let hold_word = |hold: Option<Hold>| match hold {
        Some(h) => h.localized(lang),
        None => pick(
            lang,
            &[
                "not held",
                "sin retener",
                "nicht gesperrt",
                "non retenu",
                "non bloccato",
                "保留なし",
                "未保持",
                "sem retenção",
            ],
        ),
    };
    println!(
        "{}",
        say(
            lang,
            &row,
            &[
                ("steps", steps.to_string()),
                ("moved", moved.to_string()),
                ("refused", refused.to_string()),
                ("skipped", skipped.to_string()),
                ("head_n", head_sim.requests().to_string()),
                ("feed_n", feed_sim.requests().to_string()),
                ("head", hold_word(head.guard().held()).to_string()),
                ("feed", hold_word(feeders.guard().held()).to_string()),
            ]
        )
    );
    if second_link {
        let ((head_a, head_m), (feed_a, feed_m)) = (head.beats(), feeders.beats());
        let row: [&str; 8] = [
            "second link: the head was asked {head_a} times ({head_m} without an answer) and the feeders {feed_a} times ({feed_m}) while orders were waited for",
            "segundo enlace: se preguntó al cabezal {head_a} veces ({head_m} sin respuesta) y a los alimentadores {feed_a} veces ({feed_m}) mientras se esperaban órdenes",
            "zweite Verbindung: der Kopf wurde {head_a}-mal gefragt ({head_m} ohne Antwort), die Feeder {feed_a}-mal ({feed_m}), während auf Befehle gewartet wurde",
            "second lien : la tête a été interrogée {head_a} fois ({head_m} sans réponse) et les chargeurs {feed_a} fois ({feed_m}) pendant l'attente des ordres",
            "secondo collegamento: la testa è stata interrogata {head_a} volte ({head_m} senza risposta) e gli alimentatori {feed_a} volte ({feed_m}) mentre si attendevano gli ordini",
            "第 2 のリンク：指令の待機中にヘッドへ {head_a} 回（無応答 {head_m} 回）、フィーダへ {feed_a} 回（無応答 {feed_m} 回）問い合わせました",
            "第二条链路：等待指令期间询问机头 {head_a} 次（{head_m} 次无应答），供料器 {feed_a} 次（{feed_m} 次）",
            "segunda ligação: perguntou-se à cabeça {head_a} vezes ({head_m} sem resposta) e aos alimentadores {feed_a} vezes ({feed_m}) enquanto se esperava por ordens",
        ];
        println!(
            "{}",
            say(
                lang,
                &row,
                &[
                    ("head_a", head_a.to_string()),
                    ("head_m", head_m.to_string()),
                    ("feed_a", feed_a.to_string()),
                    ("feed_m", feed_m.to_string()),
                ]
            )
        );
    }
    for (name, watch) in [
        (
            [
                "head",
                "cabezal",
                "Kopf",
                "tête",
                "testa",
                "ヘッド",
                "机头",
                "cabeça",
            ],
            head.watch_ms(),
        ),
        (
            [
                "feeders",
                "alimentadores",
                "Feeder",
                "chargeurs",
                "alimentatori",
                "フィーダ",
                "供料器",
                "alimentadores",
            ],
            feeders.watch_ms(),
        ),
    ] {
        let Some(watch) = watch else {
            continue;
        };
        let row: [&str; 8] = [
            "{name}: safe after {watch} ms without a question with the token; asked every {period} ms while an order is waited for",
            "{name}: pasa a seguro tras {watch} ms sin una pregunta con el token; se le pregunta cada {period} ms mientras se espera una orden",
            "{name}: sicher nach {watch} ms ohne Anfrage mit dem Token; während eines Auftrags alle {period} ms gefragt",
            "{name} : en état sûr après {watch} ms sans requête avec le jeton ; interrogé toutes les {period} ms pendant l'attente d'un ordre",
            "{name}: in stato sicuro dopo {watch} ms senza una richiesta con il token; interrogato ogni {period} ms mentre si attende un ordine",
            "{name}：トークン付きの問い合わせが {watch} ms ないと安全状態になります。指令の待機中は {period} ms ごとに問い合わせます",
            "{name}：{watch} ms 内没有带令牌的请求即进入安全状态；等待指令期间每 {period} ms 询问一次",
            "{name}: fica em estado seguro após {watch} ms sem uma pergunta com o token; perguntado a cada {period} ms enquanto se espera uma ordem",
        ];
        let short: [&str; 8] = [
            "; one question without an answer is enough for it (node_timeout_s)",
            "; basta una pregunta sin respuesta para ello (node_timeout_s)",
            "; eine Anfrage ohne Antwort genügt dafür (node_timeout_s)",
            " ; une seule requête sans réponse suffit (node_timeout_s)",
            "; basta una richiesta senza risposta (node_timeout_s)",
            "。応答のない問い合わせ 1 回でそうなります（node_timeout_s）",
            "；一次无应答的询问就足以触发（node_timeout_s）",
            "; basta uma pergunta sem resposta para isso (node_timeout_s)",
        ];
        println!(
            "{}{}",
            say(
                lang,
                &row,
                &[
                    ("name", pick(lang, &name).to_string()),
                    ("watch", watch.to_string()),
                    ("period", beat_period_ms(watch).to_string())
                ]
            ),
            if one_lost_question_is_enough(watch, cfg.node_timeout_s) {
                pick(lang, &short)
            } else {
                ""
            }
        );
    }
    if head.guard().held().is_some() || feeders.guard().held().is_some() {
        return Err(not_passed(pick(
            lang,
            &[
                "the link to a node was held",
                "se retuvo el enlace con un nodo",
                "die Verbindung zu einem Knoten wurde gesperrt",
                "la liaison avec un nœud a été retenue",
                "il collegamento a un nodo è stato bloccato",
                "ノードとの接続が保留されました",
                "与某个节点的连接已被保持",
                "a ligação a um nó ficou retida",
            ],
        )));
    }
    Ok(())
}

/// The link to the node at `address`, over plain HTTP on the local network (the common client refuses an address outside it).
fn real_link(cfg: &MachineConfig, address: &str, token: &str) -> ScNodeLink {
    let times = NodeTimes {
        question_s: cfg.node_timeout_s,
        order_s: cfg.node_order_timeout_s,
    };
    ScNodeLink::new(
        address,
        token,
        times,
        0,
        Box::new(eh3d_serverclient::TcpTransport::new(address)),
    )
}

fn address_of<'a>(lang: Lang, address: &'a str, key: &str) -> Result<&'a str, String> {
    if address.is_empty() {
        let row: [&str; 8] = [
            "{key} is empty: say where the node is (host:port)",
            "{key} está vacío: indique dónde está el nodo (host:puerto)",
            "{key} ist leer: geben Sie an, wo der Knoten ist (Host:Port)",
            "{key} est vide : indiquez où se trouve le nœud (hôte:port)",
            "{key} è vuoto: indicare dove si trova il nodo (host:porta)",
            "{key} が空です。ノードの場所（ホスト:ポート）を指定してください",
            "{key} 为空：请指明节点位置（主机:端口）",
            "{key} está vazio: indique onde está o nó (anfitrião:porta)",
        ];
        return Err(say(lang, &row, &[("key", key.to_string())]));
    }
    Ok(address)
}

fn head_of(lang: Lang, cfg: &MachineConfig, stop: &StopHandle) -> Result<Head<ScNodeLink>, String> {
    let a = address_of(lang, &cfg.node_head_address, "node_head_address")?;
    Ok(Head::new(
        real_link(cfg, a, &cfg.node_head_token),
        cfg.node_silence_limit,
    )
    .keep_alive(Box::new(real_link(cfg, a, &cfg.node_head_token)))
    .with_stop(stop.clone()))
}

fn feeders_of(
    lang: Lang,
    cfg: &MachineConfig,
    stop: &StopHandle,
) -> Result<Feeders<ScNodeLink>, String> {
    let a = address_of(lang, &cfg.node_feeder_address, "node_feeder_address")?;
    Ok(Feeders::new(
        real_link(cfg, a, &cfg.node_feeder_token),
        cfg.node_silence_limit,
    )
    .keep_alive(Box::new(real_link(cfg, a, &cfg.node_feeder_token)))
    .with_stop(stop.clone()))
}

/// A line written on the input (Enter) asks for the stop of every node of `handles`; an input that is closed asks for nothing.
fn stop_on_a_line(handles: Vec<StopHandle>) {
    std::thread::spawn(move || {
        let mut line = String::new();
        if std::io::stdin()
            .read_line(&mut line)
            .is_ok_and(|read| read > 0)
        {
            for handle in &handles {
                handle.request();
            }
        }
    });
}

fn said_nothing_sent(lang: Lang) {
    println!(
        "{}",
        pick(
            lang,
            &[
                "nothing was sent: add --confirm to send it",
                "no se ha enviado nada: añada --confirm para enviarlo",
                "nichts wurde gesendet: mit --confirm senden",
                "rien n'a été envoyé : ajoutez --confirm pour l'envoyer",
                "non è stato inviato nulla: aggiungere --confirm per inviarlo",
                "何も送信していません。送信するには --confirm を付けてください",
                "未发送任何内容：加 --confirm 才会发送",
                "nada foi enviado: acrescente --confirm para enviar",
            ],
        )
    );
}

fn orders_allowed(lang: Lang, cfg: &MachineConfig) -> Result<(), String> {
    if cfg.node_orders {
        return Ok(());
    }
    fail(
        pick(
            lang,
            &[
                "node_orders is off in the settings: nothing that moves is sent to a node",
                "node_orders está desactivado en la configuración: no se envía a ningún nodo nada que se mueva",
                "node_orders ist in den Einstellungen aus: an keinen Knoten wird etwas gesendet, das sich bewegt",
                "node_orders est désactivé dans les réglages : rien qui bouge n'est envoyé à un nœud",
                "node_orders è disattivato nelle impostazioni: non si invia a nessun nodo nulla che si muova",
                "設定で node_orders が無効です。動作を伴う指令はノードに送りません",
                "设置中 node_orders 为关闭：不会向节点发送任何会运动的指令",
                "node_orders está desligado nas definições: não se envia a nenhum nó nada que se mova",
            ],
        )
        .to_string(),
    )
}

fn stopped_word(lang: Lang) -> String {
    pick(
        lang,
        &[
            "the stop was asked for",
            "se pidió la parada",
            "der Stopp wurde angefordert",
            "l'arrêt a été demandé",
            "è stato richiesto l'arresto",
            "停止が要求されました",
            "已请求停止",
            "foi pedida a paragem",
        ],
    )
    .to_string()
}

/// Sends a stop that no node has taken yet, a few times more. `send` is a question to the node, which carries the stop first.
fn insist_on_stop(stop: &StopHandle, mut send: impl FnMut()) {
    for _ in 0..5 {
        if !stop.is_requested() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
        send();
    }
}

/// What became of the stop that was asked for: whether every node that was asked took it.
fn stop_report(lang: Lang, stops: &[&StopHandle]) -> String {
    let arrived = stops
        .iter()
        .filter(|s| s.asked() > 0)
        .all(|s| s.delivered() > 0 && !s.is_requested());
    let said = if arrived {
        pick(
            lang,
            &[
                "the node confirmed the stop",
                "el nodo confirmó la parada",
                "der Knoten hat den Stopp bestätigt",
                "le nœud a confirmé l'arrêt",
                "il nodo ha confermato l'arresto",
                "ノードが停止を確認しました",
                "节点已确认停止",
                "o nó confirmou a paragem",
            ],
        )
    } else {
        pick(
            lang,
            &[
                "THE STOP DID NOT ARRIVE: use the physical stop",
                "LA PARADA NO LLEGÓ: use la parada física",
                "DER STOPP IST NICHT ANGEKOMMEN: den physischen Stopp benutzen",
                "L'ARRÊT N'EST PAS ARRIVÉ : utilisez l'arrêt physique",
                "L'ARRESTO NON È ARRIVATO: usare l'arresto fisico",
                "停止は届きませんでした：物理的な停止装置を使ってください",
                "停止指令未送达：请使用实体急停",
                "A PARAGEM NÃO CHEGOU: use a paragem física",
            ],
        )
    };
    format!("{} - {said}", stopped_word(lang))
}

fn yes_no_word(lang: Lang, yes: bool) -> &'static str {
    if yes {
        pick(lang, &["yes", "sí", "ja", "oui", "sì", "はい", "是", "sim"])
    } else {
        pick(
            lang,
            &["no", "no", "nein", "non", "no", "いいえ", "否", "não"],
        )
    }
}

fn head_line<L: NodeLink>(lang: Lang, head: &mut Head<L>) -> Result<(), String> {
    let s = head.refresh().map_err(|e| e.localized(lang))?.clone();
    let holding: Vec<String> = s
        .nozzles
        .iter()
        .filter(|n| n.part)
        .map(|n| n.n.to_string())
        .collect();
    let row: [&str; 8] = [
        "head: safe {safe}, clear to move {clear}, {n} nozzles, holding a part: {held}",
        "cabezal: en seguro {safe}, libre para mover {clear}, {n} boquillas, con pieza: {held}",
        "Kopf: sicher {safe}, frei zum Fahren {clear}, {n} Düsen, mit Teil: {held}",
        "tête : en état sûr {safe}, libre pour bouger {clear}, {n} buses, tenant un composant : {held}",
        "testa: in sicurezza {safe}, libera per muovere {clear}, {n} ugelli, con componente: {held}",
        "ヘッド：安全状態 {safe}、移動可 {clear}、ノズル {n} 本、部品保持：{held}",
        "机头：安全状态 {safe}，可移动 {clear}，吸嘴 {n} 个，吸有元件：{held}",
        "cabeça: em segurança {safe}, livre para mover {clear}, {n} bicos, com componente: {held}",
    ];
    println!(
        "{}",
        say(
            lang,
            &row,
            &[
                ("safe", yes_no_word(lang, s.safe).to_string()),
                ("clear", yes_no_word(lang, s.xy_clear).to_string()),
                ("n", s.nozzles.len().to_string()),
                (
                    "held",
                    if holding.is_empty() {
                        "-".to_string()
                    } else {
                        holding.join(", ")
                    }
                ),
            ]
        )
    );
    Ok(())
}

fn feeder_line<L: NodeLink>(lang: Lang, feeders: &mut Feeders<L>) -> Result<(), String> {
    let s = feeders.refresh().map_err(|e| e.localized(lang))?.clone();
    let row: [&str; 8] = [
        "feeders: safe {safe}, {online} of {slots} online",
        "alimentadores: en seguro {safe}, {online} de {slots} en línea",
        "Feeder: sicher {safe}, {online} von {slots} erreichbar",
        "chargeurs : en état sûr {safe}, {online} sur {slots} en ligne",
        "alimentatori: in sicurezza {safe}, {online} di {slots} in linea",
        "フィーダ：安全状態 {safe}、{slots} 台中 {online} 台がオンライン",
        "供料器：安全状态 {safe}，{slots} 个中 {online} 个在线",
        "alimentadores: em segurança {safe}, {online} de {slots} em linha",
    ];
    println!(
        "{}",
        say(
            lang,
            &row,
            &[
                ("safe", yes_no_word(lang, s.safe).to_string()),
                ("online", s.online.to_string()),
                ("slots", s.slots.to_string()),
            ]
        )
    );
    for f in &s.feeders {
        println!("  {} {} {}", f.slot, f.state, f.fault);
    }
    Ok(())
}

enum NodeOrder {
    HeadStatus,
    HeadStop,
    Pick(u8),
    Place(u8),
    Z(u8, f64),
    FeederStatus,
    FeederStop,
    Advance(u8, u8),
}

impl NodeOrder {
    fn parse(words: &[String]) -> Result<NodeOrder, String> {
        const USE: &str = "node-order needs head status|stop|pick N|place N|z N MM or feeder status|stop|advance SLOT [COUNT]";
        let number = |i: usize, lo: f64, hi: f64| -> Result<u8, String> {
            let text = words.get(i).ok_or(USE)?;
            crate::cmd_flow::whole(text, "node-order", lo, hi).map(|n| n as u8)
        };
        let node = words.first().map(String::as_str).unwrap_or("");
        let what = words.get(1).map(String::as_str).unwrap_or("");
        let (order, used) = match (node, what) {
            ("head", "status") => (NodeOrder::HeadStatus, 2),
            ("head", "stop") => (NodeOrder::HeadStop, 2),
            ("head", "pick") => (NodeOrder::Pick(number(2, 1.0, 6.0)?), 3),
            ("head", "place") => (NodeOrder::Place(number(2, 1.0, 6.0)?), 3),
            ("head", "z") => {
                let mm = bounded(words.get(3).ok_or(USE)?, "node-order z", -500.0, 500.0)?;
                (NodeOrder::Z(number(2, 1.0, 6.0)?, mm), 4)
            }
            ("feeder", "status") => (NodeOrder::FeederStatus, 2),
            ("feeder", "stop") => (NodeOrder::FeederStop, 2),
            ("feeder", "advance") => {
                let count = match words.get(3) {
                    Some(_) => number(3, 1.0, 8.0)?,
                    None => 1,
                };
                (
                    NodeOrder::Advance(number(2, 1.0, 32.0)?, count),
                    3 + usize::from(words.len() > 3),
                )
            }
            _ => return Err(USE.to_string()),
        };
        if words.len() > used {
            return Err(USE.to_string());
        }
        Ok(order)
    }

    /// The path that an order that moves something asks for; none for a question and for a stop.
    fn moving_path(&self) -> Option<String> {
        match self {
            NodeOrder::Pick(n) => Some(format!("/api/nozzle/pick?n={n}")),
            NodeOrder::Place(n) => Some(format!("/api/nozzle/place?n={n}")),
            NodeOrder::Z(n, mm) => Some(format!("/api/z?n={n}&mm={mm:.3}")),
            NodeOrder::Advance(slot, count) => {
                Some(format!("/api/feeder/advance?slot={slot}&count={count}"))
            }
            _ => None,
        }
    }
}

/// `node-order head|feeder ORDER [--confirm]`: one order to a real node, at the address and with the token of the settings, on a second link while it is waited for. A line on the input
/// stops the node. `status` and `stop` are always sent; an order that moves something needs `node_orders = on` and `--confirm`.
pub fn node_order(mut args: Vec<String>) -> Result<(), String> {
    let (lang, cfg) = language_and_config(&mut args)?;
    let confirm = switch(&mut args, "--confirm");
    let order = NodeOrder::parse(&args)?;
    if let Some(path) = order.moving_path() {
        if !confirm {
            println!("POST {path}");
            said_nothing_sent(lang);
            return Ok(());
        }
        orders_allowed(lang, &cfg)?;
    }
    let stop = StopHandle::new();
    let text = |e: LinkError| e.localized(lang);
    let done = match order {
        NodeOrder::HeadStatus => return head_line(lang, &mut head_of(lang, &cfg, &stop)?),
        NodeOrder::FeederStatus => return feeder_line(lang, &mut feeders_of(lang, &cfg, &stop)?),
        NodeOrder::HeadStop => head_of(lang, &cfg, &stop)?.stop().map_err(text),
        NodeOrder::FeederStop => feeders_of(lang, &cfg, &stop)?.stop().map_err(text),
        NodeOrder::Advance(slot, count) => {
            let mut feeders = feeders_of(lang, &cfg, &stop)?;
            // the watch of the node, for the second link, is in its status
            feeders.refresh().map_err(text)?;
            stop_on_a_line(vec![stop.clone()]);
            let done = feeders.advance(slot, count).map_err(text);
            // a stop that nothing has carried yet goes out now
            let _ = feeders.refresh();
            insist_on_stop(&stop, || {
                let _ = feeders.refresh();
            });
            done
        }
        NodeOrder::Pick(_) | NodeOrder::Place(_) | NodeOrder::Z(..) => {
            let mut head = head_of(lang, &cfg, &stop)?;
            head.refresh().map_err(text)?;
            stop_on_a_line(vec![stop.clone()]);
            let done = match order {
                NodeOrder::Pick(n) => head.pick(n),
                NodeOrder::Place(n) => head.place(n),
                NodeOrder::Z(n, mm) => head.move_z(n, mm),
                _ => Ok(()),
            }
            .map_err(text);
            let _ = head.refresh();
            insist_on_stop(&stop, || {
                let _ = head.refresh();
            });
            done
        }
    };
    if stop.asked() > 0 {
        let report = stop_report(lang, &[&stop]);
        return fail(match &done {
            Err(why) => format!("{why} - {report}"),
            Ok(()) => report,
        });
    }
    match done {
        Ok(()) => {
            println!(
                "{}",
                pick(
                    lang,
                    &[
                        "the node did it",
                        "el nodo lo hizo",
                        "der Knoten hat es ausgeführt",
                        "le nœud l'a fait",
                        "il nodo l'ha fatto",
                        "ノードが実行しました",
                        "节点已执行",
                        "o nó fez",
                    ],
                )
            );
            Ok(())
        }
        Err(e) => fail(e),
    }
}

/// The position on the chain of the feeder of the table: what `--slot` says, else its name when it is a number from 1 to 32.
fn slot_of(lang: Lang, slots: &BTreeMap<String, u8>, feeder: &str) -> Result<u8, String> {
    if let Some(slot) = slots.get(feeder) {
        return Ok(*slot);
    }
    if let Some(slot) = feeder.parse::<u8>().ok().filter(|n| (1..=32).contains(n)) {
        return Ok(slot);
    }
    let row: [&str; 8] = [
        "the feeder {id} has no position on the chain: add --slot {id}=N",
        "el alimentador {id} no tiene posición en la cadena: añada --slot {id}=N",
        "der Feeder {id} hat keinen Platz in der Kette: --slot {id}=N angeben",
        "le chargeur {id} n'a pas de position sur la chaîne : ajoutez --slot {id}=N",
        "l'alimentatore {id} non ha una posizione sulla catena: aggiungere --slot {id}=N",
        "フィーダ {id} のチェーン上の位置がありません。--slot {id}=N を指定してください",
        "供料器 {id} 在链路上没有位置：请添加 --slot {id}=N",
        "o alimentador {id} não tem posição na cadeia: acrescente --slot {id}=N",
    ];
    Err(say(lang, &row, &[("id", feeder.to_string())]))
}

/// One order of a job: the part it belongs to, what is asked and whether the part is put down with it.
enum JobOrder {
    Advance(String, u8),
    Pick(String, u8),
    Place(String, u8),
}

impl JobOrder {
    fn text(&self) -> String {
        match self {
            JobOrder::Advance(r, slot) => format!("{r}: feeder advance {slot}"),
            JobOrder::Pick(r, n) => format!("{r}: head pick {n}"),
            JobOrder::Place(r, n) => format!("{r}: head place {n}"),
        }
    }

    fn reference(&self) -> &str {
        match self {
            JobOrder::Advance(r, _) | JobOrder::Pick(r, _) | JobOrder::Place(r, _) => r,
        }
    }
}

/// `node-job PARTS FEEDERS PROFILE [...] (--packages F | --catalog F) [--slot FEEDER=N] [--confirm]`: the job is planned and checked as `driver-run` does, and then the nodes are asked for it,
/// batch by batch: the feeder of each part advances and its nozzle picks, and then each nozzle places. No axis is moved, so this is a run on a bench. It stops at the first order that fails.
pub fn node_job(mut args: Vec<String>) -> Result<(), String> {
    let (lang, cfg) = language_and_config(&mut args)?;
    let confirm = switch(&mut args, "--confirm");
    let mut slots = BTreeMap::new();
    while let Some(v) = flag(&mut args, "--slot")? {
        let (id, n) = v
            .split_once('=')
            .ok_or_else(|| format!("--slot {v} is not FEEDER=N"))?;
        slots.insert(
            id.to_string(),
            crate::cmd_flow::whole(n, "--slot", 1.0, 32.0)? as u8,
        );
    }
    let options = job_options(&mut args)?;
    let catalog = job_catalog(&mut args, &cfg, lang)?;
    let lots = job_lots(&mut args, &cfg, lang)?;
    finish(&args, 3)?;
    if args.len() < 3 {
        return Err("node-job needs the parts, the feeders and a profile".into());
    }
    let profile = load_profile(&args[2], lang)?;
    let tables = toolpath::JobTables {
        catalog: &catalog,
        lots: lots.as_deref(),
    };
    let seen = Default::default();
    let plan = job_of(&args, &profile, &cfg, options, tables, None, &seen, lang)?;
    // every order is made before the first one is sent
    let mut orders = Vec::new();
    for batch in 0..plan.batches {
        let parts: Vec<_> = plan
            .placements
            .iter()
            .filter(|p| p.batch == batch)
            .collect();
        for p in &parts {
            let slot = slot_of(lang, &slots, &p.feeder)?;
            orders.push(JobOrder::Advance(p.reference.clone(), slot));
            orders.push(JobOrder::Pick(p.reference.clone(), p.nozzle as u8 + 1));
        }
        for p in &parts {
            orders.push(JobOrder::Place(p.reference.clone(), p.nozzle as u8 + 1));
        }
    }
    if !confirm {
        for order in &orders {
            println!("{}", order.text());
        }
        said_nothing_sent(lang);
        return Ok(());
    }
    orders_allowed(lang, &cfg)?;
    let (head_stop, feed_stop) = (StopHandle::new(), StopHandle::new());
    let mut head = head_of(lang, &cfg, &head_stop)?;
    let mut feeders = feeders_of(lang, &cfg, &feed_stop)?;
    let nozzles = head.refresh().map_err(|e| e.localized(lang))?.nozzles.len();
    feeders.refresh().map_err(|e| e.localized(lang))?;
    if nozzles < profile.nozzles {
        let row: [&str; 8] = [
            "the head has {have} nozzles and the profile {want}",
            "el cabezal tiene {have} boquillas y el perfil {want}",
            "der Kopf hat {have} Düsen und das Profil {want}",
            "la tête a {have} buses et le profil {want}",
            "la testa ha {have} ugelli e il profilo {want}",
            "ヘッドのノズルは {have} 本、プロファイルは {want} 本です",
            "机头有 {have} 个吸嘴，而配置档为 {want} 个",
            "a cabeça tem {have} bicos e o perfil {want}",
        ];
        return fail(say(
            lang,
            &row,
            &[
                ("have", nozzles.to_string()),
                ("want", profile.nozzles.to_string()),
            ],
        ));
    }
    stop_on_a_line(vec![head_stop.clone(), feed_stop.clone()]);
    let mut placed = 0usize;
    let mut failed = None;
    for order in &orders {
        if head_stop.asked() > 0 {
            failed = Some((order.reference().to_string(), stopped_word(lang)));
            break;
        }
        println!("{}", order.text());
        let done = match order {
            JobOrder::Advance(_, slot) => feeders.advance(*slot, 1),
            JobOrder::Pick(_, n) => head.pick(*n),
            JobOrder::Place(_, n) => head.place(*n),
        };
        if let Err(e) = done {
            failed = Some((order.reference().to_string(), e.localized(lang)));
            break;
        }
        if matches!(order, JobOrder::Place(..)) {
            placed += 1;
        }
    }
    // a stop that nothing has carried yet goes out now
    let _ = head.refresh();
    let _ = feeders.refresh();
    insist_on_stop(&head_stop, || {
        let _ = head.refresh();
    });
    insist_on_stop(&feed_stop, || {
        let _ = feeders.refresh();
    });
    if head_stop.asked() > 0 || feed_stop.asked() > 0 {
        println!("{}", stop_report(lang, &[&head_stop, &feed_stop]));
    }
    if failed.is_none() && head_stop.asked() > 0 {
        failed = orders
            .last()
            .map(|o| (o.reference().to_string(), stopped_word(lang)));
    }
    let ((head_a, head_m), (feed_a, feed_m)) = (head.beats(), feeders.beats());
    let row: [&str; 8] = [
        "second link: the head was asked {head_a} times ({head_m} without an answer) and the feeders {feed_a} times ({feed_m}) while orders were waited for",
        "segundo enlace: se preguntó al cabezal {head_a} veces ({head_m} sin respuesta) y a los alimentadores {feed_a} veces ({feed_m}) mientras se esperaban órdenes",
        "zweite Verbindung: der Kopf wurde {head_a}-mal gefragt ({head_m} ohne Antwort), die Feeder {feed_a}-mal ({feed_m}), während auf Befehle gewartet wurde",
        "second lien : la tête a été interrogée {head_a} fois ({head_m} sans réponse) et les chargeurs {feed_a} fois ({feed_m}) pendant l'attente des ordres",
        "secondo collegamento: la testa è stata interrogata {head_a} volte ({head_m} senza risposta) e gli alimentatori {feed_a} volte ({feed_m}) mentre si attendevano gli ordini",
        "第 2 のリンク：指令の待機中にヘッドへ {head_a} 回（無応答 {head_m} 回）、フィーダへ {feed_a} 回（無応答 {feed_m} 回）問い合わせました",
        "第二条链路：等待指令期间询问机头 {head_a} 次（{head_m} 次无应答），供料器 {feed_a} 次（{feed_m} 次）",
        "segunda ligação: perguntou-se à cabeça {head_a} vezes ({head_m} sem resposta) e aos alimentadores {feed_a} vezes ({feed_m}) enquanto se esperava por ordens",
    ];
    println!(
        "{}",
        say(
            lang,
            &row,
            &[
                ("head_a", head_a.to_string()),
                ("head_m", head_m.to_string()),
                ("feed_a", feed_a.to_string()),
                ("feed_m", feed_m.to_string()),
            ]
        )
    );
    match failed {
        None => {
            let row: [&str; 8] = [
                "{n} parts: every order of the nodes was done; no axis was moved",
                "{n} piezas: se cumplieron todas las órdenes de los nodos; no se movió ningún eje",
                "{n} Teile: alle Befehle an die Knoten wurden ausgeführt; keine Achse wurde bewegt",
                "{n} composants : tous les ordres des nœuds ont été exécutés ; aucun axe n'a bougé",
                "{n} componenti: tutti gli ordini dei nodi sono stati eseguiti; nessun asse è stato mosso",
                "{n} 個：ノードへの指令はすべて実行されました。軸は動かしていません",
                "{n} 个元件：节点指令全部执行完毕；未移动任何轴",
                "{n} componentes: todas as ordens dos nós foram cumpridas; nenhum eixo se moveu",
            ];
            println!("{}", say(lang, &row, &[("n", placed.to_string())]));
            Ok(())
        }
        Some((reference, why)) => {
            let row: [&str; 8] = [
                "stopped at {reference} after {placed} parts: {why}. Look at what the nozzles hold",
                "parado en {reference} tras {placed} piezas: {why}. Mire qué sujetan las boquillas",
                "bei {reference} nach {placed} Teilen angehalten: {why}. Prüfen Sie, was die Düsen halten",
                "arrêté à {reference} après {placed} composants : {why}. Vérifiez ce que tiennent les buses",
                "fermato a {reference} dopo {placed} componenti: {why}. Controllare cosa tengono gli ugelli",
                "{placed} 個の後、{reference} で停止しました：{why}。ノズルが保持しているものを確認してください",
                "贴装 {placed} 个后在 {reference} 处停止：{why}。请检查吸嘴上的元件",
                "parado em {reference} após {placed} componentes: {why}. Veja o que os bicos seguram",
            ];
            fail(say(
                lang,
                &row,
                &[
                    ("reference", reference),
                    ("placed", placed.to_string()),
                    ("why", why),
                ],
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::exit_code;

    #[test]
    fn an_error_about_the_data_is_not_taken_for_a_wrong_use_by_its_words() {
        assert_eq!(
            exit_code("PHOENIX-PNP-020: line 3: the table needs a column"),
            1
        );
        assert_eq!(exit_code("--out needs a value"), 2);
    }
}
