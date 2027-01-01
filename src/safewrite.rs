// =============================================================================
// EH3D-PHOENIX-PNP - src/safewrite.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! Writing a file of the person whole. The new content goes to a file of its own beside it (a name no file of the person has), is flushed to the disk and only then takes the place of
//! the old one, so a full disk, a crash or a power cut leaves the old file or the new one and never half of either. A link is followed: the file it points at is the one replaced.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

fn followed(path: &Path) -> io::Result<PathBuf> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.file_type().is_symlink() => fs::canonicalize(path),
        _ => Ok(path.to_path_buf()),
    }
}

/// Puts `bytes` at `path`, whole or not at all.
pub fn replace(path: impl AsRef<Path>, bytes: &[u8]) -> io::Result<()> {
    let target = followed(path.as_ref())?;
    eh3d_container::atomic::write_atomic(&target, &Default::default(), |f| {
        f.write_all(bytes)?;
        Ok(())
    })
    .map_err(|e| io::Error::other(e.to_string()))
}

/// A new content that is on the disk beside its file and not yet in its place, for several files that must change together: all are written first, then all are put in place. One that
/// is dropped without [`Staged::commit`] takes its side file away.
#[derive(Debug)]
pub struct Staged {
    side: PathBuf,
    target: PathBuf,
}

/// Writes `bytes` beside `path`.
pub fn stage(path: impl AsRef<Path>, bytes: &[u8]) -> io::Result<Staged> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let target = followed(path.as_ref())?;
    let name = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".to_owned());
    loop {
        let side = target.with_file_name(format!(
            ".{name}.{}.{}.staged",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        match OpenOptions::new().write(true).create_new(true).open(&side) {
            Ok(mut file) => {
                let staged = Staged {
                    side,
                    target: target.clone(),
                };
                file.write_all(bytes)?;
                #[cfg(unix)]
                if let Ok(old) = fs::metadata(&target) {
                    let _ = file.set_permissions(old.permissions());
                }
                file.sync_all()?;
                return Ok(staged);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
}

impl Staged {
    /// Puts the content in the place of the file.
    pub fn commit(self) -> io::Result<()> {
        fs::rename(&self.side, &self.target)
    }
}

impl Drop for Staged {
    fn drop(&mut self) {
        // after a commit there is nothing left under this name
        let _ = fs::remove_file(&self.side);
    }
}
