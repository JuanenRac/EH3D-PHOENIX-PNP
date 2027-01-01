// =============================================================================
// EH3D-PHOENIX-PNP - src/gui/recovery.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The recovery copy of the tables that were changed and not saved. Every `autosave_minutes` of the window settings (5; 0 writes none) the changed tables are written apart, in
//! `recovery/<run>/` beside the settings of the window; the files of the person are never written by this. The copy of a run goes away when its tables are saved or given up. A copy that
//! is left from an earlier run (a crash, a power cut) is never written over: the window says where it is, and its files are loaded like any table.

use std::path::{Path, PathBuf};

/// The folder of the copies, beside the settings of the window.
pub const FOLDER: &str = "recovery";

/// The changed tables, as the name of each file and its text.
pub type Tables = Vec<(&'static str, String)>;

#[derive(Debug, Default)]
pub struct Recovery {
    /// Where this run writes; `None` keeps no copy.
    folder: Option<PathBuf>,
    /// When the tables that are not saved were last looked at, in seconds of the window.
    since: Option<f64>,
    /// What the copy of this run holds.
    written: Tables,
}

impl Recovery {
    pub fn new(folder: PathBuf) -> Recovery {
        Recovery {
            folder: Some(folder),
            ..Recovery::default()
        }
    }

    /// Where this run writes its copy.
    pub fn folder(&self) -> Option<&Path> {
        self.folder.as_deref()
    }

    /// Writes the copy when the tables have been unsaved for `minutes`. `unsaved` is empty when there is nothing to lose, and then the copy of this run is taken away. Gives the
    /// failure of a write, once for each time it is tried.
    pub fn tick(&mut self, now_s: f64, minutes: u32, unsaved: &Tables) -> Result<(), String> {
        if unsaved.is_empty() {
            self.forget();
            return Ok(());
        }
        let Some(folder) = self.folder.clone() else {
            return Ok(());
        };
        if minutes == 0 {
            return Ok(());
        }
        let since = *self.since.get_or_insert(now_s);
        if now_s - since < f64::from(minutes) * 60.0 {
            return Ok(());
        }
        self.since = Some(now_s);
        if *unsaved == self.written {
            return Ok(());
        }
        std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        for (name, text) in unsaved {
            let path = folder.join(name);
            crate::safewrite::replace(&path, text.as_bytes())
                .map_err(|e| format!("{}: {e}", path.display()))?;
        }
        self.written = unsaved.clone();
        Ok(())
    }

    /// The tables are saved or given up: the copy of this run is taken away.
    pub fn forget(&mut self) {
        self.since = None;
        let Some(folder) = &self.folder else {
            return;
        };
        if self.written.is_empty() {
            return;
        }
        for (name, _) in std::mem::take(&mut self.written) {
            let _ = std::fs::remove_file(folder.join(name));
        }
        // only when nothing else is in it
        let _ = std::fs::remove_dir(folder);
    }
}

/// The folders of `root` that hold a copy of an earlier run, oldest name first.
pub fn left_over(root: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut found: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| std::fs::read_dir(p).is_ok_and(|mut inside| inside.next().is_some()))
        .collect();
    found.sort();
    found
}

/// The folder of a run that starts now: no other run has it.
pub fn run_folder(root: &Path) -> PathBuf {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    root.join(format!("run-{seconds}-{}", std::process::id()))
}
