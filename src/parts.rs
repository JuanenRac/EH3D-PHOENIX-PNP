// =============================================================================
// EH3D-PHOENIX-PNP - src/parts.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The position file of a board: KiCad `.pos` (text with columns) or a CSV table from any CAD program. Positions come out in millimetres.

use crate::error::{Code, PnpError};
use std::borrow::Cow;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Top,
    Bottom,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    pub reference: String,
    pub value: String,
    pub package: String,
    pub x: f64,
    pub y: f64,
    /// Degrees, 0 to 360.
    pub rotation: f64,
    pub side: Side,
}

/// A value as it is compared: without regard to case, but for an `M` or `m` right after a figure, which is the prefix mega or milli (`1M` is not `1m`). `meg` says mega in any case.
pub fn value_key(value: &str) -> String {
    let chars: Vec<char> = value.trim().chars().collect();
    let mut out = String::with_capacity(chars.len());
    for (i, &c) in chars.iter().enumerate() {
        let after_figure = i > 0 && chars[i - 1].is_ascii_digit();
        let meg = chars.len() > i + 2
            && chars[i + 1].eq_ignore_ascii_case(&'e')
            && chars[i + 2].eq_ignore_ascii_case(&'g');
        if c == 'M' && after_figure && !meg {
            out.push(c);
        } else {
            out.push(c.to_ascii_lowercase());
        }
    }
    out
}

impl Part {
    /// What a feeder holds: the value (see `value_key`) and the package, without regard to case.
    pub fn key(&self) -> String {
        format!(
            "{}|{}",
            value_key(&self.value),
            self.package.trim().to_ascii_lowercase()
        )
    }
}

/// What a table of parts gives: the parts to mount and the parts the table marks as not to be mounted (do not populate), both in the order of the file.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Parsed {
    pub parts: Vec<Part>,
    pub dnp: Vec<Part>,
}

/// The names of a column that says a part is not to be mounted: a yes in it leaves the part out.
pub(crate) const DNP_NAMES: [&str; 7] = [
    "dnp",
    "do not place",
    "do not populate",
    "do not mount",
    "do_not_place",
    "not fitted",
    "no montar",
];
/// The names of a column that says a part is to be mounted: a no in it leaves the part out.
pub(crate) const FITTED_NAMES: [&str; 6] = [
    "fitted",
    "populate",
    "populated",
    "mount",
    "mounted",
    "montar",
];
const YES_WORDS: [&str; 5] = ["yes", "y", "true", "1", "x"];
const NO_WORDS: [&str; 5] = ["no", "n", "false", "0", "-"];

/// Whether the cell of the column of mounting says the part is mounted. An empty cell says it is; a word that is neither yes nor no is an error with the stable code.
pub(crate) fn is_mounted(
    text: &str,
    fitted_column: bool,
    profile: &Profile,
) -> Result<bool, String> {
    let t = text.trim().to_ascii_lowercase();
    if t.is_empty() {
        return Ok(true);
    }
    let yes = YES_WORDS.contains(&t.as_str()) || profile.extra_yes.contains(&t);
    let no = NO_WORDS.contains(&t.as_str()) || profile.extra_no.contains(&t);
    match (yes, no) {
        (true, false) => Ok(fitted_column),
        (false, true) => Ok(!fitted_column),
        _ => Err(format!("'{text}' is not yes or no")),
    }
}

/// Whether a row is to be mounted by both columns a table may have, the one of "do not mount" and the one of "mount": an empty cell says nothing, one column that says no leaves the part
/// out, and two columns that say the contrary are refused.
pub(crate) fn mounted_by(
    dnp: Option<&str>,
    fitted: Option<&str>,
    profile: &Profile,
) -> Result<bool, String> {
    let said = |cell: Option<&str>, fitted_column: bool| -> Result<Option<bool>, String> {
        match cell {
            Some(t) if !t.trim().is_empty() => is_mounted(t, fitted_column, profile).map(Some),
            _ => Ok(None),
        }
    };
    match (said(dnp, false)?, said(fitted, true)?) {
        (Some(a), Some(b)) if a != b => Err(
            "the column of not mounting and the column of mounting say the contrary".to_string(),
        ),
        (Some(a), _) | (None, Some(a)) => Ok(a),
        (None, None) => Ok(true),
    }
}

pub const MAX_PARTS: usize = 50_000;

/// The longest the reading of one table or one file may take, in milliseconds, until the configuration says another (`read_max_ms`).
pub const READ_MAX_MS_DEFAULT: u64 = 10_000;

thread_local! {
    /// The time limit of a reading that the last configuration read on this thread gave (`read_max_ms`).
    static READ_MAX_MS: std::cell::Cell<u64> = const { std::cell::Cell::new(READ_MAX_MS_DEFAULT) };
}

/// Sets the time limit of the readings of this thread; the configuration calls it when it is read.
pub fn set_read_max_ms(ms: u64) {
    READ_MAX_MS.with(|m| m.set(ms));
}

/// The time one reading has spent: it begins when the reader begins and is asked at every row, so that a table that takes longer than `read_max_ms` stops with `PHOENIX-PNP-073`
/// (`Code::TooSlow`) instead of holding the program.
#[derive(Debug, Clone, Copy)]
pub struct ReadClock {
    started: std::time::Instant,
    max_ms: u64,
}

impl ReadClock {
    /// A clock that begins now, with the limit of this thread.
    pub fn start() -> ReadClock {
        ReadClock::with_limit(READ_MAX_MS.with(std::cell::Cell::get))
    }

    /// A clock that begins now with a limit of its own.
    pub fn with_limit(max_ms: u64) -> ReadClock {
        ReadClock {
            started: std::time::Instant::now(),
            max_ms,
        }
    }

    /// The error once the time is up.
    pub fn check(&self) -> Result<(), PnpError> {
        if self.started.elapsed().as_millis() > u128::from(self.max_ms) {
            Err(PnpError::new(
                Code::TooSlow,
                format!(
                    "the reading took more than {} ms (read_max_ms)",
                    self.max_ms
                ),
            ))
        } else {
            Ok(())
        }
    }
}
const MAX_COORDINATE: f64 = 10_000.0;

/// A number with an optional unit (`12.5`, `12.5mm`, `492mil`, `0.5in`), in millimetres; a bare number is taken as `bare` millimetres per unit (the unit the column header names).
pub(crate) fn length_with(text: &str, bare: f64) -> Result<f64, String> {
    let t = text.trim().to_ascii_lowercase();
    const UNITS: [(&str, f64); 7] = [
        ("mm", 1.0),
        ("mils", 0.0254),
        ("mil", 0.0254),
        ("thou", 0.0254),
        ("inches", 25.4),
        ("inch", 25.4),
        ("in", 25.4),
    ];
    let (num, factor) = UNITS
        .iter()
        .find_map(|(word, factor)| t.strip_suffix(word).map(|n| (n, *factor)))
        .unwrap_or((t.as_str(), bare));
    let v: f64 = num
        .trim()
        .parse()
        .map_err(|_| format!("'{text}' is not a length"))?;
    if !v.is_finite() || (v * factor).abs() > MAX_COORDINATE {
        return Err(format!(
            "'{text}' is not a position on a board (beyond {MAX_COORDINATE} mm)"
        ));
    }
    Ok(v * factor)
}

fn side_of(text: &str) -> Result<Side, String> {
    match text.trim().to_ascii_lowercase().as_str() {
        "top" | "t" | "front" | "f" | "f.cu" | "toplayer" | "top layer" | "top_layer" => {
            Ok(Side::Top)
        }
        "bottom" | "bot" | "b" | "back" | "b.cu" | "bottomlayer" | "bottom layer"
        | "bottom_layer" => Ok(Side::Bottom),
        other => Err(format!("'{other}' is not a side (top or bottom)")),
    }
}

fn angle(text: &str) -> Result<f64, String> {
    let t = text.trim().to_ascii_lowercase();
    let t = t
        .strip_suffix("deg")
        .or_else(|| t.strip_suffix('°'))
        .unwrap_or(&t);
    let v: f64 = t
        .trim()
        .parse()
        .map_err(|_| format!("'{text}' is not an angle"))?;
    if !v.is_finite() {
        return Err(format!("'{text}' is not an angle"));
    }
    Ok(v.rem_euclid(360.0))
}

/// A table of the parts of the bottom side with the angle each rule of the configuration (`bottom_rotation`) gives them, to compare with the angles of the real files: the angle
/// as the file has it (the rule `keep`), the angle `mirror` and `half_turn` make of it, and the one of the rule in use.
pub fn bottom_table(parts: &[Part], current: BottomRotation) -> String {
    let bottom: Vec<&Part> = parts.iter().filter(|p| p.side == Side::Bottom).collect();
    let mut out = format!(
        "{} of {} parts are on the bottom side; the rule in use is {}\n",
        bottom.len(),
        parts.len(),
        current.name()
    );
    if bottom.is_empty() {
        return out;
    }
    out.push_str(&format!(
        "{:<10} {:<12} {:<16} {:>8} {:>8} {:>9} {:>8}\n",
        "reference", "value", "package", "keep", "mirror", "half_turn", "used"
    ));
    for p in bottom {
        out.push_str(&format!(
            "{:<10} {:<12} {:<16} {:>8.2} {:>8.2} {:>9.2} {:>8.2}\n",
            p.reference,
            p.value,
            p.package,
            BottomRotation::Keep.apply(p.rotation),
            BottomRotation::Mirror.apply(p.rotation),
            BottomRotation::HalfTurn.apply(p.rotation),
            current.apply(p.rotation)
        ));
    }
    out
}

/// Whether a text is only numbers: one number (`-5`, `+3.3`, `1e-3`) or several with commas between them (a place, `-3.000,2.000`). A spreadsheet reads these as figures and has nothing
/// to run in them.
fn only_numbers(text: &str) -> bool {
    fn digits(s: &str) -> bool {
        !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
    }
    fn number(s: &str) -> bool {
        let s = s.strip_prefix(['+', '-']).unwrap_or(s);
        let (mantissa, exponent) = match s.split_once(['e', 'E']) {
            Some((m, e)) => (m, Some(e.strip_prefix(['+', '-']).unwrap_or(e))),
            None => (s, None),
        };
        let (whole, part) = mantissa.split_once('.').unwrap_or((mantissa, ""));
        (digits(whole) || (whole.is_empty() && digits(part)))
            && (part.is_empty() || digits(part))
            && exponent.is_none_or(digits)
    }
    text.split(',')
        .enumerate()
        .all(|(i, s)| number(if i == 0 { s } else { s.trim_start_matches(' ') }))
}

/// Whether a spreadsheet could take a text cell for a formula: past any single quotes in front, it starts with `=`, `+`, `-`, `@`, a tab or a return and is more than blank space and
/// more than numbers.
fn starts_like_a_formula(text: &str) -> bool {
    let core = text.trim_start_matches('\'');
    core.starts_with(['=', '+', '-', '@', '\t', '\r'])
        && !core.trim().is_empty()
        && !only_numbers(core.trim_end())
}

/// A text as a cell of an exported table: one that a spreadsheet could take for a formula gets a single quote in front, so that it is shown and not run. Numbers, negative ones too, stay
/// as they are. `formula_unguard` takes the quote off again, whatever the text was.
pub fn formula_guard(text: &str) -> Cow<'_, str> {
    if starts_like_a_formula(text) {
        Cow::Owned(format!("'{text}"))
    } else {
        Cow::Borrowed(text)
    }
}

/// A cell of a table that is read back: the quote that `formula_guard` put in front is taken off; any other text is left as it is.
pub fn formula_unguard(cell: &str) -> &str {
    match cell.strip_prefix('\'') {
        Some(rest) if starts_like_a_formula(rest) => rest,
        _ => cell,
    }
}

/// A text field of a CSV as it is written: guarded against being taken for a formula (see `formula_guard`) and in quotes, with the quotes doubled, when it holds a delimiter, a quote or
/// a line break.
pub fn csv_field(text: &str) -> String {
    let text = formula_guard(text);
    if text.contains([',', ';', '"', '\n', '\r']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.into_owned()
    }
}

/// The text of the bytes of a file, which must be UTF-8: a byte order mark of UTF-8 is taken off (`decode_text_noted` says that it was), and an empty file is an empty text. UTF-16 (with a byte order mark, or
/// found by its NUL bytes), Latin-1 and any other bytes that are not UTF-8 are refused with `PHOENIX-PNP-072` (`Code::NotUtf8`): a file saved in another encoding has to be saved again as
/// UTF-8, so that a value with an omega or a micro sign is never read as something else.
pub fn decode_text(bytes: Vec<u8>) -> Result<String, PnpError> {
    decode_text_noted(bytes).map(|d| d.text)
}

/// A text read from the bytes of a file, and whether a UTF-8 byte order mark was taken off its start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decoded {
    pub text: String,
    pub bom_removed: bool,
}

/// What `decode_text` does, and it says whether the byte order mark of UTF-8 was taken off, so that a command can tell it in its report. The text is the same.
pub fn decode_text_noted(bytes: Vec<u8>) -> Result<Decoded, PnpError> {
    let refuse =
        |why: String| -> Result<Decoded, PnpError> { Err(PnpError::new(Code::NotUtf8, why)) };
    if matches!(bytes.as_slice(), [0xFF, 0xFE, ..] | [0xFE, 0xFF, ..]) {
        return refuse(
            "the file is UTF-16 text (it starts with a byte order mark); save it again as UTF-8"
                .to_string(),
        );
    }
    let stripped = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]);
    let bom_removed = stripped.is_some();
    let body = stripped.unwrap_or(&bytes);
    if let Some(at) = body.iter().position(|&b| b == 0) {
        return refuse(format!(
            "the file has a NUL byte at byte {at}, as UTF-16 text has; save it again as UTF-8"
        ));
    }
    match std::str::from_utf8(body) {
        Ok(text) => Ok(Decoded {
            text: text.to_string(),
            bom_removed,
        }),
        Err(e) => refuse(format!(
            "the file is not UTF-8 (byte {} is not valid, as in Latin-1 text); save it again as UTF-8",
            e.valid_up_to()
        )),
    }
}

/// The delimiter of a table, told by its header row: a tab or a semicolon when the row has more of them than of the others, else a comma. What is between quotes is not counted.
pub fn detect_delimiter(head_line: &str) -> char {
    let (mut commas, mut semis, mut tabs, mut quoted) = (0, 0, 0, false);
    for c in head_line.chars() {
        match c {
            '"' => quoted = !quoted,
            ',' if !quoted => commas += 1,
            ';' if !quoted => semis += 1,
            '\t' if !quoted => tabs += 1,
            _ => {}
        }
    }
    if tabs > commas && tabs > semis {
        '\t'
    } else if semis > commas {
        ';'
    } else {
        ','
    }
}

/// A number written with a decimal comma (`12,5`, `12,5mm`), as spreadsheets of many countries save it, with a point instead. Only for a table whose delimiter is not the comma, and only
/// when there is one comma between two digits and no point; anything else is left as it is.
pub(crate) fn decimal_point(cell: &str, delim: char) -> Cow<'_, str> {
    if delim != ',' && !cell.contains('.') && cell.matches(',').count() == 1 {
        if let Some((left, right)) = cell.split_once(',') {
            if left.ends_with(|c: char| c.is_ascii_digit())
                && right.starts_with(|c: char| c.is_ascii_digit())
            {
                return Cow::Owned(format!("{left}.{right}"));
            }
        }
    }
    Cow::Borrowed(cell)
}

/// `decimal_point` applied to the cells of a row whose column is one of `names` (the header in lower case).
pub(crate) fn decimal_points(row: &mut [String], header: &[String], names: &[&str], delim: char) {
    for (cell, name) in row.iter_mut().zip(header) {
        if names.contains(&name.as_str()) {
            if let Cow::Owned(fixed) = decimal_point(cell, delim) {
                *cell = fixed;
            }
        }
    }
}

/// A field as it was read, ready to be kept.
fn cell_of(raw: &str) -> String {
    formula_unguard(raw.trim()).to_string()
}

/// Whether a line is the `sep=X` hint of a spreadsheet (`X` a comma, a semicolon or a tab).
fn is_separator_hint(line: &str) -> bool {
    let line = line.strip_suffix('\r').unwrap_or(line);
    matches!(
        line.to_ascii_lowercase().as_str(),
        "sep=," | "sep=;" | "sep=\t"
    )
}

/// The records of a table, one reader for the parts and for the feeders: fields split by `delim`, a field in double quotes may hold the delimiter, a doubled quote and a line break,
/// an empty row is left out (also one whose cells are all empty, as a spreadsheet writes below its table), every field is trimmed and the quote that an export put in front of a text that starts like a formula is taken off (see `formula_unguard`). A quote that is opened
/// and never closed is an error.
pub fn read_records(text: &str, delim: char) -> Result<Vec<Vec<String>>, String> {
    read_records_numbered(text, delim)
        .map(|rows| rows.into_iter().map(|(_, record)| record).collect())
        .map_err(|(_, e)| e)
}

/// The records of a table with the number of the line (from 1) on which each one starts.
pub type NumberedRecords = Vec<(usize, Vec<String>)>;

/// The same, with the number of the line (from 1) on which each record starts; the error of a quote that is never closed comes with the line on which the quote was opened.
pub fn read_records_numbered(text: &str, delim: char) -> Result<NumberedRecords, (usize, String)> {
    let mut records: NumberedRecords = Vec::new();
    let mut record: Vec<String> = Vec::new();
    let (mut field, mut quoted) = (String::new(), false);
    let (mut line, mut start) = (1usize, 1usize);
    // the line `sep=;` that a spreadsheet writes first, to say the delimiter, is not a row of the table
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let body = match text.split_once('\n') {
        Some((first, rest)) if is_separator_hint(first) => {
            (line, start) = (2, 2);
            rest
        }
        None if is_separator_hint(text) => "",
        _ => text,
    };
    let mut chars = body.chars().peekable();
    let clock = ReadClock::start();
    while let Some(c) = chars.next() {
        if c == '\n' {
            line += 1;
            clock.check().map_err(|e| (line, e.to_string()))?;
        }
        if quoted {
            if c == '"' && chars.peek() == Some(&'"') {
                field.push('"');
                chars.next();
            } else if c == '"' {
                quoted = false;
            } else {
                field.push(c);
            }
        } else if c == '"' && field.is_empty() {
            quoted = true;
        } else if c == delim {
            record.push(cell_of(&std::mem::take(&mut field)));
        } else if c == '\n' {
            record.push(cell_of(&std::mem::take(&mut field)));
            let row = std::mem::take(&mut record);
            if !row.iter().all(String::is_empty) {
                records.push((start, row));
            }
            start = line;
        } else if c != '\r' {
            field.push(c);
        }
    }
    if quoted {
        return Err((start, "a quote is opened and never closed".into()));
    }
    if !field.is_empty() || !record.is_empty() {
        record.push(cell_of(&field));
        if !record.iter().all(String::is_empty) {
            records.push((start, record));
        }
    }
    Ok(records)
}

/// Where the names of the columns of a CSV come from: the ones every CAD program uses, plus the synonyms that the configuration adds.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Profile {
    pub extra_reference: Vec<String>,
    pub extra_value: Vec<String>,
    pub extra_package: Vec<String>,
    pub extra_x: Vec<String>,
    pub extra_y: Vec<String>,
    pub extra_rotation: Vec<String>,
    pub extra_side: Vec<String>,
    /// More names for the column that says a part is not to be mounted (a yes in it leaves the part out).
    pub extra_dnp: Vec<String>,
    /// More names for the column that says a part is to be mounted (a no in it leaves the part out).
    pub extra_fitted: Vec<String>,
    /// More words that mean yes in those columns.
    pub extra_yes: Vec<String>,
    /// More words that mean no in those columns.
    pub extra_no: Vec<String>,
    /// Which pair of position columns is read when the file has both the centre of the body and the origin of the part.
    pub position: PositionColumns,
    /// What is done with the angle of the parts of the bottom side.
    pub bottom_rotation: BottomRotation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PositionColumns {
    /// The first position column of the file, whatever it is called.
    #[default]
    Any,
    /// The centre of the body (`Mid X`, `Center-X`).
    Center,
    /// The origin of the part (`Ref X`).
    Origin,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BottomRotation {
    /// The angle as the file gives it.
    #[default]
    Keep,
    /// The angle turned to the other direction: 360 minus the angle.
    Mirror,
    /// The angle plus a half turn.
    HalfTurn,
}

impl BottomRotation {
    pub const ALL: [BottomRotation; 3] = [
        BottomRotation::Keep,
        BottomRotation::Mirror,
        BottomRotation::HalfTurn,
    ];

    /// The name the configuration uses.
    pub fn name(self) -> &'static str {
        match self {
            BottomRotation::Keep => "keep",
            BottomRotation::Mirror => "mirror",
            BottomRotation::HalfTurn => "half_turn",
        }
    }

    /// The angle of a part of the bottom side, from 0 to 360, once the rule is applied to the angle the file gives.
    pub fn apply(self, rotation: f64) -> f64 {
        match self {
            BottomRotation::Keep => rotation,
            BottomRotation::Mirror => (360.0 - rotation).rem_euclid(360.0),
            BottomRotation::HalfTurn => (rotation + 180.0).rem_euclid(360.0),
        }
    }
}

pub(crate) fn names_of(base: &[&str], extra: &[String]) -> Vec<String> {
    base.iter()
        .map(|s| s.to_string())
        .chain(extra.iter().map(|s| s.trim().to_ascii_lowercase()))
        .collect()
}

pub(crate) fn position_names(axis: char, mode: PositionColumns, extra: &[String]) -> Vec<String> {
    let a = axis;
    let mut names = vec![
        a.to_string(),
        format!("pos{a}"),
        format!("pos {a}"),
        format!("pos-{a}"),
    ];
    let center = [
        format!("mid {a}"),
        format!("mid{a}"),
        format!("center-{a}"),
        format!("center {a}"),
        format!("center{a}"),
        format!("center-{a}(mm)"),
    ];
    let origin = [format!("ref {a}"), format!("ref{a}"), format!("ref-{a}")];
    match mode {
        PositionColumns::Any => {
            names.extend(center);
            names.extend(origin);
        }
        PositionColumns::Center => names.extend(center),
        PositionColumns::Origin => names.extend(origin),
    }
    names.extend(extra.iter().map(|s| s.trim().to_ascii_lowercase()));
    names
}

pub(crate) fn column(header: &[String], names: &[String]) -> Option<usize> {
    header.iter().position(|h| names_it(names, h.trim()))
}

/// Whether a header cell is one of the names, without regard to case; an underscore in either counts as a space (`Ref_Des`, `pos_x`).
fn names_it(names: &[String], cell: &str) -> bool {
    let cell = cell.to_ascii_lowercase().replace('_', " ");
    names.iter().any(|n| n.replace('_', " ") == cell)
}

/// Like `column`, for a position: a header may name its unit, `PosX(mil)`, `Center-X(in)` or `X [mm]`, and the unit (in millimetres per unit) is returned with the column.
pub(crate) fn column_unit(header: &[String], names: &[String]) -> Option<(usize, f64)> {
    header.iter().enumerate().find_map(|(i, h)| {
        let lc = h.trim().to_ascii_lowercase();
        if names_it(names, &lc) {
            return Some((i, 1.0));
        }
        let (open, close) = if lc.ends_with(')') {
            ('(', ')')
        } else if lc.ends_with(']') {
            ('[', ']')
        } else {
            return None;
        };
        let at = lc.rfind(open)?;
        let unit = lc[at + 1..lc.len() - close.len_utf8()].trim();
        let factor = match unit {
            "mm" => 1.0,
            "mil" | "mils" => 0.0254,
            "in" | "inch" | "inches" => 25.4,
            _ => return None,
        };
        let base = lc[..at].trim();
        names_it(names, base).then_some((i, factor))
    })
}

/// A CSV (comma or semicolon) with a header row. The columns are found by name: designator or ref, value or val, package or footprint, x, y, rotation or rot, side or layer.
pub fn from_csv(text: &str) -> Result<Vec<Part>, String> {
    from_csv_with(text, &Profile::default())
}

/// The same with the synonyms of a profile for the names of the columns, the pair of position columns it prefers and its rule for the angle of the bottom side.
pub fn from_csv_with(text: &str, profile: &Profile) -> Result<Vec<Part>, String> {
    Ok(csv_parsed(text, profile)?.parts)
}

/// The error of a file of positions with its stable code in front; an error that has its code already is left as it is.
fn coded(e: String) -> String {
    if e.starts_with("PHOENIX-PNP-") {
        e
    } else {
        PnpError::new(Code::PartsBad, e).to_string()
    }
}

/// The same, with the parts that a column of mounting (`DNP`, `Do not place`, `Fitted`, `Populate`...) left out told apart from the parts to mount.
fn csv_parsed(text: &str, profile: &Profile) -> Result<Parsed, String> {
    csv_rows(text, profile).map_err(coded)
}

/// The most lines a program may write above the header of its position file.
const MAX_PREAMBLE_LINES: usize = 30;

/// Where the header of the positions is when a program writes some lines above it (the title, the date, the variant, the units, a ruler): the number of lines to leave out and the
/// millimetres of one unit of a bare number when a line says `Units used: mil`. A header in the first line, or none in the first lines, leaves nothing out.
pub(crate) fn preamble(text: &str, profile: &Profile) -> (usize, Option<f64>) {
    let mut reference = vec![
        "designator",
        "ref",
        "reference",
        "refdes",
        "ref des",
        "ref-des",
        "part ref",
    ]
    .into_iter()
    .map(str::to_string)
    .collect::<Vec<_>>();
    reference.extend(
        profile
            .extra_reference
            .iter()
            .map(|s| s.trim().to_ascii_lowercase()),
    );
    let x = position_names('x', profile.position, &profile.extra_x);
    let mut unit = None;
    for (n, line) in text.lines().take(MAX_PREAMBLE_LINES).enumerate() {
        let lower = line.trim().to_ascii_lowercase();
        if let Some(said) = lower.strip_prefix("units used:") {
            unit = match said.trim() {
                "mm" => Some(1.0),
                "mil" | "mils" => Some(0.0254),
                "in" | "inch" | "inches" => Some(25.4),
                _ => unit,
            };
        }
        let cells = read_records(line, detect_delimiter(line)).unwrap_or_default();
        if let Some(header) = cells.first() {
            if column(header, &reference).is_some() && column_unit(header, &x).is_some() {
                return (n, unit);
            }
        }
    }
    (0, None)
}

fn csv_rows(text: &str, profile: &Profile) -> Result<Parsed, String> {
    let text = text.trim_start_matches('\u{feff}');
    let (skip, said_unit) = preamble(text, profile);
    let text = match skip {
        0 => text,
        n => text.splitn(n + 1, '\n').nth(n).unwrap_or(""),
    };
    let head_line = text
        .lines()
        .find(|l| !l.trim().is_empty() && !l.trim_start().starts_with("//"))
        .ok_or("the file is empty")?;
    let delim = detect_delimiter(head_line);
    // a row whose first field starts with // is a comment
    let mut records = read_records_numbered(text, delim)
        .map_err(|(_, e)| e)?
        .into_iter()
        .map(|(line, r)| (line + skip, r))
        .filter(|(_, r)| !r.first().is_some_and(|f| f.starts_with("//")));
    let (_, header) = records.next().ok_or("the file is empty")?;
    let find = |names: Vec<String>, what: &str| {
        column(&header, &names).ok_or_else(|| format!("the header has no column for the {what}"))
    };
    let (c_ref, c_val, c_pkg) = (
        find(
            names_of(
                &[
                    "designator",
                    "ref",
                    "reference",
                    "refdes",
                    "ref des",
                    "ref-des",
                    "part ref",
                ],
                &profile.extra_reference,
            ),
            "reference",
        )?,
        find(
            names_of(
                &["value", "val", "comment", "part value"],
                &profile.extra_value,
            ),
            "value",
        )?,
        find(
            names_of(
                &["package", "footprint", "pattern", "decal"],
                &profile.extra_package,
            ),
            "package",
        )?,
    );
    let find_unit = |names: Vec<String>, what: &str| {
        column_unit(&header, &names)
            .ok_or_else(|| format!("the header has no column for the {what}"))
    };
    let ((c_x, ux), (c_y, uy)) = (
        find_unit(
            position_names('x', profile.position, &profile.extra_x),
            "x position",
        )?,
        find_unit(
            position_names('y', profile.position, &profile.extra_y),
            "y position",
        )?,
    );
    // the unit of the preamble is that of the columns whose names give none
    let unit_of = |column: usize, factor: f64| {
        let named = header[column].to_ascii_lowercase();
        match said_unit {
            Some(said) if factor == 1.0 && !named.contains("mm") => said,
            _ => factor,
        }
    };
    let (ux, uy) = (unit_of(c_x, ux), unit_of(c_y, uy));
    let c_rot = find(
        names_of(
            &["rotation", "rot", "angle", "orientation"],
            &profile.extra_rotation,
        ),
        "rotation",
    )?;
    let c_side = find(
        names_of(
            &["side", "layer", "tb", "top/bottom", "topbottom"],
            &profile.extra_side,
        ),
        "side",
    )?;
    // the columns of mounting are optional, and both are read when the table has both
    let c_dnp = column(&header, &names_of(&DNP_NAMES, &profile.extra_dnp));
    let c_fitted = column(&header, &names_of(&FITTED_NAMES, &profile.extra_fitted));
    let mut parts = Vec::new();
    let mut mounted: Vec<bool> = Vec::new();
    let clock = ReadClock::start();
    for (line, f) in records {
        if parts.len() >= MAX_PARTS {
            return Err(format!("more than {MAX_PARTS} parts"));
        }
        clock.check().map_err(|e| e.to_string())?;
        let at = |c: usize| {
            f.get(c)
                .map(String::as_str)
                .ok_or_else(|| format!("row {line}: it has {} fields", f.len()))
        };
        let row = |e: String| format!("row {line}: {e}");
        let mut part = Part {
            reference: at(c_ref).map_err(row)?.to_string(),
            value: at(c_val).map_err(row)?.to_string(),
            package: at(c_pkg).map_err(row)?.to_string(),
            x: length_with(&decimal_point(at(c_x).map_err(row)?, delim), ux).map_err(row)?,
            y: length_with(&decimal_point(at(c_y).map_err(row)?, delim), uy).map_err(row)?,
            rotation: angle(&decimal_point(at(c_rot).map_err(row)?, delim)).map_err(row)?,
            side: side_of(at(c_side).map_err(row)?).map_err(row)?,
        };
        if part.side == Side::Bottom {
            part.rotation = profile.bottom_rotation.apply(part.rotation);
        }
        let dnp_cell = c_dnp.map(&at).transpose().map_err(row)?;
        let fitted_cell = c_fitted.map(&at).transpose().map_err(row)?;
        let to_mount = mounted_by(dnp_cell, fitted_cell, profile).map_err(|e| {
            PnpError::new(Code::MountingBad, format!("row {line}: {e}")).to_string()
        })?;
        parts.push(part);
        mounted.push(to_mount);
    }
    check(&parts)?;
    Ok(split_mounted(parts, &mounted))
}

fn split_mounted(parts: Vec<Part>, mounted: &[bool]) -> Parsed {
    let mut out = Parsed::default();
    for (part, &to_mount) in parts.into_iter().zip(mounted) {
        if to_mount {
            out.parts.push(part);
        } else {
            out.dnp.push(part);
        }
    }
    out
}

/// A KiCad `.pos` file: `## Unit = mm` (or `inch`, `mil`) and rows `Ref Val Package PosX PosY Rot Side` separated by spaces; a value with spaces is in double quotes.
pub fn from_kicad_pos(text: &str) -> Result<Vec<Part>, String> {
    let mut factor = 1.0;
    let mut parts = Vec::new();
    let clock = ReadClock::start();
    for (i, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        if let Some(c) = t.strip_prefix('#') {
            let c = c.trim_start_matches('#').trim().to_ascii_lowercase();
            if c.starts_with("unit") {
                if let Some(u) = crate::import::unit_directive(&c, i + 1).map_err(|e| e.detail)? {
                    factor = u.mm_per_unit();
                }
            }
            continue;
        }
        if parts.len() >= MAX_PARTS {
            return Err(format!("more than {MAX_PARTS} parts"));
        }
        clock.check().map_err(|e| e.to_string())?;
        let row = |e: String| format!("line {}: {e}", i + 1);
        let f = crate::import::fields_of(t).map_err(row)?;
        if f.len() != 7 {
            return Err(row(format!(
                "{} fields, not the 7 of a KiCad position row",
                f.len()
            )));
        }
        let k = factor;
        let num = |s: &str| {
            s.parse::<f64>()
                .ok()
                .filter(|v| v.is_finite() && (v * k).abs() <= MAX_COORDINATE)
                .ok_or_else(|| row(format!("'{s}' is not a position")))
        };
        parts.push(Part {
            reference: f[0].clone(),
            value: f[1].clone(),
            package: f[2].clone(),
            x: num(&f[3])? * k,
            y: num(&f[4])? * k,
            rotation: angle(&f[5]).map_err(row)?,
            side: side_of(&f[6]).map_err(row)?,
        });
    }
    check(&parts)?;
    Ok(parts)
}

/// Either kind of file, told apart by its first meaningful line.
pub fn parse(text: &str) -> Result<Vec<Part>, String> {
    parse_with(text, &Profile::default())
}

/// The same, reading a CSV with the names of the columns and the rules of a profile.
pub fn parse_with(text: &str, profile: &Profile) -> Result<Vec<Part>, String> {
    Ok(parse_all(text, profile)?.parts)
}

/// The same, keeping the parts that a column of mounting leaves out in a list of their own (a KiCad `.pos` file has no such column).
pub fn parse_all(text: &str, profile: &Profile) -> Result<Parsed, String> {
    let first = text
        .trim_start_matches('\u{feff}')
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("");
    if first.trim_start().starts_with('#') {
        let mut parts = from_kicad_pos(text).map_err(coded)?;
        for p in parts.iter_mut().filter(|p| p.side == Side::Bottom) {
            p.rotation = profile.bottom_rotation.apply(p.rotation);
        }
        Ok(Parsed {
            parts,
            dnp: Vec::new(),
        })
    } else {
        csv_parsed(text, profile)
    }
}

/// Takes out of `parts` the ones whose reference is in `references` and gives them back, in the order they were in. A reference that no part has is an error with the stable code,
/// so that a typing mistake does not leave a part in the plan.
pub fn take_references(parts: &mut Vec<Part>, references: &[String]) -> Result<Vec<Part>, String> {
    for r in references {
        if !parts.iter().any(|p| p.reference == *r) {
            return Err(PnpError::new(
                Code::MountingBad,
                format!("'{r}' is not the reference of a part"),
            )
            .to_string());
        }
    }
    let (taken, kept): (Vec<Part>, Vec<Part>) = std::mem::take(parts)
        .into_iter()
        .partition(|p| references.contains(&p.reference));
    *parts = kept;
    Ok(taken)
}

fn check(parts: &[Part]) -> Result<(), String> {
    let mut seen: std::collections::HashSet<&str> =
        std::collections::HashSet::with_capacity(parts.len());
    for (i, p) in parts.iter().enumerate() {
        if p.reference.is_empty() || p.reference.chars().any(|c| c.is_control()) {
            return Err(format!(
                "part {}: the reference is empty or has a control character",
                i + 1
            ));
        }
        if !seen.insert(p.reference.as_str()) {
            return Err(format!("the reference {} is used twice", p.reference));
        }
    }
    Ok(())
}
