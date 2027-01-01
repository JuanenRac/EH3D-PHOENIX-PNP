// =============================================================================
// EH3D-PHOENIX-PNP - src/server.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// EH3D-PHOENIX-PNP - the way to the EH3D server.
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D). GPL-3.0-or-later.
//! The server of the suite runs machines for the programs that talk to it, and the `pnp` plugin of the server is the pick-and-place machine behind it. With `mode = server` in the settings
//! this program sends its table of feeders and its placements there as jobs (the same `/api/v1/work` routes that the other programs of the suite use), starts them, follows them and
//! holds or stops them; the machine, its feeders and the head are the server's. Where the server is, the token of this program and the id of the machine are keys of the settings
//! (`server_address`, `server_token`, `server_machine`), never in the code. The local mode is not touched: nothing here runs unless a command of the server is given.
//!
//! The requests go through [`Transport`]: [`ScLink`] is the one client of the suite (`eh3d-serverclient` of EH3D-COMMON: retries with growing pauses, a state of the link, the refusals of the
//! server by their code in eight languages, a token that is never printed), and [`SimServer`] is a server in memory that keeps the same rules for the requests (the slots, the names, the
//! stock, the bed, the dry run, the calibrations) so that everything can be tried without a network. What the real plugin does with a job on a real machine has not been tried: the
//! requests follow its documented contract and the simulated server follows the requests.
//!
//! A job is authorised with the hash that the server made of it (`toolpath_sha256` of the job, from the plugin, the machine and the request as the server holds it): this program asks
//! the server for it, shows it, and authorises and starts with that very text. It never works it out itself, and the fingerprint of the lines of `toolpath` is another number that is
//! never sent here.

use crate::catalog::Catalog;
use crate::config::{ComponentOrigin, MachineConfig};
use crate::error::Lang;
use crate::feeding::FeederSpec;
use crate::msg8::{pick, say};
use crate::parts::{Part, Side};
use crate::process::Process;
use crate::sha256::sha256_hex;
use eh3d_serverclient as sc;
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// The most slots of feeders that a machine of the server has.
pub const MAX_SLOTS: u32 = 200;
/// The most parts a feeder may be said to hold.
pub const MAX_COUNT: u64 = 100_000;
/// The most placements of one job.
pub const MAX_PLACEMENTS: usize = 200_000;
/// The name this program gives itself on the server.
pub const APP: &str = "phoenix-pnp";
/// The most that a calibration may move a feeder, a nozzle or a camera, in millimetres on each axis (the limit of the plugin).
pub const MAX_OFFSET_MM: f64 = 5.0;

/// Which way the program works.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    /// Everything is done here (the default).
    #[default]
    Local,
    /// The commands of the server may send jobs to the server.
    Server,
}

impl Mode {
    pub fn parse(text: &str) -> Option<Mode> {
        match text.trim().to_ascii_lowercase().as_str() {
            "local" => Some(Mode::Local),
            "server" => Some(Mode::Server),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Mode::Local => "local",
            Mode::Server => "server",
        }
    }
}

/// One request and its answer: the status and the JSON body (`null` when the body is not JSON).
pub trait Transport {
    fn call(
        &mut self,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Result<(u16, Value), String>;
}

impl Transport for Box<dyn Transport> {
    fn call(
        &mut self,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Result<(u16, Value), String> {
        (**self).call(method, path, body)
    }
}

/// Where the server is and who this program is on it.
#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    pub address: String,
    pub token: String,
    pub machine: String,
    pub timeout_s: f64,
    pub poll_ms: u64,
    pub attempts: u32,
    /// How many more times the common client tries a request that failed on the network (0 to 5).
    pub retries: u32,
    /// Whether the common client may look for the server on the local network (off unless asked).
    pub mdns: bool,
    /// The key of this station on the server (`eh3dst_...`, sent with a login; empty: none), plain HTTP to an address outside the local network (off), and for an
    /// `https://` address the fingerprints of the certificate of the server (comma-separated) and whether only those are taken (on).
    pub station_key: String,
    pub plain_any_host: bool,
    pub tls_pin: String,
    pub tls_pinning: bool,
}

/// Whether an id can go into a path as it is: letters, digits, `_` and `-`, up to 64.
pub fn safe_segment(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

impl Target {
    /// The target for these settings, or why there is none: the address and the machine have to be there, and the machine is a name that can go in a path.
    pub fn new(
        address: &str,
        token: &str,
        machine: &str,
        timeout_s: f64,
        poll_ms: u64,
        attempts: u32,
    ) -> Result<Target, String> {
        let address = address.trim().trim_end_matches('/');
        let address = address.strip_prefix("http://").unwrap_or(address);
        // an https:// address is reached over TLS with the certificate of the server pinned (server_tls_pin); the scheme stays in the address
        let (scheme, address) = match address.get(..8) {
            Some(head) if head.eq_ignore_ascii_case("https://") => ("https://", &address[8..]),
            _ => ("", address),
        };
        if address.is_empty() {
            return Err("server_address is empty: say where the server is (host:port)".into());
        }
        if address.contains(['/', ' ', '\r', '\n']) {
            return Err("server_address is a host and a port, such as 192.0.2.10:18200".into());
        }
        let machine = machine.trim();
        if machine.is_empty() {
            return Err("server_machine is empty: say the id of the machine on the server".into());
        }
        if !safe_segment(machine) {
            return Err("server_machine has characters that cannot go into a request".into());
        }
        let token = token.trim();
        if token.contains(['\r', '\n']) {
            return Err("server_token has a line break".into());
        }
        Ok(Target {
            address: format!("{scheme}{address}"),
            token: token.to_string(),
            machine: machine.to_string(),
            timeout_s,
            poll_ms,
            attempts,
            retries: sc::settings::DEFAULT_RETRIES,
            mdns: false,
            station_key: String::new(),
            plain_any_host: false,
            tls_pin: String::new(),
            tls_pinning: true,
        })
    }

    /// The same target with the key of this station and the keys of the secure link.
    pub fn with_secure(
        mut self,
        station_key: &str,
        plain_any_host: bool,
        tls_pin: &str,
        tls_pinning: bool,
    ) -> Target {
        self.station_key = station_key.trim().to_string();
        self.plain_any_host = plain_any_host;
        self.tls_pin = tls_pin.trim().to_string();
        self.tls_pinning = tls_pinning;
        self
    }

    /// The same target with the retries of the link (0 to 5) and the search on the local network.
    pub fn with_link(mut self, retries: u32, mdns: bool) -> Target {
        self.retries = retries.min(5);
        self.mdns = mdns;
        self
    }
}

/// The token of the server by the switch `server_token_keychain` of the settings read from the file at `path` (the keychain of the client of the
/// suite): a token still written in the file is moved into the keychain `vault` and the line `server_token` of the file is left empty; with no
/// token in the file it is read from the keychain, where there is one token for each server address, so that the one of a server is never given to another; with no keychain, or the switch off, it stays in the file, which only its owner can read. Gives
/// the warning to show, if any. The program passes `eh3d_serverclient::program_vault()`; a test passes a keychain in memory.
pub fn resolve_token(
    cfg: &mut MachineConfig,
    path: &std::path::Path,
    vault: Option<&dyn sc::Vault>,
) -> Option<String> {
    let loaded = sc::resolve_file_token(
        vault,
        APP,
        path,
        &cfg.server_address,
        &cfg.server_token,
        cfg.server_token_keychain,
    );
    cfg.server_token = loaded.token.expose().to_string();
    loaded.warning
}

/// The way to the server of the settings, or why there is none: the program works locally (`mode = local`), or the address or the machine is missing. With `sim` the target is the
/// server in memory (the machine of the settings, or `sim-1`).
pub fn target_for(cfg: &MachineConfig, sim: bool) -> Result<Target, String> {
    if sim {
        let machine = if cfg.server_machine.is_empty() {
            "sim-1"
        } else {
            cfg.server_machine.as_str()
        };
        return Target::new(
            "sim",
            "",
            machine,
            cfg.server_timeout_s,
            cfg.server_poll_ms.into(),
            cfg.server_attempts,
        )
        .map(|t| t.with_link(cfg.server_retries, false));
    }
    if cfg.mode != Mode::Server {
        return Err("mode is local in the settings: set mode = server (with server_address and server_machine) to talk to the server".into());
    }
    Target::new(
        &cfg.server_address,
        &cfg.server_token,
        &cfg.server_machine,
        cfg.server_timeout_s,
        cfg.server_poll_ms.into(),
        cfg.server_attempts,
    )
    .map(|t| {
        t.with_link(cfg.server_retries, cfg.server_mdns)
            .with_secure(
                &cfg.server_station_key,
                cfg.server_plain_any_host,
                &cfg.server_tls_pin,
                cfg.server_tls_pinning,
            )
    })
}

/// The machine of the target, over the server in memory (`sim`) or over the link of the common client, which tries a request again by itself (so the request is not tried again here).
/// The refusals of the server are told in the language `lang` (`es`, `pt`, ...).
pub fn connect(
    target: &Target,
    sim: bool,
    lang: &str,
) -> Result<Remote<Box<dyn Transport>>, String> {
    let transport: Box<dyn Transport> = if sim {
        let mut s = SimServer::new(&[target.machine.as_str()]);
        s.steps_per_read = 50;
        Box::new(s)
    } else {
        Box::new(ScLink::new(target)?)
    };
    let mut r = Remote::new(transport, target);
    if !sim {
        r.attempts = 1;
    }
    r.speak(lang);
    Ok(r)
}

/// The settings of the common client for a target: the keys keep their ranges (the time of a try is rounded up to whole seconds, 1 to 120) and an answer is read up to 1 MiB.
pub fn link_settings(target: &Target) -> Result<sc::Settings, String> {
    fn set(s: &mut sc::Settings, key: &str, value: &str) -> Result<(), String> {
        s.set(key, value).map(|_| ()).map_err(|e| e.to_string())
    }
    let mut s = sc::Settings::default();
    set(&mut s, "server_address", &target.address)?;
    set(&mut s, "server_token", &target.token)?;
    set(&mut s, "server_machine", &target.machine)?;
    let seconds = target.timeout_s.ceil().clamp(1.0, 120.0) as u64;
    set(&mut s, "server_timeout_s", &seconds.to_string())?;
    set(&mut s, "server_retries", &target.retries.min(5).to_string())?;
    set(
        &mut s,
        "server_mdns",
        if target.mdns { "on" } else { "off" },
    )?;
    set(&mut s, "server_max_answer_mib", "1")?;
    set(&mut s, "server_station_key", &target.station_key)?;
    set(
        &mut s,
        "server_plain_any_host",
        if target.plain_any_host { "on" } else { "off" },
    )?;
    set(&mut s, "server_tls_pin", &target.tls_pin)?;
    set(
        &mut s,
        "server_tls_pinning",
        if target.tls_pinning { "on" } else { "off" },
    )?;
    Ok(s)
}

/// A resolver that answers with the servers it was given, for trying the discovery without a network.
struct Fixed(Vec<String>);

impl sc::Discover for Fixed {
    fn find(&self, _within: std::time::Duration) -> Vec<String> {
        self.0.clone()
    }
}

#[cfg(feature = "mdns")]
fn with_resolver(client: sc::Client) -> sc::Client {
    client.with_mdns()
}

#[cfg(not(feature = "mdns"))]
fn with_resolver(client: sc::Client) -> sc::Client {
    client
}

/// Whether this build can look for servers on the network (the feature `mdns`).
pub const HAS_MDNS: bool = cfg!(feature = "mdns");

/// The servers that answer on the local network, as `host:port`. It asks nothing of the network unless `server_mdns` is on in the settings, and a build without the feature `mdns` has no
/// resolver. With `sim` a resolver in memory answers with one server, so that the rest can be tried without a network.
pub fn discover(cfg: &MachineConfig, sim: bool) -> Result<Vec<String>, String> {
    let mut s = sc::Settings::default();
    let mut set = |key: &str, value: &str| s.set(key, value).map(|_| ()).map_err(|e| e.to_string());
    set("server_mdns", if cfg.server_mdns { "on" } else { "off" })?;
    set(
        "server_timeout_s",
        &cfg.server_timeout_s.ceil().clamp(1.0, 10.0).to_string(),
    )?;
    let client = sc::Client::connect(s);
    let client = if sim {
        client.with_discovery(Box::new(Fixed(vec!["192.0.2.10:18200".to_string()])))
    } else {
        if cfg.server_mdns && !HAS_MDNS {
            return Err(
                "this build has no resolver for the local network: build it with --features mdns"
                    .into(),
            );
        }
        with_resolver(client)
    };
    client.discover().map_err(|e| e.to_string())
}

/// The link to the server: the common client of the suite behind the [`Transport`] of this program. The token of a program in `server_token` goes with every request; a refusal of the
/// server comes back as an answer (its status and its code), so the commands say it as they always did, and a failure of the network, after the tries of the client, is an error.
pub struct ScLink {
    client: sc::Client,
}

impl ScLink {
    /// The link to the server of the target: HTTPS with the certificate pinned for an `https://` address, else plain HTTP/1.1.
    pub fn new(target: &Target) -> Result<ScLink, String> {
        Ok(ScLink {
            client: sc::Client::connect(link_settings(target)?),
        })
    }

    /// The link over a transport of the common client (a tunnel, or a double that answers for the tests).
    pub fn over(target: &Target, transport: Box<dyn sc::Transport>) -> Result<ScLink, String> {
        Ok(ScLink {
            client: sc::Client::new(link_settings(target)?, transport),
        })
    }

    /// The link over a client that was made apart (its settings, its transport and its pauses).
    pub fn with_client(client: sc::Client) -> ScLink {
        ScLink { client }
    }

    /// The state of the link: not tried, connected, disconnected or logged out.
    pub fn state(&self) -> sc::Link {
        self.client.link()
    }

    /// The counters of the link (requests, tries, retries, answers, losses and the time of the answers) as `key = value` lines; there is never a token in them.
    pub fn metrics_text(&self) -> String {
        self.client.metrics().to_text()
    }
}

/// The body of a refusal that the server gave, as a program of this suite reads it.
fn refusal_body(code: Option<&str>, detail: &str) -> Value {
    match (code, detail.is_empty()) {
        (Some(c), false) => json!({"error": c, "detail": detail}),
        (Some(c), true) => json!({"error": c}),
        (None, false) => json!({"error": detail}),
        (None, true) => Value::Null,
    }
}

impl Transport for ScLink {
    fn call(
        &mut self,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Result<(u16, Value), String> {
        if !self.client.has_token() {
            return Err(
                "there is no token to send (server_token is empty, or the server refused it)"
                    .into(),
            );
        }
        let text = body.map(Value::to_string);
        match self.client.request(method, path, text.as_deref()) {
            Ok(reply) => Ok((
                reply.status,
                serde_json::from_str(&reply.body).unwrap_or(Value::Null),
            )),
            Err(sc::ClientError::Server {
                status,
                code,
                detail,
            }) => Ok((status, refusal_body(code.as_deref(), &detail))),
            Err(sc::ClientError::Unauthorized { code }) => {
                Ok((401, refusal_body(code.as_deref(), "")))
            }
            Err(sc::ClientError::Forbidden { code }) => {
                Ok((403, refusal_body(code.as_deref(), "")))
            }
            Err(e) => Err(e.text(sc::Lang::En)),
        }
    }
}

/// The status and the JSON body of an HTTP response (a body sent in chunks is put together), as the common client reads it.
pub fn parse_response(raw: &[u8]) -> Result<(u16, Value), String> {
    let reply = sc::transport::parse_response(raw).map_err(|e| e.to_string())?;
    Ok((
        reply.status,
        serde_json::from_str(&reply.body).unwrap_or(Value::Null),
    ))
}

/// What the server answers when it refuses, as one line.
pub fn error_text(status: u16, body: &Value) -> String {
    match (body["error"].as_str(), body["detail"].as_str()) {
        (Some(code), Some(detail)) if !detail.is_empty() => format!("{code}: {detail}"),
        (Some(code), _) => code.to_string(),
        _ => format!("the server answered {status}"),
    }
}

/// The place of a language in a row of eight texts (en, es, de, fr, it, ja, zh, pt).
/// How many questions in a row may be lost before a job is left unfollowed.
const FOLLOW_LOST: u32 = 5;

fn lang_index(lang: sc::Lang) -> usize {
    match lang {
        sc::Lang::En => 0,
        sc::Lang::Es => 1,
        sc::Lang::De => 2,
        sc::Lang::Fr => 3,
        sc::Lang::It => 4,
        sc::Lang::Ja => 5,
        sc::Lang::Zh => 6,
        sc::Lang::Pt => 7,
    }
}

/// The text of the refusals of the authorization of a job, for the codes `stale_authorization` and `authorization_required`.
pub fn authorization_refusal(code: &str, lang: sc::Lang) -> Option<&'static str> {
    let row: [&'static str; 8] = match code {
        "stale_authorization" => [
            "the job of the server is not the one that was shown: look at it again before authorising it",
            "el trabajo del servidor no es el que se mostró: vuelve a mirarlo antes de autorizarlo",
            "der Auftrag auf dem Server ist nicht der gezeigte: vor dem Genehmigen erneut ansehen",
            "le travail du serveur n'est pas celui qui a été montré : regardez-le de nouveau avant de l'autoriser",
            "il lavoro del server non è quello mostrato: riguardarlo prima di autorizzarlo",
            "サーバーのジョブは表示されたものと違います。承認する前にもう一度確認してください",
            "服务器上的作业与所显示的不一致：授权前请重新查看",
            "o trabalho do servidor não é o que foi mostrado: volte a vê-lo antes de o autorizar",
        ],
        "authorization_required" => [
            "the server wants the job authorised before it starts",
            "el servidor quiere que el trabajo se autorice antes de arrancar",
            "der Server verlangt vor dem Start die Genehmigung des Auftrags",
            "le serveur exige que le travail soit autorisé avant de démarrer",
            "il server vuole che il lavoro sia autorizzato prima di partire",
            "サーバーは開始前にジョブの承認を求めています",
            "服务器要求作业启动前先授权",
            "o servidor exige que o trabalho seja autorizado antes de arrancar",
        ],
        _ => return None,
    };
    Some(row[lang_index(lang)])
}

/// A name for the server: the characters it allows (letters, digits and `extra`), the others turned into `_`, at most `max` long.
pub fn label(text: &str, max: usize, extra: &str) -> String {
    let mut out: String = text
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || extra.contains(c) {
                c
            } else {
                '_'
            }
        })
        .take(max)
        .collect();
    if out.is_empty() {
        out.push('_');
    }
    out
}

/// The name that a part goes by on the server: its package and its value.
pub fn part_name(value: &str, package: &str) -> String {
    label(
        &format!("{}_{}", package.trim(), value.trim()),
        64,
        "_-./+:",
    )
}

/// A feeder as the server holds it.
#[derive(Debug, Clone, PartialEq)]
pub struct FeederRow {
    /// The id of the feeder in the table of this program.
    pub id: String,
    pub slot: u32,
    pub part: String,
    pub count: u64,
    /// What the feeder holds, as the parts find it (`value|package` in lower case).
    pub key: String,
}

/// The numbers of the column `slot` of the switched-on feeders, when every one has a number that the server can hold and no two share it.
fn written_slots(on: &[&FeederSpec]) -> Option<Vec<u32>> {
    let mut seen = std::collections::HashSet::new();
    on.iter()
        .map(|f| {
            f.slot
                .as_deref()?
                .trim()
                .parse::<u32>()
                .ok()
                .filter(|n| (1..=MAX_SLOTS).contains(n) && seen.insert(*n))
        })
        .collect()
}

/// What to tell the person before the table is sent, when the slots of the server cannot be the ones written in the column `slot` (the ones of the set-up sheet).
pub fn slot_warning(feeders: &[FeederSpec], lang: Lang) -> Option<String> {
    let on: Vec<&FeederSpec> = feeders.iter().filter(|f| f.enabled).collect();
    if written_slots(&on).is_some() || on.iter().all(|f| f.slot.is_none()) {
        return None;
    }
    let both: Vec<String> = on
        .iter()
        .enumerate()
        .map(|(i, f)| {
            say(
                lang,
                &[
                    "{id}: slot {table} of the table is slot {server} of the server",
                    "{id}: la ranura {table} de la tabla es la ranura {server} del servidor",
                    "{id}: Platz {table} der Tabelle ist Platz {server} des Servers",
                    "{id} : l'emplacement {table} du tableau est l'emplacement {server} du serveur",
                    "{id}: la posizione {table} della tabella è la posizione {server} del server",
                    "{id}：表のスロット {table} はサーバーのスロット {server} です",
                    "{id}：表中槽位 {table} 对应服务器槽位 {server}",
                    "{id}: a posição {table} da tabela é a posição {server} do servidor",
                ],
                &[
                    ("id", f.base.id.clone()),
                    ("table", f.slot.clone().unwrap_or_else(|| "-".into())),
                    ("server", (i + 1).to_string()),
                ],
            )
        })
        .collect();
    Some(say(
        lang,
        &[
            "the column slot does not hold a number from 1 to {max}, each once, for every feeder, so the server numbers them in the order of the table ({list})",
            "la columna slot no tiene un número de 1 a {max}, sin repetir, en todos los alimentadores, así que el servidor los numera en el orden de la tabla ({list})",
            "die Spalte slot enthält nicht für jeden Feeder eine eigene Zahl von 1 bis {max}, daher nummeriert der Server sie in der Reihenfolge der Tabelle ({list})",
            "la colonne slot n'a pas un numéro de 1 à {max}, unique, pour chaque distributeur, le serveur les numérote donc dans l'ordre du tableau ({list})",
            "la colonna slot non contiene un numero da 1 a {max}, senza ripetizioni, per ogni alimentatore, quindi il server li numera nell'ordine della tabella ({list})",
            "slot 列がすべてのフィーダーに 1 から {max} の重複しない番号を持たないため、サーバーは表の順に番号を付けます（{list}）",
            "slot 列没有为每个供料器给出 1 到 {max} 的唯一编号，因此服务器按表中顺序编号（{list}）",
            "a coluna slot não tem um número de 1 a {max}, sem repetir, em todos os alimentadores, por isso o servidor numera-os pela ordem da tabela ({list})",
        ],
        &[("max", MAX_SLOTS.to_string()), ("list", both.join("; "))],
    ))
}

/// Two different parts may come to the same name once the characters the server refuses are replaced and the name is cut: each of them then carries a mark made from what it really is.
fn tell_apart(rows: &mut [FeederRow]) {
    let mut keys: BTreeMap<String, std::collections::BTreeSet<String>> = BTreeMap::new();
    for r in rows.iter() {
        keys.entry(r.part.clone())
            .or_default()
            .insert(r.key.clone());
    }
    for r in rows.iter_mut() {
        if keys.get(&r.part).is_some_and(|k| k.len() > 1) {
            let mark: String = sha256_hex(r.key.as_bytes()).chars().take(8).collect();
            let short: String = r.part.chars().take(55).collect();
            r.part = format!("{short}_{mark}");
        }
    }
}

/// The feeders that are switched on, each in a slot of the server: the number of the column `slot` when every feeder has a good one, else 1, 2, 3 in the order of the table
/// (`slot_warning` says so).
pub fn feeder_rows(feeders: &[FeederSpec]) -> Result<Vec<FeederRow>, String> {
    let mut rows = Vec::new();
    let on: Vec<&FeederSpec> = feeders.iter().filter(|f| f.enabled).collect();
    let written = written_slots(&on);
    for (index, f) in on.iter().enumerate() {
        if rows.len() as u32 >= MAX_SLOTS {
            return Err(format!(
                "more than {MAX_SLOTS} feeders are switched on: a machine of the server has no more slots"
            ));
        }
        let count = u64::from(f.base.count);
        if count > MAX_COUNT {
            return Err(format!(
                "feeder {} holds {count} parts: the server takes up to {MAX_COUNT}",
                f.base.id
            ));
        }
        rows.push(FeederRow {
            id: f.base.id.clone(),
            slot: written.as_ref().map_or(index as u32 + 1, |w| w[index]),
            part: part_name(&f.base.value, &f.base.package),
            count,
            key: f.base.key(),
        });
    }
    tell_apart(&mut rows);
    Ok(rows)
}

/// The parts of one side of a board, each where the machine has to put it: the same place and angle as the plan of this program. The marks of the board are left out, the bottom side
/// is mirrored about the middle of the board and `component_origin` is followed. `parts` already carry the corrections of the rotation. With no `side` the table has to hold parts of
/// one side only: a job of the server is placed all on the side that is up.
pub fn board_parts(
    parts: &[Part],
    cfg: &MachineConfig,
    catalog: Option<&Catalog>,
    side: Option<Side>,
    board_width_mm: Option<f64>,
    origin_x_mm: f64,
    lang: Lang,
) -> Result<Vec<Part>, String> {
    let mut board = parts.to_vec();
    crate::marks::take_fiducial_parts(&mut board, &cfg.fiducial_words, &cfg.fiducial_refs);
    let side = match side {
        Some(s) => s,
        None => {
            let top = board.iter().any(|p| p.side == Side::Top);
            let bottom = board.iter().any(|p| p.side == Side::Bottom);
            if top && bottom {
                return Err(pick(
                    lang,
                    &[
                        "the table has parts on both sides: say which side is up with --side top or --side bottom",
                        "la tabla tiene piezas en las dos caras: indique cuál está arriba con --side top o --side bottom",
                        "die Tabelle hat Teile auf beiden Seiten: mit --side top oder --side bottom angeben, welche oben liegt",
                        "le tableau a des composants sur les deux faces : indiquez celle du dessus avec --side top ou --side bottom",
                        "la tabella ha componenti su entrambi i lati: indicare quello rivolto in alto con --side top o --side bottom",
                        "表には両面の部品があります：--side top または --side bottom で上になる面を指定してください",
                        "表中两面都有元件：请用 --side top 或 --side bottom 指明朝上的一面",
                        "a tabela tem componentes nas duas faces: indique qual está para cima com --side top ou --side bottom",
                    ],
                )
                .into());
            }
            if bottom {
                Side::Bottom
            } else {
                Side::Top
            }
        }
    };
    board.retain(|p| p.side == side);
    if side == Side::Bottom && !board_width_mm.is_some_and(|w| w.is_finite() && w > 0.0) {
        return Err(pick(
            lang,
            &[
                "the bottom side needs the width of the board to be mirrored",
                "la cara inferior necesita el ancho de la placa para reflejarse",
                "die Unterseite braucht die Breite der Platine, um gespiegelt zu werden",
                "la face inférieure a besoin de la largeur de la carte pour être mise en miroir",
                "il lato inferiore richiede la larghezza della scheda per essere specchiato",
                "下面を反転するには基板の幅が必要です",
                "底面需要电路板宽度才能镜像",
                "a face inferior precisa da largura da placa para ser espelhada",
            ],
        )
        .into());
    }
    if !origin_x_mm.is_finite() {
        return Err(pick(
            lang,
            &[
                "the origin of the board is not a number",
                "el origen de la placa no es un número",
                "der Ursprung der Platine ist keine Zahl",
                "l'origine de la carte n'est pas un nombre",
                "l'origine della scheda non è un numero",
                "基板の原点が数値ではありません",
                "电路板原点不是数字",
                "a origem da placa não é um número",
            ],
        )
        .into());
    }
    if cfg.component_origin == ComponentOrigin::PadsCenter && catalog.is_none() {
        return Err(pick(
            lang,
            &[
                "component_origin = pads_center needs the table of packages that holds the offsets (--packages or --catalog)",
                "component_origin = pads_center necesita la tabla de encapsulados con los desfases (--packages o --catalog)",
                "component_origin = pads_center braucht die Gehäusetabelle mit den Versätzen (--packages oder --catalog)",
                "component_origin = pads_center a besoin du tableau des boîtiers qui contient les décalages (--packages ou --catalog)",
                "component_origin = pads_center richiede la tabella dei package con gli scostamenti (--packages o --catalog)",
                "component_origin = pads_center にはオフセットを持つパッケージ表が必要です（--packages または --catalog）",
                "component_origin = pads_center 需要包含偏移量的封装表（--packages 或 --catalog）",
                "component_origin = pads_center precisa da tabela de encapsulamentos com os desvios (--packages ou --catalog)",
            ],
        )
        .into());
    }
    let turns = cfg.rotation_table().map_err(|e| e.localized(lang))?;
    let defaults = cfg.part_defaults();
    for p in &mut board {
        let (place, rot) = crate::planner::machine_place(
            p,
            side,
            board_width_mm,
            origin_x_mm,
            turns.offset_for(&p.package),
        );
        let shift = catalog.map_or((0.0, 0.0), |c| {
            let props = c.resolve(p, &defaults);
            crate::planner::origin_shift(cfg, props.origin_dx_mm, props.origin_dy_mm, rot)
        });
        p.x = place.0 + shift.0;
        p.y = place.1 + shift.1;
        p.rotation = rot;
    }
    Ok(board)
}

/// The server has no field for the angle at which a part lies in its feeder, so a job that takes a part from a feeder with `rotation` other than 0 would put it down turned.
pub fn refuse_turned_feeders(
    parts: &[Part],
    feeders: &[FeederSpec],
    lang: Lang,
) -> Result<(), String> {
    let turned: Vec<&str> = feeders
        .iter()
        .filter(|f| f.enabled && f.tape_rotation.rem_euclid(360.0) != 0.0)
        .filter(|f| parts.iter().any(|p| p.key() == f.base.key()))
        .map(|f| f.base.id.as_str())
        .collect();
    if turned.is_empty() {
        return Ok(());
    }
    Err(say(
        lang,
        &[
            "the parts of the feeders {ids} lie turned (column rotation) and the server has no field for that angle: they would be put down turned",
            "las piezas de los alimentadores {ids} están giradas (columna rotation) y el servidor no tiene campo para ese ángulo: se colocarían giradas",
            "die Teile der Feeder {ids} liegen gedreht (Spalte rotation) und der Server hat kein Feld für diesen Winkel: sie würden gedreht abgesetzt",
            "les composants des distributeurs {ids} sont tournés (colonne rotation) et le serveur n'a pas de champ pour cet angle : ils seraient posés tournés",
            "i componenti degli alimentatori {ids} sono ruotati (colonna rotation) e il server non ha un campo per quell'angolo: verrebbero posati ruotati",
            "フィーダー {ids} の部品は回転した向きです（rotation 列）が、サーバーにはその角度の欄がありません：回転したまま実装されます",
            "供料器 {ids} 的元件是旋转放置的（rotation 列），而服务器没有该角度的字段：它们会被旋转着贴装",
            "os componentes dos alimentadores {ids} estão rodados (coluna rotation) e o servidor não tem campo para esse ângulo: seriam colocados rodados",
        ],
        &[("ids", turned.join(", "))],
    ))
}

/// The request that puts the table of feeders on the machine.
pub fn feeders_request(rows: &[FeederRow], replace: bool) -> Value {
    json!({
        "kind": "load_feeders",
        "replace": replace,
        "feeders": rows.iter().map(|r| json!({"slot": r.slot, "part": r.part, "count": r.count})).collect::<Vec<_>>(),
    })
}

/// What `placements` makes of a table of parts.
#[derive(Debug, Clone, PartialEq)]
pub struct Placements {
    /// The request of the job (`place`).
    pub request: Value,
    /// The references of the parts that no feeder holds: they are not in the request.
    pub unmatched: Vec<String>,
    /// How many parts are in the request.
    pub count: usize,
}

/// The request that places the parts: each part goes by the name of the feeder that holds its value and package. `offset` is where the origin of the board is on the bed.
pub fn placements(
    parts: &[Part],
    rows: &[FeederRow],
    offset: (f64, f64),
) -> Result<Placements, String> {
    if !(offset.0.is_finite() && offset.1.is_finite()) {
        return Err("the offset of the board is not a number".into());
    }
    let mut by_key: BTreeMap<&str, &str> = BTreeMap::new();
    for r in rows {
        by_key.entry(r.key.as_str()).or_insert(r.part.as_str());
    }
    let mut list = Vec::new();
    let mut unmatched = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for p in parts {
        let Some(name) = by_key.get(p.key().as_str()) else {
            unmatched.push(p.reference.clone());
            continue;
        };
        // a number that is not one would be written as null (the JSON of the server has no such number) and the part would go to a place of the server's choice
        if !(p.x.is_finite() && p.y.is_finite() && p.rotation.is_finite()) {
            return Err(format!(
                "the part {} has a position or a rotation that is not a number",
                p.reference
            ));
        }
        let reference = label(&p.reference, 32, "_-.");
        if !seen.insert(reference.clone()) {
            return Err(format!(
                "the reference {} is also {reference} for another part: the server wants every reference once",
                p.reference
            ));
        }
        list.push(json!({
            "ref": reference,
            "part": name,
            "x": p.x,
            "y": p.y,
            "rot": p.rotation,
            "side": if p.side == Side::Top { "top" } else { "bottom" },
        }));
    }
    if list.len() > MAX_PLACEMENTS {
        return Err(format!(
            "{} placements: a job of the server has up to {MAX_PLACEMENTS}",
            list.len()
        ));
    }
    let count = list.len();
    let mut request = json!({"kind": "place", "placements": list});
    if offset != (0.0, 0.0) {
        request["offset"] = json!({"x": offset.0, "y": offset.1});
    }
    Ok(Placements {
        request,
        unmatched,
        count,
    })
}

/// What the server says of a job.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct JobInfo {
    pub id: String,
    /// `queued`, `running`, `paused`, `done`, `failed` or `cancelled`.
    pub state: String,
    pub done: u64,
    pub total: u64,
    pub message: String,
    /// The hash the server made of what the job will do (64 lower case hexadecimal digits); empty when the server gives none or gives something else.
    pub toolpath_sha256: String,
    /// The hash that somebody authorised, and who; empty while nobody has.
    pub authorized_sha256: String,
    pub authorized_by: String,
}

/// Whether a text is a hash as the server writes it or a person types it: 64 hexadecimal digits.
pub fn is_server_hash(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| b.is_ascii_hexdigit())
}

/// A hash of an answer of the server, in lower case; empty when it is not one.
fn server_hash(v: &Value) -> String {
    v.as_str()
        .filter(|h| is_server_hash(h))
        .map_or_else(String::new, str::to_ascii_lowercase)
}

impl JobInfo {
    pub fn from_json(v: &Value) -> JobInfo {
        JobInfo {
            id: v["id"].as_str().unwrap_or("").to_string(),
            state: v["state"].as_str().unwrap_or("").to_string(),
            done: v["done"].as_u64().unwrap_or(0),
            total: v["total"].as_u64().unwrap_or(0),
            message: v["message"].as_str().unwrap_or("").to_string(),
            toolpath_sha256: server_hash(&v["toolpath_sha256"]),
            authorized_sha256: server_hash(&v["authorization"]["toolpath_sha256"]),
            authorized_by: v["authorization"]["by"]
                .as_str()
                .unwrap_or("")
                .chars()
                .filter(|c| !c.is_control())
                .take(80)
                .collect(),
        }
    }

    /// Whether the job has an authorization of the hash it has now.
    pub fn authorized(&self) -> bool {
        !self.toolpath_sha256.is_empty() && self.authorized_sha256 == self.toolpath_sha256
    }

    /// The hash of the server and who authorised it, in the language of the command.
    pub fn authorization_text(&self, lang: sc::Lang) -> String {
        if self.toolpath_sha256.is_empty() {
            let none: [&str; 8] = [
                "the server gives no hash for this job, so it cannot be authorised",
                "el servidor no da huella de este trabajo, así que no se puede autorizar",
                "der Server nennt keinen Hash dieses Auftrags, er kann nicht genehmigt werden",
                "le serveur ne donne pas d'empreinte pour ce travail : il ne peut pas être autorisé",
                "il server non dà l'impronta di questo lavoro: non si può autorizzare",
                "サーバーがこのジョブのハッシュを返さないため、承認できません",
                "服务器没有给出该作业的哈希，无法授权",
                "o servidor não dá a impressão deste trabalho, por isso não pode ser autorizado",
            ];
            return none[lang_index(lang)].to_string();
        }
        let who: [&str; 8] = if self.authorized() {
            [
                "authorised by {by}",
                "autorizado por {by}",
                "genehmigt von {by}",
                "autorisé par {by}",
                "autorizzato da {by}",
                "{by} が承認済み",
                "已由 {by} 授权",
                "autorizado por {by}",
            ]
        } else {
            [
                "not authorised",
                "sin autorizar",
                "nicht genehmigt",
                "non autorisé",
                "non autorizzato",
                "未承認",
                "未授权",
                "não autorizado",
            ]
        };
        format!(
            "toolpath_sha256 (server): {}, {}",
            self.toolpath_sha256,
            who[lang_index(lang)].replace("{by}", &self.authorized_by)
        )
    }

    pub fn finished(&self) -> bool {
        matches!(self.state.as_str(), "done" | "failed" | "cancelled")
    }

    pub fn percent(&self) -> u64 {
        // in 128 bits: a server that answers a huge count must not overflow the product
        (u128::from(self.done) * 100)
            .checked_div(u128::from(self.total))
            .map_or(0, |p| p.min(100) as u64)
    }

    /// One line for a person.
    pub fn line(&self) -> String {
        let mut out = format!(
            "{}: {}, {} of {} ({}%)",
            self.id,
            self.state,
            self.done,
            self.total,
            self.percent()
        );
        if !self.message.is_empty() {
            out.push_str(&format!(" - {}", self.message));
        }
        out
    }
}

/// What the operator can tell a job.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    Start,
    Pause,
    Resume,
    Cancel,
}

impl Order {
    fn word(self) -> &'static str {
        match self {
            Order::Start => "start",
            Order::Pause => "pause",
            Order::Resume => "resume",
            Order::Cancel => "cancel",
        }
    }
}

/// A machine of the server as `server-status` shows it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MachineInfo {
    pub id: String,
    pub plugin: String,
    pub state: String,
    /// The feeders the server holds: `(slot, part, count)`.
    pub feeders: Vec<FeederLine>,
}

impl MachineInfo {
    pub fn from_json(v: &Value) -> MachineInfo {
        let feeders = v["detail"]["feeders"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|f| {
                        (
                            whole_u32(&f["slot"]),
                            f["part"].as_str().unwrap_or("").to_string(),
                            f["count"].as_u64().unwrap_or(0),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        MachineInfo {
            id: v["id"].as_str().unwrap_or("").to_string(),
            plugin: v["plugin"].as_str().unwrap_or("").to_string(),
            state: v["state"].as_str().unwrap_or("").to_string(),
            feeders,
        }
    }
}

/// One feeder as the plugin lists it with `GET .../feeders`.
#[derive(Debug, Clone, PartialEq)]
pub struct FeederState {
    pub slot: u32,
    pub part: String,
    pub count: u64,
    pub empty: bool,
    /// Where the head picks from, with the calibration of the feeder counted in.
    pub x_mm: f64,
    pub y_mm: f64,
    /// The calibration of the feeder.
    pub offset: (f64, f64),
}

/// The feeders of the machine on the server: the slots that hold a part and the free ones.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FeederTable {
    pub slots: u32,
    pub feeders: Vec<FeederState>,
    pub free: Vec<u32>,
}

/// A whole number of the answer of the server that fits 32 bits; 0 for anything else (a number that is too large must not wrap round to another slot).
fn whole_u32(v: &Value) -> u32 {
    v.as_u64().and_then(|n| u32::try_from(n).ok()).unwrap_or(0)
}

impl FeederTable {
    pub fn from_json(v: &Value) -> FeederTable {
        let number = |f: &Value, k: &str| f[k].as_f64().unwrap_or(0.0);
        FeederTable {
            slots: whole_u32(&v["slots"]),
            feeders: v["feeders"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .map(|f| FeederState {
                            slot: whole_u32(&f["slot"]),
                            part: f["part"].as_str().unwrap_or("").to_string(),
                            count: f["count"].as_u64().unwrap_or(0),
                            empty: f["empty"].as_bool().unwrap_or(false),
                            x_mm: number(f, "x_mm"),
                            y_mm: number(f, "y_mm"),
                            offset: (number(&f["offset_mm"], "x"), number(&f["offset_mm"], "y")),
                        })
                        .collect()
                })
                .unwrap_or_default(),
            free: v["free"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_u64)
                        .filter_map(|n| u32::try_from(n).ok())
                        .collect()
                })
                .unwrap_or_default(),
        }
    }

    /// How many feeders hold no parts.
    pub fn empty_count(&self) -> usize {
        self.feeders
            .iter()
            .filter(|f| f.empty || f.count == 0)
            .count()
    }

    /// The table for a person: a line that sums it up and a line for each feeder.
    pub fn text(&self) -> String {
        let mut out = format!(
            "{} of {} slots hold a part, {} are free, {} are empty\n",
            self.feeders.len(),
            self.slots,
            self.free.len(),
            self.empty_count()
        );
        for f in &self.feeders {
            out.push_str(&format!(
                "slot {}: {}, {} left{}, picked at {:.2},{:.2} mm",
                f.slot,
                f.part,
                f.count,
                if f.count == 0 { " (empty)" } else { "" },
                f.x_mm,
                f.y_mm
            ));
            if f.offset != (0.0, 0.0) {
                out.push_str(&format!(
                    ", calibrated by {:.3},{:.3} mm",
                    f.offset.0, f.offset.1
                ));
            }
            out.push('\n');
        }
        out
    }

    /// The table as `slot,part,count,x_mm,y_mm,offset_x_mm,offset_y_mm`.
    pub fn csv(&self) -> String {
        let mut out = String::from("slot,part,count,x_mm,y_mm,offset_x_mm,offset_y_mm\n");
        for f in &self.feeders {
            out.push_str(&format!(
                "{},{},{},{:.3},{:.3},{:.3},{:.3}\n",
                f.slot,
                crate::parts::csv_field(&f.part),
                f.count,
                f.x_mm,
                f.y_mm,
                f.offset.0,
                f.offset.1
            ));
        }
        out
    }
}

/// What a calibration of the plugin is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Calibrate {
    Feeder,
    Nozzle,
    Camera,
}

impl Calibrate {
    pub fn parse(text: &str) -> Option<Calibrate> {
        match text.trim().to_ascii_lowercase().as_str() {
            "feeder" => Some(Calibrate::Feeder),
            "nozzle" => Some(Calibrate::Nozzle),
            "camera" => Some(Calibrate::Camera),
            _ => None,
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Calibrate::Feeder => "feeder",
            Calibrate::Nozzle => "nozzle",
            Calibrate::Camera => "camera",
        }
    }
}

/// The request of a calibration job: the target of a feeder is its slot (1 to 200) and the one of a nozzle or a camera is a name; the offset (up to 5 mm on each axis) is the one the request
/// brings, because the simulated machine of the server measures nothing. A request that the plugin would refuse is refused here, with the reason.
pub fn calibrate_request(
    what: Calibrate,
    target: &str,
    offset: (f64, f64),
) -> Result<Value, String> {
    let target = target.trim();
    if what == Calibrate::Feeder {
        let slot = target
            .parse::<u32>()
            .ok()
            .filter(|s| (1..=MAX_SLOTS).contains(s));
        if slot.is_none() {
            return Err(format!(
                "the target of a feeder is its slot, 1 to {MAX_SLOTS}"
            ));
        }
    } else if !label_ok(target, 64, "_-./+:") {
        return Err("the target is a name of up to 64 letters, digits and _-./+:".into());
    }
    for (axis, v) in [("x", offset.0), ("y", offset.1)] {
        if !v.is_finite() || v.abs() > MAX_OFFSET_MM {
            return Err(format!(
                "the offset on {axis} is a number from -{MAX_OFFSET_MM} to {MAX_OFFSET_MM} mm"
            ));
        }
    }
    Ok(json!({
        "kind": "calibrate", "what": what.word(), "target": target,
        "offset_mm": {"x": offset.0, "y": offset.1},
    }))
}

/// The `place` request as a dry run: it is planned and checked like any other, and the head of the simulated machine goes through it without taking a part off a feeder.
pub fn dry_run(mut request: Value) -> Value {
    if request.is_object() {
        request["dry_run"] = Value::Bool(true);
    }
    request
}

/// The body of a request that declares or refills one slot at once (`PUT .../feeders`).
pub fn feeder_body(slot: u32, part: &str, count: u64) -> Result<Value, String> {
    if !(1..=MAX_SLOTS).contains(&slot) {
        return Err(format!("the slot is a whole number from 1 to {MAX_SLOTS}"));
    }
    if !label_ok(part, 64, "_-./+:") {
        return Err("the part is a name of up to 64 letters, digits and _-./+:".into());
    }
    if count > MAX_COUNT {
        return Err(format!("the count is a whole number from 0 to {MAX_COUNT}"));
    }
    Ok(json!({"slot": slot, "part": part, "count": count}))
}

/// The body of a request that empties one slot (`PUT .../feeders`).
pub fn clear_body(slot: u32) -> Result<Value, String> {
    if !(1..=MAX_SLOTS).contains(&slot) {
        return Err(format!("the slot is a whole number from 1 to {MAX_SLOTS}"));
    }
    Ok(json!({"slot": slot, "clear": true}))
}

/// The machine of the server and the way to it.
pub struct Remote<T: Transport> {
    pub transport: T,
    pub machine: String,
    /// How many times a request that did not get an answer is tried (1 to 10). The link of the common client tries again by itself, so the commands set 1 for it.
    pub attempts: u32,
    /// The language in which the refusals of the server are told when the table of the common client has their code.
    pub lang: sc::Lang,
}

impl<T: Transport> Remote<T> {
    pub fn new(transport: T, target: &Target) -> Remote<T> {
        Remote {
            transport,
            machine: target.machine.clone(),
            attempts: target.attempts.clamp(1, 10),
            lang: sc::Lang::En,
        }
    }

    /// Tells the refusals in the language of a code (`es`, `pt`, ...); a language the suite does not have leaves English.
    pub fn speak(&mut self, code: &str) {
        self.lang = sc::Lang::from_tag(code).unwrap_or(sc::Lang::En);
    }

    /// What a refusal says: the code and the detail of the server and, when the language is not English and the code is one the server has, the text of the code in that language first.
    pub fn refusal(&self, status: u16, body: &Value) -> String {
        let line = error_text(status, body);
        if let Some(text) = body["error"]
            .as_str()
            .and_then(|c| authorization_refusal(c, self.lang))
        {
            return format!("{text} [{line}]");
        }
        match body["error"].as_str() {
            Some(code) if self.lang != sc::Lang::En && sc::lookup(code).is_some() => {
                format!("{} [{line}]", sc::text_for(code, self.lang))
            }
            _ => line,
        }
    }

    /// One request. A request that gets no answer is tried again (up to `attempts` times in all); an answer, whatever it says, is final. Only an answer of 200 or 201 is a success.
    fn ok(&mut self, method: &str, path: &str, body: Option<&Value>) -> Result<Value, String> {
        let mut last = String::new();
        for _ in 0..self.attempts.max(1) {
            match self.transport.call(method, path, body) {
                Ok((200 | 201, v)) => return Ok(v),
                Ok((status, v)) => return Err(self.refusal(status, &v)),
                Err(e) => last = e,
            }
        }
        Err(last)
    }

    /// The machines of the server.
    pub fn machines(&mut self) -> Result<Vec<MachineInfo>, String> {
        let v = self.ok("GET", "/api/v1/work/machines", None)?;
        Ok(v["machines"]
            .as_array()
            .map(|a| a.iter().map(MachineInfo::from_json).collect())
            .unwrap_or_default())
    }

    /// The machine of the settings, as the server lists it.
    pub fn machine(&mut self) -> Result<MachineInfo, String> {
        let id = self.machine.clone();
        self.machines()?
            .into_iter()
            .find(|m| m.id == id)
            .ok_or_else(|| format!("the server has no machine {id}"))
    }

    /// Makes a job, starts it and reads it until it is over or `max_polls` readings were got; `wait` is called between two readings. Gives the last reading.
    pub fn run_job(
        &mut self,
        name: &str,
        request: &Value,
        max_polls: u32,
        wait: &mut dyn FnMut(),
    ) -> Result<JobInfo, String> {
        let job = self.create(name, request)?;
        self.order(&job.id, Order::Start)?;
        self.follow(&job.id, max_polls, &mut |_| {}, wait)
    }

    /// `run_job` that a general stop can end. `stop` is asked before the job is started and between the readings: once it says so, the job is not started, or the server is asked to cancel
    /// the one that was. Gives None then; an error says when the server did not take the cancel.
    pub fn run_job_unless(
        &mut self,
        name: &str,
        request: &Value,
        max_polls: u32,
        wait: &mut dyn FnMut(),
        stop: &dyn Fn() -> bool,
    ) -> Result<Option<JobInfo>, String> {
        let job = self.create(name, request)?;
        if stop() {
            return self.cancel_for_stop(&job.id);
        }
        // a start that got no answer may have arrived, so the stop is looked at before the answer of the start
        let started = self.order(&job.id, Order::Start);
        if stop() {
            return self.cancel_for_stop(&job.id);
        }
        started?;
        let mut polls = 0;
        loop {
            let read = self.job(&job.id);
            polls += 1;
            let over = matches!(&read, Ok(j) if j.finished());
            if stop() && !over {
                return self.cancel_for_stop(&job.id);
            }
            let last = read?;
            if over || polls >= max_polls {
                return Ok(Some(last));
            }
            wait();
            if stop() {
                return self.cancel_for_stop(&job.id);
            }
        }
    }

    /// Cancels the job of a stop. When the server does not take the cancel, the machine itself is told to stop and the cancel is asked once more.
    fn cancel_for_stop(&mut self, id: &str) -> Result<Option<JobInfo>, String> {
        let why = match self.order(id, Order::Cancel) {
            Ok(_) => return Ok(None),
            Err(why) => why,
        };
        let told = self.stop_machine();
        // the stop of the machine ends its job, and then the cancel has nothing left to take
        if self.order(id, Order::Cancel).is_ok() || matches!(self.job(id), Ok(j) if j.finished()) {
            return Ok(None);
        }
        Err(format!(
            "the server did not take the cancel of the job {id}: {why}\n{}\n{}",
            self.machine_stop_said(told),
            self.still_running(id)
        ))
    }

    /// The stop of the machine on the server (`POST /machines/{id}/stop`): true when an order left for it. A server of an earlier version does not know a
    /// machine of this kind there, which is an error.
    pub fn stop_machine(&mut self) -> Result<bool, String> {
        let path = format!("/api/v1/machines/{}/stop", checked_id(&self.machine)?);
        let answer = self.ok("POST", &path, None)?;
        Ok(matches!(
            answer["outcome"].as_str(),
            Some("stopped" | "asked")
        ))
    }

    fn machine_stop_said(&self, told: Result<bool, String>) -> String {
        const SENT: [&str; 8] = [
            "the stop of the machine was sent too: if it still moves, use its physical stop",
            "también se envió la parada de la máquina: si sigue moviéndose, use su parada física",
            "der Stopp der Maschine wurde auch gesendet: bewegt sie sich noch, den Not-Aus der Maschine benutzen",
            "l'arrêt de la machine a aussi été envoyé : si elle bouge encore, utilisez son arrêt physique",
            "è stato inviato anche l'arresto della macchina: se si muove ancora, usare il suo arresto fisico",
            "機械の停止指令も送信しました。まだ動く場合は本体の非常停止を使用してください",
            "也已发送机器停止指令：如果机器仍在运动，请使用实体急停",
            "a paragem da máquina também foi enviada: se ainda se mexer, use a paragem física",
        ];
        const NOT_SENT: [&str; 8] = [
            "the stop of the machine did not get through either: use its physical stop now",
            "la parada de la máquina tampoco llegó: use ya su parada física",
            "auch der Stopp der Maschine kam nicht an: jetzt den Not-Aus der Maschine benutzen",
            "l'arrêt de la machine n'est pas passé non plus : utilisez son arrêt physique maintenant",
            "nemmeno l'arresto della macchina è arrivato: usare subito il suo arresto fisico",
            "機械の停止指令も届きませんでした。直ちに本体の非常停止を使用してください",
            "机器停止指令也未送达：请立即使用实体急停",
            "a paragem da máquina também não chegou: use já a paragem física",
        ];
        let said = if matches!(told, Ok(true)) {
            SENT
        } else {
            NOT_SENT
        };
        said[lang_index(self.lang)].to_string()
    }

    fn feeders_path(&self) -> String {
        format!("/api/v1/work/machines/{}/feeders", self.machine)
    }

    /// The feeders the machine holds, with where each is picked from and its calibration (`GET .../feeders`).
    pub fn feeders_table(&mut self) -> Result<FeederTable, String> {
        let path = self.feeders_path();
        Ok(FeederTable::from_json(&self.ok("GET", &path, None)?))
    }

    /// Declares or refills one slot at once, with no job (`PUT .../feeders`); the machine must not be running a job. The answer is the table after the change.
    pub fn set_feeder(&mut self, slot: u32, part: &str, count: u64) -> Result<FeederTable, String> {
        let body = feeder_body(slot, part, count)?;
        let path = self.feeders_path();
        Ok(FeederTable::from_json(&self.ok(
            "PUT",
            &path,
            Some(&body),
        )?))
    }

    /// Empties one slot at once.
    pub fn clear_feeder(&mut self, slot: u32) -> Result<FeederTable, String> {
        let body = clear_body(slot)?;
        let path = self.feeders_path();
        Ok(FeederTable::from_json(&self.ok(
            "PUT",
            &path,
            Some(&body),
        )?))
    }

    /// Prepares a job on the machine (it waits, queued, until it is started).
    pub fn create(&mut self, name: &str, request: &Value) -> Result<JobInfo, String> {
        let body = json!({"machine": self.machine, "request": request, "name": name, "app": APP});
        Ok(JobInfo::from_json(&self.ok(
            "POST",
            "/api/v1/work/jobs",
            Some(&body),
        )?))
    }

    pub fn job(&mut self, id: &str) -> Result<JobInfo, String> {
        let id = checked_id(id)?;
        Ok(JobInfo::from_json(&self.ok(
            "GET",
            &format!("/api/v1/work/jobs/{id}"),
            None,
        )?))
    }

    pub fn order(&mut self, id: &str, what: Order) -> Result<JobInfo, String> {
        if what == Order::Start {
            return self.start(id, None);
        }
        let id = checked_id(id)?;
        let path = format!("/api/v1/work/jobs/{id}/{}", what.word());
        Ok(JobInfo::from_json(&self.ok("POST", &path, None)?))
    }

    /// Starts a job. With `shown`, the hash of the server that the person saw goes with the start, and the server refuses it (`stale_authorization`) when the job is not that one. When the
    /// server wants an authorization first, the refusal says how to give it and with which hash.
    pub fn start(&mut self, id: &str, shown: Option<&str>) -> Result<JobInfo, String> {
        let id = checked_id(id)?;
        let body = match shown {
            Some(h) => Some(json!({"toolpath_sha256": checked_hash(h)?})),
            None => None,
        };
        let path = format!("/api/v1/work/jobs/{id}/start");
        let mut last = String::new();
        for _ in 0..self.attempts.max(1) {
            match self.transport.call("POST", &path, body.as_ref()) {
                Ok((200 | 201, v)) => return Ok(JobInfo::from_json(&v)),
                Ok((status, v)) => {
                    let mut why = self.refusal(status, &v);
                    if v["error"].as_str() == Some("authorization_required") {
                        if let Ok(job) = self.job(id) {
                            why.push_str(&format!(
                                "\n{}\nserver-job {id} --authorize {}\nserver-job {id} --start --hash {}",
                                job.authorization_text(self.lang),
                                job.toolpath_sha256,
                                job.toolpath_sha256
                            ));
                        }
                    }
                    return Err(why);
                }
                Err(e) => last = e,
            }
        }
        Err(last)
    }

    /// Authorises a queued job with the hash that was shown to the person. The job is asked for first: when the hash of the server is no longer the one shown, nothing is authorised; the
    /// server checks it again, so a job that changes in between is refused there too. The text that is sent is the one that was shown, never one read after it.
    pub fn authorize(&mut self, id: &str, shown: &str) -> Result<JobInfo, String> {
        let shown = checked_hash(shown)?;
        let now = self.job(id)?;
        if now.toolpath_sha256 != shown {
            let why = json!({"error": "stale_authorization"});
            return Err(format!(
                "{}\n{}",
                self.refusal(409, &why),
                now.authorization_text(self.lang)
            ));
        }
        let id = checked_id(id)?;
        let body = json!({"toolpath_sha256": shown});
        Ok(JobInfo::from_json(&self.ok(
            "POST",
            &format!("/api/v1/work/jobs/{id}/authorize"),
            Some(&body),
        )?))
    }

    /// Asks for the job until it is over or `max_polls` answers were got; `seen` gets every answer and `wait` is called between two. Returns the last answer.
    pub fn follow(
        &mut self,
        id: &str,
        max_polls: u32,
        seen: &mut dyn FnMut(&JobInfo),
        wait: &mut dyn FnMut(),
    ) -> Result<JobInfo, String> {
        let mut last = self.job(id)?;
        seen(&last);
        let mut polls = 1;
        let mut lost = 0;
        while !last.finished() && polls < max_polls {
            wait();
            polls += 1;
            match self.job(id) {
                Ok(job) => {
                    lost = 0;
                    last = job;
                    seen(&last);
                }
                Err(e) => {
                    lost += 1;
                    if lost >= FOLLOW_LOST || polls >= max_polls {
                        return Err(format!("{e}\n{}", self.still_running(id)));
                    }
                }
            }
        }
        Ok(last)
    }

    /// Asks for a job until it is in `wanted` or over, at most `polls` more times; `first` is what the order answered. Returns the last answer.
    pub fn settle(
        &mut self,
        first: JobInfo,
        wanted: &str,
        polls: u32,
        wait: &mut dyn FnMut(),
    ) -> Result<JobInfo, String> {
        let mut last = first;
        for _ in 0..polls {
            if last.state == wanted || last.finished() {
                break;
            }
            wait();
            last = self.job(&last.id)?;
        }
        Ok(last)
    }

    /// What is said of a job that is left unfollowed.
    pub fn still_running(&self, id: &str) -> String {
        const SAID: [&str; 8] = [
            "job {id} may still be running: look with server-status {id}",
            "el trabajo {id} puede seguir en marcha: mírelo con server-status {id}",
            "Auftrag {id} läuft möglicherweise noch: mit server-status {id} prüfen",
            "le travail {id} est peut-être toujours en cours : voir avec server-status {id}",
            "il lavoro {id} può essere ancora in corso: controllare con server-status {id}",
            "ジョブ {id} はまだ実行中の可能性があります。server-status {id} で確認してください",
            "作业 {id} 可能仍在运行：请用 server-status {id} 查看",
            "o trabalho {id} pode continuar em curso: veja com server-status {id}",
        ];
        SAID[lang_index(self.lang)].replace("{id}", id)
    }
}

fn checked_hash(text: &str) -> Result<String, String> {
    let text = text.trim();
    if is_server_hash(text) {
        Ok(text.to_ascii_lowercase())
    } else {
        Err("the hash of a job is the 64 hexadecimal digits that the server shows".into())
    }
}

fn checked_id(id: &str) -> Result<&str, String> {
    if safe_segment(id) {
        Ok(id)
    } else {
        Err("the id of the job has characters that cannot go into a request".into())
    }
}

/// A feeder of a `load_feeders` request: the slot, the part and how many.
type FeederLine = (u32, String, u64);
/// The feeders of a request and whether they replace the table.
type Loading = (Vec<FeederLine>, bool);
/// A placement of a request: the reference and the part.
type Placed = (String, String);
/// A refusal: the status, the code and what is wrong.
type Refusal = (u16, &'static str, String);

/// A calibration of a request: what, of which target, the slot when it is a feeder, and the offset.
type Calibration = (String, String, Option<u32>, (f64, f64));

#[derive(Debug, Clone)]
enum Work {
    Load {
        feeders: Vec<FeederLine>,
        replace: bool,
    },
    Place {
        placements: Vec<Placed>,
        dry: bool,
    },
    Calibrate(Calibration),
}

#[derive(Debug, Clone)]
struct SimJob {
    id: String,
    machine: String,
    name: String,
    state: &'static str,
    done: u64,
    total: u64,
    message: String,
    work: Work,
    /// The hash of the job and the one somebody authorised.
    hash: String,
    authorized: Option<String>,
}

/// The hash the server in memory gives a job: SHA-256 of the plugin, the machine and the request with the keys of every object in order. It stands for the one of the server; this
/// program only ever copies it from the answers.
fn sim_hash(machine: &str, request: &Value) -> String {
    crate::sha256::sha256_hex(format!("pnp\0{machine}\0{request}").as_bytes())
}

impl SimJob {
    fn view(&self) -> Value {
        json!({
            "id": self.id, "machine": self.machine, "plugin": "pnp", "name": self.name,
            "state": self.state, "done": self.done, "total": self.total,
            "percent": JobInfo::from_json(&json!({"done": self.done, "total": self.total})).percent(),
            "message": self.message,
            "dry_run": matches!(self.work, Work::Place { dry: true, .. }),
            "toolpath_sha256": self.hash,
            "authorization": self.authorized.as_ref().map(|h| json!({"by": "sim", "at": 0, "toolpath_sha256": h})),
        })
    }
}

/// A process of a board as the server keeps it, so that several programs see its phases.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptProcess {
    pub id: String,
    pub name: String,
    pub job: Option<String>,
    /// A change names the revision it read; the server refuses an older one.
    pub revision: u64,
    pub process: Process,
}

impl KeptProcess {
    /// Reads what the server answered with the rules of a process file and of a saved state; a text that would break a line of either is refused.
    pub fn from_json(v: &Value) -> Result<KeptProcess, String> {
        let bad = || "the server sent a process that cannot be read".to_string();
        let plain = |v: &Value| {
            v.as_str()
                .filter(|t| !t.chars().any(|c| c.is_control() || c == '|' || c == ','))
                .map(str::to_string)
        };
        let id = v["id"]
            .as_str()
            .filter(|i| safe_segment(i))
            .ok_or_else(bad)?;
        let name = v["name"]
            .as_str()
            .filter(|n| !n.chars().any(char::is_control))
            .ok_or_else(bad)?;
        let job = v["job"]
            .as_str()
            .filter(|j| !j.chars().any(char::is_control))
            .map(str::to_string);
        let phases = v["phases"]
            .as_array()
            .filter(|p| p.len() <= crate::process::MAX_PHASES)
            .ok_or_else(bad)?;
        let mut file = String::new();
        let mut state = String::new();
        for phase in phases {
            let title = plain(&phase["name"]).ok_or_else(bad)?;
            let list = |key: &str| -> Result<String, String> {
                let empty = Vec::new();
                let items = phase[key].as_array().unwrap_or(&empty);
                let words: Option<Vec<String>> = items.iter().map(plain).collect();
                Ok(words.ok_or_else(bad)?.join(", "))
            };
            let at = plain(&phase["state"]).ok_or_else(bad)?;
            file.push_str(&format!("phase = {title} | {}\n", list("tasks")?));
            state.push_str(&format!("{title} | {at} | {}\n", list("loadout")?));
        }
        let mut process = Process::parse(&file).map_err(|e| e.localized(crate::error::Lang::En))?;
        process.resume(&state)?;
        Ok(KeptProcess {
            id: id.to_string(),
            name: name.to_string(),
            job,
            revision: v["revision"].as_u64().ok_or_else(bad)?,
            process,
        })
    }

    /// One line for a person: the id, the revision, the phases done and the name.
    pub fn line(&self) -> String {
        let (done, total) = self.process.progress();
        let job = match &self.job {
            Some(j) => format!(" (job {j})"),
            None => String::new(),
        };
        format!(
            "{}  revision {}  {done}/{total} phases done  {}{job}",
            self.id, self.revision, self.name
        )
    }
}

/// The body that keeps a process; `revision` is the one that was read, for a change.
pub fn process_body(
    name: &str,
    job: Option<&str>,
    process: &Process,
    revision: Option<u64>,
) -> Value {
    let phases: Vec<Value> = process
        .phases
        .iter()
        .map(|p| {
            let tasks: Vec<String> = p.tasks.iter().map(|t| t.word()).collect();
            json!({"name": p.name, "tasks": tasks, "state": p.state.word(), "loadout": p.loadout})
        })
        .collect();
    let mut body = json!({"name": name, "phases": phases});
    if let Some(job) = job {
        body["job"] = json!(job);
    }
    if let Some(revision) = revision {
        body["revision"] = json!(revision);
    }
    body
}

impl<T: Transport> Remote<T> {
    /// The processes the server keeps.
    pub fn processes(&mut self) -> Result<Vec<KeptProcess>, String> {
        let v = self.ok("GET", "/api/v1/pnp/processes", None)?;
        let empty = Vec::new();
        v["processes"]
            .as_array()
            .unwrap_or(&empty)
            .iter()
            .map(KeptProcess::from_json)
            .collect()
    }

    pub fn process(&mut self, id: &str) -> Result<KeptProcess, String> {
        let path = format!("/api/v1/pnp/processes/{}", checked_id(id)?);
        KeptProcess::from_json(&self.ok("GET", &path, None)?)
    }

    /// Keeps a new process. A request that got no answer is not sent again: it may have arrived.
    pub fn add_process(
        &mut self,
        name: &str,
        job: Option<&str>,
        process: &Process,
    ) -> Result<KeptProcess, String> {
        let body = process_body(name, job, process, None);
        match self
            .transport
            .call("POST", "/api/v1/pnp/processes", Some(&body))?
        {
            (200 | 201, v) => KeptProcess::from_json(&v),
            (status, v) => Err(self.refusal(status, &v)),
        }
    }

    /// Changes a process that was read at `revision`.
    pub fn change_process(
        &mut self,
        id: &str,
        revision: u64,
        name: &str,
        job: Option<&str>,
        process: &Process,
    ) -> Result<KeptProcess, String> {
        let path = format!("/api/v1/pnp/processes/{}", checked_id(id)?);
        let body = process_body(name, job, process, Some(revision));
        KeptProcess::from_json(&self.ok("PUT", &path, Some(&body))?)
    }
}

/// A server in memory with `pnp` machines: it checks the requests with the rules of the plugin (slots from 1 to 200, names of up to 64 letters, digits and `_-./+:`, counts up to 100000,
/// a reference once, the stock of the parts) and carries a placement job out, one part for each time the job is read while it runs.
pub struct SimServer {
    machines: BTreeMap<String, BTreeMap<u32, (String, u64)>>,
    /// The calibration of each feeder of each machine, and the calibrations that were made (`what:target`).
    offsets: BTreeMap<String, BTreeMap<u32, (f64, f64)>>,
    calibrations: BTreeMap<String, Vec<String>>,
    jobs: Vec<SimJob>,
    next: u64,
    /// How many placements a running job makes each time it is read (1 by default).
    pub steps_per_read: u64,
    /// The requests that came in, `METHOD path`, in order.
    pub log: Vec<String>,
    /// Whether a job starts only with an authorization of its hash (`work_require_authorization` of the server; off by default).
    pub require_authorization: bool,
    /// Whether the token of the program carries the scope `jobs:authorize` (a token of the template `phoenix` never does).
    pub may_authorize: bool,
    refuse: Option<(u16, Value)>,
    drop_calls: u32,
    /// The processes kept, as the server answers them.
    processes: Vec<Value>,
}

impl SimServer {
    pub fn new(machine_ids: &[&str]) -> SimServer {
        SimServer {
            machines: machine_ids
                .iter()
                .map(|m| ((*m).to_string(), BTreeMap::new()))
                .collect(),
            offsets: BTreeMap::new(),
            calibrations: BTreeMap::new(),
            jobs: Vec::new(),
            next: 1,
            steps_per_read: 1,
            log: Vec::new(),
            require_authorization: false,
            may_authorize: true,
            refuse: None,
            drop_calls: 0,
            processes: Vec::new(),
        }
    }

    /// The job is changed behind the back of the program: it keeps its id and gets another hash, and an authorization of the old one is no longer of it. The real server makes the hash
    /// once; this stands for a job that is not the one that was shown.
    pub fn change_job(&mut self, id: &str) -> bool {
        match self.find(id) {
            Some(at) => {
                let old = self.jobs[at].hash.clone();
                self.jobs[at].hash = crate::sha256::sha256_hex(format!("changed {old}").as_bytes());
                true
            }
            None => false,
        }
    }

    fn authorize(&mut self, at: usize, body: Option<&Value>) -> Result<(u16, Value), String> {
        if !self.may_authorize {
            return Self::error(
                403,
                "forbidden_scope",
                "the token does not carry the scope jobs:authorize",
            );
        }
        let hash = body.and_then(|b| b["toolpath_sha256"].as_str());
        let Some(hash) = hash.filter(|h| is_server_hash(h)) else {
            return Self::error(
                400,
                "bad_request",
                "toolpath_sha256 is 64 hexadecimal digits",
            );
        };
        if self.jobs[at].state != "queued" {
            return Self::error(409, "not_ready", "");
        }
        if !self.jobs[at].hash.eq_ignore_ascii_case(hash) {
            return Self::error(409, "stale_authorization", "");
        }
        self.jobs[at].authorized = Some(self.jobs[at].hash.clone());
        Ok((200, self.jobs[at].view()))
    }

    /// What stands in the way of a start: a hash named by the start that is not the one of the job, or the authorization that is wanted and not there.
    fn start_refusal(&self, at: usize, body: Option<&Value>) -> Option<&'static str> {
        let job = &self.jobs[at];
        if job.state != "queued" {
            return None;
        }
        if let Some(h) = body.and_then(|b| b["toolpath_sha256"].as_str()) {
            if !job.hash.eq_ignore_ascii_case(h)
                || job.authorized.as_ref().is_some_and(|a| *a != job.hash)
            {
                return Some("stale_authorization");
            }
        }
        if self.require_authorization && job.authorized.as_ref() != Some(&job.hash) {
            return Some("authorization_required");
        }
        None
    }

    /// The next request is answered with this status and body (a refusal such as 401).
    pub fn refuse_next(&mut self, status: u16, body: Value) {
        self.refuse = Some((status, body));
    }

    /// The next `n` requests get no answer (the network failed).
    pub fn drop_next(&mut self, n: u32) {
        self.drop_calls = n;
    }

    /// What a feeder of a machine holds: the part and how many are left.
    pub fn feeder(&self, machine: &str, slot: u32) -> Option<(String, u64)> {
        self.machines.get(machine)?.get(&slot).cloned()
    }

    /// The calibration of a feeder of a machine, when it has one.
    pub fn feeder_offset(&self, machine: &str, slot: u32) -> Option<(f64, f64)> {
        self.offsets.get(machine)?.get(&slot).copied()
    }

    /// The calibrations a machine has been through, as `what:target`, in order.
    pub fn calibrations(&self, machine: &str) -> Vec<String> {
        self.calibrations.get(machine).cloned().unwrap_or_default()
    }

    fn feeders_view(&self, machine: &str) -> Value {
        let held = &self.machines[machine];
        let offsets = self.offsets.get(machine);
        let mut feeders = Vec::new();
        let mut free = Vec::new();
        for slot in 1..=MAX_SLOTS {
            let (dx, dy) = offsets
                .and_then(|o| o.get(&slot))
                .copied()
                .unwrap_or((0.0, 0.0));
            match held.get(&slot) {
                Some((part, count)) => feeders.push(json!({
                    "slot": slot, "part": part, "count": count, "empty": *count == 0,
                    "x_mm": 20.0 + 10.0 * f64::from(slot - 1) + dx, "y_mm": -30.0 + dy,
                    "offset_mm": {"x": dx, "y": dy},
                })),
                None => free.push(slot),
            }
        }
        json!({"slots": MAX_SLOTS, "feeders": feeders, "free": free})
    }

    fn set_feeder(&mut self, machine: &str, body: &Value) -> Result<(u16, Value), String> {
        if self.busy(machine) {
            return Self::error(409, "machine_busy", machine);
        }
        let Some(slot) = body["slot"]
            .as_u64()
            .filter(|s| (1..=u64::from(MAX_SLOTS)).contains(s))
        else {
            return Self::error(
                422,
                "bad_plugin_request",
                &format!("slot is a whole number from 1 to {MAX_SLOTS}"),
            );
        };
        let slot = slot as u32;
        match body.get("clear") {
            None => match parse_load(&json!({"feeders": [body]})) {
                Ok((list, _)) => {
                    let (_, part, count) = list.into_iter().next().expect("one feeder");
                    if let Some(held) = self.machines.get_mut(machine) {
                        held.insert(slot, (part, count));
                    }
                }
                Err(why) => return Self::error(422, "bad_plugin_request", &why),
            },
            Some(Value::Bool(true)) => {
                if let Some(held) = self.machines.get_mut(machine) {
                    held.remove(&slot);
                }
            }
            Some(_) => return Self::error(422, "bad_plugin_request", "clear is true"),
        }
        Ok((200, self.feeders_view(machine)))
    }

    fn parse_calibrate(request: &Value) -> Result<Calibration, String> {
        let what = match request["what"].as_str() {
            Some(w @ ("feeder" | "nozzle" | "camera")) => w,
            _ => return Err("what is `feeder`, `nozzle` or `camera`".into()),
        };
        let target = match &request["target"] {
            Value::String(t) => t.clone(),
            Value::Number(n) => n.to_string(),
            _ => {
                return Err(
                    "target is the slot of the feeder or the name of the nozzle or the camera"
                        .into(),
                )
            }
        };
        let slot = if what == "feeder" {
            let slot = target
                .parse::<u32>()
                .ok()
                .filter(|s| (1..=MAX_SLOTS).contains(s));
            if slot.is_none() {
                return Err(format!(
                    "the target of a feeder is its slot, 1 to {MAX_SLOTS}"
                ));
            }
            slot
        } else if label_ok(&target, 64, "_-./+:") {
            None
        } else {
            return Err("target is a name of up to 64 letters, digits and _-./+:".into());
        };
        if request.get("offset_mm").is_some_and(|o| !o.is_object()) {
            return Err("offset_mm is {\"x\": .., \"y\": ..}".into());
        }
        let axis = |key: &str| -> Result<f64, String> {
            match request["offset_mm"].get(key) {
                None => Ok(0.0),
                Some(v) => match v.as_f64() {
                    Some(n) if n.is_finite() && n.abs() <= MAX_OFFSET_MM => Ok(n),
                    _ => Err(format!(
                        "offset_mm.{key} is a number from -{MAX_OFFSET_MM} to {MAX_OFFSET_MM}"
                    )),
                },
            }
        };
        Ok((what.to_string(), target, slot, (axis("x")?, axis("y")?)))
    }

    fn error(status: u16, code: &str, detail: &str) -> Result<(u16, Value), String> {
        Ok((status, json!({"error": code, "detail": detail})))
    }

    fn busy(&self, machine: &str) -> bool {
        self.jobs
            .iter()
            .any(|j| j.machine == machine && matches!(j.state, "running" | "paused"))
    }

    fn machine_view(&self, id: &str) -> Value {
        let feeders: Vec<Value> = self.machines[id]
            .iter()
            .map(|(slot, (part, count))| json!({"slot": slot, "part": part, "count": count}))
            .collect();
        json!({
            "id": id, "name": id, "plugin": "pnp",
            "state": if self.busy(id) { "busy" } else { "idle" },
            "detail": {"feeders": feeders, "calibrations": self.calibrations.get(id).cloned().unwrap_or_default()},
        })
    }

    fn create(&mut self, body: &Value) -> Result<(u16, Value), String> {
        let machine = body["machine"].as_str().unwrap_or("");
        if !self.machines.contains_key(machine) {
            return Self::error(404, "unknown_machine", machine);
        }
        let request = &body["request"];
        let work = match request["kind"].as_str() {
            Some("load_feeders") => match parse_load(request) {
                Ok((feeders, replace)) => Work::Load { feeders, replace },
                Err(why) => return Self::error(400, "bad_request", &why),
            },
            Some("calibrate") => match Self::parse_calibrate(request) {
                Ok(c) => Work::Calibrate(c),
                Err(why) => return Self::error(400, "bad_request", &why),
            },
            Some("place") => {
                let dry = match (
                    request.get("dry_run"),
                    request.get("options").and_then(|o| o.get("dry_run")),
                ) {
                    (None, None) => false,
                    (Some(Value::Bool(b)), None) | (None, Some(Value::Bool(b))) => *b,
                    (Some(Value::Bool(a)), Some(Value::Bool(b))) => *a || *b,
                    _ => return Self::error(400, "bad_request", "dry_run is true or false"),
                };
                match self.parse_place(machine, request) {
                    Ok(p) => Work::Place {
                        placements: p,
                        dry,
                    },
                    Err((status, code, why)) => return Self::error(status, code, &why),
                }
            }
            _ => {
                return Self::error(
                    400,
                    "bad_request",
                    "the request has to be {\"kind\": \"place\" | \"load_feeders\" | \"calibrate\", ...}",
                )
            }
        };
        let total = match &work {
            Work::Load { feeders, .. } => feeders.len() as u64,
            Work::Place { placements, .. } => placements.len() as u64,
            Work::Calibrate(_) => 1,
        };
        let id = format!("w-{:04}", self.next);
        self.next += 1;
        let job = SimJob {
            id,
            machine: machine.to_string(),
            name: body["name"].as_str().unwrap_or("").to_string(),
            state: "queued",
            done: 0,
            total,
            message: String::new(),
            work,
            hash: sim_hash(machine, request),
            authorized: None,
        };
        let view = job.view();
        self.jobs.push(job);
        Ok((201, view))
    }

    fn parse_place(&self, machine: &str, request: &Value) -> Result<Vec<Placed>, Refusal> {
        let bad = |m: String| (400, "bad_request", m);
        let list = request["placements"]
            .as_array()
            .ok_or_else(|| bad("a place request has the list `placements`".into()))?;
        if list.is_empty() {
            return Err(bad("the job has no placements".into()));
        }
        if list.len() > MAX_PLACEMENTS {
            return Err((400, "too_big", "too many placements".into()));
        }
        let mut seen = std::collections::HashSet::new();
        let mut out = Vec::new();
        let mut need: BTreeMap<String, u64> = BTreeMap::new();
        for (n, item) in list.iter().enumerate() {
            let row = n + 1;
            let reference = item["ref"]
                .as_str()
                .filter(|r| label_ok(r, 32, "_-."))
                .ok_or_else(|| {
                    bad(format!(
                        "placement {row}: ref is a name of up to 32 letters, digits and _-."
                    ))
                })?;
            if !seen.insert(reference.to_string()) {
                return Err(bad(format!(
                    "placement {row}: the reference {reference} is in the list twice"
                )));
            }
            let part = item["part"]
                .as_str()
                .filter(|p| label_ok(p, 64, "_-./+:"))
                .ok_or_else(|| {
                    bad(format!(
                        "placement {row}: part is a name of up to 64 letters, digits and _-./+:"
                    ))
                })?;
            let finite = |k: &str| item[k].as_f64().filter(|v| v.is_finite());
            if finite("x").is_none() || finite("y").is_none() {
                return Err(bad(format!("placement {row}: x and y are numbers")));
            }
            if let Some(r) = item.get("rot") {
                if !r.as_f64().is_some_and(|r| (-360.0..=360.0).contains(&r)) {
                    return Err(bad(format!(
                        "placement {row}: rot is from -360 to 360 degrees"
                    )));
                }
            }
            if let Some(s) = item.get("side") {
                if !matches!(s.as_str(), Some("top" | "bottom")) {
                    return Err(bad(format!("placement {row}: side is top or bottom")));
                }
            }
            *need.entry(part.to_string()).or_insert(0) += 1;
            out.push((reference.to_string(), part.to_string()));
        }
        let held = &self.machines[machine];
        for (part, n) in &need {
            let have: u64 = held
                .values()
                .filter(|(p, _)| p == part)
                .map(|(_, c)| *c)
                .sum();
            if have < *n {
                return Err((
                    409,
                    "pnp_feeder_short",
                    format!("{part}: the job needs {n} and the feeders hold {have}"),
                ));
            }
        }
        Ok(out)
    }

    fn find(&mut self, id: &str) -> Option<usize> {
        self.jobs.iter().position(|j| j.id == id)
    }

    fn start(&mut self, at: usize) -> (u16, Value) {
        let machine = self.jobs[at].machine.clone();
        if self.busy(&machine) {
            return (409, json!({"error": "machine_busy"}));
        }
        if self.jobs[at].state != "queued" {
            return (409, json!({"error": "not_in_state"}));
        }
        let held = self.machines.get_mut(&machine).expect("machine of a job");
        match self.jobs[at].work.clone() {
            Work::Load { feeders, replace } => {
                if replace {
                    held.clear();
                }
                for (slot, part, count) in feeders {
                    held.insert(slot, (part, count));
                }
                self.jobs[at].done = self.jobs[at].total;
                self.jobs[at].state = "done";
            }
            Work::Calibrate((what, target, slot, offset)) => {
                if let Some(slot) = slot {
                    self.offsets
                        .entry(machine.clone())
                        .or_default()
                        .insert(slot, offset);
                }
                self.calibrations
                    .entry(machine.clone())
                    .or_default()
                    .push(format!("{what}:{target}"));
                self.jobs[at].done = self.jobs[at].total;
                self.jobs[at].state = "done";
            }
            Work::Place { .. } => self.jobs[at].state = "running",
        }
        (200, self.jobs[at].view())
    }

    /// A running job places `steps_per_read` parts.
    fn advance(&mut self, at: usize) {
        if self.jobs[at].state != "running" {
            return;
        }
        let machine = self.jobs[at].machine.clone();
        let Work::Place { placements, dry } = self.jobs[at].work.clone() else {
            return;
        };
        let mut steps = self.steps_per_read.max(1);
        while steps > 0 && self.jobs[at].done < self.jobs[at].total {
            let (reference, part) = &placements[self.jobs[at].done as usize];
            if dry {
                self.jobs[at].done += 1;
                steps -= 1;
                continue;
            }
            let held = self.machines.get_mut(&machine).expect("machine of a job");
            let slot = held
                .iter()
                .find(|(_, (p, c))| p == part && *c > 0)
                .map(|(s, _)| *s);
            match slot {
                Some(s) => {
                    if let Some(f) = held.get_mut(&s) {
                        f.1 -= 1;
                    }
                    self.jobs[at].done += 1;
                }
                None => {
                    self.jobs[at].state = "failed";
                    self.jobs[at].message = format!("{reference}: the feeder of {part} is empty");
                    return;
                }
            }
            steps -= 1;
        }
        if self.jobs[at].done >= self.jobs[at].total {
            self.jobs[at].state = "done";
        }
    }
}

impl Transport for SimServer {
    fn call(
        &mut self,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Result<(u16, Value), String> {
        self.log.push(format!("{method} {path}"));
        if self.drop_calls > 0 {
            self.drop_calls -= 1;
            return Err("the connection was lost".into());
        }
        if let Some(r) = self.refuse.take() {
            return Ok(r);
        }
        let parts: Vec<&str> = path.trim_start_matches('/').split('/').collect();
        match (method, parts.as_slice()) {
            ("GET", ["api", "v1", "work", "machines"]) => {
                let list: Vec<Value> = self.machines.keys().map(|m| self.machine_view(m)).collect();
                Ok((200, json!({"machines": list})))
            }
            ("GET", ["api", "v1", "work", "machines", m, "feeders"]) => {
                if self.machines.contains_key(*m) {
                    Ok((200, self.feeders_view(m)))
                } else {
                    Self::error(404, "unknown_machine", m)
                }
            }
            ("PUT", ["api", "v1", "work", "machines", m, "feeders"]) => {
                if !self.machines.contains_key(*m) {
                    return Self::error(404, "unknown_machine", m);
                }
                match body {
                    Some(b) => self.set_feeder(m, b),
                    None => Self::error(422, "bad_plugin_request", "a body is needed"),
                }
            }
            ("POST", ["api", "v1", "work", "jobs"]) => match body {
                Some(b) => self.create(b),
                None => Self::error(400, "bad_request", "a body is needed"),
            },
            ("GET", ["api", "v1", "work", "jobs", id]) => match self.find(id) {
                Some(at) => {
                    self.advance(at);
                    Ok((200, self.jobs[at].view()))
                }
                None => Self::error(404, "unknown_job", id),
            },
            ("POST", ["api", "v1", "work", "jobs", id, what]) => {
                let Some(at) = self.find(id) else {
                    return Self::error(404, "unknown_job", id);
                };
                match *what {
                    "authorize" => self.authorize(at, body),
                    "start" => match self.start_refusal(at, body) {
                        Some(code) => Self::error(409, code, ""),
                        None => Ok(self.start(at)),
                    },
                    "pause" if self.jobs[at].state == "running" => {
                        self.jobs[at].state = "paused";
                        Ok((200, self.jobs[at].view()))
                    }
                    "resume" if self.jobs[at].state == "paused" => {
                        self.jobs[at].state = "running";
                        Ok((200, self.jobs[at].view()))
                    }
                    "cancel" if matches!(self.jobs[at].state, "queued" | "running" | "paused") => {
                        self.jobs[at].state = "cancelled";
                        Ok((200, self.jobs[at].view()))
                    }
                    "pause" | "resume" | "cancel" => Self::error(409, "not_in_state", what),
                    _ => Self::error(404, "not_found", path),
                }
            }
            ("GET", ["api", "v1", "pnp", "processes"]) => {
                Ok((200, json!({"processes": self.processes})))
            }
            ("GET", ["api", "v1", "pnp", "processes", id]) => {
                match self.processes.iter().find(|p| p["id"] == *id) {
                    Some(p) => Ok((200, p.clone())),
                    None => Self::error(404, "unknown_record", id),
                }
            }
            ("POST", ["api", "v1", "pnp", "processes"]) => match body {
                Some(b) => {
                    let mut kept = b.clone();
                    kept["id"] = json!(format!("pp-{}", self.processes.len() + 1));
                    kept["revision"] = json!(1);
                    self.processes.push(kept.clone());
                    Ok((201, kept))
                }
                None => Self::error(422, "bad_record", "a body is needed"),
            },
            ("PUT", ["api", "v1", "pnp", "processes", id]) => {
                let at = self.processes.iter().position(|p| p["id"] == *id);
                match (at, body) {
                    (Some(at), Some(b)) => {
                        let now = self.processes[at]["revision"].as_u64().unwrap_or(0);
                        if b["revision"].as_u64() != Some(now) {
                            return Self::error(409, "record_conflict", "read it again");
                        }
                        let mut kept = b.clone();
                        kept["id"] = json!(id);
                        kept["revision"] = json!(now + 1);
                        self.processes[at] = kept.clone();
                        Ok((200, kept))
                    }
                    _ => Self::error(404, "unknown_record", id),
                }
            }
            _ => Self::error(404, "not_found", path),
        }
    }
}

fn label_ok(text: &str, max: usize, extra: &str) -> bool {
    !text.is_empty()
        && text.chars().count() <= max
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || extra.contains(c))
}

fn parse_load(request: &Value) -> Result<Loading, String> {
    let replace = match request.get("replace") {
        None => false,
        Some(Value::Bool(b)) => *b,
        Some(_) => return Err("replace is true or false".into()),
    };
    let list = request["feeders"]
        .as_array()
        .ok_or("a load_feeders request has the list `feeders`")?;
    if list.is_empty() && !replace {
        return Err("the list of feeders is empty: say replace: true to empty the table".into());
    }
    let mut out: Vec<FeederLine> = Vec::new();
    for (n, item) in list.iter().enumerate() {
        let slot = item["slot"]
            .as_u64()
            .filter(|s| (1..=u64::from(MAX_SLOTS)).contains(s))
            .ok_or_else(|| {
                format!(
                    "feeder {}: slot is a whole number from 1 to {MAX_SLOTS}",
                    n + 1
                )
            })? as u32;
        if out.iter().any(|(s, _, _)| *s == slot) {
            return Err(format!("slot {slot} is in the list twice"));
        }
        let part = item["part"]
            .as_str()
            .filter(|p| label_ok(p, 64, "_-./+:"))
            .ok_or_else(|| {
                format!(
                    "feeder {}: part is a name of up to 64 letters, digits and _-./+:",
                    n + 1
                )
            })?;
        let count = item["count"]
            .as_u64()
            .filter(|c| *c <= MAX_COUNT)
            .ok_or_else(|| {
                format!(
                    "feeder {}: count is a whole number from 0 to {MAX_COUNT}",
                    n + 1
                )
            })?;
        out.push((slot, part.to_string(), count));
    }
    Ok((out, replace))
}
