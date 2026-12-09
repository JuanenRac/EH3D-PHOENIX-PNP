// =============================================================================
// EH3D-PHOENIX-PNP - tests/corpus_helper/mod.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! What the tests of damaged files share: the ten damaged copies of a sample (the same ten that every program of the suite is held to), a way to say what went wrong without naming a file,
//! the readers that are held to them and the private folder of samples that some tests read when `EH3D_CORPUS` names it.
//!
//! A copy of the table of the common helper of the suite, kept here on purpose: the tests need nothing else of the sibling folder. The behaviour is the same, variant by variant.
//! The samples are never copied into the repository, and a failure shows the variant, a stable code and a short hash, never the name of a file.
//!
//! What the program does with a damaged copy is what its design says: a UTF-8 mark is taken off, and a text in UTF-16 (with a mark or found by its NUL bytes), in Latin-1 or with any other
//! byte that is not UTF-8 is refused with the stable code `PHOENIX-PNP-072`; a file of XML is read as UTF-8 only and refused otherwise.

#![allow(dead_code)]

use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eh3d_phoenix_pnp::bom::{Bom, MAX_BOM_ROWS};
use eh3d_phoenix_pnp::config::MachineConfig;
use eh3d_phoenix_pnp::cplconv;
use eh3d_phoenix_pnp::feeders;
use eh3d_phoenix_pnp::openpnp::{Imported, Issue};
use eh3d_phoenix_pnp::parts::{decode_text, parse_all, Profile};

/// A damaged copy of a sample.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variant {
    Empty,
    TruncatedHalf,
    Truncated10,
    NulFill,
    TrailingGarbage,
    BomUtf8,
    Crlf,
    Utf16Le,
    Utf16Be,
    Latin1,
}

/// The ten variants.
pub const ALL: [Variant; 10] = [
    Variant::Empty,
    Variant::TruncatedHalf,
    Variant::Truncated10,
    Variant::NulFill,
    Variant::TrailingGarbage,
    Variant::BomUtf8,
    Variant::Crlf,
    Variant::Utf16Le,
    Variant::Utf16Be,
    Variant::Latin1,
];

impl Variant {
    /// The name the variant has in the file names of the private folder.
    pub fn name(self) -> &'static str {
        match self {
            Variant::Empty => "vacio",
            Variant::TruncatedHalf => "trunc_mitad",
            Variant::Truncated10 => "trunc_10b",
            Variant::NulFill => "nul_relleno",
            Variant::TrailingGarbage => "basura_final",
            Variant::BomUtf8 => "bom_utf8",
            Variant::Crlf => "crlf",
            Variant::Utf16Le => "utf16le",
            Variant::Utf16Be => "utf16be",
            Variant::Latin1 => "latin1",
        }
    }

    /// The variant that a name of the private folder says.
    pub fn from_name(name: &str) -> Option<Variant> {
        ALL.into_iter().find(|v| v.name() == name)
    }
}

/// The sample as text: as UTF-8 when it is, otherwise each byte as the character of the same number.
fn as_text(base: &[u8]) -> String {
    match std::str::from_utf8(base) {
        Ok(text) => text.to_string(),
        Err(_) => base.iter().map(|&byte| byte as char).collect(),
    }
}

/// The damaged copy of `base` for `variant`.
pub fn mutate(base: &[u8], variant: Variant) -> Vec<u8> {
    match variant {
        Variant::Empty => Vec::new(),
        Variant::TruncatedHalf => base[..base.len() / 2].to_vec(),
        Variant::Truncated10 => base[..base.len().min(10)].to_vec(),
        Variant::NulFill => {
            let mut out = base[..base.len() / 2].to_vec();
            out.resize(out.len() + 4096, 0);
            out
        }
        Variant::TrailingGarbage => {
            let mut out = base.to_vec();
            for _ in 0..8 {
                out.extend_from_slice(b"\xff\xfe\x00garbage\x00");
            }
            out
        }
        Variant::BomUtf8 => {
            let mut out = vec![0xEF, 0xBB, 0xBF];
            out.extend_from_slice(base);
            out
        }
        // Byte by byte: a sample that is not UTF-8 stays not UTF-8.
        Variant::Crlf => {
            let mut out = Vec::with_capacity(base.len());
            let mut before = 0u8;
            for &byte in base {
                if byte == b'\n' && before != b'\r' {
                    out.push(b'\r');
                }
                out.push(byte);
                before = byte;
            }
            out
        }
        Variant::Utf16Le => {
            let mut out = vec![0xFF, 0xFE];
            for unit in as_text(base).encode_utf16() {
                out.extend_from_slice(&unit.to_le_bytes());
            }
            out
        }
        Variant::Utf16Be => {
            let mut out = vec![0xFE, 0xFF];
            for unit in as_text(base).encode_utf16() {
                out.extend_from_slice(&unit.to_be_bytes());
            }
            out
        }
        Variant::Latin1 => {
            let mut text = as_text(base);
            text.push_str("\n; caf\u{e9} \u{f1} \u{fc}\n");
            text.chars()
                .map(|c| {
                    if (c as u32) <= 0xFF {
                        c as u32 as u8
                    } else {
                        b'?'
                    }
                })
                .collect()
        }
    }
}

/// A short stable hash of some bytes (FNV-1a, eight hex digits) to name a sample in a message without naming its file.
pub fn short_hash(bytes: &[u8]) -> String {
    let mut hash: u32 = 0x811c_9dc5;
    for &byte in bytes {
        hash ^= u32::from(byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    format!("{hash:08x}")
}

/// The words of a failure that may be shown in public: the variant, a stable code and the hash of the sample.
pub fn label(variant: Variant, code: &str, base: &[u8]) -> String {
    format!("{}: {} ({})", variant.name(), code, short_hash(base))
}

/// The stable code a refusal carries: the `PHOENIX-PNP-...` word of its message (the code of an error of the program), the `XML-...` word of a refused file of XML, or `other` when the
/// message has none.
pub fn code_of(message: &str) -> String {
    for prefix in ["PHOENIX-PNP-", "XML-"] {
        if let Some(at) = message.find(prefix) {
            return message[at..]
                .chars()
                .take_while(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || *c == '-')
                .collect();
        }
    }
    "other".to_string()
}

/// The longest a reading of one copy may take.
pub const TIME_LIMIT: Duration = Duration::from_secs(10);

/// What a reader did with a copy: it gave something (`Read`, with a number that says how much), refused with a code (`Refused`), panicked (`Panic`) or took too long (`Slow`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Read(usize),
    Refused(String),
    Panic,
    Slow,
}

impl Outcome {
    /// The words of the outcome that may be shown in public.
    pub fn shown(&self) -> String {
        match self {
            Outcome::Read(_) => "read".to_string(),
            Outcome::Refused(code) => code.clone(),
            Outcome::Panic => "panic".to_string(),
            Outcome::Slow => "slow".to_string(),
        }
    }
}

/// Runs a reader on a copy and says what it did; a panic is caught and told as `Panic`, so the failure can be shown without the text of the panic.
pub fn outcome(run: impl FnOnce() -> Result<usize, String>) -> Outcome {
    let started = Instant::now();
    let result = quietly(run);
    if started.elapsed() > TIME_LIMIT {
        return Outcome::Slow;
    }
    match result {
        Ok(Ok(count)) => Outcome::Read(count),
        Ok(Err(message)) => Outcome::Refused(code_of(&message)),
        Err(_) => Outcome::Panic,
    }
}

/// A reader of one kind of file: how much it found, or why it refused.
pub type Reader = fn(&[u8]) -> Result<usize, String>;

/// How a kind of file is read, which says what it must make of each damaged copy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// A table or a list in text: the bytes go through the decoding of the program (UTF-8 only: UTF-16 and Latin-1 are refused with `PHOENIX-PNP-072`).
    Table,
    /// A settings file: as a table, and an empty one means the defaults.
    Settings,
    /// A file of XML (the files of another program): read as UTF-8 only.
    Xml,
}

/// A reader, its name and the class of its files.
#[derive(Clone, Copy)]
pub struct Named {
    pub name: &'static str,
    pub class: Class,
    pub read: Reader,
}

/// The text of the bytes of a file as the program decodes it, or the words of its refusal (with the code `PHOENIX-PNP-072`).
pub fn text_of(bytes: &[u8]) -> Result<String, String> {
    decode_text(bytes.to_vec()).map_err(|e| e.to_string())
}

/// The reader of the positions of the parts (a CSV of any program or a KiCad `.pos`).
pub fn read_positions(bytes: &[u8]) -> Result<usize, String> {
    parse_all(&text_of(bytes)?, &Profile::default()).map(|p| p.parts.len() + p.dnp.len())
}

/// The reader of the placement lists of the assembly houses and of the CAD programs (the dialect is told from the text).
pub fn read_cpl(bytes: &[u8]) -> Result<usize, String> {
    cplconv::read(&text_of(bytes)?, None)
        .map(|r| r.parts.len() + r.dnp.len())
        .map_err(|e| e.to_string())
}

/// The reader of the bill of materials.
pub fn read_bom(bytes: &[u8]) -> Result<usize, String> {
    Bom::parse(&text_of(bytes)?, MAX_BOM_ROWS)
        .map(|b| b.lines.len())
        .map_err(|e| e.to_string())
}

/// The reader of the table of feeders.
pub fn read_feeders(bytes: &[u8]) -> Result<usize, String> {
    feeders::from_csv(&text_of(bytes)?).map(|f| f.len())
}

/// The loader of the settings (the text goes through the decoding of the program, as the command line does).
pub fn read_config(bytes: &[u8]) -> Result<usize, String> {
    MachineConfig::parse(&text_of(bytes)?)
        .map(|c| c.nozzles)
        .map_err(|e| e.to_string())
}

/// The stable code of a refused file of XML: `XML-` and the name of the problem in capitals.
fn xml_code(problem: &impl std::fmt::Debug) -> String {
    let text = format!("{problem:?}");
    let name: String = text
        .chars()
        .take_while(|c| c.is_ascii_alphabetic())
        .collect();
    format!("XML-{}", name.to_ascii_uppercase())
}

fn read_xml(bytes: &[u8], run: fn(&mut Imported, &[u8])) -> Result<usize, String> {
    let mut imported = Imported::default();
    run(&mut imported, bytes);
    for finding in &imported.findings {
        if let Issue::Xml(e) = &finding.issue {
            return Err(xml_code(&e.problem));
        }
    }
    Ok(imported.packages.len() + imported.parts.len() + imported.feeders.len())
}

/// The reader of the packages of OpenPnP.
pub fn read_packages(bytes: &[u8]) -> Result<usize, String> {
    read_xml(bytes, Imported::read_packages)
}

/// The reader of the parts of OpenPnP.
pub fn read_parts(bytes: &[u8]) -> Result<usize, String> {
    read_xml(bytes, Imported::read_parts)
}

/// The reader of the machine of OpenPnP (its feeders).
pub fn read_machine(bytes: &[u8]) -> Result<usize, String> {
    read_xml(bytes, Imported::read_machine)
}

pub const POSITIONS: Named = Named {
    name: "positions",
    class: Class::Table,
    read: read_positions,
};
pub const CPL: Named = Named {
    name: "placement list",
    class: Class::Table,
    read: read_cpl,
};
pub const BOM: Named = Named {
    name: "bom",
    class: Class::Table,
    read: read_bom,
};
pub const FEEDERS: Named = Named {
    name: "feeders",
    class: Class::Table,
    read: read_feeders,
};
pub const CONFIG: Named = Named {
    name: "settings",
    class: Class::Settings,
    read: read_config,
};
pub const PACKAGES: Named = Named {
    name: "openpnp packages",
    class: Class::Xml,
    read: read_packages,
};
pub const PARTS: Named = Named {
    name: "openpnp parts",
    class: Class::Xml,
    read: read_parts,
};
pub const MACHINE: Named = Named {
    name: "openpnp machine",
    class: Class::Xml,
    read: read_machine,
};

/// The readers that a file with this extension (any case) is held to in the private folder.
pub fn readers_of(ext: &str) -> Vec<Named> {
    match ext.to_ascii_lowercase().as_str() {
        "pos" => vec![POSITIONS, CPL],
        "csv" => vec![POSITIONS, CPL, BOM, FEEDERS],
        "cfg" => vec![CONFIG],
        "xml" => vec![PACKAGES, PARTS, MACHINE],
        _ => Vec::new(),
    }
}

/// What a damaged copy must get, by the design of the reader.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Want {
    /// The same as the sample (the same number of rows, or the same refusal).
    Same,
    /// A refusal, whatever its code.
    Refuse,
    /// A refusal with this stable code.
    Code(&'static str),
    /// A reading (a settings file with nothing in it means the defaults).
    Read,
    /// Read or refused, but never a panic or more than ten seconds.
    Free,
}

/// What the design says for a class of file and a variant.
pub fn want(class: Class, variant: Variant) -> Want {
    match (class, variant) {
        (Class::Settings, Variant::Empty) => Want::Read,
        (_, Variant::Empty) => Want::Refuse,
        (_, Variant::BomUtf8 | Variant::Crlf) => Want::Same,
        (
            Class::Xml,
            Variant::Utf16Le | Variant::Utf16Be | Variant::Latin1 | Variant::TrailingGarbage,
        ) => Want::Code("XML-NOTTEXT"),
        (Class::Xml, Variant::TruncatedHalf | Variant::NulFill) => Want::Refuse,
        (
            _,
            Variant::Utf16Le
            | Variant::Utf16Be
            | Variant::Latin1
            | Variant::NulFill
            | Variant::TrailingGarbage,
        ) => Want::Code("PHOENIX-PNP-072"),
        _ => Want::Free,
    }
}

/// Whether the outcome of a reader on a damaged copy is what it must be; the answer is `None` when it is, or the words of the failure (never the name of a file). `base` is what the sample
/// itself got, when it is at hand.
pub fn judge(
    class: Class,
    variant: Variant,
    base: Option<&Outcome>,
    got: &Outcome,
) -> Option<String> {
    if matches!(got, Outcome::Panic | Outcome::Slow) {
        return Some(got.shown());
    }
    match want(class, variant) {
        Want::Free => None,
        Want::Read => (!matches!(got, Outcome::Read(_)))
            .then(|| format!("expected read, got {}", got.shown())),
        Want::Refuse => (!matches!(got, Outcome::Refused(_)))
            .then(|| format!("expected a refusal, got {}", got.shown())),
        Want::Code(code) => (*got != Outcome::Refused(code.to_string()))
            .then(|| format!("expected {code}, got {}", got.shown())),
        Want::Same => base.and_then(|b| {
            (b != got).then(|| {
                format!(
                    "expected as the sample ({}), got {}",
                    b.shown(),
                    got.shown()
                )
            })
        }),
    }
}

/// A file in the temporary folder of the tests that is removed when it goes out of scope; its name is its own, so tests that run together never share one.
pub struct Temp(PathBuf);

static COUNTER: AtomicUsize = AtomicUsize::new(0);

impl Temp {
    /// Writes `bytes` to a new file with the extension `ext`.
    pub fn new(ext: &str, bytes: &[u8]) -> Temp {
        let name = format!(
            "corpus-{}-{}.{ext}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        );
        let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        std::fs::write(&path, bytes).expect("a file of the temporary folder is written");
        Temp(path)
    }

    /// Where the file is.
    pub fn path(&self) -> &Path {
        &self.0
    }

    /// Where the file is, as text.
    pub fn text(&self) -> String {
        self.0.to_string_lossy().into_owned()
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// What the command line did with a file: whether it succeeded, or why it did not (the stable code of its message), or that it took too long.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cli {
    Ok,
    Refused(String),
    Slow,
    Crashed,
}

/// Runs the command line on `args` and says what it did. The messages go to a file of the temporary folder, so a long one never blocks the program; a run that takes more than [`TIME_LIMIT`] is killed.
pub fn run_cli(args: &[&str]) -> Cli {
    let errors = Temp::new("err", b"");
    let sink = std::fs::File::create(errors.path()).expect("the file of messages is made");
    let mut child = Command::new(env!("CARGO_BIN_EXE_phoenix-pnp"))
        .args(args)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(sink)
        .spawn()
        .expect("the program starts");
    let started = Instant::now();
    let status = loop {
        match child.try_wait().expect("the program can be waited for") {
            Some(status) => break status,
            None if started.elapsed() > TIME_LIMIT => {
                let _ = child.kill();
                let _ = child.wait();
                return Cli::Slow;
            }
            None => std::thread::sleep(Duration::from_millis(20)),
        }
    };
    if status.success() {
        return Cli::Ok;
    }
    match status.code() {
        Some(code) => {
            let text = String::from_utf8_lossy(&std::fs::read(errors.path()).unwrap_or_default())
                .into_owned();
            if text.contains("panicked at") || code == 101 {
                Cli::Crashed
            } else {
                Cli::Refused(code_of(&text))
            }
        }
        None => Cli::Crashed,
    }
}

fn owned(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_string()).collect()
}

/// A command of the command line that reads a file, which says its class and its arguments.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cmd {
    /// `preflight` with the file as the table of parts.
    Positions,
    /// `convert-cpl` with the file as the placement list.
    ConvertCpl,
    /// `bom-check` with the file as the BOM.
    BomCheck,
    /// `preflight` with the file as the table of feeders.
    Feeders,
    /// `preflight` with the file as the settings.
    Config,
    /// `import-openpnp` with the file as the packages.
    Packages,
    /// `import-openpnp` with the file as the parts.
    Parts,
    /// `import-openpnp` with the file as the machine.
    Machine,
}

impl Cmd {
    /// The class of the file that the command reads.
    pub fn class(self) -> Class {
        match self {
            Cmd::Config => Class::Settings,
            Cmd::Packages | Cmd::Parts | Cmd::Machine => Class::Xml,
            _ => Class::Table,
        }
    }

    /// The arguments that follow the program name.
    pub fn args(self, file: &str) -> Vec<String> {
        match self {
            Cmd::Positions => owned(&["preflight", file, "examples/feeders.csv"]),
            Cmd::ConvertCpl => owned(&["convert-cpl", file]),
            Cmd::BomCheck => owned(&["bom-check", "examples/board.pos", file]),
            Cmd::Feeders => owned(&["preflight", "examples/board.pos", file]),
            Cmd::Config => owned(&[
                "preflight",
                "examples/board.pos",
                "examples/feeders.csv",
                "--config",
                file,
            ]),
            Cmd::Packages => owned(&["import-openpnp", "--packages", file]),
            Cmd::Parts => owned(&["import-openpnp", "--parts", file]),
            Cmd::Machine => owned(&["import-openpnp", "--machine", file]),
        }
    }
}

/// The commands that a file with this extension (any case) is held to in the private folder.
pub fn cmds_of(ext: &str) -> Vec<Cmd> {
    match ext.to_ascii_lowercase().as_str() {
        "pos" => vec![Cmd::Positions, Cmd::ConvertCpl],
        "csv" => vec![Cmd::ConvertCpl, Cmd::BomCheck, Cmd::Feeders],
        "cfg" => vec![Cmd::Config],
        "xml" => vec![Cmd::Packages, Cmd::Parts, Cmd::Machine],
        _ => Vec::new(),
    }
}

/// Runs the command line with this command on the bytes given, and says what it did.
pub fn run_cli_on(cmd: Cmd, ext: &str, bytes: &[u8]) -> Cli {
    let file = Temp::new(ext, bytes);
    let args = cmd.args(&file.text());
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    run_cli(&refs)
}

/// Whether what the command line did with a damaged copy is what it must be, as [`judge`] says it for a reader (the codes of the command line are not compared: a refusal is a refusal).
pub fn judge_cli(cmd: Cmd, variant: Variant, base: Option<&Cli>, got: &Cli) -> Option<String> {
    if matches!(got, Cli::Slow | Cli::Crashed) {
        return Some(format!("{got:?}"));
    }
    match want(cmd.class(), variant) {
        Want::Free => None,
        Want::Read => (*got != Cli::Ok).then(|| format!("expected success, got {got:?}")),
        Want::Refuse | Want::Code(_) => {
            (!matches!(got, Cli::Refused(_))).then(|| format!("expected a refusal, got {got:?}"))
        }
        Want::Same => base.and_then(|b| (b != got).then(|| format!("expected {b:?}, got {got:?}"))),
    }
}

/// The most files a walk of the private folder returns.
pub const MAX_FILES: usize = 5000;

/// The largest file a walk of the private folder returns, in bytes.
pub const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;

/// The private folder named by `EH3D_CORPUS`, when the variable is set and names a folder with no `..` in its path.
pub fn corpus_root() -> Option<PathBuf> {
    let raw = std::env::var_os("EH3D_CORPUS")?;
    let path = Path::new(&raw);
    if path.as_os_str().is_empty()
        || path
            .components()
            .any(|part| matches!(part, Component::ParentDir))
    {
        return None;
    }
    let full = path.canonicalize().ok()?;
    full.is_dir().then_some(full)
}

/// The files with the extension `ext` (any case) inside the folder `sub` of `root`, sorted, at most [`MAX_FILES`], none larger than [`MAX_FILE_BYTES`]. Links are not followed.
pub fn files_in(root: &Path, sub: &str, ext: &str) -> Vec<PathBuf> {
    let relative = Path::new(sub);
    if relative.is_absolute()
        || relative.components().any(|part| {
            matches!(
                part,
                Component::ParentDir | Component::Prefix(_) | Component::RootDir
            )
        })
    {
        return Vec::new();
    }
    let mut found = Vec::new();
    let mut pending = vec![root.join(relative)];
    while let Some(folder) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_symlink() {
                continue;
            }
            let path = entry.path();
            if kind.is_dir() {
                pending.push(path);
            } else if kind.is_file() {
                let same = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case(ext));
                let small = entry.metadata().is_ok_and(|m| m.len() <= MAX_FILE_BYTES);
                if same && small {
                    found.push(path);
                }
            }
        }
    }
    found.sort();
    found.truncate(MAX_FILES);
    found
}

/// The variable that turns a missing private folder into a failure instead of a skipped test (the workflow of the private samples sets it).
#[allow(dead_code)]
pub const ENV_CORPUS_REQUIRED: &str = "EH3D_CORPUS_REQUIRED";

/// The private folder for the test `test`. When `EH3D_CORPUS` names no folder the test is skipped (it prints `SKIPPED` and gets `None`), unless `EH3D_CORPUS_REQUIRED` is set:
/// then the test fails, so a run that was meant to read the samples can never pass without them.
#[allow(dead_code)]
pub fn root_or_skip(test: &str) -> Option<PathBuf> {
    let root = corpus_root();
    if root.is_none() {
        assert!(
            std::env::var_os(ENV_CORPUS_REQUIRED).is_none(),
            "{test}: EH3D_CORPUS does not name a folder and EH3D_CORPUS_REQUIRED is set"
        );
        println!("SKIPPED: {test}: EH3D_CORPUS does not name a folder");
    }
    root
}

/// The end of a walk of the private folder: prints how many samples were read and fails when none was (the folder is named but holds nothing where the test looks: a folder
/// missing, renamed or empty) or when a file of the folder could not be read. Only counts are printed, never a name.
#[allow(dead_code)]
pub fn require_samples(test: &str, read: usize, unreadable: usize) {
    println!("CORPUS-COUNT {test} read={read} unreadable={unreadable}");
    assert_eq!(
        unreadable, 0,
        "{test}: {unreadable} files of the private folder could not be read"
    );
    assert!(
        read > 0,
        "{test}: no sample was read, the private folder holds nothing where this test looks"
    );
}

std::thread_local! {
    static QUIET: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Runs `run` and catches a panic without printing its message: the text of a panic of a reader may hold a piece of a private file, and the log of the tests is kept. Panics
/// outside of it (the failures of the test itself, which only carry the variant, a code and a hash) are printed as before.
#[allow(dead_code)]
pub fn quietly<T>(run: impl FnOnce() -> T) -> std::thread::Result<T> {
    static HOOK: std::sync::Once = std::sync::Once::new();
    HOOK.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if !QUIET.with(std::cell::Cell::get) {
                previous(info);
            }
        }));
    });
    let was = QUIET.with(|quiet| quiet.replace(true));
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(run));
    QUIET.with(|quiet| quiet.set(was));
    result
}
