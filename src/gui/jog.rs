// =============================================================================
// EH3D-PHOENIX-PNP - src/gui/jog.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// EH3D-PHOENIX-PNP - jogging the simulated machine with the keys of the window.
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D). GPL-3.0-or-later.
//! The keys of `jogkeys` on a simulated controller (the example profile of Marlin). Nothing here reaches a real machine. The keys are not armed until a person arms them, the general
//! stop disarms them and nothing moves while it stands, and a move outside the limits of the profile is refused by the driver, never cut.

use crate::driver::Session;
use crate::gcodedriver::{DriverProfile, Pos};
use crate::gcodesim::{Faults, GcodeSim, SimLink};
use crate::jogkeys::{target_after, Jog, JogPad, Key};

const PROFILE: &str = include_str!("../../examples/driver_marlin.cfg");

/// A pad, a simulated session and where its head is.
type Started = (JogPad, Session<SimLink>, (f64, f64, f64));

/// What the jog panel holds. `session` is there only while the keys are armed.
#[derive(Default)]
pub struct JogPanel {
    pad: JogPad,
    session: Option<Session<SimLink>>,
    /// Where the simulated head is (X, Y, Z).
    pub at: (f64, f64, f64),
    /// Why the last thing was refused, in the words of the driver; empty when it was not.
    pub refused: String,
}

impl JogPanel {
    pub fn armed(&self) -> bool {
        self.session.is_some()
    }

    pub fn step(&self) -> f64 {
        self.pad.step()
    }

    /// Lets the keys go: the simulated controller is left.
    pub fn disarm(&mut self) {
        self.session = None;
        self.pad.armed = false;
    }

    /// Arms the keys with the steps of the setting: a simulated controller is connected and homed. Refused while a general stop or a hold stands (`halted`).
    pub fn arm(&mut self, steps: &str, halted: bool) -> bool {
        self.disarm();
        self.refused.clear();
        if halted {
            return false;
        }
        match Self::start(steps) {
            Ok((pad, session, at)) => {
                self.pad = pad;
                self.session = Some(session);
                self.at = at;
                true
            }
            Err(e) => {
                self.refused = e;
                false
            }
        }
    }

    fn start(steps: &str) -> Result<Started, String> {
        let mut pad = JogPad::from_setting(steps)?;
        let profile = DriverProfile::parse(PROFILE).map_err(|e| format!("{e:?}"))?;
        let link = SimLink::new(GcodeSim::new(&profile, Faults::default(), 1));
        let mut session = Session::new(&profile, link);
        session.connect().map_err(|e| format!("{e:?}"))?;
        session.home().map_err(|e| format!("{e:?}"))?;
        let Pos { x, y, z, .. } = session.position().map_err(|e| format!("{e:?}"))?;
        pad.armed = true;
        Ok((pad, session, (x, y, z)))
    }

    /// Does what a key means. With a text box in use (`typing`) nothing happens; with a general stop or a hold (`halted`) the keys are disarmed. Gives whether the head moved.
    pub fn press(&mut self, key: Key, typing: bool, halted: bool) -> bool {
        if halted {
            self.disarm();
            return false;
        }
        let jog: Jog = self.pad.press(key, typing);
        let Some(target) = target_after(self.at, jog) else {
            return false;
        };
        let Some(session) = self.session.as_mut() else {
            return false;
        };
        let feed = session.profile.feed_travel;
        match session.move_to(&target, feed) {
            Ok(()) => {
                self.refused.clear();
                self.at = (
                    target.x.unwrap_or(self.at.0),
                    target.y.unwrap_or(self.at.1),
                    target.z.unwrap_or(self.at.2),
                );
                true
            }
            Err(e) => {
                self.refused = format!("{e:?}");
                // a refusal of the limits leaves the session ready; a halted one needs arming again
                if session.is_halted() {
                    self.disarm();
                }
                false
            }
        }
    }
}

impl std::fmt::Debug for JogPanel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JogPanel")
            .field("armed", &self.armed())
            .field("at", &self.at)
            .finish_non_exhaustive()
    }
}
