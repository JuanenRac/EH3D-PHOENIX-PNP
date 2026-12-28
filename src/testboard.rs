// =============================================================================
// EH3D-PHOENIX-PNP - src/testboard.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// EH3D-PHOENIX-PNP - boards made up from a seed, to compare machines and settings.
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D). GPL-3.0-or-later.
//! A table of parts and a table of feeders for a board that does not exist: a grid of 0402 resistors, a mix of passives, LEDs and chips on both sides turned in the four directions, or a dense
//! grid with the parts close together. The same seed gives the same bytes, so two machines, two plans or two settings can be compared on the same board, and the speed of a plan
//! (parts per hour in the simulation) has a board to be measured on. The figures (how many parts, how far apart) are in the settings.

use crate::msg8::num;

/// The most parts of a made-up board.
pub const MAX_PARTS: usize = 5000;

/// The kind of board.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// 0402 resistors on a grid.
    Grid,
    /// Passives, LEDs and chips on both sides, turned in the four directions.
    Mixed,
    /// A grid with the parts half a pitch apart (at least 0.8 mm).
    Dense,
    /// Chips of a fine pitch (LQFP, QFN, SOIC, SOT-23) among small passives, turned in the four directions, at least 12 mm apart.
    Fine,
}

impl Kind {
    pub fn parse(text: &str) -> Option<Kind> {
        match text.trim().to_ascii_lowercase().as_str() {
            "grid" => Some(Kind::Grid),
            "mixed" => Some(Kind::Mixed),
            "dense" => Some(Kind::Dense),
            "fine" => Some(Kind::Fine),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Kind::Grid => "grid",
            Kind::Mixed => "mixed",
            Kind::Dense => "dense",
            Kind::Fine => "fine",
        }
    }
}

/// What to make.
#[derive(Debug, Clone, PartialEq)]
pub struct Spec {
    pub kind: Kind,
    pub seed: u64,
    pub count: usize,
    pub pitch_mm: f64,
}

/// The tables.
#[derive(Debug, Clone, PartialEq)]
pub struct Board {
    pub parts_csv: String,
    pub feeders_csv: String,
    pub parts: usize,
    pub feeders: usize,
    /// The size of the board (mm).
    pub size: (f64, f64),
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

/// The kinds of part a mixed board draws from: value, package and the share of the parts (per thousand).
const MIX: [(&str, &str, usize); 7] = [
    ("10k", "R_0402", 300),
    ("100n", "C_0402", 250),
    ("4k7", "R_0603", 150),
    ("10u", "C_0805", 100),
    ("LED", "LED_0603", 120),
    ("MCU", "QFN-32", 40),
    ("REG", "SOT-23", 40),
];

/// The kinds of part of a board of chips of a fine pitch, with their share (per thousand).
const MIX_FINE: [(&str, &str, usize); 6] = [
    ("MCU48", "LQFP-48", 150),
    ("MCU", "QFN-32", 150),
    ("EEPROM", "SOIC-8", 100),
    ("REG", "SOT-23", 100),
    ("100n", "C_0402", 300),
    ("10k", "R_0402", 200),
];

/// Makes the tables. A count over `MAX_PARTS` or under 1, and a pitch that is not above 0.2 mm, are refused.
pub fn make(spec: &Spec) -> Result<Board, String> {
    if spec.count == 0 || spec.count > MAX_PARTS {
        return Err(format!("the count of parts is from 1 to {MAX_PARTS}"));
    }
    if !spec.pitch_mm.is_finite() || !(0.2..=100.0).contains(&spec.pitch_mm) {
        return Err("the pitch is from 0.2 to 100 mm".into());
    }
    let mut rng = Rng(spec.seed);
    let pitch = match spec.kind {
        Kind::Dense => (spec.pitch_mm / 2.0).max(0.8),
        Kind::Fine => spec.pitch_mm.max(12.0),
        _ => spec.pitch_mm,
    };
    // the places: cells of a grid, taken in an order that the seed shuffles for a mixed board
    let per_side = if spec.kind == Kind::Mixed {
        spec.count.max(2)
    } else {
        spec.count
    };
    let cols = (per_side as f64).sqrt().ceil() as usize;
    let rows = per_side.div_ceil(cols);
    let mut cells: Vec<usize> = (0..cols * rows).collect();
    if spec.kind == Kind::Mixed {
        for i in (1..cells.len()).rev() {
            let j = rng.below(i + 1);
            cells.swap(i, j);
        }
    }
    let origin = 10.0;
    let at = |cell: usize| {
        (
            origin + (cell % cols) as f64 * pitch,
            origin + (cell / cols) as f64 * pitch,
        )
    };
    let mut parts = String::from("ref,val,package,x,y,rot,side\n");
    let mut kinds: Vec<(String, String)> = Vec::new();
    let mut counts: Vec<usize> = Vec::new();
    for (i, cell) in cells.iter().copied().enumerate().take(spec.count) {
        let (value, package, rotation, side) = match spec.kind {
            Kind::Grid | Kind::Dense => ("10k", "R_0402", 0, "top"),
            Kind::Mixed => {
                let mut roll = rng.below(1000);
                let mut pick = MIX[0];
                for m in MIX {
                    if roll < m.2 {
                        pick = m;
                        break;
                    }
                    roll -= m.2;
                }
                let rot = [0, 90, 180, 270][rng.below(4)];
                let side = if rng.below(4) == 0 { "bottom" } else { "top" };
                (pick.0, pick.1, rot, side)
            }
            Kind::Fine => {
                let mut roll = rng.below(1000);
                let mut pick = MIX_FINE[0];
                for m in MIX_FINE {
                    if roll < m.2 {
                        pick = m;
                        break;
                    }
                    roll -= m.2;
                }
                (pick.0, pick.1, [0, 90, 180, 270][rng.below(4)], "top")
            }
        };
        let letter = match package {
            p if p.starts_with("R_") => 'R',
            p if p.starts_with("C_") => 'C',
            p if p.starts_with("LED") => 'D',
            p if p.starts_with("QFN") || p.starts_with("LQFP") || p.starts_with("SOIC") => 'U',
            _ => 'Q',
        };
        let (x, y) = at(cell);
        parts.push_str(&format!(
            "{letter}{},{value},{package},{},{},{rotation},{side}\n",
            i + 1,
            num(x),
            num(y)
        ));
        match kinds.iter().position(|k| k.0 == value && k.1 == package) {
            Some(k) => counts[k] += 1,
            None => {
                kinds.push((value.to_string(), package.to_string()));
                counts.push(1);
            }
        }
    }
    let mut feeders = String::from("id,value,package,x,y,count\n");
    for (n, ((value, package), c)) in kinds.iter().zip(&counts).enumerate() {
        feeders.push_str(&format!(
            "F{},{value},{package},-20,{},{}\n",
            n + 1,
            10 + 10 * n,
            c + 10
        ));
    }
    Ok(Board {
        parts_csv: parts,
        feeders_csv: feeders,
        parts: spec.count,
        feeders: kinds.len(),
        size: (
            origin * 2.0 + cols as f64 * pitch,
            origin * 2.0 + rows as f64 * pitch,
        ),
    })
}

/// The rails of a made-up panel and the gap between its boards (mm).
const RAIL_MM: f64 = 5.0;
const GAP_MM: f64 = 3.0;

/// A made-up panel of two designs, each in two variants.
#[derive(Debug, Clone, PartialEq)]
pub struct PanelBoards {
    pub first: Board,
    /// The second design: the same kind from the next seed, with three quarters of the parts.
    pub second: Board,
    /// The feeders that hold the parts of the four units.
    pub feeders_csv: String,
    /// The composition that `panel-compose` reads: the sheet, the rails and four units, each with its variant (`full` or `lite`).
    pub composition: String,
}

fn kinds_of(parts_csv: &str) -> impl Iterator<Item = (&str, &str)> {
    parts_csv.lines().skip(1).filter_map(|line| {
        let mut fields = line.split(',').skip(1);
        Some((fields.next()?, fields.next()?))
    })
}

/// Makes the two designs and the panel that holds two units of each. `first_file` and `second_file` are the names the composition gives the tables of parts, which lie beside it.
pub fn panel(spec: &Spec, first_file: &str, second_file: &str) -> Result<PanelBoards, String> {
    for name in [first_file, second_file] {
        if name.is_empty() || name.contains(['"', '\\', '/']) || name.chars().any(char::is_control)
        {
            return Err(format!(
                "'{name}' is not a name of a file that a panel can hold"
            ));
        }
    }
    let first = make(spec)?;
    let second = make(&Spec {
        seed: spec.seed.wrapping_add(1),
        count: (spec.count * 3 / 4).max(1),
        ..spec.clone()
    })?;
    let mut kinds: Vec<((&str, &str), usize)> = Vec::new();
    // two units of each design
    for kind in kinds_of(&first.parts_csv).chain(kinds_of(&second.parts_csv)) {
        match kinds.iter_mut().find(|k| k.0 == kind) {
            Some(k) => k.1 += 2,
            None => kinds.push((kind, 2)),
        }
    }
    let mut feeders_csv = String::from("id,value,package,x,y,count\n");
    for (n, ((value, package), uses)) in kinds.iter().enumerate() {
        feeders_csv.push_str(&format!(
            "F{},{value},{package},-20,{},{}\n",
            n + 1,
            10 + 10 * n,
            uses + 10
        ));
    }
    let width = 2.0 * RAIL_MM + 3.0 * GAP_MM + 2.0 * first.size.0.max(second.size.0);
    let height = 2.0 * RAIL_MM + 3.0 * GAP_MM + first.size.1 + second.size.1;
    let left = RAIL_MM + GAP_MM;
    let right = left + first.size.0.max(second.size.0) + GAP_MM;
    let top_row = left + first.size.1 + GAP_MM;
    let units: Vec<String> = [
        ("A", "first", left, left, "full"),
        ("B", "first", right, left, "lite"),
        ("C", "second", left, top_row, "full"),
        ("D", "second", right, top_row, "lite"),
    ]
    .iter()
    .map(|(id, board, x, y, variant)| {
        format!(
            "    {{ \"id\": \"{id}\", \"board\": \"{board}\", \"x\": {}, \"y\": {}, \"rotation\": 0, \"variant\": \"{variant}\" }}",
            num(*x),
            num(*y)
        )
    })
    .collect();
    let composition = format!(
        "{{\n  \"schema_version\": 1,\n  \"panel\": {{ \"width\": {}, \"height\": {}, \"rails\": {{ \"left\": {r}, \"right\": {r}, \"top\": {r}, \"bottom\": {r} }} }},\n  \"boards\": {{\n    \"first\": {{ \"file\": \"{first_file}\", \"width\": {}, \"height\": {} }},\n    \"second\": {{ \"file\": \"{second_file}\", \"width\": {}, \"height\": {} }}\n  }},\n  \"units\": [\n{}\n  ]\n}}\n",
        num(width),
        num(height),
        num(first.size.0),
        num(first.size.1),
        num(second.size.0),
        num(second.size.1),
        units.join(",\n"),
        r = num(RAIL_MM)
    );
    Ok(PanelBoards {
        first,
        second,
        feeders_csv,
        composition,
    })
}
