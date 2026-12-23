// =============================================================================
// EH3D-PHOENIX-PNP - tests/reading.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The tables as the programs that write them save them: tabs, the hint line of a spreadsheet, decimal commas, units, a header after a preamble.

use eh3d_phoenix_pnp::import::{expand_references, import, Format, ImportUnit, RefItem, Settings};
use eh3d_phoenix_pnp::parts::{parse, parse_with, BottomRotation, Profile, Side};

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

#[test]
fn rows_of_empty_cells_below_a_table_are_not_rows() {
    let text = "ref,val,package,x,y,rot,side\nR1,10k,0603,1,2,0,top\n,,,,,,\n,,,,,,\n";
    assert_eq!(parse(text).unwrap().len(), 1);
    let bom = eh3d_phoenix_pnp::bom::Bom::parse("ref;value\nR1;10k\n;\n", 100).unwrap();
    assert_eq!(bom.reference_count(), 1);
    let feeders = "id,value,package,x,y,count\nF1,10k,0603,1,2,5\n,,,,,\n";
    assert_eq!(
        eh3d_phoenix_pnp::feeders::from_csv(feeders).unwrap().len(),
        1
    );
}

#[test]
fn the_importers_take_decimal_commas() {
    let text = "ref;val;package;x;y;rot;side\nR1;10k;0603;12,5;7,25;22,5;top\n";
    let got = import(text, Format::Auto, None, &Settings::default()).unwrap();
    let p = &got.rows[0].part;
    assert_eq!((p.x, p.y, p.rotation), (12.5, 7.25, 22.5));
    let list = "Designator;Mid X;Mid Y;Layer;Rotation\nR1;12,5mm;0,5in;Top;22,5deg\n";
    let p = &eh3d_phoenix_pnp::asmimport::parse(list).unwrap().parts[0];
    assert!((p.x - 12.5).abs() < 1e-9 && (p.y - 12.7).abs() < 1e-9);
    assert_eq!(p.rotation, 22.5);
}

#[test]
fn the_tables_of_measures_take_decimal_commas() {
    let marks = eh3d_phoenix_pnp::fiducial::parse_measured("id;x;y\nF1;1,5;2,25\n").unwrap();
    assert_eq!((marks[0].1, marks[0].2), (1.5, 2.25));
    let local =
        eh3d_phoenix_pnp::fidcheck::parse_local_marks("reference;id;x;y\nU1;a;1,5;2\n").unwrap();
    assert_eq!(local.len(), 1);
    let grid = "x_mm;y_mm;z_mm\n0;0;0,1\n10,5;0;0\n0;10;0\n10,5;10;0\n";
    let grid = eh3d_phoenix_pnp::heightmap::parse(grid).unwrap();
    assert_eq!(grid.z_at(0.0, 0.0), Some(0.1));
    let z = eh3d_phoenix_pnp::nozzlez::parse_readings("nozzle;z_mm\nN45;1,25\n").unwrap();
    assert_eq!(z[0].z_mm, 1.25);
    let kpa = eh3d_phoenix_pnp::vacuumcal::parse("state;kpa\nfree;-5,5\n").unwrap();
    assert_eq!(kpa.free, vec![-5.5]);
    let seen = eh3d_phoenix_pnp::calibrate::parse_camera_points("1,5;2;3;4\n5;6;7;8\n").unwrap();
    assert_eq!((seen.len(), seen[0].px), (2, 1.5));
}

#[test]
fn a_kicad_position_file_follows_the_rule_of_the_bottom_side() {
    let text = "## Unit = mm, Angle = deg.\nR1 10k 0603 1 2 90 bottom\nR2 10k 0603 1 2 90 top\n";
    let profile = Profile {
        bottom_rotation: BottomRotation::HalfTurn,
        ..Profile::default()
    };
    let parts = parse_with(text, &profile).unwrap();
    assert_eq!((parts[0].rotation, parts[1].rotation), (270.0, 90.0));
}

#[test]
fn a_kicad_position_file_keeps_a_quoted_value_whole() {
    let text = "## Unit = mm\nR1 \"10k 1%\" 0603 1 2 90 top\n";
    assert_eq!(parse(text).unwrap()[0].value, "10k 1%");
}

#[test]
fn a_number_may_name_its_unit_in_the_long_form() {
    let text = "ref,val,package,x,y,rot,side\nR1,10k,0603,1inch,100mils,0,top\n";
    let p = &parse(text).unwrap()[0];
    assert!((p.x - 25.4).abs() < 1e-9 && (p.y - 2.54).abs() < 1e-9);
    let text = "ref,val,package,x,y,rot,side\nR1,10k,0603,2 inches,100thou,0,top\n";
    let p = &parse(text).unwrap()[0];
    assert!((p.x - 50.8).abs() < 1e-9 && (p.y - 2.54).abs() < 1e-9);
}

#[test]
fn an_angle_in_another_unit_is_not_read_as_degrees() {
    let list = |turn: &str| format!("Designator,Mid X,Mid Y,Layer,Rotation\nR1,1,2,Top,{turn}\n");
    assert!(eh3d_phoenix_pnp::asmimport::parse(&list("1.5rad")).is_err());
    let ok = eh3d_phoenix_pnp::asmimport::parse(&list("90 degrees")).unwrap();
    assert_eq!(ok.parts[0].rotation, 90.0);
}

#[test]
fn the_copper_layers_name_the_sides() {
    let text = "ref,val,package,x,y,rot,side\nR1,10k,0603,1,2,0,F.Cu\nR2,10k,0603,1,2,0,B.Cu\n";
    let parts = parse(text).unwrap();
    assert_eq!((parts[0].side, parts[1].side), (Side::Top, Side::Bottom));
    let got = import(text, Format::Csv, None, &Settings::default()).unwrap();
    assert_eq!(got.rows[1].part.side, Side::Bottom);
}

#[test]
fn a_range_may_have_blank_space_around_its_dash_or_a_long_dash() {
    for text in ["R1 - R3", "R1- 3", "R1 \u{2013}R3", "R1\u{2014}R3"] {
        let items = expand_references(text).unwrap();
        let RefItem::Range(names) = &items[0] else {
            panic!("{text}: {items:?}");
        };
        assert_eq!((items.len(), names.len()), (1, 3), "{text}");
    }
    assert_eq!(expand_references("FID-A, TP-1 C2").unwrap().len(), 3);
}

#[test]
fn a_value_with_a_decimal_comma_is_the_same_value() {
    use eh3d_phoenix_pnp::bom::normalize_value;
    assert_eq!(normalize_value("4,7k"), normalize_value("4k7"));
    assert_eq!(normalize_value("0,1uF"), normalize_value("100nF"));
    assert_eq!(normalize_value("0,001uF"), normalize_value("1nF"));
    // three digits after a comma are thousands
    assert_ne!(normalize_value("1,000pF"), normalize_value("1pF"));
}

#[test]
fn an_angle_just_under_a_full_turn_is_written_as_0() {
    use eh3d_phoenix_pnp::asmexport::{write, Format as Shape, Sides, Unit};
    let text = "ref,val,package,x,y,rot,side\nR1,10k,0603,1,2,-0.00001,top\n";
    let got = import(text, Format::Csv, None, &Settings::default()).unwrap();
    assert!(got.to_csv().contains(",1,2,0,top,"), "{}", got.to_csv());
    let parts = parse(text).unwrap();
    let list = eh3d_phoenix_pnp::jlcpcb::cpl(&parts, &[], &Default::default());
    assert!(list.contains(",0.00,"), "{list}");
    let table = write(&parts, Shape::Cpl, Unit::Mm, Sides::All);
    assert!(table.contains(",0.00,"), "{table}");
}

#[test]
fn an_eagle_rotation_with_the_spin_letter_is_read() {
    let text = "R1 1 2 SR90 10k 0603\nR2 1 2 SMR180 10k 0603\n";
    let got = import(text, Format::Auto, None, &Settings::default()).unwrap();
    let (a, b) = (&got.rows[0].part, &got.rows[1].part);
    assert_eq!((a.rotation, a.side), (90.0, Side::Top));
    assert_eq!((b.rotation, b.side), (180.0, Side::Bottom));
}

#[test]
fn the_importer_finds_the_header_below_the_lines_of_a_program() {
    let text = "Altium Designer Pick and Place Locations\n========\nUnits used: mil\n\n\"Designator\",\"Comment\",\"Layer\",\"Footprint\",\"Center-X\",\"Center-Y\",\"Rotation\"\n\"R1\",\"10k\",\"TopLayer\",\"0603\",\"1000\",\"100\",\"90\"\n";
    let got = import(text, Format::Auto, None, &Settings::default()).unwrap();
    let row = &got.rows[0];
    assert!((row.part.x - 25.4).abs() < 1e-9 && (row.part.y - 2.54).abs() < 1e-9);
    assert_eq!(row.line, 6);
}

#[test]
fn a_column_named_in_millimetres_stays_in_millimetres() {
    let text =
        "Designator,Comment,Footprint,Center-X(mm),Center-Y(mm),Rotation\nR1,10k,0603,10,20,0\n";
    let settings = Settings {
        unit: ImportUnit::Mil,
        ..Settings::default()
    };
    let got = import(text, Format::Csv, None, &settings).unwrap();
    assert_eq!((got.rows[0].part.x, got.rows[0].part.y), (10.0, 20.0));
}
