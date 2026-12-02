//! The fingerprint of the lines of a job: the same plan and profile always give the same one, a place that moves by a thousandth of a millimetre gives another, the fingerprint is the SHA-256 of
//! the lines as they are written to a file, and `--expect` ends with 2 when the lines are not the ones that were authorised. Boards made from a fixed seed give a different fingerprint each.

use eh3d_phoenix_pnp::config::MachineConfig;
use eh3d_phoenix_pnp::error::{Code, Lang};
use eh3d_phoenix_pnp::toolpath::{check_heights, fingerprint, is_fingerprint, matches, text};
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
