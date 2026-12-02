//! The fingerprint of the lines of a job: the same plan and profile always give the same one, a place that moves by a thousandth of a millimetre gives another, the fingerprint is the SHA-256 of
//! the lines as they are written to a file, and `--expect` ends with 2 when the lines are not the ones that were authorised. Boards made from a fixed seed give a different fingerprint each.

use eh3d_phoenix_pnp::config::MachineConfig;
use eh3d_phoenix_pnp::error::{Code, Lang};
use eh3d_phoenix_pnp::toolpath::{
    check_heights, check_heights_at, fingerprint, is_fingerprint, matches, text, PlacedPart,
};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const PROFILE: &str = "examples/driver_marlin.cfg";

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
fn expect_ends_with_2_when_the_lines_are_not_the_authorised_ones() {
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
    assert_eq!(o.status.code(), Some(2), "{}", out(&o));
    assert!(
        String::from_utf8_lossy(&o.stderr).contains("não são as que foram autorizadas"),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    // a text that is not a fingerprint is a mistake of the person, not a failed check
    assert_eq!(with("abc", &[]).status.code(), Some(1));
    assert_eq!(run(&args[..3]).status.code(), Some(1));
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
        let first = hash_of(p(&pos), p(&feed));
        assert_eq!(first, hash_of(p(&pos), p(&feed)), "seed {seed}");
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
fn a_thick_board_stops_the_job_before_anything_is_sent_with_exit_2() {
    // 9 mm of board, 1 mm of part (the default height) and 1 mm of margin are over the 10 of the example profile
    let dir = temp("z_thick_script");
    let script = dir.join("lines.gcode");
    let (o, work) = job_with(
        "driver-run",
        "board_thickness_mm = 9\n",
        None,
        &["--script-out", p(&script)],
    );
    assert_eq!(o.status.code(), Some(2), "{}", out(&o));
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
    assert_eq!(o.status.code(), Some(2));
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
        assert_eq!(o.status.code(), Some(2), "{command}: {}", out(&o));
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
    assert_eq!(o.status.code(), Some(2), "{}", out(&o));
    assert!(String::from_utf8_lossy(&o.stderr).contains("PHOENIX-PNP-061"));
    let _ = std::fs::remove_dir_all(&dir);
    // 7 mm fits alone (9.6) but two of them in a row do not
    let (o, dir) = job_with("toolpath-hash", "default_height_mm = 7\n", None, &[]);
    assert_eq!(o.status.code(), Some(2), "{}", out(&o));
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
    assert_eq!(careful.status.code(), Some(2), "{}", out(&careful));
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
    assert_eq!(o.status.code(), Some(2), "{}", out(&o));
    assert!(String::from_utf8_lossy(&o.stderr).contains("PHOENIX-PNP-062"));
}

#[test]
fn the_places_are_not_used_for_a_head_with_two_nozzles() {
    let table = "package,height_mm,body_long_mm,body_short_mm\nPA,5,2,1\nPB,5,2,1\n";
    let two = marlin_text().replace("nozzles = 1", "nozzles = 2");
    assert!(two.contains("nozzles = 2"));
    let o = two_tall_parts(
        "far_two_nozzles",
        "z_check_uses_positions = yes\n",
        table,
        &two,
    );
    assert_eq!(o.status.code(), Some(2), "{}", out(&o));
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
    assert_eq!(o.status.code(), Some(2), "{}", out(&o));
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
fn a_job_whose_pick_is_too_low_for_the_parts_is_refused_with_exit_2_by_both_commands() {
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
        assert_eq!(o.status.code(), Some(2), "{command}: {}", out(&o));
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
    assert_eq!(o.status.code(), Some(2), "{}", out(&o));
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
    assert_eq!(o.status.code(), Some(2), "{}", out(&o));
    assert!(String::from_utf8_lossy(&o.stderr).contains("PHOENIX-PNP-062"));
    let _ = std::fs::remove_dir_all(&dir);
}
