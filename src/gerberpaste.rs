// =============================================================================
// EH3D-PHOENIX-PNP - src/gerberpaste.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// EH3D-PHOENIX-PNP - the openings of the paste layer of a Gerber file.
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D). GPL-3.0-or-later.
//! Reads the openings that a paste layer (RS-274X and its X2 attributes, the Gerber format of the public specification) holds: the format of the numbers (`FS`), the unit (`MO`), the
//! definitions of the apertures (`AD`: circle, rectangle and obround, and the `RoundRect` and `RotRect` macros that KiCad writes), the flashes (`D03`), the regions (`G36`/`G37`), step and
//! repeat (`SR`), the turn, mirror and scale of an aperture (`LR`, `LM`, `LS`), the polarity (`LP`) and the component and pin of each opening (`TO.C`, `TO.P`). A flash with a polygon or
//! another macro is counted and left out; drawn lines and arcs outside a region are not openings of pads and are counted and left out too; a flash or a region of clear polarity is not an
//! opening and nothing is cut out of the openings before it; an opening given twice at the same place is kept once. What would move the openings (incremental coordinates, a negative image,
//! an offset, a scale or a mirror of the whole image, an aperture block) is refused with its reason. The text is data from the outside, so its size and the number of openings are limited.
//! It reads and says; it changes nothing.

use crate::error::{Code, PnpError};
use crate::stencil::{area_ratio, Aperture, MAX_APERTURES};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// The most bytes of a Gerber file that are read.
pub const MAX_GERBER_BYTES: usize = 32 * 1024 * 1024;

/// The most points of the outline of one region.
pub const MAX_REGION_POINTS: usize = 20_000;

/// The most points of all the outlines of regions of a file.
const MAX_ALL_REGION_POINTS: usize = 2_000_000;

/// The kind of shape of an opening.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    Circle,
    Rect,
    Obround,
    RoundRect,
    Region,
}

impl Form {
    pub fn name(self) -> &'static str {
        match self {
            Form::Circle => "circle",
            Form::Rect => "rect",
            Form::Obround => "obround",
            Form::RoundRect => "roundrect",
            Form::Region => "region",
        }
    }
}

/// The shape of one opening: its kind, its true area (mm2) and its outline in millimetres around the centre of its box (Y upwards, as in the file).
#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    pub form: Form,
    pub area_mm2: f64,
    pub outline: Arc<Vec<(f64, f64)>>,
}

/// What was read from a paste layer.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct GerberPaste {
    pub apertures: Vec<Aperture>,
    /// The shape of each opening, in the order of `apertures`.
    pub shapes: Vec<Shape>,
    /// The flashes that were left out because their aperture is a polygon or a macro that is not read.
    pub skipped: usize,
    /// The lines and arcs drawn outside a region, which are left out.
    pub drawn: usize,
    /// The flashes and regions of clear polarity, which are left out.
    pub cleared: usize,
    /// The openings given again at the same place with the same size, which are left out.
    pub repeated: usize,
    /// What the file says it is (`TF.FileFunction`), as `Paste,Top`; empty when it does not say.
    pub function: String,
}

fn bad(what: impl Into<String>) -> PnpError {
    PnpError::new(Code::ImportBad, what.into())
}

fn too_many() -> PnpError {
    bad(format!("the layer has more than {MAX_APERTURES} openings"))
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

/// A finite number of the unit of the file that is not too large.
fn number(text: &str) -> Result<f64, PnpError> {
    text.trim()
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && v.abs() < 1.0e6)
        .ok_or_else(|| bad(format!("'{}' is not a number of the file", text.trim())))
}

/// A size of an aperture: a positive number.
fn size(text: &str) -> Result<f64, PnpError> {
    number(text)
        .ok()
        .filter(|v| *v > 0.0)
        .ok_or_else(|| bad(format!("'{}' is not a size of an aperture", text.trim())))
}

fn round6(v: f64) -> f64 {
    (v * 1.0e6).round() / 1.0e6
}

/// An aperture that can be flashed: its kind and, in the unit of the file, a core polygon around the flash point that is grown by a radius (a circle is one point and its radius, an
/// obround two points, a rectangle four with radius 0, a rounded rectangle four with the radius of its corners).
#[derive(Debug, Clone, PartialEq)]
struct Def {
    form: Form,
    core: Vec<(f64, f64)>,
    radius: f64,
}

fn rectangle(w: f64, h: f64) -> Vec<(f64, f64)> {
    let (x, y) = (w / 2.0, h / 2.0);
    vec![(-x, -y), (x, -y), (x, y), (-x, y)]
}

fn obround(w: f64, h: f64) -> Def {
    let radius = w.min(h) / 2.0;
    let (dx, dy) = (w / 2.0 - radius, h / 2.0 - radius);
    let core = if w > h {
        vec![(-dx, 0.0), (dx, 0.0)]
    } else if h > w {
        vec![(0.0, -dy), (0.0, dy)]
    } else {
        vec![(0.0, 0.0)]
    };
    Def {
        form: Form::Obround,
        core,
        radius,
    }
}

/// The area of a polygon (the shoelace).
fn polygon_area(p: &[(f64, f64)]) -> f64 {
    let n = p.len();
    if n < 3 {
        return 0.0;
    }
    let twice: f64 = (0..n)
        .map(|i| p[i].0 * p[(i + 1) % n].1 - p[(i + 1) % n].0 * p[i].1)
        .sum();
    twice.abs() / 2.0
}

/// The length around a polygon; a segment of two points is walked both ways, which is right for the two sides of an obround.
fn perimeter(p: &[(f64, f64)]) -> f64 {
    let n = p.len();
    if n < 2 {
        return 0.0;
    }
    (0..n)
        .map(|i| {
            let (a, b) = (p[i], p[(i + 1) % n]);
            (b.0 - a.0).hypot(b.1 - a.1)
        })
        .sum()
}

/// The convex outline of a set of points (the monotone chain), anticlockwise.
fn hull(mut p: Vec<(f64, f64)>) -> Vec<(f64, f64)> {
    p.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    p.dedup();
    if p.len() < 3 {
        return p;
    }
    let cross = |o: (f64, f64), a: (f64, f64), b: (f64, f64)| {
        (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0)
    };
    let mut out: Vec<(f64, f64)> = Vec::new();
    for pass in 0..2 {
        let start = out.len();
        for i in 0..p.len() {
            let q = if pass == 0 { p[i] } else { p[p.len() - 1 - i] };
            while out.len() >= start + 2 && cross(out[out.len() - 2], out[out.len() - 1], q) <= 0.0
            {
                out.pop();
            }
            out.push(q);
        }
        out.pop();
    }
    out
}

/// The points of the outline of a core grown by a radius.
fn grown(core: &[(f64, f64)], radius: f64) -> Vec<(f64, f64)> {
    if radius <= 0.0 {
        return core.to_vec();
    }
    let mut all = Vec::with_capacity(core.len() * 32);
    for c in core {
        for k in 0..32 {
            let a = f64::from(k) * std::f64::consts::TAU / 32.0;
            all.push((c.0 + radius * a.cos(), c.1 + radius * a.sin()));
        }
    }
    hull(all)
}

fn bounds(p: &[(f64, f64)]) -> (f64, f64, f64, f64) {
    p.iter().fold(
        (f64::MAX, f64::MAX, f64::MIN, f64::MIN),
        |(x0, y0, x1, y1), q| (x0.min(q.0), y0.min(q.1), x1.max(q.0), y1.max(q.1)),
    )
}

/// An opening before it is numbered: the centre of its box and its size in millimetres, its shape and the component and pin it belongs to.
#[derive(Clone)]
struct Found {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    shape: Shape,
    owner: Option<String>,
}

/// A step and repeat block that is open.
struct Repeat {
    nx: u32,
    ny: u32,
    dx: f64,
    dy: f64,
    from: usize,
}

/// What is known while the file is read.
struct Reader {
    decimals: Option<(i32, i32)>,
    unit: Option<f64>,
    defs: HashMap<i64, Option<Def>>,
    macros: HashSet<String>,
    current: Option<i64>,
    x: i64,
    y: i64,
    last_op: i64,
    interpolation: u32,
    single_quadrant: bool,
    clear: bool,
    turn: f64,
    scale: f64,
    mirror: (bool, bool),
    component: Option<String>,
    pin: Option<String>,
    region: Option<Vec<(f64, f64)>>,
    region_points: usize,
    repeat: Option<Repeat>,
    found: Vec<Found>,
    out: GerberPaste,
}

/// A name of a component or a pin from an attribute: trimmed, without control characters, at most 64 characters.
fn name_of(text: &str) -> Option<String> {
    let t: String = text
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(64)
        .collect();
    (!t.is_empty()).then_some(t)
}

impl Reader {
    /// An attribute, written as an extended command or as a `G04 #@!` comment (with the spaces of its names).
    fn attribute(&mut self, cmd: &str) {
        let mut fields = cmd.split(',');
        match fields.next().unwrap_or("") {
            "TF.FileFunction" => {
                self.out.function = fields
                    .filter_map(name_of)
                    .take(4)
                    .collect::<Vec<_>>()
                    .join(",");
            }
            "TO.C" => {
                self.component = fields.next().and_then(name_of);
                self.pin = None;
            }
            "TO.P" => {
                self.component = fields.next().and_then(name_of);
                self.pin = fields.next().and_then(name_of);
            }
            "TD" | "TD.C" | "TD.P" => {
                self.component = None;
                self.pin = None;
            }
            _ => {}
        }
    }

    fn owner(&self) -> Option<String> {
        let c = self.component.as_ref()?;
        Some(match &self.pin {
            Some(p) => format!("{c}.{p}"),
            None => c.clone(),
        })
    }

    /// A command of the extended blocks (`%...%`); any that is not about the openings is left out.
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
        } else if let Some(rest) = cmd.strip_prefix("AM") {
            self.macros.insert(rest.to_string());
        } else if let Some(rest) = cmd.strip_prefix("ADD") {
            self.define(cmd, rest)?;
        } else if let Some(rest) = cmd.strip_prefix("LP") {
            self.clear = match rest {
                "D" => false,
                "C" => true,
                _ => return Err(bad(format!("the polarity '{rest}' is not D or C"))),
            };
        } else if let Some(rest) = cmd.strip_prefix("LR") {
            self.turn = number(rest)?;
        } else if let Some(rest) = cmd.strip_prefix("LS") {
            self.scale = size(rest)?;
        } else if let Some(rest) = cmd.strip_prefix("LM") {
            self.mirror = match rest {
                "N" => (false, false),
                "X" => (true, false),
                "Y" => (false, true),
                "XY" => (true, true),
                _ => return Err(bad(format!("the mirroring '{rest}' is not N, X, Y or XY"))),
            };
        } else if let Some(rest) = cmd.strip_prefix("SR") {
            self.step_repeat(rest)?;
        } else if cmd.starts_with("AB") {
            return Err(bad(
                "aperture blocks (AB) are not read: export the layer without them",
            ));
        } else if cmd.starts_with("IPNEG")
            || (cmd.starts_with("OF") && cmd != "OFA0B0" && cmd != "OFA0.0B0.0")
            || (cmd.starts_with("SF") && cmd != "SFA1B1" && cmd != "SFA1.0B1.0")
            || (cmd.starts_with("MI") && cmd != "MIA0B0")
            || (cmd.starts_with("IR") && cmd != "IR0")
            || (cmd.starts_with("AS") && cmd != "ASAXBY")
        {
            return Err(bad(format!(
                "the image command '{cmd}' would move the openings and is not read"
            )));
        }
        Ok(())
    }

    /// The definition of an aperture (`ADD10C,0.5`).
    fn define(&mut self, cmd: &str, rest: &str) -> Result<(), PnpError> {
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        let code: i64 = digits
            .parse()
            .map_err(|_| bad(format!("the aperture '{cmd}' has no number")))?;
        if code < 10 {
            return Err(bad(format!("the aperture number {code} is under 10")));
        }
        let template = &rest[digits.len()..];
        let (name, params) = template.split_once(',').unwrap_or((template, ""));
        let p: Vec<&str> = params.split('X').collect();
        let def = match name {
            "C" => Some(Def {
                form: Form::Circle,
                core: vec![(0.0, 0.0)],
                radius: size(p[0])? / 2.0,
            }),
            "R" | "O" => {
                if p.len() < 2 {
                    return Err(bad(format!("the aperture '{cmd}' needs two sizes")));
                }
                let (w, h) = (size(p[0])?, size(p[1])?);
                Some(if name == "O" {
                    obround(w, h)
                } else {
                    Def {
                        form: Form::Rect,
                        core: rectangle(w, h),
                        radius: 0.0,
                    }
                })
            }
            // the macros of KiCad: the radius and the four corners of a rounded rectangle, or the sides and the turn of a turned one
            "RoundRect" if self.macros.contains(name) && p.len() >= 9 => {
                let radius = number(p[0])?.max(0.0);
                let mut corners = Vec::with_capacity(4);
                for k in 0..4 {
                    corners.push((number(p[1 + 2 * k])?, number(p[2 + 2 * k])?));
                }
                let core = hull(corners);
                if core.len() < 3 {
                    return Err(bad(format!("the aperture '{cmd}' has no area")));
                }
                Some(Def {
                    form: Form::RoundRect,
                    core,
                    radius,
                })
            }
            "RotRect" if self.macros.contains(name) && p.len() >= 3 => {
                let (w, h) = (size(p[0])?, size(p[1])?);
                let (s, c) = number(p[2])?.to_radians().sin_cos();
                Some(Def {
                    form: Form::Rect,
                    core: rectangle(w, h)
                        .into_iter()
                        .map(|(x, y)| (x * c - y * s, x * s + y * c))
                        .collect(),
                    radius: 0.0,
                })
            }
            _ => None,
        };
        self.defs.insert(code, def);
        Ok(())
    }

    /// `SRX3Y2I5.0J4.0` opens a block that is repeated; `SR` closes it.
    fn step_repeat(&mut self, rest: &str) -> Result<(), PnpError> {
        self.close_repeat()?;
        if rest.is_empty() {
            return Ok(());
        }
        let unit = self
            .unit
            .ok_or_else(|| bad("a step and repeat comes before the unit (MO) of the file"))?;
        let parsed = rest
            .strip_prefix('X')
            .and_then(|t| t.split_once('Y'))
            .and_then(|(nx, t)| t.split_once('I').map(|(ny, t)| (nx, ny, t)))
            .and_then(|(nx, ny, t)| t.split_once('J').map(|(i, j)| (nx, ny, i, j)));
        let (nx, ny, i, j) = parsed.ok_or_else(|| {
            bad(format!(
                "the step and repeat 'SR{rest}' needs X, Y, I and J"
            ))
        })?;
        let count = |t: &str| {
            t.parse::<u32>()
                .ok()
                .filter(|n| (1..=1000).contains(n))
                .ok_or_else(|| bad(format!("'{t}' is not a number of repeats from 1 to 1000")))
        };
        self.repeat = Some(Repeat {
            nx: count(nx)?,
            ny: count(ny)?,
            dx: number(i)? * unit,
            dy: number(j)? * unit,
            from: self.found.len(),
        });
        Ok(())
    }

    /// Makes the copies of the block that is open, if there is one.
    fn close_repeat(&mut self) -> Result<(), PnpError> {
        let Some(r) = self.repeat.take() else {
            return Ok(());
        };
        let block: Vec<Found> = self.found[r.from..].to_vec();
        let copies = (r.nx as usize).saturating_mul(r.ny as usize);
        if block.len().saturating_mul(copies).saturating_add(r.from) > MAX_APERTURES {
            return Err(too_many());
        }
        for i in 0..r.nx {
            for j in 0..r.ny {
                if i == 0 && j == 0 {
                    continue;
                }
                for f in &block {
                    let mut copy = f.clone();
                    copy.x += f64::from(i) * r.dx;
                    copy.y += f64::from(j) * r.dy;
                    // a copy is a pad of another board of the panel
                    copy.owner = f.owner.as_ref().map(|o| format!("{o}@{}-{}", i + 1, j + 1));
                    self.found.push(copy);
                }
            }
        }
        Ok(())
    }

    /// The place in millimetres of whole numbers of the file.
    fn mm(&self, x: i64, y: i64) -> Result<(f64, f64), PnpError> {
        let (Some((dx, dy)), Some(unit)) = (self.decimals, self.unit) else {
            return Err(bad(
                "a flash comes before the format (FS) and the unit (MO) of the file",
            ));
        };
        Ok((
            (x as f64) / 10f64.powi(dx) * unit,
            (y as f64) / 10f64.powi(dy) * unit,
        ))
    }

    /// A command of letters and whole numbers: an aperture to use (`D10`), or a place with a move, a draw or a flash.
    fn place(&mut self, w: &[(char, i64)]) -> Result<(), PnpError> {
        let mut has_place = false;
        let mut op: Option<i64> = None;
        let from = (self.x, self.y);
        let (mut i, mut j) = (0, 0);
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
                'I' => i = *value,
                'J' => j = *value,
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
        match self.last_op {
            1 if self.region.is_some() => self.edge(from, (i, j)),
            1 => {
                self.out.drawn += 1;
                Ok(())
            }
            2 => self.close_contour(),
            3 if self.region.is_some() => Err(bad("a flash is inside a region")),
            3 => self.flash(),
            _ => Ok(()),
        }
    }

    /// A side of the contour of a region, straight or an arc.
    fn edge(&mut self, from: (i64, i64), ij: (i64, i64)) -> Result<(), PnpError> {
        let start = self.mm(from.0, from.1)?;
        let end = self.mm(self.x, self.y)?;
        let mut add = Vec::new();
        if self.interpolation != 1 {
            if self.single_quadrant {
                return Err(bad(
                    "an arc of a region in single quadrant mode (G74) is not read",
                ));
            }
            let off = self.mm(ij.0, ij.1)?;
            let centre = (start.0 + off.0, start.1 + off.1);
            let radius = off.0.hypot(off.1);
            let a0 = (start.1 - centre.1).atan2(start.0 - centre.0);
            let a1 = (end.1 - centre.1).atan2(end.0 - centre.0);
            let ccw = self.interpolation == 3;
            let mut sweep = if ccw { a1 - a0 } else { a0 - a1 };
            sweep = sweep.rem_euclid(std::f64::consts::TAU);
            if sweep < 1.0e-9 {
                sweep = std::f64::consts::TAU;
            }
            let steps = (sweep / (std::f64::consts::PI / 36.0)).ceil().max(1.0) as u32;
            for k in 1..steps {
                let t = sweep * f64::from(k) / f64::from(steps);
                let a = if ccw { a0 + t } else { a0 - t };
                add.push((centre.0 + radius * a.cos(), centre.1 + radius * a.sin()));
            }
        }
        add.push(end);
        let Some(contour) = self.region.as_mut() else {
            return Ok(());
        };
        if contour.is_empty() {
            contour.push(start);
        }
        contour.extend(add);
        if contour.len() > MAX_REGION_POINTS {
            return Err(bad(format!(
                "a region has more than {MAX_REGION_POINTS} points"
            )));
        }
        Ok(())
    }

    /// Ends the contour that is being drawn: it is an opening when it has an area.
    fn close_contour(&mut self) -> Result<(), PnpError> {
        let Some(contour) = self.region.as_mut() else {
            return Ok(());
        };
        let mut points = std::mem::take(contour);
        if points.len() > 1 && points.first() == points.last() {
            points.pop();
        }
        let area = polygon_area(&points);
        if area <= 1.0e-9 {
            return Ok(());
        }
        if self.clear {
            self.out.cleared += 1;
            return Ok(());
        }
        self.region_points += points.len();
        if self.region_points > MAX_ALL_REGION_POINTS {
            return Err(bad("the regions of the file have too many points"));
        }
        let (x0, y0, x1, y1) = bounds(&points);
        let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
        let outline = points.iter().map(|p| (p.0 - cx, p.1 - cy)).collect();
        let owner = self.owner();
        self.push(Found {
            x: cx,
            y: cy,
            w: x1 - x0,
            h: y1 - y0,
            shape: Shape {
                form: Form::Region,
                area_mm2: round6(area),
                outline: Arc::new(outline),
            },
            owner,
        })
    }

    fn push(&mut self, f: Found) -> Result<(), PnpError> {
        if self.found.len() >= MAX_APERTURES {
            return Err(too_many());
        }
        self.found.push(f);
        Ok(())
    }

    /// A flash at the place that was given, with the aperture that is in use.
    fn flash(&mut self) -> Result<(), PnpError> {
        let at = self.mm(self.x, self.y)?;
        let unit = self.unit.unwrap_or(1.0);
        let aperture = self
            .current
            .ok_or_else(|| bad("a flash comes before any aperture was chosen"))?;
        let def = self
            .defs
            .get(&aperture)
            .ok_or_else(|| bad(format!("the aperture D{aperture} was never defined")))?;
        let Some(def) = def else {
            self.out.skipped += 1;
            return Ok(());
        };
        if self.clear {
            self.out.cleared += 1;
            return Ok(());
        }
        // mirror, then turn, then scale and the unit of the file
        let (s, c) = self.turn.to_radians().sin_cos();
        let k = self.scale * unit;
        let (mx, my) = self.mirror;
        let core: Vec<(f64, f64)> = def
            .core
            .iter()
            .map(|&(x, y)| {
                let (x, y) = (if mx { -x } else { x }, if my { -y } else { y });
                ((x * c - y * s) * k, (x * s + y * c) * k)
            })
            .collect();
        let radius = def.radius * k;
        let area = polygon_area(&core)
            + perimeter(&core) * radius
            + std::f64::consts::PI * radius * radius;
        let form = def.form;
        let (x0, y0, x1, y1) = bounds(&core);
        let (x0, y0, x1, y1) = (x0 - radius, y0 - radius, x1 + radius, y1 + radius);
        let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
        let outline = grown(&core, radius)
            .into_iter()
            .map(|p| (p.0 - cx, p.1 - cy))
            .collect();
        let owner = self.owner();
        self.push(Found {
            x: at.0 + cx,
            y: at.1 + cy,
            w: x1 - x0,
            h: y1 - y0,
            shape: Shape {
                form,
                area_mm2: round6(area),
                outline: Arc::new(outline),
            },
            owner,
        })
    }

    /// A command outside the extended blocks: the modes in front of it are applied, then its place.
    fn command(&mut self, cmd: &str) -> Result<(), PnpError> {
        let mut body = cmd;
        while let Some(rest) = body.strip_prefix('G') {
            let digits = rest.chars().take_while(char::is_ascii_digit).count();
            let Ok(mode) = rest[..digits].parse::<u32>() else {
                break;
            };
            match mode {
                1..=3 => self.interpolation = mode,
                36 => self.region = Some(Vec::new()),
                37 => {
                    self.close_contour()?;
                    self.region = None;
                }
                70 => self.unit = self.unit.or(Some(25.4)),
                71 => self.unit = self.unit.or(Some(1.0)),
                74 => self.single_quadrant = true,
                75 => self.single_quadrant = false,
                91 => return Err(bad("incremental coordinates (G91) are not read")),
                _ => {}
            }
            body = &rest[digits..];
        }
        match words(body) {
            Some(w) if !w.is_empty() => self.place(&w),
            _ => Ok(()),
        }
    }

    /// Numbers the openings and leaves out those that are given twice.
    fn finish(mut self, thickness: f64) -> Result<GerberPaste, PnpError> {
        if self.region.is_some() {
            return Err(bad("a region is not closed (G37 is missing)"));
        }
        self.close_repeat()?;
        let mut seen = HashSet::new();
        let mut names: HashMap<String, usize> = HashMap::new();
        for f in std::mem::take(&mut self.found) {
            let micro = |v: f64| (v * 1000.0).round() as i64;
            if !seen.insert((micro(f.x), micro(f.y), micro(f.w), micro(f.h))) {
                self.out.repeated += 1;
                continue;
            }
            let (w, h) = (round6(f.w), round6(f.h));
            let id = match f.owner {
                Some(o) => {
                    let times = names.entry(o.clone()).or_insert(0);
                    *times += 1;
                    if *times == 1 {
                        o
                    } else {
                        format!("{o}#{times}")
                    }
                }
                None => format!("paste{}", self.out.apertures.len() + 1),
            };
            let region = f.shape.form == Form::Region;
            self.out.apertures.push(Aperture {
                id,
                kind: if region { "region" } else { "pad" },
                x: round6(f.x),
                y: round6(f.y),
                w,
                h,
                area_ratio: area_ratio(w, h, thickness),
                reduction: 0.0,
            });
            self.out.shapes.push(f.shape);
        }
        Ok(self.out)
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
        defs: HashMap::new(),
        macros: HashSet::new(),
        current: None,
        x: 0,
        y: 0,
        last_op: 2,
        interpolation: 1,
        single_quadrant: false,
        clear: false,
        turn: 0.0,
        scale: 1.0,
        mirror: (false, false),
        component: None,
        pin: None,
        region: None,
        region_points: 0,
        repeat: None,
        found: Vec::new(),
        out: GerberPaste::default(),
    };
    let clock = crate::parts::ReadClock::start();
    'file: for (n, part) in text.split('%').enumerate() {
        let extended = n % 2 == 1;
        // the body of a macro is made of commands of its own: only its name is kept
        let mut in_macro = false;
        for raw in part.split('*') {
            clock.check()?;
            if in_macro {
                continue;
            }
            // an attribute keeps the spaces of its names
            let trimmed = raw.trim();
            if extended && (trimmed.starts_with("TF.") || trimmed.starts_with("TO.")) {
                r.attribute(trimmed);
                continue;
            }
            if let Some(a) = trimmed.strip_prefix("G04 #@! ") {
                r.attribute(a.trim());
                continue;
            }
            let cmd: String = raw.chars().filter(|c| !c.is_whitespace()).collect();
            if cmd.is_empty() {
                continue;
            }
            if extended {
                if cmd.starts_with("TD") {
                    r.attribute(&cmd);
                    continue;
                }
                in_macro = cmd.starts_with("AM");
                r.extended(&cmd)?;
                continue;
            }
            if cmd.starts_with("G04") {
                continue;
            }
            if cmd == "M02" || cmd == "M00" {
                break 'file;
            }
            r.command(&cmd)?;
        }
    }
    r.finish(thickness_mm)
}
