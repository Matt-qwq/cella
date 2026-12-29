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

#[test]
fn fill_right_skips_rows_hidden_by_a_filter() {
    let mut s = statuses();
    s.execute("insert.table", json!({"range": "A1:B6", "header": true, "name": "T"})).expect("table");
    s.execute("data.filterBy", json!({"range": "A1:B6", "column": "A", "values": ["成功"]})).expect("filter");

    // Ctrl+R over the whole block: the left column copies right, lane by lane. Rows an
    // AutoFilter hides (the two failure rows) are skipped whole, exactly like Fill Down.
    s.execute("selection.set", json!({"range": "A2:B6"})).expect("selection");
    s.execute("edit.fillRight", json!({})).expect("fill right");

    assert_eq!(value(&s, "B2"), Value::Text("成功".into()));
    assert_eq!(value(&s, "B3"), Value::Empty, "a filtered-out row is not filled right");
    assert_eq!(value(&s, "B4"), Value::Text("成功".into()));
    assert_eq!(value(&s, "B5"), Value::Empty, "a filtered-out row is not filled right");
    assert_eq!(value(&s, "B6"), Value::Text("成功".into()));
}

#[test]
fn fill_right_still_fills_a_row_hidden_by_hand() {
    let mut s = statuses();
    // Hide the middle success row by hand (no filter). Excel fills such rows in every
    // direction; only filter-hidden rows are skipped.
    s.execute("selection.set", json!({"range": "4:4"})).expect("row selection");
    s.execute("home.hideRows", json!({})).expect("hide row");
    let sh = s.doc().expect("document").wb.active().expect("sheet");
    assert!(sh.is_row_hidden(3), "row 4 is hidden");
    assert!(!sh.is_row_filtered(3), "but hidden by hand, not by a filter");

    s.execute("selection.set", json!({"range": "A2:B6"})).expect("selection");
    s.execute("edit.fillRight", json!({})).expect("fill right");

    assert_eq!(value(&s, "B3"), Value::Text("失败".into()));
    assert_eq!(value(&s, "B4"), Value::Text("成功".into()), "a hand-hidden row is still filled right");
    assert_eq!(value(&s, "B5"), Value::Text("失败".into()));
}

#[test]
fn fill_series_rows_skips_filter_hidden_lanes() {
    let mut s = statuses();
    s.execute("insert.table", json!({"range": "A1:B6", "header": true, "name": "T"})).expect("table");
    s.execute("data.filterBy", json!({"range": "A1:B6", "column": "A", "values": ["成功"]})).expect("filter");

    // A horizontal series: one lane per row, seeded from column B. Filter-hidden lanes
    // (rows 3 and 5) are skipped whole; visible lanes count their own steps.
    s.execute("range.setValues", json!({"range": "B2", "values": [[1], [1], [1], [1], [1]]})).expect("seeds");
    s.execute("edit.fillSeries", json!({"range": "B2:D6", "direction": "rows", "type": "linear", "step": 1})).expect("series");

    assert_eq!(value(&s, "C2"), Value::Number(2.0));
    assert_eq!(value(&s, "D2"), Value::Number(3.0));
    assert_eq!(value(&s, "B3"), Value::Number(1.0), "a filtered-out lane keeps its seed");
    assert_eq!(value(&s, "C3"), Value::Empty, "a filtered-out lane gains nothing");
    assert_eq!(value(&s, "D3"), Value::Empty, "a filtered-out lane is not written");
    assert_eq!(value(&s, "C4"), Value::Number(2.0));
    assert_eq!(value(&s, "D4"), Value::Number(3.0));
    assert_eq!(value(&s, "B5"), Value::Number(1.0), "a filtered-out lane keeps its seed");
    assert_eq!(value(&s, "C5"), Value::Empty, "a filtered-out lane gains nothing");
    assert_eq!(value(&s, "D5"), Value::Empty, "a filtered-out lane is not written");
    assert_eq!(value(&s, "C6"), Value::Number(2.0));
    assert_eq!(value(&s, "D6"), Value::Number(3.0));
}

#[test]
fn flash_fill_skips_rows_hidden_by_a_filter() {
    let mut s = Session::new();
    s.new_workbook();
    // Row 2 is a blank spacer so the Flash Fill region (learned from the contiguous source
    // column below the example) starts at the first data row, clear of the header row.
    s.execute(
        "range.setValues",
        json!({"range": "A1", "values": [
            ["状态", "姓名", "名"],
            [null, null, null],
            ["成功", "John Smith", null],
            ["失败", "Jane Doe", null],
            ["成功", "Bob Lee", null],
            ["失败", "Ann Kim", null],
            ["成功", "Tom Fox", null],
        ]}),
    )
    .expect("names");
    s.execute("insert.table", json!({"range": "A1:C7", "header": true, "name": "T"})).expect("table");
    s.execute("data.filterBy", json!({"range": "A1:C7", "column": "A", "values": ["成功"]})).expect("filter");

    s.execute("cell.set", json!({"cell": "C3", "input": "John"})).expect("example");
    s.execute("selection.set", json!({"cell": "C3"})).expect("selection");
    s.execute("edit.flashFill", json!({})).expect("flash fill");

    assert_eq!(value(&s, "C4"), Value::Empty, "a filtered-out row is not flash-filled");
    assert_eq!(value(&s, "C5"), Value::Text("Bob".into()));
    assert_eq!(value(&s, "C6"), Value::Empty, "a filtered-out row is not flash-filled");
    assert_eq!(value(&s, "C7"), Value::Text("Tom".into()));
}

#[test]
fn sort_ascending_is_refused_while_a_filter_hides_body_rows() {
    let mut s = statuses();
    s.execute("insert.table", json!({"range": "A1:B6", "header": true, "name": "T"})).expect("table");
    s.execute("data.filterBy", json!({"range": "A1:B6", "column": "A", "values": ["成功"]})).expect("filter");

    // The ribbon A→Z button and a direct `data.sortAscending` call land in the same engine
    // sort, which refuses while the sort body holds a filter-hidden row: the hidden state
    // would not travel with the moved data. Nothing may change.
    let before: Vec<Value> = ["A2", "A3", "A4", "A5", "A6"].iter().map(|c| value(&s, c)).collect();
    let res = s.execute("data.sortAscending", json!({"range": "A1:B6", "column": "A"}));
    assert!(res.is_err(), "sorting under a filter must be refused, got {res:?}");
    let after: Vec<Value> = ["A2", "A3", "A4", "A5", "A6"].iter().map(|c| value(&s, c)).collect();
    assert_eq!(before, after, "a refused sort changes nothing");
    assert_eq!(value(&s, "B2"), Value::Empty);
}

#[test]
fn sort_still_works_when_only_a_row_is_hidden_by_hand() {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [["状态", "值"], ["成功", 2], ["失败", 1], ["成功", 3]]})).expect("rows");
    // Hide the failure row by hand (no filter). A hand-hidden row sorts normally; only
    // filter-hidden rows refuse.
    s.execute("selection.set", json!({"range": "3:3"})).expect("row selection");
    s.execute("home.hideRows", json!({})).expect("hide row");
    let sh = s.doc().expect("document").wb.active().expect("sheet");
    assert!(sh.is_row_hidden(2), "row 3 is hidden");
    assert!(!sh.is_row_filtered(2), "but hidden by hand, not by a filter");

    s.execute("data.sort", json!({"range": "A1:B4", "header": true, "keys": [{"column": "A", "order": "asc"}]}))
        .expect("sort with a hand-hidden row");

    assert_eq!(value(&s, "A2"), Value::Text("失败".into()));
    assert_eq!(value(&s, "B2"), Value::Number(1.0));
    assert_eq!(value(&s, "A3"), Value::Text("成功".into()));
    assert_eq!(value(&s, "B3"), Value::Number(2.0));
    assert_eq!(value(&s, "A4"), Value::Text("成功".into()));
    assert_eq!(value(&s, "B4"), Value::Number(3.0));
}
