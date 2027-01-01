// =============================================================================
// EH3D-PHOENIX-PNP - tests/care_gui.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! What the window must not guess, lose or keep showing as current. The window is used without a screen.

use eh3d_phoenix_pnp::config::MachineConfig;
use eh3d_phoenix_pnp::error::Lang;
use eh3d_phoenix_pnp::gui::app::AppState;
use eh3d_phoenix_pnp::gui::problems::{self, Fix};
use eh3d_phoenix_pnp::gui::serverui::{station_key_notice, status_machine_words};
use eh3d_phoenix_pnp::gui::settings::{load_from, save_to, UiSettings};
use eh3d_phoenix_pnp::gui::toolbox::{Tool, Toolbox};
use eh3d_phoenix_pnp::gui::toolmore::server_machine_run;
use eh3d_phoenix_pnp::gui::workspace::Workspace;
use eh3d_phoenix_pnp::parts::Side;
use eh3d_phoenix_pnp::server::Mode;
use std::sync::atomic::AtomicBool;

const PARTS: &str = "ref,val,package,x,y,rot,side\nR1,10k,R,10,10,0,top\nR2,10k,R,20,10,90,top\nD1,LED,L,30,10,0,bottom\n";
const FEEDERS: &str = "id,value,package,x,y,count\nF1,10k,R,-20,10,10\nF2,LED,L,-20,20,10\n";

fn state(parts: &str, feeders: &str) -> AppState {
    let mut a = AppState::new(UiSettings::default());
    let files = [
        ("p.csv".to_string(), parts.to_string()),
        ("f.csv".to_string(), feeders.to_string()),
    ];
    assert_eq!(a.load_sample(&files), 2);
    a
}

fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("phoenix_pnp_keep_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn a_file_with_the_name_of_a_side_file_is_not_written_over_when_settings_are_saved() {
    let dir = scratch("side");
    let cfg = dir.join("window.cfg");
    let mine = dir.join("window.tmp");
    std::fs::write(&mine, "mine").unwrap();
    assert!(save_to(&cfg, &UiSettings::default()));
    assert_eq!(std::fs::read_to_string(&mine).unwrap(), "mine");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_unsaved_tables_are_copied_apart_after_the_minutes_and_the_copy_goes_with_them() {
    let dir = scratch("autosave");
    let mut a = state(PARTS, FEEDERS);
    a.keep_recovery_in(&dir);
    let copy = a.recovery_folder().unwrap().join("feeders_edited.csv");
    assert!(a.set_feeder_count("F1", 7));
    a.autosave_tick(0.0);
    a.autosave_tick(299.0);
    assert!(!copy.exists());
    a.autosave_tick(300.0);
    let text = std::fs::read_to_string(&copy).unwrap();
    assert_eq!(Some(&text), a.ws.edited_files().first().map(|f| &f.1));
    // giving the changes up takes the second order, and the copy goes with them
    assert!(!a.may_discard("quit"));
    assert!(copy.exists());
    assert!(a.may_discard("quit"));
    assert!(!copy.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_copy_of_an_earlier_run_is_said_and_never_touched() {
    let dir = scratch("leftover");
    let old = dir.join("run-1-1");
    std::fs::create_dir_all(&old).unwrap();
    std::fs::write(old.join("feeders_edited.csv"), "from before").unwrap();
    let mut a = state(PARTS, FEEDERS);
    a.keep_recovery_in(&dir);
    assert_ne!(a.recovery_folder(), Some(old.as_path()));
    assert!(a.set_feeder_count("F1", 7));
    a.autosave_tick(0.0);
    a.autosave_tick(301.0);
    assert!(a.may_discard("quit") || a.may_discard("quit"));
    assert_eq!(
        std::fs::read_to_string(old.join("feeders_edited.csv")).unwrap(),
        "from before"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_copy_of_an_earlier_run_is_recovered_or_put_aside_and_never_removed() {
    let dir = scratch("offer");
    let copies = dir.join("recovery");
    let mut first = state(PARTS, FEEDERS);
    assert!(first.set_feeder_count("F1", 7));
    let tables = first.ws.edited_files();
    for run in ["run-1-1", "run-2-1"] {
        std::fs::create_dir_all(copies.join(run)).unwrap();
        std::fs::write(copies.join(run).join(tables[0].0), &tables[0].1).unwrap();
    }
    let mut a = state(PARTS, FEEDERS);
    a.keep_recovery_in(&copies);
    // the newest is asked about first
    assert_eq!(a.recovery_offer(), Some(copies.join("run-2-1").as_path()));
    a.discard_copy();
    let aside = dir.join("recovery-discarded").join("run-2-1");
    assert_eq!(
        std::fs::read_to_string(aside.join(tables[0].0)).unwrap(),
        tables[0].1
    );
    assert_eq!(a.recovery_offer(), Some(copies.join("run-1-1").as_path()));
    assert!(!a.has_unsaved());
    a.recover_copy();
    assert!(a.recovery_offer().is_none());
    assert!(a.has_unsaved());
    assert_eq!(a.ws.edited_files()[0], tables[0]);
    // the recovered copy is the one of this run now: it stays while the tables are not saved
    assert_eq!(a.recovery_folder(), Some(copies.join("run-1-1").as_path()));
    a.autosave_tick(0.0);
    assert!(copies.join("run-1-1").join(tables[0].0).is_file());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_copy_is_recovered_over_tables_that_are_not_saved_at_the_second_order() {
    let dir = scratch("over");
    let mut first = state(PARTS, FEEDERS);
    assert!(first.set_feeder_count("F1", 7));
    let tables = first.ws.edited_files();
    let old = dir.join("run-1-1");
    std::fs::create_dir_all(&old).unwrap();
    std::fs::write(old.join(tables[0].0), &tables[0].1).unwrap();
    let mut a = state(PARTS, FEEDERS);
    a.keep_recovery_in(&dir);
    assert!(a.set_feeder_count("F1", 3));
    // refused once: nothing is loaded and the copy is still asked about
    a.recover_copy();
    assert_eq!(a.ws.feeders[0].base.count, 3);
    assert_eq!(a.recovery_offer(), Some(old.as_path()));
    a.recover_copy();
    assert_eq!(a.ws.feeders[0].base.count, 7);
    assert!(a.has_unsaved());
    assert!(a.recovery_offer().is_none());
    assert_eq!(a.recovery_folder(), Some(old.as_path()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_copy_of_a_window_that_is_open_is_not_offered_to_another() {
    let dir = scratch("live");
    let mut first = state(PARTS, FEEDERS);
    first.keep_recovery_in(&dir);
    assert!(first.set_feeder_count("F1", 7));
    first.autosave_tick(0.0);
    first.autosave_tick(301.0);
    let copy = first.recovery_folder().unwrap().to_path_buf();
    let mut second = state(PARTS, FEEDERS);
    second.keep_recovery_in(&dir);
    assert_ne!(second.recovery_folder(), Some(copy.as_path()));
    assert!(second.recovery_offer().is_none());
    // the first window ends without saving
    drop(first);
    second.keep_recovery_in(&dir);
    assert_eq!(second.recovery_offer(), Some(copy.as_path()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_lock_that_a_dead_process_left_does_not_stop_the_recovery_and_one_window_takes_a_copy() {
    let dir = scratch("stale");
    let mut source = state(PARTS, FEEDERS);
    assert!(source.set_feeder_count("F1", 7));
    let tables = source.ws.edited_files();
    let old = dir.join("run-1-1");
    std::fs::create_dir_all(&old).unwrap();
    std::fs::write(old.join(tables[0].0), &tables[0].1).unwrap();
    // nobody holds this file any more
    std::fs::write(dir.join("run-1-1.lock"), "").unwrap();
    let mut a = state(PARTS, FEEDERS);
    let mut b = state(PARTS, FEEDERS);
    a.keep_recovery_in(&dir);
    b.keep_recovery_in(&dir);
    assert_eq!(b.recovery_offer(), Some(old.as_path()));
    a.recover_copy();
    assert!(a.has_unsaved());
    // asked before the first took it: the second neither loads it nor moves it
    b.recover_copy();
    assert!(b.recovery_offer().is_none() && !b.has_unsaved());
    b.keep_recovery_in(&dir);
    assert!(b.recovery_offer().is_none());
    assert!(old.join(tables[0].0).is_file());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn zero_minutes_keep_no_copy() {
    let dir = scratch("off");
    let mut a = state(PARTS, FEEDERS);
    a.ui.autosave_minutes = 0;
    a.keep_recovery_in(&dir);
    assert!(a.set_feeder_count("F1", 7));
    a.autosave_tick(0.0);
    a.autosave_tick(10_000.0);
    assert!(!a.recovery_folder().unwrap().exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_width_of_the_board_is_never_guessed_from_the_parts() {
    let mut a = state(PARTS, FEEDERS);
    a.ws.options.side = Side::Bottom;
    assert!(a.ws.make_plan().is_err());
    a.ws.options.board_width_mm = Some(100.0);
    assert!(a.ws.make_plan().is_ok());
}

#[test]
fn a_count_that_is_corrected_in_the_window_is_saved() {
    let mut a = state(PARTS, FEEDERS);
    assert!(a.set_feeder_count("F1", 7));
    assert!(!a.ws.edited_files().is_empty());
}

#[test]
fn a_fix_that_raises_a_feeder_is_saved() {
    let mut ws = Workspace::new(Lang::En);
    ws.load_text("parts.csv", PARTS).unwrap();
    ws.load_text("feeders.csv", FEEDERS).unwrap();
    let fix = Fix::RaiseFeeder {
        id: "F1".to_string(),
        missing: 3,
    };
    assert!(problems::apply(&mut ws, &fix));
    assert!(!ws.edited_files().is_empty());
}

#[test]
fn settings_that_cannot_read_the_parts_are_not_taken_by_halves() {
    let mut ws = Workspace::new(Lang::En);
    ws.load_text("parts.csv", PARTS).unwrap();
    let before = ws.cfg.clone();
    let bad = "x_speed_mm_s = 77\nmax_parts = 1\n";
    assert!(ws.load_text("machine.cfg", bad).is_err());
    assert!(ws.cfg == before);
}

#[test]
fn a_result_of_a_tool_is_not_kept_as_current_when_the_data_change() {
    let mut a = state(PARTS, FEEDERS);
    a.tools.made_by = Some(Tool::Queue);
    a.tools.info = "the result".to_string();
    assert!(a.set_feeder_count("F1", 7));
    assert!(a.tools.made_by.is_none());
    assert_ne!(a.tools.info, "the result");
}

#[test]
fn what_the_server_already_did_is_told_when_a_later_line_fails() {
    let ws = Workspace::new(Lang::En);
    let why = server_machine_run(
        &ws,
        "set 1 R10k 5\nnot-a-command",
        true,
        Lang::En,
        &AtomicBool::new(false),
    )
    .unwrap_err();
    assert!(why.contains("line 2"), "{why}");
    assert!(!why.starts_with("line 2"), "{why}");
}

#[test]
fn a_plan_with_errors_is_not_saved() {
    let mut a = state(
        "ref,val,package,x,y,rot,side\nR1,10k,R,10,10,0,top\nR2,10k,R,20,10,0,top\n",
        "id,value,package,x,y,count\nF1,10k,R,-20,10,1\n",
    );
    let out = std::env::temp_dir().join(format!("phoenix_pnp_errors_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&out);
    a.ui.out_dir = out.display().to_string();
    let why = a.save_outputs().unwrap_err();
    assert!(why.contains("nothing was saved"), "{why}");
    // the errors are listed, and not even the folder is made
    assert!(a.log.entries().iter().any(|e| e.text.contains("F1")));
    assert!(!out.exists());
}

#[test]
fn a_plan_of_another_program_is_copied_before_it_is_replaced() {
    let mut a = state(PARTS, FEEDERS);
    let out = std::env::temp_dir().join(format!("phoenix_pnp_foreign_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&out);
    std::fs::create_dir_all(&out).unwrap();
    std::fs::write(out.join("plan.json"), "the plan of somebody else").unwrap();
    a.ui.out_dir = out.display().to_string();
    a.save_outputs().unwrap();
    a.save_outputs().unwrap();
    let kept = std::fs::read_to_string(out.join("plan.json.bak")).unwrap();
    assert_eq!(kept, "the plan of somebody else");
    assert!(!out.join("plan.json.2.bak").exists());
    let _ = std::fs::remove_dir_all(&out);
}

#[test]
fn changes_that_are_not_saved_take_a_second_order_to_be_thrown_away() {
    let mut a = state(PARTS, FEEDERS);
    assert!(a.set_feeder_count("F1", 7));
    let other = [
        ("p.csv".to_string(), PARTS.to_string()),
        ("f.csv".to_string(), FEEDERS.to_string()),
    ];
    assert_eq!(a.load_sample(&other), 0);
    assert_eq!(a.ws.feeders[0].base.count, 7);
    assert_eq!(a.load_sample(&other), 2);
    assert_eq!(a.ws.feeders[0].base.count, 10);
}

#[test]
fn another_table_of_feeders_does_not_forget_the_edited_packages() {
    let mut a = state(PARTS, FEEDERS);
    assert!(a.add_package("R"));
    a.ws.load_text("feeders.csv", FEEDERS).unwrap();
    assert!(a
        .ws
        .edited_files()
        .iter()
        .any(|(name, _)| *name == "packages_edited.csv"));
}

#[test]
fn a_station_key_that_is_typed_is_said_not_to_be_kept() {
    assert!(station_key_notice("", "eh3dst_abc", Lang::En).is_some());
    assert!(station_key_notice("eh3dst_abc", "eh3dst_abc", Lang::En).is_none());
    assert!(station_key_notice("eh3dst_abc", "", Lang::En).is_none());
}

#[test]
fn window_settings_that_cannot_be_read_are_set_aside_and_not_written_over() {
    let dir = std::env::temp_dir().join(format!("phoenix_pnp_window_cfg_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("window.cfg");
    std::fs::write(&path, [0xff, 0xfe, 0x00, 0xff]).unwrap();
    assert!(!save_to(&path, &UiSettings::default()));
    assert_eq!(std::fs::read(&path).unwrap(), [0xff, 0xfe, 0x00, 0xff]);
    let (_, aside) = load_from(&path);
    assert_eq!(
        std::fs::read(aside.unwrap()).unwrap(),
        [0xff, 0xfe, 0x00, 0xff]
    );
    assert!(save_to(&path, &UiSettings::default()));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_camera_fit_that_is_far_off_is_not_applied() {
    let mut cfg = MachineConfig::default();
    let mut tools = Toolbox::new(&cfg);
    tools.tool = Tool::Camera;
    tools.camera_text = "px,py,x_mm,y_mm\n-110,-80,-2,-1.6\n110,-80,2.4,-1.6\n110,80,2.4,1.6\n-110,80,-2,1.6\n0,0,1.5,1.0\n".to_string();
    let before = cfg.clone();
    assert!(!tools.apply(&mut cfg, Lang::En));
    assert!(cfg == before);
}

#[test]
fn nothing_is_written_when_one_of_the_files_cannot_be_read() {
    let mut a = state(PARTS, FEEDERS);
    let out = std::env::temp_dir().join(format!("phoenix_pnp_held_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&out);
    std::fs::create_dir_all(out.join("report.txt")).unwrap();
    std::fs::write(out.join("plan.json"), "the plan before").unwrap();
    a.ui.out_dir = out.display().to_string();
    let why = a.save_outputs().unwrap_err();
    assert!(why.contains("report.txt"), "{why}");
    assert_eq!(
        std::fs::read_to_string(out.join("plan.json")).unwrap(),
        "the plan before"
    );
    let _ = std::fs::remove_dir_all(&out);
}

#[test]
fn the_status_bar_says_when_the_server_tools_act_on_a_machine() {
    let local = status_machine_words(Mode::Local, Lang::En);
    let server = status_machine_words(Mode::Server, Lang::En);
    assert!(local.contains("Simulator only"), "{local}");
    assert!(server.contains("machine of the server"), "{server}");
}

#[test]
fn an_angle_field_of_the_window_does_not_change_what_it_only_shows() {
    // what the field does is tried where it is drawn (`gui::window`, feature `gui`); here: the three kinds of feeder use that one field
    let window = include_str!("../src/gui/window.rs");
    assert!(window.matches("angle_field(ui, ").count() >= 3);
    let fields: Vec<usize> = window
        .match_indices(".range(0.0..=360.0)")
        .map(|(at, _)| at)
        .collect();
    assert!(!fields.is_empty());
    for at in fields {
        let after: String = window[at..].chars().take(120).collect();
        assert!(after.contains("clamp_existing_to_range(false)"), "{after}");
    }
    assert!(!window.contains(".range(0.0..=359"));
}

#[test]
fn the_window_refuses_measured_marks_for_the_bottom_side() {
    let examples = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples");
    let mut ws = Workspace::new(Lang::En);
    ws.load_path(&examples.join("panel.json")).unwrap();
    ws.load_path(&examples.join("feeders.csv")).unwrap();
    ws.set_measured(vec![
        ("f1".to_string(), -5.0, -5.0),
        ("f2".to_string(), 105.0, -5.0),
    ])
    .unwrap();
    assert!(ws.fit.is_some(), "{:?}", ws.fit_error);
    ws.options.side = Side::Bottom;
    ws.options.board_width_mm = Some(100.0);
    let e = ws.make_plan().map(|_| ()).unwrap_err();
    assert_eq!(e.code, eh3d_phoenix_pnp::error::Code::FiducialBad);
}

#[test]
fn the_window_mirrors_the_bottom_side_about_the_width_that_was_given() {
    // two parts underneath at unequal margins: a width guessed from the parts would not give these places
    let parts = "ref,val,package,x,y,rot,side\nD1,LED,L,30,10,0,bottom\nD2,LED,L,90,10,0,bottom\n";
    let mut a = state(parts, FEEDERS);
    a.ws.options.side = Side::Bottom;
    a.ws.options.board_width_mm = Some(100.0);
    let places = |a: &AppState| -> Vec<(String, f64)> {
        let planned = a.ws.make_plan().unwrap();
        let mut out: Vec<(String, f64)> = planned
            .plan
            .plan
            .placements
            .iter()
            .map(|p| (p.reference.clone(), p.x))
            .collect();
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    };
    assert_eq!(
        places(&a),
        [("D1".to_string(), 70.0), ("D2".to_string(), 10.0)]
    );
    // leaving a part of the end out does not move the other one
    a.ws.excluded.insert("D2".to_string());
    assert_eq!(places(&a), [("D1".to_string(), 70.0)]);
}
