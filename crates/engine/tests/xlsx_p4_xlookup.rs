//! P4 sentinel: `XLOOKUP` over sheet cells returns the matched
//! return-array value. The lookup keys live in their own column
//! (A11:A13) and the return values in another (B11:B13); the key
//! (30) hits the third row, whose return value (300) differs from
//! the key, and editing that hit return cell must be reflected
//! after recalculation.

use cella_core::{CellRef, Value};
use cella_engine::Session;
use serde_json::json;

fn setup() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    let set = |s: &mut Session, cell: &str, input: &str| {
        s.execute("cell.set", json!({"cell": cell, "input": input})).unwrap();
    };
    set(&mut s, "A11", "10");
    set(&mut s, "B11", "100");
    set(&mut s, "A12", "20");
    set(&mut s, "B12", "200");
    set(&mut s, "A13", "30");
    set(&mut s, "B13", "300");
    set(&mut s, "B19", "=XLOOKUP(30,A11:A13,B11:B13)");
    s
}

fn value(s: &Session, cell: &str) -> Value {
    s.doc().expect("doc").wb.active().expect("sheet").value(CellRef::parse(cell).expect(cell))
}

#[test]
fn xlookup_over_sheet_cells_returns_the_matched_value() {
    let s = setup();
    // Key 30 hits the third row; the return value there is 300, not the key.
    assert_eq!(value(&s, "B19"), Value::Number(300.0));
}

#[test]
fn xlookup_survives_full_recalc_and_hit_edit() {
    let mut s = setup();
    assert_eq!(value(&s, "B19"), Value::Number(300.0));
    // Edit the hit return cell: the lookup must follow it.
    s.execute("cell.set", json!({"cell": "B13", "input": "333"})).unwrap();
    assert_eq!(value(&s, "B19"), Value::Number(333.0), "after editing the hit return cell");
    s.execute("formulas.calculateNow", json!({})).unwrap();
    assert_eq!(value(&s, "B19"), Value::Number(333.0), "after calculateNow");
    let mut wb2 = (*s.doc().expect("doc").wb).clone();
    cella_calc::recalc::Calc::new().recalc_all(&mut wb2);
    assert_eq!(wb2.active().expect("sheet").value(CellRef::parse("B19").expect("B19")), Value::Number(333.0), "after from-scratch recalc_all");
}
