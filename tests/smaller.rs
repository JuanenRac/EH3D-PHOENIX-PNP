// =============================================================================
// EH3D-PHOENIX-PNP - tests/smaller.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! What is read, counted, measured and written by the smaller commands: secrets in refusals, units, the columns of mounting, saved states, copies of files, quantities, marks and names.

use eh3d_phoenix_pnp::bom::{order, Bom, MAX_BOM_ROWS};
use eh3d_phoenix_pnp::catalog::Catalog;
use eh3d_phoenix_pnp::config::MachineConfig;
use eh3d_phoenix_pnp::dfm::{check, Feature, Kind as DfmKind, Limits, Rule};
use eh3d_phoenix_pnp::driver::Session;
use eh3d_phoenix_pnp::equivalents::{parts_csv, resolve, Groups};
use eh3d_phoenix_pnp::feeding::{self, assign};
use eh3d_phoenix_pnp::feedlib;
use eh3d_phoenix_pnp::gcodedriver::DriverProfile;
use eh3d_phoenix_pnp::gcodesim::{Link, LinkError};
use eh3d_phoenix_pnp::ipcname::{from_package, Density};
use eh3d_phoenix_pnp::job::Job;
use eh3d_phoenix_pnp::parts::{from_csv, parse_all, Profile, Side};
use eh3d_phoenix_pnp::planner::{plan_advanced, Options};
use eh3d_phoenix_pnp::queue::{self, Entry, Kind, Queue};
use std::path::PathBuf;
use std::process::{Command, Output};

const PARTS: &str = "ref,val,package,x,y,rot,side\nR1,10k,R,10,10,0,top\nR2,10k,R,20,10,90,top\n";
const FEEDERS: &str = "id,value,package,x,y,count\nF1,10k,R,-20,10,10\n";

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_phoenix-pnp"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args(args)
        .output()
        .unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn scratch(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("phoenix_pnp_smaller_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn a_secret_that_is_refused_is_not_written_out() {
    for key in ["server_token", "node_head_token"] {
        let e = MachineConfig::parse(&format!("{key} = HUSH\u{1}HUSH\n")).unwrap_err();
        assert!(!format!("{e:?}").contains("HUSH"), "{key}: {e:?}");
    }
}

#[test]
fn a_unit_of_a_column_that_is_not_known_is_refused() {
    let bad = "Designator,x(um),y(um),Layer\nR1,1000,2000,top\n";
    assert!(eh3d_phoenix_pnp::asmimport::parse(bad).is_err());
    let good = "Designator,x(mil),y(mil),Layer\nR1,1000,2000,top\n";
    assert!(eh3d_phoenix_pnp::asmimport::parse(good).is_ok());
}

#[test]
fn both_columns_of_mounting_are_read_and_a_contradiction_is_refused() {
    let table =
        "ref,val,package,x,y,rot,side,dnp,fitted\nR1,10k,R,1,1,0,top,,no\nR2,10k,R,2,1,0,top,,\n";
    let read = parse_all(table, &Profile::default()).unwrap();
    let names = |parts: &[eh3d_phoenix_pnp::parts::Part]| -> Vec<String> {
        parts.iter().map(|p| p.reference.clone()).collect()
    };
    assert_eq!(names(&read.parts), ["R2"]);
    assert_eq!(names(&read.dnp), ["R1"]);
    let contrary = "ref,val,package,x,y,rot,side,dnp,fitted\nR1,10k,R,1,1,0,top,yes,yes\n";
    assert!(parse_all(contrary, &Profile::default()).is_err());
}

fn job() -> Job {
    let cfg = MachineConfig::parse("").unwrap();
    let parts = from_csv(PARTS).unwrap();
    let feeders = feeding::from_csv(FEEDERS).unwrap();
    let picks = assign(&parts, &feeders, Some(Side::Top));
    let plan = plan_advanced(
        &parts,
        &feeders,
        &picks,
        &Catalog::new(),
        &cfg,
        &Options::default(),
    )
    .unwrap();
    Job::new(plan, feeders, cfg).unwrap()
}

#[test]
fn a_saved_state_with_another_number_of_nozzles_changes_nothing() {
    let mut j = job();
    j.step().unwrap();
    let mut saved: serde_json::Value = serde_json::from_str(&j.save_state()).unwrap();
    saved["machine"]["holding"] = serde_json::json!([null, null, null, null, null, null]);
    let mut fresh = job();
    let before = fresh.save_state();
    assert!(fresh.restore_state(&saved.to_string()).is_err());
    assert_eq!(fresh.save_state(), before);
}

#[test]
fn a_save_over_a_damaged_queue_keeps_the_good_copy() {
    let dir = scratch("queue");
    let path = dir.join("q.csv");
    let path = path.to_str().unwrap();
    let mut q = Queue::new();
    q.add(Entry::new("a", Kind::Parts, "board.pos", "feeders.csv", 1))
        .unwrap();
    queue::write_file(path, &q).unwrap();
    queue::write_file(path, &q).unwrap();
    std::fs::write(path, "damaged").unwrap();
    queue::write_file(path, &q).unwrap();
    assert_eq!(
        queue::read_file(&format!("{path}.prev"), 1_000_000).unwrap(),
        q
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_quantity_of_a_row_is_bought_when_it_is_larger_than_its_references() {
    let bom = Bom::parse("Designator,Qty,Value\n\"R1,R2\",10,10k\n", MAX_BOM_ROWS).unwrap();
    let lines = order(&bom, 1, 0.0, 0, &[]).unwrap();
    assert_eq!(lines[0].per_board, 10);
    assert_eq!(bom.quantity_notes().len(), 1);
}

#[test]
fn the_ring_of_a_mark_is_measured_to_the_edge_of_the_pad() {
    let feature = |kind, id: &str, x, w| Feature {
        kind,
        id: id.to_string(),
        x,
        y: 40.0,
        w,
        h: w,
        side: Side::Top,
    };
    let features = [
        feature(DfmKind::Fiducial, "F1", 50.0, 1.0),
        feature(DfmKind::Pad, "R1", 52.6, 5.0),
    ];
    let limits = Limits::from_config(&MachineConfig::default());
    let found = check(&[], &features, &Catalog::new(), &limits);
    assert!(found.findings.iter().any(|f| f.rule == Rule::FiducialRing));
}

#[test]
fn an_angle_with_two_decimals_is_kept_by_equivalents() {
    let mut parts = from_csv(PARTS).unwrap();
    parts[0].rotation = 22.25;
    let groups = Groups::parse("group,value,package\na,10k,R\n").unwrap();
    let outcome = resolve(&parts, &[], &groups);
    let table = parts_csv(&parts, &outcome);
    assert!(table.contains(",22.25,top"), "{table}");
    assert!(table.contains(",90.0,top"), "{table}");
}

#[test]
fn the_name_of_an_0805_is_the_usual_one() {
    let name = from_package("C_0805", Density::Nominal)
        .unwrap()
        .name()
        .unwrap();
    assert!(name.starts_with("CAPC2012"), "{name}");
}

#[test]
fn a_family_that_is_not_usual_is_warned() {
    let o = run(&[
        "ipc-name", "--make", "foo", "--length", "1.6", "--width", "0.8", "--height", "0.5",
    ]);
    assert!(o.status.success(), "{}", text(&o.stderr));
    assert!(
        text(&o.stderr).contains("not a usual family"),
        "{}",
        text(&o.stderr)
    );
}

#[test]
fn two_tapes_that_do_not_fit_side_by_side_are_warned() {
    let feeders =
        feeding::from_csv("id,value,package,x,y,count\nF1,10k,R,-20,10,10\nF2,100n,R,-20,14,10\n")
            .unwrap();
    let mut catalog = Catalog::new();
    catalog.add_packages("package,tape_mm\nR,8\n").unwrap();
    let found = feedlib::check(&feeders, Some(&catalog), &feedlib::Rules::default());
    assert!(
        found
            .iter()
            .any(|f| f.message.contains("does not fit beside")),
        "{found:?}"
    );
}

#[test]
fn a_mark_of_the_board_is_not_a_part_without_a_feeder() {
    let dir = scratch("marks");
    let parts = dir.join("p.csv");
    let feeders = dir.join("f.csv");
    std::fs::write(&parts, format!("{PARTS}FID1,fiducial,FID,1,1,0,top\n")).unwrap();
    std::fs::write(&feeders, FEEDERS).unwrap();
    let o = run(&[
        "split-job",
        parts.to_str().unwrap(),
        feeders.to_str().unwrap(),
        "--machines",
        "1",
    ]);
    assert!(o.status.success(), "{}{}", text(&o.stdout), text(&o.stderr));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_stopped_session_does_not_say_that_the_motors_were_released() {
    struct Closed;
    impl Link for Closed {
        fn exchange(&mut self, _: &str, _: f64) -> Result<Vec<String>, LinkError> {
            Err(LinkError::Closed("unplugged".into()))
        }
        fn pause(&mut self, _: f64) {}
        fn now(&self) -> f64 {
            0.0
        }
    }
    let profile = DriverProfile::parse(include_str!("../examples/driver_marlin.cfg")).unwrap();
    let mut s = Session::new(&profile, Closed);
    assert!(s.connect().is_err());
    assert!(s.release().is_err());
}
