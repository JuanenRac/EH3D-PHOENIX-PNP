// =============================================================================
// EH3D-PHOENIX-PNP - tests/paste.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// EH3D-PHOENIX-PNP - the reading and the handling of a paste layer.
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D). GPL-3.0-or-later.

use eh3d_phoenix_pnp::gerberpaste::{parse, parse_with, Form, GerberPaste, Options};
use eh3d_phoenix_pnp::parts::{Part, Side};
use eh3d_phoenix_pnp::pasteplan::{self, Placement};
use std::process::Command;

const HEAD: &str = "%FSLAX46Y46*%\n%MOMM*%\n";

fn read(body: &str) -> GerberPaste {
    parse(&format!("{HEAD}{body}M02*\n"), 0.12).unwrap()
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.01
}

#[test]
fn a_step_and_repeat_block_is_made_as_many_times_as_it_says() {
    let g = read("%ADD10R,1X0.5*%\nD10*\n%SRX3Y2I10J5*%\nX1000000Y1000000D03*\n%SR*%\n");
    assert_eq!(g.apertures.len(), 6);
    let last = g
        .apertures
        .iter()
        .find(|a| close(a.x, 21.0) && close(a.y, 6.0));
    assert!(last.is_some(), "{:?}", g.apertures);
    let e = parse(&format!("{HEAD}%SRX0Y2I1J1*%\n"), 0.12).unwrap_err();
    assert!(e.to_string().contains("repeats"), "{e}");
}

#[test]
fn a_clear_flash_a_drawn_line_and_a_repeated_opening_are_left_out_and_counted() {
    let g = read(
        "%ADD10C,0.5*%\nD10*\nX0Y0D03*\nX0Y0D03*\nX1000000Y0D01*\n%LPC*%\nX2000000Y0D03*\n%LPD*%\n",
    );
    assert_eq!(g.apertures.len(), 1);
    assert_eq!((g.repeated, g.drawn, g.cleared), (1, 1, 1));
}

#[test]
fn the_rounded_and_the_turned_rectangles_of_kicad_are_read() {
    let macros = "%AMRoundRect*\n0 rounded*\n4,1,4,$2,$3,$4,$5,$6,$7,$8,$9,$2,$3,0*%\n%AMRotRect*\n21,1,$1,$2,0,0,$3*%\n";
    let g = read(&format!(
        "{macros}%ADD10RoundRect,0.25X-0.25X-0.5X0.25X-0.5X0.25X0.5X-0.25X0.5X0*%\n%ADD11RotRect,2X1X90*%\nD10*\nX0Y0D03*\nD11*\nX5000000Y0D03*\n"
    ));
    assert_eq!((g.apertures.len(), g.skipped), (2, 0));
    assert!(
        close(g.apertures[0].w, 1.0) && close(g.apertures[0].h, 1.5),
        "{:?}",
        g.apertures[0]
    );
    assert_eq!(g.shapes[0].form, Form::RoundRect);
    // the core 0.5 x 1.0, its sides grown by 0.25 and a circle at the corners
    let area = 0.5 + 3.0 * 0.25 + std::f64::consts::PI / 16.0;
    assert!(
        close(g.shapes[0].area_mm2, area),
        "{}",
        g.shapes[0].area_mm2
    );
    assert!(close(g.apertures[1].w, 1.0) && close(g.apertures[1].h, 2.0));
}

#[test]
fn a_region_is_an_opening_with_its_box_and_area_and_its_arcs_are_followed() {
    let g = read("G36*\nX0Y0D02*\nG01*\nX2000000D01*\nY1000000D01*\nX0D01*\nY0D01*\nG37*\n");
    assert_eq!(g.apertures.len(), 1);
    let a = &g.apertures[0];
    assert_eq!((a.kind, g.shapes[0].form), ("region", Form::Region));
    assert!(close(a.x, 1.0) && close(a.y, 0.5) && close(a.w, 2.0) && close(a.h, 1.0));
    assert!(close(g.shapes[0].area_mm2, 2.0));
    // a whole circle of radius 1 drawn as one arc
    let g = read("G75*\nG36*\nX1000000Y0D02*\nG03*\nX1000000Y0I-1000000J0D01*\nG37*\n");
    assert!(
        close(g.apertures[0].w, 2.0) && close(g.apertures[0].h, 2.0),
        "{:?}",
        g.apertures
    );
    assert!(close(g.shapes[0].area_mm2, std::f64::consts::PI));
    let e = parse(&format!("{HEAD}G36*\nX0Y0D02*\nX1D01*\n"), 0.12).unwrap_err();
    assert!(e.to_string().contains("G37"), "{e}");
}

#[test]
fn the_turn_and_the_scale_of_an_aperture_are_applied() {
    let g = read("%ADD10R,2X1*%\nD10*\n%LR90*%\nX0Y0D03*\n%LR0*%\n%LS0.5*%\nX5000000Y0D03*\n");
    assert!(close(g.apertures[0].w, 1.0) && close(g.apertures[0].h, 2.0));
    assert!(close(g.apertures[1].w, 1.0) && close(g.apertures[1].h, 0.5));
}

#[test]
fn what_would_move_the_openings_is_refused() {
    for body in [
        "G91*\n",
        "%IPNEG*%\n",
        "%OFA1B0*%\n",
        "%SFA2B1*%\n",
        "%MIA1B0*%\n",
        "%ABD12*%\n",
    ] {
        assert!(parse(&format!("{HEAD}{body}"), 0.12).is_err(), "{body}");
    }
    assert!(parse(&format!("{HEAD}%OFA0B0*%\n%SFA1B1*%\n%IPPOS*%\n"), 0.12).is_ok());
}

#[test]
fn the_component_and_the_pin_name_the_openings_and_the_function_is_read() {
    let g = read("G04 #@! TF.FileFunction,Paste,Top*\n%ADD10C,0.5*%\nD10*\n%TO.P,R1,1*%\nX0Y0D03*\n%TO.P,R1,2*%\nX1000000Y0D03*\n%TD*%\nX2000000Y0D03*\nG04 #@! TO.C,U1*\nX3000000Y0D03*\nX4000000Y0D03*\n");
    assert_eq!(g.function, "Paste,Top");
    let ids: Vec<&str> = g.apertures.iter().map(|a| a.id.as_str()).collect();
    assert_eq!(ids, ["R1.1", "R1.2", "paste3", "U1", "U1#2"]);
    let part = |r: &str| Part {
        reference: r.into(),
        value: String::new(),
        package: String::new(),
        x: 0.0,
        y: 0.0,
        rotation: 0.0,
        side: Side::Top,
    };
    let m = pasteplan::compare(&g, &[part("r1"), part("C1")]).unwrap();
    assert_eq!(
        (m.without_paste, m.not_in_table),
        (vec!["C1".to_string()], vec!["U1".to_string()])
    );
    assert!(pasteplan::compare(&read("%ADD10C,1*%\nD10*\nX0Y0D03*\n"), &[part("R1")]).is_none());
}

#[test]
fn the_openings_are_mirrored_moved_and_ordered_by_the_nearest() {
    let mut g = read("%ADD10C,0.5*%\nD10*\nX9000000Y0D03*\nX1000000Y0D03*\nX5000000Y0D03*\n");
    assert!(close(pasteplan::path_mm(&g), 21.0));
    assert!(pasteplan::order_nearest(&mut g));
    assert!(close(pasteplan::path_mm(&g), 9.0));
    let to = Placement {
        mirror: true,
        offset: pasteplan::parse_offset("10, 2").unwrap(),
    };
    pasteplan::place(&mut g, &to);
    assert!(close(g.apertures[0].x, 9.0) && close(g.apertures[0].y, 2.0));
    assert!(pasteplan::parse_offset("1").is_none() && pasteplan::parse_offset("1,9999").is_none());
}

#[test]
fn the_areas_the_volume_the_thin_openings_and_the_picture_are_told() {
    let g = read("%ADD10C,1*%\n%ADD11R,0.2X0.2*%\nD10*\nX0Y0D03*\nD11*\nX3000000Y0D03*\n");
    let s = pasteplan::stats(&g, 0.12, 0.66);
    assert_eq!(s.forms, [1, 1, 0, 0, 0, 0, 0]);
    assert!(close(s.area_mm2, std::f64::consts::PI / 4.0 + 0.04));
    assert!(close(s.volume_mm3, s.area_mm2 * 0.12));
    assert_eq!(s.thin.len(), 1);
    let picture = pasteplan::svg(&g);
    assert!(picture.starts_with("<svg") && picture.matches("<polygon").count() == 2);
}

#[test]
fn the_command_compares_with_the_parts_and_takes_the_true_area_for_the_pulses() {
    let dir = std::env::temp_dir().join(format!("eh3d-pnp-paste-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = |n: &str, t: &str| {
        let p = dir.join(n);
        std::fs::write(&p, t).unwrap();
        p.to_str().unwrap().to_string()
    };
    let layer = file(
        "top.gbr",
        &format!("{HEAD}%ADD10C,1*%\nD10*\n%TO.C,R1*%\nX0Y0D03*\nM02*\n"),
    );
    let same = file(
        "same.csv",
        "ref,value,package,x,y,rotation,side\nR1,1k,0603,0,0,0,top\n",
    );
    let other = file(
        "other.csv",
        "ref,value,package,x,y,rotation,side\nC1,1u,0603,0,0,0,top\n",
    );
    let cfg = file(
        "on.cfg",
        "paste_dispenser = yes\npaste_dispenser_time_ms = 100\npaste_dispenser_ms_per_mm2 = 100\n",
    );
    let svg = dir.join("out.svg").to_str().unwrap().to_string();
    let run = |args: &[&str]| {
        let o = Command::new(env!("CARGO_BIN_EXE_phoenix-pnp"))
            .args(args)
            .output()
            .unwrap();
        let said = format!(
            "{}{}",
            String::from_utf8_lossy(&o.stdout),
            String::from_utf8_lossy(&o.stderr)
        );
        (o.status.code().unwrap_or(-1), said)
    };
    let (code, said) = run(&[
        "gerber-paste",
        &layer,
        "--parts",
        &same,
        "--config",
        &cfg,
        "--svg",
        &svg,
    ]);
    assert_eq!(code, 0, "{said}");
    // 100 ms and 100 ms per mm2 of a circle of 1 mm
    assert!(said.contains("179 ms"), "{said}");
    assert!(std::fs::read_to_string(&svg).unwrap().contains("<polygon"));
    assert_eq!(run(&["gerber-paste", &layer, "--parts", &other]).0, 1);
    assert_eq!(run(&["gerber-paste", &layer, "--order", "best"]).0, 2);
    assert_eq!(run(&["gerber-paste", &layer, "--offset", "1"]).0, 2);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_panel_of_the_window_reads_the_layer_it_names_for_its_picture() {
    use eh3d_phoenix_pnp::gui::app::AppState;
    use eh3d_phoenix_pnp::gui::settings::UiSettings;
    let file = std::env::temp_dir().join(format!("eh3d-pnp-picture-{}.gbr", std::process::id()));
    std::fs::write(
        &file,
        format!("{HEAD}%ADD10C,1*%\nD10*\nX1000000Y0D03*\nM02*\n"),
    )
    .unwrap();
    let mut s = AppState::new(UiSettings::default());
    let args = format!("\"{}\" --mirror --offset 5,0 --out x.csv", file.display());
    assert!(s.load_paste_layer(&args));
    assert!(close(s.paste_layer.as_ref().unwrap().apertures[0].x, 4.0));
    assert!(!s.load_paste_layer("no-such-file.gbr"));
    assert!(s.paste_layer.is_none());
    let _ = std::fs::remove_file(&file);
}

#[test]
fn a_polygon_aperture_is_an_opening_and_one_with_a_hole_is_left_out() {
    let g = read("%ADD10P,2X4*%\n%ADD11P,2X4X45*%\n%ADD12P,2X6X0X0.5*%\nD10*\nX0Y0D03*\nD11*\nX5000000Y0D03*\nD12*\nX9000000Y0D03*\n");
    assert_eq!((g.apertures.len(), g.skipped), (2, 1));
    assert_eq!(g.shapes[0].form, Form::Polygon);
    // a square on its corner: the diameter is the diagonal; turned by 45 degrees it lies flat
    assert!(close(g.apertures[0].w, 2.0) && close(g.shapes[0].area_mm2, 2.0));
    assert!(close(g.apertures[1].w, std::f64::consts::SQRT_2));
    assert!(parse(&format!("{HEAD}%ADD10P,2X2*%\n"), 0.12).is_err());
}

#[test]
fn a_macro_of_one_solid_shape_is_read_with_its_variables() {
    let macros = "%AMOUT*\n0 a comment*\n$3=$1x2*\n4,1,4,\n0,0,\n$3,0,\n$3,$2,\n0,$2,\n0,0,0*%\n%AMLINE*\n20,1,$1,0,0,2,0,90*%\n%AMDOT*\n1,1,$1,(1+2)/3,0*%\n%AMHEX*\n5,1,6,0,0,2,0*%\n%AMTWO*\n1,1,1,0,0*\n1,1,1,2,0*%\n%AMOFF*\n1,0,1,0,0*%\n";
    let g = read(&format!(
        "{macros}%ADD10OUT,1X0.5*%\n%ADD11LINE,0.4*%\n%ADD12DOT,0.6*%\n%ADD13HEX*%\n%ADD14TWO*%\n%ADD15OFF*%\nD10*\nX0Y0D03*\nD11*\nX10000000Y0D03*\nD12*\nX20000000Y0D03*\nD13*\nX30000000Y0D03*\nD14*\nX40000000Y0D03*\nD15*\nX50000000Y0D03*\n"
    ));
    assert_eq!((g.apertures.len(), g.skipped), (4, 2), "{:?}", g.apertures);
    let a = &g.apertures;
    assert!(close(a[0].w, 2.0) && close(a[0].h, 0.5) && close(a[0].x, 1.0));
    // the line from (0,0) to (2,0) is turned by 90 degrees about the origin of the macro
    assert!(close(a[1].w, 0.4) && close(a[1].h, 2.0) && close(a[1].y, 1.0));
    assert!(close(a[2].w, 0.6) && close(a[2].x, 21.0));
    assert!(close(g.shapes[3].area_mm2, 3.0 * 3.0f64.sqrt() / 2.0));
}

#[test]
fn an_expression_of_a_macro_that_cannot_be_worked_out_leaves_the_flash_out() {
    let deep = "(".repeat(100);
    for expr in ["1/0", "1+", "abc", deep.as_str()] {
        let g = read(&format!(
            "%AMBAD*\n1,1,{expr},0,0*%\n%ADD10BAD*%\nD10*\nX0Y0D03*\n"
        ));
        assert_eq!((g.apertures.len(), g.skipped), (0, 1), "{expr}");
    }
}

#[test]
fn drawn_lines_are_openings_only_when_they_are_asked_for() {
    let body = format!("{HEAD}%ADD10C,0.5*%\n%ADD11R,1X1*%\nD10*\nX0Y0D02*\nX2000000Y0D01*\nD11*\nX4000000Y0D01*\nM02*\n");
    let plain = parse(&body, 0.12).unwrap();
    assert_eq!((plain.apertures.len(), plain.drawn), (0, 2));
    let g = parse_with(&body, 0.12, Options { strokes: true }).unwrap();
    // only the line of the round aperture
    assert_eq!((g.apertures.len(), g.drawn), (1, 1));
    assert_eq!(g.shapes[0].form, Form::Stroke);
    let a = &g.apertures[0];
    assert!(close(a.x, 1.0) && close(a.w, 2.5) && close(a.h, 0.5));
    assert!(close(
        g.shapes[0].area_mm2,
        1.0 + std::f64::consts::PI / 16.0
    ));
}

#[test]
fn the_arcs_of_a_single_quadrant_region_find_their_centre() {
    // a quarter of a disc of radius 1 around the origin, drawn anticlockwise from (1,0) to (0,1) with offsets that have no sign
    let g = read("G74*\nG36*\nX0Y0D02*\nG01*\nX1000000Y0D01*\nG03*\nX0Y1000000I1000000J0D01*\nG01*\nX0Y0D01*\nG37*\n");
    assert!(
        (g.shapes[0].area_mm2 - std::f64::consts::PI / 4.0).abs() < 0.01,
        "{}",
        g.shapes[0].area_mm2
    );
    let e = parse(
        &format!("{HEAD}G74*\nG36*\nX0Y0D02*\nG03*\nX5000000Y0I1000000J0D01*\nG37*\n"),
        0.12,
    )
    .unwrap_err();
    assert!(e.to_string().contains("centre"), "{e}");
}
