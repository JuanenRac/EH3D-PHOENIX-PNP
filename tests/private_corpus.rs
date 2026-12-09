// =============================================================================
// EH3D-PHOENIX-PNP - tests/private_corpus.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The same ten damaged copies, made from files of a private folder of samples, and the damaged files that were made from them beforehand. The folder is named by the environment variable
//! `EH3D_CORPUS`; without it every test here is ignored and, if it is run anyway, says `SKIPPED` and passes
//! (or fails when `EH3D_CORPUS_REQUIRED` is set). With the folder named, a test that reads no sample, or meets a file it cannot read, fails. Nothing in the folder is copied into the repository, and a failure says only the
//! variant, a stable code and a short hash of the sample, never the name of a file.
//!
//! Run them with `EH3D_CORPUS=<folder> cargo test --test private_corpus -- --ignored`. The samples are the files with the extensions `pos`, `csv` and `xml` of the folders `pcb` and
//! `kicad` (the position tables, placement lists and bills of materials of boards, and the files of other programs), and the folder `rechazo_generados` has a folder for each extension, whose
//! files are named `<sample>__<variant>.<extension>`.

mod corpus_helper;

use corpus_helper::{
    cmds_of, files_in, judge, judge_cli, label, mutate, outcome, readers_of, require_samples,
    root_or_skip, run_cli_on, Cli, Outcome, Variant, ALL,
};

/// The folders of the private folder that hold samples of the files that the program reads.
const SAMPLE_FOLDERS: [&str; 2] = ["pcb", "kicad"];

/// The extensions of the samples.
const SAMPLE_EXTENSIONS: [&str; 3] = ["pos", "csv", "xml"];

/// The extensions of the damaged files made beforehand.
const GENERATED_EXTENSIONS: [&str; 4] = ["pos", "csv", "xml", "cfg"];

/// The most samples of a folder and an extension that are read.
const SAMPLES_PER_FOLDER: usize = 120;

/// The largest sample that is read, in bytes.
const MAX_BYTES: usize = 2 * 1024 * 1024;

/// The most files of a folder and an extension that go through the command line (a process for each copy).
const CLI_FILES_PER_FOLDER: usize = 8;

/// The largest sample that goes through the command line, in bytes.
const CLI_MAX_BYTES: usize = 256 * 1024;

#[test]
#[ignore = "needs EH3D_CORPUS"]
fn the_samples_of_the_private_folders_get_the_ten_copies() {
    let Some(root) = root_or_skip("the_samples_of_the_private_folders_get_the_ten_copies") else {
        return;
    };
    let mut failed = Vec::new();
    let mut samples = 0usize;
    let mut unreadable = 0usize;
    for folder in SAMPLE_FOLDERS {
        for ext in SAMPLE_EXTENSIONS {
            let readers = readers_of(ext);
            let mut taken = 0usize;
            for path in files_in(&root, folder, ext) {
                if taken >= SAMPLES_PER_FOLDER {
                    break;
                }
                let Ok(bytes) = std::fs::read(&path) else {
                    unreadable += 1;
                    continue;
                };
                if bytes.len() > MAX_BYTES {
                    continue;
                }
                taken += 1;
                samples += 1;
                for named in &readers {
                    let base = outcome(|| (named.read)(&bytes));
                    if matches!(base, Outcome::Panic | Outcome::Slow) {
                        failed.push(label(
                            Variant::Crlf,
                            &format!("sample, {}: {}", named.name, base.shown()),
                            &bytes,
                        ));
                    }
                    for variant in ALL {
                        let copy = mutate(&bytes, variant);
                        let got = outcome(|| (named.read)(&copy));
                        if let Some(why) = judge(named.class, variant, Some(&base), &got) {
                            failed.push(label(variant, &format!("{}: {why}", named.name), &bytes));
                        }
                    }
                }
            }
        }
    }
    eprintln!("{samples} samples, {} failures", failed.len());
    assert!(failed.is_empty(), "{failed:#?}");
    require_samples(
        "the_samples_of_the_private_folders_get_the_ten_copies",
        samples,
        unreadable,
    );
}

#[test]
#[ignore = "needs EH3D_CORPUS"]
fn a_few_samples_of_the_private_folders_get_the_ten_copies_through_the_command_line() {
    let Some(root) = root_or_skip(
        "a_few_samples_of_the_private_folders_get_the_ten_copies_through_the_command_line",
    ) else {
        return;
    };
    let mut failed = Vec::new();
    let mut samples = 0usize;
    let mut unreadable = 0usize;
    for folder in SAMPLE_FOLDERS {
        for ext in SAMPLE_EXTENSIONS {
            let mut taken = 0usize;
            for path in files_in(&root, folder, ext) {
                if taken >= CLI_FILES_PER_FOLDER {
                    break;
                }
                let Ok(bytes) = std::fs::read(&path) else {
                    unreadable += 1;
                    continue;
                };
                if bytes.len() > CLI_MAX_BYTES {
                    continue;
                }
                taken += 1;
                samples += 1;
                for cmd in cmds_of(ext) {
                    let base = run_cli_on(cmd, ext, &bytes);
                    if matches!(base, Cli::Slow | Cli::Crashed) {
                        failed.push(label(
                            Variant::Crlf,
                            &format!("sample, {cmd:?}: {base:?}"),
                            &bytes,
                        ));
                    }
                    for variant in ALL {
                        let got = run_cli_on(cmd, ext, &mutate(&bytes, variant));
                        if let Some(why) = judge_cli(cmd, variant, Some(&base), &got) {
                            failed.push(label(variant, &format!("{cmd:?}: {why}"), &bytes));
                        }
                    }
                }
            }
        }
    }
    eprintln!(
        "{samples} samples through the command line, {} failures",
        failed.len()
    );
    assert!(failed.is_empty(), "{failed:#?}");
    require_samples(
        "a_few_samples_of_the_private_folders_get_the_ten_copies_through_the_command_line",
        samples,
        unreadable,
    );
}

/// The variant that the name of a damaged file made beforehand says: the word after the last `__` of its stem.
fn variant_of(path: &std::path::Path) -> Option<Variant> {
    let stem = path.file_stem()?.to_str()?;
    let (_, word) = stem.rsplit_once("__")?;
    Variant::from_name(word)
}

#[test]
#[ignore = "needs EH3D_CORPUS"]
fn the_damaged_files_made_beforehand_are_refused_or_read_and_nothing_panics() {
    let Some(root) =
        root_or_skip("the_damaged_files_made_beforehand_are_refused_or_read_and_nothing_panics")
    else {
        return;
    };
    let mut failed = Vec::new();
    let mut files = 0usize;
    let mut unreadable = 0usize;
    for ext in GENERATED_EXTENSIONS {
        let readers = readers_of(ext);
        for path in files_in(&root, &format!("rechazo_generados/{ext}"), ext) {
            let Some(variant) = variant_of(&path) else {
                continue;
            };
            let Ok(bytes) = std::fs::read(&path) else {
                unreadable += 1;
                continue;
            };
            files += 1;
            // the sample it was made from is not at hand, so a copy that must read as the sample does is only held to not panicking
            for named in &readers {
                let got = outcome(|| (named.read)(&bytes));
                if let Some(why) = judge(named.class, variant, None, &got) {
                    failed.push(label(variant, &format!("{}: {why}", named.name), &bytes));
                }
            }
        }
    }
    eprintln!(
        "{files} damaged files made beforehand, {} failures",
        failed.len()
    );
    assert!(failed.is_empty(), "{failed:#?}");
    require_samples(
        "the_damaged_files_made_beforehand_are_refused_or_read_and_nothing_panics",
        files,
        unreadable,
    );
}

#[test]
#[ignore = "needs EH3D_CORPUS"]
fn a_few_damaged_files_made_beforehand_go_through_the_command_line() {
    let Some(root) =
        root_or_skip("a_few_damaged_files_made_beforehand_go_through_the_command_line")
    else {
        return;
    };
    let mut failed = Vec::new();
    let mut files = 0usize;
    let mut unreadable = 0usize;
    for ext in GENERATED_EXTENSIONS {
        let mut taken = 0usize;
        for path in files_in(&root, &format!("rechazo_generados/{ext}"), ext) {
            if taken >= CLI_FILES_PER_FOLDER * ALL.len() {
                break;
            }
            let Some(variant) = variant_of(&path) else {
                continue;
            };
            let Ok(bytes) = std::fs::read(&path) else {
                unreadable += 1;
                continue;
            };
            if bytes.len() > CLI_MAX_BYTES {
                continue;
            }
            taken += 1;
            files += 1;
            for cmd in cmds_of(ext) {
                let got = run_cli_on(cmd, ext, &bytes);
                if let Some(why) = judge_cli(cmd, variant, None, &got) {
                    failed.push(label(variant, &format!("{cmd:?}: {why}"), &bytes));
                }
            }
        }
    }
    eprintln!(
        "{files} damaged files through the command line, {} failures",
        failed.len()
    );
    assert!(failed.is_empty(), "{failed:#?}");
    require_samples(
        "a_few_damaged_files_made_beforehand_go_through_the_command_line",
        files,
        unreadable,
    );
}
