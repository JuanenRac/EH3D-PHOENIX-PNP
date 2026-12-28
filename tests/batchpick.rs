// =============================================================================
// EH3D-PHOENIX-PNP - tests/batchpick.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! `batch_pick`: a head with several nozzles picks every part of a batch, turns the nozzles and then places them. Tried on the lines of the script and on the simulated controller.

use eh3d_phoenix_pnp::driver::Session;
use eh3d_phoenix_pnp::error::Code;
use eh3d_phoenix_pnp::gcodedriver::DriverProfile;
use eh3d_phoenix_pnp::gcodesim::{Faults, GcodeSim, SimLink};
use eh3d_phoenix_pnp::plan::Placement;
use eh3d_phoenix_pnp::toolpath::{
    self, check_heights_at, check_heights_batched, Carried, PlacedPart,
};

const MARLIN: &str = include_str!("../examples/driver_marlin.cfg");

/// The example profile with two nozzles, a valve for each and no blow-off.
fn batch_text() -> String {
    let base = MARLIN
        .replace("release = blow", "release = none")
        .replace("interlock = blow | off | xy", "")
        .replace("nozzles = 1", "nozzles = 2")
        .replace("batch_pick = no", "");
    format!(
        "{base}\nnozzle_select = T{{index}}\nactuator = v1 | M42 P7 S255 | M42 P7 S0\nactuator = v2 | M42 P8 S255 | M42 P8 S0\nnozzle_valve = 1 | v1\nnozzle_valve = 2 | v2\nsafe_stop = M42 P7 S0\nsafe_stop = M42 P8 S0\nbatch_pick = yes\n"
    )
}

fn placement(reference: &str, nozzle: usize, batch: usize, x: f64) -> Placement {
    Placement {
        reference: reference.to_string(),
        feeder: "F".to_string(),
        pick: (-20.0, 10.0),
        x,
        y: 20.0,
        rotation: 90.0,
        nozzle_pick_deg: 0.0,
        nozzle_place_deg: 90.0,
        z_place: None,
        batch,
        nozzle,
    }
}

fn three() -> Vec<Placement> {
    vec![
        placement("R1", 0, 0, 10.0),
        placement("R2", 1, 0, 30.0),
        placement("R3", 0, 1, 50.0),
    ]
}

fn position(lines: &[String], wanted: &str) -> Vec<usize> {
    lines
        .iter()
        .enumerate()
        .filter(|(_, l)| l.as_str() == wanted)
        .map(|(i, _)| i)
        .collect()
}

#[test]
fn a_batch_is_picked_whole_the_nozzles_are_turned_and_then_the_parts_are_placed() {
    let profile = DriverProfile::parse(&batch_text()).unwrap();
    let lines = toolpath::script(&profile, &three()).unwrap();
    let (on1, on2) = (
        position(&lines, "M42 P7 S255"),
        position(&lines, "M42 P8 S255"),
    );
    let (off1, off2) = (position(&lines, "M42 P7 S0"), position(&lines, "M42 P8 S0"));
    assert_eq!((on1.len(), on2.len(), off1.len(), off2.len()), (2, 1, 2, 1));
    // both picks of the first batch come before its first place, and the second batch after the first
    assert!(on1[0] < on2[0] && on2[0] < off1[0] && off1[0] < off2[0]);
    assert!(off2[0] < on1[1]);
    // each nozzle is turned on its own line, before the long move, after the last pick
    let turns: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter(|(i, l)| *i > on2[0] && *i < off1[0] && l.starts_with("G1 E90"))
        .map(|(i, _)| i)
        .collect();
    assert_eq!(turns.len(), 2, "{lines:#?}");
    // the pump of the motor is on from the first pick to the last place of the batch
    let pump_on = position(&lines, "M42 P5 S255");
    let pump_off = position(&lines, "M42 P5 S0");
    assert_eq!((pump_on.len(), pump_off.len()), (2, 2));
    assert!(pump_on[0] < on1[0] && pump_off[0] > off2[0]);
}

#[test]
fn the_simulated_controller_places_every_part_of_a_job_with_batches() {
    let profile = DriverProfile::parse(&batch_text()).unwrap();
    let mut session = Session::new(
        &profile,
        SimLink::new(GcodeSim::new(&profile, Faults::default(), 1)),
    );
    session.connect().unwrap();
    session.home().unwrap();
    let report = session.run_placements(&three());
    assert!(report.failed.is_none(), "{:?}", report.failed);
    assert_eq!(report.placed, 3);
}

#[test]
fn a_controller_that_goes_silent_in_a_batch_stops_the_job_and_switches_the_valves_off() {
    let profile = DriverProfile::parse(&batch_text()).unwrap();
    let faults = Faults {
        silent_at: Some(20),
        ..Faults::default()
    };
    let mut session = Session::new(&profile, SimLink::new(GcodeSim::new(&profile, faults, 1)));
    session.connect().unwrap();
    session.home().unwrap();
    let report = session.run_placements(&three());
    assert!(report.failed.is_some());
    assert!(report.placed < 3);
}

#[test]
fn without_batch_pick_the_lines_are_the_ones_of_one_part_at_a_time() {
    let on = batch_text();
    let off = DriverProfile::parse(&on.replace("batch_pick = yes", "batch_pick = no")).unwrap();
    let lines = toolpath::script(&off, &three()).unwrap();
    assert!(position(&lines, "M42 P7 S255").is_empty());
    assert_eq!(position(&lines, "M42 P5 S255").len(), 3);
    assert!(!DriverProfile::parse(MARLIN).unwrap().batch_pick);
}

#[test]
fn batch_pick_is_refused_when_a_part_could_be_dropped_or_blown_away() {
    let good = batch_text();
    DriverProfile::parse(&good).unwrap();
    for (from, to, key) in [
        ("release = none", "release = blow", "batch_pick"),
        ("nozzle_valve = 2 | v2", "", "batch_pick"),
        (
            "nozzle_valve = 2 | v2",
            "nozzle_valve = 2 | v1",
            "batch_pick",
        ),
        (
            "nozzle_valve = 2 | v2",
            "nozzle_valve = 2 | pump",
            "batch_pick",
        ),
        ("safe_stop = M42 P8 S0", "", "batch_pick"),
        ("nozzle_select = T{index}", "", "batch_pick"),
        (
            "nozzle_valve = 2 | v2",
            "nozzle_valve = 2 | v9",
            "nozzle_valve",
        ),
        (
            "nozzle_valve = 2 | v2",
            "nozzle_valve = 3 | v2",
            "nozzle_valve",
        ),
    ] {
        let error = DriverProfile::parse(&good.replace(from, to)).unwrap_err();
        assert_eq!(error.key, key, "{from} -> {to}");
    }
}

/// A part for the check of the heights: a body of 2 by 1 mm.
fn standing(reference: &str, height_mm: f64, pick: (f64, f64), at: (f64, f64)) -> PlacedPart {
    PlacedPart {
        reference: reference.to_string(),
        height_mm,
        pick,
        at,
        body: Some((2.0, 1.0)),
        tip_z_mm: 0.0,
    }
}

#[test]
fn the_check_by_places_follows_the_part_of_every_nozzle_of_a_batch() {
    let second = (20.0, 0.0);
    let carried = [
        Carried {
            batch: 0,
            offset: (0.0, 0.0),
        },
        Carried {
            batch: 1,
            offset: (0.0, 0.0),
        },
        Carried {
            batch: 1,
            offset: second,
        },
    ];
    let job = |tall_at: (f64, f64)| {
        vec![
            standing("T1", 6.0, (-50.0, 0.0), tall_at),
            standing("A1", 2.0, (0.0, 0.0), (0.0, 40.0)),
            standing("B1", 2.0, (10.0, 0.0), (10.0, 40.0)),
        ]
    };
    // (17, 28) is 7 mm from the straight way of B1, but the head takes B1 along (10, 0) to (20, 40) on its way to put A1 down
    let beside = job((17.0, 28.0));
    check_heights_at(10.0, 1.6, 1.0, &beside, true).unwrap();
    let e = check_heights_batched(10.0, 1.6, 1.0, &beside, &carried).unwrap_err();
    assert_eq!(e.code, Code::ZHeadWouldHit);
    assert!(
        e.detail.starts_with("B1") && e.detail.contains("T1"),
        "{}",
        e.detail
    );
    // away from every stretch, it lets the job through where the careful check does not
    let away = job((100.0, 100.0));
    check_heights_batched(10.0, 1.6, 1.0, &away, &carried).unwrap();
    assert!(check_heights_at(10.0, 1.6, 1.0, &away, false).is_err());
    // without the list of how each part is carried every part placed before counts
    assert!(check_heights_batched(10.0, 1.6, 1.0, &away, &[]).is_err());
}
