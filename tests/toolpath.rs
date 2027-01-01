// =============================================================================
// EH3D-PHOENIX-PNP - tests/toolpath.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The fingerprint of the lines of a job: the same plan and profile always give the same one, a place that moves by a thousandth of a millimetre gives another, the fingerprint is the SHA-256 of
//! the lines as they are written to a file, and `--expect` ends with 1 when the lines are not the ones that were authorised. Boards made from a fixed seed give a different fingerprint each.

use eh3d_phoenix_pnp::catalog::Catalog;
use eh3d_phoenix_pnp::config::MachineConfig;
use eh3d_phoenix_pnp::error::{Code, Lang, PnpError};
use eh3d_phoenix_pnp::feeders::{assign_side, Assigned, Feeder};
use eh3d_phoenix_pnp::feeding::{self, FeederSpec};
use eh3d_phoenix_pnp::lottrace::{parse_lots, Lot};
use eh3d_phoenix_pnp::parts::{from_csv, Part, Side};
use eh3d_phoenix_pnp::plan::{Placement, Plan, Settings};
use eh3d_phoenix_pnp::toolpath::{
    assign_place_heights, check_coverage, check_heights, check_heights_at, check_job, fingerprint,
    is_fingerprint, matches, require_tables, text, JobTables, JobView, PlacedPart,
};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const PROFILE: &str = "examples/driver_marlin.cfg";

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// Runs the program as it is given, with no table added.
fn run_bare(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_phoenix-pnp"))
        .args(args)
        .current_dir(root())
        .output()
        .unwrap()
}

/// A table of the packages of the example board with no height in it, so that every part takes `default_height_mm`: the table that a job needs to be started, and nothing more.
fn names_table() -> &'static str {
    static FILE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    FILE.get_or_init(|| {
        let path =
            std::env::temp_dir().join(format!("phoenix_pnp_tp_names_{}.csv", std::process::id()));
        std::fs::write(
            &path,
            "package,height_mm\nR_0603,\nC_0603,\nLED_0603,\nQFN-32,\n",
        )
        .unwrap();
        path.to_str().unwrap().to_string()
    })
}

/// Runs the program. A job (`driver-run`, `toolpath-hash`) is never started without a table of packages or of parts, so one that was given neither gets the table of the names.
fn run(args: &[&str]) -> Output {
    let mut all: Vec<&str> = args.to_vec();
    let job = matches!(all.first(), Some(&"driver-run") | Some(&"toolpath-hash"));
    if job && all.len() >= 4 && !all.contains(&"--packages") && !all.contains(&"--catalog") {
        all.extend(["--packages", names_table()]);
    }
    run_bare(&all)
}

fn out(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("phoenix_pnp_tp_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn p(path: &Path) -> &str {
    path.to_str().unwrap()
}

/// The fingerprint that the command prints.
fn hash_of(parts: &str, feeders: &str) -> String {
    let o = run(&["toolpath-hash", parts, feeders, PROFILE]);
    assert!(
        o.status.success(),
        "{}{}",
        out(&o),
        String::from_utf8_lossy(&o.stderr)
    );
    let first = out(&o);
    let word = first
        .split_whitespace()
        .nth(1)
        .unwrap_or_else(|| panic!("{first}"))
        .to_string();
    assert!(is_fingerprint(&word), "{word}");
    word
}

#[test]
fn the_fingerprint_is_the_sha256_of_the_lines_each_ended_by_a_line_break() {
    // a value that was worked out apart from this program
    let lines = vec!["G28".to_string(), "M400".to_string()];
    assert_eq!(text(&lines), "G28\nM400\n");
    assert_eq!(
        fingerprint(&lines),
        "5abe332e7beb83726a894b78fbefebe1b9bf5a3f8172500aea4f854266c36679"
    );
    // either case is accepted, anything else is not a fingerprint
    assert!(matches(&lines, &fingerprint(&lines).to_ascii_uppercase()));
    assert!(matches(&lines, &format!("  {}\n", fingerprint(&lines))));
    for bad in ["", "abc", &"g".repeat(64), &"a".repeat(63), &"a".repeat(65)] {
        assert!(!is_fingerprint(bad), "{bad}");
        assert!(!matches(&lines, bad), "{bad}");
    }
    // the order of the lines and a line more or less are other fingerprints
    let swapped = vec!["M400".to_string(), "G28".to_string()];
    assert_ne!(fingerprint(&swapped), fingerprint(&lines));
    assert_ne!(fingerprint(&lines[..1]), fingerprint(&lines));
}

#[test]
fn the_command_prints_the_fingerprint_of_the_lines_that_script_out_writes() {
    let dir = temp("file");
    let script = dir.join("job.gcode");
    let o = run(&[
        "toolpath-hash",
        "examples/board.pos",
        "examples/feeders.csv",
        PROFILE,
        "--script-out",
        p(&script),
    ]);
    assert!(o.status.success(), "{}", out(&o));
    let written = std::fs::read(&script).unwrap();
    let want = eh3d_phoenix_pnp::sha256::sha256_hex(&written);
    assert!(out(&o).contains(&want), "{} / {want}", out(&o));
    // the file is not written over
    let again = run(&[
        "toolpath-hash",
        "examples/board.pos",
        "examples/feeders.csv",
        PROFILE,
        "--script-out",
        p(&script),
    ]);
    assert_eq!(again.status.code(), Some(1));
    // and it says that nothing was sent
    assert!(out(&o).contains("evidence=simulator"), "{}", out(&o));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn expect_ends_with_1_when_the_lines_are_not_the_authorised_ones() {
    let args = [
        "toolpath-hash",
        "examples/board.pos",
        "examples/feeders.csv",
        PROFILE,
    ];
    let good = hash_of("examples/board.pos", "examples/feeders.csv");
    let with = |e: &str, extra: &[&str]| {
        let mut a = args.to_vec();
        a.extend(["--expect", e]);
        a.extend(extra);
        run(&a)
    };
    assert_eq!(with(&good, &[]).status.code(), Some(0));
    assert_eq!(with(&good.to_ascii_uppercase(), &[]).status.code(), Some(0));
    let other = "0".repeat(64);
    let o = with(&other, &["--lang", "pt"]);
    assert_eq!(o.status.code(), Some(1), "{}", out(&o));
    assert!(
        String::from_utf8_lossy(&o.stderr).contains("não são as que foram autorizadas"),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    // a text that is not a fingerprint is a mistake of the person, not a failed check
    assert_eq!(with("abc", &[]).status.code(), Some(1));
    assert_eq!(run(&args[..3]).status.code(), Some(2));
}

#[test]
fn a_place_that_moves_by_a_thousandth_of_a_millimetre_gives_another_fingerprint() {
    let dir = temp("move");
    let board = std::fs::read_to_string(root().join("examples/board.pos")).unwrap();
    assert!(board.contains("10.000     20.000"));
    let moved = board.replace("10.000     20.000", "10.001     20.000");
    let file = dir.join("moved.pos");
    std::fs::write(&file, moved).unwrap();
    let before = hash_of("examples/board.pos", "examples/feeders.csv");
    let after = hash_of(p(&file), "examples/feeders.csv");
    assert_ne!(before, after);
    // the same board gives the same fingerprint however often it is asked
    assert_eq!(
        before,
        hash_of("examples/board.pos", "examples/feeders.csv")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn boards_from_a_fixed_seed_give_the_same_fingerprint_again_and_each_its_own() {
    let dir = temp("seeds");
    let mut seen = std::collections::BTreeSet::new();
    for seed in 1..=12u32 {
        let (pos, feed) = (
            dir.join(format!("p{seed}.pos")),
            dir.join(format!("f{seed}.csv")),
        );
        let made = run(&[
            "test-board-gen",
            "mixed",
            p(&pos),
            p(&feed),
            "--seed",
            &seed.to_string(),
            "--count",
            "30",
        ]);
        assert!(made.status.success(), "{}", out(&made));
        // a job needs a table that describes the packages of the board: the names of the packages that the made-up board has
        let board =
            eh3d_phoenix_pnp::parts::parse(&std::fs::read_to_string(&pos).unwrap()).unwrap();
        let names: std::collections::BTreeSet<&str> =
            board.iter().map(|part| part.package.as_str()).collect();
        let table = dir.join(format!("t{seed}.csv"));
        let mut rows = String::from("package,height_mm\n");
        for name in names {
            rows.push_str(&format!("{name},\n"));
        }
        std::fs::write(&table, rows).unwrap();
        let hash = || {
            let o = run(&[
                "toolpath-hash",
                p(&pos),
                p(&feed),
                PROFILE,
                "--packages",
                p(&table),
            ]);
            assert!(o.status.success(), "seed {seed}: {}", out(&o));
            out(&o).split_whitespace().nth(1).unwrap().to_string()
        };
        let first = hash();
        assert_eq!(first, hash(), "seed {seed}");
        assert!(seen.insert(first), "seed {seed} repeats a fingerprint");
    }
    assert_eq!(seen.len(), 12);
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- the heights of the parts against the height of travel (Z from the bed)

fn one(reference: &str, height: f64) -> (String, f64) {
    (reference.to_string(), height)
}

#[test]
fn a_part_that_fits_exactly_under_the_height_of_travel_is_accepted_and_one_a_hair_taller_is_not() {
    // the bed to the top of the board 1.6, the part 7.4 and the margin 1.0 make exactly the 10 of the height of travel
    assert!(check_heights(10.0, 1.6, 1.0, &[one("U1", 7.4)]).is_ok());
    let e = check_heights(10.0, 1.6, 1.0, &[one("U1", 7.41)]).unwrap_err();
    assert_eq!(e.code, Code::ZPartTooTall);
    assert!(e.detail.starts_with("U1: "), "{}", e.detail);
    // nothing to place, nothing to refuse
    assert!(check_heights(0.5, 20.0, 50.0, &[]).is_ok());
}

#[test]
fn a_thick_board_pushes_the_same_part_over_the_height_of_travel() {
    let part = [one("R1", 1.0)];
    assert!(check_heights(10.0, 1.6, 1.0, &part).is_ok());
    let e = check_heights(10.0, 9.0, 1.0, &part).unwrap_err();
    assert_eq!(e.code, Code::ZPartTooTall);
    // the detail says the sum that did not fit
    assert!(e.detail.contains("= 11 mm"), "{}", e.detail);
    assert!(e.detail.contains("z_travel_mm 10 mm"), "{}", e.detail);
}

#[test]
fn the_margin_counts_in_the_height_that_a_part_needs() {
    let part = [one("C1", 8.0)];
    assert!(check_heights(10.0, 1.6, 0.0, &part).is_ok());
    assert_eq!(
        check_heights(10.0, 1.6, 1.0, &part).unwrap_err().code,
        Code::ZPartTooTall
    );
}

#[test]
fn a_tall_part_carried_over_one_already_placed_would_hit_it() {
    // each fits alone (1.6 + 5 + 1 = 7.6 is under 10), but carried at 10 the second reaches down to 5, and the first stands to 1.6 + 5 + 1 = 7.6
    let e = check_heights(10.0, 1.6, 1.0, &[one("A", 5.0), one("B", 5.0)]).unwrap_err();
    assert_eq!(e.code, Code::ZHeadWouldHit);
    assert!(e.detail.starts_with("B: "), "{}", e.detail);
    assert!(e.detail.contains("A placed before it"), "{}", e.detail);
    // the first part goes over the bare board, whatever its height
    assert!(check_heights(10.0, 1.6, 1.0, &[one("A", 5.0)]).is_ok());
}

#[test]
fn the_order_of_the_parts_decides_whether_a_tall_one_is_in_the_way() {
    // a low part carried over a tall one that is already there has room (it reaches down to 9, the tall one stands to 7.6); a tall one over a low one has room too
    assert!(check_heights(10.0, 1.6, 1.0, &[one("U1", 5.0), one("R1", 1.0)]).is_ok());
    assert!(check_heights(10.0, 1.6, 1.0, &[one("R1", 1.0), one("U1", 5.0)]).is_ok());
    // two tall ones are in the way even with a low one between them: the tallest placed so far is remembered
    let e = check_heights(
        10.0,
        1.6,
        1.0,
        &[one("T1", 5.0), one("R1", 0.5), one("T2", 5.0)],
    )
    .unwrap_err();
    assert_eq!(e.code, Code::ZHeadWouldHit);
    assert!(e.detail.starts_with("T2: "), "{}", e.detail);
}

#[test]
fn the_exact_limit_of_a_carried_part_is_accepted() {
    // 10 - 3.7 = 6.3 is what 1.6 + 3.7 + 1.0 asks for; rounding must not refuse it
    let same = [one("A", 3.7), one("B", 3.7)];
    assert!(check_heights(10.0, 1.6, 1.0, &same).is_ok());
    let taller = [one("A", 3.71), one("B", 3.71)];
    assert_eq!(
        check_heights(10.0, 1.6, 1.0, &taller).unwrap_err().code,
        Code::ZHeadWouldHit
    );
}

#[test]
fn both_refusals_have_their_number_and_a_text_in_each_of_the_eight_languages() {
    assert_eq!(Code::ZPartTooTall.label(), "PHOENIX-PNP-061");
    assert_eq!(Code::ZHeadWouldHit.label(), "PHOENIX-PNP-062");
    let tall = check_heights(10.0, 1.6, 1.0, &[one("U1", 9.0)]).unwrap_err();
    let hit = check_heights(10.0, 1.6, 1.0, &[one("A", 5.0), one("B", 5.0)]).unwrap_err();
    assert_eq!(tall.code, Code::ZPartTooTall);
    assert_eq!(hit.code, Code::ZHeadWouldHit);
    for lang in Lang::ALL {
        for e in [&tall, &hit] {
            let said = e.localized(lang);
            assert!(said.starts_with(&e.code.label()), "{said}");
            assert!(said.contains(e.code.message(lang)), "{said}");
            assert!(e.detail.len() > 10);
        }
        assert_ne!(tall.code.message(lang), hit.code.message(lang));
    }
}

#[test]
fn the_thickness_of_the_board_and_the_margin_are_settings_with_limits() {
    let c = MachineConfig::parse("").unwrap();
    assert_eq!(c.board_thickness_mm, 1.6);
    assert_eq!(c.z_clearance_mm, 1.0);
    let c = MachineConfig::parse("board_thickness_mm = 3.2\nz_clearance_mm = 0\n").unwrap();
    assert_eq!(c.board_thickness_mm, 3.2);
    assert_eq!(c.z_clearance_mm, 0.0);
    for bad in [
        "board_thickness_mm = 0",
        "board_thickness_mm = 20.5",
        "z_clearance_mm = -1",
        "z_clearance_mm = 51",
        "board_thickness_mm = thick",
    ] {
        assert!(MachineConfig::parse(bad).is_err(), "{bad}");
    }
}

/// Runs a command of the job on the example board with a configuration text and, if given, a table of packages. The folder with the files is returned to be removed.
fn job_with(
    command: &str,
    cfg_text: &str,
    packages: Option<&str>,
    extra: &[&str],
) -> (Output, PathBuf) {
    static COUNTER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let dir = temp(&format!("z_{}_{n}", command.replace('-', "_")));
    let cfg = dir.join("machine.cfg");
    std::fs::write(&cfg, cfg_text).unwrap();
    let table = dir.join("packages.csv");
    let mut args = vec![
        command,
        "examples/board.pos",
        "examples/feeders.csv",
        PROFILE,
        "--config",
        p(&cfg),
    ];
    if let Some(t) = packages {
        std::fs::write(&table, t).unwrap();
        args.extend(["--packages", p(&table)]);
    }
    args.extend(extra);
    let o = run(&args);
    (o, dir)
}

#[test]
fn a_thick_board_stops_the_job_before_anything_is_sent_with_exit_1() {
    // 9 mm of board, 1 mm of part (the default height) and 1 mm of margin are over the 10 of the example profile
    let dir = temp("z_thick_script");
    let script = dir.join("lines.gcode");
    let (o, work) = job_with(
        "driver-run",
        "board_thickness_mm = 9\n",
        None,
        &["--script-out", p(&script)],
    );
    assert_eq!(o.status.code(), Some(1), "{}", out(&o));
    let err = String::from_utf8_lossy(&o.stderr).into_owned();
    assert!(err.contains("PHOENIX-PNP-061"), "{err}");
    assert!(!out(&o).contains("evidence=simulator"), "{}", out(&o));
    assert!(!script.exists(), "a job that is refused writes no lines");
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&work);
}

#[test]
fn the_refusal_is_said_in_the_language_that_was_asked() {
    let (o, dir) = job_with(
        "driver-run",
        "board_thickness_mm = 9\n",
        None,
        &["--lang", "es"],
    );
    assert_eq!(o.status.code(), Some(1));
    let err = String::from_utf8_lossy(&o.stderr).into_owned();
    assert!(err.contains("PHOENIX-PNP-061"), "{err}");
    assert!(err.contains(Code::ZPartTooTall.message(Lang::Es)), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_height_of_a_part_comes_from_the_table_of_packages_and_a_tall_one_is_refused() {
    let table = "package,height_mm\nR_0603,5\nC_0603,5\nLED_0603,5\nQFN-32,5\n";
    // each part fits alone (1.6 + 5 + 1 = 7.6 is under 10), so the refusal is the one of a head that carries a tall part over another
    for command in ["driver-run", "toolpath-hash"] {
        let (o, dir) = job_with(command, "", Some(table), &[]);
        assert_eq!(o.status.code(), Some(1), "{command}: {}", out(&o));
        let err = String::from_utf8_lossy(&o.stderr).into_owned();
        assert!(err.contains("PHOENIX-PNP-062"), "{command}: {err}");
        let _ = std::fs::remove_dir_all(&dir);
    }
    // low parts in the same kind of table pass
    let low = "package,height_mm\nR_0603,0.5\nC_0603,0.5\nLED_0603,0.6\nQFN-32,0.9\n";
    let (o, dir) = job_with("toolpath-hash", "", Some(low), &[]);
    assert_eq!(o.status.code(), Some(0), "{}", out(&o));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_part_with_no_row_takes_the_default_height_of_the_configuration() {
    // no table: every part is 8 mm tall, and 1.6 + 8 + 1 = 10.6 is over the 10 of the profile
    let (o, dir) = job_with("toolpath-hash", "default_height_mm = 8\n", None, &[]);
    assert_eq!(o.status.code(), Some(1), "{}", out(&o));
    assert!(String::from_utf8_lossy(&o.stderr).contains("PHOENIX-PNP-061"));
    let _ = std::fs::remove_dir_all(&dir);
    // 7 mm fits alone (9.6) but two of them in a row do not
    let (o, dir) = job_with("toolpath-hash", "default_height_mm = 7\n", None, &[]);
    assert_eq!(o.status.code(), Some(1), "{}", out(&o));
    assert!(String::from_utf8_lossy(&o.stderr).contains("PHOENIX-PNP-062"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_example_board_still_passes_with_the_settings_of_the_example() {
    let o = run(&[
        "toolpath-hash",
        "examples/board.pos",
        "examples/feeders.csv",
        PROFILE,
        "--config",
        "examples/machine.cfg",
        "--packages",
        "examples/packages.csv",
    ]);
    assert_eq!(o.status.code(), Some(0), "{}", out(&o));
    assert!(out(&o).contains("lines_sha256"), "{}", out(&o));
}

/// A part for the check that looks at the places: its height, where it is picked, where it is put down and the two sides of its body.
fn at(
    reference: &str,
    height: f64,
    pick: (f64, f64),
    place: (f64, f64),
    body: Option<(f64, f64)>,
) -> PlacedPart {
    PlacedPart {
        reference: reference.to_string(),
        height_mm: height,
        pick,
        at: place,
        body,
        tip_z_mm: 0.0,
    }
}

const SMALL: Option<(f64, f64)> = Some((2.0, 1.0));

#[test]
fn a_tall_part_far_from_the_path_is_no_longer_in_the_way_when_the_places_are_used() {
    let tall_a = at("A", 5.0, (-20.0, 0.0), (0.0, 0.0), SMALL);
    let tall_b = at("B", 5.0, (100.0, 100.0), (100.0, 50.0), SMALL);
    let both = [tall_a, tall_b];
    // the careful check takes the tall part wherever it stands
    let e = check_heights_at(10.0, 1.6, 1.0, &both, false).unwrap_err();
    assert_eq!(e.code, Code::ZHeadWouldHit);
    // the same job, with the places: the path of B is a hundred millimetres from A
    assert!(check_heights_at(10.0, 1.6, 1.0, &both, true).is_ok());
}

#[test]
fn a_path_that_passes_over_a_placed_part_is_still_refused_when_the_places_are_used() {
    let a = at("A", 5.0, (-20.0, 0.0), (0.0, 0.0), SMALL);
    // B is carried from X -50 to X 50 along the line where A stands
    let b = at("B", 5.0, (-50.0, 0.0), (50.0, 0.0), SMALL);
    let e = check_heights_at(10.0, 1.6, 1.0, &[a.clone(), b], true).unwrap_err();
    assert_eq!(e.code, Code::ZHeadWouldHit);
    assert!(e.detail.starts_with("B: "), "{}", e.detail);
    assert!(e.detail.contains("A placed before it"), "{}", e.detail);
    // a path that ends next to A is refused as well
    let next_to = at("C", 5.0, (-50.0, 40.0), (3.0, 0.0), SMALL);
    assert_eq!(
        check_heights_at(10.0, 1.6, 1.0, &[a, next_to], true)
            .unwrap_err()
            .code,
        Code::ZHeadWouldHit
    );
}

#[test]
fn a_part_whose_size_is_not_known_always_counts_even_when_the_places_are_used() {
    let far = (100.0, 100.0);
    let known = at("A", 5.0, (-20.0, 0.0), (0.0, 0.0), SMALL);
    let unknown = at("A", 5.0, (-20.0, 0.0), (0.0, 0.0), None);
    let carried = at("B", 5.0, far, (100.0, 50.0), SMALL);
    let carried_unknown = at("B", 5.0, far, (100.0, 50.0), None);
    for (placed, next) in [
        (&unknown, &carried),
        (&known, &carried_unknown),
        (&unknown, &carried_unknown),
    ] {
        let e =
            check_heights_at(10.0, 1.6, 1.0, &[placed.clone(), next.clone()], true).unwrap_err();
        assert_eq!(e.code, Code::ZHeadWouldHit);
    }
    assert!(check_heights_at(10.0, 1.6, 1.0, &[known, carried], true).is_ok());
}

#[test]
fn the_reach_is_the_two_diagonals_and_the_margin_and_touching_it_is_refused() {
    // two bodies of 3 by 4 have a diagonal of 5 each, and 5 + 5 + the margin 1 = 11
    let body = Some((4.0, 3.0));
    let placed = at("A", 5.0, (0.0, 0.0), (0.0, 0.0), body);
    let near = at("B", 5.0, (11.0, 0.0), (11.0, 0.0), body);
    let beyond = at("B", 5.0, (11.01, 0.0), (11.01, 0.0), body);
    assert_eq!(
        check_heights_at(10.0, 1.6, 1.0, &[placed.clone(), near], true)
            .unwrap_err()
            .code,
        Code::ZHeadWouldHit
    );
    assert!(check_heights_at(10.0, 1.6, 1.0, &[placed.clone(), beyond.clone()], true).is_ok());
    // a larger margin pushes the reach out
    assert_eq!(
        check_heights_at(10.0, 1.6, 1.1, &[placed, beyond], true)
            .unwrap_err()
            .code,
        Code::ZHeadWouldHit
    );
}

#[test]
fn only_the_parts_in_the_way_count_not_the_highest_one_wherever_it_stands() {
    // A is the tallest and far away, C is lower but stands on the path of B: the refusal names C
    let far = at("A", 5.0, (-20.0, 0.0), (200.0, 200.0), SMALL);
    let low = at("C", 4.0, (-20.0, 0.0), (10.0, 0.0), SMALL);
    let carried = at("B", 5.0, (-50.0, 0.0), (50.0, 0.0), SMALL);
    let e = check_heights_at(10.0, 1.6, 1.0, &[far, low, carried], true).unwrap_err();
    assert_eq!(e.code, Code::ZHeadWouldHit);
    assert!(e.detail.contains("C placed before it"), "{}", e.detail);
    assert!(e.detail.contains("stands up to 6.6 mm"), "{}", e.detail);
}

#[test]
fn a_path_that_is_one_point_and_a_place_that_is_not_a_number_are_judged_carefully() {
    let a = at("A", 5.0, (0.0, 0.0), (0.0, 0.0), SMALL);
    // picked and put down at the same point, on top of A
    let same = at("B", 5.0, (1.0, 0.0), (1.0, 0.0), SMALL);
    assert_eq!(
        check_heights_at(10.0, 1.6, 1.0, &[a.clone(), same], true)
            .unwrap_err()
            .code,
        Code::ZHeadWouldHit
    );
    // the same one point, far from A
    let apart = at("B", 5.0, (80.0, 0.0), (80.0, 0.0), SMALL);
    assert!(check_heights_at(10.0, 1.6, 1.0, &[a.clone(), apart], true).is_ok());
    // a place that is not a number clears nothing
    let lost = at("B", 5.0, (80.0, 0.0), (f64::NAN, 0.0), SMALL);
    assert_eq!(
        check_heights_at(10.0, 1.6, 1.0, &[a, lost], true)
            .unwrap_err()
            .code,
        Code::ZHeadWouldHit
    );
}

#[test]
fn the_places_never_loosen_the_check_of_a_part_that_does_not_fit_alone_or_of_a_low_one() {
    let tall = at("U1", 9.0, (0.0, 0.0), (100.0, 100.0), SMALL);
    assert_eq!(
        check_heights_at(10.0, 1.6, 1.0, &[tall], true)
            .unwrap_err()
            .code,
        Code::ZPartTooTall
    );
    // with the places off, the answer is the one of the careful check, part by part
    let plain = [("A".to_string(), 5.0), ("B".to_string(), 5.0)];
    let placed = [
        at("A", 5.0, (0.0, 0.0), (0.0, 0.0), SMALL),
        at("B", 5.0, (0.0, 0.0), (0.0, 0.0), SMALL),
    ];
    let careful = check_heights(10.0, 1.6, 1.0, &plain).unwrap_err();
    let same = check_heights_at(10.0, 1.6, 1.0, &placed, false).unwrap_err();
    assert_eq!(careful.code, same.code);
    assert_eq!(careful.detail, same.detail);
}

#[test]
fn the_check_by_places_is_a_setting_that_is_off_by_default() {
    assert!(!MachineConfig::parse("").unwrap().z_check_uses_positions);
    assert!(
        MachineConfig::parse("z_check_uses_positions = yes\n")
            .unwrap()
            .z_check_uses_positions
    );
    assert!(
        !MachineConfig::parse("z_check_uses_positions = off\n")
            .unwrap()
            .z_check_uses_positions
    );
    assert!(MachineConfig::parse("z_check_uses_positions = maybe\n").is_err());
    assert!(eh3d_phoenix_pnp::config::KEYS.contains(&"z_check_uses_positions"));
    // the example file says the same as the default
    let example = std::fs::read_to_string(root().join("examples/machine.cfg")).unwrap();
    assert!(example.contains("z_check_uses_positions = no"));
    assert!(
        !MachineConfig::parse(&example)
            .unwrap()
            .z_check_uses_positions
    );
}

/// Two tall parts that stand a hundred millimetres apart, each with its own feeder, on a board made for the test. Returns the output of `toolpath-hash` with the given settings, the table
/// of packages and the text of the profile; the folder is removed.
fn two_tall_parts(name: &str, settings: &str, packages: &str, profile: &str) -> Output {
    let dir = temp(name);
    let board = dir.join("board.pos");
    std::fs::write(
        &board,
        "# Ref Val Package PosX PosY Rot Side\nA1 X PA 50.000 0.000 0.0000 top\nB1 Y PB 50.000 100.000 0.0000 top\n",
    )
    .unwrap();
    let feeders = dir.join("feeders.csv");
    std::fs::write(
        &feeders,
        "id,value,package,x,y,count\nF1,X,PA,-20,100,10\nF2,Y,PB,-20,90,10\n",
    )
    .unwrap();
    let table = dir.join("packages.csv");
    std::fs::write(&table, packages).unwrap();
    let cfg = dir.join("machine.cfg");
    std::fs::write(&cfg, settings).unwrap();
    let prof = dir.join("profile.cfg");
    std::fs::write(&prof, profile).unwrap();
    let o = run(&[
        "toolpath-hash",
        p(&board),
        p(&feeders),
        p(&prof),
        "--config",
        p(&cfg),
        "--packages",
        p(&table),
    ]);
    let _ = std::fs::remove_dir_all(&dir);
    o
}

fn marlin_text() -> String {
    std::fs::read_to_string(root().join(PROFILE)).unwrap()
}

/// The example profile with the heights of contact of a part 5 mm tall: the nozzle touches it at 5 mm in the feeder and at 1.6 + 5 = 6.6 mm on the board.
fn tall_profile() -> String {
    let text = marlin_text()
        .replace("z_pick_mm = 0.7", "z_pick_mm = 5")
        .replace("z_place_mm = 2.3", "z_place_mm = 6.6");
    assert!(text.contains("z_pick_mm = 5") && text.contains("z_place_mm = 6.6"));
    text
}

#[test]
fn two_tall_parts_far_apart_are_refused_by_default_and_run_when_the_places_are_used() {
    let table = "package,height_mm,body_long_mm,body_short_mm\nPA,5,2,1\nPB,5,2,1\n";
    let careful = two_tall_parts("far_careful", "", table, &marlin_text());
    assert_eq!(careful.status.code(), Some(1), "{}", out(&careful));
    let err = String::from_utf8_lossy(&careful.stderr).into_owned();
    assert!(err.contains("PHOENIX-PNP-062"), "{err}");
    let by_places = two_tall_parts(
        "far_places",
        "z_check_uses_positions = yes\n",
        table,
        &tall_profile(),
    );
    assert_eq!(by_places.status.code(), Some(0), "{}", out(&by_places));
    assert!(out(&by_places).contains("lines_sha256"));
}

#[test]
fn the_places_are_not_used_when_the_size_of_the_bodies_is_not_in_the_tables() {
    let table = "package,height_mm\nPA,5\nPB,5\n";
    let o = two_tall_parts(
        "far_nosize",
        "z_check_uses_positions = yes\n",
        table,
        &marlin_text(),
    );
    assert_eq!(o.status.code(), Some(1), "{}", out(&o));
    assert!(String::from_utf8_lossy(&o.stderr).contains("PHOENIX-PNP-062"));
}

#[test]
fn a_head_with_two_nozzles_uses_the_places_and_follows_every_nozzle_when_it_picks_in_batches() {
    let table = "package,height_mm,body_long_mm,body_short_mm\nPA,5,2,1\nPB,5,2,1\n";
    let settings = "z_check_uses_positions = yes\n";
    // one part is carried at a time, so the path of that part is the only one that counts
    let one = tall_profile().replace("nozzles = 1", "nozzles = 2\nnozzle_select = T{index}");
    assert!(one.contains("nozzles = 2"));
    let o = two_tall_parts("far_two_nozzles", settings, table, &one);
    assert_eq!(o.status.code(), Some(0), "{}", out(&o));
    // with batch_pick the second part is held while the head goes to put the first one down, and then passes over it
    let base = one
        .replace("release = blow", "release = none")
        .replace("interlock = blow | off | xy", "")
        .replace("batch_pick = no", "");
    let batches = format!(
        "{base}\nactuator = v1 | M42 P7 S255 | M42 P7 S0\nactuator = v2 | M42 P8 S255 | M42 P8 S0\nnozzle_valve = 1 | v1\nnozzle_valve = 2 | v2\nsafe_stop = M42 P7 S0\nsafe_stop = M42 P8 S0\nbatch_pick = yes\n"
    );
    let o = two_tall_parts("far_batches", settings, table, &batches);
    assert_eq!(o.status.code(), Some(1), "{}", out(&o));
    assert!(String::from_utf8_lossy(&o.stderr).contains("PHOENIX-PNP-062"));
}

// ---- the heights of the pick and of the place, from the bed

use eh3d_phoenix_pnp::toolpath::check_contact_heights;

fn tall(height: f64) -> PlacedPart {
    at("R1", height, (0.0, 0.0), (10.0, 10.0), None)
}

#[test]
fn a_height_that_touches_the_part_exactly_is_accepted_and_the_tolerance_is_the_limit() {
    // the feeder at 0 and the board at 1.6: a part 0.7 tall is touched at 0.7 and at 2.3
    assert!(check_contact_heights(0.7, 2.3, 0.0, 1.6, 0.5, &[tall(0.7)]).is_ok());
    // half a millimetre off in either direction is the limit
    assert!(check_contact_heights(0.2, 2.8, 0.0, 1.6, 0.5, &[tall(0.7)]).is_ok());
    assert!(check_contact_heights(1.2, 1.8, 0.0, 1.6, 0.5, &[tall(0.7)]).is_ok());
    // nothing to place, nothing to judge
    assert!(check_contact_heights(99.0, -99.0, 0.0, 1.6, 0.0, &[]).is_ok());
    // a tolerance of 0 asks for the exact height
    assert!(check_contact_heights(0.7, 2.3, 0.0, 1.6, 0.0, &[tall(0.7)]).is_ok());
    assert!(check_contact_heights(0.71, 2.3, 0.0, 1.6, 0.0, &[tall(0.7)]).is_err());
}

#[test]
fn a_pick_too_low_or_too_high_is_refused_with_its_own_code_and_says_which_way() {
    let low = check_contact_heights(0.1, 2.3, 0.0, 1.6, 0.5, &[tall(0.7)]).unwrap_err();
    assert_eq!(low.code, Code::ZPickOffContact);
    assert!(low.detail.starts_with("R1: "), "{}", low.detail);
    assert!(low.detail.contains("z_pick_mm is 0.1 mm"), "{}", low.detail);
    assert!(low.detail.contains("under it"), "{}", low.detail);
    let high = check_contact_heights(1.3, 2.3, 0.0, 1.6, 0.5, &[tall(0.7)]).unwrap_err();
    assert_eq!(high.code, Code::ZPickOffContact);
    assert!(high.detail.contains("over it"), "{}", high.detail);
}

#[test]
fn a_place_too_low_or_too_high_is_refused_with_its_own_code() {
    let low = check_contact_heights(0.7, 1.0, 0.0, 1.6, 0.5, &[tall(0.7)]).unwrap_err();
    assert_eq!(low.code, Code::ZPlaceOffContact);
    assert!(low.detail.contains("z_place_mm is 1 mm"), "{}", low.detail);
    assert!(low.detail.contains("under it"), "{}", low.detail);
    let high = check_contact_heights(0.7, 3.5, 0.0, 1.6, 0.5, &[tall(0.7)]).unwrap_err();
    assert_eq!(high.code, Code::ZPlaceOffContact);
    assert!(high.detail.contains("over it"), "{}", high.detail);
}

#[test]
fn the_thickness_of_the_board_and_the_top_of_the_feeders_move_the_heights_that_are_asked() {
    // a thick board and a raised feeder: touched at 3 + 0.7 and at 6 + 0.7
    assert!(check_contact_heights(3.7, 6.7, 3.0, 6.0, 0.0, &[tall(0.7)]).is_ok());
    assert_eq!(
        check_contact_heights(0.7, 6.7, 3.0, 6.0, 0.5, &[tall(0.7)])
            .unwrap_err()
            .code,
        Code::ZPickOffContact
    );
    assert_eq!(
        check_contact_heights(3.7, 2.3, 3.0, 6.0, 0.5, &[tall(0.7)])
            .unwrap_err()
            .code,
        Code::ZPlaceOffContact
    );
}

#[test]
fn every_part_is_judged_the_pick_of_a_part_before_its_place_and_the_first_that_fails_is_named() {
    let parts = [tall(0.7), at("U1", 3.0, (0.0, 0.0), (5.0, 5.0), None)];
    let e = check_contact_heights(0.7, 2.3, 0.0, 1.6, 0.5, &parts).unwrap_err();
    // the pick of U1 is at 3.0 and the profile says 0.7; its place is judged after
    assert_eq!(e.code, Code::ZPickOffContact);
    assert!(e.detail.starts_with("U1: "), "{}", e.detail);
    let e = check_contact_heights(3.0, 2.3, 0.0, 1.6, 0.5, &parts).unwrap_err();
    assert_eq!(e.code, Code::ZPickOffContact);
    assert!(e.detail.starts_with("R1: "), "{}", e.detail);
    // a wide tolerance covers both heights
    assert!(check_contact_heights(1.85, 3.45, 0.0, 1.6, 1.5, &parts).is_ok());
}

#[test]
fn a_height_that_is_not_a_number_is_never_accepted() {
    for (pick, place) in [(f64::NAN, 2.3), (0.7, f64::NAN), (f64::INFINITY, 2.3)] {
        assert!(
            check_contact_heights(pick, place, 0.0, 1.6, 5.0, &[tall(0.7)]).is_err(),
            "{pick} {place}"
        );
    }
    assert!(check_contact_heights(0.7, 2.3, 0.0, 1.6, 0.5, &[tall(f64::NAN)]).is_err());
}

#[test]
fn the_two_new_refusals_have_their_number_and_a_text_in_each_of_the_eight_languages() {
    assert_eq!(Code::ZPickOffContact.label(), "PHOENIX-PNP-063");
    assert_eq!(Code::ZPlaceOffContact.label(), "PHOENIX-PNP-064");
    let pick = check_contact_heights(0.1, 2.3, 0.0, 1.6, 0.5, &[tall(0.7)]).unwrap_err();
    let place = check_contact_heights(0.7, 1.0, 0.0, 1.6, 0.5, &[tall(0.7)]).unwrap_err();
    for lang in Lang::ALL {
        for e in [&pick, &place] {
            let said = e.localized(lang);
            assert!(said.starts_with(&e.code.label()), "{said}");
            assert!(said.contains(e.code.message(lang)), "{said}");
        }
        assert_ne!(pick.code.message(lang), place.code.message(lang));
    }
}

#[test]
fn the_contact_settings_have_their_defaults_their_limits_and_a_line_in_the_example() {
    let c = MachineConfig::parse("").unwrap();
    assert_eq!((c.feeder_top_z_mm, c.z_contact_tolerance_mm), (0.0, 0.5));
    let c = MachineConfig::parse("feeder_top_z_mm = 12\nz_contact_tolerance_mm = 0\n").unwrap();
    assert_eq!((c.feeder_top_z_mm, c.z_contact_tolerance_mm), (12.0, 0.0));
    for bad in [
        "feeder_top_z_mm = -1",
        "feeder_top_z_mm = 101",
        "z_contact_tolerance_mm = -0.1",
        "z_contact_tolerance_mm = 5.1",
        "z_contact_tolerance_mm = wide",
    ] {
        assert!(MachineConfig::parse(bad).is_err(), "{bad}");
    }
    for key in ["feeder_top_z_mm", "z_contact_tolerance_mm"] {
        assert!(eh3d_phoenix_pnp::config::KEYS.contains(&key));
    }
    let example = std::fs::read_to_string(root().join("examples/machine.cfg")).unwrap();
    let c = MachineConfig::parse(&example).unwrap();
    assert_eq!((c.feeder_top_z_mm, c.z_contact_tolerance_mm), (0.0, 0.5));
}

#[test]
fn the_example_profiles_touch_a_small_part_where_the_example_settings_say() {
    let m = eh3d_phoenix_pnp::gcodedriver::DriverProfile::parse(&marlin_text()).unwrap();
    let k = eh3d_phoenix_pnp::gcodedriver::DriverProfile::parse(
        &std::fs::read_to_string(root().join("examples/driver_klipper.cfg")).unwrap(),
    )
    .unwrap();
    for profile in [m, k] {
        assert_eq!((profile.z_pick, profile.z_place), (0.7, 2.3));
        // a part of the default height of 1 mm is inside the tolerance of both
        assert!(check_contact_heights(
            profile.z_pick,
            profile.z_place,
            0.0,
            1.6,
            0.5,
            &[tall(1.0)]
        )
        .is_ok());
    }
}

#[test]
fn a_job_whose_place_is_too_low_for_the_parts_is_refused_before_anything_is_sent() {
    // every part 5 mm tall: the board 1.6 + 5 = 6.6 is where the nozzle touches it and the example profile says 2.3; the height of travel is not the problem
    let table = "package,height_mm\nR_0603,5\nC_0603,5\nLED_0603,5\nQFN-32,5\n";
    let dir = temp("z_low_place");
    let prof = dir.join("tall.cfg");
    // the pick is right for a part of 5 mm and the place is not, and the travel is high enough for the head to carry them apart
    let text = marlin_text()
        .replace("z_pick_mm = 0.7", "z_pick_mm = 5")
        .replace("z_travel_mm = 10", "z_travel_mm = 30");
    std::fs::write(&prof, text).unwrap();
    let packages = dir.join("packages.csv");
    std::fs::write(&packages, table).unwrap();
    let script = dir.join("lines.gcode");
    let o = run(&[
        "toolpath-hash",
        "examples/board.pos",
        "examples/feeders.csv",
        p(&prof),
        "--packages",
        p(&packages),
        "--script-out",
        p(&script),
    ]);
    assert_eq!(o.status.code(), Some(1), "{}", out(&o));
    let err = String::from_utf8_lossy(&o.stderr).into_owned();
    assert!(err.contains("PHOENIX-PNP-064"), "{err}");
    assert!(err.contains("z_place_mm"), "{err}");
    assert!(!script.exists());
    // in German the refusal says its meaning in German
    let de = run(&[
        "toolpath-hash",
        "examples/board.pos",
        "examples/feeders.csv",
        p(&prof),
        "--packages",
        p(&packages),
        "--lang",
        "de",
    ]);
    assert!(String::from_utf8_lossy(&de.stderr).contains(Code::ZPlaceOffContact.message(Lang::De)));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_job_whose_pick_is_too_low_for_the_parts_is_refused_with_exit_1_by_both_commands() {
    // a part of the default height of 1 mm is touched at 1 in the feeder; a pick at 0.1 is more than the tolerance under it
    let dir = temp("z_low_pick");
    let prof = dir.join("low.cfg");
    std::fs::write(
        &prof,
        marlin_text().replace("z_pick_mm = 0.7", "z_pick_mm = 0.1"),
    )
    .unwrap();
    for command in ["driver-run", "toolpath-hash"] {
        let o = run(&[
            command,
            "examples/board.pos",
            "examples/feeders.csv",
            p(&prof),
        ]);
        assert_eq!(o.status.code(), Some(1), "{command}: {}", out(&o));
        assert!(
            String::from_utf8_lossy(&o.stderr).contains("PHOENIX-PNP-063"),
            "{command}"
        );
        assert!(!out(&o).contains("evidence=simulator"), "{command}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_top_of_the_feeders_of_the_configuration_decides_where_the_pick_is_judged() {
    // feeders raised 3 mm: a part of 1 mm is touched at 4 and the example profile (0.7) is far under it
    let (o, dir) = job_with("toolpath-hash", "feeder_top_z_mm = 3\n", None, &[]);
    assert_eq!(o.status.code(), Some(1), "{}", out(&o));
    assert!(String::from_utf8_lossy(&o.stderr).contains("PHOENIX-PNP-063"));
    let _ = std::fs::remove_dir_all(&dir);
    // a tolerance that covers the distance lets it through
    let (o, dir) = job_with(
        "toolpath-hash",
        "feeder_top_z_mm = 3\nz_contact_tolerance_mm = 3.5\n",
        None,
        &[],
    );
    assert_eq!(o.status.code(), Some(0), "{}", out(&o));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_heights_of_travel_are_judged_before_the_heights_of_contact() {
    // 7 mm parts do not fit two in a row under the height of travel: that is what is said, not the contact heights that are also wrong here
    let (o, dir) = job_with("toolpath-hash", "default_height_mm = 7\n", None, &[]);
    assert_eq!(o.status.code(), Some(1), "{}", out(&o));
    assert!(String::from_utf8_lossy(&o.stderr).contains("PHOENIX-PNP-062"));
    let _ = std::fs::remove_dir_all(&dir);
}

// the checks of a job before it is sent: feeders, footprints, angles, order and trace

const JOB_PARTS: &str = "ref,val,package,x,y,rot,side\nR1,10k,R,10,10,0,top\nR2,10k,R,20,10,90,top\nC1,100n,C,10,20,0,top\n";
const JOB_FEEDERS: &str = "id,value,package,x,y,count\nF1,10k,R,-20,10,10\nF2,100n,C,-20,20,10\n";

/// A board, its feeders, what each part was given and the plan, as the job of the driver has them.
struct Built {
    board: Vec<Part>,
    specs: Vec<FeederSpec>,
    assigned: Assigned,
    planned: Plan,
}

fn assigned_of(parts: &str, feeders: &str) -> Assigned {
    let board = from_csv(parts).unwrap();
    let base: Vec<Feeder> = feeding::from_csv(feeders)
        .unwrap()
        .iter()
        .map(|f| f.base.clone())
        .collect();
    assign_side(&board, &base, Some(Side::Top))
}

fn built(parts: &str, feeders: &str) -> Built {
    let board = from_csv(parts).unwrap();
    let specs = feeding::from_csv(feeders).unwrap();
    let base: Vec<Feeder> = specs.iter().map(|f| f.base.clone()).collect();
    let assigned = assign_side(&board, &base, Some(Side::Top));
    let planned =
        eh3d_phoenix_pnp::plan::plan(&board, &base, &assigned, &Settings::default()).unwrap();
    Built {
        board,
        specs,
        assigned,
        planned,
    }
}

fn judged(b: &Built, catalog: &Catalog, lots: Option<&[Lot]>) -> Result<(), PnpError> {
    check_job(&JobView {
        board: &b.board,
        specs: &b.specs,
        assigned: &b.assigned,
        plan: &b.planned,
        tables: JobTables { catalog, lots },
        nozzles: 1,
    })
}

fn said(e: &PnpError) -> String {
    e.localized(Lang::En)
}

#[test]
fn a_job_that_is_whole_passes_every_check_of_the_job() {
    let b = built(JOB_PARTS, JOB_FEEDERS);
    assert_eq!(b.planned.placements.len(), 3);
    assert!(check_coverage(&b.assigned, false).is_ok());
    assert!(judged(&b, &Catalog::new(), None).is_ok());
    let mut catalog = Catalog::new();
    catalog
        .add_packages("package,height_mm\nR,1\nC,1\n")
        .unwrap();
    let lots = parse_lots("feeder,lot\nF1,L1\nF2,L2\n").unwrap();
    assert!(judged(&b, &catalog, Some(&lots)).is_ok());
}

#[test]
fn a_feeder_short_of_parts_refuses_the_job_unless_the_person_asks_for_a_partial_one() {
    let short = "id,value,package,x,y,count\nF1,10k,R,-20,10,1\nF2,100n,C,-20,20,10\n";
    let assigned = assigned_of(JOB_PARTS, short);
    assert_eq!(assigned.short, vec![("F1".to_string(), 1)]);
    let e = check_coverage(&assigned, false).unwrap_err();
    assert_eq!(e.code, Code::JobFeederNoStock);
    assert!(
        said(&e).contains("feeder F1 is short of 1 parts"),
        "{}",
        said(&e)
    );
    assert!(said(&e).starts_with("PHOENIX-PNP-065"), "{}", said(&e));
    assert!(check_coverage(&assigned, true).is_ok());
}

#[test]
fn a_part_that_no_feeder_holds_refuses_the_job_with_its_own_code() {
    let only_capacitors = "id,value,package,x,y,count\nF2,100n,C,-20,20,10\n";
    let assigned = assigned_of(JOB_PARTS, only_capacitors);
    assert_eq!(
        assigned.without_feeder,
        vec!["R1".to_string(), "R2".to_string()]
    );
    let e = check_coverage(&assigned, false).unwrap_err();
    assert_eq!(e.code, Code::JobPartNoFeeder);
    assert!(said(&e).contains("R1, R2"), "{}", said(&e));
    assert!(check_coverage(&assigned, true).is_ok());
    // a feeder that is short is said before a part that has no feeder
    let both = Assigned {
        without_feeder: vec!["X1".to_string()],
        short: vec![("F9".to_string(), 2)],
        ..Assigned::default()
    };
    assert_eq!(
        check_coverage(&both, false).unwrap_err().code,
        Code::JobFeederNoStock
    );
}

#[test]
fn a_long_list_in_a_refusal_is_cut_after_eight_names() {
    let many = Assigned {
        without_feeder: (1..=12).map(|n| format!("R{n}")).collect(),
        ..Assigned::default()
    };
    let text = said(&check_coverage(&many, false).unwrap_err());
    assert!(
        text.contains("R1, R2, R3, R4, R5, R6, R7, R8 and 4 more"),
        "{text}"
    );
    assert!(!text.contains("R9"), "{text}");
}

#[test]
fn a_part_with_no_package_has_no_footprint_and_the_job_is_refused() {
    let mut b = built(JOB_PARTS, JOB_FEEDERS);
    b.board[0].package = "  ".to_string();
    let e = judged(&b, &Catalog::new(), None).unwrap_err();
    assert_eq!(e.code, Code::JobPartNoFootprint);
    assert!(said(&e).contains("R1 has no package"), "{}", said(&e));
}

#[test]
fn a_package_that_no_table_describes_is_refused_only_when_tables_were_given() {
    let b = built(JOB_PARTS, JOB_FEEDERS);
    let mut catalog = Catalog::new();
    catalog.add_packages("package,height_mm\nR,1\n").unwrap();
    let e = judged(&b, &catalog, None).unwrap_err();
    assert_eq!(e.code, Code::JobPartNoFootprint);
    assert!(
        said(&e).contains("C1 (C) is in none of the tables"),
        "{}",
        said(&e)
    );
    // with no table at all the heights come from the default of the configuration and nothing is said of the footprints
    assert!(judged(&b, &Catalog::new(), None).is_ok());
    // a table of parts that names the kind is as good as the one of packages
    catalog
        .add_parts("value,package,height_mm\n100n,C,0.5\n")
        .unwrap();
    assert!(judged(&b, &catalog, None).is_ok());
}

#[test]
fn an_angle_that_is_not_a_valid_angle_refuses_the_job() {
    let mut b = built(JOB_PARTS, JOB_FEEDERS);
    b.board[1].rotation = f64::NAN;
    let e = judged(&b, &Catalog::new(), None).unwrap_err();
    assert_eq!(e.code, Code::JobRotationBad);
    assert!(said(&e).contains("R2 has the rotation"), "{}", said(&e));
    let mut b = built(JOB_PARTS, JOB_FEEDERS);
    b.board[0].rotation = 400.0;
    assert_eq!(
        judged(&b, &Catalog::new(), None).unwrap_err().code,
        Code::JobRotationBad
    );
    let mut b = built(JOB_PARTS, JOB_FEEDERS);
    b.planned.placements[0].nozzle_pick_deg = f64::INFINITY;
    let e = judged(&b, &Catalog::new(), None).unwrap_err();
    assert_eq!(e.code, Code::JobRotationBad);
    assert!(
        said(&e).contains("angle of the nozzle at the pick"),
        "{}",
        said(&e)
    );
    let mut b = built(JOB_PARTS, JOB_FEEDERS);
    b.specs[0].tape_rotation = f64::NAN;
    let e = judged(&b, &Catalog::new(), None).unwrap_err();
    assert_eq!(e.code, Code::JobRotationBad);
    assert!(
        said(&e).contains("feeder F1: the rotation of the tape"),
        "{}",
        said(&e)
    );
}

#[test]
fn an_order_that_is_not_the_board_refuses_the_job() {
    // a part that the plan lost
    let mut b = built(JOB_PARTS, JOB_FEEDERS);
    let lost = b.planned.placements.pop().unwrap().reference;
    let e = judged(&b, &Catalog::new(), None).unwrap_err();
    assert_eq!(e.code, Code::JobOrderBad);
    assert!(
        said(&e).contains(&format!("{lost} is not in the plan")),
        "{}",
        said(&e)
    );
    // a part that is placed twice
    let mut b = built(JOB_PARTS, JOB_FEEDERS);
    let again = b.planned.placements[0].clone();
    b.planned.placements.push(again.clone());
    let e = judged(&b, &Catalog::new(), None).unwrap_err();
    assert_eq!(e.code, Code::JobOrderBad);
    assert!(
        said(&e).contains(&format!("{} is placed 2 times", again.reference)),
        "{}",
        said(&e)
    );
    // a place for a part that is not on the board
    let mut b = built(JOB_PARTS, JOB_FEEDERS);
    b.planned.placements[0].reference = "X9".to_string();
    let e = judged(&b, &Catalog::new(), None).unwrap_err();
    assert_eq!(e.code, Code::JobOrderBad);
    assert!(
        said(&e).contains("X9 is in the plan and not on the board"),
        "{}",
        said(&e)
    );
}

#[test]
fn a_nozzle_or_a_batch_that_the_plan_does_not_have_refuses_the_job() {
    let mut b = built(JOB_PARTS, JOB_FEEDERS);
    b.planned.placements[0].nozzle = 3;
    let e = judged(&b, &Catalog::new(), None).unwrap_err();
    assert_eq!(e.code, Code::JobOrderBad);
    assert!(
        said(&e).contains("nozzle 3 is not one of the 1 of the head"),
        "{}",
        said(&e)
    );
    // a batch beyond the last one
    let mut b = built(JOB_PARTS, JOB_FEEDERS);
    b.planned.placements[0].batch = 9;
    assert_eq!(
        judged(&b, &Catalog::new(), None).unwrap_err().code,
        Code::JobOrderBad
    );
    // batches that go back
    let mut b = built(JOB_PARTS, JOB_FEEDERS);
    b.planned.placements[0].batch = 2;
    let e = judged(&b, &Catalog::new(), None).unwrap_err();
    assert_eq!(e.code, Code::JobOrderBad);
    assert!(
        said(&e).contains("is out of the order of the 3 batches"),
        "{}",
        said(&e)
    );
    // one nozzle used twice in a batch
    let mut b = built(JOB_PARTS, JOB_FEEDERS);
    b.planned.placements[1].batch = 0;
    let e = judged(&b, &Catalog::new(), None).unwrap_err();
    assert_eq!(e.code, Code::JobOrderBad);
    assert!(
        said(&e).contains("nozzle 0 is used twice in batch 0"),
        "{}",
        said(&e)
    );
}

#[test]
fn a_feeder_with_no_lot_breaks_the_trace_only_when_the_lots_are_asked_for() {
    let b = built(JOB_PARTS, JOB_FEEDERS);
    let lots = parse_lots("feeder,lot\nF1,L1\nF7,L7\n").unwrap();
    let e = judged(&b, &Catalog::new(), Some(&lots)).unwrap_err();
    assert_eq!(e.code, Code::JobTraceBroken);
    assert!(said(&e).contains("feeder F2 has no lot"), "{}", said(&e));
    assert!(!said(&e).contains("F1 has no lot"), "{}", said(&e));
    // no table of lots, no demand
    assert!(judged(&b, &Catalog::new(), None).is_ok());
    // an empty table asks for the trace and has nothing in it
    assert_eq!(
        judged(&b, &Catalog::new(), Some(&[])).unwrap_err().code,
        Code::JobTraceBroken
    );
}

#[test]
fn the_first_check_that_is_not_passed_is_the_one_that_is_said() {
    // no package and a bad angle: the footprint comes first
    let mut b = built(JOB_PARTS, JOB_FEEDERS);
    b.board[0].package = String::new();
    b.board[1].rotation = f64::NAN;
    assert_eq!(
        judged(&b, &Catalog::new(), None).unwrap_err().code,
        Code::JobPartNoFootprint
    );
    // a bad angle and a lost part: the angle comes first
    let mut b = built(JOB_PARTS, JOB_FEEDERS);
    b.board[1].rotation = f64::NAN;
    b.planned.placements.pop();
    assert_eq!(
        judged(&b, &Catalog::new(), None).unwrap_err().code,
        Code::JobRotationBad
    );
}

#[test]
fn the_codes_of_the_checks_of_a_job_say_their_meaning_in_the_eight_languages() {
    for (code, number) in [
        (Code::JobFeederNoStock, 65),
        (Code::JobPartNoFeeder, 66),
        (Code::JobPartNoFootprint, 67),
        (Code::JobRotationBad, 68),
        (Code::JobOrderBad, 69),
        (Code::JobTraceBroken, 70),
        (Code::JobNoTables, 71),
    ] {
        assert_eq!(code.number(), number);
        assert_eq!(code.label(), format!("PHOENIX-PNP-{number:03}"));
        assert!(Code::ALL.contains(&code));
        let said: std::collections::BTreeSet<&str> =
            Lang::ALL.iter().map(|l| code.message(*l)).collect();
        assert_eq!(said.len(), 8, "{}", code.label());
        assert!(said.iter().all(|s| !s.is_empty()));
        // every one of them says that the job is not started
        assert!(code.message(Lang::En).ends_with("the job is not started"));
    }
}

/// The example feeders, in a table of their own with a line left out or changed.
const EXAMPLE_FEEDERS: &str = "id,value,package,x,y,count\nF1,10k,R_0603,-20,10,100\nF2,100n,C_0603,-20,20,100\nF3,MCU,QFN-32,-20,40,10\nF4,LED,LED_0603,-20,50,50\n";

/// Runs a command of the job on the example board with a table of feeders of its own and the given extra arguments. The folder with the files is returned to be removed.
fn job_with_feeders(command: &str, feeders: &str, extra: &[&str]) -> (Output, PathBuf) {
    static COUNTER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let dir = temp(&format!("jc_{}_{n}", command.replace('-', "_")));
    let table = dir.join("feeders.csv");
    std::fs::write(&table, feeders).unwrap();
    let mut args = vec![command, "examples/board.pos", p(&table), PROFILE];
    args.extend(extra);
    (run(&args), dir)
}

#[test]
fn a_feeder_short_of_parts_stops_both_commands_with_exit_1_and_sends_nothing() {
    let short = EXAMPLE_FEEDERS.replace("F1,10k,R_0603,-20,10,100", "F1,10k,R_0603,-20,10,2");
    assert_ne!(short, EXAMPLE_FEEDERS);
    for command in ["driver-run", "toolpath-hash"] {
        let dir = temp(&format!("jc_script_{}", command.replace('-', "_")));
        let script = dir.join("lines.gcode");
        let (o, work) = job_with_feeders(command, &short, &["--script-out", p(&script)]);
        assert_eq!(o.status.code(), Some(1), "{command}: {}", out(&o));
        let err = String::from_utf8_lossy(&o.stderr).into_owned();
        assert!(err.contains("PHOENIX-PNP-065"), "{command}: {err}");
        assert!(
            err.contains("feeder F1 is short of 1 parts"),
            "{command}: {err}"
        );
        assert!(!out(&o).contains("evidence=simulator"), "{}", out(&o));
        assert!(!script.exists(), "a job that is refused writes no lines");
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&work);
    }
    // the refusal is said in the language that was asked
    let (o, work) = job_with_feeders("driver-run", &short, &["--lang", "de"]);
    assert!(String::from_utf8_lossy(&o.stderr).contains(Code::JobFeederNoStock.message(Lang::De)));
    let _ = std::fs::remove_dir_all(&work);
}

#[test]
fn a_part_with_no_feeder_stops_the_job_unless_it_is_partial() {
    let without = EXAMPLE_FEEDERS.replace("F3,MCU,QFN-32,-20,40,10\n", "");
    assert_ne!(without, EXAMPLE_FEEDERS);
    let (o, work) = job_with_feeders("toolpath-hash", &without, &[]);
    assert_eq!(o.status.code(), Some(1), "{}", out(&o));
    let err = String::from_utf8_lossy(&o.stderr).into_owned();
    assert!(err.contains("PHOENIX-PNP-066"), "{err}");
    assert!(err.contains("U1"), "{err}");
    let _ = std::fs::remove_dir_all(&work);
    // with --partial the job is the one of the parts that can be placed
    let (o, work) = job_with_feeders("toolpath-hash", &without, &["--partial"]);
    assert_eq!(o.status.code(), Some(0), "{}", out(&o));
    assert!(out(&o).contains("lines_sha256"), "{}", out(&o));
    let _ = std::fs::remove_dir_all(&work);
}

#[test]
fn a_package_in_none_of_the_tables_stops_the_job_with_exit_1() {
    let dir = temp("jc_footprint");
    let table = dir.join("packages.csv");
    std::fs::write(
        &table,
        "package,height_mm\nR_0603,0.5\nC_0603,0.5\nLED_0603,0.5\n",
    )
    .unwrap();
    for command in ["driver-run", "toolpath-hash"] {
        let (o, work) = job_with_feeders(command, EXAMPLE_FEEDERS, &["--packages", p(&table)]);
        assert_eq!(o.status.code(), Some(1), "{command}: {}", out(&o));
        let err = String::from_utf8_lossy(&o.stderr).into_owned();
        assert!(err.contains("PHOENIX-PNP-067"), "{command}: {err}");
        assert!(
            err.contains("U1 (QFN-32) is in none of the tables"),
            "{command}: {err}"
        );
        let _ = std::fs::remove_dir_all(&work);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_table_of_lots_with_a_feeder_missing_stops_the_job_and_a_whole_one_lets_it_through() {
    let dir = temp("jc_lots");
    let missing = dir.join("missing.csv");
    std::fs::write(&missing, "feeder,lot\nF1,L1\nF3,L3\n").unwrap();
    let whole = dir.join("whole.csv");
    std::fs::write(&whole, "feeder,lot\nF1,L1\nF2,L2\nF3,L3\n").unwrap();
    for command in ["driver-run", "toolpath-hash"] {
        let (o, work) = job_with_feeders(command, EXAMPLE_FEEDERS, &["--lots", p(&missing)]);
        assert_eq!(o.status.code(), Some(1), "{command}: {}", out(&o));
        let err = String::from_utf8_lossy(&o.stderr).into_owned();
        assert!(err.contains("PHOENIX-PNP-070"), "{command}: {err}");
        assert!(err.contains("feeder F2 has no lot"), "{command}: {err}");
        let _ = std::fs::remove_dir_all(&work);
        let (o, work) = job_with_feeders(command, EXAMPLE_FEEDERS, &["--lots", p(&whole)]);
        assert_eq!(o.status.code(), Some(0), "{command}: {}", out(&o));
        let _ = std::fs::remove_dir_all(&work);
    }
    // a table of lots that is not one is a plain error, not a refusal of the job
    let bad = dir.join("bad.csv");
    std::fs::write(&bad, "nothing,here\n1,2\n").unwrap();
    let (o, work) = job_with_feeders("toolpath-hash", EXAMPLE_FEEDERS, &["--lots", p(&bad)]);
    assert_eq!(o.status.code(), Some(1), "{}", out(&o));
    let err = String::from_utf8_lossy(&o.stderr).into_owned();
    assert!(!err.contains("PHOENIX-PNP-070"), "{err}");
    let _ = std::fs::remove_dir_all(&work);
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- a job is never validated without a table of packages or of parts

/// The example files of a job, with the extra arguments, run as they are given: no table is added.
fn job_bare(command: &str, extra: &[&str]) -> Output {
    let mut args = vec![
        command,
        "examples/board.pos",
        "examples/feeders.csv",
        PROFILE,
    ];
    args.extend(extra);
    run_bare(&args)
}

fn stderr_of(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

#[test]
fn a_job_with_no_table_of_packages_or_of_parts_is_refused_by_both_commands_with_exit_1_and_nothing_written(
) {
    let dir = temp("no_tables");
    for command in ["driver-run", "toolpath-hash"] {
        let script = dir.join(format!("{command}.gcode"));
        let o = job_bare(command, &["--script-out", p(&script)]);
        assert_eq!(o.status.code(), Some(1), "{command}: {}", stderr_of(&o));
        let err = stderr_of(&o);
        assert!(err.contains("PHOENIX-PNP-071"), "{command}: {err}");
        assert!(
            err.contains("--packages") && err.contains("--catalog"),
            "{command}: {err}"
        );
        assert!(!out(&o).contains("evidence=simulator"), "{command}");
        assert!(!out(&o).contains("lines_sha256"), "{command}");
        assert!(
            !script.exists(),
            "{command}: a job that is refused writes no lines"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_missing_table_is_said_in_the_eight_languages() {
    for lang in Lang::ALL {
        let o = job_bare("toolpath-hash", &["--lang", lang.code()]);
        assert_eq!(o.status.code(), Some(1), "{}", lang.code());
        let err = stderr_of(&o);
        assert!(err.contains("PHOENIX-PNP-071"), "{}: {err}", lang.code());
        assert!(
            err.contains(Code::JobNoTables.message(lang)),
            "{}: {err}",
            lang.code()
        );
    }
}

#[test]
fn either_table_is_enough_and_a_table_with_nothing_in_it_is_none() {
    for table in [
        ["--packages", "examples/packages.csv"],
        ["--catalog", "examples/catalog.csv"],
    ] {
        for command in ["driver-run", "toolpath-hash"] {
            let o = job_bare(command, &table);
            assert_eq!(
                o.status.code(),
                Some(0),
                "{command} {table:?}: {}{}",
                out(&o),
                stderr_of(&o)
            );
        }
    }
    let dir = temp("empty_tables");
    let empty_packages = dir.join("packages.csv");
    std::fs::write(&empty_packages, "package,height_mm\n").unwrap();
    let empty_parts = dir.join("parts.csv");
    std::fs::write(&empty_parts, "value,package,height_mm\n").unwrap();
    for table in [
        ["--packages", p(&empty_packages)],
        ["--catalog", p(&empty_parts)],
    ] {
        let o = job_bare("toolpath-hash", &table);
        assert_eq!(o.status.code(), Some(1), "{table:?}: {}", stderr_of(&o));
        assert!(stderr_of(&o).contains("PHOENIX-PNP-071"), "{table:?}");
    }
    // one with rows next to one with none still describes the parts
    let o = job_bare(
        "toolpath-hash",
        &[
            "--packages",
            "examples/packages.csv",
            "--catalog",
            p(&empty_parts),
        ],
    );
    assert_eq!(o.status.code(), Some(0), "{}", stderr_of(&o));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_missing_table_is_judged_after_the_arguments_and_the_profile_and_before_the_files() {
    // too few arguments and a profile that is not there are the mistakes of the person: exit 2
    assert_eq!(
        run_bare(&[
            "toolpath-hash",
            "examples/board.pos",
            "examples/feeders.csv"
        ])
        .status
        .code(),
        Some(2)
    );
    assert_eq!(
        run_bare(&[
            "toolpath-hash",
            "examples/board.pos",
            "examples/feeders.csv",
            "no_such_profile.cfg"
        ])
        .status
        .code(),
        Some(1)
    );
    // with a profile and no table the job is refused before its files are read, whatever they are
    let o = run_bare(&[
        "toolpath-hash",
        "no_such_parts.pos",
        "no_such_feeders.csv",
        PROFILE,
    ]);
    assert_eq!(o.status.code(), Some(1), "{}", stderr_of(&o));
    assert!(stderr_of(&o).contains("PHOENIX-PNP-071"));
    // and with a table the same files are the mistake that they are
    let o = run_bare(&[
        "toolpath-hash",
        "no_such_parts.pos",
        "no_such_feeders.csv",
        PROFILE,
        "--packages",
        "examples/packages.csv",
    ]);
    assert_eq!(o.status.code(), Some(1), "{}", stderr_of(&o));
    // no table comes before a feeder that is short of parts: the job is not even read
    let dir = temp("no_tables_short");
    let feeders = dir.join("feeders.csv");
    std::fs::write(
        &feeders,
        EXAMPLE_FEEDERS.replace("F1,10k,R_0603,-20,10,100", "F1,10k,R_0603,-20,10,2"),
    )
    .unwrap();
    let o = run_bare(&["driver-run", "examples/board.pos", p(&feeders), PROFILE]);
    assert_eq!(o.status.code(), Some(1));
    assert!(
        stderr_of(&o).contains("PHOENIX-PNP-071"),
        "{}",
        stderr_of(&o)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_library_asks_for_a_table_with_a_row_and_the_plain_planning_stays_open() {
    let none = Catalog::new();
    let tables = JobTables {
        catalog: &none,
        lots: None,
    };
    let e = require_tables(&tables).unwrap_err();
    assert_eq!(e.code, Code::JobNoTables);
    assert_eq!(e.code.label(), "PHOENIX-PNP-071");
    let mut packages = Catalog::new();
    packages
        .add_packages("package,height_mm\nR_0603,0.5\n")
        .unwrap();
    assert!(require_tables(&JobTables {
        catalog: &packages,
        lots: None
    })
    .is_ok());
    let mut parts = Catalog::new();
    parts
        .add_parts("value,package,height_mm\n10k,R_0603,0.5\n")
        .unwrap();
    assert!(require_tables(&JobTables {
        catalog: &parts,
        lots: None
    })
    .is_ok());
    // a table with only its header is no table
    let mut header = Catalog::new();
    header.add_packages("package,height_mm\n").unwrap();
    assert!(require_tables(&JobTables {
        catalog: &header,
        lots: None
    })
    .is_err());
}

#[test]
fn whichever_tables_are_given_the_job_is_started_only_with_one_that_has_a_row() {
    // a fixed seed: the same cases every run
    let mut state: u64 = 0x39_0071;
    let mut next = move || {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (state >> 33) as usize
    };
    let dir = temp("no_tables_fuzz");
    let empty_packages = dir.join("packages.csv");
    std::fs::write(&empty_packages, "package,height_mm\n").unwrap();
    let empty_parts = dir.join("parts.csv");
    std::fs::write(&empty_parts, "value,package,height_mm\n").unwrap();
    for case in 0..24 {
        let command = ["driver-run", "toolpath-hash"][next() % 2];
        let lang = Lang::ALL[next() % 8];
        // none, packages, catalog, both, an empty one of each, and an empty one next to a whole one
        let (extra, whole): (Vec<&str>, bool) = match next() % 7 {
            0 => (vec![], false),
            1 => (vec!["--packages", "examples/packages.csv"], true),
            2 => (vec!["--catalog", "examples/catalog.csv"], true),
            3 => (
                vec![
                    "--packages",
                    "examples/packages.csv",
                    "--catalog",
                    "examples/catalog.csv",
                ],
                true,
            ),
            4 => (vec!["--packages", p(&empty_packages)], false),
            5 => (vec!["--catalog", p(&empty_parts)], false),
            _ => (
                vec![
                    "--catalog",
                    p(&empty_parts),
                    "--packages",
                    "examples/packages.csv",
                ],
                true,
            ),
        };
        let mut args = extra.clone();
        args.extend(["--lang", lang.code()]);
        let o = job_bare(command, &args);
        let said = format!("case {case}: {command} {args:?}: {}", stderr_of(&o));
        if whole {
            assert_eq!(o.status.code(), Some(0), "{said}");
        } else {
            assert_eq!(o.status.code(), Some(1), "{said}");
            assert!(
                stderr_of(&o).contains(Code::JobNoTables.message(lang)),
                "{said}"
            );
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- the height of the place of each part, measured from the bed

fn placement_at(reference: &str) -> Placement {
    Placement {
        reference: reference.into(),
        feeder: "F1".into(),
        pick: (-20.0, 10.0),
        x: 10.0,
        y: 20.0,
        rotation: 0.0,
        nozzle_pick_deg: 0.0,
        nozzle_place_deg: 0.0,
        nozzle: 0,
        batch: 0,
        z_place: None,
    }
}

#[test]
fn the_height_of_the_place_of_each_part_is_the_board_plus_the_part() {
    let mut placements = vec![placement_at("R1"), placement_at("C1"), placement_at("U1")];
    let placed = vec![
        at("R1", 0.5, (0.0, 0.0), (0.0, 0.0), None),
        at("C1", 0.5, (0.0, 0.0), (0.0, 0.0), None),
        at("U1", 0.9, (0.0, 0.0), (0.0, 0.0), None),
    ];
    assign_place_heights(&mut placements, &placed, 1.6).unwrap();
    let z: Vec<Option<f64>> = placements.iter().map(|p| p.z_place).collect();
    assert_eq!(z, vec![Some(2.1), Some(2.1), Some(2.5)]);
    // with another board the same parts are put down higher or lower, each by the same amount
    assign_place_heights(&mut placements, &placed, 3.2).unwrap();
    assert_eq!(placements[2].z_place, Some(3.2 + 0.9));
    // no placements and no parts is no work
    assert!(assign_place_heights(&mut [], &[], 1.6).is_ok());
}

#[test]
fn a_height_that_is_not_a_number_or_a_list_that_does_not_fit_gives_no_height_at_all() {
    let placed = vec![
        at("R1", 0.5, (0.0, 0.0), (0.0, 0.0), None),
        at("C1", f64::NAN, (0.0, 0.0), (0.0, 0.0), None),
    ];
    let mut placements = vec![placement_at("R1"), placement_at("C1")];
    let e = assign_place_heights(&mut placements, &placed, 1.6).unwrap_err();
    assert_eq!(e.code, Code::ZPlaceOffContact);
    assert!(e.to_string().contains("C1"), "{e}");
    // nothing was given, not even to the part that was fine
    assert!(placements.iter().all(|p| p.z_place.is_none()));
    // a thickness that is not a number gives none either
    let ok = vec![at("R1", 0.5, (0.0, 0.0), (0.0, 0.0), None)];
    let mut one = vec![placement_at("R1")];
    assert!(assign_place_heights(&mut one, &ok, f64::INFINITY).is_err());
    assert!(one[0].z_place.is_none());
    // a list with another number of parts than of placements is not the job
    let mut one = vec![placement_at("R1")];
    let two = vec![
        at("R1", 0.5, (0.0, 0.0), (0.0, 0.0), None),
        at("C1", 0.5, (0.0, 0.0), (0.0, 0.0), None),
    ];
    let e = assign_place_heights(&mut one, &two, 1.6).unwrap_err();
    assert_eq!(e.code, Code::ZPlaceOffContact);
    assert!(one[0].z_place.is_none());
}

#[test]
fn a_placement_with_its_own_height_is_put_down_there_and_one_without_takes_the_one_of_the_profile()
{
    let profile = eh3d_phoenix_pnp::gcodedriver::DriverProfile::parse(&marlin_text()).unwrap();
    let plain = placement_at("R1");
    let mut own = placement_at("R1");
    own.z_place = Some(3.1);
    let lines = eh3d_phoenix_pnp::toolpath::script(&profile, std::slice::from_ref(&plain)).unwrap();
    assert!(lines.iter().any(|l| l.contains("Z2.300")), "{lines:?}");
    assert!(!lines.iter().any(|l| l.contains("Z3.100")), "{lines:?}");
    let lines = eh3d_phoenix_pnp::toolpath::script(&profile, &[own.clone()]).unwrap();
    assert!(lines.iter().any(|l| l.contains("Z3.100")), "{lines:?}");
    assert!(!lines.iter().any(|l| l.contains("Z2.300")), "{lines:?}");
    // the height of the pick and the height of travel are the ones of the profile in both
    assert!(lines.iter().any(|l| l.contains("Z0.700")), "{lines:?}");
    assert!(lines.iter().any(|l| l.contains("Z10.000")), "{lines:?}");
    // a part with its height and a part without it, one after the other
    let both = eh3d_phoenix_pnp::toolpath::script(&profile, &[plain, own]).unwrap();
    assert!(both.iter().any(|l| l.contains("Z2.300")), "{both:?}");
    assert!(both.iter().any(|l| l.contains("Z3.100")), "{both:?}");
    // a height outside the limits of Z of the profile, or one that is not a number, is refused
    for bad in [41.0, -1.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let mut p = placement_at("R1");
        p.z_place = Some(bad);
        assert!(
            eh3d_phoenix_pnp::toolpath::script(&profile, &[p]).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn the_height_per_part_is_off_by_default_and_is_a_key_that_is_read_and_checked() {
    assert!(!MachineConfig::parse("").unwrap().z_place_per_part);
    assert!(
        MachineConfig::parse("z_place_per_part = yes\n")
            .unwrap()
            .z_place_per_part
    );
    assert!(
        !MachineConfig::parse("z_place_per_part = off\n")
            .unwrap()
            .z_place_per_part
    );
    assert!(MachineConfig::parse("z_place_per_part = maybe\n").is_err());
    assert!(eh3d_phoenix_pnp::config::KEYS.contains(&"z_place_per_part"));
    // the example file says the default and is read as the default
    let example = std::fs::read_to_string(root().join("examples/machine.cfg")).unwrap();
    assert!(example.contains("z_place_per_part = no"));
    assert!(!MachineConfig::parse(&example).unwrap().z_place_per_part);
}

/// The script that `toolpath-hash` writes for the example board with the given settings and table of packages.
fn script_with(settings: &str, table: &str, name: &str) -> (Output, String, PathBuf) {
    let dir = temp(name);
    let script = dir.join("lines.gcode");
    let (o, work) = job_with(
        "toolpath-hash",
        settings,
        Some(table),
        &["--script-out", p(&script)],
    );
    let text = std::fs::read_to_string(&script).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&work);
    (o, text, dir)
}

const REAL_HEIGHTS: &str = "package,height_mm\nR_0603,0.5\nC_0603,0.5\nLED_0603,0.6\nQFN-32,0.9\n";

#[test]
fn with_the_height_per_part_each_part_is_put_down_at_its_own_height_and_without_it_at_the_one_of_the_profile(
) {
    let (o, off, dir) = script_with("", REAL_HEIGHTS, "zpp_off");
    assert_eq!(o.status.code(), Some(0), "{}", out(&o));
    assert!(off.contains("Z2.300"), "{off}");
    assert!(!off.contains("Z2.100") && !off.contains("Z2.500"), "{off}");
    let _ = std::fs::remove_dir_all(&dir);
    let (o, on, dir) = script_with("z_place_per_part = yes\n", REAL_HEIGHTS, "zpp_on");
    assert_eq!(o.status.code(), Some(0), "{}", out(&o));
    // the board is 1.6 and the parts are 0.5 and 0.9 tall
    assert!(on.contains("Z2.100") && on.contains("Z2.500"), "{on}");
    assert!(!on.contains("Z2.300"), "{on}");
    // the same lines every time, and others than the ones of the one height
    let (_, again, dir2) = script_with("z_place_per_part = yes\n", REAL_HEIGHTS, "zpp_again");
    assert_eq!(on, again);
    assert_ne!(on, off);
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&dir2);
    // `no` is the default: the same lines as with no key
    let (_, said_no, dir) = script_with("z_place_per_part = no\n", REAL_HEIGHTS, "zpp_no");
    assert_eq!(said_no, off);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_height_per_part_lets_through_parts_that_the_one_height_of_the_profile_refuses_and_nothing_else(
) {
    // every part 5 mm tall: the nozzle touches it at 6.6 on the board, and the example profile says 2.3
    let table = "package,height_mm\nR_0603,5\nC_0603,5\nLED_0603,5\nQFN-32,5\n";
    let dir = temp("zpp_tall");
    let prof = dir.join("tall.cfg");
    let text = marlin_text()
        .replace("z_pick_mm = 0.7", "z_pick_mm = 5")
        .replace("z_travel_mm = 10", "z_travel_mm = 30");
    std::fs::write(&prof, text).unwrap();
    let packages = dir.join("packages.csv");
    std::fs::write(&packages, table).unwrap();
    let off = dir.join("off.cfg");
    std::fs::write(&off, "").unwrap();
    let on = dir.join("on.cfg");
    std::fs::write(&on, "z_place_per_part = yes\n").unwrap();
    let script = dir.join("lines.gcode");
    let job = |config: &Path, extra: &[&str]| {
        let mut args = vec![
            "toolpath-hash",
            "examples/board.pos",
            "examples/feeders.csv",
            p(&prof),
            "--packages",
            p(&packages),
            "--config",
            p(config),
        ];
        args.extend(extra);
        run(&args)
    };
    let refused = job(&off, &[]);
    assert_eq!(refused.status.code(), Some(1), "{}", out(&refused));
    assert!(stderr_of(&refused).contains("PHOENIX-PNP-064"));
    let o = job(&on, &["--script-out", p(&script)]);
    assert_eq!(o.status.code(), Some(0), "{}{}", out(&o), stderr_of(&o));
    let lines = std::fs::read_to_string(&script).unwrap();
    assert!(
        lines.contains("Z6.600") && !lines.contains("Z2.300"),
        "{lines}"
    );
    // a pick that is not at the height of the part is still refused
    let low = dir.join("low.cfg");
    std::fs::write(
        &low,
        marlin_text()
            .replace("z_pick_mm = 0.7", "z_pick_mm = 0.1")
            .replace("z_travel_mm = 10", "z_travel_mm = 30"),
    )
    .unwrap();
    let o = run(&[
        "toolpath-hash",
        "examples/board.pos",
        "examples/feeders.csv",
        p(&low),
        "--packages",
        p(&packages),
        "--config",
        p(&on),
    ]);
    assert_eq!(o.status.code(), Some(1), "{}", out(&o));
    assert!(
        stderr_of(&o).contains("PHOENIX-PNP-063"),
        "{}",
        stderr_of(&o)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_height_per_part_does_not_relax_the_checks_of_the_heights_of_travel() {
    // a part too tall for the height of travel (PHOENIX-PNP-061), by both commands
    for command in ["driver-run", "toolpath-hash"] {
        let (o, dir) = job_with(
            command,
            "board_thickness_mm = 9\nz_place_per_part = yes\n",
            None,
            &[],
        );
        assert_eq!(o.status.code(), Some(1), "{command}: {}", out(&o));
        assert!(stderr_of(&o).contains("PHOENIX-PNP-061"), "{command}");
        let _ = std::fs::remove_dir_all(&dir);
    }
    // a tall part that the head would hit on its way (PHOENIX-PNP-062), with `z_check_uses_positions` as it was
    let table = "package,height_mm,body_long_mm,body_short_mm\nPA,5,2,1\nPB,5,2,1\n";
    let careful = two_tall_parts(
        "zpp_far_careful",
        "z_place_per_part = yes\n",
        table,
        &marlin_text(),
    );
    assert_eq!(careful.status.code(), Some(1), "{}", out(&careful));
    assert!(stderr_of(&careful).contains("PHOENIX-PNP-062"));
    // the key that looks at the places is read as before
    assert!(
        !MachineConfig::parse("z_place_per_part = yes\n")
            .unwrap()
            .z_check_uses_positions
    );
}

#[test]
fn whatever_the_heights_of_the_parts_each_one_is_put_down_at_the_board_plus_its_own_height() {
    // a fixed seed: the same heights every run
    let mut state: u64 = 0x39_0206;
    let mut next = move || {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (state >> 33) as usize
    };
    // the library, with many parts and any height from 0 to 20 mm
    for _ in 0..50 {
        let count = 1 + next() % 40;
        let heights: Vec<f64> = (0..count).map(|_| (next() % 2001) as f64 / 100.0).collect();
        let board = (1 + next() % 200) as f64 / 10.0;
        let placed: Vec<PlacedPart> = heights
            .iter()
            .enumerate()
            .map(|(i, h)| at(&format!("R{i}"), *h, (0.0, 0.0), (0.0, 0.0), None))
            .collect();
        let mut placements: Vec<Placement> =
            (0..count).map(|i| placement_at(&format!("R{i}"))).collect();
        assign_place_heights(&mut placements, &placed, board).unwrap();
        for (placement, h) in placements.iter().zip(&heights) {
            assert_eq!(placement.z_place, Some(board + h));
            assert!(placement.z_place.unwrap() >= board);
        }
        // a taller part is never put down lower than a flatter one
        for a in 0..count {
            for b in 0..count {
                if heights[a] > heights[b] {
                    assert!(placements[a].z_place > placements[b].z_place);
                }
            }
        }
    }
    // the command, with heights that the pick of the profile allows (0.7 within 0.5)
    let dir = temp("zpp_fuzz");
    for round in 0..8 {
        let (r, c, u) = (30 + next() % 80, 30 + next() % 80, 30 + next() % 80);
        let table = format!(
            "package,height_mm\nR_0603,{:.2}\nC_0603,{:.2}\nLED_0603,0.60\nQFN-32,{:.2}\n",
            r as f64 / 100.0,
            c as f64 / 100.0,
            u as f64 / 100.0
        );
        let script = dir.join(format!("lines{round}.gcode"));
        let (o, work) = job_with(
            "toolpath-hash",
            "z_place_per_part = yes\n",
            Some(table.as_str()),
            &["--script-out", p(&script)],
        );
        assert_eq!(
            o.status.code(),
            Some(0),
            "round {round}: {}{}",
            out(&o),
            stderr_of(&o)
        );
        let lines = std::fs::read_to_string(&script).unwrap();
        for h in [r, c, u] {
            let want = format!("Z{:.3}", 1.6 + h as f64 / 100.0);
            assert!(
                lines.contains(&want),
                "round {round}: {want} is not in {lines}"
            );
        }
        let _ = std::fs::remove_dir_all(&work);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_tip_that_hangs_lower_takes_room_off_the_height_of_travel_and_a_shorter_one_gives_none() {
    let one = |height: f64, tip: f64| {
        let mut part = at("A", height, (0.0, 0.0), (0.0, 0.0), None);
        part.tip_z_mm = tip;
        part
    };
    // alone: the board 1.6 + the part 7 + the margin 1 = 9.6 under 10, but not under 10 less 0.5
    assert!(check_heights_at(10.0, 1.6, 1.0, &[one(7.0, 0.0)], false).is_ok());
    let e = check_heights_at(10.0, 1.6, 1.0, &[one(7.0, 0.5)], false)
        .unwrap_err()
        .to_string();
    assert!(
        e.contains("PHOENIX-PNP-061") && e.contains("hangs lower"),
        "{e}"
    );
    assert!(check_heights_at(10.0, 1.6, 1.0, &[one(7.5, -2.0)], false).is_err());
    // against a part placed before: 3 mm stands up to 5.6, and a part of 4 mm is carried down to 6, or to 5.5 on the longer tip
    let before = one(3.0, 0.0);
    assert!(check_heights_at(10.0, 1.6, 1.0, &[before.clone(), one(4.0, 0.0)], false).is_ok());
    let e = check_heights_at(10.0, 1.6, 1.0, &[before, one(4.0, 0.5)], false)
        .unwrap_err()
        .to_string();
    assert!(e.contains("PHOENIX-PNP-062"), "{e}");
}

#[test]
fn strips_and_trays_are_taken_only_when_asked_and_each_part_at_its_own_place() {
    let table = "id,value,package,x,y,count,kind,cols,rows,pitch_x,pitch_y,pitch\n\
F1,10k,R_0603,-40,10,100,strip,,,,,4\n\
F2,100n,C_0603,-20,20,2,tray,2,1,5,5,\n\
F3,MCU,QFN-32,-20,40,10,tape,,,,,\n\
F4,LED,LED_0603,-20,50,50,tape,,,,,\n";
    // off by default: the refusal of before
    let (o, work) = job_with_feeders("toolpath-hash", table, &[]);
    assert_eq!(o.status.code(), Some(1), "{}", out(&o));
    assert!(String::from_utf8_lossy(&o.stderr).contains("tape, tube and bulk feeders only"));
    let _ = std::fs::remove_dir_all(&work);

    let dir = temp("moving");
    let cfg = dir.join("machine.cfg");
    std::fs::write(&cfg, "driver_moving_feeders = yes\n").unwrap();
    let script = dir.join("lines.gcode");
    let (o, work) = job_with_feeders(
        "toolpath-hash",
        table,
        &["--config", p(&cfg), "--script-out", p(&script)],
    );
    assert_eq!(
        o.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    let lines = std::fs::read_to_string(&script).unwrap();
    // three resistors along the strip and two capacitors in the two cells of the tray, once each
    for place in [
        "X-40.000 Y10.000",
        "X-36.000 Y10.000",
        "X-32.000 Y10.000",
        "X-20.000 Y20.000",
        "X-15.000 Y20.000",
    ] {
        assert_eq!(
            lines.lines().filter(|l| l.contains(place)).count(),
            1,
            "{place}\n{lines}"
        );
    }
    let _ = std::fs::remove_dir_all(&work);
    let _ = std::fs::remove_dir_all(&dir);
}
