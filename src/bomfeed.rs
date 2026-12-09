// =============================================================================
// EH3D-PHOENIX-PNP - src/bomfeed.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// EH3D-PHOENIX-PNP - the bill of materials against the feeders and the table of packages, before the position file of a board exists.
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D). GPL-3.0-or-later.
//! A person who gets a bill of materials wants to know, before anything is planned, whether the machine can build the board: does a feeder hold every part, does it hold enough for the
//! boards that are wanted, and does the table of packages (the one of this program, or the one that `import-openpnp` makes from the packages of another program) know the package of every
//! part. This takes the lines of `bom::order` (the parts the bill needs for a number of boards, with the spare that is asked for) and sets them against the feeders that are switched on:
//!
//! * a line is `covered` when the feeders that hold its value and package (`10k` and `10 kΩ` are the same, the package without regard to case) hold what it needs;
//! * `short` when they hold less (a part held is counted for one line only, in the order of the lines, as `buy_after_stock` does);
//! * `missing` when no feeder that is switched on holds it (the feeders that are switched off and hold it are named, because that is usually the reason);
//! * with a table of packages, a line whose package has no row says so, whatever its feeders hold.
//!
//! The feeders that are switched on and hold nothing that the bill needs are listed too (that is not a fault: they are there for another board). It reads tables and decides nothing.

use crate::bom::{normalize_value, OrderLine};
use crate::catalog::Catalog;
use crate::feeding::FeederSpec;
use crate::parts::csv_field;
use crate::polarity::has_direction;
use crate::rotation::glob_match;
use std::collections::BTreeMap;

/// What the feeders hold of one line of the bill.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Feed {
    /// The feeders hold all that the line needs.
    Covered,
    /// They hold some, and less than it needs.
    Short,
    /// No feeder that is switched on holds it.
    Missing,
}

impl Feed {
    /// The word of the table.
    pub fn name(self) -> &'static str {
        match self {
            Feed::Covered => "ok",
            Feed::Short => "short",
            Feed::Missing => "no-feeder",
        }
    }
}

/// One line of the bill set against the feeders.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub value: String,
    pub package: String,
    pub part_number: String,
    pub per_board: usize,
    /// The parts the line needs for the boards, with the spare.
    pub needed: usize,
    /// The parts of the feeders that are set against this line.
    pub held: usize,
    /// The feeders that are switched on and hold this value and package.
    pub feeders: Vec<String>,
    /// The feeders that hold it and are switched off.
    pub off: Vec<String>,
    pub feed: Feed,
    /// With a table of packages: whether the package has a row in it.
    pub package_row: Option<bool>,
}

impl Row {
    /// Whether the line is something to put right.
    pub fn is_problem(&self) -> bool {
        self.feed != Feed::Covered || self.package_row == Some(false)
    }
}

/// The bill set against the feeders and the packages.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Report {
    pub boards: usize,
    pub rows: Vec<Row>,
    /// The feeders that are switched on and hold nothing that the bill needs.
    pub unused: Vec<String>,
}

impl Report {
    pub fn covered(&self) -> usize {
        self.rows.iter().filter(|r| r.feed == Feed::Covered).count()
    }

    pub fn short(&self) -> usize {
        self.rows.iter().filter(|r| r.feed == Feed::Short).count()
    }

    pub fn missing(&self) -> usize {
        self.rows.iter().filter(|r| r.feed == Feed::Missing).count()
    }

    pub fn without_package(&self) -> usize {
        self.rows
            .iter()
            .filter(|r| r.package_row == Some(false))
            .count()
    }

    /// The lines that are not as they should be, counted once each.
    pub fn problems(&self) -> usize {
        self.rows.iter().filter(|r| r.is_problem()).count()
    }

    /// One sentence for each thing to put right.
    pub fn text(&self) -> String {
        let mut out = String::new();
        for r in &self.rows {
            let what = format!("{} {}", r.value.trim(), r.package.trim());
            let what = what.trim();
            match r.feed {
                Feed::Covered => {}
                Feed::Short => out.push_str(&format!(
                    "{what}: needs {}, the feeders hold {} ({})\n",
                    r.needed,
                    r.held,
                    r.feeders.join(", ")
                )),
                Feed::Missing if r.off.is_empty() => {
                    out.push_str(&format!(
                        "{what}: no feeder holds it (needs {})\n",
                        r.needed
                    ));
                }
                Feed::Missing => out.push_str(&format!(
                    "{what}: no feeder that is switched on holds it (needs {}); switched off: {}\n",
                    r.needed,
                    r.off.join(", ")
                )),
            }
            if r.package_row == Some(false) {
                out.push_str(&format!(
                    "{what}: the package has no row in the table of packages\n"
                ));
            }
        }
        if !self.unused.is_empty() {
            out.push_str(&format!(
                "feeders that hold nothing this bill needs: {}\n",
                self.unused.join(", ")
            ));
        }
        out
    }

    /// The table: `value,package,part_number,per_board,boards,needed,held,missing,feeders,package_row,status`, one line for each line of the bill (the package column says `yes` or `no`,
    /// and nothing without a table of packages).
    pub fn csv(&self) -> String {
        let mut out = String::from(
            "value,package,part_number,per_board,boards,needed,held,missing,feeders,package_row,status\n",
        );
        for r in &self.rows {
            out.push_str(&format!(
                "{},{},{},{},{},{},{},{},{},{},{}\n",
                csv_field(&r.value),
                csv_field(&r.package),
                csv_field(&r.part_number),
                r.per_board,
                self.boards,
                r.needed,
                r.held,
                r.needed - r.held,
                csv_field(&r.feeders.join(" ")),
                match r.package_row {
                    Some(true) => "yes",
                    Some(false) => "no",
                    None => "",
                },
                r.feed.name()
            ));
        }
        out
    }
}

fn key(value: &str, package: &str) -> (String, String) {
    (normalize_value(value), package.trim().to_lowercase())
}

/// Sets the lines of an order against the feeders and, when there is one, the table of packages.
pub fn check(lines: &[OrderLine], feeders: &[FeederSpec], catalog: Option<&Catalog>) -> Report {
    struct Kind {
        left: usize,
        on: Vec<String>,
        off: Vec<String>,
    }
    let mut kinds: BTreeMap<(String, String), Kind> = BTreeMap::new();
    for f in feeders {
        let kind = kinds
            .entry(key(&f.base.value, &f.base.package))
            .or_insert_with(|| Kind {
                left: 0,
                on: Vec::new(),
                off: Vec::new(),
            });
        if f.enabled {
            kind.left += f.base.count as usize;
            kind.on.push(f.base.id.clone());
        } else {
            kind.off.push(f.base.id.clone());
        }
    }
    let wanted: Vec<(String, String)> = lines.iter().map(|l| key(&l.value, &l.package)).collect();
    let mut report = Report {
        boards: lines.first().map_or(0, |l| l.boards),
        ..Report::default()
    };
    for (l, k) in lines.iter().zip(&wanted) {
        let (held, on, off) = match kinds.get_mut(k) {
            Some(kind) => {
                let take = kind.left.min(l.total);
                kind.left -= take;
                (take, kind.on.clone(), kind.off.clone())
            }
            None => (0, Vec::new(), Vec::new()),
        };
        let feed = if on.is_empty() {
            Feed::Missing
        } else if held < l.total {
            Feed::Short
        } else {
            Feed::Covered
        };
        report.rows.push(Row {
            value: l.value.clone(),
            package: l.package.clone(),
            part_number: l.part_number.clone(),
            per_board: l.per_board,
            needed: l.total,
            held,
            feeders: on,
            off,
            feed,
            package_row: catalog
                .map(|c| !l.package.trim().is_empty() && c.package(&l.package).is_some()),
        });
    }
    for f in feeders.iter().filter(|f| f.enabled) {
        if !wanted.contains(&key(&f.base.value, &f.base.package)) {
            report.unused.push(f.base.id.clone());
        }
    }
    report
}

/// A line of the bill whose parts have a direction (a diode, an LED, a chip with a mark for its first pin) and what the settings say of the turn of its package.
#[derive(Debug, Clone, PartialEq)]
pub struct Direction {
    pub value: String,
    pub package: String,
    /// The references of the line that have a direction.
    pub references: Vec<String>,
    /// The angle that the first rule of `rotation` that matches the package adds; none when no rule matches it.
    pub rotation_deg: Option<f64>,
}

impl Direction {
    /// A line with a direction whose package no rule of rotation names: the angle of its parts is the one the table of positions gives.
    pub fn without_rule(&self) -> bool {
        self.rotation_deg.is_none()
    }
}

/// The lines of the bill that have a direction, in the order of the bill. A part has a direction when its reference or its package matches the lists `polarity_refs` and
/// `polarity_packages` of the settings (as `polarity-sheet` takes it); the turn of a package is the offset of the first rule `rotation` that matches it. Nothing is decided here.
pub fn directions(
    lines: &[OrderLine],
    polarity_refs: &[String],
    polarity_packages: &[String],
    rotation_rules: &[(String, f64)],
) -> Vec<Direction> {
    lines
        .iter()
        .filter_map(|l| {
            let references: Vec<String> = l
                .references
                .iter()
                .filter(|r| has_direction(r, &l.package, polarity_refs, polarity_packages))
                .cloned()
                .collect();
            if references.is_empty() {
                return None;
            }
            let package = l.package.trim();
            let rotation_deg = rotation_rules
                .iter()
                .find(|(pattern, _)| glob_match(pattern.trim(), package))
                .map(|(_, deg)| *deg);
            Some(Direction {
                value: l.value.clone(),
                package: l.package.clone(),
                references,
                rotation_deg,
            })
        })
        .collect()
}

/// One sentence for each line with a direction whose package no rule of rotation names.
pub fn directions_text(found: &[Direction]) -> String {
    let mut out = String::new();
    for d in found.iter().filter(|d| d.without_rule()) {
        out.push_str(&format!(
            "{} {}: has a direction ({}) and no rule of rotation names its package\n",
            d.value.trim(),
            d.package.trim(),
            d.references.join(", ")
        ));
    }
    out
}
