// =============================================================================
// EH3D-PHOENIX-PNP - src/gui/window.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// EH3D-PHOENIX-PNP - the window, drawn with egui.
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D). GPL-3.0-or-later.
//! The drawing of the window. It holds no logic: it shows the state of `AppState` (the plan, the tables, the problems, the log, the simulated job) and passes what the person does
//! (a click, a path, a dropped file) back to it. Built with the `gui` feature.

use super::app::{fid_buffer, AppState, Tab};
use super::browse::{self, Purpose};
use super::cmdpanel::{self, Command};
use super::docking::{self, Cmd, MenuFacts, SampleKind};
use super::glyphs::Glyph;
use super::jobtab::{self, PlaceState};
use super::log::diagnostics;
use super::nodeview::{self, Light, StopState};
use super::notice;
use super::problems::Fix;
use super::ribbon::{self, say, Act, Facts, View};
use super::ribbonui;
use super::samples;
use super::serverui::status_machine_words;
use super::serverui::view_lang;
use super::session::Next;
use super::settings::{self, UiSettings};
use super::shot::{self, ShotRequest, WindowArgs, PATIENCE_FRAMES};
use super::tables::{
    board_rows, feeder_rows, fiducial_rows, fit_columns, kind_rows, package_rows, part_rows,
    set_body, sort_feeders, sort_parts, FeederColumn, MarkState, PartColumn, PlanColumn, SortState,
};
use super::texts::{tr, Text};
use super::theme::{Palette, Rgb, ThemeId};
use super::toolbox::{self, Tool};
use super::userkeys;
use super::view::{Bounds, Point, Transform};
use super::wizard::Step;
use super::workspace::FileKind;
use crate::catalog::PartProps;
use crate::config::OrderStrategy;
use crate::error::Lang;
use crate::feeding::{FeederKind, TrayFill};
use crate::globalstop::{GlobalStop, StartError};
use crate::job::{Action, Phase, Status};
use crate::motion::BacklashMode;
use crate::parts::Side;
use crate::preflight::Severity;
use eframe::egui::{
    self, Align2, Color32, FontData, FontDefinitions, FontFamily, FontId, Pos2, Rect, RichText,
    Sense, Stroke, StrokeKind, Vec2,
};
use eh3d_attachpanel::{AttachPanel, Program};
use eh3d_dock::about::Phoenix;
use eh3d_dock::gui::Dock;
use eh3d_dock::icons::Icon;
use eh3d_dock::menu::{Chosen, DockAction, MenuBar, StdAction};
use eh3d_dock::style;
use eh3d_dock::tokens::ThemeMode;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const ORDERS: [OrderStrategy; 6] = [
    OrderStrategy::Nearest,
    OrderStrategy::Part,
    OrderStrategy::HeightPart,
    OrderStrategy::Pick,
    OrderStrategy::Tips,
    OrderStrategy::None,
];

const ROW_H: f32 = 20.0;

fn col(c: Rgb) -> Color32 {
    Color32::from_rgb(c.0, c.1, c.2)
}

fn alpha(c: Color32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

/// The shared look of the family in the mode of the theme; the theme of high contrast puts black grounds and white lines over it.
fn apply_visuals(ctx: &egui::Context, theme: ThemeId) {
    let mode = match theme {
        ThemeId::Light => ThemeMode::Light,
        ThemeId::Phoenix | ThemeId::Contrast => ThemeMode::Dark,
    };
    style::apply(ctx, Phoenix::Pnp, mode);
    let mut v = style::visuals(Phoenix::Pnp, mode);
    if theme != ThemeId::Contrast {
        pointer_effects(&mut v);
        ctx.set_visuals(v);
        return;
    }
    let pal = theme.palette();
    v.panel_fill = col(pal.background);
    v.window_fill = col(pal.panel);
    v.extreme_bg_color = col(pal.background);
    v.weak_text_color = Some(col(pal.dim));
    for widget in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
    ] {
        widget.fg_stroke.color = col(pal.text);
        widget.bg_stroke = Stroke::new(1.0, col(pal.line));
        widget.bg_fill = col(pal.raised);
        widget.weak_bg_fill = col(pal.raised);
    }
    pointer_effects(&mut v);
    ctx.set_visuals(v);
}

/// What every button does under the pointer: it lights its edge in the colour of the program and grows a little; while it is pressed it takes that colour and sinks.
fn pointer_effects(v: &mut egui::Visuals) {
    let accent = v.hyperlink_color;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, accent);
    v.widgets.hovered.expansion = 1.5;
    v.widgets.active.bg_stroke = Stroke::new(2.0, accent);
    v.widgets.active.bg_fill = accent.gamma_multiply(0.4);
    v.widgets.active.weak_bg_fill = accent.gamma_multiply(0.4);
    v.widgets.active.expansion = -0.5;
    v.interact_cursor = Some(egui::CursorIcon::PointingHand);
}

/// Fonts for the Chinese and Japanese texts, from the ones the system has.
fn install_fonts(ctx: &egui::Context) {
    let candidates = [
        "C:/Windows/Fonts/msyh.ttc",
        "C:/Windows/Fonts/YuGothM.ttc",
        "C:/Windows/Fonts/meiryo.ttc",
        "C:/Windows/Fonts/simsun.ttc",
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc",
        "/System/Library/Fonts/PingFang.ttc",
    ];
    for path in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            let mut fonts = FontDefinitions::default();
            fonts
                .font_data
                .insert("cjk".into(), Arc::new(FontData::from_owned(bytes)));
            for family in [FontFamily::Monospace, FontFamily::Proportional] {
                fonts.families.entry(family).or_default().push("cjk".into());
            }
            ctx.set_fonts(fonts);
            return;
        }
    }
}

/// The icon of the program for the title bar.
fn icon() -> Option<egui::IconData> {
    let bytes: &[u8] = include_bytes!("../../images/brand/icon-256.png");
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).ok()?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    buf.truncate(info.buffer_size());
    Some(egui::IconData {
        rgba: buf,
        width: info.width,
        height: info.height,
    })
}

/// The button of the main action of a form, in the colour of the program.
fn style_button(words: &str) -> egui::Button<'static> {
    eh3d_dock::gui::primary_button(Phoenix::Pnp, words)
}

/// A field of a form with its name over it.
fn named_field(ui: &mut egui::Ui, name: &str, text: &mut String, width: f32) {
    ui.label(name);
    ui.add(egui::TextEdit::singleline(text).desired_width(width));
}

/// The field of an angle in degrees, from 0 to 360. Only what the person drags or types changes it: a value that is only shown is left as it is, also `359.5`.
fn angle_field(ui: &mut egui::Ui, angle: &mut f64) {
    ui.add(
        egui::DragValue::new(angle)
            .range(0.0..=360.0)
            .clamp_existing_to_range(false)
            .speed(1.0),
    );
}

/// A cell of a table: a text in a box of a fixed width.
fn cell(ui: &mut egui::Ui, w: f32, text: impl Into<RichText>) {
    ui.add_sized([w, ROW_H - 2.0], egui::Label::new(text.into()).truncate());
}

/// The head of a table: the names of the columns over the boxes of the cells. The right edge of a name can be dragged to change the width of its column; the width is changed in
/// `widths` at once and the index of the column that was resized is given, for the caller to remember it.
fn header(
    ui: &mut egui::Ui,
    pal: &Palette,
    id: &str,
    widths: &mut [f32],
    titles: &[&str],
) -> Option<usize> {
    let mut resized = None;
    ui.horizontal(|ui| {
        for (i, t) in titles.iter().enumerate() {
            let Some(w) = widths.get(i).copied() else {
                break;
            };
            let label = egui::Label::new(RichText::new(*t).strong().color(col(pal.accent)));
            let r = ui.add_sized([w, ROW_H - 2.0], label.truncate());
            let edge = Rect::from_min_max(
                Pos2::new(r.rect.right() - 2.0, r.rect.top()),
                Pos2::new(r.rect.right() + 6.0, r.rect.bottom()),
            );
            let drag = ui.interact(edge, egui::Id::unique(id).with(i), Sense::drag());
            if drag.hovered() || drag.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }
            if drag.dragged() {
                widths[i] = (w + drag.drag_delta().x).clamp(30.0, 600.0);
                resized = Some(i);
            }
        }
    });
    resized
}

/// The width that is in sight from where the next widget starts: a line above that did not fit makes the panel believe it is wider than what is seen of it.
fn seen_width(ui: &egui::Ui) -> f32 {
    ui.available_width()
        .min(ui.clip_rect().right() - ui.cursor().left())
        .max(0.0)
}

/// The longest text of every column of a table, of at most the first 500 rows: what a column is not narrowed under, so that nothing in sight ends in dots.
fn longest<const N: usize>(rows: impl Iterator<Item = [String; N]>) -> Vec<String> {
    let mut out = vec![String::new(); N];
    for row in rows.take(500) {
        for (kept, text) in out.iter_mut().zip(row) {
            if text.chars().count() > kept.chars().count() {
                *kept = text;
            }
        }
    }
    out
}

/// The widths to draw a table with in the room there is now: the ones remembered or the ones it starts with, narrowed down to the names of the columns and their longest texts
/// (`cells`, which may be empty) when the panel is narrow (`fit_columns`). A column whose width the person set keeps it.
fn fitted(
    ui: &egui::Ui,
    set: &UiSettings,
    table: &str,
    defaults: &[f32],
    titles: &[&str],
    cells: &[String],
) -> Vec<f32> {
    let preferred = set.column_widths(table, defaults);
    let font = egui::TextStyle::Body.resolve(ui.style());
    let minimum: Vec<f32> = preferred
        .iter()
        .enumerate()
        .map(|(i, w)| {
            if set.column_is_set(table, i) {
                return *w;
            }
            let wide = |text: &str| {
                ui.painter()
                    .layout_no_wrap(text.to_string(), font.clone(), Color32::WHITE)
                    .size()
                    .x
                    .ceil()
                    + 4.0
            };
            let title = titles.get(i).map_or(0.0, |t| wide(t));
            // a text longer than the width the column starts with does not widen it
            let cell = cells.get(i).map_or(0.0, |t| wide(t).min(*w));
            title.max(cell).max((*w * 0.55).min(48.0))
        })
        .collect();
    fit_columns(
        &preferred,
        &minimum,
        ui.spacing().item_spacing.x,
        seen_width(ui),
        solid_bar().allocated_width(),
    )
}

/// The look of the bar of a box that moves sideways: it takes its own room, and nothing is faded at the edge, where the last column or the last words in sight are.
fn solid_bar() -> egui::style::ScrollStyle {
    let mut style = egui::style::ScrollStyle::solid();
    style.fade.strength = 0.0;
    style
}

/// The head and the rows of a table in a box that moves sideways when the columns do not fit, so that what is past the edge of the panel can be reached. `shrink` lets the box be as
/// high as the table, for what comes after it.
fn table_area(
    ui: &mut egui::Ui,
    id: &str,
    widths: &[f32],
    shrink: bool,
    add: impl FnOnce(&mut egui::Ui),
) {
    let gaps = ui.spacing().item_spacing.x * widths.len().saturating_sub(1) as f32;
    let width = widths.iter().sum::<f32>() + gaps;
    let seen = seen_width(ui);
    ui.scope(|ui| {
        ui.set_max_width(seen);
        ui.spacing_mut().scroll = solid_bar();
        egui::ScrollArea::horizontal()
            .id_salt(id)
            .auto_shrink([false, shrink])
            .show(ui, |ui| {
                if width > ui.available_width() + 0.5 {
                    ui.set_min_width(width);
                }
                add(ui);
            });
    });
}

/// A row of a table that can be chosen: the row is painted behind its cells when it is chosen, and the answer says whether it was clicked.
fn row_ui(
    ui: &mut egui::Ui,
    id: egui::Id,
    chosen: bool,
    pal: &Palette,
    sense: bool,
    add: impl FnOnce(&mut egui::Ui),
) -> egui::Response {
    let back = ui.painter().add(egui::Shape::Noop);
    let inner = ui.horizontal(add);
    let rect = inner.response.rect;
    if chosen {
        ui.painter().set(
            back,
            egui::Shape::rect_filled(rect, 2.0, alpha(col(pal.accent), 60)),
        );
    }
    let s = if sense {
        Sense::click()
    } else {
        Sense::hover()
    };
    ui.interact(rect, id, s)
}

/// The box that chooses how a table is sorted: the column and the direction.
fn sort_picker<C: Copy + PartialEq>(
    ui: &mut egui::Ui,
    id: &str,
    options: &[(C, Text)],
    sort: &mut SortState<C>,
    lang: Lang,
) {
    let current = options
        .iter()
        .find(|(c, _)| *c == sort.column)
        .map_or("", |(_, t)| tr(*t, lang));
    egui::ComboBox::from_id_salt(id)
        .selected_text(current)
        .show_ui(ui, |ui| {
            for (c, t) in options {
                ui.selectable_value(&mut sort.column, *c, tr(*t, lang));
            }
        });
    let way = if sort.ascending {
        &ribbon::W_ASCENDING
    } else {
        &ribbon::W_DESCENDING
    };
    if ui.button(say(way, lang)).clicked() {
        sort.ascending = !sort.ascending;
    }
}

fn status_label(status: Option<Status>, lang: Lang, pal: &Palette) -> (&'static str, Color32) {
    match status {
        None => ("", col(pal.dim)),
        Some(Status::Pending) => (tr(Text::StatusPending, lang), col(pal.dim)),
        Some(Status::Placed) => (tr(Text::StatusPlaced, lang), col(pal.ok)),
        Some(Status::Deferred) => (tr(Text::StatusDeferred, lang), col(pal.warn)),
        Some(Status::Skipped) => (tr(Text::StateSkipped, lang), col(pal.warn)),
    }
}

/// The colour of the state of a placement in the Job tab.
fn state_color(state: PlaceState, pal: &Palette) -> Color32 {
    match state {
        PlaceState::Pending | PlaceState::Dnp => col(pal.dim),
        PlaceState::Picked => col(pal.accent),
        PlaceState::Aligned => col(pal.accent2),
        PlaceState::Placed => col(pal.ok),
        PlaceState::Deferred | PlaceState::Skipped => col(pal.warn),
        PlaceState::Failed => col(pal.danger),
    }
}

fn severity_color(s: Severity, pal: &Palette) -> Color32 {
    match s {
        Severity::Info => col(pal.dim),
        Severity::Warning => col(pal.warn),
        Severity::Error => col(pal.danger),
    }
}

fn tab_for(step: Step) -> Tab {
    match step {
        Step::Parts => Tab::Parts,
        Step::Feeders => Tab::Feeders,
        Step::Machine => Tab::Machine,
        Step::Check => Tab::Problems,
        Step::Simulate => Tab::Job,
    }
}

/// The tools of the camera panel (the Tools panel lists the others).
const CAMERA_TOOLS: [Tool; 3] = [Tool::Camera, Tool::CameraPattern, Tool::CameraCombined];

/// The tool that is open in a panel and what it made, kept apart for the panel that does not own `tools.tool`.
struct ToolSlot {
    tool: Tool,
    info: String,
    output: String,
    error: String,
    notice: String,
    made_by: Option<Tool>,
}

impl ToolSlot {
    fn swap_with(&mut self, tools: &mut toolbox::Toolbox) {
        std::mem::swap(&mut self.tool, &mut tools.tool);
        std::mem::swap(&mut self.info, &mut tools.info);
        std::mem::swap(&mut self.output, &mut tools.output);
        std::mem::swap(&mut self.error, &mut tools.error);
        std::mem::swap(&mut self.notice, &mut tools.notice);
        std::mem::swap(&mut self.made_by, &mut tools.made_by);
    }
}

/// What the panels draw from: the state of the window and the few things only the drawing keeps.
pub struct PnpApp {
    s: AppState,
    visuals_for: Option<ThemeId>,
    saved: UiSettings,
    /// The picture mode, while the window is there only to be photographed.
    shot: Option<ShotState>,
    /// The tool and the result of the camera panel.
    camera_slot: ToolSlot,
    /// The panel of the attachments of a project of the suite; the window has no project of its own, so the panel opens one.
    attachments: AttachPanel,
    /// The room that the ribbon keeps for the button of the general stop.
    stop_slot: Rect,
    /// The view of the ribbon.
    view: View,
    /// The window of the files and of the folder of the results.
    paths_open: bool,
    /// The list of what does not exist yet.
    notyet_open: bool,
    /// The list of the ribbon kept unfolded, for a picture.
    held: Option<Glyph>,
    /// The reader of Esc for when the window is in the background; only there while `global_stop_key` is on and the system gave the hook.
    global_stop: Option<GlobalStop>,
    /// The notice of a new version: only in the window a person runs, never in the picture mode.
    notice: notice::Notice,
}

impl Drop for PnpApp {
    fn drop(&mut self) {
        // closing the window does not leave a script of the machine of the server going without a word
        self.s.shutdown(std::time::Duration::from_secs(3));
    }
}

impl PnpApp {
    pub fn new(ui: UiSettings, paths: &[PathBuf]) -> PnpApp {
        let panel_limits = ui.panel_limits();
        let saved = ui.clone();
        let mut s = AppState::new(ui);
        if !paths.is_empty() {
            s.load_paths(paths);
        }
        let mut attachments = AttachPanel::new(Program::new(
            crate::eh3dfile::BRANCH,
            env!("CARGO_PKG_VERSION"),
        ))
        .opens_projects();
        attachments.set_limits(panel_limits);
        PnpApp {
            s,
            visuals_for: None,
            saved,
            shot: None,
            camera_slot: ToolSlot {
                tool: Tool::Camera,
                info: String::new(),
                output: String::new(),
                error: String::new(),
                notice: String::new(),
                made_by: None,
            },
            attachments,
            stop_slot: Rect::NOTHING,
            view: View::default(),
            paths_open: false,
            notyet_open: false,
            held: None,
            global_stop: None,
            notice: notice::Notice::default(),
        }
    }

    /// Starts or ends the reader of Esc for the background to match the setting. A system that cannot give it, or refuses it, turns the setting off again and says why in the log.
    fn sync_global_stop(&mut self, ctx: &egui::Context) {
        let want = self.s.ui.global_stop_key;
        if !want {
            self.global_stop = None;
            return;
        }
        if self.global_stop.as_ref().is_some_and(GlobalStop::alive) {
            return;
        }
        let lang = self.s.lang();
        let wake = ctx.clone();
        match GlobalStop::start(move || wake.request_repaint()) {
            Ok(reader) => self.global_stop = Some(reader),
            Err(why) => {
                self.global_stop = None;
                self.s.ui.global_stop_key = false;
                let text = match why {
                    StartError::Unsupported => Text::GlobalStopUnsupported,
                    StartError::Refused => Text::GlobalStopFailed,
                };
                self.s.log.warn(tr(text, lang).to_string());
            }
        }
    }

    /// The Esc key is the general stop. It is read before anything is drawn and left where it is, so that it stops the nodes whatever has the keyboard (a box of text, a dialog, a menu)
    /// and still closes what it closed. With `global_stop_key` on it is also read from the keyboard hook of the system while the window is not in front.
    fn stop_key(&mut self, ctx: &egui::Context) {
        self.sync_global_stop(ctx);
        let background = self.global_stop.as_ref().is_some_and(GlobalStop::take);
        // with the focus the key came through the window as well: it is one press, one stop
        if background && !ctx.input(|i| i.focused) {
            self.s.stop_nodes();
            return;
        }
        let pressed = ctx.input(|i| {
            i.events.iter().any(|e| {
                matches!(
                    e,
                    egui::Event::Key {
                        key: egui::Key::Escape,
                        pressed: true,
                        repeat: false,
                        ..
                    }
                )
            })
        });
        if pressed {
            self.s.stop_nodes();
        }
    }

    /// The button of the general stop, drawn above everything (the dialogs, the floating panels and the menus) at the room the tool bar kept for it.
    fn stop_button(&mut self, ctx: &egui::Context) {
        let slot = self.stop_slot;
        if !slot.is_positive() {
            return;
        }
        let lang = self.s.lang();
        let fill = self.s.ui.theme.palette().danger;
        let (danger, ink) = (col(fill), col(super::theme::ink_on(fill)));
        let clicked = egui::Area::new(egui::Id::unique("node_stop_all"))
            .order(egui::Order::Tooltip)
            .fixed_pos(slot.min)
            .constrain(false)
            .show(ctx, |ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                let widgets = &mut ui.visuals_mut().widgets;
                widgets.inactive.bg_stroke = Stroke::new(1.0, ink);
                widgets.hovered.bg_stroke = Stroke::new(3.0, ink);
                widgets.active.bg_stroke = Stroke::new(4.5, ink);
                widgets.active.expansion = -2.0;
                let words = RichText::new(tr(Text::NodeStopAll, lang))
                    .strong()
                    .size(16.0)
                    .color(ink);
                ui.add_sized(slot.size(), egui::Button::new(words).fill(danger))
                    .on_hover_text(tr(Text::NodeStopHelp, lang))
                    .clicked()
            })
            .inner;
        if clicked {
            self.s.stop_nodes();
        }
    }

    /// The line under the tool bar that says where a general stop stands, only while there is one.
    fn stop_line(&mut self, ui: &mut egui::Ui) {
        let pal = self.s.ui.theme.palette();
        let lang = self.s.lang();
        let (words, colour) = match self.s.bench.stop_state() {
            StopState::Idle => return,
            StopState::NotArrived { head, feeders } => {
                let mut names = Vec::new();
                if head {
                    names.push(tr(Text::NodeHead, lang));
                }
                if feeders {
                    names.push(tr(Text::NodeFeeders, lang));
                }
                (
                    format!(
                        "{}: {}",
                        tr(Text::NodeStopNotArrived, lang),
                        names.join(", ")
                    ),
                    col(pal.danger),
                )
            }
            StopState::Held => (tr(Text::NodeStopArrived, lang).to_string(), col(pal.warn)),
        };
        egui::Panel::top("node_stop_state").show(ui, |ui| {
            ui.label(RichText::new(words).strong().color(colour));
        });
    }

    /// What decides which buttons the ribbon has.
    fn ribbon_facts(&self) -> Facts {
        let menu = self.menu_facts();
        let phase = self.s.session.phase();
        Facts {
            view: self.view,
            can_plan: menu.can_plan,
            can_run: menu.can_start,
            resumable: matches!(phase, Some(Phase::Paused | Phase::Stopped)),
            running: menu.running,
            can_step: menu.can_step,
            has_job: menu.has_job,
            can_export: menu.can_export,
            can_undo: self.s.ws.can_undo(),
            view_moved: !self.s.view.is_default(),
            problems: !self.s.problems.is_empty(),
            light: self.s.ui.theme == ThemeId::Light,
            guide_open: self.s.wizard.open,
        }
    }

    /// The ribbon under the menus, with the room of the general stop first. Gives the button that was pressed.
    fn top_bar(&mut self, ui: &mut egui::Ui) -> Option<Act> {
        let lang = self.s.lang();
        let font = egui::FontId::proportional(16.0);
        let width = ui
            .painter()
            .layout_no_wrap(
                tr(Text::NodeStopAll, lang).to_string(),
                font,
                Color32::WHITE,
            )
            .size()
            .x;
        let shown = ribbonui::show(
            ui,
            &ribbon::groups(&self.ribbon_facts()),
            lang,
            (width + 28.0).max(156.0),
            say(&ribbon::W_SAFETY_STOP, lang),
            self.held,
        );
        self.stop_slot = shown.stop_slot;
        shown.chosen
    }

    /// Does what a button of the ribbon asks; gives the panel to bring to the front, if one is asked for.
    fn do_act(&mut self, act: Act, ctx: &egui::Context) -> Option<&'static str> {
        match act {
            Act::Show(view) => {
                self.view = view;
                return Some(view.front_panel());
            }
            Act::Open => self.s.open_browser(Purpose::Files),
            Act::Sample(kind) => return self.do_command(Cmd::Sample(kind), ctx),
            Act::Paths => self.paths_open = true,
            Act::Save => return self.do_command(Cmd::Std(StdAction::Export), ctx),
            Act::Undo => return self.do_command(Cmd::Std(StdAction::Undo), ctx),
            Act::Plan => return self.do_command(Cmd::Plan, ctx),
            Act::Start => return self.do_command(Cmd::Start, ctx),
            Act::Pause => return self.do_command(Cmd::Pause, ctx),
            Act::Step => return self.do_command(Cmd::Step, ctx),
            Act::Reset => return self.do_command(Cmd::Reset, ctx),
            Act::CopyReport => {
                if let Some(text) = self.s.report_text() {
                    ctx.copy_text(text);
                }
            }
            Act::Panel(id) => return Some(id),
            Act::Tool(tool) => return Some(self.choose_tool(tool)),
            Act::FitView => self.s.view.reset(),
            Act::ToggleTheme => {
                let other = if self.s.ui.theme == ThemeId::Light {
                    ThemeId::Phoenix
                } else {
                    ThemeId::Light
                };
                self.s.set_theme(other);
            }
            Act::Guide => {
                self.s.wizard.open = !self.s.wizard.open;
                self.s.ui.guide_seen = true;
                if self.s.wizard.open {
                    return Some(docking::GUIDE);
                }
            }
            Act::NotYet => self.notyet_open = true,
        }
        None
    }

    /// Opens a tool in its panel: the tools of the camera have a panel of their own. While a tool runs, the one on show stays.
    fn choose_tool(&mut self, tool: Tool) -> &'static str {
        if CAMERA_TOOLS.contains(&tool) {
            self.camera_slot.tool = tool;
            return docking::CAMERA;
        }
        if !self.s.tool_running() && self.s.tools.tool != tool {
            self.s.tools.tool = tool;
            self.s.tools.clear_result();
        }
        docking::TOOLS
    }

    /// The files to load and the folder where the results are saved.
    fn paths_form(&mut self, ui: &mut egui::Ui) {
        let lang = self.s.lang();
        style::section(ui, tr(Text::Load, lang));
        ui.label(RichText::new(tr(Text::LoadHint, lang)).weak());
        let mut load = false;
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                load = ui.button(tr(Text::Load, lang)).clicked();
                if ui.button(tr(Text::Browse, lang)).clicked() {
                    self.s.open_browser(Purpose::Files);
                }
                let r = ui.add(
                    egui::TextEdit::singleline(&mut self.s.path_text)
                        .desired_width(ui.available_width()),
                );
                load |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            });
        });
        if load {
            let paths: Vec<PathBuf> = self
                .s
                .path_text
                .split(';')
                .map(|p| p.trim().trim_matches('"'))
                .filter(|p| !p.is_empty())
                .map(PathBuf::from)
                .collect();
            if !paths.is_empty() {
                self.s.load_paths(&paths);
                self.s.path_text.clear();
            }
        }
        ui.add_space(6.0);
        style::section(ui, tr(Text::OutFolder, lang));
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(tr(Text::Browse, lang)).clicked() {
                    self.s.open_browser(Purpose::Folder);
                }
                ui.add(
                    egui::TextEdit::singleline(&mut self.s.ui.out_dir)
                        .desired_width(ui.available_width())
                        .hint_text("."),
                );
            });
        });
        let can_save = self.s.planned.is_some();
        let save = style_button(tr(Text::SaveFiles, lang));
        if ui.add_enabled(can_save, save).clicked() {
            if let Err(e) = self.s.save_outputs() {
                self.s.log.error(e);
            }
        }
    }

    /// The window of the files, when it is asked for.
    fn paths_window(&mut self, ctx: &egui::Context) {
        if !self.paths_open {
            return;
        }
        let lang = self.s.lang();
        let width = (ctx.content_rect().width() - 80.0).clamp(300.0, 640.0);
        let mut open = true;
        let mut close = false;
        egui::Window::new(say(&ribbon::W_PATHS_TITLE, lang))
            .id(egui::Id::unique("paths_window"))
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_width(width);
                self.paths_form(ui);
                ui.separator();
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        close = ui.button(say(&ribbon::W_CLOSE, lang)).clicked();
                    });
                });
            });
        // the Esc key has already stopped the nodes; it closes the window as well
        close |= ctx.input(|i| i.key_pressed(egui::Key::Escape));
        self.paths_open = open && !close;
    }

    /// The list of what does not exist yet: in sight, turned off, and saying so.
    fn notyet_window(&mut self, ctx: &egui::Context) {
        if !self.notyet_open {
            return;
        }
        let lang = self.s.lang();
        let screen = ctx.content_rect();
        let width = (screen.width() - 80.0).clamp(300.0, 560.0);
        let mut open = true;
        let mut close = false;
        egui::Window::new(say(&ribbon::W_NOT_YET_TITLE, lang))
            .id(egui::Id::unique("notyet_window"))
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_width(width);
                ui.label(say(&ribbon::W_NOT_YET_HINT, lang));
                ui.add_space(4.0);
                egui::ScrollArea::vertical()
                    .id_salt("notyet_list")
                    .max_height((screen.height() - 260.0).max(120.0))
                    .show(ui, |ui| {
                        for entry in &ribbon::NOT_YET {
                            let button = egui::Button::new(say(entry, lang))
                                .wrap()
                                .min_size(Vec2::new(width - 16.0, 26.0));
                            ui.add_enabled(false, button)
                                .on_disabled_hover_text(say(&ribbon::W_NOT_YET_TITLE, lang));
                        }
                    });
                ui.separator();
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        close = ui.button(say(&ribbon::W_CLOSE, lang)).clicked();
                    });
                });
            });
        close |= ctx.input(|i| i.key_pressed(egui::Key::Escape));
        self.notyet_open = open && !close;
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        let pal = self.s.ui.theme.palette();
        let lang = self.s.lang();
        style::status_bar(ui, "status", |ui| {
            let (text, color) = match self.s.session.phase() {
                None => (tr(Text::PhaseNoJob, lang), col(pal.dim)),
                Some(Phase::Ready) => {
                    if self.s.session.is_running() {
                        (tr(Text::PhaseRunning, lang), col(pal.ok))
                    } else {
                        (tr(Text::PhaseReady, lang), col(pal.accent))
                    }
                }
                Some(Phase::Paused) => (tr(Text::PhasePaused, lang), col(pal.warn)),
                Some(Phase::Stopped) => (tr(Text::PhaseStopped, lang), col(pal.danger)),
                Some(Phase::Finished) => (tr(Text::PhaseFinished, lang), col(pal.ok)),
            };
            ui.label(RichText::new(text).strong().color(color));
            if let Some(name) = self.s.ws.names.get(&FileKind::Parts) {
                ui.label(RichText::new(name).color(col(pal.dim)));
            }
            let (done, total) = self.s.session.progress();
            if total > 0 {
                ui.add(
                    egui::ProgressBar::new(done as f32 / total as f32)
                        .desired_width(220.0)
                        .text(format!("{done}/{total}")),
                );
                ui.label(format!(
                    "{:.1} s {}",
                    self.s.session.machine_seconds(),
                    tr(Text::SumMachineTime, lang)
                ));
            }
            if let Some(e) = self.s.session.last_error() {
                ui.label(RichText::new(e.localized(lang)).color(col(pal.danger)));
            }
            if !self.s.problems.is_empty() {
                ui.label(
                    RichText::new(format!(
                        "{}: {}",
                        tr(Text::TabProblems, lang),
                        self.s.problems.len()
                    ))
                    .color(col(pal.warn)),
                );
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(status_machine_words(self.s.ws.cfg.mode, lang))
                        .color(col(pal.dim)),
                );
                ui.label(RichText::new("mm").color(col(pal.dim)));
            });
        });
    }

    fn guide_panel(&mut self, ui: &mut egui::Ui) {
        let pal = self.s.ui.theme.palette();
        let lang = self.s.lang();
        egui::ScrollArea::vertical()
            .id_salt("guide_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(4.0);
                if self.s.wizard.open {
                    let step = self.s.wizard.step;
                    style::section(ui, tr(step.title(), lang));
                    ui.label(tr(step.hint(), lang));
                    ui.add(
                        egui::ProgressBar::new((step.index() + 1) as f32 / Step::ALL.len() as f32)
                            .desired_width(200.0),
                    );
                    let mut moved = false;
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(
                                step.prev().is_some(),
                                egui::Button::new(tr(Text::Back, lang)),
                            )
                            .clicked()
                        {
                            moved = self.s.wizard.back();
                        }
                        let state = self.s.plan_state();
                        let can =
                            self.s.wizard.can_continue(&self.s.ws, state) && step.next().is_some();
                        if ui
                            .add_enabled(can, egui::Button::new(tr(Text::Next, lang)))
                            .clicked()
                        {
                            moved = self.s.wizard.next(&self.s.ws, state);
                        }
                    });
                    if moved {
                        self.s.tab = tab_for(self.s.wizard.step);
                    }
                    ui.separator();
                }
                style::section(ui, tr(Text::LoadedFiles, lang));
                if self.s.ws.names.is_empty() {
                    ui.label(RichText::new(tr(Text::NothingLoaded, lang)).color(col(pal.dim)));
                }
                for kind in FileKind::ALL {
                    if let Some(name) = self.s.ws.names.get(&kind) {
                        ui.label(format!("{}: {name}", kind.title(lang)));
                    }
                }
                ui.add_space(8.0);
                ui.label(RichText::new(tr(Text::DropHere, lang)).color(col(pal.dim)));
                ui.add_space(8.0);
                ui.label(RichText::new(tr(Text::NodeStopHelp, lang)).color(col(pal.warn)));
            });
    }

    /// Draws the inside of the panel `id` of the frame.
    fn panel(&mut self, id: &str, ui: &mut egui::Ui) {
        match id {
            docking::BOARD_VIEW => self.board_view_panel(ui),
            docking::JOB => self.job_tab(ui),
            docking::PARTS => self.parts_tab(ui),
            docking::FEEDERS => self.feeders_tab(ui),
            docking::PACKAGES => self.packages_tab(ui),
            docking::PANELS => self.panels_tab(ui),
            docking::BOARDS => self.boards_tab(ui),
            docking::LOAD_SHEET => self.load_sheet_tab(ui),
            docking::TOOLS => self.tools_tab(ui),
            docking::PROBLEMS => self.problems_tab(ui),
            docking::CONSOLE => self.log_tab(ui),
            docking::GUIDE => self.guide_panel(ui),
            docking::SLOTS => self.slots_panel(ui),
            docking::NODES => self.nodes_panel(ui),
            docking::CAMERA => self.camera_panel(ui),
            docking::ATTACHMENTS => {
                let code = self.s.lang().code();
                // the window keeps nothing of the project, so nothing is read again after a write
                self.attachments.show(ui, None, code);
            }
            docking::MACHINE => {
                egui::ScrollArea::vertical()
                    .id_salt("machine_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        self.machine_tab(ui);
                        super::rowsui::jog_section(ui, &mut self.s);
                    });
            }
            other => {
                if let Some(command) = Command::from_panel(other) {
                    self.command_panel(command, ui);
                }
            }
        }
    }

    /// The colour of a slot by its state.
    fn slot_colour(state: crate::slotbank::State, pal: &Palette) -> Color32 {
        use crate::slotbank::State;
        match state {
            State::Free => alpha(col(pal.dim), 70),
            State::Occupied => col(pal.ok),
            State::Depleted => col(pal.warn),
            State::Jammed => col(pal.danger),
        }
    }

    /// The banks of feeders: a square for each slot, coloured by its state, and a line for each feeder.
    fn slots_panel(&mut self, ui: &mut egui::Ui) {
        use crate::slotbank::Bank;
        let pal = self.s.ui.theme.palette();
        let lang = self.s.lang();
        ui.label(RichText::new(tr(Text::SlotsHint, lang)).color(col(pal.dim)));
        ui.label(RichText::new(tr(Text::NodeSimOnly, lang)).color(col(pal.dim)));
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr(Text::SlotsExample, lang)).clicked() {
                let cfg = self.s.ws.cfg.clone();
                self.s.bench.load_table(nodeview::EXAMPLE_TABLE, &cfg);
            }
            if ui.button(tr(Text::SlotsRead, lang)).clicked() {
                self.s.bench.ask();
            }
            let mut jam = self.s.bench.feeder_jammed;
            if ui.checkbox(&mut jam, tr(Text::NodeJam, lang)).changed() {
                self.s.bench.jam_feeder(jam);
            }
        });
        // a table that was read from a file is saved back to it, while the file is as it was read
        if let Some(source) = self.s.bench.source.clone() {
            ui.horizontal_wrapped(|ui| {
                ui.label(format!(
                    "{}  ({})",
                    super::workspace::file_name(&source.path),
                    source.revision
                ));
                if self.s.bench.dirty {
                    ui.label(RichText::new(tr(Text::SlotsUnsaved, lang)).color(col(pal.warn)));
                }
                if ui
                    .add_enabled(
                        self.s.bench.dirty,
                        egui::Button::new(tr(Text::SlotsSave, lang)),
                    )
                    .clicked()
                {
                    let cfg = self.s.ws.cfg.clone();
                    match self.s.bench.save(&cfg) {
                        Ok(_) => self.s.log.info(tr(Text::SlotsSaved, lang).to_string()),
                        Err(_) => self.s.log.error(tr(Text::SlotsChanged, lang).to_string()),
                    }
                }
                if ui.button(tr(Text::SlotsFileAgain, lang)).clicked() {
                    let cfg = self.s.ws.cfg.clone();
                    self.s.bench.read_again(&cfg);
                }
            });
        }
        if let Some(m) = &self.s.bench.message {
            ui.label(RichText::new(m).color(col(pal.danger)));
        }
        egui::ScrollArea::vertical()
            .id_salt("slots_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for bank in Bank::ALL {
                    let cells = self.s.bench.cells(bank);
                    ui.label(
                        RichText::new(format!(
                            "{} - {} {}",
                            tr(nodeview::bank_text(bank), lang),
                            self.s.bench.layout.free_slots(bank),
                            tr(Text::SlotFree, lang)
                        ))
                        .strong(),
                    );
                    let gap = 1.5;
                    let side =
                        ((ui.available_width() / cells.len().max(1) as f32) - gap).clamp(3.0, 12.0);
                    let (rect, _) = ui.allocate_exact_size(
                        egui::vec2((side + gap) * cells.len() as f32, side),
                        egui::Sense::hover(),
                    );
                    let painter = ui.painter_at(rect);
                    for (i, c) in cells.iter().enumerate() {
                        let x = rect.left() + (side + gap) * i as f32;
                        painter.rect_filled(
                            egui::Rect::from_min_size(
                                egui::pos2(x, rect.top()),
                                egui::vec2(side, side),
                            ),
                            1.0,
                            PnpApp::slot_colour(c.state, &pal),
                        );
                    }
                }
                ui.add_space(6.0);
                let mut rows: Vec<_> = self.s.bench.layout.entries().to_vec();
                rows.sort_by_key(|a| (a.bank, a.first));
                let mut change: Option<(String, crate::slotbank::State)> = None;
                for e in rows {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "{}  {} {}-{}  {} mm  {}",
                                e.id,
                                tr(nodeview::bank_text(e.bank), lang),
                                e.first,
                                e.last(),
                                e.tape_mm,
                                tr(nodeview::state_text(e.state), lang)
                            ))
                            .color(PnpApp::slot_colour(e.state, &pal)),
                        );
                        // the states the rules allow from this one, for a table that is edited in place
                        if self.s.bench.source.is_some() {
                            use crate::slotbank::State;
                            let to: &[State] = match e.state {
                                State::Occupied => &[State::Depleted, State::Jammed, State::Free],
                                State::Depleted | State::Jammed => &[State::Occupied, State::Free],
                                State::Free => &[],
                            };
                            for s in to {
                                if ui
                                    .small_button(tr(nodeview::state_text(*s), lang))
                                    .clicked()
                                {
                                    change = Some((e.id.clone(), *s));
                                }
                            }
                        }
                    });
                }
                if let Some((id, to)) = change {
                    self.s.bench.set_state(&id, to);
                }
            });
    }

    /// The head node and the feeder node: whether each answers, whether the machine may move, and what holds them.
    fn nodes_panel(&mut self, ui: &mut egui::Ui) {
        let pal = self.s.ui.theme.palette();
        let lang = self.s.lang();
        ui.label(RichText::new(tr(Text::NodeSimOnly, lang)).color(col(pal.dim)));
        let light = |l: Light| match l {
            Light::Answers => col(pal.ok),
            Light::Unknown => col(pal.dim),
            Light::Silent | Light::Held => col(pal.warn),
            Light::Denied => col(pal.danger),
        };
        let [head_watch, feeders_watch] = self.s.bench.watches();
        for (name, l, watch) in [
            (Text::NodeHead, self.s.bench.head_light, head_watch),
            (Text::NodeFeeders, self.s.bench.feeders_light, feeders_watch),
        ] {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(tr(name, lang)).strong());
                ui.label(RichText::new(tr(l.text(), lang)).color(light(l)));
            });
            if let Some((ms, short)) = watch {
                ui.label(
                    RichText::new(format!("{}: {ms}", tr(Text::NodeWatch, lang)))
                        .color(col(pal.dim)),
                );
                if short {
                    ui.label(RichText::new(tr(Text::NodeWatchShort, lang)).color(col(pal.warn)));
                }
            }
        }
        let (word, colour) = if self.s.bench.xy_clear {
            (Text::NodeXyClear, col(pal.ok))
        } else {
            (Text::NodeXyBlocked, col(pal.warn))
        };
        ui.label(RichText::new(tr(word, lang)).color(colour));
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr(Text::NodeAsk, lang)).clicked() {
                self.s.bench.ask();
            }
            // nobody confirms a stop that has not arrived
            let held = self.s.bench.held() && !self.s.bench.stop_pending();
            if ui
                .add_enabled(held, egui::Button::new(tr(Text::NodeAcknowledge, lang)))
                .clicked()
            {
                self.s.bench.acknowledge();
            }
            // the stop is always at hand: it does not wait for an answer and it is sent again until the nodes have it
            if ui
                .button(RichText::new(tr(Text::NodeStop, lang)).color(col(pal.danger)))
                .clicked()
            {
                self.s.stop_nodes();
            }
        });
        if self.s.bench.head_still_waiting() {
            ui.label(RichText::new(tr(Text::NodeStillWaiting, lang)).color(col(pal.warn)));
        } else if let Some(e) = &self.s.bench.head_refused {
            ui.label(RichText::new(e.localized(lang)).color(col(pal.warn)));
        }
        if self.s.bench.feeders_stop_pressed() {
            ui.label(RichText::new(tr(Text::NodeStopPressed, lang)).color(col(pal.warn)));
        } else if let Some(e) = &self.s.bench.feeders_refused {
            let said = format!("{}: {}", tr(Text::NodeFeeders, lang), e.localized(lang));
            ui.label(RichText::new(said).color(col(pal.warn)));
        }
        // each feeder in its safe state has its own button: one position for each press
        if !self.s.bench.safe_feeders.is_empty() {
            ui.label(RichText::new(tr(Text::NodeFeederSafeHelp, lang)).color(col(pal.warn)));
            let can = self.s.bench.can_confirm_feeder();
            let mut pressed = None;
            ui.horizontal_wrapped(|ui| {
                for slot in &self.s.bench.safe_feeders {
                    let word = format!("{} {slot}", tr(Text::NodeFeederConfirm, lang));
                    if ui.add_enabled(can, egui::Button::new(word)).clicked() {
                        pressed = Some(*slot);
                    }
                }
            });
            if let Some(slot) = pressed {
                self.s.bench.confirm_feeder(slot);
            }
        }
        if let Some((slot, e)) = &self.s.bench.feeder_refused {
            let said = format!(
                "{} ({slot}): {}",
                tr(Text::NodeFeederRefused, lang),
                e.localized(lang)
            );
            ui.label(RichText::new(said).color(col(pal.warn)));
        }
        ui.label(RichText::new(tr(Text::NodeStopHelp, lang)).color(col(pal.dim)));
        // Esc in the background: off until the person turns it on, with the warning in front of the box
        ui.checkbox(
            &mut self.s.ui.global_stop_key,
            tr(Text::GlobalStopKey, lang),
        );
        let warn = if self.s.ui.global_stop_key {
            pal.warn
        } else {
            pal.dim
        };
        ui.label(RichText::new(tr(Text::GlobalStopWarn, lang)).color(col(warn)));
        if self.s.bench.stop_pending() {
            ui.label(RichText::new(tr(Text::NodeStopPending, lang)).color(col(pal.warn)));
        }
        let mut down = self.s.bench.nozzle_down;
        if ui
            .checkbox(&mut down, tr(Text::NodeNozzleDown, lang))
            .changed()
        {
            self.s.bench.lower_nozzle(down);
        }
        let mut cut = self.s.bench.head_cut;
        if ui.checkbox(&mut cut, tr(Text::NodeCut, lang)).changed() {
            self.s.bench.cut_head(cut);
        }
    }

    /// The map of the work table with its layers.
    fn board_view_panel(&mut self, ui: &mut egui::Ui) {
        let lang = self.s.lang();
        if self.s.scene.is_none() {
            self.no_board(ui);
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut self.s.ui.layers.parts, tr(Text::LayerParts, lang));
            ui.checkbox(&mut self.s.ui.layers.feeders, tr(Text::LayerFeeders, lang));
            ui.checkbox(&mut self.s.ui.layers.path, tr(Text::LayerPath, lang));
            ui.checkbox(
                &mut self.s.ui.layers.polarity,
                tr(Text::LayerPolarity, lang),
            );
            let moved = !self.s.view.is_default();
            if ui
                .add_enabled(moved, egui::Button::new(tr(Text::FitView, lang)))
                .clicked()
            {
                self.s.view.reset();
            }
        });
        let map_h = ui.available_height().max(120.0);
        self.paint_map(ui, map_h);
    }

    /// What a panel shows while there is no board: what to do and a button that loads the example board.
    fn no_board(&mut self, ui: &mut egui::Ui) {
        let lang = self.s.lang();
        let load = style::empty_state(
            ui,
            Phoenix::Pnp,
            Icon::Layers,
            say(&ribbon::W_EMPTY_TITLE, lang),
            tr(Text::DropHere, lang),
            Some(say(&ribbon::W_LOAD_BOARD, lang)),
        );
        if load {
            self.s.load_sample(&samples::board());
        }
    }

    /// What a panel shows while it waits for a file: its name, which file it needs and a button that opens the file picker.
    fn needs_file(&mut self, ui: &mut egui::Ui, icon: Icon, title: Text, hint: Text) {
        let lang = self.s.lang();
        let open = style::empty_state(
            ui,
            Phoenix::Pnp,
            icon,
            tr(title, lang),
            tr(hint, lang),
            Some(say(&ribbon::W_OPEN, lang)),
        );
        if open {
            self.s.open_browser(Purpose::Files);
        }
    }

    /// The calibrations of the camera, with the tool and the result of their own.
    fn camera_panel(&mut self, ui: &mut egui::Ui) {
        let lang = self.s.lang();
        self.camera_slot.swap_with(&mut self.s.tools);
        ui.horizontal_wrapped(|ui| {
            for tool in CAMERA_TOOLS {
                if ui
                    .selectable_label(self.s.tools.tool == tool, tr(tool.text(), lang))
                    .clicked()
                    && self.s.tools.tool != tool
                {
                    self.s.tools.tool = tool;
                    self.s.tools.clear_result();
                }
            }
        });
        ui.separator();
        let hint = match self.s.tools.tool {
            Tool::CameraPattern => Text::HintCameraPattern,
            Tool::CameraCombined => Text::HintCameraCombined,
            _ => Text::HintCamera,
        };
        self.tool_io(ui, Some(hint));
        self.camera_slot.swap_with(&mut self.s.tools);
    }

    /// The panel of one command: the arguments, a button that runs the command-line program and what it printed.
    fn command_panel(&mut self, command: Command, ui: &mut egui::Ui) {
        let pal = self.s.ui.theme.palette();
        let lang = self.s.lang();
        let limit = Duration::from_secs(u64::from(self.s.ui.command_timeout_s));
        let program = cmdpanel::program_beside(std::env::current_exe().ok().as_deref());
        ui.label(RichText::new(tr(command.hint(), lang)).color(col(pal.dim)));
        if matches!(
            command,
            Command::DriverCheck
                | Command::DriverTest
                | Command::DriverRun
                | Command::SafetyReplay
                | Command::HomingRepeat
                | Command::Bringup
        ) {
            ui.label(RichText::new(tr(Text::CmdSimulatedOnly, lang)).color(col(pal.dim)));
        }
        // a command that runs the simulated machine does not start while a general stop or a hold stands
        let halted = command.moves_machine() && self.s.bench.halted();
        if halted {
            ui.label(RichText::new(tr(Text::JobHeld, lang)).color(col(pal.warn)));
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(tr(Text::CmdArguments, lang)).strong());
            ui.label(RichText::new(command.usage()).monospace());
        });
        if command == Command::GerberPaste {
            self.paste_picture(ui);
        }
        let Some(panel) = self.s.commands.panel_mut(command) else {
            return;
        };
        ui.add(
            egui::TextEdit::singleline(&mut panel.args)
                .font(egui::TextStyle::Monospace)
                .desired_width(f32::INFINITY),
        );
        ui.horizontal(|ui| {
            let running = panel.is_running();
            if ui
                .add_enabled(
                    !running && !halted,
                    egui::Button::new(tr(Text::CmdRun, lang)),
                )
                .clicked()
            {
                panel.start(program.clone(), lang, limit);
            }
            if running {
                ui.spinner();
                ui.label(tr(Text::CmdRunning, lang));
            }
        });
        if let Some(e) = &panel.refused {
            ui.label(
                RichText::new(format!(
                    "{} {}",
                    tr(Text::CmdBadArguments, lang),
                    e.describe()
                ))
                .color(col(pal.danger)),
            );
        }
        if let Some(out) = &panel.last {
            if let Some(why) = &out.failed_to_start {
                ui.label(RichText::new(tr(Text::CmdNoProgram, lang)).color(col(pal.danger)));
                ui.label(RichText::new(why).monospace().color(col(pal.dim)));
            } else if out.stopped {
                ui.label(RichText::new(tr(Text::CmdStopped, lang)).color(col(pal.warn)));
            } else if out.timed_out {
                ui.label(RichText::new(tr(Text::CmdTimedOut, lang)).color(col(pal.warn)));
            } else if let Some(code) = out.code {
                let colour = if code == 0 {
                    col(pal.ok)
                } else {
                    col(pal.danger)
                };
                ui.label(
                    RichText::new(format!("{} {code}", tr(Text::CmdFinished, lang)))
                        .strong()
                        .color(colour),
                );
            }
            ui.label(RichText::new(tr(Text::CmdOutput, lang)).strong());
            egui::ScrollArea::vertical()
                .id_salt(("command_output", command.panel_id()))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.label(RichText::new(&out.text).monospace());
                });
        }
    }

    /// The picture of the openings of the paste layer named in the arguments of `gerber-paste`.
    fn paste_picture(&mut self, ui: &mut egui::Ui) {
        let lang = self.s.lang();
        if ui.button(tr(Text::PasteDraw, lang)).clicked() {
            let args = self
                .s
                .commands
                .panel_mut(Command::GerberPaste)
                .map(|p| p.args.clone())
                .unwrap_or_default();
            self.s.load_paste_layer(&args);
        }
        if let Some(layer) = &self.s.paste_layer {
            ui.label(layer.apertures.len().to_string());
            super::rowsui::draw_paste(ui, layer);
        }
    }

    fn job_tab(&mut self, ui: &mut egui::Ui) {
        let pal = self.s.ui.theme.palette();
        let lang = self.s.lang();
        match self.s.summary() {
            Some(m) => {
                ui.label(format!(
                    "{} {} | {} {} | {} {} | {:.0} mm {} | {:.0} s {}",
                    m.parts,
                    tr(Text::SumParts, lang),
                    m.batches,
                    tr(Text::SumBatches, lang),
                    m.tip_changes,
                    tr(Text::SumTipChanges, lang),
                    m.travel_mm,
                    tr(Text::SumTravel, lang),
                    m.seconds,
                    tr(Text::SumTime, lang)
                ));
            }
            None => {
                ui.label(RichText::new(tr(Text::NoPlan, lang)).color(col(pal.dim)));
                self.no_board(ui);
                return;
            }
        }
        ui.separator();
        let side = self.s.ws.options.side;
        let mut rows = match self.s.planned.as_ref() {
            Some(planned) => jobtab::job_rows(planned, &self.s.ws.dnp, side, self.s.session.job()),
            None => return,
        };
        let prog = jobtab::progress(self.s.session.job());
        let counts = jobtab::counts(&rows);
        let nozzles = jobtab::nozzle_line(self.s.session.job(), |t| tr(t, lang));
        if !nozzles.is_empty() {
            ui.label(
                RichText::new(format!("{}  {}", tr(Text::Nozzles, lang), nozzles))
                    .color(col(pal.dim)),
            );
        }
        ui.horizontal_wrapped(|ui| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            ui.label(
                RichText::new(tr(Text::ProgressLabel, lang))
                    .strong()
                    .color(col(pal.accent)),
            );
            ui.add(
                egui::ProgressBar::new(prog.fraction as f32)
                    .desired_width(ui.available_size_before_wrap().x.clamp(120.0, 260.0))
                    .text(format!(
                        "{}/{} ({:.0} %)",
                        prog.done,
                        prog.total,
                        prog.fraction * 100.0
                    )),
            );
            if let Some(job) = self.s.session.job() {
                ui.label(format!(
                    "{:.1} s {}",
                    prog.elapsed_s,
                    tr(Text::SumMachineTime, lang)
                ));
                ui.label(format!(
                    "{:.0} s {}",
                    prog.remaining_s,
                    tr(Text::RemainingLabel, lang)
                ));
                ui.label(format!(
                    "{:.0} {}",
                    job.parts_per_hour(),
                    tr(Text::PartsPerHour, lang)
                ));
            }
        });
        ui.horizontal_wrapped(|ui| {
            for (state, n) in PlaceState::ALL.iter().zip(counts) {
                if n > 0 {
                    ui.label(
                        RichText::new(format!("{}: {n}", tr(state.text(), lang)))
                            .color(state_color(*state, &pal)),
                    );
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            let current = match self.s.job_filter.state {
                Some(state) => tr(state.text(), lang),
                None => tr(Text::FilterAllStates, lang),
            };
            egui::ComboBox::from_id_salt("job_state_filter")
                .selected_text(current)
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut self.s.job_filter.state,
                        None,
                        tr(Text::FilterAllStates, lang),
                    );
                    for state in PlaceState::ALL {
                        ui.selectable_value(
                            &mut self.s.job_filter.state,
                            Some(state),
                            tr(state.text(), lang),
                        );
                    }
                });
            // the filter takes a further row, whole, rather than a sliver at the edge
            if ui.available_size_before_wrap().x < 170.0 {
                ui.end_row();
            }
            let room = ui.available_size_before_wrap().x - 10.0;
            ui.add(
                egui::TextEdit::singleline(&mut self.s.job_filter.text)
                    .desired_width(room.min(200.0))
                    .hint_text(tr(Text::FilterHint, lang)),
            );
            ui.checkbox(&mut self.s.job_filter.hide_done, tr(Text::HideDone, lang));
            if ui
                .add_enabled(
                    self.s.job_filter.is_active(),
                    egui::Button::new(tr(Text::ClearFilter, lang)),
                )
                .clicked()
            {
                self.s.job_filter.clear();
            }
            if ui
                .add_enabled(
                    self.s.session.has_job(),
                    egui::Button::new(tr(Text::CopyReport, lang)),
                )
                .clicked()
            {
                if let Some(text) = self.s.report_text() {
                    ui.ctx().copy_text(text);
                }
            }
        });
        let mut sort = self.s.plan_sort;
        ui.horizontal(|ui| {
            sort_picker(
                ui,
                "plan_sort",
                &[
                    (PlanColumn::Step, Text::Step),
                    (PlanColumn::Reference, Text::ColRef),
                    (PlanColumn::Value, Text::ColValue),
                    (PlanColumn::Feeder, Text::ColFeeder),
                    (PlanColumn::Nozzle, Text::ColNozzle),
                    (PlanColumn::Batch, Text::ColBatch),
                    (PlanColumn::Tip, Text::ColTip),
                    (PlanColumn::Status, Text::ColStatus),
                ],
                &mut sort,
                lang,
            );
        });
        self.s.plan_sort = sort;
        jobtab::sort_job(&mut rows, sort);
        let filter = self.s.job_filter.clone();
        let shown = jobtab::filter_rows(&rows, &filter);
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(format!(
                    "{}/{} {}",
                    shown.len(),
                    rows.len(),
                    tr(Text::ShownOf, lang)
                ))
                .color(col(pal.dim)),
            );
            if !self.s.session.has_job() {
                ui.label(RichText::new(tr(Text::NoJobYet, lang)).color(col(pal.dim)));
            }
        });
        let titles = [
            "#",
            tr(Text::ColRef, lang),
            tr(Text::ColValue, lang),
            tr(Text::ColFeeder, lang),
            tr(Text::ColNozzle, lang),
            tr(Text::ColBatch, lang),
            tr(Text::ColTip, lang),
            tr(Text::ColStatus, lang),
        ];
        let cells = longest(rows.iter().map(|r| {
            [
                r.row.step.to_string(),
                r.row.reference.clone(),
                r.row.value.clone(),
                r.row.feeder.clone(),
                r.row.nozzle.to_string(),
                r.row.batch.to_string(),
                r.row.tip.clone(),
                tr(r.state.text(), lang).to_string(),
            ]
        }));
        let mut widths = fitted(
            ui,
            &self.s.ui,
            "plan",
            &[44.0, 70.0, 100.0, 70.0, 56.0, 56.0, 80.0, 90.0],
            &titles,
            &cells,
        );
        let mut clicked: Option<String> = None;
        let next = jobtab::current_index(self.s.session.job());
        table_area(ui, "plan_table", &widths.clone(), false, |ui| {
            if let Some(i) = header(ui, &pal, "plan_head", &mut widths, &titles) {
                self.s.ui.set_column_width("plan", i, widths[i]);
            }
            egui::ScrollArea::vertical()
                .id_salt("plan_rows")
                .auto_shrink([false, false])
                .show_rows(ui, ROW_H, shown.len(), |ui, range| {
                    for i in range {
                        let r = shown[i];
                        let chosen = self.s.selection.is_part(&r.row.reference);
                        let current = r.row.step > 0 && next == Some(r.row.step - 1);
                        let number = |n: usize| {
                            if n == 0 {
                                "-".to_string()
                            } else {
                                n.to_string()
                            }
                        };
                        let resp = row_ui(
                            ui,
                            egui::Id::unique("plan_row").with(r.row.step).with(i),
                            chosen || current,
                            &pal,
                            true,
                            |ui| {
                                cell(ui, widths[0], number(r.row.step));
                                cell(ui, widths[1], r.row.reference.clone());
                                cell(ui, widths[2], r.row.value.clone());
                                cell(ui, widths[3], r.row.feeder.clone());
                                cell(ui, widths[4], number(r.row.nozzle));
                                cell(ui, widths[5], number(r.row.batch));
                                let tip = if r.row.tip_change {
                                    RichText::new(format!("{} *", r.row.tip)).color(col(pal.warn))
                                } else {
                                    RichText::new(r.row.tip.clone())
                                };
                                cell(ui, widths[6], tip);
                                let state = ui.add_sized(
                                    [widths[7], ROW_H - 2.0],
                                    egui::Label::new(
                                        RichText::new(tr(r.state.text(), lang))
                                            .color(state_color(r.state, &pal)),
                                    )
                                    .truncate(),
                                );
                                if !r.note.is_empty() {
                                    state.on_hover_text(r.note.as_str());
                                }
                            },
                        );
                        if resp.clicked() {
                            clicked = Some(r.row.reference.clone());
                        }
                    }
                });
        });
        if let Some(r) = clicked {
            self.s.selection.select_part(&r, self.s.planned.as_ref());
        }
    }

    /// The dialog of the error that stopped the job: what failed and what the person can do about it. The action chosen is carried out on the simulated job, which then goes on.
    fn error_window(&mut self, ctx: &egui::Context) {
        let Some(dialog) = jobtab::error_dialog(self.s.session.job()) else {
            return;
        };
        let pal = self.s.ui.theme.palette();
        let lang = self.s.lang();
        let f = &dialog.failure;
        let mut chosen: Option<Action> = None;
        egui::Window::new(tr(Text::ErrorTitle, lang))
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label(RichText::new(f.error.localized(lang)).color(col(pal.danger)));
                ui.add_space(4.0);
                let step = if f.at_pick {
                    tr(Text::StepPick, lang)
                } else {
                    tr(Text::StepPlace, lang)
                };
                ui.label(format!(
                    "{}: {}   {}: {}   {}: {}   {}: {step}",
                    tr(Text::ColRef, lang),
                    f.reference,
                    tr(Text::ColFeeder, lang),
                    f.feeder,
                    tr(Text::ColNozzle, lang),
                    f.nozzle + 1,
                    tr(Text::FailedStep, lang)
                ));
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    for action in Action::ALL {
                        if ui
                            .add_enabled(
                                dialog.allows(action),
                                egui::Button::new(tr(jobtab::action_text(action), lang)),
                            )
                            .clicked()
                        {
                            chosen = Some(action);
                        }
                    }
                });
            });
        if let Some(action) = chosen {
            self.s.decide(action);
        }
    }

    /// The work table seen from above: the parts at their places, the feeders and the path of the head, with the part that is next marked.
    fn paint_map(&mut self, ui: &mut egui::Ui, height: f32) {
        let pal = self.s.ui.theme.palette();
        let lang = self.s.lang();
        let layers = self.s.ui.layers;
        let size = Vec2::new(ui.available_width().max(100.0), height);
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 8.0, col(pal.panel));
        let Some(scene) = self.s.scene.as_ref() else {
            p.text(
                rect.center(),
                Align2::CENTER_CENTER,
                tr(Text::NoPlan, lang),
                FontId::proportional(14.0),
                col(pal.dim),
            );
            return;
        };
        if resp.dragged() {
            let d = resp.drag_delta();
            self.s.view.drag(f64::from(d.x), f64::from(d.y));
        }
        let centre = rect.center();
        if resp.hovered() {
            let wheel = ui.input(|i| i.smooth_scroll_delta.y);
            if wheel != 0.0 {
                if let Some(h) = resp.hover_pos() {
                    self.s.view.wheel(
                        f64::from(wheel),
                        (f64::from(h.x - centre.x), f64::from(h.y - centre.y)),
                    );
                }
            }
        }
        if resp.double_clicked() {
            self.s.view.reset();
        }
        let (w, h) = (f64::from(rect.width()), f64::from(rect.height()));
        let tf = Transform::new(&scene.bounds, (w, h), 48.0, &self.s.view);
        let k = tf.scale();
        let at = |q: Point| {
            let s = tf.to_screen(q);
            Pos2::new(centre.x + s.0 as f32, centre.y + s.1 as f32)
        };
        // the grid, as fine as the zoom allows
        let steps = [1.0, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0, 200.0, 500.0, 1000.0];
        let step = steps
            .iter()
            .copied()
            .find(|s| s * k >= 40.0)
            .unwrap_or(1000.0);
        let low = tf.to_world((-w / 2.0, h / 2.0));
        let high = tf.to_world((w / 2.0, -h / 2.0));
        let grid = Stroke::new(1.0, col(pal.grid));
        let mut x = (low.0 / step).floor() * step;
        let mut n = 0;
        while x <= high.0 && n < 400 {
            p.line_segment([at((x, low.1)), at((x, high.1))], grid);
            x += step;
            n += 1;
        }
        let mut y = (low.1 / step).floor() * step;
        n = 0;
        while y <= high.1 && n < 400 {
            p.line_segment([at((low.0, y)), at((high.0, y))], grid);
            y += step;
            n += 1;
        }
        let axis = Stroke::new(1.5, alpha(col(pal.dim), 160));
        p.line_segment([at((low.0, 0.0)), at((high.0, 0.0))], axis);
        p.line_segment([at((0.0, low.1)), at((0.0, high.1))], axis);
        // the board under its parts
        let mut board = Bounds::default();
        for sh in &scene.shapes {
            for c in sh.outline {
                board.add(c);
            }
        }
        if !board.is_empty() {
            let corners = Rect::from_two_pos(
                at((board.min.0 - 2.5, board.max.1 + 2.5)),
                at((board.max.0 + 2.5, board.min.1 - 2.5)),
            );
            p.rect_filled(corners, 6.0, col(pal.board));
            p.rect_stroke(
                corners,
                6.0,
                Stroke::new(1.5, alpha(col(pal.accent), 150)),
                StrokeKind::Outside,
            );
        }
        if layers.feeders {
            // the names are written when the nearest two feeders leave room for them
            let apart = scene
                .feeders
                .iter()
                .enumerate()
                .flat_map(|(i, a)| {
                    scene.feeders[i + 1..]
                        .iter()
                        .map(move |b| at(a.at).distance(at(b.at)))
                })
                .fold(f32::INFINITY, f32::min);
            for f in &scene.feeders {
                let c = at(f.at);
                let colour = if f.enabled {
                    col(pal.feeder)
                } else {
                    alpha(col(pal.feeder), 70)
                };
                let side = (2.2 * k as f32).clamp(4.0, 18.0).min(apart.max(4.0));
                let body = Rect::from_center_size(c, Vec2::new(side * 1.6, side));
                p.rect_filled(body, 2.0, colour.gamma_multiply(0.45));
                p.rect_stroke(body, 2.0, Stroke::new(1.0, colour), StrokeKind::Inside);
                p.circle_filled(c, 2.5, colour);
                if self.s.selection.is_feeder(&f.id) {
                    p.circle_stroke(c, 9.0, Stroke::new(2.0, col(pal.accent2)));
                }
                if apart >= 11.0 || self.s.selection.is_feeder(&f.id) {
                    p.text(
                        c + Vec2::new(side * 0.8 + 3.0, 0.0),
                        Align2::LEFT_CENTER,
                        &f.id,
                        FontId::proportional(11.0),
                        col(pal.dim),
                    );
                }
            }
        }
        if layers.path {
            let colours = [
                pal.path,
                pal.accent,
                pal.feeder,
                pal.warn,
                pal.accent2,
                pal.danger,
            ];
            // the trip of the head that is under way stands out; with many parts the others would hide the board
            let now = match self.s.session.next() {
                Next::Pick(i) | Next::Place(i) if self.s.session.has_job() => {
                    scene.shapes.iter().find(|s| s.index == i).map(|s| s.batch)
                }
                _ => None,
            };
            let faint = if scene.shapes.len() > 20 { 55 } else { 150 };
            for pair in scene.path.windows(2) {
                if pair[0].1 == pair[1].1 {
                    let c = col(colours[pair[0].1 % colours.len()]);
                    let stroke = if now == Some(pair[0].1) {
                        Stroke::new(2.0, c)
                    } else {
                        Stroke::new(1.0, alpha(c, faint))
                    };
                    p.line_segment([at(pair[0].0), at(pair[1].0)], stroke);
                }
            }
        }
        let job = self.s.session.job();
        let next = self.s.session.next();
        if layers.parts {
            for sh in &scene.shapes {
                let status = job.and_then(|j| j.status().get(sh.index).copied());
                let fill = match status {
                    Some(Status::Placed) => alpha(col(pal.ok), 200),
                    Some(Status::Deferred) => alpha(col(pal.warn), 200),
                    Some(Status::Skipped) => alpha(col(pal.warn), 110),
                    // a part that is not there yet: the dark body of a component
                    _ if pal.dark => Color32::from_rgb(44, 50, 56),
                    _ => Color32::from_rgb(104, 112, 120),
                };
                let chosen = self.s.selection.is_part(&sh.reference);
                let is_next = matches!(next, Next::Pick(i) | Next::Place(i) if i == sh.index);
                let stroke = if chosen {
                    Stroke::new(2.5, col(pal.accent2))
                } else if is_next {
                    Stroke::new(2.0, col(pal.warn))
                } else {
                    Stroke::new(1.0, col(pal.accent))
                };
                let px = (sh.size.0.max(sh.size.1) * k) as f32;
                if px < 5.0 {
                    let c = at(sh.at);
                    p.circle_filled(c, 2.5, fill);
                    if chosen || is_next {
                        p.circle_stroke(c, 5.0, stroke);
                    }
                } else {
                    let outline: Vec<Pos2> = sh.outline.iter().map(|q| at(*q)).collect();
                    p.add(egui::Shape::convex_polygon(outline, fill, stroke));
                    // the metal ends of a chip part
                    let (long, short) = sh.size;
                    if long <= 3.5 && long > short * 1.3 && px >= 8.0 {
                        let [a, b, c, d] = sh.outline.map(at);
                        let metal = Color32::from_rgb(190, 196, 204);
                        for quad in [
                            [a, a.lerp(b, 0.24), d.lerp(c, 0.24), d],
                            [a.lerp(b, 0.76), b, c, d.lerp(c, 0.76)],
                        ] {
                            p.add(egui::Shape::convex_polygon(
                                quad.to_vec(),
                                metal,
                                Stroke::NONE,
                            ));
                        }
                    }
                    // the name of a part that is big enough to hold it
                    if !chosen && (sh.size.0.min(sh.size.1) * k) as f32 >= 30.0 {
                        p.text(
                            at(sh.at),
                            Align2::CENTER_CENTER,
                            &sh.reference,
                            FontId::proportional(12.0),
                            Color32::WHITE,
                        );
                    }
                    if layers.polarity && px >= 10.0 && (long > 3.5 || long <= short * 1.3) {
                        let mark: Vec<Pos2> = sh.mark.iter().map(|q| at(*q)).collect();
                        p.add(egui::Shape::convex_polygon(
                            mark,
                            col(pal.warn),
                            Stroke::NONE,
                        ));
                    }
                }
                if chosen {
                    p.text(
                        at(sh.at) + Vec2::new(8.0, -8.0),
                        Align2::LEFT_BOTTOM,
                        &sh.reference,
                        FontId::proportional(12.0),
                        col(pal.text),
                    );
                }
            }
        }
        if let Some(head) = self.s.session.head() {
            let c = at(head);
            let cross = Stroke::new(1.5, col(pal.danger));
            p.circle_stroke(c, 8.0, cross);
            p.line_segment([c - Vec2::new(13.0, 0.0), c + Vec2::new(13.0, 0.0)], cross);
            p.line_segment([c - Vec2::new(0.0, 13.0), c + Vec2::new(0.0, 13.0)], cross);
        }
        p.rect_stroke(
            rect,
            8.0,
            Stroke::new(1.0, col(pal.line)),
            StrokeKind::Inside,
        );
        p.text(
            rect.right_bottom() - Vec2::new(10.0, 8.0),
            Align2::RIGHT_BOTTOM,
            format!(
                "{:.0} x {:.0} mm",
                scene.bounds.width(),
                scene.bounds.height()
            ),
            FontId::proportional(12.0),
            col(pal.dim),
        );
        if resp.clicked() {
            if let Some(pos) = resp.interact_pointer_pos() {
                let rel = (f64::from(pos.x - centre.x), f64::from(pos.y - centre.y));
                let world = tf.to_world(rel);
                let hit = scene
                    .hit(world, 8.0 / k.max(1e-6))
                    .and_then(|i| scene.shapes.get(i))
                    .map(|sh| sh.reference.clone());
                match hit {
                    Some(r) => self.s.selection.select_part(&r, self.s.planned.as_ref()),
                    None => self.s.selection.clear(),
                }
            }
        }
    }

    fn parts_tab(&mut self, ui: &mut egui::Ui) {
        let pal = self.s.ui.theme.palette();
        let lang = self.s.lang();
        let mut rows = part_rows(&self.s.ws, self.s.planned.as_ref(), self.s.session.job());
        let mut sort = self.s.parts_sort;
        ui.horizontal_wrapped(|ui| {
            ui.label(format!("{} {}", rows.len(), tr(Text::SumParts, lang)));
            sort_picker(
                ui,
                "parts_sort",
                &[
                    (PartColumn::Reference, Text::ColRef),
                    (PartColumn::Value, Text::ColValue),
                    (PartColumn::Package, Text::ColPackage),
                    (PartColumn::X, Text::ColX),
                    (PartColumn::Y, Text::ColY),
                    (PartColumn::Rotation, Text::ColRot),
                    (PartColumn::Side, Text::ColSide),
                    (PartColumn::Feeder, Text::ColFeeder),
                    (PartColumn::Status, Text::ColStatus),
                ],
                &mut sort,
                lang,
            );
        });
        self.s.parts_sort = sort;
        sort_parts(&mut rows, sort);
        let titles = [
            tr(Text::ColRef, lang),
            tr(Text::ColValue, lang),
            tr(Text::ColPackage, lang),
            tr(Text::ColX, lang),
            tr(Text::ColY, lang),
            tr(Text::ColRot, lang),
            tr(Text::ColSide, lang),
            tr(Text::ColFeeder, lang),
            tr(Text::ColStatus, lang),
        ];
        let cells = longest(rows.iter().map(|r| {
            let side = if r.side == Side::Top {
                Text::SideTop
            } else {
                Text::SideBottom
            };
            [
                r.reference.clone(),
                r.value.clone(),
                r.package.clone(),
                format!("{:.3}", r.x),
                format!("{:.3}", r.y),
                format!("{:.1}", r.rotation),
                tr(side, lang).to_string(),
                r.feeder.clone(),
                status_label(r.status, lang, &pal).0.to_string(),
            ]
        }));
        let mut widths = fitted(
            ui,
            &self.s.ui,
            "parts",
            &[70.0, 100.0, 120.0, 70.0, 70.0, 60.0, 70.0, 70.0, 90.0],
            &titles,
            &cells,
        );
        let mut clicked: Option<String> = None;
        table_area(ui, "parts_table", &widths.clone(), false, |ui| {
            if let Some(i) = header(ui, &pal, "parts_head", &mut widths, &titles) {
                self.s.ui.set_column_width("parts", i, widths[i]);
            }
            egui::ScrollArea::vertical()
                .id_salt("part_rows")
                .auto_shrink([false, false])
                .show_rows(ui, ROW_H, rows.len(), |ui, range| {
                    for i in range {
                        let r = &rows[i];
                        let chosen = self.s.selection.is_part(&r.reference);
                        let (status_text, status_color) = status_label(r.status, lang, &pal);
                        let side = if r.side == Side::Top {
                            tr(Text::SideTop, lang)
                        } else {
                            tr(Text::SideBottom, lang)
                        };
                        let dim = r.excluded;
                        let tint = |t: RichText| {
                            if dim {
                                t.color(col(pal.dim)).strikethrough()
                            } else {
                                t
                            }
                        };
                        let resp = row_ui(
                            ui,
                            egui::Id::unique("part_row").with(i),
                            chosen,
                            &pal,
                            true,
                            |ui| {
                                cell(ui, widths[0], tint(RichText::new(r.reference.clone())));
                                cell(ui, widths[1], tint(RichText::new(r.value.clone())));
                                cell(ui, widths[2], tint(RichText::new(r.package.clone())));
                                cell(ui, widths[3], format!("{:.3}", r.x));
                                cell(ui, widths[4], format!("{:.3}", r.y));
                                cell(ui, widths[5], format!("{:.1}", r.rotation));
                                cell(ui, widths[6], side);
                                cell(ui, widths[7], r.feeder.clone());
                                cell(
                                    ui,
                                    widths[8],
                                    RichText::new(status_text).color(status_color),
                                );
                            },
                        );
                        if resp.clicked() {
                            clicked = Some(r.reference.clone());
                        }
                    }
                });
        });
        if let Some(r) = clicked {
            self.s.selection.select_part(&r, self.s.planned.as_ref());
        }
    }

    fn packages_tab(&mut self, ui: &mut egui::Ui) {
        let pal = self.s.ui.theme.palette();
        let lang = self.s.lang();
        let rows = package_rows(&self.s.ws);
        let mut add = false;
        ui.horizontal_wrapped(|ui| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            ui.label(
                RichText::new(tr(Text::TabPackages, lang))
                    .strong()
                    .color(col(pal.accent)),
            );
            ui.add(
                egui::TextEdit::singleline(&mut self.s.new_package)
                    .desired_width(160.0)
                    .hint_text(tr(Text::NewPackageHint, lang)),
            );
            add = ui.button(tr(Text::AddPackage, lang)).clicked();
            if ui
                .add_enabled(
                    self.s.ws.can_undo(),
                    egui::Button::new(tr(Text::Undo, lang)),
                )
                .clicked()
            {
                self.s.undo();
            }
        });
        if add {
            let name = self.s.new_package.clone();
            if self.s.add_package(&name) {
                self.s.new_package.clear();
            }
        }
        ui.label(RichText::new(tr(Text::EditedNote, lang)).color(col(pal.dim)));
        super::rowsui::package_tools(ui, &mut self.s);
        let titles = [
            tr(Text::ColPackage, lang),
            tr(Text::ColKinds, lang),
            tr(Text::ColHeight, lang),
            tr(Text::ColRank, lang),
            tr(Text::ColTip, lang),
            tr(Text::ColTape, lang),
            tr(Text::ColBin, lang),
            tr(Text::ColRetries, lang),
            tr(Text::ColBodyLong, lang),
            tr(Text::ColBodyShort, lang),
            "",
        ];
        let mut widths = fitted(
            ui,
            &self.s.ui,
            "pkgsb",
            &[
                130.0, 50.0, 80.0, 60.0, 100.0, 80.0, 50.0, 70.0, 70.0, 70.0, 100.0,
            ],
            &titles,
            &[],
        );
        let mut pending: Option<(String, PartProps)> = None;
        let mut remove: Option<String> = None;
        let height = (ui.available_height() * 0.55).max(120.0);
        table_area(ui, "pkgs_table", &widths.clone(), true, |ui| {
            if let Some(i) = header(ui, &pal, "pkgs_head", &mut widths, &titles) {
                self.s.ui.set_column_width("pkgsb", i, widths[i]);
            }
            egui::ScrollArea::vertical()
                .id_salt("package_rows")
                .max_height(height)
                .auto_shrink([false, false])
                .show_rows(ui, ROW_H, rows.len(), |ui, range| {
                    for i in range {
                        let r = &rows[i];
                        let mut props = r.props.clone();
                        let mut changed = false;
                        ui.horizontal(|ui| {
                            let name = if r.defined {
                                RichText::new(r.name.clone())
                            } else {
                                RichText::new(format!("{} !", r.name)).color(col(pal.warn))
                            };
                            cell(ui, widths[0], name);
                            cell(ui, widths[1], r.count.to_string());
                            let mut h = r.shown.height_mm;
                            if ui
                                .add_sized(
                                    [widths[2], ROW_H - 2.0],
                                    egui::DragValue::new(&mut h)
                                        .range(0.0..=100.0)
                                        .speed(0.05)
                                        .max_decimals(2),
                                )
                                .changed()
                            {
                                props.height_mm = Some(h);
                                changed = true;
                            }
                            let mut rank = r.shown.rank;
                            if ui
                                .add_sized(
                                    [widths[3], ROW_H - 2.0],
                                    egui::DragValue::new(&mut rank).range(-1000..=1000),
                                )
                                .changed()
                            {
                                props.rank = Some(rank);
                                changed = true;
                            }
                            let mut tip = r.shown.nozzle_tip.clone();
                            if ui
                                .add_sized(
                                    [widths[4], ROW_H - 2.0],
                                    egui::TextEdit::singleline(&mut tip),
                                )
                                .changed()
                            {
                                let tip: String = tip.chars().take(64).collect();
                                props.nozzle_tip = (!tip.is_empty()).then_some(tip);
                                changed = true;
                            }
                            let mut tape = r.shown.tape_mm;
                            if ui
                                .add_sized(
                                    [widths[5], ROW_H - 2.0],
                                    egui::DragValue::new(&mut tape)
                                        .range(1.0..=100.0)
                                        .speed(0.1)
                                        .max_decimals(1),
                                )
                                .changed()
                            {
                                props.tape_mm = Some(tape);
                                changed = true;
                            }
                            let mut bin = r.shown.bin;
                            if ui
                                .add_sized(
                                    [widths[6], ROW_H - 2.0],
                                    egui::DragValue::new(&mut bin).range(0..=4),
                                )
                                .changed()
                            {
                                props.bin = Some(bin);
                                changed = true;
                            }
                            let mut retries = r.shown.pick_retries;
                            if ui
                                .add_sized(
                                    [widths[7], ROW_H - 2.0],
                                    egui::DragValue::new(&mut retries).range(0..=10),
                                )
                                .changed()
                            {
                                props.pick_retries = Some(retries);
                                changed = true;
                            }
                            let mut body = (
                                r.props.body_long_mm.unwrap_or(0.0),
                                r.props.body_short_mm.unwrap_or(0.0),
                            );
                            let long_changed = ui
                                .add_sized(
                                    [widths[8], ROW_H - 2.0],
                                    egui::DragValue::new(&mut body.0)
                                        .range(0.0..=1000.0)
                                        .speed(0.05)
                                        .max_decimals(2),
                                )
                                .changed();
                            let short_changed = ui
                                .add_sized(
                                    [widths[9], ROW_H - 2.0],
                                    egui::DragValue::new(&mut body.1)
                                        .range(0.0..=1000.0)
                                        .speed(0.05)
                                        .max_decimals(2),
                                )
                                .changed();
                            if long_changed || short_changed {
                                set_body(&mut props, body.0, body.1);
                                changed = true;
                            }
                            if r.defined && ui.small_button(tr(Text::DeleteRow, lang)).clicked() {
                                remove = Some(r.name.clone());
                            }
                        });
                        if changed {
                            pending = Some((r.name.clone(), props));
                        }
                    }
                });
        });
        if let Some((name, props)) = pending {
            self.s.edit_package(&name, props);
        }
        if let Some(name) = remove {
            self.s.delete_package(&name);
        }
        ui.separator();
        ui.label(
            RichText::new(tr(Text::KindsHeading, lang))
                .strong()
                .color(col(pal.accent)),
        );
        let kinds = kind_rows(&self.s.ws);
        let titles = [
            tr(Text::ColValue, lang),
            tr(Text::ColPackage, lang),
            tr(Text::ColKinds, lang),
            tr(Text::ColHeight, lang),
            tr(Text::ColRank, lang),
            tr(Text::ColTip, lang),
            tr(Text::ColTape, lang),
            "",
        ];
        let mut kw = fitted(
            ui,
            &self.s.ui,
            "kinds",
            &[110.0, 140.0, 60.0, 80.0, 50.0, 80.0, 80.0, 40.0],
            &titles,
            &[],
        );
        table_area(ui, "kinds_table", &kw.clone(), false, |ui| {
            if let Some(i) = header(ui, &pal, "kinds_head", &mut kw, &titles) {
                self.s.ui.set_column_width("kinds", i, kw[i]);
            }
            egui::ScrollArea::vertical()
                .id_salt("kind_rows")
                .auto_shrink([false, false])
                .show_rows(ui, ROW_H, kinds.len(), |ui, range| {
                    for i in range {
                        let r = &kinds[i];
                        ui.horizontal(|ui| {
                            cell(ui, kw[0], r.value.clone());
                            cell(ui, kw[1], r.package.clone());
                            cell(ui, kw[2], r.count.to_string());
                            cell(ui, kw[3], format!("{:.2}", r.height_mm));
                            cell(ui, kw[4], r.rank.to_string());
                            cell(ui, kw[5], r.tip.clone());
                            cell(ui, kw[6], format!("{:.1}", r.tape_mm));
                            if !r.described {
                                cell(ui, kw[7], RichText::new("!").color(col(pal.warn)));
                            }
                        });
                    }
                });
        });
    }

    fn feeders_tab(&mut self, ui: &mut egui::Ui) {
        let pal = self.s.ui.theme.palette();
        let lang = self.s.lang();
        let mut rows = feeder_rows(&self.s.ws, self.s.session.job());
        let mut sort = self.s.feeder_sort;
        ui.horizontal_wrapped(|ui| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            ui.label(format!("{} {}", rows.len(), tr(Text::TabFeeders, lang)));
            sort_picker(
                ui,
                "feeder_sort",
                &[
                    (FeederColumn::Id, Text::ColId),
                    (FeederColumn::Value, Text::ColValue),
                    (FeederColumn::Package, Text::ColPackage),
                    (FeederColumn::Count, Text::ColCount),
                    (FeederColumn::Left, Text::Left),
                    (FeederColumn::Slot, Text::ColSlot),
                ],
                &mut sort,
                lang,
            );
            if ui
                .add_enabled(
                    self.s.ws.can_undo(),
                    egui::Button::new(tr(Text::Undo, lang)),
                )
                .clicked()
            {
                self.s.undo();
            }
            if ui.button(tr(Text::AddFeeder, lang)).clicked() {
                self.s.add_feeder();
            }
        });
        self.s.feeder_sort = sort;
        sort_feeders(&mut rows, sort);
        self.feeder_form(ui);
        let titles = [
            tr(Text::ColId, lang),
            tr(Text::ColValue, lang),
            tr(Text::ColPackage, lang),
            tr(Text::ColX, lang),
            tr(Text::ColY, lang),
            tr(Text::ColCount, lang),
            tr(Text::Left, lang),
            tr(Text::ColSlot, lang),
            tr(Text::ColKind, lang),
            tr(Text::ColPriority, lang),
            tr(Text::ColEnabled, lang),
        ];
        let cells = longest(rows.iter().map(|r| {
            [
                r.id.clone(),
                r.value.clone(),
                r.package.clone(),
                format!("{:.1}", r.x),
                format!("{:.1}", r.y),
                r.count.to_string(),
                r.left.to_string(),
                r.slot.clone(),
                String::new(),
                String::new(),
                String::new(),
            ]
        }));
        let mut widths = fitted(
            ui,
            &self.s.ui,
            "feeders",
            &[
                60.0, 110.0, 130.0, 60.0, 60.0, 80.0, 80.0, 70.0, 60.0, 70.0, 40.0,
            ],
            &titles,
            &cells,
        );
        let mut commit = false;
        let mut cancel = false;
        table_area(ui, "feeders_table", &widths.clone(), false, |ui| {
            if let Some(i) = header(ui, &pal, "feeders_head", &mut widths, &titles) {
                self.s.ui.set_column_width("feeders", i, widths[i]);
            }
            egui::ScrollArea::vertical()
                .id_salt("feeder_rows")
                .auto_shrink([false, false])
                .show_rows(ui, ROW_H, rows.len(), |ui, range| {
                    for i in range {
                        let r = &rows[i];
                        let chosen = self.s.selection.is_feeder(&r.id);
                        let editing = self.s.edit.feeder.as_deref() == Some(r.id.as_str());
                        let mut count_rect = Rect::NOTHING;
                        let resp = row_ui(
                            ui,
                            egui::Id::unique("feeder_row").with(i),
                            chosen,
                            &pal,
                            !editing,
                            |ui| {
                                cell(ui, widths[0], r.id.clone());
                                cell(ui, widths[1], r.value.clone());
                                cell(ui, widths[2], r.package.clone());
                                cell(ui, widths[3], format!("{:.1}", r.x));
                                cell(ui, widths[4], format!("{:.1}", r.y));
                                if editing {
                                    let edit = ui.add_sized(
                                        [widths[5], ROW_H - 2.0],
                                        egui::TextEdit::singleline(&mut self.s.edit.text),
                                    );
                                    edit.request_focus();
                                    let enter = ui.input(|inp| inp.key_pressed(egui::Key::Enter));
                                    let escape = ui.input(|inp| inp.key_pressed(egui::Key::Escape));
                                    if escape {
                                        cancel = true;
                                    } else if enter || edit.lost_focus() {
                                        commit = true;
                                    }
                                } else {
                                    let c = ui.add_sized(
                                        [widths[5], ROW_H - 2.0],
                                        egui::Label::new(r.count.to_string()).truncate(),
                                    );
                                    count_rect = c.rect;
                                }
                                let left = if r.left < r.count {
                                    RichText::new(r.left.to_string()).color(col(pal.warn))
                                } else {
                                    RichText::new(r.left.to_string())
                                };
                                cell(ui, widths[6], left);
                                cell(ui, widths[7], r.slot.clone());
                                let kind = match r.kind {
                                    "tray" => Text::KindTray,
                                    "strip" => Text::KindStrip,
                                    "tube" => Text::KindTube,
                                    "bulk" => Text::KindBulk,
                                    _ => Text::KindTape,
                                };
                                cell(ui, widths[8], tr(kind, lang));
                                let prio = match r.priority {
                                    p if p < 0 => Text::PrioLow,
                                    0 => Text::PrioNormal,
                                    _ => Text::PrioHigh,
                                };
                                cell(ui, widths[9], tr(prio, lang));
                                cell(ui, widths[10], if r.enabled { "+" } else { "-" });
                            },
                        );
                        if resp.clicked() {
                            let on_count = resp
                                .interact_pointer_pos()
                                .is_some_and(|pos| count_rect.contains(pos));
                            if on_count {
                                self.s
                                    .edit
                                    .click_count(&mut self.s.selection, &r.id, r.count);
                            } else {
                                self.s.selection.select_feeder(&r.id);
                                self.s.edit.cancel();
                            }
                        }
                    }
                });
        });
        if cancel {
            self.s.edit.cancel();
        } else if commit {
            if let Some((id, n)) = self.s.edit.finish() {
                self.s.set_feeder_count(&id, n);
            } else {
                self.s.edit.cancel();
            }
        }
    }

    /// The form of the feeder that is chosen: everything about it that the table does not show, and the ways to change it.
    fn feeder_form(&mut self, ui: &mut egui::Ui) {
        let pal = self.s.ui.theme.palette();
        let lang = self.s.lang();
        let Some(id) = self.s.selection.feeder.clone() else {
            return;
        };
        let Some(index) = self.s.ws.feeders.iter().position(|f| f.base.id == id) else {
            return;
        };
        let mut spec = self.s.ws.feeders[index].clone();
        let before = spec.clone();
        let mut delete = false;
        ui.group(|ui| {
            ui.label(
                RichText::new(format!("{}: {id}", tr(Text::SelectedFeeder, lang)))
                    .strong()
                    .color(col(pal.accent)),
            );
            ui.horizontal_wrapped(|ui| {
                ui.label(tr(Text::ColValue, lang));
                ui.add(egui::TextEdit::singleline(&mut spec.base.value).desired_width(90.0));
                ui.label(tr(Text::ColPackage, lang));
                ui.add(egui::TextEdit::singleline(&mut spec.base.package).desired_width(90.0));
                ui.label(tr(Text::ColX, lang));
                ui.add(
                    egui::DragValue::new(&mut spec.base.x)
                        .speed(0.1)
                        .max_decimals(3),
                );
                ui.label(tr(Text::ColY, lang));
                ui.add(
                    egui::DragValue::new(&mut spec.base.y)
                        .speed(0.1)
                        .max_decimals(3),
                );
                ui.label(tr(Text::ColCount, lang));
                ui.add(egui::DragValue::new(&mut spec.base.count).range(0..=1_000_000));
                ui.label(tr(Text::ColWarn, lang));
                ui.add(egui::DragValue::new(&mut spec.warn_below).range(0..=1_000_000));
                ui.label(tr(Text::ColSlot, lang));
                let mut slot = spec.slot.clone().unwrap_or_default();
                if ui
                    .add(egui::TextEdit::singleline(&mut slot).desired_width(60.0))
                    .changed()
                {
                    let slot = slot.trim();
                    spec.slot = (!slot.is_empty()).then(|| slot.chars().take(32).collect());
                }
                ui.checkbox(&mut spec.enabled, tr(Text::ColEnabled, lang));
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(tr(Text::ColPriority, lang));
                let prio_text = match spec.priority {
                    p if p < 0 => tr(Text::PrioLow, lang),
                    0 => tr(Text::PrioNormal, lang),
                    _ => tr(Text::PrioHigh, lang),
                };
                egui::ComboBox::from_id_salt("feeder_priority")
                    .selected_text(prio_text)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut spec.priority, -1, tr(Text::PrioLow, lang));
                        ui.selectable_value(&mut spec.priority, 0, tr(Text::PrioNormal, lang));
                        ui.selectable_value(&mut spec.priority, 1, tr(Text::PrioHigh, lang));
                    });
                ui.label(tr(Text::ColKind, lang));
                let mut kind = match spec.kind {
                    FeederKind::Tape => 0,
                    FeederKind::Tray { .. } => 1,
                    FeederKind::Strip { .. } => 2,
                    FeederKind::Tube => 3,
                    FeederKind::Bulk => 4,
                };
                let was = kind;
                let kind_text = [
                    tr(Text::KindTape, lang),
                    tr(Text::KindTray, lang),
                    tr(Text::KindStrip, lang),
                    tr(Text::KindTube, lang),
                    tr(Text::KindBulk, lang),
                ];
                egui::ComboBox::from_id_salt("feeder_kind")
                    .selected_text(kind_text[kind])
                    .show_ui(ui, |ui| {
                        for (n, t) in kind_text.iter().enumerate() {
                            ui.selectable_value(&mut kind, n, *t);
                        }
                    });
                if kind != was {
                    spec.kind = match kind {
                        1 => FeederKind::Tray {
                            cols: 4,
                            rows: 4,
                            pitch_x: 10.0,
                            pitch_y: 10.0,
                            rotation: 0.0,
                        },
                        2 => FeederKind::Strip {
                            pitch: 4.0,
                            rotation: 0.0,
                        },
                        3 => FeederKind::Tube,
                        4 => FeederKind::Bulk,
                        _ => FeederKind::Tape,
                    };
                }
                match &mut spec.kind {
                    FeederKind::Tape | FeederKind::Tube | FeederKind::Bulk => {
                        ui.label(tr(Text::ColRot, lang));
                        angle_field(ui, &mut spec.tape_rotation);
                    }
                    FeederKind::Tray {
                        cols,
                        rows,
                        pitch_x,
                        pitch_y,
                        rotation,
                    } => {
                        ui.label(tr(Text::ColCols, lang));
                        ui.add(egui::DragValue::new(cols).range(1..=1000));
                        ui.label(tr(Text::ColRows, lang));
                        ui.add(egui::DragValue::new(rows).range(1..=1000));
                        ui.label(tr(Text::ColPitchX, lang));
                        ui.add(egui::DragValue::new(pitch_x).speed(0.1).max_decimals(3));
                        ui.label(tr(Text::ColPitchY, lang));
                        ui.add(egui::DragValue::new(pitch_y).speed(0.1).max_decimals(3));
                        ui.label(tr(Text::ColRot, lang));
                        angle_field(ui, rotation);
                        ui.label(tr(Text::ColFill, lang));
                        let fills = [
                            (TrayFill::Rows, Text::FillRows),
                            (TrayFill::Columns, Text::FillColumns),
                            (TrayFill::Snake, Text::FillSnake),
                        ];
                        let current = fills
                            .iter()
                            .find(|(f, _)| *f == spec.fill)
                            .map_or("", |(_, t)| tr(*t, lang));
                        egui::ComboBox::from_id_salt("feeder_fill")
                            .selected_text(current)
                            .show_ui(ui, |ui| {
                                for (f, t) in fills {
                                    ui.selectable_value(&mut spec.fill, f, tr(t, lang));
                                }
                            });
                    }
                    FeederKind::Strip { pitch, rotation } => {
                        ui.label(tr(Text::ColPitch, lang));
                        ui.add(egui::DragValue::new(pitch).speed(0.1).max_decimals(3));
                        ui.label(tr(Text::ColRot, lang));
                        angle_field(ui, rotation);
                    }
                }
                if ui.button(tr(Text::DeleteRow, lang)).clicked() {
                    delete = true;
                }
            });
        });
        if delete {
            self.s.delete_feeder(index);
        } else if spec != before {
            self.s.edit_feeder(index, spec);
        }
    }

    /// The panels: their children with the places, and the fiducials with the fit that moves the parts to where the panel really is.
    fn panels_tab(&mut self, ui: &mut egui::Ui) {
        let pal = self.s.ui.theme.palette();
        let lang = self.s.lang();
        let Some(panel) = self.s.ws.panel.clone() else {
            self.needs_file(ui, Icon::Grid, Text::TabPanels, Text::NoPanel);
            return;
        };
        ui.label(
            RichText::new(tr(Text::PanelChildren, lang))
                .strong()
                .color(col(pal.accent)),
        );
        let children = panel.children();
        let titles = [
            tr(Text::ColPanel, lang),
            tr(Text::ColChild, lang),
            tr(Text::ColKind, lang),
            tr(Text::ColName, lang),
            tr(Text::ColX, lang),
            tr(Text::ColY, lang),
            tr(Text::ColRot, lang),
        ];
        let mut widths = fitted(
            ui,
            &self.s.ui,
            "children",
            &[90.0, 70.0, 70.0, 100.0, 70.0, 70.0, 60.0],
            &titles,
            &[],
        );
        table_area(ui, "children_table", &widths.clone(), true, |ui| {
            if let Some(i) = header(ui, &pal, "children_head", &mut widths, &titles) {
                self.s.ui.set_column_width("children", i, widths[i]);
            }
            egui::ScrollArea::vertical()
                .id_salt("child_rows")
                .max_height(180.0)
                .show_rows(ui, ROW_H, children.len(), |ui, range| {
                    for i in range {
                        let c = &children[i];
                        ui.horizontal(|ui| {
                            let root = c.panel == panel.root();
                            let name = if root {
                                RichText::new(format!("{} *", c.panel))
                            } else {
                                RichText::new(c.panel.clone())
                            };
                            cell(ui, widths[0], name);
                            cell(ui, widths[1], c.id.clone());
                            cell(
                                ui,
                                widths[2],
                                if c.is_board {
                                    tr(Text::SrcBoard, lang)
                                } else {
                                    tr(Text::KindPanel, lang)
                                },
                            );
                            cell(ui, widths[3], c.target.clone());
                            cell(ui, widths[4], format!("{:.3}", c.x));
                            cell(ui, widths[5], format!("{:.3}", c.y));
                            cell(ui, widths[6], format!("{:.1}", c.rotation));
                        });
                    }
                });
        });
        ui.separator();
        ui.label(
            RichText::new(tr(Text::Fiducials, lang))
                .strong()
                .color(col(pal.accent)),
        );
        if self.s.fid_edit.len() != self.s.ws.design_fiducials.len() {
            self.s.fid_edit = fid_buffer(&self.s.ws);
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr(Text::LoadMarks, lang)).clicked() {
                self.s.open_browser(Purpose::Fiducials);
            }
            let any_on = self.s.fid_edit.iter().any(|e| e.on);
            if ui
                .add_enabled(any_on, egui::Button::new(tr(Text::ApplyFit, lang)))
                .clicked()
            {
                self.s.apply_fiducials();
            }
            let has = !self.s.ws.measured.is_empty();
            if ui
                .add_enabled(has, egui::Button::new(tr(Text::ClearFit, lang)))
                .clicked()
            {
                self.s.clear_fiducials();
            }
        });
        if let Some(f) = &self.s.ws.fit {
            ui.label(format!(
                "{}: {}, {} - {} {:.3} mm - {} {:.3} mm - {} {:.3}",
                tr(Text::FitSummary, lang),
                f.mode.title(lang),
                f.ids.len(),
                tr(Text::ResidualRms, lang),
                f.rms,
                tr(Text::ResidualMax, lang),
                f.max,
                tr(Text::FitTurn, lang),
                f.transform.rotation_deg()
            ));
        } else if let Some(e) = &self.s.ws.fit_error {
            ui.label(RichText::new(e.as_str()).color(col(pal.danger)));
        } else {
            ui.label(RichText::new(tr(Text::FitNone, lang)).color(col(pal.dim)));
        }
        if !self.s.ws.fit_warnings.is_empty() {
            ui.label(
                RichText::new(tr(Text::FitCheckMarks, lang))
                    .strong()
                    .color(col(pal.warn)),
            );
            for w in &self.s.ws.fit_warnings {
                ui.label(RichText::new(w.as_str()).color(col(pal.warn)));
            }
        }
        let rows = fiducial_rows(&self.s.ws);
        let titles = [
            tr(Text::ColId, lang),
            tr(Text::ColX, lang),
            tr(Text::ColY, lang),
            tr(Text::ColUse, lang),
            tr(Text::ColMeasuredX, lang),
            tr(Text::ColMeasuredY, lang),
            tr(Text::ColResidual, lang),
        ];
        let mut fw = fitted(
            ui,
            &self.s.ui,
            "fids",
            &[70.0, 80.0, 80.0, 40.0, 110.0, 110.0, 90.0],
            &titles,
            &[],
        );
        let mut edits = self.s.fid_edit.clone();
        table_area(ui, "fids_table", &fw.clone(), false, |ui| {
            if let Some(i) = header(ui, &pal, "fids_head", &mut fw, &titles) {
                self.s.ui.set_column_width("fids", i, fw[i]);
            }
            egui::ScrollArea::vertical()
                .id_salt("fiducial_rows")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for (r, e) in rows.iter().zip(edits.iter_mut()) {
                        ui.horizontal(|ui| {
                            cell(ui, fw[0], r.id.clone());
                            cell(ui, fw[1], format!("{:.3}", r.x));
                            cell(ui, fw[2], format!("{:.3}", r.y));
                            ui.add_sized(
                                [fw[3], ROW_H - 2.0],
                                egui::Checkbox::without_text(&mut e.on),
                            );
                            ui.add_sized(
                                [fw[4], ROW_H - 2.0],
                                egui::DragValue::new(&mut e.x).speed(0.05).max_decimals(3),
                            );
                            ui.add_sized(
                                [fw[5], ROW_H - 2.0],
                                egui::DragValue::new(&mut e.y).speed(0.05).max_decimals(3),
                            );
                            let residual = r.residual.map_or(String::new(), |v| format!("{v:.3}"));
                            let shown = match r.state {
                                MarkState::Suspect => {
                                    RichText::new(format!("{residual} ?")).color(col(pal.danger))
                                }
                                MarkState::Over => {
                                    RichText::new(format!("{residual} !")).color(col(pal.warn))
                                }
                                _ => RichText::new(residual),
                            };
                            cell(ui, fw[6], shown);
                        });
                    }
                });
        });
        if edits != self.s.fid_edit {
            self.s.fid_edit = edits;
        }
    }

    /// The boards of the panel and how many times it places each one.
    fn boards_tab(&mut self, ui: &mut egui::Ui) {
        let pal = self.s.ui.theme.palette();
        let lang = self.s.lang();
        let rows = board_rows(&self.s.ws);
        if self.s.ws.panel.is_none() {
            ui.label(RichText::new(tr(Text::SingleBoard, lang)).color(col(pal.dim)));
            let name = self
                .s
                .ws
                .names
                .get(&FileKind::Parts)
                .cloned()
                .unwrap_or_default();
            ui.label(format!(
                "{name}: {} {}",
                self.s.ws.parts.len(),
                tr(Text::SumParts, lang)
            ));
            return;
        }
        ui.label(
            RichText::new(format!(
                "{} - {} {}",
                tr(Text::BoardsOfPanel, lang),
                self.s.ws.parts.len(),
                tr(Text::SumParts, lang)
            ))
            .strong()
            .color(col(pal.accent)),
        );
        let titles = [
            tr(Text::ColId, lang),
            tr(Text::ColFile, lang),
            tr(Text::ColCopies, lang),
        ];
        let mut widths = fitted(
            ui,
            &self.s.ui,
            "boards",
            &[110.0, 260.0, 70.0],
            &titles,
            &[],
        );
        table_area(ui, "boards_table", &widths.clone(), false, |ui| {
            if let Some(i) = header(ui, &pal, "boards_head", &mut widths, &titles) {
                self.s.ui.set_column_width("boards", i, widths[i]);
            }
            egui::ScrollArea::vertical()
                .id_salt("board_rows")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for r in &rows {
                        ui.horizontal(|ui| {
                            cell(ui, widths[0], r.id.clone());
                            cell(ui, widths[1], r.file.clone());
                            cell(ui, widths[2], r.copies.to_string());
                        });
                    }
                });
        });
    }

    /// The window that picks a file or a folder.
    fn browser_window(&mut self, ctx: &egui::Context) {
        let Some(mut b) = self.s.browser.take() else {
            return;
        };
        let pal = self.s.ui.theme.palette();
        let lang = self.s.lang();
        let title = match b.purpose {
            Purpose::Files => tr(Text::PickFiles, lang),
            Purpose::Fiducials => tr(Text::PickMarks, lang),
            Purpose::Folder => tr(Text::PickFolder, lang),
        };
        let mut picked: Option<PathBuf> = None;
        let mut use_folder = false;
        let mut close = false;
        let mut open = true;
        let middle = ctx.content_rect().center() - Vec2::new(310.0, 190.0);
        egui::Window::new(title)
            .open(&mut open)
            .collapsible(false)
            .default_size([620.0, 460.0])
            .default_pos(Pos2::new(middle.x.max(8.0), middle.y.max(8.0)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui.button(tr(Text::UpFolder, lang)).clicked() {
                        b.up();
                    }
                    let edit = ui.add(
                        egui::TextEdit::singleline(&mut b.path_text)
                            .desired_width(ui.available_width()),
                    );
                    if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        if let Some(p) = b.go_typed() {
                            picked = Some(p);
                        }
                    }
                });
                if let Some(e) = &b.error {
                    ui.label(RichText::new(e.as_str()).color(col(pal.danger)));
                }
                if b.purpose != Purpose::Folder
                    && ui
                        .checkbox(&mut b.show_all, tr(Text::AllFiles, lang))
                        .changed()
                {
                    b.refresh();
                }
                egui::ScrollArea::vertical()
                    .max_height(300.0)
                    .show(ui, |ui| {
                        if b.entries.is_empty() {
                            ui.label(
                                RichText::new(tr(Text::EmptyFolder, lang)).color(col(pal.dim)),
                            );
                        }
                        for e in b.entries.clone() {
                            let label = if e.is_dir {
                                format!("{}/", e.name)
                            } else {
                                format!("{}    ({})", e.name, browse::size_text(e.size))
                            };
                            if ui.selectable_label(false, label).clicked() {
                                if let Some(p) = b.enter(&e.name) {
                                    picked = Some(p);
                                }
                            }
                        }
                    });
                ui.separator();
                ui.horizontal(|ui| {
                    if b.purpose == Purpose::Folder
                        && ui.button(tr(Text::UseFolder, lang)).clicked()
                    {
                        use_folder = true;
                    }
                    if ui.button(tr(Text::Close, lang)).clicked() {
                        close = true;
                    }
                });
            });
        self.s.browser = Some(b);
        if let Some(p) = picked {
            self.s.browser_pick(p);
        }
        if use_folder {
            self.s.browser_use_folder();
        } else if close || !open {
            self.s.close_browser();
        }
    }

    fn load_sheet_tab(&mut self, ui: &mut egui::Ui) {
        let pal = self.s.ui.theme.palette();
        let lang = self.s.lang();
        let Some(sheet) = self.s.ws.load_sheet() else {
            self.needs_file(ui, Icon::Report, Text::TabLoadSheet, Text::SlotsMissing);
            return;
        };
        let titles = [
            tr(Text::ColSlot, lang),
            tr(Text::ColValue, lang),
            tr(Text::ColPackage, lang),
            tr(Text::ColCount, lang),
            tr(Text::ColTape, lang),
            tr(Text::ColTip, lang),
            tr(Text::ColX, lang),
            tr(Text::ColY, lang),
        ];
        let mut widths = fitted(
            ui,
            &self.s.ui,
            "sheet",
            &[60.0, 110.0, 130.0, 60.0, 80.0, 80.0, 60.0, 60.0],
            &titles,
            &[],
        );
        table_area(ui, "sheet_table", &widths.clone(), false, |ui| {
            if let Some(i) = header(ui, &pal, "sheet_head", &mut widths, &titles) {
                self.s.ui.set_column_width("sheet", i, widths[i]);
            }
            egui::ScrollArea::vertical()
                .id_salt("sheet_rows")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for r in &sheet.rows {
                        ui.horizontal(|ui| {
                            cell(ui, widths[0], r.slot.id.clone());
                            cell(ui, widths[1], r.need.value.clone());
                            cell(ui, widths[2], r.need.package.clone());
                            cell(ui, widths[3], r.need.count.to_string());
                            cell(ui, widths[4], format!("{:.1}", r.need.tape_mm));
                            cell(ui, widths[5], r.need.tip.clone());
                            cell(ui, widths[6], format!("{:.1}", r.slot.x));
                            cell(ui, widths[7], format!("{:.1}", r.slot.y));
                        });
                    }
                    if !sheet.unassigned.is_empty() {
                        ui.separator();
                        ui.label(
                            RichText::new(tr(Text::Unassigned, lang))
                                .strong()
                                .color(col(pal.danger)),
                        );
                        for n in &sheet.unassigned {
                            ui.label(format!("{} / {} ({})", n.value, n.package, n.count));
                        }
                    }
                });
        });
    }

    fn machine_tab(&mut self, ui: &mut egui::Ui) {
        let pal = self.s.ui.theme.palette();
        let lang = self.s.lang();
        let mut nozzles = self.s.ws.cfg.nozzles;
        let mut speed = self.s.ws.cfg.x_speed_mm_s;
        let mut order = self.s.ws.cfg.order;
        let mut side = self.s.ws.options.side;
        let mut width = self.s.ws.options.board_width_mm.unwrap_or(0.0);
        let mut origin_x = self.s.ws.options.origin_x_mm;
        let mut board_changed = false;
        let mut rate = self.s.session.rate();
        let (mut machine_changed, mut order_changed, mut side_changed, mut rate_changed) =
            (false, false, false, false);
        egui::Grid::new("machine_grid")
            .num_columns(2)
            .spacing([12.0, 8.0])
            .show(ui, |ui| {
                ui.label(tr(Text::Side, lang));
                egui::ComboBox::from_id_salt("side")
                    .selected_text(if side == Side::Top {
                        tr(Text::SideTop, lang)
                    } else {
                        tr(Text::SideBottom, lang)
                    })
                    .show_ui(ui, |ui| {
                        side_changed |= ui
                            .selectable_value(&mut side, Side::Top, tr(Text::SideTop, lang))
                            .changed();
                        side_changed |= ui
                            .selectable_value(&mut side, Side::Bottom, tr(Text::SideBottom, lang))
                            .changed();
                    });
                ui.end_row();
                if side == Side::Bottom {
                    ui.label(tr(Text::BoardWidth, lang));
                    board_changed |= ui
                        .add(egui::DragValue::new(&mut width).range(0.0..=10_000.0))
                        .changed();
                    ui.end_row();
                    ui.label(tr(Text::BoardOriginX, lang));
                    board_changed |= ui
                        .add(egui::DragValue::new(&mut origin_x).range(-10_000.0..=10_000.0))
                        .changed();
                    ui.end_row();
                }
                ui.label(tr(Text::Nozzles, lang));
                machine_changed |= ui
                    .add(egui::DragValue::new(&mut nozzles).range(1..=6))
                    .changed();
                ui.end_row();
                ui.label(tr(Text::Speed, lang));
                machine_changed |= ui
                    .add(
                        egui::DragValue::new(&mut speed)
                            .range(1.0..=5000.0)
                            .speed(5.0),
                    )
                    .changed();
                ui.end_row();
                ui.label(tr(Text::Order, lang));
                egui::ComboBox::from_id_salt("order")
                    .selected_text(order.name())
                    .show_ui(ui, |ui| {
                        for o in ORDERS {
                            order_changed |= ui.selectable_value(&mut order, o, o.name()).changed();
                        }
                    });
                ui.end_row();
                ui.label("gui_steps_per_s");
                rate_changed |= ui
                    .add(
                        egui::DragValue::new(&mut rate)
                            .range(0.1..=1000.0)
                            .speed(0.1),
                    )
                    .changed();
                ui.end_row();
            });
        if side_changed {
            self.s.set_side(side);
        }
        if board_changed {
            self.s.set_board(Some(width), origin_x);
        }
        if machine_changed {
            self.s.set_machine(nozzles, speed);
        }
        if order_changed {
            self.s.set_order(order);
        }
        if rate_changed {
            self.s.ws.cfg.gui_steps_per_s = rate;
            self.s.session.set_rate(rate);
        }
        ui.separator();
        let cfg = &self.s.ws.cfg;
        let facts = [
            ("pick_s", cfg.pick_s.to_string()),
            ("place_s", cfg.place_s.to_string()),
            ("feed_s", cfg.feed_s.to_string()),
            ("tip_change_s", cfg.tip_change_s.to_string()),
            ("x_accel_mm_s2", cfg.x_accel_mm_s2.to_string()),
            ("y_accel_mm_s2", cfg.y_accel_mm_s2.to_string()),
            ("error_policy", format!("{:?}", cfg.error_policy)),
            ("fault_limit", cfg.fault_limit.to_string()),
            ("fault_action", cfg.fault_action.name().to_string()),
            ("vacuum", if cfg.vacuum { "on" } else { "off" }.to_string()),
            ("heads", cfg.head_list().len().to_string()),
            (
                "camera_units_per_px",
                if cfg.camera.units_per_px > 0.0 {
                    cfg.camera.units_per_px.to_string()
                } else {
                    "vision".to_string()
                },
            ),
            ("tip_compat_mode", cfg.tip_choice.name().to_string()),
            ("sim_seed", cfg.sim_seed.to_string()),
            ("gui_theme", cfg.gui_theme.clone()),
        ];
        egui::Grid::new("machine_facts")
            .num_columns(2)
            .spacing([12.0, 4.0])
            .show(ui, |ui| {
                for (k, v) in &facts {
                    ui.label(RichText::new(*k).color(col(pal.dim)));
                    ui.label(v);
                    ui.end_row();
                }
            });
        ui.separator();
        self.server_panel(ui);
    }

    /// The settings of the EH3D server, the state of the link and the login: the panel of `eh3d-view`, with its own words.
    fn server_panel(&mut self, ui: &mut egui::Ui) {
        let lang = super::serverui::view_lang(self.s.lang());
        self.s.server.refresh();
        // the shared panel of the server is wider than a narrow side column: what does not fit is reached sideways, not cut
        let busy = self.s.server.busy();
        if busy {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(tr(Text::CmdRunning, self.s.lang()));
            });
        }
        let action = ui
            .scope(|ui| {
                if busy {
                    ui.disable();
                }
                ui.spacing_mut().scroll = solid_bar();
                egui::ScrollArea::horizontal()
                    .id_salt("server_scroll")
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        eh3d_view::server_gui::show(ui, &mut self.s.server.panel, lang)
                    })
                    .inner
            })
            .inner;
        if let Some(action) = action {
            self.s.server_action(action);
        }
        super::rowsui::authorize_section(ui, &mut self.s);
    }

    fn tools_tab(&mut self, ui: &mut egui::Ui) {
        let lang = self.s.lang();
        let running = self.s.tool_running();
        let now = self.s.tools.tool;
        let family = ribbon::TOOL_FAMILIES
            .iter()
            .position(|(_, _, tools)| tools.contains(&now))
            .unwrap_or(0);
        let mut chosen = None;
        ui.horizontal_wrapped(|ui| {
            // the result of a tool under way is for its own page
            if running {
                ui.disable();
            }
            for (i, (name, _, tools)) in ribbon::TOOL_FAMILIES.iter().enumerate() {
                let words = RichText::new(say(name, lang)).strong();
                if ui.selectable_label(i == family, words).clicked() && i != family {
                    chosen = tools.first().copied();
                }
            }
        });
        let (name, _, tools) = ribbon::TOOL_FAMILIES[family];
        style::section(ui, say(name, lang));
        ui.horizontal_wrapped(|ui| {
            if running {
                ui.disable();
            }
            for tool in tools.iter().copied() {
                if ui
                    .selectable_label(now == tool, tr(tool.text(), lang))
                    .clicked()
                    && now != tool
                {
                    chosen = Some(tool);
                }
            }
        });
        if let Some(tool) = chosen {
            self.s.tools.tool = tool;
            self.s.tools.clear_result();
        }
        ui.separator();
        match self.s.tools.tool {
            Tool::Backlash => self.tool_backlash(ui),
            Tool::Runout => {
                self.tool_runout_settings(ui);
                self.tool_io(ui, Some(Text::HintRunout));
            }
            Tool::Camera => self.tool_io(ui, Some(Text::HintCamera)),
            Tool::Feeders => self.tool_io(ui, Some(Text::HintFeeders)),
            Tool::Polarity | Tool::Stock | Tool::Setup => {
                if matches!(self.s.tools.tool, Tool::Stock | Tool::Setup) {
                    ui.horizontal(|ui| {
                        ui.label(tr(Text::Boards, lang));
                        ui.add(egui::DragValue::new(&mut self.s.tools.boards).range(1..=1_000_000));
                    });
                }
                let mut side = self.s.tools.polarity_side;
                egui::ComboBox::from_id_salt("tool_side")
                    .selected_text(match side {
                        None => tr(Text::BothSides, lang),
                        Some(Side::Top) => tr(Text::SideTop, lang),
                        Some(Side::Bottom) => tr(Text::SideBottom, lang),
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut side, None, tr(Text::BothSides, lang));
                        ui.selectable_value(&mut side, Some(Side::Top), tr(Text::SideTop, lang));
                        ui.selectable_value(
                            &mut side,
                            Some(Side::Bottom),
                            tr(Text::SideBottom, lang),
                        );
                    });
                self.s.tools.polarity_side = side;
                let hint = (self.s.tools.tool == Tool::Setup).then_some(Text::HintSetupLife);
                self.tool_io(ui, hint);
            }
            Tool::Bom => {
                self.tool_order_settings(ui);
                self.tool_io(ui, Some(Text::HintBom));
            }
            Tool::Panel => {
                self.tool_panel_form(ui);
                self.tool_io(ui, None);
            }
            Tool::NozzleLife => self.tool_io(ui, Some(Text::HintLife)),
            Tool::Inspect => self.tool_io(ui, Some(Text::HintInspect)),
            Tool::FidCheck => self.tool_io(ui, Some(Text::HintFidCheck)),
            Tool::CameraPattern => self.tool_io(ui, Some(Text::HintCameraPattern)),
            Tool::CameraCombined => self.tool_io(ui, Some(Text::HintCameraCombined)),
            Tool::Queue => self.tool_queue(ui),
            Tool::FeederCheck | Tool::Compare | Tool::Preview => self.tool_io(ui, None),
            Tool::PartsDiff => {
                self.tool_diff_tolerances(ui);
                self.tool_io(ui, Some(Text::HintPartsDiff));
            }
            Tool::ConfigDiff => self.tool_io(ui, Some(Text::HintConfigDiff)),
            Tool::BoardStats => {
                self.tool_near_form(ui);
                self.tool_io(ui, Some(Text::HintBoardStats));
            }
            Tool::QueueStock => {
                self.tool_stock_queue_file(ui);
                self.tool_io(ui, Some(Text::HintQueueStock));
            }
            Tool::FeederDeplete => self.tool_io(ui, Some(Text::HintFeederDeplete)),
            Tool::FeederRefill => self.tool_io(ui, Some(Text::HintFeederRefill)),
            Tool::AsideSheet => {
                ui.checkbox(
                    &mut self.s.tools.aside_pending,
                    tr(Text::AsidePending, lang),
                );
                self.tool_io(ui, Some(Text::HintAsideSheet));
            }
            Tool::JobDiff => self.tool_io(ui, Some(Text::HintJobDiff)),
            Tool::FeederSlots => {
                self.tool_slots_form(ui);
                self.tool_io(ui, Some(Text::HintFeederSlots));
            }
            Tool::Runs => {
                self.tool_runs_form(ui);
                self.tool_io(ui, Some(Text::HintRuns));
            }
            Tool::Journal => {
                self.tool_journal_form(ui);
                self.tool_io(ui, Some(Text::HintJournal));
            }
            Tool::ReelRunway => {
                self.tool_runway_form(ui);
                self.tool_io(ui, Some(Text::HintReelRunway));
            }
            Tool::NozzleCompare => {
                self.tool_nozzles_form(ui);
                self.tool_io(ui, Some(Text::HintNozzleCompare));
            }
            Tool::Hotspots => {
                self.tool_runs_form(ui);
                self.tool_io(ui, Some(Text::HintHotspots));
            }
            Tool::QueueChangeover => {
                self.tool_stock_queue_file(ui);
                self.tool_io(ui, Some(Text::HintQueueChangeover));
            }
            Tool::ServerMachine => {
                ui.checkbox(
                    &mut self.s.tools.server_sim,
                    tr(Text::ServerSimulated, lang),
                );
                self.tool_io(ui, Some(Text::HintServerMachine));
            }
            Tool::NozzleZ => {
                self.tool_zcal_form(ui);
                self.tool_io(ui, Some(Text::HintNozzleZ));
            }
            Tool::PanelFids => {
                self.tool_panelfids_form(ui);
                self.tool_io(ui, Some(Text::HintPanelFids));
            }
            Tool::TapeSteps => self.tool_io(ui, Some(Text::HintTapeSteps)),
            Tool::ShiftOee => {
                self.tool_runs_form(ui);
                self.tool_shift_form(ui);
                self.tool_io(ui, Some(Text::HintShiftOee));
            }
            Tool::ImportAssembler => {
                self.tool_assembler_form(ui);
                self.tool_io(ui, Some(Text::HintImportAssembler));
            }
            Tool::BomMerge => {
                self.tool_merge_form(ui);
                self.tool_io(ui, Some(Text::HintBomMerge));
            }
        }
    }

    fn tool_keep_button(&mut self, ui: &mut egui::Ui) {
        let lang = self.s.lang();
        if ui.button(tr(Text::KeepValues, lang)).clicked() {
            self.s.keep_tool_values();
        }
    }

    fn tool_runway_form(&mut self, ui: &mut egui::Ui) {
        let lang = self.s.lang();
        ui.horizontal(|ui| {
            ui.label(tr(Text::RunwayBoards, lang));
            ui.add(egui::DragValue::new(&mut self.s.tools.runway_boards).range(1..=1_000_000_000));
        });
        ui.separator();
    }

    fn tool_zcal_form(&mut self, ui: &mut egui::Ui) {
        let lang = self.s.lang();
        ui.horizontal(|ui| {
            ui.label(tr(Text::NozzleZTolerance, lang));
            ui.add(
                egui::DragValue::new(&mut self.s.tools.zcal_tol_mm)
                    .range(0.001..=1.0)
                    .speed(0.001),
            );
        });
        ui.separator();
    }

    fn tool_panelfids_form(&mut self, ui: &mut egui::Ui) {
        let lang = self.s.lang();
        ui.horizontal(|ui| {
            ui.label(tr(Text::PanelFidsMinSep, lang));
            ui.add(
                egui::DragValue::new(&mut self.s.tools.panelfids_sep_mm)
                    .range(0.0..=1000.0)
                    .speed(0.5),
            );
        });
        ui.separator();
    }

    fn tool_shift_form(&mut self, ui: &mut egui::Ui) {
        let lang = self.s.lang();
        let t = &mut self.s.tools;
        egui::Grid::new("tool_shift_form")
            .num_columns(2)
            .spacing([12.0, 8.0])
            .show(ui, |ui| {
                ui.label(tr(Text::ShiftMinutes, lang));
                ui.add(egui::DragValue::new(&mut t.shift_minutes).range(30..=1440));
                ui.end_row();
                ui.label(tr(Text::ReelChangeSeconds, lang));
                ui.add(
                    egui::DragValue::new(&mut t.reel_change_s)
                        .range(0.0..=3600.0)
                        .speed(1.0),
                );
                ui.end_row();
            });
        ui.separator();
    }

    fn tool_assembler_form(&mut self, ui: &mut egui::Ui) {
        let lang = self.s.lang();
        let t = &mut self.s.tools;
        egui::Grid::new("tool_assembler_form")
            .num_columns(2)
            .spacing([12.0, 8.0])
            .show(ui, |ui| {
                ui.label(tr(Text::AsmShape, lang));
                egui::ComboBox::from_id_salt("asm_format")
                    .selected_text(t.asm_format.name())
                    .show_ui(ui, |ui| {
                        for f in crate::asmexport::Format::ALL {
                            ui.selectable_value(&mut t.asm_format, f, f.name());
                        }
                    });
                ui.end_row();
                ui.label(tr(Text::AsmUnit, lang));
                egui::ComboBox::from_id_salt("asm_unit")
                    .selected_text(if t.asm_unit == crate::asmexport::Unit::Mm {
                        "mm"
                    } else {
                        "inch"
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut t.asm_unit, crate::asmexport::Unit::Mm, "mm");
                        ui.selectable_value(&mut t.asm_unit, crate::asmexport::Unit::Inch, "inch");
                    });
                ui.end_row();
            });
        ui.separator();
    }

    fn tool_merge_form(&mut self, ui: &mut egui::Ui) {
        let lang = self.s.lang();
        let t = &mut self.s.tools;
        egui::Grid::new("tool_merge_form")
            .num_columns(2)
            .spacing([12.0, 8.0])
            .show(ui, |ui| {
                ui.label(tr(Text::BomBoardsFirst, lang));
                ui.add(egui::DragValue::new(&mut t.merge_boards_first).range(1..=1_000_000));
                ui.end_row();
                ui.label(tr(Text::BomBoardsSecond, lang));
                ui.add(egui::DragValue::new(&mut t.merge_boards_second).range(1..=1_000_000));
                ui.end_row();
            });
        ui.separator();
    }

    fn tool_nozzles_form(&mut self, ui: &mut egui::Ui) {
        let lang = self.s.lang();
        ui.horizontal(|ui| {
            ui.label(tr(Text::NozzlesMost, lang));
            ui.add(egui::DragValue::new(&mut self.s.tools.nozzles_most).range(1..=6));
        });
        ui.separator();
    }

    fn tool_diff_tolerances(&mut self, ui: &mut egui::Ui) {
        let lang = self.s.lang();
        let t = &mut self.s.tools;
        egui::Grid::new("tool_diff_tolerances")
            .num_columns(2)
            .spacing([12.0, 8.0])
            .show(ui, |ui| {
                ui.label(tr(Text::TolPlaceMm, lang));
                ui.add(
                    egui::DragValue::new(&mut t.diff_tol_mm)
                        .range(0.0..=100.0)
                        .speed(0.005),
                );
                ui.end_row();
                ui.label(tr(Text::TolTurnDeg, lang));
                ui.add(
                    egui::DragValue::new(&mut t.diff_rot_tol_deg)
                        .range(0.0..=180.0)
                        .speed(0.1),
                );
                ui.end_row();
            });
        self.tool_keep_button(ui);
        ui.separator();
    }

    fn tool_near_form(&mut self, ui: &mut egui::Ui) {
        let lang = self.s.lang();
        let t = &mut self.s.tools;
        egui::Grid::new("tool_near_form")
            .num_columns(2)
            .spacing([12.0, 8.0])
            .show(ui, |ui| {
                ui.label(tr(Text::NearMm, lang));
                ui.add(
                    egui::DragValue::new(&mut t.near_mm)
                        .range(0.0..=50.0)
                        .speed(0.05),
                );
                ui.end_row();
                ui.label(tr(Text::NearLimit, lang));
                ui.add(egui::DragValue::new(&mut t.near_limit).range(1..=1000));
                ui.end_row();
            });
        self.tool_keep_button(ui);
        ui.separator();
    }

    fn tool_stock_queue_file(&mut self, ui: &mut egui::Ui) {
        let lang = self.s.lang();
        ui.horizontal(|ui| {
            ui.label(tr(Text::QueueFile, lang));
            ui.add(egui::TextEdit::singleline(&mut self.s.tools.queue.file).desired_width(360.0));
        });
        ui.separator();
    }

    fn tool_slots_form(&mut self, ui: &mut egui::Ui) {
        let lang = self.s.lang();
        ui.horizontal(|ui| {
            ui.label(tr(Text::SlotsPlans, lang));
            ui.add(egui::DragValue::new(&mut self.s.tools.slots_plans).range(1..=1_000_000));
        });
        self.tool_keep_button(ui);
        ui.separator();
    }

    fn tool_runs_form(&mut self, ui: &mut egui::Ui) {
        let lang = self.s.lang();
        let t = &mut self.s.tools;
        egui::Grid::new("tool_runs_form")
            .num_columns(2)
            .spacing([12.0, 8.0])
            .show(ui, |ui| {
                ui.label(tr(Text::RunsCount, lang));
                ui.add(egui::DragValue::new(&mut t.runs_count).range(1..=10_000));
                ui.end_row();
                ui.label(tr(Text::RunsSeed, lang));
                ui.add(egui::DragValue::new(&mut t.runs_seed).range(0..=u64::MAX));
                ui.end_row();
            });
        self.tool_keep_button(ui);
        ui.separator();
    }

    fn tool_journal_form(&mut self, ui: &mut egui::Ui) {
        let lang = self.s.lang();
        ui.horizontal(|ui| {
            ui.label(tr(Text::JournalSteps, lang));
            ui.add(egui::DragValue::new(&mut self.s.tools.journal_steps).range(0..=1_000_000));
        });
        self.tool_keep_button(ui);
        ui.separator();
    }

    fn tool_backlash(&mut self, ui: &mut egui::Ui) {
        let pal = self.s.ui.theme.palette();
        let lang = self.s.lang();
        let cfg = &self.s.ws.cfg;
        let (mut x, mut y, mut mode) = (cfg.backlash_x_mm, cfg.backlash_y_mm, cfg.backlash_mode);
        let mut changed = false;
        egui::Grid::new("tool_backlash")
            .num_columns(2)
            .spacing([12.0, 8.0])
            .show(ui, |ui| {
                ui.label(tr(Text::BacklashX, lang));
                changed |= ui
                    .add(egui::DragValue::new(&mut x).range(0.0..=2.0).speed(0.005))
                    .changed();
                ui.end_row();
                ui.label(tr(Text::BacklashY, lang));
                changed |= ui
                    .add(egui::DragValue::new(&mut y).range(0.0..=2.0).speed(0.005))
                    .changed();
                ui.end_row();
                ui.label(tr(Text::BacklashMode, lang));
                egui::ComboBox::from_id_salt("backlash_mode")
                    .selected_text(mode.name())
                    .show_ui(ui, |ui| {
                        for m in BacklashMode::ALL {
                            changed |= ui.selectable_value(&mut mode, m, m.name()).changed();
                        }
                    });
                ui.end_row();
            });
        if changed {
            self.s.set_backlash(x, y, mode);
        }
        ui.separator();
        ui.label(
            RichText::new(toolbox::backlash_text(&self.s.ws.cfg))
                .monospace()
                .color(col(pal.dim)),
        );
    }

    fn tool_runout_settings(&mut self, ui: &mut egui::Ui) {
        let lang = self.s.lang();
        let (mut mm, mut deg) = (
            self.s.ws.cfg.nozzle_runout_mm,
            self.s.ws.cfg.nozzle_runout_deg,
        );
        let mut changed = false;
        egui::Grid::new("tool_runout")
            .num_columns(2)
            .spacing([12.0, 8.0])
            .show(ui, |ui| {
                ui.label(tr(Text::RunoutMm, lang));
                changed |= ui
                    .add(egui::DragValue::new(&mut mm).range(0.0..=5.0).speed(0.005))
                    .changed();
                ui.end_row();
                ui.label(tr(Text::RunoutDeg, lang));
                changed |= ui
                    .add(
                        egui::DragValue::new(&mut deg)
                            .range(-180.0..=180.0)
                            .speed(0.5),
                    )
                    .changed();
                ui.end_row();
            });
        if changed {
            self.s.set_runout(mm, deg);
        }
        ui.separator();
    }

    fn tool_order_settings(&mut self, ui: &mut egui::Ui) {
        let lang = self.s.lang();
        let (mut percent, mut least, mut boards) = (
            self.s.ws.cfg.order_spare_percent,
            self.s.ws.cfg.order_spare_min,
            self.s.tools.boards,
        );
        egui::Grid::new("tool_order")
            .num_columns(2)
            .spacing([12.0, 8.0])
            .show(ui, |ui| {
                ui.label(tr(Text::Boards, lang));
                ui.add(egui::DragValue::new(&mut boards).range(1..=100_000));
                ui.end_row();
                ui.label(tr(Text::SparePercent, lang));
                ui.add(
                    egui::DragValue::new(&mut percent)
                        .range(0.0..=100.0)
                        .speed(0.5),
                );
                ui.end_row();
                ui.label(tr(Text::SpareLeast, lang));
                ui.add(egui::DragValue::new(&mut least).range(0..=1000));
                ui.end_row();
            });
        self.s.set_spare(percent, least, boards);
        ui.separator();
    }

    fn tool_panel_form(&mut self, ui: &mut egui::Ui) {
        let lang = self.s.lang();
        let loaded = self
            .s
            .ws
            .names
            .get(&FileKind::Parts)
            .cloned()
            .unwrap_or_default();
        let form = &mut self.s.tools.panel;
        egui::Grid::new("tool_panel")
            .num_columns(2)
            .spacing([12.0, 8.0])
            .show(ui, |ui| {
                ui.label(tr(Text::PanelCols, lang));
                ui.add(egui::DragValue::new(&mut form.cols).range(1..=100));
                ui.end_row();
                ui.label(tr(Text::PanelRows, lang));
                ui.add(egui::DragValue::new(&mut form.rows).range(1..=100));
                ui.end_row();
                ui.label(tr(Text::PitchX, lang));
                ui.add(
                    egui::DragValue::new(&mut form.pitch_x_mm)
                        .range(0.001..=10_000.0)
                        .speed(0.5),
                );
                ui.end_row();
                ui.label(tr(Text::PitchY, lang));
                ui.add(
                    egui::DragValue::new(&mut form.pitch_y_mm)
                        .range(0.001..=10_000.0)
                        .speed(0.5),
                );
                ui.end_row();
                ui.label(tr(Text::PanelTurn, lang));
                ui.add(
                    egui::DragValue::new(&mut form.rotation_deg)
                        .range(-360.0..=360.0)
                        .speed(1.0),
                );
                ui.end_row();
                ui.label(tr(Text::FiducialMargin, lang));
                ui.add(
                    egui::DragValue::new(&mut form.fiducial_mm)
                        .range(0.0..=1000.0)
                        .speed(0.5),
                );
                ui.end_row();
                ui.label(tr(Text::BoardWidth, lang));
                ui.add(
                    egui::DragValue::new(&mut form.board_width_mm)
                        .range(0.0..=10_000.0)
                        .speed(0.5),
                );
                ui.end_row();
                ui.label(tr(Text::BoardHeight, lang));
                ui.add(
                    egui::DragValue::new(&mut form.board_height_mm)
                        .range(0.0..=10_000.0)
                        .speed(0.5),
                );
                ui.end_row();
                ui.label(tr(Text::XOutList, lang));
                ui.add(egui::TextEdit::singleline(&mut form.x_out).desired_width(180.0));
                ui.end_row();
                ui.label(tr(Text::BoardFile, lang));
                ui.add(
                    egui::TextEdit::singleline(&mut form.board_file)
                        .desired_width(180.0)
                        .hint_text(loaded),
                );
                ui.end_row();
            });
        ui.separator();
    }

    /// The Queue tool: the queue file as a list of jobs, the form of a new job and the buttons that check, confirm, edit and run it on the simulator.
    fn tool_queue(&mut self, ui: &mut egui::Ui) {
        let pal = self.s.ui.theme.palette();
        let lang = self.s.lang();
        let running = self.s.tools.queue.running();
        let armed = self.s.tools.queue.run_armed;
        let busy = self.s.queue_busy();
        let mut act: Option<&'static str> = None;
        let mut picked: Option<String> = None;
        egui::ScrollArea::vertical()
            .id_salt("queue_panel")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let tab = &mut self.s.tools.queue;
                // each name goes over its field: side by side, the long names of some languages leave no room in a narrow panel
                let room = ui.available_width().min(360.0);
                named_field(ui, tr(Text::QueueFile, lang), &mut tab.file, room);
                if ui.button(tr(Text::QueueRead, lang)).clicked() {
                    act = Some("refresh");
                }
                named_field(ui, tr(Text::QueueSettings, lang), &mut tab.settings, room);
                ui.separator();
                ui.label(RichText::new(tr(Text::QueueJobs, lang)).strong());
                for row in &tab.rows {
                    if ui
                        .selectable_label(tab.selected == row.name, row.line(lang))
                        .clicked()
                    {
                        picked = Some(row.name.clone());
                    }
                }
                ui.horizontal_wrapped(|ui| {
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                    if busy {
                        ui.disable();
                        ui.spinner();
                    }
                    if ui.button(tr(Text::QueueCheck, lang)).clicked() {
                        act = Some("check");
                    }
                    if ui.button(tr(Text::QueueConfirm, lang)).clicked() {
                        act = Some("confirm");
                    }
                    if ui.button(tr(Text::QueueRevoke, lang)).clicked() {
                        act = Some("revoke");
                    }
                    if ui.button(tr(Text::QueueSkip, lang)).clicked() {
                        act = Some("skip");
                    }
                    if ui.button(tr(Text::Reset, lang)).clicked() {
                        act = Some("reset");
                    }
                    if ui.button(tr(Text::QueueRemove, lang)).clicked() {
                        act = Some("remove");
                    }
                    if ui.button(tr(Text::QueueUp, lang)).clicked() {
                        act = Some("up");
                    }
                    if ui.button(tr(Text::QueueDown, lang)).clicked() {
                        act = Some("down");
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                    if armed {
                        if ui
                            .add_enabled(
                                !running && !busy,
                                egui::Button::new(tr(Text::QueueRunSure, lang)),
                            )
                            .clicked()
                        {
                            act = Some("run");
                        }
                        if ui.button(tr(Text::QueueCancel, lang)).clicked() {
                            act = Some("cancel");
                        }
                    } else if ui
                        .add_enabled(
                            !running && !busy,
                            egui::Button::new(tr(Text::QueueRun, lang)),
                        )
                        .clicked()
                    {
                        act = Some("run");
                    }
                    if ui
                        .add_enabled(running, egui::Button::new(tr(Text::QueueStop, lang)))
                        .clicked()
                    {
                        act = Some("stop");
                    }
                });
                ui.separator();
                ui.label(RichText::new(tr(Text::QueueAddJob, lang)).strong());
                let room = ui.available_width().min(360.0);
                named_field(ui, tr(Text::QueueJobName, lang), &mut tab.name, room);
                named_field(ui, tr(Text::QueueSource, lang), &mut tab.source, room);
                named_field(ui, tr(Text::QueueFeeders, lang), &mut tab.feeders, room);
                ui.horizontal_wrapped(|ui| {
                    ui.label(tr(Text::Boards, lang));
                    ui.add(
                        egui::DragValue::new(&mut tab.boards)
                            .range(1..=1_000_000)
                            .speed(1.0),
                    );
                    ui.label(tr(Text::Side, lang));
                    ui.add(egui::TextEdit::singleline(&mut tab.side).desired_width(80.0));
                });
                ui.horizontal_wrapped(|ui| {
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                    ui.checkbox(&mut tab.panel, tr(Text::QueueIsPanel, lang));
                    if ui
                        .add_enabled(!busy, egui::Button::new(tr(Text::QueueAdd, lang)))
                        .clicked()
                    {
                        act = Some("add");
                    }
                });
                if !tab.notice.is_empty() {
                    ui.label(RichText::new(&tab.notice).color(col(pal.ok)));
                }
                if !tab.error.is_empty() {
                    ui.label(RichText::new(&tab.error).color(col(pal.danger)));
                }
                if !tab.output.is_empty() {
                    ui.separator();
                    ui.label(RichText::new(&tab.output).monospace());
                }
            });
        if let Some(name) = picked {
            self.s.tools.queue.selected = name;
        }
        match act {
            Some("refresh") => self.s.queue_refresh(),
            Some("check") => self.s.queue_start_check(),
            Some("confirm") => self.s.queue_start_confirm(),
            Some(edit @ ("revoke" | "skip" | "reset" | "remove" | "up" | "down")) => {
                self.s.queue_start_edit(edit)
            }
            Some("run") => self.s.queue_run(),
            Some("cancel") => self.s.tools.queue.cancel_run(),
            Some("stop") => self.s.queue_stop(),
            Some("add") => self.s.queue_start_add(),
            _ => {}
        }
    }

    /// The part that every tool shares: the box for its text (and the file to read it from), the buttons, what it said and what it made.
    fn tool_io(&mut self, ui: &mut egui::Ui, hint: Option<Text>) {
        let pal = self.s.ui.theme.palette();
        let lang = self.s.lang();
        let tool = self.s.tools.tool;
        // the tools of the camera run at once, whatever the Tools panel is doing
        let busy = self.s.tool_running() && !CAMERA_TOOLS.contains(&tool);
        if let Some(hint) = hint {
            ui.label(RichText::new(tr(hint, lang)).color(col(pal.dim)));
        }
        if tool.reads_text() {
            if let Some(text) = self.s.tools.text_mut() {
                ui.add(
                    egui::TextEdit::multiline(text)
                        .font(egui::TextStyle::Monospace)
                        .desired_rows(6)
                        .desired_width(f32::INFINITY),
                );
            }
            ui.horizontal_wrapped(|ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                let room = ui.available_width().min(300.0);
                ui.add(
                    egui::TextEdit::singleline(&mut self.s.tools.path_text)
                        .desired_width(room)
                        .hint_text(tr(Text::ToolPathHint, lang)),
                );
                if ui
                    .add_enabled(!busy, egui::Button::new(tr(Text::ToolRead, lang)))
                    .clicked()
                {
                    self.s.tools_start_file(false);
                }
            });
        }
        if tool.reads_second() {
            ui.label(RichText::new(tr(Text::ToolSecondText, lang)).color(col(pal.dim)));
            if let Some(text) = self.s.tools.second_text_mut() {
                ui.add(
                    egui::TextEdit::multiline(text)
                        .font(egui::TextStyle::Monospace)
                        .desired_rows(6)
                        .desired_width(f32::INFINITY),
                );
            }
            ui.horizontal_wrapped(|ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                let room = ui.available_width().min(300.0);
                ui.add(
                    egui::TextEdit::singleline(&mut self.s.tools.second_path_text)
                        .desired_width(room)
                        .hint_text(tr(Text::ToolPathHint, lang)),
                );
                if ui
                    .add_enabled(!busy, egui::Button::new(tr(Text::ToolRead, lang)))
                    .clicked()
                {
                    self.s.tools_start_file(true);
                }
            });
        }
        let made = self.s.tools.made_by == Some(tool);
        ui.horizontal_wrapped(|ui| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            if ui
                .add_enabled(!busy, egui::Button::new(tr(Text::ToolRun, lang)))
                .clicked()
            {
                self.s.tools_start();
            }
            if busy {
                ui.spinner();
                ui.label(tr(Text::CmdRunning, lang));
            }
            let can_apply = made
                && matches!(
                    tool,
                    Tool::Camera | Tool::Runout | Tool::CameraPattern | Tool::CameraCombined
                );
            if ui
                .add_enabled(can_apply, egui::Button::new(tr(Text::ToolApply, lang)))
                .clicked()
            {
                self.s.tools_apply();
            }
            let can_save = made && tool.output_name().is_some();
            if ui
                .add_enabled(can_save, egui::Button::new(tr(Text::ToolSave, lang)))
                .clicked()
            {
                self.s.tools_save();
            }
            let can_copy = !self.s.tools.output.is_empty();
            if ui
                .add_enabled(can_copy, egui::Button::new(tr(Text::ToolCopy, lang)))
                .clicked()
            {
                let text = self.s.tools.output.clone();
                ui.ctx().copy_text(text);
            }
        });
        if !self.s.tools.notice.is_empty() {
            ui.label(RichText::new(&self.s.tools.notice).color(col(pal.ok)));
        }
        if !self.s.tools.error.is_empty() {
            ui.label(RichText::new(&self.s.tools.error).color(col(pal.danger)));
        }
        if !self.s.tools.info.is_empty() {
            ui.label(RichText::new(&self.s.tools.info).monospace());
        }
        ui.separator();
        ui.label(RichText::new(tr(Text::ToolResult, lang)).strong());
        egui::ScrollArea::vertical()
            .id_salt("tool_output")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.label(RichText::new(&self.s.tools.output).monospace());
            });
    }

    fn problems_tab(&mut self, ui: &mut egui::Ui) {
        let pal = self.s.ui.theme.palette();
        let lang = self.s.lang();
        if self.s.problems.is_empty() {
            ui.label(RichText::new(tr(Text::NoProblems, lang)).color(col(pal.ok)));
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    self.s.ws.can_undo(),
                    egui::Button::new(tr(Text::Undo, lang)),
                )
                .clicked()
            {
                self.s.undo();
            }
        });
        let mut apply: Option<Fix> = None;
        egui::ScrollArea::vertical()
            .id_salt("problem_rows")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for p in &self.s.problems {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(p.severity_text(lang))
                                .strong()
                                .color(severity_color(p.severity, &pal)),
                        );
                        ui.label(RichText::new(p.about(lang)).color(col(pal.accent)));
                        ui.label(p.line(lang));
                        if let (Some(fix), Some(text)) = (&p.fix, p.fix_text(lang)) {
                            if ui
                                .button(format!("{} - {text}", tr(Text::Apply, lang)))
                                .clicked()
                            {
                                apply = Some(fix.clone());
                            }
                        }
                    });
                }
            });
        if let Some(fix) = apply {
            self.s.apply(&fix);
        }
    }

    fn log_tab(&mut self, ui: &mut egui::Ui) {
        let pal = self.s.ui.theme.palette();
        let lang = self.s.lang();
        ui.horizontal(|ui| {
            if ui.button(tr(Text::ClearLog, lang)).clicked() {
                self.s.log.clear();
            }
            if ui.button(tr(Text::CopyDiagnostics, lang)).clicked() {
                let text = diagnostics(&self.s.ws, &self.s.log);
                ui.ctx().copy_text(text);
            }
        });
        egui::ScrollArea::vertical()
            .id_salt("log_rows")
            .stick_to_bottom(true)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for e in self.s.log.entries() {
                    let c = match e.level {
                        super::log::Level::Info => col(pal.dim),
                        super::log::Level::Warn => col(pal.warn),
                        super::log::Level::Error => col(pal.danger),
                    };
                    ui.label(RichText::new(&e.text).monospace().color(c));
                }
            });
    }
}

impl PnpApp {
    /// What happens at the start of every frame: the colours, the files dropped on the window, the simulated job going on, the queue and the commands that finish.
    fn begin_frame(&mut self, ctx: &egui::Context) {
        let theme = self.s.ui.theme;
        if self.visuals_for != Some(theme) {
            apply_visuals(ctx, theme);
            self.visuals_for = Some(theme);
        }
        // a file dropped on the panel of the attachments is attached there
        let dropped = self.attachments.take_drop(ctx, super::browse::opens_file);
        if !dropped.is_empty() {
            self.s.load_paths(&dropped);
        }
        if self.s.poll_stop(ctx.input(|i| i.time)) {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
        if self.s.session.is_running() {
            let dt = f64::from(ctx.input(|i| i.stable_dt));
            self.s.tick(dt);
            ctx.request_repaint();
        }
        if self.s.auth.poll() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        if self.s.poll_background() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        if self.s.queue_poll() {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        if self.s.commands.any_running() {
            self.s.commands.poll();
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
    }

    /// What decides which entries of the menus are off.
    fn menu_facts(&self) -> MenuFacts {
        let phase = self.s.session.phase();
        MenuFacts {
            can_plan: self.s.ws.can_plan(),
            can_start: self.s.can_run_job() && phase != Some(Phase::Finished),
            running: self.s.session.is_running(),
            can_step: !self.s.bench.halted()
                && (self.s.can_start() || self.s.session.has_job())
                && phase != Some(Phase::Finished),
            has_job: self.s.session.has_job(),
            can_export: self.s.planned.is_some(),
        }
    }

    /// Does what an entry of the menus of the program asks.
    fn do_command(&mut self, cmd: Cmd, ctx: &egui::Context) -> Option<&'static str> {
        match cmd {
            Cmd::Std(action) => match action {
                StdAction::Open => self.s.open_browser(Purpose::Files),
                StdAction::SaveAs => self.s.open_browser(Purpose::Folder),
                StdAction::Export => {
                    if let Err(e) = self.s.save_outputs() {
                        self.s.log.error(e);
                    }
                }
                StdAction::Quit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                StdAction::Undo => {
                    self.s.undo();
                }
                StdAction::Preferences => return Some(docking::MACHINE),
                StdAction::OnlineHelp => {
                    self.s.wizard.open = true;
                    self.s.ui.guide_seen = true;
                    return Some(docking::GUIDE);
                }
                StdAction::New
                | StdAction::Save
                | StdAction::Redo
                | StdAction::Cut
                | StdAction::Copy
                | StdAction::Paste
                | StdAction::CheckUpdates => {}
            },
            Cmd::Sample(kind) => {
                match kind {
                    SampleKind::Board => self.s.load_sample(&samples::board()),
                    SampleKind::Mini => self.s.load_sample(&samples::mini()),
                    SampleKind::Files => self.s.load_sample(&samples::examples()),
                    SampleKind::Large => self.s.load_sample(&samples::large(400)),
                };
            }
            Cmd::SuiteOpen => {
                self.attachments.choose_project();
                return Some(docking::ATTACHMENTS);
            }
            Cmd::Paths => self.paths_open = true,
            Cmd::NotYet => self.notyet_open = true,
            Cmd::Plan => {
                if self.s.ws.can_plan() {
                    self.s.replan();
                }
            }
            Cmd::Start => {
                if self.menu_facts().can_start {
                    self.s.start();
                }
            }
            Cmd::Pause => self.s.pause(),
            Cmd::Step => {
                if self.menu_facts().can_step {
                    self.s.step();
                }
            }
            Cmd::Reset => self.s.reset_job(),
            Cmd::Theme(theme) => self.s.set_theme(theme),
            Cmd::Language(lang) => self.s.set_lang(lang),
            Cmd::UpdateNotice => self.notice.turn(),
        }
        None
    }
}

/// Brings the panel of a tab to the front of its group.
fn show_tab(dock: &mut Dock, tab: Tab) {
    let panel = docking::tab_panel(tab);
    let _ = dock.apply(DockAction::ShowPanel(panel.to_string()));
    docking::bring_forward(dock.core_mut().layout_mut(), panel);
}

/// The window: the state, the frame of panels that draws it and the menu bar.
pub struct PnpWindow {
    app: Rc<RefCell<PnpApp>>,
    dock: Dock,
    bar: MenuBar<Cmd>,
    /// The tab the state was on when the panels were last told, to bring a panel forward when the guide or the command line moves it.
    seen_tab: Tab,
    /// The arrangement of panels at the last frame, so that the ribbon follows one chosen in the menus.
    seen_workspace: String,
    /// Whether the place of the window was already looked at (once, at the start): a window left outside the screen is brought back.
    window_checked: bool,
}

impl PnpWindow {
    fn new(ui: UiSettings, paths: &[PathBuf]) -> PnpWindow {
        PnpWindow::from_app(PnpApp::new(ui, paths))
    }

    fn from_app(mut app: PnpApp) -> PnpWindow {
        let mut bar = docking::menu_bar();
        notice::add_entry(&mut bar, Cmd::UpdateNotice);
        let frame = userkeys::frame_keys(&app.s.ui.dock);
        for refused in userkeys::apply(&mut bar, &app.s.ui.keys, &frame) {
            let said = userkeys::message(&refused, app.s.ui.lang.code());
            app.s.log.warn(said);
        }
        let seen_tab = app.s.tab;
        let saved_layout = app.s.ui.dock.clone();
        let shared = Rc::new(RefCell::new(app));
        let mut dock = Dock::new(docking::panel_defs(), docking::workspaces());
        dock.set_about(docking::about());
        dock.set_brand(docking::about_brand());
        dock.load_config(&saved_layout);
        let ids: Vec<String> = docking::panel_defs().into_iter().map(|d| d.id).collect();
        for id in ids {
            let app = shared.clone();
            let name = id.clone();
            dock.register(&id, move |ui| {
                // a panel is drawn while nothing else holds the state; if something did, the frame is skipped, never a crash
                if let Ok(mut app) = app.try_borrow_mut() {
                    app.panel(&name, ui);
                }
            });
        }
        let seen_workspace = dock.core().workspaces().current_name().to_string();
        if let Ok(mut app) = shared.try_borrow_mut() {
            if seen_workspace == "Run" {
                app.view = View::Produce;
            }
        }
        PnpWindow {
            app: shared,
            dock,
            bar,
            seen_tab,
            seen_workspace,
            window_checked: false,
        }
    }

    /// At the start, a window that was left far outside the screen (a monitor that is gone) is moved back and made to fit; it is looked at once.
    fn bring_window_back(&mut self, ctx: &egui::Context) {
        if self.window_checked {
            return;
        }
        let (outer, screen) = ctx.input(|i| (i.viewport().outer_rect, i.viewport().monitor_size));
        let (Some(outer), Some(screen)) = (outer, screen) else {
            return;
        };
        self.window_checked = true;
        let wanted = match self.app.try_borrow() {
            Ok(app) => app.shot.is_none() && app.s.ui.keep_window_on_screen,
            Err(_) => false,
        };
        if !wanted {
            return;
        }
        let place = settings::Place {
            x: outer.min.x,
            y: outer.min.y,
            w: outer.width(),
            h: outer.height(),
        };
        let fixed = settings::bring_inside(place, (screen.x, screen.y));
        if fixed != place {
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(
                fixed.x, fixed.y,
            )));
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::new(
                fixed.w, fixed.h,
            )));
        }
    }

    /// Shows a panel and brings it to the front.
    fn forward(&mut self, panel: &str) {
        let roomy = docking::wants_room(panel) && !self.dock.core().layout().is_shown(panel);
        let _ = self.dock.apply(DockAction::ShowPanel(panel.to_string()));
        if roomy {
            docking::beside_the_board(self.dock.core_mut().layout_mut(), panel);
        }
        docking::bring_forward(self.dock.core_mut().layout_mut(), panel);
    }

    /// A button of the ribbon: a view also takes its arrangement of panels.
    fn act(&mut self, act: Act, ctx: &egui::Context) {
        if let Act::Show(view) = act {
            if let Some(name) = view.workspace() {
                let _ = self
                    .dock
                    .apply(DockAction::SwitchWorkspace(name.to_string()));
                self.seen_workspace = name.to_string();
            }
        }
        let panel = self.app.borrow_mut().do_act(act, ctx);
        if let Some(panel) = panel {
            self.forward(panel);
        }
    }

    /// The ribbon follows an arrangement chosen in the menus.
    fn follow_workspace(&mut self) {
        let now = self.dock.core().workspaces().current_name();
        if now == self.seen_workspace {
            return;
        }
        self.seen_workspace = now.to_string();
        let view = match now {
            "Run" => View::Produce,
            "Setup" => View::Prepare,
            _ => return,
        };
        self.app.borrow_mut().view = view;
    }

    fn handle(&mut self, chosen: Chosen<Cmd>, ctx: &egui::Context) {
        match chosen {
            Chosen::App(cmd) => {
                let forward = self.app.borrow_mut().do_command(cmd, ctx);
                if let Some(panel) = forward {
                    self.forward(panel);
                }
            }
            Chosen::Dock(DockAction::ShowPanel(panel)) => {
                docking::bring_forward(self.dock.core_mut().layout_mut(), &panel);
            }
            Chosen::Dock(_) => {}
            Chosen::Recent(path) => {
                self.app.borrow_mut().s.load_paths(&[PathBuf::from(path)]);
            }
        }
    }
}

impl PnpApp {
    /// The question about a copy that an earlier run left: recover it or discard it. It stays until it is answered and does not block the window.
    fn recovery_window(&mut self, ctx: &egui::Context) {
        let Some(folder) = self.s.recovery_offer().map(std::path::Path::to_path_buf) else {
            return;
        };
        let lang = self.s.lang();
        let word = |row: &[&'static str; 8]| {
            crate::msg8::say(lang, row, &[("folder", folder.display().to_string())])
        };
        let (mut recover, mut discard) = (false, false);
        egui::Window::new(word(&[
            "Recovery copy",
            "Copia de recuperación",
            "Sicherungskopie",
            "Copie de secours",
            "Copia di recupero",
            "復旧コピー",
            "恢复副本",
            "Cópia de recuperação",
        ]))
        .id(egui::Id::unique("recovery_offer"))
        .order(egui::Order::Foreground)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            ui.set_max_width(440.0);
            ui.add(
                egui::Label::new(word(&[
                    "Tables that were not saved are in {folder}. Recover them? No file of yours changes until you save.",
                    "Hay tablas sin guardar en {folder}. ¿Recuperarlas? Ningún fichero suyo cambia hasta que guarde.",
                    "In {folder} liegen nicht gespeicherte Tabellen. Wiederherstellen? Bis zum Speichern ändert sich keine Ihrer Dateien.",
                    "Des tableaux non enregistrés se trouvent dans {folder}. Les récupérer ? Aucun de vos fichiers ne change avant l'enregistrement.",
                    "In {folder} ci sono tabelle non salvate. Recuperarle? Nessun vostro file cambia finché non salvate.",
                    "{folder} に保存していない表があります。復元しますか? 保存するまで、あなたのファイルは変わりません。",
                    "{folder} 中有未保存的表格。要恢复吗？保存之前，您的文件不会改变。",
                    "Há tabelas por guardar em {folder}. Recuperá-las? Nenhum ficheiro seu muda enquanto não guardar.",
                ]))
                .wrap(),
            );
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                recover = ui
                    .button(word(&[
                        "Recover",
                        "Recuperar",
                        "Wiederherstellen",
                        "Récupérer",
                        "Recupera",
                        "復元",
                        "恢复",
                        "Recuperar",
                    ]))
                    .clicked();
                discard = ui
                    .button(word(&[
                        "Discard (the copy is kept aside)",
                        "Descartar (la copia se aparta)",
                        "Verwerfen (die Kopie wird beiseitegelegt)",
                        "Écarter (la copie est mise de côté)",
                        "Scarta (la copia viene messa da parte)",
                        "使わない（コピーは別に残します）",
                        "丢弃（副本另行保留）",
                        "Descartar (a cópia fica à parte)",
                    ]))
                    .clicked();
            });
        });
        if recover {
            self.s.recover_copy();
        } else if discard {
            self.s.discard_copy();
        }
    }
}

impl eframe::App for PnpWindow {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.bring_window_back(&ctx);
        {
            let mut app = self.app.borrow_mut();
            // before anything can take the key or block the pointer
            app.stop_key(&ctx);
            super::rowsui::jog_keys(&ctx, &mut app.s);
            app.begin_frame(&ctx);
            app.s.autosave_tick(ctx.input(|i| i.time));
            // an idle window draws no frame: one is asked for while there is something a copy is due for
            if app.s.has_unsaved() && app.s.ui.autosave_minutes > 0 {
                ctx.request_repaint_after(std::time::Duration::from_secs(30));
            }
            // closing with changes of the tables that are not saved takes a second order
            if ctx.input(|i| i.viewport().close_requested()) && !app.s.may_discard("quit") {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
            self.dock.set_language(view_lang(app.s.lang()));
            // the guide moves to the panel of a step, and a tab named on the command line comes forward
            if app.s.tab != self.seen_tab {
                self.seen_tab = app.s.tab;
                show_tab(&mut self.dock, app.s.tab);
            }
            for path in std::mem::take(&mut app.s.recent_opened) {
                self.dock
                    .core_mut()
                    .recent_mut()
                    .push(&path.display().to_string());
            }
            let (off, mut checks) = docking::menu_state(&app.menu_facts());
            checks.extend(docking::look_checks(app.s.ui.theme, app.s.lang()));
            checks.push((notice::ENTRY.to_string(), app.notice.on()));
            self.dock.set_menu_state(off, checks);
        }
        let chosen = egui::Panel::top("menu")
            .show(ui, |ui| self.dock.menu_bar(ui, &self.bar))
            .inner;
        if let Some(chosen) = chosen {
            self.handle(chosen, &ctx);
        }
        self.follow_workspace();
        let pressed = self.app.borrow_mut().top_bar(ui);
        if let Some(act) = pressed {
            self.act(act, &ctx);
        }
        {
            let mut app = self.app.borrow_mut();
            app.stop_line(ui);
            app.status_bar(ui);
            let code = app.s.lang().code();
            app.notice.strip(ui, code);
        }
        egui::CentralPanel::default().show(ui, |ui| self.dock.show(ui));
        let mut app = self.app.borrow_mut();
        app.paths_window(&ctx);
        app.notyet_window(&ctx);
        app.browser_window(&ctx);
        app.error_window(&ctx);
        app.recovery_window(&ctx);
        app.stop_button(&ctx);
        // an answer of a node that is on its way is taken by a later frame
        if app.s.bench.busy() {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
        // an edit of a table ends when nothing is being dragged or typed in
        let pointer_down = ctx.input(|i| i.pointer.any_down());
        let busy = pointer_down || ctx.memory(|m| m.focused().is_some());
        if !busy {
            app.s.end_edit();
        }
        // the lines of the frame go to the settings, not while a tab or a divider is being dragged
        if !pointer_down {
            let lines = self.dock.config_text("");
            if lines != app.s.ui.dock {
                app.s.ui.dock = lines;
            }
        }
        // in the picture mode nothing of the person is written
        if app.shot.is_none() && app.s.ui != app.saved {
            settings::save(&app.s.ui);
            app.saved = app.s.ui.clone();
        }
        app.shot_tick(&ctx);
    }
}

/// Opens the window; the files named are loaded at once.
pub fn run(paths: &[PathBuf]) -> eframe::Result {
    let ui_settings = settings::load();
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size(Vec2::new(1280.0, 800.0))
        .with_min_inner_size([900.0, 560.0])
        .with_title("EH3D-PHOENIX-PNP");
    if let Some(icon) = icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    let paths = paths.to_vec();
    eframe::run_native(
        "EH3D-PHOENIX-PNP",
        options,
        Box::new(move |cc| {
            install_fonts(&cc.egui_ctx);
            let mut window = PnpWindow::new(ui_settings, &paths);
            if let Some(root) = settings::recovery_root() {
                window.app.borrow_mut().s.keep_recovery_in(&root);
            }
            // nothing is asked while the notice is off
            window.app.borrow_mut().notice.start();
            // the list of recent projects lives in the folder of the user
            window.dock.keep_user_recent(eh3d_dock::about::Phoenix::Pnp);
            Ok(Box::new(window))
        }),
    )
}

/// How the picture mode ended: nothing yet, the file was written, or the reason it was not.
type ShotOutcome = Arc<Mutex<Option<Result<(), String>>>>;

/// The picture being taken.
struct ShotState {
    request: ShotRequest,
    frame: u32,
    outcome: ShotOutcome,
}

impl PnpApp {
    /// Counts the frames, asks for the picture after the frames waited, writes it and closes the window when it is written or when it does not come.
    fn shot_tick(&mut self, ctx: &egui::Context) {
        let Some(shot) = self.shot.as_mut() else {
            return;
        };
        shot.frame += 1;
        ctx.request_repaint();
        let due = 3 + shot.request.wait;
        let finished = match shot.outcome.lock() {
            Ok(slot) => slot.is_some(),
            Err(_) => true,
        };
        if finished {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else if shot.frame == due {
            let (output, replace) = (shot.request.output.clone(), shot.request.replace);
            let (outcome, repaint) = (shot.outcome.clone(), ctx.clone());
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(
                egui::ScreenshotCallback::new(move |image| {
                    let result = save_shot_png(&image, &output, replace);
                    if let Ok(mut slot) = outcome.lock() {
                        *slot = Some(result);
                    }
                    repaint.request_repaint();
                }),
            ));
        } else if shot.frame > due + PATIENCE_FRAMES {
            if let Ok(mut slot) = shot.outcome.lock() {
                *slot = Some(Err(
                    "the picture did not come back from the window".to_owned()
                ));
            }
        }
    }
}

/// Writes the picture the window gave back as a PNG file, a new file unless `replace` is true.
fn save_shot_png(image: &egui::ColorImage, path: &Path, replace: bool) -> Result<(), String> {
    let mut open = std::fs::OpenOptions::new();
    open.write(true);
    if replace {
        open.create(true).truncate(true);
    } else {
        open.create_new(true);
    }
    let file = open
        .open(path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let mut encoder = png::Encoder::new(
        std::io::BufWriter::new(file),
        image.size[0] as u32,
        image.size[1] as u32,
    );
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    let data: Vec<u8> = image.pixels.iter().flat_map(|c| c.to_array()).collect();
    writer.write_image_data(&data).map_err(|e| e.to_string())?;
    // the end of the file is written here, so that a failure is reported and not lost in a drop
    writer.finish().map_err(|e| e.to_string())
}

/// The most files the picture mode loads.
const SHOT_MAX_FILES: usize = 64;

/// Opens the window at the size asked with the files loaded, in the language and the theme asked, saves the picture as the request says and closes by itself. The window reads and
/// writes no settings (the guide is not shown). The answer is the reason when the picture could not be written.
pub fn run_shot(
    files: &[PathBuf],
    lang: Lang,
    request: ShotRequest,
    scene: &WindowArgs,
) -> Result<(), String> {
    if !request.replace && request.output.exists() {
        return Err(format!(
            "{} exists; give --replace to write over it",
            request.output.display()
        ));
    }
    let folder = request
        .output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(Path::to_path_buf);
    if folder.is_some_and(|dir| !dir.is_dir()) {
        return Err(format!(
            "the folder of {} does not exist",
            request.output.display()
        ));
    }
    if let Some(missing) = files.iter().find(|f| !f.is_file()) {
        return Err(format!("{} is not a file", missing.display()));
    }
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size(Vec2::new(request.size.0 as f32, request.size.1 as f32))
        .with_title("EH3D-PHOENIX-PNP");
    if let Some(icon) = icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    let ui_settings = UiSettings {
        lang,
        theme: request.theme,
        guide_seen: true,
        ..UiSettings::default()
    };
    let paths = files.to_vec();
    let theme = request.theme;
    let scene = scene.clone();
    let outcome: ShotOutcome = Arc::new(Mutex::new(None));
    let outcome_for_app = outcome.clone();
    eframe::run_native(
        "EH3D-PHOENIX-PNP",
        options,
        Box::new(move |cc| {
            install_fonts(&cc.egui_ctx);
            let mut app = PnpApp::new(ui_settings, &paths);
            // the language and the theme that were asked for win over the ones that a configuration file loaded says
            app.s.set_lang(lang);
            app.s.set_theme(theme);
            if let Some(tab) = scene.window {
                app.s.tab = tab;
            }
            if let Some(steps) = scene.steps {
                app.s.run_steps(steps);
            }
            match scene.show {
                Some("paths") => app.paths_open = true,
                Some("notyet") => app.notyet_open = true,
                Some("browser") => app.s.open_browser(Purpose::Files),
                Some("examples") => app.held = Some(Glyph::Example),
                Some("calibrate") => app.held = Some(Glyph::Target),
                _ => {}
            }
            app.shot = Some(ShotState {
                request,
                frame: 0,
                outcome: outcome_for_app,
            });
            let mut window = PnpWindow::from_app(app);
            // the view first, because it takes its own arrangement of panels
            if let Some(view) = scene.view {
                window.act(Act::Show(view), &cc.egui_ctx);
            }
            // the window starts on the tab the state names, so a tab asked for has to be brought forward here
            if let Some(tab) = scene.window {
                show_tab(&mut window.dock, tab);
            }
            if let Some(tool) = scene.tool {
                window.act(Act::Tool(tool), &cc.egui_ctx);
            }
            if let Some(panel) = &scene.panel {
                window.forward(panel);
            }
            Ok(Box::new(window))
        }),
    )
    .map_err(|e| e.to_string())?;
    let taken = outcome.lock().map_err(|e| e.to_string())?.take();
    match taken {
        Some(result) => result,
        None => Err("the window closed before the picture was taken".to_owned()),
    }
}

/// The picture mode as the program runs it: reads the arguments (`--shot FILE.png` and the options of [`shot::parse_window_args`]), takes the picture and gives the exit code: 0 when
/// the file was written, 1 when it was not and 2 when the arguments are wrong. Nothing is written beside the picture.
pub fn take_picture(args: &[String]) -> u8 {
    let parsed = match shot::parse_window_args(args, SHOT_MAX_FILES) {
        Ok(parsed) => parsed,
        Err(e) => {
            eprintln!("error: {e}");
            return 2;
        }
    };
    let Some(request) = parsed.shot.clone() else {
        eprintln!("error: --shot needs a file to write");
        return 2;
    };
    match run_shot(
        &parsed.files,
        parsed.lang.unwrap_or(Lang::En),
        request,
        &parsed,
    ) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("error: the picture could not be taken: {e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Drawing an angle field does not change an angle between 359 and 360 degrees.
    #[test]
    fn an_angle_field_leaves_what_it_only_shows() {
        let ctx = egui::Context::default();
        let mut angles = [359.5_f64, 0.0, 360.0, 12.345_678];
        let before = angles;
        for _ in 0..3 {
            ctx.run_ui(egui::RawInput::default(), |ui| {
                for a in &mut angles {
                    angle_field(ui, a);
                }
            })
            .drop_without_applying_deltas();
        }
        assert_eq!(angles, before);
    }

    /// Draws in a screen of this size, with no window, and gives every text that was painted with its place and the part of the screen it could use.
    fn painted(size: Vec2, mut draw: impl FnMut(&mut egui::Ui)) -> Vec<(String, Rect, Rect)> {
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, size);
        let input = || egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        // the first frames only measure
        for _ in 0..3 {
            ctx.run_ui(input(), &mut draw)
                .drop_without_applying_deltas();
        }
        let out = ctx.run_ui(input(), &mut draw);
        let texts = out
            .shapes
            .iter()
            .filter_map(|c| match &c.shape {
                egui::Shape::Text(t) => Some((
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

    /// A floating panel that a saved layout left far outside the window (a smaller window than the one it was saved in) is drawn inside it, and the layout takes the new place.
    #[test]
    fn a_floating_panel_saved_outside_the_window_is_brought_back() {
        let size = Vec2::new(1280.0, 800.0);
        for (x, y) in [(5000.0, 4000.0), (-3000.0, -2000.0), (1270.0, 790.0)] {
            let mut dock = Dock::new(docking::panel_defs(), docking::workspaces());
            let id = docking::panel_defs()[0].id.clone();
            dock.core_mut()
                .layout_mut()
                .float(
                    &id,
                    Some(eh3d_dock::geom::Rect {
                        x,
                        y,
                        w: 300.0,
                        h: 200.0,
                    }),
                )
                .unwrap();
            dock.register(&id, |ui| {
                ui.label("floating");
            });
            painted(size, |ui| dock.show(ui));
            let at = dock.core().layout().floating[0].rect;
            assert!(
                at.x >= -1.0
                    && at.y >= -1.0
                    && at.x + at.w <= size.x + 1.0
                    && at.y + at.h <= size.y + 1.0,
                "from ({x}, {y}): {at:?}"
            );
        }
    }

    /// The window of the files cuts none of its buttons, narrow or wide, in any language.
    #[test]
    fn the_window_of_the_files_cuts_no_button_at_any_width() {
        for lang in Lang::ALL {
            let mut app = PnpApp::new(UiSettings::default(), &[]);
            app.s.set_lang(lang);
            for width in [320.0, 420.0, 520.0, 640.0, 900.0] {
                let texts = painted(Vec2::new(width, 600.0), |ui| app.paths_form(ui));
                for word in [Text::Browse, Text::Load, Text::SaveFiles] {
                    let label = tr(word, lang);
                    let found: Vec<_> = texts.iter().filter(|t| t.0 == label).collect();
                    assert!(!found.is_empty(), "{lang:?} {width}: {label} is not drawn");
                    for (_, place, room) in found {
                        assert!(
                            room.expand(0.5).contains_rect(*place),
                            "{lang:?} {width}: {label} is cut: {place:?} in {room:?}"
                        );
                    }
                }
            }
        }
    }

    /// The buttons under the text of a tool take further lines in a narrow panel: none is cut, in any language.
    #[test]
    fn a_narrow_panel_cuts_no_button_of_a_tool() {
        for lang in Lang::ALL {
            let mut app = PnpApp::new(UiSettings::default(), &[]);
            app.s.set_lang(lang);
            app.s.tools.tool = Tool::Bom;
            for width in [300.0, 340.0, 460.0] {
                let texts = painted(Vec2::new(width, 900.0), |ui| {
                    app.tool_io(ui, Some(Text::HintBom))
                });
                for word in [
                    Text::ToolRead,
                    Text::ToolRun,
                    Text::ToolApply,
                    Text::ToolSave,
                    Text::ToolCopy,
                ] {
                    let label = tr(word, lang);
                    let found: Vec<_> = texts.iter().filter(|t| t.0 == label).collect();
                    assert!(!found.is_empty(), "{lang:?} {width}: {label} is not drawn");
                    for (_, place, room) in found {
                        assert!(
                            room.expand(0.5).contains_rect(*place),
                            "{lang:?} {width}: {label} is cut: {place:?} in {room:?}"
                        );
                    }
                }
            }
        }
    }

    /// The form of the queue fits a narrow panel: none of its buttons is cut, in any language.
    #[test]
    fn a_narrow_panel_cuts_no_button_of_the_queue() {
        for lang in Lang::ALL {
            let mut app = PnpApp::new(UiSettings::default(), &[]);
            app.s.set_lang(lang);
            app.s.tools.tool = Tool::Queue;
            for width in [320.0, 380.0, 520.0] {
                let texts = painted(Vec2::new(width, 900.0), |ui| app.tool_queue(ui));
                for word in [
                    Text::QueueRead,
                    Text::QueueCheck,
                    Text::QueueConfirm,
                    Text::QueueRevoke,
                    Text::QueueRemove,
                    Text::QueueDown,
                    Text::QueueRun,
                    Text::QueueStop,
                    Text::QueueAdd,
                ] {
                    let label = tr(word, lang);
                    let found: Vec<_> = texts.iter().filter(|t| t.0 == label).collect();
                    assert!(!found.is_empty(), "{lang:?} {width}: {label} is not drawn");
                    for (_, place, room) in found {
                        assert!(
                            room.expand(0.5).contains_rect(*place),
                            "{lang:?} {width}: {label} is cut: {place:?} in {room:?}"
                        );
                    }
                }
            }
        }
    }

    /// Every tool of the Tools panel is in one family of the ribbon, and only one; the three of the camera are in their own panel.
    #[test]
    fn every_tool_is_in_one_family() {
        let listed: Vec<Tool> = ribbon::TOOL_FAMILIES
            .iter()
            .flat_map(|(_, _, tools)| tools.iter().copied())
            .collect();
        for tool in Tool::ALL {
            let times = listed.iter().filter(|t| **t == tool).count();
            let want = usize::from(!CAMERA_TOOLS.contains(&tool));
            assert_eq!(times, want, "{tool:?}");
        }
    }

    /// A button of a view brings its panel and a button of a tool opens that tool.
    #[test]
    fn the_buttons_of_the_ribbon_open_what_they_name() {
        let ctx = egui::Context::default();
        let mut app = PnpApp::new(UiSettings::default(), &[]);
        for view in View::ALL {
            assert_eq!(app.do_act(Act::Show(view), &ctx), Some(view.front_panel()));
            assert_eq!(app.view, view);
        }
        assert_eq!(app.do_act(Act::Tool(Tool::Bom), &ctx), Some(docking::TOOLS));
        assert_eq!(app.s.tools.tool, Tool::Bom);
        assert_eq!(
            app.do_act(Act::Tool(Tool::CameraPattern), &ctx),
            Some(docking::CAMERA)
        );
        assert_eq!(app.do_act(Act::Paths, &ctx), None);
        assert_eq!(app.do_act(Act::NotYet, &ctx), None);
        assert!(app.paths_open && app.notyet_open);
        app.do_act(Act::Sample(SampleKind::Board), &ctx);
        assert_eq!(app.s.summary().map(|m| m.parts), Some(86));
        assert!(app.s.can_start(), "{:?}", app.s.problems);
        assert!(ribbon::groups(&app.ribbon_facts())
            .iter()
            .all(|g| !g.items.is_empty()));
    }

    /// A program with the sample board, its feeders and its machine loaded and planned.
    fn with_the_sample(lang: Lang) -> PnpApp {
        let files = ["board.pos", "feeders.csv", "machine.cfg"].map(|f| {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("examples")
                .join(f)
        });
        let mut app = PnpApp::new(UiSettings::default(), &files);
        app.s.set_lang(lang);
        app.s.replan();
        assert!(app.s.planned.is_some(), "the sample has a plan");
        app
    }

    /// A side panel of any width cuts no column of the tables in half: the name of a column is whole or past the edge, where the table is moved sideways to it, and the first columns
    /// are whole from the width of a side panel of a window 1400 points wide.
    #[test]
    fn a_narrow_panel_cuts_no_column_of_the_job_the_parts_or_the_feeders() {
        type Draw = fn(&mut PnpApp, &mut egui::Ui);
        let tables: [(&str, Draw, &[Text], usize, f32); 3] = [
            (
                "job",
                PnpApp::job_tab,
                &[
                    Text::ColRef,
                    Text::ColValue,
                    Text::ColFeeder,
                    Text::ColNozzle,
                    Text::ColBatch,
                    Text::ColTip,
                ],
                3,
                300.0,
            ),
            (
                "parts",
                PnpApp::parts_tab,
                &[
                    Text::ColRef,
                    Text::ColValue,
                    Text::ColPackage,
                    Text::ColX,
                    Text::ColY,
                    Text::ColRot,
                ],
                4,
                340.0,
            ),
            (
                "feeders",
                PnpApp::feeders_tab,
                &[
                    Text::ColValue,
                    Text::ColPackage,
                    Text::ColX,
                    Text::ColY,
                    Text::ColSlot,
                ],
                2,
                340.0,
            ),
        ];
        for lang in Lang::ALL {
            let mut app = with_the_sample(lang);
            for (name, draw, heads, first, from) in tables {
                for width in [
                    240.0, 265.0, 300.0, 340.0, 380.0, 460.0, 640.0, 900.0, 1300.0,
                ] {
                    let texts = painted(Vec2::new(width, 700.0), |ui| draw(&mut app, ui));
                    for (i, word) in heads.iter().enumerate() {
                        let label = tr(*word, lang);
                        let found: Vec<_> = texts.iter().filter(|t| t.0 == label).collect();
                        for (_, place, room) in &found {
                            assert!(
                                room.expand(0.5).contains_rect(*place)
                                    || !room.shrink(0.5).intersects(*place),
                                "{lang:?} {name} {width}: {label} is cut in half: {place:?} in {room:?}"
                            );
                        }
                        if i < first && width >= from {
                            assert!(
                                found.iter().any(|t| t.2.expand(0.5).contains_rect(t.1)),
                                "{lang:?} {name} {width}: {label} is not in sight"
                            );
                        }
                    }
                }
            }
        }
    }

    /// The longest texts of the rows are kept for the widths of the columns.
    #[test]
    fn the_longest_text_of_each_column_is_found() {
        let rows = [["R1", "10k"], ["C100", "1u"], ["U2", "STM32"]];
        let found = longest(rows.iter().map(|r| r.map(str::to_string)));
        assert_eq!(found, ["C100", "STM32"]);
        assert_eq!(longest(std::iter::empty::<[String; 2]>()), ["", ""]);
    }

    /// The row of the filter of the job takes a further row rather than being cut.
    #[test]
    fn the_filter_of_the_job_is_whole_in_a_narrow_panel() {
        for lang in Lang::ALL {
            let mut app = with_the_sample(lang);
            for width in [240.0, 265.0, 300.0, 340.0, 460.0, 700.0] {
                let texts = painted(Vec2::new(width, 700.0), |ui| app.job_tab(ui));
                for word in [
                    Text::FilterAllStates,
                    Text::HideDone,
                    Text::ClearFilter,
                    Text::CopyReport,
                    Text::ProgressLabel,
                ] {
                    let label = tr(word, lang);
                    let found: Vec<_> = texts.iter().filter(|t| t.0 == label).collect();
                    assert!(!found.is_empty(), "{lang:?} {width}: {label} is not drawn");
                    for (_, place, room) in found {
                        assert!(
                            room.expand(0.5).contains_rect(*place),
                            "{lang:?} {width}: {label} is cut: {place:?} in {room:?}"
                        );
                    }
                }
            }
        }
    }

    /// One frame of the parts of the window that the general stop needs, with a box of text that has the keyboard and, if asked, a modal dialog over everything.
    fn stop_frame(ctx: &egui::Context, app: &mut PnpApp, modal: bool, events: Vec<egui::Event>) {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 560.0))),
            events,
            ..Default::default()
        };
        let mut typed = String::new();
        ctx.run_ui(input, |ui| {
            let inner = ui.ctx().clone();
            app.stop_key(&inner);
            app.top_bar(ui);
            app.stop_line(ui);
            ui.text_edit_singleline(&mut typed).request_focus();
            if modal {
                egui::Modal::new(egui::Id::unique("in_the_way")).show(&inner, |ui| {
                    ui.label("a dialog");
                });
            }
            app.stop_button(&inner);
        })
        .drop_without_applying_deltas();
    }

    #[test]
    fn the_stop_button_is_whole_in_the_tool_bar_at_the_smallest_window_in_every_language() {
        for lang in Lang::ALL {
            let mut app = PnpApp::new(UiSettings::default(), &[]);
            app.s.set_lang(lang);
            let ctx = egui::Context::default();
            for _ in 0..3 {
                stop_frame(&ctx, &mut app, false, Vec::new());
            }
            let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 560.0));
            assert!(
                screen.contains_rect(app.stop_slot) && app.stop_slot.height() >= 34.0,
                "{lang:?}: {:?}",
                app.stop_slot
            );
        }
    }

    #[test]
    fn the_question_about_a_recovery_copy_is_drawn_in_every_language_and_waits() {
        let root = std::env::temp_dir().join(format!("eh3d_pnp_offer_{}", std::process::id()));
        let old = root.join("recovery").join("run-1-1");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("feeders_edited.csv"), "from before").unwrap();
        let mut app = PnpApp::new(UiSettings::default(), &[]);
        app.s.keep_recovery_in(&root.join("recovery"));
        let ctx = egui::Context::default();
        for lang in Lang::ALL {
            app.s.set_lang(lang);
            ctx.run_ui(egui::RawInput::default(), |ui| {
                let inner = ui.ctx().clone();
                app.recovery_window(&inner);
            })
            .drop_without_applying_deltas();
            assert_eq!(app.s.recovery_offer(), Some(old.as_path()), "{lang:?}");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_stop_button_is_pressed_through_a_modal_dialog() {
        let mut app = PnpApp::new(UiSettings::default(), &[]);
        let ctx = egui::Context::default();
        for _ in 0..3 {
            stop_frame(&ctx, &mut app, true, Vec::new());
        }
        let at = app.stop_slot.center();
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        stop_frame(&ctx, &mut app, true, vec![egui::Event::PointerMoved(at)]);
        stop_frame(&ctx, &mut app, true, vec![button(true)]);
        stop_frame(&ctx, &mut app, true, vec![button(false)]);
        app.s.bench.settle();
        assert_eq!(app.s.bench.stops_delivered(), 2);
        assert_eq!(app.s.bench.stop_state(), StopState::Held);
    }

    #[test]
    fn the_esc_key_stops_the_nodes_while_a_box_of_text_and_a_dialog_have_the_window() {
        let mut app = PnpApp::new(UiSettings::default(), &[]);
        let ctx = egui::Context::default();
        for _ in 0..3 {
            stop_frame(&ctx, &mut app, true, Vec::new());
        }
        assert_eq!(app.s.bench.stop_state(), StopState::Idle);
        let esc = egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        stop_frame(&ctx, &mut app, true, vec![esc]);
        app.s.bench.settle();
        assert_eq!(app.s.bench.stops_delivered(), 2);
        assert_eq!(app.s.bench.stop_state(), StopState::Held);
    }

    /// A tab asked for comes to the front even when it is the one the state starts on, whose panel lies behind another one.
    #[test]
    fn a_tab_asked_for_comes_to_the_front_of_its_group() {
        let mut window = PnpWindow::from_app(PnpApp::new(UiSettings::default(), &[]));
        let job = docking::tab_panel(Tab::Job);
        assert_ne!(window.dock.core().layout().active_of(job), Some(job));
        show_tab(&mut window.dock, Tab::Job);
        assert_eq!(window.dock.core().layout().active_of(job), Some(job));
    }
}
