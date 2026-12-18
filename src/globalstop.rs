// =============================================================================
// EH3D-PHOENIX-PNP - src/globalstop.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// EH3D-PHOENIX-PNP - the general stop read from the Esc key while the window is in the background.
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D). GPL-3.0-or-later.
//! The Esc key is the general stop of the nodes, but a window only hears the keys while it has the focus. This module reads the key from the keyboard hook of the system, so that Esc
//! stops the nodes when another program is in front. It is OFF by default (`global_stop_key` in the window settings) and the window says so clearly when it is on: the hook sees every
//! key that is pressed in any program. Only the press of Esc is looked at, nothing else is kept or sent, and the answer to it is the same as the answer to the button: the nodes are asked
//! to stop. It works on Windows (the hook of the system, through the safe crate `willhook`); on any other system it says that it cannot be read, and the key keeps working with the focus.
//! The code of this crate stays `forbid(unsafe_code)`: the calls into the system are inside the dependency.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;

/// How long the reader waits between two looks at the queue of the hook.
pub const POLL_MS: u64 = 15;

/// Why the reader of the key could not start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartError {
    /// This system has no reader of the key (only Windows has one).
    Unsupported,
    /// The system refused the hook.
    Refused,
}

/// Turns the stream of "Esc is down" and "Esc is up" events into one press: the key held down repeats the event of the press, and only the first is a press.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Edge {
    held: bool,
}

impl Edge {
    /// Feeds one event (`down` true for a press or its repeat, false for a release) and gives whether it starts a new press.
    pub fn feed(&mut self, down: bool) -> bool {
        let fresh = down && !self.held;
        self.held = down;
        fresh
    }
}

/// Whether this system can read the key while the window is in the background.
pub fn supported() -> bool {
    cfg!(windows)
}

/// The reader of the key: a thread that watches the hook and keeps one flag, which `take` reads and clears. Dropping it removes the hook and joins the thread.
pub struct GlobalStop {
    pressed: Arc<AtomicBool>,
    quit: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl GlobalStop {
    /// Starts reading the key. `wake` is called from the reader's thread at each press, so that a window that sleeps in the background draws a frame and carries the stop out.
    pub fn start<F>(wake: F) -> Result<GlobalStop, StartError>
    where
        F: Fn() + Send + 'static,
    {
        platform::start(wake)
    }

    /// Whether Esc was pressed since the last call; the answer is true once for each press.
    pub fn take(&self) -> bool {
        self.pressed.swap(false, Ordering::SeqCst)
    }

    /// Whether the thread of the reader is still alive.
    pub fn alive(&self) -> bool {
        self.thread.as_ref().is_some_and(|t| !t.is_finished())
    }
}

impl Drop for GlobalStop {
    fn drop(&mut self) {
        self.quit.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            // the thread looks at the flag every few milliseconds; a thread that panicked has nothing more to tell
            let _ = t.join();
        }
    }
}

#[cfg(windows)]
mod platform {
    use super::{Edge, GlobalStop, StartError, POLL_MS};
    use std::time::Duration;

    /// The wait between two looks, as a duration.
    fn pause() -> Duration {
        Duration::from_millis(POLL_MS)
    }

    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::TryRecvError;
    use std::sync::Arc;
    use willhook::{InputEvent, KeyPress, KeyboardKey};

    pub fn start<F>(wake: F) -> Result<GlobalStop, StartError>
    where
        F: Fn() + Send + 'static,
    {
        let hook = willhook::keyboard_hook().ok_or(StartError::Refused)?;
        let pressed = Arc::new(AtomicBool::new(false));
        let quit = Arc::new(AtomicBool::new(false));
        let (flag, stop) = (pressed.clone(), quit.clone());
        let thread = std::thread::Builder::new()
            .name("global-stop-key".to_string())
            .spawn(move || {
                let mut edge = Edge::default();
                while !stop.load(Ordering::SeqCst) {
                    match hook.try_recv() {
                        Ok(InputEvent::Keyboard(ev)) => {
                            if ev.key != Some(KeyboardKey::Escape) {
                                continue;
                            }
                            let down = match ev.pressed {
                                KeyPress::Down(_) => true,
                                KeyPress::Up(_) => false,
                                KeyPress::Other(_) => continue,
                            };
                            if edge.feed(down) {
                                flag.store(true, Ordering::SeqCst);
                                wake();
                            }
                        }
                        Ok(_) => {}
                        Err(TryRecvError::Empty) => std::thread::sleep(pause()),
                        Err(TryRecvError::Disconnected) => break,
                    }
                }
                // the hook is removed when it is dropped here
                drop(hook);
            })
            .map_err(|_| StartError::Refused)?;
        Ok(GlobalStop {
            pressed,
            quit,
            thread: Some(thread),
        })
    }
}

#[cfg(not(windows))]
mod platform {
    use super::{GlobalStop, StartError};

    pub fn start<F>(_wake: F) -> Result<GlobalStop, StartError>
    where
        F: Fn() + Send + 'static,
    {
        Err(StartError::Unsupported)
    }
}
