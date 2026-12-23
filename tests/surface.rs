// =============================================================================
// EH3D-PHOENIX-PNP - tests/surface.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The planner that follows a bent board and the stroke of a drag feeder: with no table and no setting the plan is the one it always was; with a table every placement says how much higher
//! the board is there; a board that bends too much, a zero or a place outside the measured area refuse the plan; a strip takes its picks from the stroke of the drag feeder and not one pitch
//! further at each pick; and a job with a table puts each part down at its own height plus the rise of the board, and is refused without `z_place_per_part`. Everything is simulated.

use eh3d_phoenix_pnp::catalog::Catalog;
use eh3d_phoenix_pnp::config::MachineConfig;
use eh3d_phoenix_pnp::error::{Code, PnpError};
use eh3d_phoenix_pnp::feeders::Feeder;
use eh3d_phoenix_pnp::feeding::{assign, FeederKind, FeederSpec};
use eh3d_phoenix_pnp::heightmap::{self, Grid};
use eh3d_phoenix_pnp::parts::{Part, Side};
use eh3d_phoenix_pnp::planner::{
    plan_advanced, plan_advanced_with, AdvancedPlan, Options, Surface,
};
use eh3d_phoenix_pnp::preflight::preflight;

fn part(reference: &str, x: f64, y: f64) -> Part {
    Part {
        reference: reference.into(),
        value: "10k".into(),
        package: "R_0402".into(),
        x,
        y,
        rotation: 0.0,
        side: Side::Top,
    }
}

fn strip(id: &str, pitch: f64, count: u32) -> FeederSpec {
    let mut f = FeederSpec::from_basic(Feeder {
        id: id.into(),
        value: "10k".into(),
        package: "R_0402".into(),
        x: 100.0,
        y: 50.0,
        count,
    });
    f.kind = FeederKind::Strip {
        pitch,
        rotation: 0.0,
    };
    f
}

/// A grid that is 0 mm high at X 0 and rises 0.1 mm for each 10 mm of X (a tilted board), 0 to 60 in X and 0 to 40 in Y.
fn tilted() -> Grid {
    let mut text = String::from("x_mm,y_mm,z_mm\n");
    for y in [0, 40] {
        for x in [0, 30, 60] {
            text.push_str(&format!("{x},{y},{}\n", f64::from(x) / 100.0));
        }
    }
    heightmap::parse(&text).unwrap()
}

fn run(
    parts: &[Part],
    feeders: &[FeederSpec],
    cfg: &MachineConfig,
    surface: &Surface,
) -> Result<AdvancedPlan, PnpError> {
    let catalog = Catalog::new();
    let picks = assign(parts, feeders, Some(Side::Top));
    plan_advanced_with(
        parts,
        feeders,
        &picks,
        &catalog,
        cfg,
        &Options::default(),
        surface,
    )
}

fn board() -> Vec<Part> {
    vec![
        part("R1", 10.0, 10.0),
        part("R2", 30.0, 20.0),
        part("R3", 50.0, 30.0),
    ]
}

#[test]
fn without_a_table_or_the_setting_the_plan_is_what_it_always_was() {
    let cfg = MachineConfig::default();
    let parts = board();
    let feeders = [strip("S1", 2.0, 50)];
    let plain = run(&parts, &feeders, &cfg, &Surface::default()).unwrap();
    assert!(plain.details.iter().all(|d| d.dz_mm.is_none()));
    assert!(!plain.to_json().contains("dz_mm"));
    // the plan made from the configuration of a default machine is the same one
    let catalog = Catalog::new();
    let picks = assign(&parts, &feeders, Some(Side::Top));
    let from_cfg = plan_advanced(
        &parts,
        &feeders,
        &picks,
        &catalog,
        &cfg,
        &Options::default(),
    )
    .unwrap();
    assert_eq!(from_cfg, plain);
    // the picks of a strip walk one pitch at each pick
    let mut at: Vec<(String, f64)> = plain
        .plan
        .placements
        .iter()
        .map(|p| (p.reference.clone(), p.pick.0))
        .collect();
    at.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(
        at,
        [
            ("R1".into(), 100.0),
            ("R2".into(), 102.0),
            ("R3".into(), 104.0)
        ]
    );
}

#[test]
fn every_placement_says_how_much_higher_the_board_is_there() {
    let cfg = MachineConfig::default();
    let surface = Surface {
        heights: Some((tilted(), 1.0)),
        ..Surface::default()
    };
    let plan = run(&board(), &[strip("S1", 2.0, 50)], &cfg, &surface).unwrap();
    let mut rises: Vec<(String, f64)> = plan
        .plan
        .placements
        .iter()
        .zip(&plan.details)
        .map(|(p, d)| (p.reference.clone(), d.dz_mm.unwrap()))
        .collect();
    rises.sort_by(|a, b| a.0.cmp(&b.0));
    // the zero is the lowest corner (X 0): 0.1 mm for each 10 mm of X
    for (reference, dz) in &rises {
        let x = match reference.as_str() {
            "R1" => 10.0,
            "R2" => 30.0,
            _ => 50.0,
        };
        assert!((dz - x / 100.0).abs() < 1e-9, "{reference}: {dz}");
    }
    assert!(plan.to_json().contains("\"dz_mm\""));
    // a zero that is given moves the rise: at X 30 it is 0.3 less everywhere
    let at30 = Surface {
        zero: Some((30.0, 20.0)),
        ..surface
    };
    let plan = run(&board(), &[strip("S1", 2.0, 50)], &cfg, &at30).unwrap();
    let r2 = plan
        .plan
        .placements
        .iter()
        .position(|p| p.reference == "R2")
        .unwrap();
    assert!(plan.details[r2].dz_mm.unwrap().abs() < 1e-9);
}

#[test]
fn a_board_that_bends_too_much_or_a_place_outside_the_grid_refuses_the_plan() {
    let cfg = MachineConfig::default();
    let feeders = [strip("S1", 2.0, 50)];
    // the tilt is 0.6 mm: a limit of 0.5 refuses it
    let bent = Surface {
        heights: Some((tilted(), 0.5)),
        ..Surface::default()
    };
    let e = run(&board(), &feeders, &cfg, &bent).unwrap_err();
    assert_eq!(e.code, Code::PlanSetting);
    assert!(e.to_string().contains("heightmap_max_warp_mm"), "{e}");
    // a part beyond the 60 mm of the grid is refused by name, and nothing is guessed
    let out = [part("R1", 10.0, 10.0), part("R9", 75.0, 10.0)];
    let ok = Surface {
        heights: Some((tilted(), 1.0)),
        ..Surface::default()
    };
    let e = run(&out, &feeders, &cfg, &ok).unwrap_err();
    assert_eq!(e.code, Code::PlanSetting);
    assert!(e.to_string().contains("R9"), "{e}");
    // a zero outside the grid is refused too
    let far = Surface {
        zero: Some((500.0, 0.0)),
        ..ok
    };
    let e = run(&board(), &feeders, &cfg, &far).unwrap_err();
    assert!(e.to_string().contains("zero"), "{e}");
}

#[test]
fn a_strip_takes_its_picks_from_the_stroke_of_the_drag_feeder() {
    let cfg = MachineConfig::default();
    let parts: Vec<Part> = (1..=5)
        .map(|n| part(&format!("R{n}"), 5.0 * f64::from(n), 10.0))
        .collect();
    // pockets 2 mm apart and holes 4 mm apart: a stroke brings two pockets, the picks are at 0 and 2 mm and then at 0 again
    let surface = Surface {
        drag: Some((4.0, 4)),
        ..Surface::default()
    };
    let plan = run(&parts, &[strip("S1", 2.0, 50)], &cfg, &surface).unwrap();
    let mut at: Vec<(String, f64)> = plan
        .plan
        .placements
        .iter()
        .map(|p| (p.reference.clone(), p.pick.0))
        .collect();
    at.sort_by(|a, b| a.0.cmp(&b.0));
    let want: Vec<(String, f64)> = [100.0, 102.0, 100.0, 102.0, 100.0]
        .iter()
        .enumerate()
        .map(|(i, x)| (format!("R{}", i + 1), *x))
        .collect();
    assert_eq!(at, want);
    // a pitch that does not fit a stroke of the most picks refuses the plan, naming the strip
    let tight = Surface {
        drag: Some((4.0, 1)),
        ..Surface::default()
    };
    let e = run(&parts, &[strip("S1", 2.0, 50)], &cfg, &tight).unwrap_err();
    assert_eq!(e.code, Code::PlanSetting);
    assert!(e.to_string().contains("S1"), "{e}");
}

#[test]
fn the_settings_make_the_surface_and_a_table_that_cannot_be_read_is_never_a_flat_board() {
    let cfg =
        MachineConfig::parse("plan_drag_positions = yes\ndrag_max_picks_per_stroke = 3\n").unwrap();
    let s = Surface::from_config(&cfg).unwrap();
    assert_eq!(s.drag, Some((4.0, 3)));
    assert!(s.heights.is_none());
    let cfg = MachineConfig::parse("plan_height_map = no_such_table_of_heights.csv\n").unwrap();
    let e = Surface::from_config(&cfg).unwrap_err();
    assert!(e.contains("no_such_table_of_heights.csv"), "{e}");
    // the plan made from that configuration is refused, not made flat
    let parts = board();
    let feeders = [strip("S1", 2.0, 50)];
    let catalog = Catalog::new();
    let picks = assign(&parts, &feeders, Some(Side::Top));
    let e = plan_advanced(
        &parts,
        &feeders,
        &picks,
        &catalog,
        &cfg,
        &Options::default(),
    )
    .unwrap_err();
    assert_eq!(e.code, Code::PlanSetting);
    // the zero is text that is read when it is used
    assert_eq!(heightmap::parse_zero("").unwrap(), None);
    assert_eq!(
        heightmap::parse_zero(" 3 , 4.5 ").unwrap(),
        Some((3.0, 4.5))
    );
    assert!(heightmap::parse_zero("3").is_err());
    assert!(heightmap::parse_zero("a,b").is_err());
    assert!(heightmap::parse_zero("1e999,0").is_err());
}

#[test]
fn the_places_of_a_job_follow_the_table_and_without_the_height_of_each_part_it_is_refused() {
    use eh3d_phoenix_pnp::plan::Placement;
    use eh3d_phoenix_pnp::toolpath::job_height_offsets;
    let dir = std::env::temp_dir().join(format!("eh3d-surface-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("heights.csv");
    let mut text = String::from("x_mm,y_mm,z_mm\n");
    for y in [0, 40] {
        for x in [0, 30, 60] {
            text.push_str(&format!("{x},{y},{}\n", f64::from(x) / 100.0));
        }
    }
    std::fs::write(&file, text).unwrap();
    let path = file.to_string_lossy().replace('\\', "/");
    let placement = |reference: &str, x: f64, y: f64| Placement {
        reference: reference.into(),
        feeder: "S1".into(),
        pick: (0.0, 0.0),
        x,
        y,
        rotation: 0.0,
        nozzle_pick_deg: 0.0,
        nozzle_place_deg: 0.0,
        nozzle: 0,
        batch: 0,
        z_place: None,
    };
    let placements = [placement("R1", 0.0, 10.0), placement("R2", 30.0, 20.0)];
    // no table: nothing to add
    let none = MachineConfig::default();
    assert!(job_height_offsets(&placements, &none).unwrap().is_empty());
    // a table without the height of each part would change nothing: refused with its code
    let flat = MachineConfig::parse(&format!("plan_height_map = {path}\n")).unwrap();
    let e = job_height_offsets(&placements, &flat).unwrap_err();
    assert_eq!(e.code, Code::ZPlaceOffContact);
    assert!(e.to_string().contains("z_place_per_part"), "{e}");
    // with it the rise of each place comes back
    let each = MachineConfig::parse(&format!(
        "plan_height_map = {path}\nz_place_per_part = yes\n"
    ))
    .unwrap();
    let rise = job_height_offsets(&placements, &each).unwrap();
    assert!(
        rise[0].abs() < 1e-9 && (rise[1] - 0.3).abs() < 1e-9,
        "{rise:?}"
    );
    // a place outside the grid and a board that bends too much are refused
    let out = [placement("R9", 90.0, 10.0)];
    let e = job_height_offsets(&out, &each).unwrap_err();
    assert!(e.to_string().contains("R9"), "{e}");
    let strict = MachineConfig::parse(&format!(
        "plan_height_map = {path}\nz_place_per_part = yes\nheightmap_max_warp_mm = 0.5\n"
    ))
    .unwrap();
    let e = job_height_offsets(&placements, &strict).unwrap_err();
    assert!(e.to_string().contains("heightmap_max_warp_mm"), "{e}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_checks_say_what_heights_the_plan_follows_and_what_a_job_would_refuse() {
    let mut cfg = MachineConfig::default();
    let surface = Surface {
        heights: Some((tilted(), 1.0)),
        ..Surface::default()
    };
    let feeders = [strip("S1", 2.0, 50)];
    let plan = run(&board(), &feeders, &cfg, &surface).unwrap();
    let picks = assign(&board(), &feeders, Some(Side::Top));
    let told = |cfg: &MachineConfig, plan: &AdvancedPlan| {
        preflight(
            &board(),
            Side::Top,
            &picks,
            &Catalog::new(),
            cfg,
            Some(plan),
        )
    };
    let checks = told(&cfg, &plan);
    assert!(checks
        .iter()
        .any(|c| c.message.contains("heights of the board at 3 places")));
    assert!(checks
        .iter()
        .any(|c| c.message.contains("z_place_per_part = yes")));
    cfg.z_place_per_part = true;
    assert!(!told(&cfg, &plan)
        .iter()
        .any(|c| c.message.contains("z_place_per_part")));
    let flat = run(&board(), &feeders, &cfg, &Surface::default()).unwrap();
    assert!(!told(&cfg, &flat)
        .iter()
        .any(|c| c.message.contains("heights of the board")));
}
