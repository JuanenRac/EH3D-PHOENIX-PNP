// =============================================================================
// EH3D-PHOENIX-PNP - tests/outputs.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! What the commands do with the files that are there already, what they say of what they leave out, and how they end when nobody reads them any more.

use eh3d_phoenix_pnp::error::{Code, Lang, PnpError};
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

const PARTS: &str =
    "ref,val,package,x,y,rot,side,dnp\nR1,10k,R,10,10,0,top,\nR2,10k,R,20,10,90,top,yes\n";
const FEEDERS: &str = "id,value,package,x,y,count\nF1,10k,R,-20,10,10\n";

fn program(args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_phoenix-pnp"));
    command.current_dir(env!("CARGO_MANIFEST_DIR")).args(args);
    command
}

fn run(args: &[&str]) -> Output {
    program(args).output().unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn scratch(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("phoenix_pnp_outputs_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn an_output_that_holds_something_else_is_kept_as_a_copy() {
    let dir = scratch("kept");
    let plan = dir.join("plan.json");
    std::fs::write(&plan, "the plan of somebody else").unwrap();
    let args = [
        "schedule",
        "examples/board.pos",
        "examples/feeders.csv",
        plan.to_str().unwrap(),
    ];
    let o = run(&args);
    assert!(o.status.success(), "{}", text(&o.stderr));
    assert!(
        text(&o.stdout).contains("is kept as"),
        "{}",
        text(&o.stdout)
    );
    let kept = std::fs::read_to_string(dir.join("plan.json.bak")).unwrap();
    assert_eq!(kept, "the plan of somebody else");
    // the same plan again changes nothing, so there is nothing more to keep
    let o = run(&args);
    assert!(o.status.success(), "{}", text(&o.stderr));
    assert!(!dir.join("plan.json.2.bak").exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn two_outputs_of_one_command_are_never_one_file() {
    let dir = scratch("twice");
    let out = dir.join("plan.json");
    let o = run(&[
        "schedule",
        "examples/board.pos",
        "examples/feeders.csv",
        out.to_str().unwrap(),
        "--report-text",
        out.to_str().unwrap(),
    ]);
    assert_eq!(o.status.code(), Some(1), "{}", text(&o.stderr));
    assert!(text(&o.stderr).contains("two outputs"));
    assert!(!out.exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_list_of_what_is_missing_is_written_when_the_plan_cannot_go_on() {
    let dir = scratch("missing");
    let feeders = dir.join("short.csv");
    std::fs::write(&feeders, "id,value,package,x,y,count\nF1,10k,R,-20,10,1\n").unwrap();
    let (plan, missing) = (dir.join("plan.json"), dir.join("missing.csv"));
    let o = run(&[
        "schedule",
        "examples/board.pos",
        feeders.to_str().unwrap(),
        plan.to_str().unwrap(),
        "--missing",
        missing.to_str().unwrap(),
    ]);
    assert_eq!(o.status.code(), Some(1), "{}", text(&o.stderr));
    assert!(missing.exists());
    assert!(!plan.exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_plan_with_errors_is_not_written_even_with_partial() {
    let dir = scratch("errors");
    let (parts, feeders, cfg) = (dir.join("p.csv"), dir.join("f.csv"), dir.join("m.cfg"));
    std::fs::write(&parts, PARTS).unwrap();
    std::fs::write(&feeders, FEEDERS).unwrap();
    // the part is placed beyond the travel of X: leaving parts out does not mend that
    std::fs::write(&cfg, "limit_x_max_mm = 5\n").unwrap();
    let plan = dir.join("plan.json");
    for command in ["schedule", "job-export"] {
        let o = run(&[
            command,
            parts.to_str().unwrap(),
            feeders.to_str().unwrap(),
            plan.to_str().unwrap(),
            "--config",
            cfg.to_str().unwrap(),
            "--partial",
        ]);
        assert_eq!(o.status.code(), Some(1), "{command}: {}", text(&o.stderr));
        assert!(
            text(&o.stdout).contains("error: part R1"),
            "{command}: {}",
            text(&o.stdout)
        );
        assert!(
            text(&o.stderr).contains("nothing was written"),
            "{command}: {}",
            text(&o.stderr)
        );
        assert!(!plan.exists(), "{command}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_reader_that_closes_the_output_does_not_break_the_command() {
    let mut child = program(&["simulate", "examples/board.pos", "examples/feeders.csv"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    drop(child.stdout.take());
    let o = child.wait_with_output().unwrap();
    assert!(!text(&o.stderr).contains("panicked"), "{}", text(&o.stderr));
    assert!(o.status.success(), "{}", text(&o.stderr));
}

#[test]
fn a_command_of_the_workshop_says_which_parts_are_not_to_be_mounted() {
    let dir = scratch("dnp");
    let (parts, feeders) = (dir.join("p.csv"), dir.join("f.csv"));
    std::fs::write(&parts, PARTS).unwrap();
    std::fs::write(&feeders, FEEDERS).unwrap();
    let o = run(&[
        "split-job",
        parts.to_str().unwrap(),
        feeders.to_str().unwrap(),
        "--machines",
        "1",
    ]);
    assert!(o.status.success(), "{}{}", text(&o.stdout), text(&o.stderr));
    assert!(
        text(&o.stderr).contains("not to be mounted, left out: R2"),
        "{}",
        text(&o.stderr)
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_part_of_another_size_is_told_by_equivalents() {
    let dir = scratch("size");
    let (parts, feeders, groups) = (dir.join("p.csv"), dir.join("f.csv"), dir.join("g.csv"));
    std::fs::write(
        &parts,
        "ref,val,package,x,y,rot,side\nR1,10k,0402,10,10,0,top\n",
    )
    .unwrap();
    std::fs::write(
        &feeders,
        "id,value,package,x,y,count\nF1,10k,0603,-20,10,10\n",
    )
    .unwrap();
    std::fs::write(&groups, "group,value,package\nr,10k,0402\nr,10k,0603\n").unwrap();
    let o = run(&[
        "equivalents",
        parts.to_str().unwrap(),
        feeders.to_str().unwrap(),
        groups.to_str().unwrap(),
    ]);
    assert!(
        text(&o.stderr).contains("check that it fits"),
        "{}{}",
        text(&o.stdout),
        text(&o.stderr)
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_import_that_leaves_a_feeder_out_can_be_made_to_fail() {
    let dir = scratch("openpnp");
    let machine = dir.join("machine.xml");
    // a whole feeder of a part that no file of parts names: it is left out with a warning only
    std::fs::write(
        &machine,
        "<openpnp-machine><machine><feeders><feeder name=\"F1\" part-id=\"10k\" part-count=\"5\"><location units=\"Millimeters\" x=\"1\" y=\"2\" z=\"0\" rotation=\"0\"/></feeder></feeders></machine></openpnp-machine>",
    )
    .unwrap();
    let plain = run(&["import-openpnp", "--machine", machine.to_str().unwrap()]);
    assert!(plain.status.success(), "{}", text(&plain.stderr));
    let strict = run(&[
        "import-openpnp",
        "--machine",
        machine.to_str().unwrap(),
        "--require-all",
    ]);
    assert_eq!(strict.status.code(), Some(1), "{}", text(&strict.stderr));
    assert!(
        text(&strict.stderr).contains("were not imported"),
        "{}",
        text(&strict.stderr)
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn no_message_in_spanish_or_portuguese_leaves_the_nozzle_in_english() {
    for code in Code::ALL {
        for lang in [Lang::Es, Lang::Pt] {
            let said = PnpError::new(code, "").localized(lang);
            assert!(!said.to_lowercase().contains(" nozzle "), "{said}");
        }
    }
}

#[test]
fn the_build_script_of_windows_ends_with_the_result_of_the_build() {
    let script = include_str!("../build.bat");
    assert!(script.contains("exit /b %BUILD_RC%"));
}
