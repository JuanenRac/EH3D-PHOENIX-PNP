//! The encoding of the text files: only UTF-8 is read, in the library, in the commands and in the window. A byte order mark of UTF-8 is taken off without a word; UTF-16 (with a byte order
//! mark or found by its NUL bytes), Latin-1 and any other bytes that are not UTF-8 are refused with the stable code `PHOENIX-PNP-072`, which says in the eight languages that the file has to
//! be saved again as UTF-8.

use eh3d_phoenix_pnp::config::MachineConfig;
use eh3d_phoenix_pnp::error::{Code, Lang};
use eh3d_phoenix_pnp::gui::toolbox::{Tool, Toolbox};
use eh3d_phoenix_pnp::gui::workspace::{read_file, Workspace};
use eh3d_phoenix_pnp::parts::decode_text;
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
    // the mark of UTF-8 changes nothing
    let marked = dir.join("marked.pos");
    std::fs::write(&marked, with_mark(&example("board.pos"))).unwrap();
    let o = run(&[
        "preflight",
        marked.to_str().unwrap(),
        "examples/feeders.csv",
    ]);
    assert!(o.status.success(), "{}", stderr_of(&o));
    assert_eq!(o.stdout, plain.stdout);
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
