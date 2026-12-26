//! P4 sentinel: an `XLOOKUP` formula cell keeps both its formula and
//! its cached value across an open + save. The lookup keys (A11:A13)
//! and the return values (B11:B13) are independent columns, the key
//! (30) hits the third row, and the return value (300) differs from
//! the key; a save that dropped the formula and kept only a constant
//! would pass a value-only check, so the written `<f>` element is
//! asserted too.

use cella_core::{CellRef, Value};

use super::minimal;
use crate::{read_xlsx, write_xlsx};

fn at(a: &str) -> CellRef {
    CellRef::parse(a).unwrap()
}

/// The `<f>` text a written cell carries.
fn written_formula(bytes: &[u8], cell_ref: &str) -> String {
    let mut pkg = crate::package::Package::open(bytes).unwrap();
    let sheet = pkg.read_xml("xl/worksheets/sheet1.xml").unwrap().unwrap();
    let cell = sheet
        .child("sheetData")
        .and_then(|sd| sd.kids("row").flat_map(|r| r.kids("c")).find(|c| c.attr("r") == Some(cell_ref)))
        .unwrap_or_else(|| panic!("cell {cell_ref} in written sheet"));
    cell.child("f").unwrap_or_else(|| panic!("cell {cell_ref} has no <f> in written sheet")).text.clone()
}

#[test]
fn xlookup_formula_and_cache_survive_open_and_save() {
    let body = r#"<sheetData><row r="11"><c r="A11"><v>10</v></c><c r="B11"><v>100</v></c></row><row r="12"><c r="A12"><v>20</v></c><c r="B12"><v>200</v></c></row><row r="13"><c r="A13"><v>30</v></c><c r="B13"><v>300</v></c></row><row r="19"><c r="B19"><f>XLOOKUP(30,A11:A13,B11:B13)</f><v>300</v></c></row></sheetData>"#;
    let bytes = minimal(body, &[], "", "");
    let (wb, _) = read_xlsx(&bytes).unwrap();
    assert_eq!(wb.sheet(0).unwrap().value(at("B19")), Value::Number(300.0), "loaded cache");
    let out = write_xlsx(&wb).unwrap();
    let f = written_formula(&out, "B19");
    assert!(f.contains("XLOOKUP"), "written B19 is still a formula, got <f>{f}</f>");
    assert!(f.contains("A11:A13") && f.contains("B11:B13"), "written ranges preserved, got <f>{f}</f>");
    let (wb2, _) = read_xlsx(&out).unwrap();
    assert_eq!(wb2.sheet(0).unwrap().value(at("B19")), Value::Number(300.0), "saved cache");
}
