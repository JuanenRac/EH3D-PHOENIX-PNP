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
