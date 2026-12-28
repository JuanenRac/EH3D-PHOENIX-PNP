// =============================================================================
// EH3D-PHOENIX-PNP - src/pasteplan.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// EH3D-PHOENIX-PNP - what is done with the openings of a paste layer.
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D). GPL-3.0-or-later.
//! What the command `gerber-paste` and the panel of the window do with the openings that were read: put them in the frame of the machine (mirror for the bottom side, an offset), order
//! them so the path between them is shorter, sum the areas and the paste they take, name the openings whose area ratio is too small, compare the components they belong to with a table of
//! parts, and draw them. It only calculates: nothing moves and no valve opens.

use crate::gerberpaste::{Form, GerberPaste};
use crate::parts::Part;
use std::collections::BTreeSet;

/// The most openings that are ordered by the nearest one (the search looks at every one that is left).
pub const MAX_ORDERED: usize = 20_000;

/// Where the openings go.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Placement {
    /// Mirror the layer left to right, for the bottom side seen from above.
    pub mirror: bool,
    /// Added to every place, in millimetres, after the mirror.
    pub offset: (f64, f64),
}

/// An offset written `x,y` in millimetres, each within a metre.
pub fn parse_offset(text: &str) -> Option<(f64, f64)> {
    let (x, y) = text.split_once(',')?;
    let side = |t: &str| {
        t.trim()
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && v.abs() <= 1000.0)
    };
    Some((side(x)?, side(y)?))
}

/// Puts the openings and their outlines in the frame of the machine.
pub fn place(layer: &mut GerberPaste, to: &Placement) {
    for a in &mut layer.apertures {
        if to.mirror {
            a.x = -a.x;
        }
        a.x += to.offset.0;
        a.y += to.offset.1;
    }
    if to.mirror {
        for s in &mut layer.shapes {
            s.outline = std::sync::Arc::new(s.outline.iter().map(|p| (-p.0, p.1)).collect());
        }
    }
}

/// The length of the path from the zero through the openings in their order, in millimetres.
pub fn path_mm(layer: &GerberPaste) -> f64 {
    let mut at = (0.0, 0.0);
    let mut total = 0.0;
    for a in &layer.apertures {
        total += (a.x - at.0).hypot(a.y - at.1);
        at = (a.x, a.y);
    }
    total
}

/// Orders the openings from the zero, each time the nearest one that is left. The order is kept as it is when there are more than `MAX_ORDERED` (false) or when the order of the layer
/// is already shorter.
pub fn order_nearest(layer: &mut GerberPaste) -> bool {
    let n = layer.apertures.len();
    if n > MAX_ORDERED {
        return false;
    }
    let before = path_mm(layer);
    let mut left: Vec<usize> = (0..n).collect();
    let mut order = Vec::with_capacity(n);
    let mut at = (0.0f64, 0.0f64);
    while !left.is_empty() {
        let far = |i: usize| {
            let a = &layer.apertures[i];
            (a.x - at.0).hypot(a.y - at.1)
        };
        let mut best = 0;
        for k in 1..left.len() {
            if far(left[k]) < far(left[best]) {
                best = k;
            }
        }
        let i = left.swap_remove(best);
        at = (layer.apertures[i].x, layer.apertures[i].y);
        order.push(i);
    }
    let mut sorted = layer.clone();
    sorted.apertures = order.iter().map(|&i| layer.apertures[i].clone()).collect();
    sorted.shapes = order.iter().map(|&i| layer.shapes[i].clone()).collect();
    if path_mm(&sorted) < before {
        *layer = sorted;
    }
    true
}

/// The figures of a layer.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Stats {
    /// How many openings of each shape, in the order circle, rect, obround, roundrect, region, polygon, stroke.
    pub forms: [usize; 7],
    pub area_mm2: f64,
    /// The area times the thickness of the stencil: what the openings hold when they are full.
    pub volume_mm3: f64,
    /// The openings whose area ratio is under the least, with their ratio.
    pub thin: Vec<(String, f64)>,
}

pub fn stats(layer: &GerberPaste, thickness_mm: f64, ratio_min: f64) -> Stats {
    let mut s = Stats::default();
    for (a, shape) in layer.apertures.iter().zip(&layer.shapes) {
        let k = match shape.form {
            Form::Circle => 0,
            Form::Rect => 1,
            Form::Obround => 2,
            Form::RoundRect => 3,
            Form::Region => 4,
            Form::Polygon => 5,
            Form::Stroke => 6,
        };
        s.forms[k] += 1;
        s.area_mm2 += shape.area_mm2;
        if a.area_ratio < ratio_min {
            s.thin.push((a.id.clone(), a.area_ratio));
        }
    }
    s.volume_mm3 = s.area_mm2 * thickness_mm;
    s
}

/// The component an opening belongs to: its name without the pin, the copy and the number; none when the layer did not say.
fn component(id: &str) -> Option<&str> {
    if let Some(number) = id.strip_prefix("paste") {
        if !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
    }
    id.split(['.', '@', '#']).next().filter(|c| !c.is_empty())
}

/// The components of a layer against a table of parts.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Match {
    /// Parts of the table that have no opening.
    pub without_paste: Vec<String>,
    /// Components that have openings and are not in the table.
    pub not_in_table: Vec<String>,
}

/// Compares the components that the layer names with the references of the parts; none when the layer names no component.
pub fn compare(layer: &GerberPaste, parts: &[Part]) -> Option<Match> {
    let pasted: BTreeSet<String> = layer
        .apertures
        .iter()
        .filter_map(|a| component(&a.id))
        .map(str::to_ascii_uppercase)
        .collect();
    if pasted.is_empty() {
        return None;
    }
    let table: BTreeSet<String> = parts
        .iter()
        .map(|p| p.reference.to_ascii_uppercase())
        .collect();
    Some(Match {
        without_paste: table.difference(&pasted).cloned().collect(),
        not_in_table: pasted.difference(&table).cloned().collect(),
    })
}

/// The openings drawn as an SVG picture in millimetres, Y upwards as on the table. Only numbers go into the picture.
pub fn svg(layer: &GerberPaste) -> String {
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for a in &layer.apertures {
        x0 = x0.min(a.x - a.w / 2.0);
        x1 = x1.max(a.x + a.w / 2.0);
        y0 = y0.min(a.y - a.h / 2.0);
        y1 = y1.max(a.y + a.h / 2.0);
    }
    if layer.apertures.is_empty() {
        (x0, y0, x1, y1) = (0.0, 0.0, 1.0, 1.0);
    }
    let (w, h) = (x1 - x0 + 2.0, y1 - y0 + 2.0);
    let mut out = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w:.3} {h:.3}\" width=\"{w:.3}mm\" height=\"{h:.3}mm\">\n<rect width=\"100%\" height=\"100%\" fill=\"#14321e\"/>\n"
    );
    for (a, s) in layer.apertures.iter().zip(&layer.shapes) {
        let points: Vec<String> = s
            .outline
            .iter()
            .map(|p| format!("{:.3},{:.3}", a.x + p.0 - x0 + 1.0, y1 - (a.y + p.1) + 1.0))
            .collect();
        out.push_str(&format!(
            "<polygon points=\"{}\" fill=\"#c8ccd0\"/>\n",
            points.join(" ")
        ));
    }
    out.push_str("</svg>\n");
    out
}
