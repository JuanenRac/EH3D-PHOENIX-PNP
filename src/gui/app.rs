// =============================================================================
// EH3D-PHOENIX-PNP - src/gui/app.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// EH3D-PHOENIX-PNP - the state of the window, without the window.
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D). GPL-3.0-or-later.
//! Everything the window does that is not drawing: load files, make the plan, find the problems, start, pause, resume and step the simulated job, put a problem right, write the
//! outputs. The window calls these and shows the result, so all of it can be tested without a screen.

use super::authorize::AuthPanel;
use super::browse::{self, Browser, Purpose};
use super::cmdpanel::CommandBox;
use super::jobtab::JobFilter;
use super::jog::JogPanel;
use super::log::{Level, Log};
use super::nodeview::Bench;
use super::outside;
use super::problems::{self, Fix, Problem};
use super::queuetab::QueueTab;
use super::recovery::{self, CopyLock, Recovery};
use super::samples::SampleFile;
use super::serverui::ServerUi;
use super::session::Session;
use super::settings::UiSettings;
use super::tables::{CellEdit, FeederColumn, PartColumn, PlanColumn, Selection, SortState};
use super::texts::{tr, Text};
use super::theme::ThemeId;
use super::toolbox::{Tool, Toolbox};
use super::view::{Scene, Viewport};
use super::wizard::{PlanState, Wizard};
use super::workspace::{FileKind, Planned, Workspace};
use crate::catalog::PartProps;
use crate::error::{Code, Lang, PnpError};
use crate::export;
use crate::feeding::FeederSpec;
use crate::fiducial;
use crate::job::{Action, Phase};
use crate::preflight::{Severity, Source};
use crate::report::{self, ReportCheck, ReportInput};
use crate::toolvalues;
use eh3d_view::server_panel::Action as ServerAction;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, TryRecvError};
use std::time::Duration;

/// The tabs of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Job,
    Parts,
    Packages,
    Feeders,
    Panels,
    Boards,
    LoadSheet,
    Machine,
    Tools,
    Problems,
    Log,
}

impl Tab {
    /// The name of the tab on the command line.
    pub fn key(self) -> &'static str {
        match self {
            Tab::Job => "job",
            Tab::Parts => "parts",
            Tab::Packages => "packages",
            Tab::Feeders => "feeders",
            Tab::Panels => "panels",
            Tab::Boards => "boards",
            Tab::LoadSheet => "loadsheet",
            Tab::Machine => "machine",
            Tab::Tools => "tools",
            Tab::Problems => "problems",
            Tab::Log => "log",
        }
    }

    /// The tab that a name on the command line stands for, without regard to case.
    pub fn from_key(text: &str) -> Option<Tab> {
        let t = text.trim().to_ascii_lowercase();
        Tab::ALL.into_iter().find(|tab| tab.key() == t)
    }

    pub const ALL: [Tab; 11] = [
        Tab::Job,
        Tab::Parts,
        Tab::Packages,
        Tab::Feeders,
        Tab::Panels,
        Tab::Boards,
        Tab::LoadSheet,
        Tab::Machine,
        Tab::Tools,
        Tab::Problems,
        Tab::Log,
    ];

    pub fn text(self) -> Text {
        match self {
            Tab::Job => Text::TabJob,
            Tab::Parts => Text::TabParts,
            Tab::Packages => Text::TabPackages,
            Tab::Feeders => Text::TabFeeders,
            Tab::Panels => Text::TabPanels,
            Tab::Boards => Text::TabBoards,
            Tab::LoadSheet => Text::TabLoadSheet,
            Tab::Machine => Text::TabMachine,
            Tab::Tools => Text::TabTools,
            Tab::Problems => Text::TabProblems,
            Tab::Log => Text::TabLog,
        }
    }
}

/// Runs `work` on a thread of its own, so that what draws the window (and the general stop) does not wait for it.
fn background<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Receiver<T> {
    let (answer, done) = channel();
    std::thread::spawn(move || {
        let _ = answer.send(work());
    });
    done
}

/// The tools of the camera fit a few typed points and have a panel of their own: they run at once, on the thread that draws.
fn runs_at_once(tool: Tool) -> bool {
    matches!(
        tool,
        Tool::Camera | Tool::CameraPattern | Tool::CameraCombined
    )
}

/// A command of the Queue tool under way: what the form said when it started and what it gives back (the tool as the command left it and whether it succeeded).
#[derive(Debug)]
struct QueueJob {
    /// Whether it changes the file of the queue.
    changes: bool,
    adds: bool,
    file: String,
    selected: String,
    name: String,
    done: Receiver<(QueueTab, bool)>,
}

/// The numbers of the plan for the line above the view.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Summary {
    pub parts: usize,
    pub batches: usize,
    pub tip_changes: usize,
    pub travel_mm: f64,
    pub seconds: f64,
}

/// What is typed for the measured place of a fiducial, before it is applied.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FidEdit {
    /// The fiducial was measured and is used in the fit.
    pub on: bool,
    pub x: f64,
    pub y: f64,
}

/// The measured places typed for the fiducials of the panel, in the order of the design: the ones already measured with their places, the others at the designed place.
pub fn fid_buffer(ws: &Workspace) -> Vec<FidEdit> {
    ws.design_fiducials
        .iter()
        .map(|(id, x, y)| match ws.measured.iter().find(|m| m.0 == *id) {
            Some(m) => FidEdit {
                on: true,
                x: m.1,
                y: m.2,
            },
            None => FidEdit {
                on: false,
                x: *x,
                y: *y,
            },
        })
        .collect()
}

/// The state of the window.
#[derive(Debug)]
pub struct AppState {
    pub ws: Workspace,
    pub session: Session,
    pub log: Log,
    pub ui: UiSettings,
    pub planned: Option<Planned>,
    pub problems: Vec<Problem>,
    pub scene: Option<Scene>,
    pub selection: Selection,
    pub edit: CellEdit,
    pub wizard: Wizard,
    pub view: Viewport,
    pub tab: Tab,
    /// The text of the box where a path is typed.
    pub path_text: String,
    pub parts_sort: SortState<PartColumn>,
    pub plan_sort: SortState<PlanColumn>,
    pub feeder_sort: SortState<FeederColumn>,
    /// What the table of the Job tab is limited to.
    pub job_filter: JobFilter,
    /// The measured places typed for the fiducials of the panel.
    pub fid_edit: Vec<FidEdit>,
    /// The file picker, when it is open.
    pub browser: Option<Browser>,
    /// The name typed for a new package.
    pub new_package: String,
    /// The Tools tab: the forms, the text of each tool and the last result.
    pub tools: Toolbox,
    /// The server panel of the Machine tab: the settings of the server, the state of the link and the login.
    pub server: ServerUi,
    /// The panels of the driver and the assistants: the arguments typed and what each command printed.
    pub commands: CommandBox,
    /// The panels of the slots and of the nodes: the banks of feeders, a head node and a feeder node that are made up, and the holds on them.
    pub bench: Bench,
    /// The jog keys of the Machine panel, on a simulated machine.
    pub jog: JogPanel,
    /// The panel that authorises a job of the server.
    pub auth: AuthPanel,
    /// The package whose row is copied as text, the text to paste and whether it replaces rows.
    pub copy_name: String,
    pub paste_text: String,
    pub paste_replace: bool,
    /// The KiCad footprint typed and read, for the picture of its pads.
    pub footprint_path: String,
    pub footprint: Option<crate::kicadmod::Footprint>,
    /// The paste layer read for its picture in the panel of `gerber-paste`.
    pub paste_layer: Option<crate::gerberpaste::GerberPaste>,
    /// The files loaded since the window last took them, for the list of recent files of the File menu.
    pub recent_opened: Vec<PathBuf>,
    /// The paths of the files that were loaded, to keep an output from landing on an input.
    paths: Vec<PathBuf>,
    /// The configuration file that was loaded last, where the values of the forms of the tools are kept.
    config_path: Option<PathBuf>,
    reported: Option<PnpError>,
    finish_logged: bool,
    /// What the log was last told of the general stop under way: whether it had not arrived.
    stop_told: Option<bool>,
    /// The tool that is running on a thread of its own and what it gives back.
    tool_job: Option<(Tool, Receiver<Toolbox>)>,
    queue_job: Option<QueueJob>,
    /// The output files this window has written, to notice that one was changed outside.
    seen: outside::Seen,
    /// The changed tables as they were saved last.
    saved_edits: Vec<(&'static str, String)>,
    /// The recovery copy of the changed tables; keeps none until the window gives it a folder.
    recovery: Recovery,
    /// The order that was refused because of changes not saved, with the changes as they were: the same order again goes through.
    discard_asked: Option<(String, Vec<(&'static str, String)>)>,
}

impl AppState {
    pub fn new(ui: UiSettings) -> AppState {
        let lang = ui.lang;
        let wizard = Wizard {
            open: !ui.guide_seen,
            ..Wizard::default()
        };
        AppState {
            ws: Workspace::new(lang),
            session: Session::new(4.0),
            log: Log::new(),
            ui,
            planned: None,
            problems: Vec::new(),
            scene: None,
            selection: Selection::default(),
            edit: CellEdit::default(),
            wizard,
            view: Viewport::default(),
            tab: Tab::Job,
            path_text: String::new(),
            parts_sort: SortState::new(PartColumn::Reference),
            plan_sort: SortState::new(PlanColumn::Step),
            feeder_sort: SortState::new(FeederColumn::Id),
            job_filter: JobFilter::default(),
            fid_edit: Vec::new(),
            browser: None,
            new_package: String::new(),
            jog: JogPanel::default(),
            auth: AuthPanel::default(),
            copy_name: String::new(),
            paste_text: String::new(),
            paste_replace: false,
            footprint_path: String::new(),
            footprint: None,
            paste_layer: None,
            tools: Toolbox::new(&crate::config::MachineConfig::default()),
            server: ServerUi::new(&crate::config::MachineConfig::default()),
            commands: CommandBox::default(),
            bench: Bench::new(&crate::config::MachineConfig::default()),
            recent_opened: Vec::new(),
            paths: Vec::new(),
            config_path: None,
            reported: None,
            finish_logged: false,
            stop_told: None,
            tool_job: None,
            queue_job: None,
            seen: outside::Seen::default(),
            saved_edits: Vec::new(),
            recovery: Recovery::default(),
            discard_asked: None,
        }
    }

    pub fn lang(&self) -> Lang {
        self.ui.lang
    }

    pub fn t(&self, text: Text) -> &'static str {
        tr(text, self.ui.lang)
    }

    pub fn set_lang(&mut self, lang: Lang) {
        self.ui.lang = lang;
        self.ws.lang = lang;
    }

    pub fn set_theme(&mut self, theme: ThemeId) {
        self.ui.theme = theme;
    }

    /// Whether a table was changed in the window and not saved since.
    pub fn has_unsaved(&self) -> bool {
        let edited = self.ws.edited_files();
        !edited.is_empty() && edited != self.saved_edits
    }

    /// Whether an order that throws the tables away (closing, loading other files or a sample) may go on. With changes not saved it is refused once, and said in the log, which comes
    /// forward; the same order again, with nothing changed in between, goes through.
    pub fn may_discard(&mut self, order: &str) -> bool {
        if !self.has_unsaved() {
            self.discard_asked = None;
            self.recovery.forget();
            return true;
        }
        let now = (order.to_string(), self.ws.edited_files());
        if self.discard_asked.as_ref() == Some(&now) {
            self.discard_asked = None;
            // given up by a second order: the copy goes with the changes
            self.recovery.forget();
            return true;
        }
        self.discard_asked = Some(now);
        let said = crate::msg8::say(
            self.ui.lang,
            &[
                "the tables have changes that are not saved: save them, or give the same order again to discard them",
                "las tablas tienen cambios sin guardar: guárdelos o repita la misma orden para descartarlos",
                "die Tabellen haben nicht gespeicherte Änderungen: speichern oder denselben Befehl wiederholen, um sie zu verwerfen",
                "les tableaux ont des changements non enregistrés : enregistrez-les ou redonnez le même ordre pour les abandonner",
                "le tabelle hanno modifiche non salvate: salvarle o ripetere lo stesso comando per scartarle",
                "表に未保存の変更があります。保存するか、同じ操作をもう一度行うと破棄します",
                "表格有未保存的更改：请保存，或再次执行同一操作以放弃更改",
                "as tabelas têm alterações por guardar: guarde-as ou repita a mesma ordem para as descartar",
            ],
            &[],
        );
        self.log.warn(said);
        self.tab = Tab::Log;
        false
    }

    /// Keeps recovery copies under `root` from now on; the copies that earlier runs left there are asked about. Nothing of them is changed.
    pub fn keep_recovery_in(&mut self, root: &Path) {
        let offers = recovery::left_over(root);
        self.recovery = Recovery::new(recovery::run_folder(root));
        self.recovery.offers = offers;
    }

    /// The copy of an earlier run that is to be asked about.
    pub fn recovery_offer(&self) -> Option<&Path> {
        self.recovery.offer()
    }

    /// Takes the tables of the offered copy into the window. They are not saved until the person saves them. With changes that are not saved the order is given twice, as for any load.
    pub fn recover_copy(&mut self) {
        let Some(folder) = self.recovery.offer().map(Path::to_path_buf) else {
            return;
        };
        // another window may have taken it since it was offered
        let Some(lock) = CopyLock::take(&folder).filter(|_| folder.is_dir()) else {
            self.recovery.offers.pop();
            return;
        };
        let files: Vec<PathBuf> = recovery::NAMES
            .iter()
            .map(|name| folder.join(name))
            .filter(|p| p.is_file())
            .collect();
        if !self.may_discard(&format!("recover {folder:?}")) {
            return;
        }
        // already asked: a second question, as another order, would refuse the load and drop the offer
        let loaded = self.load_now(&files);
        self.recovery.offers.pop();
        if loaded == files.len() && loaded > 0 {
            let packages = files.iter().any(|p| p.ends_with(recovery::NAMES[0]));
            self.ws.mark_recovered(packages);
            self.recovery.adopt(folder, lock);
        }
    }

    /// The offered copy is not wanted: it is put aside, not removed.
    pub fn discard_copy(&mut self) {
        let Some(folder) = self.recovery.offers.pop() else {
            return;
        };
        // what another window has taken is not moved from under it
        let Some(_lock) = CopyLock::take(&folder).filter(|_| folder.is_dir()) else {
            return;
        };
        let lang = self.ui.lang;
        let (row, place): (&[&str; 8], String) = match recovery::set_aside(&folder) {
            Ok(to) => (
                &[
                    "the recovery copy was put aside in {place}",
                    "la copia de recuperación se ha apartado en {place}",
                    "die Sicherungskopie wurde in {place} beiseitegelegt",
                    "la copie de secours a été mise de côté dans {place}",
                    "la copia di recupero è stata messa da parte in {place}",
                    "復旧コピーは {place} に移しました",
                    "恢复副本已另行保留在 {place}",
                    "a cópia de recuperação ficou à parte em {place}",
                ],
                to.display().to_string(),
            ),
            Err(e) => (
                &[
                    "the recovery copy could not be put aside and stays where it is: {place}",
                    "no se ha podido apartar la copia de recuperación y sigue donde estaba: {place}",
                    "die Sicherungskopie konnte nicht beiseitegelegt werden und bleibt, wo sie ist: {place}",
                    "la copie de secours n'a pas pu être mise de côté et reste en place : {place}",
                    "non è stato possibile mettere da parte la copia di recupero, che resta dov'è: {place}",
                    "復旧コピーを移せなかったため、そのままです: {place}",
                    "无法移开恢复副本，它仍在原处：{place}",
                    "não foi possível pôr de parte a cópia de recuperação, que fica onde está: {place}",
                ],
                format!("{}: {e}", folder.display()),
            ),
        };
        let said = crate::msg8::say(lang, row, &[("place", place)]);
        self.log.warn(said);
    }

    /// Writes the recovery copy when it is due (`autosave_minutes`), or takes it away when nothing is unsaved. `now_s` is the clock of the window in seconds.
    pub fn autosave_tick(&mut self, now_s: f64) {
        let unsaved = if self.has_unsaved() {
            self.ws.edited_files()
        } else {
            Vec::new()
        };
        if let Err(why) = self
            .recovery
            .tick(now_s, self.ui.autosave_minutes, &unsaved)
        {
            let said = crate::msg8::say(
                self.ui.lang,
                &[
                    "the recovery copy could not be written: {why}",
                    "no se ha podido escribir la copia de recuperación: {why}",
                    "die Sicherungskopie konnte nicht geschrieben werden: {why}",
                    "la copie de secours n'a pas pu être écrite : {why}",
                    "non è stato possibile scrivere la copia di recupero: {why}",
                    "復旧コピーを書き込めませんでした: {why}",
                    "无法写入恢复副本：{why}",
                    "não foi possível escrever a cópia de recuperação: {why}",
                ],
                &[("why", why)],
            );
            self.log.warn(said);
        }
    }

    /// The folder this run writes its recovery copy in.
    pub fn recovery_folder(&self) -> Option<&Path> {
        self.recovery.folder()
    }

    /// Loads files by their paths, one after the other; each one that fails is told in the log and the others still load. Gives how many were loaded. The plan is made again when
    /// something was loaded and there is enough to plan.
    pub fn load_paths(&mut self, paths: &[PathBuf]) -> usize {
        let settings_only = paths.iter().all(|p| {
            super::workspace::file_name(p)
                .to_ascii_lowercase()
                .ends_with(".cfg")
        });
        if !settings_only && !self.may_discard(&format!("load {paths:?}")) {
            return 0;
        }
        self.load_now(paths)
    }

    /// The load itself, once whatever it throws away has been asked about.
    fn load_now(&mut self, paths: &[PathBuf]) -> usize {
        let mut loaded = 0;
        // the configuration and the tables first: they say how the parts are read
        let mut order: Vec<&PathBuf> = paths.iter().collect();
        order.sort_by_key(|p| {
            let name = super::workspace::file_name(p).to_ascii_lowercase();
            if name.ends_with(".cfg") {
                0
            } else if name.contains("package") || name.contains("catalog") {
                1
            } else {
                2
            }
        });
        for path in order {
            let name = super::workspace::file_name(path);
            match self.ws.load_path(path) {
                Ok(kind) => {
                    loaded += 1;
                    self.paths.push(path.clone());
                    if self.recent_opened.len() < 64 {
                        self.recent_opened.push(path.clone());
                    }
                    if kind == FileKind::Config {
                        self.config_path = Some(path.clone());
                        self.server.reload(&self.ws.cfg);
                    }
                    if kind == FileKind::Banks {
                        // the bench shows the table, keeps its revision and saves back to the file
                        let cfg = self.ws.cfg.clone();
                        self.bench.open_file(path, &cfg);
                    }
                    self.after_load(kind, &name);
                }
                Err(e) => self.log.error(e),
            }
        }
        if loaded > 0 {
            self.fid_edit = fid_buffer(&self.ws);
            self.changed();
        }
        loaded
    }

    /// Loads the files of a sample from their text, the same way.
    pub fn load_sample(&mut self, files: &[SampleFile]) -> usize {
        let names: Vec<(&str, usize)> = files.iter().map(|(n, t)| (n.as_str(), t.len())).collect();
        if !self.may_discard(&format!("sample {names:?}")) {
            return 0;
        }
        self.saved_edits.clear();
        self.ws.clear();
        self.ws.lang = self.ui.lang;
        self.paths.clear();
        self.config_path = None;
        let mut loaded = 0;
        for (name, text) in files {
            match self.ws.load_text(name, text) {
                Ok(kind) => {
                    loaded += 1;
                    self.after_load(kind, name);
                }
                Err(e) => self.log.error(e),
            }
        }
        self.fid_edit = fid_buffer(&self.ws);
        self.changed();
        loaded
    }

    fn after_load(&mut self, kind: FileKind, name: &str) {
        self.log.info(format!(
            "{name}: {} {}",
            kind.title(self.ui.lang),
            tr(Text::Loaded, self.ui.lang)
        ));
        if kind == FileKind::Config {
            self.tools.take_defaults(&self.ws.cfg);
            // the configuration may choose the language and the colours
            self.ui.lang = self.ws.lang;
            if let Some(theme) = ThemeId::from_key(&self.ws.cfg.gui_theme) {
                self.ui.theme = theme;
            }
        }
    }

    /// Something that the plan depends on changed: the job is dropped and the plan is made again when it can be.
    pub fn changed(&mut self) {
        self.tools.mark_old(self.ui.lang);
        self.session.reset();
        self.reported = None;
        self.finish_logged = false;
        if self.ws.can_plan() {
            self.replan();
        } else {
            self.planned = None;
            self.scene = None;
            self.problems.clear();
        }
    }

    /// Makes the plan, the problems and the drawing again.
    pub fn replan(&mut self) {
        self.replan_with(true);
    }

    /// The same without a line in the log: for the edits of a table, which plan again at every change.
    pub fn replan_quiet(&mut self) {
        self.replan_with(false);
    }

    fn replan_with(&mut self, say: bool) {
        self.tools.mark_old(self.ui.lang);
        self.session.reset();
        self.reported = None;
        self.finish_logged = false;
        match self.ws.make_plan() {
            Ok(p) => {
                self.problems = problems::detect(&p);
                self.scene = Some(Scene::build(&p, &self.ws));
                let pl = &p.plan.plan;
                if say {
                    self.log.info(format!(
                        "{} {}, {} {}, {:.0} mm {}, {:.0} s",
                        pl.placements.len(),
                        tr(Text::SumParts, self.ui.lang),
                        pl.batches,
                        tr(Text::SumBatches, self.ui.lang),
                        pl.travel_mm,
                        tr(Text::SumTravel, self.ui.lang),
                        pl.seconds
                    ));
                }
                self.planned = Some(p);
            }
            Err(e) => {
                if say {
                    self.log.error(e.localized(self.ui.lang));
                }
                self.problems = vec![problems::from_error(&e)];
                self.planned = None;
                self.scene = None;
            }
        }
        if let Some(sel) = self.selection.reference.clone() {
            self.selection.select_part(&sel, self.planned.as_ref());
        }
    }

    /// The numbers of the plan.
    pub fn summary(&self) -> Option<Summary> {
        let p = self.planned.as_ref()?;
        Some(Summary {
            parts: p.plan.plan.placements.len(),
            batches: p.plan.plan.batches,
            tip_changes: p.plan.tip_changes,
            travel_mm: p.plan.plan.travel_mm,
            seconds: p.plan.plan.seconds,
        })
    }

    pub fn has_errors(&self) -> bool {
        self.problems.iter().any(|p| p.severity == Severity::Error)
    }

    pub fn plan_state(&self) -> PlanState {
        if self.planned.is_none() {
            PlanState::NoPlan
        } else if self.has_errors() {
            PlanState::WithErrors
        } else {
            PlanState::Clean
        }
    }

    /// Whether a job can be started: there is a plan and it has no error.
    pub fn can_start(&self) -> bool {
        self.planned.is_some() && !self.has_errors()
    }

    /// Makes the job from the plan if there is none. Gives false (and says why in the log) when it cannot be made.
    fn ensure_job(&mut self) -> bool {
        if self.session.has_job() {
            return true;
        }
        if self.planned.is_none() && self.ws.can_plan() {
            self.replan();
        }
        let Some(p) = &self.planned else {
            return false;
        };
        if self.has_errors() {
            let e = PnpError::new(Code::PreflightFailed, "see the Problems tab");
            self.log.warn(e.localized(self.ui.lang));
            return false;
        }
        let plan = p.plan.clone();
        match self
            .session
            .start(plan, self.ws.feeders.clone(), self.ws.cfg.clone())
        {
            Ok(()) => {
                self.reported = None;
                self.finish_logged = false;
                true
            }
            Err(e) => {
                self.log.error(e.localized(self.ui.lang));
                false
            }
        }
    }

    /// Whether the job can be started or resumed now: there is a plan without errors and no general stop or hold of a node stands.
    pub fn can_run_job(&self) -> bool {
        self.can_start() && !self.bench.halted()
    }

    /// Says in the log why nothing is started while a general stop or a hold stands; gives whether one does.
    fn refused_halted(&mut self) -> bool {
        let halted = self.bench.halted();
        if halted {
            self.log.warn(tr(Text::JobHeld, self.ui.lang).to_string());
        }
        halted
    }

    /// Starts the job, or runs it again after a pause or an error. Refused while the nodes are stopped or held.
    pub fn start(&mut self) {
        if !self.refused_halted() && self.ensure_job() {
            self.reported = None;
            self.session.play();
        }
    }

    pub fn pause(&mut self) {
        self.session.pause();
    }

    /// The general stop (the button of the tool bar and the Esc key): every node is asked to stop, the simulated job is paused, a run of the queue is ended and the commands started from
    /// the panels are stopped. Nothing here waits for a node. What the nodes answer goes to the log (`poll_stop`); a node is never said to be stopped before it has answered.
    pub fn stop_nodes(&mut self) {
        self.bench.stop();
        self.jog.disarm();
        self.stop_told = None;
        self.pause();
        self.tools.queue.cancel_run();
        if self.tools.queue.running() {
            self.queue_stop();
        }
        self.commands.stop_all();
        self.tools.cancel.store(true, Ordering::SeqCst);
    }

    /// Takes the answers of the nodes, sends again a stop that has not arrived (`now_s` in seconds) and tells what came of a stop. To be called at every frame; gives whether
    /// something is still waited for.
    pub fn poll_stop(&mut self, now_s: f64) -> bool {
        self.bench.poll();
        // a script for the machine of the server sends nothing more either
        if self.bench.halted() {
            self.tools.cancel.store(true, Ordering::SeqCst);
        }
        // a node that became held while the job ran pauses it
        if self.bench.halted() && self.session.is_running() {
            self.pause();
        }
        self.log_stop();
        let pending = self.bench.retry_stop(now_s);
        pending || self.bench.busy()
    }

    /// Tells once that the stop has not arrived and once that it has, after the nodes have answered.
    fn log_stop(&mut self) {
        if !self.bench.stop_asked() || self.bench.busy() {
            return;
        }
        let pending = self.bench.stop_pending();
        if self.stop_told == Some(pending) {
            return;
        }
        self.stop_told = Some(pending);
        let lang = self.ui.lang;
        if pending {
            self.log.warn(tr(Text::NodeStopPending, lang).to_string());
        } else {
            self.log.info(tr(Text::NodeStopArrived, lang).to_string());
        }
    }

    /// One step, starting a paused job if there is none.
    pub fn step(&mut self) {
        if self.refused_halted() || !self.ensure_job() {
            return;
        }
        if let Some(e) = self.session.step_once() {
            self.report(&e);
        }
        self.drain_events();
        self.note_finish();
    }

    /// What the person decides for the job that an error stopped: the job goes on at once. The decision is told in the log; an action that does not fit is told as an error.
    pub fn decide(&mut self, action: Action) -> bool {
        let lang = self.ui.lang;
        // every decision makes the job go on
        if self.refused_halted() {
            return false;
        }
        match self.session.decide(action) {
            Ok(()) => {
                self.reported = None;
                self.log.info(format!(
                    "{} - {}",
                    tr(Text::ErrorTitle, lang),
                    tr(super::jobtab::action_text(action), lang)
                ));
                self.drain_events();
                true
            }
            Err(e) => {
                self.log.error(e.localized(lang));
                false
            }
        }
    }

    /// The findings of the plan and the parts not to be mounted, as the report of a job needs them.
    pub fn report_input(&self) -> ReportInput {
        let side = self.ws.options.side;
        ReportInput {
            dnp: self
                .ws
                .dnp
                .iter()
                .filter(|d| d.side == side)
                .map(|d| d.reference.clone())
                .collect(),
            checks: self
                .problems
                .iter()
                .map(|p| ReportCheck {
                    severity: p.severity.name().to_string(),
                    source: p.about(Lang::En),
                    message: p.line(Lang::En),
                })
                .collect(),
            life: None,
            machine: Some(crate::machsheet::from_config(&self.ws.cfg)),
            notices: Vec::new(),
        }
    }

    /// The work report of the job in the language of the window, for the clipboard; none while there is no job.
    pub fn report_text(&self) -> Option<String> {
        let job = self.session.job()?;
        Some(report::build(job, &self.report_input()).text(self.ui.lang))
    }

    /// Makes up to `n` steps of the job, one after the other (the job is made if there is none), and stops early when it finishes or an error stops it. Gives how many were made.
    pub fn run_steps(&mut self, n: u32) -> u32 {
        let mut made = 0;
        for _ in 0..n {
            if self.bench.halted() {
                break;
            }
            if matches!(self.session.phase(), Some(Phase::Finished | Phase::Stopped)) {
                break;
            }
            self.step();
            if !self.session.has_job() {
                break;
            }
            made += 1;
        }
        made
    }

    /// Drops the job; the plan stays.
    pub fn reset_job(&mut self) {
        self.session.reset();
        self.reported = None;
        self.finish_logged = false;
    }

    /// Counts the seconds of the window: runs the job at its speed and takes the events of the machine to the log.
    pub fn tick(&mut self, dt_s: f64) {
        if self.bench.halted() && self.session.is_running() {
            self.pause();
        }
        let made = self.session.tick(dt_s);
        if made > 0 {
            self.drain_events();
        }
        if let Some(e) = self.session.last_error().cloned() {
            self.report(&e);
        }
        self.note_finish();
    }

    fn report(&mut self, e: &PnpError) {
        if self.reported.as_ref() != Some(e) {
            self.log.error(e.localized(self.ui.lang));
            self.reported = Some(e.clone());
        }
    }

    fn drain_events(&mut self) {
        for line in self.session.take_events(self.ui.lang) {
            self.log.push(Level::Info, line);
        }
    }

    fn note_finish(&mut self) {
        if self.session.phase() == Some(Phase::Finished) && !self.finish_logged {
            self.finish_logged = true;
            let (done, total) = self.session.progress();
            let seconds = self.session.machine_seconds();
            let per_hour = if seconds > 0.0 {
                done as f64 * 3600.0 / seconds
            } else {
                0.0
            };
            self.log.info(format!(
                "{} - {done}/{total}, {:.1} s {}, {:.0} {}",
                tr(Text::PhaseFinished, self.ui.lang),
                seconds,
                tr(Text::SumMachineTime, self.ui.lang),
                per_hour,
                tr(Text::PartsPerHour, self.ui.lang)
            ));
        }
    }

    /// Puts the problem at `index` right with its fix, and plans again to see whether it went away. Gives whether anything changed.
    pub fn apply_fix(&mut self, index: usize) -> bool {
        let Some(fix) = self.problems.get(index).and_then(|p| p.fix.clone()) else {
            return false;
        };
        self.apply(&fix)
    }

    pub fn apply(&mut self, fix: &Fix) -> bool {
        if problems::apply(&mut self.ws, fix) {
            self.replan();
            true
        } else {
            false
        }
    }

    /// Takes back the last fix or edit of the feeders.
    pub fn undo(&mut self) -> bool {
        if self.ws.undo() {
            self.replan();
            true
        } else {
            false
        }
    }

    /// Sets the count of a feeder (an edit of its table), keeping the old state for the undo.
    pub fn set_feeder_count(&mut self, id: &str, count: u32) -> bool {
        let Some(at) = self.ws.feeders.iter().position(|f| f.base.id == id) else {
            return false;
        };
        if self.ws.feeders[at].base.count == count {
            return false;
        }
        self.ws.remember();
        self.ws.feeders[at].base.count = count;
        self.ws.mark_edited();
        self.replan();
        true
    }

    /// Ends the edit of a table that is going on: the next change is a new step for the undo.
    pub fn end_edit(&mut self) {
        self.ws.end_edit();
    }

    /// Changes a feeder (everything but its id) and plans again. Gives whether anything changed.
    pub fn edit_feeder(&mut self, index: usize, spec: FeederSpec) -> bool {
        if self.ws.set_feeder(index, spec) {
            self.replan_quiet();
            true
        } else {
            false
        }
    }

    /// Adds a feeder and chooses it.
    pub fn add_feeder(&mut self) {
        let i = self.ws.add_feeder();
        let id = self.ws.feeders[i].base.id.clone();
        self.selection.select_feeder(&id);
        self.replan_quiet();
    }

    /// Deletes the feeder at `index`.
    pub fn delete_feeder(&mut self, index: usize) -> bool {
        if self.ws.remove_feeder(index) {
            self.selection.clear();
            self.replan_quiet();
            true
        } else {
            false
        }
    }

    /// Gives a package its properties and plans again.
    pub fn edit_package(&mut self, package: &str, props: PartProps) -> bool {
        if self.ws.set_package_props(package, props) {
            self.replan_quiet();
            true
        } else {
            false
        }
    }

    /// Adds a row for a package that the table does not have yet; it inherits everything until it is edited. The name must be a name that can be used.
    pub fn add_package(&mut self, name: &str) -> bool {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 64 || name.chars().any(char::is_control) {
            return false;
        }
        if self.ws.catalog.package(name).is_some() {
            return false;
        }
        self.edit_package(name, PartProps::default())
    }

    /// Arms or disarms the jog keys (simulated machine). Refused while the nodes are stopped or held.
    pub fn arm_jog(&mut self, on: bool) {
        if !on {
            self.jog.disarm();
        } else if !self.refused_halted() {
            let steps = self.ws.cfg.jog_steps_mm.clone();
            self.jog.arm(&steps, false);
        }
    }

    /// A jog key; `typing` says that a text box has the keyboard. Gives whether the simulated head moved.
    pub fn jog_key(&mut self, key: crate::jogkeys::Key, typing: bool) -> bool {
        let halted = self.bench.halted();
        self.jog.press(key, typing, halted)
    }

    /// The row of the package typed, as text to copy.
    pub fn copy_package_text(&mut self) -> Option<String> {
        let text = self.ws.catalog.copy_package(self.copy_name.trim());
        if text.is_none() {
            self.log.warn(tr(Text::PkgNoRow, self.ui.lang).to_string());
        }
        text
    }

    /// Pastes the packages of the text box. A wrong text changes nothing and is told in the log. Gives whether it was taken.
    pub fn paste_packages(&mut self) -> bool {
        match self.ws.paste_packages(&self.paste_text, self.paste_replace) {
            Ok(names) => {
                self.log.info(format!(
                    "{} {}",
                    tr(Text::PkgPasted, self.ui.lang),
                    names.join(", ")
                ));
                self.paste_text.clear();
                self.replan_quiet();
                true
            }
            Err(e) => {
                self.log.error(e.localized(self.ui.lang));
                false
            }
        }
    }

    /// Reads the KiCad footprint typed, for the picture of its pads.
    pub fn load_footprint(&mut self) -> bool {
        let max = self.ws.cfg.max_file_bytes;
        let path = Path::new(self.footprint_path.trim());
        let read = std::fs::metadata(path)
            .map_err(|e| e.to_string())
            .and_then(|m| {
                if m.len() > max {
                    Err(format!("{} bytes, more than {max}", m.len()))
                } else {
                    std::fs::read(path).map_err(|e| e.to_string())
                }
            })
            .and_then(|bytes| {
                crate::kicadmod::parse_footprint_bytes(bytes)
                    .map_err(|e| e.localized(self.ui.lang).to_string())
            });
        match read {
            Ok(f) => {
                self.footprint = Some(f);
                true
            }
            Err(e) => {
                self.footprint = None;
                self.log.error(e);
                false
            }
        }
    }

    /// Reads the paste layer named in the arguments typed in the panel of `gerber-paste`, mirrored and moved as they say, for its picture. Nothing is written and nothing moves.
    pub fn load_paste_layer(&mut self, args: &str) -> bool {
        match self.read_paste_layer(args) {
            Ok(layer) => {
                self.paste_layer = Some(layer);
                true
            }
            Err(e) => {
                self.paste_layer = None;
                self.log.error(e);
                false
            }
        }
    }

    fn read_paste_layer(&self, args: &str) -> Result<crate::gerberpaste::GerberPaste, String> {
        let words = super::cmdpanel::split_args(args).map_err(|e| e.describe().to_string())?;
        let mut to = crate::pasteplan::Placement::default();
        let mut path = None;
        let mut rest = words.iter();
        while let Some(w) = rest.next() {
            match w.as_str() {
                "--mirror" => to.mirror = true,
                "--offset" => {
                    to.offset = rest
                        .next()
                        .and_then(|t| crate::pasteplan::parse_offset(t))
                        .ok_or("--offset needs X,Y in millimetres")?;
                }
                o if o.starts_with("--") => {
                    rest.next();
                }
                _ => path = path.or(Some(w)),
            }
        }
        let path = path.ok_or("gerber-paste needs the paste layer of a Gerber file")?;
        let text = super::workspace::read_file(Path::new(path), self.ws.cfg.max_file_bytes)?;
        let mut layer = crate::gerberpaste::parse(&text, self.ws.cfg.stencil_thickness_mm)
            .map_err(|e| e.localized(self.ui.lang).to_string())?;
        crate::pasteplan::place(&mut layer, &to);
        Ok(layer)
    }

    /// Takes the row of a package away.
    pub fn delete_package(&mut self, package: &str) -> bool {
        if self.ws.remove_package_row(package) {
            self.replan_quiet();
            true
        } else {
            false
        }
    }

    /// Uses the measured places typed for the fiducials: the parts of the panel are moved by the fit. A fit that is refused is told in the log and the parts stay where the panel
    /// puts them. Gives whether the fit was accepted.
    pub fn apply_fiducials(&mut self) -> bool {
        let marks: Vec<(String, f64, f64)> = self
            .ws
            .design_fiducials
            .iter()
            .zip(&self.fid_edit)
            .filter(|(_, e)| e.on)
            .map(|(d, e)| (d.0.clone(), e.x, e.y))
            .collect();
        if marks.is_empty() {
            return false;
        }
        self.set_marks(marks)
    }

    /// Takes the correction of the fiducials away.
    pub fn clear_fiducials(&mut self) {
        let _ = self.ws.set_measured(Vec::new());
        self.fid_edit = fid_buffer(&self.ws);
        self.changed();
    }

    fn set_marks(&mut self, marks: Vec<(String, f64, f64)>) -> bool {
        let result = self.ws.set_measured(marks);
        self.fid_edit = fid_buffer(&self.ws);
        self.changed();
        match result {
            Ok(()) => {
                if let Some(f) = &self.ws.fit {
                    self.log.info(format!(
                        "{}: {}, {} {:.3} mm, {} {:.3} mm, {} {:.3}",
                        tr(Text::FitSummary, self.ui.lang),
                        f.mode.title(self.ui.lang),
                        tr(Text::ResidualRms, self.ui.lang),
                        f.rms,
                        tr(Text::ResidualMax, self.ui.lang),
                        f.max,
                        tr(Text::FitTurn, self.ui.lang),
                        f.transform.rotation_deg()
                    ));
                }
                for w in self.ws.fit_warnings.clone() {
                    self.log.warn(w);
                }
                true
            }
            Err(e) => {
                self.log.error(e);
                for w in self.ws.fit_warnings.clone() {
                    self.log.warn(w);
                }
                false
            }
        }
    }

    /// Reads the measured places of the fiducials from a file and uses them.
    pub fn load_marks_path(&mut self, path: &Path) -> bool {
        let lang = self.ui.lang;
        let text = match super::workspace::read_file(path, self.ws.cfg.max_file_bytes) {
            Ok(text) => text,
            Err(e) => {
                self.log.error(e);
                return false;
            }
        };
        match fiducial::parse_measured(&text) {
            Ok(marks) => self.set_marks(marks),
            Err(e) => {
                self.log.error(e.localized(lang));
                false
            }
        }
    }

    /// Opens the file picker for a purpose, in the folder it was last in.
    pub fn open_browser(&mut self, purpose: Purpose) {
        let last = (!self.ui.browse_dir.is_empty()).then(|| PathBuf::from(&self.ui.browse_dir));
        let dir = browse::start_dir(last.as_deref());
        self.browser = Some(Browser::new(purpose, dir));
    }

    /// Closes the file picker and remembers the folder it was in.
    pub fn close_browser(&mut self) {
        if let Some(b) = self.browser.take() {
            self.ui.browse_dir = b.dir.display().to_string();
        }
    }

    /// A file was chosen in the picker. Files are loaded and the picker stays open for the next one; the file of measured marks closes it when it was read.
    pub fn browser_pick(&mut self, path: PathBuf) {
        let Some(purpose) = self.browser.as_ref().map(|b| b.purpose) else {
            return;
        };
        match purpose {
            Purpose::Files => {
                self.load_paths(std::slice::from_ref(&path));
            }
            Purpose::Fiducials => {
                if self.load_marks_path(&path) {
                    self.close_browser();
                }
            }
            Purpose::Folder => {}
        }
    }

    /// The folder being looked at is the output folder.
    pub fn browser_use_folder(&mut self) {
        if let Some(b) = &self.browser {
            if b.purpose == Purpose::Folder {
                self.ui.out_dir = b.dir.display().to_string();
            }
        }
        self.close_browser();
    }

    /// Sets the nozzles and the speed of the machine and plans again.
    pub fn set_machine(&mut self, nozzles: usize, speed_mm_s: f64) {
        self.ws.set_nozzles(nozzles);
        self.ws.set_speed(speed_mm_s);
        self.changed();
    }

    /// Sets the slack of the axes of the simulated machine and the way it is dealt with, keeping them in the ranges of the settings, and plans again.
    pub fn set_backlash(&mut self, x_mm: f64, y_mm: f64, mode: crate::motion::BacklashMode) {
        let keep = |v: f64, old: f64| {
            if v.is_finite() {
                v.clamp(0.0, 2.0)
            } else {
                old
            }
        };
        self.ws.cfg.backlash_x_mm = keep(x_mm, self.ws.cfg.backlash_x_mm);
        self.ws.cfg.backlash_y_mm = keep(y_mm, self.ws.cfg.backlash_y_mm);
        self.ws.cfg.backlash_mode = mode;
        self.changed();
    }

    /// Sets the runout of the nozzle tip (0 to 5 mm, and a direction from -180 to 180 degrees) and plans again.
    pub fn set_runout(&mut self, mm: f64, deg: f64) {
        if mm.is_finite() {
            self.ws.cfg.nozzle_runout_mm = mm.clamp(0.0, 5.0);
        }
        if deg.is_finite() {
            self.ws.cfg.nozzle_runout_deg = deg.clamp(-180.0, 180.0);
        }
        self.changed();
    }

    /// Sets the spare of the list of parts to buy (per cent from 0 to 100, parts from 0 to 1000) and the number of boards (1 to 100000).
    pub fn set_spare(&mut self, percent: f64, least: usize, boards: usize) {
        if percent.is_finite() {
            self.ws.cfg.order_spare_percent = percent.clamp(0.0, 100.0);
        }
        self.ws.cfg.order_spare_min = least.min(1000);
        self.tools.boards = boards.clamp(1, 100_000);
    }

    /// Takes what came of the tool, the command of the queue and the call to the server that run on their own threads (to be called every frame); gives whether one is still
    /// under way.
    pub fn poll_background(&mut self) -> bool {
        let tool = self.poll_tool();
        let queue = self.poll_queue_job();
        let server = self.server.poll();
        tool || queue || server
    }

    /// Whether a tool is running on its own thread.
    pub fn tool_running(&self) -> bool {
        self.tool_job.is_some()
    }

    /// For when the window closes: a script on the machine of the server that is still running is told to stop, and is waited for up to `wait` so that it can ask the server to
    /// cancel its job. The other threads end with the program; a command of the queue goes on by itself to its end, as it is a program of its own. Gives false when the script
    /// did not end in time.
    pub fn shutdown(&mut self, wait: Duration) -> bool {
        let Some((Tool::ServerMachine, done)) = &self.tool_job else {
            return true;
        };
        self.tools.cancel.store(true, Ordering::SeqCst);
        let ended = !matches!(done.recv_timeout(wait), Err(RecvTimeoutError::Timeout));
        if ended {
            self.tool_job = None;
        }
        ended
    }

    /// Runs the open tool on a thread of its own, on a copy of what was loaded and typed; `poll_background` takes the result. One tool runs at a time. The script of the machine
    /// of the server is refused while the nodes are stopped or held. The tools of the camera, which fit a few typed points and have a panel of their own, run at once. Gives
    /// whether a tool was started or run.
    pub fn tools_start(&mut self) -> bool {
        let tool = self.tools.tool;
        if runs_at_once(tool) {
            self.tools_run();
            return true;
        }
        if self.tool_job.is_some() {
            return false;
        }
        if tool == Tool::ServerMachine && self.refused_halted() {
            self.tools.clear_result();
            self.tools.error = tr(Text::JobHeld, self.ui.lang).to_string();
            return false;
        }
        self.take_job_state();
        self.tools.clear_result();
        self.tools.cancel = Default::default();
        let (mut tools, ws, lang) = (self.tools.clone(), self.ws.clone(), self.ui.lang);
        let done = background(move || {
            tools.run(&ws, lang);
            tools
        });
        self.tool_job = Some((tool, done));
        true
    }

    /// Reads the file typed in the first (or the second) box and runs the tool, as `tools_start` does.
    pub fn tools_start_file(&mut self, second: bool) {
        // the tools of the camera run at once, so a tool under way does not hold them
        if self.tool_job.is_some() && !runs_at_once(self.tools.tool) {
            return;
        }
        let read = if second {
            self.tools.read_second_file()
        } else {
            self.tools.read_file()
        };
        if read {
            self.tools_start();
        } else if !self.tools.error.is_empty() {
            self.log.error(self.tools.error.clone());
        }
    }

    fn poll_tool(&mut self) -> bool {
        let Some((tool, done)) = &self.tool_job else {
            return false;
        };
        let tool = *tool;
        let result = match done.try_recv() {
            Err(TryRecvError::Empty) => return true,
            result => result.ok(),
        };
        self.tool_job = None;
        // what one tool found is not shown under another
        if self.tools.tool != tool {
            return false;
        }
        match result {
            Some(ran) => {
                self.tools.info = ran.info;
                self.tools.output = ran.output;
                self.tools.error = ran.error;
                self.tools.notice = ran.notice;
                self.tools.made_by = ran.made_by;
                if self.tools.stale {
                    self.tools.mark_old(self.ui.lang);
                }
            }
            None => self.tools.error = tr(Text::CmdStopped, self.ui.lang).to_string(),
        }
        if !self.tools.error.is_empty() {
            self.log.error(self.tools.error.clone());
        }
        false
    }

    /// Runs the open tool on what was loaded and typed, and waits for it.
    pub fn tools_run(&mut self) {
        let lang = self.ui.lang;
        self.take_job_state();
        // the flag of a tool that is still running on its thread is kept, so that a stop still reaches it
        if self.tool_job.is_none() {
            self.tools.cancel = Default::default();
        }
        self.tools.run(&self.ws, lang);
        if !self.tools.error.is_empty() {
            self.log.error(self.tools.error.clone());
        }
    }

    fn take_job_state(&mut self) {
        // the depletion of the feeders takes the state of the job that is under way when no state is given
        if matches!(self.tools.tool, Tool::FeederDeplete | Tool::AsideSheet) {
            self.tools.job_state = self
                .session
                .job()
                .map(|j| j.save_state())
                .unwrap_or_default();
        }
    }

    /// Reads the text of the open tool from the file typed in its box.
    pub fn tools_read_file(&mut self) {
        if !self.tools.read_file() {
            if !self.tools.error.is_empty() {
                self.log.error(self.tools.error.clone());
            }
            return;
        }
        self.tools_run();
    }

    /// Reads the second text of the open tool from the file typed in its box.
    pub fn tools_read_second_file(&mut self) {
        if !self.tools.read_second_file() {
            if !self.tools.error.is_empty() {
                self.log.error(self.tools.error.clone());
            }
            return;
        }
        self.tools_run();
    }

    /// Puts what the open tool fits (the camera or the runout) in the configuration and plans again.
    pub fn tools_apply(&mut self) {
        let lang = self.ui.lang;
        if self.tools.apply(&mut self.ws.cfg, lang) {
            self.tools.notice = tr(Text::ToolApplied, lang).to_string();
            self.log.info(self.tools.notice.clone());
            self.changed();
        } else if !self.tools.error.is_empty() {
            self.log.error(self.tools.error.clone());
        }
    }

    /// Puts what the Queue tool said last in the log.
    fn queue_logged(&mut self) {
        let (notice, error) = (
            self.tools.queue.notice.clone(),
            self.tools.queue.error.clone(),
        );
        if !notice.is_empty() {
            self.log.info(notice);
        }
        if !error.is_empty() {
            self.log.error(error);
        }
    }

    /// Reads the queue file of the Queue tool again.
    pub fn queue_refresh(&mut self) {
        let lang = self.ui.lang;
        self.tools.queue.error.clear();
        self.tools.queue.refresh(lang);
        if let Ok(text) = std::fs::read_to_string(self.tools.queue.file.trim()) {
            self.tools.queue_text = text;
        }
        self.queue_logged();
    }

    /// Adds the job of the form of the Queue tool to the queue.
    pub fn queue_add(&mut self) {
        let (lang, relative) = (self.ui.lang, self.ws.cfg.queue_relative_paths);
        self.tools.queue.add(relative, lang);
        self.queue_logged();
    }

    /// Plans the jobs of the queue that are still to be made and says which could be run now.
    pub fn queue_check(&mut self) {
        let lang = self.ui.lang;
        self.tools.queue.check(lang);
        self.queue_logged();
    }

    /// Records that the plan of the selected job, as it is now, was looked at and may be run.
    pub fn queue_confirm(&mut self) {
        let lang = self.ui.lang;
        self.tools.queue.confirm(lang);
        self.queue_logged();
    }

    /// Skips, resets, revokes the confirmation of or takes out the selected job of the queue.
    pub fn queue_edit(&mut self, action: &str) {
        let lang = self.ui.lang;
        self.tools.queue.edit(action, lang);
        self.queue_logged();
    }

    /// Whether a command of the Queue tool is running on its own thread.
    pub fn queue_busy(&self) -> bool {
        self.queue_job.is_some()
    }

    /// `queue_add` on a thread of its own.
    pub fn queue_start_add(&mut self) {
        let (lang, relative) = (self.ui.lang, self.ws.cfg.queue_relative_paths);
        self.queue_start(true, true, move |q| q.add(relative, lang));
    }

    /// `queue_check` on a thread of its own.
    pub fn queue_start_check(&mut self) {
        let lang = self.ui.lang;
        self.queue_start(false, false, move |q| {
            q.check(lang);
            true
        });
    }

    /// `queue_confirm` on a thread of its own.
    pub fn queue_start_confirm(&mut self) {
        let lang = self.ui.lang;
        self.queue_start(true, false, move |q| q.confirm(lang));
    }

    /// `queue_edit` on a thread of its own.
    pub fn queue_start_edit(&mut self, action: &str) {
        let (lang, action) = (self.ui.lang, action.to_string());
        self.queue_start(true, false, move |q| q.edit(&action, lang));
    }

    fn queue_start(
        &mut self,
        changes: bool,
        adds: bool,
        command: impl FnOnce(&mut QueueTab) -> bool + Send + 'static,
    ) {
        if self.queue_job.is_some() {
            return;
        }
        let mut tab = self.tools.queue.clone();
        self.tools.queue.cancel_run();
        self.tools.queue.error.clear();
        self.tools.queue.notice = tr(Text::CmdRunning, self.ui.lang).to_string();
        let (file, selected, name) = (tab.file.clone(), tab.selected.clone(), tab.name.clone());
        let done = background(move || {
            let ok = command(&mut tab);
            (tab, ok)
        });
        self.queue_job = Some(QueueJob {
            changes,
            adds,
            file,
            selected,
            name,
            done,
        });
    }

    /// Takes into the Queue tool what a command said; what the person typed meanwhile stays.
    fn poll_queue_job(&mut self) -> bool {
        let Some(job) = &self.queue_job else {
            return false;
        };
        let result = match job.done.try_recv() {
            Err(TryRecvError::Empty) => return true,
            result => result.ok(),
        };
        let Some(job) = self.queue_job.take() else {
            return false;
        };
        let lang = self.ui.lang;
        let queue = &mut self.tools.queue;
        let Some((after, ok)) = result else {
            queue.notice.clear();
            queue.error = tr(Text::CmdStopped, lang).to_string();
            self.queue_logged();
            return false;
        };
        queue.output = after.output;
        queue.notice = after.notice;
        queue.error = after.error;
        if job.changes {
            if queue.file != job.file {
                queue.refresh(lang);
            } else {
                queue.rows = after.rows;
                if queue.selected == job.selected {
                    queue.selected = after.selected;
                }
            }
            if job.adds && ok && queue.name == job.name {
                queue.name.clear();
            }
        }
        self.queue_logged();
        false
    }

    /// The press of the Run button of the Queue tool (the first press asks, unless `queue_gui_ask_run` is off). Nothing is run while another command of the queue is under way.
    pub fn queue_run(&mut self) {
        if self.queue_busy() {
            self.tools.queue.error = tr(Text::CmdRunning, self.ui.lang).to_string();
            return;
        }
        if self.refused_halted() {
            self.tools.queue.cancel_run();
            self.tools.queue.error = tr(Text::JobHeld, self.ui.lang).to_string();
            return;
        }
        let (lang, ask) = (self.ui.lang, self.ws.cfg.queue_gui_ask_run);
        self.tools.queue.press_run(ask, lang);
        self.queue_logged();
    }

    /// Stops the run of the queue.
    pub fn queue_stop(&mut self) {
        let lang = self.ui.lang;
        self.tools.queue.stop(lang);
        self.queue_logged();
    }

    /// Looks whether the run of the queue ended (to be called every frame); gives whether it is still going on.
    pub fn queue_poll(&mut self) -> bool {
        if !self.tools.queue.running() {
            return false;
        }
        let lang = self.ui.lang;
        let running = self.tools.queue.poll(lang);
        if !running {
            self.queue_logged();
        }
        running
    }

    /// Writes the result of the open tool to the output folder.
    pub fn tools_save(&mut self) {
        let lang = self.ui.lang;
        let dir = self.ui.out_dir.clone();
        match self.tools.save(&dir, lang) {
            Some(path) => {
                self.tools.notice = format!("{} {path}", tr(Text::ToolSaved, lang));
                self.log.info(self.tools.notice.clone());
            }
            None => {
                if !self.tools.error.is_empty() {
                    self.log.error(self.tools.error.clone());
                }
            }
        }
    }

    pub fn set_side(&mut self, side: crate::parts::Side) {
        self.ws.set_side(side);
        self.changed();
    }

    pub fn set_board(&mut self, width_mm: Option<f64>, origin_x_mm: f64) {
        self.ws.set_board(width_mm, origin_x_mm);
        self.changed();
    }

    pub fn set_order(&mut self, order: crate::config::OrderStrategy) {
        self.ws.set_order(order);
        self.changed();
    }

    /// Writes the plan, the report and the load sheet (when there are slots) to the output folder. Gives the folder, or what went wrong. An output never goes over a file that was loaded.
    /// A plan with errors is not saved: the errors are listed in the log and nothing is written.
    pub fn save_outputs(&mut self) -> Result<String, String> {
        let Some(p) = &self.planned else {
            return Err(tr(Text::NoPlan, self.ui.lang).to_string());
        };
        let errors: Vec<String> = self
            .problems
            .iter()
            .filter(|p| p.severity == Severity::Error)
            .map(|p| match &p.source {
                Source::Part(name) | Source::Feeder(name) | Source::Setting(name) => {
                    format!("{name}: {}", p.line(self.ui.lang))
                }
                Source::Board => p.line(self.ui.lang),
            })
            .collect();
        if !errors.is_empty() {
            let count = errors.len().to_string();
            for line in errors {
                self.log.warn(line);
            }
            return Err(crate::msg8::say(
                self.ui.lang,
                &[
                    "the plan has {n} errors: nothing was saved; solve them and save again",
                    "el plan tiene {n} errores: no se ha guardado nada; resuélvalos y vuelva a guardar",
                    "der Plan hat {n} Fehler: nichts wurde gespeichert; beheben Sie sie und speichern Sie erneut",
                    "le plan contient {n} erreurs : rien n'a été enregistré ; corrigez-les puis enregistrez à nouveau",
                    "il piano ha {n} errori: non è stato salvato nulla; risolvili e salva di nuovo",
                    "計画に {n} 件のエラーがあるため、何も保存していません。解決してからもう一度保存してください",
                    "计划有 {n} 个错误：未保存任何内容；请解决后重新保存",
                    "o plano tem {n} erros: nada foi guardado; resolva-os e guarde outra vez",
                ],
                &[("n", count)],
            ));
        }
        let dir = if self.ui.out_dir.trim().is_empty() {
            PathBuf::from(".")
        } else {
            PathBuf::from(self.ui.out_dir.trim())
        };
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let mut files: Vec<(&str, String)> = vec![
            ("plan.json", p.plan.to_json()),
            (
                "report.txt",
                export::report(&p.plan, &p.picks, &p.undefined),
            ),
        ];
        if let Some(sheet) = self.ws.load_sheet() {
            files.push(("load_sheet.csv", sheet.to_csv()));
            files.push(("load_sheet_feeders.csv", sheet.to_feeders_csv()));
        }
        let edited = self.ws.edited_files();
        files.extend(edited.iter().map(|(n, t)| (*n, t.clone())));
        for (name, _) in &files {
            let target = dir.join(name);
            if self.is_input(&target) {
                return Err(format!(
                    "{name}: the output file is also an input; choose another folder"
                ));
            }
        }
        // a file that is there and cannot be read cannot be compared or kept: nothing at all is written, so that the plan and its sheets never come from two saves
        let unreadable: Vec<&str> = files
            .iter()
            .map(|(name, _)| *name)
            .filter(|name| {
                std::fs::read(dir.join(name))
                    .is_err_and(|e| e.kind() != std::io::ErrorKind::NotFound)
            })
            .collect();
        if !unreadable.is_empty() {
            let said = outside::unreadable(&unreadable.join(", "), self.ui.lang);
            self.log.warn(said.clone());
            return Err(said);
        }
        // a file that was written before and that another program saved since is not written over without a second save
        let changed: Vec<&str> = files
            .iter()
            .map(|(name, _)| *name)
            .filter(|name| self.seen.changed(&dir.join(name)))
            .collect();
        if !changed.is_empty() {
            for name in &changed {
                self.seen.remember(&dir.join(name));
            }
            let said = outside::refusal(&changed.join(", "), self.ui.lang);
            self.log.warn(said.clone());
            return Err(said);
        }
        // a file that this window did not write (an older plan, one of another program) is copied aside before it is replaced
        for (name, text) in &files {
            let target = dir.join(name);
            if self.seen.knows(&target)
                || std::fs::read(&target).map_or(true, |b| b == text.as_bytes())
            {
                continue;
            }
            let copy = (1..1000)
                .map(|n| match n {
                    1 => dir.join(format!("{name}.bak")),
                    _ => dir.join(format!("{name}.{n}.bak")),
                })
                .find(|c| !c.exists())
                .ok_or_else(|| format!("{name}: too many copies in the folder"))?;
            std::fs::copy(&target, &copy).map_err(|e| format!("{name}: {e}"))?;
            self.log.info(crate::msg8::say(
                self.ui.lang,
                &[
                    "the {name} that was there is kept as {copy}",
                    "el {name} que había se conserva como {copy}",
                    "die vorhandene Datei {name} bleibt als {copy} erhalten",
                    "le fichier {name} présent est conservé sous {copy}",
                    "il file {name} che c'era è conservato come {copy}",
                    "既存の {name} は {copy} として残しました",
                    "原有的 {name} 已保留为 {copy}",
                    "o {name} que existia fica guardado como {copy}",
                ],
                &[
                    ("name", name.to_string()),
                    (
                        "copy",
                        copy.file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned(),
                    ),
                ],
            ));
        }
        // every file is written beside first and only then are they all put in place
        // one that is not put in place takes its side file away when it is dropped
        let mut staged = Vec::with_capacity(files.len());
        for (name, text) in &files {
            let new = crate::safewrite::stage(dir.join(name), text.as_bytes())
                .map_err(|e| format!("{name}: {e}"))?;
            staged.push((*name, new));
        }
        for (name, new) in staged {
            new.commit().map_err(|e| format!("{name}: {e}"))?;
            self.seen.remember(&dir.join(name));
        }
        self.saved_edits = self.ws.edited_files();
        self.log.info(format!(
            "{}: {}",
            tr(Text::Saved, self.ui.lang),
            dir.display()
        ));
        Ok(dir.display().to_string())
    }

    /// Keeps the values of the forms of the tools (the tolerances, the distance of the near parts, the plans, the runs and the steps) in the configuration file that was loaded last: only
    /// their lines change. The result, or what went wrong, is in the notice or the error of the Tools tab and in the log.
    pub fn keep_tool_values(&mut self) {
        let lang = self.ui.lang;
        self.tools.notice.clear();
        self.tools.error.clear();
        let Some(path) = self.config_path.clone() else {
            self.tools.error = tr(Text::NoConfigToKeep, lang).to_string();
            return;
        };
        let values = self.tools.values();
        match toolvalues::keep(&path, &values) {
            Ok(()) => {
                values.apply(&mut self.ws.cfg);
                let line = format!("{} {}", tr(Text::ValuesKept, lang), path.display());
                self.log.info(line.clone());
                self.tools.notice = line;
            }
            Err(e) => self.tools.error = e.localized(lang),
        }
    }

    /// Does what the server panel asked (what asks the server something runs on its own thread). When the settings were applied they are in the configuration, and they are kept in the file of settings that was loaded (never the token); with no
    /// file loaded they are only in the configuration of this session.
    pub fn server_action(&mut self, action: ServerAction) {
        let lang = self.ui.lang;
        let key_before = self.ws.cfg.server_station_key.clone();
        let Some(applied) = self.server.start(action, &mut self.ws.cfg) else {
            return;
        };
        if let Some(said) =
            super::serverui::station_key_notice(&key_before, &self.ws.cfg.server_station_key, lang)
        {
            self.log.warn(said);
        }
        let Some(path) = self.config_path.clone() else {
            self.log.info(tr(Text::NoConfigToKeep, lang));
            return;
        };
        match toolvalues::keep_lines(&path, &applied.lines) {
            Ok(()) => self
                .log
                .info(format!("{} {}", tr(Text::ValuesKept, lang), path.display())),
            Err(e) => self.log.error(e),
        }
    }

    fn is_input(&self, target: &Path) -> bool {
        let Ok(t) = target.canonicalize() else {
            return false;
        };
        self.paths
            .iter()
            .any(|p| p.canonicalize().is_ok_and(|c| c == t))
    }
}
