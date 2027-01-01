// =============================================================================
// EH3D-PHOENIX-PNP - tests/careful.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! What must never be guessed or left out before a board, a queue or a server is given work: the two sides, the values that differ by one letter, the slots, the names, the stop,
//! the table of feeders of the server, the queue and the stock. Everything runs against the doubles and the simulator.

use eh3d_phoenix_pnp::catalog::Catalog;
use eh3d_phoenix_pnp::config::MachineConfig;
use eh3d_phoenix_pnp::driver::{Order, Session};
use eh3d_phoenix_pnp::error::Lang;
use eh3d_phoenix_pnp::feeding::{self, assign};
use eh3d_phoenix_pnp::fidcheck::Policy as FiducialCheck;
use eh3d_phoenix_pnp::gcodedriver::{DriverProfile, Target};
use eh3d_phoenix_pnp::gcodesim::{Faults, GcodeSim, Link, SimLink};
use eh3d_phoenix_pnp::job::{Action, Job, Phase};
use eh3d_phoenix_pnp::model::Nozzle;
use eh3d_phoenix_pnp::nodelink::{LinkError, NodeLink};
use eh3d_phoenix_pnp::nodesim::{SimFeeders, SimHead};
use eh3d_phoenix_pnp::parts::{from_csv, Part, Side};
use eh3d_phoenix_pnp::pkggen::generate;
use eh3d_phoenix_pnp::planner::{plan_advanced, Options};
use eh3d_phoenix_pnp::server::feeder_rows;
use eh3d_phoenix_pnp::sim::SimOp;
use eh3d_phoenix_pnp::toolpath::{plan_job, JobOptions};
use eh3d_phoenix_pnp::vision::{measure_image, Filter, Image, VisionConfig};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::Duration;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_phoenix-pnp"))
        .current_dir(root())
        .args(args)
        .output()
        .unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("phoenix_pnp_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The example board without the part underneath.
fn top_board(dir: &Path) -> String {
    let path = dir.join("top.pos");
    let top: String = example("board.pos")
        .lines()
        .filter(|l| !l.ends_with("bottom"))
        .map(|l| format!("{l}\n"))
        .collect();
    std::fs::write(&path, top).unwrap();
    path.to_string_lossy().into_owned()
}

fn example(name: &str) -> String {
    std::fs::read_to_string(Path::new(&root()).join("examples").join(name)).unwrap()
}

#[test]
fn a_profile_whose_safe_stop_leaves_an_actuator_on_is_refused() {
    for file in ["driver_marlin.cfg", "driver_klipper.cfg"] {
        let profile = example(file);
        assert!(DriverProfile::parse(&profile).is_ok(), "{file}");
        let off = profile
            .lines()
            .find(|l| l.starts_with("safe_stop"))
            .unwrap();
        let without = profile.replacen(off, "", 1);
        assert!(DriverProfile::parse(&without).is_err(), "{file}: {off}");
    }
}

#[test]
fn a_feeder_of_one_mega_does_not_hold_a_part_of_one_milli() {
    let feeders = feeding::from_csv("id,value,package,x,y,count\nF1,1M,R,0,0,5\n").unwrap();
    let parts = from_csv("ref,val,package,x,y,rot,side\nR1,1m,R,1,1,0,top\n").unwrap();
    let picks = assign(&parts, &feeders, Some(Side::Top));
    assert!(picks.picks.is_empty());
    let parts = from_csv("ref,val,package,x,y,rot,side\nR1,1M,R,1,1,0,top\n").unwrap();
    assert_eq!(assign(&parts, &feeders, Some(Side::Top)).picks.len(), 1);
}

#[test]
fn a_board_with_two_sides_is_sent_one_side_at_a_time_and_the_bottom_is_mirrored() {
    let dir = temp("two_sides");
    let out = dir.join("o");
    let o = run(&[
        "server-request",
        "examples/board.pos",
        "examples/feeders.csv",
        "--out",
        out.to_str().unwrap(),
        "--side",
        "bottom",
        "--board-width",
        "100",
    ]);
    assert!(o.status.success(), "{}", text(&o.stderr));
    let place = std::fs::read_to_string(out.join("place.json")).unwrap();
    let place: serde_json::Value = serde_json::from_str(&place).unwrap();
    let all = place.to_string();
    assert!(all.contains("D1") && !all.contains("R1"), "{all}");
    // D1 is at 30 of a board of 100
    assert!(all.contains("70.0"), "{all}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_server_takes_the_slots_of_the_table_and_says_when_it_cannot() {
    let good =
        feeding::from_csv("id,value,package,x,y,count,slot\nF1,10k,R,0,0,5,7\nF2,100n,C,0,9,5,3\n")
            .unwrap();
    let rows = feeder_rows(&good).unwrap();
    assert_eq!(rows.iter().map(|r| r.slot).collect::<Vec<_>>(), [7, 3]);
    let dir = temp("slots");
    let feeders = dir.join("f.csv");
    std::fs::write(
        &feeders,
        "id,value,package,x,y,count,slot\nF1,10k,R_0603,-20,10,100,7\nF2,100n,C_0603,-20,20,100,7\nF3,MCU,QFN-32,-20,40,10,8\n",
    )
    .unwrap();
    let parts = top_board(&dir);
    let o = run(&[
        "server-request",
        &parts,
        feeders.to_str().unwrap(),
        "--out",
        dir.join("o").to_str().unwrap(),
    ]);
    assert!(o.status.success(), "{}", text(&o.stderr));
    assert!(
        text(&o.stderr).contains("F2: slot 7"),
        "{}",
        text(&o.stderr)
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn two_parts_that_the_server_would_read_as_one_get_two_names() {
    let long = "A".repeat(80);
    let feeders = feeding::from_csv(&format!(
        "id,value,package,x,y,count\nF1,{long}1,R,0,0,5\nF2,{long}2,R,0,9,5\n"
    ))
    .unwrap();
    let rows = feeder_rows(&feeders).unwrap();
    assert_ne!(rows[0].part, rows[1].part);
}

#[test]
fn a_dry_run_leaves_the_table_of_feeders_of_the_server_alone() {
    let dir = temp("dry");
    let o = run(&[
        "server-send",
        &top_board(&dir),
        "examples/feeders.csv",
        "--sim",
        "--dry-run",
    ]);
    let out = text(&o.stdout);
    assert!(!out.contains("slots loaded"), "{out}");
    assert!(out.contains("is left as it is"), "{out}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_board_with_two_sides_stops_server_send_until_the_side_is_said() {
    let o = run(&[
        "server-send",
        "examples/board.pos",
        "examples/feeders.csv",
        "--sim",
    ]);
    assert_eq!(o.status.code(), Some(1), "{}", text(&o.stdout));
    assert!(text(&o.stderr).contains("--side"), "{}", text(&o.stderr));
}

#[test]
fn a_queue_entry_of_the_bottom_side_needs_the_width_of_the_board() {
    let dir = temp("queue_width");
    let q = dir.join("q.csv").to_string_lossy().into_owned();
    let add = [
        "queue-add",
        q.as_str(),
        "under",
        "examples/board.pos",
        "examples/feeders.csv",
        "--side",
        "bottom",
    ];
    let o = run(&add);
    assert!(!o.status.success());
    assert!(text(&o.stderr).contains("--board-width"));
    let mut with = add.to_vec();
    with.extend(["--board-width", "100"]);
    let o = run(&with);
    assert!(o.status.success(), "{}", text(&o.stderr));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_queue_that_is_being_changed_is_not_written_by_another_command() {
    let dir = temp("queue_lock");
    let q = dir.join("q.csv").to_string_lossy().into_owned();
    let add = |name: &str| {
        run(&[
            "queue-add",
            &q,
            name,
            "examples/board.pos",
            "examples/feeders.csv",
        ])
    };
    assert!(add("a").status.success());
    let before = std::fs::read(&q).unwrap();
    std::fs::write(format!("{q}.lock"), "").unwrap();
    assert!(!add("b").status.success());
    assert!(!run(&["queue-edit", &q, "a", "skip"]).status.success());
    assert!(!run(&["queue-confirm", &q, "a"]).status.success());
    assert_eq!(std::fs::read(&q).unwrap(), before);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_panel_whose_boards_overlap_is_refused() {
    let dir = temp("overlap");
    let out = dir.join("panel.json").to_string_lossy().into_owned();
    let make = |pitch: &str| {
        run(&[
            "panelize",
            "examples/board.pos",
            "--cols",
            "2",
            "--rows",
            "1",
            "--pitch-x",
            pitch,
            "--pitch-y",
            "40",
            "--board-size",
            "50,30",
            "--out",
            &out,
        ])
    };
    let o = make("40");
    assert!(!o.status.success(), "{}", text(&o.stdout));
    let o = make("52");
    assert!(o.status.success(), "{}", text(&o.stderr));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_capacitor_is_taller_than_the_resistor_of_its_code() {
    let resistor = generate("R0603").unwrap();
    let capacitor = generate("C0603").unwrap();
    assert!(capacitor.height_mm > resistor.height_mm);
}

#[test]
fn a_part_that_the_picture_cuts_is_not_measured() {
    let cfg = VisionConfig {
        mm_per_px: 0.1,
        filter: Filter::None,
        min_area_px: 5,
        max_area_px: 100,
        ..VisionConfig::default()
    };
    let block = |x0: usize| {
        let mut img = Image::new(16, 16, 20);
        for y in 4..8 {
            for x in x0..x0 + 6 {
                img.pixels[y * 16 + x] = 230;
            }
        }
        img
    };
    assert!(measure_image(&cfg, &block(5)).is_ok());
    assert!(measure_image(&cfg, &block(0)).is_err());
    assert!(measure_image(&cfg, &block(10)).is_err());
}

#[test]
fn a_turned_strip_is_said_when_the_job_is_planned() {
    let dir = temp("strip");
    let feeders = dir.join("f.csv");
    std::fs::write(
        &feeders,
        "id,value,package,x,y,count,kind,pitch,rotation\nSTRIP9,10k,R_0603,-20,10,50,strip,4,90\nF2,100n,C_0603,-20,20,100,tape,,\nF3,MCU,QFN-32,-20,40,10,tape,,\n",
    )
    .unwrap();
    let o = run(&["simulate", &top_board(&dir), feeders.to_str().unwrap()]);
    assert!(text(&o.stderr).contains("STRIP9"), "{}", text(&o.stderr));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_driver_leaves_out_the_parts_that_are_not_to_be_mounted() {
    let o = run(&[
        "toolpath-hash",
        "examples/board_dnp.csv",
        "examples/feeders.csv",
        "examples/driver_marlin.cfg",
        "--packages",
        "examples/packages.csv",
    ]);
    let said = format!("{}{}", text(&o.stdout), text(&o.stderr));
    assert!(o.status.success(), "{said}");
    assert!(said.contains("R2") && said.contains("C2"), "{said}");
}

#[test]
fn measured_marks_are_not_used_on_the_bottom_side() {
    let dir = temp("marks");
    let marks = dir.join("m.csv");
    std::fs::write(&marks, "id,x,y\nf1,-5,-5\nf2,105,-5\n").unwrap();
    let o = run(&[
        "simulate",
        "--panel",
        "examples/panel.json",
        "--fiducials",
        marks.to_str().unwrap(),
        "--side",
        "bottom",
        "--board-width",
        "100",
        "examples/feeders.csv",
    ]);
    assert!(!o.status.success(), "{}", text(&o.stdout));
    assert!(
        text(&o.stderr).contains("PHOENIX-PNP-"),
        "{}",
        text(&o.stderr)
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn three_marks_that_do_not_fit_are_refused_unless_the_settings_say_otherwise() {
    let cfg = MachineConfig::parse("").unwrap();
    assert_eq!(cfg.fiducial_check, FiducialCheck::Refuse);
}

fn placed(cfg: &str, part: Part, tables: &str) -> (f64, f64, f64) {
    let cfg = MachineConfig::parse(cfg).unwrap();
    let parts = vec![part];
    let feeders = feeding::from_csv("id,value,package,x,y,count\nF,mcu,Q,0,0,5\n").unwrap();
    let picks = assign(&parts, &feeders, Some(Side::Bottom));
    let mut catalog = Catalog::new();
    if !tables.is_empty() {
        catalog.add_packages(tables).unwrap();
    }
    let options = Options {
        side: Side::Bottom,
        board_width_mm: Some(100.0),
        ..Options::default()
    };
    let plan = plan_advanced(&parts, &feeders, &picks, &catalog, &cfg, &options).unwrap();
    let p = &plan.plan.placements[0];
    (p.x, p.y, p.rotation)
}

fn under(rotation: f64) -> Part {
    Part {
        reference: "U1".into(),
        value: "mcu".into(),
        package: "Q".into(),
        x: 10.0,
        y: 10.0,
        rotation,
        side: Side::Bottom,
    }
}

#[test]
fn the_correction_of_a_package_turns_the_part_the_same_way_underneath() {
    // the table of parts was turned by the rule already: 30 and 10
    let (_, _, rotation) = placed("rotation = Q : 10", under(40.0), "");
    assert!((rotation - 160.0).abs() < 1e-9, "{rotation}");
}

#[test]
fn the_centre_of_the_pads_is_turned_with_the_part_underneath_too() {
    let tables = "package,origin_dx_mm,origin_dy_mm\nQ,1,0\n";
    let (x, y, _) = placed("component_origin = pads_center", under(90.0), tables);
    assert!(
        (x - 90.0).abs() < 1e-9 && (y - 11.0).abs() < 1e-9,
        "{x} {y}"
    );
}

#[test]
fn the_job_of_the_driver_corrects_the_angle_of_the_bottom_side() {
    let cfg = MachineConfig::parse("rotation = R_0603 : 10").unwrap();
    let profile = DriverProfile::parse(&example("driver_marlin.cfg")).unwrap();
    let options = JobOptions {
        side: Side::Bottom,
        board_width_mm: Some(50.0),
        origin_x_mm: 0.0,
        partial: false,
    };
    let job = plan_job(
        "ref,val,package,x,y,rot,side\nR1,10k,R_0603,10,20,0,bottom\n",
        "id,value,package,x,y,count\nF1,10k,R_0603,-20,10,5\n",
        &profile,
        &cfg,
        options,
        Lang::En,
    )
    .unwrap();
    let rotation = job.plan.placements[0].rotation;
    assert!((rotation - 190.0).abs() < 1e-9, "{rotation}");
}

#[test]
fn a_job_that_is_resumed_after_the_limit_of_faults_goes_on() {
    let cfg = MachineConfig::parse(
        "pick_retries = 0\nerror_policy = defer\nfault_window = 5\nfault_limit = 2\nfault_action = alert",
    )
    .unwrap();
    let parts = from_csv(
        "ref,val,package,x,y,rot,side\nR1,10k,R,10,10,0,top\nR2,10k,R,20,10,0,top\nR3,10k,R,30,10,0,top\nR4,10k,R,40,10,0,top\n",
    )
    .unwrap();
    let feeders = feeding::from_csv("id,value,package,x,y,count\nF1,10k,R,-20,10,20\n").unwrap();
    let picks = assign(&parts, &feeders, Some(Side::Top));
    let plan = plan_advanced(
        &parts,
        &feeders,
        &picks,
        &Catalog::new(),
        &cfg,
        &Options::default(),
    )
    .unwrap();
    let mut job = Job::new(plan, feeders, cfg).unwrap();
    job.machine_mut().force_fail(SimOp::Pick, 1);
    job.machine_mut().force_fail(SimOp::Pick, 2);
    assert!(job.run(None).is_err());
    assert_eq!(job.phase(), Phase::Stopped);
    job.resume();
    assert_eq!(job.run(None).unwrap(), Phase::Finished);
}

#[test]
fn a_stop_that_the_node_does_not_take_is_said() {
    let dir = temp("deaf");
    let head = SimHead::new(1, "t");
    let feeders = SimFeeders::new(8, Some(100), "t");
    feeders.set_delay(Duration::from_millis(400));
    let settings = dir.join("machine.cfg");
    std::fs::write(
        &settings,
        format!(
            "node_orders = on\nnode_head_address = {}\nnode_feeder_address = {}\nnode_head_token = t\nnode_feeder_token = t\nnode_order_timeout_s = 5\n",
            serve(head.clone()),
            serve(feeders.clone()),
        ),
    )
    .unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_phoenix-pnp"))
        .current_dir(root())
        .args([
            "node-job",
            "examples/board.pos",
            "examples/feeders.csv",
            "examples/driver_marlin.cfg",
            "--packages",
            "examples/packages.csv",
            "--slot",
            "F1=1",
            "--slot",
            "F2=2",
            "--slot",
            "F3=3",
            "--slot",
            "F4=4",
            "--confirm",
            "--config",
        ])
        .arg(&settings)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let start = std::time::Instant::now();
    while feeders.requests() < 2 && start.elapsed() < Duration::from_secs(30) {
        std::thread::sleep(Duration::from_millis(5));
    }
    child.stdin.take().unwrap().write_all(b"\n").unwrap();
    let o = child.wait_with_output().unwrap();
    let said = format!("{}{}", text(&o.stdout), text(&o.stderr));
    assert!(said.contains("THE STOP DID NOT ARRIVE"), "{said}");
    let _ = std::fs::remove_dir_all(dir);
}

/// A node on this computer that hears every request but the stop: the connection of a stop is closed with no answer.
fn serve<N: NodeLink + Clone + Send + 'static>(node: N) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut node = node.clone();
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stream);
                let mut first = String::new();
                if reader.read_line(&mut first).is_err() {
                    return;
                }
                let mut words = first.split(' ');
                let (method, path) = (
                    words.next().unwrap_or("").to_string(),
                    words.next().unwrap_or("").to_string(),
                );
                let mut auth = false;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).is_err() || line.trim().is_empty() {
                        break;
                    }
                    if line.to_ascii_lowercase().starts_with("authorization:") {
                        auth = line.trim().ends_with(" t");
                    }
                }
                if path.contains("stop") {
                    return;
                }
                let (status, body) = match node.call(&method, &path, auth) {
                    Ok(body) => (200, body),
                    Err(LinkError::Unauthorized) => (401, "{\"error\":\"unauthorized\"}".into()),
                    Err(LinkError::Refused { status, why }) => (
                        status,
                        format!("{{\"why\":\"{}\"}}", why.unwrap_or_default()),
                    ),
                    Err(_) => return,
                };
                let _ = write!(
                    reader.get_mut(),
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            });
        }
    });
    address
}

#[test]
fn the_readme_does_not_say_that_no_machine_is_controlled() {
    let readme = std::fs::read_to_string(root().join("README.md")).unwrap();
    assert!(!readme.contains("does not control any machine"));
    assert!(!readme.contains("It does not drive any machine"));
}

#[test]
fn a_queue_stops_before_a_board_that_the_feeders_cannot_fill() {
    let dir = temp("queue_stock");
    let q = dir.join("q.csv").to_string_lossy().into_owned();
    let feeders = dir.join("f.csv");
    // exactly one board of the top side
    std::fs::write(
        &feeders,
        "id,value,package,x,y,count\nF1,10k,R_0603,-20,10,3\nF2,100n,C_0603,-20,20,2\nF3,MCU,QFN-32,-20,40,1\n",
    )
    .unwrap();
    let cfg = dir.join("queue.cfg");
    std::fs::write(&cfg, "queue_confirm = off\n").unwrap();
    let o = run(&[
        "queue-add",
        &q,
        "two",
        "examples/board.pos",
        feeders.to_str().unwrap(),
        "--boards",
        "2",
    ]);
    assert!(o.status.success(), "{}", text(&o.stderr));
    let o = run(&["queue-run", &q, "--config", cfg.to_str().unwrap()]);
    let said = format!("{}{}", text(&o.stdout), text(&o.stderr));
    assert!(!o.status.success(), "{said}");
    assert!(said.contains("do not hold enough parts"), "{said}");
    let _ = std::fs::remove_dir_all(dir);
}

// ---- the two stops a person orders

fn homed(profile: &DriverProfile) -> Session<SimLink> {
    let sim = GcodeSim::new(profile, Faults::default(), 1);
    let mut s = Session::new(profile, SimLink::new(sim));
    s.connect().unwrap();
    s.home().unwrap();
    s
}

const FAR: Target = Target {
    x: Some(200.0),
    y: Some(100.0),
    z: Some(10.0),
    rot: None,
};

#[test]
fn a_move_that_is_queued_is_cut_by_m410() {
    let mut s = homed(&DriverProfile::default());
    s.link.exchange("G1 X200 Y0 F12000", 5.0).unwrap();
    s.link.pause(0.5);
    assert_eq!(s.link.sim.queued_moves(), 1);
    s.link.exchange("M410", 5.0).unwrap();
    assert_eq!(s.link.sim.queued_moves(), 0);
    s.link.pause(10.0);
    let x = s.link.sim.position_now().0;
    assert!(x > 50.0 && x < 150.0, "{x}");
}

#[test]
fn the_stop_button_cuts_the_move_and_then_switches_everything_off() {
    let mut s = homed(&DriverProfile::default());
    // M115, G90, G28 and the move itself: the button is pressed while the move is under way
    s.order_after(4, Order::Stop);
    let failure = s.move_to(&FAR, 12000.0).unwrap_err();
    assert!(failure.detail.contains("M410"), "{}", failure.detail);
    assert_eq!(
        s.link.sim.log[4..],
        ["M410", "M42 P5 S0", "M42 P6 S0", "M84"]
    );
    assert_eq!(s.link.sim.queued_moves(), 0);
    assert!(s.link.sim.position_now().0 < 200.0);
    assert!(!s.link.sim.needs_reset());
    assert!(s.move_to(&FAR, 12000.0).is_err());
}

#[test]
fn after_the_emergency_button_the_board_has_to_be_reset() {
    let profile = DriverProfile::default();
    let mut s = homed(&profile);
    s.order_after(4, Order::Emergency);
    let failure = s.move_to(&FAR, 12000.0).unwrap_err();
    for word in ["M112", "reset the board"] {
        assert!(failure.detail.contains(word), "{}", failure.detail);
    }
    assert!(failure.localized(Lang::Es).contains("reiniciar la placa"));
    assert_eq!(s.link.sim.log[4..], ["M112"]);
    assert!(s.link.sim.needs_reset());
    let mut again = Session::new(&profile, SimLink::new(s.link.sim.clone()));
    assert!(again.connect().is_err());
    let mut board = s.link.sim.clone();
    board.reset();
    let mut after = Session::new(&profile, SimLink::new(board));
    after.connect().unwrap();
}

#[test]
fn klipper_is_not_sent_the_quick_stop_of_marlin() {
    let text = example("driver_klipper.cfg").replace("quick_stop = none", "");
    assert_eq!(DriverProfile::parse(&text).unwrap().quick_stop, "");
    assert_eq!(DriverProfile::default().quick_stop, "M410");
    assert_eq!(DriverProfile::default().emergency_stop, "M112");
}

fn klipper() -> DriverProfile {
    DriverProfile::parse(&example("driver_klipper.cfg")).unwrap()
}

#[test]
fn on_klipper_the_stop_button_shuts_klipper_down_as_the_emergency_does() {
    let profile = klipper();
    let mut s = homed(&profile);
    s.order_after(4, Order::Stop);
    let failure = s.move_to(&FAR, 12000.0).unwrap_err();
    for word in ["M112", "restart Klipper"] {
        assert!(failure.detail.contains(word), "{}", failure.detail);
    }
    assert!(failure.localized(Lang::Es).contains("reiniciar Klipper"));
    assert!(failure.localized(Lang::Pt).contains("reinicie o Klipper"));
    assert_eq!(s.link.sim.log[4..], ["M112"]);
    assert_eq!(s.link.sim.queued_moves(), 0);
    assert!(s.link.sim.needs_reset());

    let mut s = homed(&profile);
    s.order_after(4, Order::Emergency);
    let failure = s.move_to(&FAR, 12000.0).unwrap_err();
    assert!(
        failure.detail.contains("restart Klipper"),
        "{}",
        failure.detail
    );
    assert_eq!(s.link.sim.log[4..], ["M112"]);
}

#[test]
fn a_klipper_profile_with_a_stop_line_of_its_own_keeps_it() {
    let text = example("driver_klipper.cfg").replace("quick_stop = none", "quick_stop = M400");
    let profile = DriverProfile::parse(&text).unwrap();
    let mut s = homed(&profile);
    s.order_after(4, Order::Stop);
    let failure = s.move_to(&FAR, 12000.0).unwrap_err();
    assert!(failure.detail.contains("M400"), "{}", failure.detail);
    assert_eq!(s.link.sim.log[4], "M400");
    assert!(!s.link.sim.needs_reset());
}

#[test]
fn driver_run_on_klipper_sends_m112_for_the_stop_order() {
    let dir = temp("orders_klipper");
    let board = top_board(&dir);
    let log = dir.join("klipper.csv");
    let out = run(&[
        "driver-run",
        &board,
        "examples/feeders.csv",
        "examples/driver_klipper.cfg",
        "--packages",
        "examples/packages.csv",
        "--stop-after",
        "5",
        "--log-out",
        &log.to_string_lossy(),
    ]);
    let said = text(&out.stdout) + &text(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{said}");
    assert!(said.contains("restart Klipper"), "{said}");
    let log = std::fs::read_to_string(&log).unwrap();
    assert!(log.contains("M112") && !log.contains("M410"), "{log}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn driver_run_takes_the_stop_and_the_emergency_orders() {
    let dir = temp("orders");
    let board = top_board(&dir);
    for (option, line) in [("--stop-after", "M410"), ("--emergency-after", "M112")] {
        let log = dir.join(format!("{line}.csv"));
        let out = run(&[
            "driver-run",
            &board,
            "examples/feeders.csv",
            "examples/driver_marlin.cfg",
            "--packages",
            "examples/packages.csv",
            option,
            "5",
            "--log-out",
            &log.to_string_lossy(),
        ]);
        let said = text(&out.stdout) + &text(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{said}");
        assert!(said.contains(line), "{said}");
        assert!(std::fs::read_to_string(&log).unwrap().contains(line));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- one stencil for each side

#[test]
fn each_side_has_a_stencil_file_of_its_own() {
    let dir = temp("stencil_sides");
    let features = dir.join("features.csv");
    std::fs::write(
        &features,
        "kind,id,x_mm,y_mm,w_mm,h_mm,side\npad,UP,10,5,1,1,top\npad,DOWN,30,5,1,1,bottom\n",
    )
    .unwrap();
    let out = dir.join("openings.csv");
    let done = run(&[
        "stencil-apertures",
        &features.to_string_lossy(),
        "--out",
        &out.to_string_lossy(),
    ]);
    let said = text(&done.stdout);
    assert!(said.contains("mirrored"), "{said}");
    let top = std::fs::read_to_string(dir.join("openings_top.csv")).unwrap();
    let bottom = std::fs::read_to_string(dir.join("openings_bottom.csv")).unwrap();
    assert!(top.contains("UP,") && !top.contains("DOWN,"), "{top}");
    assert!(
        bottom.contains("DOWN,") && !bottom.contains("UP,"),
        "{bottom}"
    );
    assert!(bottom.contains(",-30.0000,"), "{bottom}");
    assert!(!out.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- refusals in the language asked for

#[test]
fn the_refusals_of_the_queue_and_of_the_server_are_said_in_the_language_asked_for() {
    let dir = temp("refusals");
    let queue = dir.join("queue.csv").to_string_lossy().into_owned();
    let out = run(&[
        "queue-add",
        &queue,
        "under",
        "examples/board.pos",
        "examples/feeders.csv",
        "--side",
        "bottom",
        "--lang",
        "pt",
    ]);
    let said = text(&out.stderr) + &text(&out.stdout);
    assert!(said.contains("um trabalho da face inferior"), "{said}");
    let folder = dir.join("request").to_string_lossy().into_owned();
    let out = run(&[
        "server-request",
        "examples/board.pos",
        "examples/feeders.csv",
        "--out",
        &folder,
        "--lang",
        "es",
    ]);
    let said = text(&out.stderr) + &text(&out.stdout);
    assert!(said.contains("piezas en las dos caras"), "{said}");
    let _ = std::fs::remove_dir_all(&dir);
}

fn one_feeder_job(x: f64) -> Job {
    let cfg = MachineConfig::parse("").unwrap();
    let parts =
        from_csv("ref,val,package,x,y,rot,side\nR1,10k,R,10,10,0,top\nR2,10k,R,20,10,0,top\n")
            .unwrap();
    let feeders =
        feeding::from_csv(&format!("id,value,package,x,y,count\nF1,10k,R,{x},10,20\n")).unwrap();
    let picks = assign(&parts, &feeders, Some(Side::Top));
    let plan = plan_advanced(
        &parts,
        &feeders,
        &picks,
        &Catalog::new(),
        &cfg,
        &Options::default(),
    )
    .unwrap();
    Job::new(plan, feeders, cfg).unwrap()
}

#[test]
fn a_job_that_is_resumed_with_a_feeder_that_was_moved_says_which_one() {
    let mut first = one_feeder_job(-20.0);
    first.run(Some(1)).unwrap();
    let state = first.save_state();

    let mut same = one_feeder_job(-20.0);
    same.restore_state(&state).unwrap();
    assert!(same.moved_feeders().is_empty());

    let mut moved = one_feeder_job(-25.0);
    moved.restore_state(&state).unwrap();
    assert_eq!(moved.moved_feeders(), ["F1".to_string()]);

    // a state that did not keep the places says nothing about them
    let old = state.replace("\"feeder_places\"", "\"places_of_before\"");
    assert_ne!(old, state);
    let mut resumed = one_feeder_job(-25.0);
    resumed.restore_state(&old).unwrap();
    assert!(resumed.moved_feeders().is_empty());
}

#[test]
fn the_tip_is_changed_also_when_the_first_pick_of_a_batch_is_skipped() {
    let cfg = MachineConfig::parse("nozzles = 2").unwrap();
    let mut catalog = Catalog::new();
    catalog
        .add_packages("package,nozzle_tip\nR,N1\nC,N2\n")
        .unwrap();
    let parts = from_csv(
        "ref,val,package,x,y,rot,side\nR1,10k,R,10,10,0,top\nR2,10k,R,20,10,0,top\nC1,100n,C,10,20,0,top\nC2,100n,C,20,20,0,top\n",
    )
    .unwrap();
    let feeders =
        feeding::from_csv("id,value,package,x,y,count\nF1,10k,R,-20,10,9\nF2,100n,C,-20,20,9\n")
            .unwrap();
    let picks = assign(&parts, &feeders, Some(Side::Top));
    let plan = plan_advanced(
        &parts,
        &feeders,
        &picks,
        &catalog,
        &cfg,
        &Options::default(),
    )
    .unwrap();
    let mut job = Job::new(plan, feeders, cfg).unwrap();

    // the first part that needs the other tip, which opens a batch of two
    let first_tip = job.plan().details[0].tip.clone();
    let at = job
        .plan()
        .details
        .iter()
        .position(|d| d.tip != first_tip)
        .unwrap();
    let second_tip = job.plan().details[at].tip.clone();
    let batch_of = |job: &Job, n: usize| job.plan().plan.placements[n].batch;
    assert!(batch_of(&job, at) > batch_of(&job, at - 1));
    assert_eq!(batch_of(&job, at + 1), batch_of(&job, at));
    let nozzle = job.plan().plan.placements[at].nozzle;

    job.run(Some(2 * at)).unwrap();
    assert_eq!(job.machine().tip(), first_tip);
    job.machine_mut().regrip(nozzle, "X1");
    assert!(job.step().is_err());
    assert_eq!(job.machine().tip(), first_tip);
    job.act(Action::Skip).unwrap();
    job.step().unwrap();
    assert_eq!(job.machine().tip(), second_tip);
}

#[test]
fn server_send_says_what_goes_to_the_machine_before_it_sends() {
    let o = run(&[
        "server-send",
        "examples/board.pos",
        "examples/feeders.csv",
        "--side",
        "top",
        "--sim",
        "--dry-run",
    ]);
    let out = text(&o.stdout);
    assert!(
        out.contains("to send: 6 parts of the top side, 0 of the bottom side, 0 without a feeder"),
        "{out}{}",
        text(&o.stderr)
    );
}

#[test]
fn check_plan_and_parts_read_the_table_with_the_columns_of_the_settings() {
    let dir = temp("one_reader");
    let parts = dir.join("board.csv");
    std::fs::write(
        &parts,
        "ref,val,package,x,y,rot,side,skipme\nR1,10k,R_0603,10,10,0,top,\nR2,47k,R_0603,20,10,0,top,yes\n",
    )
    .unwrap();
    let feeders = dir.join("feeders.csv");
    std::fs::write(
        &feeders,
        "id,value,package,x,y,count\nF1,10k,R_0603,-20,10,10\n",
    )
    .unwrap();
    let cfg = dir.join("machine.cfg");
    std::fs::write(&cfg, "header_dnp = skipme\n").unwrap();
    let (p, f, c) = (
        parts.to_str().unwrap(),
        feeders.to_str().unwrap(),
        cfg.to_str().unwrap(),
    );
    let o = run(&["check", p, f, "--config", c]);
    let said = format!("{}{}", text(&o.stdout), text(&o.stderr));
    assert!(o.status.success(), "{said}");
    assert!(said.contains("R2"), "{said}");
    let plan = dir.join("plan.json");
    let o = run(&["plan", p, f, plan.to_str().unwrap(), "--config", c]);
    assert!(o.status.success(), "{}", text(&o.stderr));
    assert!(!std::fs::read_to_string(&plan).unwrap().contains("R2"));
    let o = run(&["parts", p, "--config", c]);
    assert!(o.status.success(), "{}", text(&o.stderr));
    assert!(!text(&o.stdout).contains("R2"), "{}", text(&o.stdout));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_mark_of_the_board_needs_no_feeder_in_check_and_in_stock() {
    let dir = temp("marks_need_no_feeder");
    let parts = dir.join("board.pos");
    std::fs::write(
        &parts,
        "ref,val,package,x,y,rot,side\nR1,10k,R_0603,10,10,0,top\nFID1,mark,Fiducial,1,1,0,top\n",
    )
    .unwrap();
    let feeders = dir.join("feeders.csv");
    std::fs::write(
        &feeders,
        "id,value,package,x,y,count\nF1,10k,R_0603,-20,10,10\n",
    )
    .unwrap();
    for command in ["check", "stock"] {
        let o = run(&[command, parts.to_str().unwrap(), feeders.to_str().unwrap()]);
        let said = format!("{}{}", text(&o.stdout), text(&o.stderr));
        assert!(o.status.success(), "{command}: {said}");
        assert!(said.contains("FID1"), "{command}: {said}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_feeders_of_the_controller_board_stand_side_by_side() {
    let o = run(&[
        "feeder-check",
        "examples/devboard/feeders.csv",
        "--packages",
        "examples/devboard/packages.csv",
    ]);
    let said = format!("{}{}", text(&o.stdout), text(&o.stderr));
    assert!(o.status.success(), "{said}");
    assert!(!said.contains("does not fit beside"), "{said}");
}
