// =============================================================================
// EH3D-PHOENIX-PNP - tests/stopthreads.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! What would hold the window runs on threads of its own, so that the general stop is never waited behind it: the tools, the commands of the queue and the calls to the server. A stop
//! reaches a script on the machine of the server: nothing more is sent and the job under way is cancelled. Everything here is against the server and the machine in memory.

use eh3d_phoenix_pnp::config::MachineConfig;
use eh3d_phoenix_pnp::error::Lang;
use eh3d_phoenix_pnp::gui::app::AppState;
use eh3d_phoenix_pnp::gui::serverui::ServerUi;
use eh3d_phoenix_pnp::gui::settings::UiSettings;
use eh3d_phoenix_pnp::gui::texts::{tr, Text};
use eh3d_phoenix_pnp::gui::toolbox::Tool;
use eh3d_phoenix_pnp::gui::toolmore::server_machine_run;
use eh3d_phoenix_pnp::gui::workspace::Workspace;
use eh3d_phoenix_pnp::server::{self, dry_run, feeder_rows, placements, Remote, SimServer};
use eh3d_serverclient as sc;
use eh3d_view::server_panel::{Action, Notice};
use std::cell::Cell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn example(name: &str) -> String {
    std::fs::read_to_string(root().join("examples").join(name)).unwrap()
}

fn ready() -> Workspace {
    let mut ws = Workspace::new(Lang::En);
    ws.load_text("board.pos", &example("board.pos")).unwrap();
    ws.load_text("feeders.csv", &example("feeders.csv"))
        .unwrap();
    ws
}

fn finish(a: &mut AppState) {
    for _ in 0..600 {
        if !a.poll_background() {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("what runs on its own thread did not end");
}

fn script_state() -> AppState {
    let mut a = AppState::new(UiSettings::default());
    a.tools.tool = Tool::ServerMachine;
    a.tools.server_sim = true;
    a.tools.server_script = "list\n".to_string();
    a
}

#[test]
fn a_tool_runs_on_its_own_thread_and_gives_what_it_gives_at_once() {
    let mut at_once = AppState::new(UiSettings::default());
    at_once.tools.tool = Tool::Runout;
    at_once.tools.runout_text = example("nozzle_readings.csv");
    at_once.tools_run();
    let mut a = AppState::new(UiSettings::default());
    a.tools.tool = Tool::Runout;
    a.tools.runout_text = example("nozzle_readings.csv");
    assert!(a.tools_start());
    assert!(a.tool_running());
    // one at a time
    assert!(!a.tools_start());
    finish(&mut a);
    assert!(!a.tool_running());
    assert!(!a.tools.info.is_empty());
    assert_eq!(a.tools.info, at_once.tools.info);
    assert_eq!(a.tools.output, at_once.tools.output);
    assert_eq!(a.tools.made_by, Some(Tool::Runout));
}

#[test]
fn a_stop_reaches_the_script_under_way_even_after_a_tool_of_the_camera_ran() {
    let mut a = script_state();
    assert!(a.tools_start());
    let flag = a.tools.cancel.clone();
    a.tools.tool = Tool::Camera;
    assert!(a.tools_start());
    a.stop_nodes();
    assert!(flag.load(Ordering::SeqCst));
}

#[test]
fn while_the_nodes_are_stopped_no_script_is_started() {
    let mut a = script_state();
    a.stop_nodes();
    assert!(!a.tools_start());
    assert!(!a.tool_running());
    assert_eq!(a.tools.error, tr(Text::JobHeld, Lang::En));
}

#[test]
fn closing_the_window_stops_the_script_and_waits_for_it() {
    let mut a = script_state();
    assert!(a.tools_start());
    let flag = a.tools.cancel.clone();
    assert!(a.shutdown(Duration::from_secs(20)));
    assert!(flag.load(Ordering::SeqCst));
    assert!(!a.tool_running());
    // with nothing under way there is nothing to wait for
    assert!(a.shutdown(Duration::ZERO));
}

#[test]
fn a_script_that_was_stopped_sends_nothing() {
    let cancel = AtomicBool::new(true);
    let e = server_machine_run(&ready(), "set 3 R_0603_10k 150\n", true, Lang::En, &cancel)
        .unwrap_err();
    assert_eq!(e, tr(Text::CmdStopped, Lang::En));
}

/// A machine in memory with its feeders loaded and a request to place the board of the examples as a dry run.
fn machine() -> (Remote<SimServer>, serde_json::Value) {
    let ws = ready();
    let target = server::target_for(&MachineConfig::default(), true).unwrap();
    let sim = SimServer::new(&[target.machine.as_str()]);
    let mut r = Remote::new(sim, &target);
    let rows = feeder_rows(&ws.feeders).unwrap();
    let loaded = r
        .run_job_unless(
            "feeders",
            &server::feeders_request(&rows, true),
            100,
            &mut || {},
            &|| false,
        )
        .unwrap()
        .expect("nobody stopped it");
    assert_eq!(loaded.state, "done");
    let made = placements(&ws.parts, &rows, (0.0, 0.0)).unwrap();
    r.transport.log.clear();
    (r, dry_run(made.request))
}

fn asked(r: &Remote<SimServer>, end: &str) -> usize {
    r.transport.log.iter().filter(|l| l.ends_with(end)).count()
}

#[test]
fn a_job_that_nobody_stops_is_followed_to_its_end() {
    let (mut r, request) = machine();
    let end = r
        .run_job_unless("dry-run", &request, 100, &mut || {}, &|| false)
        .unwrap()
        .expect("nobody stopped it");
    assert_eq!(end.state, "done");
    assert_eq!(asked(&r, "/cancel"), 0);
}

#[test]
fn a_stop_that_comes_before_the_start_leaves_the_job_unstarted_and_cancels_it() {
    let (mut r, request) = machine();
    let end = r
        .run_job_unless("dry-run", &request, 100, &mut || {}, &|| true)
        .unwrap();
    assert!(end.is_none());
    assert_eq!(asked(&r, "/start"), 0);
    assert_eq!(asked(&r, "/cancel"), 1);
}

#[test]
fn a_stop_that_comes_while_the_job_runs_asks_the_server_to_cancel_it() {
    let (mut r, request) = machine();
    let waits = Cell::new(0);
    let end = r
        .run_job_unless(
            "dry-run",
            &request,
            100,
            &mut || waits.set(waits.get() + 1),
            &|| waits.get() >= 2,
        )
        .unwrap();
    assert!(end.is_none());
    assert_eq!(asked(&r, "/start"), 1);
    assert_eq!(asked(&r, "/cancel"), 1);
    // nothing is read after the cancel
    assert!(r.transport.log.last().unwrap().ends_with("/cancel"));
}

#[test]
fn a_command_of_the_queue_runs_on_its_own_thread_and_no_run_starts_meanwhile() {
    let dir = std::env::temp_dir().join(format!("phoenix_pnp_stopthreads_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut a = AppState::new(UiSettings::default());
    let q = &mut a.tools.queue;
    q.program = Some(PathBuf::from(env!("CARGO_BIN_EXE_phoenix-pnp")));
    q.file = dir.join("q.csv").display().to_string();
    q.source = root().join("examples/board.pos").display().to_string();
    q.feeders = root().join("examples/feeders.csv").display().to_string();
    q.name = "a".to_string();
    a.queue_start_add();
    assert!(a.queue_busy());
    a.queue_run();
    assert_eq!(a.tools.queue.error, tr(Text::CmdRunning, Lang::En));
    assert!(!a.tools.queue.running());
    // what is typed meanwhile stays
    a.tools.queue.boards = 7;
    finish(&mut a);
    assert!(!a.queue_busy());
    assert_eq!(a.tools.queue.rows.len(), 1, "{}", a.tools.queue.error);
    assert!(a.tools.queue.name.is_empty());
    assert_eq!(a.tools.queue.boards, 7);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_call_to_the_server_runs_on_its_own_thread() {
    let sim = sc::sim::SimServer::new();
    let mut cfg = MachineConfig::parse(
        "mode = server\nserver_address = 10.20.30.40:18200\nserver_machine = pnp-1\n",
    )
    .unwrap();
    let settings = eh3d_phoenix_pnp::gui::serverui::settings_of(&cfg).unwrap();
    let client = sc::Client::new(settings, Box::new(sim.clone()))
        .with_sleeper(Box::new(sim.sleeper()))
        .with_clock(Box::new(sim.clock()));
    let mut ui = ServerUi::with_client(&cfg, client);
    assert!(ui.start(Action::TestConnection, &mut cfg).is_none());
    assert!(ui.busy());
    assert!(ui.client().is_none());
    // a second call waits for the first
    assert!(ui.start(Action::TestConnection, &mut cfg).is_none());
    for _ in 0..600 {
        if !ui.poll() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(!ui.busy());
    assert!(ui.client().is_some());
    assert!(matches!(ui.panel.notice, Notice::Answered(_)));
}

/// The server in memory behind a link that loses the cancel of a job; the stop of the machine arrives or not.
struct CancelLost {
    inner: SimServer,
    stop_arrives: bool,
    stops: Vec<String>,
    /// The cancel that was lost, which the stop of the machine carries out.
    cancel: Option<String>,
    stopped: bool,
}

impl server::Transport for CancelLost {
    fn call(
        &mut self,
        method: &str,
        path: &str,
        body: Option<&serde_json::Value>,
    ) -> Result<(u16, serde_json::Value), String> {
        use eh3d_phoenix_pnp::server::Transport as _;
        if path.ends_with("/cancel") && !self.stopped {
            self.cancel = Some(path.to_string());
            return Err("no answer".to_string());
        }
        if path.starts_with("/api/v1/machines/") && path.ends_with("/stop") {
            self.stops.push(path.to_string());
            if !self.stop_arrives {
                return Err("no answer".to_string());
            }
            self.stopped = true;
            if let Some(cancel) = self.cancel.clone() {
                self.inner.call("POST", &cancel, None)?;
            }
            return Ok((200, serde_json::json!({"outcome": "asked"})));
        }
        self.inner.call(method, path, body)
    }
}

fn losing_the_cancel(stop_arrives: bool) -> (Remote<CancelLost>, serde_json::Value) {
    let (sim, request) = machine();
    let mut r = Remote::new(
        CancelLost {
            inner: sim.transport,
            stop_arrives,
            stops: Vec::new(),
            cancel: None,
            stopped: false,
        },
        &server::target_for(&MachineConfig::default(), true).unwrap(),
    );
    r.machine = sim.machine;
    (r, request)
}

#[test]
fn a_cancel_that_does_not_arrive_is_backed_by_the_stop_of_the_machine() {
    let (mut r, request) = losing_the_cancel(true);
    let path = format!("/api/v1/machines/{}/stop", r.machine);
    let waits = Cell::new(0);
    let end = r.run_job_unless(
        "dry-run",
        &request,
        100,
        &mut || waits.set(waits.get() + 1),
        &|| waits.get() >= 2,
    );
    assert_eq!(r.transport.stops, [path]);
    assert!(end.expect("the job was stopped").is_none());
}

#[test]
fn a_stop_that_does_not_arrive_either_asks_for_the_physical_stop() {
    let (mut r, request) = losing_the_cancel(false);
    let end = r.run_job_unless("dry-run", &request, 100, &mut || {}, &|| true);
    let why = end.expect_err("nothing was stopped");
    assert!(why.contains("use its physical stop now"), "{why}");
    assert!(why.contains("may still be running"), "{why}");
    assert!(!r.transport.stops.is_empty());
}
