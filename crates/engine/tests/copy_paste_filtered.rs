//! Copy/cut and paste on a filtered range (task-7): the internal clipboard packs only the
//! rows no filter hides (a row hidden by hand is packed like a visible one), a cut takes
//! only those rows out of the source, and a paste into a filtered area lands only on the
//! destination's visible rows — the same `is_row_filtered` rule as `fill_filtered.rs` and
//! `clear_filtered.rs`, in both directions. The numbers identify each row, so a value
//! landing on the wrong row is visible.

use cella_engine::Session;
use cella_engine::core::{CellRef, Value};
use serde_json::json;

fn value(s: &Session, cell: &str) -> Value {
    s.doc().expect("document").wb.active().expect("sheet").value(CellRef::parse(cell).expect("cell ref"))
}

/// Rows 2..6 (Excel numbering): 成功/2, 失败/3, 成功/4, 失败/5, 成功/6.
fn board() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [["状态", "值"], ["成功", 2], ["失败", 3], ["成功", 4], ["失败", 5], ["成功", 6]]}))
        .expect("board");
    s
}

/// The board filtered to the 成功 rows: Excel rows 3 and 5 are filter-hidden.
fn filtered(s: &mut Session) {
    s.execute("data.filter", json!({"range": "A1:B6"})).expect("filter");
    s.execute("data.filterBy", json!({"column": "A", "values": ["成功"]})).expect("filter by");
    let sh = s.doc().expect("document").wb.active().expect("sheet");
    assert!(sh.is_row_filtered(2), "Excel row 3 is hidden by the filter");
    assert!(sh.is_row_filtered(4), "Excel row 5 is hidden by the filter");
    assert!(!sh.is_row_filtered(1), "Excel row 2 stays visible");
}

#[test]
fn copy_filtered_range_packs_only_visible_rows() {
    let mut s = board();
    filtered(&mut s);

    s.execute("selection.set", json!({"range": "A2:B6"})).expect("selection");
    s.execute("edit.copy", json!({})).expect("copy");
    // Below the filter body (Excel row 8 down) no row is filter-hidden, so the packed
    // block lands consecutively: the hidden rows' values (3 and 5) never appear.
    s.execute("edit.paste", json!({"at": "D8"})).expect("paste");

    assert_eq!(value(&s, "D8"), Value::Text("成功".into()));
    assert_eq!(value(&s, "E8"), Value::Number(2.0));
    assert_eq!(value(&s, "D9"), Value::Text("成功".into()));
    assert_eq!(value(&s, "E9"), Value::Number(4.0), "the second visible row follows immediately");
    assert_eq!(value(&s, "D10"), Value::Text("成功".into()));
    assert_eq!(value(&s, "E10"), Value::Number(6.0));
    assert_eq!(value(&s, "E11"), Value::Empty, "no hidden row's value is packed");
}

#[test]
fn cut_filtered_range_keeps_hidden_source_rows() {
    let mut s = board();
    filtered(&mut s);

    s.execute("selection.set", json!({"range": "A2:B6"})).expect("selection");
    s.execute("edit.cut", json!({})).expect("cut");
    s.execute("edit.paste", json!({"at": "D8"})).expect("paste");

    // The visible rows moved out...
    assert_eq!(value(&s, "B2"), Value::Empty, "a visible row is taken by the cut");
    assert_eq!(value(&s, "B4"), Value::Empty);
    assert_eq!(value(&s, "B6"), Value::Empty);
    assert_eq!(value(&s, "E8"), Value::Number(2.0));
    assert_eq!(value(&s, "E9"), Value::Number(4.0));
    assert_eq!(value(&s, "E10"), Value::Number(6.0));
    // ...the filter-hidden rows keep their data, in place.
    assert_eq!(value(&s, "A3"), Value::Text("失败".into()), "a filtered-out row is not cut");
    assert_eq!(value(&s, "B3"), Value::Number(3.0));
    assert_eq!(value(&s, "A5"), Value::Text("失败".into()));
    assert_eq!(value(&s, "B5"), Value::Number(5.0));
}

#[test]
fn paste_into_filtered_area_skips_hidden_dest_rows() {
    let mut s = board();
    // Copy the three values before filtering, so the clipboard snapshot is the plain
    // block 10/20/30 and only the destination mapping is under test.
    s.execute("range.setValues", json!({"range": "F2", "values": [[10], [20], [30]]})).expect("source values");
    s.execute("selection.set", json!({"range": "F2:F4"})).expect("source selection");
    s.execute("edit.copy", json!({})).expect("copy");
    filtered(&mut s);

    s.execute("edit.pasteSpecial", json!({"what": "all", "at": "B2"})).expect("paste into filtered area");

    assert_eq!(value(&s, "B2"), Value::Number(10.0));
    assert_eq!(value(&s, "B3"), Value::Number(3.0), "a filtered-out destination row keeps its value");
    assert_eq!(value(&s, "B4"), Value::Number(20.0), "the second value lands on the second visible row");
    assert_eq!(value(&s, "B5"), Value::Number(5.0), "a filtered-out destination row keeps its value");
    assert_eq!(value(&s, "B6"), Value::Number(30.0));
}

#[test]
fn paste_text_into_filtered_area_skips_hidden_dest_rows() {
    let mut s = board();
    filtered(&mut s);

    s.execute("edit.paste", json!({"at": "B2", "text": "100\n200\n300"})).expect("paste text into filtered area");

    assert_eq!(value(&s, "B2"), Value::Number(100.0));
    assert_eq!(value(&s, "B3"), Value::Number(3.0), "a filtered-out destination row keeps its value");
    assert_eq!(value(&s, "B4"), Value::Number(200.0));
    assert_eq!(value(&s, "B5"), Value::Number(5.0), "a filtered-out destination row keeps its value");
    assert_eq!(value(&s, "B6"), Value::Number(300.0));
}

#[test]
fn paste_transposed_into_filtered_area_skips_hidden_dest_rows() {
    let mut s = board();
    s.execute("range.setValues", json!({"range": "F1", "values": [[10, 20, 30]]})).expect("source values");
    s.execute("selection.set", json!({"range": "F1:H1"})).expect("source selection");
    s.execute("edit.copy", json!({})).expect("copy");
    filtered(&mut s);

    s.execute("edit.pasteSpecial", json!({"what": "all", "at": "B2", "transpose": true})).expect("transposed paste");

    assert_eq!(value(&s, "B2"), Value::Number(10.0));
    assert_eq!(value(&s, "B3"), Value::Number(3.0), "a filtered-out destination row keeps its value");
    assert_eq!(value(&s, "B4"), Value::Number(20.0));
    assert_eq!(value(&s, "B5"), Value::Number(5.0), "a filtered-out destination row keeps its value");
    assert_eq!(value(&s, "B6"), Value::Number(30.0));
}

#[test]
fn paste_tile_into_filtered_selection_skips_hidden_dest_rows() {
    let mut s = board();
    // Twelve data rows (Excel 2..13) alternating 成功/失败: six visible, six hidden.
    let mut rows: Vec<serde_json::Value> = vec![json!(["状态", "值"])];
    for r in 2..=13 {
        rows.push(json!([if r % 2 == 0 { "成功" } else { "失败" }, r]));
    }
    s.execute("range.setValues", json!({"range": "A1", "values": rows})).expect("tall board");
    s.execute("range.setValues", json!({"range": "F1", "values": [[10], [20], [30]]})).expect("source values");
    s.execute("selection.set", json!({"range": "F1:F3"})).expect("source selection");
    s.execute("edit.copy", json!({})).expect("copy");
    s.execute("data.filter", json!({"range": "A1:B13"})).expect("filter");
    s.execute("data.filterBy", json!({"column": "A", "values": ["成功"]})).expect("filter by");

    // The selection's six visible rows are an exact multiple of the 3-high block, so the
    // paste tiles over visible rows only: 10/20/30 twice, hidden rows untouched.
    s.execute("selection.set", json!({"range": "B2:B13"})).expect("destination selection");
    s.execute("edit.paste", json!({})).expect("tiled paste");

    assert_eq!(value(&s, "B2"), Value::Number(10.0));
    assert_eq!(value(&s, "B3"), Value::Number(3.0), "a filtered-out row is not tiled over");
    assert_eq!(value(&s, "B4"), Value::Number(20.0));
    assert_eq!(value(&s, "B5"), Value::Number(5.0), "a filtered-out row is not tiled over");
    assert_eq!(value(&s, "B6"), Value::Number(30.0));
    assert_eq!(value(&s, "B8"), Value::Number(10.0), "the second tile starts at the next visible row");
    assert_eq!(value(&s, "B10"), Value::Number(20.0));
    assert_eq!(value(&s, "B12"), Value::Number(30.0));
    assert_eq!(value(&s, "B13"), Value::Number(13.0), "a filtered-out row is not tiled over");
}

#[test]
fn manual_hidden_rows_are_copied_like_visible_rows() {
    let mut s = board();
    // Hide Excel row 4 by hand (no filter). Only filter-hidden rows are skipped.
    s.execute("selection.set", json!({"range": "4:4"})).expect("row selection");
    s.execute("home.hideRows", json!({})).expect("hide row");
    let sh = s.doc().expect("document").wb.active().expect("sheet");
    assert!(sh.is_row_hidden(3), "Excel row 4 is hidden");
    assert!(!sh.is_row_filtered(3), "but hidden by hand, not by a filter");

    s.execute("selection.set", json!({"range": "A2:B6"})).expect("selection");
    s.execute("edit.copy", json!({})).expect("copy");
    s.execute("edit.paste", json!({"at": "D2"})).expect("paste");

    assert_eq!(value(&s, "E2"), Value::Number(2.0));
    assert_eq!(value(&s, "E3"), Value::Number(3.0));
    assert_eq!(value(&s, "E4"), Value::Number(4.0), "a hand-hidden row is packed like a visible row");
    assert_eq!(value(&s, "E5"), Value::Number(5.0));
    assert_eq!(value(&s, "E6"), Value::Number(6.0));
}

#[test]
fn paste_into_manually_hidden_dest_rows_still_writes() {
    let mut s = board();
    s.execute("selection.set", json!({"range": "4:4"})).expect("row selection");
    s.execute("home.hideRows", json!({})).expect("hide row");

    s.execute("range.setValues", json!({"range": "F2", "values": [[10], [20], [30]]})).expect("source values");
    s.execute("selection.set", json!({"range": "F2:F4"})).expect("source selection");
    s.execute("edit.copy", json!({})).expect("copy");
    s.execute("edit.paste", json!({"at": "B2"})).expect("paste");

    assert_eq!(value(&s, "B2"), Value::Number(10.0));
    assert_eq!(value(&s, "B3"), Value::Number(20.0));
    assert_eq!(value(&s, "B4"), Value::Number(30.0), "a hand-hidden destination row is written like a visible row");
}

#[test]
fn multi_area_copy_packs_only_visible_rows() {
    let mut s = board();
    s.execute("range.setValues", json!({"range": "D1", "values": [["x", "y"], [22, 220], [33, 330], [44, 440], [55, 550], [66, 660]]}))
        .expect("second area");
    filtered(&mut s);

    s.execute("edit.copy", json!({"range": "A2:B6,D2:E6"})).expect("multi-area copy");
    s.execute("edit.paste", json!({"at": "G8"})).expect("paste");

    // Both areas drop the filter-hidden rows: 2/4/6 and 22/44/66, packed consecutively.
    assert_eq!(value(&s, "H8"), Value::Number(2.0));
    assert_eq!(value(&s, "H9"), Value::Number(4.0));
    assert_eq!(value(&s, "H10"), Value::Number(6.0));
    assert_eq!(value(&s, "I8"), Value::Number(22.0));
    assert_eq!(value(&s, "I9"), Value::Number(44.0));
    assert_eq!(value(&s, "I10"), Value::Number(66.0));
    assert_eq!(value(&s, "H11"), Value::Empty, "no hidden row's value is packed");
}
