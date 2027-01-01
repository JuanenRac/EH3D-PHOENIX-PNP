// =============================================================================
// EH3D-PHOENIX-PNP - src/cmd_server.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// EH3D-PHOENIX-PNP - the commands that talk to the EH3D server: server-send, server-status, server-job, server-feeders, server-process and server-calibrate.
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D). GPL-3.0-or-later.
//
// They work only with `mode = server` in the settings (or, for server-send, with --sim, which talks to a server in memory), and never move anything here: the machine is the server's.
// The token of the settings is sent to the server and never printed.

use crate::cli_args::{finish, flag, num, switch};
use crate::cmd_import::load_process;
use crate::cmd_nodes::fail;
use crate::commands::read_text;
use eh3d_phoenix_pnp::catalog::Catalog;
use eh3d_phoenix_pnp::config::MachineConfig;
use eh3d_phoenix_pnp::error::{Code, Lang, PnpError};
use eh3d_phoenix_pnp::feeding::{self, FeederSpec};
use eh3d_phoenix_pnp::msg8::{pick, say};
use eh3d_phoenix_pnp::parts::{parse_all, Part, Side};
use eh3d_phoenix_pnp::report;
use eh3d_phoenix_pnp::server::{
    self, calibrate_request, dry_run, feeder_rows, feeders_request, placements, Calibrate, JobInfo,
    Order, Remote, Target, Transport,
};
use std::thread;
use std::time::Duration;

/// The way to the server of the settings (see `server::target_for`).
/// The language and the settings of a command of the server, with the token of the server taken from the keychain of the system (one still in the
/// settings file is moved there), by the switch `server_token_keychain`.
fn language_and_config(args: &mut Vec<String>) -> Result<(Lang, MachineConfig), String> {
    let path = args
        .iter()
        .position(|a| a == "--config")
        .and_then(|i| args.get(i + 1))
        .cloned();
    let (lang, mut cfg) = crate::cmd_tools::language_and_config(args)?;
    if let Some(path) = path {
        let vault = eh3d_serverclient::program_vault();
        if let Some(w) =
            server::resolve_token(&mut cfg, std::path::Path::new(&path), vault.as_deref())
        {
            eprintln!("warning: {w}");
        }
    }
    Ok((lang, cfg))
}

fn target(cfg: &MachineConfig, sim: bool) -> Result<Target, String> {
    server::target_for(cfg, sim)
}

/// The machine of the target, in the language of the command.
fn remote(t: &Target, sim: bool, lang: Lang) -> Result<Remote<Box<dyn Transport>>, String> {
    server::connect(t, sim, lang.code())
}

/// Writes `text` to `out` when it is given (never over a file that exists), else prints it.
fn deliver(text: &str, out: Option<&str>, lang: Lang) -> Result<(), String> {
    match out {
        Some(o) => {
            report::write_new(o, text).map_err(|e| e.localized(lang))?;
            println!("written to {o}");
        }
        None => print!("{text}"),
    }
    Ok(())
}

fn pause(t: &Target, sim: bool) -> impl FnMut() {
    let ms = if sim { 0 } else { t.poll_ms };
    move || {
        if ms > 0 {
            thread::sleep(Duration::from_millis(ms));
        }
    }
}

/// The reading of a job is printed when its state changes or it gets to another tenth of the work.
fn print_progress(last: &mut Option<(String, u64)>, info: &JobInfo) {
    let key = (info.state.clone(), info.percent() / 10);
    if last.as_ref() != Some(&key) {
        println!("{}", info.line());
        *last = Some(key);
    }
}

/// The words that say which side of the board is up and where the board is.
struct BoardWords {
    side: Option<Side>,
    width: Option<f64>,
    origin_x: f64,
    catalog: Option<Catalog>,
}

/// `[--side top|bottom] [--board-width MM] [--origin-x MM] [--packages F | --catalog F]`
fn board_words(
    args: &mut Vec<String>,
    cfg: &MachineConfig,
    lang: Lang,
) -> Result<BoardWords, String> {
    let side = match flag(args, "--side")?.as_deref() {
        None => None,
        Some("top") => Some(Side::Top),
        Some("bottom") => Some(Side::Bottom),
        Some(other) => {
            return Err(say(
                lang,
                &[
                    "--side '{side}' is not top or bottom",
                    "--side '{side}' no es top ni bottom",
                    "--side '{side}' ist weder top noch bottom",
                    "--side '{side}' n'est ni top ni bottom",
                    "--side '{side}' non è né top né bottom",
                    "--side '{side}' は top でも bottom でもありません",
                    "--side '{side}' 既不是 top 也不是 bottom",
                    "--side '{side}' não é top nem bottom",
                ],
                &[("side", other.to_string())],
            ))
        }
    };
    let width = match flag(args, "--board-width")? {
        Some(v) => Some(num(&v, "--board-width")?),
        None => None,
    };
    let origin_x = match flag(args, "--origin-x")? {
        Some(v) => num(&v, "--origin-x")?,
        None => 0.0,
    };
    let mut catalog = None;
    if let Some(p) = flag(args, "--packages")? {
        catalog
            .get_or_insert_with(Catalog::new)
            .add_packages(&read_text(&p, cfg.max_file_bytes)?)
            .map_err(|e| e.localized(lang))?;
    }
    if let Some(p) = flag(args, "--catalog")? {
        catalog
            .get_or_insert_with(Catalog::new)
            .add_parts(&read_text(&p, cfg.max_file_bytes)?)
            .map_err(|e| e.localized(lang))?;
    }
    Ok(BoardWords {
        side,
        width,
        origin_x,
        catalog,
    })
}

/// The parts of the table as the job of the server places them.
fn board_of(
    words: &BoardWords,
    parts_path: &str,
    feeders: &[FeederSpec],
    cfg: &MachineConfig,
    lang: Lang,
) -> Result<Vec<Part>, String> {
    let parsed = parse_all(&read_text(parts_path, cfg.max_file_bytes)?, &cfg.profile)?;
    if !parsed.dnp.is_empty() {
        let names: Vec<&str> = parsed.dnp.iter().map(|p| p.reference.as_str()).collect();
        println!(
            "{}",
            say(
                lang,
                &[
                    "not to be mounted, left out: {names}",
                    "no se montan, quedan fuera: {names}",
                    "nicht zu bestücken, weggelassen: {names}",
                    "à ne pas monter, laissés de côté : {names}",
                    "da non montare, esclusi: {names}",
                    "実装対象外のため除外：{names}",
                    "不贴装，已排除：{names}",
                    "não são para montar, ficam de fora: {names}",
                ],
                &[("names", names.join(", "))],
            )
        );
    }
    let mut parts = parsed.parts;
    cfg.rotation_table()
        .map_err(|e| e.localized(lang))?
        .apply(&mut parts);
    let parts = server::board_parts(
        &parts,
        cfg,
        words.catalog.as_ref(),
        words.side,
        words.width,
        words.origin_x,
        lang,
    )?;
    server::refuse_turned_feeders(&parts, feeders, lang)?;
    if let Some(w) = server::slot_warning(feeders, lang) {
        eprintln!(
            "{}",
            say(
                lang,
                &[
                    "warning: {w}",
                    "aviso: {w}",
                    "Warnung: {w}",
                    "attention : {w}",
                    "avviso: {w}",
                    "警告：{w}",
                    "警告：{w}",
                    "aviso: {w}",
                ],
                &[("w", w)],
            )
        );
    }
    Ok(parts)
}

/// `server-send PARTS FEEDERS [--side top|bottom] [--board-width MM] [--origin-x MM] [--packages F | --catalog F] [--offset X,Y] [--keep-feeders] [--start] [--follow] [--timeout S] [--sim]
/// [--partial] [--dry-run [--load-feeders]]`: puts the table of feeders on the machine of the server (unless `--keep-feeders`), prepares the placements of one side as a job and, with
/// `--start` or `--follow`, starts it; `--follow` reads the job until it is over. The parts that no feeder holds are told, and with no `--partial` they stop the command. `--dry-run` asks
/// the server to go through the job without taking a part off a feeder, and leaves the table of feeders of the server as it is unless `--load-feeders` is said. `--sim` does it all against
/// a server in memory, to see what would be sent. The exit code is 1 when the job did not end `done`.
pub fn server_send(mut args: Vec<String>) -> Result<(), String> {
    let (lang, cfg) = language_and_config(&mut args)?;
    let sim = switch(&mut args, "--sim");
    let dry = switch(&mut args, "--dry-run");
    let load_in_dry = switch(&mut args, "--load-feeders");
    let keep = switch(&mut args, "--keep-feeders") || (dry && !load_in_dry);
    let words = board_words(&mut args, &cfg, lang)?;
    let follow = switch(&mut args, "--follow");
    let start = switch(&mut args, "--start") || follow;
    let partial = switch(&mut args, "--partial");
    let offset = match flag(&mut args, "--offset")? {
        Some(v) => {
            let (x, y) = v
                .split_once(',')
                .ok_or_else(|| format!("--offset {v} is not X,Y"))?;
            (num(x, "--offset X")?, num(y, "--offset Y")?)
        }
        None => (0.0, 0.0),
    };
    let timeout = match flag(&mut args, "--timeout")? {
        Some(v) => {
            let s = num(&v, "--timeout")?;
            if !(1.0..=86_400.0).contains(&s) {
                return Err(format!("--timeout {v} is not from 1 to 86400 seconds"));
            }
            s
        }
        None => 3600.0,
    };
    finish(&args, 2)?;
    let (parts_path, feeders_path) = match (args.first(), args.get(1)) {
        (Some(a), Some(b)) => (a.clone(), b.clone()),
        _ => return Err("server-send needs a table of parts and a table of feeders".into()),
    };
    let t = target(&cfg, sim)?;
    let feeders = feeding::from_csv_with(
        &read_text(&feeders_path, cfg.max_file_bytes)?,
        cfg.tray_fill,
    )
    .map_err(|e| e.localized(cfg.language))?;
    let parts = board_of(&words, &parts_path, &feeders, &cfg, lang)?;
    let rows = feeder_rows(&feeders)?;
    let mut made = placements(&parts, &rows, offset)?;
    if dry {
        made.request = dry_run(made.request);
    }
    if !made.unmatched.is_empty() {
        let list = made.unmatched.join(", ");
        if !partial {
            return Err(format!(
                "{} parts have no feeder that holds their value and package ({list}); use --partial to send the others",
                made.unmatched.len()
            ));
        }
        println!("left out, no feeder holds them: {list}");
    }
    if made.count == 0 {
        return Err("no part is left to send".into());
    }
    // what goes to the machine is shown before anything is asked of the server
    let bottom = parts
        .iter()
        .filter(|p| p.side == Side::Bottom && !made.unmatched.contains(&p.reference))
        .count();
    let slots: Vec<String> = rows
        .iter()
        .map(|r| format!("{}={}", r.slot, r.id))
        .collect();
    println!(
        "{}",
        say(
            lang,
            &[
                "to send: {top} parts of the top side, {bottom} of the bottom side, {none} without a feeder; slots: {slots}",
                "a enviar: {top} piezas de la cara superior, {bottom} de la inferior, {none} sin alimentador; ranuras: {slots}",
                "zu senden: {top} Bauteile der Oberseite, {bottom} der Unterseite, {none} ohne Feeder; Plätze: {slots}",
                "à envoyer : {top} composants de la face de dessus, {bottom} de dessous, {none} sans distributeur ; emplacements : {slots}",
                "da inviare: {top} componenti del lato superiore, {bottom} di quello inferiore, {none} senza alimentatore; posizioni: {slots}",
                "送信内容：上面 {top} 個、下面 {bottom} 個、フィーダーなし {none} 個。スロット：{slots}",
                "待发送：顶面 {top} 个，底面 {bottom} 个，无供料器 {none} 个；料位：{slots}",
                "a enviar: {top} componentes da face superior, {bottom} da inferior, {none} sem alimentador; posições: {slots}",
            ],
            &[
                ("top", made.count.saturating_sub(bottom).to_string()),
                ("bottom", bottom.to_string()),
                ("none", made.unmatched.len().to_string()),
                ("slots", slots.join(", ")),
            ],
        )
    );
    let max_polls = ((timeout * 1000.0 / t.poll_ms.max(1) as f64) as u32).max(2);
    let mut r = remote(&t, sim, lang)?;
    let mut wait = pause(&t, sim);
    if !keep {
        let load = r.create("feeders", &feeders_request(&rows, true))?;
        r.order(&load.id, Order::Start)?;
        let done = r.follow(&load.id, max_polls, &mut |_| {}, &mut wait)?;
        if done.state != "done" {
            return Err(format!(
                "the table of feeders was not taken: {}",
                done.line()
            ));
        }
        println!("feeders: {} slots loaded on {}", rows.len(), t.machine);
    } else if dry {
        println!(
            "{}",
            pick(
                lang,
                &[
                    "dry run: the table of feeders of the server is left as it is",
                    "ensayo: la tabla de alimentadores del servidor se queda como está",
                    "Probelauf: die Feedertabelle des Servers bleibt unverändert",
                    "essai à blanc : le tableau des distributeurs du serveur reste tel quel",
                    "prova a vuoto: la tabella degli alimentatori del server resta com'è",
                    "ドライラン：サーバーのフィーダー表は変更しません",
                    "试运行：服务器的供料器表保持不变",
                    "ensaio: a tabela de alimentadores do servidor fica como está",
                ],
            )
        );
    }
    let name = std::path::Path::new(&parts_path)
        .file_stem()
        .map_or_else(|| "board".to_string(), |s| s.to_string_lossy().into_owned());
    let job = r.create(&name, &made.request)?;
    let hash_line = job.authorization_text(r.lang);
    println!(
        "job {} prepared: {} placements on {}{}",
        job.id,
        made.count,
        t.machine,
        if dry {
            " (dry run: no part is taken off a feeder)"
        } else {
            ""
        }
    );
    println!("{hash_line}");
    if !start {
        println!(
            "it waits, queued, until it is started (server-job {} --start)",
            job.id
        );
        return Ok(());
    }
    r.order(&job.id, Order::Start)?;
    if !follow {
        println!("job {} started", job.id);
        return Ok(());
    }
    let mut last = None;
    let end = r.follow(
        &job.id,
        max_polls,
        &mut |i| print_progress(&mut last, i),
        &mut wait,
    )?;
    if end.state == "done" {
        Ok(())
    } else if end.finished() {
        fail(format!("the job did not end done: {}", end.line()))
    } else {
        fail(format!(
            "the job did not end done: {}\n{}",
            end.line(),
            r.still_running(&job.id)
        ))
    }
}

/// `server-request PARTS FEEDERS --out DIR [--offset X,Y] [--partial]`: writes the two requests that `server-send` would make, `feeders.json` and `place.json`, in the folder `DIR` (made if it is not
/// there; a file that exists is never written over), for other programs that talk to the server. Nothing is sent and no server is needed.
pub fn server_request(mut args: Vec<String>) -> Result<(), String> {
    let (lang, cfg) = language_and_config(&mut args)?;
    let partial = switch(&mut args, "--partial");
    let offset = match flag(&mut args, "--offset")? {
        Some(v) => {
            let (x, y) = v
                .split_once(',')
                .ok_or_else(|| format!("--offset {v} is not X,Y"))?;
            (num(x, "--offset X")?, num(y, "--offset Y")?)
        }
        None => (0.0, 0.0),
    };
    let words = board_words(&mut args, &cfg, lang)?;
    let dir = flag(&mut args, "--out")?.ok_or("server-request needs --out DIR")?;
    finish(&args, 2)?;
    let [parts_path, feeders_path] = args.as_slice() else {
        return Err("server-request needs a table of parts and a table of feeders".into());
    };
    let feeders =
        feeding::from_csv_with(&read_text(feeders_path, cfg.max_file_bytes)?, cfg.tray_fill)
            .map_err(|e| e.localized(lang))?;
    let parts = board_of(&words, parts_path, &feeders, &cfg, lang)?;
    let rows = feeder_rows(&feeders)?;
    let made = placements(&parts, &rows, offset)?;
    if !made.unmatched.is_empty() && !partial {
        return Err(format!(
            "{} parts have no feeder that holds their value and package ({}); use --partial to leave them out",
            made.unmatched.len(),
            made.unmatched.join(", ")
        ));
    }
    if made.count == 0 {
        return Err("no part is left to send".into());
    }
    let pretty = |v: &serde_json::Value| {
        serde_json::to_string_pretty(v)
            .map(|t| {
                t + "
"
            })
            .map_err(|e| e.to_string())
    };
    let (f, p) = (
        std::path::Path::new(&dir).join("feeders.json"),
        std::path::Path::new(&dir).join("place.json"),
    );
    if f.exists() || p.exists() {
        return Err(PnpError::new(Code::ReportExists, dir.as_str()).localized(lang));
    }
    std::fs::create_dir_all(&dir).map_err(|e| format!("{dir}: {e}"))?;
    report::write_new(
        &f.to_string_lossy(),
        &pretty(&feeders_request(&rows, true))?,
    )
    .map_err(|e| e.localized(lang))?;
    report::write_new(&p.to_string_lossy(), &pretty(&made.request)?)
        .map_err(|e| e.localized(lang))?;
    println!(
        "{} feeders and {} placements written to {dir}",
        rows.len(),
        made.count
    );
    Ok(())
}

/// `server-discover [--sim]`: looks for servers on the local network and prints the `host:port` of each that answers. It asks nothing of the network unless `server_mdns = on` is in the
/// settings, and it needs a build with the feature `mdns`; `--sim` answers with a server in memory so that the rest can be tried without a network.
pub fn server_discover(mut args: Vec<String>) -> Result<(), String> {
    let (_, cfg) = language_and_config(&mut args)?;
    let sim = switch(&mut args, "--sim");
    finish(&args, 0)?;
    let found = server::discover(&cfg, sim)?;
    if found.is_empty() {
        println!("no server answered");
    }
    for address in &found {
        println!("{address}");
    }
    Ok(())
}

/// `server-status [JOB]`: the machine of the settings (its state and the feeders the server holds) or, with a job id, how that job goes.
pub fn server_status(mut args: Vec<String>) -> Result<(), String> {
    let (lang, cfg) = language_and_config(&mut args)?;
    finish(&args, 1)?;
    let t = target(&cfg, false)?;
    let mut r = remote(&t, false, lang)?;
    if let Some(id) = args.first() {
        let job = r.job(id)?;
        println!("{}", job.line());
        println!("{}", job.authorization_text(r.lang));
        return Ok(());
    }
    let m = r.machine()?;
    println!(
        "{}: {} ({}), {} feeders",
        m.id,
        m.state,
        m.plugin,
        m.feeders.len()
    );
    for (slot, part, count) in &m.feeders {
        println!("  slot {slot}: {part}, {count} left");
    }
    Ok(())
}

/// `server-job ID --authorize HASH | --start [--hash HASH] | --pause | --resume | --cancel`: tells a job of the server what to do and prints how it stands. `--authorize` takes the hash of
/// the server that `server-status ID` shows (never the one of `toolpath-hash`): the job is asked for again and nothing is authorised when it is no longer that one. `--start --hash`
/// names the hash with the start.
pub fn server_job(mut args: Vec<String>) -> Result<(), String> {
    let (lang, cfg) = language_and_config(&mut args)?;
    let authorize = flag(&mut args, "--authorize")?;
    let named = flag(&mut args, "--hash")?;
    let mut orders = Vec::new();
    for (word, order) in [
        ("--start", Order::Start),
        ("--pause", Order::Pause),
        ("--resume", Order::Resume),
        ("--cancel", Order::Cancel),
    ] {
        if switch(&mut args, word) {
            orders.push(order);
        }
    }
    finish(&args, 1)?;
    let id = args.first().ok_or("server-job needs the id of a job")?;
    let order = match (authorize.is_some(), orders.as_slice()) {
        (true, []) => None,
        (false, [order]) => Some(*order),
        _ => {
            return Err(
                "say one of --authorize HASH, --start, --pause, --resume or --cancel".into(),
            )
        }
    };
    if named.is_some() && order != Some(Order::Start) {
        return Err("--hash goes with --start".into());
    }
    let t = target(&cfg, false)?;
    let mut r = remote(&t, false, lang)?;
    let job = match order {
        None => r.authorize(id, authorize.as_deref().unwrap_or(""))?,
        Some(Order::Start) => r.start(id, named.as_deref())?,
        Some(other) => r.order(id, other)?,
    };
    let job = match order {
        Some(Order::Pause) => settled(&mut r, job, "paused", &mut pause(&t, false))?,
        Some(Order::Cancel) => settled(&mut r, job, "cancelled", &mut pause(&t, false))?,
        _ => job,
    };
    println!("{}", job.line());
    if order.is_none() {
        println!("{}", job.authorization_text(r.lang));
    }
    Ok(())
}

/// The job once it is in the state that an order asked for; the command fails when it does not get there.
fn settled<T: eh3d_phoenix_pnp::server::Transport>(
    r: &mut eh3d_phoenix_pnp::server::Remote<T>,
    first: JobInfo,
    wanted: &str,
    wait: &mut dyn FnMut(),
) -> Result<JobInfo, String> {
    let job = r.settle(first, wanted, SETTLE_POLLS, wait)?;
    if job.state == wanted {
        Ok(job)
    } else {
        fail(format!(
            "the job is not {wanted}: {}\n{}",
            job.line(),
            r.still_running(&job.id)
        ))
    }
}

/// How many times a job is asked for after an order to pause or cancel it.
const SETTLE_POLLS: u32 = 20;

/// A whole number from the text of a word of a command.
fn whole(text: &str, what: &str, hi: u64) -> Result<u64, String> {
    text.trim()
        .parse::<u64>()
        .ok()
        .filter(|n| *n <= hi)
        .ok_or_else(|| format!("{what} '{text}' is not a whole number from 0 to {hi}"))
}

/// `server-feeders [list | set SLOT PART COUNT | clear SLOT] [--sim] [--out F]`: the feeders that the machine of the server holds, with where each is picked from and its calibration (`list`, the
/// default), a slot declared or refilled at once with no job (`set`) or a slot emptied (`clear`); `set` and `clear` print the table after the change. `--out` writes the table as a CSV, never over
/// a file that exists. A machine that is running a job refuses a change. The exit code is 1 when a feeder holds no parts.
pub fn server_feeders(mut args: Vec<String>) -> Result<(), String> {
    let (lang, cfg) = language_and_config(&mut args)?;
    let sim = switch(&mut args, "--sim");
    let out = flag(&mut args, "--out")?;
    finish(&args, 4)?;
    let t = target(&cfg, sim)?;
    let mut r = remote(&t, sim, lang)?;
    let word = args.first().cloned().unwrap_or_else(|| "list".to_string());
    let table = match (word.as_str(), args.len()) {
        ("list", 0 | 1) => r.feeders_table()?,
        ("set", 4) => {
            let slot = whole(&args[1], "the slot", u64::from(u32::MAX))? as u32;
            let count = whole(&args[3], "the count", u64::MAX)?;
            r.set_feeder(slot, &args[2], count)?
        }
        ("clear", 2) => {
            let slot = whole(&args[1], "the slot", u64::from(u32::MAX))? as u32;
            r.clear_feeder(slot)?
        }
        ("list" | "set" | "clear", _) => {
            return Err("server-feeders: list, set SLOT PART COUNT or clear SLOT".into())
        }
        (other, _) => return Err(format!("{other}: say list, set or clear")),
    };
    match out.as_deref() {
        Some(_) => deliver(&table.csv(), out.as_deref(), lang)?,
        None => print!("{}", table.text()),
    }
    match table.empty_count() {
        0 => Ok(()),
        n => fail(format!("{n} feeders hold no parts")),
    }
}

/// `server-process [list] | push PROCESS [--state FILE] [--name TEXT] [--job TEXT] [--id ID --revision N] | pull ID --out FILE [--state-out FILE] [--sim]`: the processes of boards that the
/// server keeps, so that several programs see the same phases. `push` keeps a preset or a process file, with the saved state of `--state`, as a new process or, with `--id` and the
/// revision that was read, over that one; `pull` writes the process and its state to new files. Nothing is moved by any of them.
pub fn server_process(mut args: Vec<String>) -> Result<(), String> {
    let (lang, cfg) = language_and_config(&mut args)?;
    let sim = switch(&mut args, "--sim");
    let state = flag(&mut args, "--state")?;
    let name = flag(&mut args, "--name")?;
    let job = flag(&mut args, "--job")?;
    let id = flag(&mut args, "--id")?;
    let revision = match flag(&mut args, "--revision")? {
        Some(v) => Some(whole(&v, "the revision", u64::MAX)?),
        None => None,
    };
    let out = flag(&mut args, "--out")?;
    let state_out = flag(&mut args, "--state-out")?;
    finish(&args, 2)?;
    let pushing =
        state.is_some() || name.is_some() || job.is_some() || id.is_some() || revision.is_some();
    let pulling = out.is_some() || state_out.is_some();
    let t = target(&cfg, sim)?;
    let mut r = remote(&t, sim, lang)?;
    let word = args.first().cloned().unwrap_or_else(|| "list".to_string());
    match (word.as_str(), args.len()) {
        ("list", 0 | 1) if !pushing && !pulling => {
            for p in r.processes()? {
                println!("{}", p.line());
            }
        }
        ("push", 2) if !pulling => {
            let source = &args[1];
            let mut process = load_process(source, cfg.max_file_bytes, lang)?;
            if let Some(path) = &state {
                process.resume(&read_text(path, cfg.max_file_bytes)?)?;
            }
            let name = name.unwrap_or_else(|| {
                std::path::Path::new(source)
                    .file_stem()
                    .map_or_else(|| source.clone(), |s| s.to_string_lossy().into_owned())
            });
            let kept = match (&id, revision) {
                (Some(id), Some(revision)) => {
                    r.change_process(id, revision, &name, job.as_deref(), &process)?
                }
                (None, None) => r.add_process(&name, job.as_deref(), &process)?,
                _ => return Err("server-process push: --id and --revision go together".into()),
            };
            println!("{}", kept.line());
        }
        ("pull", 2) if !pushing => {
            let out = out.ok_or("server-process pull needs --out FILE")?;
            let kept = r.process(&args[1])?;
            deliver(&kept.process.to_text(), Some(&out), lang)?;
            if let Some(path) = state_out {
                deliver(&kept.process.state_text(), Some(&path), lang)?;
            }
            println!("{}", kept.line());
        }
        _ => {
            return Err("server-process: list, push PROCESS or pull ID --out FILE".into());
        }
    }
    Ok(())
}

/// `server-calibrate feeder|nozzle|camera TARGET [--offset X,Y] [--timeout S] [--sim]`: makes a calibration job on the machine of the server, starts it and follows it to its end. The target of a
/// feeder is its slot; the one of a nozzle or a camera is a name. The offset (up to 5 mm on each axis, 0 when it is not given) is the one the command brings: the machine of the server measures
/// nothing today. For a feeder the table is printed after the job, so that the calibration can be read. The exit code is 1 when the job did not end `done`.
pub fn server_calibrate(mut args: Vec<String>) -> Result<(), String> {
    let (lang, cfg) = language_and_config(&mut args)?;
    let sim = switch(&mut args, "--sim");
    let offset = match flag(&mut args, "--offset")? {
        Some(v) => {
            let (x, y) = v
                .split_once(',')
                .ok_or_else(|| format!("--offset {v} is not X,Y"))?;
            (num(x, "--offset X")?, num(y, "--offset Y")?)
        }
        None => (0.0, 0.0),
    };
    let timeout = match flag(&mut args, "--timeout")? {
        Some(v) => {
            let s = num(&v, "--timeout")?;
            if !(1.0..=86_400.0).contains(&s) {
                return Err(format!("--timeout {v} is not from 1 to 86400 seconds"));
            }
            s
        }
        None => 60.0,
    };
    finish(&args, 2)?;
    let [what, target_word] = args.as_slice() else {
        return Err("server-calibrate needs feeder, nozzle or camera and a target".into());
    };
    let what =
        Calibrate::parse(what).ok_or_else(|| format!("{what} is not feeder, nozzle or camera"))?;
    let request = calibrate_request(what, target_word, offset)?;
    let t = target(&cfg, sim)?;
    let max_polls = ((timeout * 1000.0 / t.poll_ms.max(1) as f64) as u32).max(2);
    let mut r = remote(&t, sim, lang)?;
    let mut wait = pause(&t, sim);
    let job = r.create(&format!("calibrate-{}", what.word()), &request)?;
    r.order(&job.id, Order::Start)?;
    let mut last = None;
    let end = r.follow(
        &job.id,
        max_polls,
        &mut |i| print_progress(&mut last, i),
        &mut wait,
    )?;
    if what == Calibrate::Feeder && end.state == "done" {
        print!("{}", r.feeders_table()?.text());
    }
    if end.state == "done" {
        Ok(())
    } else {
        fail(format!("the calibration did not end done: {}", end.line()))
    }
}
