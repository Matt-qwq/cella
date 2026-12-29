//! Table (ListObject) operation matrix: every structural operation is run against an
//! independent copy of the same table fixture, and after the operation three things are
//! pinned — the table's range as the model holds it (`tables[0].range`), the recalculated
//! values a human computes by hand (structured reference, totals row, and an ordinary
//! `=SUM(C2:C4)` over the data area), and an unrelated control cell that no operation may
//! touch.
//!
//! The fixture is the implementation's own table surface, the same one
//! `crates/engine/src/tests.rs` (`tables_and_structured_refs`) and
//! `table_total_row_last_row.rs` build with: `insert.table` over `A1:C4` (header row plus
//! three data rows, columns Item/Qty/Amount), `table.totalRow` on (which appends the
//! totals row, so the table range becomes `A1:C5`), and `table.totalFunction` sum on Qty
//! and Amount, giving totals B5=10 and C5=60. Structured references are supported
//! (`=SUM(Sales[Amount])`, `=Sales[[#Totals],[Amount]]`, `=SUBTOTAL(109,Sales[Amount])`
//! in the totals cells), so the fixture uses them rather than falling back to plain
//! ranges; one plain range reference is kept beside them on purpose, because a plain
//! reference is rewritten by coordinate while a structured one resolves through the
//! table — the pair separates "the range moved" from "the table moved".
//!
//! Outside the table: E1 `=SUM(Sales[Amount])` (structured), E2 `=SUM(C2:C4)` (ordinary),
//! G1 `42` and G2 `=G1+8` (controls that no table operation names, so they must survive
//! every case unchanged — at their shifted coordinates where the operation shifts them).
//!
//! Typing into the empty row directly below a table grows it by that row (Excel's
//! auto-expansion), in the same edit as the typed value — for a table *without* a
//! totals row. With a totals row the row below the data is the totals row itself
//! (the range's last row), so typing there overwrites a totals cell and never
//! expands, and typing below the totals row is not next to the data area either;
//! `typing_below_totals_…` pins that refusal on purpose.
//!
//! Typing into the empty column directly right of a table grows it by that column in
//! the same edit — the typed header text names it when the header row itself was
//! typed, otherwise the shared header rule generates `ColumnN`, written back into
//! the header cell. The totals row, a non-text header typing, and a strip that
//! already holds values beside the table are the pinned refusals.

use cella_engine::Session;
use cella_engine::core::{CellRef, Value};
use serde_json::json;

/// The shared fixture. With `totals`, the table is `A1:C5` (totals row appended);
/// without, it is `A1:C4` — the shape the auto-expansion case needs, where the row
/// below the data is the row an expanding table would claim.
fn fixture(totals: bool) -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Item", "Qty", "Amount"], ["a", 2, 10], ["b", 3, 20], ["c", 5, 30]]}))
        .expect("fixture values");
    s.execute("insert.table", json!({"range": "A1:C4", "header": true, "name": "Sales"})).expect("insert table");
    if totals {
        s.execute("table.totalRow", json!({"table": "Sales", "on": true})).expect("totals row");
        s.execute("table.totalFunction", json!({"table": "Sales", "column": "Qty", "function": "sum"})).expect("Qty total");
        s.execute("table.totalFunction", json!({"table": "Sales", "column": "Amount", "function": "sum"})).expect("Amount total");
    }
    s.execute("cell.set", json!({"cell": "E1", "input": "=SUM(Sales[Amount])"})).expect("structured ref");
    s.execute("cell.set", json!({"cell": "E2", "input": "=SUM(C2:C4)"})).expect("ordinary ref");
    s.execute("cell.set", json!({"cell": "G1", "input": "42"})).expect("control value");
    s.execute("cell.set", json!({"cell": "G2", "input": "=G1+8"})).expect("control formula");
    // The hand-computed baseline every case starts from: Amount 10+20+30, Qty 2+3+5.
    assert_eq!(table_range(&s), if totals { "A1:C5" } else { "A1:C4" });
    assert_eq!(value(&s, "E1"), Value::Number(60.0), "baseline structured SUM");
    assert_eq!(value(&s, "E2"), Value::Number(60.0), "baseline ordinary SUM");
    assert_control(&s, "G1", "G2");
    s
}

fn run(s: &mut Session, cmd: &str, params: serde_json::Value) {
    s.execute(cmd, params).unwrap_or_else(|e| panic!("{cmd} should run: {e:?}"));
}

fn value(s: &Session, cell: &str) -> Value {
    s.doc().expect("document").wb.active().expect("sheet").value(CellRef::parse(cell).expect("cell ref"))
}

fn num(s: &Session, cell: &str, expected: f64) {
    assert_eq!(value(s, cell), Value::Number(expected), "{cell}");
}

fn formula_of(s: &mut Session, cell: &str) -> String {
    s.execute("cell.get", json!({"cell": cell})).unwrap_or_else(|e| panic!("cell.get {cell}: {e:?}"))["formula"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

fn table_range(s: &Session) -> String {
    s.doc().expect("document").wb.active().expect("sheet").tables[0].range.a1()
}

fn column_names(s: &Session) -> Vec<String> {
    s.doc().expect("document").wb.active().expect("sheet").tables[0].columns.iter().map(|c| c.name.clone()).collect()
}

/// The control pair: a literal and a formula over it, outside every range the cases act
/// on. Coordinates are parameters because deleting column A shifts G to F.
fn assert_control(s: &Session, literal: &str, formula_cell: &str) {
    assert_eq!(value(s, literal), Value::Number(42.0), "{literal} control");
    assert_eq!(value(s, formula_cell), Value::Number(50.0), "{formula_cell} control (=42+8)");
}

// ------------------------------------------------------------------ insert a row

#[test]
fn insert_row_inside_table_expands_range_and_recalcs_refs() {
    let mut s = fixture(true);
    run(&mut s, "home.insertRows", json!({"rows": "3:3"}));
    assert_eq!(table_range(&s), "A1:C6", "one inserted data row grows the table by one");
    assert_eq!(value(&s, "A4"), Value::text("b"), "the old row 3 moved down into the table");

    run(&mut s, "range.setValues", json!({"range": "A3", "values": [["aa", 4, 40]]}));

    assert_eq!(table_range(&s), "A1:C6");
    // Hand-computed: Amount 10+40+20+30, Qty 2+4+3+5.
    num(&s, "E1", 100.0);
    assert_eq!(formula_of(&mut s, "E2"), "=SUM(C2:C5)", "the ordinary range grew with the table");
    num(&s, "E2", 100.0);
    num(&s, "C6", 100.0);
    assert_eq!(formula_of(&mut s, "C6"), "=SUBTOTAL(109,Sales[Amount])", "totals row moved down whole");
    num(&s, "B6", 14.0);
    assert_control(&s, "G1", "G2");
}

// ------------------------------------------------------------------ delete a row

#[test]
fn delete_data_row_shrinks_range_and_totals() {
    let mut s = fixture(true);
    run(&mut s, "home.deleteRows", json!({"rows": "3:3"}));

    assert_eq!(table_range(&s), "A1:C4", "one deleted data row shrinks the table by one");
    assert_eq!(value(&s, "A3"), Value::text("c"), "row c moved up into the deleted row");
    // Hand-computed: Amount 10+30, Qty 2+5.
    num(&s, "E1", 40.0);
    assert_eq!(formula_of(&mut s, "E2"), "=SUM(C2:C3)", "the ordinary range shrank with the table");
    num(&s, "E2", 40.0);
    num(&s, "C4", 40.0);
    assert_eq!(formula_of(&mut s, "C4"), "=SUBTOTAL(109,Sales[Amount])", "totals row moved up whole");
    num(&s, "B4", 7.0);
    assert_control(&s, "G1", "G2");
}

// ------------------------------------------------------------------ typing below the tail expands

#[test]
fn typing_below_table_tail_expands_table_and_undoes_in_one_step() {
    // Excel auto-expansion: one typed value in the empty row directly below the last
    // data row (no totals row on this table) grows the range by that row in the same
    // edit, so the structured SUM follows (60 + 40) while an ordinary `=SUM(C2:C4)`
    // does not grow — a plain reference is coordinates, not the table. One undo step
    // then takes back the range and the value together.
    let mut s = fixture(false);
    run(&mut s, "cell.set", json!({"cell": "C5", "input": "40"}));

    assert_eq!(table_range(&s), "A1:C5", "the typed row below the tail is claimed by the table");
    num(&s, "C5", 40.0);
    assert_eq!(value(&s, "A5"), Value::Empty, "the rest of the claimed row stays empty");
    num(&s, "E1", 100.0);
    assert_eq!(formula_of(&mut s, "E2"), "=SUM(C2:C4)", "an ordinary reference does not follow the table");
    num(&s, "E2", 60.0);
    assert_control(&s, "G1", "G2");

    run(&mut s, "edit.undo", json!({}));
    assert_eq!(table_range(&s), "A1:C4", "one undo step restores the range the expansion took");
    assert_eq!(value(&s, "C5"), Value::Empty, "…and the typed value with it");
    num(&s, "E1", 60.0);
    assert_control(&s, "G1", "G2");
}

#[test]
fn typing_around_a_totals_row_does_not_expand_the_table() {
    // Pinned refusal, by geometry: a totals row is the table range's last row, so the
    // row below the data (the new row's home in a totals-free table) is the totals row
    // itself. Typing on it overwrites the totals label; typing in the row below the
    // totals row is not adjacent to the data area. Neither expands the table, and the
    // SUBTOTAL totals are untouched by the typed values either way.
    let mut s = fixture(true);
    run(&mut s, "cell.set", json!({"cell": "C6", "input": "40"}));

    assert_eq!(table_range(&s), "A1:C5", "below the totals row is outside the table");
    num(&s, "C6", 40.0);
    num(&s, "E1", 60.0);

    run(&mut s, "cell.set", json!({"cell": "A5", "input": "x"}));
    assert_eq!(table_range(&s), "A1:C5", "typing on the totals row overwrites, it does not expand");
    assert_eq!(value(&s, "A5"), Value::text("x"));
    num(&s, "C5", 60.0);
    num(&s, "B5", 10.0);
    num(&s, "E1", 60.0);
    assert_control(&s, "G1", "G2");
}

// ------------------------------------------------------------------ typing right of the table expands

#[test]
fn typing_the_header_right_of_a_table_adds_that_column() {
    // The right-edge analogue of typing below the tail: typing a header name into the
    // empty column directly right of the header row claims that column for the table
    // in the same edit, under the typed name, so the values typed under it afterwards
    // are table data a structured reference can sum by name.
    let mut s = fixture(false);
    run(&mut s, "cell.set", json!({"cell": "D1", "input": "Region"}));

    assert_eq!(table_range(&s), "A1:D4", "the typed header claims the column right of the table");
    assert_eq!(column_names(&s), ["Item", "Qty", "Amount", "Region"]);
    assert_eq!(value(&s, "D1"), Value::text("Region"));

    run(&mut s, "cell.set", json!({"cell": "D2", "input": "7"}));
    run(&mut s, "cell.set", json!({"cell": "H1", "input": "=SUM(Sales[Region])"}));
    num(&s, "D2", 7.0);
    num(&s, "H1", 7.0);
    assert_control(&s, "G1", "G2");
}

#[test]
fn typing_a_data_value_right_of_a_table_adds_a_generated_column_and_undoes_in_one_step() {
    // Typing a data value straight into the column right of the table (no header typed
    // first) also expands it, as in Excel: the new column takes the generated name the
    // shared header rule gives a blank header at that position (Column4 here), written
    // back into the header cell, and one undo step takes back the range, the column,
    // the generated header and the typed value together.
    let mut s = fixture(false);
    run(&mut s, "cell.set", json!({"cell": "D2", "input": "7"}));

    assert_eq!(table_range(&s), "A1:D4");
    assert_eq!(column_names(&s), ["Item", "Qty", "Amount", "Column4"]);
    assert_eq!(value(&s, "D1"), Value::text("Column4"), "the generated name is written into the header cell");
    num(&s, "D2", 7.0);
    run(&mut s, "cell.set", json!({"cell": "H1", "input": "=SUM(Sales[Column4])"}));
    num(&s, "H1", 7.0);

    run(&mut s, "edit.undo", json!({}));
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(table_range(&s), "A1:C4", "one undo step for the expansion itself");
    assert_eq!(column_names(&s), ["Item", "Qty", "Amount"]);
    assert_eq!(value(&s, "D1"), Value::Empty, "the generated header goes with it");
    assert_eq!(value(&s, "D2"), Value::Empty, "…and the typed value");
    num(&s, "E1", 60.0);
    assert_control(&s, "G1", "G2");
}

#[test]
fn typing_a_duplicate_header_right_of_a_table_takes_the_suffix() {
    // A typed header that repeats a column name takes the shared rule's suffix (Qty2),
    // and the header cell is renamed to match, so names stay unique and the cell and
    // the column never disagree.
    let mut s = fixture(false);
    run(&mut s, "cell.set", json!({"cell": "D1", "input": "Qty"}));

    assert_eq!(table_range(&s), "A1:D4");
    assert_eq!(column_names(&s), ["Item", "Qty", "Amount", "Qty2"]);
    assert_eq!(value(&s, "D1"), Value::text("Qty2"));
    assert_control(&s, "G1", "G2");
}

#[test]
fn typing_right_of_a_totals_table_adds_the_column_and_leaves_the_totals_alone() {
    // A data-row value right of a totals table still expands it (unlike typing below,
    // where the totals row blocks the geometry): the new column carries no totals
    // function, its totals-row cell stays empty, and the existing SUBTOTALs keep
    // their values because their columns did not move.
    let mut s = fixture(true);
    run(&mut s, "cell.set", json!({"cell": "D2", "input": "7"}));

    assert_eq!(table_range(&s), "A1:D5");
    assert_eq!(column_names(&s), ["Item", "Qty", "Amount", "Column4"]);
    assert_eq!(value(&s, "D1"), Value::text("Column4"));
    assert_eq!(value(&s, "D5"), Value::Empty, "the new column claims no totals formula");
    num(&s, "B5", 10.0);
    num(&s, "C5", 60.0);
    num(&s, "E1", 60.0);
    assert_control(&s, "G1", "G2");
}

#[test]
fn typing_right_of_a_table_claims_no_column_it_cannot_take_wholly() {
    // Refusals, each pinned: a number typed into the header-row slot cannot name a
    // column, so nothing expands and the number sits outside the table; a column whose
    // strip already holds values beside the table is not claimed around them; and the
    // slot right of the totals row is a totals-row cell, not a new data column.
    let mut s = fixture(false);
    run(&mut s, "cell.set", json!({"cell": "D1", "input": "5"}));
    assert_eq!(table_range(&s), "A1:C4", "a numeric header typing expands nothing");
    assert_eq!(column_names(&s), ["Item", "Qty", "Amount"]);
    num(&s, "D1", 5.0);
    assert_control(&s, "G1", "G2");

    let mut s = Session::new();
    s.new_workbook();
    s.execute(
        "range.setValues",
        json!({"range": "A1", "values": [["Item", "Qty", "Amount", ""], ["a", 2, 10, 5], ["b", 3, 20, ""], ["c", 5, 30, ""]]}),
    )
    .expect("fixture values");
    s.execute("insert.table", json!({"range": "A1:C4", "header": true, "name": "Sales"})).expect("insert table");
    run(&mut s, "cell.set", json!({"cell": "D3", "input": "7"}));
    assert_eq!(table_range(&s), "A1:C4", "D2 already holds a value beside the table, so the column is not claimed");
    num(&s, "D3", 7.0);
    num(&s, "D2", 5.0);

    let mut s = fixture(true);
    run(&mut s, "cell.set", json!({"cell": "D5", "input": "99"}));
    assert_eq!(table_range(&s), "A1:C5", "right of the totals row is not a data column");
    num(&s, "D5", 99.0);
    num(&s, "C5", 60.0);
    assert_control(&s, "G1", "G2");
}

// ------------------------------------------------------------------ delete the first column

#[test]
fn deleting_first_column_shifts_table_left_and_refs_follow() {
    let mut s = fixture(true);
    run(&mut s, "home.deleteColumns", json!({"cols": "A:A"}));

    // The table now occupies A:B; everything outside it shifted one column left too.
    assert_eq!(table_range(&s), "A1:B5");
    assert_eq!(column_names(&s), ["Qty", "Amount"]);
    assert_eq!(value(&s, "A1"), Value::text("Qty"));
    // The structured reference resolves by name, so its text is unchanged and its
    // coordinates followed the column: E1 -> D1.
    assert_eq!(formula_of(&mut s, "D1"), "=SUM(Sales[Amount])");
    num(&s, "D1", 60.0);
    assert_eq!(formula_of(&mut s, "D2"), "=SUM(B2:B4)", "the ordinary range followed Amount to column B");
    num(&s, "D2", 60.0);
    // Totals: Amount (now B) 60, Qty (now A) 10; the "Total" label column was deleted.
    num(&s, "B5", 60.0);
    num(&s, "A5", 10.0);
    assert_control(&s, "F1", "F2");
}

// ------------------------------------------------------------------ rename a column

#[test]
fn renaming_column_rewrites_structured_references() {
    let mut s = fixture(true);
    run(&mut s, "cell.set", json!({"cell": "C1", "input": "TotalAmount"}));

    assert_eq!(table_range(&s), "A1:C5", "a rename never moves the table");
    assert_eq!(column_names(&s), ["Item", "Qty", "TotalAmount"]);
    assert_eq!(formula_of(&mut s, "E1"), "=SUM(Sales[TotalAmount])", "the outside structured ref follows the header");
    num(&s, "E1", 60.0);
    assert_eq!(formula_of(&mut s, "C5"), "=SUBTOTAL(109,Sales[TotalAmount])", "the totals row's own structured ref follows too");
    num(&s, "C5", 60.0);
    assert_eq!(formula_of(&mut s, "E2"), "=SUM(C2:C4)", "the ordinary coordinate ref is untouched by a rename");
    num(&s, "E2", 60.0);
    assert_control(&s, "G1", "G2");
}

// ------------------------------------------------------------------ sort the data

#[test]
fn sorting_table_data_keeps_range_and_totals() {
    let mut s = fixture(true);
    // Sort the table's data area (header + data rows, totals row excluded — sorting a
    // range that includes the totals row would sort it in as a data row).
    run(&mut s, "data.sort", json!({"range": "A1:C4", "header": true, "keys": [{"column": "C", "order": "desc"}]}));

    assert_eq!(table_range(&s), "A1:C5", "sorting moves data rows, never the header or totals");
    assert_eq!(column_names(&s), ["Item", "Qty", "Amount"]);
    assert_eq!(value(&s, "A2"), Value::text("c"));
    num(&s, "C2", 30.0);
    assert_eq!(value(&s, "A3"), Value::text("b"));
    num(&s, "C3", 20.0);
    assert_eq!(value(&s, "A4"), Value::text("a"));
    num(&s, "C4", 10.0);
    num(&s, "C5", 60.0);
    num(&s, "B5", 10.0);
    num(&s, "E1", 60.0);
    num(&s, "E2", 60.0);
    assert_control(&s, "G1", "G2");
}

#[test]
fn sorting_whole_table_range_keeps_totals_row_at_bottom() {
    // The whole-range form of the case above: naming the table's full A1:C5 (totals
    // row included) still never sorts the totals row in as data — `do_sort` splits it
    // off exactly as the in-table quick sort's data range does. Descending by Amount
    // separates the two readings: sorted in, the 60 total would land first.
    let mut s = fixture(true);
    run(&mut s, "data.sort", json!({"range": "A1:C5", "header": true, "keys": [{"column": "C", "order": "desc"}]}));

    assert_eq!(table_range(&s), "A1:C5");
    assert_eq!(value(&s, "A2"), Value::text("c"));
    num(&s, "C2", 30.0);
    assert_eq!(value(&s, "A3"), Value::text("b"));
    num(&s, "C3", 20.0);
    assert_eq!(value(&s, "A4"), Value::text("a"));
    num(&s, "C4", 10.0);
    assert_eq!(formula_of(&mut s, "C5"), "=SUBTOTAL(109,Sales[Amount])", "the totals row stayed at the bottom, formula and all");
    num(&s, "C5", 60.0);
    num(&s, "B5", 10.0);
    num(&s, "E1", 60.0);
    num(&s, "E2", 60.0);
    assert_control(&s, "G1", "G2");
}

// ------------------------------------------------------------------ filter, then delete

#[test]
fn filtered_table_deleting_selected_rows_removes_only_visible() {
    let mut s = fixture(true);
    // Row-1 copies of the ordinary ref and the control formula: a whole-row delete of
    // rows 2:4 would take the row-2 originals (E2, G2) with the deleted visible row —
    // whole-row semantics, the same exemption filter_matrix documents. The row-1
    // copies are the controls that must survive.
    run(&mut s, "cell.set", json!({"cell": "F1", "input": "=SUM(C2:C4)"}));
    run(&mut s, "cell.set", json!({"cell": "H1", "input": "=G1+8"}));

    run(&mut s, "selection.set", json!({"cell": "A1"}));
    run(&mut s, "data.filterBy", json!({"column": "A", "values": ["a"]}));
    {
        let sh = s.doc().expect("document").wb.active().expect("sheet");
        assert!(!sh.is_row_filtered(1), "Excel row 2 (a) stays visible");
        assert!(sh.is_row_filtered(2) && sh.is_row_filtered(3), "Excel rows 3-4 (b, c) are filter-hidden");
        // SUBTOTAL in the totals row reads visible rows only; SUM reads them all.
        assert_eq!(sh.value(CellRef::parse("C5").unwrap()), Value::Number(10.0), "totals see only row a");
    }
    num(&s, "E1", 60.0);
    num(&s, "F1", 60.0);

    // The ribbon gesture from filter_matrix: select the data rows, delete rows.
    // Only the visible row is deleted; the hidden rows move up whole (filter_matrix's
    // whole-line exemption), contents and hidden state intact.
    run(&mut s, "selection.set", json!({"range": "2:4"}));
    run(&mut s, "home.deleteRows", json!({}));

    assert_eq!(table_range(&s), "A1:C4", "the table shrinks by the one visible row, not by three");
    {
        let sh = s.doc().expect("document").wb.active().expect("sheet");
        assert_eq!(sh.autofilter.as_ref().map(|a| a.range.a1()), Some("A1:C3".to_string()));
        assert!(sh.is_row_filtered(1) && sh.is_row_filtered(2), "b and c moved up whole and stay filter-hidden");
    }
    assert_eq!(value(&s, "A2"), Value::text("b"));
    num(&s, "C2", 20.0);
    assert_eq!(value(&s, "A3"), Value::text("c"));
    num(&s, "C3", 30.0);
    // No visible data rows remain, so the visible-only SUBTOTAL totals read 0…
    num(&s, "C4", 0.0);
    num(&s, "B4", 0.0);
    // …while the plain SUM over the column still reads every data row: 20+30.
    num(&s, "E1", 50.0);
    assert_eq!(formula_of(&mut s, "F1"), "=SUM(C2:C3)", "the ordinary range shrank by the one deleted row");
    num(&s, "F1", 50.0);
    assert_eq!(value(&s, "E2"), Value::Empty, "E2 sat in the deleted visible whole row");
    assert_control(&s, "G1", "H1");
}

// ------------------------------------------------------------------ ordinary SUM over the area, after edits

#[test]
fn ordinary_sum_over_table_area_recalcs_after_insert_and_delete() {
    let mut s = fixture(true);
    run(&mut s, "home.insertRows", json!({"rows": "3:3"}));
    run(&mut s, "range.setValues", json!({"range": "A3", "values": [["aa", 4, 40]]}));
    assert_eq!(formula_of(&mut s, "E2"), "=SUM(C2:C5)");
    num(&s, "E2", 100.0);

    // Deleting old row b (now Excel row 4) brings the ordinary range back to C2:C4,
    // reading a + aa + c = 10+40+30.
    run(&mut s, "home.deleteRows", json!({"rows": "4:4"}));

    assert_eq!(table_range(&s), "A1:C5", "insert plus delete nets back to the original range");
    assert_eq!(formula_of(&mut s, "E2"), "=SUM(C2:C4)");
    num(&s, "E2", 80.0);
    num(&s, "E1", 80.0);
    num(&s, "C5", 80.0);
    num(&s, "B5", 11.0);
    assert_control(&s, "G1", "G2");
}
