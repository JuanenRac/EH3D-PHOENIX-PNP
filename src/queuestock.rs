// =============================================================================
// EH3D-PHOENIX-PNP - src/queuestock.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// EH3D-PHOENIX-PNP - whether the feeders hold enough parts for the jobs of a queue, one after the other.
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D). GPL-3.0-or-later.
//! `stock` adds up the boards of one job. A day's work is a queue of jobs that share the reels of the feeders, and what a person needs to know before the first board is which reel
//! runs out, and during which job. This takes the jobs in the order of the queue, adds up what each kind of part (value and package) needs from the boards that are still to be
//! made, and says for each kind how many parts the feeders hold, how many are short and the job in which the reel runs out.

use crate::feeding::FeederSpec;
use crate::parts::{csv_field, Part};
use std::collections::BTreeMap;

/// What a job asks of the feeders: its parts (the ones of the side that is made) and the boards that are still to be made.
#[derive(Debug, Clone, PartialEq)]
pub struct JobNeed {
    pub name: String,
    pub parts: Vec<Part>,
    pub boards: u64,
}

/// One kind of part over the whole queue.
#[derive(Debug, Clone, PartialEq)]
pub struct KindNeed {
    pub value: String,
    pub package: String,
    /// The parts the jobs need, all together.
    pub needed: u64,
    /// The parts in the feeders that are switched on and hold this kind.
    pub available: u64,
    /// The parts that are missing (0 when there are enough).
    pub short: u64,
    /// The feeders that hold it, sorted.
    pub feeders: Vec<String>,
    /// The first job in which the parts run out (`None` when they last).
    pub runs_out_in: Option<String>,
    /// The part of the queue that the reel can serve: the jobs before the one in which it runs out, whole.
    pub jobs_served: usize,
}

/// The kinds of part of a queue, sorted by package and value, with what the feeders hold. The jobs are taken in order and a job needs `parts * boards` of each kind; the reel runs out in
/// the first job that takes the running total over what the feeders hold.
pub fn needs(jobs: &[JobNeed], feeders: &[FeederSpec]) -> Vec<KindNeed> {
    let mut kinds: BTreeMap<String, KindNeed> = BTreeMap::new();
    for f in feeders.iter().filter(|f| f.enabled) {
        // a feeder is listed under the kind it holds, also when no job needs it, so that the answer says what the feeders do hold
        let key = f.base.key();
        let k = kinds.entry(key).or_insert_with(|| KindNeed {
            value: f.base.value.trim().to_string(),
            package: f.base.package.trim().to_string(),
            needed: 0,
            available: 0,
            short: 0,
            feeders: Vec::new(),
            runs_out_in: None,
            jobs_served: 0,
        });
        k.available += u64::from(f.base.count);
        k.feeders.push(f.base.id.clone());
    }
    let mut running: BTreeMap<String, u64> = BTreeMap::new();
    let mut ran_out: BTreeMap<String, bool> = BTreeMap::new();
    for (j, job) in jobs.iter().enumerate() {
        let mut per_board: BTreeMap<String, (u64, &Part)> = BTreeMap::new();
        for p in &job.parts {
            per_board.entry(p.key()).or_insert((0, p)).0 += 1;
        }
        for (key, (n, p)) in per_board {
            let k = kinds.entry(key.clone()).or_insert_with(|| KindNeed {
                value: p.value.trim().to_string(),
                package: p.package.trim().to_string(),
                needed: 0,
                available: 0,
                short: 0,
                feeders: Vec::new(),
                runs_out_in: None,
                jobs_served: 0,
            });
            let take = n.saturating_mul(job.boards);
            k.needed = k.needed.saturating_add(take);
            let total = running.entry(key.clone()).or_insert(0);
            *total = total.saturating_add(take);
            if *total > k.available && !ran_out.get(&key).copied().unwrap_or(false) {
                ran_out.insert(key.clone(), true);
                k.runs_out_in = Some(job.name.clone());
                k.jobs_served = j;
            }
        }
    }
    let mut out: Vec<KindNeed> = kinds.into_values().collect();
    for k in &mut out {
        k.feeders.sort();
        k.short = k.needed.saturating_sub(k.available);
        if k.runs_out_in.is_none() {
            k.jobs_served = jobs.len();
        }
    }
    out.sort_by(|a, b| {
        (a.package.to_lowercase(), a.value.to_lowercase())
            .cmp(&(b.package.to_lowercase(), b.value.to_lowercase()))
    });
    out
}

/// Whether the feeders hold enough for every job.
pub fn is_enough(kinds: &[KindNeed]) -> bool {
    kinds.iter().all(|k| k.short == 0)
}

/// One line for each kind that falls short, then the line that says how the queue stands.
pub fn text(kinds: &[KindNeed], jobs: usize) -> String {
    let mut out = String::new();
    for k in kinds.iter().filter(|k| k.short > 0) {
        let held = if k.feeders.is_empty() {
            "no feeder holds it".to_string()
        } else {
            format!("{} in {}", k.available, k.feeders.join(", "))
        };
        out.push_str(&format!(
            "{} / {}: {} needed, {held}, {} short; it runs out in the job {} ({} jobs before it are served whole)\n",
            k.value,
            k.package,
            k.needed,
            k.short,
            k.runs_out_in.as_deref().unwrap_or("-"),
            k.jobs_served
        ));
    }
    let short = kinds.iter().filter(|k| k.short > 0).count();
    if short == 0 {
        out.push_str(&format!(
            "ok: the feeders hold enough for the {jobs} jobs ({} kinds)\n",
            kinds.iter().filter(|k| k.needed > 0).count()
        ));
    } else {
        let first = kinds
            .iter()
            .filter(|k| k.short > 0)
            .map(|k| k.jobs_served)
            .min()
            .unwrap_or(0);
        out.push_str(&format!(
            "short: {short} kinds lack {} parts for the {jobs} jobs; the feeders serve the first {first} jobs whole\n",
            kinds.iter().map(|k| k.short).sum::<u64>()
        ));
    }
    out
}

/// Every kind as a CSV: `value,package,needed,available,short,runs_out_in,feeders`.
pub fn csv(kinds: &[KindNeed]) -> String {
    let mut out = String::from("value,package,needed,available,short,runs_out_in,feeders\n");
    for k in kinds {
        out.push_str(&format!(
            "{},{},{},{},{},{},{}\n",
            csv_field(&k.value),
            csv_field(&k.package),
            k.needed,
            k.available,
            k.short,
            csv_field(k.runs_out_in.as_deref().unwrap_or("")),
            csv_field(&k.feeders.join(" "))
        ));
    }
    out
}

/// The most bytes of a queue file that `from_queue` reads.
pub const MAX_QUEUE_BYTES: u64 = 1_048_576;

/// What a queue asks of its feeders, as the text the command prints, the table to write and the files that were read.
#[derive(Debug, Clone, PartialEq)]
pub struct QueueReport {
    /// The lines of the report (the panels that are not counted, and for each table of feeders its findings).
    pub text: String,
    /// The table of every kind of every table of feeders; `None` when there was nothing to count.
    pub csv: Option<String>,
    /// How many kinds of part fall short.
    pub short: usize,
    /// The queue file and the tables of feeders that were read: what an output must not be written over.
    pub inputs: Vec<String>,
}

/// The folder that the paths of a queue file are taken from (absolute, because a queue is run from other folders than the one it was made in).
pub fn queue_dir(queue_path: &str) -> std::path::PathBuf {
    let parent = std::path::Path::new(queue_path)
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    std::path::absolute(parent).unwrap_or_else(|_| parent.to_path_buf())
}

/// What one board of an entry asks of its table of feeders, and what that table holds of those kinds. A kind that no feeder holds is not listed: the plan itself refuses it. A panel is not
/// counted (`None`), as in `from_queue`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardNeed {
    /// The table of feeders, as a path.
    pub feeders: String,
    /// For each kind: how many one board takes and how many the feeders that are switched on hold.
    pub kinds: BTreeMap<String, (u64, u64)>,
}

pub fn board_need(
    e: &crate::queue::Entry,
    dir: &std::path::Path,
    cfg: &crate::config::MachineConfig,
    lang: crate::error::Lang,
    read: &dyn Fn(&str, u64) -> Result<String, String>,
) -> Result<Option<BoardNeed>, String> {
    use crate::parts::{parse_all, Side};
    use crate::queue::{self, Kind};
    if e.kind == Kind::Panel {
        return Ok(None);
    }
    let l = |err: crate::error::PnpError| err.localized(lang);
    let own = if e.config.trim().is_empty() {
        cfg.clone()
    } else {
        let p = queue::resolve(&e.config, dir);
        let text = read(&p, crate::config::MAX_CONFIG_BYTES as u64)?;
        crate::config::MachineConfig::parse(&text).map_err(l)?
    };
    let source = queue::resolve(&e.source, dir);
    let mut parts = parse_all(&read(&source, own.max_file_bytes)?, &own.profile)?.parts;
    crate::marks::take_fiducial_parts(&mut parts, &own.fiducial_words, &own.fiducial_refs);
    let side = if e.side.trim().eq_ignore_ascii_case("bottom") {
        Side::Bottom
    } else {
        Side::Top
    };
    let feeders_path = queue::resolve(&e.feeders, dir);
    let feeders =
        crate::feeding::from_csv_with(&read(&feeders_path, own.max_file_bytes)?, own.tray_fill)
            .map_err(l)?;
    let mut held: BTreeMap<String, u64> = BTreeMap::new();
    for f in feeders.iter().filter(|f| f.enabled) {
        *held.entry(f.base.key()).or_insert(0) += u64::from(f.base.count);
    }
    let mut kinds: BTreeMap<String, (u64, u64)> = BTreeMap::new();
    for p in parts.iter().filter(|p| p.side == side) {
        let key = p.key();
        if let Some(&have) = held.get(&key) {
            kinds.entry(key).or_insert((0, have)).0 += 1;
        }
    }
    Ok(Some(BoardNeed {
        feeders: feeders_path,
        kinds,
    }))
}

/// Whether the feeders hold enough parts for all the jobs of the queue file `path` that are still to be made, one after the other, and the job in which each reel that falls short runs
/// out. Jobs that share a table of feeders share its reels; a panel is not counted (the report says so). `read` reads a text file of at most the given bytes (it is the command's reader
/// or the window's). This is what `queue-stock` and the Queue stock tool of the window both run.
pub fn from_queue(
    path: &str,
    cfg: &crate::config::MachineConfig,
    lang: crate::error::Lang,
    read: &dyn Fn(&str, u64) -> Result<String, String>,
) -> Result<QueueReport, String> {
    use crate::config::MAX_CONFIG_BYTES;
    use crate::error::PnpError;
    use crate::parts::{parse_all, Side};
    use crate::queue::{self, Kind};
    let l = |e: PnpError| e.localized(lang);
    // a queue file that is not there is not an empty queue: the name is most likely wrong
    if !std::path::Path::new(path).is_file() {
        return Err(format!("{path}: there is no such queue file"));
    }
    let q = queue::read_file(path, MAX_QUEUE_BYTES).map_err(l)?;
    let dir = queue_dir(path);
    // the jobs that are still to be made, by the table of feeders they take from, in the order of the queue
    let mut groups: BTreeMap<String, Vec<JobNeed>> = BTreeMap::new();
    let mut panels = 0usize;
    for e in q.to_do() {
        let boards = u64::from(e.boards.saturating_sub(e.done));
        if boards == 0 {
            continue;
        }
        if e.kind == Kind::Panel {
            panels += 1;
            continue;
        }
        let own = if e.config.trim().is_empty() {
            cfg.clone()
        } else {
            let p = queue::resolve(&e.config, &dir);
            crate::config::MachineConfig::parse(&read(&p, MAX_CONFIG_BYTES as u64)?).map_err(l)?
        };
        let source = queue::resolve(&e.source, &dir);
        let parsed = parse_all(&read(&source, own.max_file_bytes)?, &own.profile)?;
        let side = if e.side.trim().eq_ignore_ascii_case("bottom") {
            Side::Bottom
        } else {
            Side::Top
        };
        let mut parts = parsed.parts;
        crate::marks::take_fiducial_parts(&mut parts, &own.fiducial_words, &own.fiducial_refs);
        groups
            .entry(queue::resolve(&e.feeders, &dir))
            .or_default()
            .push(JobNeed {
                name: e.name.clone(),
                parts: parts.into_iter().filter(|p| p.side == side).collect(),
                boards,
            });
    }
    let mut text = String::new();
    if panels > 0 {
        text.push_str(&format!("{panels} panel jobs are not counted\n"));
    }
    let mut inputs = vec![path.to_string()];
    if groups.is_empty() {
        text.push_str("nothing to count: no job of a table of parts is still to be made\n");
        return Ok(QueueReport {
            text,
            csv: None,
            short: 0,
            inputs,
        });
    }
    let mut all_csv = String::new();
    let mut short = 0usize;
    for (feeders_path, jobs) in &groups {
        let feeders =
            crate::feeding::from_csv_with(&read(feeders_path, cfg.max_file_bytes)?, cfg.tray_fill)
                .map_err(l)?;
        let kinds = needs(jobs, &feeders);
        text.push_str(&format!("feeders {feeders_path}:\n"));
        text.push_str(&self::text(&kinds, jobs.len()));
        short += kinds.iter().filter(|k| k.short > 0).count();
        for (i, line) in self::csv(&kinds).lines().enumerate() {
            if i == 0 {
                if all_csv.is_empty() {
                    all_csv.push_str(&format!("feeders,{line}\n"));
                }
            } else {
                all_csv.push_str(&format!("{},{line}\n", csv_field(feeders_path)));
            }
        }
        inputs.push(feeders_path.clone());
    }
    Ok(QueueReport {
        text,
        csv: Some(all_csv),
        short,
        inputs,
    })
}
