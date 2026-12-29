//! Clear and delete on a filtered range must not touch the rows a filter hides: only
//! visible rows are cleared/deleted, and a row hidden by hand is treated like a visible
//! one. This is the same `is_row_filtered` rule as vertical fill (`fill_filtered.rs`).

use cella_engine::Session;
use cella_engine::core::{CellRef, Value};
use serde_json::json;

fn value(s: &Session, cell: &str) -> Value {
    s.doc().expect("document").wb.active().expect("sheet").value(CellRef::parse(cell).expect("cell ref"))
}

/// Rows 2..6 (Excel numbering): 成功/2/20, 失败/3/30, 成功/4/40, 失败/5/50, 成功/6/60.
/// The numbers identify each row, so a value landing on the wrong row is visible.
fn board() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s.execute(
        "range.setValues",
        json!({"range": "A1", "values": [["状态", "结果", "备注"], ["成功", 2, 20], ["失败", 3, 30], ["成功", 4, 40], ["失败", 5, 50], ["成功", 6, 60]]}),
    )
    .expect("board");
    s
}

/// The board with the filter keeping only 成功 rows: Excel rows 3 and 5 are filter-hidden.
fn filtered() -> Session {
    let mut s = board();
    s.execute("data.filter", json!({"range": "A1:C6"})).expect("filter");
    s.execute("data.filterBy", json!({"column": "A", "values": ["成功"]})).expect("filter by");
    let sh = s.doc().expect("document").wb.active().expect("sheet");
    assert!(sh.is_row_filtered(2), "Excel row 3 is hidden by the filter");
    assert!(sh.is_row_filtered(4), "Excel row 5 is hidden by the filter");
    assert!(!sh.is_row_filtered(1), "Excel row 2 stays visible");
    s
}

#[test]
fn clear_contents_skips_rows_hidden_by_a_filter() {
    let mut s = filtered();
    s.execute("selection.set", json!({"range": "A2:C6"})).expect("selection");
    s.execute("edit.clearContents", json!({})).expect("clear contents");

    // Visible rows are cleared...
    assert_eq!(value(&s, "A2"), Value::Empty);
    assert_eq!(value(&s, "B2"), Value::Empty);
    assert_eq!(value(&s, "B4"), Value::Empty);
    assert_eq!(value(&s, "B6"), Value::Empty);
    // ...filter-hidden rows keep every value, in place.
    assert_eq!(value(&s, "A3"), Value::Text("失败".into()), "a filtered-out row is not cleared");
    assert_eq!(value(&s, "B3"), Value::Number(3.0));
    assert_eq!(value(&s, "C5"), Value::Number(50.0));
}

#[test]
fn clear_formats_skips_rows_hidden_by_a_filter() {
    let mut s = board();
    s.execute("home.bold", json!({"range": "B2:B6"})).expect("bold");
    s.execute("data.filter", json!({"range": "A1:C6"})).expect("filter");
    s.execute("data.filterBy", json!({"column": "A", "values": ["成功"]})).expect("filter by");
    let style_of =
        |s: &Session, cell: &str| s.doc().expect("document").wb.active().expect("sheet").style_id(CellRef::parse(cell).expect("cell ref")).0;
    let (visible_before, hidden_before, hidden5_before) = (style_of(&s, "B2"), style_of(&s, "B3"), style_of(&s, "B5"));
    assert_ne!(visible_before, 0, "B2 is bold before the clear");

    s.execute("selection.set", json!({"range": "B2:B6"})).expect("selection");
    s.execute("edit.clearFormats", json!({})).expect("clear formats");

    assert_eq!(style_of(&s, "B2"), 0, "a visible row loses its format");
    assert_eq!(style_of(&s, "B4"), 0, "a visible row loses its format");
    assert_eq!(style_of(&s, "B3"), hidden_before, "a filtered-out row keeps its format");
    assert_eq!(style_of(&s, "B5"), hidden5_before, "a filtered-out row keeps its format");
}

#[test]
fn clear_contents_still_clears_a_row_hidden_by_hand() {
    let mut s = board();
    // Hide Excel row 4 by hand (no filter). Only filter-hidden rows are skipped.
    s.execute("selection.set", json!({"range": "4:4"})).expect("row selection");
    s.execute("home.hideRows", json!({})).expect("hide row");
    let sh = s.doc().expect("document").wb.active().expect("sheet");
    assert!(sh.is_row_hidden(3), "Excel row 4 is hidden");
    assert!(!sh.is_row_filtered(3), "but hidden by hand, not by a filter");

    s.execute("selection.set", json!({"range": "B2:B6"})).expect("selection");
    s.execute("edit.clearContents", json!({})).expect("clear contents");
    assert_eq!(value(&s, "B4"), Value::Empty, "a hand-hidden row is still cleared");
    assert_eq!(value(&s, "B2"), Value::Empty);
}

#[test]
fn delete_cells_shift_up_refuses_to_cross_filter_hidden_rows() {
    let mut s = filtered();
    // Shifting up would have to cross the hidden rows: the command refuses instead of
    // landing a visible cell on a hidden row (and vice versa), and nothing changes.
    let err = s.execute("home.deleteCells", json!({"range": "B2:B6", "shift": "up"})).expect_err("shift up over hidden rows");
    assert!(format!("{err:?}").contains("filter"), "the refusal names the filter: {err:?}");
    assert_eq!(value(&s, "B2"), Value::Number(2.0));
    assert_eq!(value(&s, "B3"), Value::Number(3.0), "a filtered-out row is not overwritten");
    assert_eq!(value(&s, "B4"), Value::Number(4.0));
    assert_eq!(value(&s, "B5"), Value::Number(5.0), "a filtered-out row is not overwritten");
    assert_eq!(value(&s, "B6"), Value::Number(6.0));
}

#[test]
fn delete_cells_shift_left_skips_filter_hidden_rows() {
    let mut s = filtered();
    s.execute("home.deleteCells", json!({"range": "B2:B6", "shift": "left"})).expect("shift left");

    // Visible rows: column C moved into B. Filter-hidden rows: B and C untouched.
    assert_eq!(value(&s, "B2"), Value::Number(20.0));
    assert_eq!(value(&s, "B3"), Value::Number(3.0), "a filtered-out row is not shifted");
    assert_eq!(value(&s, "C3"), Value::Number(30.0));
    assert_eq!(value(&s, "B4"), Value::Number(40.0));
    assert_eq!(value(&s, "B5"), Value::Number(5.0), "a filtered-out row is not shifted");
    assert_eq!(value(&s, "C5"), Value::Number(50.0));
    assert_eq!(value(&s, "B6"), Value::Number(60.0));
    assert_eq!(value(&s, "C2"), Value::Empty, "the donor cell moved out of C2");
}

#[test]
fn delete_rows_on_a_selection_deletes_only_visible_rows() {
    let mut s = filtered();
    s.execute("selection.set", json!({"range": "2:6"})).expect("row selection");
    s.execute("home.deleteRows", json!({})).expect("delete rows");

    // The three visible 成功 rows are gone; the two filter-hidden 失败 rows survive with
    // their values and move up whole into Excel rows 2 and 3.
    assert_eq!(value(&s, "A2"), Value::Text("失败".into()));
    assert_eq!(value(&s, "B2"), Value::Number(3.0), "a filtered-out row keeps its value");
    assert_eq!(value(&s, "B3"), Value::Number(5.0), "a filtered-out row keeps its value");
    assert_eq!(value(&s, "B4"), Value::Empty);
}

#[test]
fn delete_rows_named_by_line_is_a_physical_delete() {
    let mut s = filtered();
    // Naming the line is a programmatic physical delete of exactly that row, hidden or not.
    s.execute("home.deleteRows", json!({"rows": "3:3"})).expect("delete row 3");
    assert_eq!(value(&s, "B3"), Value::Number(4.0), "the row below moved up into the deleted line");
}
