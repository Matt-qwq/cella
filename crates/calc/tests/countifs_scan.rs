//! Two-pair `COUNTIFS` over two one-column blocks: the scan fast path must answer
//! exactly what the library path answers. Every case runs both spellings — literal
//! criteria (the scan, when its shape allows) and the same criteria held in cells
//! (never literals, so the library path) — and both against a hand-counted want.

use cella_calc::evaluate;
use cella_core::{CellError, CellRef, Value};
use cella_model::{Cell, Formula, Workbook};

fn num(v: f64) -> Value {
    Value::number(v)
}

fn txt(s: &str) -> Value {
    Value::text(s)
}

fn err(s: &str) -> Value {
    Value::Error(CellError::parse(s).expect("error literal"))
}

fn sheet(a: &[Option<Value>], b: &[Option<Value>]) -> Workbook {
    let mut wb = Workbook::new();
    let sh = wb.sheet_mut(0).expect("first sheet");
    for (i, v) in a.iter().enumerate() {
        if let Some(v) = v {
            sh.cells.set(CellRef::new(i as u32, 0), Cell::value(v.clone()));
        }
    }
    for (i, v) in b.iter().enumerate() {
        if let Some(v) = v {
            sh.cells.set(CellRef::new(i as u32, 1), Cell::value(v.clone()));
        }
    }
    wb
}

fn set(wb: &mut Workbook, at: &str, v: Value) {
    let at = CellRef::parse(at).expect("cell address");
    if let Some(sh) = wb.sheet_mut(0) {
        sh.cells.set(at, Cell::value(v));
    }
}

fn set_formula(wb: &mut Workbook, at: &str, f: &str) {
    let at = CellRef::parse(at).expect("cell address");
    if let Some(sh) = wb.sheet_mut(0) {
        sh.cells.set(at, Cell::formula(Formula::new(f)));
    }
}

/// Runs the recalculation pass over freshly written formula cells so their values
/// are stored: `evaluate` reads stored values, it does not drive the graph.
fn settle(wb: &mut Workbook, cells: &[&str]) {
    let keys: Vec<(usize, CellRef)> = cells.iter().map(|a| (0, CellRef::parse(a).expect("cell address"))).collect();
    cella_calc::Calc::new().cells_changed(wb, &keys);
}

fn ev(wb: &Workbook, formula: &str) -> Value {
    evaluate(wb, 0, CellRef::new(0, 25), formula)
}

/// Literal criteria want `want`; the same criteria in D1/E1 (the library path)
/// must agree.
fn assert_both(wb: &mut Workbook, a: &str, b: &str, crit_a: &str, crit_b: &str, want: f64) {
    let lit = ev(wb, &format!("=COUNTIFS({a},\"{crit_a}\",{b},\"{crit_b}\")"));
    assert_eq!(lit, Value::number(want), "literal {a} {crit_a} {b} {crit_b}");
    set(wb, "D1", txt(crit_a));
    set(wb, "E1", txt(crit_b));
    let refr = ev(wb, &format!("=COUNTIFS({a},$D$1,{b},$E$1)"));
    assert_eq!(refr, Value::number(want), "cell criteria {a} {crit_a} {b} {crit_b}");
}

#[test]
fn sparse_holes_and_text_numbers() {
    // Rows 1 and 7 match. Row 8's text "7" is not > 0; rows 3 and 6 are holes.
    let mut wb = sheet(
        &[Some(num(2.0)), Some(num(-1.0)), None, Some(num(3.0)), Some(num(0.0)), None, Some(num(5.0)), Some(txt("7"))],
        &[Some(txt("ok")), Some(txt("ok")), Some(txt("ok")), Some(txt("no")), Some(txt("ok")), None, Some(txt("ok")), Some(txt("ok"))],
    );
    assert_both(&mut wb, "A1:A8", "B1:B8", ">0", "ok", 2.0);
    assert_both(&mut wb, "A:A", "B:B", ">0", "ok", 2.0);
}

#[test]
fn criteria_matching_blanks() {
    let mut wb = sheet(&[None, Some(num(1.0)), None, Some(txt("x"))], &[Some(txt("ok")), None, None, Some(txt("ok"))]);
    assert_both(&mut wb, "A1:A4", "B1:B4", "", "ok", 1.0); // row 1
    assert_both(&mut wb, "A1:A4", "B1:B4", "", "", 1.0); // row 3
    assert_both(&mut wb, "A1:A4", "B1:B4", "<>", "ok", 1.0); // row 4
}

#[test]
fn error_cells() {
    let mut wb = sheet(&[Some(err("#N/A")), Some(num(5.0)), Some(err("#DIV/0!"))], &[Some(txt("ok")), Some(txt("ok")), Some(txt("ok"))]);
    assert_both(&mut wb, "A1:A3", "B1:B3", "#N/A", "ok", 1.0);
    // An error the criterion does not name is neither counted nor propagated.
    assert_both(&mut wb, "A1:A3", "B1:B3", ">0", "ok", 1.0);
}

#[test]
fn same_column_twice() {
    let mut wb = sheet(&[Some(num(1.0)), Some(num(5.0)), Some(num(10.0)), None, Some(num(-2.0))], &[]);
    assert_both(&mut wb, "A1:A5", "A1:A5", ">0", "<6", 2.0);
    assert_both(&mut wb, "A1:A5", "A1:A5", ">0", ">0", 3.0);
}

#[test]
fn formula_cells_still_answer() {
    // A formula in either column sends the scan back to the library path.
    let mut wb = sheet(&[Some(num(1.0)), Some(num(2.0)), Some(num(3.0))], &[Some(txt("ok")), None, Some(txt("no"))]);
    set_formula(&mut wb, "B2", "=\"ok\"");
    settle(&mut wb, &["B2"]);
    assert_both(&mut wb, "A1:A3", "B1:B3", ">0", "ok", 2.0);

    let mut wb = sheet(&[Some(num(1.0)), None, Some(num(3.0))], &[Some(txt("ok")), Some(txt("ok")), Some(txt("no"))]);
    set_formula(&mut wb, "A2", "=1+1");
    settle(&mut wb, &["A2"]);
    assert_both(&mut wb, "A1:A3", "B1:B3", ">0", "ok", 2.0);
}

#[test]
fn different_ranges_fall_back() {
    let mut wb = sheet(
        &[Some(num(1.0)), Some(num(2.0)), Some(num(3.0)), Some(num(4.0))],
        &[Some(txt("ok")), Some(txt("ok")), Some(txt("ok")), Some(txt("ok"))],
    );
    // Mismatched heights: whatever the library answers, the scan must not differ.
    let lit = ev(&wb, "=COUNTIFS(A1:A4,\">0\",B1:B3,\"ok\")");
    set(&mut wb, "D1", txt(">0"));
    set(&mut wb, "E1", txt("ok"));
    let refr = ev(&wb, "=COUNTIFS(A1:A4,$D$1,B1:B3,$E$1)");
    assert_eq!(lit, refr);
    assert!(matches!(lit, Value::Error(_)), "mismatched heights: {lit:?}");
    // Same height, shifted start: also the library's question, answered alike.
    let lit = ev(&wb, "=COUNTIFS(A1:A3,\">0\",B2:B4,\"ok\")");
    let refr = ev(&wb, "=COUNTIFS(A1:A3,$D$1,B2:B4,$E$1)");
    assert_eq!(lit, refr);
}

#[test]
fn text_is_case_insensitive_and_wildcards_work() {
    let mut wb = sheet(
        &[Some(num(1.0)), Some(num(1.0)), Some(num(1.0)), Some(num(1.0))],
        &[Some(txt("OK")), Some(txt("Ok")), Some(txt("nope")), Some(txt("ok"))],
    );
    assert_both(&mut wb, "A1:A4", "B1:B4", ">0", "ok", 3.0);
    assert_both(&mut wb, "A1:A4", "B1:B4", ">0", "o*", 3.0);
}

#[test]
fn whole_column_over_a_deep_sparse_sheet() {
    let mut wb = Workbook::new();
    set(&mut wb, "A1", num(1.0));
    set(&mut wb, "B1", txt("ok"));
    set(&mut wb, "A2", num(1.0));
    set(&mut wb, "B2", txt("no"));
    set(&mut wb, "A5000", num(1.0));
    set(&mut wb, "B5000", txt("ok"));
    assert_both(&mut wb, "A1:A5000", "B1:B5000", ">0", "ok", 2.0);
    assert_both(&mut wb, "A:A", "B:B", ">0", "ok", 2.0);
}

#[test]
fn long_criteria_truncate_like_countifs() {
    let mut wb = sheet(&[Some(num(1.0)), Some(num(-1.0))], &[Some(txt("ok")), Some(txt("ok"))]);
    let long = format!(">{}", "0".repeat(300));
    assert_both(&mut wb, "A1:A2", "B1:B2", &long, "ok", 1.0);
}

#[test]
fn criteria_from_formula_cells_fall_back() {
    let mut wb = sheet(&[Some(num(1.0)), Some(num(-1.0)), Some(num(2.0))], &[Some(txt("ok")), Some(txt("ok")), Some(txt("no"))]);
    set_formula(&mut wb, "D1", "=\">0\"");
    set_formula(&mut wb, "E1", "=\"ok\"");
    settle(&mut wb, &["D1", "E1"]);
    assert_eq!(ev(&wb, "=COUNTIFS(A1:A3,$D$1,B1:B3,$E$1)"), Value::number(1.0));
    assert_eq!(ev(&wb, "=COUNTIFS(A1:A3,\">0\",B1:B3,\"ok\")"), Value::number(1.0));
}

#[test]
fn dynamic_ranges_fall_back() {
    // Ranges that are not plain static references never reach the scan: its probe
    // would evaluate them and the library path would evaluate them again. The
    // library answers instead, with its usual single evaluation.
    let mut wb = sheet(
        &[Some(num(1.0)), Some(num(-1.0)), Some(num(2.0)), Some(num(3.0))],
        &[Some(txt("ok")), Some(txt("ok")), Some(txt("no")), Some(txt("ok"))],
    );
    set(&mut wb, "D1", txt("A1:A4"));
    // Rows 1 and 4 match, whichever spelling names the ranges.
    assert_eq!(ev(&wb, "=COUNTIFS(OFFSET($A$1,0,0,4,1),\">0\",B1:B4,\"ok\")"), Value::number(2.0));
    assert_eq!(ev(&wb, "=COUNTIFS(INDIRECT($D$1),\">0\",B1:B4,\"ok\")"), Value::number(2.0));
    assert_eq!(ev(&wb, "=COUNTIFS(A1:A4,\">0\",OFFSET($B$1,0,0,4,1),\"ok\")"), Value::number(2.0));
}

#[test]
fn whole_column_blanks_trim_to_the_used_range() {
    // The library path reads a whole column through the used range only: with
    // three used rows the double-blank count is the one hole, not a million.
    let mut wb = sheet(&[Some(num(1.0)), None, Some(num(2.0))], &[Some(txt("ok")), None, Some(txt("ok"))]);
    assert_both(&mut wb, "A:A", "B:B", "", "", 1.0);
    // One used row trims to height one: the library answers, the scan declines.
    let mut wb = sheet(&[Some(num(1.0))], &[Some(txt("ok"))]);
    assert_both(&mut wb, "A:A", "B:B", "", "", 0.0);
}
