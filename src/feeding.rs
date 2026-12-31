// =============================================================================
// EH3D-PHOENIX-PNP - src/feeding.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! Feeders with more than a tape at a fixed place: a priority, a tray of cells or a strip with a pitch, and a way to switch one off. The table of feeders is the same CSV as before with
//! more optional columns, and the choice of the feeder for a part does not depend on the order in which the parts or the feeders are listed.

use crate::error::{Code, Lang, PnpError};
use crate::feeders::Feeder;
use crate::msg8::say;
use crate::parts::{csv_field, detect_delimiter, read_records_numbered, Part, Side};
use crate::parts::{decimal_points, length_with};
use crate::units::rotate_xy;
use std::collections::HashMap;

pub const MAX_FEEDERS: usize = 10_000;
const REQUIRED: [&str; 6] = ["id", "value", "package", "x", "y", "count"];
const OPTIONAL: [&str; 13] = [
    "skip",
    "priority",
    "kind",
    "cols",
    "rows",
    "pitch_x",
    "pitch_y",
    "pitch",
    "rotation",
    "enabled",
    "warn_below",
    "slot",
    "fill",
];

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FeederKind {
    /// A tape: the next part is always at the same place (`x`, `y`).
    Tape,
    /// A tube (a stick or rail): the parts slide to a stop at its end, so the next part is always at the same place (`x`, `y`), as on a tape.
    Tube,
    /// Loose parts in a bin or a bowl that a vibrating tray brings to one pick place (`x`, `y`): the place does not move, but the parts do not come in any fixed direction.
    Bulk,
    /// A tray of `cols` by `rows` cells, filled row by row from the cell at (`x`, `y`); the cells are `pitch_x` and `pitch_y` apart, along axes turned by `rotation`.
    Tray {
        cols: u32,
        rows: u32,
        pitch_x: f64,
        pitch_y: f64,
        rotation: f64,
    },
    /// A strip: the next part is at (`x`, `y`) and each one after it a `pitch` further along a line turned by `rotation`.
    Strip { pitch: f64, rotation: f64 },
}

impl FeederKind {
    /// The word for the kind in the file of feeders.
    pub fn name(self) -> &'static str {
        match self {
            FeederKind::Tape => "tape",
            FeederKind::Tube => "tube",
            FeederKind::Bulk => "bulk",
            FeederKind::Tray { .. } => "tray",
            FeederKind::Strip { .. } => "strip",
        }
    }

    /// Whether the pick place stays where it is however many parts are taken (a tape, a tube or a bulk feeder).
    pub fn is_fixed(self) -> bool {
        matches!(self, FeederKind::Tape | FeederKind::Tube | FeederKind::Bulk)
    }

    /// Whether the parts come in a known direction (a bulk feeder does not give one).
    pub fn keeps_direction(self) -> bool {
        !matches!(self, FeederKind::Bulk)
    }
}

/// The order in which the cells of a tray are emptied.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TrayFill {
    /// Along a row to its end, then the next row, always in the same direction.
    #[default]
    Rows,
    /// Down a column to its end, then the next column.
    Columns,
    /// Along a row, and back along the next one, so the head never jumps to the start of a row.
    Snake,
}

impl TrayFill {
    pub fn parse(text: &str) -> Option<TrayFill> {
        match text {
            "rows" => Some(TrayFill::Rows),
            "columns" => Some(TrayFill::Columns),
            "snake" => Some(TrayFill::Snake),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            TrayFill::Rows => "rows",
            TrayFill::Columns => "columns",
            TrayFill::Snake => "snake",
        }
    }

    /// The column and the row (both from 0) of the cell number `k` of a tray of `cols` by `rows` cells.
    pub fn cell(self, k: u32, cols: u32, rows: u32) -> (u32, u32) {
        let (cols, rows) = (cols.max(1), rows.max(1));
        match self {
            TrayFill::Rows => (k % cols, k / cols),
            TrayFill::Columns => (k / rows, k % rows),
            TrayFill::Snake => {
                let row = k / cols;
                let c = k % cols;
                (if row % 2 == 1 { cols - 1 - c } else { c }, row)
            }
        }
    }
}

/// The warning for the trays and strips whose `rotation` is not 0, or `None` when there is none. For them the column turns the way the parts are counted only: the parts are
/// taken as lying at 0 degrees, so a tray or a strip that was set down turned places its parts turned.
pub fn turned_warning<'a>(
    specs: impl IntoIterator<Item = &'a FeederSpec>,
    lang: Lang,
) -> Option<String> {
    let ids: Vec<&str> = specs
        .into_iter()
        .filter(|f| {
            matches!(
                f.kind,
                FeederKind::Strip { rotation, .. } | FeederKind::Tray { rotation, .. }
                    if rotation != 0.0
            )
        })
        .map(|f| f.base.id.as_str())
        .collect();
    if ids.is_empty() {
        return None;
    }
    Some(say(
        lang,
        &[
            "warning: the rotation of a tray or a strip does not turn its parts, they are placed as if they lay at 0 degrees: check {ids}",
            "aviso: el giro de una bandeja o una tira no gira sus piezas, se colocan como si estuvieran a 0 grados: comprueba {ids}",
            "Warnung: die Drehung eines Trays oder Streifens dreht seine Teile nicht, sie werden wie bei 0 Grad platziert: prüfe {ids}",
            "attention : la rotation d'un plateau ou d'une bande coupée ne tourne pas ses composants, ils sont posés comme à 0 degré : vérifiez {ids}",
            "avviso: la rotazione di un vassoio o di una striscia non ruota i componenti, vengono posati come a 0 gradi: controlla {ids}",
            "警告: トレイやストリップの回転は部品を回しません。部品は 0 度として実装されます。確認してください: {ids}",
            "警告：托盘或料条的旋转不会转动元件，元件按 0 度贴装：请检查 {ids}",
            "aviso: a rotação de um tabuleiro ou de uma tira não roda os componentes, são colocados como se estivessem a 0 graus: verifique {ids}",
        ],
        &[("ids", ids.join(", "))],
    ))
}

#[derive(Debug, Clone, PartialEq)]
pub struct FeederSpec {
    pub base: Feeder,
    /// Higher is used first: -1 low, 0 normal, 1 high.
    pub priority: i32,
    pub kind: FeederKind,
    pub enabled: bool,
    /// The angle at which the parts lie in the tape, in degrees.
    pub tape_rotation: f64,
    /// The warning when the parts left fall below this number (0 = no warning).
    pub warn_below: u32,
    pub slot: Option<String>,
    /// The order of the cells of a tray (not used by the other kinds).
    pub fill: TrayFill,
    /// The cells of a tray that are never used (column, row; from 0): broken, or left empty.
    pub skip: Vec<(u32, u32)>,
}

impl FeederSpec {
    /// A plain tape feeder: normal priority, switched on.
    pub fn from_basic(base: Feeder) -> FeederSpec {
        FeederSpec {
            base,
            priority: 0,
            kind: FeederKind::Tape,
            enabled: true,
            tape_rotation: 0.0,
            warn_below: 0,
            slot: None,
            fill: TrayFill::Rows,
            skip: Vec::new(),
        }
    }

    /// How many parts the feeder held when it was full: the cells of a tray, else the count it was given.
    pub fn capacity(&self) -> u32 {
        match self.kind {
            FeederKind::Tray { cols, rows, .. } => cols
                .saturating_mul(rows)
                .saturating_sub(self.skip.len() as u32),
            _ => self.base.count,
        }
    }

    /// Where the part is picked when `taken` parts have already been taken from the feeder in this job.
    pub fn pick_point(&self, taken: u32) -> (f64, f64) {
        let origin = (self.base.x, self.base.y);
        match self.kind {
            FeederKind::Tape | FeederKind::Tube | FeederKind::Bulk => origin,
            FeederKind::Strip { pitch, rotation } => {
                let (dx, dy) = rotate_xy(pitch * f64::from(taken), 0.0, rotation);
                (origin.0 + dx, origin.1 + dy)
            }
            FeederKind::Tray {
                cols,
                rows,
                pitch_x,
                pitch_y,
                rotation,
            } => {
                let used = self.capacity().saturating_sub(self.base.count);
                let cell = used.saturating_add(taken);
                let (col, row) = if self.skip.is_empty() {
                    self.fill.cell(cell, cols, rows)
                } else {
                    (0..cols.saturating_mul(rows))
                        .map(|i| self.fill.cell(i, cols, rows))
                        .filter(|c| !self.skip.contains(c))
                        .nth(cell as usize)
                        .unwrap_or_else(|| self.fill.cell(cell, cols, rows))
                };
                let (dx, dy) =
                    rotate_xy(pitch_x * f64::from(col), pitch_y * f64::from(row), rotation);
                (origin.0 + dx, origin.1 + dy)
            }
        }
    }
}

/// Brings an edited feeder back into what the file format allows: places within the limits, a tray of 1 to 1000 cells a side with no more parts than cells, a pitch that is not zero.
pub fn normalize(f: &mut FeederSpec) {
    let place = |v: f64| {
        if v.is_finite() {
            v.clamp(-10_000.0, 10_000.0)
        } else {
            0.0
        }
    };
    let pitch = |v: f64| {
        let v = if v.is_finite() {
            v.clamp(-1000.0, 1000.0)
        } else {
            1.0
        };
        if v.abs() < 0.01 {
            0.01 * v.signum()
        } else {
            v
        }
    };
    let angle = |v: f64| {
        if v.is_finite() {
            v.rem_euclid(360.0)
        } else {
            0.0
        }
    };
    f.base.x = place(f.base.x);
    f.base.y = place(f.base.y);
    f.base.count = f.base.count.min(1_000_000);
    f.warn_below = f.warn_below.min(1_000_000);
    f.priority = f.priority.clamp(-1, 1);
    f.kind = match f.kind {
        k @ (FeederKind::Tape | FeederKind::Tube | FeederKind::Bulk) => {
            f.tape_rotation = angle(f.tape_rotation);
            k
        }
        FeederKind::Tray {
            cols,
            rows,
            pitch_x,
            pitch_y,
            rotation,
        } => {
            let (cols, rows) = (cols.clamp(1, 1000), rows.clamp(1, 1000));
            f.skip.retain(|c| c.0 < cols && c.1 < rows);
            f.base.count = f.base.count.min(cols * rows - f.skip.len() as u32);
            FeederKind::Tray {
                cols,
                rows,
                pitch_x: pitch(pitch_x),
                pitch_y: pitch(pitch_y),
                rotation: angle(rotation),
            }
        }
        FeederKind::Strip { pitch: p, rotation } => FeederKind::Strip {
            pitch: pitch(p),
            rotation: angle(rotation),
        },
    };
}

fn bad(row: usize, message: String) -> PnpError {
    PnpError::new(Code::FeederBadRow, format!("feeder row {row}: {message}"))
}

/// A place in millimetres, or with its unit (`492mil`, `0.5in`, `12mm`).
fn place(row: usize, name: &str, cell: &str) -> Result<f64, PnpError> {
    length_with(cell, 1.0).map_err(|e| bad(row, format!("{name}: {e}")))
}

fn number(row: usize, name: &str, cell: &str, lo: f64, hi: f64) -> Result<f64, PnpError> {
    let v: f64 = cell
        .parse()
        .ok()
        .filter(|v: &f64| v.is_finite() && (lo..=hi).contains(v))
        .ok_or_else(|| {
            bad(
                row,
                format!("{name} '{cell}' is not a number from {lo} to {hi}"),
            )
        })?;
    Ok(v)
}

/// A CSV of feeders: the columns `id,value,package,x,y,count` in any order and, optionally, `priority` (low, normal, high), `kind` (tape, tray, strip), `cols`, `rows`, `pitch_x`,
/// `pitch_y` (for a tray), `pitch` (for a strip), `rotation` (the angle of the parts in the tape or of the axes of a tray or a strip), `enabled`, `warn_below` and `slot`.
pub fn from_csv(text: &str) -> Result<Vec<FeederSpec>, PnpError> {
    from_csv_with(text, TrayFill::Rows)
}

/// The same, with the order of the cells that a tray gets when its row has no `fill` (the key `tray_fill` of the configuration).
pub fn from_csv_with(text: &str, default_fill: TrayFill) -> Result<Vec<FeederSpec>, PnpError> {
    let text = text.trim_start_matches('\u{feff}');
    let head_line = text
        .lines()
        .find(|l| !l.trim().is_empty())
        .ok_or_else(|| bad(1, "the file of feeders is empty".to_string()))?;
    let delim = detect_delimiter(head_line);
    let mut records = read_records_numbered(text, delim)
        .map_err(|(_, e)| e)
        .map_err(|e| bad(1, e))?
        .into_iter();
    let header: Vec<String> = records
        .next()
        .ok_or_else(|| bad(1, "the file of feeders is empty".to_string()))?
        .1
        .iter()
        .map(|h| h.to_ascii_lowercase())
        .collect();
    for (i, h) in header.iter().enumerate() {
        if !REQUIRED.contains(&h.as_str()) && !OPTIONAL.contains(&h.as_str()) {
            return Err(bad(1, format!("the column '{h}' is not known")));
        }
        if header[..i].contains(h) {
            return Err(bad(1, format!("the column '{h}' is written twice")));
        }
    }
    for r in REQUIRED {
        if !header.iter().any(|h| h == r) {
            return Err(bad(1, format!("the header has no column '{r}'")));
        }
    }
    let at = |name: &str| header.iter().position(|h| h == name);
    let mut out: Vec<FeederSpec> = Vec::new();
    let mut ids: std::collections::HashSet<String> = std::collections::HashSet::new();
    for (row, mut f) in records {
        decimal_points(
            &mut f,
            &header,
            &["x", "y", "rotation", "pitch", "pitch_x", "pitch_y"],
            delim,
        );
        if out.len() >= MAX_FEEDERS {
            return Err(bad(row, format!("more than {MAX_FEEDERS} feeders")));
        }
        if f.len() != header.len() {
            return Err(bad(
                row,
                format!("{} fields, not {}", f.len(), header.len()),
            ));
        }
        let cell = |name: &str| at(name).map_or("", |c| f[c].as_str());
        let id = cell("id");
        if id.is_empty() || !ids.insert(id.to_string()) {
            return Err(bad(row, format!("the id '{id}' is empty or used twice")));
        }
        let count = cell("count")
            .parse::<u32>()
            .ok()
            .filter(|c| *c <= 1_000_000)
            .ok_or_else(|| {
                bad(
                    row,
                    format!("'{}' is not a count of parts up to 1000000", cell("count")),
                )
            })?;
        let base = Feeder {
            id: id.to_string(),
            value: cell("value").to_string(),
            package: cell("package").to_string(),
            x: place(row, "x", cell("x"))?,
            y: place(row, "y", cell("y"))?,
            count,
        };
        let priority = match cell("priority").to_ascii_lowercase().as_str() {
            "" | "normal" => 0,
            "low" => -1,
            "high" => 1,
            other => {
                return Err(bad(
                    row,
                    format!("priority '{other}' is not low, normal or high"),
                ))
            }
        };
        let rotation_cell = cell("rotation");
        let rotation = if rotation_cell.is_empty() {
            0.0
        } else {
            number(row, "rotation", rotation_cell, -3600.0, 3600.0)?.rem_euclid(360.0)
        };
        let kind = match cell("kind").to_ascii_lowercase().as_str() {
            "" | "tape" => FeederKind::Tape,
            "tube" => FeederKind::Tube,
            "bulk" => FeederKind::Bulk,
            "tray" => {
                let dim = |name: &str| -> Result<u32, PnpError> {
                    let v = number(row, name, cell(name), 1.0, 1000.0)?;
                    if v.fract() != 0.0 {
                        return Err(bad(row, format!("{name} must be a whole number")));
                    }
                    Ok(v as u32)
                };
                let pitch = |name: &str| -> Result<f64, PnpError> {
                    let v = number(row, name, cell(name), -1000.0, 1000.0)?;
                    if v == 0.0 {
                        return Err(bad(row, format!("{name} cannot be 0")));
                    }
                    Ok(v)
                };
                let (cols, rows) = (dim("cols")?, dim("rows")?);
                if count > cols * rows {
                    return Err(bad(
                        row,
                        format!(
                            "count {count} is more than the {} cells of the tray",
                            cols * rows
                        ),
                    ));
                }
                FeederKind::Tray {
                    cols,
                    rows,
                    pitch_x: pitch("pitch_x")?,
                    pitch_y: pitch("pitch_y")?,
                    rotation,
                }
            }
            "strip" => {
                let pitch = number(row, "pitch", cell("pitch"), -1000.0, 1000.0)?;
                if pitch == 0.0 {
                    return Err(bad(row, "pitch cannot be 0".to_string()));
                }
                FeederKind::Strip { pitch, rotation }
            }
            other => {
                return Err(bad(
                    row,
                    format!("kind '{other}' is not tape, tube, bulk, tray or strip"),
                ))
            }
        };
        let enabled = match cell("enabled").to_ascii_lowercase().as_str() {
            "" | "yes" | "true" | "1" => true,
            "no" | "false" | "0" => false,
            other => return Err(bad(row, format!("enabled '{other}' is not yes or no"))),
        };
        let warn_below = if cell("warn_below").is_empty() {
            0
        } else {
            number(row, "warn_below", cell("warn_below"), 0.0, 1_000_000.0)? as u32
        };
        let tape_rotation = if kind.is_fixed() { rotation } else { 0.0 };
        let slot = (!cell("slot").is_empty()).then(|| cell("slot").to_string());
        let fill = match cell("fill").to_ascii_lowercase().as_str() {
            "" => default_fill,
            other => TrayFill::parse(other)
                .ok_or_else(|| bad(row, format!("fill '{other}' is not rows, columns or snake")))?,
        };
        let skip = match (&kind, cell("skip")) {
            (_, "") => Vec::new(),
            (&FeederKind::Tray { cols, rows, .. }, text) => {
                let mut skip: Vec<(u32, u32)> = Vec::new();
                for word in text.split([' ', ';']).filter(|w| !w.is_empty()) {
                    let place = word
                        .split_once(':')
                        .and_then(|(c, r)| Some((c.parse::<u32>().ok()?, r.parse::<u32>().ok()?)))
                        .filter(|(c, r)| (1..=cols).contains(c) && (1..=rows).contains(r))
                        .map(|(c, r)| (c - 1, r - 1))
                        .filter(|p| !skip.contains(p))
                        .ok_or_else(|| {
                            bad(
                                row,
                                format!("skip '{word}' is not a cell column:row of the tray, or is given twice"),
                            )
                        })?;
                    skip.push(place);
                }
                if base.count > cols * rows - skip.len() as u32 {
                    return Err(bad(
                        row,
                        format!(
                            "count {} is more than the {} cells of the tray that are used",
                            base.count,
                            cols * rows - skip.len() as u32
                        ),
                    ));
                }
                skip
            }
            _ => return Err(bad(row, "skip is for a tray".to_string())),
        };
        out.push(FeederSpec {
            skip,
            base,
            priority,
            kind,
            enabled,
            tape_rotation,
            warn_below,
            slot,
            fill,
        });
    }
    Ok(out)
}

/// The feeders as a CSV with every column, which `from_csv` reads back as the same feeders.
pub fn to_csv(feeders: &[FeederSpec]) -> String {
    let mut out = String::from(
        "id,value,package,x,y,count,priority,kind,cols,rows,pitch_x,pitch_y,pitch,rotation,enabled,warn_below,slot,fill\n",
    );
    for f in feeders {
        let priority = match f.priority {
            p if p < 0 => "low",
            0 => "normal",
            _ => "high",
        };
        let (kind, cols, rows, pitch_x, pitch_y, pitch, rotation) = match f.kind {
            FeederKind::Tape | FeederKind::Tube | FeederKind::Bulk => (
                f.kind.name(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                f.tape_rotation,
            ),
            FeederKind::Tray {
                cols,
                rows,
                pitch_x,
                pitch_y,
                rotation,
            } => (
                "tray",
                cols.to_string(),
                rows.to_string(),
                pitch_x.to_string(),
                pitch_y.to_string(),
                String::new(),
                rotation,
            ),
            FeederKind::Strip { pitch, rotation } => (
                "strip",
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                pitch.to_string(),
                rotation,
            ),
        };
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}\n",
            csv_field(&f.base.id),
            csv_field(&f.base.value),
            csv_field(&f.base.package),
            f.base.x,
            f.base.y,
            f.base.count,
            priority,
            kind,
            cols,
            rows,
            pitch_x,
            pitch_y,
            pitch,
            rotation,
            if f.enabled { "yes" } else { "no" },
            f.warn_below,
            csv_field(f.slot.as_deref().unwrap_or("")),
            f.fill.name()
        ));
    }
    if feeders.iter().all(|f| f.skip.is_empty()) {
        return out;
    }
    // the column of the cells left empty is written only when a tray has one, so other tables are as before
    let skips = std::iter::once("skip".to_string()).chain(feeders.iter().map(|f| {
        f.skip
            .iter()
            .map(|c| format!("{}:{}", c.0 + 1, c.1 + 1))
            .collect::<Vec<_>>()
            .join(" ")
    }));
    out.lines()
        .zip(skips)
        .map(|(line, skip)| format!("{line},{skip}\n"))
        .collect()
}

#[derive(Debug, Clone, PartialEq)]
pub struct Pick {
    /// The number of the part in the list given.
    pub part: usize,
    /// The number of the feeder in the list given.
    pub feeder: usize,
    /// Where the part is picked.
    pub at: (f64, f64),
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Picks {
    pub picks: Vec<Pick>,
    /// The references of the parts for which no feeder holds the value and the package.
    pub without_feeder: Vec<String>,
    /// The feeders that do not have enough parts left (or are switched off), with how many parts are missing; sorted by id.
    pub short: Vec<(String, u32)>,
    /// The feeders that will be nearly empty, with the parts that will be left (see `warn_below`); sorted by id.
    pub low: Vec<(String, u32)>,
}

/// The feeder that holds the kind `key`, is switched on and still has parts, chosen by the highest priority, then the shortest distance from its next pick point to `near`, then the
/// lowest id. `left` and `taken` say, for every feeder of the list, the parts left and the parts taken in this job.
pub fn choose(
    feeders: &[FeederSpec],
    left: &[u32],
    taken: &[u32],
    key: &str,
    near: (f64, f64),
) -> Option<usize> {
    let mut best: Option<(i32, f64, usize)> = None;
    for (n, f) in feeders.iter().enumerate() {
        if !f.enabled || left[n] == 0 || f.base.key() != key {
            continue;
        }
        let p = f.pick_point(taken[n]);
        let d = (p.0 - near.0).hypot(p.1 - near.1);
        let better = match best {
            None => true,
            Some((bp, bd, bn)) => {
                f.priority > bp
                    || (f.priority == bp
                        && (d < bd || (d == bd && f.base.id < feeders[bn].base.id)))
            }
        };
        if better {
            best = Some((f.priority, d, n));
        }
    }
    best.map(|b| b.2)
}

/// Gives every part of `side` (all the parts for `None`) a feeder. The parts are taken in the order of their references, so the same board and the same feeders give the same
/// choices whatever the order in which they are listed. Of two feeders of the same priority the one whose next pick point is nearer to the position of the part in the file is used.
pub fn assign(parts: &[Part], feeders: &[FeederSpec], side: Option<Side>) -> Picks {
    let mut order: Vec<usize> = (0..parts.len()).collect();
    order.sort_by(|a, b| parts[*a].reference.cmp(&parts[*b].reference));
    let mut left: Vec<u32> = feeders.iter().map(|f| f.base.count).collect();
    let mut taken: Vec<u32> = vec![0; feeders.len()];
    let mut by_key: HashMap<String, Vec<usize>> = HashMap::new();
    for (n, f) in feeders.iter().enumerate() {
        by_key.entry(f.base.key()).or_default().push(n);
    }
    let mut out = Picks::default();
    let mut short: HashMap<String, u32> = HashMap::new();
    for i in order {
        let p = &parts[i];
        if side.is_some_and(|s| s != p.side) {
            continue;
        }
        let key = p.key();
        let Some(same) = by_key.get(&key) else {
            out.without_feeder.push(p.reference.clone());
            continue;
        };
        match choose(feeders, &left, &taken, &key, (p.x, p.y)) {
            Some(n) => {
                out.picks.push(Pick {
                    part: i,
                    feeder: n,
                    at: feeders[n].pick_point(taken[n]),
                });
                left[n] -= 1;
                taken[n] += 1;
            }
            None => {
                let last = same
                    .iter()
                    .max_by(|a, b| feeders[**a].base.id.cmp(&feeders[**b].base.id));
                if let Some(&n) = last {
                    *short.entry(feeders[n].base.id.clone()).or_insert(0) += 1;
                }
            }
        }
    }
    out.picks.sort_by_key(|p| p.part);
    out.without_feeder.sort();
    let mut short: Vec<(String, u32)> = short.into_iter().collect();
    short.sort();
    out.short = short;
    let mut low: Vec<(String, u32)> = feeders
        .iter()
        .enumerate()
        .filter(|(n, f)| f.warn_below > 0 && left[*n] < f.warn_below)
        .map(|(n, f)| (f.base.id.clone(), left[n]))
        .collect();
    low.sort();
    out.low = low;
    out
}
