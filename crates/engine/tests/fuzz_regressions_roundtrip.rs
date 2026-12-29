//! Regressions from the 400-seed command-sequence soak's `[xlsx roundtrip]` failures: three
//! save-and-reload defects (seeds 6, 30, 34 and 60).
//!
//! Each test builds the state by hand, drives it through `io::save_bytes` and `io::open_bytes`
//! (recalculating like opening a file does, as the fuzz harness's `roundtrip_diff` does) and
//! compares the one thing that was lost. Both classes are "the file cannot hold what the model
//! says, and the save said nothing":
//!
//! - a cell under a legacy (Ctrl+Shift+Enter) array whose range is too big for the evaluator to
//!   lay out: the array still covers it, so reading the file back drops its cached value;
//! - a column width past the format's maximum or a sheet default width of zero, both of which the
//!   writer clamps or the reader ignores, so the column map came back different;
//! - a row a filter hides that also carries a height: the file has one place for both, the sheet
//!   two (the filter bitmap and the line map), and the reader moved the hidden bit into the bitmap
//!   only when the row had nothing else — so the reloaded sheet hid that row by hand;
//! - a row the filter hides whose parked whole-row style meets a height set on it while
//!   hidden: write, restore and the harness's own merge each read the two halves
//!   differently, so the row came back from a save styled whole (seed 71).

use cella_core::CellRef;
use cella_engine::Session;
use cella_engine::calc::Calc;
use cella_engine::io;
use cella_engine::model::{LineInfo, Sheet, Style, StyleId, Workbook};
use serde_json::json;

fn at(address: &str) -> CellRef {
    CellRef::parse(address).unwrap_or_default()
}

/// The workbook after a save and a reload, recalculated as opening a file does.
fn reload(wb: &Workbook) -> Workbook {
    let bytes = io::save_bytes(wb, "regression.xlsx").expect("save");
    // Every save in these tests goes through the package validator.
    cella_xlsx::testing::check_package(&bytes).expect("a valid package");
    let (mut back, _) = io::open_bytes("regression.xlsx", &bytes).expect("reload");
    Calc::new().recalc_all(&mut back);
    back
}

fn session() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s
}

fn workbook(s: &Session) -> Workbook {
    (*s.doc().expect("document").wb).clone()
}

fn value(wb: &Workbook, address: &str) -> String {
    wb.active().expect("sheet").value(at(address)).display()
}

/// The legacy array ranges on a sheet, as `anchor → covered range`.
fn legacy_arrays(sheet: &Sheet) -> Vec<(String, String)> {
    sheet.cells.iter().filter_map(|(c, cell)| cell.formula.as_ref().and_then(|f| f.array.as_deref()).map(|r| (c.a1(), r.a1()))).collect()
}

/// The column properties a save and reload must give back, styles by content (the file renumbers
/// them), the way the fuzz harness's `kept_lines` compares them.
fn kept_cols(sheet: &Sheet, styles: &cella_engine::model::StyleTable) -> Vec<(u32, bool, u8, bool, Option<Style>, Option<i64>)> {
    sheet
        .cols
        .iter()
        .filter_map(|(c, info)| {
            let style = info.style.filter(|s| *s != StyleId::DEFAULT).map(|s| styles.get(s).clone());
            let size = info.size.map(|px| px.round() as i64);
            let content = info.hidden || info.outline > 0 || info.collapsed || style.is_some() || size.is_some();
            content.then_some((c, info.hidden, info.outline.min(7), info.collapsed, style, size))
        })
        .collect()
}

#[test]
fn a_legacy_array_too_big_to_lay_out_is_refused_and_leaves_the_cells_it_would_cover() {
    // Seeds 6: `home.insertSheet`, `edit.selectAll`, a value at the bottom of the sheet, then a
    // Ctrl+Shift+Enter array over the selection. The selection is the whole sheet, the evaluator
    // lays out at most `MAX_CELLS` (the article was #NUM! and filled nothing), yet the array
    // covered K1048575: the file said the array owned it, so the reload dropped its cached value.
    let mut s = session();
    s.execute("home.insertSheet", json!({"name": "Data"})).expect("insert sheet");
    s.execute("cell.set", json!({"cell": "K1048575", "input": "East"})).expect("the edge cell");
    s.execute("edit.selectAll", json!({})).expect("select all");
    assert_eq!(s.doc().expect("document").selection.current().count(), 1_048_576 * 16_384, "the whole sheet is selected");

    let err = s
        .execute("cell.set", json!({"array": true, "cell": "B1", "input": "=FILTER(D1:D20,D1:D20>5)"}))
        .expect_err("an array the engine cannot fill is refused");
    let message = err.to_string();
    assert!(message.contains("array formula") && message.contains("16000000"), "{message}");

    // Nothing moved: the cell is still there and no array claims the sheet.
    let before = workbook(&s);
    assert_eq!(value(&before, "K1048575"), "East");
    assert!(legacy_arrays(before.active().expect("sheet")).is_empty(), "the refused entry left no array");

    // Before the fix the entry succeeded and this value came back empty.
    let after = reload(&before);
    assert_eq!(value(&after, "K1048575"), "East", "the cell at the bottom of the sheet survives the save");
}

#[test]
fn a_column_wider_than_the_file_can_store_is_refused_and_the_widest_it_can_is_kept() {
    // Seeds 34 and 60: the command took up to 1800 px, the writer stores 255 characters at most
    // (1785 px), so 1786..=1800 came back 1785 — memory and file disagreed.
    let mut s = session();
    let message =
        s.execute("home.columnWidth", json!({"cols": "B:B", "width": 1786})).expect_err("the format cannot store a wider column").to_string();
    assert!(message.contains("1785"), "{message}");

    // The widest representable width, by pixels and by characters (255 is the format's maximum).
    s.execute("home.columnWidth", json!({"cols": "B:B", "width": 1785})).expect("the widest width");
    s.execute("home.columnWidth", json!({"cols": "C:C", "chars": 255})).expect("255 characters");
    // A fractional width would be rounded by the writer: the model keeps the width it can return.
    s.execute("home.columnWidth", json!({"cols": "D:D", "width": 100.6})).expect("a fractional width");

    let before = workbook(&s);
    let sheet = before.active().expect("sheet");
    assert_eq!([sheet.col_width(1), sheet.col_width(2), sheet.col_width(3)], [1785.0, 1785.0, 101.0]);

    let after = reload(&before);
    let sheet = after.active().expect("sheet");
    assert_eq!([sheet.col_width(1), sheet.col_width(2), sheet.col_width(3)], [1785.0, 1785.0, 101.0]);
    assert_eq!(kept_cols(before.active().expect("sheet"), &before.styles), kept_cols(sheet, &after.styles), "cols differ after reload");
}

#[test]
fn a_sheet_default_width_of_zero_keeps_its_columns_through_a_save() {
    // Seeds 34 and 60, as the shrinker reduced them: `home.defaultWidth {"width": 0}` and a
    // column line without a width of its own (`A:A` formatted). The reader ignored the written
    // `defaultColWidth="0"` and kept 64, so every line the writer sized from the default (styled,
    // hidden) came back with an explicit width instead of none.
    let mut s = session();
    s.execute("home.defaultWidth", json!({"width": 0.0})).expect("default width zero");
    s.execute("home.numberFormat", json!({"range": "A:A", "format": "Percentage"})).expect("a styled column line");
    s.execute("home.hideColumns", json!({"cols": "E:E"})).expect("a hidden column line");

    let before = workbook(&s);
    assert_eq!(before.active().expect("sheet").default_col_width, 0.0);

    let after = reload(&before);
    let sheet = after.active().expect("sheet");
    assert_eq!(sheet.default_col_width, 0.0, "the written default width is read back");
    assert_eq!(kept_cols(before.active().expect("sheet"), &before.styles), kept_cols(sheet, &after.styles), "cols differ after reload");
    // The styled line still has no width of its own, and the hidden one is still hidden.
    assert_eq!(sheet.cols.get(&0).map(|i| i.size), Some(None), "A has no width");
    assert_eq!(sheet.cols.get(&4).map(|i| (i.size, i.hidden)), Some((None, true)), "E is hidden, not sized");
}

/// The row properties a save and reload must give back, styles by content (the file renumbers
/// them), the way kept_cols does for columns.
#[allow(clippy::type_complexity)]
fn kept_rows(sheet: &Sheet, styles: &cella_engine::model::StyleTable) -> Vec<(u32, bool, u8, bool, bool, Option<Style>, Option<i64>)> {
    // A row the filter hides lives in the filter's bitmap, with the attributes it gave up parked in
    // the filter's saved map; a row a person hid lives in the line map. The file stores both as
    // `hidden="1"` and a reload cannot tell them apart, so what a save owes the user is the line
    // the sheet *means*: hidden or not, with its height, style, outline and collapse.
    let mut lines: std::collections::BTreeMap<u32, LineInfo> = sheet.rows.iter().map(|(line, info)| (line, *info)).collect();
    for (line, info) in sheet.filter_hidden.saved() {
        lines.entry(*line).and_modify(|e| *e = e.filled_from(*info)).or_insert(*info);
    }
    for line in sheet.filter_hidden.rows() {
        lines.entry(line).or_insert_with(|| LineInfo { hidden: true, ..LineInfo::default() });
    }
    lines
        .into_iter()
        .filter_map(|(line, info)| {
            let hidden = info.hidden || sheet.filter_hidden.contains(line);
            let style = info.style.filter(|s| *s != StyleId::DEFAULT).map(|s| styles.get(s).clone());
            let outline = info.outline.min(7);
            let custom = info.custom && info.size.is_some();
            let size = info.size.map(|px| (f64::from(px.clamp(0.0, 546.0)) * 75.0).round() as i64);
            let content = hidden || outline > 0 || info.collapsed || style.is_some() || custom || size.is_some();
            content.then_some((line, hidden, outline, info.collapsed, custom, style, size))
        })
        .collect()
}

#[test]
fn a_filter_hidden_row_that_also_has_a_height_comes_back_as_the_filters() {
    // Seed 30, reduced: the sales sample, a bigger font, a top-1 filter on Total — which hides rows
    // 4..9 — and (in the original fuzz sequence) a sort of I1:M7. Row 6 is the sample's tall header,
    // so one of the rows the filter hides also carries a height. The file stores that row as a single
    // hidden="1" element with the height on it; the reader moved a row into the filter bitmap only
    // when its line info was nothing but hidden, so row 6 came back as a hand-hidden line-map row
    // and the bitmap lost it: six rows hidden before the save, five after, and Clear Filter would
    // have left row 6 hidden for good.
    //
    // The sort step now sorts only visible rows: sorting a range holding filter-hidden
    // rows is refused by design, but the sort's band materialization is what puts the
    // tall row's height into the line map the round-trip must preserve. The property
    // under test is the save/reload round-trip, not the sort itself.
    let mut s = session();
    s.execute("file.new", json!({"sample": "sales"})).expect("the sales sample");
    s.execute("home.increaseFontSize", json!({})).expect("a bigger font");
    s.execute("home.rowHeight", json!({"rows": "7:7", "height": 22})).expect("row 7 gets the tall header's height");
    s.execute("data.filterBy", json!({"column": "I", "top": {"count": 1}})).expect("a top-1 filter on Total");
    s.execute("data.sort", json!({"header": false, "keys": [{"column": "A", "order": "asc"}], "orientation": "rows", "range": "A1:B3"}))
        .expect("a sort of visible rows only");

    let before = workbook(&s);
    let sheet = before.active().expect("sheet");
    assert_eq!(sheet.filter_hidden.rows().collect::<Vec<u32>>(), (4..=9).collect::<Vec<u32>>(), "the filter hides rows 4..9");
    // The tall row's height may live in the line map or parked in the filter's saved map;
    // either store serves the same line (kept_rows merges them), so accept both.
    let row6_size = sheet.rows.get(&6).and_then(|i| i.size).or_else(|| sheet.filter_hidden.saved().get(&6).and_then(|i| i.size));
    assert_eq!(row6_size, Some(22.0), "and row 6 is the tall header row too");

    let after = reload(&before);
    let sheet = after.active().expect("sheet");
    assert_eq!(sheet.filter_hidden.rows().collect::<Vec<u32>>(), (4..=9).collect::<Vec<u32>>(), "the same rows are the filter's after the reload");
    assert!(sheet.rows.iter().all(|(r, info)| !info.hidden || !(4..=9).contains(&r)), "no filtered row came back as a hand-hidden one");
    assert_eq!(kept_rows(before.active().expect("sheet"), &before.styles), kept_rows(sheet, &after.styles), "rows differ after reload");
}

#[test]
fn a_sheet_copied_under_its_own_filter_keeps_its_rows_through_a_save() {
    // Seed 173, as the shrinker reduced it: a sheet copied onto itself, a filter, a table, another
    // sheet, an autofill, a second table, a three-step undo, and a second filter. The copy's
    // filtered rows came back different: the copy had taken the filter's hidden-row state and the
    // undo had restored line info over it, so what the file wrote for those rows was not what the
    // sheet in memory said they were.
    let mut s = session();
    s.execute("file.new", json!({"sample": "grades"})).expect("the grades sample");
    s.execute("sheet.move", json!({"copy": true, "sheet": 0, "to": 0})).ok();
    s.execute("data.filter", json!({})).ok();
    s.execute("insert.table", json!({"header": true, "name": "Data", "range": "D2:F7"})).ok();
    s.execute("home.insertSheet", json!({"name": "Summary"})).ok();
    s.execute("edit.autoFill", json!({"mode": "alternate", "source": "I21:L21", "target": "I21:M27"})).ok();
    s.execute("insert.table", json!({"header": false, "range": "C23:C25"})).ok();
    s.execute("edit.undo", json!({"steps": 3})).ok();
    s.execute("data.filterBy", json!({"column": "G", "top": {"count": 2}})).ok();

    let before = workbook(&s);
    let after = reload(&before);
    for (x, y) in before.sheets.iter().zip(&after.sheets) {
        assert_eq!(kept_rows(x, &before.styles), kept_rows(y, &after.styles), "{}: rows differ after reload", x.name);
    }
}

#[test]
fn rows_hidden_by_hand_beside_a_filter_survive_a_save() {
    // Seed 9 of the 200 x 200 soak, as the shrinker reduced it to four steps: two rows inserted, a
    // block of rows hidden by hand, then a custom filter on another column. What the file wrote for
    // the hidden rows was not what the sheet in memory said.
    let mut s = session();
    s.execute("file.new", json!({"sample": "sales"})).expect("the sales sample");
    s.execute("home.insertRows", json!({"rows": "2:3"})).ok();
    s.execute("selection.set", json!({"range": "I12:M15"})).ok();
    s.execute("home.hideRows", json!({})).ok();
    s.execute("data.filterBy", json!({"column": "D", "custom": {"op": ">", "value": "46593"}})).ok();

    let before = workbook(&s);
    let after = reload(&before);
    for (x, y) in before.sheets.iter().zip(&after.sheets) {
        assert_eq!(kept_rows(x, &before.styles), kept_rows(y, &after.styles), "{}: rows differ after reload", x.name);
    }
}

#[test]
fn a_row_the_filter_hides_keeps_its_style_when_its_height_is_set_while_hidden() {
    // Seed 71 of the 200 x 200 soak (2026-12-29): a whole-row style (0%) on row 3, a filter
    // that hides row 3 (the style parks in the filter's saved map), then a height set on the
    // hidden row (a line-map entry of its own). Save/reload must give back the one row the
    // sheet means — hidden, styled, custom height — and clearing the filter must keep both
    // halves instead of the parked style overwriting the height set while hidden.
    let mut s = session();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Fruit", "Qty"], ["Apple", 2], ["Banana", 3]]})).expect("values");
    s.execute("selection.set", json!({"range": "3:3"})).expect("whole row 3");
    s.execute("home.numberFormat", json!({"format": "Percentage"})).expect("row style");
    s.execute("data.filter", json!({"range": "A1:B3"})).expect("filter");
    s.execute("data.filterBy", json!({"column": "A", "values": ["Apple"]})).expect("hide Banana");
    s.execute("selection.set", json!({"range": "3:3"})).expect("hidden row 3");
    s.execute("home.rowHeight", json!({"height": 30})).expect("height while hidden");

    let before = workbook(&s);
    let after = reload(&before);
    for (x, y) in before.sheets.iter().zip(&after.sheets) {
        assert_eq!(kept_rows(x, &before.styles), kept_rows(y, &after.styles), "{}: rows differ after reload", x.name);
    }

    // Clearing the filter gives the row back with the height set while it was hidden *and*
    // the style it parked: neither half wins whole.
    s.execute("data.clearFilter", json!({})).expect("clear filter");
    let cleared = workbook(&s);
    let sh = cleared.active().expect("sheet");
    let kept = kept_rows(sh, &cleared.styles);
    let row3 = kept.iter().find(|(line, ..)| *line == 2).expect("row 3 keeps a line");
    assert!(!row3.1, "row 3 is visible again: {row3:?}");
    assert!(row3.5.is_some(), "row 3 keeps its parked style: {row3:?}");
    assert_eq!(row3.6, Some(30 * 75), "row 3 keeps the height set while hidden: {row3:?}");
}
