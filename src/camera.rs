// =============================================================================
// EH3D-PHOENIX-PNP - src/camera.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The model of a camera: how a picture relates to the machine. A pixel is `units_per_px` millimetres on the part, the picture can be turned and mirrored with respect to the axes of the
//! machine, the axis of the nozzle can be somewhere other than the middle of the picture (`offset`), and the lens can differ from what the software believes (`lens_scale`, `lens_k1`).
//! Nothing here draws or measures: the functions turn places into pixels and pixels into places, and the simulated camera uses them around the vision pipeline.
//!
//! Conventions. Pixel coordinates in this module are measured from the middle of the picture with the second axis pointing up, as the machine does: a pixel `(10, 5)` is ten pixels to the
//! right of and five above the middle. A place is in millimetres, in the frame of the machine, relative to the axis of the nozzle.
//!
//! * The software believes that a pixel is `units` millimetres (`units_per_px` of the model, or the size of the pixel of the pipeline when that is 0). The lens makes the true size of a
//!   pixel `units * lens_scale`, so a camera with `lens_scale` 1.02 under-reports every distance by that factor, and `lens_k1` bends the picture: a point at `d` millimetres from the middle
//!   of the picture (in the frame of the picture) is drawn at `d * (1 + lens_k1 * d * d)`. The software does not know about the bending.
//! * `to_machine` is what the software does (the believed place of a pixel); `to_pixels` is what the optics do (the pixel where a true place appears).

use crate::units::rotate_xy;

/// The point `d` (millimetres from the middle of the picture) whose bent image is `v`, for the bending `k1`: the length `r` with `r * (1 + k1 * r * r)` equal to that of `v`, found by
/// Newton's method (a bending that has no such length leaves `v` as it is).
pub(crate) fn unbend(v: (f64, f64), k1: f64) -> (f64, f64) {
    let target = v.0.hypot(v.1);
    if k1 == 0.0 || target == 0.0 {
        return v;
    }
    let mut r = target;
    for _ in 0..20 {
        let slope = 1.0 + 3.0 * k1 * r * r;
        if slope <= 1e-9 {
            return v;
        }
        let step = (r * (1.0 + k1 * r * r) - target) / slope;
        r -= step;
        if step.abs() < 1e-14 {
            break;
        }
    }
    if !r.is_finite() || r < 0.0 {
        return v;
    }
    let k = r / target;
    (v.0 * k, v.1 * k)
}

/// How a camera is set on the machine and how its lens differs from the ideal.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CameraModel {
    /// Millimetres on the part that the software believes a pixel is; 0 means the size the vision pipeline is set to.
    pub units_per_px: f64,
    /// Where the axis of the nozzle is in the picture, in millimetres from its middle, in the frame of the machine.
    pub offset_x_mm: f64,
    pub offset_y_mm: f64,
    /// How much the picture is turned counter-clockwise with respect to the axes of the machine, in degrees.
    pub rotation_deg: f64,
    /// The picture is mirrored left to right / upside down (after the turn).
    pub flip_x: bool,
    pub flip_y: bool,
    /// The true size of a pixel over the believed one.
    pub lens_scale: f64,
    /// The radial bending of the lens, per square millimetre.
    pub lens_k1: f64,
}

impl Default for CameraModel {
    fn default() -> Self {
        CameraModel {
            units_per_px: 0.0,
            offset_x_mm: 0.0,
            offset_y_mm: 0.0,
            rotation_deg: 0.0,
            flip_x: false,
            flip_y: false,
            lens_scale: 1.0,
            lens_k1: 0.0,
        }
    }
}

impl CameraModel {
    /// Whether the model changes nothing: the picture is in the frame of the machine, centred on the nozzle, with a perfect lens and the pixel size of the pipeline.
    pub fn is_default(&self) -> bool {
        *self == CameraModel::default()
    }

    /// The size of a pixel the software uses: the one of the model, or `pipeline_mm_per_px` when the model says 0.
    pub fn units(&self, pipeline_mm_per_px: f64) -> f64 {
        if self.units_per_px > 0.0 {
            self.units_per_px
        } else {
            pipeline_mm_per_px
        }
    }

    /// The frame of the picture to the frame of the machine for a vector: turn, then mirror.
    fn image_to_machine(&self, v: (f64, f64)) -> (f64, f64) {
        let v = (
            if self.flip_x { -v.0 } else { v.0 },
            if self.flip_y { -v.1 } else { v.1 },
        );
        rotate_xy(v.0, v.1, self.rotation_deg)
    }

    /// The frame of the machine to the frame of the picture for a vector (the inverse of `image_to_machine`).
    fn machine_to_image(&self, v: (f64, f64)) -> (f64, f64) {
        let v = rotate_xy(v.0, v.1, -self.rotation_deg);
        (
            if self.flip_x { -v.0 } else { v.0 },
            if self.flip_y { -v.1 } else { v.1 },
        )
    }

    /// The place, in millimetres from the axis of the nozzle in the frame of the machine, that the software believes a pixel is.
    pub fn to_machine(&self, px: (f64, f64), units: f64) -> (f64, f64) {
        let m = self.image_to_machine((px.0 * units, px.1 * units));
        (m.0 - self.offset_x_mm, m.1 - self.offset_y_mm)
    }

    /// The pixel where a true place (millimetres from the axis of the nozzle, in the frame of the machine) appears, with the lens as it is.
    pub fn to_pixels(&self, place: (f64, f64), units: f64) -> (f64, f64) {
        let d = self.machine_to_image((place.0 + self.offset_x_mm, place.1 + self.offset_y_mm));
        let bend = 1.0 + self.lens_k1 * (d.0 * d.0 + d.1 * d.1);
        let size = units * self.lens_scale;
        (d.0 * bend / size, d.1 * bend / size)
    }

    /// The place, in millimetres from the axis of the nozzle in the frame of the machine, of a pixel once the bending of the lens (`lens_k1`) is taken out: what a camera whose lens was
    /// calibrated reports. The pixel is taken to be `units` millimetres, as `to_machine` takes it, so `units` should be the true size of a pixel (the one `camera-pattern` finds).
    pub fn to_machine_corrected(&self, px: (f64, f64), units: f64) -> (f64, f64) {
        let v = (px.0 * units, px.1 * units);
        let d = unbend(v, self.lens_k1);
        let m = self.image_to_machine(d);
        (m.0 - self.offset_x_mm, m.1 - self.offset_y_mm)
    }

    /// What a camera whose lens was calibrated reports for a part that is truly at `place`: the optics, then the software that takes the bending out.
    pub fn read_corrected(&self, place: (f64, f64), units: f64) -> (f64, f64) {
        self.to_machine_corrected(self.to_pixels(place, units), units)
    }

    /// What the software reports for a part that is truly at `place`: the place goes through the optics and back through the software.
    pub fn read(&self, place: (f64, f64), units: f64) -> (f64, f64) {
        self.to_machine(self.to_pixels(place, units), units)
    }

    /// The turn of a part in the frame of the picture, for a part turned `deg` degrees in the frame of the machine.
    pub fn angle_to_image(&self, deg: f64) -> f64 {
        let mut a = deg - self.rotation_deg;
        if self.flip_x {
            a = 180.0 - a;
        }
        if self.flip_y {
            a = -a;
        }
        a
    }

    /// The turn of a part in the frame of the machine, for a part turned `deg` degrees in the frame of the picture (the inverse of `angle_to_image`).
    pub fn angle_to_machine(&self, deg: f64) -> f64 {
        let mut a = deg;
        if self.flip_y {
            a = -a;
        }
        if self.flip_x {
            a = 180.0 - a;
        }
        a + self.rotation_deg
    }
}

/// The most seconds of a wait that the timing of a picture accepts.
pub const MAX_CAPTURE_WAIT_S: f64 = 10.0;

/// When the camera takes a picture: how long after the head stopped (so that the picture has settled) and what the light does. `light_stays_on` keeps the light on for a whole batch of pictures
/// instead of switching it on and off for each one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CaptureTiming {
    pub settle_s: f64,
    pub light_warmup_s: f64,
    pub light_stays_on: bool,
}

impl Default for CaptureTiming {
    fn default() -> Self {
        CaptureTiming {
            settle_s: 0.15,
            light_warmup_s: 0.05,
            light_stays_on: true,
        }
    }
}

impl CaptureTiming {
    /// A timing whose waits are from 0 to `MAX_CAPTURE_WAIT_S` seconds.
    pub fn new(settle_s: f64, light_warmup_s: f64, light_stays_on: bool) -> Result<Self, String> {
        for (name, v) in [("settle", settle_s), ("light warm-up", light_warmup_s)] {
            if !v.is_finite() || !(0.0..=MAX_CAPTURE_WAIT_S).contains(&v) {
                return Err(format!(
                    "the {name} wait {v} is not from 0 to {MAX_CAPTURE_WAIT_S} seconds"
                ));
            }
        }
        Ok(CaptureTiming {
            settle_s,
            light_warmup_s,
            light_stays_on,
        })
    }
}

/// What happens at a time (seconds) when pictures are taken.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CaptureEvent {
    LightOn(f64),
    Picture(f64),
    LightOff(f64),
}

/// The events for a batch of pictures, one for each time the head stopped (in seconds, none before the one before it). The picture is taken `settle_s` after the head stopped, and
/// not before the light has warmed up when it was just switched on; with `light_stays_on` the light goes on once, at the first stop, and off after the last picture. The times of the
/// pictures never go back.
pub fn capture_schedule(stops: &[f64], t: &CaptureTiming) -> Result<Vec<CaptureEvent>, String> {
    if stops.iter().any(|s| !s.is_finite() || *s < 0.0) {
        return Err("a stop of the head has a time that is not a number of seconds".into());
    }
    if stops.windows(2).any(|w| w[1] < w[0]) {
        return Err("the stops of the head are not in order of time".into());
    }
    let mut out = Vec::new();
    let mut last_picture = 0.0f64;
    for (i, &stop) in stops.iter().enumerate() {
        let switches = !t.light_stays_on || i == 0;
        if switches {
            out.push(CaptureEvent::LightOn(stop));
        }
        let wait = if switches {
            t.settle_s.max(t.light_warmup_s)
        } else {
            t.settle_s
        };
        let at = (stop + wait).max(last_picture);
        out.push(CaptureEvent::Picture(at));
        last_picture = at;
        if !t.light_stays_on {
            out.push(CaptureEvent::LightOff(at));
        }
    }
    if t.light_stays_on && !stops.is_empty() {
        out.push(CaptureEvent::LightOff(last_picture));
    }
    Ok(out)
}

/// Where the pictures of a camera come from, as a person names it in a setting: the simulator (pictures made in memory), a camera of the system by its number or a stream by its address.
/// Only the simulator opens: the live camera belongs to the camera backends that are not written here (evidence = simulator).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CameraSource {
    Simulator,
    System(u8),
    Stream(String),
}

/// The most cameras of the system that a name can ask for.
pub const MAX_SYSTEM_CAMERA: u8 = 63;
/// The longest address of a stream.
pub const MAX_STREAM_ADDRESS: usize = 256;

impl CameraSource {
    /// Reads a name: `simulator` (or `sim`), `system:N` with N from 0 to 63, or `stream:ADDRESS` with an http, https, rtsp or rtsps address that has no user and no password in it (a
    /// secret does not belong in a setting or in a log) and is at most 256 characters of printable text without spaces.
    pub fn parse(name: &str) -> Result<CameraSource, String> {
        let text = name.trim();
        let lower = text.to_ascii_lowercase();
        if lower == "simulator" || lower == "sim" {
            return Ok(CameraSource::Simulator);
        }
        if let Some(n) = lower.strip_prefix("system:") {
            return match n.parse::<u8>() {
                Ok(i) if i <= MAX_SYSTEM_CAMERA => Ok(CameraSource::System(i)),
                _ => Err(format!(
                    "the camera of the system is a number from 0 to {MAX_SYSTEM_CAMERA}"
                )),
            };
        }
        if lower.starts_with("stream:") {
            let address = &text["stream:".len()..];
            let low = address.to_ascii_lowercase();
            let rest = ["https://", "http://", "rtsps://", "rtsp://"]
                .iter()
                .find_map(|p| low.strip_prefix(p));
            let Some(rest) = rest else {
                return Err(
                    "the address of a stream starts with http://, https://, rtsp:// or rtsps://"
                        .to_string(),
                );
            };
            if address.len() > MAX_STREAM_ADDRESS
                || rest.is_empty()
                || address
                    .chars()
                    .any(|ch| ch.is_whitespace() || ch.is_control())
            {
                return Err(format!(
                    "the address of a stream is printable text without spaces, up to {MAX_STREAM_ADDRESS} characters"
                ));
            }
            let host = rest.split(['/', '?', '#']).next().unwrap_or("");
            if host.is_empty() || host.contains('@') {
                return Err(
                    "the address of a stream has a host and no user or password in it".to_string(),
                );
            }
            return Ok(CameraSource::Stream(address.to_string()));
        }
        Err("a camera is named simulator, system:N or stream:ADDRESS".to_string())
    }

    /// The name that `parse` reads back as the same source.
    pub fn name(&self) -> String {
        match self {
            CameraSource::Simulator => "simulator".to_string(),
            CameraSource::System(i) => format!("system:{i}"),
            CameraSource::Stream(a) => format!("stream:{a}"),
        }
    }

    /// The camera is a real one (not the simulator).
    pub fn is_live(&self) -> bool {
        !matches!(self, CameraSource::Simulator)
    }

    /// Opens the camera. Only the simulator opens; a live camera says why not, and nothing is opened or connected.
    pub fn open(&self) -> Result<(), String> {
        if self.is_live() {
            return Err(format!(
                "the camera {} cannot be opened: the live camera is not written here, only the simulator opens",
                self.name()
            ));
        }
        Ok(())
    }
}
