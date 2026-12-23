// =============================================================================
// EH3D-PHOENIX-PNP - src/fidcheck.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// EH3D-PHOENIX-PNP - what the fiducials say about the panel and the board.
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D). GPL-3.0-or-later.
//! A fit of the fiducials is a transformation of the plane; this module says what it is made of (a shift, a turn, a scale along each axis, how far the axes are from being square and
//! how much of the deformation a fit with one scale could not absorb), judges it against limits, and finds the one mark that does not agree when the others do. A panel that is turned a
//! quarter, stretched by a few per cent or sheared was most likely not put where the person thought, or a mark was taken for another one: the fit may be mathematically fine and the
//! job still wrong. Plain arithmetic and text: no files, no screen.

use crate::config::MachineConfig;
use crate::error::{Code, Lang, PnpError};
use crate::fiducial::{fit_points, solve, Fit, FitMode, Transform};
use crate::marks::LevelFit;
use crate::msg8::{num, say};
use crate::parts::{decimal_point, detect_delimiter, read_records, Part, Side};

/// What a failed check does to the job.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Policy {
    /// The check is not made.
    Off,
    /// The findings are printed and the job goes on.
    #[default]
    Warn,
    /// A finding stops the job.
    Refuse,
}

impl Policy {
    pub fn parse(text: &str) -> Option<Policy> {
        match text {
            "off" => Some(Policy::Off),
            "warn" => Some(Policy::Warn),
            "refuse" => Some(Policy::Refuse),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Policy::Off => "off",
            Policy::Warn => "warn",
            Policy::Refuse => "refuse",
        }
    }
}

/// What is done with a fit whose worst mark is too far from where the fit puts it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Reject {
    /// The fit is refused (what it always did).
    #[default]
    Refuse,
    /// If one mark alone explains it and the marks that are left still fix the fit more than they need, that mark is left out and said.
    DropWorst,
}

impl Reject {
    pub fn parse(text: &str) -> Option<Reject> {
        match text {
            "refuse" => Some(Reject::Refuse),
            "drop_worst" => Some(Reject::DropWorst),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Reject::Refuse => "refuse",
            Reject::DropWorst => "drop_worst",
        }
    }
}

/// The limits of the check, from the configuration.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Limits {
    pub max_rotation_deg: f64,
    pub scale_tol_percent: f64,
    pub shear_tol_deg: f64,
    pub max_shift_mm: f64,
    /// How much a board may be turned in the panel beyond the turn of the panel itself.
    pub level_turn_deg: f64,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_rotation_deg: 5.0,
            scale_tol_percent: 1.0,
            shear_tol_deg: 0.5,
            max_shift_mm: 5.0,
            level_turn_deg: 2.0,
        }
    }
}

/// A transformation taken apart: first the scales along the axes and the shear, then the turn, then the shift.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Parts {
    pub rotation_deg: f64,
    /// The scale along the turned x axis and along the turned y axis (1 is the size of the design).
    pub scale_x: f64,
    pub scale_y: f64,
    /// How far the axes are from being square, in degrees (0 for a similarity).
    pub shear_deg: f64,
    /// Whether the plane is flipped over (a board that was designed for the other side).
    pub mirrored: bool,
}

/// Takes a transformation apart.
pub fn decompose(t: &Transform) -> Parts {
    let sx = t.a.hypot(t.c).max(1e-12);
    let det = t.a * t.d - t.b * t.c;
    let along = (t.b * t.a + t.d * t.c) / sx;
    let sy = det.abs() / sx;
    Parts {
        rotation_deg: t.c.atan2(t.a).to_degrees(),
        scale_x: sx,
        scale_y: sy,
        shear_deg: along.atan2(sy).to_degrees(),
        mirrored: det < 0.0,
    }
}

/// What the check found wrong.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Finding {
    Rotation(f64),
    /// The scale along an axis is this many per cent off the design.
    ScaleX(f64),
    ScaleY(f64),
    Shear(f64),
    Mirrored,
    Shift(f64),
    /// A board is turned this many degrees in the panel beyond the turn of the panel.
    LevelTurn(f64),
}

impl Finding {
    pub fn text(self) -> String {
        match self {
            Finding::Rotation(d) => format!("turned {d:+.2} degrees from the design"),
            Finding::ScaleX(p) => format!("scale along x {p:+.3} per cent"),
            Finding::ScaleY(p) => format!("scale along y {p:+.3} per cent"),
            Finding::Shear(d) => format!("axes {d:+.3} degrees from square"),
            Finding::Mirrored => "the plane is flipped over (mirrored)".to_string(),
            Finding::Shift(mm) => format!("moved {mm:.2} mm from the design"),
            Finding::LevelTurn(d) => format!("turned {d:+.2} degrees in the panel"),
        }
    }
}

/// The check of one fit.
#[derive(Debug, Clone, PartialEq)]
pub struct Check {
    pub parts: Parts,
    /// How far the middle of the marks moved, when the places of the design are known.
    pub shift_mm: Option<f64>,
    pub findings: Vec<Finding>,
}

impl Check {
    pub fn ok(&self) -> bool {
        self.findings.is_empty()
    }

    pub fn text(&self) -> String {
        self.findings
            .iter()
            .map(|f| f.text())
            .collect::<Vec<_>>()
            .join("; ")
    }
}

/// Judges a transformation. `centroid` is the middle of the marks of the design, to tell how far the whole moved; without it the shift is not judged.
pub fn check(t: &Transform, centroid: Option<(f64, f64)>, limits: &Limits) -> Check {
    let parts = decompose(t);
    let shift = centroid.map(|(x, y)| {
        let (u, v) = t.apply(x, y);
        (u - x).hypot(v - y)
    });
    let mut findings = Vec::new();
    if parts.mirrored {
        findings.push(Finding::Mirrored);
    }
    if parts.rotation_deg.abs() > limits.max_rotation_deg {
        findings.push(Finding::Rotation(parts.rotation_deg));
    }
    let (px, py) = ((parts.scale_x - 1.0) * 100.0, (parts.scale_y - 1.0) * 100.0);
    if px.abs() > limits.scale_tol_percent {
        findings.push(Finding::ScaleX(px));
    }
    if py.abs() > limits.scale_tol_percent {
        findings.push(Finding::ScaleY(py));
    }
    if parts.shear_deg.abs() > limits.shear_tol_deg {
        findings.push(Finding::Shear(parts.shear_deg));
    }
    if let Some(s) = shift {
        if s > limits.max_shift_mm {
            findings.push(Finding::Shift(s));
        }
    }
    Check {
        parts,
        shift_mm: shift,
        findings,
    }
}

/// Judges the fit of every level of a panel. `design` holds the places of the design of every mark of the panel and of its boards (by name), for the shift. A board is also judged
/// against the turn of the panel: a board that is turned in the panel more than the limit is a finding of its own.
pub fn check_levels(
    levels: &[LevelFit],
    design: &[(String, f64, f64)],
    limits: &Limits,
) -> Vec<(String, Check)> {
    let panel_turn = levels
        .iter()
        .find(|l| l.group.is_empty())
        .map(|l| decompose(&l.fit.transform).rotation_deg);
    levels
        .iter()
        .map(|l| {
            let places: Vec<(f64, f64)> = l
                .fit
                .ids
                .iter()
                .filter_map(|id| design.iter().find(|d| &d.0 == id).map(|d| (d.1, d.2)))
                .collect();
            let centroid = if places.is_empty() {
                None
            } else {
                let k = places.len() as f64;
                Some((
                    places.iter().map(|p| p.0).sum::<f64>() / k,
                    places.iter().map(|p| p.1).sum::<f64>() / k,
                ))
            };
            let mut c = check(&l.fit.transform, centroid, limits);
            if let (false, Some(pt)) = (l.group.is_empty(), panel_turn) {
                let rel = wrap180(c.parts.rotation_deg - pt);
                if rel.abs() > limits.level_turn_deg {
                    c.findings.push(Finding::LevelTurn(rel));
                }
            }
            (l.group.clone(), c)
        })
        .collect()
}

fn wrap180(angle: f64) -> f64 {
    let r = angle.rem_euclid(360.0);
    if r > 180.0 {
        r - 360.0
    } else {
        r
    }
}

/// What the marks say, taken apart and judged, with the mark that does not agree when there is one.
#[derive(Debug, Clone, PartialEq)]
pub struct Analysis {
    pub fit: Fit,
    pub check: Check,
    /// The largest distance left by a similarity fit (a turn, one scale and a shift) of the same marks: how much of the deformation (different scales along the axes, shear)
    /// that fit could not absorb. `None` when that fit cannot be made.
    pub similarity_max_mm: Option<f64>,
    /// For each mark, the largest residual of the fit made without it (`None` when the marks left are too few to fit).
    pub without: Vec<Option<f64>>,
    /// The only mark that, left out, brings every other mark within `max_residual_mm`, when the fit is over it and the marks left fix the fit more than they need.
    pub suspect: Option<usize>,
}

/// The least number of marks that fix a fit: an affine fit needs three, a similarity two.
fn needed(mode: FitMode) -> usize {
    if mode == FitMode::Affine {
        3
    } else {
        2
    }
}

fn mode_for(mode: FitMode, count: usize) -> FitMode {
    match mode {
        FitMode::Auto if count >= 3 => FitMode::Affine,
        FitMode::Auto => FitMode::Similarity,
        other => other,
    }
}

fn leave_one_out(
    design: &[(f64, f64)],
    measured: &[(f64, f64)],
    mode: FitMode,
) -> Vec<Option<f64>> {
    (0..design.len())
        .map(|skip| {
            let keep = |v: &[(f64, f64)]| -> Vec<(f64, f64)> {
                v.iter()
                    .enumerate()
                    .filter(|(i, _)| *i != skip)
                    .map(|(_, p)| *p)
                    .collect()
            };
            let (d, m) = (keep(design), keep(measured));
            // a fit that has just as many marks as it needs has no residual: it cannot say which mark is wrong
            let used = mode_for(mode, d.len());
            if d.len() <= needed(used) {
                return None;
            }
            fit_points(&d, &m, used).ok().map(|f| f.max)
        })
        .collect()
}

/// Fits the marks, takes the fit apart and judges it; `max_residual_mm` is the limit of the residual of a mark, used to find the mark that does not agree.
pub fn analyze_points(
    design: &[(f64, f64)],
    measured: &[(f64, f64)],
    mode: FitMode,
    max_residual_mm: f64,
    limits: &Limits,
) -> Result<Analysis, PnpError> {
    let fit = fit_points(design, measured, mode)?;
    let k = design.len() as f64;
    let centroid = (
        design.iter().map(|p| p.0).sum::<f64>() / k,
        design.iter().map(|p| p.1).sum::<f64>() / k,
    );
    let check = check(&fit.transform, Some(centroid), limits);
    let similarity_max_mm = fit_points(design, measured, FitMode::Similarity)
        .ok()
        .map(|f| f.max);
    let without = leave_one_out(design, measured, mode);
    let suspect = unique_below(&without, fit.max, max_residual_mm);
    Ok(Analysis {
        fit,
        check,
        similarity_max_mm,
        without,
        suspect,
    })
}

/// The index of the only mark whose absence brings the largest residual to the limit or under it, when the fit with all of them is over the limit.
fn unique_below(without: &[Option<f64>], max: f64, limit: f64) -> Option<usize> {
    if max <= limit {
        return None;
    }
    let mut ok = without
        .iter()
        .enumerate()
        .filter(|(_, w)| w.is_some_and(|v| v <= limit));
    match (ok.next(), ok.next()) {
        (Some((i, _)), None) => Some(i),
        _ => None,
    }
}

/// Like `fiducial::solve`, but with `Reject::DropWorst` a fit that is over the limit because of one mark is made again without it, as long as the marks that are left still fix the
/// fit more than they need. The name of the mark that was left out comes back with the fit; `Reject::Refuse` is `fiducial::solve` itself.
pub fn solve_robust(
    design: &[(String, f64, f64)],
    measured: &[(String, f64, f64)],
    mode: FitMode,
    max_residual_mm: f64,
    reject: Reject,
) -> Result<(Fit, Option<String>), PnpError> {
    let first = solve(design, measured, mode, max_residual_mm);
    if reject == Reject::Refuse || first.is_ok() {
        return first.map(|f| (f, None));
    }
    let (mut ids, mut from, mut to) = (Vec::new(), Vec::new(), Vec::new());
    for d in design {
        if let Some(m) = measured.iter().find(|m| m.0 == d.0) {
            ids.push(d.0.clone());
            from.push((d.1, d.2));
            to.push((m.1, m.2));
        }
    }
    let attempt = fit_points(&from, &to, mode)
        .ok()
        .and_then(|fit| unique_below(&leave_one_out(&from, &to, mode), fit.max, max_residual_mm));
    let Some(skip) = attempt else {
        return first.map(|f| (f, None));
    };
    let name = ids.remove(skip);
    let (mut d2, mut m2) = (from.clone(), to.clone());
    d2.remove(skip);
    m2.remove(skip);
    let mut fit = fit_points(&d2, &m2, mode_for(mode, d2.len()))?;
    if fit.max > max_residual_mm {
        return first.map(|f| (f, None));
    }
    fit.ids = ids;
    Ok((fit, Some(name)))
}

/// A short report of an analysis, one line for each thing it found, for the command and the window.
pub fn report(a: &Analysis, ids: &[String]) -> String {
    let p = &a.check.parts;
    let mut out = format!(
        "fit: {} with {} marks, rms {:.3} mm, largest {:.3} mm\nturn {:+.3} degrees, scale x {:.5} y {:.5}, axes {:+.3} degrees from square{}\n",
        a.fit.mode.name(),
        a.fit.residuals.len(),
        a.fit.rms,
        a.fit.max,
        p.rotation_deg,
        p.scale_x,
        p.scale_y,
        p.shear_deg,
        if p.mirrored { ", mirrored" } else { "" }
    );
    if let Some(s) = a.check.shift_mm {
        out.push_str(&format!("the middle of the marks moved {s:.3} mm\n"));
    }
    if let Some(w) = a.similarity_max_mm {
        out.push_str(&format!(
            "a fit with one scale and no shear would leave up to {w:.3} mm\n"
        ));
    }
    for (i, r) in a.fit.residuals.iter().enumerate() {
        let name = ids.get(i).map_or("", String::as_str);
        out.push_str(&format!("mark {name}: {r:.3} mm"));
        if a.suspect == Some(i) {
            out.push_str(" (the only one that does not agree: without it every mark does)");
        }
        out.push('\n');
    }
    if a.check.ok() {
        out.push_str("check: ok\n");
    } else {
        for f in &a.check.findings {
            out.push_str(&format!("check: {}\n", f.text()));
        }
    }
    out
}

/// The error for a fit that the check refuses.
pub fn refusal(group: &str, c: &Check) -> PnpError {
    let who = if group.is_empty() {
        "the panel".to_string()
    } else {
        format!("the board {group}")
    };
    PnpError::new(
        Code::FiducialBad,
        format!("the marks put {who} somewhere unexpected: {}", c.text()),
    )
}

impl Limits {
    /// The limits that the configuration sets.
    pub fn from_config(cfg: &MachineConfig) -> Limits {
        Limits {
            max_rotation_deg: cfg.fiducial_max_rotation_deg,
            scale_tol_percent: cfg.fiducial_scale_tol_percent,
            shear_tol_deg: cfg.fiducial_shear_tol_deg,
            max_shift_mm: cfg.fiducial_max_shift_mm,
            level_turn_deg: cfg.fiducial_level_turn_deg,
        }
    }
}

/// The marks that were both designed and measured: their names, their places in the design and the places they were measured at.
pub type Paired = (Vec<String>, Vec<(f64, f64)>, Vec<(f64, f64)>);

/// A mark found by its name: the places of the marks of the design that were also measured, in the order of the design, with their names. A measured mark that is not in the design is
/// an error, and so is one that is measured twice.
pub fn pair_marks(
    design: &[(String, f64, f64)],
    measured: &[(String, f64, f64)],
) -> Result<Paired, PnpError> {
    if let Some(m) = measured.iter().find(|m| !design.iter().any(|d| d.0 == m.0)) {
        return Err(PnpError::new(
            Code::FiducialBad,
            format!("the mark '{}' is not in the design", m.0),
        ));
    }
    for (i, m) in measured.iter().enumerate() {
        if measured[..i].iter().any(|o| o.0 == m.0) {
            return Err(PnpError::new(
                Code::FiducialBad,
                format!("the mark '{}' is measured more than once", m.0),
            ));
        }
    }
    let (mut ids, mut from, mut to) = (Vec::new(), Vec::new(), Vec::new());
    for d in design {
        if let Some(m) = measured.iter().find(|m| m.0 == d.0) {
            ids.push(d.0.clone());
            from.push((d.1, d.2));
            to.push((m.1, m.2));
        }
    }
    Ok((ids, from, to))
}

/// Fits and judges the measured marks against the design with the limits and the kind of fit of the configuration. Gives the analysis and the names of the marks it used.
pub fn analyze_marks(
    design: &[(String, f64, f64)],
    measured: &[(String, f64, f64)],
    cfg: &MachineConfig,
) -> Result<(Analysis, Vec<String>), PnpError> {
    let (ids, from, to) = pair_marks(design, measured)?;
    let a = analyze_points(
        &from,
        &to,
        cfg.fiducial_mode,
        cfg.fiducial_max_residual_mm,
        &Limits::from_config(cfg),
    )?;
    Ok((a, ids))
}

/// What is wrong with an analysis, one line each: a mark farther from the fit than `max_residual_mm` (with the one that does not agree named when there is one) and the findings of the
/// check. Empty when all is well.
pub fn warnings(a: &Analysis, ids: &[String], max_residual_mm: f64) -> Vec<String> {
    let mut out = Vec::new();
    for (i, r) in a.fit.residuals.iter().enumerate() {
        if *r > max_residual_mm {
            let name = ids.get(i).map_or("", String::as_str);
            out.push(format!(
                "mark {name} is {r:.3} mm from where the fit puts it, over the {max_residual_mm} mm that fiducial_max_residual_mm allows"
            ));
        }
    }
    if let Some(i) = a.suspect {
        let name = ids.get(i).map_or("", String::as_str);
        out.push(format!(
            "the mark {name} is the only one that does not agree: look at where it was taken"
        ));
    }
    for f in &a.check.findings {
        out.push(f.text());
    }
    out
}

/// The residual of each mark as a table for the window: the name, the distance from the fit in millimetres, how far the fit would be without the mark and whether the mark is over the limit.
pub fn residual_table(a: &Analysis, ids: &[String], max_residual_mm: f64) -> String {
    let mut out = String::from("mark,residual_mm,without_mark_mm,state\n");
    for (i, r) in a.fit.residuals.iter().enumerate() {
        let name = ids.get(i).map_or("", String::as_str);
        let without = a
            .without
            .get(i)
            .copied()
            .flatten()
            .map_or(String::new(), |w| format!("{w:.3}"));
        let state = if a.suspect == Some(i) {
            "suspect"
        } else if *r > max_residual_mm {
            "over"
        } else {
            "ok"
        };
        out.push_str(&format!(
            "{},{r:.3},{without},{state}\n",
            crate::parts::csv_field(name)
        ));
    }
    out
}

/// The most local marks of a table.
pub const MAX_LOCAL_MARKS: usize = 20_000;

/// A mark next to a part: the part it belongs to, the name of the mark and its place in the design, in the coordinates of the position file.
#[derive(Debug, Clone, PartialEq)]
pub struct LocalMark {
    pub reference: String,
    pub id: String,
    pub x: f64,
    pub y: f64,
}

/// What the marks next to a part may do to it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LocalLimits {
    pub max_shift_mm: f64,
    pub max_turn_deg: f64,
    pub max_residual_mm: f64,
    pub scale_tol_percent: f64,
}

impl LocalLimits {
    pub fn from_config(cfg: &MachineConfig) -> LocalLimits {
        LocalLimits {
            max_shift_mm: cfg.local_fid_max_shift_mm,
            max_turn_deg: cfg.local_fid_max_turn_deg,
            max_residual_mm: cfg.fiducial_max_residual_mm,
            scale_tol_percent: cfg.fiducial_scale_tol_percent,
        }
    }
}

/// What the marks of one part say: how far its centre moves and how much it turns (a single mark gives no turn).
#[derive(Debug, Clone, PartialEq)]
pub struct LocalFix {
    pub reference: String,
    pub marks: usize,
    pub dx: f64,
    pub dy: f64,
    pub turn_deg: f64,
    /// The farthest a mark is from where the fit puts it.
    pub residual_mm: f64,
    /// How far the scale of the fit is from the design, in per cent.
    pub scale_percent: f64,
}

/// Why the marks of a part are not believed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LocalFault {
    Shift(f64),
    Turn(f64),
    Residual(f64),
    Scale(f64),
}

impl LocalFault {
    pub fn text(self, lang: Lang) -> String {
        let (row, value): (&[&'static str; 8], f64) = match self {
            LocalFault::Shift(v) => (
                &[
                    "moved {v} mm, over the limit",
                    "movida {v} mm, por encima del límite",
                    "um {v} mm verschoben, über der Grenze",
                    "déplacée de {v} mm, au-delà de la limite",
                    "spostata di {v} mm, oltre il limite",
                    "{v} mm の移動は上限を超えています",
                    "移动了 {v} mm，超过上限",
                    "movida {v} mm, acima do limite",
                ],
                v,
            ),
            LocalFault::Turn(v) => (
                &[
                    "turned {v} degrees, over the limit",
                    "girada {v} grados, por encima del límite",
                    "um {v} Grad gedreht, über der Grenze",
                    "tournée de {v} degrés, au-delà de la limite",
                    "ruotata di {v} gradi, oltre il limite",
                    "{v} 度の回転は上限を超えています",
                    "旋转了 {v} 度，超过上限",
                    "rodada {v} graus, acima do limite",
                ],
                v,
            ),
            LocalFault::Residual(v) => (
                &[
                    "its marks disagree by {v} mm",
                    "sus marcas discrepan en {v} mm",
                    "ihre Marken weichen um {v} mm ab",
                    "ses repères divergent de {v} mm",
                    "i suoi riferimenti discordano di {v} mm",
                    "マークが {v} mm 一致しません",
                    "其标记相差 {v} mm",
                    "as suas marcas divergem em {v} mm",
                ],
                v,
            ),
            LocalFault::Scale(v) => (
                &[
                    "its marks are {v} per cent off in scale",
                    "sus marcas difieren un {v} por ciento en escala",
                    "ihre Marken weichen im Maßstab um {v} Prozent ab",
                    "ses repères diffèrent de {v} pour cent en échelle",
                    "i suoi riferimenti differiscono del {v} per cento in scala",
                    "マークの縮尺が {v} パーセントずれています",
                    "其标记的比例偏差为百分之 {v}",
                    "as suas marcas diferem {v} por cento na escala",
                ],
                v,
            ),
        };
        say(lang, row, &[("v", num(value))])
    }
}

/// The parts after the correction. `parts` holds every part in the order it was given; a part with no local mark, or one that is refused, is as it was.
#[derive(Debug, Clone, PartialEq)]
pub struct Refined {
    pub parts: Vec<Part>,
    pub fixes: Vec<LocalFix>,
    pub refused: Vec<(String, LocalFault)>,
}

fn mark_bad(detail: impl Into<String>) -> PnpError {
    PnpError::new(Code::FiducialBad, detail.into())
}

/// Reads the table of the local marks: the header is exactly `reference,id,x,y` and a name of a mark is used once.
pub fn parse_local_marks(text: &str) -> Result<Vec<LocalMark>, PnpError> {
    let text = text.trim_start_matches('\u{feff}');
    let head = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    let delim = detect_delimiter(head);
    let mut rows = read_records(text, delim).map_err(mark_bad)?.into_iter();
    let header: Vec<String> = rows
        .next()
        .ok_or_else(|| mark_bad("the table of local marks is empty"))?
        .iter()
        .map(|h| h.trim().to_ascii_lowercase())
        .collect();
    if header != ["reference", "id", "x", "y"] {
        return Err(mark_bad(
            "the first row of the local marks must be exactly: reference,id,x,y",
        ));
    }
    let mut out: Vec<LocalMark> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (i, r) in rows.enumerate() {
        let row = i + 2;
        if out.len() >= MAX_LOCAL_MARKS {
            return Err(mark_bad(format!("more than {MAX_LOCAL_MARKS} local marks")));
        }
        let [reference, id, x, y] = r.as_slice() else {
            return Err(mark_bad(format!("local mark row {row}: not 4 fields")));
        };
        let number = |s: &str| {
            decimal_point(s.trim(), delim)
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite() && v.abs() <= 10_000.0)
                .ok_or_else(|| mark_bad(format!("local mark row {row}: '{s}' is not a place")))
        };
        let (reference, id) = (reference.trim(), id.trim());
        if reference.is_empty() || id.is_empty() {
            return Err(mark_bad(format!(
                "local mark row {row}: a reference and a name are needed"
            )));
        }
        if !seen.insert(id.to_string()) {
            return Err(mark_bad(format!("the local mark '{id}' is there twice")));
        }
        out.push(LocalMark {
            reference: reference.to_string(),
            id: id.to_string(),
            x: number(x)?,
            y: number(y)?,
        });
    }
    if out.is_empty() {
        return Err(mark_bad("the table of local marks has no marks"));
    }
    Ok(out)
}

/// Moves each part that has marks of its own to where they say it is. `measured` holds the measured places of the marks by name, in the coordinates of the position file (after the
/// marks of the panel). One mark moves the part; two or more also turn it (a turn, one scale and a shift). Every mark of the table must be measured and every measurement must be of a
/// mark of the table. A part of the bottom side is not read, because the sense of its angle is not the same in every position file.
pub fn refine_local(
    parts: &[Part],
    marks: &[LocalMark],
    measured: &[(String, f64, f64)],
    limits: &LocalLimits,
) -> Result<Refined, PnpError> {
    let design: Vec<(String, f64, f64)> = marks.iter().map(|m| (m.id.clone(), m.x, m.y)).collect();
    let (ids, _, _) = pair_marks(&design, measured)?;
    if let Some(m) = marks.iter().find(|m| !ids.contains(&m.id)) {
        return Err(mark_bad(format!(
            "the local mark '{}' was not measured",
            m.id
        )));
    }
    if let Some(m) = marks
        .iter()
        .find(|m| !parts.iter().any(|p| p.reference == m.reference))
    {
        return Err(mark_bad(format!(
            "the local mark '{}' is of '{}', which is not a part to mount",
            m.id, m.reference
        )));
    }
    let mut out = Refined {
        parts: parts.to_vec(),
        fixes: Vec::new(),
        refused: Vec::new(),
    };
    for part in &mut out.parts {
        let (mut from, mut to) = (Vec::new(), Vec::new());
        for m in marks.iter().filter(|m| m.reference == part.reference) {
            if let Some(w) = measured.iter().find(|w| w.0 == m.id) {
                from.push((m.x, m.y));
                to.push((w.1, w.2));
            }
        }
        if from.is_empty() {
            continue;
        }
        if part.side == Side::Bottom {
            return Err(mark_bad(format!(
                "'{}' is on the bottom side: local marks are read for the top side only",
                part.reference
            )));
        }
        let (x, y, turn_deg, residual_mm, scale_percent) = if from.len() == 1 {
            (
                part.x + to[0].0 - from[0].0,
                part.y + to[0].1 - from[0].1,
                0.0,
                0.0,
                0.0,
            )
        } else {
            let fit = fit_points(&from, &to, FitMode::Similarity)?;
            let taken = decompose(&fit.transform);
            let (x, y) = fit.transform.apply(part.x, part.y);
            (
                x,
                y,
                taken.rotation_deg,
                fit.max,
                (taken.scale_x - 1.0) * 100.0,
            )
        };
        let (dx, dy) = (x - part.x, y - part.y);
        let shift = dx.hypot(dy);
        let fault = if residual_mm > limits.max_residual_mm {
            Some(LocalFault::Residual(residual_mm))
        } else if scale_percent.abs() > limits.scale_tol_percent {
            Some(LocalFault::Scale(scale_percent))
        } else if turn_deg.abs() > limits.max_turn_deg {
            Some(LocalFault::Turn(turn_deg))
        } else if shift > limits.max_shift_mm {
            Some(LocalFault::Shift(shift))
        } else {
            None
        };
        if let Some(f) = fault {
            out.refused.push((part.reference.clone(), f));
            continue;
        }
        part.x = x;
        part.y = y;
        if turn_deg != 0.0 {
            part.rotation = (part.rotation + turn_deg).rem_euclid(360.0);
        }
        out.fixes.push(LocalFix {
            reference: part.reference.clone(),
            marks: from.len(),
            dx,
            dy,
            turn_deg,
            residual_mm,
            scale_percent,
        });
    }
    Ok(out)
}

/// The marks next to the parts and where they were measured, for a plan or a job of the driver that applies them.
#[derive(Debug, Clone, PartialEq)]
pub struct LocalInput {
    pub marks: Vec<LocalMark>,
    pub measured: Vec<(String, f64, f64)>,
}

/// The correction of `refine_local` for a plan, all or nothing: it is refused while `local_fid_apply` is off, when a marked reference is on more than one part (the marks would not
/// say which one they are next to) and when the marks of any part are not believed, so that no part of the board is placed. The refusal names each part and why.
pub fn apply_local(
    parts: &[Part],
    input: &LocalInput,
    cfg: &MachineConfig,
    lang: Lang,
) -> Result<Refined, PnpError> {
    if !cfg.local_fid_apply {
        return Err(mark_bad(
            "the marks next to the parts are not applied while local_fid_apply is off",
        ));
    }
    if let Some(m) = input
        .marks
        .iter()
        .find(|m| parts.iter().filter(|p| p.reference == m.reference).count() > 1)
    {
        return Err(mark_bad(format!(
            "'{}' has local marks and is the reference of more than one part",
            m.reference
        )));
    }
    let refined = refine_local(
        parts,
        &input.marks,
        &input.measured,
        &LocalLimits::from_config(cfg),
    )?;
    if refined.refused.is_empty() {
        return Ok(refined);
    }
    let head: [&str; 8] = [
        "the marks of {n} parts are not believed: nothing is placed",
        "las marcas de {n} piezas no son creíbles: no se coloca nada",
        "den Marken von {n} Bauteilen wird nicht geglaubt: es wird nichts bestückt",
        "les repères de {n} composants ne sont pas crus : rien n'est posé",
        "i riferimenti di {n} componenti non sono credibili: non viene posato nulla",
        "{n} 個の部品のマークは信頼できないため、何も実装しません",
        "{n} 个元件的标记不可信：不贴装任何元件",
        "as marcas de {n} componentes não são credíveis: nada é colocado",
    ];
    let reasons: Vec<String> = refined
        .refused
        .iter()
        .map(|(reference, fault)| format!("{reference}: {}", fault.text(lang)))
        .collect();
    Err(mark_bad(format!(
        "{}; {}",
        say(lang, &head, &[("n", reasons.len().to_string())]),
        reasons.join("; ")
    )))
}

impl Refined {
    /// A line for each part that has marks, in the language asked for.
    pub fn text(&self, lang: Lang) -> String {
        let moved: [&str; 8] = [
            "{ref}: marks {n}, moved {dx} {dy} mm, turned {t} degrees",
            "{ref}: marcas {n}, movida {dx} {dy} mm, girada {t} grados",
            "{ref}: Marken {n}, verschoben {dx} {dy} mm, gedreht {t} Grad",
            "{ref} : repères {n}, déplacée de {dx} {dy} mm, tournée de {t} degrés",
            "{ref}: riferimenti {n}, spostata di {dx} {dy} mm, ruotata di {t} gradi",
            "{ref}: マーク {n}、移動 {dx} {dy} mm、回転 {t} 度",
            "{ref}：标记 {n}，移动 {dx} {dy} mm，旋转 {t} 度",
            "{ref}: marcas {n}, movida {dx} {dy} mm, rodada {t} graus",
        ];
        let mut out = String::new();
        for f in &self.fixes {
            out.push_str(&say(
                lang,
                &moved,
                &[
                    ("ref", f.reference.clone()),
                    ("n", f.marks.to_string()),
                    ("dx", num(f.dx)),
                    ("dy", num(f.dy)),
                    ("t", num(f.turn_deg)),
                ],
            ));
            out.push('\n');
        }
        for (reference, fault) in &self.refused {
            out.push_str(&format!("{reference}: {}\n", fault.text(lang)));
        }
        out
    }
}

/// Where a mark really is when the camera sees it from above at a height. A mark that stands above the bed looks farther from the axis of the camera than it is (a camera that looks down
/// makes what is nearer look bigger), so a mark at the height of the bed and one of the same place on a board that stands higher are not seen at the same point. Both heights are
/// measured from the bed, the camera's above the mark's: the point seen, `seen`, is brought towards the axis, `axis`, by the ratio of the camera's height less the mark's to the
/// camera's. The heights must be numbers, the camera above 0 and the mark from 0 up to less than the camera (a mark at or above the camera is not seen). Simulated: nothing was
/// measured with a real camera.
pub fn height_corrected(
    seen: (f64, f64),
    axis: (f64, f64),
    camera_z_mm: f64,
    mark_z_mm: f64,
) -> Result<(f64, f64), String> {
    let numbers = [seen.0, seen.1, axis.0, axis.1, camera_z_mm, mark_z_mm];
    if numbers.iter().any(|n| !n.is_finite()) {
        return Err("a place or a height is not a number".to_string());
    }
    if camera_z_mm <= 0.0 || mark_z_mm < 0.0 || mark_z_mm >= camera_z_mm {
        return Err(
            "the camera must be above the mark and the mark not under the bed (both measured from the bed)"
                .to_string(),
        );
    }
    let scale = (camera_z_mm - mark_z_mm) / camera_z_mm;
    Ok((
        axis.0 + (seen.0 - axis.0) * scale,
        axis.1 + (seen.1 - axis.1) * scale,
    ))
}
