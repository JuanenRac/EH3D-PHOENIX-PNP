// =============================================================================
// EH3D-PHOENIX-PNP - tests/hostile.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! Hostile input to every reader of a file, from a fixed seed so a failure comes back the same: the samples of the repository are damaged byte by byte (flipped, cut, doubled, filled with
//! NUL bytes, given numbers of a thousand digits or past the range of an integer) and given to the reader. What is asked: no panic and no loop (a time limit for each input). Other tests
//! read a table near the limits and ask that it is read well inside the time limit of the program (`read_max_ms`), and that a time that is spent stops the reading with
//! `PHOENIX-PNP-073`. The overflow checks of the release profile are run with `cargo test --profile release-checked --test hostile`.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::time::{Duration, Instant};

use eh3d_phoenix_pnp::bom::Bom;
use eh3d_phoenix_pnp::catalog::Catalog;
use eh3d_phoenix_pnp::config::MachineConfig;
use eh3d_phoenix_pnp::error::{Code, Lang};
use eh3d_phoenix_pnp::feeding;
use eh3d_phoenix_pnp::gerberpaste;
use eh3d_phoenix_pnp::kicadmod;
use eh3d_phoenix_pnp::panel::Panel;
use eh3d_phoenix_pnp::parts::{self, set_read_max_ms, ReadClock, READ_MAX_MS_DEFAULT};
use eh3d_phoenix_pnp::recipe::{Limits, Recipe};

/// The seed of every test: the same inputs on every computer.
const SEED: u64 = 0x5EED_9A9E_2026_0006;

/// The inputs a reader is given in one test.
const ROUNDS: usize = 250;

/// The longest a reader may take for one input.
const LIMIT: Duration = Duration::from_secs(10);

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

/// What a damaged copy may be given in the middle: numbers that break a sum.
const NUMBERS: [&str; 8] = [
    "99999999999999999999999999999",
    "-9223372036854775808",
    "9223372036854775807",
    "4294967296",
    "1e999",
    "-1e308",
    "0.0000000000000000000000001",
    "nan",
];

/// A damaged copy of `base`, from one to eight damages.
fn damage(rng: &mut Rng, base: &[u8]) -> Vec<u8> {
    let mut out = base.to_vec();
    for _ in 0..=rng.below(8) {
        let at = rng.below(out.len() + 1);
        match rng.below(8) {
            0 if !out.is_empty() => {
                let i = at.min(out.len() - 1);
                out[i] ^= 1 << rng.below(8);
            }
            1 => {
                let n = rng.below(16);
                for _ in 0..n {
                    out.insert(at.min(out.len()), rng.next() as u8);
                }
            }
            2 => out.truncate(at),
            3 if !out.is_empty() => {
                let end = (at + rng.below(64)).min(out.len());
                out.drain(at.min(end)..end);
            }
            4 if !out.is_empty() => {
                let end = (at + rng.below(200)).min(out.len());
                let piece = out[at.min(end)..end].to_vec();
                for _ in 0..=rng.below(20) {
                    out.splice(at.min(out.len())..at.min(out.len()), piece.clone());
                }
            }
            5 => {
                let number = NUMBERS[rng.below(NUMBERS.len())];
                out.splice(at.min(out.len())..at.min(out.len()), number.bytes());
            }
            6 => {
                let n = rng.below(2000);
                out.splice(
                    at.min(out.len())..at.min(out.len()),
                    std::iter::repeat_n(0, n),
                );
            }
            _ => {
                let digits = vec![b'9'; 1 + rng.below(1500)];
                out.splice(at.min(out.len())..at.min(out.len()), digits);
            }
        }
    }
    out
}

/// A short stable name of a damaged copy, so that a failure says which one without naming a file.
fn short_hash(bytes: &[u8]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h = (h ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// Runs `read` over the damaged copies of every sample, with the time limit for each.
fn hold(name: &str, samples: &[&str], read: impl Fn(&[u8])) {
    let mut rng = Rng(name
        .bytes()
        .fold(SEED, |h, b| h.rotate_left(5) ^ u64::from(b)));
    for (n, sample) in samples.iter().enumerate() {
        for round in 0..ROUNDS {
            let copy = damage(&mut rng, sample.as_bytes());
            let start = Instant::now();
            let done = catch_unwind(AssertUnwindSafe(|| read(&copy)));
            let tag = format!("{name} #{n} round {round} ({})", short_hash(&copy));
            assert!(done.is_ok(), "{tag}: Panic");
            assert!(start.elapsed() < LIMIT, "{tag}: Slow");
        }
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

const POSITIONS: &str = include_str!("../examples/board.pos");
const CENTROID: &str = include_str!("../examples/centroid.csv");
const FEEDERS: &str = include_str!("../examples/feeders.csv");
const BOM: &str = include_str!("../examples/bom.csv");
const CATALOG: &str = include_str!("../examples/catalog.csv");
const PACKAGES: &str = include_str!("../examples/packages.csv");
const MACHINE: &str = include_str!("../examples/machine.cfg");
const PANEL: &str = include_str!("../examples/panel.json");
const RECIPE: &str = include_str!("../examples/job.recipe");
const FOOTPRINT: &str = include_str!("../examples/chip_0603.kicad_mod");
const PASTE: &str = "G04 paste layer*\n%FSLAX24Y24*%\n%MOMM*%\n%ADD10C,0.5*%\n%ADD11R,0.6X0.5*%\n%ADD12O,1.2X0.4*%\nD10*\nX10000Y20000D03*\nD11*\nX15000Y20000D03*\nD12*\nX-5000Y-2500D03*\nX0Y0D02*\nX50000Y0D01*\nM02*\n";

#[test]
fn the_tables_of_parts_feeders_and_packages_survive_the_same_damage() {
    hold("positions", &[POSITIONS, CENTROID], |b| {
        let _ = parts::parse(&text(b));
        let _ = parts::from_csv(&text(b));
    });
    hold("feeders", &[FEEDERS], |b| {
        let _ = feeding::from_csv(&text(b));
    });
    hold("bom", &[BOM], |b| {
        let _ = Bom::parse(&text(b), 1000);
    });
    hold("catalog", &[CATALOG, PACKAGES], |b| {
        let mut catalog = Catalog::new();
        let _ = catalog.add_packages(&text(b));
        let _ = catalog.add_parts(&text(b));
    });
}

#[test]
fn the_files_of_settings_a_panel_and_a_recipe_survive_the_same_damage() {
    hold("config", &[MACHINE], |b| {
        let _ = MachineConfig::parse(&text(b));
    });
    hold("panel", &[PANEL], |b| {
        let _ = Panel::parse(&text(b));
    });
    hold("recipe", &[RECIPE], |b| {
        let _ = Recipe::parse(&text(b), &Limits::default());
    });
}

#[test]
fn a_footprint_of_kicad_and_a_gerber_paste_layer_survive_the_same_damage() {
    hold("footprint", &[FOOTPRINT], |b| {
        let _ = kicadmod::parse_footprint_bytes(b.to_vec());
    });
    hold("paste", &[PASTE], |b| {
        let _ = gerberpaste::parse(&text(b), 0.12);
    });
}

/// A table of `rows` positions, one on each line.
fn positions(rows: usize) -> String {
    let mut table = String::from("Ref,Val,Package,PosX,PosY,Rot,Side\n");
    for i in 0..rows {
        table.push_str(&format!(
            "R{i},10k,R_0603,{}.5,{}.25,{},top\n",
            i % 400,
            (i * 7) % 300,
            (i % 4) * 90
        ));
    }
    table
}

#[test]
fn a_table_near_the_limit_of_parts_is_read_inside_the_time_limit() {
    set_read_max_ms(READ_MAX_MS_DEFAULT);
    let budget = Duration::from_millis(READ_MAX_MS_DEFAULT * 3);
    let table = positions(parts::MAX_PARTS - 1);
    let start = Instant::now();
    let read = parts::parse(&table);
    assert!(start.elapsed() < budget, "positions: Slow");
    assert_eq!(read.map(|p| p.len()), Ok(parts::MAX_PARTS - 1));

    let mut bom = String::from("Designator,Comment,Footprint,Quantity\n");
    for i in 0..40_000 {
        bom.push_str(&format!("R{i},10k,R_0603,1\n"));
    }
    let start = Instant::now();
    let _ = Bom::parse(&bom, 100_000);
    assert!(start.elapsed() < budget, "bom: Slow");

    let mut feeders = String::from(FEEDERS.lines().next().unwrap_or(""));
    feeders.push('\n');
    for line in FEEDERS.lines().skip(1).cycle().take(20_000) {
        feeders.push_str(line);
        feeders.push('\n');
    }
    let start = Instant::now();
    let _ = feeding::from_csv(&feeders);
    assert!(start.elapsed() < budget, "feeders: Slow");

    let mut paste = String::from("%FSLAX24Y24*%\n%MOMM*%\n%ADD10R,0.6X0.5*%\nD10*\n");
    for i in 0..200_000 {
        paste.push_str(&format!("X{}Y{}D03*\n", (i % 900) * 100, (i / 900) * 100));
    }
    paste.push_str("M02*\n");
    let start = Instant::now();
    let _ = gerberpaste::parse(&paste, 0.12);
    assert!(start.elapsed() < budget, "paste: Slow");
}

#[test]
fn a_time_that_is_spent_stops_the_reading_with_its_own_code() {
    // a clock with no time left says it, in the eight languages
    let clock = ReadClock::with_limit(0);
    std::thread::sleep(Duration::from_millis(5));
    let e = clock.check().unwrap_err();
    assert_eq!(e.code, Code::TooSlow);
    assert_eq!(e.code.label(), "PHOENIX-PNP-073");
    assert_eq!(e.code.number(), 73);
    assert!(Code::ALL.contains(&Code::TooSlow));
    let mut said = std::collections::BTreeSet::new();
    for lang in Lang::ALL {
        let message = Code::TooSlow.message(lang);
        assert!(message.contains("read_max_ms"), "{}", lang.code());
        assert!(e.localized(lang).starts_with("PHOENIX-PNP-073: "));
        said.insert(message);
    }
    assert_eq!(said.len(), 8);
    // a table that takes longer than the limit of the thread is stopped by the reader of tables, whatever the table
    set_read_max_ms(0);
    let table = positions(40_000);
    let got = parts::parse(&table);
    set_read_max_ms(READ_MAX_MS_DEFAULT);
    let message = got.unwrap_err();
    assert!(message.contains("PHOENIX-PNP-073"), "{message}");
    assert!(parts::parse(&table).is_ok());
}

#[test]
fn the_time_limit_is_a_setting_with_a_range() {
    let d = MachineConfig::default();
    assert_eq!(d.read_max_ms, READ_MAX_MS_DEFAULT);
    assert!(eh3d_phoenix_pnp::config::KEYS.contains(&"read_max_ms"));
    let c = MachineConfig::parse("read_max_ms = 2500\n").unwrap();
    assert_eq!(c.read_max_ms, 2500);
    for bad in ["99", "600001", "soon", "-5"] {
        let e = MachineConfig::parse(&format!("read_max_ms = {bad}\n")).unwrap_err();
        assert!(e.to_string().contains("read_max_ms"), "{bad}: {e}");
    }
    // the example file says the default
    let e = MachineConfig::parse(MACHINE).unwrap();
    assert_eq!(e.read_max_ms, d.read_max_ms);
    set_read_max_ms(READ_MAX_MS_DEFAULT);
}
