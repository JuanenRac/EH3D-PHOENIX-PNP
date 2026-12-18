// =============================================================================
// EH3D-PHOENIX-PNP - tests/bomfeed.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The bill of materials against the feeders and the table of packages: a line covered, short or with no feeder, the parts that two lines share, the feeders that are switched off, the package
//! that has no row, the table that is written, what always holds and the command `bom-feeders`.

use eh3d_phoenix_pnp::bom::{order, Bom, OrderLine, MAX_BOM_ROWS};
use eh3d_phoenix_pnp::bomfeed::{check, directions, directions_text, Feed, Report};
use eh3d_phoenix_pnp::catalog::Catalog;
use eh3d_phoenix_pnp::feeding::{from_csv, FeederSpec};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const BOM: &str = include_str!("../examples/bom.csv");
const FEEDERS: &str = include_str!("../examples/feeders.csv");
const PACKAGES: &str = include_str!("../examples/packages.csv");

fn lines(bom: &str, boards: usize, spare_percent: f64) -> Vec<OrderLine> {
    let bom = Bom::parse(bom, MAX_BOM_ROWS).unwrap();
    order(&bom, boards, spare_percent, 0, &[]).unwrap()
}

fn feeders(text: &str) -> Vec<FeederSpec> {
    from_csv(text).unwrap_or_else(|e| panic!("{e}"))
}

fn catalog() -> Catalog {
    let mut c = Catalog::new();
    c.add_packages(PACKAGES).unwrap();
    c
}

fn row<'a>(r: &'a Report, value: &str) -> &'a eh3d_phoenix_pnp::bomfeed::Row {
    r.rows
        .iter()
        .find(|x| x.value == value)
        .unwrap_or_else(|| panic!("no line of {value}"))
}

#[test]
fn the_example_bill_is_covered_by_the_example_feeders_and_packages() {
    let r = check(&lines(BOM, 1, 0.0), &feeders(FEEDERS), Some(&catalog()));
    assert_eq!((r.rows.len(), r.covered(), r.problems()), (4, 4, 0));
    assert_eq!(r.boards, 1);
    assert!(r.rows.iter().all(|x| x.package_row == Some(true)));
    assert!(r.unused.is_empty());
    assert_eq!(r.text(), "");
    let tens = row(&r, "10k");
    assert_eq!((tens.needed, tens.held), (3, 3));
    assert_eq!(tens.feeders, ["F1"]);
}

#[test]
fn a_line_that_needs_more_than_the_feeders_hold_is_short_and_says_how_much() {
    // ten boards and a spare of 5 per cent: the chip needs 11 and the tray holds 10
    let r = check(&lines(BOM, 10, 5.0), &feeders(FEEDERS), None);
    assert_eq!((r.short(), r.missing(), r.covered()), (1, 0, 3));
    let mcu = row(&r, "MCU");
    assert_eq!((mcu.needed, mcu.held, mcu.feed), (11, 10, Feed::Short));
    assert!(
        r.text()
            .contains("MCU QFN-32: needs 11, the feeders hold 10 (F3)"),
        "{}",
        r.text()
    );
    assert_eq!(r.problems(), 1);
    // without a table of packages nothing is said about packages
    assert!(r.rows.iter().all(|x| x.package_row.is_none()));
}

#[test]
fn a_part_that_no_feeder_holds_is_missing_and_the_feeders_that_are_off_are_named() {
    let table = "id,value,package,x,y,count,enabled\nF1,10 kΩ,r_0603,0,0,100,no\nF2,100n,C_0603,0,0,100,yes\nF9,1M,R_0603,0,0,5,yes\n";
    let r = check(&lines(BOM, 1, 0.0), &feeders(table), None);
    // the resistors are in a feeder that is switched off (the value is written another way and the package in another case: they are the same part)
    let tens = row(&r, "10k");
    assert_eq!((tens.feed, tens.held), (Feed::Missing, 0));
    assert_eq!(
        (tens.feeders.len(), tens.off.as_slice()),
        (0, ["F1".to_string()].as_slice())
    );
    let text = r.text();
    assert!(
        text.contains(
            "10k R_0603: no feeder that is switched on holds it (needs 3); switched off: F1"
        ),
        "{text}"
    );
    assert!(
        text.contains("MCU QFN-32: no feeder holds it (needs 1)"),
        "{text}"
    );
    assert_eq!((r.covered(), r.missing()), (1, 3));
    // the feeder of another part is not a fault and is told apart
    assert_eq!(r.unused, ["F9"]);
    assert!(
        text.ends_with("feeders that hold nothing this bill needs: F9\n"),
        "{text}"
    );
}

#[test]
fn two_lines_of_the_same_part_share_what_the_feeder_holds() {
    let two = "Designator,Comment,Footprint,Part Number\nR1,10k,R_0603,A\nR2,10k,R_0603,B\n";
    let held = "id,value,package,x,y,count\nF1,10k,R_0603,0,0,1\n";
    let r = check(&lines(two, 1, 0.0), &feeders(held), None);
    assert_eq!(r.rows.len(), 2);
    assert_eq!((r.rows[0].feed, r.rows[0].held), (Feed::Covered, 1));
    assert_eq!((r.rows[1].feed, r.rows[1].held), (Feed::Short, 0));
}

#[test]
fn a_package_that_the_table_does_not_know_is_told_even_when_a_feeder_holds_the_part() {
    let bill = "Designator,Comment,Footprint\nR1,10k,R_0603\nX1,Fancy,X_9\nX2,Bare,\n";
    let held = "id,value,package,x,y,count\nF1,10k,R_0603,0,0,10\nF2,Fancy,X_9,0,0,10\n";
    let r = check(&lines(bill, 1, 0.0), &feeders(held), Some(&catalog()));
    assert_eq!((r.covered(), r.missing()), (2, 1));
    assert_eq!(r.without_package(), 2);
    assert_eq!(r.problems(), 2);
    assert_eq!(row(&r, "10k").package_row, Some(true));
    assert_eq!(row(&r, "Fancy").package_row, Some(false));
    assert_eq!(row(&r, "Bare").package_row, Some(false));
    assert!(
        r.text()
            .contains("Fancy X_9: the package has no row in the table of packages"),
        "{}",
        r.text()
    );
}

#[test]
fn the_table_has_a_line_for_each_line_of_the_bill() {
    let r = check(&lines(BOM, 10, 5.0), &feeders(FEEDERS), Some(&catalog()));
    let csv = r.csv();
    let rows: Vec<&str> = csv.lines().collect();
    assert_eq!(
        rows[0],
        "value,package,part_number,per_board,boards,needed,held,missing,feeders,package_row,status"
    );
    assert_eq!(rows.len(), 5);
    assert!(
        rows.contains(&"MCU,QFN-32,,1,10,11,10,1,F3,yes,short"),
        "{csv}"
    );
    assert!(
        rows.contains(&"10k,R_0603,RC0603FR-0710KL,3,10,32,32,0,F1,yes,ok"),
        "{csv}"
    );
    let bare = check(&lines(BOM, 1, 0.0), &feeders(FEEDERS), None).csv();
    assert!(bare.contains(",F1,,ok\n"), "{bare}");
    // a table with no feeder holding a part says no-feeder and leaves the feeders cell empty
    let none = check(&lines(BOM, 1, 0.0), &[], None).csv();
    assert!(
        none.contains("MCU,QFN-32,,1,1,1,0,1,,,no-feeder\n"),
        "{none}"
    );
}

struct Lcg(u64);

impl Lcg {
    fn pick(&mut self, below: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 33) as usize % below
    }
}

#[test]
fn whatever_the_feeders_hold_no_part_is_counted_twice_and_a_line_is_covered_only_when_it_is_whole()
{
    let mut random = Lcg(11);
    let all = lines(BOM, 3, 10.0);
    for case in 0..200 {
        let mut table = String::from("id,value,package,x,y,count,enabled\n");
        let mut total = 0;
        for (i, (v, p)) in [
            ("10k", "R_0603"),
            ("100n", "C_0603"),
            ("MCU", "QFN-32"),
            ("LED", "LED_0603"),
        ]
        .into_iter()
        .enumerate()
        {
            for k in 0..random.pick(3) {
                let count = 1 + random.pick(20);
                let on = random.pick(4) != 0;
                table.push_str(&format!(
                    "F{i}{k},{v},{p},0,0,{count},{}\n",
                    if on { "yes" } else { "no" }
                ));
                if on {
                    total += count;
                }
            }
        }
        if table.lines().count() < 2 {
            continue;
        }
        let r = check(&all, &feeders(&table), None);
        assert_eq!(r.rows.len(), all.len(), "{case}: {table}");
        let held: usize = r.rows.iter().map(|x| x.held).sum();
        assert!(held <= total, "{case}: {held} > {total} in {table}");
        for x in &r.rows {
            assert!(x.held <= x.needed, "{case}: {table}");
            let whole = x.held == x.needed && !x.feeders.is_empty();
            assert_eq!(x.feed == Feed::Covered, whole, "{case}: {table}");
            assert_eq!(
                x.feed == Feed::Missing,
                x.feeders.is_empty(),
                "{case}: {table}"
            );
        }
        assert_eq!(r.covered() + r.short() + r.missing(), r.rows.len());
    }
}

// ---- the command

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

fn text(o: &[u8]) -> String {
    String::from_utf8_lossy(o).into_owned()
}

fn scratch(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("phoenix_pnp_bomfeed_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn put(dir: &Path, name: &str, content: &str) -> String {
    let path = dir.join(name);
    std::fs::write(&path, content).unwrap();
    path.to_str().unwrap().to_string()
}

#[test]
fn the_command_says_the_bill_is_covered_and_ends_with_0() {
    let (b, f, p) = (
        "examples/bom.csv",
        "examples/feeders.csv",
        "examples/packages.csv",
    );
    let o = run(&["bom-feeders", b, f, "--packages", p]);
    assert!(o.status.success(), "{}{}", text(&o.stdout), text(&o.stderr));
    assert!(
        text(&o.stdout).contains(
            "4 lines for 1 boards: 4 covered, 0 short, 0 without a feeder, 0 without a package"
        ),
        "{}",
        text(&o.stdout)
    );
    let o = run(&["bom-feeders", b, f, "--lang", "es"]);
    assert!(
        text(&o.stdout).contains("4 cubiertas"),
        "{}",
        text(&o.stdout)
    );
}

#[test]
fn the_command_ends_with_1_when_the_feeders_fall_short_and_names_what_is_wrong() {
    let o = run(&[
        "bom-feeders",
        "examples/bom.csv",
        "examples/feeders.csv",
        "--boards",
        "100",
    ]);
    assert_eq!(o.status.code(), Some(1));
    let out = text(&o.stdout);
    assert!(
        out.contains("10k R_0603: needs 300, the feeders hold 100 (F1)"),
        "{out}"
    );
    assert!(
        out.contains("MCU QFN-32: needs 100, the feeders hold 10 (F3)"),
        "{out}"
    );
    // a package that the table does not know
    let dir = scratch("package");
    let small = put(&dir, "packages.csv", "package,height_mm\nR_0603,0.5\n");
    let o = run(&[
        "bom-feeders",
        "examples/bom.csv",
        "examples/feeders.csv",
        "--packages",
        &small,
    ]);
    assert_eq!(o.status.code(), Some(1));
    assert!(
        text(&o.stdout).contains("the package has no row in the table of packages"),
        "{}",
        text(&o.stdout)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_command_leaves_out_the_parts_that_are_not_mounted_and_writes_the_table() {
    let dir = scratch("out");
    let out = dir.join("check.csv").to_str().unwrap().to_string();
    let o = run(&[
        "bom-feeders",
        "examples/bom.csv",
        "examples/feeders.csv",
        "--parts",
        "examples/board_dnp.csv",
        "--packages",
        "examples/packages.csv",
        "--out",
        &out,
    ]);
    assert!(o.status.success(), "{}{}", text(&o.stdout), text(&o.stderr));
    let csv = std::fs::read_to_string(&out).unwrap();
    // R2 is not to be mounted: two resistors, not three
    assert!(
        csv.contains("10k,R_0603,RC0603FR-0710KL,2,1,2,2,0,F1,yes,ok\n"),
        "{csv}"
    );
    // nothing is written over the file that exists, or over a file that was read
    let o = run(&[
        "bom-feeders",
        "examples/bom.csv",
        "examples/feeders.csv",
        "--out",
        &out,
    ]);
    assert!(!o.status.success());
    let copy = put(&dir, "bom.csv", BOM);
    let o = run(&["bom-feeders", &copy, "examples/feeders.csv", "--out", &copy]);
    assert!(!o.status.success());
    assert_eq!(std::fs::read_to_string(&copy).unwrap(), BOM);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_command_that_cannot_run_ends_with_1_and_says_why() {
    let (b, f) = ("examples/bom.csv", "examples/feeders.csv");
    let cases: [&[&str]; 6] = [
        &["bom-feeders"],
        &["bom-feeders", b],
        &["bom-feeders", b, f, "--boards", "0"],
        &["bom-feeders", b, f, "--boards", "many"],
        &["bom-feeders", b, f, "--other"],
        &["bom-feeders", b, "examples/none.csv"],
    ];
    for args in cases {
        let o = run(args);
        assert!(
            matches!(o.status.code(), Some(1) | Some(2)),
            "{args:?}: {}",
            text(&o.stderr)
        );
        assert!(
            text(&o.stderr).starts_with("error:"),
            "{args:?}: {}",
            text(&o.stderr)
        );
    }
    assert!(text(&run(&["help"]).stdout).contains("bom-feeders"));
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

#[test]
fn the_directions_of_the_bill_say_which_lines_have_no_rule_of_rotation_for_their_package() {
    let refs = strings(&["d*", "led*", "u*"]);
    let packages = strings(&["*qfn*", "*led*"]);
    let bill = lines(BOM, 1, 0.0);
    // the chip (reference U1, package QFN-32) and the diode (D1, LED_0603) have a direction; the resistors and the capacitors do not
    let found = directions(&bill, &refs, &packages, &[]);
    let names: Vec<(&str, Vec<&str>)> = found
        .iter()
        .map(|d| {
            (
                d.package.as_str(),
                d.references.iter().map(String::as_str).collect(),
            )
        })
        .collect();
    assert_eq!(
        names,
        vec![("LED_0603", vec!["D1"]), ("QFN-32", vec!["U1"])]
    );
    assert!(found.iter().all(|d| d.without_rule()));
    // a rule that names the package gives its angle, the first rule that matches wins and a rule for another package changes nothing
    let rules = vec![
        ("qfn*".to_string(), 90.0),
        ("QFN-32".to_string(), 180.0),
        ("R_*".to_string(), 45.0),
    ];
    let found = directions(&bill, &refs, &packages, &rules);
    assert_eq!(found[0].rotation_deg, None);
    assert_eq!(found[1].rotation_deg, Some(90.0));
    let said = directions_text(&found);
    assert!(
        said.contains(
            "LED LED_0603: has a direction (D1) and no rule of rotation names its package"
        ),
        "{said}"
    );
    assert!(!said.contains("QFN-32"), "{said}");
    // with no list of what has a direction, nothing has one
    assert!(directions(&bill, &[], &[], &rules).is_empty());
}

#[test]
fn only_the_references_with_a_direction_are_named_and_a_line_with_none_is_left_out() {
    let line = |references: &[&str], package: &str| OrderLine {
        value: "x".into(),
        package: package.into(),
        part_number: String::new(),
        per_board: references.len(),
        boards: 1,
        spare: 0,
        total: references.len(),
        references: strings(references),
    };
    let bill = vec![
        line(&["R1", "D9", "D10"], "SOT-23"),
        line(&["R2", "R3"], "R_0603"),
    ];
    // the package of the first line has a direction (SOT) and so do all its references; with the list of references only, D9 and D10 are named
    let by_reference = directions(&bill, &strings(&["d*"]), &[], &[]);
    assert_eq!(by_reference.len(), 1);
    assert_eq!(by_reference[0].references, strings(&["D9", "D10"]));
    let by_package = directions(&bill, &[], &strings(&["*sot*"]), &[]);
    assert_eq!(by_package.len(), 1);
    assert_eq!(by_package[0].references, strings(&["R1", "D9", "D10"]));
}

#[test]
fn the_command_tells_the_directions_only_when_asked_and_the_exit_code_does_not_change() {
    let dir = scratch("directions");
    let (b, f) = ("examples/bom.csv", "examples/feeders.csv");
    let plain = run(&["bom-feeders", b, f, "--packages", "examples/packages.csv"]);
    assert!(plain.status.success());
    assert!(!text(&plain.stdout).contains("direction"));
    let o = run(&[
        "bom-feeders",
        b,
        f,
        "--packages",
        "examples/packages.csv",
        "--directions",
    ]);
    assert!(o.status.success(), "{}", text(&o.stderr));
    let out = text(&o.stdout);
    assert!(
        out.contains(
            "2 lines of the bill have a direction; 2 of them have no rule of rotation for their package"
        ),
        "{out}"
    );
    assert!(out.contains("QFN-32: has a direction (U1)"), "{out}");
    // a rule of the settings for the chip leaves the diode alone
    let cfg = put(&dir, "machine.cfg", "rotation = QFN* : 90\n");
    let o = run(&["bom-feeders", b, f, "--directions", "--config", &cfg]);
    let out = text(&o.stdout);
    assert!(
        out.contains("2 lines of the bill have a direction; 1 of them have no rule"),
        "{out}"
    );
    assert!(!out.contains("QFN-32: has a direction"), "{out}");
    assert!(out.contains("LED_0603: has a direction (D1)"), "{out}");
    // the summary is in the language asked
    let o = run(&["bom-feeders", b, f, "--directions", "--lang", "pt"]);
    assert!(text(&o.stdout).contains("linhas da lista têm sentido"));
    // a line that is short still ends the command with 2, with or without the directions
    let few = put(
        &dir,
        "few.csv",
        "id,value,package,x,y,count\nF1,10k,R_0603,-20,10,1\n",
    );
    let o = run(&["bom-feeders", b, &few, "--directions"]);
    assert_eq!(o.status.code(), Some(1), "{}", text(&o.stdout));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_line_with_a_direction_and_no_rule_is_warned_about_by_default() {
    let (b, f) = ("examples/bom.csv", "examples/feeders.csv");
    let o = run(&["bom-feeders", b, f]);
    assert!(o.status.success(), "{}", text(&o.stderr));
    let err = text(&o.stderr);
    assert!(
        err.contains("warning polarity_without_rotation: 2 lines"),
        "{err}"
    );
    assert!(err.contains("QFN-32: has a direction (U1)"), "{err}");
    // with --directions the lines are named once, on the output
    let o = run(&["bom-feeders", b, f, "--directions"]);
    assert!(text(&o.stderr).contains("polarity_without_rotation"));
    assert!(!text(&o.stderr).contains("has a direction (U1)"));
    let o = run(&["bom-feeders", b, f, "--lang", "es"]);
    assert!(text(&o.stderr).contains("aviso polarity_without_rotation"));
}

#[test]
fn the_setting_fail_ends_with_1_and_a_rule_for_every_package_clears_it() {
    let dir = scratch("polarity-fail");
    let (b, f) = ("examples/bom.csv", "examples/feeders.csv");
    let cfg = put(
        &dir,
        "fail.cfg",
        "polarity_without_rotation = fail
",
    );
    let o = run(&["bom-feeders", b, f, "--config", &cfg]);
    assert_eq!(o.status.code(), Some(1), "{}", text(&o.stderr));
    assert!(text(&o.stderr).contains("error polarity_without_rotation: 2 lines"));
    let ruled = put(
        &dir,
        "ruled.cfg",
        "polarity_without_rotation = fail\nrotation = QFN* : 90\nrotation = LED* : 0\n",
    );
    let o = run(&["bom-feeders", b, f, "--config", &ruled]);
    assert!(o.status.success(), "{}", text(&o.stderr));
    assert!(!text(&o.stderr).contains("polarity_without_rotation"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_setting_of_the_line_without_a_rule_takes_warn_or_fail_only() {
    use eh3d_phoenix_pnp::config::{MachineConfig, PolarityWithoutRotation, KEYS};
    assert!(KEYS.contains(&"polarity_without_rotation"));
    let d = MachineConfig::parse("").unwrap();
    assert_eq!(d.polarity_without_rotation, PolarityWithoutRotation::Warn);
    let c = MachineConfig::parse("polarity_without_rotation = FAIL").unwrap();
    assert_eq!(c.polarity_without_rotation, PolarityWithoutRotation::Fail);
    assert!(MachineConfig::parse("polarity_without_rotation = stop").is_err());
}
