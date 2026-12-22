// =============================================================================
// EH3D-PHOENIX-PNP - tests/reading.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The tables as the programs that write them save them: tabs, the hint line of a spreadsheet, decimal commas, units, a header after a preamble.

use eh3d_phoenix_pnp::parts::{parse, Side};

#[test]
fn a_table_separated_by_tabs_is_read() {
    let text = "Designator\tValue\tPackage\tX\tY\tRotation\tSide\nR1\t10k\t0603\t1.5\t2\t90\ttop\n";
    let parts = parse(text).unwrap();
    assert_eq!(parts.len(), 1);
    assert_eq!((parts[0].x, parts[0].rotation), (1.5, 90.0));
    let feeders = "id\tvalue\tpackage\tx\ty\tcount\nF1\t10k\t0603\t1\t2\t5\n";
    assert_eq!(
        eh3d_phoenix_pnp::feeders::from_csv(feeders).unwrap().len(),
        1
    );
}

#[test]
fn a_comma_inside_a_quoted_name_does_not_choose_the_delimiter() {
    let text = "\"ref\"\t\"val, nominal, tol\"\n";
    assert_eq!(eh3d_phoenix_pnp::parts::detect_delimiter(text), '\t');
}

#[test]
fn the_separator_hint_of_a_spreadsheet_is_not_a_row() {
    let text = "sep=;\r\nref;val;package;x;y;rot;side\r\nR1;10k;0603;1;2;0;top\r\n";
    assert_eq!(parse(text).unwrap()[0].reference, "R1");
    let feeders = "sep=,\nid,value,package,x,y,count\nF1,10k,0603,1,2,5\n";
    assert_eq!(
        eh3d_phoenix_pnp::feeders::from_csv(feeders).unwrap()[0].id,
        "F1"
    );
}

#[test]
fn decimal_commas_are_read_when_the_comma_is_not_the_delimiter() {
    let text = "ref;val;package;x;y;rot;side\nR1;10k;0603;12,5;-3,25mm;90,0;top\n";
    let part = &parse(text).unwrap()[0];
    assert_eq!((part.x, part.y, part.rotation), (12.5, -3.25, 90.0));
    let feeders = "id;value;package;x;y;count\nF1;10k;0603;1,5;2;5\n";
    assert_eq!(
        eh3d_phoenix_pnp::feeders::from_csv(feeders).unwrap()[0].x,
        1.5
    );
    let full = eh3d_phoenix_pnp::feeding::from_csv(feeders).unwrap();
    assert_eq!(full[0].base.x, 1.5);
    let mut catalog = eh3d_phoenix_pnp::catalog::Catalog::new();
    catalog
        .add_packages("package;height_mm\n0603;0,45\n")
        .unwrap();
    assert_eq!(catalog.package("0603").unwrap().height_mm, Some(0.45));
    let slots = "id;x;y;max_width_mm\nS1;1,5;2;8\n";
    assert_eq!(
        eh3d_phoenix_pnp::loadsheet::slots_from_csv(slots).unwrap()[0].x,
        1.5
    );
}

#[test]
fn a_comma_in_a_comma_table_is_not_a_decimal_comma() {
    let text = "ref,val,package,x,y,rot,side\nR1,10k,0603,\"12,5\",1,0,top\n";
    assert!(parse(text).is_err());
}

#[test]
fn an_error_names_the_line_of_the_file_past_blank_lines_and_comments() {
    let text = "// exported\n\nref,val,package,x,y,rot,side\n// a note\nR1,10k,0603,1,2,0,top\n\nR2,10k,0603,oops,2,0,top\n";
    assert!(parse(text).unwrap_err().contains("row 7:"));
    let feeders = "id,value,package,x,y,count\n\n\nF1,10k,0603,1,2,many\n";
    assert!(eh3d_phoenix_pnp::feeders::from_csv(feeders)
        .unwrap_err()
        .contains("row 4:"));
    let full = eh3d_phoenix_pnp::feeding::from_csv(feeders)
        .unwrap_err()
        .to_string();
    assert!(full.contains("row 4:"), "{full}");
    let mut catalog = eh3d_phoenix_pnp::catalog::Catalog::new();
    let e = catalog
        .add_packages("package,height_mm\n\n0603,tall\n")
        .unwrap_err()
        .to_string();
    assert!(e.contains("row 3"), "{e}");
    let e = eh3d_phoenix_pnp::loadsheet::slots_from_csv("id,x,y,max_width_mm\n\nS1,a,2,8\n")
        .unwrap_err()
        .to_string();
    assert!(e.contains("row 3:"), "{e}");
}

#[test]
fn an_angle_with_its_unit_and_a_layer_word_are_read() {
    let text = "ref,val,package,x,y,rot,side\nR1,10k,0603,1,2,90deg,top_layer\nR2,10k,0603,1,3,-90\u{b0},bottom_layer\n";
    let parts = parse(text).unwrap();
    assert_eq!((parts[0].rotation, parts[0].side), (90.0, Side::Top));
    assert_eq!((parts[1].rotation, parts[1].side), (270.0, Side::Bottom));
}

#[test]
fn a_header_with_underscores_is_understood() {
    let text = "Ref_Des,Part_Value,Package,Center_X,Center_Y(mil),Rotation,Side\nR1,10k,0603,1,100,0,top\n";
    let part = &parse(text).unwrap()[0];
    assert_eq!((part.reference.as_str(), part.x), ("R1", 1.0));
    assert!((part.y - 2.54).abs() < 1e-9);
}

#[test]
fn a_header_after_the_preamble_of_a_program_is_found_and_its_unit_used() {
    let text = "Altium Designer Pick and Place Locations\nC:\\boards\\demo.PcbDoc\n\n========\nUnits used: mil\n\n\"Designator\",\"Comment\",\"Layer\",\"Footprint\",\"Center-X\",\"Center-Y\",\"Rotation\"\n\"R1\",\"10k\",\"TopLayer\",\"0603\",\"1000\",\"100\",\"90\"\n\"R2\",\"10k\",\"BottomLayer\",\"0603\",\"bad\",\"100\",\"0\"\n";
    let error = parse(text).unwrap_err();
    assert!(error.contains("row 9:"), "{error}");
    let good = text.replace("\"bad\"", "\"5mm\"");
    let parts = parse(&good).unwrap();
    assert!((parts[0].x - 25.4).abs() < 1e-9 && (parts[0].y - 2.54).abs() < 1e-9);
    assert_eq!(parts[1].x, 5.0);
}

#[test]
fn a_place_of_a_feeder_may_say_its_unit() {
    let text = "id,value,package,x,y,count\nF1,10k,0603,1000mil,1in,5\n";
    let f = &eh3d_phoenix_pnp::feeders::from_csv(text).unwrap()[0];
    assert!((f.x - 25.4).abs() < 1e-9 && (f.y - 25.4).abs() < 1e-9);
    let f = &eh3d_phoenix_pnp::feeding::from_csv(text).unwrap()[0].base;
    assert!((f.x - 25.4).abs() < 1e-9 && (f.y - 25.4).abs() < 1e-9);
    assert!(
        eh3d_phoenix_pnp::feeding::from_csv("id,value,package,x,y,count\nF1,a,b,9999in,0,1\n")
            .is_err()
    );
}

#[test]
fn the_window_tells_the_kind_of_a_table_that_starts_with_the_separator_hint() {
    use eh3d_phoenix_pnp::gui::workspace::{classify, FileKind};
    let text = "sep=;\nid;value;package;x;y;count\nF1;10k;0603;1;2;5\n";
    assert_eq!(classify("feeders.csv", text), Some(FileKind::Feeders));
}
