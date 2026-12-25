// =============================================================================
// EH3D-PHOENIX-PNP - src/gui/nodeview.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// EH3D-PHOENIX-PNP - what the panels of the slots and of the nodes show, without the window.
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D). GPL-3.0-or-later.
//! The panel of the slots draws the banks of feeders (a square for each slot, coloured by its state) and the panel of the nodes says whether the head and the feeder node answer and whether the
//! machine may move. Both read from one bench: a head node and a feeder node that are made up (`nodesim`), the link to them with its hold (`nodelink`) and the table of the banks
//! (`slotbank`). Nothing here talks to a real node: the panels say so. The bench has what a person needs to see the rules at work: lower a nozzle, cut the link, jam a feeder, and
//! acknowledge. All of it is tried without a screen; `window` only draws what these functions give.
//!
//! Each node is asked on a thread of its own, so a node that is slow to answer never holds the thread that draws, and a slow head does not delay the stop of the feeder node. The calls here
//! only hand the work over and come back at once; `poll` takes the answers that have arrived and `settle` waits for them (for the tests). A stop is marked on its handle at the press, before
//! any thread is asked anything, and every question, order and confirmation of a node sends a marked stop first.

use super::texts::Text;
use crate::config::MachineConfig;
use crate::nodelink::{one_lost_question_is_enough, Feeders, Head, Hold, LinkError, StopHandle};
use crate::nodesim::{Injection, SimFeeders, SimHead};
use crate::slotbank::{Bank, Geometry, Layout, Seen, State};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::time::{Duration, Instant};

/// The table the panel of the slots starts with.
pub const EXAMPLE_TABLE: &str = include_str!("../../examples/slot_bank.csv");

/// How a node answers, for a light.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Light {
    /// Nobody has asked yet.
    Unknown,
    /// It answers.
    Answers,
    /// It does not answer.
    Silent,
    /// The guard holds it until a person acknowledges.
    Held,
    /// It refuses the token.
    Denied,
}

impl Light {
    pub const ALL: [Light; 5] = [
        Light::Unknown,
        Light::Answers,
        Light::Silent,
        Light::Held,
        Light::Denied,
    ];

    /// The word that says it.
    pub fn text(self) -> Text {
        match self {
            Light::Unknown => Text::NodeLinkUnknown,
            Light::Answers => Text::NodeLinkOk,
            Light::Silent => Text::NodeLinkSilent,
            Light::Held => Text::NodeLinkHeld,
            Light::Denied => Text::NodeLinkDenied,
        }
    }
}

/// The light of a node from how the last question ended and whether the guard holds it. A hold wins over the answer: a node that answers but is held is held.
pub fn light_of<T>(last: Option<&Result<T, LinkError>>, held: Option<Hold>) -> Light {
    if held.is_some() {
        return Light::Held;
    }
    match last {
        None => Light::Unknown,
        Some(Ok(_)) => Light::Answers,
        Some(Err(LinkError::Unauthorized)) => Light::Denied,
        Some(Err(LinkError::Silent)) => Light::Silent,
        // a refusal or an answer that cannot be read is an answer of a node that is there
        Some(Err(_)) => Light::Answers,
    }
}

/// A slot as the panel draws it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cell {
    /// The slot, counted from 1.
    pub slot: u32,
    pub state: State,
    /// The feeder that stands there, and whether this is the first slot of it.
    pub id: Option<String>,
    pub first: bool,
}

/// The word of a state.
pub fn state_text(state: State) -> Text {
    match state {
        State::Free => Text::SlotFree,
        State::Occupied => Text::SlotOccupied,
        State::Depleted => Text::SlotDepleted,
        State::Jammed => Text::SlotJammed,
    }
}

/// The word of a bank.
pub fn bank_text(bank: Bank) -> Text {
    match bank {
        Bank::Left => Text::SlotBankLeft,
        Bank::Right => Text::SlotBankRight,
    }
}

/// How often a stop that has not arrived is sent again by itself, in seconds.
pub const STOP_RETRY_S: f64 = 0.5;

/// Where the general stop stands. A node is only said to be stopped when it has answered the stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopState {
    /// No stop is outstanding and nobody waits for a confirmation.
    Idle,
    /// A stop was asked for and these nodes have not answered it.
    NotArrived { head: bool, feeders: bool },
    /// Both nodes answered the stop and are held until a person confirms.
    Held,
}

/// The longest `settle` waits for the nodes.
const SETTLE_LIMIT: Duration = Duration::from_secs(30);

/// What the thread of a node is asked to do.
#[derive(Debug, Clone, Copy)]
enum Work {
    /// Read the state of the node (a stop that is marked goes out first).
    Ask,
    /// A person confirmed the holds; `asked` is how many stops had been asked of this node at the press.
    Acknowledge { asked: u32 },
    /// A person looked at a feeder whose cause is gone.
    AckFeeder(u8),
    /// A person confirmed one feeder that is in its safe state; `asked` is how many stops had been asked of the node at the press.
    ConfirmFeeder { slot: u8, asked: u32 },
}

/// What the thread of a node says after each piece of work.
#[derive(Debug)]
struct Report {
    light: Light,
    held: bool,
    watch_ms: Option<u32>,
    /// The head only: every nozzle raised and the head not safe.
    clear: bool,
    /// The feeder node only: what it sees at each position of the chain.
    seen: Option<Vec<(u8, Seen)>>,
    /// Why the node did not take the acknowledgement of a person.
    refused: Option<LinkError>,
    /// The head only: how soon it is to be read again without anybody asking, while it is held.
    read_every: Option<Duration>,
    /// The feeder node only: the positions whose feeder is in its safe state.
    safe_slots: Vec<u8>,
    /// The feeder node only: the confirmation of one feeder that is over, and why it was not taken.
    confirmed: Option<(u8, Option<LinkError>)>,
}

/// The side of a node that the window keeps: the way to its thread, what it said last and the stop that may be asked of it at any moment.
struct Port {
    work: Sender<Work>,
    reports: Receiver<Report>,
    /// The pieces of work handed over and not answered yet.
    waiting: u32,
    stop: StopHandle,
    held: bool,
    watch_ms: Option<u32>,
    /// When a stop that had not arrived was last sent again.
    last_retry: Option<f64>,
}

impl Port {
    /// Starts the thread of a node. It ends when the port is dropped; a node that is slow at that moment is not waited for.
    fn start(stop: StopHandle, mut node: impl FnMut(Work) -> Report + Send + 'static) -> Port {
        let (work, todo) = mpsc::channel::<Work>();
        let (answer, reports) = mpsc::channel::<Report>();
        std::thread::spawn(move || {
            let mut every: Option<Duration> = None;
            loop {
                // a node that asks to be read again is read when nothing else comes in that time; nobody waits for that answer
                let next = match every {
                    None => todo.recv().map(|w| (w, true)).ok(),
                    Some(t) => match todo.recv_timeout(t) {
                        Ok(w) => Some((w, true)),
                        Err(mpsc::RecvTimeoutError::Timeout) => Some((Work::Ask, false)),
                        Err(mpsc::RecvTimeoutError::Disconnected) => None,
                    },
                };
                let Some((work, asked)) = next else {
                    break;
                };
                let report = node(work);
                every = report.read_every;
                if asked && answer.send(report).is_err() {
                    break;
                }
            }
        });
        Port {
            work,
            reports,
            waiting: 0,
            stop,
            held: false,
            watch_ms: None,
            last_retry: None,
        }
    }

    fn send(&mut self, work: Work) {
        if self.work.send(work).is_ok() {
            self.waiting = self.waiting.saturating_add(1);
        }
    }

    /// The next answer that has arrived, waiting for it up to `wait` when one is due. A thread that is gone leaves the node held.
    fn next(&mut self, wait: Duration) -> Option<Report> {
        let got = if wait.is_zero() || self.waiting == 0 {
            self.reports.try_recv()
        } else {
            self.reports.recv_timeout(wait).map_err(|e| match e {
                mpsc::RecvTimeoutError::Timeout => TryRecvError::Empty,
                mpsc::RecvTimeoutError::Disconnected => TryRecvError::Disconnected,
            })
        };
        match got {
            Ok(r) => {
                self.waiting = self.waiting.saturating_sub(1);
                self.held = r.held;
                self.watch_ms = r.watch_ms;
                Some(r)
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.waiting = 0;
                self.held = true;
                None
            }
        }
    }

    /// Sends the stop that has not arrived again when it is due and the node is not busy with something else.
    fn retry(&mut self, now_s: f64) {
        if !self.stop.is_requested() {
            self.last_retry = None;
        } else if self.waiting == 0 && self.last_retry.is_none_or(|t| now_s - t >= STOP_RETRY_S) {
            self.last_retry = Some(now_s);
            self.send(Work::Ask);
        }
    }
}

/// The work of the thread of the head.
fn head_worker(mut head: Head<SimHead>, stop: StopHandle) -> impl FnMut(Work) -> Report + Send {
    move |work| {
        let mut refused = None;
        match work {
            Work::Acknowledge { asked } if stop.asked() == asked => {
                // a hold that stays is told by the light; what the node or the link said is told as it is
                refused = head
                    .acknowledge_node()
                    .err()
                    .filter(|e| !matches!(e, LinkError::Held(_)));
            }
            Work::Ask
            | Work::Acknowledge { .. }
            | Work::AckFeeder(_)
            | Work::ConfirmFeeder { .. } => {}
        }
        let result = head.refresh().map(|_| ());
        let held = head.guard().held();
        Report {
            light: light_of(Some(&result), held),
            held: held.is_some(),
            watch_ms: head.watch_ms(),
            clear: held.is_none() && head.last().is_some_and(|s| s.xy_clear && !s.safe),
            seen: None,
            refused,
            read_every: head.held_read_every(),
            safe_slots: Vec::new(),
            confirmed: None,
        }
    }
}

/// The work of the thread of the feeder node.
fn feeders_worker(
    mut feeders: Feeders<SimFeeders>,
    stop: StopHandle,
) -> impl FnMut(Work) -> Report + Send {
    move |work| {
        let mut refused = None;
        let mut confirmed = None;
        match work {
            // only a node that the program holds is acknowledged: a safe state that no panel has shown is not cleared unseen
            Work::Acknowledge { asked }
                if stop.asked() == asked && feeders.guard().held().is_some() =>
            {
                refused = feeders
                    .acknowledge_node()
                    .err()
                    .filter(|e| !matches!(e, LinkError::Held(_)));
            }
            Work::AckFeeder(slot) => {
                let _ = feeders.ack(slot);
            }
            // one position for each press, and only while nothing holds the node and no stop was asked for since the press
            Work::ConfirmFeeder { slot, asked } => {
                let take = stop.asked() == asked && feeders.guard().held().is_none();
                let why = if take { feeders.ack(slot).err() } else { None };
                confirmed = Some((slot, why));
            }
            Work::Ask | Work::Acknowledge { .. } => {}
        }
        let chain = feeders.refresh().map(|c| c.seen());
        let held = feeders.guard().held();
        let safe_slots = feeders.last().map_or_else(Vec::new, |c| {
            c.feeders
                .iter()
                .filter(|f| f.online && f.state == "safe")
                .map(|f| f.slot)
                .collect()
        });
        Report {
            light: light_of(Some(&chain), held),
            held: held.is_some(),
            watch_ms: feeders.watch_ms(),
            clear: false,
            seen: chain.ok(),
            refused,
            read_every: None,
            safe_slots,
            confirmed,
        }
    }
}

/// The head, the feeder node and the banks, all made up.
pub struct Bench {
    head_sim: SimHead,
    feed_sim: SimFeeders,
    head: Port,
    feeders: Port,
    /// A general stop was asked for and nobody has confirmed it.
    stop_asked: bool,
    /// What the head said in its last answer about moving.
    head_clear: bool,
    /// A person confirmed and the nodes have not answered yet: the stops asked of each node at the press.
    confirming: Option<(u32, u32)>,
    /// The slots that changed state since `settle` last told it.
    changed_slots: usize,
    pub layout: Layout,
    pub head_light: Light,
    pub feeders_light: Light,
    /// What the head said the last time it was asked: may the machine move in X and Y. Never while a stop was asked for and not confirmed.
    pub xy_clear: bool,
    /// Why the table was not loaded, when it was not.
    pub message: Option<String>,
    /// Why the head did not take the last acknowledgement; none once it is let go or a person acknowledges again.
    pub head_refused: Option<LinkError>,
    /// The same for the feeder node.
    pub feeders_refused: Option<LinkError>,
    /// The positions whose feeder said it is in its safe state the last time the feeder node was read.
    pub safe_feeders: Vec<u8>,
    /// The feeder whose confirmation is on its way.
    pub feeder_confirming: Option<u8>,
    /// The feeder whose last confirmation was not taken, and why.
    pub feeder_refused: Option<(u8, LinkError)>,
    /// The nozzle that is lowered (simulation), or the link that is cut.
    pub nozzle_down: bool,
    pub head_cut: bool,
    pub feeder_jammed: bool,
    /// The file the table of the banks was read from and the revision it had then; none for the example.
    pub source: Option<Source>,
    /// Whether the table on show was changed since it was read or saved.
    pub dirty: bool,
    /// The seconds one question to a node may take (`node_timeout_s`).
    timeout_s: f64,
}

/// The file a table of the banks was read from and its revision.
#[derive(Debug, Clone, PartialEq)]
pub struct Source {
    pub path: std::path::PathBuf,
    pub revision: String,
}

impl std::fmt::Debug for Bench {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Bench")
            .field("head_light", &self.head_light)
            .field("feeders_light", &self.feeders_light)
            .field("xy_clear", &self.xy_clear)
            .field("feeders", &self.layout.entries().len())
            .finish()
    }
}

impl Bench {
    /// A bench with the example table. The sizes of the slots, and how many unanswered questions hold a node, are the settings.
    pub fn new(cfg: &MachineConfig) -> Bench {
        let head_sim = SimHead::new(2, "bench");
        head_sim.follow_wall_clock();
        let feed_sim = SimFeeders::new(8, Some(500), "bench");
        let layout = Layout::from_csv(EXAMPLE_TABLE, Geometry::from_config(cfg))
            .unwrap_or_else(|_| Layout::new(Geometry::from_config(cfg)));
        let (head_stop, feeders_stop) = (StopHandle::new(), StopHandle::new());
        // each node has a second link, on which a stop goes out while an order is waited for on the first
        let head = Head::new(head_sim.clone(), cfg.node_silence_limit)
            .keep_alive(Box::new(head_sim.clone()))
            .with_stop(head_stop.clone());
        let feeders = Feeders::new(feed_sim.clone(), cfg.node_silence_limit)
            .keep_alive(Box::new(feed_sim.clone()))
            .with_stop(feeders_stop.clone());
        Bench {
            head: Port::start(head_stop.clone(), head_worker(head, head_stop)),
            feeders: Port::start(feeders_stop.clone(), feeders_worker(feeders, feeders_stop)),
            stop_asked: false,
            head_clear: false,
            confirming: None,
            changed_slots: 0,
            head_sim,
            feed_sim,
            layout,
            head_light: Light::Unknown,
            feeders_light: Light::Unknown,
            xy_clear: false,
            message: None,
            head_refused: None,
            feeders_refused: None,
            safe_feeders: Vec::new(),
            feeder_confirming: None,
            feeder_refused: None,
            nozzle_down: false,
            head_cut: false,
            feeder_jammed: false,
            source: None,
            dirty: false,
            timeout_s: cfg.node_timeout_s,
        }
    }

    /// What the nodes said of their watch the last time they were asked: for the head and the feeder node, the milliseconds without a question with the token after which they are
    /// safe, and whether one question without an answer is enough for it. A node that was not asked, or does not say it, is none.
    pub fn watches(&self) -> [Option<(u32, bool)>; 2] {
        [self.head.watch_ms, self.feeders.watch_ms]
            .map(|w| w.map(|ms| (ms, one_lost_question_is_enough(ms, self.timeout_s))))
    }

    /// Reads a table of the banks from a file and keeps its revision, so that a later save is held to it. A file that cannot be read or is wrong leaves the table on show where it is and says
    /// why.
    pub fn open_file(&mut self, path: &std::path::Path, cfg: &MachineConfig) -> bool {
        let shown = path.to_string_lossy().into_owned();
        match crate::revision::read(&shown, cfg.max_file_bytes) {
            Ok((text, revision)) => {
                if self.load_table(&text, cfg) {
                    self.source = Some(Source {
                        path: path.to_path_buf(),
                        revision,
                    });
                    self.dirty = false;
                    true
                } else {
                    false
                }
            }
            Err(e) => {
                self.message = Some(e.to_string());
                false
            }
        }
    }

    /// Reads the file of the table again (a change that somebody else made is taken, one that was not saved is dropped).
    pub fn read_again(&mut self, cfg: &MachineConfig) -> bool {
        match self.source.clone() {
            Some(s) => self.open_file(&s.path, cfg),
            None => false,
        }
    }

    /// Puts a feeder in another state with the event that leads there (a reel put in again or a fault cleared for `Occupied`, the tape out for `Depleted`, a fault for `Jammed`, the feeder
    /// taken away for `Free`). A change that the rules do not allow is told and nothing changes.
    pub fn set_state(&mut self, id: &str, to: State) -> bool {
        use crate::slotbank::Event;
        let Some(from) = self.layout.find(id).map(|e| e.state) else {
            self.message = Some(format!("there is no feeder '{id}' in the banks"));
            return false;
        };
        let event = match (from, to) {
            (State::Depleted, State::Occupied) => Event::Reload,
            (State::Jammed, State::Occupied) => Event::Clear,
            (State::Occupied, State::Depleted) => Event::Exhaust,
            (State::Occupied, State::Jammed) => Event::Jam,
            (_, State::Free) => Event::Remove,
            _ => {
                self.message = Some(format!(
                    "{id}: a slot that is {} cannot become {}",
                    from.name(),
                    to.name()
                ));
                return false;
            }
        };
        match self.layout.apply(id, event) {
            Ok(_) => {
                self.message = None;
                self.dirty = true;
                true
            }
            Err(e) => {
                self.message = Some(e.to_string());
                false
            }
        }
    }

    /// Saves the table to the file it was read from, but only while the file is as it was read (the revision). A file that changed is not written over: the table on show stays as it is,
    /// marked as changed, and the reason is told. Gives the new revision.
    pub fn save(&mut self, cfg: &MachineConfig) -> Result<String, String> {
        let Some(source) = self.source.clone() else {
            return Err("the table was not read from a file".to_string());
        };
        let path = source.path.to_string_lossy().into_owned();
        match crate::revision::replace(
            &path,
            &source.revision,
            &self.layout.to_csv(),
            cfg.max_file_bytes,
        ) {
            Ok(new) => {
                self.source = Some(Source {
                    path: source.path,
                    revision: new.clone(),
                });
                self.dirty = false;
                self.message = None;
                Ok(new)
            }
            Err(e) => {
                let why = e.to_string();
                self.message = Some(why.clone());
                Err(why)
            }
        }
    }

    /// Loads another table of the banks; a table that is wrong leaves the one on show where it is and says why.
    pub fn load_table(&mut self, text: &str, cfg: &MachineConfig) -> bool {
        match Layout::from_csv(text, Geometry::from_config(cfg)) {
            Ok(l) => {
                self.layout = l;
                self.message = None;
                // a table that comes from text is not the one of a file
                self.source = None;
                self.dirty = false;
                true
            }
            Err(e) => {
                self.message = Some(e.to_string());
                false
            }
        }
    }

    /// The slots of a bank, one cell for each.
    pub fn cells(&self, bank: Bank) -> Vec<Cell> {
        (1..=self.layout.geo.slots)
            .map(|slot| {
                let e = self.layout.occupant(bank, slot);
                Cell {
                    slot,
                    state: e.map_or(State::Free, |e| e.state),
                    id: e.map(|e| e.id.clone()),
                    first: e.is_some_and(|e| e.first == slot),
                }
            })
            .collect()
    }

    /// Asks both nodes. It does not wait: the answers are taken by `poll`. A node that has not answered the work it already has is not given more.
    pub fn ask(&mut self) {
        for port in [&mut self.head, &mut self.feeders] {
            if port.waiting == 0 {
                port.send(Work::Ask);
            }
        }
    }

    /// Takes the answers that have arrived, without waiting for any. What the feeder node says goes into the slots; gives how many slots changed state.
    pub fn poll(&mut self) -> usize {
        self.take(None)
    }

    /// Waits until the nodes have answered all they were given (for the tests; the window never does). Gives how many slots changed state since it was last called.
    pub fn settle(&mut self) -> usize {
        self.take(Some(Instant::now() + SETTLE_LIMIT));
        std::mem::take(&mut self.changed_slots)
    }

    /// Whether a node has work it has not answered.
    pub fn busy(&self) -> bool {
        self.head.waiting > 0 || self.feeders.waiting > 0
    }

    fn take(&mut self, until: Option<Instant>) -> usize {
        let wait = |until: Option<Instant>| {
            until.map_or(Duration::ZERO, |t| {
                t.saturating_duration_since(Instant::now())
            })
        };
        while let Some(r) = self.head.next(wait(until)) {
            self.head_light = r.light;
            self.head_clear = r.clear;
            if r.refused.is_some() {
                self.head_refused = r.refused;
            } else if !r.held {
                self.head_refused = None;
            }
        }
        let mut changed = 0;
        while let Some(r) = self.feeders.next(wait(until)) {
            self.feeders_light = r.light;
            if r.refused.is_some() {
                self.feeders_refused = r.refused;
            } else if !r.held {
                self.feeders_refused = None;
            }
            self.safe_feeders = r.safe_slots;
            if let Some((slot, why)) = r.confirmed {
                self.feeder_confirming = None;
                self.feeder_refused = why.map(|e| (slot, e));
            }
            if let Some(seen) = r.seen {
                changed += self.layout.sync(&seen).len();
            }
        }
        self.changed_slots += changed;
        if !self.busy() {
            if let Some(at_press) = self.confirming.take() {
                // the stop is over only when no other was asked for since the press and no node is held
                let same = at_press == (self.head.stop.asked(), self.feeders.stop.asked());
                if same && !self.held() && !self.stop_pending() {
                    self.stop_asked = false;
                }
            }
        }
        self.xy_clear =
            self.head_clear && !self.head.held && !self.stop_asked && !self.stop_pending();
        changed
    }

    /// A person presses the button of the stop: both nodes are asked to stop, whatever they are doing and whether or not they answer. The request is marked at once and never waits; the
    /// thread of each node sends it before anything else it asks. A node that was stopped is held until a person acknowledges, and while a stop has not reached a node nobody can
    /// acknowledge it (`stop_pending`).
    pub fn stop(&mut self) {
        self.stop_asked = true;
        self.head_refused = None;
        self.feeders_refused = None;
        self.feeder_refused = None;
        self.confirming = None;
        self.head_clear = false;
        self.xy_clear = false;
        for port in [&mut self.head, &mut self.feeders] {
            port.stop.request();
            port.send(Work::Ask);
        }
    }

    /// Whether a stop was asked for and has not reached a node (a node that is cut does not hear it): it is sent again until it arrives.
    pub fn stop_pending(&self) -> bool {
        self.head.stop.is_requested() || self.feeders.stop.is_requested()
    }

    /// Whether a general stop was asked for and nobody has confirmed it.
    pub fn stop_asked(&self) -> bool {
        self.stop_asked
    }

    /// Whether nothing may be started or resumed: a stop was asked for and not confirmed, or a node is held.
    pub fn halted(&self) -> bool {
        self.stop_asked || self.stop_pending() || self.held()
    }

    /// Where the general stop stands.
    pub fn stop_state(&self) -> StopState {
        let (head, feeders) = (
            self.head.stop.is_requested(),
            self.feeders.stop.is_requested(),
        );
        if head || feeders {
            StopState::NotArrived { head, feeders }
        } else if self.stop_asked {
            StopState::Held
        } else {
            StopState::Idle
        }
    }

    /// To be called as time passes (`now_s` in seconds): a stop that has not arrived is sent again every `STOP_RETRY_S` without anybody pressing anything. Gives whether it is still
    /// on its way.
    pub fn retry_stop(&mut self, now_s: f64) -> bool {
        self.head.retry(now_s);
        self.feeders.retry(now_s);
        self.stop_pending()
    }

    /// The stops that reached a node since the bench was made.
    pub fn stops_delivered(&self) -> u32 {
        self.head.stop.delivered() + self.feeders.stop.delivered()
    }

    /// A person acknowledges the holds of both nodes (and their safe states).
    pub fn acknowledge(&mut self) {
        // nobody acknowledges a stop that has not reached the nodes: it is sent now and the hold stays until a person acknowledges again
        if self.stop_pending() {
            self.ask();
            return;
        }
        let at_press = (self.head.stop.asked(), self.feeders.stop.asked());
        self.confirming = Some(at_press);
        self.head_refused = None;
        self.feeders_refused = None;
        self.feeder_refused = None;
        self.head.send(Work::Acknowledge { asked: at_press.0 });
        self.feeders.send(Work::Acknowledge { asked: at_press.1 });
    }

    /// Whether one feeder may be confirmed now: the feeder node is not held, no stop is waiting and no other confirmation is on its way.
    pub fn can_confirm_feeder(&self) -> bool {
        !self.feeders.held
            && !self.stop_asked
            && !self.stop_pending()
            && self.feeder_confirming.is_none()
    }

    /// A person looked at one feeder that is in its safe state and confirms it (`POST /api/feeder/ack?slot=N`). Only that position is sent, nothing is moved or resumed, and a refusal is
    /// kept in `feeder_refused`. Gives whether it was sent.
    pub fn confirm_feeder(&mut self, slot: u8) -> bool {
        if !self.can_confirm_feeder() || !self.safe_feeders.contains(&slot) {
            return false;
        }
        self.feeder_refused = None;
        self.feeder_confirming = Some(slot);
        let asked = self.feeders.stop.asked();
        self.feeders.send(Work::ConfirmFeeder { slot, asked });
        true
    }

    /// Whether the head answered the last acknowledgement that it still wants to hear the program for longer.
    pub fn head_still_waiting(&self) -> bool {
        self.head_refused
            .as_ref()
            .is_some_and(|e| e.why() == Some("still_active"))
    }

    /// Whether the feeder node answered the last acknowledgement that the loop of its stop button is still open.
    pub fn feeders_stop_pressed(&self) -> bool {
        self.feeders_refused
            .as_ref()
            .is_some_and(|e| e.why() == Some("stop_pressed"))
    }

    /// The made-up feeder node, to make happen to it what a test or a demonstration needs (simulation).
    pub fn sim_feeders(&self) -> SimFeeders {
        self.feed_sim.clone()
    }

    /// The made-up head, to make happen to it what a test or a demonstration needs (simulation).
    pub fn sim_head(&self) -> SimHead {
        self.head_sim.clone()
    }

    /// Makes both made-up nodes take this long to answer each request (simulation).
    pub fn slow_nodes(&mut self, head: Duration, feeders: Duration) {
        self.head_sim.set_delay(head);
        self.feed_sim.set_delay(feeders);
    }

    /// Lowers (or raises) the second nozzle of the head, as if the machine had.
    pub fn lower_nozzle(&mut self, down: bool) {
        self.head_sim.set_z(2, if down { 0.0 } else { 5.0 });
        self.nozzle_down = down;
    }

    /// Cuts the link to the head (it never answers) or restores it.
    pub fn cut_head(&mut self, cut: bool) {
        self.head_sim.set_injection(if cut {
            Injection::seeded(1, 1000, 0, 0)
        } else {
            Injection::none()
        });
        self.head_cut = cut;
    }

    /// Jams the second feeder of the chain, or gives the cause away and clears it.
    pub fn jam_feeder(&mut self, jam: bool) {
        if jam {
            self.feed_sim.jam(2);
        } else {
            self.feed_sim.clear_cause(2);
            self.feeders.send(Work::AckFeeder(2));
        }
        self.feeder_jammed = jam;
    }

    /// Whether the guard held either node the last time it answered.
    pub fn held(&self) -> bool {
        self.head.held || self.feeders.held
    }
}
