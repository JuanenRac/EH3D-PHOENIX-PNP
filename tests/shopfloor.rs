// =============================================================================
// EH3D-PHOENIX-PNP - tests/shopfloor.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! What a person at the bench asks of the command line: one side of a board, why a part has no feeder, the help of one command.

use std::path::PathBuf;
use std::process::{Command, Output};

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_phoenix-pnp"))
        .args(args)
        .output()
        .expect("the program runs")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// A file in a temporary folder of this test.
fn file(name: &str, content: &str) -> (PathBuf, String) {
    let dir =
        std::env::temp_dir().join(format!("eh3d_pnp_shopfloor_{}_{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, content).unwrap();
    let shown = path.to_string_lossy().into_owned();
    (dir, shown)
}

#[test]
fn the_parts_of_one_side_are_listed() {
    let (dir, parts) = file(
        "sides.csv",
        "ref,val,package,x,y,rot,side\nR1,10k,0603,1,2,0,top\nR2,10k,0603,1,3,0,bottom\n",
    );
    let out = text(&run(&["parts", &parts, "--side", "bottom"]).stdout);
    assert!(out.contains("R2") && !out.contains("R1"), "{out}");
    let wrong = run(&["parts", &parts, "--side", "left"]);
    assert!(!wrong.status.success());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_parts_that_are_not_to_be_mounted_are_named() {
    let (dir, parts) = file(
        "dnp.csv",
        "ref,val,package,x,y,rot,side,dnp\nR1,10k,0603,1,2,0,top,\nR2,10k,0603,1,3,0,top,yes\n",
    );
    let out = run(&["parts", &parts]);
    assert!(out.status.success());
    assert!(!text(&out.stdout).contains("R2"));
    assert!(
        text(&out.stderr).contains("left out: R2"),
        "{}",
        text(&out.stderr)
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_part_with_no_feeder_is_named_with_its_value_and_package() {
    let (dir, parts) = file(
        "why.csv",
        "ref,val,package,x,y,rot,side\nU7,LM358,SOIC-8,1,2,0,top\n",
    );
    let (other, feeders) = file(
        "why_f.csv",
        "id,value,package,x,y,count\nF1,10k,0603,1,2,5\n",
    );
    let out = run(&["check", &parts, &feeders]);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        text(&out.stdout).contains("no feeder for U7 (LM358, SOIC-8)"),
        "{}",
        text(&out.stdout)
    );
    let _ = std::fs::remove_dir_all(dir);
    let _ = std::fs::remove_dir_all(other);
}

#[test]
fn check_and_plan_read_the_full_table_of_feeders() {
    let (dir, parts) = file(
        "full.csv",
        "ref,val,package,x,y,rot,side\nR1,10k,0603,1,2,0,top\n",
    );
    let head = "id,value,package,x,y,count,priority,kind,enabled,pitch\n";
    let (other, feeders) = file(
        "full_f.csv",
        &format!("{head}OFF,10k,0603,1,2,5,high,tape,no,\nLOW,10k,0603,1,2,5,low,tape,yes,\nHIGH,10k,0603,3,4,5,high,tube,yes,\n"),
    );
    assert!(run(&["check", &parts, &feeders]).status.success());
    let plan = dir.join("plan.json").to_string_lossy().into_owned();
    let out = run(&["plan", &parts, &feeders, &plan]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let written = std::fs::read_to_string(&plan).unwrap();
    assert!(written.contains("\"HIGH\""), "{written}");
    let (strips, strip) = file(
        "strip_f.csv",
        &format!("{head}S1,10k,0603,1,2,5,,strip,yes,4\n"),
    );
    assert!(run(&["check", &parts, &strip]).status.success());
    let out = run(&["plan", &parts, &strip, &plan]);
    assert!(
        text(&out.stderr).contains("use schedule"),
        "{}",
        text(&out.stderr)
    );
    for d in [dir, other, strips] {
        let _ = std::fs::remove_dir_all(d);
    }
}

#[test]
fn the_help_of_one_command_is_shown_alone() {
    for args in [["help", "feeder-refill"], ["feeder-refill", "--help"]] {
        let out = run(&args);
        assert!(out.status.success(), "{args:?}: {}", text(&out.stderr));
        let shown = text(&out.stdout);
        assert!(shown.starts_with("phoenix-pnp feeder-refill"), "{shown}");
        assert!(!shown.contains("driver-run"), "{shown}");
    }
    let shared = text(&run(&["help", "simulate"]).stdout);
    assert!(shared.contains("OPTIONS of schedule"), "{shared}");
    assert_eq!(run(&["help", "nothing-like-it"]).status.code(), Some(2));
}

#[test]
fn a_command_written_wrong_is_answered_with_the_nearest_one() {
    for (typed, meant) in [
        ("preflght", "preflight"),
        ("simulat", "simulate"),
        ("feeder-ref", "feeder-refill"),
    ] {
        let out = run(&[typed]);
        assert_eq!(out.status.code(), Some(2));
        assert!(
            text(&out.stderr).contains(&format!("did you mean {meant}?")),
            "{}",
            text(&out.stderr)
        );
    }
    assert!(!text(&run(&["zzzzzzzz"]).stderr).contains("did you mean"));
}

#[test]
fn a_feeder_with_the_value_written_another_way_is_pointed_at() {
    let (dir, parts) = file(
        "notation.csv",
        "ref,val,package,x,y,rot,side\nR1,4k7,0603,1,2,0,top\n",
    );
    let (other, feeders) = file(
        "notation_f.csv",
        "id,value,package,x,y,count\nF3,4.7k,0603,1,2,5\n",
    );
    let out = text(&run(&["check", &parts, &feeders]).stdout);
    assert!(out.contains("feeder F3 holds 4.7k"), "{out}");
    let _ = std::fs::remove_dir_all(dir);
    let _ = std::fs::remove_dir_all(other);
}

#[test]
fn board_stats_lists_the_values_written_in_two_ways() {
    let (dir, parts) = file(
        "apart.csv",
        "ref,val,package,x,y,rot,side\nR1,4k7,0603,1,2,0,top\nR2,4.7K,0603,5,2,0,top\nR3,10k,0603,9,2,0,top\n",
    );
    let out = text(&run(&["board-stats", &parts]).stdout);
    assert!(
        out.contains("more than one way in 0603: 4.7K, 4k7"),
        "{out}"
    );
    assert!(!out.contains("10k,"), "{out}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_load_sheet_counts_the_parts_of_several_boards() {
    let (dir, parts) = file(
        "run.csv",
        "ref,val,package,x,y,rot,side\nR1,10k,0603,1,2,0,top\nR2,10k,0603,3,2,0,top\n",
    );
    let (other, slots) = file("slots.csv", "id,x,y,max_width_mm\nS1,0,0,8\n");
    let sheet = dir.join("sheet.csv").to_string_lossy().into_owned();
    let feeders = dir.join("feeders.csv").to_string_lossy().into_owned();
    let out = run(&[
        "loadsheet",
        &parts,
        &slots,
        &sheet,
        "--feeders-out",
        &feeders,
        "--boards",
        "50",
    ]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(std::fs::read_to_string(&sheet)
        .unwrap()
        .contains("S1,10k,0603,100,"));
    assert!(std::fs::read_to_string(&feeders)
        .unwrap()
        .contains("S1,10k,0603,0,0,100"));
    assert!(
        !run(&["loadsheet", &parts, &slots, &sheet, "--boards", "0"])
            .status
            .success()
    );
    let _ = std::fs::remove_dir_all(dir);
    let _ = std::fs::remove_dir_all(other);
}

#[test]
fn stock_names_the_feeders_that_are_switched_off() {
    let (dir, parts) = file(
        "off.csv",
        "ref,val,package,x,y,rot,side\nR1,10k,0603,1,2,0,top\n",
    );
    let (other, feeders) = file(
        "off_f.csv",
        "id,value,package,x,y,count,enabled\nF9,10k,0603,1,2,40,no\n",
    );
    let out = run(&["stock", &parts, &feeders]);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        text(&out.stdout).contains("(switched off: F9 with 40)"),
        "{}",
        text(&out.stdout)
    );
    let _ = std::fs::remove_dir_all(dir);
    let _ = std::fs::remove_dir_all(other);
}
