// =============================================================================
// EH3D-PHOENIX-PNP - src/gui/ribbonui.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The drawing of the ribbon (`ribbon` says what is in it). Every button has a drawing and its words, answers the pointer (it lights up and lifts its drawing when the pointer is over
//! it, and sinks while it is pressed) and a group goes to a further row as a whole when the window is narrow, so that no button is cut. Built with the `gui` feature.

use super::glyphs::Glyph;
use super::ribbon::{say, Act, Group, Item, Size, Tint};
use crate::error::Lang;
use eframe::egui::{self, Align, Color32, FontId, Layout, Rect, Sense, Ui, Vec2};
use eh3d_dock::ribbon_button::{self as shared, Face, BUTTON_H};
use eh3d_dock::tokens::SMALL;

const GAP: f32 = 2.0;
/// The room of the name of a group under its buttons.
const CAPTION_H: f32 = SMALL + 5.0;

/// The colour family of a drawing of the ribbon in the shared button.
fn shared_tint(tint: Tint) -> eh3d_dock::controls::Tint {
    use eh3d_dock::controls::Tint as Shared;
    match tint {
        Tint::Plain => Shared::Plain,
        Tint::Accent => Shared::Accent,
        Tint::Amber => Shared::Amber,
        Tint::Green => Shared::Green,
        Tint::Blue => Shared::Blue,
        Tint::Violet => Shared::Violet,
        Tint::Red => Shared::Red,
    }
}

/// How the shared button looks for an item of the ribbon.
fn face_of(item: &Item) -> Face<'static> {
    let mut face = Face::new(item.glyph.marks(), shared_tint(item.tint));
    face.primary = item.primary;
    face.on = item.on;
    face.list = !item.menu.is_empty();
    face
}

/// One button; gives what was asked for. `held` keeps its list unfolded, for a picture of the window.
fn button(ui: &mut Ui, item: &Item, lang: Lang, width: f32, held: bool) -> Option<Act> {
    let words = item.label.get(lang);
    let face = face_of(item);
    let response = match item.size {
        Size::Big => shared::tall(ui, &face, words, 0.0),
        Size::Small => shared::short(ui, &face, words, width),
    };
    shared::named(ui, &response, words);
    let response = match item.hint {
        Some(hint) if hint.get(lang) != words => response.on_hover_text(hint.get(lang)),
        _ => response,
    };
    if item.menu.is_empty() {
        return item.act.filter(|_| response.clicked());
    }
    let mut chosen = None;
    let popup = egui::Popup::menu(&response);
    let popup = if held { popup.open(true) } else { popup };
    popup.show(|ui| {
        ui.set_min_width(220.0);
        for (label, act) in &item.menu {
            if ui.button(label.get(lang)).clicked() {
                chosen = Some(*act);
                ui.close();
            }
        }
    });
    chosen
}

/// The columns of a group: a tall button alone, short ones two by two.
fn columns(items: &[Item]) -> Vec<&[Item]> {
    let mut out = Vec::new();
    let mut from = 0;
    while from < items.len() {
        let pair = items[from].size == Size::Small
            && items.get(from + 1).is_some_and(|i| i.size == Size::Small);
        let len = if pair { 2 } else { 1 };
        out.push(&items[from..from + len]);
        from += len;
    }
    out
}

fn column_width(ui: &Ui, column: &[Item], lang: Lang) -> f32 {
    let kinds: Vec<(&str, bool, bool)> = column
        .iter()
        .map(|i| (i.label.get(lang), i.size == Size::Big, !i.menu.is_empty()))
        .collect();
    shared::column_width(ui, &kinds)
}

/// The room of a group of this width: its buttons, its name under them and the line after it. `add` draws the buttons.
fn framed(ui: &mut Ui, caption: &str, content: f32, add: impl FnOnce(&mut Ui)) {
    let name = ui
        .painter()
        .layout_no_wrap(
            caption.to_string(),
            FontId::proportional(SMALL),
            Color32::PLACEHOLDER,
        )
        .size()
        .x;
    let size = Vec2::new(content.max(name + 4.0), BUTTON_H + CAPTION_H);
    ui.allocate_ui_with_layout(size, Layout::top_down(Align::Min), |ui| {
        ui.set_min_size(size);
        ui.spacing_mut().item_spacing = Vec2::new(GAP, 1.0);
        ui.allocate_ui_with_layout(
            Vec2::new(size.x, BUTTON_H),
            Layout::left_to_right(Align::Min),
            |ui| {
                ui.set_min_height(BUTTON_H);
                ui.add_space(((size.x - content) / 2.0).max(0.0));
                add(ui);
            },
        );
        ui.vertical_centered(|ui| {
            ui.label(egui::RichText::new(caption).small().weak());
        });
    });
    let (line, _) = ui.allocate_exact_size(Vec2::new(9.0, size.y), Sense::hover());
    ui.painter().vline(
        line.center().x,
        line.shrink(5.0).y_range(),
        ui.visuals().widgets.noninteractive.bg_stroke,
    );
}

fn group(ui: &mut Ui, group: &Group, lang: Lang, held: Option<Glyph>) -> Option<Act> {
    let columns = columns(&group.items);
    let widths: Vec<f32> = columns.iter().map(|c| column_width(ui, c, lang)).collect();
    let content = widths.iter().sum::<f32>() + GAP * widths.len().saturating_sub(1) as f32;
    let mut chosen = None;
    framed(ui, say(group.caption, lang), content, |ui| {
        for (column, width) in columns.iter().zip(&widths) {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(GAP, GAP);
                for item in *column {
                    let held = held == Some(item.glyph);
                    chosen = button(ui, item, lang, *width, held).or(chosen);
                }
            });
        }
    });
    chosen
}

/// What the ribbon of a frame gave: the room it kept for the general stop and what was asked for.
pub struct Shown {
    pub stop_slot: Rect,
    pub chosen: Option<Act>,
}

/// The ribbon under the menu bar. The first thing in it is the room of the general stop (`stop_width` wide, with `stop_caption` under it), so that no width of the window pushes it
/// out; the window draws the button over it, above everything.
pub fn show(
    ui: &mut Ui,
    groups: &[Group],
    lang: Lang,
    stop_width: f32,
    stop_caption: &str,
    held: Option<Glyph>,
) -> Shown {
    let mut stop_slot = Rect::NOTHING;
    let mut chosen = None;
    let frame = egui::Frame::NONE
        .fill(ui.visuals().widgets.noninteractive.bg_fill)
        .inner_margin(egui::Margin::symmetric(8, 4));
    egui::Panel::top("ribbon").frame(frame).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(0.0, 4.0);
            framed(ui, stop_caption, stop_width, |ui| {
                stop_slot = ui
                    .allocate_exact_size(Vec2::new(stop_width, BUTTON_H), Sense::hover())
                    .0;
            });
            for g in groups {
                chosen = group(ui, g, lang, held).or(chosen);
            }
        });
    });
    Shown { stop_slot, chosen }
}

#[cfg(test)]
mod tests {
    use super::super::ribbon::{groups, Facts, View};
    use super::*;
    use eframe::egui::{Pos2, Shape};
    use eh3d_dock::ribbon_button::two_lines;

    /// Draws the ribbon with no window and gives every text painted with its place and the part of the screen it could use.
    fn painted(width: f32, f: &Facts, lang: Lang) -> Vec<(String, Rect, Rect)> {
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 700.0));
        let input = || egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        let draw = |ui: &mut Ui| {
            show(ui, &groups(f), lang, 170.0, "Stop", None);
        };
        for _ in 0..3 {
            ctx.run_ui(input(), draw).drop_without_applying_deltas();
        }
        let out = ctx.run_ui(input(), draw);
        let texts = out
            .shapes
            .iter()
            .filter_map(|c| match &c.shape {
                Shape::Text(t) => Some((
                    t.galley.text().to_string(),
                    c.shape.visual_bounding_rect(),
                    c.clip_rect.intersect(screen),
                )),
                _ => None,
            })
            .collect();
        out.drop_without_applying_deltas();
        texts
    }

    /// Every button of every view is drawn with its words, whole, from the smallest width of the window up, in every language.
    #[test]
    fn every_button_has_its_words_whole_at_every_width_in_every_language() {
        for view in View::ALL {
            let facts = Facts {
                view,
                can_plan: true,
                can_run: true,
                can_step: true,
                has_job: true,
                can_export: true,
                can_undo: true,
                view_moved: true,
                problems: true,
                ..Facts::default()
            };
            for lang in Lang::ALL {
                for width in [900.0, 1280.0, 1640.0] {
                    let texts = painted(width, &facts, lang);
                    for g in groups(&facts) {
                        for item in &g.items {
                            let words = item.label.get(lang);
                            let found: Vec<_> = texts.iter().filter(|t| t.0 == words).collect();
                            assert!(
                                !found.is_empty(),
                                "{view:?} {lang:?} {width}: {words} is not drawn"
                            );
                            for (_, place, room) in found {
                                assert!(
                                    room.expand(1.0).contains_rect(*place),
                                    "{view:?} {lang:?} {width}: {words} is cut: {place:?} in {room:?}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    /// A long word with an accent is not cut in two, as a text without spaces would be.
    #[test]
    fn a_word_is_never_broken_in_two() {
        let ctx = egui::Context::default();
        ctx.run_ui(egui::RawInput::default(), |ui| {
            for word in [
                "Zuf\u{fc}hrungen",
                "Alimentadores",
                "Defini\u{e7}\u{f5}es",
                "R\u{fc}ckg\u{e4}ngig",
            ] {
                assert_eq!(two_lines(ui, word).rows.len(), 1, "{word}");
            }
            assert!(two_lines(ui, "Plan speichern").rows.len() <= 2);
        })
        .drop_without_applying_deltas();
    }

    #[test]
    fn short_buttons_go_two_by_two_and_tall_ones_alone() {
        let facts = Facts::default();
        for g in groups(&facts) {
            let cols = columns(&g.items);
            assert_eq!(cols.iter().map(|c| c.len()).sum::<usize>(), g.items.len());
            for c in cols {
                assert!(c.len() == 1 || c.iter().all(|i| i.size == Size::Small));
                assert!(c.len() <= 2);
            }
        }
    }
}
