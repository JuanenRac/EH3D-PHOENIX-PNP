// =============================================================================
// EH3D-PHOENIX-PNP - src/variant.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// EH3D-PHOENIX-PNP - a variant of a board: the same design with other parts fitted.
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D). GPL-3.0-or-later.
//! One design is often built in more than one way: a version with the radio and a version without it, a resistor of another value for another voltage, a part that is not fitted this time.
//! The table of positions and the bill of materials come from the design tool once; the differences of a variant are a few rules that a person writes in a table:
//!
//! ```text
//! action,match,field,value
//! dnp,C10 C11 U3,,
//! fit,R9,,
//! set,R5,value,4k7
//! set,value=100n package=C_0603,package,C_0402
//! ```
//!
//! * `dnp` leaves the parts it matches out of the job (they stay in the list of the parts that are not to be mounted); `fit` brings them back.
//! * `set` gives the parts it matches another `value`, another `package` or (for the bill of materials only) another `part_number`.
//! * `match` is a list of words separated by spaces; a part is matched when any of them matches it. A word is a reference with `*` and `?` (`C1*`, `A/R5` for a unit of a panel), `value=4k7`
//!   (the value, as `10 kΩ` and `10k` are the same) or `package=R_06*` (the package, with `*` and `?`). Case never matters.
//! * The rules are applied one after the other, so a later rule wins over an earlier one; a rule that matches no part is told, because it is usually a mistake in a reference.
//! * A column `variant` is for a panel whose units are not all built the same way: a rule with a variant is only for the parts of the units that the panel file gives that variant
//!   (`"variant": "radio"` in a child of the panel, or in a unit of a composition), whatever the board of the unit is, so one table of rules can fit a design with the radio in one unit and
//!   a design without it in the next. A rule with no variant is for every part, as before. A part that is not in a unit with a variant is never matched by a rule that names one.
//!
//! The variant is the table of parts and (when one is given) the bill of materials after the rules: a reference that is not mounted is taken out of the bill, a line whose parts end up
//! with different values is split in lines, and a quantity that the line declared is the number of its references again. Nothing is written over a file that exists; the rules never move
//! or turn a part.

use crate::bom::{normalize_value, Bom, BomLine};
use crate::error::{Code, PnpError};
use crate::parts::{csv_field, detect_delimiter, read_records_numbered, Parsed, Part, Side};
use crate::rotation::glob_match;
use std::collections::{BTreeMap, HashMap};

/// The most rules of a table.
pub const MAX_RULES: usize = 10_000;
/// The most words in the `match` cell of a rule.
pub const MAX_WORDS: usize = 200;
/// The most characters in the name of a variant.
pub const MAX_VARIANT_CHARS: usize = 64;

fn bad(line: usize, detail: impl Into<String>) -> PnpError {
    PnpError::new(Code::BomBad, format!("line {line}: {}", detail.into()))
}

/// What a rule does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// The parts are not mounted.
    Dnp,
    /// The parts are mounted, also when the table of positions marks them as not to be mounted.
    Fit,
    /// The parts get another value, package or part number.
    Set,
}

/// What a `set` rule changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Value,
    Package,
    /// Only the bill of materials has a part number.
    PartNumber,
}

impl Field {
    fn parse(text: &str) -> Option<Field> {
        match text.trim().to_ascii_lowercase().as_str() {
            "value" => Some(Field::Value),
            "package" => Some(Field::Package),
            "part_number" | "part number" | "mpn" => Some(Field::PartNumber),
            _ => None,
        }
    }
}

/// One rule of a variant.
#[derive(Debug, Clone, PartialEq)]
pub struct Rule {
    /// The line of the table on which the rule is.
    pub line: usize,
    pub action: Action,
    /// The words of the `match` cell.
    pub words: Vec<String>,
    /// For `set`: what it changes (none for the other actions).
    pub field: Option<Field>,
    /// For `set`: the new text.
    pub value: String,
    /// The variant of the units of a panel that the rule is for (none: every part).
    pub variant: Option<String>,
}

/// Reads the table of rules. The header names the columns `action`, `match`, `field` and `value` (the last two are only needed by `set`); every error says the line.
pub fn parse_rules(text: &str) -> Result<Vec<Rule>, PnpError> {
    let text = text.trim_start_matches('\u{feff}');
    let head = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    let records =
        read_records_numbered(text, detect_delimiter(head)).map_err(|(line, e)| bad(line, e))?;
    let mut rows = records.into_iter();
    let (head_line, header) = rows.next().ok_or_else(|| bad(1, "the file is empty"))?;
    let at = |name: &str| {
        header
            .iter()
            .position(|h| h.trim().eq_ignore_ascii_case(name))
    };
    let action_at = at("action").ok_or_else(|| {
        bad(
            head_line,
            "the header has no column 'action' (dnp, fit or set)",
        )
    })?;
    let match_at = at("match").ok_or_else(|| {
        bad(
            head_line,
            "the header has no column 'match' (what the rule is for)",
        )
    })?;
    let (field_at, value_at, variant_at) = (at("field"), at("value"), at("variant"));
    let cell = |row: &[String], at: Option<usize>| -> String {
        at.and_then(|i| row.get(i))
            .map(|c| c.trim().to_string())
            .unwrap_or_default()
    };
    let mut rules: Vec<Rule> = Vec::new();
    for (line, row) in rows {
        if row.iter().all(|c| c.trim().is_empty()) {
            continue;
        }
        if rules.len() >= MAX_RULES {
            return Err(bad(line, format!("more than {MAX_RULES} rules")));
        }
        let action = match cell(&row, Some(action_at)).to_ascii_lowercase().as_str() {
            "dnp" => Action::Dnp,
            "fit" => Action::Fit,
            "set" => Action::Set,
            other => {
                return Err(bad(
                    line,
                    format!("the action '{other}' is not dnp, fit or set"),
                ))
            }
        };
        let words: Vec<String> = cell(&row, Some(match_at))
            .split_whitespace()
            .map(str::to_string)
            .collect();
        if words.is_empty() {
            return Err(bad(line, "the rule matches nothing: 'match' is empty"));
        }
        if words.len() > MAX_WORDS {
            return Err(bad(
                line,
                format!("the rule has more than {MAX_WORDS} words in 'match'"),
            ));
        }
        for w in &words {
            if let Some((key, rest)) = w.split_once('=') {
                let known =
                    key.eq_ignore_ascii_case("value") || key.eq_ignore_ascii_case("package");
                if !known || rest.is_empty() {
                    return Err(bad(
                        line,
                        format!("'{w}' is not a reference, value=... or package=..."),
                    ));
                }
            }
        }
        let (field_text, value) = (cell(&row, field_at), cell(&row, value_at));
        let field = if action == Action::Set {
            let f = Field::parse(&field_text).ok_or_else(|| {
                bad(
                    line,
                    format!("the field '{field_text}' is not value, package or part_number"),
                )
            })?;
            if value.is_empty() {
                return Err(bad(line, "a set rule needs a value"));
            }
            Some(f)
        } else {
            if !field_text.is_empty() || !value.is_empty() {
                return Err(bad(line, "only a set rule has a field and a value"));
            }
            None
        };
        let variant_text = cell(&row, variant_at);
        let variant = if variant_text.is_empty() {
            None
        } else if variant_text.chars().count() > MAX_VARIANT_CHARS
            || variant_text
                .chars()
                .any(|c| c.is_whitespace() || c == '/' || c.is_control())
        {
            return Err(bad(
                line,
                format!("'{variant_text}' is not a name of a variant (no spaces, no '/', up to {MAX_VARIANT_CHARS} characters)"),
            ));
        } else {
            Some(variant_text)
        };
        rules.push(Rule {
            line,
            action,
            words,
            field,
            value,
            variant,
        });
    }
    Ok(rules)
}

fn word_matches(word: &str, part: &Part) -> bool {
    match word.split_once('=') {
        Some((key, rest)) if key.eq_ignore_ascii_case("value") => {
            normalize_value(rest) == normalize_value(&part.value)
        }
        Some((_, rest)) => glob_match(rest, &part.package),
        None => glob_match(word, &part.reference),
    }
}

/// What the rules did.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Report {
    /// Parts that were mounted and are not now.
    pub left_out: usize,
    /// Parts that were not mounted and are now.
    pub brought_in: usize,
    /// Values, packages and part numbers that were set.
    pub set: usize,
    /// The lines of the rules that matched no part.
    pub unmatched: Vec<usize>,
    /// References that were taken out of the bill of materials.
    pub bom_references_gone: usize,
    /// Lines of the bill of materials that were left with no reference.
    pub bom_lines_gone: usize,
}

impl Report {
    /// Rules that matched nothing, which is what a check of the variant says is wrong.
    pub fn problems(&self) -> usize {
        self.unmatched.len()
    }

    /// What the rules did, in words.
    pub fn text(&self) -> String {
        let mut out = format!(
            "{} parts left out, {} brought in, {} fields set; {} references and {} lines taken out of the bill of materials\n",
            self.left_out,
            self.brought_in,
            self.set,
            self.bom_references_gone,
            self.bom_lines_gone
        );
        for line in &self.unmatched {
            out.push_str(&format!("the rule of line {line} matches no part\n"));
        }
        out
    }
}

/// A variant: the parts to mount, the parts that are not, the bill of materials (when one was given) and what the rules did.
#[derive(Debug, Clone, PartialEq)]
pub struct Variant {
    pub parts: Vec<Part>,
    pub dnp: Vec<Part>,
    pub bom: Option<Bom>,
    pub report: Report,
}

#[derive(Debug, Clone, Default)]
struct Over {
    value: Option<String>,
    package: Option<String>,
    part_number: Option<String>,
}

/// Applies the rules, in order, to the parts (the ones to mount first, then the ones that are not to be mounted, each group in its own order) and to the bill of materials.
pub fn apply(parsed: &Parsed, bom: Option<&Bom>, rules: &[Rule]) -> Variant {
    apply_in(parsed, bom, rules, &BTreeMap::new())
}

/// The variant of the unit that a part is in: the unit is what comes before the last `/` of its reference (`B/C` for `B/C/R1`), and `units` gives the variant of each unit
/// (`Panel::unit_variants`). A part of a single board, or of a unit with no variant, has none.
fn variant_of<'a>(part: &Part, units: &'a BTreeMap<String, String>) -> Option<&'a str> {
    let (unit, _) = part.reference.rsplit_once('/')?;
    units.get(unit).map(String::as_str)
}

/// Whether the rule is for the part: a rule with no variant is for every part, and one with a variant only for the parts of the units that have it (the case of the letters does not matter).
fn rule_is_for(rule: &Rule, part: &Part, units: &BTreeMap<String, String>) -> bool {
    match &rule.variant {
        None => true,
        Some(wanted) => {
            variant_of(part, units).is_some_and(|have| have.eq_ignore_ascii_case(wanted))
        }
    }
}

/// `apply` for a panel: `units` gives the variant of each unit by its path (`A`, `B/C`), so that the rules with a `variant` are only for the parts of the units that have it.
pub fn apply_in(
    parsed: &Parsed,
    bom: Option<&Bom>,
    rules: &[Rule],
    units: &BTreeMap<String, String>,
) -> Variant {
    let mut entries: Vec<(Part, bool)> = parsed
        .parts
        .iter()
        .map(|p| (p.clone(), true))
        .chain(parsed.dnp.iter().map(|p| (p.clone(), false)))
        .collect();
    let mut over: HashMap<String, Over> = HashMap::new();
    let mut report = Report::default();
    for rule in rules {
        let mut hit = false;
        for (part, mounted) in &mut entries {
            if !rule.words.iter().any(|w| word_matches(w, part)) || !rule_is_for(rule, part, units)
            {
                continue;
            }
            hit = true;
            match rule.action {
                Action::Dnp => {
                    if *mounted {
                        *mounted = false;
                        report.left_out += 1;
                    }
                }
                Action::Fit => {
                    if !*mounted {
                        *mounted = true;
                        report.brought_in += 1;
                    }
                }
                Action::Set => {
                    let slot = over.entry(part.reference.clone()).or_default();
                    match rule.field {
                        Some(Field::Value) => {
                            part.value = rule.value.clone();
                            slot.value = Some(rule.value.clone());
                        }
                        Some(Field::Package) => {
                            part.package = rule.value.clone();
                            slot.package = Some(rule.value.clone());
                        }
                        Some(Field::PartNumber) => slot.part_number = Some(rule.value.clone()),
                        None => continue,
                    }
                    report.set += 1;
                }
            }
        }
        if !hit {
            report.unmatched.push(rule.line);
        }
    }
    let bom = {
        let state: HashMap<&str, bool> = entries
            .iter()
            .map(|(p, m)| (p.reference.as_str(), *m))
            .collect();
        bom.map(|b| variant_bom(b, &state, &over, &mut report))
    };
    let (mut parts, mut dnp) = (Vec::new(), Vec::new());
    for (p, mounted) in entries {
        if mounted {
            parts.push(p);
        } else {
            dnp.push(p);
        }
    }
    Variant {
        parts,
        dnp,
        bom,
        report,
    }
}

fn variant_bom(
    bom: &Bom,
    state: &HashMap<&str, bool>,
    over: &HashMap<String, Over>,
    report: &mut Report,
) -> Bom {
    let mut lines: Vec<BomLine> = Vec::new();
    for line in &bom.lines {
        let mut groups: Vec<BomLine> = Vec::new();
        for r in &line.references {
            if state.get(r.as_str()) == Some(&false) {
                report.bom_references_gone += 1;
                continue;
            }
            let o = over.get(r);
            let value = o
                .and_then(|o| o.value.clone())
                .unwrap_or_else(|| line.value.clone());
            let package = o
                .and_then(|o| o.package.clone())
                .unwrap_or_else(|| line.package.clone());
            let part_number = o
                .and_then(|o| o.part_number.clone())
                .unwrap_or_else(|| line.part_number.clone());
            match groups
                .iter_mut()
                .find(|g| g.value == value && g.package == package && g.part_number == part_number)
            {
                Some(g) => g.references.push(r.clone()),
                None => groups.push(BomLine {
                    line: line.line,
                    references: vec![r.clone()],
                    value,
                    package,
                    quantity: line.quantity,
                    part_number,
                }),
            }
        }
        if groups.is_empty() {
            report.bom_lines_gone += 1;
        }
        let whole = groups.len() == 1 && groups[0].references == line.references;
        for mut g in groups {
            if !whole {
                g.quantity = g.quantity.map(|_| g.references.len());
            }
            lines.push(g);
        }
    }
    Bom { lines }
}

/// A number with at most four decimals and no trailing zeros.
fn number_text(v: f64) -> String {
    let s = format!("{v:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" || s.is_empty() {
        "0".to_string()
    } else {
        s.to_string()
    }
}

/// The table of parts of the variant as the rest of the program reads it: `ref,val,package,x,y,rot,side,dnp`, the parts to mount first and then the ones that are not (with `yes` in the last column).
pub fn parts_csv(v: &Variant) -> String {
    table_of_parts(&v.parts, &v.dnp)
}

/// `parts_csv` for the two lists of a table of parts.
pub fn table_of_parts(parts: &[Part], dnp: &[Part]) -> String {
    let mut out = String::from("ref,val,package,x,y,rot,side,dnp\n");
    for (list, mark) in [(parts, ""), (dnp, "yes")] {
        for p in list {
            out.push_str(&format!(
                "{},{},{},{},{},{},{},{}\n",
                csv_field(&p.reference),
                csv_field(&p.value),
                csv_field(&p.package),
                number_text(p.x),
                number_text(p.y),
                number_text(p.rotation),
                if p.side == Side::Top { "top" } else { "bottom" },
                mark
            ));
        }
    }
    out
}

/// The bill of materials of the variant as the reader of bills reads it: `Designator,Value,Package,Part Number,Quantity`, the references of a line in one cell.
pub fn bom_csv(bom: &Bom) -> String {
    let mut out = String::from("Designator,Value,Package,Part Number,Quantity\n");
    for l in &bom.lines {
        out.push_str(&format!(
            "{},{},{},{},{}\n",
            csv_field(&l.references.join(", ")),
            csv_field(&l.value),
            csv_field(&l.package),
            csv_field(&l.part_number),
            l.quantity.map_or(String::new(), |q| q.to_string())
        ));
    }
    out
}
