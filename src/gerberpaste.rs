// =============================================================================
// EH3D-PHOENIX-PNP - src/gerberpaste.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// EH3D-PHOENIX-PNP - the openings of the paste layer of a Gerber file.
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D). GPL-3.0-or-later.
//! Reads the openings that a paste layer (RS-274X, the Gerber format of the public specification) holds: the format of the numbers (`FS`), the unit (`MO`), the definitions of the
//! apertures (`AD`: circle, rectangle and obround) and the flashes (`D03`). A flash with a circle, a rectangle or an obround gives an opening with its place and size and the area ratio
//! for the thickness of the stencil that was given; a flash with a polygon or a macro is counted and left out, and the lines, arcs and regions (the drawn parts of the layer) are not
//! openings of pads and are left out too. Only absolute coordinates with the leading zeros left out are read: anything else is refused with its reason. The text is data from the outside, so
//! its size and the number of openings are limited. It reads and says; it changes nothing.

use crate::error::{Code, PnpError};
use crate::stencil::{area_ratio, Aperture, MAX_APERTURES};
use std::collections::HashMap;

/// The most bytes of a Gerber file that are read.
pub const MAX_GERBER_BYTES: usize = 32 * 1024 * 1024;

/// What was read from a paste layer.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct GerberPaste {
    pub apertures: Vec<Aperture>,
    /// The flashes that were left out because their aperture is a polygon or a macro.
    pub skipped: usize,
}

fn bad(what: impl Into<String>) -> PnpError {
    PnpError::new(Code::ImportBad, what.into())
}

/// The numbers of a command that has the form of letters and whole numbers (`X-1500Y200D03`): each letter with its number. None when something else is in it.
fn words(cmd: &str) -> Option<Vec<(char, i64)>> {
    let chars: Vec<char> = cmd.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let letter = chars[i];
        if !letter.is_ascii_uppercase() {
            return None;
        }
        i += 1;
        let start = i;
        if i < chars.len() && (chars[i] == '-' || chars[i] == '+') {
            i += 1;
        }
        let digits_from = i;
        while i < chars.len() && chars[i].is_ascii_digit() {
            i += 1;
        }
        if i == digits_from || i - start > 18 {
            return None;
        }
        let text: String = chars[start..i].iter().collect();
        out.push((letter, text.parse::<i64>().ok()?));
    }
    Some(out)
}

/// A size of an aperture: a positive finite number of the unit of the file.
fn size(text: &str) -> Result<f64, PnpError> {
    text.trim()
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && *v > 0.0 && *v < 1.0e6)
        .ok_or_else(|| bad(format!("'{}' is not a size of an aperture", text.trim())))
}

fn round6(v: f64) -> f64 {
    (v * 1.0e6).round() / 1.0e6
}

/// The shape of an aperture: its width and height, or none for a polygon or a macro.
type Shape = Option<(f64, f64)>;

/// What is known while the file is read.
struct Reader {
    decimals: Option<(i32, i32)>,
    unit: Option<f64>,
    shapes: HashMap<i64, Shape>,
    current: Option<i64>,
    x: i64,
    y: i64,
    last_op: i64,
    thickness: f64,
    out: GerberPaste,
}

impl Reader {
    /// A command of the extended blocks (`%...%`): the format, the unit or the definition of an aperture; any other is left out.
    fn extended(&mut self, cmd: &str) -> Result<(), PnpError> {
        if let Some(rest) = cmd.strip_prefix("FS") {
            let c: Vec<char> = rest.chars().collect();
            let ok = c.len() == 8
                && c[0] == 'L'
                && c[1] == 'A'
                && c[2] == 'X'
                && c[5] == 'Y'
                && c[3].is_ascii_digit()
                && c[4].is_ascii_digit()
                && c[6].is_ascii_digit()
                && c[7].is_ascii_digit();
            if !ok {
                return Err(bad(format!(
                    "the format '{cmd}' is not read: only absolute coordinates with the leading zeros left out (FSLAX..Y..) are"
                )));
            }
            let dx = c[4].to_digit(10).unwrap_or(0) as i32;
            let dy = c[7].to_digit(10).unwrap_or(0) as i32;
            self.decimals = Some((dx, dy));
        } else if let Some(rest) = cmd.strip_prefix("MO") {
            self.unit = match rest {
                "MM" => Some(1.0),
                "IN" => Some(25.4),
                _ => return Err(bad(format!("the unit '{rest}' is not MM or IN"))),
            };
        } else if let Some(rest) = cmd.strip_prefix("ADD") {
            let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            let number: i64 = digits
                .parse()
                .map_err(|_| bad(format!("the aperture '{cmd}' has no number")))?;
            if number < 10 {
                return Err(bad(format!("the aperture number {number} is under 10")));
            }
            let template = &rest[digits.len()..];
            let (name, params) = template.split_once(',').unwrap_or((template, ""));
            let sizes: Vec<&str> = params.split('X').collect();
            let shape: Shape = match name {
                "C" => {
                    let d = size(sizes[0])?;
                    Some((d, d))
                }
                "R" | "O" => {
                    if sizes.len() < 2 {
                        return Err(bad(format!("the aperture '{cmd}' needs two sizes")));
                    }
                    Some((size(sizes[0])?, size(sizes[1])?))
                }
                _ => None,
            };
            self.shapes.insert(number, shape);
        }
        Ok(())
    }

    /// A command of letters and whole numbers: an aperture to use (`D10`), or a place with a move, a draw or a flash.
    fn place(&mut self, w: &[(char, i64)]) -> Result<(), PnpError> {
        let mut has_place = false;
        let mut op: Option<i64> = None;
        for (letter, value) in w {
            match letter {
                'X' => {
                    self.x = *value;
                    has_place = true;
                }
                'Y' => {
                    self.y = *value;
                    has_place = true;
                }
                'D' => op = Some(*value),
                _ => {}
            }
        }
        if let Some(d) = op {
            if d >= 10 {
                if has_place {
                    return Err(bad("a command gives an aperture and a place together"));
                }
                self.current = Some(d);
                return Ok(());
            }
            self.last_op = d;
        } else if !has_place {
            return Ok(());
        }
        if self.last_op != 3 {
            return Ok(());
        }
        self.flash()
    }

    /// A flash at the place that was given, with the aperture that is in use.
    fn flash(&mut self) -> Result<(), PnpError> {
        let (Some((dx, dy)), Some(unit)) = (self.decimals, self.unit) else {
            return Err(bad(
                "a flash comes before the format (FS) and the unit (MO) of the file",
            ));
        };
        let aperture = self
            .current
            .ok_or_else(|| bad("a flash comes before any aperture was chosen"))?;
        let shape = *self
            .shapes
            .get(&aperture)
            .ok_or_else(|| bad(format!("the aperture D{aperture} was never defined")))?;
        let Some((width, height)) = shape else {
            self.out.skipped += 1;
            return Ok(());
        };
        if self.out.apertures.len() >= MAX_APERTURES {
            return Err(bad(format!(
                "the layer has more than {MAX_APERTURES} openings"
            )));
        }
        let at = |v: i64, dec: i32| (v as f64) / 10f64.powi(dec) * unit;
        let (w, h) = (round6(width * unit), round6(height * unit));
        let n = self.out.apertures.len() + 1;
        self.out.apertures.push(Aperture {
            id: format!("paste{n}"),
            kind: "pad",
            x: round6(at(self.x, dx)),
            y: round6(at(self.y, dy)),
            w,
            h,
            area_ratio: area_ratio(w, h, self.thickness),
            reduction: 0.0,
        });
        Ok(())
    }
}

/// Reads the openings of a paste layer; `thickness_mm` is the thickness of the stencil for the area ratio of each opening.
pub fn parse(text: &str, thickness_mm: f64) -> Result<GerberPaste, PnpError> {
    if text.len() > MAX_GERBER_BYTES {
        return Err(bad(format!(
            "the file has {} bytes, more than the {MAX_GERBER_BYTES} allowed",
            text.len()
        )));
    }
    if !thickness_mm.is_finite() || thickness_mm <= 0.0 {
        return Err(bad("the thickness of the stencil is not a positive number"));
    }
    let mut r = Reader {
        decimals: None,
        unit: None,
        shapes: HashMap::new(),
        current: None,
        x: 0,
        y: 0,
        last_op: 2,
        thickness: thickness_mm,
        out: GerberPaste::default(),
    };
    let clock = crate::parts::ReadClock::start();
    'file: for (n, part) in text.split('%').enumerate() {
        let extended = n % 2 == 1;
        for raw in part.split('*') {
            clock.check()?;
            let cmd: String = raw.chars().filter(|c| !c.is_whitespace()).collect();
            if cmd.is_empty() {
                continue;
            }
            if extended {
                r.extended(&cmd)?;
                continue;
            }
            if cmd.starts_with("G04") {
                continue;
            }
            if cmd == "M02" || cmd == "M00" {
                break 'file;
            }
            // a mode (`G01`, `G36`, `G54D10`...) may be written in front of a command: it is taken off, and a mode alone says nothing
            let body = if cmd.starts_with('G') && cmd.len() >= 3 {
                match cmd.get(3..) {
                    Some(b) => b,
                    None => continue,
                }
            } else {
                &cmd[..]
            };
            if body.is_empty() {
                continue;
            }
            if let Some(w) = words(body) {
                r.place(&w)?;
            }
        }
    }
    Ok(r.out)
}
