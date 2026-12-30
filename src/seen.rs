// =============================================================================
// EH3D-PHOENIX-PNP - src/seen.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! What a camera has seen of the feeders, given to a job: where to pick from each feeder, learned from earlier readings (`place-learn --feeders`), and the loose parts it found in the
//! bin of a bulk feeder. Every command that plans a job reads it in the same way, so that the plan, the lines of the driver and their fingerprint pick at the same places. It is a
//! correction of this program: the server keeps its own calibration of its feeders, and its hash does not know this one. `evidence = simulator`.

use crate::config::MachineConfig;
use crate::error::{Code, Lang, PnpError};
use crate::feeding::{FeederKind, FeederSpec};
use crate::learn::{apply_allowed, Learned};
use crate::plan::Placement;

/// The header of the file of the loose parts that were seen.
pub const LOOSE_HEADER: &str = "feeder,dx_mm,dy_mm,rot_deg";
/// The most loose parts a file may name.
pub const MAX_LOOSE: usize = 50_000;
/// The farthest a loose part may lie from the pick place of its feeder, in millimetres.
pub const MAX_LOOSE_MM: f64 = 100.0;

/// One loose part that a camera found: how far it lies from the pick place of its feeder and how it is turned (counter-clockwise).
#[derive(Debug, Clone, PartialEq)]
pub struct Loose {
    pub feeder: String,
    pub dx_mm: f64,
    pub dy_mm: f64,
    pub rot_deg: f64,
}

/// What was seen of the feeders.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Seen {
    /// How far the pick of a feeder moves: the name of the feeder and the millimetres in X and Y, already held within the cap.
    pub offsets: Vec<(String, f64, f64)>,
    /// The loose parts, in the order they are to be taken.
    pub loose: Vec<Loose>,
}

impl Seen {
    /// Takes the offsets of the pick from the text of a file that `place-learn --feeders` wrote. It is refused while `place_learn_apply` is off.
    pub fn read_offsets(
        &mut self,
        text: &str,
        cfg: &MachineConfig,
        lang: Lang,
    ) -> Result<(), String> {
        apply_allowed(cfg)?;
        self.offsets = Learned::parse_picks(text)
            .map_err(|e| e.localized(lang))?
            .for_job(cfg.place_learn_cap_mm);
        Ok(())
    }

    /// Takes the loose parts from the text of a CSV `feeder,dx_mm,dy_mm,rot_deg`. A row that is not four values, or a number out of range, is refused with its line.
    pub fn read_loose(&mut self, text: &str) -> Result<(), String> {
        let mut lines = text
            .trim_start_matches('\u{feff}')
            .lines()
            .enumerate()
            .map(|(n, l)| (n + 1, l.trim()))
            .filter(|(_, l)| !l.is_empty() && !l.starts_with('#'));
        if lines.next().map(|(_, l)| l) != Some(LOOSE_HEADER) {
            return Err(format!(
                "the file of loose parts needs the header {LOOSE_HEADER}"
            ));
        }
        let mut out = Vec::new();
        for (n, line) in lines {
            let cells: Vec<&str> = line.split(',').map(str::trim).collect();
            let number = |i: usize, most: f64| -> Option<f64> {
                cells
                    .get(i)?
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite() && v.abs() <= most)
            };
            let row = (
                cells.len() == 4 && !cells[0].is_empty(),
                number(1, MAX_LOOSE_MM),
                number(2, MAX_LOOSE_MM),
                number(3, 360.0),
            );
            let (true, Some(dx_mm), Some(dy_mm), Some(rot_deg)) = row else {
                return Err(format!(
                    "line {n} of the loose parts is not a feeder, two distances within {MAX_LOOSE_MM} mm and a turn within 360 degrees"
                ));
            };
            if out.len() >= MAX_LOOSE {
                return Err(format!("more than {MAX_LOOSE} loose parts"));
            }
            out.push(Loose {
                feeder: cells[0].to_string(),
                dx_mm,
                dy_mm,
                rot_deg,
            });
        }
        self.loose = out;
        Ok(())
    }

    /// Moves the pick place of each feeder that has an offset (the names are read without case): the part was seen that far from the nozzle, so the pick goes there. A bulk feeder with
    /// loose parts holds no more than the camera found, so that the coverage of the board is judged with what can be picked. A loose part of a feeder that is not a bulk feeder of the
    /// table is refused.
    pub fn move_picks(&self, feeders: &mut [FeederSpec]) -> Result<(), String> {
        for (id, dx, dy) in &self.offsets {
            for f in feeders
                .iter_mut()
                .filter(|f| f.base.id.eq_ignore_ascii_case(id))
            {
                f.base.x += dx;
                f.base.y += dy;
            }
        }
        if let Some(stray) = self.loose.iter().find(|l| {
            !feeders
                .iter()
                .any(|f| f.base.id.eq_ignore_ascii_case(&l.feeder) && f.kind == FeederKind::Bulk)
        }) {
            return Err(format!(
                "the loose parts name '{}', which is not a bulk feeder in use",
                stray.feeder
            ));
        }
        for f in feeders.iter_mut() {
            let found = self.of(&f.base.id).count();
            if found > 0 {
                f.base.count = f.base.count.min(u32::try_from(found).unwrap_or(u32::MAX));
            }
        }
        Ok(())
    }

    fn of<'a>(&'a self, id: &'a str) -> impl Iterator<Item = &'a Loose> {
        self.loose
            .iter()
            .filter(move |l| l.feeder.eq_ignore_ascii_case(id))
    }

    /// Sends each pick of a feeder with loose parts to the next part that was seen, in the order the parts are placed, with the nozzle at the angle the part lies at. When the machine
    /// has no axis to turn the nozzle (`can_turn` is false) a part that lies turned is refused.
    pub fn take_loose(
        &self,
        placements: &mut [Placement],
        feeders: &[FeederSpec],
        can_turn: bool,
    ) -> Result<(), PnpError> {
        let mut taken: Vec<(&str, usize)> = Vec::new();
        for p in placements {
            let Some(f) = feeders.iter().find(|f| f.base.id == p.feeder) else {
                continue;
            };
            let n = match taken.iter_mut().find(|(id, _)| *id == f.base.id) {
                Some(t) => {
                    t.1 += 1;
                    t.1 - 1
                }
                None => {
                    taken.push((&f.base.id, 1));
                    0
                }
            };
            let Some(part) = self.of(&f.base.id).nth(n) else {
                continue;
            };
            if !can_turn && part.rot_deg.abs() > 0.01 {
                return Err(PnpError::new(
                    Code::JobRotationBad,
                    format!(
                        "feeder {}: a loose part lies turned and the machine has no axis to turn the nozzle",
                        f.base.id
                    ),
                ));
            }
            p.pick = (f.base.x + part.dx_mm, f.base.y + part.dy_mm);
            p.nozzle_pick_deg = part.rot_deg.rem_euclid(360.0);
        }
        Ok(())
    }
}
