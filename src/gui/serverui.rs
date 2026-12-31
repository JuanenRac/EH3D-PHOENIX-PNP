// =============================================================================
// EH3D-PHOENIX-PNP - src/gui/serverui.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// EH3D-PHOENIX-PNP - the server panel of the window, without the window.
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D). GPL-3.0-or-later.
//! The settings of the EH3D server, the state of the link and the login are the panel of `eh3d-view` of EH3D-COMMON, the same one that the other programs of the suite show, with its
//! words in the languages of the suite. This ties it to this program: the keys of the settings (`server_address`, `server_token`, `server_machine`, `server_timeout_s`,
//! `server_retries`, `server_mdns`) are what the panel shows and what it gives back when the person applies them, the program is `phoenix-pnp` for the server, and the lines that are
//! kept in the settings file are the keys above and `mode`, never the token. A login is made with the name and password of a person (the password is wiped as soon as the call is
//! made) and lives in the client, not in any file. What asks the server something (`start`) runs on a thread of its own, so that a server that is slow to answer holds neither the
//! window nor the general stop. Everything here works without a screen; `window` only draws the panel and hands its actions back.

use crate::config::MachineConfig;
use crate::error::Lang;
use crate::gui::texts::{tr, Text};
use crate::server::{Mode, APP};
use eh3d_serverclient as sc;
use eh3d_view::server_panel::{Action, ServerPanel};
use eh3d_view::texts::Lang as ViewLang;
use std::sync::mpsc::{channel, Receiver, TryRecvError};

/// The language of the panel for a language of the window.
pub fn view_lang(lang: Lang) -> ViewLang {
    match lang {
        Lang::En => ViewLang::En,
        Lang::Es => ViewLang::Es,
        Lang::De => ViewLang::De,
        Lang::Fr => ViewLang::Fr,
        Lang::It => ViewLang::It,
        Lang::Ja => ViewLang::Ja,
        Lang::Zh => ViewLang::Zh,
        Lang::Pt => ViewLang::Pt,
    }
}

/// The settings of the client for the keys of the settings of the program (the time of a try is rounded up to whole seconds, 1 to 120). A value the client does not accept is told.
pub fn settings_of(cfg: &MachineConfig) -> Result<sc::Settings, String> {
    let mut s = sc::Settings::default();
    let mut put = |key: &str, value: &str| s.set(key, value).map(|_| ()).map_err(|e| e.to_string());
    put("server_address", &cfg.server_address)?;
    put("server_token", &cfg.server_token)?;
    put("server_machine", &cfg.server_machine)?;
    put(
        "server_timeout_s",
        &(cfg.server_timeout_s.ceil().clamp(1.0, 120.0) as u64).to_string(),
    )?;
    put("server_retries", &cfg.server_retries.to_string())?;
    put("server_mdns", if cfg.server_mdns { "on" } else { "off" })?;
    put("server_station_key", &cfg.server_station_key)?;
    put(
        "server_plain_any_host",
        if cfg.server_plain_any_host {
            "on"
        } else {
            "off"
        },
    )?;
    put("server_tls_pin", &cfg.server_tls_pin)?;
    put(
        "server_tls_pinning",
        if cfg.server_tls_pinning { "on" } else { "off" },
    )?;
    Ok(s)
}

/// Puts the settings of the client in the keys of the settings of the program. `mode` follows the address: with one the program talks to the server, with none it works locally.
pub fn apply_to(cfg: &mut MachineConfig, s: &sc::Settings) {
    cfg.server_address = s.server_address.clone();
    cfg.server_token = s.server_token.expose().to_string();
    cfg.server_machine = s.server_machine.clone();
    cfg.server_timeout_s = s.server_timeout_s as f64;
    cfg.server_retries = s.server_retries;
    cfg.server_mdns = s.server_mdns;
    cfg.server_station_key = s.server_station_key.expose().to_string();
    cfg.server_plain_any_host = s.server_plain_any_host;
    cfg.server_tls_pin = s.server_tls_pin.join(",");
    cfg.server_tls_pinning = s.server_tls_pinning;
    cfg.mode = if s.server_address.is_empty() {
        Mode::Local
    } else {
        Mode::Server
    };
}

/// What the status bar says about the machine: the window simulates, but with a server in the settings its server tools act on the machine of the server.
pub fn status_machine_words(mode: Mode, lang: Lang) -> String {
    if mode != Mode::Server {
        return tr(Text::StatusSimulator, lang).to_string();
    }
    crate::msg8::say(
        lang,
        &[
            "The window simulates; its server tools act on the machine of the server",
            "La ventana simula; sus herramientas de servidor actúan sobre la máquina del servidor",
            "Das Fenster simuliert; seine Server-Werkzeuge wirken auf die Maschine des Servers",
            "La fenêtre simule ; ses outils serveur agissent sur la machine du serveur",
            "La finestra simula; i suoi strumenti server agiscono sulla macchina del server",
            "このウィンドウはシミュレーションです。サーバーツールはサーバーの装置を操作します",
            "本窗口为模拟；其服务器工具操作服务器上的机器",
            "A janela simula; as ferramentas de servidor atuam na máquina do servidor",
        ],
        &[],
    )
}

/// What to say when the station key was changed in the panel: it is not written to any file, so it lasts until the window is closed. `None` when there is nothing to say.
pub fn station_key_notice(before: &str, after: &str, lang: Lang) -> Option<String> {
    (!after.is_empty() && after != before).then(|| {
        crate::msg8::say(
            lang,
            &[
                "the station key is not saved: it lasts until the window is closed",
                "la clave de estación no se guarda: dura hasta que se cierre la ventana",
                "der Stationsschlüssel wird nicht gespeichert: er gilt, bis das Fenster geschlossen wird",
                "la clé de station n'est pas enregistrée : elle dure jusqu'à la fermeture de la fenêtre",
                "la chiave di stazione non viene salvata: vale fino alla chiusura della finestra",
                "ステーションキーは保存されません。ウィンドウを閉じるまで有効です",
                "工位密钥不会保存：仅在窗口关闭前有效",
                "a chave de estação não é guardada: dura até a janela ser fechada",
            ],
            &[],
        )
    })
}

/// The lines of the settings file that the panel keeps: the mode and the keys of the server but the token, which is never written by the window.
pub fn lines_of(cfg: &MachineConfig) -> Vec<(&'static str, String)> {
    vec![
        ("mode", cfg.mode.name().to_string()),
        ("server_address", cfg.server_address.clone()),
        ("server_machine", cfg.server_machine.clone()),
        ("server_timeout_s", cfg.server_timeout_s.to_string()),
        ("server_retries", cfg.server_retries.to_string()),
        (
            "server_mdns",
            if cfg.server_mdns { "on" } else { "off" }.to_string(),
        ),
    ]
}

/// What the person applied: the lines to keep in the settings file.
#[derive(Debug, Clone, PartialEq)]
pub struct Applied {
    pub lines: Vec<(&'static str, String)>,
}

/// The panel and the client it works on.
pub struct ServerUi {
    pub panel: ServerPanel,
    /// None while a thread has it.
    client: Option<sc::Client>,
    pending: Option<Pending>,
}

/// A call under way: the settings of its client, to make another if the thread is lost, and what it gives back.
struct Pending {
    settings: sc::Settings,
    done: Receiver<(ServerPanel, sc::Client)>,
}

/// Whether an action asks the server something.
fn calls_server(action: Action) -> bool {
    matches!(
        action,
        Action::TestConnection
            | Action::SubmitLogin
            | Action::Logout
            | Action::OpenSessions
            | Action::RefreshSessions
            | Action::CloseSession
            | Action::ConfirmCloseSession
    )
}

impl std::fmt::Debug for ServerUi {
    // neither the token nor a password is written out
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ServerUi")
            .field("link", &self.client.as_ref().map(sc::Client::link))
            .field(
                "logged_in",
                &self.client.as_ref().map(|c| c.session().is_some()),
            )
            .field("busy", &self.busy())
            .finish()
    }
}

impl ServerUi {
    /// The panel for the settings of `cfg`, over the plain HTTP client of the suite. Settings the client does not accept start the panel empty, for the person to fix.
    pub fn new(cfg: &MachineConfig) -> ServerUi {
        let settings = settings_of(cfg).unwrap_or_default();
        let client = sc::Client::connect(settings.clone());
        ServerUi {
            panel: ServerPanel::new(&settings, APP),
            client: Some(client),
            pending: None,
        }
    }

    /// The panel for the settings of `cfg` over a client that was made apart (a server in memory, a tunnel).
    pub fn with_client(cfg: &MachineConfig, client: sc::Client) -> ServerUi {
        let settings = settings_of(cfg).unwrap_or_default();
        ServerUi {
            panel: ServerPanel::new(&settings, APP),
            client: Some(client),
            pending: None,
        }
    }

    /// Starts again from the settings of `cfg` (when another file of settings is loaded); a login is let go.
    pub fn reload(&mut self, cfg: &MachineConfig) {
        *self = ServerUi::new(cfg);
    }

    /// The client, to read the state of the link and the login; none while a call is under way.
    pub fn client(&self) -> Option<&sc::Client> {
        self.client.as_ref()
    }

    /// Whether a call to the server is under way.
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }

    /// Reads the state of the link again (the window calls it every frame; it only reads).
    pub fn refresh(&mut self) {
        if let Some(client) = &self.client {
            self.panel.refresh(client);
        }
    }

    /// Does what the window asked, as `handle` does, but an action that asks the server something runs on a thread of its own and `poll` takes what came of it. Nothing is done
    /// while a call is under way.
    pub fn start(&mut self, action: Action, cfg: &mut MachineConfig) -> Option<Applied> {
        if !calls_server(action) {
            return self.handle(action, cfg);
        }
        let mut client = self.client.take()?;
        let mut panel = self.panel.clone();
        // the password goes with the call and does not stay in the window while it lasts
        self.panel.login.wipe_password();
        let (answer, done) = channel();
        self.pending = Some(Pending {
            settings: client.settings().clone(),
            done,
        });
        std::thread::spawn(move || {
            panel.handle(action, &mut client);
            let _ = answer.send((panel, client));
        });
        None
    }

    /// Takes what came of a call that ended (to be called every frame); gives whether one is still under way.
    pub fn poll(&mut self) -> bool {
        let Some(pending) = &self.pending else {
            return false;
        };
        match pending.done.try_recv() {
            Ok((panel, client)) => {
                self.panel = panel;
                self.client = Some(client);
            }
            Err(TryRecvError::Empty) => return true,
            Err(TryRecvError::Disconnected) => {
                self.panel = ServerPanel::new(&pending.settings, APP);
                self.client = Some(sc::Client::connect(pending.settings.clone()));
            }
        }
        self.pending = None;
        false
    }

    /// Does what the window asked. When the person applied the settings they are put in `cfg`, a client is made with them and the lines to keep in the file are given.
    pub fn handle(&mut self, action: Action, cfg: &mut MachineConfig) -> Option<Applied> {
        let settings = self.panel.handle(action, self.client.as_mut()?)?;
        apply_to(cfg, &settings);
        self.client = Some(sc::Client::connect(settings));
        self.refresh();
        Some(Applied {
            lines: lines_of(cfg),
        })
    }
}
