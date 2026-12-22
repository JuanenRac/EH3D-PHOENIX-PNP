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
    let dir = std::env::temp_dir().join(format!(
        "eh3d_pnp_shopfloor_{}_{name}",
        std::process::id()
    ));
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
    assert!(text(&out.stderr).contains("left out: R2"), "{}", text(&out.stderr));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_part_with_no_feeder_is_named_with_its_value_and_package() {
    let (dir, parts) = file("why.csv", "ref,val,package,x,y,rot,side\nU7,LM358,SOIC-8,1,2,0,top\n");
    let (other, feeders) = file("why_f.csv", "id,value,package,x,y,count\nF1,10k,0603,1,2,5\n");
    let out = run(&["check", &parts, &feeders]);
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stdout).contains("no feeder for U7 (LM358, SOIC-8)"), "{}", text(&out.stdout));
    let _ = std::fs::remove_dir_all(dir);
    let _ = std::fs::remove_dir_all(other);
}
