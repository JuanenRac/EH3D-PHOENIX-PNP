// =============================================================================
// EH3D-PHOENIX-PNP - src/gui/rowsui.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// EH3D-PHOENIX-PNP - the drawing of the jog keys, the authorisation, the pasting of packages and the pads of a footprint.
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D). GPL-3.0-or-later.
//! Only drawing: what each control does is in `app`, `jog`, `authorize` and `kicadmod`.

use super::app::AppState;
use super::texts::{tr, Text};
use crate::jogkeys::Key;
use crate::kicadmod::{Pad, PadShape};
use eframe::egui;
use egui::{Color32, Pos2, Rect, Stroke, Vec2};

/// The keys of the window that jog, and what each one stands for.
const JOG_KEYS: [(egui::Key, Key); 8] = [
    (egui::Key::ArrowLeft, Key::Left),
    (egui::Key::ArrowRight, Key::Right),
    (egui::Key::ArrowUp, Key::Up),
    (egui::Key::ArrowDown, Key::Down),
    (egui::Key::PageUp, Key::ZUp),
    (egui::Key::PageDown, Key::ZDown),
    (egui::Key::Plus, Key::Bigger),
    (egui::Key::Minus, Key::Smaller),
];

/// Reads the jog keys of a frame. It is called after the general stop was read, so that a stop of this frame comes first.
pub fn jog_keys(ctx: &egui::Context, s: &mut AppState) {
    if !s.jog.armed() {
        return;
    }
    let typing = ctx.text_edit_focused();
    let pressed: Vec<Key> = ctx.input(|i| {
        JOG_KEYS
            .iter()
            .filter(|(k, _)| i.key_pressed(*k))
            .map(|(_, j)| *j)
            .collect()
    });
    for key in pressed {
        s.jog_key(key, typing);
    }
}

/// The jog keys in the Machine panel.
pub fn jog_section(ui: &mut egui::Ui, s: &mut AppState) {
    let lang = s.lang();
    ui.separator();
    ui.label(egui::RichText::new(tr(Text::JogHeading, lang)).strong());
    ui.label(egui::RichText::new(tr(Text::JogHint, lang)).weak());
    let mut armed = s.jog.armed();
    if ui.checkbox(&mut armed, tr(Text::JogArm, lang)).changed() {
        s.arm_jog(armed);
    }
    if s.jog.armed() {
        let (x, y, z) = s.jog.at;
        ui.label(format!(
            "X {x:.3}  Y {y:.3}  Z {z:.3}  |  {} {} mm",
            tr(Text::JogStepWord, lang),
            s.jog.step()
        ));
    }
    if !s.jog.refused.is_empty() {
        ui.label(egui::RichText::new(&s.jog.refused).monospace().weak());
    }
}

/// The authorisation of a job, under the server panel.
pub fn authorize_section(ui: &mut egui::Ui, s: &mut AppState) {
    let lang = s.lang();
    ui.separator();
    ui.label(egui::RichText::new(tr(Text::AuthHeading, lang)).strong());
    if !s.ws.cfg.server_window_authorize {
        ui.label(egui::RichText::new(tr(Text::AuthOff, lang)).weak());
        return;
    }
    let busy = s.auth.busy();
    let mut ask = false;
    let mut order = false;
    ui.horizontal_wrapped(|ui| {
        ui.label(tr(Text::AuthJobId, lang));
        ui.add(egui::TextEdit::singleline(&mut s.auth.job_id).desired_width(180.0));
        ask = ui
            .add_enabled(!busy, egui::Button::new(tr(Text::AuthShow, lang)))
            .clicked();
    });
    if let Some(job) = &s.auth.shown {
        ui.label(job.line());
        ui.label(
            egui::RichText::new(
                job.authorization_text(
                    eh3d_serverclient::Lang::from_tag(lang.code())
                        .unwrap_or(eh3d_serverclient::Lang::En),
                ),
            )
            .monospace(),
        );
        ui.checkbox(&mut s.auth.confirmed, tr(Text::AuthConfirm, lang));
        order = ui
            .add_enabled(
                s.auth.may_authorize(&s.ws.cfg),
                egui::Button::new(tr(Text::AuthButton, lang)),
            )
            .clicked();
    }
    if !s.auth.refused.is_empty() {
        ui.label(egui::RichText::new(&s.auth.refused).monospace());
    }
    if ask || order {
        s.auth.start(&s.ws.cfg, lang.code(), order);
    }
}

/// Copy and paste of packages and the pads of a KiCad footprint, above the table of packages.
pub fn package_tools(ui: &mut egui::Ui, s: &mut AppState) {
    let lang = s.lang();
    egui::CollapsingHeader::new(tr(Text::PkgToolsHeading, lang))
        .id_salt("package_tools")
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(tr(Text::ColPackage, lang));
                ui.add(egui::TextEdit::singleline(&mut s.copy_name).desired_width(140.0));
                if ui.button(tr(Text::PkgCopy, lang)).clicked() {
                    if let Some(text) = s.copy_package_text() {
                        ui.ctx().copy_text(text);
                    }
                }
            });
            ui.add(
                egui::TextEdit::multiline(&mut s.paste_text)
                    .desired_rows(2)
                    .desired_width(f32::INFINITY)
                    .hint_text(tr(Text::PkgPasteHint, lang)),
            );
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut s.paste_replace, tr(Text::PkgReplace, lang));
                if ui.button(tr(Text::PkgPaste, lang)).clicked() {
                    s.paste_packages();
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(tr(Text::FootPath, lang));
                ui.add(egui::TextEdit::singleline(&mut s.footprint_path).desired_width(220.0));
                if ui.button(tr(Text::Load, lang)).clicked() {
                    s.load_footprint();
                }
            });
            if let Some(f) = &s.footprint {
                ui.label(format!("{} ({})", f.name, f.pad_list.len()));
                draw_pads(ui, &f.pad_list);
            }
        });
}

/// The pads of a footprint, each with its shape, its place and its turn, scaled to fit. A custom pad is drawn as its box. KiCad's Y grows downwards, as the screen's does.
pub fn draw_pads(ui: &mut egui::Ui, pads: &[Pad]) {
    let (area, _) = ui.allocate_exact_size(Vec2::splat(180.0), egui::Sense::hover());
    if pads.is_empty() {
        return;
    }
    let mut bounds = Rect::NOTHING;
    for p in pads {
        let half = (p.width_mm.max(p.height_mm) / 2.0) as f32;
        bounds = bounds.union(Rect::from_center_size(
            Pos2::new(p.x as f32, p.y as f32),
            Vec2::splat(half * 2.0),
        ));
    }
    let scale = (area.width() - 10.0) / bounds.width().max(bounds.height()).max(0.001);
    let painter = ui.painter_at(area);
    let fill = ui.visuals().selection.bg_fill;
    for p in pads {
        let at = area.center() + (Pos2::new(p.x as f32, p.y as f32) - bounds.center()) * scale;
        let size = Vec2::new(p.width_mm as f32, p.height_mm as f32) * scale;
        match p.shape {
            PadShape::Circle => {
                painter.circle_filled(at, size.x / 2.0, fill);
            }
            _ => {
                let turn = egui::emath::Rot2::from_angle(-(p.rotation_deg as f32).to_radians());
                let h = size / 2.0;
                let mut corners = vec![
                    Vec2::new(-h.x, -h.y),
                    Vec2::new(h.x, -h.y),
                    Vec2::new(h.x, h.y),
                    Vec2::new(-h.x, h.y),
                ];
                if matches!(p.shape, PadShape::Trapezoid) {
                    corners[0].x *= 0.8;
                    corners[1].x *= 0.8;
                }
                if matches!(p.shape, PadShape::Oval | PadShape::RoundRect) {
                    let r = if matches!(p.shape, PadShape::Oval) {
                        h.x.min(h.y)
                    } else {
                        h.x.min(h.y) * 0.5
                    };
                    let radius = r.clamp(0.0, 127.0) as u8;
                    // a turned pad with round corners is drawn as its turned box
                    if (p.rotation_deg.rem_euclid(180.0)) < 0.01 {
                        painter.rect_filled(Rect::from_center_size(at, size), radius, fill);
                        continue;
                    }
                }
                painter.add(egui::Shape::convex_polygon(
                    corners.into_iter().map(|c| at + turn * c).collect(),
                    fill,
                    Stroke::new(1.0, Color32::TRANSPARENT),
                ));
            }
        }
    }
}
