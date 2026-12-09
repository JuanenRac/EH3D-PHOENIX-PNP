// =============================================================================
// EH3D-PHOENIX-PNP - tests/encoding.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The encoding of the text files: only UTF-8 is read, in the library, in the commands and in the window. A byte order mark of UTF-8 is taken off without a word; UTF-16 (with a byte order
//! mark or found by its NUL bytes), Latin-1 and any other bytes that are not UTF-8 are refused with the stable code `PHOENIX-PNP-072`, which says in the eight languages that the file has to
//! be saved again as UTF-8.

use eh3d_phoenix_pnp::config::MachineConfig;
use eh3d_phoenix_pnp::error::{Code, Lang, Notice, UTF8_BOM_REMOVED};
use eh3d_phoenix_pnp::gui::toolbox::{Tool, Toolbox};
use eh3d_phoenix_pnp::gui::workspace::{read_file, Workspace};
use eh3d_phoenix_pnp::parts::{decode_text, decode_text_noted};
use std::path::PathBuf;
use std::process::{Command, Output};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn example(name: &str) -> String {
    std::fs::read_to_string(root().join("examples").join(name)).unwrap()
}

fn utf16(text: &str, little: bool, bom: bool) -> Vec<u8> {
    let mut out = Vec::new();
    if bom {
        out.extend(if little { [0xFF, 0xFE] } else { [0xFE, 0xFF] });
    }
    for unit in text.encode_utf16() {
        out.extend(if little {
            unit.to_le_bytes()
        } else {
            unit.to_be_bytes()
        });
    }
    out
}

fn with_mark(text: &str) -> Vec<u8> {
    let mut out = vec![0xEF, 0xBB, 0xBF];
    out.extend(text.as_bytes());
    out
}

fn scratch(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("phoenix_pnp_encoding_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_phoenix-pnp"))
        .args(args)
        .current_dir(root())
        .output()
        .unwrap()
}

fn stderr_of(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

#[test]
fn only_utf8_is_decoded_and_its_byte_order_mark_is_taken_off() {
    let text = "ref,val,package\nR1,10 kΩ,R_0603\nC1,100 nF,C_0603\nD1,LED ✓,LED_0603\n";
    // UTF-8 as it is, with or without the mark of its own (the mark goes without a word)
    assert_eq!(decode_text(text.as_bytes().to_vec()), Ok(text.to_string()));
    assert_eq!(decode_text(with_mark(text)), Ok(text.to_string()));
    assert_eq!(decode_text(vec![0xEF, 0xBB, 0xBF]), Ok(String::new()));
    // an empty file is an empty text: what that means is for the reader to say
    assert_eq!(decode_text(Vec::new()), Ok(String::new()));
    // UTF-16 of both orders, with the mark or without it, is refused with the stable code
    for little in [true, false] {
        for bom in [true, false] {
            let e = decode_text(utf16(text, little, bom)).unwrap_err();
            assert_eq!(e.code, Code::NotUtf8, "little {little}, mark {bom}");
        }
    }
    let astral = "ref\nU1 \u{1F4A1}\n";
    assert_eq!(
        decode_text(utf16(astral, true, true)).unwrap_err().code,
        Code::NotUtf8
    );
    // a mark and nothing after it, a lone surrogate and an odd byte do not make a text either
    assert_eq!(
        decode_text(vec![0xFF, 0xFE]).unwrap_err().code,
        Code::NotUtf8
    );
    assert_eq!(
        decode_text(vec![0xFF, 0xFE, 0x00, 0xD8]).unwrap_err().code,
        Code::NotUtf8
    );
    let mut odd = utf16("ab", true, true);
    odd.push(0x41);
    assert_eq!(decode_text(odd).unwrap_err().code, Code::NotUtf8);
    // Latin-1 and bytes that are not UTF-8 are refused, and so is a NUL byte in what is otherwise UTF-8
    let latin = decode_text(vec![b'1', b'0', b' ', 0xB5, b'F']).unwrap_err();
    assert_eq!(latin.code, Code::NotUtf8);
    assert_eq!(
        decode_text(b"R1,10k\0,R_0603\n".to_vec()).unwrap_err().code,
        Code::NotUtf8
    );
    assert_eq!(
        decode_text(vec![0x80, 0xFF, 0x00, 0x80]).unwrap_err().code,
        Code::NotUtf8
    );
}

#[test]
fn the_refusal_has_a_stable_code_and_says_in_eight_languages_to_save_as_utf8() {
    assert_eq!(Code::NotUtf8.number(), 72);
    assert_eq!(Code::NotUtf8.label(), "PHOENIX-PNP-072");
    assert!(Code::ALL.contains(&Code::NotUtf8));
    let e = decode_text(utf16("a", true, true)).unwrap_err();
    assert!(e.to_string().starts_with("PHOENIX-PNP-072: "), "{e}");
    let mut said = std::collections::BTreeSet::new();
    for lang in Lang::ALL {
        let message = Code::NotUtf8.message(lang);
        assert!(message.contains("UTF-8"), "{}", lang.code());
        assert!(
            e.localized(lang).starts_with("PHOENIX-PNP-072: "),
            "{}",
            lang.code()
        );
        said.insert(message);
    }
    assert_eq!(said.len(), 8);
}

#[test]
fn a_table_of_parts_in_utf16_or_latin1_is_refused_by_the_window_and_the_one_in_utf8_is_read() {
    let dir = scratch("window");
    let utf8 = example("board.pos");
    let mut ws = Workspace::new(Lang::En);
    ws.load_text("board.pos", &utf8).unwrap();
    for (little, name) in [(true, "le.csv"), (false, "be.csv")] {
        let path = dir.join(name);
        std::fs::write(&path, utf16(&utf8, little, true)).unwrap();
        let e = read_file(&path, 1_000_000).unwrap_err();
        assert!(e.contains("PHOENIX-PNP-072") && e.contains(name), "{e}");
        let mut other = Workspace::new(Lang::En);
        let e = other.load_path(&path).unwrap_err();
        assert!(e.contains("PHOENIX-PNP-072"), "{name}: {e}");
        assert!(other.parts.is_empty(), "{name}");
    }
    // Latin-1
    let path = dir.join("latin.csv");
    std::fs::write(
        &path,
        b"ref,val,package,x,y,rot,side\nR1,10 k\xB5,R_0603,1,1,0,top\n",
    )
    .unwrap();
    assert!(read_file(&path, 1_000_000)
        .unwrap_err()
        .contains("PHOENIX-PNP-072"));
    // the same table in UTF-8, with or without the mark, gives the parts of the sample
    for (name, bytes) in [
        ("plain.pos", utf8.clone().into_bytes()),
        ("marked.pos", with_mark(&utf8)),
    ] {
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        assert_eq!(read_file(&path, 1_000_000).unwrap(), utf8, "{name}");
        let mut other = Workspace::new(Lang::En);
        other.load_path(&path).unwrap();
        assert_eq!(other.parts, ws.parts, "{name}");
    }
    // the feeders too
    let path = dir.join("feeders.csv");
    std::fs::write(&path, utf16(&example("feeders.csv"), true, true)).unwrap();
    let mut other = Workspace::new(Lang::En);
    assert!(other
        .load_path(&path)
        .unwrap_err()
        .contains("PHOENIX-PNP-072"));
    assert!(other.feeders.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_commands_refuse_utf16_and_latin1_with_the_code_and_read_utf8_with_a_mark() {
    let dir = scratch("cli");
    let board = dir.join("board16.pos");
    let feeders = dir.join("feeders16.csv");
    std::fs::write(&board, utf16(&example("board.pos"), true, true)).unwrap();
    std::fs::write(&feeders, utf16(&example("feeders.csv"), false, true)).unwrap();
    let plain = run(&["preflight", "examples/board.pos", "examples/feeders.csv"]);
    assert!(plain.status.success());
    // the table of parts, the table of feeders and the settings, each in UTF-16
    let wide_parts = run(&["preflight", board.to_str().unwrap(), "examples/feeders.csv"]);
    let wide_feeders = run(&["preflight", "examples/board.pos", feeders.to_str().unwrap()]);
    let settings = dir.join("machine16.cfg");
    std::fs::write(&settings, utf16(&example("machine.cfg"), true, true)).unwrap();
    let wide_settings = run(&[
        "preflight",
        "examples/board.pos",
        "examples/feeders.csv",
        "--config",
        settings.to_str().unwrap(),
    ]);
    for (what, o) in [
        ("parts", &wide_parts),
        ("feeders", &wide_feeders),
        ("settings", &wide_settings),
    ] {
        assert!(!o.status.success(), "{what}");
        assert!(
            stderr_of(o).contains("PHOENIX-PNP-072"),
            "{what}: {}",
            stderr_of(o)
        );
    }
    // Latin-1 is refused, not read with a note
    let latin = dir.join("latin.csv");
    std::fs::write(
        &latin,
        b"ref,val,package,x,y,rot,side\nR1,10 k\xB5,R_0603,1,1,0,top\n",
    )
    .unwrap();
    let o = run(&["preflight", latin.to_str().unwrap(), "examples/feeders.csv"]);
    assert!(!o.status.success());
    assert!(
        stderr_of(&o).contains("PHOENIX-PNP-072"),
        "{}",
        stderr_of(&o)
    );
    assert!(!stderr_of(&o).contains("read as Latin-1"));
    // the mark of UTF-8 changes nothing of what is read; the report adds one line that tells it
    let marked = dir.join("marked.pos");
    std::fs::write(&marked, with_mark(&example("board.pos"))).unwrap();
    let o = run(&[
        "preflight",
        marked.to_str().unwrap(),
        "examples/feeders.csv",
    ]);
    assert!(o.status.success(), "{}", stderr_of(&o));
    let told = Notice::utf8_bom_removed(marked.to_str().unwrap()).line(Lang::En) + "\n";
    let mut expected = String::from_utf8(plain.stdout.clone()).unwrap();
    expected.push_str(&told);
    assert_eq!(String::from_utf8(o.stdout).unwrap(), expected);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_decoder_says_whether_it_took_the_mark_off_and_the_text_is_the_same() {
    let text = "ref,val\nR1,10k\n";
    let plain = decode_text_noted(text.as_bytes().to_vec()).unwrap();
    assert!(!plain.bom_removed);
    assert_eq!(plain.text, text);
    let marked = decode_text_noted(with_mark(text)).unwrap();
    assert!(marked.bom_removed);
    assert_eq!(marked.text, plain.text);
    // a mark and nothing else, and an empty file
    let only = decode_text_noted(vec![0xEF, 0xBB, 0xBF]).unwrap();
    assert!(only.bom_removed && only.text.is_empty());
    assert!(!decode_text_noted(Vec::new()).unwrap().bom_removed);
    // only the mark at the start counts: one inside the text is the text
    let inside = decode_text_noted("a\u{feff}b".as_bytes().to_vec()).unwrap();
    assert!(!inside.bom_removed);
    assert_eq!(inside.text, "a\u{feff}b");
    // what is refused is refused as before, with or without a mark
    let mut latin = with_mark("10 ");
    latin.push(0xB5);
    assert_eq!(decode_text_noted(latin).unwrap_err().code, Code::NotUtf8);
    assert_eq!(
        decode_text_noted(utf16(text, true, true)).unwrap_err().code,
        Code::NotUtf8
    );
    // decode_text gives the same text
    assert_eq!(decode_text(with_mark(text)), Ok(text.to_string()));
}

#[test]
fn the_notice_has_a_stable_code_and_is_told_in_eight_languages_with_the_name_of_the_file() {
    let n = Notice::utf8_bom_removed("parts.csv");
    assert_eq!(UTF8_BOM_REMOVED, "utf8_bom_removed");
    assert_eq!(n.code, "utf8_bom_removed");
    let mut said = std::collections::BTreeSet::new();
    for lang in Lang::ALL {
        let text = n.text(lang);
        assert!(text.contains("parts.csv"), "{}: {text}", lang.code());
        assert!(!text.contains('{'), "{}: {text}", lang.code());
        assert_eq!(n.line(lang), format!("notice utf8_bom_removed: {text}"));
        said.insert(text);
    }
    assert_eq!(said.len(), 8);
    assert!(n.text(Lang::Pt).contains("ficheiro"));
    let json = n.json();
    assert_eq!(json["code"], "utf8_bom_removed");
    assert_eq!(json["file"], "parts.csv");
    assert_eq!(json["message"], n.text(Lang::En));
}

#[test]
fn a_command_tells_each_marked_file_once_in_its_language_and_a_plain_file_says_nothing() {
    let dir = scratch("notice");
    let board = dir.join("board.pos");
    let feeders = dir.join("feeders.csv");
    std::fs::write(&board, with_mark(&example("board.pos"))).unwrap();
    std::fs::write(&feeders, with_mark(&example("feeders.csv"))).unwrap();
    let (b, f) = (board.to_str().unwrap(), feeders.to_str().unwrap());
    let o = run(&["preflight", b, f]);
    assert!(o.status.success(), "{}", stderr_of(&o));
    let out = String::from_utf8(o.stdout).unwrap();
    assert_eq!(out.matches("notice utf8_bom_removed: ").count(), 2, "{out}");
    assert!(out.contains(b) && out.contains(f), "{out}");
    let o = run(&["preflight", b, f, "--lang", "pt"]);
    let out = String::from_utf8(o.stdout).unwrap();
    assert!(out.contains("ficheiro"), "{out}");
    let o = run(&["preflight", b, f, "--lang", "de"]);
    assert!(String::from_utf8(o.stdout)
        .unwrap()
        .contains("Byte-Order-Mark"));
    let o = run(&["preflight", "examples/board.pos", "examples/feeders.csv"]);
    assert!(!String::from_utf8(o.stdout).unwrap().contains("notice"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_report_of_a_simulated_job_holds_the_notice_in_json_csv_and_text_and_has_none_otherwise() {
    let dir = scratch("report");
    let board = dir.join("board.pos");
    std::fs::write(&board, with_mark(&example("board.pos"))).unwrap();
    let b = board.to_str().unwrap();
    let paths: Vec<String> = ["a.json", "a.csv", "a.txt", "p.json", "p.csv", "p.txt"]
        .iter()
        .map(|n| dir.join(n).to_str().unwrap().to_string())
        .collect();
    let o = run(&[
        "simulate",
        b,
        "examples/feeders.csv",
        "--report",
        &paths[0],
        "--report-csv",
        &paths[1],
        "--report-text",
        &paths[2],
    ]);
    assert!(o.status.success(), "{}", stderr_of(&o));
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&paths[0]).unwrap()).unwrap();
    let notices = json["work"]["notices"].as_array().unwrap();
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert_eq!(notices[0]["code"], "utf8_bom_removed");
    assert_eq!(notices[0]["file"], b);
    let csv = std::fs::read_to_string(&paths[1]).unwrap();
    assert_eq!(
        csv.matches("\nnotice,utf8_bom_removed,").count(),
        1,
        "{csv}"
    );
    let text = std::fs::read_to_string(&paths[2]).unwrap();
    assert!(text.contains("notice utf8_bom_removed: "), "{text}");
    // the same board with no mark: nothing is told
    let o = run(&[
        "simulate",
        "examples/board.pos",
        "examples/feeders.csv",
        "--report",
        &paths[3],
        "--report-csv",
        &paths[4],
        "--report-text",
        &paths[5],
    ]);
    assert!(o.status.success(), "{}", stderr_of(&o));
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&paths[3]).unwrap()).unwrap();
    assert_eq!(json["work"]["notices"].as_array().unwrap().len(), 0);
    assert!(!std::fs::read_to_string(&paths[4])
        .unwrap()
        .contains("notice,"));
    assert!(!std::fs::read_to_string(&paths[5])
        .unwrap()
        .contains("notice utf8_bom_removed"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn bom_feeders_and_variant_build_tell_the_mark_and_read_the_same() {
    let dir = scratch("tools");
    let bom = dir.join("bom.csv");
    std::fs::write(&bom, with_mark(&example("bom.csv"))).unwrap();
    let o = run(&[
        "bom-feeders",
        bom.to_str().unwrap(),
        "examples/feeders.csv",
        "--packages",
        "examples/packages.csv",
    ]);
    assert!(o.status.success(), "{}", stderr_of(&o));
    let out = String::from_utf8(o.stdout).unwrap();
    assert!(
        out.contains("4 lines for 1 boards: 4 covered, 0 short"),
        "{out}"
    );
    assert_eq!(out.matches("notice utf8_bom_removed: ").count(), 1, "{out}");
    let rules = dir.join("rules.csv");
    std::fs::write(&rules, with_mark("action,match,field,value\ndnp,R1,,\n")).unwrap();
    let o = run(&[
        "variant-build",
        "examples/board.pos",
        rules.to_str().unwrap(),
    ]);
    assert!(o.status.success(), "{}", stderr_of(&o));
    assert!(stderr_of(&o).contains("notice utf8_bom_removed: "));
    // the table that is printed is the one of the variant, with no notice in it
    assert!(!String::from_utf8(o.stdout).unwrap().contains("notice"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_tool_refuses_utf16_and_what_is_not_text_with_the_code_and_reads_utf8() {
    let dir = scratch("tool");
    let mut tb = Toolbox::new(&MachineConfig::default());
    tb.tool = Tool::Camera;
    let points = example("camera_points.csv");
    let path = dir.join("points.csv");
    std::fs::write(&path, utf16(&points, true, true)).unwrap();
    tb.path_text = path.to_string_lossy().into_owned();
    assert!(!tb.read_file());
    assert!(tb.error.contains("PHOENIX-PNP-072"), "{}", tb.error);
    assert!(tb.camera_text.is_empty());
    // bytes that are neither UTF-8 nor UTF-16 are not text either
    let bin = dir.join("bin.csv");
    std::fs::write(&bin, [0x80u8, 0xff, 0x00, 0x80]).unwrap();
    tb.path_text = bin.to_string_lossy().into_owned();
    assert!(!tb.read_file());
    assert!(tb.error.contains("PHOENIX-PNP-072"), "{}", tb.error);
    // UTF-8 is read
    std::fs::write(&path, with_mark(&points)).unwrap();
    tb.path_text = path.to_string_lossy().into_owned();
    assert!(tb.read_file(), "{}", tb.error);
    assert_eq!(tb.camera_text, points);
    let _ = std::fs::remove_dir_all(&dir);
}
