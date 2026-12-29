//! Multi-sheet structural matrix (task-20): cross-sheet references on 「汇总」
//! must follow structural edits on the referenced sheet 「数据」, or break in a
//! defined way. Every case runs on a fresh fixture, then a full recalculation
//! (`formulas.calculateNow`) and both the recalculated value and the formula
//! text are checked against hand-computed expectations.
//!
//! Fixture (built in code, synthetic values only):
//!
//! - 「数据」A1:B6 — A = 10,20,30,40,50,60 (sum 210); B = 100,200,300,400,500,600.
//! - 「汇总」A1 `=数据!A1` (=10), A2 `=SUM(数据!A1:A6)` (=210),
//!   A3 `=XLOOKUP(30,数据!A1:A6,数据!B1:B6)` (=300: key 30 sits in row 3).
//! - 「别的」 ordinary data, unreferenced (deletion control / paste target).
//!
//! Insert/delete boundary semantics follow `cella_formula::adjust`: inserting
//! at a span's first line shifts the span, inserting strictly inside expands
//! it, inserting below leaves it; deleting a line inside shrinks the span and
//! deleting the whole span turns the reference into `#REF!`.
//!
//! `sheet.moveRows` does not exist (only `sheet.moveColumns` is registered in
//! `cmd/sheet.rs`), so the row-move slot is covered by sort (below), which
//! moves whole rows of 「数据」.

use cella_core::{CellError, CellRef, Value};
use cella_engine::Session;
use serde_json::{Value as Json, json};

fn run(s: &mut Session, id: &str, params: Json) {
    s.execute(id, params).unwrap_or_else(|e| panic!("{id} failed: {e}"));
}

fn recalc(s: &mut Session) {
    run(s, "formulas.calculateNow", json!({}));
}

fn activate(s: &mut Session, sheet: &str) {
    run(s, "sheet.activate", json!({"sheet": sheet}));
}

fn value_on(s: &Session, sheet: &str, cell: &str) -> Value {
    let wb = &s.doc().expect("document").wb;
    wb.sheet(wb.sheet_index(sheet).unwrap_or_else(|| panic!("no sheet {sheet}"))).expect("sheet").value(CellRef::parse(cell).expect("cell ref"))
}

fn formula_on(s: &Session, sheet: &str, cell: &str) -> String {
    let wb = &s.doc().expect("document").wb;
    let at = CellRef::parse(cell).expect("cell ref");
    wb.sheet(wb.sheet_index(sheet).unwrap_or_else(|| panic!("no sheet {sheet}")))
        .expect("sheet")
        .cell(at)
        .and_then(|c| c.formula.as_ref().and_then(|f| f.text_at(at)))
        .unwrap_or_default()
}

fn sheet_names(s: &Session) -> Vec<String> {
    s.doc().expect("document").wb.sheets.iter().map(|x| x.name.clone()).collect()
}

/// The three 「汇总」cells plus their formula texts, checked in one place so a
/// case only states what the structural edit should have changed. All
/// mismatches are collected into one report so a failure shows the actual
/// formula text and value next to the expected ones, not just the first miss.
fn check_summary(s: &Session, single: &str, single_val: f64, sum: &str, sum_val: f64, lookup: &str, lookup_val: Value) {
    let mut diffs: Vec<String> = Vec::new();
    for (cell, want_formula, want_value) in [
        ("A1", single.to_string(), Value::Number(single_val)),
        ("A2", sum.to_string(), Value::Number(sum_val)),
        ("A3", lookup.to_string(), lookup_val),
    ] {
        let got_formula = formula_on(s, "汇总", cell);
        if got_formula != want_formula {
            diffs.push(format!("汇总!{cell} formula: got {got_formula:?}, want {want_formula:?}"));
        }
        let got_value = value_on(s, "汇总", cell);
        if got_value != want_value {
            diffs.push(format!("汇总!{cell} value: got {got_value:?}, want {want_value:?}"));
        }
    }
    assert!(diffs.is_empty(), "汇总 mismatches:\n{}", diffs.join("\n"));
}

/// Baseline 「汇总」state before any structural edit.
fn check_baseline(s: &Session) {
    check_summary(s, "数据!A1", 10.0, "SUM(数据!A1:A6)", 210.0, "XLOOKUP(30,数据!A1:A6,数据!B1:B6)", Value::Number(300.0));
}

fn fixture() -> Session {
    let mut s = Session::new();
    s.new_workbook();

    run(&mut s, "sheet.rename", json!({"name": "数据"}));
    run(&mut s, "range.setValues", json!({"range": "A1", "values": [[10, 100], [20, 200], [30, 300], [40, 400], [50, 500], [60, 600]]}));

    run(&mut s, "home.insertSheet", json!({"name": "汇总"}));
    activate(&mut s, "汇总");
    run(&mut s, "cell.set", json!({"cell": "A1", "input": "=数据!A1"}));
    run(&mut s, "cell.set", json!({"cell": "A2", "input": "=SUM(数据!A1:A6)"}));
    run(&mut s, "cell.set", json!({"cell": "A3", "input": "=XLOOKUP(30,数据!A1:A6,数据!B1:B6)"}));

    run(&mut s, "home.insertSheet", json!({"name": "别的"}));
    activate(&mut s, "别的");
    run(&mut s, "range.setValues", json!({"range": "A1", "values": [["甲", 1], ["乙", 2]]}));

    recalc(&mut s);
    check_baseline(&s);
    s
}

// ------------------------------------------------------------- insert rows

#[test]
fn insert_row_above_region_shifts_all_references_down() {
    // Manual: inserting one row at row 1 pushes rows 1-6 to 2-7, so every
    // reference gains 1; sums/lookups still see the same six numbers.
    let mut s = fixture();
    run(&mut s, "home.insertRows", json!({"rows": "1:1", "sheet": "数据"}));
    recalc(&mut s);
    check_summary(&s, "数据!A2", 10.0, "SUM(数据!A2:A7)", 210.0, "XLOOKUP(30,数据!A2:A7,数据!B2:B7)", Value::Number(300.0));
}

#[test]
fn insert_row_inside_region_expands_ranges() {
    // Manual: inserting at row 3 (inside A1:A6) expands the spans to A1:A7 /
    // B1:B7 with a blank row 3; the single ref at A1 does not move. Sum is
    // still 10+20+30+40+50+60 = 210 and 30 still pairs with 300.
    let mut s = fixture();
    run(&mut s, "home.insertRows", json!({"rows": "3:3", "sheet": "数据"}));
    recalc(&mut s);
    check_summary(&s, "数据!A1", 10.0, "SUM(数据!A1:A7)", 210.0, "XLOOKUP(30,数据!A1:A7,数据!B1:B7)", Value::Number(300.0));
}

#[test]
fn insert_row_below_region_leaves_references() {
    // Manual: inserting at row 7 is below A1:A6, so nothing about the
    // references or their values changes.
    let mut s = fixture();
    run(&mut s, "home.insertRows", json!({"rows": "7:7", "sheet": "数据"}));
    recalc(&mut s);
    check_baseline(&s);
}

// ------------------------------------------------------------- delete rows

#[test]
fn delete_row_inside_region_shrinks_ranges_and_lookup_misses() {
    // Manual: deleting row 3 removes the value 30, so the sum becomes
    // 10+20+40+50+60 = 180 over A1:A5, and XLOOKUP(30, ...) finds no key
    // and answers #N/A. The single ref to A1 is untouched.
    let mut s = fixture();
    run(&mut s, "home.deleteRows", json!({"rows": "3:3", "sheet": "数据"}));
    recalc(&mut s);
    check_summary(&s, "数据!A1", 10.0, "SUM(数据!A1:A5)", 180.0, "XLOOKUP(30,数据!A1:A5,数据!B1:B5)", Value::Error(CellError::NA));
}

// ---------------------------------------------------------- insert columns

#[test]
fn insert_column_left_of_region_shifts_all_references_right() {
    // Manual: inserting column A pushes the old A column to B and B to C, so
    // the single ref and the lookup keys move A->B, the lookup returns move
    // B->C, and all values are the same numbers as the baseline.
    let mut s = fixture();
    run(&mut s, "home.insertColumns", json!({"cols": "A:A", "sheet": "数据"}));
    recalc(&mut s);
    check_summary(&s, "数据!B1", 10.0, "SUM(数据!B1:B6)", 210.0, "XLOOKUP(30,数据!B1:B6,数据!C1:C6)", Value::Number(300.0));
}

#[test]
fn insert_column_inside_region_pushes_return_column_right() {
    // Manual: inserting at column B (inside the A:B data block, at the first
    // column of the return range) leaves the A references alone and pushes
    // the return column B->C; the looked-up row still pairs 30 with 300.
    let mut s = fixture();
    run(&mut s, "home.insertColumns", json!({"cols": "B:B", "sheet": "数据"}));
    recalc(&mut s);
    check_summary(&s, "数据!A1", 10.0, "SUM(数据!A1:A6)", 210.0, "XLOOKUP(30,数据!A1:A6,数据!C1:C6)", Value::Number(300.0));
}

// ---------------------------------------------------------- delete columns

#[test]
fn delete_column_inside_region_turns_return_range_into_ref_error() {
    // Manual: deleting column B deletes the whole XLOOKUP return range, so
    // that reference becomes #REF! and the lookup answers the #REF! error.
    // The single ref and the SUM over column A are unaffected (10 and 210).
    let mut s = fixture();
    run(&mut s, "home.deleteColumns", json!({"cols": "B:B", "sheet": "数据"}));
    recalc(&mut s);
    assert_eq!(formula_on(&s, "汇总", "A1"), "数据!A1");
    assert_eq!(value_on(&s, "汇总", "A1"), Value::Number(10.0));
    assert_eq!(formula_on(&s, "汇总", "A2"), "SUM(数据!A1:A6)");
    assert_eq!(value_on(&s, "汇总", "A2"), Value::Number(210.0));
    let lookup = formula_on(&s, "汇总", "A3");
    assert!(lookup.contains("#REF!"), "return range should be #REF!, got {lookup}");
    assert!(lookup.contains("数据!A1:A6"), "search range should survive, got {lookup}");
    assert_eq!(value_on(&s, "汇总", "A3"), Value::Error(CellError::Ref));
}

// -------------------------------------------------------- rename / delete sheet

#[test]
fn rename_referenced_sheet_rewrites_every_reference() {
    // Manual: renaming 数据 -> 数据新 rewrites the sheet name in all three
    // formulas; values stay 10 / 210 / 300, and afterwards editing the
    // renamed sheet's A2 to 25 moves only the sum (210-20+25 = 215).
    let mut s = fixture();
    run(&mut s, "sheet.rename", json!({"sheet": "数据", "name": "数据新"}));
    recalc(&mut s);
    check_summary(&s, "数据新!A1", 10.0, "SUM(数据新!A1:A6)", 210.0, "XLOOKUP(30,数据新!A1:A6,数据新!B1:B6)", Value::Number(300.0));

    activate(&mut s, "数据新");
    run(&mut s, "cell.set", json!({"cell": "A2", "input": "25"}));
    recalc(&mut s);
    assert_eq!(value_on(&s, "汇总", "A1"), Value::Number(10.0), "single ref still reads A1");
    assert_eq!(value_on(&s, "汇总", "A2"), Value::Number(215.0), "sum follows the renamed sheet");
    assert_eq!(value_on(&s, "汇总", "A3"), Value::Number(300.0));
}

#[test]
fn delete_unreferenced_sheet_leaves_summary_untouched() {
    // Manual: 「别的」is referenced by nothing, so deleting it changes no
    // formula and no value on 「汇总」.
    let mut s = fixture();
    run(&mut s, "home.deleteSheet", json!({"sheet": "别的"}));
    recalc(&mut s);
    assert!(!sheet_names(&s).iter().any(|n| n == "别的"), "别的 should be gone");
    check_baseline(&s);
}

#[test]
fn delete_referenced_sheet_is_refused_or_ref_errors() {
    // Defined shapes only: either the delete is refused (sheet, formulas and
    // values intact) or it succeeds and every reference to 数据 becomes
    // #REF! with an error value after recalculation — never a silent number
    // and never a panic. `adjust::delete_sheet` documents the #REF! outcome
    // and `home.deleteSheet` only refuses protected/no-visible-sheet cases,
    // so the #REF! branch is the expected live path.
    let mut s = fixture();
    match s.execute("home.deleteSheet", json!({"sheet": "数据"})) {
        Err(_) => {
            assert!(sheet_names(&s).iter().any(|n| n == "数据"), "refused delete must keep the sheet");
            recalc(&mut s);
            check_baseline(&s);
        }
        Ok(_) => {
            assert!(!sheet_names(&s).iter().any(|n| n == "数据"), "accepted delete must drop the sheet");
            recalc(&mut s);
            for cell in ["A1", "A2", "A3"] {
                let f = formula_on(&s, "汇总", cell);
                assert!(f.contains("#REF!"), "汇总!{cell} should reference #REF!, got {f}");
                assert_eq!(value_on(&s, "汇总", cell), Value::Error(CellError::Ref), "汇总!{cell} after recalc");
            }
        }
    }
}

// ------------------------------------------------------------- copy / paste

#[test]
fn cross_sheet_copy_paste_is_isolated_from_later_source_edits() {
    // Manual: copying 数据!A1:A6 (10..60) to 别的!D1:D6 pastes values.
    // Afterwards setting 数据!A1 to 999 must move only the live references
    // (汇总 A1 = 999; A2 = 999+20+30+40+50+60 = 1199) and leave the pasted
    // block at exactly 10,20,30,40,50,60.
    let mut s = fixture();
    activate(&mut s, "数据");
    run(&mut s, "selection.set", json!({"range": "A1:A6"}));
    run(&mut s, "edit.copy", json!({}));
    activate(&mut s, "别的");
    run(&mut s, "edit.paste", json!({"at": "D1"}));
    recalc(&mut s);
    for (i, want) in [10.0, 20.0, 30.0, 40.0, 50.0, 60.0].iter().enumerate() {
        assert_eq!(value_on(&s, "别的", &format!("D{}", i + 1)), Value::Number(*want), "pasted row {}", i + 1);
    }

    activate(&mut s, "数据");
    run(&mut s, "cell.set", json!({"cell": "A1", "input": "999"}));
    recalc(&mut s);
    for (i, want) in [10.0, 20.0, 30.0, 40.0, 50.0, 60.0].iter().enumerate() {
        assert_eq!(value_on(&s, "别的", &format!("D{}", i + 1)), Value::Number(*want), "pasted row {} must not follow the source edit", i + 1);
    }
    assert_eq!(value_on(&s, "汇总", "A1"), Value::Number(999.0), "live single ref follows the source");
    assert_eq!(value_on(&s, "汇总", "A2"), Value::Number(1199.0), "999+20+30+40+50+60");
    assert_eq!(value_on(&s, "汇总", "A3"), Value::Number(300.0));
}

// ------------------------------------------------------------- move columns

#[test]
fn move_columns_moves_referenced_columns_and_rewrites_references() {
    // Manual: sheet.moveColumns B before column 0 swaps columns A and B of
    // 数据 (A becomes 100..600, B becomes 10..60). References follow their
    // columns: the single ref and the lookup keys now read column B, the
    // lookup returns read column A, values stay 10 / 210 / 300 (30 in B3
    // still pairs with 300 in A3).
    let mut s = fixture();
    run(&mut s, "sheet.moveColumns", json!({"cols": "B:B", "before": 0, "sheet": "数据"}));
    recalc(&mut s);
    assert_eq!(value_on(&s, "数据", "A1"), Value::Number(100.0), "old B1 landed in A1");
    assert_eq!(value_on(&s, "数据", "B1"), Value::Number(10.0), "old A1 landed in B1");
    check_summary(&s, "数据!B1", 10.0, "SUM(数据!B1:B6)", 210.0, "XLOOKUP(30,数据!B1:B6,数据!A1:A6)", Value::Number(300.0));
}

// --------------------------------------------------------------------- sort

#[test]
fn sort_descending_by_value_keeps_sum_and_single_ref_position_fixed() {
    // Manual: sorting 数据!A1:B6 descending by A reverses the rows
    // (60,50,40,30,20,10 with B 600..100). The SUM range still covers the
    // same six cells, so it stays 210. XLOOKUP's key 30 and its partner
    // 300 move together to row 4, so the lookup still answers 300.
    //
    // Excel parity (decided 2026-12-29): Excel does NOT rewrite references
    // on sort — cells stay fixed and only their contents move, so a
    // cross-sheet `=数据!A1` keeps reading position A1, which now holds 60
    // (Microsoft Q&A, accepted answer). The engine matches Excel here; the
    // reference does not follow its row.
    let mut s = fixture();
    activate(&mut s, "数据");
    run(&mut s, "data.sortDescending", json!({"range": "A1:B6", "column": "A"}));
    recalc(&mut s);
    assert_eq!(value_on(&s, "数据", "A1"), Value::Number(60.0), "largest key first after descending sort");
    assert_eq!(value_on(&s, "数据", "A6"), Value::Number(10.0), "smallest key last");
    check_summary(&s, "数据!A1", 60.0, "SUM(数据!A1:A6)", 210.0, "XLOOKUP(30,数据!A1:A6,数据!B1:B6)", Value::Number(300.0));
}
