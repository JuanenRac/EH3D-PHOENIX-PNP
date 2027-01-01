// =============================================================================
// EH3D-PHOENIX-PNP - src/gui/recovery.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The recovery copy of the tables that were changed and not saved. Every `autosave_minutes` of the window settings (5; 0 writes none) the changed tables are written apart, in
//! `recovery/<run>/` beside the settings of the window; the files of the person are never written by this. The copy of a run goes away when its tables are saved or given up. A copy that
//! is left from an earlier run (a crash, a power cut) is never written over: the window asks whether to recover it or to discard it, and a discarded copy is put aside in
//! `recovery-discarded/`, not removed. A window holds the lock of its copy while it runs, so another window does not offer it.

use std::path::{Path, PathBuf};

/// The folder of the copies, beside the settings of the window.
pub const FOLDER: &str = "recovery";

/// The changed tables, as the name of each file and its text.
pub type Tables = Vec<(&'static str, String)>;

/// The lock of a copy: the window that writes it, or has taken its work, holds `<copy>.lock` while it runs, so that no other window offers it. The system lets the lock go when the
/// process ends, however it ends: the lock file that a dead process left keeps nothing.
#[derive(Debug)]
pub struct CopyLock {
    file: Option<std::fs::File>,
    path: PathBuf,
}

fn lock_path(copy: &std::path::Path) -> PathBuf {
    let mut name = copy.as_os_str().to_owned();
    name.push(".lock");
    PathBuf::from(name)
}

/// Tries to lock `file`; true when somebody else holds it.
fn busy(file: &std::fs::File) -> bool {
    matches!(file.try_lock(), Err(std::fs::TryLockError::WouldBlock))
}

impl CopyLock {
    /// Takes the lock of `copy`; `None` while a running window holds it. Where no lock can be made, the copy is taken as free.
    pub fn take(copy: &std::path::Path) -> Option<CopyLock> {
        let path = lock_path(copy);
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
            .ok();
        if file.as_ref().is_some_and(busy) {
            return None;
        }
        Some(CopyLock { file, path })
    }

    /// Whether a running window holds the lock of `copy`.
    fn is_taken(copy: &std::path::Path) -> bool {
        let Ok(file) = std::fs::File::open(lock_path(copy)) else {
            return false;
        };
        let taken = busy(&file);
        if !taken {
            let _ = file.unlock();
        }
        taken
    }
}

impl Drop for CopyLock {
    fn drop(&mut self) {
        if let Some(file) = &self.file {
            let _ = std::fs::remove_file(&self.path);
            let _ = file.unlock();
        }
    }
}

#[derive(Debug, Default)]
pub struct Recovery {
    /// Where this run writes; `None` keeps no copy.
    folder: Option<PathBuf>,
    lock: Option<CopyLock>,
    /// When the tables that are not saved were last looked at, in seconds of the window.
    since: Option<f64>,
    /// What the copy of this run holds.
    written: Tables,
    /// The copies of earlier runs that wait for an answer, the newest last.
    pub offers: Vec<PathBuf>,
}

/// The names of the files of a copy, the table of packages first.
pub const NAMES: [&str; 2] = ["packages_edited.csv", "feeders_edited.csv"];

impl Recovery {
    pub fn new(folder: PathBuf) -> Recovery {
        Recovery {
            folder: Some(folder),
            ..Recovery::default()
        }
    }

    /// The copy that is to be asked about now.
    pub fn offer(&self) -> Option<&Path> {
        self.offers.last().map(PathBuf::as_path)
    }

    /// The copy in `folder` was recovered: it is the copy of this run from now on, and goes when its tables are saved or given up.
    pub fn adopt(&mut self, folder: PathBuf, lock: CopyLock) {
        self.forget();
        self.lock = Some(lock);
        self.written = NAMES
            .iter()
            .filter_map(|name| {
                let text = std::fs::read_to_string(folder.join(name)).ok()?;
                Some((*name, text))
            })
            .collect();
        self.folder = Some(folder);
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
        if self.lock.is_none() {
            self.lock = CopyLock::take(&folder);
        }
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

/// The folders of `root` that hold a copy of a run that is over, oldest name first.
pub fn left_over(root: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut found: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| std::fs::read_dir(p).is_ok_and(|mut inside| inside.next().is_some()))
        .filter(|p| !CopyLock::is_taken(p))
        .collect();
    found.sort();
    found
}

/// Puts a discarded copy aside, in `recovery-discarded/` beside the folder of the copies, where nothing is written over. Gives where it is.
pub fn set_aside(folder: &Path) -> std::io::Result<PathBuf> {
    let root = folder.parent().unwrap_or(folder);
    let aside = root.with_file_name("recovery-discarded");
    std::fs::create_dir_all(&aside)?;
    let name = folder.file_name().unwrap_or_default().to_string_lossy();
    let mut to = aside.join(name.as_ref());
    let mut n = 2;
    while to.exists() {
        to = aside.join(format!("{name}-{n}"));
        n += 1;
    }
    std::fs::rename(folder, &to)?;
    Ok(to)
}

/// The folder of a run that starts now: no other run has it.
pub fn run_folder(root: &Path) -> PathBuf {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    root.join(format!(
        "run-{seconds}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ))
}
