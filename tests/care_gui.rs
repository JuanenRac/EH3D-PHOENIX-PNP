// =============================================================================
// EH3D-PHOENIX-PNP - tests/care_gui.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! What the window must not guess, lose or keep showing as current. The window is used without a screen.

use eh3d_phoenix_pnp::error::Lang;
use eh3d_phoenix_pnp::gui::app::AppState;
use eh3d_phoenix_pnp::gui::problems::{self, Fix};
use eh3d_phoenix_pnp::gui::settings::UiSettings;
use eh3d_phoenix_pnp::gui::toolbox::Tool;
use eh3d_phoenix_pnp::gui::toolmore::server_machine_run;
use eh3d_phoenix_pnp::gui::workspace::Workspace;
use eh3d_phoenix_pnp::parts::Side;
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
fn a_plan_that_is_saved_with_errors_says_so() {
    let mut a = state(
        "ref,val,package,x,y,rot,side\nR1,10k,R,10,10,0,top\nR2,10k,R,20,10,0,top\n",
        "id,value,package,x,y,count\nF1,10k,R,-20,10,1\n",
    );
    let out = std::env::temp_dir().join(format!("phoenix_pnp_errors_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&out);
    std::fs::create_dir_all(&out).unwrap();
    a.ui.out_dir = out.display().to_string();
    a.save_outputs().unwrap();
    let report = std::fs::read_to_string(out.join("report.txt")).unwrap();
    assert!(report.starts_with("WARNING"), "{report}");
    let _ = std::fs::remove_dir_all(&out);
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
