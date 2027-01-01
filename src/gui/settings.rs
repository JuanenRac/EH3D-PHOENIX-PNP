// =============================================================================
// EH3D-PHOENIX-PNP - src/gui/settings.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// EH3D-PHOENIX-PNP - what the window remembers between runs.
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D). GPL-3.0-or-later.
//! The settings of the window that belong to the person and not to the machine: the language, the theme, the layers of the view, the folder for the files that are written, the folder
//! the file picker was last in and the widths of the columns of the tables. They are kept in a small `key = value` file in the folder of the settings of the user. What tunes the machine or the simulation lives in `machine.cfg`, not here.

use super::theme::ThemeId;
use crate::error::Lang;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The layers of the view that can be switched on and off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layers {
    pub parts: bool,
    pub feeders: bool,
    pub path: bool,
    pub polarity: bool,
}

impl Default for Layers {
    fn default() -> Self {
        Layers {
            parts: true,
            feeders: true,
            path: true,
            polarity: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiSettings {
    pub lang: Lang,
    pub theme: ThemeId,
    pub layers: Layers,
    /// Where the plan, the report and the load sheet are written.
    pub out_dir: String,
    /// Whether the person has seen the guide.
    pub guide_seen: bool,
    /// The folder the file picker was last in.
    pub browse_dir: String,
    /// The widths of the columns the person has changed, in pixels, by `table_column` (`parts_2`).
    pub col_widths: BTreeMap<String, u16>,
    /// The lines of the frame of panels (`dock.` keys: the workspaces, where each panel is, the shortcuts and the recent files), kept as the frame wrote them.
    pub dock: String,
    /// The lines of the limits of the panel «Attachments» (`attachments.max_mb`, `viewer.max_*_mb`), kept as they were written.
    pub panel: String,
    /// The lines of the keys the person changed (`key.<name of the entry> = <shortcut>`), kept as they were written.
    pub keys: String,
    /// The seconds a command of the panels of the driver and the assistants may run before it is stopped.
    pub command_timeout_s: u16,
    /// The minutes after which the changed tables that are not saved are written apart as a recovery copy (`autosave_minutes`, 5; 0 writes none).
    pub autosave_minutes: u32,
    /// Whether a window that was left far outside the screen is brought back when the program starts (`keep_window_on_screen`, on by default).
    pub keep_window_on_screen: bool,
    /// Whether Esc is also read while the window is in the background (`global_stop_key`, OFF by default: it uses the keyboard hook of the system, which sees every key of every program).
    pub global_stop_key: bool,
}

/// Where a window is on the screen, in pixels: the left and the top corner, the width and the height.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// The size under which the window is not made smaller when it is brought back.
pub const MIN_WINDOW: (f32, f32) = (900.0, 560.0);

/// Whether `place` is far from the screen: it touches nothing of the area that is one screen wide and one screen high around the screen (so a window on a monitor beside this one is not
/// taken for a lost one), or its numbers are not numbers.
pub fn is_lost(place: Place, screen: (f32, f32)) -> bool {
    let (sw, sh) = screen;
    if ![place.x, place.y, place.w, place.h, sw, sh]
        .iter()
        .all(|v| v.is_finite())
        || sw < 1.0
        || sh < 1.0
        || place.w < 1.0
        || place.h < 1.0
    {
        return true;
    }
    let (left, top, right, bottom) = (-sw, -sh, 2.0 * sw, 2.0 * sh);
    place.x + place.w <= left || place.y + place.h <= top || place.x >= right || place.y >= bottom
}

/// The place a window that is lost is brought to: no bigger than the screen and not smaller than `MIN_WINDOW` (where the screen allows), with its left and top corner on the screen. A
/// window that is not lost is given back as it is.
pub fn bring_inside(place: Place, screen: (f32, f32)) -> Place {
    if !is_lost(place, screen) {
        return place;
    }
    let (sw, sh) = (screen.0.max(1.0), screen.1.max(1.0));
    let ok = |v: f32, fallback: f32| if v.is_finite() { v } else { fallback };
    let w = ok(place.w, MIN_WINDOW.0).clamp(MIN_WINDOW.0.min(sw), sw);
    let h = ok(place.h, MIN_WINDOW.1).clamp(MIN_WINDOW.1.min(sh), sh);
    Place {
        x: ((sw - w) / 2.0).max(0.0),
        y: ((sh - h) / 2.0).max(0.0),
        w,
        h,
    }
}

/// The most lines of the settings file that are read.
pub const MAX_LINES: usize = 2000;
/// The most bytes of the lines of the frame of panels that are kept.
pub const MAX_DOCK_BYTES: usize = 262_144;
/// The most bytes of the lines of the limits of the attachments that are kept.
pub const MAX_PANEL_BYTES: usize = 4096;
/// The shortest and the longest time a command may be given, and the one it starts with.
pub const MIN_COMMAND_SECONDS: u16 = 5;
pub const MAX_COMMAND_SECONDS: u16 = 600;
pub const DEFAULT_COMMAND_SECONDS: u16 = 60;
/// The minutes between the recovery copies of the changed tables, as it starts, and the most that may be set.
pub const DEFAULT_AUTOSAVE_MINUTES: u32 = 5;
pub const MAX_AUTOSAVE_MINUTES: u32 = 1440;

/// The narrowest and the widest a column can be made.
pub const MIN_COLUMN: u16 = 30;
pub const MAX_COLUMN: u16 = 600;
/// The most column widths that are kept.
pub const MAX_WIDTHS: usize = 200;

impl Default for UiSettings {
    fn default() -> Self {
        UiSettings {
            lang: Lang::En,
            theme: ThemeId::Phoenix,
            layers: Layers::default(),
            out_dir: String::new(),
            guide_seen: false,
            browse_dir: String::new(),
            col_widths: BTreeMap::new(),
            dock: String::new(),
            panel: String::new(),
            keys: String::new(),
            command_timeout_s: DEFAULT_COMMAND_SECONDS,
            autosave_minutes: DEFAULT_AUTOSAVE_MINUTES,
            keep_window_on_screen: true,
            global_stop_key: false,
        }
    }
}

/// Whether `text` names a column as `table_number`: a table name of letters and a column number.
fn column_key(text: &str) -> bool {
    match text.rsplit_once('_') {
        Some((table, number)) => {
            !table.is_empty()
                && table.len() <= 16
                && table.chars().all(|c| c.is_ascii_lowercase())
                && !number.is_empty()
                && number.len() <= 2
                && number.chars().all(|c| c.is_ascii_digit())
        }
        None => false,
    }
}

fn flag(text: &str) -> Option<bool> {
    match text.trim().to_ascii_lowercase().as_str() {
        "yes" | "true" | "on" | "1" => Some(true),
        "no" | "false" | "off" | "0" => Some(false),
        _ => None,
    }
}

fn word(on: bool) -> &'static str {
    if on {
        "yes"
    } else {
        "no"
    }
}

impl UiSettings {
    /// Reads the settings from text. A line that is not understood is skipped: a file from another version must never keep the window from opening.
    pub fn parse(text: &str) -> UiSettings {
        let mut s = UiSettings::default();
        for line in text.lines().take(MAX_LINES) {
            let t = line.trim();
            if t.is_empty() || t.starts_with('#') {
                continue;
            }
            if t.starts_with("dock.") {
                if s.dock.len() + t.len() < MAX_DOCK_BYTES && !t.chars().any(char::is_control) {
                    s.dock.push_str(t);
                    s.dock.push('\n');
                }
                continue;
            }
            if t.starts_with(super::userkeys::PREFIX) {
                if s.keys.len() + t.len() < MAX_PANEL_BYTES && !t.chars().any(char::is_control) {
                    s.keys.push_str(t);
                    s.keys.push('\n');
                }
                continue;
            }
            let Some((k, v)) = t.split_once('=') else {
                continue;
            };
            let (k, v) = (k.trim().to_ascii_lowercase(), v.trim());
            if eh3d_attachpanel::PanelLimits::is_key(&k) {
                if s.panel.len() + t.len() < MAX_PANEL_BYTES && !t.chars().any(char::is_control) {
                    s.panel.push_str(t);
                    s.panel.push('\n');
                }
                continue;
            }
            match k.as_str() {
                "language" => {
                    if let Some(l) = Lang::from_code(v) {
                        s.lang = l;
                    }
                }
                "theme" => {
                    if let Some(id) = ThemeId::from_key(v) {
                        s.theme = id;
                    }
                }
                "layer_parts" => s.layers.parts = flag(v).unwrap_or(s.layers.parts),
                "layer_feeders" => s.layers.feeders = flag(v).unwrap_or(s.layers.feeders),
                "layer_path" => s.layers.path = flag(v).unwrap_or(s.layers.path),
                "layer_polarity" => s.layers.polarity = flag(v).unwrap_or(s.layers.polarity),
                "out_dir" => {
                    if v.chars().count() <= 1024 && !v.chars().any(char::is_control) {
                        s.out_dir = v.to_string();
                    }
                }
                "guide_seen" => s.guide_seen = flag(v).unwrap_or(s.guide_seen),
                "autosave_minutes" => {
                    if let Ok(n) = v.parse::<u32>() {
                        s.autosave_minutes = n.min(MAX_AUTOSAVE_MINUTES);
                    }
                }
                "keep_window_on_screen" => {
                    s.keep_window_on_screen = flag(v).unwrap_or(s.keep_window_on_screen)
                }
                "global_stop_key" => s.global_stop_key = flag(v).unwrap_or(s.global_stop_key),
                "command_timeout_s" => {
                    if let Ok(n) = v.parse::<u64>() {
                        s.command_timeout_s = n.clamp(
                            u64::from(MIN_COMMAND_SECONDS),
                            u64::from(MAX_COMMAND_SECONDS),
                        ) as u16;
                    }
                }
                "browse_dir" => {
                    if v.chars().count() <= 1024 && !v.chars().any(char::is_control) {
                        s.browse_dir = v.to_string();
                    }
                }
                other => {
                    if let Some(key) = other.strip_prefix("col_").filter(|k| column_key(k)) {
                        if let Ok(w) = v.parse::<u16>() {
                            if s.col_widths.len() < MAX_WIDTHS || s.col_widths.contains_key(key) {
                                s.col_widths
                                    .insert(key.to_string(), w.clamp(MIN_COLUMN, MAX_COLUMN));
                            }
                        }
                    }
                }
            }
        }
        s
    }

    /// The limits of the panel of the attachments that the file gives; a value that is not valid keeps the default.
    pub fn panel_limits(&self) -> eh3d_attachpanel::PanelLimits {
        eh3d_attachpanel::PanelLimits::from_text(&self.panel)
    }

    /// The widths of the columns of a table: the ones the person chose, and the default for those that were never changed.
    pub fn column_widths(&self, table: &str, defaults: &[f32]) -> Vec<f32> {
        defaults
            .iter()
            .enumerate()
            .map(|(i, d)| {
                self.col_widths
                    .get(&format!("{table}_{i}"))
                    .map_or(*d, |w| f32::from(*w))
            })
            .collect()
    }

    /// Whether the person has set the width of a column: such a column is not narrowed to make a table fit.
    pub fn column_is_set(&self, table: &str, index: usize) -> bool {
        self.col_widths.contains_key(&format!("{table}_{index}"))
    }

    /// Remembers the width of a column, kept between `MIN_COLUMN` and `MAX_COLUMN`.
    pub fn set_column_width(&mut self, table: &str, index: usize, width: f32) {
        if !width.is_finite() {
            return;
        }
        let w = (width.round() as i64).clamp(i64::from(MIN_COLUMN), i64::from(MAX_COLUMN)) as u16;
        let key = format!("{table}_{index}");
        if column_key(&key)
            && (self.col_widths.len() < MAX_WIDTHS || self.col_widths.contains_key(&key))
        {
            self.col_widths.insert(key, w);
        }
    }

    pub fn to_text(&self) -> String {
        let mut widths = String::new();
        for (k, w) in &self.col_widths {
            widths.push_str(&format!("col_{k} = {w}\n"));
        }
        format!(
            "# EH3D-PHOENIX-PNP window settings\nlanguage = {}\ntheme = {}\nlayer_parts = {}\nlayer_feeders = {}\nlayer_path = {}\nlayer_polarity = {}\nout_dir = {}\nguide_seen = {}\nbrowse_dir = {}\ncommand_timeout_s = {}\nkeep_window_on_screen = {}\nglobal_stop_key = {}\nautosave_minutes = {}\n{widths}{}{}{}",
            self.lang.code(),
            self.theme.key(),
            word(self.layers.parts),
            word(self.layers.feeders),
            word(self.layers.path),
            word(self.layers.polarity),
            self.out_dir,
            word(self.guide_seen),
            self.browse_dir,
            self.command_timeout_s,
            word(self.keep_window_on_screen),
            word(self.global_stop_key),
            self.autosave_minutes,
            self.dock,
            self.panel,
            self.keys,
        )
    }
}

/// The file of the settings, from the variables of the environment: `%APPDATA%` on Windows, else `$XDG_CONFIG_HOME` or `~/.config`. None when none of them is set.
pub fn settings_path(
    appdata: Option<&str>,
    xdg: Option<&str>,
    home: Option<&str>,
) -> Option<PathBuf> {
    let base = if let Some(a) = appdata.filter(|a| !a.is_empty()) {
        PathBuf::from(a).join("EH3D-PHOENIX-PNP")
    } else if let Some(x) = xdg.filter(|x| !x.is_empty()) {
        PathBuf::from(x).join("eh3d-phoenix-pnp")
    } else {
        let h = home.filter(|h| !h.is_empty())?;
        PathBuf::from(h).join(".config").join("eh3d-phoenix-pnp")
    };
    Some(base.join("window.cfg"))
}

fn env_path() -> Option<PathBuf> {
    settings_path(
        std::env::var("APPDATA").ok().as_deref(),
        std::env::var("XDG_CONFIG_HOME").ok().as_deref(),
        std::env::var("HOME").ok().as_deref(),
    )
}

/// The folder of the recovery copies, beside the settings of the window.
pub fn recovery_root() -> Option<PathBuf> {
    env_path().and_then(|p| p.parent().map(|d| d.join(super::recovery::FOLDER)))
}

/// Writes a message beside the settings, in `last_error.txt`: the program of the window has no console to print an error on. Gives whether it could be written.
pub fn report_error(message: &str) -> bool {
    let Some(path) = env_path().and_then(|p| p.parent().map(|d| d.join("last_error.txt"))) else {
        return false;
    };
    if let Some(dir) = path.parent() {
        if std::fs::create_dir_all(dir).is_err() {
            return false;
        }
    }
    std::fs::write(path, format!("{message}\n")).is_ok()
}

/// The settings from the file of the user, or the defaults when there is none or it cannot be read.
pub fn load() -> UiSettings {
    let Some(path) = env_path() else {
        return UiSettings::default();
    };
    let (settings, aside) = load_from(&path);
    if let Some(kept) = aside {
        report_error(&format!(
            "the settings of the window could not be read; the file was set aside as {}",
            kept.display()
        ));
    }
    settings
}

/// The settings of the file at `path`, or the defaults when there is none. A file that is there and cannot be read (not UTF-8, say) is renamed aside before anything is written over
/// it, and the second value is where it went.
pub fn load_from(path: &Path) -> (UiSettings, Option<PathBuf>) {
    match std::fs::read_to_string(path) {
        Ok(text) => (UiSettings::parse(&text), None),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (UiSettings::default(), None),
        Err(_) => {
            let aside = (1..1000)
                .map(|n| path.with_extension(format!("unreadable{n}")))
                .find(|p| !p.exists())
                .filter(|p| std::fs::rename(path, p).is_ok());
            (UiSettings::default(), aside)
        }
    }
}

/// `s` with the lines a person writes by hand (the keys and the limits of the attachments) as the file holds them now: the program never changes those lines, so what was edited while
/// the window was open is not written over.
pub fn keep_hand_lines(s: &UiSettings, on_disk: &str) -> UiSettings {
    let disk = UiSettings::parse(on_disk);
    UiSettings {
        keys: disk.keys,
        panel: disk.panel,
        ..s.clone()
    }
}

/// Writes the settings; a failure is not an error of the program (the window works without them).
pub fn save(s: &UiSettings) -> bool {
    env_path().is_some_and(|path| save_to(&path, s))
}

/// Writes the settings at `path`. A file that is there and cannot be read is left as it is: it may hold lines written by hand.
pub fn save_to(path: &Path, s: &UiSettings) -> bool {
    if let Some(dir) = path.parent() {
        if std::fs::create_dir_all(dir).is_err() {
            return false;
        }
    }
    let text = match std::fs::read_to_string(path) {
        Ok(on_disk) => keep_hand_lines(s, &on_disk).to_text(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => s.to_text(),
        Err(_) => return false,
    };
    crate::safewrite::replace(path, text.as_bytes()).is_ok()
}
