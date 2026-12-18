// =============================================================================
// EH3D-PHOENIX-PNP - tests/variant.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The variant of a board: the rules of a table (`dnp`, `fit` and `set`) applied to the table of parts and to the bill of materials, the errors of the table of rules with their line, what is
//! kept whatever the rules are (no part is lost or made twice, a second pass changes nothing) and the command `variant-build`.

use eh3d_phoenix_pnp::bom::{Bom, MAX_BOM_ROWS};
use eh3d_phoenix_pnp::error::Code;
use eh3d_phoenix_pnp::panel::Panel;
use eh3d_phoenix_pnp::parts::{parse_all, Parsed, Part, Profile, Side};
use eh3d_phoenix_pnp::variant::{apply, apply_in, bom_csv, parse_rules, parts_csv, Action, Field};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const PARTS: &str = "ref,val,package,x,y,rot,side,dnp\nR1,10k,R_0603,10,20,0,top,\nR2,10k,R_0603,15,20,90,top,\nR3,4k7,R_0603,20,20,180,top,\nC1,100n,C_0603,10,30,0,top,\nC2,100n,C_0603,15,30,270,top,\nC3,10u,C_0805,18,30,0,top,yes\nU1,MCU,QFN-32,40,25,0,top,\nD1,LED,LED_0603,30,10,0,bottom,\n";
const BOM: &str = "Designator,Comment,Footprint,Quantity,Part Number\n\"R1, R2\",10k,R_0603,2,RC10K\nR3,4k7,R_0603,1,\n\"C1, C2\",100n,C_0603,2,CC100N\nC3,10u,C_0805,1,\nU1,MCU,QFN-32,1,\nD1,LED,LED_0603,1,\n";
const HEAD: &str = "action,match,field,value\n";

/// What a line of a bill says: its references, value, package, quantity and part number.
type Shape = Vec<(Vec<String>, String, String, Option<usize>, String)>;
/// The references and the quantity of each line of a bill.
type Lines<'a> = Vec<(Vec<&'a str>, Option<usize>)>;

fn parsed() -> Parsed {
    parse_all(PARTS, &Profile::default()).unwrap()
}

fn bom() -> Bom {
    Bom::parse(BOM, MAX_BOM_ROWS).unwrap()
}

fn rules(body: &str) -> Vec<eh3d_phoenix_pnp::variant::Rule> {
    parse_rules(&format!("{HEAD}{body}")).unwrap_or_else(|e| panic!("{e}"))
}

fn refs(parts: &[Part]) -> Vec<&str> {
    parts.iter().map(|p| p.reference.as_str()).collect()
}

fn refused(text: &str) -> String {
    let e = parse_rules(text).unwrap_err();
    assert_eq!(e.code, Code::BomBad);
    e.detail
}

// ---- the table of rules

#[test]
fn a_table_of_rules_is_read_with_its_actions_words_and_fields() {
    let r = rules("dnp,C10 c11 U3,,\nfit,R9,,\nset,R5,value,4k7\nSET,value=100n package=C_06*,Package,C_0402\nset,R1,mpn,RC1\n");
    assert_eq!(r.len(), 5);
    assert_eq!((r[0].line, r[0].action), (2, Action::Dnp));
    assert_eq!(r[0].words, ["C10", "c11", "U3"]);
    assert_eq!(r[1].action, Action::Fit);
    assert_eq!(
        (r[2].field, r[2].value.as_str()),
        (Some(Field::Value), "4k7")
    );
    assert_eq!(r[3].action, Action::Set);
    assert_eq!(r[3].words, ["value=100n", "package=C_06*"]);
    assert_eq!(r[3].field, Some(Field::Package));
    assert_eq!(r[4].field, Some(Field::PartNumber));
    // the columns of a set may be left out of a table that only leaves parts out, a semicolon separates the columns and a byte order mark is taken off
    let short = parse_rules("\u{feff}action;match\ndnp;R1\n").unwrap();
    assert_eq!(short[0].words, ["R1"]);
    // blank lines are skipped
    assert_eq!(rules("\ndnp,R1,,\n\n").len(), 1);
}

#[test]
fn a_table_of_rules_that_is_wrong_says_the_line_and_what_is_wrong() {
    let cases = [
        ("action,match\nzap,R1\n", "line 2", "'zap'"),
        ("action,match\ndnp,\n", "line 2", "matches nothing"),
        (
            "action,match,field,value\nset,R1,colour,red\n",
            "line 2",
            "colour",
        ),
        (
            "action,match,field,value\nset,R1,value,\n",
            "line 2",
            "needs a value",
        ),
        (
            "action,match,field,value\ndnp,R1,value,4k\n",
            "line 2",
            "only a set rule",
        ),
        ("action,match\nfit,R1\ndnp,size=3\n", "line 3", "size=3"),
        ("action,match\ndnp,value=\n", "line 2", "value="),
        ("match\nR1\n", "line 1", "'action'"),
        ("action\ndnp\n", "line 1", "'match'"),
        ("", "line 1", "empty"),
    ];
    for (text, line, what) in cases {
        let detail = refused(text);
        assert!(
            detail.contains(line) && detail.contains(what),
            "{text:?}: {detail}"
        );
    }
    let many = format!("{HEAD}{}", "dnp,R1,,\n".repeat(10_001));
    assert!(refused(&many).contains("more than 10000 rules"));
}

// ---- the parts

#[test]
fn dnp_leaves_the_parts_it_matches_out_and_keeps_the_others_in_their_order() {
    let v = apply(&parsed(), None, &rules("dnp,C*,,\n"));
    assert_eq!(refs(&v.parts), ["R1", "R2", "R3", "U1", "D1"]);
    assert_eq!(refs(&v.dnp), ["C1", "C2", "C3"]);
    assert_eq!(v.report.left_out, 2);
    assert_eq!(v.report.problems(), 0);
    // by value (as 100 n and 100N are the same), by package, in any case, and by several words
    let v = apply(&parsed(), None, &rules("dnp,value=100N,,\n"));
    assert_eq!(refs(&v.dnp), ["C1", "C2", "C3"]);
    let v = apply(&parsed(), None, &rules("dnp,package=r_06*,,\n"));
    assert_eq!(refs(&v.parts), ["C1", "C2", "U1", "D1"]);
    let v = apply(&parsed(), None, &rules("dnp,u1 d?,,\n"));
    assert_eq!(refs(&v.dnp), ["U1", "D1", "C3"]);
}

#[test]
fn fit_brings_a_part_back_and_the_later_rule_wins() {
    let v = apply(&parsed(), None, &rules("fit,C3,,\n"));
    assert!(refs(&v.parts).contains(&"C3") && v.dnp.is_empty());
    assert_eq!(v.report.brought_in, 1);
    let v = apply(&parsed(), None, &rules("dnp,R1,,\nfit,R1,,\n"));
    assert!(refs(&v.parts).contains(&"R1"));
    assert_eq!((v.report.left_out, v.report.brought_in), (1, 1));
    let v = apply(&parsed(), None, &rules("fit,R1,,\ndnp,R1,,\n"));
    assert!(refs(&v.dnp).contains(&"R1"));
    // a part that is already as the rule says is not counted
    let v = apply(&parsed(), None, &rules("dnp,C3,,\nfit,R1,,\n"));
    assert_eq!((v.report.left_out, v.report.brought_in), (0, 0));
}

#[test]
fn set_gives_another_value_or_package_and_the_next_rule_sees_it() {
    let v = apply(&parsed(), None, &rules("set,R1,value,22k\n"));
    assert_eq!(v.parts[0].value, "22k");
    assert_eq!(v.report.set, 1);
    // the next rule matches the new value
    let v = apply(
        &parsed(),
        None,
        &rules("set,value=100n,package,C_0402\nset,package=C_0402,value,220n\n"),
    );
    let c1 = v.parts.iter().find(|p| p.reference == "C1").unwrap();
    assert_eq!((c1.value.as_str(), c1.package.as_str()), ("220n", "C_0402"));
    assert_eq!(v.report.set, 4);
    // a part number is the bill's only: the table of parts is left as it is
    let v = apply(&parsed(), None, &rules("set,R3,part_number,RC4K7\n"));
    assert_eq!(v.parts, parsed().parts);
    assert_eq!(v.report.set, 1);
}

#[test]
fn a_rule_that_matches_no_part_is_told_with_its_line() {
    let v = apply(
        &parsed(),
        None,
        &rules("dnp,R1,,\ndnp,Z9,,\nset,Q*,value,1\n"),
    );
    assert_eq!(v.report.unmatched, [3, 4]);
    assert_eq!(v.report.problems(), 2);
    let text = v.report.text();
    assert!(text.contains("line 3") && text.contains("line 4"), "{text}");
}

#[test]
fn the_parts_of_a_panel_are_matched_by_their_unit() {
    let part = |r: &str| Part {
        reference: r.to_string(),
        value: "10k".to_string(),
        package: "R_0603".to_string(),
        x: 1.0,
        y: 2.0,
        rotation: 0.0,
        side: Side::Top,
    };
    let panel = Parsed {
        parts: vec![part("A/R1"), part("A/R2"), part("B/R1"), part("B/R2")],
        dnp: Vec::new(),
    };
    let v = apply(&panel, None, &rules("dnp,B/*,,\nset,A/R2,value,1k\n"));
    assert_eq!(refs(&v.parts), ["A/R1", "A/R2"]);
    assert_eq!(refs(&v.dnp), ["B/R1", "B/R2"]);
    assert_eq!(v.parts[1].value, "1k");
}

#[test]
fn no_rule_gives_back_the_same_parts_and_the_same_bill() {
    let (p, b) = (parsed(), bom());
    let v = apply(&p, Some(&b), &[]);
    assert_eq!((&v.parts, &v.dnp), (&p.parts, &p.dnp));
    // the bill is the same but for the line of C3, which the table of parts marks as not to be mounted
    let kept: Vec<_> = b
        .lines
        .iter()
        .filter(|l| l.references != ["C3"])
        .cloned()
        .collect();
    assert_eq!(v.bom.as_ref().map(|x| x.lines.clone()), Some(kept));
    assert_eq!(v.report.problems(), 0);
}

// ---- the bill of materials

#[test]
fn the_references_that_are_not_mounted_leave_the_bill_and_a_line_with_none_goes() {
    let v = apply(&parsed(), Some(&bom()), &rules("dnp,C*,,\ndnp,R2,,\n"));
    let b = v.bom.unwrap();
    let lines: Lines = b
        .lines
        .iter()
        .map(|l| {
            (
                l.references.iter().map(String::as_str).collect(),
                l.quantity,
            )
        })
        .collect();
    // R1 is alone in its line and its quantity follows; the lines of C1 and C2 and of C3 have no reference left
    assert_eq!(
        lines,
        [
            (vec!["R1"], Some(1)),
            (vec!["R3"], Some(1)),
            (vec!["U1"], Some(1)),
            (vec!["D1"], Some(1)),
        ]
    );
    assert_eq!(v.report.bom_references_gone, 4);
    assert_eq!(v.report.bom_lines_gone, 2);
}

#[test]
fn a_line_whose_parts_get_other_values_is_split_in_lines() {
    let v = apply(&parsed(), Some(&bom()), &rules("set,R1,value,22k\n"));
    let b = v.bom.unwrap();
    // six lines, one of them split in two, and the line of C3 (not to be mounted) gone
    assert_eq!(b.lines.len(), 6);
    assert_eq!(
        (b.lines[0].value.as_str(), b.lines[0].references.len()),
        ("22k", 1)
    );
    assert_eq!(
        (b.lines[1].value.as_str(), b.lines[1].references.len()),
        ("10k", 1)
    );
    assert_eq!(b.lines[0].quantity, Some(1));
    assert_eq!(b.lines[1].part_number, "RC10K");
    // all the parts of a line changed alike keep it whole, and its quantity as it was
    let v = apply(
        &parsed(),
        Some(&bom()),
        &rules("set,C1 C2,package,C_0402\n"),
    );
    let whole = v.bom.unwrap();
    let c = &whole.lines[2];
    assert_eq!(
        (c.package.as_str(), c.references.len(), c.quantity),
        ("C_0402", 2, Some(2))
    );
    // a part number is set in the bill and not in the table of parts
    let v = apply(
        &parsed(),
        Some(&bom()),
        &rules("set,R3,part_number,RC4K7\n"),
    );
    assert_eq!(v.bom.unwrap().lines[1].part_number, "RC4K7");
    // a reference that the bill has and the table has not is left in the bill
    let extra = Bom::parse("Designator,Value\nX1,1\n", MAX_BOM_ROWS).unwrap();
    let v = apply(&parsed(), Some(&extra), &rules("dnp,R1,,\n"));
    assert_eq!(v.bom.unwrap().lines[0].references, ["X1"]);
}

#[test]
fn the_files_that_are_written_are_read_back_by_the_rest_of_the_program() {
    let v = apply(
        &parsed(),
        Some(&bom()),
        &rules("dnp,C1,,\nset,R3,value,\"4,7k\"\nfit,C3,,\n"),
    );
    let again = parse_all(&parts_csv(&v), &Profile::default()).unwrap();
    assert_eq!((&again.parts, &again.dnp), (&v.parts, &v.dnp));
    let written = bom_csv(v.bom.as_ref().unwrap());
    let back = Bom::parse(&written, MAX_BOM_ROWS).unwrap();
    let shape = |b: &Bom| -> Shape {
        b.lines
            .iter()
            .map(|l| {
                (
                    l.references.clone(),
                    l.value.clone(),
                    l.package.clone(),
                    l.quantity,
                    l.part_number.clone(),
                )
            })
            .collect()
    };
    assert_eq!(shape(&back), shape(v.bom.as_ref().unwrap()));
    assert!(written.contains("\"4,7k\""), "{written}");
}

// ---- what holds whatever the rules are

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
fn whatever_the_rules_no_part_is_lost_or_made_twice_and_a_second_pass_changes_nothing() {
    let words = ["R*", "C?", "U1", "d1", "R1 C1", "*", "Z*", "C3"];
    let kinds = [
        "dnp,WORD,,",
        "fit,WORD,,",
        "set,WORD,value,5k",
        "set,WORD,package,P_X",
    ];
    let mut random = Lcg(7);
    let (p, b) = (parsed(), bom());
    for case in 0..200 {
        let mut text = String::from(HEAD);
        for _ in 0..1 + random.pick(6) {
            let kind = kinds[random.pick(kinds.len())];
            text.push_str(&kind.replace("WORD", words[random.pick(words.len())]));
            text.push('\n');
        }
        let r = parse_rules(&text).unwrap();
        let v = apply(&p, Some(&b), &r);
        // every part is in one list, once
        assert_eq!(
            v.parts.len() + v.dnp.len(),
            p.parts.len() + p.dnp.len(),
            "{case}: {text}"
        );
        let mut all: Vec<&str> = refs(&v.parts);
        all.extend(refs(&v.dnp));
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), p.parts.len() + p.dnp.len(), "{case}: {text}");
        // the bill holds no reference of a part that is not mounted, and no line with none
        let bill = v.bom.as_ref().unwrap();
        for l in &bill.lines {
            assert!(!l.references.is_empty(), "{case}: {text}");
            for reference in &l.references {
                assert!(
                    refs(&v.parts).contains(&reference.as_str()),
                    "{case}: {reference} in {text}"
                );
            }
        }
        // the same rules on the variant give the variant (the rules here name references, not values)
        let second = parse_all(&parts_csv(&v), &Profile::default()).unwrap();
        let v2 = apply(&second, v.bom.as_ref(), &r);
        assert_eq!(parts_csv(&v2), parts_csv(&v), "{case}: {text}");
        assert_eq!(v2.bom, v.bom, "{case}: {text}");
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
    let d = std::env::temp_dir().join(format!("phoenix_pnp_variant_{tag}_{}", std::process::id()));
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
fn the_command_prints_the_table_of_the_variant_and_says_what_the_rules_did() {
    let dir = scratch("print");
    let parts = put(&dir, "parts.csv", PARTS);
    let rules = put(
        &dir,
        "rules.csv",
        &format!("{HEAD}dnp,C1,,\nset,R3,value,5k\n"),
    );
    let o = run(&["variant-build", &parts, &rules]);
    assert!(o.status.success(), "{}", text(&o.stderr));
    let out = text(&o.stdout);
    assert!(
        out.starts_with("ref,val,package,x,y,rot,side,dnp\n"),
        "{out}"
    );
    assert!(out.contains("R3,5k,R_0603,20,20,180,top,\n"), "{out}");
    assert!(out.contains("C1,100n,C_0603,10,30,0,top,yes\n"), "{out}");
    assert!(out.contains("C3,10u,C_0805,18,30,0,top,yes\n"), "{out}");
    assert!(
        text(&o.stderr).contains("1 parts left out"),
        "{}",
        text(&o.stderr)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_command_writes_the_files_and_never_over_one_that_exists_or_was_read() {
    let dir = scratch("write");
    let parts = put(&dir, "parts.csv", PARTS);
    let bom = put(&dir, "bom.csv", BOM);
    let rules = put(&dir, "rules.csv", &format!("{HEAD}dnp,C*,,\n"));
    let (pout, bout) = (
        dir.join("variant.csv").to_str().unwrap().to_string(),
        dir.join("variant_bom.csv").to_str().unwrap().to_string(),
    );
    let o = run(&[
        "variant-build",
        &parts,
        &rules,
        "--bom",
        &bom,
        "--parts-out",
        &pout,
        "--bom-out",
        &bout,
        "--lang",
        "es",
    ]);
    assert!(o.status.success(), "{}", text(&o.stderr));
    assert!(
        text(&o.stdout).contains("2 piezas fuera"),
        "{}",
        text(&o.stdout)
    );
    let table = parse_all(
        &std::fs::read_to_string(&pout).unwrap(),
        &Profile::default(),
    )
    .unwrap();
    assert_eq!(refs(&table.parts), ["R1", "R2", "R3", "U1", "D1"]);
    let written = Bom::parse(&std::fs::read_to_string(&bout).unwrap(), MAX_BOM_ROWS).unwrap();
    assert_eq!(written.lines.len(), 4);
    // a second run does not write over the first, and neither over an input
    let o = run(&["variant-build", &parts, &rules, "--parts-out", &pout]);
    assert!(!o.status.success());
    let o = run(&["variant-build", &parts, &rules, "--parts-out", &parts]);
    assert!(!o.status.success());
    assert_eq!(std::fs::read_to_string(&parts).unwrap(), PARTS);
    let o = run(&[
        "variant-build",
        &parts,
        &rules,
        "--bom",
        &bom,
        "--bom-out",
        &bom,
    ]);
    assert!(!o.status.success());
    assert_eq!(std::fs::read_to_string(&bom).unwrap(), BOM);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_command_ends_with_1_when_a_rule_matches_no_part_and_with_1_when_it_cannot_run() {
    let dir = scratch("exit");
    let parts = put(&dir, "parts.csv", PARTS);
    let rules = put(&dir, "rules.csv", &format!("{HEAD}dnp,Z9,,\n"));
    let o = run(&["variant-build", &parts, &rules]);
    assert_eq!(o.status.code(), Some(1));
    assert!(
        text(&o.stdout).starts_with("ref,val,"),
        "{}",
        text(&o.stdout)
    );
    assert!(text(&o.stderr).contains("line 2"), "{}", text(&o.stderr));
    let wrong = put(&dir, "wrong.csv", "action,match\nzap,R1\n");
    let (p, r, w) = (parts.as_str(), rules.as_str(), wrong.as_str());
    let cases: [&[&str]; 6] = [
        &["variant-build"],
        &["variant-build", p],
        &["variant-build", p, w],
        &["variant-build", p, r, "--bom", p],
        &["variant-build", p, r, "--bom-out", "x.csv"],
        &["variant-build", p, r, "--other"],
    ];
    for args in cases {
        let o = run(args);
        assert!(
            matches!(o.status.code(), Some(1) | Some(2)),
            "{args:?}: {}",
            text(&o.stderr)
        );
        assert!(text(&o.stderr).starts_with("error:"), "{args:?}");
    }
    let o = run(&["variant-build", &parts, &wrong]);
    assert!(
        text(&o.stderr).contains("PHOENIX-PNP-057"),
        "{}",
        text(&o.stderr)
    );
    assert!(text(&run(&["help"]).stdout).contains("variant-build"));
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- a variant for each unit of a panel

const VHEAD: &str = "action,match,field,value,variant\n";

/// A panel of four units made of the same board: two named by the children, one that names nothing and a panel inside it that names one and holds a board of its own variant.
const PANEL: &str = r#"{
  "schema_version": 1,
  "boards": { "main": "board.pos" },
  "panels": {
    "top": { "children": [
      { "id": "A", "board": "main", "variant": "radio" },
      { "id": "B", "board": "main", "x": 50, "variant": "Basic" },
      { "id": "C", "board": "main", "x": 100 },
      { "id": "D", "panel": "pair", "x": 150, "variant": "radio" } ] },
    "pair": { "children": [
      { "id": "E", "board": "main" },
      { "id": "F", "board": "main", "x": 50, "variant": "basic" } ] }
  },
  "root": "top"
}"#;

const PANEL_REFS: [&str; 9] = [
    "A/R1", "A/C1", "B/R1", "B/C1", "C/R1", "C/C1", "D/E/R1", "D/F/R1", "D/F/C1",
];

/// The value of a part of the panel: the capacitors (their name, after the last `/`, starts with `C`) are 100n and the rest 10k.
fn panel_value(reference: &str) -> &'static str {
    let name = reference.rsplit('/').next().unwrap_or(reference);
    if name.starts_with('C') {
        "100n"
    } else {
        "10k"
    }
}

fn panel_parts() -> Parsed {
    let part = |r: &str| Part {
        reference: r.to_string(),
        value: panel_value(r).to_string(),
        package: "P_0603".to_string(),
        x: 1.0,
        y: 2.0,
        rotation: 0.0,
        side: Side::Top,
    };
    Parsed {
        parts: PANEL_REFS.iter().map(|r| part(r)).collect(),
        dnp: Vec::new(),
    }
}

fn vrules(body: &str) -> Vec<eh3d_phoenix_pnp::variant::Rule> {
    parse_rules(&format!("{VHEAD}{body}")).unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn a_rule_may_name_a_variant_and_a_name_that_cannot_be_one_is_refused() {
    let r = vrules("dnp,R1,,,radio\nset,R2,value,1k,\nfit,R3,,,\n");
    assert_eq!(r[0].variant.as_deref(), Some("radio"));
    assert_eq!(
        (r[1].variant.as_deref(), r[2].variant.as_deref()),
        (None, None)
    );
    // a table with no column of variants gives rules for every part, as before
    assert!(rules("dnp,R1,,\n")[0].variant.is_none());
    let long = "x".repeat(65);
    for (variant, what) in [
        ("two words", "two words"),
        ("a/b", "a/b"),
        (long.as_str(), "64"),
    ] {
        let detail = refused(&format!("action,match,variant\ndnp,R1,{variant}\n"));
        assert!(
            detail.contains("line 2") && detail.contains(what),
            "{variant}: {detail}"
        );
    }
}

#[test]
fn the_variant_of_a_unit_is_the_one_it_names_or_the_one_of_the_panel_it_is_in() {
    let units = Panel::parse(PANEL).unwrap().unit_variants();
    let expected: BTreeMap<String, String> = [
        ("A", "radio"),
        ("B", "Basic"),
        ("D", "radio"),
        ("D/E", "radio"),
        ("D/F", "basic"),
    ]
    .iter()
    .map(|(a, b)| (a.to_string(), b.to_string()))
    .collect();
    assert_eq!(units, expected);
    // a panel that names none has none
    let none = PANEL
        .replace(", \"variant\": \"radio\"", "")
        .replace(", \"variant\": \"basic\"", "")
        .replace(", \"variant\": \"Basic\"", "");
    assert!(
        Panel::parse(&none).unwrap().unit_variants().is_empty(),
        "{none}"
    );
}

#[test]
fn a_rule_with_a_variant_is_only_for_the_parts_of_the_units_that_have_it() {
    let units = Panel::parse(PANEL).unwrap().unit_variants();
    let v = apply_in(
        &panel_parts(),
        None,
        &vrules("dnp,*/C?,,,basic\nset,*/R1,value,22k,RADIO\nset,C/C?,value,1u,\n"),
        &units,
    );
    // the capacitors of B (Basic) and of D/F (basic) are left out, the ones of A (radio) and of C (no variant) stay
    assert_eq!(refs(&v.dnp), ["B/C1", "D/F/C1"]);
    assert_eq!(v.report.left_out, 2);
    // the resistors of the units with the radio get the new value, the case of the letters does not matter, and a rule with no variant reaches every unit
    let value = |r: &str| {
        v.parts
            .iter()
            .find(|p| p.reference == r)
            .unwrap()
            .value
            .clone()
    };
    assert_eq!(value("A/R1"), "22k");
    assert_eq!(value("D/E/R1"), "22k");
    for r in ["B/R1", "C/R1", "D/F/R1"] {
        assert_eq!(value(r), "10k", "{r}");
    }
    assert_eq!(
        (value("C/R1"), value("C/C1")),
        ("10k".to_string(), "1u".to_string())
    );
    assert_eq!(v.report.set, 2 + 1);
    assert_eq!(v.report.problems(), 0);
    // a variant that no unit has matches nothing and is told with its line
    let v = apply_in(
        &panel_parts(),
        None,
        &vrules("dnp,*,,,none\nfit,A/R1,,,\n"),
        &units,
    );
    assert_eq!(v.report.unmatched, [2]);
    assert!(v.dnp.is_empty());
}

#[test]
fn a_rule_with_a_variant_matches_nothing_when_no_panel_gives_the_variants() {
    let r = vrules("dnp,*,,,radio\ndnp,A/R1,,,\n");
    let v = apply(&panel_parts(), None, &r);
    assert_eq!(refs(&v.dnp), ["A/R1"]);
    assert_eq!(v.report.unmatched, [2]);
    // a part of a single board has no unit and so no variant
    let single = apply(&parsed(), None, &vrules("dnp,*,,,radio\n"));
    // C3 is the part that the table itself marks as not to be mounted
    assert_eq!(refs(&single.dnp), ["C3"]);
    assert_eq!(single.report.unmatched, [2]);
}

#[test]
fn whatever_the_variants_a_rule_for_one_leaves_out_exactly_the_parts_of_its_units() {
    let names = ["A", "B", "C", "D"];
    let kinds = [None, Some("x"), Some("y")];
    let mut random = Lcg(11);
    for case in 0..200 {
        let units: BTreeMap<String, String> = names
            .iter()
            .filter_map(|n| kinds[random.pick(kinds.len())].map(|k| (n.to_string(), k.to_string())))
            .collect();
        let mut table = parsed();
        let part = |r: String| Part {
            reference: r,
            value: "1".to_string(),
            package: "P".to_string(),
            x: 0.0,
            y: 0.0,
            rotation: 0.0,
            side: Side::Top,
        };
        table.parts = names
            .iter()
            .flat_map(|n| [part(format!("{n}/R1")), part(format!("{n}/R2"))])
            .chain([part("Z1".to_string())])
            .collect();
        table.dnp = Vec::new();
        let r = vrules("dnp,*,,,X\n");
        let v = apply_in(&table, None, &r, &units);
        let mut expected: Vec<String> = Vec::new();
        for n in names {
            if units.get(n).is_some_and(|k| k.eq_ignore_ascii_case("x")) {
                expected.push(format!("{n}/R1"));
                expected.push(format!("{n}/R2"));
            }
        }
        let mut got: Vec<String> = v.dnp.iter().map(|p| p.reference.clone()).collect();
        got.sort();
        expected.sort();
        assert_eq!(got, expected, "{case}: {units:?}");
        assert_eq!(v.parts.len() + v.dnp.len(), 9, "{case}");
        // a second pass changes nothing
        let again = apply_in(
            &parse_all(&parts_csv(&v), &Profile::default()).unwrap(),
            None,
            &r,
            &units,
        );
        assert_eq!(parts_csv(&again), parts_csv(&v), "{case}");
    }
}

#[test]
fn the_command_takes_the_variants_of_the_units_from_the_panel_file() {
    let dir = scratch("panel");
    let mut csv = String::from("ref,val,package,x,y,rot,side,dnp\n");
    for r in PANEL_REFS {
        csv.push_str(&format!("{r},{},P_0603,1,2,0,top,\n", panel_value(r)));
    }
    let parts = put(&dir, "parts.csv", &csv);
    let rules = put(&dir, "rules.csv", &format!("{VHEAD}dnp,*/C?,,,basic\n"));
    let panel = put(&dir, "panel.json", PANEL);
    let o = run(&["variant-build", &parts, &rules, "--panel", &panel]);
    assert!(o.status.success(), "{}", text(&o.stderr));
    let out = text(&o.stdout);
    for left_out in [
        "B/C1,100n,P_0603,1,2,0,top,yes\n",
        "D/F/C1,100n,P_0603,1,2,0,top,yes\n",
    ] {
        assert!(out.contains(left_out), "{out}");
    }
    assert!(out.contains("A/C1,100n,P_0603,1,2,0,top,\n"), "{out}");
    assert!(
        text(&o.stderr).contains("2 parts left out"),
        "{}",
        text(&o.stderr)
    );
    // without the panel no unit has a variant: the rule matches no part
    let o = run(&["variant-build", &parts, &rules]);
    assert_eq!(o.status.code(), Some(1), "{}", text(&o.stderr));
    // a panel that is not there or is not a panel is an error, and the panel is never written over
    let o = run(&[
        "variant-build",
        &parts,
        &rules,
        "--panel",
        &format!("{panel}.none"),
    ]);
    assert_eq!(o.status.code(), Some(1));
    let wrong = put(&dir, "wrong.json", "{ \"schema_version\": 1 }");
    let o = run(&["variant-build", &parts, &rules, "--panel", &wrong]);
    assert_eq!(o.status.code(), Some(1), "{}", text(&o.stderr));
    assert!(text(&o.stderr).starts_with("error:"), "{}", text(&o.stderr));
    let o = run(&[
        "variant-build",
        &parts,
        &rules,
        "--panel",
        &panel,
        "--parts-out",
        &panel,
    ]);
    assert!(!o.status.success());
    assert_eq!(std::fs::read_to_string(&panel).unwrap(), PANEL);
    let _ = std::fs::remove_dir_all(&dir);
}
