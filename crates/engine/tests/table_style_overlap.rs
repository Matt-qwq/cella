//! Two commands, two contracts:
//!
//! - `insert.table` creates a table and refuses *every* overlap with an existing table,
//!   changing nothing (it never restyles, and never resets a style to the default).
//! - `home.formatAsTable` (the Home gallery, which sends only `style`) restyles the whole
//!   table when its target -- an explicit range, or the selection as it stands, judged
//!   before any expansion to a current region -- lies wholly inside one table: a sub-range,
//!   a single cell, or the table whole. Only `style` changes; name, columns, filter, values
//!   and the cells' own formats stay. A target crossing a table's edge or meeting several
//!   tables is refused like a creation attempt.
//!
//! Refusals carry the canonical English message; the UI shows it in Chinese through its
//! `tr_error` dictionary, whose key this text is.

use cella_engine::Session;
use cella_engine::core::CellRef;
use serde_json::json;

fn sales() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Item", "Qty"], ["x", 7], ["y", 8]]})).expect("values");
    s.execute("insert.table", json!({"range": "A1:B3", "header": true, "name": "Sales"})).expect("Sales table");
    s
}

fn two_tables() -> Session {
    let mut s = sales();
    s.execute("range.setValues", json!({"range": "D1", "values": [["Prod", "Amt"], ["p", 3], ["q", 4]]})).expect("Orders values");
    s.execute("insert.table", json!({"range": "D1:E3", "header": true, "name": "Orders"})).expect("Orders table");
    s
}

fn table(s: &Session, name: &str) -> cella_engine::model::Table {
    s.doc().expect("document").wb.sheet(0).expect("sheet").tables.iter().find(|t| t.name == name).unwrap_or_else(|| panic!("table {name}")).clone()
}

fn set_style(s: &mut Session, style: &str) {
    s.execute("table.style", json!({"table": "Sales", "style": style})).expect("set Sales style");
}

fn style_id(s: &Session, cell: &str) -> u32 {
    let d = s.doc().expect("document");
    let sh = d.wb.sheet(0).expect("sheet");
    sh.style_id(CellRef::parse(cell).expect("cell")).0
}

fn cell_text(s: &Session, cell: &str) -> String {
    let d = s.doc().expect("document");
    let sh = d.wb.sheet(0).expect("sheet");
    sh.value(CellRef::parse(cell).expect("cell")).display()
}

/// The refusal keeps the canonical English sentence verbatim: it is the dictionary key the
/// UI translates from (`tr_error`), so no translation can drift from it.
fn assert_overlap_refused(err: &cella_engine::EngineError) {
    assert_eq!(err.to_string(), "A table can't overlap another table.");
}

fn table_count(s: &Session) -> usize {
    s.doc().expect("document").wb.sheet(0).expect("sheet").tables.len()
}

/// The Home gallery sends only `{style}` with the selection as the range, so a single-cell
/// cursor inside a table is the everyday path: it restyles, and nothing else about the
/// table (or the filtered sheet under it) moves.
#[test]
fn restyles_from_single_cell_inside_table_and_preserves_filter_values_and_flags() {
    let mut s = sales();
    // Format semantics of the cells themselves, and a table option flag.
    s.execute("home.bold", json!({"range": "B2"})).expect("bold B2");
    s.execute("table.bandedColumns", json!({"table": "Sales", "on": true})).expect("banded columns");
    // A live filter on the table's quantity column hides the "y" row.
    s.execute("selection.set", json!({"range": "A2"})).expect("selection");
    s.execute("data.filterBy", json!({"range": "A1:B3", "column": "B", "values": ["7"]})).expect("filter Qty = 7");
    let before = table(&s, "Sales");
    let bold_before = style_id(&s, "B2");
    {
        let d = s.doc().expect("document");
        let sh = d.wb.sheet(0).expect("sheet");
        assert!(sh.is_row_hidden(2), "the filter hid the y/8 row first");
        assert!(before.filter_button, "filter button was on");
    }

    // Cursor on one cell inside the table, then pick a new style (the gallery's call).
    s.execute("selection.set", json!({"range": "B2"})).expect("cursor in table");
    let out = s.execute("home.formatAsTable", json!({"style": "TableStyleLight9"})).expect("restyling from inside the table");
    assert_eq!(out["table"], "Sales", "the existing table is reported, not a new one");
    assert_eq!(out["range"], "A1:B3");

    let after = table(&s, "Sales");
    assert_eq!(after.style, "TableStyleLight9", "only the style changed");
    assert_eq!(after.range, before.range, "range preserved");
    assert_eq!(after.columns.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Item", "Qty"], "column names preserved");
    assert_eq!(after.filter, before.filter, "table filter criteria preserved");
    assert_eq!(after.filter_button, before.filter_button, "filter button preserved");
    assert_eq!(after.banded_cols, before.banded_cols, "style-option flags preserved");
    assert_eq!(after.banded_rows, before.banded_rows);
    assert_eq!(after.header_row, before.header_row);
    assert_eq!(after.totals_row, before.totals_row);
    assert_eq!(cell_text(&s, "A2"), "x", "values preserved");
    assert_eq!(cell_text(&s, "B3"), "8", "values preserved");
    assert_eq!(style_id(&s, "B2"), bold_before, "the cell's own format is untouched");
    let d = s.doc().expect("document");
    let sh = d.wb.sheet(0).expect("sheet");
    assert!(sh.is_row_hidden(2), "the filtered row stays hidden");
    assert_eq!(sh.tables.len(), 1, "no second table was created");
}

/// A selection that is only part of the table still restyles the whole table.
#[test]
fn restyles_from_a_subrectangle_selection_inside_the_table() {
    let mut s = sales();
    s.execute("selection.set", json!({"range": "A1:A2"})).expect("sub-rectangle selection");
    s.execute("home.formatAsTable", json!({"style": "TableStyleLight9"})).expect("restyle from a sub-selection");
    let t = table(&s, "Sales");
    assert_eq!(t.style, "TableStyleLight9");
    assert_eq!(t.range.a1(), "A1:B3", "the whole table keeps its range");
    assert_eq!(table_count(&s), 1);
}

/// The original selection is judged before any expansion: a cursor cell inside the table
/// restyles it even when the surrounding current region has grown past the table's edge.
#[test]
fn single_cell_inside_table_restyles_even_when_region_grows_past_it() {
    let mut s = sales();
    s.execute("range.setValues", json!({"range": "C1", "values": [["H"], ["1"], ["2"]]})).expect("adjacent data");
    s.execute("selection.set", json!({"range": "B2"})).expect("cursor in table");
    s.execute("home.formatAsTable", json!({"style": "TableStyleLight9"})).expect("restyle by cursor cell");
    assert_eq!(table(&s, "Sales").style, "TableStyleLight9");
    assert_eq!(table_count(&s), 1, "no table was built over the grown region");
}

/// Explicit-range forms of the same restyle, through Format as Table only.
#[test]
fn explicit_range_wholly_inside_table_restyles_the_whole_table() {
    let mut s = sales();
    let out = s.execute("home.formatAsTable", json!({"range": "A2:B3", "style": "TableStyleDark1"})).expect("restyle by sub-range");
    assert_eq!(out["table"], "Sales");
    assert_eq!(out["range"], "A1:B3", "the whole table is reported, not the sub-range");
    assert_eq!(table(&s, "Sales").style, "TableStyleDark1");
    assert_eq!(table_count(&s), 1);
}

#[test]
fn exact_matching_range_only_restyles_via_home() {
    let mut s = sales();
    let out = s.execute("home.formatAsTable", json!({"range": "A1:B3", "style": "TableStyleDark1"})).expect("exact-range restyle");
    assert_eq!(out["table"], "Sales", "the existing name is kept, not auto-named");
    assert_eq!(table(&s, "Sales").style, "TableStyleDark1");
    assert_eq!(table_count(&s), 1);
}

#[test]
fn single_cell_range_inside_table_restyles_via_home() {
    let mut s = sales();
    s.execute("home.formatAsTable", json!({"range": "B2", "style": "TableStyleLight1"})).expect("single-cell restyle");
    assert_eq!(table(&s, "Sales").style, "TableStyleLight1");
    assert_eq!(table_count(&s), 1);
}

/// Creation refuses every overlap -- whole table, single cell, sub-range, cross-edge --
/// and leaves the existing table bit-for-bit alone.
#[test]
fn insert_table_refuses_every_overlap_and_changes_nothing() {
    let mut s = sales();
    set_style(&mut s, "TableStyleLight9");
    for range in ["A1:B3", "B2", "A1:A2", "B2:C4"] {
        let err = s
            .execute("insert.table", json!({"range": range, "style": "TableStyleDark1", "header": true}))
            .expect_err("creation over a table is refused");
        assert_overlap_refused(&err);
    }
    let t = table(&s, "Sales");
    assert_eq!(t.style, "TableStyleLight9", "refused creations never restyle");
    assert_eq!(t.range.a1(), "A1:B3");
    assert_eq!(table_count(&s), 1);
}

/// The old shared-implementation trap: an explicit create with no `style` must not reset
/// an existing table to the default style on its way to being refused.
#[test]
fn insert_table_without_style_never_resets_existing_style() {
    let mut s = sales();
    set_style(&mut s, "TableStyleLight9");
    let err = s.execute("insert.table", json!({"range": "A1:B3"})).expect_err("creation over the table is refused");
    assert_overlap_refused(&err);
    assert_eq!(table(&s, "Sales").style, "TableStyleLight9", "the default style was not applied");
}

/// Crossing the edge is a refusal on the Format-as-Table path too, explicit or selected.
#[test]
fn partly_overlapping_format_as_table_is_refused() {
    let mut s = sales();
    let err = s.execute("home.formatAsTable", json!({"range": "B2:C4", "style": "TableStyleLight9"})).expect_err("cross-edge range refused");
    assert_overlap_refused(&err);
    s.execute("selection.set", json!({"range": "B2:C3"})).expect("cross-edge selection");
    let err = s.execute("home.formatAsTable", json!({"style": "TableStyleLight9"})).expect_err("cross-edge selection refused");
    assert_overlap_refused(&err);
    assert_eq!(table(&s, "Sales").style, "TableStyleMedium2", "refusals changed nothing");
    assert_eq!(table_count(&s), 1);
}

/// With several tables on the sheet, a cursor in one restyles only that one.
#[test]
fn restyling_one_of_two_tables_leaves_the_other_alone() {
    let mut s = two_tables();
    s.execute("selection.set", json!({"range": "E2"})).expect("cursor in Orders");
    s.execute("home.formatAsTable", json!({"style": "TableStyleDark2"})).expect("restyle Orders from inside it");
    assert_eq!(table(&s, "Orders").style, "TableStyleDark2");
    let sales_t = table(&s, "Sales");
    assert_eq!(sales_t.style, "TableStyleMedium2", "Sales was not restyled");
    assert_eq!(sales_t.range.a1(), "A1:B3");
    assert_eq!(table(&s, "Orders").range.a1(), "D1:E3");
}

/// One target meeting two tables cannot be a restyle of either, on either command.
#[test]
fn range_spanning_two_tables_is_refused() {
    let mut s = two_tables();
    let err = s.execute("home.formatAsTable", json!({"range": "A1:E3", "style": "TableStyleLight9"})).expect_err("spanning range refused (home)");
    assert_overlap_refused(&err);
    let err = s
        .execute("insert.table", json!({"range": "A1:E3", "style": "TableStyleLight9", "header": true}))
        .expect_err("spanning range refused (insert)");
    assert_overlap_refused(&err);
    assert_eq!(table(&s, "Sales").style, "TableStyleMedium2");
    assert_eq!(table(&s, "Orders").style, "TableStyleMedium2");
    assert_eq!(table_count(&s), 2);
}

/// The restyle is one undoable edit step, like table.style.
#[test]
fn restyle_undoes_and_redoes_as_one_step() {
    let mut s = sales();
    s.execute("selection.set", json!({"range": "B2"})).expect("cursor in table");
    s.execute("home.formatAsTable", json!({"style": "TableStyleLight9"})).expect("restyle");
    assert_eq!(table(&s, "Sales").style, "TableStyleLight9");
    s.execute("edit.undo", json!({})).expect("undo");
    let t = table(&s, "Sales");
    assert_eq!(t.style, "TableStyleMedium2", "undo restores the old style");
    assert_eq!(t.name, "Sales", "undo keeps the table itself");
    s.execute("edit.redo", json!({})).expect("redo");
    assert_eq!(table(&s, "Sales").style, "TableStyleLight9", "redo reapplies the style");
}

/// Away from any table, both commands still build tables as before.
#[test]
fn plain_range_still_creates_a_table() {
    let mut s = sales();
    s.execute("range.setValues", json!({"range": "G1", "values": [["H1", "H2"], ["a", 1]]})).expect("values");
    let out = s
        .execute("home.formatAsTable", json!({"range": "G1:H2", "style": "TableStyleLight9", "header": true}))
        .expect("a plain range still becomes a table");
    assert_eq!(out["range"], "G1:H2");
    assert_ne!(out["table"], "Sales");
    s.execute("range.setValues", json!({"range": "J1", "values": [["H1", "H2"], ["a", 1]]})).expect("values");
    let out = s.execute("insert.table", json!({"range": "J1:K2", "style": "TableStyleLight9", "header": true})).expect("insert builds a plain table");
    assert_eq!(out["range"], "J1:K2");
    assert_eq!(table(&s, "Sales").style, "TableStyleMedium2", "the existing table is untouched");
    assert_eq!(table_count(&s), 3);
}
