// =============================================================================
// EH3D-PHOENIX-PNP - src/gui.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// EH3D-PHOENIX-PNP - the window.
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D). GPL-3.0-or-later.
//! The window of the program. All it does besides drawing lives in modules that need no screen: the texts in eight languages, the colours, the workspace with the files that were
//! loaded, the plan and its problems, the simulated job, the geometry of the view, the tables, the guide and the settings; `app` ties them together. The panels, the arrangements and
//! the menus of the docking frame of the suite are data in `docking`, and the panels of the commands of the driver and the assistants are in `cmdpanel`. Only `window` (built with
//! the `gui` feature) draws, and it holds no logic of its own.

pub mod app;
pub mod authorize;
pub mod browse;
pub mod cmdpanel;
pub mod docking;
pub mod glyphs;
pub mod jobtab;
pub mod jog;
pub mod log;
pub mod nodeview;
#[cfg(feature = "gui")]
mod notice;
pub mod outside;
pub mod problems;
pub mod queuetab;
pub mod recovery;
pub mod ribbon;
#[cfg(feature = "gui")]
pub mod ribbonui;
#[cfg(feature = "gui")]
pub mod rowsui;
pub mod samples;
pub mod serverui;
pub mod session;
pub mod settings;
pub mod shot;
pub mod tables;
pub mod texts;
pub mod theme;
pub mod toolbox;
pub mod toolmore;
pub mod userkeys;
pub mod view;
pub mod wizard;
pub mod workspace;

#[cfg(feature = "gui")]
pub mod window;
