// =============================================================================
// EH3D-PHOENIX-PNP - src/jogkeys.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// EH3D-PHOENIX-PNP - jogging the head with the keys, in steps.
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D). GPL-3.0-or-later.
//! The rules of the keys that jog the head: the arrows move X and Y, two more keys move Z, two change the size of the step among a short list, and nothing moves while a text box has
//! the keyboard or while the keys are not armed. The keys are not armed at the start (the conservative default), a step is never over `MAX_STEP_MM`, and a move that would leave the
//! limits is refused by the driver, never cut. This module holds no screen and no machine: it says what a key means, and `target_after` gives the place to ask the driver for.

use crate::gcodedriver::Target;

/// The steps a pad starts with, in millimetres.
pub const DEFAULT_STEPS: [f64; 3] = [0.1, 1.0, 10.0];
/// The longest step that is accepted, in millimetres.
pub const MAX_STEP_MM: f64 = 50.0;
/// The shortest step that is accepted, in millimetres.
pub const MIN_STEP_MM: f64 = 0.001;
/// The most steps in the list.
pub const MAX_STEPS: usize = 8;

/// A key of the jog pad.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Left,
    Right,
    Up,
    Down,
    ZUp,
    ZDown,
    Bigger,
    Smaller,
}

impl Key {
    /// The key a name stands for (`left`, `right`, `up`, `down`, `pageup`, `pagedown`, `plus`, `minus`, in any case); none for any other name.
    pub fn from_name(name: &str) -> Option<Key> {
        match name.trim().to_ascii_lowercase().as_str() {
            "left" => Some(Key::Left),
            "right" => Some(Key::Right),
            "up" => Some(Key::Up),
            "down" => Some(Key::Down),
            "pageup" => Some(Key::ZUp),
            "pagedown" => Some(Key::ZDown),
            "plus" => Some(Key::Bigger),
            "minus" => Some(Key::Smaller),
            _ => None,
        }
    }
}

/// What a key does.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Jog {
    /// Nothing: the pad is not armed, a text box has the keyboard, or the key is at the end of the list of steps.
    Nothing,
    /// The step changed to this size, in millimetres.
    Step(f64),
    /// A move of the head by this much on each axis, in millimetres (positive Y is away from the front).
    Move { dx: f64, dy: f64, dz: f64 },
}

/// The pad: the list of steps, the one in use and whether the keys are armed.
#[derive(Debug, Clone, PartialEq)]
pub struct JogPad {
    steps: Vec<f64>,
    at: usize,
    /// The keys do nothing until this is true.
    pub armed: bool,
}

impl Default for JogPad {
    fn default() -> Self {
        JogPad {
            steps: DEFAULT_STEPS.to_vec(),
            at: 1,
            armed: false,
        }
    }
}

impl JogPad {
    /// A pad with these steps, from the shortest to the longest, starting on the second one when there is one (a middle step); not armed. The list has one to `MAX_STEPS` steps, each
    /// from `MIN_STEP_MM` to `MAX_STEP_MM`, with no repeated and none out of order.
    pub fn new(steps: &[f64]) -> Result<JogPad, String> {
        if steps.is_empty() || steps.len() > MAX_STEPS {
            return Err(format!("the jog needs from 1 to {MAX_STEPS} steps"));
        }
        for (i, s) in steps.iter().enumerate() {
            if !s.is_finite() || *s < MIN_STEP_MM || *s > MAX_STEP_MM {
                return Err(format!(
                    "the step {s} is not from {MIN_STEP_MM} to {MAX_STEP_MM} mm"
                ));
            }
            if i > 0 && *s <= steps[i - 1] {
                return Err("the steps of the jog go from the shortest to the longest".into());
            }
        }
        Ok(JogPad {
            steps: steps.to_vec(),
            at: usize::from(steps.len() > 1),
            armed: false,
        })
    }

    /// A pad from the text of a setting: the steps separated by commas (`0.1, 1, 10`).
    pub fn from_setting(text: &str) -> Result<JogPad, String> {
        let mut steps = Vec::new();
        for word in text.split(',') {
            let v: f64 = word
                .trim()
                .parse()
                .map_err(|_| format!("'{}' is not a number", word.trim()))?;
            steps.push(v);
        }
        JogPad::new(&steps)
    }

    /// The step in use, in millimetres.
    pub fn step(&self) -> f64 {
        self.steps[self.at]
    }

    /// The steps of the list.
    pub fn steps(&self) -> &[f64] {
        &self.steps
    }

    /// What a key does. `typing` says that a text box has the keyboard: then no key does anything.
    pub fn press(&mut self, key: Key, typing: bool) -> Jog {
        if !self.armed || typing {
            return Jog::Nothing;
        }
        let s = self.step();
        match key {
            Key::Left => Jog::Move {
                dx: -s,
                dy: 0.0,
                dz: 0.0,
            },
            Key::Right => Jog::Move {
                dx: s,
                dy: 0.0,
                dz: 0.0,
            },
            Key::Up => Jog::Move {
                dx: 0.0,
                dy: s,
                dz: 0.0,
            },
            Key::Down => Jog::Move {
                dx: 0.0,
                dy: -s,
                dz: 0.0,
            },
            Key::ZUp => Jog::Move {
                dx: 0.0,
                dy: 0.0,
                dz: s,
            },
            Key::ZDown => Jog::Move {
                dx: 0.0,
                dy: 0.0,
                dz: -s,
            },
            Key::Bigger => {
                if self.at + 1 < self.steps.len() {
                    self.at += 1;
                    Jog::Step(self.step())
                } else {
                    Jog::Nothing
                }
            }
            Key::Smaller => {
                if self.at > 0 {
                    self.at -= 1;
                    Jog::Step(self.step())
                } else {
                    Jog::Nothing
                }
            }
        }
    }
}

/// The place to ask the driver for after a jog move from the place the head is at (X, Y, Z); only the axes that move are given, so that the others are left where they are. The driver
/// refuses a place outside the limits.
pub fn target_after(from: (f64, f64, f64), jog: Jog) -> Option<Target> {
    let Jog::Move { dx, dy, dz } = jog else {
        return None;
    };
    let mut t = Target::default();
    if dx != 0.0 {
        t.x = Some(from.0 + dx);
    }
    if dy != 0.0 {
        t.y = Some(from.1 + dy);
    }
    if dz != 0.0 {
        t.z = Some(from.2 + dz);
    }
    Some(t)
}
