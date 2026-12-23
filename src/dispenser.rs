// =============================================================================
// EH3D-PHOENIX-PNP - src/dispenser.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// EH3D-PHOENIX-PNP - a generic paste dispenser, simulated.
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D). GPL-3.0-or-later.
//! A generic dispenser of solder paste: a pressure and a time of the pulse, both settings. The time of the pulse of an opening is a fixed part and a part that grows with the area of the
//! opening. Only arithmetic: nothing here opens a valve or moves a machine, and the figures of the settings are placeholders that nobody has measured on a real dispenser
//! (evidence = simulator).

use crate::config::MachineConfig;
use crate::parts::csv_field;
use crate::stencil::Aperture;

/// The settings of the dispenser.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DispenserProfile {
    pub pressure_kpa: f64,
    pub time_ms: f64,
    pub ms_per_mm2: f64,
}

/// One pulse: the opening it fills, its place, the pressure and the time.
#[derive(Debug, Clone, PartialEq)]
pub struct Pulse {
    pub id: String,
    pub x: f64,
    pub y: f64,
    pub pressure_kpa: f64,
    pub time_ms: u64,
}

impl DispenserProfile {
    pub fn from_config(cfg: &MachineConfig) -> DispenserProfile {
        DispenserProfile {
            pressure_kpa: cfg.paste_dispenser_pressure_kpa,
            time_ms: cfg.paste_dispenser_time_ms,
            ms_per_mm2: cfg.paste_dispenser_ms_per_mm2,
        }
    }

    /// The pulses for the openings, in the order of the layer, with the area of each taken as its width times its height.
    pub fn pulses(&self, openings: &[Aperture]) -> Vec<Pulse> {
        openings.iter().map(|a| self.pulse(a, a.w * a.h)).collect()
    }

    /// The pulse of one opening of `area_mm2`: the true area of a round or an oblong opening is smaller than its box.
    pub fn pulse(&self, a: &Aperture, area_mm2: f64) -> Pulse {
        Pulse {
            id: a.id.clone(),
            x: a.x,
            y: a.y,
            pressure_kpa: self.pressure_kpa,
            time_ms: (self.time_ms + self.ms_per_mm2 * area_mm2).round() as u64,
        }
    }
}

/// The time of all the pulses, without the moves between them.
pub fn total_ms(pulses: &[Pulse]) -> u64 {
    pulses.iter().map(|p| p.time_ms).sum()
}

/// The pulses as a table.
pub fn csv(pulses: &[Pulse]) -> String {
    let mut out = String::from("id,x_mm,y_mm,pressure_kpa,time_ms,evidence\n");
    for p in pulses {
        out.push_str(&format!(
            "{},{:.4},{:.4},{},{},simulator\n",
            csv_field(&p.id),
            p.x,
            p.y,
            p.pressure_kpa,
            p.time_ms
        ));
    }
    out
}
