// =============================================================================
// EH3D-PHOENIX-PNP - src/commands.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// EH3D-PHOENIX-PNP - the commands that use the configuration of the machine.
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D). GPL-3.0-or-later.
//
// `schedule`, `preflight`, `simulate`, `loadsheet` and `config-check`: they read the configuration, the tables of parts and packages and the panel, and use the library for the rest.

use crate::cli_args::{finish, flag, num, switch};
use crate::cmd_nodes::fail;
use eh3d_phoenix_pnp::asidesheet;
use eh3d_phoenix_pnp::catalog::Catalog;
use eh3d_phoenix_pnp::compare;
use eh3d_phoenix_pnp::config::VisionMode;
use eh3d_phoenix_pnp::config::{MachineConfig, OrderStrategy, MAX_CONFIG_BYTES};
use eh3d_phoenix_pnp::error::{Code, Lang, Notice, PnpError};
use eh3d_phoenix_pnp::exchange;
use eh3d_phoenix_pnp::export;
use eh3d_phoenix_pnp::feeding::{self, FeederSpec, Picks};
use eh3d_phoenix_pnp::feedrep;
use eh3d_phoenix_pnp::fidcheck;
use eh3d_phoenix_pnp::fiducial;
use eh3d_phoenix_pnp::heads::plan_heads;
use eh3d_phoenix_pnp::hooks;
use eh3d_phoenix_pnp::hotspots;
use eh3d_phoenix_pnp::import::{self, expand_references, ColumnMap, Format};
use eh3d_phoenix_pnp::job::{Job, Phase};
use eh3d_phoenix_pnp::journal;
use eh3d_phoenix_pnp::loadsheet;
use eh3d_phoenix_pnp::marks;
use eh3d_phoenix_pnp::model::Machine;
use eh3d_phoenix_pnp::model::Offset;
use eh3d_phoenix_pnp::msg8::say;
use eh3d_phoenix_pnp::nozzlelife;
use eh3d_phoenix_pnp::nozzles;
use eh3d_phoenix_pnp::panel::Panel;
use eh3d_phoenix_pnp::parts::{
    bottom_table, parse_all, parse_with, take_references, BottomRotation, Part, Side,
};
use eh3d_phoenix_pnp::planner::{plan_advanced, AdvancedPlan, Options};
use eh3d_phoenix_pnp::preflight::{
    has_errors, has_errors_left, preflight, to_text, Check, Severity, Source,
};
use eh3d_phoenix_pnp::preview;
use eh3d_phoenix_pnp::recipe::{Limits, Recipe};
use eh3d_phoenix_pnp::report::{self, ReportCheck, ReportInput};
use eh3d_phoenix_pnp::runs;
use eh3d_phoenix_pnp::runway;
use eh3d_phoenix_pnp::seen::{Seen, LOOSE_HEADER};
use eh3d_phoenix_pnp::setup;
use eh3d_phoenix_pnp::shiftoee;
use eh3d_phoenix_pnp::shiftplan;
use eh3d_phoenix_pnp::sim::Rng;
use eh3d_phoenix_pnp::slots;
use eh3d_phoenix_pnp::tapesteps;
use eh3d_phoenix_pnp::vision::{
    find_loose_parts, find_tape_holes, measure_image, measure_joined, plan_shots, render,
    render_loose, render_tiles, slot_occupied, wrap, Axis, Profiles, VisionConfig, MAX_TILES,
    MAX_VISION_BYTES,
};
use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};

/// Reads a text file no larger than `max` bytes. It must be UTF-8 (a byte order mark of UTF-8 is taken off); UTF-16 and Latin-1 are refused with `PHOENIX-PNP-072`.
pub fn read_text(path: &str, max: u64) -> Result<String, String> {
    let meta = fs::metadata(path).map_err(|e| format!("{path}: {e}"))?;
    if meta.len() > max {
        return Err(PnpError::new(
            Code::FileTooBig,
            format!("{path} has {} bytes, the limit is {max}", meta.len()),
        )
        .to_string());
    }
    let bytes = fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    let decoded = eh3d_phoenix_pnp::parts::decode_text_noted(bytes)
        .map_err(|e| PnpError::new(e.code, format!("{path}: {}", e.detail)).to_string())?;
    if decoded.bom_removed {
        note(Notice::utf8_bom_removed(path));
    }
    Ok(decoded.text)
}

thread_local! {
    /// What the files read so far had that is told in the report of the command (never in a window), once for each file.
    static NOTICES: RefCell<Vec<Notice>> = const { RefCell::new(Vec::new()) };
}

/// Keeps a notice for the report of the command; the same notice of the same file is kept once.
fn note(notice: Notice) {
    NOTICES.with(|n| {
        let mut n = n.borrow_mut();
        if !n.contains(&notice) {
            n.push(notice);
        }
    });
}

/// The notices of the files read so far, in the order they were read.
pub fn notices() -> Vec<Notice> {
    NOTICES.with(|n| n.borrow().clone())
}

/// The notices as lines of a text report, in a language.
pub fn notice_lines(lang: Lang) -> String {
    notices().iter().map(|n| n.line(lang) + "\n").collect()
}

/// Writes beside and renames, so that a failure leaves the old file whole.
pub fn write_atomic(out: &str, text: &str) -> Result<(), String> {
    let tmp = format!("{out}.tmp");
    fs::write(&tmp, text)
        .and_then(|()| fs::rename(&tmp, out))
        .map_err(|e| {
            let _ = fs::remove_file(&tmp);
            format!("{out}: {e}")
        })
}

/// Writes an output of a command. A file that is there and holds something else is kept as a copy beside it, and that is said.
fn write_output(out: &str, text: &str, lang: Lang) -> Result<(), String> {
    if let Some(copy) = report::write_keeping(out, text).map_err(|e| e.localized(lang))? {
        println!(
            "{}",
            say(
                lang,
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
                &[("name", out.to_string()), ("copy", copy)],
            )
        );
    }
    Ok(())
}

/// Two outputs of one command are never one file: the second would take the place of the first.
fn refuse_twice(outputs: &[&String], lang: Lang) -> Result<(), String> {
    for (i, first) in outputs.iter().enumerate() {
        if outputs[i + 1..]
            .iter()
            .any(|other| eh3d_phoenix_pnp::pathid::same(first, other))
        {
            return Err(say(
                lang,
                &[
                    "{name}: the same file is given for two outputs",
                    "{name}: se ha dado el mismo fichero para dos salidas",
                    "{name}: dieselbe Datei ist für zwei Ausgaben angegeben",
                    "{name} : le même fichier est donné pour deux sorties",
                    "{name}: lo stesso file è indicato per due uscite",
                    "{name}: 同じファイルが二つの出力に指定されています",
                    "{name}：两个输出指定了同一个文件",
                    "{name}: o mesmo ficheiro foi indicado para duas saídas",
                ],
                &[("name", first.to_string())],
            ));
        }
    }
    Ok(())
}

/// An output file is never one of the files it was made from.
pub fn refuse_same_file(inputs: &[String], out: &str) -> Result<(), String> {
    // the same file by where it leads, or, for a file that is not there yet, by the way its path is written once the separators, the `..` and the capitals are taken out
    let same = |a: &str, b: &str| match (Path::new(a).canonicalize(), Path::new(b).canonicalize()) {
        (Ok(x), Ok(y)) => x == y,
        _ => eh3d_phoenix_pnp::pathid::same(a, b),
    };
    if inputs.iter().any(|input| same(input, out)) {
        return Err(format!(
            "{out}: the output file is also an input; write the plan to a new file"
        ));
    }
    Ok(())
}

/// What every command that plans needs: the configuration (with the options of the command line on top), the tables, the side of the board and the panel.
pub struct Common {
    pub cfg: MachineConfig,
    pub catalog: Catalog,
    pub opts: Options,
    pub lang: Lang,
    pub panel: Option<String>,
    /// The file with the measured places of the fiducials of the panel.
    pub fiducials: Option<String>,
    /// The references that `--dnp` leaves out of the plan.
    pub dnp: Vec<String>,
    /// The boards of the panel that `--x-out` marks as bad, by their path (`A`, `B/C`).
    pub x_out: Vec<String>,
    /// The marks next to the parts that `--local-marks` and `--local-measured` give.
    pub local: Option<fidcheck::LocalInput>,
    pub inputs: Vec<String>,
}

/// Takes the shared options out of `args`.
pub fn common(args: &mut Vec<String>) -> Result<Common, String> {
    let lang_option = match flag(args, "--lang")? {
        Some(l) => Some(
            Lang::from_code(&l)
                .ok_or_else(|| format!("--lang '{l}' is not one of en es de fr it ja zh pt"))?,
        ),
        None => None,
    };
    let early = lang_option.unwrap_or(Lang::En);
    let mut inputs = Vec::new();
    let mut cfg = match flag(args, "--config")? {
        Some(p) => {
            let text = read_text(&p, MAX_CONFIG_BYTES as u64)?;
            inputs.push(p);
            let parsed = MachineConfig::parse(&text).map_err(|e| e.localized(early))?;
            for note in MachineConfig::deprecation_notes(&text) {
                eprintln!("note: {note}");
            }
            parsed
        }
        None => MachineConfig::default(),
    };
    let lang = lang_option.unwrap_or(cfg.language);
    if let Some(v) = flag(args, "--nozzles")? {
        let n = num(&v, "--nozzles")?;
        if n.fract() != 0.0 || !(1.0..=6.0).contains(&n) {
            return Err(format!("--nozzles {v} is not a whole number from 1 to 6"));
        }
        cfg.nozzles = n as usize;
    }
    if let Some(v) = flag(args, "--speed")? {
        let s = num(&v, "--speed")?;
        if !(1.0..=5000.0).contains(&s) {
            return Err(format!("--speed {v} is not from 1 to 5000"));
        }
        cfg.x_speed_mm_s = s;
        cfg.y_speed_mm_s = s;
    }
    if let Some(v) = flag(args, "--order")? {
        cfg.order = OrderStrategy::parse(&v).ok_or_else(|| {
            format!("--order '{v}' is not one of nearest part height_part pick tips none")
        })?;
    }
    cfg.validate().map_err(|e| e.localized(lang))?;
    let mut opts = Options::default();
    if let Some(v) = flag(args, "--side")? {
        opts.side = match v.as_str() {
            "top" => Side::Top,
            "bottom" => Side::Bottom,
            other => return Err(format!("--side '{other}' is not top or bottom")),
        };
    }
    if let Some(v) = flag(args, "--board-width")? {
        opts.board_width_mm = Some(num(&v, "--board-width")?);
    }
    if let Some(v) = flag(args, "--origin-x")? {
        opts.origin_x_mm = num(&v, "--origin-x")?;
    }
    let mut catalog = Catalog::new();
    if let Some(p) = flag(args, "--packages")? {
        catalog
            .add_packages(&read_text(&p, cfg.max_file_bytes)?)
            .map_err(|e| e.localized(lang))?;
        inputs.push(p);
    }
    if let Some(p) = flag(args, "--catalog")? {
        catalog
            .add_parts(&read_text(&p, cfg.max_file_bytes)?)
            .map_err(|e| e.localized(lang))?;
        inputs.push(p);
    }
    let panel = flag(args, "--panel")?;
    if let Some(p) = &panel {
        inputs.push(p.clone());
    }
    let fiducials = flag(args, "--fiducials")?;
    if let Some(p) = &fiducials {
        if panel.is_none() {
            return Err("--fiducials needs --panel: the marks are the ones of the panel".into());
        }
        inputs.push(p.clone());
    }
    let x_out = match flag(args, "--x-out")? {
        Some(v) => {
            if panel.is_none() {
                return Err("--x-out needs --panel: it names boards of the panel".into());
            }
            marks::parse_list(&v)
        }
        None => Vec::new(),
    };
    let dnp: Vec<String> = match flag(args, "--dnp")? {
        Some(v) => v
            .split(',')
            .map(|r| r.trim().to_string())
            .filter(|r| !r.is_empty())
            .collect(),
        None => Vec::new(),
    };
    let local = match crate::cmd_drive::job_local(args, &cfg, lang)? {
        Some((input, files)) => {
            if panel.is_some() {
                return Err("--local-marks cannot be used with --panel: the measured marks are in the coordinates of one position file".into());
            }
            if opts.side == Side::Bottom {
                return Err(crate::cmd_nodes::not_passed(
                    PnpError::new(
                        Code::FiducialBad,
                        "local marks are read for the top side only",
                    )
                    .localized(lang),
                ));
            }
            inputs.extend(files);
            Some(input)
        }
        None => None,
    };
    // marks measured on the turned board are already mirrored: mirroring the plan again would put every part on the wrong side of the board
    if fiducials.is_some() && opts.side == Side::Bottom {
        return Err(crate::cmd_nodes::not_passed(
            PnpError::new(
                Code::FiducialBad,
                "the measured marks of a panel are read for the top side only",
            )
            .localized(lang),
        ));
    }
    Ok(Common {
        local,
        cfg,
        catalog,
        opts,
        lang,
        panel,
        fiducials,
        dnp,
        x_out,
        inputs,
    })
}

/// What `load_parts` gives: the parts to mount, how many of the positional words they took (0 for a panel, else 1) and the parts left out as not to be mounted, with the board files that a panel names.
type Loaded = (Vec<Part>, usize, Vec<Part>, Vec<String>);

/// The parts of the board (or of the panel), with the rotation corrections of the configuration applied; the parts that a column of mounting or `--dnp` leaves out come apart.
fn load_parts(args: &[String], c: &Common) -> Result<Loaded, String> {
    let lang = c.lang;
    let l = move |e: PnpError| e.localized(lang);
    let max = c.cfg.max_file_bytes;
    let profile = &c.cfg.profile;
    let left_out: RefCell<Vec<Part>> = RefCell::new(Vec::new());
    let boards: RefCell<Vec<String>> = RefCell::new(Vec::new());
    let (mut parts, used) = if let Some(panel_path) = &c.panel {
        let panel = Panel::parse(&read_text(panel_path, max)?).map_err(l)?;
        let base = Path::new(panel_path)
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_default();
        let load = |file: &str| -> Result<Vec<Part>, String> {
            let board = base.join(file).to_string_lossy().into_owned();
            let text = read_text(&board, max)?;
            boards.borrow_mut().push(board);
            let parsed = parse_all(&text, profile)?;
            left_out.borrow_mut().extend(parsed.dnp);
            Ok(parsed.parts)
        };
        let expanded = panel.expand_with(&load, &c.x_out).map_err(l)?;
        for path in &expanded.x_out {
            println!("x-out: {path} is marked as bad and is left out");
        }
        let mut parts = expanded.parts;
        let marks_as_parts =
            marks::take_fiducial_parts(&mut parts, &c.cfg.fiducial_words, &c.cfg.fiducial_refs);
        if !marks_as_parts.is_empty() {
            let names: Vec<&str> = marks_as_parts
                .iter()
                .map(|p| p.reference.as_str())
                .collect();
            println!(
                "fiducial parts: {} are marks of their boards and are not placed ({})",
                names.len(),
                names.join(", ")
            );
        }
        if let Some(path) = &c.fiducials {
            let measured = fiducial::parse_measured(&read_text(path, max)?).map_err(l)?;
            let board_marks = marks::marks_of(&marks_as_parts);
            let fits = marks::fit_levels_with(
                &expanded.fiducials,
                &board_marks,
                &measured,
                c.cfg.fiducial_mode,
                c.cfg.fiducial_max_residual_mm,
                c.cfg.fiducial_reject,
            )
            .map_err(l)?;
            for m in &measured {
                if !fits.iter().any(|f| f.fit.ids.contains(&m.0)) {
                    println!(
                        "fiducials: the mark {} is far from where the fit puts it and is left out",
                        m.0
                    );
                }
            }
            marks::correct_levels(&mut parts, &fits);
            for level in &fits {
                let label = if level.group.is_empty() {
                    "fiducials".to_string()
                } else {
                    format!("fiducials of {}", level.group)
                };
                println!(
                    "{label}: {} marks, {} fit, turn {:.3} degrees, residual {:.3} mm (largest {:.3} mm)",
                    level.fit.ids.len(),
                    level.fit.mode.name(),
                    level.fit.transform.rotation_deg(),
                    level.fit.rms,
                    level.fit.max
                );
            }
            if c.cfg.fiducial_check != fidcheck::Policy::Off {
                let mut design = expanded.fiducials.clone();
                design.extend(board_marks.iter().cloned());
                let limits = fidcheck::Limits {
                    max_rotation_deg: c.cfg.fiducial_max_rotation_deg,
                    scale_tol_percent: c.cfg.fiducial_scale_tol_percent,
                    shear_tol_deg: c.cfg.fiducial_shear_tol_deg,
                    max_shift_mm: c.cfg.fiducial_max_shift_mm,
                    level_turn_deg: c.cfg.fiducial_level_turn_deg,
                };
                for (group, check) in fidcheck::check_levels(&fits, &design, &limits) {
                    if check.ok() {
                        continue;
                    }
                    if c.cfg.fiducial_check == fidcheck::Policy::Refuse {
                        return Err(l(fidcheck::refusal(&group, &check)));
                    }
                    let who = if group.is_empty() {
                        "the panel"
                    } else {
                        group.as_str()
                    };
                    println!("fiducial check: {who}: {}", check.text());
                }
            }
        }
        (parts, 0)
    } else {
        let path = args.first().ok_or("a file of parts is needed")?;
        let parsed = parse_all(&read_text(path, max)?, profile)?;
        left_out.borrow_mut().extend(parsed.dnp);
        let mut parts = parsed.parts;
        let marks_as_parts =
            marks::take_fiducial_parts(&mut parts, &c.cfg.fiducial_words, &c.cfg.fiducial_refs);
        if !marks_as_parts.is_empty() {
            let names: Vec<&str> = marks_as_parts
                .iter()
                .map(|p| p.reference.as_str())
                .collect();
            println!(
                "fiducial parts: {} are marks of the board and are not placed ({})",
                names.len(),
                names.join(", ")
            );
        }
        (parts, 1)
    };
    let mut dnp = left_out.into_inner();
    if !c.dnp.is_empty() {
        dnp.extend(take_references(&mut parts, &c.dnp)?);
    }
    if parts.len() > c.cfg.max_parts {
        return Err(PnpError::new(
            Code::TooManyParts,
            format!("{} parts, the limit is {}", parts.len(), c.cfg.max_parts),
        )
        .localized(lang));
    }
    if let Some(input) = &c.local {
        let refined = fidcheck::apply_local(&parts, input, &c.cfg, lang)
            .map_err(|e| crate::cmd_nodes::not_passed(l(e)))?;
        print!("{}", refined.text(lang));
        parts = refined.parts;
    }
    c.cfg.rotation_table().map_err(l)?.apply(&mut parts);
    Ok((parts, used, dnp, boards.into_inner()))
}

struct Prepared {
    c: Common,
    parts: Vec<Part>,
    /// The parts left out as not to be mounted.
    dnp: Vec<Part>,
    feeders: Vec<FeederSpec>,
    picks: Picks,
    /// What a camera saw of the feeders.
    seen: Seen,
    /// The positional words that are left once the board and the feeders are taken.
    rest: Vec<String>,
    inputs: Vec<String>,
}

/// Reads everything a plan needs; `extra` is how many more words the command takes.
fn prepare(mut args: Vec<String>, extra: usize) -> Result<Prepared, String> {
    let c = common(&mut args)?;
    let pick_offsets = flag(&mut args, "--pick-offsets")?;
    let loose_seen = flag(&mut args, "--loose-seen")?;
    let used = usize::from(c.panel.is_none());
    finish(&args, used + 1 + extra)?;
    let (parts, used, dnp, boards) = load_parts(&args, &c)?;
    let lang = c.lang;
    let feeders_path = args.get(used).ok_or("a file of feeders is needed")?;
    let mut feeders = feeding::from_csv_with(
        &read_text(feeders_path, c.cfg.max_file_bytes)?,
        c.cfg.tray_fill,
    )
    .map_err(|e| e.localized(lang))?;
    let mut inputs = c.inputs.clone();
    inputs.extend(boards);
    let mut seen = Seen::default();
    if let Some(file) = &pick_offsets {
        seen.read_offsets(&read_text(file, c.cfg.max_file_bytes)?, &c.cfg, lang)?;
        inputs.push(file.clone());
    }
    if let Some(file) = &loose_seen {
        seen.read_loose(&read_text(file, c.cfg.max_file_bytes)?)?;
        inputs.push(file.clone());
    }
    seen.move_picks(&mut feeders)?;
    let picks = feeding::assign(&parts, &feeders, Some(c.opts.side));
    if let Some(warning) = feeding::turned_warning(feeders.iter().filter(|f| f.enabled), lang) {
        eprintln!("{warning}");
    }
    if c.panel.is_none() {
        inputs.push(args[0].clone());
    }
    inputs.push(feeders_path.clone());
    let rest = args[used + 1..].to_vec();
    Ok(Prepared {
        c,
        parts,
        dnp,
        feeders,
        picks,
        seen,
        rest,
        inputs,
    })
}

struct Planned {
    plan: AdvancedPlan,
    undefined: Vec<(String, usize)>,
    checks: Vec<Check>,
}

fn make_plan(p: &Prepared) -> Result<Planned, String> {
    let lang = p.c.lang;
    let side_parts: Vec<Part> = p
        .parts
        .iter()
        .filter(|x| x.side == p.c.opts.side)
        .cloned()
        .collect();
    let undefined = p.c.catalog.undefined(&side_parts);
    let mut plan = plan_advanced(
        &p.parts,
        &p.feeders,
        &p.picks,
        &p.c.catalog,
        &p.c.cfg,
        &p.c.opts,
    )
    .map_err(|e| e.localized(lang))?;
    p.seen
        .take_loose(&mut plan.plan.placements, &p.feeders, true)
        .map_err(|e| e.localized(lang))?;
    let mut checks = preflight(
        &p.parts,
        p.c.opts.side,
        &p.picks,
        &p.c.catalog,
        &p.c.cfg,
        Some(&plan),
    );
    // the parts that are not to be mounted are told apart, so that nobody looks for them on the board
    for d in p.dnp.iter().filter(|d| d.side == p.c.opts.side) {
        checks.push(Check {
            severity: Severity::Info,
            source: Source::Part(d.reference.clone()),
            message: "marked as not to be mounted: it is left out of the plan".to_string(),
        });
    }
    Ok(Planned {
        plan,
        undefined,
        checks,
    })
}

fn stop_on_errors(p: &Prepared, planned: &Planned, partial: bool) -> Result<(), String> {
    print!("{}", to_text(&planned.checks));
    print!("{}", notice_lines(p.c.lang));
    if has_errors(&planned.checks) && !partial {
        return Err(crate::cmd_nodes::not_passed(
            PnpError::new(
                Code::PreflightFailed,
                "use --partial to go on with only what can be placed",
            )
            .localized(p.c.lang),
        ));
    }
    Ok(())
}

/// A file of the plan is never written while the plan that would go in it has errors. `--partial` only leaves out the parts that cannot be fed: any other error stays in the plan.
fn refuse_plan_with_errors(p: &Prepared, planned: &Planned) -> Result<(), String> {
    if !has_errors_left(&planned.checks, &p.picks) {
        return Ok(());
    }
    let why = say(
        p.c.lang,
        &[
            "the plan has errors that --partial does not leave out: nothing was written",
            "el plan tiene errores que --partial no deja fuera: no se ha escrito nada",
            "der Plan hat Fehler, die --partial nicht weglässt: nichts wurde geschrieben",
            "le plan contient des erreurs que --partial n'écarte pas : rien n'a été écrit",
            "il piano ha errori che --partial non esclude: non è stato scritto nulla",
            "計画には --partial で除外できないエラーがあるため、何も書き込んでいません",
            "计划中有 --partial 无法排除的错误：未写入任何内容",
            "o plano tem erros que --partial não deixa de fora: nada foi escrito",
        ],
        &[],
    );
    Err(crate::cmd_nodes::not_passed(
        PnpError::new(Code::PreflightFailed, why).localized(p.c.lang),
    ))
}

/// `order-compare`: the board planned with every order of the places and every way of changing the nozzle tips, side by side, with the fastest of each marked and what it would save over
/// the configuration. Nothing is written and no configuration is changed.
pub fn order_compare(args: Vec<String>) -> Result<(), String> {
    let p = prepare(args, 0)?;
    let lang = p.c.lang;
    let found = compare::compare(
        &p.parts,
        &p.feeders,
        &p.picks,
        &p.c.catalog,
        &p.c.cfg,
        &p.c.opts,
    )
    .map_err(|e| e.localized(lang))?;
    print!("{}{}", found.text(), found.advice());
    Ok(())
}

/// `schedule`: the plan with the configuration of the machine.
pub fn schedule(mut args: Vec<String>) -> Result<(), String> {
    let report = flag(&mut args, "--report-text")?;
    let gcode = flag(&mut args, "--gcode")?;
    let missing = flag(&mut args, "--missing")?;
    let svg = flag(&mut args, "--svg")?;
    let partial = switch(&mut args, "--partial");
    let p = prepare(args, 1)?;
    let out = p
        .rest
        .first()
        .ok_or("schedule needs an output file")?
        .clone();
    for o in [
        Some(&out),
        report.as_ref(),
        gcode.as_ref(),
        missing.as_ref(),
        svg.as_ref(),
    ]
    .into_iter()
    .flatten()
    {
        refuse_same_file(&p.inputs, o)?;
    }
    let outputs: Vec<&String> = [
        Some(&out),
        report.as_ref(),
        gcode.as_ref(),
        missing.as_ref(),
        svg.as_ref(),
    ]
    .into_iter()
    .flatten()
    .collect();
    refuse_twice(&outputs, p.c.lang)?;
    // the picture is never written over a file: that is told before anything is written, not after
    if let Some(s) = &svg {
        if Path::new(s).exists() {
            return Err(PnpError::new(Code::ReportExists, s.as_str()).localized(p.c.lang));
        }
    }
    let planned = make_plan(&p)?;
    // the list of what is missing is wanted most when the plan cannot go on: it is written before the checks stop the command
    if let Some(m) = &missing {
        write_output(
            m,
            &export::missing_csv(&p.picks, &planned.undefined),
            p.c.lang,
        )?;
    }
    stop_on_errors(&p, &planned, partial)?;
    // with two or more heads the parts are shared out between them and the file also says what each head does
    let heads = if p.c.cfg.heads.len() >= 2 {
        Some(
            plan_heads(
                &p.parts,
                &p.feeders,
                &p.picks,
                &p.c.catalog,
                &p.c.cfg,
                &p.c.opts,
            )
            .map_err(|e| e.localized(p.c.lang))?,
        )
    } else {
        None
    };
    refuse_plan_with_errors(&p, &planned)?;
    let mut json = planned.plan.to_json();
    if let Some(h) = &heads {
        if let Ok(mut doc) = serde_json::from_str::<serde_json::Value>(&json) {
            doc["heads"] = h.to_value();
            json = serde_json::to_string_pretty(&doc).unwrap_or_default() + "\n";
        }
    }
    write_output(&out, &json, p.c.lang)?;
    if let Some(r) = &report {
        let mut text = export::report(&planned.plan, &p.picks, &planned.undefined);
        text.push_str(&export::dnp_text(&p.dnp));
        write_output(r, &text, p.c.lang)?;
    }
    if let Some(g) = &gcode {
        write_output(
            g,
            &export::gcode_with_runout(
                &planned.plan,
                p.c.cfg.nozzle_runout_mm,
                p.c.cfg.nozzle_runout_deg,
            ),
            p.c.lang,
        )?;
    }
    if let Some(s) = &svg {
        report::write_new(s, &preview::svg(&planned.plan, &p.feeders))
            .map_err(|e| e.localized(p.c.lang))?;
    }
    let pl = &planned.plan.plan;
    println!(
        "{} parts in {} batches, {:.0} mm of travel, about {:.0} s, {} tip changes",
        pl.placements.len(),
        pl.batches,
        pl.travel_mm,
        pl.seconds,
        planned.plan.tip_changes
    );
    if let Some(h) = &heads {
        print!("{}", h.summary());
    }
    Ok(())
}

/// `preflight`: the checks, without writing anything.
pub fn run_preflight(args: Vec<String>) -> Result<(), String> {
    let p = prepare(args, 0)?;
    let planned = make_plan(&p)?;
    if planned.checks.is_empty() {
        println!("no findings");
    }
    stop_on_errors(&p, &planned, false)
}

fn phase_name(p: Phase) -> &'static str {
    match p {
        Phase::Ready => "ready",
        Phase::Paused => "paused",
        Phase::Stopped => "stopped by an error",
        Phase::Finished => "finished",
    }
}

/// The identity of the plan that `simulate` would run for these arguments (the hash of the plan and the text of the files it was made from), without running anything. The checks of the
/// plan must have no error.
pub fn plan_identity(args: Vec<String>) -> Result<String, String> {
    let p = prepare(args, 0)?;
    let lang = p.c.lang;
    let planned = make_plan(&p)?;
    if has_errors(&planned.checks) {
        return Err(crate::cmd_nodes::not_passed(
            PnpError::new(
                Code::PreflightFailed,
                "the checks of the plan found errors (see preflight)",
            )
            .localized(lang),
        ));
    }
    let mut files = Vec::new();
    for path in &p.inputs {
        files.push(read_text(
            path,
            p.c.cfg.max_file_bytes.max(MAX_CONFIG_BYTES as u64),
        )?);
    }
    let job = Job::new(planned.plan, p.feeders.clone(), p.c.cfg.clone())
        .map_err(|e| e.localized(lang))?;
    Ok(eh3d_phoenix_pnp::queue::identity(job.hash(), &files))
}

/// `job-export PARTS FEEDERS OUT [--state F]`: the plan and where the job is, in one JSON file for other programs (`exchange`). Without `--state` every part is pending and the job is
/// ready; with the saved state of a job (the one `simulate --state` writes) the file says what became of each part. The job is not run and nothing is moved.
pub fn job_export(mut args: Vec<String>) -> Result<(), String> {
    let state_path = flag(&mut args, "--state")?;
    let partial = switch(&mut args, "--partial");
    let p = prepare(args, 1)?;
    let out = p
        .rest
        .first()
        .ok_or("job-export needs an output file")?
        .clone();
    let mut inputs = p.inputs.clone();
    if let Some(sp) = &state_path {
        inputs.push(sp.clone());
    }
    refuse_same_file(&inputs, &out)?;
    let planned = make_plan(&p)?;
    stop_on_errors(&p, &planned, partial)?;
    refuse_plan_with_errors(&p, &planned)?;
    let lang = p.c.lang;
    let l = move |e: PnpError| e.localized(lang);
    let text = match &state_path {
        Some(sp) => {
            let mut job = Job::new(planned.plan, p.feeders.clone(), p.c.cfg.clone()).map_err(l)?;
            job.restore_state(&read_text(sp, p.c.cfg.max_file_bytes)?)
                .map_err(l)?;
            exchange::from_job(&job)
        }
        None => exchange::from_plan(&planned.plan),
    };
    write_output(&out, &text, lang)?;
    println!("wrote {out}");
    Ok(())
}

/// `aside-sheet PARTS FEEDERS --state F [--pending] [--out F]`: the parts that a person has to place by hand after the job of a saved state (`simulate --state`): the ones that were put
/// aside or left out and, with `--pending`, the ones the job did not get to, sorted by value and package. The sheet goes to the screen, or as a table to `--out` (never over a file that
/// exists, and never over a file that was read). The exit code is 1 when there is any part on it.
pub fn aside_sheet(mut args: Vec<String>) -> Result<(), String> {
    let state_path = flag(&mut args, "--state")?.ok_or("aside-sheet needs --state FILE")?;
    let pending = switch(&mut args, "--pending");
    let partial = switch(&mut args, "--partial");
    let out = flag(&mut args, "--out")?;
    let p = prepare(args, 0)?;
    let lang = p.c.lang;
    let l = move |e: PnpError| e.localized(lang);
    let mut inputs = p.inputs.clone();
    inputs.push(state_path.clone());
    if let Some(o) = &out {
        refuse_same_file(&inputs, o)?;
    }
    let planned = make_plan(&p)?;
    if has_errors(&planned.checks) && !partial {
        return Err(crate::cmd_nodes::not_passed(
            PnpError::new(
                Code::PreflightFailed,
                "use --partial to go on with only what can be placed",
            )
            .localized(lang),
        ));
    }
    let mut job = Job::new(planned.plan, p.feeders.clone(), p.c.cfg.clone()).map_err(l)?;
    job.restore_state(&read_text(&state_path, p.c.cfg.max_file_bytes)?)
        .map_err(l)?;
    let sheet = asidesheet::build(&job, &p.parts, pending);
    print!("{}", sheet.text());
    if let Some(o) = &out {
        report::write_new(o, &sheet.csv()).map_err(l)?;
        println!("written to {o}");
    }
    if sheet.rows.is_empty() {
        Ok(())
    } else {
        fail(format!("{} parts are left for a person", sheet.rows.len()))
    }
}

/// `feeder-slots PARTS FEEDERS [--max-plans N] [--out F]`: looks for the places of the feeders that make the plan of the board the fastest, by swapping the places of two feeders of the same
/// kind while that saves time. The report goes to the screen, or the table of feeders with the new places to `--out` (never over a file that exists, and never over a file that was read).
/// The exit code is 1 when a better way to stand the feeders exists.
pub fn feeder_slots(mut args: Vec<String>) -> Result<(), String> {
    let max_plans = match flag(&mut args, "--max-plans")? {
        Some(v) => {
            let n = num(&v, "--max-plans")?;
            if n.fract() != 0.0 || !(1.0..=1_000_000.0).contains(&n) {
                return Err(format!(
                    "--max-plans {v} is not a whole number from 1 to 1000000"
                ));
            }
            Some(n as usize)
        }
        None => None,
    };
    let out = flag(&mut args, "--out")?;
    let p = prepare(args, 0)?;
    let lang = p.c.lang;
    let l = move |e: PnpError| e.localized(lang);
    let feeders_path = p
        .inputs
        .last()
        .ok_or("a file of feeders is needed")?
        .clone();
    if let Some(o) = &out {
        refuse_same_file(&p.inputs, o)?;
    }
    let found = slots::optimize(
        &p.parts,
        &read_text(&feeders_path, p.c.cfg.max_file_bytes)?,
        &p.c.catalog,
        &p.c.cfg,
        &p.c.opts,
        max_plans.unwrap_or(p.c.cfg.feeder_slots_max_plans as usize),
    )
    .map_err(l)?;
    print!("{}", found.text());
    if let Some(o) = &out {
        report::write_new(o, &found.csv).map_err(l)?;
        println!("written to {o}");
    }
    if found.moves.is_empty() {
        Ok(())
    } else {
        fail(format!("{} feeders could stand better", found.moves.len()))
    }
}

/// `simulate-runs PARTS FEEDERS [--runs N] [--seed S] [--out F]`: the job run `N` times on the simulated machine, each time from another seed (`S`, `S + 1`, and so on; the `sim_seed` of the
/// settings when `--seed` is not given), and what the runs say as a whole. `--out` writes a row for each run (never over a file that exists, and never over a file that was read). The exit
/// code is 1 when a run did not place every part.
pub fn simulate_runs(mut args: Vec<String>) -> Result<(), String> {
    let count = match flag(&mut args, "--runs")? {
        Some(v) => {
            let n = num(&v, "--runs")?;
            if n.fract() != 0.0 || !(1.0..=runs::MAX_RUNS as f64).contains(&n) {
                return Err(format!(
                    "--runs {v} is not a whole number from 1 to {}",
                    runs::MAX_RUNS
                ));
            }
            Some(n as usize)
        }
        None => None,
    };
    let seed = match flag(&mut args, "--seed")? {
        Some(v) => Some(
            v.trim()
                .parse::<u64>()
                .map_err(|_| format!("--seed {v} is not a whole number"))?,
        ),
        None => None,
    };
    let out = flag(&mut args, "--out")?;
    let partial = switch(&mut args, "--partial");
    let p = prepare(args, 0)?;
    let lang = p.c.lang;
    let l = move |e: PnpError| e.localized(lang);
    if let Some(o) = &out {
        refuse_same_file(&p.inputs, o)?;
        if Path::new(o).exists() {
            return Err(PnpError::new(Code::ReportExists, o.as_str()).localized(lang));
        }
    }
    let planned = make_plan(&p)?;
    if has_errors(&planned.checks) && !partial {
        return Err(crate::cmd_nodes::not_passed(
            PnpError::new(
                Code::PreflightFailed,
                "use --partial to go on with only what can be placed",
            )
            .localized(lang),
        ));
    }
    let found = runs::run_many(
        &planned.plan,
        &p.feeders,
        &p.c.cfg,
        count.unwrap_or(p.c.cfg.simulate_runs_count as usize),
        seed.unwrap_or(p.c.cfg.sim_seed),
    )
    .map_err(l)?;
    print!("{}", found.text());
    if let Some(o) = &out {
        report::write_new(o, &found.csv()).map_err(l)?;
        println!("written to {o}");
    }
    if found.complete() == found.rows.len() {
        Ok(())
    } else {
        fail(format!(
            "{} runs did not place every part",
            found.rows.len() - found.complete()
        ))
    }
}

/// `reel-runway PARTS FEEDERS [--boards N] [--out F]`: how many whole boards each reel of the feeders that are switched on lasts, with the parts that are left over after them, the reel that
/// runs out first marked. The report goes to the screen, or the table to `--out` (never over a file that exists, and never over a file that was read). The exit code is 1 when a reel lasts
/// fewer boards than `--boards` (1 when it is not given).
pub fn reel_runway(mut args: Vec<String>) -> Result<(), String> {
    let wanted = match flag(&mut args, "--boards")? {
        Some(v) => {
            let n = num(&v, "--boards")?;
            if n.fract() != 0.0 || !(1.0..=1_000_000_000.0).contains(&n) {
                return Err(format!(
                    "--boards {v} is not a whole number from 1 to 1000000000"
                ));
            }
            n as u64
        }
        None => 1,
    };
    let out = flag(&mut args, "--out")?;
    let partial = switch(&mut args, "--partial");
    let p = prepare(args, 0)?;
    let lang = p.c.lang;
    if let Some(o) = &out {
        refuse_same_file(&p.inputs, o)?;
        if Path::new(o).exists() {
            return Err(PnpError::new(Code::ReportExists, o.as_str()).localized(lang));
        }
    }
    let planned = make_plan(&p)?;
    if has_errors(&planned.checks) && !partial {
        return Err(crate::cmd_nodes::not_passed(
            PnpError::new(
                Code::PreflightFailed,
                "use --partial to go on with only what can be placed",
            )
            .localized(lang),
        ));
    }
    let used: Vec<&str> = planned
        .plan
        .plan
        .placements
        .iter()
        .map(|x| x.feeder.as_str())
        .collect();
    let rows = runway::runway(&used, &p.feeders);
    print!("{}", runway::text(&rows, wanted));
    if let Some(o) = &out {
        report::write_new(o, &runway::csv(&rows)).map_err(|e| e.localized(lang))?;
        println!("written to {o}");
    }
    let short = runway::short_of(&rows, wanted).len();
    if short == 0 {
        Ok(())
    } else {
        fail(format!("{short} reels last fewer than {wanted} boards"))
    }
}

/// `nozzle-compare PARTS FEEDERS [--max N] [--out F]`: the board planned with one nozzle on the head, then two, up to `--max` (6 by default), side by side: the batches, the changes of tip, the
/// travel and the seconds, the fastest marked and what each nozzle takes off the one before. The heads of the configuration are left out. The report goes to the screen, or the table to
/// `--out` (never over a file that exists, and never over a file that was read). The exit code is 1 when no number of nozzles gives a plan.
pub fn nozzle_compare(mut args: Vec<String>) -> Result<(), String> {
    let most = match flag(&mut args, "--max")? {
        Some(v) => {
            let n = num(&v, "--max")?;
            if n.fract() != 0.0 || !(1.0..=nozzles::MAX_NOZZLES as f64).contains(&n) {
                return Err(format!(
                    "--max {v} is not a whole number from 1 to {}",
                    nozzles::MAX_NOZZLES
                ));
            }
            n as usize
        }
        None => nozzles::MAX_NOZZLES,
    };
    let out = flag(&mut args, "--out")?;
    let p = prepare(args, 0)?;
    let lang = p.c.lang;
    if let Some(o) = &out {
        refuse_same_file(&p.inputs, o)?;
        if Path::new(o).exists() {
            return Err(PnpError::new(Code::ReportExists, o.as_str()).localized(lang));
        }
    }
    let rows = nozzles::compare(
        &p.parts,
        &p.feeders,
        &p.picks,
        &p.c.catalog,
        &p.c.cfg,
        &p.c.opts,
        most,
    );
    print!(
        "{}",
        nozzles::text(&rows, p.c.cfg.nozzles, p.c.cfg.heads.len())
    );
    if let Some(o) = &out {
        report::write_new(o, &nozzles::csv(&rows)).map_err(|e| e.localized(lang))?;
        println!("written to {o}");
    }
    if nozzles::fastest(&rows).is_some() {
        Ok(())
    } else {
        fail("no plan could be made with any number of nozzles".to_string())
    }
}

/// `simulate-hotspots PARTS FEEDERS [--runs N] [--seed S] [--out F]`: the job run `N` times on the simulated machine, each time from another seed, and for each feeder the picks that failed, the
/// runs in which it was switched off and the parts of it that were put aside, the worst feeder first. `N` is `simulate_runs_count` of the settings when `--runs` is not given. `--out`
/// writes a row for each feeder (never over a file that exists, and never over a file that was read). The exit code is 1 when a feeder gave trouble in some run.
pub fn simulate_hotspots(mut args: Vec<String>) -> Result<(), String> {
    let count = match flag(&mut args, "--runs")? {
        Some(v) => {
            let n = num(&v, "--runs")?;
            if n.fract() != 0.0 || !(1.0..=runs::MAX_RUNS as f64).contains(&n) {
                return Err(format!(
                    "--runs {v} is not a whole number from 1 to {}",
                    runs::MAX_RUNS
                ));
            }
            Some(n as usize)
        }
        None => None,
    };
    let seed = match flag(&mut args, "--seed")? {
        Some(v) => Some(
            v.trim()
                .parse::<u64>()
                .map_err(|_| format!("--seed {v} is not a whole number"))?,
        ),
        None => None,
    };
    let out = flag(&mut args, "--out")?;
    let partial = switch(&mut args, "--partial");
    let p = prepare(args, 0)?;
    let lang = p.c.lang;
    let l = move |e: PnpError| e.localized(lang);
    if let Some(o) = &out {
        refuse_same_file(&p.inputs, o)?;
        if Path::new(o).exists() {
            return Err(PnpError::new(Code::ReportExists, o.as_str()).localized(lang));
        }
    }
    let planned = make_plan(&p)?;
    if has_errors(&planned.checks) && !partial {
        return Err(crate::cmd_nodes::not_passed(
            PnpError::new(
                Code::PreflightFailed,
                "use --partial to go on with only what can be placed",
            )
            .localized(lang),
        ));
    }
    let found = hotspots::run_many(
        &planned.plan,
        &p.feeders,
        &p.c.cfg,
        count.unwrap_or(p.c.cfg.simulate_runs_count as usize),
        seed.unwrap_or(p.c.cfg.sim_seed),
    )
    .map_err(l)?;
    print!("{}", found.text());
    if let Some(o) = &out {
        report::write_new(o, &found.csv()).map_err(l)?;
        println!("written to {o}");
    }
    let n = found.troubled().len();
    if n == 0 {
        Ok(())
    } else {
        fail(format!("{n} feeders gave trouble in the runs"))
    }
}

/// Runs the hooks of a job, while it goes (the events of every step) and when it stops (the events of its final state), or only lists them, with `dry`: what each one did is told, and none of it
/// changes the job or the exit code. The programs of a whole job are at most `hooks_max_runs`, each one gets `hooks_timeout_s` seconds, and the data of the event also go to its standard input.
struct HookRunner<'a> {
    rules: &'a [hooks::Rule],
    folder: PathBuf,
    dry: bool,
    left: usize,
    left_out: usize,
    timeout_s: f64,
    max_runs: u32,
}

impl<'a> HookRunner<'a> {
    fn new(rules: &'a [hooks::Rule], rules_path: &str, cfg: &MachineConfig, dry: bool) -> Self {
        let folder = Path::new(rules_path)
            .parent()
            .filter(|f| !f.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf();
        HookRunner {
            rules,
            folder,
            dry,
            left: cfg.hooks_max_runs as usize,
            left_out: 0,
            timeout_s: cfg.hooks_timeout_s,
            max_runs: cfg.hooks_max_runs,
        }
    }

    /// Whether any rule asks for an event that is told while the job goes.
    fn wants_steps(&self) -> bool {
        self.rules
            .iter()
            .any(|r| hooks::STEP_EVENTS.contains(&r.event.as_str()))
    }

    fn fire(&mut self, events: &[hooks::HookEvent]) {
        for e in events {
            let (calls, left_out) =
                hooks::calls_for(self.rules, std::slice::from_ref(e), self.left);
            self.left -= calls.len();
            self.left_out += left_out;
            let payload = e.payload();
            for c in &calls {
                if self.dry {
                    println!("hook (not run): {}", c.line());
                    continue;
                }
                match hooks::run_call_with(&self.folder, c, self.timeout_s, Some(&payload)) {
                    hooks::Outcome::Ran { code: 0, output } => {
                        println!("hook {}: ran{}", c.line(), shown(&output));
                    }
                    hooks::Outcome::Ran { code, output } => {
                        println!(
                            "hook {}: ended with code {code}{}",
                            c.line(),
                            shown(&output)
                        );
                    }
                    hooks::Outcome::TimedOut => {
                        println!("hook {}: stopped after {} s", c.line(), self.timeout_s)
                    }
                    hooks::Outcome::Failed(why) => println!("hook {}: not run, {why}", c.line()),
                }
            }
        }
    }

    /// Tells how many hooks were left out for the limit, once, at the end.
    fn finish(&self) {
        if self.left_out > 0 {
            println!(
                "{} more hooks were left out: hooks_max_runs is {}",
                self.left_out, self.max_runs
            );
        }
    }
}

fn shown(output: &str) -> String {
    if output.is_empty() {
        String::new()
    } else {
        format!(", it said: {}", output.replace('\n', " | "))
    }
}

/// `simulate`: carries the plan out on the simulated machine, and can pause, save the state and resume from it.
pub fn simulate(mut args: Vec<String>) -> Result<(), String> {
    let state_path = flag(&mut args, "--state")?;
    let report_path = flag(&mut args, "--report")?;
    let csv_path = flag(&mut args, "--report-csv")?;
    let text_path = flag(&mut args, "--report-text")?;
    let html_path = flag(&mut args, "--report-html")?;
    let feeders_path = flag(&mut args, "--report-feeders")?;
    let life_path = flag(&mut args, "--nozzle-life")?;
    let vision_path = flag(&mut args, "--vision")?;
    let profiles_path = flag(&mut args, "--vision-profiles")?;
    let recipe_path = flag(&mut args, "--recipe")?;
    let offsets_path = flag(&mut args, "--place-offsets")?;
    let hooks_path = flag(&mut args, "--hooks")?;
    let journal_path = flag(&mut args, "--journal")?;
    let readings_path = flag(&mut args, "--pick-readings")?;
    let hooks_dry = switch(&mut args, "--hooks-dry-run");
    let steps = match flag(&mut args, "--steps")? {
        Some(v) => {
            let n = num(&v, "--steps")?;
            if n.fract() != 0.0 || n < 1.0 {
                return Err(format!("--steps {v} is not a whole number from 1"));
            }
            Some(n as usize)
        }
        None => None,
    };
    let partial = switch(&mut args, "--partial");
    let mut p = prepare(args, 0)?;
    let lang = p.c.lang;
    let l = move |e: PnpError| e.localized(lang);
    let mut inputs = p.inputs.clone();
    // the steps of the recipe decide whether the align step and the vacuum check are on, before the plan is made
    let recipe = match &recipe_path {
        Some(rp) => {
            let r = read_recipe(rp, &p.c.cfg, lang)?;
            inputs.push(rp.clone());
            p.c.cfg = r.apply(&p.c.cfg);
            Some(r)
        }
        None => None,
    };
    let vision = match &vision_path {
        Some(vp) => {
            let settings =
                VisionConfig::parse(&read_text(vp, MAX_VISION_BYTES as u64)?).map_err(l)?;
            inputs.push(vp.clone());
            Some(settings)
        }
        None => None,
    };
    let profiles = match &profiles_path {
        Some(pp) => {
            if p.c.cfg.vision != VisionMode::Pipeline {
                return Err("--vision-profiles needs vision = pipeline in the settings".into());
            }
            let base = vision.clone().unwrap_or_default();
            let table =
                Profiles::parse(&read_text(pp, MAX_VISION_BYTES as u64)?, &base).map_err(l)?;
            inputs.push(pp.clone());
            Some(table)
        }
        None => None,
    };
    // the rules of the hooks are found valid, and allowed, before the job is run
    let hook_rules = match &hooks_path {
        Some(hp) => {
            if !hooks_dry {
                hooks::allowed(&p.c.cfg)?;
            }
            let rules = hooks::parse_rules(&read_text(hp, hooks::MAX_BYTES as u64)?).map_err(l)?;
            for w in hooks::warnings(&rules) {
                println!("{w}");
            }
            inputs.push(hp.clone());
            Some(rules)
        }
        None => {
            if hooks_dry {
                return Err("--hooks-dry-run needs --hooks FILE".into());
            }
            None
        }
    };
    // the offsets that were learned are found valid, and allowed, before the job is run
    let offsets = match &offsets_path {
        Some(op) => {
            eh3d_phoenix_pnp::learn::apply_allowed(&p.c.cfg)?;
            let learned =
                eh3d_phoenix_pnp::learn::Learned::parse(&read_text(op, p.c.cfg.max_file_bytes)?)
                    .map_err(l)?;
            inputs.push(op.clone());
            Some(learned.for_job(p.c.cfg.place_learn_cap_mm))
        }
        None => None,
    };
    for r in [
        &report_path,
        &csv_path,
        &text_path,
        &html_path,
        &journal_path,
    ]
    .into_iter()
    .flatten()
    {
        refuse_same_file(&inputs, r)?;
    }
    let outputs: Vec<&String> = [
        &state_path,
        &report_path,
        &csv_path,
        &text_path,
        &html_path,
        &journal_path,
        &readings_path,
        &feeders_path,
    ]
    .into_iter()
    .flatten()
    .collect();
    refuse_twice(&outputs, lang)?;
    // the journal, as the page, is never written over a file: that is told before the job runs
    if let Some(j) = &journal_path {
        if Path::new(j).exists() {
            return Err(PnpError::new(Code::ReportExists, j.as_str()).localized(lang));
        }
    }
    // the page is never written over a file: that is told before the job runs, not after
    if let Some(h) = &html_path {
        if Path::new(h).exists() {
            return Err(PnpError::new(Code::ReportExists, h.as_str()).localized(lang));
        }
    }
    if let Some(rp) = &readings_path {
        if !p.c.cfg.align {
            return Err(
                "--pick-readings needs align = on: the camera is what reads the parts".into(),
            );
        }
        refuse_same_file(&inputs, rp)?;
        if Path::new(rp).exists() {
            return Err(PnpError::new(Code::ReportExists, rp.as_str()).localized(lang));
        }
    }
    let planned = make_plan(&p)?;
    stop_on_errors(&p, &planned, partial)?;
    // a file of the use of the tips that is not valid is found before the job is run, and the tips that are worn are told before it starts
    let mut life_before = None;
    if let Some(lp) = &life_path {
        let before = nozzlelife::read_file(lp, p.c.cfg.max_file_bytes).map_err(l)?;
        for line in before.warning_lines(p.c.cfg.nozzle_life_warn) {
            println!("{line}");
        }
        life_before = Some(before);
    }
    let input = ReportInput {
        dnp: p
            .dnp
            .iter()
            .filter(|d| d.side == p.c.opts.side)
            .map(|d| d.reference.clone())
            .collect(),
        checks: planned
            .checks
            .iter()
            .map(|c| ReportCheck {
                severity: c.severity.name().to_string(),
                source: match &c.source {
                    Source::Part(x) | Source::Feeder(x) | Source::Setting(x) => x.clone(),
                    Source::Board => "board".to_string(),
                },
                message: c.message.clone(),
            })
            .collect(),
        life: life_before,
        machine: Some(eh3d_phoenix_pnp::machsheet::from_config(&p.c.cfg)),
        notices: notices(),
    };
    let mut job = Job::new(planned.plan, p.feeders.clone(), p.c.cfg.clone()).map_err(l)?;
    if let Some(settings) = vision {
        job.set_vision(settings);
    }
    if let Some(table) = profiles {
        job.set_vision_profiles(table);
    }
    if let Some(o) = &offsets {
        job.set_place_offsets(o);
    }
    if let Some(r) = recipe {
        job.set_recipe(r).map_err(l)?;
    }
    if let Some(sp) = &state_path {
        if Path::new(sp).exists() {
            job.restore_state(&read_text(sp, p.c.cfg.max_file_bytes)?)
                .map_err(l)?;
            // a saved job comes back paused or stopped by an error: running it again is asking it to go on
            job.resume();
            println!("resumed from {sp}");
            if !job.moved_feeders().is_empty() {
                eprintln!(
                    "{}",
                    say(
                        p.c.lang,
                        &[
                            "warning: these feeders do not pick where they did when the state was saved: {ids}; check where they are before the job goes on",
                            "aviso: estos alimentadores no recogen donde lo hacían cuando se guardó el estado: {ids}; compruebe dónde están antes de que siga el trabajo",
                            "Warnung: diese Feeder nehmen nicht mehr dort auf, wo sie es beim Speichern des Zustands taten: {ids}; prüfen Sie ihre Lage, bevor der Auftrag weiterläuft",
                            "attention : ces distributeurs ne prennent plus là où ils prenaient quand l'état a été enregistré : {ids} ; vérifiez leur place avant que le travail continue",
                            "avviso: questi alimentatori non prelevano dove prelevavano quando lo stato è stato salvato: {ids}; controlla dove sono prima che il lavoro prosegua",
                            "警告：状態を保存したときとは異なる位置でピックするフィーダーがあります：{ids}。ジョブを続ける前に位置を確認してください",
                            "警告：以下供料器的取料位置与保存状态时不同：{ids}；继续作业前请检查其位置",
                            "aviso: estes alimentadores não recolhem onde recolhiam quando o estado foi guardado: {ids}; verifica onde estão antes de o trabalho continuar",
                        ],
                        &[("ids", job.moved_feeders().join(", "))],
                    )
                );
            }
        }
    }
    let mut runner = match (&hook_rules, &hooks_path) {
        (Some(rules), Some(hp)) => Some(HookRunner::new(rules, hp, job.config(), hooks_dry)),
        _ => None,
    };
    // the events of every step are told while the job goes; a job with no rule for them is run as it always was
    let step_hooks = runner.as_ref().is_some_and(HookRunner::wants_steps);
    let (outcome, journal_rows, journal_cut) = if journal_path.is_some() || step_hooks {
        journal::run_observed(&mut job, steps, 0, &mut |j, seen| {
            if let Some(r) = runner.as_mut() {
                if r.wants_steps() {
                    r.fire(&hooks::step_events(j, seen));
                }
            }
        })
    } else {
        (job.run(steps), Vec::new(), false)
    };
    if let Some(jp) = &journal_path {
        report::write_new(jp, &journal::csv(&journal_rows)).map_err(l)?;
        println!("journal: {}", journal::summary(&journal_rows));
        if journal_cut {
            println!("journal: cut at {} rows", journal::MAX_ROWS);
        }
    }
    if let Some(sp) = &state_path {
        write_atomic(sp, &job.save_state())?;
    }
    if let Some(rp) = &readings_path {
        report::write_new(rp, &job.pick_readings_csv()).map_err(l)?;
    }
    if let Some(rp) = &report_path {
        write_output(rp, &report::json(&job, &input), lang)?;
    }
    if let Some(cp) = &csv_path {
        write_output(cp, &report::csv(&job, &input), lang)?;
    }
    if text_path.is_some() || html_path.is_some() {
        let work = report::build(&job, &input);
        if let Some(tp) = &text_path {
            write_output(tp, &work.text(lang), lang)?;
        }
        if let Some(hp) = &html_path {
            report::write_new(hp, &work.html(lang)).map_err(l)?;
        }
    }
    let feeder_rows = {
        let cfg = job.config();
        feedrep::build(&job, cfg.feeder_fail_percent, cfg.feeder_fail_min_picks)
    };
    if let Some(fp) = &feeders_path {
        report::write_new(fp, &feedrep::csv(&feeder_rows)).map_err(l)?;
    }
    // the hooks are run for the job as it stands, also when an error stopped it
    if let Some(r) = runner.as_mut() {
        r.fire(&hooks::events_of(&job));
        r.finish();
    }
    let phase = outcome.map_err(l)?;
    if let Some(lp) = &life_path {
        track_nozzle_life(&job, phase, lp, lang)?;
    }
    let s = job.stats();
    println!(
        "placed {} of {}, {} put aside, {:.1} s of machine time, {}",
        s.placed,
        job.status().len(),
        s.deferred,
        job.machine().now_us() as f64 / 1e6,
        phase_name(phase)
    );
    println!("{:.0} parts per hour (simulated)", job.parts_per_hour());
    if job.machine().has_backlash() {
        let b = job.machine().backlash_stats();
        println!(
            "backlash: {} moves ended short of the place (worst {:.3} mm), {} approaches from the positive side ({:.1} s)",
            b.short_moves, b.worst_mm, b.approaches, b.approach_s
        );
    }
    for k in &s.kinds {
        println!(
            "package {}: {} picked ({} failed), {} placed ({} failed)",
            k.package, k.picked, k.pick_failures, k.placed, k.place_failures
        );
    }
    for r in feeder_rows.iter().filter(|r| r.flagged) {
        println!(
            "feeder {} failed {:.1} per cent of its picks: look at it",
            r.id, r.fail_percent
        );
    }
    for f in &s.feeders {
        println!(
            "feeder {}: {} picked, {} failed picks{}",
            f.id,
            f.picked,
            f.pick_failures,
            if f.disabled { ", switched off" } else { "" }
        );
    }
    if p.c.cfg.align {
        let a = &s.align;
        println!(
            "align: {} parts corrected (mean {:.3} mm, largest {:.3} mm, largest turn {:.2} degrees), {} thrown away over {} mm, {} looks without a reading",
            a.corrected,
            a.mean_mm(),
            a.max_mm,
            a.max_deg,
            a.rejected,
            p.c.cfg.pick_tolerance_mm,
            a.camera_failures
        );
    }
    if p.c.cfg.vacuum {
        let v = &s.vacuum;
        println!(
            "vacuum: {} of {} picks found no part on the nozzle, {} of {} places left the part stuck",
            v.pick_misses, v.pick_checks, v.place_stuck, v.place_checks
        );
    }
    for (r, why) in job.deferred() {
        println!("put aside: {r}: {why}");
    }
    // a board with parts left to a person is not a finished board: the code of exit says so, and the queue does not count it
    let aside = job.deferred().len();
    if aside > 0 {
        return crate::cmd_nodes::fail(format!(
            "{aside} parts were put aside and are not on the board"
        ));
    }
    Ok(())
}

/// Adds what a job that ran to its end did with the nozzle tips to the file `path`, and says which tips are at or over `nozzle_life_warn`. A job that did not run to its end leaves the
/// file as it is, and so does a job that was added already.
fn track_nozzle_life(job: &Job, phase: Phase, path: &str, lang: Lang) -> Result<(), String> {
    let cfg = job.config();
    let l = |e: PnpError| e.localized(lang);
    if phase != Phase::Finished {
        println!("nozzle life: the job did not run to its end, so {path} is left as it is");
        return Ok(());
    }
    let uses = nozzlelife::uses_of_job(job);
    match nozzlelife::update_file(path, job.hash(), &uses, cfg.max_file_bytes).map_err(l)? {
        None => println!("nozzle life: this job is counted in {path} already"),
        Some(life) => {
            for (tip, parts, mounts) in &uses {
                println!("nozzle life: tip {tip}: {parts} more parts, mounted {mounts} times; written to {path}");
            }
            for line in life.warning_lines(cfg.nozzle_life_warn) {
                println!("{line}");
            }
        }
    }
    Ok(())
}

/// `setup-sheet`: what the person who sets the machine up needs before a run of boards: the feeders to load (slot, kind, part, tape, tip), the parts that are missing for the run, the
/// nozzle tips and how worn they are, and the calibrations the job depends on. The text is in the language of `--lang`; `--out` also writes the feeders as a CSV (never over a file that
/// exists). The exit code is 1 when the feeders that are on do not hold enough for the run.
pub fn setup_sheet(mut args: Vec<String>) -> Result<(), String> {
    let out_path = flag(&mut args, "--out")?;
    let life_path = flag(&mut args, "--life")?;
    let boards_option = flag(&mut args, "--boards")?;
    let c = common(&mut args)?;
    let used = usize::from(c.panel.is_none());
    finish(&args, used + 1)?;
    let (parts, used, _dnp, board_files) = load_parts(&args, &c)?;
    let lang = c.lang;
    let l = move |e: PnpError| e.localized(lang);
    let feeders_path = args
        .get(used)
        .ok_or("setup-sheet needs a table of feeders")?
        .clone();
    let feeders = feeding::from_csv_with(
        &read_text(&feeders_path, c.cfg.max_file_bytes)?,
        c.cfg.tray_fill,
    )
    .map_err(l)?;
    let boards = match boards_option {
        Some(v) => v
            .trim()
            .parse::<usize>()
            .map_err(|_| format!("--boards '{v}' is not a whole number"))?,
        None => c.cfg.order_boards,
    };
    let life = match &life_path {
        Some(p) => Some(nozzlelife::read_file(p, c.cfg.max_file_bytes).map_err(l)?),
        None => None,
    };
    let panel = c.panel.as_ref().map(|_| setup::PanelInfo {
        fiducials_measured: c.fiducials.is_some(),
    });
    let sheet = setup::build(&setup::Inputs {
        parts: &parts,
        feeders: &feeders,
        catalog: &c.catalog,
        cfg: &c.cfg,
        side: Some(c.opts.side),
        boards,
        panel,
        life: life.as_ref(),
    })
    .map_err(l)?;
    print!("{}", sheet.text(lang));
    if let Some(out) = &out_path {
        let mut inputs = c.inputs.clone();
        inputs.extend(board_files);
        inputs.push(feeders_path.clone());
        if c.panel.is_none() {
            inputs.push(args[0].clone());
        }
        refuse_same_file(&inputs, out)?;
        report::write_new(out, &sheet.csv()).map_err(l)?;
        println!("written to {out}");
    }
    if sheet.is_ready() {
        Ok(())
    } else {
        fail(format!(
            "the feeders lack {} parts for {boards} boards",
            sheet.short_parts()
        ))
    }
}

/// `loadsheet`: which kind of part goes in which slot.
pub fn run_loadsheet(mut args: Vec<String>) -> Result<(), String> {
    let feeders_out = flag(&mut args, "--feeders-out")?;
    let boards = match flag(&mut args, "--boards")? {
        None => 1,
        Some(v) => v
            .parse::<usize>()
            .ok()
            .filter(|n| (1..=1_000_000).contains(n))
            .ok_or_else(|| format!("--boards '{v}' is not a whole number from 1 to 1000000"))?,
    };
    let c = common(&mut args)?;
    let used = usize::from(c.panel.is_none());
    finish(&args, used + 2)?;
    let (parts, used, dnp, board_files) = load_parts(&args, &c)?;
    print!("{}", export::dnp_text(&dnp));
    let lang = c.lang;
    let slots_path = args.get(used).ok_or("a file of slots is needed")?;
    let out = args.get(used + 1).ok_or("loadsheet needs an output file")?;
    let slots = loadsheet::slots_from_csv(&read_text(slots_path, c.cfg.max_file_bytes)?)
        .map_err(|e| e.localized(lang))?;
    let (mut needs, middle) = loadsheet::needs(&parts, Some(c.opts.side), &c.catalog, &c.cfg);
    for n in &mut needs {
        n.count = n.count.saturating_mul(boards).min(u32::MAX as usize);
    }
    let sheet = loadsheet::assign_slots(&needs, &slots, middle);
    let mut inputs = c.inputs.clone();
    inputs.extend(board_files);
    if c.panel.is_none() {
        inputs.push(args[0].clone());
    }
    inputs.push(slots_path.clone());
    refuse_same_file(&inputs, out)?;
    if let Some(f) = &feeders_out {
        refuse_same_file(&inputs, f)?;
        refuse_twice(&[out, f], lang)?;
    }
    write_output(out, &sheet.to_csv(), lang)?;
    if let Some(f) = &feeders_out {
        write_output(f, &sheet.to_feeders_csv(), lang)?;
    }
    println!(
        "{} kinds of part in slots, {} without a slot",
        sheet.rows.len(),
        sheet.unassigned.len()
    );
    for n in &sheet.unassigned {
        println!(
            "no slot for {} / {} ({} parts)",
            n.value, n.package, n.count
        );
    }
    if sheet.unassigned.is_empty() {
        Ok(())
    } else {
        fail("some kinds of part have no slot that is wide enough".into())
    }
}

/// `config-check`: reads a configuration and says whether it is valid.
pub fn config_check(mut args: Vec<String>) -> Result<(), String> {
    let lang = match flag(&mut args, "--lang")? {
        Some(l) => Lang::from_code(&l)
            .ok_or_else(|| format!("--lang '{l}' is not one of en es de fr it ja zh pt"))?,
        None => Lang::En,
    };
    finish(&args, 1)?;
    let path = args.first().ok_or("config-check needs a file")?;
    let cfg = MachineConfig::parse(&read_text(path, MAX_CONFIG_BYTES as u64)?)
        .map_err(|e| crate::cmd_nodes::not_passed(e.localized(lang)))?;
    println!(
        "ok: schema {}, {} nozzles, order {}, {} rotation rules",
        cfg.schema_version,
        cfg.nozzles,
        cfg.order.name(),
        cfg.rotation_rules.len()
    );
    Ok(())
}

/// Reads a recipe within the limits of the configuration; an error shows its stable code.
fn read_recipe(path: &str, cfg: &MachineConfig, lang: Lang) -> Result<Recipe, String> {
    read_recipe_as(path, cfg, lang, false)
}

/// Reads a recipe; with `check` a recipe that is not valid is a check not passed (the exit code 1) and not a mistake of the arguments.
fn read_recipe_as(
    path: &str,
    cfg: &MachineConfig,
    lang: Lang,
    check: bool,
) -> Result<Recipe, String> {
    let mark = move |e: String| {
        if check {
            crate::cmd_nodes::not_passed(e)
        } else {
            e
        }
    };
    let size = fs::metadata(path)
        .map_err(|e| format!("{path}: {e}"))?
        .len();
    if size > cfg.recipe_max_bytes {
        return Err(mark(
            PnpError::new(
                Code::RecipeLimit,
                format!(
                    "{path} has {size} bytes, the limit is {}",
                    cfg.recipe_max_bytes
                ),
            )
            .localized(lang),
        ));
    }
    let text = read_text(path, cfg.recipe_max_bytes)?;
    Recipe::parse(&text, &Limits::from_config(cfg)).map_err(|e| mark(e.localized(lang)))
}

/// `recipe-check`: reads a recipe and says whether it is valid, with the code and the line of an error.
pub fn recipe_check(mut args: Vec<String>) -> Result<(), String> {
    let lang = match flag(&mut args, "--lang")? {
        Some(l) => Lang::from_code(&l)
            .ok_or_else(|| format!("--lang '{l}' is not one of en es de fr it ja zh pt"))?,
        None => Lang::En,
    };
    let cfg = match flag(&mut args, "--config")? {
        Some(p) => MachineConfig::parse(&read_text(&p, MAX_CONFIG_BYTES as u64)?)
            .map_err(|e| e.localized(lang))?,
        None => MachineConfig::default(),
    };
    finish(&args, 1)?;
    let path = args.first().ok_or("recipe-check needs a file")?;
    println!("{}", read_recipe_as(path, &cfg, lang, true)?.summary());
    Ok(())
}

/// `import-centroid`: reads a position file of a CAD program (a centroid CSV with a map of its columns, the text of EAGLE or the `.pos` of KiCad) and writes the table of parts that the
/// rest of the program reads, to `--out` (a file that exists is never written over) or to the standard output.
pub fn import_centroid(mut args: Vec<String>) -> Result<(), String> {
    let lang_option = match flag(&mut args, "--lang")? {
        Some(l) => Some(
            Lang::from_code(&l)
                .ok_or_else(|| format!("--lang '{l}' is not one of en es de fr it ja zh pt"))?,
        ),
        None => None,
    };
    let early = lang_option.unwrap_or(Lang::En);
    let cfg = match flag(&mut args, "--config")? {
        Some(p) => MachineConfig::parse(&read_text(&p, MAX_CONFIG_BYTES as u64)?)
            .map_err(|e| e.localized(early))?,
        None => MachineConfig::default(),
    };
    let lang = lang_option.unwrap_or(cfg.language);
    let l = move |e: PnpError| e.localized(lang);
    let format = match flag(&mut args, "--format")? {
        Some(f) => Format::parse(&f)
            .ok_or_else(|| format!("--format '{f}' is not one of auto csv eagle kicad-pos"))?,
        None => Format::Auto,
    };
    let map_path = flag(&mut args, "--map")?;
    let out_path = flag(&mut args, "--out")?;
    let held_to = flag(&mut args, "--revision")?;
    let dnp = flag(&mut args, "--dnp")?;
    finish(&args, 1)?;
    let path = args.first().ok_or("import-centroid needs a file")?.clone();
    if held_to.is_some() && out_path.is_none() {
        return Err("--revision needs --out: it holds the file that is replaced".into());
    }
    if let Some(out) = &out_path {
        refuse_same_file(std::slice::from_ref(&path), out)?;
    }
    let map = match &map_path {
        Some(p) => Some(ColumnMap::parse(&read_text(p, MAX_CONFIG_BYTES as u64)?).map_err(l)?),
        None => None,
    };
    let text = read_text(&path, cfg.max_file_bytes)?;
    let mut imported =
        import::import(&text, format, map.as_ref(), &cfg.import_settings()).map_err(l)?;
    if let Some(spec) = &dnp {
        let items = expand_references(spec).map_err(l)?;
        imported.apply_dnp(&items).map_err(l)?;
    }
    let csv = imported.to_csv();
    if imported.side_assumed {
        eprintln!(
            "{}",
            say(
                lang,
                &[
                    "warning: the table has no column for the side: every part was taken as a part of the top side",
                    "aviso: la tabla no tiene columna de cara: todas las piezas se han tomado como de la cara superior",
                    "Warnung: die Tabelle hat keine Spalte für die Seite: alle Bauteile wurden der Oberseite zugeordnet",
                    "attention : le tableau n'a pas de colonne pour la face : tous les composants ont été pris sur la face de dessus",
                    "avviso: la tabella non ha una colonna per il lato: tutti i componenti sono stati presi sul lato superiore",
                    "警告：表に面の列がないため、すべての部品を上面の部品として扱いました",
                    "警告：表格没有板面列：所有元件都按顶面处理",
                    "aviso: a tabela não tem coluna da face: todos os componentes foram tomados como da face superior",
                ],
                &[],
            )
        );
    }
    match out_path {
        Some(out) => {
            match &held_to {
                // with a revision the table of parts named may be replaced, but only if it is still as it was when the revision was taken
                Some(token) => {
                    let new =
                        eh3d_phoenix_pnp::revision::replace(&out, token, &csv, cfg.max_file_bytes)
                            .map_err(l)?;
                    println!(
                        "ok: {}; written to {out} (revision {new})",
                        imported.summary()
                    );
                }
                None => {
                    report::write_new(&out, &csv).map_err(l)?;
                    println!("ok: {}; written to {out}", imported.summary());
                }
            }
        }
        None => {
            print!("{csv}");
            eprintln!("ok: {}", imported.summary());
        }
    }
    Ok(())
}

/// `tables-check`: reads each table that is named (`--parts`, `--packages`, `--catalog`, `--feeders`, `--slots`) and says whether it is valid; an error shows its stable code and the row.
/// The exit code is 1 when any table is not valid, after all of them were read.
pub fn tables_check(mut args: Vec<String>) -> Result<(), String> {
    let lang = match flag(&mut args, "--lang")? {
        Some(l) => Lang::from_code(&l)
            .ok_or_else(|| format!("--lang '{l}' is not one of en es de fr it ja zh pt"))?,
        None => Lang::En,
    };
    let cfg = match flag(&mut args, "--config")? {
        Some(p) => MachineConfig::parse(&read_text(&p, MAX_CONFIG_BYTES as u64)?)
            .map_err(|e| e.localized(lang))?,
        None => MachineConfig::default(),
    };
    let mut named: Vec<(&str, String)> = Vec::new();
    for kind in ["parts", "packages", "catalog", "feeders", "slots"] {
        if let Some(path) = flag(&mut args, &format!("--{kind}"))? {
            named.push((kind, path));
        }
    }
    finish(&args, 0)?;
    if named.is_empty() {
        return Err("tables-check needs at least one of --parts, --packages, --catalog, --feeders and --slots".into());
    }
    let mut bad = 0usize;
    for (kind, path) in &named {
        let text = read_text(path, cfg.max_file_bytes)?;
        let result: Result<usize, String> = match *kind {
            "parts" => parse_all(&text, &cfg.profile).map(|p| p.parts.len() + p.dnp.len()),
            "packages" => {
                let mut c = Catalog::new();
                c.add_packages(&text)
                    .map(|()| c.package_names().len())
                    .map_err(|e| e.localized(lang))
            }
            "catalog" => Catalog::new()
                .add_parts(&text)
                .map(|()| 0)
                .map_err(|e| e.localized(lang)),
            "feeders" => feeding::from_csv_with(&text, cfg.tray_fill)
                .map(|f| f.len())
                .map_err(|e| e.localized(lang)),
            _ => loadsheet::slots_from_csv(&text)
                .map(|s| s.len())
                .map_err(|e| e.localized(lang)),
        };
        match result {
            Ok(_) if *kind == "catalog" => println!("ok: {kind} {path}"),
            Ok(rows) => println!("ok: {kind} {path} ({rows} rows)"),
            Err(e) => {
                bad += 1;
                println!("not valid: {kind} {path}: {e}");
            }
        }
    }
    if bad > 0 {
        return fail(format!("{bad} of {} tables are not valid", named.len()));
    }
    Ok(())
}

/// Two positive numbers written as `AxB` (a size in pixels or in millimetres).
fn pair(text: &str, what: &str) -> Result<(f64, f64), String> {
    let (a, b) = text
        .split_once(['x', 'X'])
        .ok_or_else(|| format!("{what} '{text}' is not two numbers written as AxB"))?;
    Ok((num(a, what)?, num(b, what)?))
}

/// A whole number from `lo` to `hi` given to an option.
fn whole(text: &str, what: &str, lo: f64, hi: f64) -> Result<u64, String> {
    let n = num(text, what)?;
    if n.fract() != 0.0 || n < lo || n > hi {
        return Err(format!(
            "{what} {text} is not a whole number from {lo} to {hi}"
        ));
    }
    Ok(n as u64)
}

/// Draws `count` parts strewn over the picture by chance and says what the camera can pick of them.
fn loose_test(
    cfg: &VisionConfig,
    count: usize,
    seed: u64,
    out: Option<(&str, &str)>,
    lang: Lang,
) -> Result<(), String> {
    let mut rng = Rng::new(seed);
    // the parts stay half a long side inside the picture
    let span = |side: usize| (side as f64 * cfg.mm_per_px - cfg.sim_part_long_mm).max(0.0);
    let (wide, high) = (span(cfg.image_width), span(cfg.image_height));
    let truths: Vec<Offset> = (0..count)
        .map(|_| Offset {
            dx_mm: (rng.next_f64() - 0.5) * wide,
            dy_mm: (rng.next_f64() - 0.5) * high,
            rotation_deg: rng.next_f64() * 180.0 - 90.0,
        })
        .collect();
    let picture = render_loose(cfg, &truths, &mut rng);
    let found = find_loose_parts(cfg, &picture).map_err(|e| e.localized(lang))?;
    if let Some((path, feeder)) = out {
        let mut text = format!("{LOOSE_HEADER}\n");
        for r in &found.pickable {
            text.push_str(&format!(
                "{feeder},{:.3},{:.3},{:.2}\n",
                r.offset.dx_mm, r.offset.dy_mm, r.offset.rotation_deg
            ));
        }
        report::write_new(path, &text).map_err(|e| e.localized(lang))?;
    }
    println!(
        "{}",
        say(
            lang,
            &[
                "simulated picture of {n} loose parts: {p} can be picked, {t} spots touch, {e} are cut by the edge, {u} cannot be read",
                "imagen simulada de {n} piezas sueltas: {p} se pueden coger, {t} manchas se tocan, {e} quedan cortadas por el borde, {u} no se pueden leer",
                "simuliertes Bild mit {n} losen Teilen: {p} können gegriffen werden, {t} Flecken berühren sich, {e} sind vom Rand abgeschnitten, {u} nicht lesbar",
                "image simulée de {n} pièces en vrac : {p} peuvent être saisies, {t} taches se touchent, {e} sont coupées par le bord, {u} illisibles",
                "immagine simulata di {n} pezzi sfusi: {p} si possono prendere, {t} macchie si toccano, {e} sono tagliate dal bordo, {u} illeggibili",
                "ばら置き部品 {n} 個の模擬画像: 取れるもの {p}、接触している塊 {t}、端で切れているもの {e}、読めないもの {u}",
                "{n} 个散料元件的模拟图像：可拾取 {p} 个，粘连斑块 {t} 个，被边缘截断 {e} 个，无法读取 {u} 个",
                "imagem simulada de {n} peças soltas: {p} podem ser apanhadas, {t} manchas tocam-se, {e} estão cortadas pela margem, {u} não se conseguem ler",
            ],
            &[
                ("n", count.to_string()),
                ("p", found.pickable.len().to_string()),
                ("t", found.touching.to_string()),
                ("e", found.cut_by_edge.to_string()),
                ("u", found.unreadable.to_string()),
            ]
        )
    );
    for (i, r) in found.pickable.iter().enumerate() {
        println!(
            "pick {}: dx {:.3} mm, dy {:.3} mm, turn {:.2} degrees",
            i + 1,
            r.offset.dx_mm,
            r.offset.dy_mm,
            r.offset.rotation_deg
        );
    }
    if found.pickable.is_empty() {
        return Err(crate::cmd_nodes::not_passed(
            "no part can be picked".to_string(),
        ));
    }
    Ok(())
}

/// A part that does not fit in one picture: draws the pictures that `camera-shots` would plan for it, grown by `margin` millimetres on every side, joins them and says what was
/// measured. The exit code is 1 when the part is not seen whole or its size is more than 4 pixels off the one that was drawn.
fn composite_test(
    cfg: &VisionConfig,
    truth: Offset,
    margin: f64,
    seed: u64,
    lang: Lang,
) -> Result<(), String> {
    let (long, short) = (cfg.sim_part_long_mm, cfg.sim_part_short_mm);
    let (wide, high) = match cfg.nominal_long_axis {
        Axis::X => (long, short),
        Axis::Y => (short, long),
    };
    let field = (
        cfg.image_width as f64 * cfg.mm_per_px,
        cfg.image_height as f64 * cfg.mm_per_px,
    );
    let too_many = || format!("the part needs more than {MAX_TILES} pictures of this size");
    let plan =
        plan_shots((wide + 2.0 * margin, high + 2.0 * margin), field, 0.2).ok_or_else(too_many)?;
    let tiles = render_tiles(cfg, &plan, truth, &mut Rng::new(seed)).ok_or_else(too_many)?;
    let joined = measure_joined(cfg, &tiles).map_err(|e| {
        if e.code == Code::UnsafeSetting {
            e.localized(lang)
        } else {
            crate::cmd_nodes::not_passed(e.localized(lang))
        }
    })?;
    println!(
        "{}",
        say(
            lang,
            &[
                "{n} simulated pictures joined ({c} across, {r} down), the part is seen in {k} of them",
                "{n} imágenes simuladas unidas ({c} a lo ancho, {r} a lo alto), la pieza se ve en {k} de ellas",
                "{n} simulierte Bilder zusammengefügt ({c} quer, {r} hoch), das Teil ist in {k} davon zu sehen",
                "{n} images simulées assemblées ({c} en largeur, {r} en hauteur), la pièce est visible dans {k} d'entre elles",
                "{n} immagini simulate unite ({c} in larghezza, {r} in altezza), il componente si vede in {k} di esse",
                "模擬画像 {n} 枚を結合 (横 {c}、縦 {r})、部品が写っているのは {k} 枚",
                "已拼接 {n} 张模拟图像（横向 {c}，纵向 {r}），其中 {k} 张中可见元件",
                "{n} imagens simuladas unidas ({c} na largura, {r} na altura), a peça vê-se em {k} delas",
            ],
            &[
                ("n", tiles.len().to_string()),
                ("c", plan.columns.to_string()),
                ("r", plan.rows.to_string()),
                ("k", joined.tiles_with_part.to_string()),
            ]
        )
    );
    let period = if long / short < cfg.square_ratio {
        90.0
    } else {
        180.0
    };
    println!(
        "true:     dx {:.3} mm, dy {:.3} mm, turn {:.2} degrees, size {long:.3} x {short:.3} mm",
        truth.dx_mm, truth.dy_mm, truth.rotation_deg
    );
    println!(
        "measured: dx {:.3} mm, dy {:.3} mm, turn {:.2} degrees, size {:.3} x {:.3} mm",
        joined.offset.dx_mm,
        joined.offset.dy_mm,
        joined.offset.rotation_deg,
        joined.long_mm,
        joined.short_mm
    );
    println!(
        "error:    dx {:+.3} mm, dy {:+.3} mm, turn {:+.2} degrees",
        joined.offset.dx_mm - truth.dx_mm,
        joined.offset.dy_mm - truth.dy_mm,
        wrap(joined.offset.rotation_deg - truth.rotation_deg, period)
    );
    let tolerance = 4.0 * cfg.mm_per_px;
    if (joined.long_mm - long).abs() > tolerance || (joined.short_mm - short).abs() > tolerance {
        return Err(crate::cmd_nodes::not_passed(format!(
            "the size measured is more than {tolerance:.3} mm off the size of the part"
        )));
    }
    Ok(())
}

/// Draws the sprocket holes of a tape (1.5 mm, `pitch` apart) and reads their pitch. The exit code is 1 when not every hole is seen or the pitch is more than 0.1 mm off.
fn tape_holes_test(
    cfg: &VisionConfig,
    count: usize,
    pitch: f64,
    seed: u64,
    lang: Lang,
) -> Result<(), String> {
    let mut cfg = cfg.clone();
    let width = (((count - 1) as f64 * pitch + 4.0) / cfg.mm_per_px).ceil();
    if !(16.0..=1024.0).contains(&width) {
        return Err(format!(
            "a tape of {count} holes does not fit in a picture of 1024 pixels (try fewer holes or a larger --mm-per-px)"
        ));
    }
    cfg.image_width = width as usize;
    cfg.sim_part_long_mm = 1.5;
    cfg.sim_part_short_mm = 1.5;
    let truths: Vec<Offset> = (0..count)
        .map(|i| Offset {
            dx_mm: (i as f64 - (count - 1) as f64 / 2.0) * pitch,
            dy_mm: 0.0,
            rotation_deg: 0.0,
        })
        .collect();
    let picture = render_loose(&cfg, &truths, &mut Rng::new(seed));
    let found = find_tape_holes(&cfg, &picture)
        .map_err(|e| crate::cmd_nodes::not_passed(e.localized(lang)))?;
    let seen = found.centres_px.len();
    let measured = found
        .pitch_mm
        .map_or_else(|| "-".to_string(), |p| format!("{p:.3}"));
    println!(
        "{}",
        say(
            lang,
            &[
                "simulated picture of a tape with {n} holes: {s} seen, pitch {p} mm (true {t} mm)",
                "imagen simulada de una cinta con {n} agujeros: {s} vistos, paso {p} mm (real {t} mm)",
                "simuliertes Bild eines Gurts mit {n} Löchern: {s} erkannt, Teilung {p} mm (wahr {t} mm)",
                "image simulée d'une bande de {n} trous : {s} vus, pas {p} mm (réel {t} mm)",
                "immagine simulata di un nastro con {n} fori: {s} visti, passo {p} mm (reale {t} mm)",
                "穴 {n} 個のテープの模擬画像: 検出 {s} 個、ピッチ {p} mm (実際 {t} mm)",
                "含 {n} 个孔的编带模拟图像：识别 {s} 个，孔距 {p} mm（实际 {t} mm）",
                "imagem simulada de uma fita com {n} furos: {s} vistos, passo {p} mm (real {t} mm)",
            ],
            &[
                ("n", count.to_string()),
                ("s", seen.to_string()),
                ("p", measured),
                ("t", format!("{pitch:.3}")),
            ]
        )
    );
    if seen != count || found.pitch_mm.is_none_or(|p| (p - pitch).abs() > 0.1) {
        return Err(crate::cmd_nodes::not_passed(
            "the holes of the tape were not read".to_string(),
        ));
    }
    Ok(())
}

/// The side of one place of the changer in the picture, in pixels.
const CHANGER_PLACE_PX: usize = 64;

/// Draws a nozzle changer (`pattern`: a 1 for a place that holds a nozzle, a 0 for an empty one) and reads which places hold one. The exit code is 1 when the reading is not the
/// pattern that was drawn.
fn changer_test(cfg: &VisionConfig, pattern: &str, seed: u64, lang: Lang) -> Result<(), String> {
    let places = pattern.len();
    if !(1..=16).contains(&places) || !pattern.chars().all(|c| c == '0' || c == '1') {
        return Err(
            "--changer wants 1 to 16 places written with 0 (empty) and 1 (a nozzle)".into(),
        );
    }
    let mut cfg = cfg.clone();
    cfg.image_width = places * CHANGER_PLACE_PX;
    cfg.image_height = CHANGER_PLACE_PX;
    cfg.mask = Default::default();
    let side = (CHANGER_PLACE_PX as f64 / 2.0 * cfg.mm_per_px).clamp(0.05, 50.0);
    cfg.sim_part_long_mm = side;
    cfg.sim_part_short_mm = side;
    let truths: Vec<Offset> = pattern
        .chars()
        .enumerate()
        .filter(|(_, c)| *c == '1')
        .map(|(i, _)| Offset {
            dx_mm: ((i as f64 + 0.5) * CHANGER_PLACE_PX as f64 - cfg.image_width as f64 / 2.0)
                * cfg.mm_per_px,
            dy_mm: 0.0,
            rotation_deg: 0.0,
        })
        .collect();
    let picture = render_loose(&cfg, &truths, &mut Rng::new(seed));
    let mut read = String::new();
    for i in 0..places {
        let place = (
            i * CHANGER_PLACE_PX,
            0,
            (i + 1) * CHANGER_PLACE_PX,
            CHANGER_PLACE_PX,
        );
        let held = slot_occupied(&cfg, &picture, place, 0.1)
            .map_err(|e| crate::cmd_nodes::not_passed(e.localized(lang)))?;
        read.push(if held { '1' } else { '0' });
    }
    println!(
        "{}",
        say(
            lang,
            &[
                "simulated picture of a nozzle changer with {n} places: {p} hold a nozzle, read {r}",
                "imagen simulada de un cambiador de boquillas con {n} huecos: {p} con boquilla, leído {r}",
                "simuliertes Bild eines Düsenwechslers mit {n} Plätzen: {p} mit Düse, gelesen {r}",
                "image simulée d'un changeur de buses à {n} emplacements : {p} avec une buse, lu {r}",
                "immagine simulata di un cambiatore di ugelli con {n} posti: {p} con ugello, letto {r}",
                "{n} か所のノズルチェンジャーの模擬画像: ノズルあり {p} か所、読み取り {r}",
                "含 {n} 个位置的吸嘴更换器模拟图像：{p} 个有吸嘴，读取结果 {r}",
                "imagem simulada de um trocador de bicos com {n} lugares: {p} com bico, lido {r}",
            ],
            &[
                ("n", places.to_string()),
                ("p", read.matches('1').count().to_string()),
                ("r", read.clone()),
            ]
        )
    );
    if read != pattern {
        return Err(crate::cmd_nodes::not_passed(format!(
            "the places read {read} are not the ones drawn {pattern}"
        )));
    }
    Ok(())
}

/// `vision-test`: draws the picture of a part from the size, the turn, the offset and the noise that the options say, measures it with the pipeline of the vision settings
/// (`--vision FILE`, else the defaults) and prints what was measured with its error against what was true. The exit code is 1 when the pipeline finds no part. With `--profiles FILE`
/// and `--package P [--value V]` the settings are the ones of that part. With `--loose N` it draws N parts lying loose and says which can be picked (the exit code is 1 when none can).
/// With `--composite` the part is measured from several pictures joined, with `--tape-holes N` the holes of a tape are read and with `--changer PATTERN` the places of a nozzle
/// changer. All of it is made in memory: there is no camera.
pub fn vision_test(mut args: Vec<String>) -> Result<(), String> {
    let lang = match flag(&mut args, "--lang")? {
        Some(l) => Lang::from_code(&l)
            .ok_or_else(|| format!("--lang '{l}' is not one of en es de fr it ja zh pt"))?,
        None => Lang::En,
    };
    let mut cfg = match flag(&mut args, "--vision")? {
        Some(p) => VisionConfig::parse(&read_text(&p, MAX_VISION_BYTES as u64)?)
            .map_err(|e| e.localized(lang))?,
        None => VisionConfig::default(),
    };
    let profiles = flag(&mut args, "--profiles")?;
    let package = flag(&mut args, "--package")?;
    let value = flag(&mut args, "--value")?;
    match (&profiles, &package) {
        (Some(file), Some(package)) => {
            cfg = Profiles::parse(&read_text(file, MAX_VISION_BYTES as u64)?, &cfg)
                .map_err(|e| e.localized(lang))?
                .for_part(package, value.as_deref().unwrap_or(""));
        }
        (None, None) if value.is_none() => {}
        _ => return Err("--profiles and --package go together (--value is optional)".into()),
    }
    let loose = match flag(&mut args, "--loose")? {
        Some(v) => Some(whole(&v, "--loose", 1.0, 50.0)? as usize),
        None => None,
    };
    let seen_out = flag(&mut args, "--seen-out")?;
    let feeder = flag(&mut args, "--feeder")?;
    if seen_out.is_some() != feeder.is_some() || (seen_out.is_some() && loose.is_none()) {
        return Err("--seen-out and --feeder go together, with --loose".into());
    }
    if feeder
        .as_deref()
        .is_some_and(|f| f.trim().is_empty() || f.contains([',', '\n', '\r']))
    {
        return Err("--feeder is the name of a feeder, with no comma".into());
    }
    let composite = switch(&mut args, "--composite");
    let holes = match flag(&mut args, "--tape-holes")? {
        Some(v) => Some(whole(&v, "--tape-holes", 2.0, 20.0)? as usize),
        None => None,
    };
    let changer = flag(&mut args, "--changer")?;
    let modes = usize::from(loose.is_some())
        + usize::from(composite)
        + usize::from(holes.is_some())
        + usize::from(changer.is_some());
    if modes > 1 {
        return Err("--loose, --composite, --tape-holes and --changer do not go together".into());
    }
    let pitch = flag(&mut args, "--pitch")?;
    if pitch.is_some() && holes.is_none() {
        return Err("--pitch goes with --tape-holes".into());
    }
    let margin = flag(&mut args, "--margin")?;
    if margin.is_some() && !composite {
        return Err("--margin goes with --composite".into());
    }
    // the picture of a tape or of a changer is made to the size of what it shows
    if holes.is_some() || changer.is_some() {
        for name in ["--size", "--part", "--dx", "--dy", "--turn"] {
            if args.iter().any(|a| a == name) {
                return Err(format!("{name} does not go with --tape-holes or --changer"));
            }
        }
    }
    if let Some(v) = flag(&mut args, "--size")? {
        let (w, h) = pair(&v, "--size")?;
        for side in [w, h] {
            if side.fract() != 0.0 || !(16.0..=1024.0).contains(&side) {
                return Err(format!(
                    "--size {v} is not two whole numbers from 16 to 1024"
                ));
            }
        }
        cfg.image_width = w as usize;
        cfg.image_height = h as usize;
    }
    if let Some(v) = flag(&mut args, "--part")? {
        let (long, short) = pair(&v, "--part")?;
        cfg.sim_part_long_mm = long;
        cfg.sim_part_short_mm = short;
    }
    if let Some(v) = flag(&mut args, "--mm-per-px")? {
        cfg.mm_per_px = num(&v, "--mm-per-px")?;
    }
    if let Some(v) = flag(&mut args, "--noise")? {
        cfg.sim_noise_levels = whole(&v, "--noise", 0.0, 127.0)? as u32;
    }
    let seed = match flag(&mut args, "--seed")? {
        Some(v) => whole(&v, "--seed", 0.0, 9_007_199_254_740_991.0)?,
        None => 1,
    };
    let mut truth = Offset::default();
    if let Some(v) = flag(&mut args, "--dx")? {
        truth.dx_mm = num(&v, "--dx")?;
    }
    if let Some(v) = flag(&mut args, "--dy")? {
        truth.dy_mm = num(&v, "--dy")?;
    }
    if let Some(v) = flag(&mut args, "--turn")? {
        truth.rotation_deg = num(&v, "--turn")?;
    }
    finish(&args, 0)?;
    if !(0.001..=10.0).contains(&cfg.mm_per_px) {
        return Err(format!(
            "--mm-per-px {} is not from 0.001 to 10",
            cfg.mm_per_px
        ));
    }
    if !(0.05..=50.0).contains(&cfg.sim_part_long_mm)
        || !(0.05..=50.0).contains(&cfg.sim_part_short_mm)
    {
        return Err("--part wants sides from 0.05 to 50 millimetres".into());
    }
    cfg.validate().map_err(|e| e.localized(lang))?;
    if let Some(count) = loose {
        let out = seen_out.as_deref().zip(feeder.as_deref());
        return loose_test(&cfg, count, seed, out, lang);
    }
    if composite {
        let margin = match &margin {
            Some(v) => num(v, "--margin")?,
            None => 1.0,
        };
        if !(0.0..=10.0).contains(&margin) {
            return Err("--margin is not from 0 to 10 millimetres".into());
        }
        return composite_test(&cfg, truth, margin, seed, lang);
    }
    if let Some(count) = holes {
        let pitch = match &pitch {
            Some(v) => num(v, "--pitch")?,
            None => 4.0,
        };
        if !(2.0..=40.0).contains(&pitch) {
            return Err("--pitch is not from 2 to 40 millimetres".into());
        }
        return tape_holes_test(&cfg, count, pitch, seed, lang);
    }
    if let Some(pattern) = &changer {
        return changer_test(&cfg, pattern, seed, lang);
    }
    let picture = render(&cfg, truth, &mut Rng::new(seed));
    let reading = measure_image(&cfg, &picture)
        .map_err(|e| crate::cmd_nodes::not_passed(e.localized(lang)))?;
    // a number that is a hair below zero must not print as -0.000
    let tidy = |x: f64| -> f64 { (x * 1000.0).round() / 1000.0 + 0.0 };
    let seen = Offset {
        dx_mm: tidy(reading.offset.dx_mm),
        dy_mm: tidy(reading.offset.dy_mm),
        rotation_deg: tidy(reading.offset.rotation_deg),
    };
    // a part that is nearly a square is known up to a quarter turn, any other up to a half turn
    let period = if cfg.sim_part_long_mm / cfg.sim_part_short_mm < cfg.square_ratio {
        90.0
    } else {
        180.0
    };
    let (ex, ey, et): (f64, f64, f64) = (
        tidy(reading.offset.dx_mm - truth.dx_mm),
        tidy(reading.offset.dy_mm - truth.dy_mm),
        tidy(wrap(
            reading.offset.rotation_deg - truth.rotation_deg,
            period,
        )),
    );
    println!(
        "picture {}x{} pixels, {:.3} mm per pixel, threshold {}",
        cfg.image_width, cfg.image_height, cfg.mm_per_px, reading.threshold
    );
    println!(
        "true:     dx {:.3} mm, dy {:.3} mm, turn {:.2} degrees",
        truth.dx_mm, truth.dy_mm, truth.rotation_deg
    );
    println!(
        "measured: dx {:.3} mm, dy {:.3} mm, turn {:.2} degrees (spot of {} pixels, rectangle of {:.1} x {:.1} pixels)",
        seen.dx_mm, seen.dy_mm, seen.rotation_deg, reading.area_px, reading.long_px, reading.short_px
    );
    println!(
        "error:    dx {:+.3} mm, dy {:+.3} mm, turn {:+.2} degrees, distance {:.3} mm",
        ex,
        ey,
        et,
        ex.hypot(ey)
    );
    Ok(())
}

/// `check-bottom`: the angles that the rules of the bottom side give to the parts of a position file, to compare with the real files.
pub fn check_bottom(mut args: Vec<String>) -> Result<(), String> {
    let lang = match flag(&mut args, "--lang")? {
        Some(l) => Lang::from_code(&l)
            .ok_or_else(|| format!("--lang '{l}' is not one of en es de fr it ja zh pt"))?,
        None => Lang::En,
    };
    let cfg = match flag(&mut args, "--config")? {
        Some(p) => MachineConfig::parse(&read_text(&p, MAX_CONFIG_BYTES as u64)?)
            .map_err(|e| e.localized(lang))?,
        None => MachineConfig::default(),
    };
    finish(&args, 1)?;
    let path = args
        .first()
        .ok_or("check-bottom needs a file of positions")?;
    // the file is read with the rule `keep`, so that the angles are the ones the file gives
    let mut profile = cfg.profile.clone();
    profile.bottom_rotation = BottomRotation::Keep;
    let parts = parse_with(&read_text(path, cfg.max_file_bytes)?, &profile)?;
    print!("{}", bottom_table(&parts, cfg.profile.bottom_rotation));
    Ok(())
}

/// `tape-steps PARTS FEEDERS [--out F] [OPTIONS] [--partial]`: the tapes of the feeders checked at every step of the plan: for each pick, which part of the reel it is, the parts left after it,
/// the pick place, how far it is from the place of the pick before on the same feeder (a strip must advance by its pitch, within `tape_pitch_tol_mm`) and what the step comes to: `ok`, `low`
/// (the first step under the warning of the feeder), `last`, `empty` (the reel had no part left), `pitch`, `reach` (outside the area the machine reaches) or `nofeeder`. The report goes to the
/// screen, or the table of all the steps to `--out` (never over a file that exists, and never over a file that was read). The exit code is 1 when a step is a fault.
pub fn tape_steps(mut args: Vec<String>) -> Result<(), String> {
    let out = flag(&mut args, "--out")?;
    let partial = switch(&mut args, "--partial");
    let p = prepare(args, 0)?;
    let lang = p.c.lang;
    if let Some(o) = &out {
        refuse_same_file(&p.inputs, o)?;
        if Path::new(o).exists() {
            return Err(PnpError::new(Code::ReportExists, o.as_str()).localized(lang));
        }
    }
    let planned = make_plan(&p)?;
    if has_errors(&planned.checks) && !partial {
        return Err(crate::cmd_nodes::not_passed(
            PnpError::new(
                Code::PreflightFailed,
                "use --partial to go on with only what can be placed",
            )
            .localized(lang),
        ));
    }
    let cfg = &p.c.cfg;
    let limits = tapesteps::Limits {
        x_min: cfg.limit_x_min_mm,
        x_max: cfg.limit_x_max_mm,
        y_min: cfg.limit_y_min_mm,
        y_max: cfg.limit_y_max_mm,
        pitch_tol_mm: cfg.tape_pitch_tol_mm,
    };
    let placed: Vec<(&str, &str, (f64, f64))> = planned
        .plan
        .plan
        .placements
        .iter()
        .map(|x| (x.reference.as_str(), x.feeder.as_str(), x.pick))
        .collect();
    let steps = tapesteps::walk(&placed, &p.feeders, &limits);
    print!("{}", tapesteps::text(&steps));
    if let Some(o) = &out {
        report::write_new(o, &tapesteps::csv(&steps)).map_err(|e| e.localized(lang))?;
        println!("written to {o}");
    }
    match tapesteps::faults(&steps) {
        0 => Ok(()),
        n => fail(format!("{n} steps are a fault of the tapes")),
    }
}

/// `shift-oee PARTS FEEDERS [--runs N] [--seed S] [--shift MINUTES] [--reel-change SECONDS] [--min-oee PERCENT] [--out F] [OPTIONS] [--partial]`: the overall equipment effectiveness of a
/// shift on the simulated machine: availability (the shift less the changes of reels that the boards need), performance (the ideal time of the plan against the mean time of the runs that went to
/// the end) and quality (the share of the runs that placed every part), the boards that fit in the shift and how many are expected to be good. The runs are the ones of `simulate-runs` (the
/// `simulate_runs_count` of the settings and the `sim_seed` when not given), the shift is `shift_minutes` and a change of reel `reel_change_s`. `--out` writes the figures as a table, never
/// over a file that exists or over a file that was read. The exit code is 1 when the effectiveness is under `--min-oee` (0 by default: never).
pub fn shift_oee(mut args: Vec<String>) -> Result<(), String> {
    let count = match flag(&mut args, "--runs")? {
        Some(v) => {
            let n = num(&v, "--runs")?;
            if n.fract() != 0.0 || !(1.0..=runs::MAX_RUNS as f64).contains(&n) {
                return Err(format!(
                    "--runs {v} is not a whole number from 1 to {}",
                    runs::MAX_RUNS
                ));
            }
            Some(n as usize)
        }
        None => None,
    };
    let seed = match flag(&mut args, "--seed")? {
        Some(v) => Some(
            v.trim()
                .parse::<u64>()
                .map_err(|_| format!("--seed {v} is not a whole number"))?,
        ),
        None => None,
    };
    let shift = match flag(&mut args, "--shift")? {
        Some(v) => {
            let n = num(&v, "--shift")?;
            if n.fract() != 0.0 || !(30.0..=1440.0).contains(&n) {
                return Err(format!(
                    "--shift {v} is not a whole number of minutes from 30 to 1440"
                ));
            }
            Some(n as u32)
        }
        None => None,
    };
    let reel_change = match flag(&mut args, "--reel-change")? {
        Some(v) => {
            let n = num(&v, "--reel-change")?;
            if !(0.0..=3600.0).contains(&n) {
                return Err(format!("--reel-change {v} is not from 0 to 3600 seconds"));
            }
            Some(n)
        }
        None => None,
    };
    let min_oee = match flag(&mut args, "--min-oee")? {
        Some(v) => {
            let n = num(&v, "--min-oee")?;
            if !(0.0..=100.0).contains(&n) {
                return Err(format!("--min-oee {v} is not from 0 to 100 per cent"));
            }
            n
        }
        None => 0.0,
    };
    let out = flag(&mut args, "--out")?;
    let partial = switch(&mut args, "--partial");
    let p = prepare(args, 0)?;
    let lang = p.c.lang;
    if let Some(o) = &out {
        refuse_same_file(&p.inputs, o)?;
        if Path::new(o).exists() {
            return Err(PnpError::new(Code::ReportExists, o.as_str()).localized(lang));
        }
    }
    let planned = make_plan(&p)?;
    if has_errors(&planned.checks) && !partial {
        return Err(crate::cmd_nodes::not_passed(
            PnpError::new(
                Code::PreflightFailed,
                "use --partial to go on with only what can be placed",
            )
            .localized(lang),
        ));
    }
    let l = move |e: PnpError| e.localized(lang);
    let found = runs::run_many(
        &planned.plan,
        &p.feeders,
        &p.c.cfg,
        count.unwrap_or(p.c.cfg.simulate_runs_count as usize),
        seed.unwrap_or(p.c.cfg.sim_seed),
    )
    .map_err(l)?;
    let used: Vec<&str> = planned
        .plan
        .plan
        .placements
        .iter()
        .map(|x| x.feeder.as_str())
        .collect();
    let reels: Vec<(u32, u32)> = runway::runway(&used, &p.feeders)
        .iter()
        .filter(|r| r.per_board > 0)
        .map(|r| (r.per_board, r.count))
        .collect();
    let shift_minutes = shift.unwrap_or(p.c.cfg.shift_minutes);
    let oee = shiftoee::compute(&shiftoee::Inputs {
        ideal_s: planned.plan.plan.seconds,
        runs: found,
        reels,
        shift_s: f64::from(shift_minutes) * 60.0,
        reel_change_s: reel_change.unwrap_or(p.c.cfg.reel_change_s),
    })
    .map_err(l)?;
    print!("{}", oee.text(shift_minutes));
    if let Some(o) = &out {
        report::write_new(o, &oee.csv()).map_err(l)?;
        println!("written to {o}");
    }
    if oee.oee * 100.0 + 1e-9 < min_oee {
        fail(format!(
            "the effectiveness is {:.1}%, under the {min_oee}% that was asked",
            oee.oee * 100.0
        ))
    } else {
        Ok(())
    }
}

/// `shift-plan PARTS FEEDERS [--boards N] [--shift MINUTES] [--reel-change SECONDS] [--out F] [OPTIONS] [--partial]`: the shift board by board on the plan: a board takes the time of the
/// plan and the parts that the plan takes from each feeder, and when a feeder cannot supply the next board its reel is changed for a full one of the same size. It says at which board and
/// at which minute each change falls, how many boards the shift holds (or `--boards`, if fewer are wanted), how much of the shift the changes take and the boards an hour. The shift is
/// `shift_minutes` and a change `reel_change_s` of the settings when not given. `--out` writes the changes as a table, never over a file that exists or over a file that was read.
pub fn shift_plan(mut args: Vec<String>) -> Result<(), String> {
    let boards = match flag(&mut args, "--boards")? {
        Some(v) => {
            let n = num(&v, "--boards")?;
            if n.fract() != 0.0 || !(1.0..=shiftplan::MAX_BOARDS as f64).contains(&n) {
                return Err(format!(
                    "--boards {v} is not a whole number from 1 to {}",
                    shiftplan::MAX_BOARDS
                ));
            }
            Some(n as u64)
        }
        None => None,
    };
    let shift = match flag(&mut args, "--shift")? {
        Some(v) => {
            let n = num(&v, "--shift")?;
            if n.fract() != 0.0 || !(30.0..=1440.0).contains(&n) {
                return Err(format!(
                    "--shift {v} is not a whole number of minutes from 30 to 1440"
                ));
            }
            Some(n as u32)
        }
        None => None,
    };
    let reel_change = match flag(&mut args, "--reel-change")? {
        Some(v) => {
            let n = num(&v, "--reel-change")?;
            if !(0.0..=3600.0).contains(&n) {
                return Err(format!("--reel-change {v} is not from 0 to 3600 seconds"));
            }
            Some(n)
        }
        None => None,
    };
    let out = flag(&mut args, "--out")?;
    let partial = switch(&mut args, "--partial");
    let p = prepare(args, 0)?;
    let lang = p.c.lang;
    if let Some(o) = &out {
        refuse_same_file(&p.inputs, o)?;
        if Path::new(o).exists() {
            return Err(PnpError::new(Code::ReportExists, o.as_str()).localized(lang));
        }
    }
    let planned = make_plan(&p)?;
    if has_errors(&planned.checks) && !partial {
        return Err(crate::cmd_nodes::not_passed(
            PnpError::new(
                Code::PreflightFailed,
                "use --partial to go on with only what can be placed",
            )
            .localized(lang),
        ));
    }
    let used: Vec<&str> = planned
        .plan
        .plan
        .placements
        .iter()
        .map(|x| x.feeder.as_str())
        .collect();
    let reels: Vec<shiftplan::Reel> = runway::runway(&used, &p.feeders)
        .iter()
        .filter(|r| r.per_board > 0)
        .map(|r| shiftplan::Reel {
            id: r.id.clone(),
            per_board: r.per_board,
            left: r.count,
            size: p
                .feeders
                .iter()
                .find(|f| f.base.id == r.id)
                .map_or(r.count, |f| f.capacity()),
        })
        .collect();
    let shift_minutes = shift.unwrap_or(p.c.cfg.shift_minutes);
    let shift_s = f64::from(shift_minutes) * 60.0;
    let done = shiftplan::plan(&shiftplan::Inputs {
        board_s: planned.plan.plan.seconds,
        shift_s,
        reel_change_s: reel_change.unwrap_or(p.c.cfg.reel_change_s),
        boards,
        reels,
    })
    .map_err(|e| e.localized(lang))?;
    print!("{}", done.text(shift_s));
    if let Some(o) = &out {
        report::write_new(o, &done.csv()).map_err(|e| e.localized(lang))?;
        println!("written to {o}");
    }
    Ok(())
}
