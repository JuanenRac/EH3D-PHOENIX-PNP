// =============================================================================
// EH3D-PHOENIX-PNP - src/gui/authorize.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// EH3D-PHOENIX-PNP - authorising a job of the server from the window.
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D). GPL-3.0-or-later.
//! The panel shows the job and the hash the server made of it, the person ticks that they were read, and only then is the job authorised with that hash. It never starts a job. It is
//! off unless `server_window_authorize = yes`. The calls run on a thread of their own, so that a slow server holds neither the window nor the general stop.

use crate::config::MachineConfig;
use crate::server::{self, JobInfo, Remote, Transport};
use std::sync::mpsc::{channel, Receiver, TryRecvError};

/// What the panel holds.
#[derive(Debug, Default)]
pub struct AuthPanel {
    /// The id typed.
    pub job_id: String,
    /// The job the server answered last; its hash is the one that is authorised.
    pub shown: Option<JobInfo>,
    /// The person ticked that the job and the hash were read; cleared whenever another answer comes.
    pub confirmed: bool,
    /// Why the last call was refused.
    pub refused: String,
    pending: Option<Receiver<Result<JobInfo, String>>>,
}

impl AuthPanel {
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }

    /// Whether the button of the authorisation can be pressed.
    pub fn may_authorize(&self, cfg: &MachineConfig) -> bool {
        cfg.server_window_authorize
            && self.confirmed
            && !self.busy()
            && self.shown.as_ref().is_some_and(|j| {
                j.state == "queued"
                    && !j.toolpath_sha256.is_empty()
                    && !j.authorized()
                    && j.id == self.job_id.trim()
            })
    }

    /// Takes an answer of the server.
    pub fn take(&mut self, answer: Result<JobInfo, String>) {
        self.confirmed = false;
        match answer {
            Ok(job) => {
                self.refused.clear();
                self.shown = Some(job);
            }
            Err(e) => {
                self.shown = None;
                self.refused = e;
            }
        }
    }

    /// Asks for the job with `remote` (a test gives a server in memory).
    pub fn show_with<T: Transport>(&mut self, remote: &mut Remote<T>) {
        let answer = remote.job(self.job_id.trim());
        self.take(answer);
    }

    /// Authorises the job that is shown with `remote`, only when `may_authorize` says so.
    pub fn authorize_with<T: Transport>(&mut self, remote: &mut Remote<T>, cfg: &MachineConfig) {
        if !self.may_authorize(cfg) {
            return;
        }
        let Some(job) = &self.shown else {
            return;
        };
        let answer = remote.authorize(&job.id, &job.toolpath_sha256);
        self.take(answer);
    }

    /// Starts the call that shows the job (or, with `authorize`, that authorises the one shown) on a thread of its own, with the server of the settings.
    pub fn start(&mut self, cfg: &MachineConfig, lang: &str, authorize: bool) {
        if self.busy() || !cfg.server_window_authorize || (authorize && !self.may_authorize(cfg)) {
            return;
        }
        let id = self.job_id.trim().to_string();
        let hash = match (&self.shown, authorize) {
            (Some(job), true) => Some(job.toolpath_sha256.clone()),
            _ => None,
        };
        let (cfg, lang) = (cfg.clone(), lang.to_string());
        let (answer, done) = channel();
        self.pending = Some(done);
        std::thread::spawn(move || {
            let result = server::target_for(&cfg, false)
                .and_then(|t| server::connect(&t, false, &lang))
                .and_then(|mut remote| match &hash {
                    Some(h) => remote.authorize(&id, h),
                    None => remote.job(&id),
                });
            let _ = answer.send(result);
        });
    }

    /// Takes what came of a call that ended (to be called every frame); gives whether one is still under way.
    pub fn poll(&mut self) -> bool {
        let Some(done) = &self.pending else {
            return false;
        };
        let answer = match done.try_recv() {
            Ok(a) => a,
            Err(TryRecvError::Empty) => return true,
            Err(TryRecvError::Disconnected) => Err("the call to the server was lost".to_string()),
        };
        self.pending = None;
        self.take(answer);
        false
    }
}
