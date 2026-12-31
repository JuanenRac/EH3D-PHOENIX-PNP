// =============================================================================
// EH3D-PHOENIX-PNP - src/vision.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The vision pipeline, on pictures made in memory: it measures where a part is under the nozzle and how much it is turned, from a grey picture, with the steps of a file of settings
//! (`vision.cfg`). The steps are a mask, a filter for the noise, a threshold (a fixed one or the one of Otsu), the spots of the picture, a range of area for the spot that is the part,
//! and the smallest rectangle, turned, that holds the spot. There is no real camera here: `render` draws the picture of a part from its true place, its turn and a noise that comes from
//! a seed, so that the same part is always seen the same way, and the simulated camera of the job measures that picture instead of reading a number.
//!
//! Coordinates. A picture has its first row on top. The middle of the picture is the axis of the nozzle: a part found to the right of it has a positive `dx_mm`, a part found above it
//! (towards the first row) has a positive `dy_mm`, as on the machine, and a turn is positive counter-clockwise. A pixel is a square of side `mm_per_px`.
//!
//! The turn of a rectangle is known up to a half turn (a rectangle turned 180 degrees looks the same), so the pipeline gives it from -90 (not included) to 90 degrees, measured from the
//! axis along which the long side of the part lies when it is not turned (`nominal_long_axis`); a part that is nearly a square (the long side shorter than `square_ratio` times the
//! short one) is known up to a quarter turn and its turn is given from -45 (not included) to 45 degrees.

use crate::config::{bad, int, num};
use crate::error::{Code, PnpError};
use crate::model::Offset;
use crate::sim::Rng;
use std::collections::HashSet;

/// The most pictures of one part that are planned.
pub const MAX_SHOTS: u32 = 400;

/// The pictures that together see a part bigger than the camera: how many across and down, and where the middle of each one is from the middle of the part (millimetres), a row after
/// the other, the direction turned at every row so that the way between them is short.
#[derive(Debug, Clone, PartialEq)]
pub struct ShotPlan {
    pub columns: u32,
    pub rows: u32,
    pub shots: Vec<(f64, f64)>,
}

/// The middles of the pictures along one side: one in the middle when the picture holds the side, else the fewest that reach from edge to edge with neighbours sharing `overlap`
/// (a share of the picture) or more.
fn along(side: f64, field: f64, overlap: f64) -> Option<Vec<f64>> {
    if side <= field {
        return Some(vec![0.0]);
    }
    let span = side - field;
    let steps = (span / (field * (1.0 - overlap)) - 1e-9).ceil().max(1.0);
    if steps >= f64::from(MAX_SHOTS) {
        return None;
    }
    Some(
        (0..=steps as u32)
            .map(|i| -span / 2.0 + span * f64::from(i) / steps)
            .collect(),
    )
}

/// Works out the pictures of a part of `part` (width, height, mm) with a camera that sees `field` (width, height, mm), neighbours sharing `overlap` (0 to 0.9) of a picture or more.
/// Nothing for a size that is not a number above zero, an overlap out of range, or more than `MAX_SHOTS` pictures. Joining the pictures is not part of this.
pub fn plan_shots(part: (f64, f64), field: (f64, f64), overlap: f64) -> Option<ShotPlan> {
    let sizes = [part.0, part.1, field.0, field.1];
    if sizes.iter().any(|v| !v.is_finite() || *v <= 0.0) || !(0.0..=0.9).contains(&overlap) {
        return None;
    }
    let across = along(part.0, field.0, overlap)?;
    let down = along(part.1, field.1, overlap)?;
    let (columns, rows) = (across.len() as u32, down.len() as u32);
    if columns.saturating_mul(rows) > MAX_SHOTS {
        return None;
    }
    let mut shots = Vec::with_capacity(across.len() * down.len());
    for (row, y) in down.iter().enumerate() {
        for i in 0..across.len() {
            let column = if row % 2 == 0 {
                i
            } else {
                across.len() - 1 - i
            };
            shots.push((across[column], *y));
        }
    }
    Some(ShotPlan {
        columns,
        rows,
        shots,
    })
}

/// The largest vision file that is read.
pub const MAX_VISION_BYTES: usize = 65_536;
/// The version of the format of the file that this program writes and reads.
pub const VISION_SCHEMA_VERSION: u32 = 1;
const MAX_LINE_CHARS: usize = 1024;

/// Every key that the file knows, in the order of `examples/vision.cfg`.
pub const KEYS: [&str; 24] = [
    "schema_version",
    "mm_per_px",
    "mask",
    "filter",
    "filter_passes",
    "threshold_mode",
    "threshold",
    "part_is_dark",
    "min_area_px",
    "max_area_px",
    "nominal_long_axis",
    "square_ratio",
    "image_width",
    "image_height",
    "sim_part_long_mm",
    "sim_part_short_mm",
    "sim_background",
    "sim_foreground",
    "sim_noise_levels",
    "sim_blur_px",
    "sim_salt_pepper",
    "sim_gradient_levels",
    "sim_failure_rate",
    "sim_failure_kind",
];

/// The text of the file with every key at its default and a line for what it means: `examples/vision.cfg` is this text, and a test keeps them equal.
pub fn default_file() -> &'static str {
    DEFAULT_FILE
}

const DEFAULT_FILE: &str = r#"# EH3D-PHOENIX-PNP vision settings: the steps that measure a part in a picture. Every line is optional; a missing line keeps the default shown here.
# The format is key = value, one per line. A line that starts with # is a comment. A key that is not known, a key written twice or a value out of its range is an error.

# The version of this file format. A file with a higher number than the program knows is refused.
schema_version = 1

# The size of a pixel on the part, in millimetres (0.001 to 10): what turns the pixels of the picture into millimetres.
mm_per_px = 0.05

# The mask: only what is inside it is looked at. none; rect x0 y0 x1 y1 (pixels from x0 up to, not including, x1; the same in y); or circle cx cy r (the middle and the radius, in pixels).
mask = none

# The filter that takes the noise out of the grey picture before the threshold: none, or median3 (the median of the 3 x 3 pixels around each one), repeated filter_passes times (1 to 5).
filter = median3
filter_passes = 1

# The threshold that tells the part from the background: fixed (the level of threshold, 0 to 255) or otsu (the level that best separates two groups of grey, found in each picture).
# A pixel is part of the spot when it is brighter than the level, or, when part_is_dark is yes, when it is at most as bright as the level.
threshold_mode = fixed
threshold = 128
part_is_dark = no

# The area, in pixels, that the spot of the part can have. A spot smaller than min_area_px is noise and is left out; a single spot larger than max_area_px is not a part.
min_area_px = 50
max_area_px = 4000

# The axis of the picture, x or y, along which the long side of the part lies when the part is not turned, and how much longer than the short side the long side must be to tell
# which one it is (1 to 3): a part less elongated than this is taken for a square and its turn is known up to a quarter turn only.
nominal_long_axis = x
square_ratio = 1.1

# The simulated picture: its size in pixels (16 to 1024), the size of the part in millimetres, the grey of the background and of the part (0 to 255) and how much grey noise is added
# to every pixel (from minus to plus this many levels, 0 to 127, drawn from sim_seed).
image_width = 128
image_height = 128
sim_part_long_mm = 1.6
sim_part_short_mm = 0.8
sim_background = 30
sim_foreground = 200
sim_noise_levels = 0

# What makes the simulated picture less perfect; all of it is off (0) by default. sim_blur_px is a blur as of a camera out of focus: the width of a Gaussian in pixels (0 to 10).
# sim_salt_pepper is the share of the pixels (0 to 0.5) that turn black or white by chance, as of dust or a hot sensor. sim_gradient_levels is how much brighter the right of the picture
# is than the left (-127 to 127), as of a light that is not even.
sim_blur_px = 0
sim_salt_pepper = 0
sim_gradient_levels = 0

# Failures of the picture: the share of the pictures (0 to 1) that are spoilt, and what a spoilt one is like: blank (the part is not there, as if it had been dropped), dark (the light
# is off), glare (everything is saturated) or mix (one of the three by chance, for each picture).
sim_failure_rate = 0
sim_failure_kind = blank
"#;

/// How the grey level that tells the part from the background is found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThresholdMode {
    /// The level of the `threshold` setting.
    #[default]
    Fixed,
    /// The level that separates the greys of the picture into two groups with the most distance between them (the method of Otsu).
    Otsu,
}

/// The filter that takes the noise out of the picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Filter {
    None,
    /// The median of the 3 x 3 pixels around each pixel (the edge of the picture repeats itself).
    #[default]
    Median3,
}

/// What a spoilt picture is like (`sim_failure_kind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FailureKind {
    /// The part is not in the picture, as if it had been dropped.
    #[default]
    Blank,
    /// The light is off: everything is a quarter of the grey of the background.
    Dark,
    /// Everything is saturated.
    Glare,
    /// One of the three, drawn for each spoilt picture.
    Mix,
}

impl FailureKind {
    pub const ALL: [FailureKind; 4] = [
        FailureKind::Blank,
        FailureKind::Dark,
        FailureKind::Glare,
        FailureKind::Mix,
    ];

    pub fn name(self) -> &'static str {
        match self {
            FailureKind::Blank => "blank",
            FailureKind::Dark => "dark",
            FailureKind::Glare => "glare",
            FailureKind::Mix => "mix",
        }
    }

    pub fn parse(text: &str) -> Option<FailureKind> {
        let t = text.trim().to_ascii_lowercase();
        FailureKind::ALL.into_iter().find(|k| k.name() == t)
    }
}

/// An axis of the picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Axis {
    #[default]
    X,
    Y,
}

/// The part of the picture that is looked at; what is outside is background.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Mask {
    /// All of the picture.
    #[default]
    None,
    /// The pixels from `x0` up to, not including, `x1`, and from `y0` up to, not including, `y1`.
    Rect {
        x0: usize,
        y0: usize,
        x1: usize,
        y1: usize,
    },
    /// The pixels whose middle is at most `r` pixels from `(cx, cy)`, measured from the corner of the picture (the middle of the pixel of the first column and row is at 0.5, 0.5).
    Circle { cx: f64, cy: f64, r: f64 },
}

impl Mask {
    fn contains(&self, x: usize, y: usize) -> bool {
        match *self {
            Mask::None => true,
            Mask::Rect { x0, y0, x1, y1 } => x >= x0 && x < x1 && y >= y0 && y < y1,
            Mask::Circle { cx, cy, r } => {
                let dx: f64 = x as f64 + 0.5 - cx;
                let dy: f64 = y as f64 + 0.5 - cy;
                dx * dx + dy * dy <= r * r
            }
        }
    }
}

/// The settings of the pipeline and of the simulated picture.
#[derive(Debug, Clone, PartialEq)]
pub struct VisionConfig {
    pub schema_version: u32,
    pub mm_per_px: f64,
    pub mask: Mask,
    pub filter: Filter,
    pub filter_passes: u32,
    pub threshold_mode: ThresholdMode,
    pub threshold: u8,
    pub part_is_dark: bool,
    pub min_area_px: usize,
    pub max_area_px: usize,
    pub nominal_long_axis: Axis,
    pub square_ratio: f64,
    pub image_width: usize,
    pub image_height: usize,
    pub sim_part_long_mm: f64,
    pub sim_part_short_mm: f64,
    pub sim_background: u8,
    pub sim_foreground: u8,
    pub sim_noise_levels: u32,
    /// The width of the Gaussian blur of the picture, in pixels (0: sharp).
    pub sim_blur_px: f64,
    /// The share of the pixels that turn black or white by chance.
    pub sim_salt_pepper: f64,
    /// How much brighter the right of the picture is than the left, in grey levels.
    pub sim_gradient_levels: f64,
    /// The share of the pictures that are spoilt, and how.
    pub sim_failure_rate: f64,
    pub sim_failure_kind: FailureKind,
}

impl Default for VisionConfig {
    fn default() -> VisionConfig {
        VisionConfig {
            schema_version: VISION_SCHEMA_VERSION,
            mm_per_px: 0.05,
            mask: Mask::None,
            filter: Filter::Median3,
            filter_passes: 1,
            threshold_mode: ThresholdMode::Fixed,
            threshold: 128,
            part_is_dark: false,
            min_area_px: 50,
            max_area_px: 4000,
            nominal_long_axis: Axis::X,
            square_ratio: 1.1,
            image_width: 128,
            image_height: 128,
            sim_part_long_mm: 1.6,
            sim_part_short_mm: 0.8,
            sim_background: 30,
            sim_foreground: 200,
            sim_noise_levels: 0,
            sim_blur_px: 0.0,
            sim_salt_pepper: 0.0,
            sim_gradient_levels: 0.0,
            sim_failure_rate: 0.0,
            sim_failure_kind: FailureKind::Blank,
        }
    }
}

fn mask_numbers(line: usize, key: &str, v: &str, words: &[&str]) -> Result<Vec<f64>, PnpError> {
    words
        .iter()
        .map(|w| {
            w.parse::<f64>()
                .ok()
                .filter(|x: &f64| x.is_finite())
                .ok_or_else(|| bad(line, key, v, "none, rect x0 y0 x1 y1 or circle cx cy r"))
        })
        .collect()
}

fn parse_mask(line: usize, key: &str, v: &str) -> Result<Mask, PnpError> {
    let shape = "none, rect x0 y0 x1 y1 or circle cx cy r";
    let words: Vec<&str> = v.split_whitespace().collect();
    match words.first().map(|w| w.to_ascii_lowercase()).as_deref() {
        Some("none") if words.len() == 1 => Ok(Mask::None),
        Some("rect") if words.len() == 5 => {
            let n = mask_numbers(line, key, v, &words[1..])?;
            let whole = n
                .iter()
                .all(|x| x.fract() == 0.0 && (0.0..=100_000.0).contains(x));
            if !whole || n[0] >= n[2] || n[1] >= n[3] {
                return Err(bad(
                    line,
                    key,
                    v,
                    "a rectangle of whole pixels with x0 below x1 and y0 below y1",
                ));
            }
            Ok(Mask::Rect {
                x0: n[0] as usize,
                y0: n[1] as usize,
                x1: n[2] as usize,
                y1: n[3] as usize,
            })
        }
        Some("circle") if words.len() == 4 => {
            let n = mask_numbers(line, key, v, &words[1..])?;
            if !n.iter().all(|x| x.abs() <= 100_000.0) || n[2] < 0.5 {
                return Err(bad(
                    line,
                    key,
                    v,
                    "a circle with a radius of at least half a pixel",
                ));
            }
            Ok(Mask::Circle {
                cx: n[0],
                cy: n[1],
                r: n[2],
            })
        }
        _ => Err(bad(line, key, v, shape)),
    }
}

impl VisionConfig {
    /// Reads a vision file. A missing key keeps its default; the result is checked as a whole.
    pub fn parse(text: &str) -> Result<VisionConfig, PnpError> {
        if text.len() > MAX_VISION_BYTES {
            return Err(PnpError::new(
                Code::FileTooBig,
                format!("the vision settings are larger than {MAX_VISION_BYTES} bytes"),
            ));
        }
        let mut cfg = VisionConfig::default();
        let mut seen: HashSet<String> = HashSet::new();
        for (i, raw) in text.trim_start_matches('\u{feff}').lines().enumerate() {
            let line = i + 1;
            let t = raw.trim();
            if t.is_empty() || t.starts_with('#') {
                continue;
            }
            if t.chars().count() > MAX_LINE_CHARS {
                return Err(PnpError::new(
                    Code::ConfigSyntax,
                    format!("line {line}: longer than {MAX_LINE_CHARS} characters"),
                ));
            }
            let Some((k, v)) = t.split_once('=') else {
                return Err(PnpError::new(
                    Code::ConfigSyntax,
                    format!("line {line}: '{t}' is not key = value"),
                ));
            };
            let (key, value) = (k.trim().to_ascii_lowercase(), v.trim());
            if !seen.insert(key.clone()) {
                return Err(PnpError::new(
                    Code::ConfigDuplicateKey,
                    format!("line {line}: '{key}' is written twice"),
                ));
            }
            cfg.set(&key, value, line)?;
        }
        cfg.validate()?;
        Ok(cfg)
    }

    fn set(&mut self, key: &str, v: &str, line: usize) -> Result<(), PnpError> {
        let n = |lo: f64, hi: f64| num(line, key, v, lo, hi);
        match key {
            "schema_version" => {
                let s = int(line, key, v, 1, 1_000_000)? as u32;
                if s > VISION_SCHEMA_VERSION {
                    return Err(PnpError::new(
                        Code::ConfigSchemaNewer,
                        format!("line {line}: schema_version {s}, this program reads up to {VISION_SCHEMA_VERSION}"),
                    ));
                }
                self.schema_version = s;
            }
            "mm_per_px" => self.mm_per_px = n(0.001, 10.0)?,
            "mask" => self.mask = parse_mask(line, key, v)?,
            "filter" => {
                self.filter = match v.to_ascii_lowercase().as_str() {
                    "none" => Filter::None,
                    "median3" => Filter::Median3,
                    _ => return Err(bad(line, key, v, "none or median3")),
                }
            }
            "filter_passes" => self.filter_passes = int(line, key, v, 1, 5)? as u32,
            "threshold_mode" => {
                self.threshold_mode = match v.to_ascii_lowercase().as_str() {
                    "fixed" => ThresholdMode::Fixed,
                    "otsu" => ThresholdMode::Otsu,
                    _ => return Err(bad(line, key, v, "fixed or otsu")),
                }
            }
            "threshold" => self.threshold = int(line, key, v, 0, 255)? as u8,
            "part_is_dark" => {
                self.part_is_dark = match v.to_ascii_lowercase().as_str() {
                    "yes" | "true" | "on" | "1" => true,
                    "no" | "false" | "off" | "0" => false,
                    _ => return Err(bad(line, key, v, "yes or no")),
                }
            }
            "min_area_px" => self.min_area_px = int(line, key, v, 1, 10_000_000)? as usize,
            "max_area_px" => self.max_area_px = int(line, key, v, 1, 10_000_000)? as usize,
            "nominal_long_axis" => {
                self.nominal_long_axis = match v.to_ascii_lowercase().as_str() {
                    "x" => Axis::X,
                    "y" => Axis::Y,
                    _ => return Err(bad(line, key, v, "x or y")),
                }
            }
            "square_ratio" => self.square_ratio = n(1.0, 3.0)?,
            "image_width" => self.image_width = int(line, key, v, 16, 1024)? as usize,
            "image_height" => self.image_height = int(line, key, v, 16, 1024)? as usize,
            "sim_part_long_mm" => self.sim_part_long_mm = n(0.05, 50.0)?,
            "sim_part_short_mm" => self.sim_part_short_mm = n(0.05, 50.0)?,
            "sim_background" => self.sim_background = int(line, key, v, 0, 255)? as u8,
            "sim_foreground" => self.sim_foreground = int(line, key, v, 0, 255)? as u8,
            "sim_noise_levels" => self.sim_noise_levels = int(line, key, v, 0, 127)? as u32,
            "sim_blur_px" => self.sim_blur_px = n(0.0, 10.0)?,
            "sim_salt_pepper" => self.sim_salt_pepper = n(0.0, 0.5)?,
            "sim_gradient_levels" => self.sim_gradient_levels = n(-127.0, 127.0)?,
            "sim_failure_rate" => self.sim_failure_rate = n(0.0, 1.0)?,
            "sim_failure_kind" => {
                self.sim_failure_kind = FailureKind::parse(v)
                    .ok_or_else(|| bad(line, key, v, "blank, dark, glare or mix"))?
            }
            _ => {
                return Err(PnpError::new(
                    Code::ConfigUnknownKey,
                    format!("line {line}: '{key}' is not a setting of the vision"),
                ))
            }
        }
        Ok(())
    }

    /// The checks that look at more than one setting.
    pub fn validate(&self) -> Result<(), PnpError> {
        let unsafe_setting = |m: String| Err(PnpError::new(Code::UnsafeSetting, m));
        if self.min_area_px > self.max_area_px {
            return unsafe_setting(format!(
                "min_area_px {} is above max_area_px {}",
                self.min_area_px, self.max_area_px
            ));
        }
        if self.sim_part_short_mm > self.sim_part_long_mm {
            return unsafe_setting(format!(
                "sim_part_short_mm {} is above sim_part_long_mm {}",
                self.sim_part_short_mm, self.sim_part_long_mm
            ));
        }
        if self.sim_foreground == self.sim_background {
            return unsafe_setting(
                "sim_foreground and sim_background are the same grey: the part could not be seen"
                    .to_string(),
            );
        }
        Ok(())
    }
}

/// The most rows of a table of vision profiles.
pub const MAX_PROFILE_ROWS: usize = 5000;

/// Settings of the look that differ for a package or for one part (a value in a package). The table has the columns `package,value,key,setting`: the key is one of the vision file (all
/// but `schema_version` and `mm_per_px`, which belong to the camera), an empty value stands for every part of the package. A row of a part wins over a row of its package, which wins
/// over the settings of the camera. Every mix the table can give is checked when it is read.
#[derive(Debug, Clone, PartialEq)]
pub struct Profiles {
    base: VisionConfig,
    /// `(package, value, key, setting, line)`, the package and the value in lower case.
    rows: Vec<(String, String, String, String, usize)>,
}

impl Profiles {
    pub fn parse(text: &str, base: &VisionConfig) -> Result<Profiles, PnpError> {
        if text.len() > MAX_VISION_BYTES {
            return Err(PnpError::new(
                Code::FileTooBig,
                format!("the vision profiles are larger than {MAX_VISION_BYTES} bytes"),
            ));
        }
        let text = text.trim_start_matches('\u{feff}');
        let kept: Vec<&str> = text
            .lines()
            .map(|l| {
                if l.trim_start().starts_with('#') {
                    ""
                } else {
                    l
                }
            })
            .collect();
        let kept = kept.join("\n");
        let wrong = |line: usize, what: String| {
            PnpError::new(Code::ConfigSyntax, format!("line {line}: {what}"))
        };
        let head = kept.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
        let records =
            crate::parts::read_records_numbered(&kept, crate::parts::detect_delimiter(head))
                .map_err(|(line, e)| wrong(line, e))?;
        let mut records = records.into_iter();
        let header: Vec<String> = records
            .next()
            .map(|r| r.1.iter().map(|h| h.trim().to_ascii_lowercase()).collect())
            .unwrap_or_default();
        if header != ["package", "value", "key", "setting"] {
            return Err(wrong(1, "the header is package,value,key,setting".into()));
        }
        let mut profiles = Profiles {
            base: base.clone(),
            rows: Vec::new(),
        };
        for (line, record) in records {
            let [package, value, key, setting] = record.as_slice() else {
                return Err(wrong(line, format!("{} fields, not 4", record.len())));
            };
            let (package, value) = (
                package.trim().to_ascii_lowercase(),
                value.trim().to_ascii_lowercase(),
            );
            let key = key.trim().to_ascii_lowercase();
            if package.is_empty() {
                return Err(wrong(line, "the package is empty".into()));
            }
            if key == "schema_version" || key == "mm_per_px" {
                return Err(wrong(
                    line,
                    format!("'{key}' belongs to the camera, not to a part"),
                ));
            }
            if profiles
                .rows
                .iter()
                .any(|r| r.0 == package && r.1 == value && r.2 == key)
            {
                return Err(wrong(
                    line,
                    format!("'{key}' is written twice for this part"),
                ));
            }
            if profiles.rows.len() >= MAX_PROFILE_ROWS {
                return Err(wrong(line, format!("more than {MAX_PROFILE_ROWS} rows")));
            }
            base.clone().set(&key, setting.trim(), line)?;
            profiles
                .rows
                .push((package, value, key, setting.trim().to_string(), line));
        }
        for row in &profiles.rows {
            profiles.for_part(&row.0, &row.1).validate()?;
        }
        Ok(profiles)
    }

    /// The settings of the look at a part of `package` and `value` (any case).
    pub fn for_part(&self, package: &str, value: &str) -> VisionConfig {
        let (package, value) = (
            package.trim().to_ascii_lowercase(),
            value.trim().to_ascii_lowercase(),
        );
        let mut cfg = self.base.clone();
        let of_package = self
            .rows
            .iter()
            .filter(|r| r.0 == package && r.1.is_empty());
        let of_part = self
            .rows
            .iter()
            .filter(|r| r.0 == package && !r.1.is_empty() && r.1 == value);
        for row in of_package.chain(of_part) {
            // every row was taken when the table was read
            let _ = cfg.set(&row.2, &row.3, row.4);
        }
        cfg
    }
}

/// Draws several parts that lie loose in one picture: each at its place and turn, over one background. `evidence = simulator`.
pub fn render_loose(cfg: &VisionConfig, truths: &[Offset], rng: &mut Rng) -> Image {
    let mut out = Image::new(cfg.image_width, cfg.image_height, cfg.sim_background);
    let ground = i32::from(cfg.sim_background);
    for truth in truths {
        let one = render(cfg, *truth, rng);
        for (kept, seen) in out.pixels.iter_mut().zip(&one.pixels) {
            if (i32::from(*seen) - ground).abs() > (i32::from(*kept) - ground).abs() {
                *kept = *seen;
            }
        }
    }
    out
}

/// A picture in grey levels, row by row, the first row on top.
#[derive(Debug, Clone, PartialEq)]
pub struct Image {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

impl Image {
    /// A picture of one grey.
    pub fn new(width: usize, height: usize, grey: u8) -> Image {
        Image {
            width,
            height,
            pixels: vec![grey; width * height],
        }
    }

    pub fn get(&self, x: usize, y: usize) -> u8 {
        self.pixels[y * self.width + x]
    }

    pub fn set(&mut self, x: usize, y: usize, grey: u8) {
        self.pixels[y * self.width + x] = grey;
    }

    /// Paints the pixels from `x0` up to, not including, `x1`, and from `y0` up to, not including, `y1`, that are inside the picture.
    pub fn fill_rect(&mut self, x0: usize, y0: usize, x1: usize, y1: usize, grey: u8) {
        for y in y0..y1.min(self.height) {
            for x in x0..x1.min(self.width) {
                self.set(x, y, grey);
            }
        }
    }
}

/// The picture that a camera under the nozzle would give of a part whose middle is `truth.dx_mm` to the right of and `truth.dy_mm` above the axis of the nozzle, turned `truth.rotation_deg`
/// counter-clockwise: the part is `sim_foreground` and the rest `sim_background`, plus the noise (every pixel moves by up to `sim_noise_levels` levels either way). A pixel is the part
/// when its middle is inside the rectangle. One number is drawn from `rng` for every pixel whatever the settings, in the order of the pixels, so that a setting does not move the noise
/// of the others. What makes the picture less perfect is off by default and is drawn after that noise or before the picture: an uneven light (`sim_gradient_levels`), a blur
/// (`sim_blur_px`), pixels that turn black or white (`sim_salt_pepper`) and, for a share of the pictures (`sim_failure_rate`), a spoilt one (`sim_failure_kind`).
pub fn render(cfg: &VisionConfig, truth: Offset, rng: &mut Rng) -> Image {
    let (w, h) = (cfg.image_width, cfg.image_height);
    let mut img = Image::new(w, h, cfg.sim_background);
    let theta: f64 = truth.rotation_deg.to_radians();
    let (sn, cs) = theta.sin_cos();
    let (half_long, half_short): (f64, f64) =
        (cfg.sim_part_long_mm / 2.0, cfg.sim_part_short_mm / 2.0);
    let (half_u, half_v) = match cfg.nominal_long_axis {
        Axis::X => (half_long, half_short),
        Axis::Y => (half_short, half_long),
    };
    // a spoilt picture: decided first, and only when failures are on, so that a picture of a job without them is the one it always was
    let spoilt = if cfg.sim_failure_rate > 0.0 && rng.next_f64() < cfg.sim_failure_rate {
        Some(match cfg.sim_failure_kind {
            FailureKind::Mix => match (rng.next_f64() * 3.0) as usize {
                0 => FailureKind::Blank,
                1 => FailureKind::Dark,
                _ => FailureKind::Glare,
            },
            kind => kind,
        })
    } else {
        None
    };
    let mut clean = vec![0.0f64; w * h];
    for iy in 0..h {
        for ix in 0..w {
            let x_mm: f64 = (ix as f64 + 0.5 - w as f64 / 2.0) * cfg.mm_per_px - truth.dx_mm;
            let y_mm: f64 = (h as f64 / 2.0 - iy as f64 - 0.5) * cfg.mm_per_px - truth.dy_mm;
            let u: f64 = x_mm * cs + y_mm * sn;
            let v: f64 = -x_mm * sn + y_mm * cs;
            let inside = u.abs() <= half_u && v.abs() <= half_v;
            let base = match spoilt {
                Some(FailureKind::Dark) => f64::from(cfg.sim_background) / 4.0,
                Some(FailureKind::Glare) => 255.0,
                Some(_) => f64::from(cfg.sim_background),
                None if inside => f64::from(cfg.sim_foreground),
                None => f64::from(cfg.sim_background),
            };
            let light = cfg.sim_gradient_levels * ((ix as f64 + 0.5) / w as f64 - 0.5);
            clean[iy * w + ix] = base + light;
        }
    }
    if cfg.sim_blur_px > 0.0 {
        blur(&mut clean, w, h, cfg.sim_blur_px);
    }
    for iy in 0..h {
        for ix in 0..w {
            let shift: f64 = (2.0 * rng.next_f64() - 1.0) * f64::from(cfg.sim_noise_levels);
            let grey = (clean[iy * w + ix] + shift.round()).clamp(0.0, 255.0);
            img.set(ix, iy, grey as u8);
        }
    }
    if cfg.sim_salt_pepper > 0.0 {
        for iy in 0..h {
            for ix in 0..w {
                if rng.next_f64() < cfg.sim_salt_pepper {
                    img.set(ix, iy, if rng.next_f64() < 0.5 { 0 } else { 255 });
                }
            }
        }
    }
    img
}

/// A Gaussian blur of `sigma` pixels on `values` (`w` by `h`), in two passes; the edge of the picture repeats itself.
fn blur(values: &mut [f64], w: usize, h: usize, sigma: f64) {
    let radius = (3.0 * sigma).ceil().max(1.0) as i64;
    let mut kernel: Vec<f64> = (-radius..=radius)
        .map(|i| (-((i * i) as f64) / (2.0 * sigma * sigma)).exp())
        .collect();
    let total: f64 = kernel.iter().sum();
    for k in &mut kernel {
        *k /= total;
    }
    let mut tmp = vec![0.0f64; w * h];
    for y in 0..h {
        for x in 0..w {
            let mut s = 0.0;
            for (k, weight) in kernel.iter().enumerate() {
                let xx = (x as i64 + k as i64 - radius).clamp(0, w as i64 - 1) as usize;
                s += weight * values[y * w + xx];
            }
            tmp[y * w + x] = s;
        }
    }
    for y in 0..h {
        for x in 0..w {
            let mut s = 0.0;
            for (k, weight) in kernel.iter().enumerate() {
                let yy = (y as i64 + k as i64 - radius).clamp(0, h as i64 - 1) as usize;
                s += weight * tmp[yy * w + x];
            }
            values[y * w + x] = s;
        }
    }
}

/// The median of the 3 x 3 pixels around each pixel; the edge of the picture repeats itself.
pub fn median3(img: &Image) -> Image {
    let (w, h) = (img.width, img.height);
    if w == 0 || h == 0 {
        return img.clone();
    }
    let mut out = Image::new(w, h, 0);
    for y in 0..h {
        for x in 0..w {
            let mut around = [0u8; 9];
            for (k, slot) in around.iter_mut().enumerate() {
                let sx = (x + k % 3).saturating_sub(1).min(w - 1);
                let sy = (y + k / 3).saturating_sub(1).min(h - 1);
                *slot = img.get(sx, sy);
            }
            around.sort_unstable();
            out.set(x, y, around[4]);
        }
    }
    out
}

/// The level of Otsu for the pixels inside the mask: the level at which the pixels up to it and the pixels above it are the most apart (the largest variance between the two groups);
/// the lowest level wins a tie. `None` when no level separates two groups (the picture has one grey only).
pub fn otsu_level(img: &Image, mask: &Mask) -> Option<u8> {
    let mut hist = [0u64; 256];
    let mut total: u64 = 0;
    for y in 0..img.height {
        for x in 0..img.width {
            if mask.contains(x, y) {
                hist[usize::from(img.get(x, y))] += 1;
                total += 1;
            }
        }
    }
    let sum_all: f64 = hist
        .iter()
        .enumerate()
        .map(|(i, &c)| i as f64 * c as f64)
        .sum();
    let (mut below, mut sum_below) = (0u64, 0.0f64);
    let (mut best, mut level): (f64, Option<u8>) = (0.0, None);
    for (t, &count) in hist.iter().enumerate().take(255) {
        below += count;
        sum_below += t as f64 * count as f64;
        if below == 0 {
            continue;
        }
        let above = total - below;
        if above == 0 {
            break;
        }
        let mean_below: f64 = sum_below / below as f64;
        let mean_above: f64 = (sum_all - sum_below) / above as f64;
        let diff: f64 = mean_below - mean_above;
        let between: f64 = below as f64 * above as f64 * diff * diff;
        if between > best {
            best = between;
            level = Some(t as u8);
        }
    }
    level
}

/// What the pipeline found.
#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    /// Where the part is from the axis of the nozzle, and how much it is turned.
    pub offset: Offset,
    /// The middle of the rectangle, in pixels from the corner of the picture.
    pub centre_px: (f64, f64),
    /// The sides of the rectangle in pixels, the long one first.
    pub long_px: f64,
    pub short_px: f64,
    /// The pixels of the spot.
    pub area_px: usize,
    /// The grey level used as the threshold.
    pub threshold: u8,
}

fn spots(part: &[bool], w: usize, h: usize) -> (Vec<u32>, Vec<usize>) {
    let mut label = vec![0u32; w * h];
    let mut areas: Vec<usize> = Vec::new();
    let mut stack: Vec<usize> = Vec::new();
    for start in 0..w * h {
        if !part[start] || label[start] != 0 {
            continue;
        }
        areas.push(0);
        let id = areas.len() as u32;
        label[start] = id;
        stack.push(start);
        while let Some(p) = stack.pop() {
            areas[id as usize - 1] += 1;
            let (x, y) = ((p % w) as i64, (p / w) as i64);
            for dy in -1i64..=1 {
                for dx in -1i64..=1 {
                    let (nx, ny) = (x + dx, y + dy);
                    if nx < 0 || ny < 0 || nx >= w as i64 || ny >= h as i64 {
                        continue;
                    }
                    let q = ny as usize * w + nx as usize;
                    if part[q] && label[q] == 0 {
                        label[q] = id;
                        stack.push(q);
                    }
                }
            }
        }
    }
    (label, areas)
}

fn cross(o: (i64, i64), a: (i64, i64), b: (i64, i64)) -> i64 {
    (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0)
}

/// The convex hull of points with whole coordinates (the monotone chain), without the points on a side.
fn hull(mut points: Vec<(i64, i64)>) -> Vec<(i64, i64)> {
    points.sort_unstable();
    points.dedup();
    if points.len() < 3 {
        return points;
    }
    let mut lower: Vec<(i64, i64)> = Vec::new();
    for &p in &points {
        while lower.len() >= 2 && cross(lower[lower.len() - 2], lower[lower.len() - 1], p) <= 0 {
            lower.pop();
        }
        lower.push(p);
    }
    let mut upper: Vec<(i64, i64)> = Vec::new();
    for &p in points.iter().rev() {
        while upper.len() >= 2 && cross(upper[upper.len() - 2], upper[upper.len() - 1], p) <= 0 {
            upper.pop();
        }
        upper.push(p);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

/// The rectangle of the smallest area that holds the points of a hull, turned: one of its sides lies along a side of the hull.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub centre: (f64, f64),
    pub long: f64,
    pub short: f64,
    /// The direction of the long side, in degrees from the x axis of the picture towards its y axis (down), from -90 (not included) to 90.
    pub long_deg: f64,
    /// The direction of a side of the rectangle in degrees (any of the four), found for the search, from -180 to 180.
    side_deg: f64,
}

/// A number brought into `period / 2` either way of 0: from minus half the period (not included) to half the period.
pub fn wrap(angle: f64, period: f64) -> f64 {
    let r: f64 = angle.rem_euclid(period);
    if r > period / 2.0 {
        r - period
    } else {
        r
    }
}

/// The smallest rectangle, turned, that holds all the points; `None` for fewer than three points that do not lie on a line.
pub fn min_area_rect(points: &[(i64, i64)]) -> Option<Rect> {
    let h = hull(points.to_vec());
    if h.len() < 3 {
        return None;
    }
    let mut best: Option<(f64, Rect)> = None;
    for i in 0..h.len() {
        let (p, q) = (h[i], h[(i + 1) % h.len()]);
        let (ex, ey): (f64, f64) = ((q.0 - p.0) as f64, (q.1 - p.1) as f64);
        let len: f64 = ex.hypot(ey);
        if len == 0.0 {
            continue;
        }
        let (d, n) = ((ex / len, ey / len), (-ey / len, ex / len));
        let (mut u0, mut u1, mut v0, mut v1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
        for &(px, py) in &h {
            let (x, y): (f64, f64) = (px as f64, py as f64);
            let u: f64 = x * d.0 + y * d.1;
            let v: f64 = x * n.0 + y * n.1;
            u0 = u0.min(u);
            u1 = u1.max(u);
            v0 = v0.min(v);
            v1 = v1.max(v);
        }
        let (wu, wv): (f64, f64) = (u1 - u0, v1 - v0);
        let area: f64 = wu * wv;
        if best.as_ref().is_none_or(|(a, _)| area < *a - 1e-9) {
            let side_deg: f64 = ey.atan2(ex).to_degrees();
            let (uc, vc): (f64, f64) = ((u0 + u1) / 2.0, (v0 + v1) / 2.0);
            let long_deg: f64 = wrap(if wu >= wv { side_deg } else { side_deg + 90.0 }, 180.0);
            best = Some((
                area,
                Rect {
                    centre: (uc * d.0 + vc * n.0, uc * d.1 + vc * n.1),
                    long: wu.max(wv),
                    short: wu.min(wv),
                    long_deg,
                    side_deg,
                },
            ));
        }
    }
    best.map(|(_, r)| r)
}

/// The pixels of the spot `id` as the corners of its pixels (the picture is a grid of squares whose corners have whole coordinates), reduced to the ends of every row, which have the same hull.
fn spot_corners(label: &[u32], id: u32, w: usize, h: usize) -> Vec<(i64, i64)> {
    let mut corners = Vec::new();
    for y in 0..h {
        let row = &label[y * w..(y + 1) * w];
        let first = row.iter().position(|&l| l == id);
        let last = row.iter().rposition(|&l| l == id);
        if let (Some(a), Some(b)) = (first, last) {
            let (x0, x1, y0, y1) = (a as i64, b as i64 + 1, y as i64, y as i64 + 1);
            corners.extend([(x0, y0), (x0, y1), (x1, y0), (x1, y1)]);
        }
    }
    corners
}

/// The steps before the spots: the mask, the filter and the threshold. Gives which pixels are the part and the level that was used.
fn binarize(cfg: &VisionConfig, img: &Image) -> Result<(Vec<bool>, u8), PnpError> {
    let (w, h) = (img.width, img.height);
    if w == 0 || h == 0 || img.pixels.len() != w * h {
        return Err(PnpError::new(
            Code::VisionNotFound,
            "the picture has no pixels",
        ));
    }
    let mut grey = img.clone();
    if cfg.filter == Filter::Median3 {
        for _ in 0..cfg.filter_passes {
            grey = median3(&grey);
        }
    }
    let level = match cfg.threshold_mode {
        ThresholdMode::Fixed => cfg.threshold,
        ThresholdMode::Otsu => otsu_level(&grey, &cfg.mask).ok_or_else(|| {
            PnpError::new(
                Code::VisionNotFound,
                "the picture has one grey only: nothing tells the part from the background",
            )
        })?,
    };
    let mut part = vec![false; w * h];
    for y in 0..h {
        for x in 0..w {
            if cfg.mask.contains(x, y) {
                let g = grey.get(x, y);
                part[y * w + x] = if cfg.part_is_dark {
                    g <= level
                } else {
                    g > level
                };
            }
        }
    }
    Ok((part, level))
}

/// Measures the spot `id` (of `area` pixels) as the reading of a part: its turned rectangle, its turn and where it is from the axis of the nozzle.
fn reading_of(
    cfg: &VisionConfig,
    label: &[u32],
    id: u32,
    area: usize,
    w: usize,
    h: usize,
    level: u8,
) -> Result<Reading, PnpError> {
    let rect = min_area_rect(&spot_corners(label, id, w, h)).ok_or_else(|| {
        PnpError::new(
            Code::VisionNotFound,
            "the spot is too thin to be a rectangle",
        )
    })?;
    Ok(Reading {
        offset: offset_of_rect(cfg, &rect, w, h),
        centre_px: rect.centre,
        long_px: rect.long,
        short_px: rect.short,
        area_px: area,
        threshold: level,
    })
}

/// Where the rectangle of a part is from the axis of the nozzle and how much it is turned, its points in the pixels of a picture of `w` by `h` taken on the axis.
fn offset_of_rect(cfg: &VisionConfig, rect: &Rect, w: usize, h: usize) -> Offset {
    let ratio: f64 = rect.long / rect.short;
    // the turn is read in the frame of the machine (the second axis points up), so its sign changes
    let rotation_deg = if ratio < cfg.square_ratio {
        wrap(-rect.side_deg, 90.0)
    } else {
        let machine: f64 = -rect.long_deg;
        match cfg.nominal_long_axis {
            Axis::X => wrap(machine, 180.0),
            Axis::Y => wrap(machine - 90.0, 180.0),
        }
    };
    Offset {
        dx_mm: (rect.centre.0 - w as f64 / 2.0) * cfg.mm_per_px,
        dy_mm: (h as f64 / 2.0 - rect.centre.1) * cfg.mm_per_px,
        rotation_deg,
    }
}

/// The most pictures of one part that are drawn and joined into one measure.
pub const MAX_TILES: usize = 64;

/// One of the pictures of a part bigger than the camera: how far right and up of the axis of the nozzle it was taken, in whole pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct Tile {
    pub right_px: i64,
    pub up_px: i64,
    pub image: Image,
}

/// Draws the pictures of `plan` of a part that lies as `truth` says, the head going to the whole pixel nearest to each place of the plan. `None` for more than `MAX_TILES` pictures.
/// `evidence = simulator`.
pub fn render_tiles(
    cfg: &VisionConfig,
    plan: &ShotPlan,
    truth: Offset,
    rng: &mut Rng,
) -> Option<Vec<Tile>> {
    if plan.shots.len() > MAX_TILES {
        return None;
    }
    let tiles = plan
        .shots
        .iter()
        .map(|&(x, y)| {
            let right_px = (x / cfg.mm_per_px).round() as i64;
            let up_px = (y / cfg.mm_per_px).round() as i64;
            let seen = Offset {
                dx_mm: truth.dx_mm - right_px as f64 * cfg.mm_per_px,
                dy_mm: truth.dy_mm - up_px as f64 * cfg.mm_per_px,
                rotation_deg: truth.rotation_deg,
            };
            Tile {
                right_px,
                up_px,
                image: render(cfg, seen, rng),
            }
        })
        .collect();
    Some(tiles)
}

/// What the joined pictures say of a part.
#[derive(Debug, Clone, PartialEq)]
pub struct Joined {
    pub offset: Offset,
    pub long_mm: f64,
    pub short_mm: f64,
    /// The pictures in which a piece of the part was seen.
    pub tiles_with_part: usize,
}

/// Measures a part from several pictures of it: the pixels of the part of every picture (spots of at least `min_area_px`, so `max_area_px` is not used) are put where the head was, and
/// the smallest rectangle that holds them all is the part. It needs a fixed threshold and no mask, since a picture that is all part or all background has one grey only. A part that
/// reaches the edge of the area that the pictures cover is refused (`PHOENIX-PNP-038`): some of it may not have been seen. A spoilt picture can make the part look smaller or bigger,
/// so the size has to be compared with the one that is expected.
pub fn measure_joined(cfg: &VisionConfig, tiles: &[Tile]) -> Result<Joined, PnpError> {
    if cfg.threshold_mode != ThresholdMode::Fixed || cfg.mask != Mask::None {
        return Err(PnpError::new(
            Code::UnsafeSetting,
            "joined pictures need threshold_mode = fixed and mask = none",
        ));
    }
    let Some(first) = tiles.first() else {
        return Err(PnpError::new(Code::VisionNotFound, "there is no picture"));
    };
    let (w, h) = (first.image.width, first.image.height);
    if tiles
        .iter()
        .any(|t| t.image.width != w || t.image.height != h)
    {
        return Err(PnpError::new(
            Code::VisionNotFound,
            "the pictures do not have one size",
        ));
    }
    let left = tiles.iter().map(|t| t.right_px).min().unwrap_or(0);
    let right = tiles.iter().map(|t| t.right_px).max().unwrap_or(0) + w as i64;
    let top = tiles.iter().map(|t| -t.up_px).min().unwrap_or(0);
    let bottom = tiles.iter().map(|t| -t.up_px).max().unwrap_or(0) + h as i64;
    let mut points: Vec<(i64, i64)> = Vec::new();
    let mut tiles_with_part = 0usize;
    for tile in tiles {
        let (part, _) = binarize(cfg, &tile.image)?;
        let (label, areas) = spots(&part, w, h);
        let before = points.len();
        for (i, _) in areas
            .iter()
            .enumerate()
            .filter(|(_, &a)| a >= cfg.min_area_px)
        {
            points.extend(
                spot_corners(&label, i as u32 + 1, w, h)
                    .into_iter()
                    .map(|(x, y)| (x + tile.right_px, y - tile.up_px)),
            );
        }
        if points.len() > before {
            tiles_with_part += 1;
        }
    }
    if points
        .iter()
        .any(|&(x, y)| x <= left || x >= right || y <= top || y >= bottom)
    {
        return Err(PnpError::new(
            Code::VisionAreaOutOfRange,
            "the part reaches the edge of the area that the pictures cover",
        ));
    }
    let rect = min_area_rect(&points).ok_or_else(|| {
        PnpError::new(
            Code::VisionNotFound,
            "no part is seen in any of the pictures",
        )
    })?;
    Ok(Joined {
        offset: offset_of_rect(cfg, &rect, w, h),
        long_mm: rect.long * cfg.mm_per_px,
        short_mm: rect.short * cfg.mm_per_px,
        tiles_with_part,
    })
}

/// Measures the part in a picture with the steps of the settings. The mistakes are `PHOENIX-PNP-037` (no spot of the size of the part), `038` (the one spot has an area out of the range, or
/// is cut by the edge of the picture) and `039` (more than one spot could be the part).
pub fn measure_image(cfg: &VisionConfig, img: &Image) -> Result<Reading, PnpError> {
    let (w, h) = (img.width, img.height);
    let (part, level) = binarize(cfg, img)?;
    let (label, areas) = spots(&part, w, h);
    let mut candidates: Vec<(usize, u32)> = areas
        .iter()
        .enumerate()
        .filter(|(_, &a)| a >= cfg.min_area_px)
        .map(|(i, &a)| (a, i as u32 + 1))
        .collect();
    if candidates.is_empty() {
        let largest = areas.iter().max().copied().unwrap_or(0);
        return Err(PnpError::new(
            Code::VisionNotFound,
            format!(
                "no spot of at least {} pixels (the largest has {largest})",
                cfg.min_area_px
            ),
        ));
    }
    if candidates.len() > 1 {
        candidates.sort_unstable_by(|a, b| b.cmp(a));
        let list: Vec<String> = candidates.iter().take(5).map(|c| c.0.to_string()).collect();
        return Err(PnpError::new(
            Code::VisionSeveralSpots,
            format!(
                "{} spots of at least {} pixels, the largest have {}",
                candidates.len(),
                cfg.min_area_px,
                list.join(", ")
            ),
        ));
    }
    let (area, id) = candidates[0];
    if area > cfg.max_area_px {
        return Err(PnpError::new(
            Code::VisionAreaOutOfRange,
            format!(
                "the spot has {area} pixels, the part can have {} to {}",
                cfg.min_area_px, cfg.max_area_px
            ),
        ));
    }
    // a part cut by the edge is only partly seen: its middle and its angle would be those of the piece that is in the picture
    let cut = label
        .iter()
        .enumerate()
        .any(|(i, &l)| l == id && (i % w == 0 || i % w == w - 1 || i / w == 0 || i / w == h - 1));
    if cut {
        return Err(PnpError::new(
            Code::VisionAreaOutOfRange,
            "the part reaches the edge of the picture: it is only partly seen",
        ));
    }
    reading_of(cfg, &label, id, area, w, h, level)
}

/// A spot of a picture that the steps of the settings found: its middle in pixels from the corner of the picture, its pixels and whether it touches the border (a part cut by the
/// edge of the picture is only partly seen).
#[derive(Debug, Clone, PartialEq)]
pub struct Spot {
    pub centre_px: (f64, f64),
    pub area_px: usize,
    pub touches_edge: bool,
}

/// Every spot of at least `min_area_px` pixels, the ones nearest to the middle of the picture first (a tie by the first row, then the first column). The steps are those of
/// `measure_image` (mask, filter, threshold); unlike it, any number of spots is an answer, not a mistake.
pub fn find_spots(cfg: &VisionConfig, img: &Image) -> Result<Vec<Spot>, PnpError> {
    Ok(spots_of(cfg, img)?.0.into_iter().map(|f| f.1).collect())
}

/// The spots with the label of each one, the labels of the pixels and the threshold that was used, so that a reader of one spot can measure it.
type Found = (Vec<(u32, Spot)>, Vec<u32>, u8);

fn spots_of(cfg: &VisionConfig, img: &Image) -> Result<Found, PnpError> {
    let (w, h) = (img.width, img.height);
    let (part, level) = binarize(cfg, img)?;
    let (label, areas) = spots(&part, w, h);
    let n = areas.len();
    let (mut sx, mut sy) = (vec![0.0f64; n], vec![0.0f64; n]);
    let mut edge = vec![false; n];
    for y in 0..h {
        for x in 0..w {
            let l = label[y * w + x];
            if l == 0 {
                continue;
            }
            let i = l as usize - 1;
            sx[i] += x as f64 + 0.5;
            sy[i] += y as f64 + 0.5;
            if x == 0 || y == 0 || x + 1 == w || y + 1 == h {
                edge[i] = true;
            }
        }
    }
    let mut found: Vec<(u32, Spot)> = Vec::new();
    for (i, &a) in areas.iter().enumerate() {
        if a >= cfg.min_area_px {
            found.push((
                i as u32 + 1,
                Spot {
                    centre_px: (sx[i] / a as f64, sy[i] / a as f64),
                    area_px: a,
                    touches_edge: edge[i],
                },
            ));
        }
    }
    let (mx, my) = (w as f64 / 2.0, h as f64 / 2.0);
    let dist = |s: &Spot| (s.centre_px.0 - mx).powi(2) + (s.centre_px.1 - my).powi(2);
    found.sort_by(|a, b| {
        dist(&a.1)
            .total_cmp(&dist(&b.1))
            .then(a.1.centre_px.1.total_cmp(&b.1.centre_px.1))
            .then(a.1.centre_px.0.total_cmp(&b.1.centre_px.0))
    });
    Ok((found, label, level))
}

/// What a picture of parts that lie loose says: the parts that can be picked, in the order of the spots (the nearest to the middle first), and what was left out and why.
#[derive(Debug, Clone, PartialEq)]
pub struct LooseParts {
    /// The parts seen whole, each measured as `measure_image` measures one.
    pub pickable: Vec<Reading>,
    /// Spots bigger than the part can be: two parts that touch, or something else.
    pub touching: usize,
    /// Parts cut by the edge of the picture: seen only in part.
    pub cut_by_edge: usize,
    /// Spots of the size of a part that are too thin to be a rectangle.
    pub unreadable: usize,
}

/// Finds the parts that lie loose among others in a picture (a bulk tray) and measures each one that is whole and alone. `evidence = simulator`: the pictures are made in memory.
pub fn find_loose_parts(cfg: &VisionConfig, img: &Image) -> Result<LooseParts, PnpError> {
    let (list, label, level) = spots_of(cfg, img)?;
    let mut out = LooseParts {
        pickable: Vec::new(),
        touching: 0,
        cut_by_edge: 0,
        unreadable: 0,
    };
    for (id, spot) in &list {
        if spot.area_px > cfg.max_area_px {
            out.touching += 1;
        } else if spot.touches_edge {
            out.cut_by_edge += 1;
        } else {
            match reading_of(cfg, &label, *id, spot.area_px, img.width, img.height, level) {
                Ok(r) => out.pickable.push(r),
                Err(_) => out.unreadable += 1,
            }
        }
    }
    Ok(out)
}

/// The holes of a tape that a picture shows (spots of the size of a hole, whole), left to right, and the pitch they have in millimetres: the middle of the gaps between holes that
/// follow each other. A pitch is given only when two holes at least were seen.
#[derive(Debug, Clone, PartialEq)]
pub struct TapeHoles {
    pub centres_px: Vec<(f64, f64)>,
    pub pitch_mm: Option<f64>,
}

/// Finds the sprocket holes of a tape: the spots whose area is in the range of the settings and that are not cut by the edge, with `part_is_dark` saying whether a hole is darker or
/// lighter than the tape.
pub fn find_tape_holes(cfg: &VisionConfig, img: &Image) -> Result<TapeHoles, PnpError> {
    let mut centres: Vec<(f64, f64)> = find_spots(cfg, img)?
        .into_iter()
        .filter(|s| s.area_px <= cfg.max_area_px && !s.touches_edge)
        .map(|s| s.centre_px)
        .collect();
    centres.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut gaps: Vec<f64> = centres.windows(2).map(|w| w[1].0 - w[0].0).collect();
    gaps.sort_by(|a, b| a.total_cmp(b));
    let pitch_mm = if gaps.is_empty() {
        None
    } else {
        Some(gaps[gaps.len() / 2] * cfg.mm_per_px)
    };
    Ok(TapeHoles {
        centres_px: centres,
        pitch_mm,
    })
}

/// Whether the place of a changer (a rectangle of the picture, from `x0` up to, not including, `x1` and from `y0` up to `y1`) holds a nozzle: at least `min_fraction` of its pixels
/// are of the colour of a part in the steps of the settings. `min_fraction` must be above 0 and at most 1.
pub fn slot_occupied(
    cfg: &VisionConfig,
    img: &Image,
    rect: (usize, usize, usize, usize),
    min_fraction: f64,
) -> Result<bool, PnpError> {
    let (x0, y0, x1, y1) = rect;
    if !(min_fraction > 0.0 && min_fraction <= 1.0)
        || x1 <= x0
        || y1 <= y0
        || x1 > img.width
        || y1 > img.height
    {
        return Err(PnpError::new(
            Code::VisionNotFound,
            "the place of the changer is not inside the picture",
        ));
    }
    let (part, _) = binarize(cfg, img)?;
    let mut inside = 0usize;
    for y in y0..y1 {
        for x in x0..x1 {
            if part[y * img.width + x] {
                inside += 1;
            }
        }
    }
    Ok(inside as f64 >= min_fraction * ((x1 - x0) * (y1 - y0)) as f64)
}
