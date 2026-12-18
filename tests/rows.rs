// =============================================================================
// EH3D-PHOENIX-PNP - tests/rows.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The paste of a Gerber file with the simulated dispenser, the code of a reel, the pictures and their times, the jog keys of the simulated machine, the pasting of packages, the
//! footprint of the window and the authorisation of a job against the server in memory.

use eh3d_phoenix_pnp::config::{MachineConfig, KEYS};
use eh3d_phoenix_pnp::dispenser::{csv, total_ms, DispenserProfile};
use eh3d_phoenix_pnp::feeding::from_csv as feeders_from_csv;
use eh3d_phoenix_pnp::gerberpaste;
use eh3d_phoenix_pnp::gui::app::AppState;
use eh3d_phoenix_pnp::gui::authorize::AuthPanel;
use eh3d_phoenix_pnp::gui::jog::JogPanel;
use eh3d_phoenix_pnp::gui::settings::UiSettings;
use eh3d_phoenix_pnp::jogkeys::Key;
use eh3d_phoenix_pnp::parts::parse;
use eh3d_phoenix_pnp::server::{
    feeder_rows, feeders_request, placements, Order, Remote, SimServer, Target,
};
use std::path::PathBuf;
use std::process::Command;

const PASTE: &str = "%FSLAX46Y46*%\n%MOMM*%\n%ADD10R,1.0X2.0*%\n%ADD11C,1.0*%\nD10*\nX1000000Y2000000D03*\nD11*\nX3000000Y2000000D03*\nM02*\n";

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn run(args: &[&str]) -> (i32, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_phoenix-pnp"))
        .args(args)
        .current_dir(root())
        .output()
        .unwrap();
    (
        out.status.code().unwrap(),
        format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        ),
    )
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("eh3d-pnp-rows-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn the_new_keys_are_in_the_settings_with_their_switches_off() {
    let d = MachineConfig::default();
    for key in [
        "paste_dispenser",
        "paste_dispenser_pressure_kpa",
        "paste_dispenser_time_ms",
        "paste_dispenser_ms_per_mm2",
        "camera_settle_ms",
        "camera_light_warmup_ms",
        "camera_light_stays_on",
        "jog_steps_mm",
        "server_window_authorize",
    ] {
        assert!(KEYS.contains(&key), "{key}");
    }
    assert!(!d.paste_dispenser);
    assert!(!d.server_window_authorize);
    assert!(MachineConfig::parse("jog_steps_mm = 10, 1\n").is_err());
    assert!(MachineConfig::parse("paste_dispenser_pressure_kpa = 0\n").is_err());
}

#[test]
fn the_simulated_dispenser_gives_a_pulse_for_each_opening() {
    let openings = gerberpaste::parse(PASTE, 0.12).unwrap().apertures;
    let profile = DispenserProfile {
        pressure_kpa: 90.0,
        time_ms: 100.0,
        ms_per_mm2: 10.0,
    };
    let pulses = profile.pulses(&openings);
    assert_eq!(pulses.len(), 2);
    assert_eq!((pulses[0].time_ms, pulses[1].time_ms), (120, 110));
    assert_eq!(total_ms(&pulses), 230);
    assert!(csv(&pulses).contains("simulator"));
}

#[test]
fn the_commands_of_the_paste_and_of_the_reel_code() {
    let dir = scratch("commands");
    let gerber = dir.join("paste.gbr");
    std::fs::write(&gerber, PASTE).unwrap();
    let cfg = dir.join("on.cfg");
    std::fs::write(&cfg, "paste_dispenser = yes\n").unwrap();
    let g = gerber.to_str().unwrap();
    let (code, off) = run(&["gerber-paste", g]);
    assert_eq!(code, 0, "{off}");
    assert!(off.contains("2 openings read"), "{off}");
    assert!(!off.contains("simulated dispenser"), "{off}");
    let (code, on) = run(&["gerber-paste", g, "--config", cfg.to_str().unwrap()]);
    assert_eq!(code, 0, "{on}");
    assert!(on.contains("simulated dispenser: 2 pulses"), "{on}");

    let reel = dir.join("reel.txt");
    std::fs::write(&reel, "[)>\u{1e}06\u{1d}1PRC0603\u{1d}Q4000\u{1e}\u{4}").unwrap();
    let r = reel.to_str().unwrap();
    let (code, said) = run(&["reel-code", r, "--expect", "rc0603"]);
    assert_eq!(code, 0, "{said}");
    assert!(said.contains("quantity,4000"), "{said}");
    assert_eq!(run(&["reel-code", r, "--expect", "other"]).0, 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_shots_say_when_each_picture_is_taken() {
    let (code, said) = run(&["camera-shots", "1", "0.5"]);
    assert_eq!(code, 0, "{said}");
    assert!(
        said.contains("light_on,0.000") && said.contains("picture,0.150"),
        "{said}"
    );
}

#[test]
fn the_jog_keys_move_the_simulated_head_and_the_stop_comes_first() {
    let mut jog = JogPanel::default();
    assert!(!jog.press(Key::Right, false, false), "not armed");
    assert!(!jog.arm("0.1,1,10", true), "refused while stopped");
    assert!(jog.arm("0.1,1,10", false), "{}", jog.refused);
    let start = jog.at;
    assert!(!jog.press(Key::Right, true, false), "a text box in use");
    assert!(jog.press(Key::Right, false, false), "{}", jog.refused);
    assert!((jog.at.0 - start.0 - 1.0).abs() < 1e-9);
    // past the lowest X of the profile (-50 mm): refused by the driver, never cut
    let moved = (0..100)
        .take_while(|_| jog.press(Key::Left, false, false))
        .count();
    assert!(moved < 100 && jog.at.0 >= -50.0, "{moved} {:?}", jog.at);
    assert!(!jog.refused.is_empty());
    assert!(!jog.press(Key::Left, false, true));
    assert!(!jog.armed(), "a stop disarms");

    let mut s = AppState::new(UiSettings::default());
    s.arm_jog(true);
    assert!(s.jog.armed(), "{}", s.jog.refused);
    s.stop_nodes();
    assert!(!s.jog.armed());
    s.arm_jog(true);
    assert!(!s.jog.armed(), "refused while the stop stands");
}

#[test]
fn packages_are_copied_and_pasted_in_the_window_and_undone() {
    let mut s = AppState::new(UiSettings::default());
    assert!(s.add_package("R0603"));
    s.copy_name = "R0603".into();
    let text = s.copy_package_text().unwrap();
    s.delete_package("R0603");
    s.paste_text = text;
    assert!(s.paste_packages());
    assert!(s.ws.catalog.package("R0603").is_some());
    assert!(s.ws.undo());
    assert!(s.ws.catalog.package("R0603").is_none());
    s.paste_text = "nothing like a table".into();
    assert!(!s.paste_packages());
    s.copy_name = "none".into();
    assert!(s.copy_package_text().is_none());
}

#[test]
fn the_window_reads_a_footprint_for_its_pads() {
    let mut s = AppState::new(UiSettings::default());
    s.footprint_path = root()
        .join("examples/chip_0603.kicad_mod")
        .display()
        .to_string();
    assert!(s.load_footprint());
    assert!(!s.footprint.as_ref().unwrap().pad_list.is_empty());
    s.footprint_path = "no-such-file".into();
    assert!(!s.load_footprint());
    assert!(s.footprint.is_none());
}

/// A server in memory that wants every job authorised, with one job waiting.
fn waiting() -> (Remote<SimServer>, String) {
    let target = Target::new("127.0.0.1:18200", "tok", "m1", 5.0, 50, 3).unwrap();
    let mut r = Remote::new(SimServer::new(&["m1"]), &target);
    let text = |n: &str| std::fs::read_to_string(root().join(n)).unwrap();
    let rows = feeder_rows(&feeders_from_csv(&text("examples/feeders.csv")).unwrap()).unwrap();
    let load = r.create("feeders", &feeders_request(&rows, true)).unwrap();
    r.order(&load.id, Order::Start).unwrap();
    let board = parse(&text("examples/board.pos")).unwrap();
    let request = placements(&board, &rows, (0.0, 0.0)).unwrap().request;
    let job = r.create("board", &request).unwrap();
    r.transport.require_authorization = true;
    (r, job.id)
}

#[test]
fn the_window_authorises_only_what_was_shown_and_ticked_with_the_switch_on() {
    let (mut r, id) = waiting();
    let off = MachineConfig::default();
    let on = MachineConfig {
        server_window_authorize: true,
        ..MachineConfig::default()
    };
    let mut panel = AuthPanel::default();
    panel.job_id = id.clone();
    panel.show_with(&mut r);
    assert!(panel.shown.is_some(), "{}", panel.refused);
    assert!(!panel.may_authorize(&on), "not ticked");
    panel.confirmed = true;
    assert!(!panel.may_authorize(&off), "switch off");
    panel.authorize_with(&mut r, &off);
    assert!(!r.job(&id).unwrap().authorized());
    panel.job_id = "other".into();
    assert!(!panel.may_authorize(&on), "another id was typed");
    panel.job_id = id.clone();
    panel.authorize_with(&mut r, &on);
    let job = r.job(&id).unwrap();
    assert!(job.authorized(), "{}", panel.refused);
    assert_eq!(job.state, "queued", "authorising does not start it");
    assert!(!panel.confirmed);
    // with the switch off no call to a server is started
    panel.start(&off, "en", false);
    assert!(!panel.busy());
}
