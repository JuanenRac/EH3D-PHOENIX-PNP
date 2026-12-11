// =============================================================================
// EH3D-PHOENIX-PNP - src/reelcode.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// EH3D-PHOENIX-PNP - the code on a reel.
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D). GPL-3.0-or-later.
//! What is written in the code of a reel label once a decoder has read it: the text is cut into its fields by the identifiers of the label standard that distributors use (`P` the part
//! of the customer, `1P` the part of the maker, `30P` the part of the seller, `Q` the quantity, `1T` the lot, `10D` or `9D` the date code, `4L` the country), or, when the text is only a
//! part number, taken as the part. Text and arithmetic only: no picture is decoded here, and the text is data from the outside, so its size, its characters and its numbers are limited.

/// The most bytes of text that are read from a code.
pub const MAX_CODE_BYTES: usize = 2048;
/// The most fields that are read from a code.
pub const MAX_FIELDS: usize = 40;
/// The greatest quantity that is believed.
pub const MAX_QUANTITY: u32 = 10_000_000;

/// What a code of a reel says. A field the code does not have is `None`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ReelCode {
    /// The part number of the maker (`1P`).
    pub maker_part: Option<String>,
    /// The part number of the customer (`P`).
    pub customer_part: Option<String>,
    /// The part number of the seller (`30P`).
    pub seller_part: Option<String>,
    pub quantity: Option<u32>,
    pub lot: Option<String>,
    pub date_code: Option<String>,
    pub country: Option<String>,
    /// Whether the text had the header of the standard (`[)>` and the format) and not only a part number.
    pub structured: bool,
}

fn clean(value: &str) -> Option<String> {
    let v = value.trim();
    if v.is_empty() || v.chars().any(char::is_control) {
        None
    } else {
        Some(v.to_string())
    }
}

/// Reads the text of a code. A text that is empty, too long, or has a quantity that is not a number from 1 to `MAX_QUANTITY` is refused with the reason.
pub fn parse(text: &str) -> Result<ReelCode, String> {
    if text.trim().is_empty() {
        return Err("the code is empty".into());
    }
    if text.len() > MAX_CODE_BYTES {
        return Err(format!(
            "the code has {} bytes, more than the {MAX_CODE_BYTES} allowed",
            text.len()
        ));
    }
    let body = text.trim();
    let mut out = ReelCode::default();
    let Some(rest) = body.strip_prefix("[)>") else {
        // not the form of the standard: a part number (a code with a space or a control character is not one)
        match clean(body).filter(|b| !b.contains(char::is_whitespace)) {
            Some(part) => {
                out.maker_part = Some(part);
                return Ok(out);
            }
            None => return Err("the code is not a part number and has no header".into()),
        }
    };
    out.structured = true;
    let mut fields = 0usize;
    // the groups are told apart by the group separator (or the record separator); the first group is the format (`06` or `05`) and the next ones are the fields
    for group in rest.split(['\u{1d}', '\u{1e}', '\u{4}', '\n', '\r']) {
        let group = group.trim();
        if group.is_empty() || group == "06" || group == "05" || group == "01" {
            continue;
        }
        fields += 1;
        if fields > MAX_FIELDS {
            return Err(format!("the code has more than {MAX_FIELDS} fields"));
        }
        // the longest identifier first, so that `1P` is not read as `P`
        if let Some(v) = group.strip_prefix("30P") {
            out.seller_part = clean(v);
        } else if let Some(v) = group.strip_prefix("1P") {
            out.maker_part = clean(v);
        } else if let Some(v) = group.strip_prefix("1T") {
            out.lot = clean(v);
        } else if let Some(v) = group
            .strip_prefix("10D")
            .or_else(|| group.strip_prefix("9D"))
        {
            out.date_code = clean(v);
        } else if let Some(v) = group.strip_prefix("4L") {
            out.country = clean(v);
        } else if let Some(v) = group.strip_prefix('Q') {
            let n: u32 = v
                .trim()
                .parse()
                .map_err(|_| format!("the quantity '{}' is not a whole number", v.trim()))?;
            if n == 0 || n > MAX_QUANTITY {
                return Err(format!("the quantity {n} is not from 1 to {MAX_QUANTITY}"));
            }
            out.quantity = Some(n);
        } else if let Some(v) = group.strip_prefix('P') {
            out.customer_part = clean(v);
        }
    }
    if out.maker_part.is_none() && out.customer_part.is_none() && out.seller_part.is_none() {
        return Err("the code names no part".into());
    }
    Ok(out)
}

impl ReelCode {
    /// Whether the code names the part `wanted` (the number of the maker, of the customer or of the seller, with no regard to case).
    pub fn is_part(&self, wanted: &str) -> bool {
        let wanted = wanted.trim();
        if wanted.is_empty() {
            return false;
        }
        [&self.maker_part, &self.customer_part, &self.seller_part]
            .into_iter()
            .flatten()
            .any(|p| p.eq_ignore_ascii_case(wanted))
    }
}
