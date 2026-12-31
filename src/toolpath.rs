// =============================================================================
// EH3D-PHOENIX-PNP - src/toolpath.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// EH3D-PHOENIX-PNP - the lines of a job and their fingerprint.
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D). GPL-3.0-or-later.
//! The lines that a driver profile writes for a plan, from connecting to switching the motors off, can be looked at before they are run, and the fingerprint of those lines
//! (SHA-256 of the lines, each one ended by a line break) says whether what is run is what was seen. The same plan and the same profile always give the same lines and the same
//! fingerprint; a line that changes, is added or goes, or a place that moves by a thousandth of a millimetre, gives another one. This is a local check of the lines of this program and nothing
//! authorises with it: the server makes its own hash of the request it holds, and that one (see `server`) is what authorises a job there. Nothing is sent anywhere; the lines are text.

use crate::catalog::Catalog;
use crate::config::MachineConfig;
use crate::error::{Code, Lang, PnpError};
use crate::feeders::{assign_side, Assigned, Feeder};
use crate::feeding::{self, FeederKind, FeederSpec};
use crate::fidcheck::{self, LocalInput, Refined};
use crate::gcodedriver::DriverProfile;
use crate::heightmap;
use crate::lottrace::Lot;
use crate::marks;
use crate::msg8::{num, say};
use crate::parts::{self, Part, Side};
use crate::plan::{plan, Placement, Plan, Settings};
use crate::seen::Seen;
use crate::sha256::sha256_hex;
use std::collections::{BTreeMap, BTreeSet};

/// How a job of the driver is planned.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct JobOptions {
    pub side: Side,
    /// For the bottom side: the width of the board.
    pub board_width_mm: Option<f64>,
    /// For the bottom side: where the left edge of the board is on the X axis.
    pub origin_x_mm: f64,
    /// Place what can be placed when the feeders do not cover the board.
    pub partial: bool,
}

/// The plan of a job of the driver.
#[derive(Debug, Clone, PartialEq)]
pub struct JobPlan {
    pub plan: Plan,
    /// The references of the parts that are marks of the board and are not placed.
    pub marks: Vec<String>,
    /// The references of the parts that the table says are not to be mounted.
    pub dnp: Vec<String>,
    /// The warning for turned trays and strips of the job, if any.
    pub turned: Option<String>,
    /// What the marks next to the parts moved, when the job was given them.
    pub local: Option<Refined>,
}

/// Plans the job that the driver sends, from the texts of the table of parts and of the table of feeders. As the plan of `schedule` does, the marks of the board are left out, the
/// rotation rules of the configuration (`rotation`) are applied, and the part is taken at the angle it lies at in its feeder (the column `rotation` of the feeders). The table of
/// feeders may have every column of the table of `schedule`; a feeder that is switched off is not used and a part of a tray or of a strip is refused, because this plan picks every
/// part of a feeder at one place.
pub fn plan_job(
    parts_text: &str,
    feeders_text: &str,
    profile: &DriverProfile,
    cfg: &MachineConfig,
    options: JobOptions,
    lang: Lang,
) -> Result<JobPlan, String> {
    plan_job_with(
        parts_text,
        feeders_text,
        profile,
        cfg,
        options,
        lang,
        &Catalog::new(),
    )
}

/// A part of a plan as the check of the heights sees it: its height, where the head picks it, where it is put down and the two sides of its body when the tables give them.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedPart {
    pub reference: String,
    pub height_mm: f64,
    /// Where the head picks the part (the feeder), in millimetres.
    pub pick: (f64, f64),
    /// Where the part is put down, in millimetres.
    pub at: (f64, f64),
    /// The long and the short side of the body, when known.
    pub body: Option<(f64, f64)>,
    /// How much lower the tip that carries the part hangs than the reference tip (`DriverProfile::nozzle_tip_z`); it takes room off the height of travel. A shorter tip (below 0) gives none back.
    pub tip_z_mm: f64,
}

/// The parts of a plan, in the order they are placed: the height of each part from the tables (its own row, else the one of its package, else `default_height_mm`), the place it is picked and
/// put down, and the size of its body when the tables have it.
fn placed_parts(
    placements: &[Placement],
    board: &[parts::Part],
    catalog: &Catalog,
    cfg: &MachineConfig,
    profile: &DriverProfile,
) -> Vec<PlacedPart> {
    let defaults = cfg.part_defaults();
    placements
        .iter()
        .map(|p| {
            let part = board.iter().find(|part| part.reference == p.reference);
            PlacedPart {
                reference: p.reference.clone(),
                height_mm: part.map_or(defaults.height_mm, |part| {
                    catalog.resolve(part, &defaults).height_mm
                }),
                pick: p.pick,
                at: (p.x, p.y),
                body: part.and_then(|part| catalog.body_size(part)),
                tip_z_mm: profile.nozzle_tip_z(p.nozzle),
            }
        })
        .collect()
}

/// The distance from the point `p` to the segment from `a` to `b` (to `a` when they are the same point). A value that is not a number gives NaN, which clears nothing.
fn segment_distance(a: (f64, f64), b: (f64, f64), p: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    ((a.0 + t * dx - p.0).powi(2) + (a.1 + t * dy - p.1).powi(2)).sqrt()
}

/// Whether the path of `part` from its feeder to its place keeps clear of `other`, which stands already. Both bodies must be known. The reach of each is the length of its diagonal, so that it
/// holds wherever the origin of the part is inside its body and whatever the angle, and the margin is added to it. Anything that cannot be said (an unknown size, a number that is not one)
/// is not clear.
fn path_clears(part: &PlacedPart, other: &PlacedPart, margin_mm: f64) -> bool {
    segment_clears((part.pick, part.at), part, other, margin_mm)
}

/// `path_clears` for one straight stretch of the way of `part`.
fn segment_clears(
    segment: ((f64, f64), (f64, f64)),
    part: &PlacedPart,
    other: &PlacedPart,
    margin_mm: f64,
) -> bool {
    let (Some(a), Some(b)) = (part.body, other.body) else {
        return false;
    };
    let reach = a.0.hypot(a.1) + b.0.hypot(b.1) + margin_mm;
    segment_distance(segment.0, segment.1, other.at) > reach
}

/// Whether the parts fit under the height of travel of the driver, with Z measured from the bed of the machine. The top of a part that is put down is the thickness of the board plus its
/// height, and the head keeps the margin `z_clearance_mm` above what it passes over.
///
/// Two things are refused, each with its own code: a part that cannot be carried at the height of travel even over the bare board (`PHOENIX-PNP-061`), and a part that would be carried
/// so low that its bottom (the height of travel less its own height) meets the highest part placed before it, with the margin (`PHOENIX-PNP-062`). The second takes the highest part
/// placed so far wherever it stands, so it can refuse a job that a path round the tall part would have allowed: it errs on the side of caution (`check_heights_at` looks at where the
/// parts stand). The heights of the places where a part is picked and put down (`z_pick_mm`, `z_place_mm`) are judged by `check_contact_heights`.
pub fn check_heights(
    z_travel_mm: f64,
    board_thickness_mm: f64,
    clearance_mm: f64,
    placed: &[(String, f64)],
) -> Result<(), PnpError> {
    let parts: Vec<PlacedPart> = placed
        .iter()
        .map(|(reference, height)| PlacedPart {
            reference: reference.clone(),
            height_mm: *height,
            pick: (0.0, 0.0),
            at: (0.0, 0.0),
            body: None,
            tip_z_mm: 0.0,
        })
        .collect();
    check_heights_at(z_travel_mm, board_thickness_mm, clearance_mm, &parts, false)
}

/// How one part of a job with `batch_pick` is carried: its batch and where its nozzle is from the first one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Carried {
    pub batch: usize,
    pub offset: (f64, f64),
}

/// A straight stretch of the way of a carried part and how many parts of the list stand on the board while the head goes along it.
type Stretch = (((f64, f64), (f64, f64)), usize);

/// The way of every part of a job with `batch_pick`: the head goes to each pick of a batch and then to each place, and a part that a nozzle holds goes with it at the offset of its
/// nozzle, from its own pick to its own place. A batch is a run of parts with the same number, as the steps of the driver take it.
fn batched_ways(placed: &[PlacedPart], carried: &[Carried]) -> Vec<Vec<Stretch>> {
    let count = placed.len().min(carried.len());
    let mut ways = vec![Vec::new(); placed.len()];
    let mut start = 0;
    while start < count {
        let batch = carried[start].batch;
        let end = (start..count)
            .find(|i| carried[*i].batch != batch)
            .unwrap_or(count);
        let head =
            |at: (f64, f64), i: usize| (at.0 - carried[i].offset.0, at.1 - carried[i].offset.1);
        // where the head stops, in order, and how many parts stand on the board on the way there
        let stops: Vec<((f64, f64), usize)> = (start..end)
            .map(|i| (head(placed[i].pick, i), start))
            .chain((start..end).map(|i| (head(placed[i].at, i), i)))
            .collect();
        let size = end - start;
        for (n, way) in ways[start..end].iter_mut().enumerate() {
            let offset = carried[start + n].offset;
            let on_part = |h: (f64, f64)| (h.0 + offset.0, h.1 + offset.1);
            for stop in n + 1..=size + n {
                way.push((
                    (on_part(stops[stop - 1].0), on_part(stops[stop].0)),
                    stops[stop].1,
                ));
            }
        }
        start = end;
    }
    ways
}

/// `check_heights_at` with the places of the parts for a head that picks in batches: a part placed before does not count only when every stretch of the way of the carried part that the
/// head goes while it stands keeps clear of it. A part with no way (the lists do not match) always counts.
pub fn check_heights_batched(
    z_travel_mm: f64,
    board_thickness_mm: f64,
    clearance_mm: f64,
    placed: &[PlacedPart],
    carried: &[Carried],
) -> Result<(), PnpError> {
    let ways = batched_ways(placed, carried);
    check_carried(
        z_travel_mm,
        board_thickness_mm,
        clearance_mm,
        placed,
        |part, other| {
            !ways[part].is_empty()
                && ways[part].iter().all(|(segment, standing)| {
                    other >= *standing
                        || segment_clears(*segment, &placed[part], &placed[other], clearance_mm)
                })
        },
    )
}

/// `check_heights` with the places of the parts. With `use_positions` a part placed before the one that is carried does not count when the path of the carried part, from its feeder to
/// its place, stays further from it than the length of the diagonal of both bodies and the margin `clearance_mm` (see `path_clears`); a part whose body size is not known always counts. A head that
/// picks in batches must use `check_heights_batched`: its nozzles carry their parts at their own offsets, which this does not follow. With `use_positions` off the answer is the one of
/// `check_heights`.
pub fn check_heights_at(
    z_travel_mm: f64,
    board_thickness_mm: f64,
    clearance_mm: f64,
    placed: &[PlacedPart],
    use_positions: bool,
) -> Result<(), PnpError> {
    check_carried(
        z_travel_mm,
        board_thickness_mm,
        clearance_mm,
        placed,
        |part, other| use_positions && path_clears(&placed[part], &placed[other], clearance_mm),
    )
}

/// The check of the height of travel; `clears(part, other)` says that the carried part never comes near the part `other` that stands.
fn check_carried(
    z_travel_mm: f64,
    board_thickness_mm: f64,
    clearance_mm: f64,
    placed: &[PlacedPart],
    clears: impl Fn(usize, usize) -> bool,
) -> Result<(), PnpError> {
    // a thousandth of a millimetre of rounding in the sums does not refuse a job that fits exactly
    const SLACK: f64 = 1e-6;
    for (index, part) in placed.iter().enumerate() {
        let (reference, height) = (&part.reference, part.height_mm);
        let alone = board_thickness_mm + height + clearance_mm;
        // a longer tip carries its part that much lower
        let hang = part.tip_z_mm.max(0.0);
        let room = z_travel_mm - hang;
        if alone > room + SLACK {
            let tip = if hang > 0.0 {
                format!(" less the {} mm that the tip hangs lower", num(hang))
            } else {
                String::new()
            };
            return Err(PnpError::new(
                Code::ZPartTooTall,
                format!(
                    "{reference}: the board {} mm + the part {} mm + the margin {} mm = {} mm is over z_travel_mm {} mm{tip}",
                    num(board_thickness_mm),
                    num(height),
                    num(clearance_mm),
                    num(alone),
                    num(z_travel_mm)
                ),
            ));
        }
        let bottom = room - height;
        // the highest of the parts placed before that the carried part would reach and whose place its path does not clear (the first of them among equals)
        let mut in_the_way: Option<&PlacedPart> = None;
        for (before, other) in placed[..index].iter().enumerate() {
            let needed = board_thickness_mm + other.height_mm + clearance_mm;
            if bottom + SLACK >= needed {
                continue;
            }
            if clears(index, before) {
                continue;
            }
            if in_the_way.is_none_or(|b| other.height_mm > b.height_mm) {
                in_the_way = Some(other);
            }
        }
        if let Some(first) = in_the_way {
            return Err(PnpError::new(
                Code::ZHeadWouldHit,
                format!(
                    "{reference}: carried at z_travel_mm {} mm the part reaches down to {} mm, and {} placed before it stands up to {} mm with the margin",
                    num(z_travel_mm),
                    num(bottom),
                    first.reference,
                    num(board_thickness_mm + first.height_mm + clearance_mm)
                ),
            ));
        }
    }
    Ok(())
}

/// The heights at which the nozzle touches the part, judged against `z_pick_mm` and `z_place_mm` of the profile, all measured from the bed of the machine like `z_travel_mm`. A part is touched
/// in its feeder at `feeder_top_mm` plus its height and on the board at `board_thickness_mm` plus its height. When a height of the profile is further from that than `tolerance_mm`, up or down, for
/// any part, the job is refused before anything is sent: lower, the nozzle would push the part into the feeder or the board; higher, it would take the part from too far or let it fall. The pick is
/// judged first, part by part in the order of the plan. A height that is not a number is never accepted. A job with parts of very different heights needs a tolerance that covers them (`z_contact_tolerance_mm`).
pub fn check_contact_heights(
    z_pick_mm: f64,
    z_place_mm: f64,
    feeder_top_mm: f64,
    board_thickness_mm: f64,
    tolerance_mm: f64,
    placed: &[PlacedPart],
) -> Result<(), PnpError> {
    // a thousandth of a millimetre of rounding in the sums does not refuse a job that fits exactly
    const SLACK: f64 = 1e-6;
    for part in placed {
        let judged = [
            (
                Code::ZPickOffContact,
                "z_pick_mm",
                "the feeder",
                feeder_top_mm,
                z_pick_mm,
            ),
            (
                Code::ZPlaceOffContact,
                "z_place_mm",
                "the board",
                board_thickness_mm,
                z_place_mm,
            ),
        ];
        for (code, key, what, base, z) in judged {
            let touched = base + part.height_mm;
            let off = (z - touched).abs();
            if !off.is_finite() || off > tolerance_mm + SLACK {
                return Err(PnpError::new(
                    code,
                    format!(
                        "{}: the nozzle touches the part at {} mm ({what} {} mm + the part {} mm) and {key} is {} mm, {} mm {} it, over the tolerance {} mm",
                        part.reference,
                        num(touched),
                        num(base),
                        num(part.height_mm),
                        num(z),
                        num(off),
                        if z < touched { "under" } else { "over" },
                        num(tolerance_mm)
                    ),
                ));
            }
        }
    }
    Ok(())
}

/// Gives each placement its own height of the place, measured from the bed of the machine: the thickness of the board plus the height of the part (`placed` is the list of
/// `placed_parts`, in the order of the placements). A part is put down where it is touched, so a flat part and a tall one are not put down at the same Z. A height that is not a number, or a
/// list that is not the one of the placements, is refused with `PHOENIX-PNP-064` and nothing is given.
pub fn assign_place_heights(
    placements: &mut [Placement],
    placed: &[PlacedPart],
    board_thickness_mm: f64,
) -> Result<(), PnpError> {
    if placements.len() != placed.len() {
        return Err(PnpError::new(
            Code::ZPlaceOffContact,
            format!(
                "{} placements and {} heights of parts",
                placements.len(),
                placed.len()
            ),
        ));
    }
    let mut heights = Vec::with_capacity(placed.len());
    for part in placed {
        let z = board_thickness_mm + part.height_mm;
        if !z.is_finite() {
            return Err(PnpError::new(
                Code::ZPlaceOffContact,
                format!(
                    "{}: the height of the place is not a number",
                    part.reference
                ),
            ));
        }
        heights.push(z);
    }
    for (placement, z) in placements.iter_mut().zip(heights) {
        placement.z_place = Some(z);
    }
    Ok(())
}

/// How much higher the bent board is at each placement of a job than at the zero of the heights, in the order of the placements, from the table `plan_height_map` of the configuration; empty
/// when the configuration gives no table. The job puts each part down at its own height only (`z_place_per_part = yes`): with one height for all of them a table would change nothing, so a
/// table without it is refused, as is a board that bends more than `heightmap_max_warp_mm` and a place outside the measured area (`PHOENIX-PNP-064`).
pub fn job_height_offsets(
    placements: &[Placement],
    cfg: &MachineConfig,
) -> Result<Vec<f64>, PnpError> {
    let refuse = |m: String| PnpError::new(Code::ZPlaceOffContact, m);
    if cfg.plan_height_map.trim().is_empty() {
        return Ok(Vec::new());
    }
    if !cfg.z_place_per_part {
        return Err(refuse(
            "plan_height_map needs z_place_per_part = yes: with one height for every part a table of heights would change nothing".to_string(),
        ));
    }
    let grid = heightmap::load(cfg.plan_height_map.trim()).map_err(refuse)?;
    let zero = heightmap::parse_zero(&cfg.plan_height_zero).map_err(refuse)?;
    let places: Vec<(&str, f64, f64)> = placements
        .iter()
        .map(|p| (p.reference.as_str(), p.x, p.y))
        .collect();
    heightmap::offsets(&grid, zero, cfg.heightmap_max_warp_mm, &places).map_err(refuse)
}

/// `plan_job`, with the tables of packages and of parts that give the height of each part. Before the plan is given, the heights of the parts are checked against `z_travel_mm` of the
/// profile (see `check_heights`), so that a job that would drive the head into the board or into a part is refused before anything is sent.
pub fn plan_job_with(
    parts_text: &str,
    feeders_text: &str,
    profile: &DriverProfile,
    cfg: &MachineConfig,
    options: JobOptions,
    lang: Lang,
    catalog: &Catalog,
) -> Result<JobPlan, String> {
    let tables = JobTables {
        catalog,
        lots: None,
    };
    plan_job_traced(
        parts_text,
        feeders_text,
        profile,
        cfg,
        options,
        lang,
        &tables,
    )
}

/// The tables that a job may be given besides the parts and the feeders: the tables of packages and of parts that give the height and the footprint of each part, and, when the trace of
/// the parts is asked for, the table of the lots of the reels (a feeder that gives parts and has no lot in it refuses the job, `PHOENIX-PNP-070`).
#[derive(Debug, Clone, Copy)]
pub struct JobTables<'a> {
    pub catalog: &'a Catalog,
    pub lots: Option<&'a [Lot]>,
}

/// A job is never validated without a table that says the height and the footprint of its parts: the tables must hold at least one package or one part (`PHOENIX-PNP-071`). A table with
/// only its header counts as no table, so that asking for one cannot be met by an empty file. `driver-run` and `toolpath-hash` make this check before they read anything; the library
/// functions that plan a job (`plan_job`) stay open to a catalog with nothing in it, for the callers that have no table.
pub fn require_tables(tables: &JobTables) -> Result<(), PnpError> {
    if tables.catalog.is_empty() {
        return Err(PnpError::new(
            Code::JobNoTables,
            "give --packages (a table of packages) or --catalog (a table of parts) with at least one row".to_string(),
        ));
    }
    Ok(())
}

/// What `check_job` looks at: the board as the plan saw it, the feeders in the order the plan numbers them, what each part was given, the plan itself and the tables.
#[derive(Debug, Clone, Copy)]
pub struct JobView<'a> {
    pub board: &'a [Part],
    pub specs: &'a [FeederSpec],
    pub assigned: &'a Assigned,
    pub plan: &'a Plan,
    pub tables: JobTables<'a>,
    /// How many nozzles the head has.
    pub nozzles: usize,
}

/// The names of a list for a message: the first eight and how many more there are.
fn named(names: &[String]) -> String {
    const MOST: usize = 8;
    let head = names
        .iter()
        .take(MOST)
        .cloned()
        .collect::<Vec<String>>()
        .join(", ");
    if names.len() > MOST {
        format!("{head} and {} more", names.len() - MOST)
    } else {
        head
    }
}

/// Whether the feeders cover the board. Without `partial` a feeder that is short of parts is refused with `PHOENIX-PNP-065` and a part that no feeder holds with `PHOENIX-PNP-066`; with
/// `partial` the person has chosen to place only what can be placed, and nothing is refused here.
pub fn check_coverage(assigned: &Assigned, partial: bool) -> Result<(), PnpError> {
    if partial {
        return Ok(());
    }
    if !assigned.short.is_empty() {
        let list: Vec<String> = assigned
            .short
            .iter()
            .map(|(id, n)| format!("feeder {id} is short of {n} parts"))
            .collect();
        return Err(PnpError::new(
            Code::JobFeederNoStock,
            format!(
                "{} (use --partial to place only what can be placed)",
                named(&list)
            ),
        ));
    }
    if !assigned.without_feeder.is_empty() {
        return Err(PnpError::new(
            Code::JobPartNoFeeder,
            format!(
                "{} (use --partial to place only what can be placed)",
                named(&assigned.without_feeder)
            ),
        ));
    }
    Ok(())
}

/// The parts that the plan places, in the order of the assignments.
fn assigned_parts<'a>(v: &JobView<'a>) -> Vec<&'a Part> {
    v.assigned
        .assignments
        .iter()
        .filter_map(|a| v.board.get(a.part))
        .collect()
}

/// The checks of a job that need its plan, in a fixed order, and the first one that is not passed refuses the job: a part with no footprint (`PHOENIX-PNP-067`: an empty package, or a
/// package that no table describes when tables were given), an angle that is not a valid angle (`068`), an order of the placements that is not the board (a part missing, a part twice,
/// a nozzle or a batch that the head does not have, `069`) and, when the table of lots is given, a feeder with no lot (`070`). Nothing here writes or sends anything.
pub fn check_job(v: &JobView) -> Result<(), PnpError> {
    let parts = assigned_parts(v);
    let mut bad: Vec<String> = Vec::new();
    for p in &parts {
        if p.package.trim().is_empty() {
            bad.push(format!("{} has no package", p.reference));
        } else if !v.tables.catalog.is_empty() && !v.tables.catalog.is_defined(p) {
            bad.push(format!(
                "{} ({}) is in none of the tables",
                p.reference,
                p.package.trim()
            ));
        }
    }
    if !bad.is_empty() {
        return Err(PnpError::new(Code::JobPartNoFootprint, named(&bad)));
    }
    for p in &parts {
        if !(p.rotation.is_finite() && (0.0..=360.0).contains(&p.rotation)) {
            bad.push(format!("{} has the rotation {}", p.reference, p.rotation));
        }
    }
    for pl in &v.plan.placements {
        for (what, degrees) in [
            ("rotation", pl.rotation),
            ("angle of the nozzle at the pick", pl.nozzle_pick_deg),
            ("angle of the nozzle at the place", pl.nozzle_place_deg),
        ] {
            if !degrees.is_finite() {
                bad.push(format!("{}: the {what} is not a number", pl.reference));
            }
        }
    }
    let tapes: BTreeSet<&str> = v
        .assigned
        .assignments
        .iter()
        .filter_map(|a| v.specs.get(a.feeder))
        .filter(|s| !s.tape_rotation.is_finite())
        .map(|s| s.base.id.as_str())
        .collect();
    for id in tapes {
        bad.push(format!(
            "feeder {id}: the rotation of the tape is not a number"
        ));
    }
    if !bad.is_empty() {
        return Err(PnpError::new(Code::JobRotationBad, named(&bad)));
    }
    let mut want: BTreeMap<&str, usize> = BTreeMap::new();
    for p in &parts {
        *want.entry(p.reference.as_str()).or_insert(0) += 1;
    }
    let mut got: BTreeMap<&str, usize> = BTreeMap::new();
    for pl in &v.plan.placements {
        *got.entry(pl.reference.as_str()).or_insert(0) += 1;
    }
    for (reference, n) in &got {
        match want.get(reference) {
            None => bad.push(format!("{reference} is in the plan and not on the board")),
            Some(w) if w < n => bad.push(format!("{reference} is placed {n} times")),
            Some(_) => {}
        }
    }
    for (reference, w) in &want {
        if got.get(reference).copied().unwrap_or(0) < *w {
            bad.push(format!("{reference} is not in the plan"));
        }
    }
    let mut used: BTreeSet<(usize, usize)> = BTreeSet::new();
    let mut last_batch = 0;
    for pl in &v.plan.placements {
        if pl.nozzle >= v.nozzles.max(1) {
            bad.push(format!(
                "{}: nozzle {} is not one of the {} of the head",
                pl.reference,
                pl.nozzle,
                v.nozzles.max(1)
            ));
        }
        if pl.batch >= v.plan.batches || pl.batch < last_batch {
            bad.push(format!(
                "{}: batch {} is out of the order of the {} batches",
                pl.reference, pl.batch, v.plan.batches
            ));
        }
        last_batch = last_batch.max(pl.batch);
        if !used.insert((pl.batch, pl.nozzle)) {
            bad.push(format!(
                "{}: nozzle {} is used twice in batch {}",
                pl.reference, pl.nozzle, pl.batch
            ));
        }
    }
    if !bad.is_empty() {
        return Err(PnpError::new(Code::JobOrderBad, named(&bad)));
    }
    if let Some(lots) = v.tables.lots {
        let missing: BTreeSet<&str> = v
            .assigned
            .assignments
            .iter()
            .filter_map(|a| v.specs.get(a.feeder))
            .map(|s| s.base.id.as_str())
            .filter(|id| !lots.iter().any(|l| l.feeder == *id))
            .collect();
        if !missing.is_empty() {
            let list: Vec<String> = missing
                .iter()
                .map(|id| format!("feeder {id} has no lot"))
                .collect();
            return Err(PnpError::new(Code::JobTraceBroken, named(&list)));
        }
    }
    Ok(())
}

/// `plan_job_with`, with the tables in one value so that the trace of the lots can be asked for. Every check that can be made before anything is sent is made here, in this order: the
/// kinds of feeder, the coverage of the board by the feeders (`check_coverage`), the plan, the footprints, the angles, the order and the trace (`check_job`), the heights of travel and
/// the heights of the pick and of the place. The first one that is not passed refuses the job with its own code, and nothing is sent or written.
pub fn plan_job_traced(
    parts_text: &str,
    feeders_text: &str,
    profile: &DriverProfile,
    cfg: &MachineConfig,
    options: JobOptions,
    lang: Lang,
    tables: &JobTables,
) -> Result<JobPlan, String> {
    plan_job_local(
        parts_text,
        feeders_text,
        profile,
        cfg,
        options,
        lang,
        tables,
        None,
    )
}

/// `plan_job_traced`, with the marks next to the parts applied before anything else is judged (`fidcheck::apply_local`: all or nothing, and only with `local_fid_apply` on). They are
/// refused for a job of the bottom side, and when a part has to be turned by its marks and the profile has no axis to turn it.
#[allow(clippy::too_many_arguments)]
pub fn plan_job_local(
    parts_text: &str,
    feeders_text: &str,
    profile: &DriverProfile,
    cfg: &MachineConfig,
    options: JobOptions,
    lang: Lang,
    tables: &JobTables,
    local: Option<&LocalInput>,
) -> Result<JobPlan, String> {
    let seen = Seen::default();
    plan_job_seen(
        parts_text,
        feeders_text,
        profile,
        cfg,
        options,
        lang,
        tables,
        local,
        &seen,
    )
}

/// `plan_job_local`, with what a camera has seen of the feeders (`Seen`): the picks move by it before anything is planned or judged.
#[allow(clippy::too_many_arguments)]
pub fn plan_job_seen(
    parts_text: &str,
    feeders_text: &str,
    profile: &DriverProfile,
    cfg: &MachineConfig,
    options: JobOptions,
    lang: Lang,
    tables: &JobTables,
    local: Option<&LocalInput>,
    seen: &Seen,
) -> Result<JobPlan, String> {
    let catalog = tables.catalog;
    // the columns and the rules of the settings, as the other planners read the table
    let parsed = parts::parse_all(parts_text, &cfg.profile)?;
    let dnp: Vec<String> = parsed.dnp.into_iter().map(|p| p.reference).collect();
    let mut board = parsed.parts;
    let taken = marks::take_fiducial_parts(&mut board, &cfg.fiducial_words, &cfg.fiducial_refs);
    let refined = match local {
        Some(input) => {
            let bad = |detail: String| PnpError::new(Code::FiducialBad, detail).localized(lang);
            if options.side == Side::Bottom {
                return Err(bad("local marks are read for the top side only".to_string()));
            }
            let r =
                fidcheck::apply_local(&board, input, cfg, lang).map_err(|e| e.localized(lang))?;
            if profile.axis_rot.is_empty() {
                if let Some(f) = r.fixes.iter().find(|f| f.turn_deg.abs() > 0.01) {
                    return Err(bad(format!(
                        "{}: its marks turn it and the profile has no axis to turn the nozzle",
                        f.reference
                    )));
                }
            }
            board.clone_from(&r.parts);
            Some(r)
        }
        None => None,
    };
    cfg.rotation_table()
        .map_err(|e| e.localized(lang))?
        .apply(&mut board);
    let mut specs: Vec<feeding::FeederSpec> = feeding::from_csv_with(feeders_text, cfg.tray_fill)
        .map_err(|e| e.localized(lang))?
        .into_iter()
        .filter(|f| f.enabled)
        .collect();
    // the higher priority first, and the order of the table among equals
    specs.sort_by_key(|f| std::cmp::Reverse(f.priority));
    seen.move_picks(&mut specs)?;
    let feeders: Vec<Feeder> = specs.iter().map(|f| f.base.clone()).collect();
    let assigned = assign_side(&board, &feeders, Some(options.side));
    let turned = feeding::turned_warning(&specs, lang);
    if let Some(spec) = assigned
        .assignments
        .iter()
        .filter_map(|a| specs.get(a.feeder))
        .find(|f| {
            !cfg.driver_moving_feeders
                && !matches!(
                    f.kind,
                    FeederKind::Tape | FeederKind::Tube | FeederKind::Bulk
                )
        })
    {
        return Err(say(
            lang,
            &[
                "the feeder {id} is a {kind}: the driver picks every part of a feeder at one place, so it takes tape, tube and bulk feeders only",
                "el alimentador {id} es de tipo {kind}: el controlador toma todas las piezas de un alimentador en un mismo punto, así que solo admite cinta, tubo y granel",
                "der Feeder {id} ist vom Typ {kind}: der Treiber nimmt jedes Teil eines Feeders an derselben Stelle auf, daher nur Gurt, Stange und Schüttgut",
                "le chargeur {id} est de type {kind} : le pilote prend chaque composant d'un chargeur au même endroit, il n'accepte donc que bande, tube et vrac",
                "l'alimentatore {id} è di tipo {kind}: il driver preleva ogni componente di un alimentatore nello stesso punto, quindi accetta solo nastro, tubo e sfuso",
                "フィーダ {id} は {kind} 型です。ドライバはフィーダの部品をすべて同じ位置で取るため、テープ・スティック・バラのみ扱えます",
                "供料器 {id} 为 {kind} 类型：驱动程序在同一位置拾取供料器的所有元件，因此只支持编带、管装和散料",
                "o alimentador {id} é do tipo {kind}: o controlador apanha todas as peças de um alimentador no mesmo ponto, por isso só aceita fita, tubo e granel",
            ],
            &[
                ("id", spec.base.id.clone()),
                ("kind", spec.kind.name().to_string()),
            ],
        ));
    }
    check_coverage(&assigned, options.partial).map_err(|e| e.localized(lang))?;
    let settings = Settings {
        nozzles: profile.nozzles,
        side: options.side,
        board_width_mm: options.board_width_mm,
        origin_x_mm: options.origin_x_mm,
        ..Settings::default()
    };
    let mut planned = plan(&board, &feeders, &assigned, &settings)?;
    // the same final place as the plan of `schedule`: the turn of the package on the mirrored side and the origin of the parts
    let turns = cfg.rotation_table().map_err(|e| e.localized(lang))?;
    let defaults = cfg.part_defaults();
    for p in &mut planned.placements {
        if let Some(part) = board.iter().find(|q| q.reference == p.reference) {
            if options.side == Side::Bottom {
                p.rotation = (p.rotation + 2.0 * turns.offset_for(&part.package)).rem_euclid(360.0);
                p.nozzle_place_deg = p.rotation;
            }
            let props = catalog.resolve(part, &defaults);
            let (ox, oy) = crate::planner::origin_shift(
                cfg,
                props.origin_dx_mm,
                props.origin_dy_mm,
                p.rotation,
            );
            p.x += ox;
            p.y += oy;
        }
        if let Some(spec) = specs.iter().find(|f| f.base.id == p.feeder) {
            p.nozzle_pick_deg = spec.tape_rotation;
        }
    }
    if cfg.driver_moving_feeders {
        // the parts of a strip and of a tray are picked in the order they are placed, each one at the next place of its feeder
        let mut taken = vec![0u32; specs.len()];
        for p in &mut planned.placements {
            if let Some(n) = specs.iter().position(|f| f.base.id == p.feeder) {
                p.pick = specs[n].pick_point(taken[n]);
                taken[n] += 1;
            }
        }
    }
    seen.take_loose(
        &mut planned.placements,
        &specs,
        !profile.axis_rot.is_empty(),
    )
    .map_err(|e| e.localized(lang))?;
    check_job(&JobView {
        board: &board,
        specs: &specs,
        assigned: &assigned,
        plan: &planned,
        tables: *tables,
        nozzles: profile.nozzles,
    })
    .map_err(|e| e.localized(lang))?;
    let placed = placed_parts(&planned.placements, &board, catalog, cfg, profile);
    // a bent board: how much higher it is at each place (empty without a table of heights)
    let dz = job_height_offsets(&planned.placements, cfg).map_err(|e| e.localized(lang))?;
    let raise = dz.iter().copied().fold(0.0_f64, f64::max);
    let thickness = cfg.board_thickness_mm + raise;
    if cfg.z_check_uses_positions && profile.batch_pick {
        let carried: Vec<Carried> = planned
            .placements
            .iter()
            .map(|p| Carried {
                batch: p.batch,
                offset: profile.nozzle_offset(p.nozzle),
            })
            .collect();
        check_heights_batched(
            profile.z_travel,
            thickness,
            cfg.z_clearance_mm,
            &placed,
            &carried,
        )
    } else {
        // one part is carried at a time, whatever the number of nozzles
        check_heights_at(
            profile.z_travel,
            thickness,
            cfg.z_clearance_mm,
            &placed,
            cfg.z_check_uses_positions,
        )
    }
    .map_err(|e| e.localized(lang))?;
    if cfg.z_place_per_part {
        // each part is put down where it is touched: the pick is judged as always, and the place of each part is its own, so only a height that is not a number can fail it
        assign_place_heights(&mut planned.placements, &placed, cfg.board_thickness_mm)
            .map_err(|e| e.localized(lang))?;
        if !dz.is_empty() {
            for (placement, d) in planned.placements.iter_mut().zip(&dz) {
                placement.z_place = placement.z_place.map(|z| z + d);
            }
        }
        for (index, part) in placed.iter().enumerate() {
            let follow = dz.get(index).copied().unwrap_or(0.0);
            check_contact_heights(
                profile.z_pick,
                cfg.board_thickness_mm + part.height_mm + follow,
                cfg.feeder_top_z_mm,
                cfg.board_thickness_mm,
                cfg.z_contact_tolerance_mm,
                std::slice::from_ref(part),
            )
            .map_err(|e| e.localized(lang))?;
        }
    } else {
        check_contact_heights(
            profile.z_pick,
            profile.z_place,
            cfg.feeder_top_z_mm,
            cfg.board_thickness_mm,
            cfg.z_contact_tolerance_mm,
            &placed,
        )
        .map_err(|e| e.localized(lang))?;
    }
    Ok(JobPlan {
        plan: planned,
        marks: taken.into_iter().map(|p| p.reference).collect(),
        dnp,
        turned,
        local: refined,
    })
}

/// The lines of the whole job in order: connect, absolute mode, homing, each placement, the park place (when the profile names one), switch off. A step the profile cannot write is an error and stops it here.
pub fn script(profile: &DriverProfile, placements: &[Placement]) -> Result<Vec<String>, String> {
    script_in(profile, placements, Lang::En)
}

/// `script`, with the reason of a step that cannot be written said in `lang`.
pub fn script_in(
    profile: &DriverProfile,
    placements: &[Placement],
    lang: Lang,
) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    out.extend(profile.connect.clone());
    out.push(profile.absolute_mode.clone());
    out.extend(profile.home_lines());
    for step in profile
        .job_steps(placements)
        .map_err(|(_, e)| e.localized(lang))?
    {
        for op in step.ops {
            out.extend(profile.lines(&op)?);
        }
    }
    for op in profile.park_ops() {
        out.extend(profile.lines(&op)?);
    }
    out.extend(profile.disable.clone());
    Ok(out)
}

/// The lines as one text, each ended by a line break.
pub fn text(lines: &[String]) -> String {
    let mut t = lines.join("\n");
    t.push('\n');
    t
}

/// The fingerprint of the lines: 64 letters of lower case hexadecimal.
pub fn fingerprint(lines: &[String]) -> String {
    sha256_hex(text(lines).as_bytes())
}

/// Whether a text the person gives is a fingerprint: 64 hexadecimal digits, in either case.
pub fn is_fingerprint(text: &str) -> bool {
    text.len() == 64 && text.chars().all(|c| c.is_ascii_hexdigit())
}

/// Whether the fingerprint that was given (in either case) is the one of the lines.
pub fn matches(lines: &[String], given: &str) -> bool {
    is_fingerprint(given.trim())
        && crate::sha256::same(&fingerprint(lines), &given.trim().to_ascii_lowercase())
}
