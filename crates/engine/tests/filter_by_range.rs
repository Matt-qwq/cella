//! `data.filterBy` can name the table range a first filter belongs to, so a filter button on a
//! table does not install the sheet filter at wherever the active selection happens to be.

use std::sync::Arc;

use cella_engine::Session;
use cella_engine::model::FilterCriterion;
use serde_json::json;

fn hidden_rows(s: &Session) -> Vec<u32> {
    let d = s.doc().expect("document");
    let sh = d.wb.sheet(0).expect("sheet");
    (0..=3).filter(|r| sh.is_row_hidden(*r)).collect()
}

fn one_table(selection: &str) -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Name", "Qty"], ["a", 1], ["b", 2]]})).expect("values");
    s.execute("insert.table", json!({"range": "A1:B3", "header": true, "name": "Sales"})).expect("table");
    // The table now spans rows 0..=3: header, two data rows, totals. Its filter range is A1:B3.
    s.execute("table.totalRow", json!({"table": "Sales", "on": true})).expect("totals row");
    s.execute("selection.set", json!({"range": selection})).expect("selection");
    s
}

fn two_tables(selection: &str) -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Name", "Qty"], ["a", 1], ["b", 2]]})).expect("Sales values");
    s.execute("insert.table", json!({"range": "A1:B3", "header": true, "name": "Sales"})).expect("Sales");
    s.execute("table.totalRow", json!({"table": "Sales", "on": true})).expect("Sales totals");
    s.execute("range.setValues", json!({"range": "D1", "values": [["Name", "Qty"], ["c", 3], ["d", 4]]})).expect("Orders values");
    s.execute("insert.table", json!({"range": "D1:E3", "header": true, "name": "Orders"})).expect("Orders");
    s.execute("selection.set", json!({"range": selection})).expect("selection");
    s
}

#[test]
fn explicit_range_binds_the_filter_button_table_and_excludes_its_totals() {
    let mut s = two_tables("D2:E2");
    let before = s.doc().expect("document").undo.len();
    // The active selection sits in Orders; the range names Sales's header-to-data range.
    s.execute("data.filterBy", json!({"range": "A1:B3", "column": "B", "values": ["1"]})).expect("the range binds Sales");
    {
        let d = s.doc().expect("document");
        let sh = d.wb.sheet(0).expect("sheet");
        let af = sh.autofilter.as_ref().expect("Sales gets the sheet filter");
        assert_eq!(af.range.a1(), "A1:B3", "header through the last data row, without the totals row");
        assert_eq!(af.criteria.len(), 1, "the criterion is applied");
        assert_eq!(af.criteria.first().map(|(off, _)| *off), Some(1), "column B is the second column of the range");
        assert!(sh.is_row_hidden(2), "b/2 is hidden by the filter");
        assert!(!sh.is_row_hidden(1), "a/1 stays visible");
        assert!(!sh.is_row_hidden(3), "the totals row is outside the filter range");
        let t2 = sh.tables.iter().find(|t| t.name == "Orders").expect("Orders");
        assert!(t2.filter.is_empty(), "the table under the selection was not filtered");
        assert!(t2.filter_button, "and keeps its own filter button");
    }
    assert_eq!(s.doc().expect("document").undo.len(), before + 1, "installing and filtering is one undo step");
    s.execute("edit.undo", json!({})).expect("undo");
    {
        let d = s.doc().expect("document");
        let sh = d.wb.sheet(0).expect("sheet");
        assert!(sh.autofilter.is_none(), "undo removes the filter the command installed");
        assert!(hidden_rows(&s).is_empty(), "and gives the hidden row back");
    }
    s.execute("edit.redo", json!({})).expect("redo");
    {
        let d = s.doc().expect("document");
        let sh = d.wb.sheet(0).expect("sheet");
        assert_eq!(sh.autofilter.as_ref().map(|a| a.range.a1()), Some("A1:B3".to_string()), "redo restores the filter");
        assert!(sh.is_row_hidden(2), "and hides the row again");
    }
}

#[test]
fn a_range_may_name_the_active_sheet_but_not_another_one() {
    let mut s = one_table("A2");
    s.execute("data.filterBy", json!({"range": "Sheet1!A1:B3", "column": "B", "values": ["1"]})).expect("same-sheet prefix");
    let d = s.doc().expect("document");
    let sh = d.wb.sheet(0).expect("sheet");
    assert_eq!(sh.autofilter.as_ref().map(|a| a.range.a1()), Some("A1:B3".to_string()));
    assert!(sh.is_row_hidden(2));
}

#[test]
fn an_invalid_or_mismatched_range_leaves_no_filter_or_history() {
    for range in ["not-a-range", "A1:B2", "A1:B4", "D1:E2", "Other!A1:B3"] {
        let mut s = one_table("A2");
        let before = s.doc().expect("document").undo.len();
        s.execute("data.filterBy", json!({"range": range, "column": "A", "values": ["a"]}))
            .expect_err("the range does not name this table's filter range");
        let d = s.doc().expect("document");
        let sh = d.wb.sheet(0).expect("sheet");
        assert!(sh.autofilter.is_none(), "{range}: no filter may be installed");
        assert!(hidden_rows(&s).is_empty(), "{range}: no row may be hidden");
        assert!(sh.tables[0].filter.is_empty(), "{range}: the table keeps no criteria");
        assert_eq!(d.undo.len(), before, "{range}: a failed command adds no undo step");
    }
}

#[test]
fn a_mismatched_range_leaves_an_existing_filter_alone() {
    let mut s = two_tables("A2:B2");
    s.execute("data.filterBy", json!({"column": "B", "values": ["1"]})).expect("filter Sales from the selection");
    let before_af = s.doc().expect("document").wb.sheet(0).and_then(|sh| sh.autofilter.clone());
    let before_hidden = hidden_rows(&s);
    let before_undo = s.doc().expect("document").undo.len();
    assert!(before_af.is_some(), "Sales's filter exists before the bad call");
    // The range names Orders; the existing AutoFilter belongs to Sales. The call must not retarget or
    // overwrite Sales's rule.
    s.execute("data.filterBy", json!({"range": "D1:E3", "column": "B", "values": ["2"]}))
        .expect_err("the range does not match the existing AutoFilter");
    let d = s.doc().expect("document");
    let sh = d.wb.sheet(0).expect("sheet");
    assert_eq!(sh.autofilter, before_af, "the existing filter's range and criteria are untouched");
    assert_eq!(hidden_rows(&s), before_hidden, "its rows stay exactly as they were");
    assert_eq!(d.undo.len(), before_undo, "the failed command adds no history");
    assert!(sh.tables.iter().find(|t| t.name == "Orders").expect("Orders").filter.is_empty(), "Orders is not touched");
}

#[test]
fn omitting_range_still_installs_from_the_selection() {
    let mut s = one_table("A2");
    s.execute("data.filterBy", json!({"column": "B", "values": ["1"]})).expect("no range");
    let d = s.doc().expect("document");
    let sh = d.wb.sheet(0).expect("sheet");
    assert_eq!(sh.autofilter.as_ref().map(|a| a.range.a1()), Some("A1:B3".to_string()), "the omitted range keeps the selection path");
    assert!(sh.is_row_hidden(2));
}

#[test]
fn an_explicit_range_refuses_a_table_that_already_carries_a_local_filter() {
    let mut s = two_tables("A2");
    let before_undo = s.doc().expect("document").undo.len();
    {
        let d = s.doc_mut().expect("document");
        let wb = Arc::make_mut(&mut d.wb);
        let sh = wb.sheet_mut(0).expect("sheet");
        assert!(sh.autofilter.is_none(), "the sheet has no live filter yet");
        let orders = sh.tables.iter_mut().find(|t| t.name == "Orders").expect("Orders");
        // An un-promoted table filter, as a second filtered table comes back from a file.
        orders.filter = vec![(1, FilterCriterion::Values { values: vec!["3".to_string()], blanks: false })];
    }
    let local_before =
        s.doc().expect("document").wb.sheet(0).expect("sheet").tables.iter().find(|t| t.name == "Orders").expect("Orders").filter.clone();
    let err = s
        .execute("data.filterBy", json!({"range": "D1:E3", "column": "E", "values": ["4"]}))
        .expect_err("the table's own criteria must not be silently overwritten");
    assert!(err.to_string().contains("already carries a filter"), "{err}");
    let d = s.doc().expect("document");
    let sh = d.wb.sheet(0).expect("sheet");
    assert!(sh.autofilter.is_none(), "no filter is installed");
    assert!(hidden_rows(&s).is_empty(), "no row is hidden");
    let orders = sh.tables.iter().find(|t| t.name == "Orders").expect("Orders");
    assert_eq!(orders.filter, local_before, "the table's local criteria are untouched");
    assert_eq!(d.undo.len(), before_undo, "a refused command adds no history");
}
