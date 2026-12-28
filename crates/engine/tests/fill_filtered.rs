//! Fill Down (Ctrl+D) on a filtered range writes only the visible cells: rows an AutoFilter
//! hides stay untouched, while rows hidden by hand are still filled. This is Excel/WPS
//! behaviour, and the distinction already exists in the model as `is_row_filtered`
//! (`crates/model/src/sheet.rs`) versus a plain hidden row.

use cella_engine::Session;
use cella_engine::core::{CellRef, Value};
use serde_json::json;

fn value(s: &Session, cell: &str) -> Value {
    s.doc().expect("document").wb.active().expect("sheet").value(CellRef::parse(cell).expect("cell ref"))
}

/// A status/result table: rows 2..6 alternate success, failure, success, failure, success.
fn statuses() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [["状态"], ["成功"], ["失败"], ["成功"], ["失败"], ["成功"]]})).expect("statuses");
    s.execute("cell.set", json!({"cell": "B1", "input": "结果"})).expect("result header");
    s
}

#[test]
fn fill_down_skips_rows_hidden_by_a_filter() {
    let mut s = statuses();
    s.execute("insert.table", json!({"range": "A1:B6", "header": true, "name": "T"})).expect("table");
    s.execute("data.filterBy", json!({"range": "A1:B6", "column": "A", "values": ["成功"]})).expect("filter");
    let sh = s.doc().expect("document").wb.active().expect("sheet");
    assert!(sh.is_row_filtered(2), "the first failure row is hidden by the filter");
    assert!(!sh.is_row_filtered(1), "the first success row stays visible");

    // The workflow from the bug report: type into the first visible result cell, select the
    // result range down to the last visible row, press Ctrl+D.
    s.execute("cell.set", json!({"cell": "B2", "input": "成功"})).expect("typed result");
    s.execute("selection.set", json!({"range": "B2:B6"})).expect("selection");
    s.execute("edit.fillDown", json!({})).expect("fill down");

    assert_eq!(value(&s, "B2"), Value::Text("成功".into()));
    assert_eq!(value(&s, "B3"), Value::Empty, "a filtered-out row is not filled");
    assert_eq!(value(&s, "B4"), Value::Text("成功".into()));
    assert_eq!(value(&s, "B5"), Value::Empty, "a filtered-out row is not filled");
    assert_eq!(value(&s, "B6"), Value::Text("成功".into()));
}

#[test]
fn fill_down_still_fills_a_row_hidden_by_hand() {
    let mut s = statuses();
    // Hide the middle success row by hand (no filter). Excel fills such rows; only
    // filter-hidden rows are skipped.
    s.execute("selection.set", json!({"range": "4:4"})).expect("row selection");
    s.execute("home.hideRows", json!({})).expect("hide row");
    let sh = s.doc().expect("document").wb.active().expect("sheet");
    assert!(sh.is_row_hidden(3), "row 4 is hidden");
    assert!(!sh.is_row_filtered(3), "but hidden by hand, not by a filter");

    s.execute("cell.set", json!({"cell": "B2", "input": "成功"})).expect("typed result");
    s.execute("selection.set", json!({"range": "B2:B6"})).expect("selection");
    s.execute("edit.fillDown", json!({})).expect("fill down");

    assert_eq!(value(&s, "B4"), Value::Text("成功".into()), "a hand-hidden row is still filled");
}

#[test]
fn fill_series_skips_filter_hidden_rows_and_counts_only_written_steps() {
    let mut s = statuses();
    s.execute("insert.table", json!({"range": "A1:B6", "header": true, "name": "T"})).expect("table");
    s.execute("data.filterBy", json!({"range": "A1:B6", "column": "A", "values": ["成功"]})).expect("filter");

    s.execute("cell.set", json!({"cell": "B2", "input": "1"})).expect("series seed");
    s.execute("edit.fillSeries", json!({"range": "B2:B6", "direction": "columns", "type": "linear", "step": 1})).expect("series");

    assert_eq!(value(&s, "B2"), Value::Number(1.0));
    assert_eq!(value(&s, "B3"), Value::Empty, "a filtered-out row is not written");
    assert_eq!(value(&s, "B4"), Value::Number(2.0), "steps count written cells only");
    assert_eq!(value(&s, "B5"), Value::Empty, "a filtered-out row is not written");
    assert_eq!(value(&s, "B6"), Value::Number(3.0));
}
