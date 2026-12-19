// =============================================================================
// EH3D-PHOENIX-PNP - tests/reelimage.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The code of a reel or of a board read from a made-up picture, as the simulated camera would see it: the codes are drawn here, placed on a larger picture with noise and read back.
//! No picture of a real label or board is read.
#![cfg(feature = "reel-image")]

use eh3d_phoenix_pnp::error::Lang;
use eh3d_phoenix_pnp::reelcode;
use eh3d_phoenix_pnp::reelimage::{self, Grey, ImageFault};
use rxing::{BarcodeFormat, MultiFormatWriter, Writer};
use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_phoenix-pnp");
const LABEL: &str = "[)>\u{1e}06\u{1d}1PRC0603-10K\u{1d}Q5000\u{1d}1TLOT42\u{1e}\u{4}";

/// A code drawn in the middle of a picture of `w` by `h`, `scale` pixels for each module, on grey paper with a little noise from a fixed seed.
fn picture(format: BarcodeFormat, text: &str, w: u32, h: u32, scale: u32) -> Grey {
    let matrix = MultiFormatWriter
        .encode(text, &format, 0, 0)
        .expect("the code is drawn");
    let (mw, mh) = (matrix.getWidth(), matrix.getHeight());
    let bars = if mh < 8 { 60 } else { mh * scale };
    let (left, top) = ((w - mw * scale) / 2, (h - bars) / 2);
    let mut seed = 0x9E37_79B9_u32;
    let mut pixels = Vec::with_capacity((w * h) as usize);
    for y in 0..h {
        for x in 0..w {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = (seed >> 28) as u8;
            let inside = x >= left && x < left + mw * scale && y >= top && y < top + bars;
            let dark = inside && {
                let mx = (x - left) / scale;
                let my = if mh < 8 { 0 } else { (y - top) / scale };
                matrix.get(mx, my)
            };
            pixels.push(if dark { 30 + noise } else { 220 + noise });
        }
    }
    Grey {
        width: w,
        height: h,
        pixels,
    }
}

fn pgm(g: &Grey) -> Vec<u8> {
    let mut out = format!("P5\n# made up\n{} {}\n255\n", g.width, g.height).into_bytes();
    out.extend_from_slice(&g.pixels);
    out
}

fn png_of(g: &Grey) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut e = png::Encoder::new(&mut out, g.width, g.height);
        e.set_color(png::ColorType::Grayscale);
        e.set_depth(png::BitDepth::Eight);
        e.write_header()
            .unwrap()
            .write_image_data(&g.pixels)
            .unwrap();
    }
    out
}

#[test]
fn a_label_in_a_made_up_picture_is_read_and_cut_into_its_fields() {
    for (format, scale) in [(BarcodeFormat::DATA_MATRIX, 6), (BarcodeFormat::QR_CODE, 6)] {
        let g = picture(format, LABEL, 400, 360, scale);
        for bytes in [pgm(&g), png_of(&g)] {
            let text = reelimage::read(&bytes).unwrap_or_else(|e| panic!("{format:?}: {e:?}"));
            let code =
                reelcode::parse(&text).unwrap_or_else(|e| panic!("{format:?}: {e} {text:?}"));
            assert_eq!(code.maker_part.as_deref(), Some("RC0603-10K"), "{text:?}");
            assert_eq!(code.quantity, Some(5000));
            assert_eq!(code.lot.as_deref(), Some("LOT42"));
        }
    }
}

#[test]
fn a_mark_on_a_board_and_a_bar_code_are_read() {
    let board = picture(BarcodeFormat::DATA_MATRIX, "BOARD-000123", 320, 240, 5);
    assert_eq!(reelimage::decode(&board).unwrap(), "BOARD-000123");
    let bars = picture(BarcodeFormat::CODE_128, "RC0603-10K", 640, 200, 3);
    assert_eq!(reelimage::decode(&bars).unwrap(), "RC0603-10K");
}

#[test]
fn a_picture_with_no_code_and_a_file_that_is_no_picture_are_refused_in_the_eight_languages() {
    let blank = Grey {
        width: 100,
        height: 80,
        pixels: vec![200; 8000],
    };
    assert_eq!(reelimage::decode(&blank), Err(ImageFault::NoCode));
    for broken in [
        &b"P5\n10 10\n255\n123"[..],
        b"P5\n100000 100000\n255\n",
        b"P5\n10",
        b"P5\n2 2\n65535\n12345678",
        b"\x89PNG\r\n\x1a\ncut",
        b"nothing",
    ] {
        assert!(reelimage::read(broken).is_err(), "{broken:?}");
    }
    for lang in Lang::ALL {
        for fault in [
            ImageFault::NoCode,
            ImageFault::Size,
            ImageFault::NotAPicture("x".into()),
        ] {
            assert!(!fault.localized(lang).contains('{'));
        }
    }
}

#[test]
fn reel_code_takes_a_picture_and_ends_with_1_when_it_has_no_code_or_names_another_part() {
    let dir = std::env::temp_dir().join(format!("eh3d-reelimage-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let good = dir.join("label.pgm");
    let blank = dir.join("blank.png");
    std::fs::write(
        &good,
        pgm(&picture(BarcodeFormat::DATA_MATRIX, LABEL, 400, 360, 6)),
    )
    .unwrap();
    std::fs::write(
        &blank,
        png_of(&Grey {
            width: 40,
            height: 40,
            pixels: vec![255; 1600],
        }),
    )
    .unwrap();
    let run = |args: &[&str]| {
        let out = Command::new(BIN).args(args).output().unwrap();
        (
            out.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&out.stdout).into_owned(),
        )
    };
    let (code, said) = run(&[
        "reel-code",
        good.to_str().unwrap(),
        "--expect",
        "rc0603-10k",
    ]);
    assert_eq!(code, 0, "{said}");
    assert!(said.contains("maker_part,RC0603-10K"), "{said}");
    assert!(said.contains("quantity,5000"), "{said}");
    assert_eq!(
        run(&["reel-code", good.to_str().unwrap(), "--expect", "other"]).0,
        1
    );
    assert_eq!(run(&["reel-code", blank.to_str().unwrap()]).0, 1);
    let _ = std::fs::remove_dir_all(&dir);
}
