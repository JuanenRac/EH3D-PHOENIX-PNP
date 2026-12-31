// =============================================================================
// EH3D-PHOENIX-PNP - src/planner.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The planner that knows the machine configuration and the tables of parts: ranks, the order strategies, nozzle tips, the angle limits of the nozzle and the time that the moves take.
//!
//! * A **rank** is a whole number on a kind of part. The ranks are grouped in blocks of `rank_step` (with the usual 10, the ranks 0 to 9 are one block, 10 to 19 the next, and -10 to -1
//!   the one before 0). Every part of a lower block is placed before any part of a higher one, and a batch never holds parts of two blocks. Inside a block the lower rank goes first, but
//!   a batch may take parts of two ranks so that it is not left half empty: that is only a preference.
//! * The parts are planned in the order of their references, so the same board and feeders give the same plan whatever the order of the files.

use crate::catalog::Catalog;
use crate::config::{ComponentOrigin, MachineConfig, OrderStrategy, TipStrategy};
use crate::drag;
use crate::error::{Code, PnpError};
use crate::feeding::{FeederKind, FeederSpec, Picks};
use crate::heightmap;
use crate::motion::{move_time, AxisMotion, BacklashMode};
use crate::parts::{Part, Side};
use crate::plan::{nearest_walk, Placement, Plan};
use crate::rotation::rot_path;
use crate::units::rotate_xy;
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// What the plan depends on besides the machine: the side of the board and, for the bottom side, where it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Options {
    pub side: Side,
    /// For the bottom side: the width of the board; the x of every part is mirrored about its middle.
    pub board_width_mm: Option<f64>,
    /// For the bottom side: where the left edge of the board is on the X axis.
    pub origin_x_mm: f64,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            side: Side::Top,
            board_width_mm: None,
            origin_x_mm: 0.0,
        }
    }
}

/// What the planner knows about each placement besides where it goes; `AdvancedPlan::details[i]` goes with `plan.placements[i]`.
#[derive(Debug, Clone, PartialEq)]
pub struct Detail {
    pub rank: i32,
    pub tier: i64,
    pub tip: String,
    pub bin: u8,
    pub height_mm: f64,
    pub pick_retries: u32,
    /// How much higher (or lower, when negative) the board is at this place than at the zero of the heights, from the table that `plan_height_map` gives; none when the plan follows no table.
    pub dz_mm: Option<f64>,
}

/// What the plan knows about the surface besides the machine and the tables: the heights of a bent board and the way a drag feeder moves its tape. It is made from the configuration
/// (`Surface::from_config`: `plan_height_map`, `plan_height_zero` and `plan_drag_positions`, both off by default) or by hand for a test. It only gives the plan numbers; it moves nothing.
#[derive(Debug, Clone, Default)]
pub struct Surface {
    /// The measured heights of the board, with the largest bend allowed (mm); none: the board is flat.
    pub heights: Option<(heightmap::Grid, f64)>,
    /// Where the machine was set to zero; none is the lowest corner of the grid.
    pub zero: Option<(f64, f64)>,
    /// The distance between the sprocket holes and the most picks of a stroke, when the strips are dragged (see `drag`); none: a strip moves one pitch at each pick.
    pub drag: Option<(f64, u64)>,
}

impl Surface {
    /// The surface that the configuration asks for; a table that cannot be read, a wrong zero or a table with a bend over the limit is an error, never a flat board by default.
    pub fn from_config(cfg: &MachineConfig) -> Result<Surface, String> {
        let mut surface = Surface::default();
        if !cfg.plan_height_map.trim().is_empty() {
            let grid = heightmap::load(cfg.plan_height_map.trim())?;
            surface.zero = heightmap::parse_zero(&cfg.plan_height_zero)?;
            surface.heights = Some((grid, cfg.heightmap_max_warp_mm));
        }
        if cfg.plan_drag_positions {
            surface.drag = Some((
                cfg.drag_hole_pitch_mm,
                u64::from(cfg.drag_max_picks_per_stroke),
            ));
        }
        Ok(surface)
    }
}

/// When, counted from the start of the plan, the head arrives at a feeder to pick, and for how long the feeder is busy (the feed and the pick).
#[derive(Debug, Clone, PartialEq)]
pub struct PickTime {
    pub feeder: String,
    pub at_s: f64,
    pub busy_s: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AdvancedPlan {
    pub plan: Plan,
    pub details: Vec<Detail>,
    /// How many times the nozzle tip is changed.
    pub tip_changes: usize,
    /// How many groups of ranks separated by a hard order there are.
    pub tiers: usize,
    /// The seconds of the plan that the nozzles spend turning when they do not turn while the head moves.
    pub rotation_s: f64,
    /// The seconds of the plan that the head spends going past a place and coming back from the positive side (`backlash_mode = approach`); 0 for any other mode or without slack.
    pub approach_s: f64,
    /// The seconds of the plan that the camera takes to look at the parts after they are picked (0 when the align step is off).
    pub align_s: f64,
    pub order: OrderStrategy,
    /// The arrival at the feeder of every pick, in the order of the picks of the plan (the heads of a machine use them to share the feeders).
    pub pick_times: Vec<PickTime>,
}

#[derive(Debug, Clone)]
struct Item {
    pick: (f64, f64),
    at: (f64, f64),
    rot: f64,
    tape_rot: f64,
    rank: i32,
    tier: i64,
    tip: String,
    bin: u8,
    height: f64,
    /// The change of the height of the board at the place, from the table of heights.
    dz: Option<f64>,
    pick_retries: u32,
    kind: String,
    reference: String,
    feeder_id: String,
    /// The board of a panel the place belongs to (empty for a single board).
    unit: String,
    /// The area of the body from the table of packages (0 when it is not known).
    area: f64,
}

fn dist(a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// The length of the path that starts at `start` and visits the points in `order`.
pub fn path_length(points: &[(f64, f64)], order: &[usize], start: (f64, f64)) -> f64 {
    let mut at = start;
    let mut total = 0.0;
    for &k in order {
        total += dist(at, points[k]);
        at = points[k];
    }
    total
}

/// Shortens an open path with 2-opt moves: a stretch of the path is turned round when that makes it shorter. The first point is joined to `start`, the path has no end to come back to.
/// A pass looks at every stretch; the passes stop when one finds nothing. The path is never made longer.
pub fn two_opt(points: &[(f64, f64)], order: &mut [usize], start: (f64, f64), passes: usize) {
    let n = order.len();
    if n < 2 {
        return;
    }
    for _ in 0..passes {
        let mut improved = false;
        let mut i = 0;
        while i + 1 < n {
            let mut j = i + 1;
            while j < n {
                let prev = if i == 0 { start } else { points[order[i - 1]] };
                let (first, last) = (points[order[i]], points[order[j]]);
                let (mut before, mut after) = (dist(prev, first), dist(prev, last));
                if j + 1 < n {
                    let next = points[order[j + 1]];
                    before += dist(last, next);
                    after += dist(first, next);
                }
                if after + 1e-9 < before {
                    order[i..=j].reverse();
                    improved = true;
                }
                j += 1;
            }
            i += 1;
        }
        if !improved {
            break;
        }
    }
}

/// Shortens an open path with Or-opt moves: a stretch of one to three places is taken out and put back elsewhere in the path, kept or turned round, when that makes the path shorter.
/// It finds what 2-opt cannot, such as one place visited out of its way. The first point is joined to `start`. The path is never made longer.
pub fn or_opt(points: &[(f64, f64)], order: &mut Vec<usize>, start: (f64, f64), passes: usize) {
    let n = order.len();
    if n < 3 {
        return;
    }
    for _ in 0..passes {
        let mut improved = false;
        for len in 1..=3usize.min(n - 1) {
            let mut i = 0;
            while i + len <= n {
                let at = |k: usize| points[order[k]];
                let before = if i == 0 { start } else { at(i - 1) };
                let (head, tail) = (at(i), at(i + len - 1));
                // what taking the stretch out saves
                let saved = if i + len < n {
                    dist(before, head) + dist(tail, at(i + len)) - dist(before, at(i + len))
                } else {
                    dist(before, head)
                };
                let rest: Vec<usize> = order[..i]
                    .iter()
                    .chain(&order[i + len..])
                    .copied()
                    .collect();
                let mut best: Option<(f64, usize, bool)> = None;
                // `j` is the place of the rest before which the stretch would go; `i` itself is where it was
                for j in 0..=rest.len() {
                    let a = if j == 0 { start } else { points[rest[j - 1]] };
                    for turned in [false, true] {
                        let (first, last) = if turned { (tail, head) } else { (head, tail) };
                        let added = match rest.get(j) {
                            Some(&k) => dist(a, first) + dist(last, points[k]) - dist(a, points[k]),
                            None => dist(a, first),
                        };
                        let gain = saved - added;
                        if gain > 1e-9 && best.is_none_or(|(g, _, _)| gain > g) {
                            best = Some((gain, j, turned));
                        }
                    }
                }
                if let Some((_, j, turned)) = best {
                    let mut stretch = order[i..i + len].to_vec();
                    if turned {
                        stretch.reverse();
                    }
                    let mut next = rest;
                    next.splice(j..j, stretch);
                    *order = next;
                    improved = true;
                }
                i += 1;
            }
        }
        if !improved {
            break;
        }
    }
}

fn walk(items: &[Item], idx: &[usize], start: (f64, f64), cfg: &MachineConfig) -> Vec<usize> {
    let points: Vec<(f64, f64)> = idx.iter().map(|&k| items[k].at).collect();
    let mut order = nearest_walk(&points, start);
    if cfg.two_opt && points.len() <= cfg.two_opt_max_points {
        two_opt(&points, &mut order, start, cfg.two_opt_passes);
    }
    if cfg.or_opt && points.len() <= cfg.two_opt_max_points {
        or_opt(&points, &mut order, start, cfg.two_opt_passes);
    }
    order.into_iter().map(|o| idx[o]).collect()
}

/// The order of the items of one rank, from the point `start`, by the strategy of the configuration.
fn order_group(
    items: &[Item],
    idx: &[usize],
    start: (f64, f64),
    cfg: &MachineConfig,
) -> Vec<usize> {
    // a list of keys (`placement_order`) takes the place of the single order
    if !cfg.placement_order.is_empty() {
        let mut how_many: BTreeMap<(&str, &str), usize> = BTreeMap::new();
        for &k in idx {
            *how_many
                .entry((items[k].unit.as_str(), items[k].kind.as_str()))
                .or_default() += 1;
        }
        let row = |k: usize| crate::placeorder::Row {
            unit: items[k].unit.clone(),
            feeder: items[k].feeder_id.clone(),
            part: items[k].kind.clone(),
            height: items[k].height,
            area: items[k].area,
            quantity: how_many
                .get(&(items[k].unit.as_str(), items[k].kind.as_str()))
                .copied()
                .unwrap_or(0),
        };
        let mut out = Vec::with_capacity(idx.len());
        let mut at = start;
        for g in crate::placeorder::groups(&cfg.placement_order, idx, &row) {
            let w = walk(items, &g, at, cfg);
            if let Some(&last) = w.last() {
                at = items[last].at;
            }
            out.extend(w);
        }
        return out;
    }
    match cfg.order {
        OrderStrategy::None => idx.to_vec(),
        OrderStrategy::Nearest => walk(items, idx, start, cfg),
        other => {
            let mut groups: BTreeMap<String, Vec<usize>> = BTreeMap::new();
            for &k in idx {
                let key = match other {
                    OrderStrategy::Part => items[k].kind.clone(),
                    OrderStrategy::HeightPart => {
                        format!("{:09.3}|{}", items[k].height, items[k].kind)
                    }
                    OrderStrategy::Pick => items[k].feeder_id.clone(),
                    _ => items[k].tip.clone(),
                };
                groups.entry(key).or_default().push(k);
            }
            let mut out = Vec::with_capacity(idx.len());
            let mut at = start;
            for g in groups.values() {
                let w = walk(items, g, at, cfg);
                if let Some(&last) = w.last() {
                    at = items[last].at;
                }
                out.extend(w);
            }
            out
        }
    }
}

/// Brings the items that need the same nozzle tip together, keeping the order inside each tip and putting the tips in the order in which they first appear.
fn regroup_by_tip(seq: &mut [usize], items: &[Item]) {
    let mut tips: Vec<&str> = Vec::new();
    for &k in seq.iter() {
        if !tips.contains(&items[k].tip.as_str()) {
            tips.push(items[k].tip.as_str());
        }
    }
    if tips.len() < 2 {
        return;
    }
    let mut out: Vec<usize> = Vec::with_capacity(seq.len());
    for t in &tips {
        out.extend(seq.iter().copied().filter(|&k| items[k].tip == *t));
    }
    seq.copy_from_slice(&out);
}

/// The parts of a block that need one nozzle tip, in the order they have in the sequence.
struct TipGroup {
    tip: String,
    items: Vec<usize>,
    first: (f64, f64),
    last: (f64, f64),
    /// The length of the way through the group.
    inner: f64,
}

fn tip_groups(seq: &[usize], items: &[Item]) -> Vec<TipGroup> {
    let mut groups: Vec<TipGroup> = Vec::new();
    for &k in seq {
        match groups.iter().position(|g| g.tip == items[k].tip) {
            Some(g) => {
                let group = &mut groups[g];
                group.inner += dist(group.last, items[k].at);
                group.last = items[k].at;
                group.items.push(k);
            }
            None => groups.push(TipGroup {
                tip: items[k].tip.clone(),
                items: vec![k],
                first: items[k].at,
                last: items[k].at,
                inner: 0.0,
            }),
        }
    }
    groups
}

/// The seconds that visiting the groups in `order` takes, from `start` with the tip `mounted` on the nozzle: the way at the speed of the head, and the change of the tip with its trip to
/// the changer.
fn order_cost(
    groups: &[TipGroup],
    order: &[usize],
    start: (f64, f64),
    mounted: Option<&str>,
    cfg: &MachineConfig,
) -> f64 {
    let per_mm = 2.0 / (cfg.x_speed_mm_s + cfg.y_speed_mm_s);
    let mut at = start;
    let mut tip = mounted;
    let mut cost = 0.0;
    for &g in order {
        let group = &groups[g];
        let change = tip.is_some_and(|t| t != group.tip);
        let to_first = match cfg.tip_changer {
            Some(changer) if change => dist(at, changer) + dist(changer, group.first),
            _ => dist(at, group.first),
        };
        cost += (to_first + group.inner) * per_mm;
        if change {
            cost += cfg.tip_change_s;
        }
        at = group.last;
        tip = Some(group.tip.as_str());
    }
    cost
}

/// The next order of `order` in alphabetical order; false when it was the last.
fn next_permutation(order: &mut [usize]) -> bool {
    let n = order.len();
    if n < 2 {
        return false;
    }
    let mut i = n - 1;
    while i > 0 && order[i - 1] >= order[i] {
        i -= 1;
    }
    if i == 0 {
        return false;
    }
    let mut j = n - 1;
    while order[j] <= order[i - 1] {
        j -= 1;
    }
    order.swap(i - 1, j);
    order[i..].reverse();
    true
}

/// The order of the groups with the lowest cost that the search finds within its limits. The first order tried is the order in which the tips appear, and an order replaces the best
/// only when it is cheaper, so the result is never worse than that one.
fn best_group_order(
    groups: &[TipGroup],
    start: (f64, f64),
    mounted: Option<&str>,
    cfg: &MachineConfig,
) -> Vec<usize> {
    let n = groups.len();
    let mut best: Vec<usize> = (0..n).collect();
    if n < 2 {
        return best;
    }
    if n > 8 {
        // too many orders to try: the group that is cheapest to go to next, again and again
        let mut order: Vec<usize> = Vec::with_capacity(n);
        let mut left: Vec<usize> = (0..n).collect();
        while !left.is_empty() {
            let mut pick = 0;
            let mut pick_cost = f64::MAX;
            for (m, &g) in left.iter().enumerate() {
                order.push(g);
                let c = order_cost(groups, &order, start, mounted, cfg);
                order.pop();
                if c < pick_cost {
                    pick = m;
                    pick_cost = c;
                }
            }
            order.push(left.remove(pick));
        }
        return order;
    }
    let started = std::time::Instant::now();
    let mut best_cost = order_cost(groups, &best, start, mounted, cfg);
    let mut order: Vec<usize> = best.clone();
    let mut tried = 1usize;
    while tried < cfg.tip_opt_max_evals && next_permutation(&mut order) {
        tried += 1;
        let c = order_cost(groups, &order, start, mounted, cfg);
        if c + 1e-9 < best_cost {
            best_cost = c;
            best.clone_from(&order);
        }
        if tried.is_multiple_of(256) && started.elapsed().as_secs_f64() >= cfg.tip_opt_time_limit_s
        {
            break;
        }
    }
    best
}

/// Brings the parts of one tip together like `regroup_by_tip` and puts the tips in the order that is cheapest.
fn regroup_optimized(
    seq: &mut [usize],
    items: &[Item],
    start: (f64, f64),
    mounted: Option<&str>,
    cfg: &MachineConfig,
) {
    let groups = tip_groups(seq, items);
    if groups.len() < 2 {
        return;
    }
    let order = best_group_order(&groups, start, mounted, cfg);
    let mut out: Vec<usize> = Vec::with_capacity(seq.len());
    for g in order {
        out.extend(groups[g].items.iter().copied());
    }
    seq.copy_from_slice(&out);
}

/// The seconds that a move adds when the machine approaches its places from the positive side (`backlash_mode = approach`): an axis that moves in the negative direction goes past the place
/// by its slack, when there is room for that, and the head comes back, as the simulated machine does. 0 for any other mode and for axes without slack.
fn approach_extra(
    from: (f64, f64),
    to: (f64, f64),
    cfg: &MachineConfig,
    motion: &(AxisMotion, AxisMotion),
) -> f64 {
    if cfg.backlash_mode != BacklashMode::Approach {
        return 0.0;
    }
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let past = |d: f64, slack: f64, room: f64| {
        if d < 0.0 && slack > 0.0 && room >= slack {
            -slack
        } else {
            0.0
        }
    };
    let over = (
        past(dx, cfg.backlash_x_mm, to.0 - cfg.limit_x_min_mm),
        past(dy, cfg.backlash_y_mm, to.1 - cfg.limit_y_min_mm),
    );
    if over == (0.0, 0.0) {
        return 0.0;
    }
    move_time(dx + over.0, dy + over.1, &motion.0, &motion.1)
        - move_time(dx, dy, &motion.0, &motion.1)
        + move_time(-over.0, -over.1, &motion.0, &motion.1)
}

/// One leg of the way: the distance, the seconds it takes (the nozzle turns `turn_deg` meanwhile, or after the move when the configuration says so), the seconds of turning and the
/// seconds of the move that go to the second pass of the approach (they are in the seconds of the leg).
fn leg(
    from: (f64, f64),
    to: (f64, f64),
    turn_deg: f64,
    cfg: &MachineConfig,
    motion: &(AxisMotion, AxisMotion),
) -> (f64, f64, f64, f64) {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let approach = approach_extra(from, to, cfg, motion);
    let moving = move_time(dx, dy, &motion.0, &motion.1) + approach;
    let turning = turn_deg.abs() / cfg.rotation_deg_s;
    let seconds = if cfg.pre_rotate {
        moving.max(turning)
    } else {
        moving + turning
    };
    (
        dx.hypot(dy),
        seconds,
        if cfg.pre_rotate { 0.0 } else { turning },
        approach,
    )
}

/// Where a part goes in the frame of the machine and how it is turned. The bottom side is mirrored about the middle of the board. `package_turn_deg` is the correction of the rotation
/// for the package (`rotation`), already added to the angle of the part: it is a turn of the part as the machine sees it, so on the mirrored side it is added after the mirror.
pub fn machine_place(
    part: &Part,
    side: Side,
    board_width_mm: Option<f64>,
    origin_x_mm: f64,
    package_turn_deg: f64,
) -> ((f64, f64), f64) {
    match (side, board_width_mm) {
        (Side::Bottom, Some(w)) => (
            (2.0 * origin_x_mm + w - part.x, part.y),
            (180.0 - part.rotation + 2.0 * package_turn_deg).rem_euclid(360.0),
        ),
        _ => ((part.x, part.y), part.rotation),
    }
}

/// How far the place of a part moves with `component_origin = pads_center`, for a part turned `rot_deg` in the machine; (0, 0) with `cad_origin`. `rot_deg` is the final angle on
/// either side, so the offset of the table is used with the same sign on both.
pub fn origin_shift(cfg: &MachineConfig, dx_mm: f64, dy_mm: f64, rot_deg: f64) -> (f64, f64) {
    if cfg.component_origin == ComponentOrigin::PadsCenter {
        rotate_xy(dx_mm, dy_mm, rot_deg)
    } else {
        (0.0, 0.0)
    }
}

/// Plans the parts that have a feeder (see `feeding::assign`) for one side of the board. The heights of a bent board and the stroke of a drag feeder are followed when the configuration
/// asks for them (`plan_height_map`, `plan_drag_positions`); by default the board is flat and a strip moves one pitch at each pick.
pub fn plan_advanced(
    parts: &[Part],
    feeders: &[FeederSpec],
    picks: &Picks,
    catalog: &Catalog,
    cfg: &MachineConfig,
    opts: &Options,
) -> Result<AdvancedPlan, PnpError> {
    let surface = Surface::from_config(cfg).map_err(|m| PnpError::new(Code::PlanSetting, m))?;
    plan_advanced_with(parts, feeders, picks, catalog, cfg, opts, &surface)
}

/// Where each pick of a strip is when the feeders are drag feeders: the picks are taken in the order of the references (the order of `feeding::assign`), and the pockets of one stroke come in
/// turn from the place of the feeder, so a tape does not walk away one pitch at each pick. A pick of any other kind of feeder keeps its place. The key is the number of the pick.
fn drag_places(
    parts: &[Part],
    feeders: &[FeederSpec],
    picks: &Picks,
    rule: (f64, u64),
) -> Result<BTreeMap<usize, (f64, f64)>, PnpError> {
    let mut order: Vec<usize> = (0..picks.picks.len()).collect();
    order.sort_by(|&a, &b| {
        let key = |k: usize| parts.get(picks.picks[k].part).map(|p| p.reference.as_str());
        key(a).cmp(&key(b))
    });
    let mut taken: BTreeMap<usize, u64> = BTreeMap::new();
    let mut strokes: BTreeMap<usize, drag::Drag> = BTreeMap::new();
    let mut out = BTreeMap::new();
    for k in order {
        let pick = &picks.picks[k];
        let Some(f) = feeders.get(pick.feeder) else {
            continue;
        };
        let FeederKind::Strip { pitch, rotation } = f.kind else {
            continue;
        };
        if let std::collections::btree_map::Entry::Vacant(slot) = strokes.entry(pick.feeder) {
            let d = drag::drag_of(f, pitch, rotation, rule.0, rule.1).map_err(|why| {
                PnpError::new(
                    Code::PlanSetting,
                    format!("the strip {} cannot be dragged: {why}", f.base.id),
                )
            })?;
            slot.insert(d);
        }
        let n = taken.entry(pick.feeder).or_insert(0);
        out.insert(
            k,
            strokes[&pick.feeder].pick_point((f.base.x, f.base.y), *n),
        );
        *n += 1;
    }
    Ok(out)
}

/// `plan_advanced` with the surface given by hand.
pub fn plan_advanced_with(
    parts: &[Part],
    feeders: &[FeederSpec],
    picks: &Picks,
    catalog: &Catalog,
    cfg: &MachineConfig,
    opts: &Options,
    surface: &Surface,
) -> Result<AdvancedPlan, PnpError> {
    let setting = |m: String| PnpError::new(Code::PlanSetting, m);
    if opts.side == Side::Bottom
        && !opts
            .board_width_mm
            .is_some_and(|w| w.is_finite() && w > 0.0)
    {
        return Err(setting(
            "the bottom side needs the width of the board to be mirrored".to_string(),
        ));
    }
    if !opts.origin_x_mm.is_finite() {
        return Err(setting(format!(
            "origin_x_mm is {}: it must be a number",
            opts.origin_x_mm
        )));
    }
    let motion = (
        AxisMotion::new(cfg.x_speed_mm_s, cfg.x_accel_mm_s2, cfg.x_jerk_mm_s3)?,
        AxisMotion::new(cfg.y_speed_mm_s, cfg.y_accel_mm_s2, cfg.y_jerk_mm_s3)?,
    );
    let defaults = cfg.part_defaults();
    let turns = cfg.rotation_table()?;
    // the tip of every kind of part when the configuration has rules for the tips (none: the tips of the catalog and the defaults)
    let tip_of = crate::tips::resolve(parts, picks, opts.side, catalog, cfg);
    // a drag feeder brings its pockets in turn to the place of the feeder; without the setting a strip moves one pitch at each pick
    let drag_at = match surface.drag {
        Some(rule) => drag_places(parts, feeders, picks, rule)?,
        None => BTreeMap::new(),
    };
    // a bent board: the table must be one the machine may follow, and the zero has to be inside it
    let height_base = match &surface.heights {
        Some((grid, max_warp)) => {
            if grid.warp() > *max_warp {
                return Err(setting(format!(
                    "the board bends {:.3} mm, more than the {max_warp} mm that heightmap_max_warp_mm allows",
                    grid.warp()
                )));
            }
            let zero = surface.zero.unwrap_or_else(|| grid.default_zero());
            let base = grid.z_at(zero.0, zero.1).ok_or_else(|| {
                setting(format!(
                    "the zero {},{} is outside the measured grid",
                    zero.0, zero.1
                ))
            })?;
            Some((grid, base))
        }
        None => None,
    };
    let mut items: Vec<Item> = Vec::new();
    for (number, pick) in picks.picks.iter().enumerate() {
        let p = parts.get(pick.part).ok_or_else(|| {
            setting(format!(
                "the pick points at the part {} that does not exist",
                pick.part
            ))
        })?;
        let f = feeders.get(pick.feeder).ok_or_else(|| {
            setting(format!(
                "the pick points at the feeder {} that does not exist",
                pick.feeder
            ))
        })?;
        if p.side != opts.side {
            continue;
        }
        let (place, rot) = machine_place(
            p,
            opts.side,
            opts.board_width_mm,
            opts.origin_x_mm,
            turns.offset_for(&p.package),
        );
        let props = catalog.resolve(p, &defaults);
        let (ox, oy) = origin_shift(cfg, props.origin_dx_mm, props.origin_dy_mm, rot);
        let at = (place.0 + ox, place.1 + oy);
        // nothing is guessed outside the measured area: a place that is not in the grid refuses the plan
        let dz = match height_base {
            Some((grid, base)) => {
                Some(grid.z_at(at.0, at.1).map(|z| z - base).ok_or_else(|| {
                    setting(format!(
                        "{}: the place {},{} is outside the measured grid of heights",
                        p.reference, at.0, at.1
                    ))
                })?)
            }
            None => None,
        };
        items.push(Item {
            pick: drag_at.get(&number).copied().unwrap_or(pick.at),
            at,
            dz,
            rot,
            tape_rot: f.tape_rotation,
            rank: props.rank,
            tier: i64::from(props.rank).div_euclid(i64::from(cfg.rank_step)),
            tip: tip_of
                .get(&p.key())
                .cloned()
                .unwrap_or_else(|| props.nozzle_tip.clone()),
            bin: props.bin,
            height: props.height_mm,
            pick_retries: props.pick_retries,
            kind: p.key(),
            reference: p.reference.clone(),
            feeder_id: f.base.id.clone(),
            unit: crate::placeorder::unit_of(&p.reference),
            area: catalog
                .body_size(p)
                .map_or(0.0, |(long, short)| long * short),
        });
    }
    // the canonical order: by reference, so that the order of the files does not change the plan
    items.sort_by(|a, b| a.reference.cmp(&b.reference));
    let mut sorted: Vec<usize> = (0..items.len()).collect();
    sorted.sort_by_key(|&k| (items[k].tier, items[k].rank, k));
    let mut sequence: Vec<usize> = Vec::with_capacity(items.len());
    let mut tier_ranges: Vec<(usize, usize)> = Vec::new();
    let mut at = (0.0, 0.0);
    let mut mounted: Option<String> = None;
    let mut i = 0;
    while i < sorted.len() {
        let tier = items[sorted[i]].tier;
        let tier_start = sequence.len();
        let tier_entry = at;
        while i < sorted.len() && items[sorted[i]].tier == tier {
            let rank = items[sorted[i]].rank;
            let mut j = i;
            while j < sorted.len() && items[sorted[j]].tier == tier && items[sorted[j]].rank == rank
            {
                j += 1;
            }
            let ordered = order_group(&items, &sorted[i..j], at, cfg);
            if let Some(&last) = ordered.last() {
                at = items[last].at;
            }
            sequence.extend(ordered);
            i = j;
        }
        match cfg.tip_strategy {
            TipStrategy::Minimize => regroup_by_tip(&mut sequence[tier_start..], &items),
            TipStrategy::Optimize => {
                regroup_optimized(
                    &mut sequence[tier_start..],
                    &items,
                    tier_entry,
                    mounted.as_deref(),
                    cfg,
                );
                // the next block starts where this one ends, with the tip that is on the nozzle then
                if let Some(&last) = sequence[tier_start..].last() {
                    at = items[last].at;
                    mounted = Some(items[last].tip.clone());
                }
            }
            TipStrategy::AsPlanned => {}
        }
        tier_ranges.push((tier_start, sequence.len()));
    }
    // the batches: up to as many parts as nozzles, all for the same nozzle tip, never across a hard order
    let mut batches: Vec<Vec<usize>> = Vec::new();
    for &(a, b) in &tier_ranges {
        let mut cur: Vec<usize> = Vec::new();
        for &k in &sequence[a..b] {
            if !cur.is_empty() && (cur.len() >= cfg.nozzles || items[cur[0]].tip != items[k].tip) {
                batches.push(std::mem::take(&mut cur));
            }
            cur.push(k);
        }
        if !cur.is_empty() {
            batches.push(cur);
        }
    }
    // the walk of the head
    let mut head = (0.0, 0.0);
    let (mut travel, mut seconds, mut rotation_s) = (0.0, 0.0, 0.0);
    let mut align_s: f64 = 0.0;
    let mut approach_s: f64 = 0.0;
    let mut pick_times: Vec<PickTime> = Vec::with_capacity(items.len());
    let per_pick: f64 = if cfg.align {
        f64::from(cfg.align_passes) * cfg.align_settle_s
    } else {
        0.0
    };
    let mut angles = [0.0f64; 6];
    let mut tip_changes = 0usize;
    let mut current_tip: Option<&str> = None;
    let mut placements: Vec<Placement> = Vec::with_capacity(items.len());
    let mut details: Vec<Detail> = Vec::with_capacity(items.len());
    for (batch_no, batch) in batches.iter().enumerate() {
        let tip = items[batch[0]].tip.as_str();
        if let Some(cur) = current_tip {
            if cur != tip {
                tip_changes += 1;
                if let Some(changer) = cfg.tip_changer {
                    let (d, t, r, a) = leg(head, changer, 0.0, cfg, &motion);
                    approach_s += a;
                    travel += d;
                    seconds += t;
                    rotation_s += r;
                    head = changer;
                }
                seconds += cfg.tip_change_s;
            }
        }
        current_tip = Some(tip);
        // the feeders of the batch are visited nearest-first
        let mut left: Vec<usize> = batch.clone();
        let mut order: Vec<usize> = Vec::with_capacity(batch.len());
        while !left.is_empty() {
            let from = order.last().map_or(head, |&k| items[k].pick);
            let mut best = 0;
            for (n, &k) in left.iter().enumerate() {
                if dist(from, items[k].pick) < dist(from, items[left[best]].pick) {
                    best = n;
                }
            }
            order.push(left.remove(best));
        }
        let mut picked_at: Vec<f64> = Vec::with_capacity(order.len());
        for (nozzle, &k) in order.iter().enumerate() {
            let it = &items[k];
            let new = rot_path(
                angles[nozzle],
                it.tape_rot,
                cfg.nozzle_angle_min_deg,
                cfg.nozzle_angle_max_deg,
            )?;
            let (d, t, r, a) = leg(head, it.pick, new - angles[nozzle], cfg, &motion);
            approach_s += a;
            travel += d;
            pick_times.push(PickTime {
                feeder: it.feeder_id.clone(),
                at_s: seconds + t,
                busy_s: cfg.feed_s + cfg.pick_s,
            });
            seconds += t + cfg.feed_s + cfg.pick_s + per_pick;
            align_s += per_pick;
            rotation_s += r;
            angles[nozzle] = new;
            picked_at.push(new);
            head = it.pick;
        }
        for (nozzle, &k) in order.iter().enumerate() {
            let it = &items[k];
            let relative = (it.rot - it.tape_rot + 180.0).rem_euclid(360.0) - 180.0;
            let new = rot_path(
                angles[nozzle],
                angles[nozzle] + relative,
                cfg.nozzle_angle_min_deg,
                cfg.nozzle_angle_max_deg,
            )?;
            let (d, t, r, a) = leg(head, it.at, new - angles[nozzle], cfg, &motion);
            approach_s += a;
            travel += d;
            seconds += t + cfg.place_s;
            rotation_s += r;
            angles[nozzle] = new;
            head = it.at;
            placements.push(Placement {
                reference: it.reference.clone(),
                feeder: it.feeder_id.clone(),
                pick: it.pick,
                x: it.at.0,
                y: it.at.1,
                rotation: it.rot,
                nozzle_pick_deg: picked_at[nozzle],
                nozzle_place_deg: new,
                nozzle,
                batch: batch_no,
                z_place: None,
            });
            details.push(Detail {
                rank: it.rank,
                tier: it.tier,
                tip: it.tip.clone(),
                bin: it.bin,
                height_mm: it.height,
                dz_mm: it.dz,
                pick_retries: it.pick_retries,
            });
        }
    }
    Ok(AdvancedPlan {
        plan: Plan {
            placements,
            batches: batches.len(),
            travel_mm: travel,
            seconds,
        },
        details,
        tip_changes,
        tiers: tier_ranges.len(),
        rotation_s,
        approach_s,
        align_s,
        order: cfg.order,
        pick_times,
    })
}

impl AdvancedPlan {
    pub fn to_json(&self) -> String {
        let list: Vec<Value> = self
            .plan
            .placements
            .iter()
            .zip(&self.details)
            .map(|(p, d)| {
                let mut one = json!({
                    "reference": p.reference, "feeder": p.feeder,
                    "pick": {"x": p.pick.0, "y": p.pick.1},
                    "place": {"x": p.x, "y": p.y, "rotation": p.rotation},
                    "nozzle": p.nozzle, "batch": p.batch,
                    "rank": d.rank, "tier": d.tier, "tip": d.tip, "bin": d.bin
                });
                // only a plan that follows a table of heights says how much the board is higher at the place
                if let Some(dz) = d.dz_mm {
                    one["dz_mm"] = json!((dz * 1000.0).round() / 1000.0);
                }
                one
            })
            .collect();
        let mut doc = json!({
            "schema_version": 2,
            "order": self.order.name(),
            "batches": self.plan.batches,
            "tip_changes": self.tip_changes,
            "tiers": self.tiers,
            "travel_mm": self.plan.travel_mm,
            "seconds": self.plan.seconds,
            "rotation_s": self.rotation_s,
            "placements": list
        });
        // only a plan with the align step says so: the plan of a job without it keeps the text it always had
        if self.align_s > 0.0 {
            doc["align_s"] = json!(self.align_s);
        }
        if self.approach_s > 0.0 {
            doc["approach_s"] = json!(self.approach_s);
        }
        serde_json::to_string_pretty(&doc).unwrap_or_default() + "\n"
    }
}
