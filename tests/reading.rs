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
    assert_eq!(eh3d_phoenix_pnp::feeders::from_csv(feeders).unwrap().len(), 1);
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
    assert_eq!(eh3d_phoenix_pnp::feeders::from_csv(feeders).unwrap()[0].id, "F1");
}

#[test]
fn decimal_commas_are_read_when_the_comma_is_not_the_delimiter() {
    let text = "ref;val;package;x;y;rot;side\nR1;10k;0603;12,5;-3,25mm;90,0;top\n";
    let part = &parse(text).unwrap()[0];
    assert_eq!((part.x, part.y, part.rotation), (12.5, -3.25, 90.0));
    let feeders = "id;value;package;x;y;count\nF1;10k;0603;1,5;2;5\n";
    assert_eq!(eh3d_phoenix_pnp::feeders::from_csv(feeders).unwrap()[0].x, 1.5);
    let full = eh3d_phoenix_pnp::feeding::from_csv(feeders).unwrap();
    assert_eq!(full[0].base.x, 1.5);
    let mut catalog = eh3d_phoenix_pnp::catalog::Catalog::new();
    catalog.add_packages("package;height_mm\n0603;0,45\n").unwrap();
    assert_eq!(catalog.package("0603").unwrap().height_mm, Some(0.45));
    let slots = "id;x;y;max_width_mm\nS1;1,5;2;8\n";
    assert_eq!(eh3d_phoenix_pnp::loadsheet::slots_from_csv(slots).unwrap()[0].x, 1.5);
}

#[test]
fn a_comma_in_a_comma_table_is_not_a_decimal_comma() {
    let text = "ref,val,package,x,y,rot,side\nR1,10k,0603,\"12,5\",1,0,top\n";
    assert!(parse(text).is_err());
}
