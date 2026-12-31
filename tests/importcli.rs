// =============================================================================
// EH3D-PHOENIX-PNP - tests/importcli.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The commands of the import and of the guided work as a person runs them with the example files: import-openpnp, assist, align-iterate, vacuum-calibrate and test-board-gen.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_phoenix-pnp"))
        .args(args)
        .current_dir(root())
        .output()
        .unwrap()
}

fn out(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn err(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

fn temp(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("phoenix_pnp_import_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn p(path: &Path) -> &str {
    path.to_str().unwrap()
}

#[test]
fn import_openpnp_writes_the_three_tables_and_the_program_plans_with_them() {
    let dir = temp("openpnp");
    let o = run(&[
        "import-openpnp",
        "--machine",
        "examples/openpnp_machine.xml",
        "--packages",
        "examples/openpnp_package.xml",
        "--parts",
        "examples/openpnp_parts.xml",
        "--out-dir",
        p(&dir),
    ]);
    assert!(o.status.success(), "{}{}", out(&o), err(&o));
    let text = out(&o);
    assert!(
        text.contains("4 packages, 4 parts and 4 feeders read; 0 errors, 3 warnings"),
        "{text}"
    );
    assert!(text.contains("warning: machine line"), "{text}");
    for f in ["packages.csv", "catalog.csv", "feeders.csv"] {
        assert!(dir.join(f).is_file(), "{f}");
    }
    let o = run(&[
        "plan",
        "examples/board.pos",
        p(&dir.join("feeders.csv")),
        p(&dir.join("plan.json")),
        "--partial",
    ]);
    assert!(o.status.success(), "{}{}", out(&o), err(&o));
    // the tables are never written over
    let o = run(&[
        "import-openpnp",
        "--packages",
        "examples/openpnp_package.xml",
        "--out-dir",
        p(&dir),
    ]);
    assert_eq!(o.status.code(), Some(1));
    // the files that were read are as they were
    assert_eq!(
        std::fs::read_to_string(root().join("examples/openpnp_parts.xml")).unwrap(),
        include_str!("../examples/openpnp_parts.xml")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn import_openpnp_says_in_the_language_asked_what_it_could_not_read_and_exits_with_two() {
    let dir = temp("bad");
    let bad = dir.join("parts.xml");
    std::fs::write(&bad, "<openpnp-parts>\n<part id=\"a\" package-id=\"P\" height=\"1\" height-units=\"Cubits\"/>\n</openpnp-parts>").unwrap();
    let o = run(&["import-openpnp", "--parts", p(&bad), "--lang", "de"]);
    assert_eq!(o.status.code(), Some(1));
    let text = out(&o);
    assert!(
        text.contains("Zeile 2") && text.contains("Cubits") && text.contains("Fehler"),
        "{text}"
    );
    let o = run(&["import-openpnp"]);
    assert_eq!(o.status.code(), Some(2));
    let o = run(&["import-openpnp", "--parts", "examples/nothing.xml"]);
    assert_eq!(o.status.code(), Some(1));
    // a document with entities is refused, not expanded
    let bomb = dir.join("bomb.xml");
    std::fs::write(&bomb, "<!DOCTYPE x [<!ENTITY a \"aaaa\">]><openpnp-parts/>").unwrap();
    let o = run(&["import-openpnp", "--parts", p(&bomb)]);
    assert_eq!(o.status.code(), Some(1));
    assert!(out(&o).contains("document type"), "{}", out(&o));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn assist_walks_the_board_with_the_answers_of_a_file_and_writes_the_checklist() {
    let dir = temp("assist");
    let list = dir.join("list.csv");
    let o = run(&[
        "assist",
        "examples/board.pos",
        "--feeders",
        "examples/feeders.csv",
        "--answers",
        "examples/assist_answers.txt",
        "--out",
        p(&list),
    ]);
    assert!(o.status.success(), "{}{}", out(&o), err(&o));
    let text = out(&o);
    assert!(text.contains("[0/7] C1: 100n (C_0603), from F2 at X -20 Y 20, to X 10 Y 30, turned 0 degrees, top side"), "{text}");
    assert!(
        text.contains("R3 left for later")
            && text
                .contains("every part has been gone through: 7 placed, 0 left for later, 7 in all"),
        "{text}"
    );
    let csv = std::fs::read_to_string(&list).unwrap();
    assert_eq!(csv.lines().count(), 8);
    assert!(csv.lines().skip(1).all(|l| l.ends_with(",placed")), "{csv}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn assist_with_a_wrong_reference_does_not_move_and_exits_with_two_when_parts_are_left() {
    let dir = temp("assist_wrong");
    let ans = dir.join("a.txt");
    std::fs::write(&ans, "R1\nC1\nback\nquit\n").unwrap();
    let o = run(&[
        "assist",
        "examples/board.pos",
        "--answers",
        p(&ans),
        "--lang",
        "es",
    ]);
    assert_eq!(o.status.code(), Some(1), "{}", out(&o));
    let text = out(&o);
    assert!(
        text.contains("'R1' no es la pieza que toca ahora; la pieza es C1"),
        "{text}"
    );
    assert!(
        text.contains("C1 vuelve a estar por colocar") && text.contains("detenido"),
        "{text}"
    );
    assert!(err(&o).contains("7 parts are not placed"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn assist_reads_the_answers_from_the_keyboard_when_there_is_no_file_and_can_resume() {
    let dir = temp("assist_stdin");
    let list = dir.join("list.csv");
    let mut child = Command::new(env!("CARGO_BIN_EXE_phoenix-pnp"))
        .args([
            "assist",
            "examples/board.pos",
            "--order",
            "reference",
            "--out",
            p(&list),
        ])
        .current_dir(root())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    {
        use std::io::Write;
        let stdin = child.stdin.as_mut().unwrap();
        stdin.write_all(b"C1\nC2\nquit\n").unwrap();
    }
    let o = child.wait_with_output().unwrap();
    assert_eq!(o.status.code(), Some(1));
    let csv = std::fs::read_to_string(&list).unwrap();
    assert!(csv.contains("C1,placed\nC2,placed\nR1,pending"), "{csv}");
    let ans = dir.join("a.txt");
    std::fs::write(&ans, "R1\nR2\nR3\nU1\nD1\n").unwrap();
    let o = run(&[
        "assist",
        "examples/board.pos",
        "--order",
        "reference",
        "--resume",
        p(&list),
        "--answers",
        p(&ans),
    ]);
    assert!(o.status.success(), "{}{}", out(&o), err(&o));
    assert!(out(&o).contains("2 parts taken from"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn align_iterate_aligns_a_made_up_camera_and_fails_when_it_cannot() {
    let o = run(&["align-iterate", "--iterations", "8"]);
    assert!(o.status.success(), "{}{}", out(&o), err(&o));
    assert!(out(&o).contains("aligned:") && out(&o).contains("evidence=simulator"));
    let o = run(&["align-iterate", "--error", "50,0"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(err(&o).contains("not_converged"));
    let o = run(&["align-iterate", "--blind", "1"]);
    assert!(err(&o).contains("unreadable"));
    let o = run(&["align-iterate", "--gain", "7"]);
    assert_eq!(o.status.code(), Some(1));
    let o = run(&["align-iterate", "--iterations", "8", "--lang", "ja"]);
    assert!(out(&o).contains("確認"));
}

#[test]
fn align_iterate_takes_its_figures_from_the_settings_and_the_options_win() {
    let dir = temp("align");
    let cfg = dir.join("m.cfg");
    std::fs::write(&cfg, "lml_max_step_mm = 0.05\nlml_max_iterations = 2\n").unwrap();
    let o = run(&["align-iterate", "--config", p(&cfg)]);
    assert_eq!(o.status.code(), Some(1));
    assert!(err(&o).contains("not_converged"));
    let o = run(&[
        "align-iterate",
        "--config",
        p(&cfg),
        "--max-step",
        "2",
        "--iterations",
        "8",
    ]);
    assert!(o.status.success(), "{}{}", out(&o), err(&o));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn vacuum_calibrate_prints_the_lines_for_the_settings_and_fails_on_an_overlap() {
    let o = run(&["vacuum-calibrate", "examples/vacuum_readings.csv"]);
    assert!(o.status.success(), "{}{}", out(&o), err(&o));
    assert!(
        out(&o).contains("vacuum_pick_min_kpa = 47.18")
            && out(&o).contains("vacuum_release_max_kpa = 22.73")
    );
    let dir = temp("vacuum");
    let bad = dir.join("r.csv");
    std::fs::write(&bad, "state,kpa\nfree,30\nheld,20\n").unwrap();
    let o = run(&["vacuum-calibrate", p(&bad), "--lang", "it"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(out(&o).contains("si sovrappongono"), "{}", out(&o));
    let report = dir.join("report.txt");
    let o = run(&[
        "vacuum-calibrate",
        "examples/vacuum_readings.csv",
        "--out",
        p(&report),
    ]);
    assert!(o.status.success());
    assert!(std::fs::read_to_string(&report)
        .unwrap()
        .contains("vacuum_pick_min_kpa"));
    let o = run(&[
        "vacuum-calibrate",
        "examples/vacuum_readings.csv",
        "--out",
        p(&report),
    ]);
    assert_eq!(
        o.status.code(),
        Some(1),
        "an output that exists is not written over"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_board_gen_writes_a_board_the_other_commands_read() {
    let dir = temp("board");
    let (parts, feeders) = (dir.join("parts.csv"), dir.join("feeders.csv"));
    let o = run(&[
        "test-board-gen",
        "mixed",
        p(&parts),
        p(&feeders),
        "--seed",
        "3",
        "--count",
        "120",
    ]);
    assert!(o.status.success(), "{}{}", out(&o), err(&o));
    assert!(out(&o).contains("mixed board: 120 parts"));
    let o = run(&["check", p(&parts), p(&feeders)]);
    assert!(o.status.success(), "{}{}", out(&o), err(&o));
    let o = run(&[
        "plan",
        p(&parts),
        p(&feeders),
        p(&dir.join("plan.json")),
        "--nozzles",
        "2",
    ]);
    assert!(o.status.success(), "{}{}", out(&o), err(&o));
    // the same seed, the same bytes
    let (parts2, feeders2) = (dir.join("parts2.csv"), dir.join("feeders2.csv"));
    run(&[
        "test-board-gen",
        "mixed",
        p(&parts2),
        p(&feeders2),
        "--seed",
        "3",
        "--count",
        "120",
    ]);
    assert_eq!(
        std::fs::read(&parts).unwrap(),
        std::fs::read(&parts2).unwrap()
    );
    assert_eq!(
        std::fs::read(&feeders).unwrap(),
        std::fs::read(&feeders2).unwrap()
    );
    let o = run(&["test-board-gen", "mixed", p(&parts), p(&feeders)]);
    assert_eq!(
        o.status.code(),
        Some(1),
        "a file that exists is not written over"
    );
    let o = run(&[
        "test-board-gen",
        "round",
        p(&dir.join("x")),
        p(&dir.join("y")),
    ]);
    assert_eq!(o.status.code(), Some(1));
    let o = run(&["test-board-gen", "grid", "--print", "--count", "3"]);
    assert!(
        o.status.success() && out(&o).contains("R1,10k,R_0402"),
        "{}",
        out(&o)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_board_gen_writes_fine_boards_and_a_panel_of_two_designs_that_composes() {
    let dir = temp("panelboard");
    let (parts, feeders) = (dir.join("first.csv"), dir.join("feeders.csv"));
    let (spec, second) = (dir.join("panel.json"), dir.join("second.csv"));
    let o = run(&[
        "test-board-gen",
        "fine",
        p(&parts),
        p(&feeders),
        "--count",
        "20",
        "--panel",
        p(&spec),
        "--parts-b",
        p(&second),
    ]);
    assert!(o.status.success(), "{}{}", out(&o), err(&o));
    assert!(
        out(&o).contains("2 designs of 20 and 15 parts"),
        "{}",
        out(&o)
    );
    let first = std::fs::read_to_string(&parts).unwrap();
    assert!(first.contains("LQFP-48"), "{first}");
    let composition = std::fs::read_to_string(&spec).unwrap();
    assert!(
        composition.contains("\"variant\": \"lite\""),
        "{composition}"
    );
    let panel = dir.join("out.json");
    let o = run(&["panel-compose", p(&spec), "--out", p(&panel)]);
    assert!(o.status.success(), "{}{}", out(&o), err(&o));
    let o = run(&["preflight", "--panel", p(&panel), p(&feeders)]);
    assert!(o.status.success(), "{}{}", out(&o), err(&o));
    // nothing is written over, and the two options go together
    let o = run(&[
        "test-board-gen",
        "fine",
        p(&parts),
        p(&feeders),
        "--panel",
        p(&spec),
        "--parts-b",
        p(&second),
    ]);
    assert_eq!(o.status.code(), Some(1));
    let o = run(&[
        "test-board-gen",
        "fine",
        p(&dir.join("x")),
        p(&dir.join("y")),
        "--panel",
        p(&dir.join("z")),
    ]);
    assert_eq!(o.status.code(), Some(1));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn every_new_command_without_its_files_answers_with_an_error_line() {
    for cmd in [
        "import-openpnp",
        "assist",
        "align-iterate",
        "vacuum-calibrate",
        "test-board-gen",
    ] {
        let o = run(&[
            cmd,
            "nothing.txt",
            "nothing2.txt",
            "nothing3.txt",
            "nothing4.txt",
            "--bogus",
        ]);
        assert_eq!(o.status.code(), Some(2), "{cmd}");
        assert!(
            !err(&o).contains("panicked") && !err(&o).is_empty(),
            "{cmd}"
        );
    }
}

#[test]
fn what_is_learned_of_the_pick_of_a_feeder_moves_its_pick() {
    let dir = temp("pick");
    let file = |name: &str, text: &str| {
        let path = dir.join(name);
        std::fs::write(&path, text).unwrap();
        path
    };
    let parts = file(
        "parts.csv",
        "ref,val,package,x,y,rot,side\nR1,10k,R_0402,10,10,0,top\n",
    );
    let feeders = file(
        "feeders.csv",
        "id,value,package,x,y,count\nF1,10k,R_0402,-20,10,5\n",
    );
    let readings = file(
        "readings.csv",
        "feeder,dx_mm,dy_mm\nF1,0.3,0.1\nF1,0.3,0.1\nF1,0.3,0.1\nF1,0.3,0.1\nF1,0.3,0.1\n",
    );
    let config = file("machine.cfg", "place_learn = on\nplace_learn_apply = on\n");
    let state = dir.join("picks.json");
    let o = run(&[
        "place-learn",
        p(&readings),
        "--state",
        p(&state),
        "--feeders",
        "--config",
        p(&config),
    ]);
    assert!(o.status.success(), "{}{}", out(&o), err(&o));
    let (plain, moved) = (dir.join("plain.json"), dir.join("moved.json"));
    let o = run(&["job-export", p(&parts), p(&feeders), p(&plain)]);
    assert!(o.status.success(), "{}{}", out(&o), err(&o));
    let o = run(&[
        "job-export",
        p(&parts),
        p(&feeders),
        p(&moved),
        "--pick-offsets",
        p(&state),
        "--config",
        p(&config),
    ]);
    assert!(o.status.success(), "{}{}", out(&o), err(&o));
    let plain = std::fs::read_to_string(&plain).unwrap();
    let moved = std::fs::read_to_string(&moved).unwrap();
    assert!(moved.contains("-19.7"), "{moved}");
    assert!(!plain.contains("-19.7"), "{plain}");
    // off by default
    let o = run(&[
        "job-export",
        p(&parts),
        p(&feeders),
        p(&dir.join("no.json")),
        "--pick-offsets",
        p(&state),
    ]);
    assert!(!o.status.success());
    let o = run(&["vision-test", "--loose", "2", "--seed", "4"]);
    assert!(out(&o).contains("loose parts"), "{}{}", out(&o), err(&o));
    let profiles = file(
        "profiles.csv",
        "package,value,key,setting\nP,,threshold,90\n",
    );
    let o = run(&["vision-test", "--profiles", p(&profiles), "--package", "P"]);
    assert!(out(&o).contains("threshold 90"), "{}{}", out(&o), err(&o));
    let pipeline = file("vision.cfg", "vision = pipeline\n");
    let o = run(&[
        "simulate",
        p(&parts),
        p(&feeders),
        "--config",
        p(&pipeline),
        "--vision-profiles",
        p(&profiles),
    ]);
    assert!(o.status.success(), "{}{}", out(&o), err(&o));
    let o = run(&[
        "simulate",
        p(&parts),
        p(&feeders),
        "--vision-profiles",
        p(&profiles),
    ]);
    assert!(!o.status.success());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_big_part_the_holes_of_a_tape_and_a_changer_are_read_from_made_up_pictures() {
    let o = run(&[
        "vision-test",
        "--composite",
        "--part",
        "20x10",
        "--dx",
        "0.3",
        "--turn",
        "2",
    ]);
    assert!(o.status.success(), "{}{}", out(&o), err(&o));
    assert!(out(&o).contains("simulated pictures joined"), "{}", out(&o));
    // without a margin a part that is off the axis is not seen whole
    let o = run(&[
        "vision-test",
        "--composite",
        "--part",
        "20x10",
        "--dx",
        "2",
        "--margin",
        "0",
    ]);
    assert_eq!(o.status.code(), Some(1), "{}{}", out(&o), err(&o));
    let o = run(&["vision-test", "--tape-holes", "6"]);
    assert!(o.status.success(), "{}{}", out(&o), err(&o));
    assert!(out(&o).contains("6 seen, pitch 4.000 mm"), "{}", out(&o));
    let o = run(&["vision-test", "--tape-holes", "6", "--lang", "es"]);
    assert!(out(&o).contains("6 agujeros"), "{}{}", out(&o), err(&o));
    let o = run(&["vision-test", "--changer", "1011"]);
    assert!(o.status.success(), "{}{}", out(&o), err(&o));
    assert!(out(&o).contains("read 1011"), "{}", out(&o));
    let o = run(&["vision-test", "--changer", "000"]);
    assert!(out(&o).contains("read 000"), "{}{}", out(&o), err(&o));
    for wrong in [
        &["vision-test", "--changer", "12"][..],
        &["vision-test", "--changer", "1", "--dx", "1"],
        &["vision-test", "--tape-holes", "1"],
        &["vision-test", "--tape-holes", "20", "--pitch", "40"],
        &["vision-test", "--pitch", "4"],
        &["vision-test", "--margin", "1"],
        &["vision-test", "--composite", "--loose", "2"],
        &["vision-test", "--composite", "--margin", "11"],
    ] {
        let o = run(wrong);
        assert!(!o.status.success(), "{wrong:?}: {}", out(&o));
    }
}

#[test]
fn the_offsets_of_the_pick_reach_check_plan_and_the_job_of_the_driver() {
    let dir = temp("pickjob");
    let file = |name: &str, text: &str| {
        let path = dir.join(name);
        std::fs::write(&path, text).unwrap();
        path
    };
    let parts = file(
        "parts.csv",
        "ref,val,package,x,y,rot,side\nR1,10k,R_0603,10,10,0,top\n",
    );
    let feeders = file(
        "feeders.csv",
        "id,value,package,x,y,count\nF1,10k,R_0603,-20,10,5\n",
    );
    let readings = file(
        "readings.csv",
        "feeder,dx_mm,dy_mm\nF1,0.3,0.1\nF1,0.3,0.1\nF1,0.3,0.1\n",
    );
    let config = file("machine.cfg", "place_learn = on\nplace_learn_apply = on\n");
    let state = dir.join("picks.json");
    let o = run(&[
        "place-learn",
        p(&readings),
        "--state",
        p(&state),
        "--feeders",
        "--config",
        p(&config),
    ]);
    assert!(o.status.success(), "{}{}", out(&o), err(&o));
    let moved = ["--pick-offsets", p(&state), "--config", p(&config)];

    // check reads the file and needs the setting
    let mut args = vec!["check", p(&parts), p(&feeders)];
    args.extend(moved);
    let o = run(&args);
    assert!(o.status.success(), "{}{}", out(&o), err(&o));
    let o = run(&["check", p(&parts), p(&feeders), "--pick-offsets", p(&state)]);
    assert!(!o.status.success(), "{}", out(&o));

    let plan = dir.join("plan.json");
    let mut args = vec!["plan", p(&parts), p(&feeders), p(&plan)];
    args.extend(moved);
    let o = run(&args);
    assert!(o.status.success(), "{}{}", out(&o), err(&o));
    let text = std::fs::read_to_string(&plan).unwrap();
    assert!(text.contains("-19.7"), "{text}");

    // the driver and the fingerprint pick at the same place
    let job = [
        p(&parts),
        p(&feeders),
        "examples/driver_marlin.cfg",
        "--packages",
        "examples/packages.csv",
    ];
    let script = dir.join("job.gcode");
    let mut args = vec!["driver-run"];
    args.extend(job);
    args.extend(moved);
    args.extend(["--script-out", p(&script)]);
    let o = run(&args);
    assert!(o.status.success(), "{}{}", out(&o), err(&o));
    let lines = std::fs::read_to_string(&script).unwrap();
    assert!(lines.contains("X-19.700 Y10.100"), "{lines}");

    let hashed = dir.join("hashed.gcode");
    let mut args = vec!["toolpath-hash"];
    args.extend(job);
    args.extend(moved);
    args.extend(["--script-out", p(&hashed)]);
    let o = run(&args);
    assert!(o.status.success(), "{}{}", out(&o), err(&o));
    assert_eq!(std::fs::read_to_string(&hashed).unwrap(), lines);
    let mut args = vec!["toolpath-hash"];
    args.extend(job);
    let plain = run(&args);
    args.extend(moved);
    let with = run(&args);
    let first = |o: &Output| out(o).lines().next().unwrap_or("").to_string();
    assert_ne!(first(&plain), first(&with));
}

#[test]
fn the_job_picks_the_loose_parts_that_the_camera_found() {
    let dir = temp("loosejob");
    let file = |name: &str, text: &str| {
        let path = dir.join(name);
        std::fs::write(&path, text).unwrap();
        path
    };
    let parts = file(
        "parts.csv",
        "ref,val,package,x,y,rot,side\nR1,10k,R_0603,10,10,0,top\nR2,10k,R_0603,20,10,0,top\n",
    );
    let feeders = file(
        "feeders.csv",
        "id,value,package,x,y,count,kind\nF1,10k,R_0603,-20,10,50,bulk\n",
    );
    let header = "feeder,dx_mm,dy_mm,rot_deg\n";
    let two = file("two.csv", &format!("{header}F1,1,0.5,30\nF1,-1,0,0\n"));
    let one = file("one.csv", &format!("{header}F1,1,0.5,30\n"));
    let stray = file("stray.csv", &format!("{header}F9,1,0.5,30\n"));
    let broken = file("broken.csv", &format!("{header}F1,1,nan,30\n"));

    // the feeder holds no more than the camera found
    let o = run(&["check", p(&parts), p(&feeders), "--loose-seen", p(&two)]);
    assert!(o.status.success(), "{}{}", out(&o), err(&o));
    let o = run(&["check", p(&parts), p(&feeders), "--loose-seen", p(&one)]);
    assert!(!o.status.success(), "{}", out(&o));
    assert!(out(&o).contains("short of 1"), "{}", out(&o));
    for bad in [&stray, &broken] {
        let o = run(&["check", p(&parts), p(&feeders), "--loose-seen", p(bad)]);
        assert!(!o.status.success(), "{}", out(&o));
    }

    let plan = dir.join("plan.json");
    let o = run(&[
        "plan",
        p(&parts),
        p(&feeders),
        p(&plan),
        "--loose-seen",
        p(&two),
    ]);
    assert!(o.status.success(), "{}{}", out(&o), err(&o));
    let text = std::fs::read_to_string(&plan).unwrap();
    assert!(text.contains("-19.0") && text.contains("-21.0"), "{text}");

    let job = [
        p(&parts),
        p(&feeders),
        "examples/driver_marlin.cfg",
        "--packages",
        "examples/packages.csv",
        "--loose-seen",
        p(&two),
    ];
    let script = dir.join("job.gcode");
    let mut args = vec!["driver-run"];
    args.extend(job);
    args.extend(["--script-out", p(&script)]);
    let o = run(&args);
    assert!(o.status.success(), "{}{}", out(&o), err(&o));
    let lines = std::fs::read_to_string(&script).unwrap();
    assert!(lines.contains("X-19.000 Y10.500"), "{lines}");
    assert!(lines.contains("X-21.000 Y10.000"), "{lines}");
    let hashed = dir.join("hashed.gcode");
    let mut args = vec!["toolpath-hash"];
    args.extend(job);
    args.extend(["--script-out", p(&hashed)]);
    let o = run(&args);
    assert!(o.status.success(), "{}{}", out(&o), err(&o));
    assert_eq!(std::fs::read_to_string(&hashed).unwrap(), lines);

    // what a made-up picture shows is written as the job reads it
    let seen = dir.join("seen.csv");
    let o = run(&[
        "vision-test",
        "--loose",
        "3",
        "--seed",
        "4",
        "--feeder",
        "F1",
        "--seen-out",
        p(&seen),
    ]);
    let text = std::fs::read_to_string(&seen).unwrap_or_default();
    assert!(text.starts_with(header), "{text}{}{}", out(&o), err(&o));
}

#[test]
fn what_the_camera_returns_of_a_job_is_learned_for_the_next_one() {
    let dir = temp("readings");
    let file = |name: &str, text: &str| {
        let path = dir.join(name);
        std::fs::write(&path, text).unwrap();
        path
    };
    let parts = file(
        "parts.csv",
        "ref,val,package,x,y,rot,side\nR1,10k,R_0402,10,10,0,top\nR2,10k,R_0402,20,10,0,top\nR3,10k,R_0402,30,10,0,top\n",
    );
    let feeders = file(
        "feeders.csv",
        "id,value,package,x,y,count\nF1,10k,R_0402,-20,10,5\n",
    );
    let align = file("align.cfg", "align = on\n");
    let readings = dir.join("seen.csv");
    let o = run(&[
        "simulate",
        p(&parts),
        p(&feeders),
        "--config",
        p(&align),
        "--pick-readings",
        p(&readings),
    ]);
    assert!(o.status.success(), "{}{}", out(&o), err(&o));
    let text = std::fs::read_to_string(&readings).unwrap();
    assert!(text.starts_with("feeder,dx_mm,dy_mm\nF1,"), "{text}");
    assert_eq!(text.lines().count(), 4, "{text}");
    let config = file("machine.cfg", "place_learn = on\n");
    let state = dir.join("picks.json");
    let o = run(&[
        "place-learn",
        p(&readings),
        "--state",
        p(&state),
        "--feeders",
        "--config",
        p(&config),
    ]);
    assert!(o.status.success(), "{}{}", out(&o), err(&o));
    // it needs the camera
    let none = dir.join("none.csv");
    let o = run(&[
        "simulate",
        p(&parts),
        p(&feeders),
        "--pick-readings",
        p(&none),
    ]);
    assert!(!o.status.success() && !none.exists(), "{}", out(&o));
}
