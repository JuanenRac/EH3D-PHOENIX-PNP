// =============================================================================
// EH3D-PHOENIX-PNP - src/catalog.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The tables of parts and packages: the properties of a kind of part (height, depth through the board, pick retries, discard bin, nozzle tip, rank, correction of the origin) and the way
//! they are inherited: what the part says wins over what its package says, and that wins over the defaults of the machine configuration.
//!
//! A part on a board whose kind is in neither table is not an error: it is listed as undefined, so a bill of materials with parts that are not described yet can be read and completed later.

use crate::error::{Code, PnpError};
use crate::parts::{csv_field, detect_delimiter, read_records_numbered, Part};
use crate::parts::decimal_points;
use std::collections::{BTreeMap, HashMap};

pub const MAX_ROWS: usize = 100_000;
const PROP_COLUMNS: [&str; 9] = [
    "height_mm",
    "through_board_mm",
    "pick_retries",
    "bin",
    "nozzle_tip",
    "rank",
    "origin_dx_mm",
    "origin_dy_mm",
    "tape_mm",
];
/// The columns of the size of the body, which a table may have besides the others.
const BODY_COLUMNS: [&str; 2] = ["body_long_mm", "body_short_mm"];

/// The most bytes of a text that is pasted as packages.
pub const MAX_PASTE_BYTES: usize = 65_536;

/// What a part or a package says about itself; an empty cell says nothing and the value is inherited.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PartProps {
    pub height_mm: Option<f64>,
    pub through_board_mm: Option<f64>,
    pub pick_retries: Option<u32>,
    /// 0 is the default bin; from 1 to 4 a bin of the machine.
    pub bin: Option<u8>,
    pub nozzle_tip: Option<String>,
    pub rank: Option<i32>,
    /// The distance from the origin of the footprint in the CAD file to the point where the nozzle must hold the part, for a part at 0 degrees.
    pub origin_dx_mm: Option<f64>,
    pub origin_dy_mm: Option<f64>,
    /// The width of the tape the part comes in, in millimetres.
    pub tape_mm: Option<f64>,
    /// The two sides of the body of the part, in millimetres (the look at the part on the nozzle judges what the camera measures against them); a row gives both or neither.
    pub body_long_mm: Option<f64>,
    pub body_short_mm: Option<f64>,
}

/// The values of every property, whatever its source.
#[derive(Debug, Clone, PartialEq)]
pub struct Resolved {
    pub height_mm: f64,
    pub through_board_mm: f64,
    pub pick_retries: u32,
    pub bin: u8,
    pub nozzle_tip: String,
    pub rank: i32,
    pub origin_dx_mm: f64,
    pub origin_dy_mm: f64,
    pub tape_mm: f64,
}

/// The defaults of the machine configuration: the last link of the chain of inheritance.
pub type Defaults = Resolved;

impl Default for Resolved {
    fn default() -> Self {
        Resolved {
            height_mm: 1.0,
            through_board_mm: 0.0,
            pick_retries: 2,
            bin: 0,
            nozzle_tip: String::new(),
            rank: 0,
            origin_dx_mm: 0.0,
            origin_dy_mm: 0.0,
            tape_mm: 8.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Catalog {
    packages: HashMap<String, PartProps>,
    parts: HashMap<String, PartProps>,
    /// The name of each package as it was written (the keys are in lower case).
    package_names: HashMap<String, String>,
}

fn err(message: String) -> PnpError {
    PnpError::new(Code::CatalogBadRow, message)
}

fn opt_num(cell: &str, lo: f64, hi: f64, name: &str, row: usize) -> Result<Option<f64>, PnpError> {
    if cell.is_empty() {
        return Ok(None);
    }
    let v: f64 = cell
        .parse()
        .map_err(|_| err(format!("row {row}: {name} '{cell}' is not a number")))?;
    if !v.is_finite() || v < lo || v > hi {
        return Err(err(format!(
            "row {row}: {name} {cell} is not from {lo} to {hi}"
        )));
    }
    Ok(Some(v))
}

type Row = (Vec<String>, PartProps);

fn read_table(text: &str, key_cols: &[&str], what: &str) -> Result<Vec<Row>, PnpError> {
    let text = text.trim_start_matches('\u{feff}');
    let head_line = text
        .lines()
        .find(|l| !l.trim().is_empty())
        .ok_or_else(|| err(format!("the table of {what} is empty")))?;
    let delim = detect_delimiter(head_line);
    let mut records = read_records_numbered(text, delim)
        .map_err(|(_, e)| e)
        .map_err(|e| err(format!("{what}: {e}")))?
        .into_iter();
    let header: Vec<String> = records
        .next()
        .ok_or_else(|| err(format!("the table of {what} is empty")))?
        .1
        .iter()
        .map(|h| h.to_ascii_lowercase())
        .collect();
    for (i, h) in header.iter().enumerate() {
        if !key_cols.contains(&h.as_str())
            && !PROP_COLUMNS.contains(&h.as_str())
            && !BODY_COLUMNS.contains(&h.as_str())
        {
            return Err(err(format!("{what}: the column '{h}' is not known")));
        }
        if header[..i].contains(h) {
            return Err(err(format!("{what}: the column '{h}' is written twice")));
        }
    }
    let at = |name: &str| header.iter().position(|h| h == name);
    let mut key_at = Vec::new();
    for k in key_cols {
        key_at.push(at(k).ok_or_else(|| err(format!("{what}: the header has no column '{k}'")))?);
    }
    let mut out: Vec<Row> = Vec::new();
    for (row, mut f) in records {
        decimal_points(
            &mut f,
            &header,
            &[
                "height_mm",
                "through_board_mm",
                "origin_dx_mm",
                "origin_dy_mm",
                "tape_mm",
                "body_long_mm",
                "body_short_mm",
            ],
            delim,
        );
        if out.len() >= MAX_ROWS {
            return Err(PnpError::new(
                Code::CatalogBadRow,
                format!("{what}: more than {MAX_ROWS} rows"),
            ));
        }
        if f.len() != header.len() {
            return Err(err(format!(
                "{what} row {row}: {} fields, not {}",
                f.len(),
                header.len()
            )));
        }
        let cell = |name: &str| at(name).map_or("", |c| f[c].as_str());
        let keys: Vec<String> = key_at.iter().map(|&c| f[c].clone()).collect();
        if keys
            .iter()
            .any(|k| k.is_empty() || k.chars().any(char::is_control))
        {
            return Err(err(format!(
                "{what} row {row}: a name is empty or has a control character"
            )));
        }
        let tip = cell("nozzle_tip");
        if tip.chars().count() > 64 || tip.chars().any(char::is_control) {
            return Err(err(format!(
                "{what} row {row}: the nozzle tip is longer than 64 characters or has a control character"
            )));
        }
        let int = |name: &str, lo: f64, hi: f64| -> Result<Option<f64>, PnpError> {
            let v = opt_num(cell(name), lo, hi, name, row)?;
            if v.is_some_and(|x| x.fract() != 0.0) {
                return Err(err(format!(
                    "{what} row {row}: {name} must be a whole number"
                )));
            }
            Ok(v)
        };
        let props = PartProps {
            height_mm: opt_num(cell("height_mm"), 0.0, 100.0, "height_mm", row)?,
            through_board_mm: opt_num(
                cell("through_board_mm"),
                0.0,
                20.0,
                "through_board_mm",
                row,
            )?,
            pick_retries: int("pick_retries", 0.0, 10.0)?.map(|v| v as u32),
            bin: int("bin", 0.0, 4.0)?.map(|v| v as u8),
            nozzle_tip: (!tip.is_empty()).then(|| tip.to_string()),
            rank: int("rank", -1000.0, 1000.0)?.map(|v| v as i32),
            origin_dx_mm: opt_num(cell("origin_dx_mm"), -50.0, 50.0, "origin_dx_mm", row)?,
            origin_dy_mm: opt_num(cell("origin_dy_mm"), -50.0, 50.0, "origin_dy_mm", row)?,
            tape_mm: opt_num(cell("tape_mm"), 1.0, 100.0, "tape_mm", row)?,
            body_long_mm: opt_num(cell("body_long_mm"), 0.01, 1000.0, "body_long_mm", row)?,
            body_short_mm: opt_num(cell("body_short_mm"), 0.01, 1000.0, "body_short_mm", row)?,
        };
        if props.body_long_mm.is_some() != props.body_short_mm.is_some() {
            return Err(err(format!(
                "{what} row {row}: body_long_mm and body_short_mm are given together or not at all"
            )));
        }
        out.push((keys, props));
    }
    Ok(out)
}

/// The cells of the property columns of a row, in the order of `PROP_COLUMNS`; an empty cell for a property the row does not set.
fn props_cells(p: &PartProps) -> Vec<String> {
    fn cell<T: std::fmt::Display>(v: &Option<T>) -> String {
        v.as_ref().map_or(String::new(), ToString::to_string)
    }
    vec![
        cell(&p.height_mm),
        cell(&p.through_board_mm),
        cell(&p.pick_retries),
        cell(&p.bin),
        csv_field(p.nozzle_tip.as_deref().unwrap_or("")),
        cell(&p.rank),
        cell(&p.origin_dx_mm),
        cell(&p.origin_dy_mm),
        cell(&p.tape_mm),
    ]
}

fn part_key(value: &str, package: &str) -> String {
    format!(
        "{}|{}",
        value.trim().to_ascii_lowercase(),
        package.trim().to_ascii_lowercase()
    )
}

impl Catalog {
    pub fn new() -> Catalog {
        Catalog::default()
    }

    /// Adds a table of packages: the header has `package` and any of the property columns.
    pub fn add_packages(&mut self, text: &str) -> Result<(), PnpError> {
        for (keys, props) in read_table(text, &["package"], "packages")? {
            let key = keys[0].trim().to_ascii_lowercase();
            self.package_names
                .insert(key.clone(), keys[0].trim().to_string());
            if self.packages.insert(key, props).is_some() {
                return Err(PnpError::new(
                    Code::CatalogDuplicate,
                    format!("the package '{}' is defined twice", keys[0]),
                ));
            }
        }
        Ok(())
    }

    /// Adds a table of parts: the header has `value`, `package` and any of the property columns.
    pub fn add_parts(&mut self, text: &str) -> Result<(), PnpError> {
        for (keys, props) in read_table(text, &["value", "package"], "parts")? {
            if self
                .parts
                .insert(part_key(&keys[0], &keys[1]), props)
                .is_some()
            {
                return Err(PnpError::new(
                    Code::CatalogDuplicate,
                    format!("the part '{} / {}' is defined twice", keys[0], keys[1]),
                ));
            }
        }
        Ok(())
    }

    /// What a package says about itself, if it has a row.
    pub fn package(&self, name: &str) -> Option<&PartProps> {
        self.packages.get(&name.trim().to_ascii_lowercase())
    }

    /// Gives a package a row, or replaces its row. The name is kept as it is written.
    pub fn set_package(&mut self, name: &str, props: PartProps) {
        let key = name.trim().to_ascii_lowercase();
        self.package_names
            .insert(key.clone(), name.trim().to_string());
        self.packages.insert(key, props);
    }

    /// Takes the row of a package away; false when it had none.
    pub fn remove_package(&mut self, name: &str) -> bool {
        let key = name.trim().to_ascii_lowercase();
        self.package_names.remove(&key);
        self.packages.remove(&key).is_some()
    }

    /// The names of the packages that have a row, as written, in alphabetical order without regard to case.
    pub fn package_names(&self) -> Vec<String> {
        let mut keys: Vec<&String> = self.packages.keys().collect();
        keys.sort();
        keys.into_iter()
            .map(|k| self.package_names.get(k).unwrap_or(k).clone())
            .collect()
    }

    /// The table of packages as a CSV that `add_packages` reads back. The columns of the size of the body are there only when some package has one.
    pub fn packages_csv(&self) -> String {
        let with_body = self
            .packages
            .values()
            .any(|p| p.body_long_mm.is_some() || p.body_short_mm.is_some());
        let mut head = format!("package,{}", PROP_COLUMNS.join(","));
        if with_body {
            head.push(',');
            head.push_str(&BODY_COLUMNS.join(","));
        }
        let mut out = format!("{head}\n");
        for name in self.package_names() {
            if let Some(p) = self.package(&name) {
                let mut cells = props_cells(p);
                if with_body {
                    cells.push(p.body_long_mm.map_or(String::new(), |v| v.to_string()));
                    cells.push(p.body_short_mm.map_or(String::new(), |v| v.to_string()));
                }
                out.push_str(&format!("{},{}\n", csv_field(&name), cells.join(",")));
            }
        }
        out
    }

    /// A package as text to copy: the table of packages with the row of `name` only, so that `paste_packages` (here or in another project) reads it back. None when it has no row.
    pub fn copy_package(&self, name: &str) -> Option<String> {
        let props = self.package(name)?.clone();
        let shown = self
            .package_names
            .get(&name.trim().to_ascii_lowercase())?
            .clone();
        let mut one = Catalog::new();
        one.set_package(&shown, props);
        Some(one.packages_csv())
    }

    /// Pastes the packages of a text (what `copy_package` gave, or any table of packages) and tells the names it took. A package that already has a row keeps it unless `replace` is true;
    /// a text of more than `MAX_PASTE_BYTES` bytes or with a row that is not valid changes nothing.
    pub fn paste_packages(&mut self, text: &str, replace: bool) -> Result<Vec<String>, PnpError> {
        if text.len() > MAX_PASTE_BYTES {
            return Err(err(format!(
                "the pasted text has {} bytes, more than the {MAX_PASTE_BYTES} allowed",
                text.len()
            )));
        }
        let mut read = Catalog::new();
        read.add_packages(text)?;
        let mut taken = Vec::new();
        for name in read.package_names() {
            if self.package(&name).is_some() && !replace {
                continue;
            }
            if let Some(props) = read.package(&name) {
                self.set_package(&name, props.clone());
                taken.push(name);
            }
        }
        Ok(taken)
    }

    /// The two sides of the body of a package that has them, the long one first, as the table of packages gives them.
    pub fn package_body(&self, name: &str) -> Option<(f64, f64)> {
        let p = self.package(name)?;
        let (a, b) = (p.body_long_mm?, p.body_short_mm?);
        Some((a.max(b), a.min(b)))
    }

    /// The size of the body of a part: the row of the part, else the row of its package, the long side first.
    pub fn body_size(&self, part: &Part) -> Option<(f64, f64)> {
        let own = self.parts.get(&part.key()).and_then(|p| {
            let (a, b) = (p.body_long_mm?, p.body_short_mm?);
            Some((a.max(b), a.min(b)))
        });
        own.or_else(|| self.package_body(&part.package))
    }

    /// The packages that have the size of a body, as written, in alphabetical order, with the long side and the short one.
    pub fn package_bodies(&self) -> Vec<(String, f64, f64)> {
        self.package_names()
            .into_iter()
            .filter_map(|n| self.package_body(&n).map(|(l, s)| (n, l, s)))
            .collect()
    }

    pub fn is_empty(&self) -> bool {
        self.packages.is_empty() && self.parts.is_empty()
    }

    /// Whether the kind of a part is described, by its own row or by the row of its package.
    pub fn is_defined(&self, part: &Part) -> bool {
        self.parts.contains_key(&part.key())
            || self
                .packages
                .contains_key(&part.package.trim().to_ascii_lowercase())
    }

    /// The kinds of part on the board that no table describes, with how many parts there are of each, in alphabetical order.
    pub fn undefined(&self, parts: &[Part]) -> Vec<(String, usize)> {
        let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
        for p in parts.iter().filter(|p| !self.is_defined(p)) {
            *kinds
                .entry(format!("{} / {}", p.value.trim(), p.package.trim()))
                .or_insert(0) += 1;
        }
        kinds.into_iter().collect()
    }

    /// The nozzle tip that the row of the part or the row of its package names, if either does.
    pub fn explicit_tip(&self, part: &Part) -> Option<String> {
        self.parts
            .get(&part.key())
            .and_then(|p| p.nozzle_tip.clone())
            .or_else(|| {
                self.packages
                    .get(&part.package.trim().to_ascii_lowercase())
                    .and_then(|p| p.nozzle_tip.clone())
            })
    }

    /// Every property of a part: its own row, else the row of its package, else the default.
    pub fn resolve(&self, part: &Part, d: &Defaults) -> Resolved {
        let own = self.parts.get(&part.key());
        let pkg = self.packages.get(&part.package.trim().to_ascii_lowercase());
        let tip = own
            .and_then(|p| p.nozzle_tip.clone())
            .or_else(|| pkg.and_then(|p| p.nozzle_tip.clone()));
        Resolved {
            height_mm: own
                .and_then(|p| p.height_mm)
                .or(pkg.and_then(|p| p.height_mm))
                .unwrap_or(d.height_mm),
            through_board_mm: own
                .and_then(|p| p.through_board_mm)
                .or(pkg.and_then(|p| p.through_board_mm))
                .unwrap_or(d.through_board_mm),
            pick_retries: own
                .and_then(|p| p.pick_retries)
                .or(pkg.and_then(|p| p.pick_retries))
                .unwrap_or(d.pick_retries),
            bin: own
                .and_then(|p| p.bin)
                .or(pkg.and_then(|p| p.bin))
                .unwrap_or(d.bin),
            nozzle_tip: tip.unwrap_or_else(|| d.nozzle_tip.clone()),
            rank: own
                .and_then(|p| p.rank)
                .or(pkg.and_then(|p| p.rank))
                .unwrap_or(d.rank),
            origin_dx_mm: own
                .and_then(|p| p.origin_dx_mm)
                .or(pkg.and_then(|p| p.origin_dx_mm))
                .unwrap_or(d.origin_dx_mm),
            origin_dy_mm: own
                .and_then(|p| p.origin_dy_mm)
                .or(pkg.and_then(|p| p.origin_dy_mm))
                .unwrap_or(d.origin_dy_mm),
            tape_mm: own
                .and_then(|p| p.tape_mm)
                .or(pkg.and_then(|p| p.tape_mm))
                .unwrap_or(d.tape_mm),
        }
    }
}
