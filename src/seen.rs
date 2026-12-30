// =============================================================================
// EH3D-PHOENIX-PNP - src/seen.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! What a camera has seen of the feeders, given to a job: where to pick from each feeder, learned from earlier readings (`place-learn --feeders`). Every command that plans a job reads it in
//! the same way, so that the plan, the lines of the driver and their fingerprint pick at the same places. It is a correction of this program: the server keeps its own calibration of its
//! feeders, and its hash does not know this one. `evidence = simulator`.

use crate::config::MachineConfig;
use crate::error::Lang;
use crate::feeding::FeederSpec;
use crate::learn::{apply_allowed, Learned};

/// What was seen of the feeders.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Seen {
    /// How far the pick of a feeder moves: the name of the feeder and the millimetres in X and Y, already held within the cap.
    pub offsets: Vec<(String, f64, f64)>,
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

    /// Moves the pick place of each feeder that has an offset (the names are read without case). The part was seen that far from the nozzle, so the pick goes there.
    pub fn move_picks(&self, feeders: &mut [FeederSpec]) {
        for (id, dx, dy) in &self.offsets {
            for f in feeders
                .iter_mut()
                .filter(|f| f.base.id.eq_ignore_ascii_case(id))
            {
                f.base.x += dx;
                f.base.y += dy;
            }
        }
    }
}
