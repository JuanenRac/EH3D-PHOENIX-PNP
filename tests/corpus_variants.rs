//! The ten damaged copies of a small file (empty, cut in half, cut at ten bytes, cut and padded with zeros, with garbage at the end, with a UTF-8 byte order mark, with CR LF line ends, in
//! UTF-16 of both orders and in Latin-1) given to every reader of the files of the position tables, the placement lists, the bills of materials, the feeders, the settings and the files of
//! another program, and to the command line. Nothing here reads a private file: the samples are the example files of the repository and a few written below, small and of plain ASCII.
//!
//! What a copy must get is what the design of the program says: a byte order mark and CR LF line ends change nothing (the copy is read as the sample is); a text in UTF-16 with a mark is
//! decoded and read as the sample is, and a text in Latin-1 is read with a note (`tests/encoding.rs` holds that design); a file of XML is read as UTF-8 only, so UTF-16, Latin-1 and garbage
//! are refused with a stable code; an empty file is refused (a settings file with nothing in it means the defaults); a cut copy is read or refused, and nothing panics or takes more than
//! ten seconds. Nothing was run on a real machine.

mod corpus_helper;

use corpus_helper::{
    judge, judge_cli, mutate, outcome, run_cli_on, text_of, Class, Cli, Cmd, Named, Outcome,
    Variant, ALL, BOM, CONFIG, CPL, FEEDERS, MACHINE, PACKAGES, PARTS, POSITIONS,
};
use eh3d_phoenix_pnp::bom::{Bom, MAX_BOM_ROWS};
use eh3d_phoenix_pnp::config::MachineConfig;
use eh3d_phoenix_pnp::cplconv;
use eh3d_phoenix_pnp::feeders;
use eh3d_phoenix_pnp::parts::{decode_text, parse_all, Profile};

const BOARD_POS: &str = include_str!("../examples/board.pos");
const CENTROID: &str = include_str!("../examples/centroid.csv");
const ALTIUM: &str = include_str!("../examples/altium_pnp.csv");
const BOM_EXAMPLE: &str = include_str!("../examples/bom.csv");
const FEEDERS_EXAMPLE: &str = include_str!("../examples/feeders.csv");
const MACHINE_CFG: &str = include_str!("../examples/machine.cfg");
const OPENPNP_PACKAGES: &str = include_str!("../examples/openpnp_package.xml");
const OPENPNP_PARTS: &str = include_str!("../examples/openpnp_parts.xml");
const OPENPNP_MACHINE: &str = include_str!("../examples/openpnp_machine.xml");

/// A placement list in the shape of the ones that an assembly house takes: value and package, the centre of the part, the turn and the layer.
const JLCPCB_CPL: &str = "Designator,Val,Package,Mid X,Mid Y,Rotation,Layer\nR1,10k,R_0603,10.5,20.25,90,Top\nR2,10k,R_0603,15.5,20.25,0,Top\nC1,100n,C_0603,10.5,30.25,180,Bottom\n";

/// A bill of materials with the number of a supplier of electronic parts in a column of its own.
const LCSC_BOM: &str = "Comment,Designator,Footprint,LCSC Part #\n10k,\"R1, R2, R3\",R_0603,C25804\n100n,\"C1, C2\",C_0603,C14663\nMCU,U1,QFN-32,C2040\n";

/// A bill of materials in the shape of the ones that a distributor writes: an index, a quantity and its own number for each line.
const DISTRIBUTOR_BOM: &str = "Index,Quantity,Part Number,Description,Designator\n1,3,311-10.0KHRCT-ND,RES 10K OHM 0603,\"R1, R2, R3\"\n2,2,399-1096-1-ND,CAP CER 0.1UF 0603,\"C1, C2\"\n";

/// A sample, the reader that it is held to and the command line that reads it.
struct Sample {
    name: &'static str,
    ext: &'static str,
    text: &'static str,
    named: Named,
    cmd: Cmd,
    /// Whether the command line is known to succeed with the sample as it is.
    cli_ok: bool,
}

fn samples() -> Vec<Sample> {
    let make = |name, ext, text, named, cmd, cli_ok| Sample {
        name,
        ext,
        text,
        named,
        cmd,
        cli_ok,
    };
    vec![
        make(
            "kicad pos",
            "pos",
            BOARD_POS,
            POSITIONS,
            Cmd::Positions,
            true,
        ),
        make(
            "jlcpcb csv",
            "csv",
            CENTROID,
            POSITIONS,
            Cmd::ConvertCpl,
            false,
        ),
        make(
            "jlcpcb cpl",
            "csv",
            JLCPCB_CPL,
            POSITIONS,
            Cmd::ConvertCpl,
            false,
        ),
        make("altium cpl", "csv", ALTIUM, CPL, Cmd::ConvertCpl, true),
        make("kicad cpl", "pos", BOARD_POS, CPL, Cmd::ConvertCpl, false),
        make("bom", "csv", BOM_EXAMPLE, BOM, Cmd::BomCheck, true),
        make("lcsc bom", "csv", LCSC_BOM, BOM, Cmd::BomCheck, false),
        make(
            "distributor bom",
            "csv",
            DISTRIBUTOR_BOM,
            BOM,
            Cmd::BomCheck,
            false,
        ),
        make(
            "feeders",
            "csv",
            FEEDERS_EXAMPLE,
            FEEDERS,
            Cmd::Feeders,
            true,
        ),
        make("settings", "cfg", MACHINE_CFG, CONFIG, Cmd::Config, false),
        make(
            "openpnp packages",
            "xml",
            OPENPNP_PACKAGES,
            PACKAGES,
            Cmd::Packages,
            false,
        ),
        make(
            "openpnp parts",
            "xml",
            OPENPNP_PARTS,
            PARTS,
            Cmd::Parts,
            false,
        ),
        make(
            "openpnp machine",
            "xml",
            OPENPNP_MACHINE,
            MACHINE,
            Cmd::Machine,
            false,
        ),
    ]
}

/// The failures of every sample and variant, as words that carry no file name.
fn failures_of(only: &[Variant]) -> Vec<String> {
    let mut failed = Vec::new();
    for sample in samples() {
        let base = outcome(|| (sample.named.read)(sample.text.as_bytes()));
        for &variant in only {
            let copy = mutate(sample.text.as_bytes(), variant);
            let got = outcome(|| (sample.named.read)(&copy));
            if let Some(why) = judge(sample.named.class, variant, Some(&base), &got) {
                failed.push(format!("{} / {}: {why}", sample.name, variant.name()));
            }
        }
    }
    failed
}

#[test]
fn every_sample_is_read_as_it_is() {
    for sample in samples() {
        let got = outcome(|| (sample.named.read)(sample.text.as_bytes()));
        match got {
            Outcome::Read(count) => assert!(count > 0, "{}: nothing was found", sample.name),
            other => panic!("{}: {}", sample.name, other.shown()),
        }
    }
}

#[test]
fn the_ten_copies_get_what_they_must_from_every_reader() {
    let failed = failures_of(&ALL);
    assert!(failed.is_empty(), "{failed:#?}");
}

#[test]
fn an_empty_file_is_refused_except_a_settings_file_that_means_the_defaults() {
    for sample in samples() {
        let got = outcome(|| (sample.named.read)(b""));
        if sample.named.class == Class::Settings {
            assert!(matches!(got, Outcome::Read(_)), "{}", sample.name);
        } else {
            assert!(matches!(got, Outcome::Refused(_)), "{}", sample.name);
        }
    }
}

#[test]
fn the_text_of_a_copy_is_decoded_as_the_design_says() {
    for sample in samples()
        .into_iter()
        .filter(|s| s.named.class != Class::Xml)
    {
        let base = sample.text.as_bytes();
        let crlf = sample.text.replace("\r\n", "\n").replace('\n', "\r\n");
        for variant in ALL {
            let (text, latin1) = decode_text(mutate(base, variant));
            let said = format!("{} / {}", sample.name, variant.name());
            match variant {
                Variant::Empty => assert_eq!((text.as_str(), latin1), ("", false), "{said}"),
                Variant::Utf16Le | Variant::Utf16Be => {
                    assert_eq!((text.as_str(), latin1), (sample.text, false), "{said}");
                }
                Variant::BomUtf8 => {
                    assert_eq!(text, format!("\u{feff}{}", sample.text), "{said}");
                    assert!(!latin1, "{said}");
                }
                Variant::Crlf => assert_eq!((text, latin1), (crlf.clone(), false), "{said}"),
                Variant::Latin1 => {
                    assert!(latin1, "{said}");
                    assert!(text.contains("caf\u{e9} \u{f1} \u{fc}"), "{said}");
                }
                Variant::TrailingGarbage => assert!(latin1, "{said}"),
                Variant::TruncatedHalf | Variant::Truncated10 | Variant::NulFill => {}
            }
        }
    }
}

#[test]
fn a_text_in_utf16_is_read_as_the_utf8_one_and_one_in_latin1_is_read_with_a_note() {
    for sample in samples()
        .into_iter()
        .filter(|s| s.named.class != Class::Xml)
    {
        let base = outcome(|| (sample.named.read)(sample.text.as_bytes()));
        for variant in [Variant::Utf16Le, Variant::Utf16Be] {
            let copy = mutate(sample.text.as_bytes(), variant);
            assert_eq!(
                outcome(|| (sample.named.read)(&copy)),
                base,
                "{} / {}",
                sample.name,
                variant.name()
            );
        }
        // the Latin-1 copy is a text that the reader sees, and is never taken for UTF-16 or for nothing
        let copy = mutate(sample.text.as_bytes(), Variant::Latin1);
        assert!(decode_text(copy.clone()).1, "{}", sample.name);
        let got = outcome(|| (sample.named.read)(&copy));
        assert!(
            !matches!(got, Outcome::Panic | Outcome::Slow),
            "{}: {}",
            sample.name,
            got.shown()
        );
    }
}

#[test]
fn a_file_of_xml_in_utf16_or_latin1_or_with_garbage_is_refused_as_not_text() {
    for sample in samples()
        .into_iter()
        .filter(|s| s.named.class == Class::Xml)
    {
        for variant in [
            Variant::Utf16Le,
            Variant::Utf16Be,
            Variant::Latin1,
            Variant::TrailingGarbage,
        ] {
            let copy = mutate(sample.text.as_bytes(), variant);
            assert_eq!(
                outcome(|| (sample.named.read)(&copy)),
                Outcome::Refused("XML-NOTTEXT".to_string()),
                "{} / {}",
                sample.name,
                variant.name()
            );
        }
        // a file that is cut leaves an element open, and the empty file has no element at all
        for variant in [Variant::TruncatedHalf, Variant::NulFill, Variant::Empty] {
            let copy = mutate(sample.text.as_bytes(), variant);
            assert!(
                matches!(outcome(|| (sample.named.read)(&copy)), Outcome::Refused(_)),
                "{} / {}",
                sample.name,
                variant.name()
            );
        }
    }
}

#[test]
fn a_copy_that_is_cut_or_padded_is_read_or_refused_and_nothing_panics() {
    for sample in samples() {
        for variant in [
            Variant::TruncatedHalf,
            Variant::Truncated10,
            Variant::NulFill,
            Variant::TrailingGarbage,
        ] {
            let copy = mutate(sample.text.as_bytes(), variant);
            let got = outcome(|| (sample.named.read)(&copy));
            assert!(
                !matches!(got, Outcome::Panic | Outcome::Slow),
                "{} / {}: {}",
                sample.name,
                variant.name(),
                got.shown()
            );
        }
    }
}

#[test]
fn a_byte_order_mark_and_cr_lf_line_ends_change_nothing_of_what_is_read() {
    for variant in [
        Variant::BomUtf8,
        Variant::Crlf,
        Variant::Utf16Le,
        Variant::Utf16Be,
    ] {
        let text = |sample: &str| text_of(&mutate(sample.as_bytes(), variant));
        let said = variant.name();
        // the parts themselves, not only their number: the mark must not stay on the first name of the header, and CR must not stay on the last field of a row
        for sample in [BOARD_POS, CENTROID, JLCPCB_CPL] {
            assert_eq!(
                parse_all(&text(sample), &Profile::default()),
                parse_all(sample, &Profile::default()),
                "{said}"
            );
        }
        for sample in [BOM_EXAMPLE, LCSC_BOM, DISTRIBUTOR_BOM] {
            assert_eq!(
                Bom::parse(&text(sample), MAX_BOM_ROWS).unwrap(),
                Bom::parse(sample, MAX_BOM_ROWS).unwrap(),
                "{said}"
            );
        }
        for sample in [ALTIUM, BOARD_POS, CENTROID] {
            assert_eq!(
                cplconv::read(&text(sample), None).unwrap(),
                cplconv::read(sample, None).unwrap(),
                "{said}"
            );
        }
        assert_eq!(
            feeders::from_csv(&text(FEEDERS_EXAMPLE)).unwrap(),
            feeders::from_csv(FEEDERS_EXAMPLE).unwrap(),
            "{said}"
        );
        assert_eq!(
            MachineConfig::parse(&text(MACHINE_CFG)).unwrap(),
            MachineConfig::parse(MACHINE_CFG).unwrap(),
            "{said}"
        );
    }
}

/// The command line does the same with the ten copies: it succeeds or fails as with the sample for a mark, for CR LF and, for a text, for UTF-16, it refuses what must be refused, and nothing
/// crashes or hangs.
#[test]
fn the_command_line_holds_to_the_same_rules() {
    let mut failed = Vec::new();
    for sample in samples() {
        let base = run_cli_on(sample.cmd, sample.ext, sample.text.as_bytes());
        assert!(
            !matches!(base, Cli::Slow | Cli::Crashed),
            "{}: {base:?}",
            sample.name
        );
        for &variant in &ALL {
            let copy = mutate(sample.text.as_bytes(), variant);
            let got = run_cli_on(sample.cmd, sample.ext, &copy);
            if let Some(why) = judge_cli(sample.cmd, variant, Some(&base), &got) {
                failed.push(format!("{} / {}: {why}", sample.name, variant.name()));
            }
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}

#[test]
fn the_samples_that_the_command_line_is_known_to_read_pass_without_a_refusal() {
    for sample in samples().into_iter().filter(|s| s.cli_ok) {
        assert_eq!(
            run_cli_on(sample.cmd, sample.ext, sample.text.as_bytes()),
            Cli::Ok,
            "{}",
            sample.name
        );
    }
}
