use std::sync::Arc;

use cella_engine::Session;
use cella_engine::core::{CellRef, MAX_COLS, MAX_ROWS, RangeRef};
use cella_ui_egui::SheetApp;
use cella_ui_egui::command_fit::{self, BUDGET_CELLS, WHITELIST};
use egui::os::OperatingSystem;
use egui::{Event, Key, vec2};
use serde_json::{Value as Json, json};

fn blank() -> Session {
    let mut session = Session::new();
    session.new_workbook();
    session
}

fn set_values(session: &mut Session, range: &str, values: Json) {
    session.execute("range.setValues", json!({"range": range, "values": values})).expect("the synthetic values are accepted");
}

fn select(session: &mut Session, range: &str) {
    session.execute("selection.set", json!({"range": range})).expect("the selection is accepted");
}

/// A tiny numeric block with a header row: every whitelisted family has a reason to apply.
fn sample() -> Session {
    let mut session = blank();
    set_values(&mut session, "A1", json!([["Region", "Q1"], ["East", 10], ["West", 20]]));
    select(&mut session, "A1:B3");
    session
}

fn table_session() -> Session {
    let mut session = sample();
    session.execute("insert.table", json!({"range": "A1:B3", "header": true})).expect("the sample becomes a table");
    select(&mut session, "A1:B3");
    session
}

const ALL_APPLY: [(&str, bool); 5] =
    [("formulas.autoSum", true), ("insert.table", true), ("home.formatAsTable", true), ("insert.pivotTable", true), ("home.conditionalFormat", true)];

const NONE_APPLY: [(&str, bool); 5] = [
    ("formulas.autoSum", false),
    ("insert.table", false),
    ("home.formatAsTable", false),
    ("insert.pivotTable", false),
    ("home.conditionalFormat", false),
];

/// Checks each listed command's fit independently. Tests that differ per command spell out the five
/// entries; the shared shape/budget/protection gates use the two constants above.
fn assert_flags(session: &Session, expected: &[(&str, bool)], context: &str) {
    let fit = command_fit::evaluate(session);
    for &(id, expected) in expected {
        assert_eq!(fit.is_applicable(id), expected, "{context}: {id}");
    }
}

#[test]
fn whitelist_is_exact_and_excluded_ids_never_apply() {
    let session = sample();
    let fit = command_fit::evaluate(&session);
    for id in WHITELIST {
        assert!(fit.is_applicable(id), "the sample block should support {id}");
        assert!(command_fit::is_whitelisted(id), "{id} is whitelisted");
        assert!(cella_engine::find_command(id).is_some(), "{id} is a registered command");
    }

    for id in [
        "insert.chart",
        "insert.chartRecommendations",
        "insert.recommendedCharts",
        "insert.recommendedPivotTables",
        "insert.sparkline",
        "data.analyzeData",
        "review.smartLookup",
        "home.clearRules",
        "formulas.autoSum.extra",
        "dialog:cfQuick",
    ] {
        assert!(!command_fit::is_whitelisted(id), "{id} is not on the whitelist");
        assert!(!fit.is_applicable(id), "{id} must never receive a marker");
    }
}

#[test]
fn shapes_and_empty_workbooks_are_fail_closed() {
    let no_document = Session::new();
    assert_flags(&no_document, &NONE_APPLY, "no document");

    let mut empty = blank();
    select(&mut empty, "A1:B2");
    assert_flags(&empty, &NONE_APPLY, "empty cells");

    let baseline = sample();
    assert_flags(&baseline, &ALL_APPLY, "header + numeric data baseline");

    let mut single = sample();
    select(&mut single, "B2");
    assert_flags(&single, &NONE_APPLY, "single cell inside a used range");

    let mut full_rows = sample();
    select(&mut full_rows, "1:3");
    assert_flags(&full_rows, &NONE_APPLY, "full rows");

    let mut full_cols = sample();
    select(&mut full_cols, "A:B");
    assert_flags(&full_cols, &NONE_APPLY, "full columns");

    let mut multiple = sample();
    select(&mut multiple, "A1:B2,D1:E2");
    assert_flags(&multiple, &NONE_APPLY, "multiple selection areas");
}

#[test]
fn budget_is_fifty_thousand_cells() {
    let mut session = blank();
    set_values(&mut session, "A1", json!([["Region", "Q1"], ["East", 10], ["West", 20]]));

    assert_eq!(BUDGET_CELLS, 50_000);

    // 2 columns × 25,000 rows: exactly the budget, and every family has data at the top.
    select(&mut session, "A1:B25000");
    assert_flags(&session, &ALL_APPLY, "exactly 50,000 cells");

    // One row over the budget must not be walked and must mark nothing.
    select(&mut session, "A1:B25001");
    assert_flags(&session, &NONE_APPLY, "50,002 cells");

    // Far over both the budget and the chart hard cap.
    select(&mut session, "A1:AZ50000");
    assert_flags(&session, &NONE_APPLY, "1,300,000 cells");
}

#[test]
fn numeric_commands_and_table_commands_have_distinct_prerequisites() {
    let mut text = blank();
    set_values(&mut text, "A1", json!([["Name", "City"], ["East", "West"]]));
    select(&mut text, "A1:B2");
    let fit = command_fit::evaluate(&text);
    assert!(!fit.is_applicable("formulas.autoSum"), "text has no numeric cell");
    assert!(fit.is_applicable("insert.table"));
    assert!(fit.is_applicable("home.formatAsTable"));
    assert!(fit.is_applicable("insert.pivotTable"), "text headers plus a text data row are a source");
    assert!(fit.is_applicable("home.conditionalFormat"));

    let mut numeric = blank();
    set_values(&mut numeric, "A1", json!([[1, 2], [3, 4]]));
    select(&mut numeric, "A1:B2");
    let fit = command_fit::evaluate(&numeric);
    assert!(fit.is_applicable("formulas.autoSum"));
}

#[test]
fn a_header_only_selection_has_no_pivot_data_row() {
    let mut session = blank();
    set_values(&mut session, "A1", json!([["Region", "Q1"]]));
    select(&mut session, "A1:B1");
    let fit = command_fit::evaluate(&session);

    assert!(!fit.is_applicable("formulas.autoSum"));
    assert!(!fit.is_applicable("insert.pivotTable"), "there is no data row below the header");

    // These commands only need a non-empty rectangular selection; a header row is content.
    assert!(fit.is_applicable("insert.table"));
    assert!(fit.is_applicable("home.formatAsTable"));
    assert!(fit.is_applicable("home.conditionalFormat"));
}

#[test]
fn pivot_requires_a_header_in_every_column_and_a_nonempty_data_row() {
    let valid = sample();
    assert!(command_fit::evaluate(&valid).is_applicable("insert.pivotTable"));

    let mut missing_header = blank();
    set_values(&mut missing_header, "A1", json!([["", "Q1"], ["East", 10]]));
    select(&mut missing_header, "A1:B2");
    assert!(!command_fit::evaluate(&missing_header).is_applicable("insert.pivotTable"));

    let mut blank_header = blank();
    set_values(&mut blank_header, "A1", json!([["  ", "Q1"], ["East", 10]]));
    select(&mut blank_header, "A1:B2");
    assert!(!command_fit::evaluate(&blank_header).is_applicable("insert.pivotTable"));

    let mut no_data = blank();
    set_values(&mut no_data, "A1", json!([["Region", "Q1"]]));
    select(&mut no_data, "A1:B3");
    assert!(!command_fit::evaluate(&no_data).is_applicable("insert.pivotTable"));

    let mut data_row = blank();
    set_values(&mut data_row, "A1", json!([["Region", "Q1"], ["East", 10], ["West", 20]]));
    select(&mut data_row, "A1:B3");
    assert!(command_fit::evaluate(&data_row).is_applicable("insert.pivotTable"));
}

#[test]
fn table_commands_respect_existing_tables_autofilter_and_nonempty_data() {
    let mut existing = sample();
    assert_flags(&existing, &ALL_APPLY, "before any table");
    existing.execute("insert.table", json!({"range": "A1:B3", "header": true})).expect("the sample becomes a table");
    select(&mut existing, "A1:B3");
    assert_flags(
        &existing,
        &[
            ("formulas.autoSum", true),
            ("insert.table", false),
            ("home.formatAsTable", true),
            ("insert.pivotTable", true),
            ("home.conditionalFormat", true),
        ],
        "selection is the existing table whole: creation is refused, restyling it is not",
    );

    let mut filtered = blank();
    set_values(&mut filtered, "A1", json!([["A", "B", "C"], ["x", 1, 2], ["y", 3, 4], ["z", 5, 6]]));
    select(&mut filtered, "A1:C4");
    filtered.execute("data.filter", json!({"range": "A1:B4"})).expect("an AutoFilter is installed without criteria");
    select(&mut filtered, "B2:C3");
    assert_flags(
        &filtered,
        &[
            ("formulas.autoSum", true),
            ("insert.table", false),
            ("home.formatAsTable", false),
            ("insert.pivotTable", true),
            ("home.conditionalFormat", true),
        ],
        "a partial AutoFilter overlap refuses only the table commands",
    );

    // The same AutoFilter completely contains this selection: there is no overlap conflict.
    select(&mut filtered, "B2:B3");
    assert_flags(&filtered, &ALL_APPLY, "the AutoFilter contains the whole selection");

    let mut empty = blank();
    select(&mut empty, "A1:B2");
    assert_flags(&empty, &NONE_APPLY, "empty cells support no command");
}

#[test]
fn hidden_filtered_protected_and_structural_cases_are_fail_closed() {
    let mut hidden_row = sample();
    hidden_row.execute("home.hideRows", json!({"rows": "2:2"})).expect("row 2 hides");
    select(&mut hidden_row, "A1:B3");
    assert_flags(&hidden_row, &NONE_APPLY, "selection contains a hidden row");

    let mut hidden_col = sample();
    hidden_col.execute("home.hideColumns", json!({"cols": "B:B"})).expect("column B hides");
    select(&mut hidden_col, "A1:B3");
    assert_flags(&hidden_col, &NONE_APPLY, "selection contains a hidden column");

    let mut filtered = sample();
    filtered.execute("data.filter", json!({"range": "A1:B3"})).expect("the sample range gets a filter");
    filtered.execute("data.filterBy", json!({"column": "A", "values": ["East"]})).expect("the filter hides the West row");
    select(&mut filtered, "A1:B3");
    assert_flags(&filtered, &NONE_APPLY, "the sheet has an applied filter hiding a selected row");

    let mut sheet_protected = sample();
    sheet_protected.execute("review.protectSheet", json!({})).expect("the sheet protects");
    assert_flags(&sheet_protected, &NONE_APPLY, "the sheet is protected");

    let mut book_protected = sample();
    book_protected.execute("review.protectWorkbook", json!({})).expect("the workbook structure protects");
    assert_flags(&book_protected, &NONE_APPLY, "the workbook structure is protected");

    let mut merged = sample();
    merged.execute("home.mergeCells", json!({"range": "A1:B1"})).expect("the header row merges");
    select(&mut merged, "A1:B3");
    assert_flags(&merged, &NONE_APPLY, "the selection intersects a merged range");

    let mut array = sample();
    select(&mut array, "A1:B3");
    array.execute("cell.set", json!({"cell": "A1", "input": "=1", "array": true})).expect("the selection becomes a legacy array formula");
    select(&mut array, "A1:B3");
    assert_flags(&array, &NONE_APPLY, "the selection holds an array anchor");
}

#[test]
fn chart_sheets_and_other_active_sheets_are_not_eligible() {
    let mut chart = sample();
    let response = chart.execute("insert.chart", json!({"type": "column", "at": "D2"})).expect("a chart is inserted from the sample selection");
    let id = response["chart"].as_u64().expect("the chart response carries its id");
    chart.execute("chart.moveToSheet", json!({"chart": id})).expect("the chart moves to its own sheet");
    assert!(chart.active().expect("document").wb.active().expect("active sheet").is_chart_sheet());
    assert_flags(&chart, &NONE_APPLY, "the active sheet is a chart sheet");

    let mut switched = sample();
    assert_flags(&switched, &ALL_APPLY, "worksheet selection before switching");
    switched.execute("home.insertSheet", json!({"name": "Second"})).expect("a second worksheet is added and activated");
    assert_flags(&switched, &NONE_APPLY, "the new active worksheet has only a single-cell selection");
    switched.execute("sheet.activate", json!({"sheet": 0})).expect("the first worksheet activates again");
    select(&mut switched, "A1:B3");
    assert_flags(&switched, &ALL_APPLY, "the original worksheet selection is valid again");
}

#[test]
fn cache_is_keyed_by_document_revision_sheet_and_full_selection() {
    let mut session = sample();
    let ctx = egui::Context::default();

    let first = command_fit::cached(&session, &ctx);
    assert!(first.is_applicable("formulas.autoSum"));
    for _ in 0..3 {
        let again = command_fit::cached(&session, &ctx);
        assert!(Arc::ptr_eq(&first, &again), "same session state reuses one cached result");
    }

    select(&mut session, "A1");
    let single = command_fit::cached(&session, &ctx);
    assert!(!Arc::ptr_eq(&first, &single), "a changed selection is a new key");
    assert!(!single.is_applicable("formulas.autoSum"));

    select(&mut session, "A1:B3");
    let valid = command_fit::cached(&session, &ctx);
    assert!(!Arc::ptr_eq(&single, &valid));
    assert!(valid.is_applicable("formulas.autoSum"));

    // A revision-changing edit outside the selection keeps the selection but must be a new key.
    let selection_before_edit = session.active().expect("document").selection.clone();
    session.execute("home.bold", json!({"range": "D1", "on": true})).expect("a format edit outside the selection");
    assert_eq!(session.active().expect("document").selection, selection_before_edit);
    let after_edit = command_fit::cached(&session, &ctx);
    assert!(!Arc::ptr_eq(&valid, &after_edit), "a changed document revision is a new key");
    assert!(after_edit.is_applicable("formulas.autoSum"));

    // A new active sheet changes the sheet index/identity even when the selection is gone.
    session.execute("home.insertSheet", json!({"name": "Second"})).expect("a second sheet becomes active");
    let new_sheet = command_fit::cached(&session, &ctx);
    assert!(!Arc::ptr_eq(&after_edit, &new_sheet), "a new active sheet is a new key");
    assert!(!new_sheet.is_applicable("formulas.autoSum"));

    session.execute("sheet.activate", json!({"sheet": 0})).expect("the worksheet activates again");
    select(&mut session, "A1:B3");
    let back = command_fit::cached(&session, &ctx);
    assert!(!Arc::ptr_eq(&after_edit, &back));
    assert!(back.is_applicable("formulas.autoSum"));

    // The active cell is part of the complete selection, not only the range list.
    session.execute("selection.set", json!({"range": "A1:B3", "active": "B3"})).expect("the active cell moves within the range");
    let moved_active = command_fit::cached(&session, &ctx);
    assert!(!Arc::ptr_eq(&back, &moved_active), "a changed active cell is a new key");
    assert!(moved_active.is_applicable("formulas.autoSum"));
}

#[test]
fn evaluate_and_cache_are_read_only() {
    let session = sample();
    let before_uid = session.active().expect("document").uid;
    let before_revision = session.active().expect("document").revision;
    let before_workbook = session.active().expect("document").wb.clone();
    let before_selection = session.active().expect("document").selection.clone();
    let before_journal = session.journal.clone();
    let before_undo = session.active().expect("document").undo.len();
    let before_redo = session.active().expect("document").redo.len();
    let before_dirty = session.active().expect("document").is_dirty();

    let fit = command_fit::evaluate(&session);
    assert!(fit.is_applicable("formulas.autoSum"));
    let ctx = egui::Context::default();
    let first = command_fit::cached(&session, &ctx);
    let second = command_fit::cached(&session, &ctx);
    assert!(Arc::ptr_eq(&first, &second));

    let after = session.active().expect("document");
    assert_eq!(after.uid, before_uid);
    assert_eq!(after.revision, before_revision);
    assert!(Arc::ptr_eq(&after.wb, &before_workbook), "the workbook is not replaced");
    assert_eq!(after.selection, before_selection, "the selection is untouched");
    assert_eq!(session.journal, before_journal, "no command is journaled");
    assert_eq!(after.undo.len(), before_undo, "no undo step is added");
    assert_eq!(after.redo.len(), before_redo, "the redo stack is untouched");
    assert_eq!(session.active().expect("document").is_dirty(), before_dirty, "the document is not dirtied");
}

#[test]
fn table_selection_marks_non_table_commands_and_pivot_uses_the_table_range() {
    let mut inside = table_session();
    assert_flags(
        &inside,
        &[
            ("formulas.autoSum", true),
            ("insert.table", false),
            ("home.formatAsTable", true),
            ("insert.pivotTable", true),
            ("home.conditionalFormat", true),
        ],
        "selection is the existing table whole: restyle applies, creation does not",
    );

    // The pivot source is the table at the active cell, even when the selection is a smaller block.
    select(&mut inside, "A1:A2");
    assert_flags(
        &inside,
        &[
            ("formulas.autoSum", false),
            ("insert.table", false),
            ("home.formatAsTable", true),
            ("insert.pivotTable", true),
            ("home.conditionalFormat", true),
        ],
        "a partial text selection wholly inside an existing table restyles it, creation still refused",
    );

    // A table elsewhere in the sheet no longer vetoes commands on an unrelated selection.
    let mut elsewhere = sample();
    set_values(&mut elsewhere, "D1", json!([["Key", "Value"], ["a", 1], ["b", 2]]));
    elsewhere.execute("insert.table", json!({"range": "D1:E3", "header": true})).expect("a second table is created elsewhere");
    select(&mut elsewhere, "A1:B3");
    assert_flags(
        &elsewhere,
        &[
            ("formulas.autoSum", true),
            ("insert.table", true),
            ("home.formatAsTable", true),
            ("insert.pivotTable", true),
            ("home.conditionalFormat", true),
        ],
        "a table outside the selection must not clear the markers",
    );
}

#[test]
fn filter_and_array_or_spill_outside_selection_do_not_clear_markers() {
    let mut filter_outside = sample();
    set_values(&mut filter_outside, "D5", json!([["Key", "Value"], ["keep", 1], ["drop", 2], ["keep", 3], ["drop", 4]]));
    filter_outside.execute("data.filter", json!({"range": "D5:E9"})).expect("the filter range is installed");
    filter_outside.execute("data.filterBy", json!({"column": "D", "values": ["keep"]})).expect("the filter hides rows outside the selection");
    select(&mut filter_outside, "A1:B3");
    assert_flags(
        &filter_outside,
        &[
            ("formulas.autoSum", true),
            ("insert.table", true),
            ("home.formatAsTable", true),
            ("insert.pivotTable", true),
            ("home.conditionalFormat", true),
        ],
        "an applied filter outside the selection must not clear the markers",
    );

    let mut array_outside = sample();
    select(&mut array_outside, "D1:E2");
    array_outside.execute("cell.set", json!({"cell": "D1", "input": "=1", "array": true})).expect("a legacy array outside the selection");
    assert!(
        array_outside.active().expect("document").wb.active().expect("sheet").cells.has_array_anchors(),
        "the legacy array anchor exists outside the selection"
    );
    select(&mut array_outside, "A1:B3");
    assert_flags(&array_outside, &ALL_APPLY, "a legacy array outside the selection must not clear the markers");

    let mut spill_outside = sample();
    spill_outside.execute("cell.set", json!({"cell": "D1", "input": "=SEQUENCE(2)"})).expect("a dynamic spill outside the selection");
    assert!(
        !spill_outside.active().expect("document").wb.active().expect("sheet").spill_ranges.is_empty(),
        "the dynamic array actually spills outside the selection"
    );
    select(&mut spill_outside, "A1:B3");
    assert_flags(&spill_outside, &ALL_APPLY, "a dynamic spill outside the selection must not clear the markers");
}

#[test]
fn array_and_spill_inside_selection_stay_fail_closed() {
    let mut spill_inside = blank();
    spill_inside.execute("cell.set", json!({"cell": "D1", "input": "=SEQUENCE(2)"})).expect("a dynamic spill inside the selection");
    assert!(
        !spill_inside.active().expect("document").wb.active().expect("sheet").spill_ranges.is_empty(),
        "the dynamic array actually spills in the selection"
    );
    select(&mut spill_inside, "D1:D2");
    assert_flags(&spill_inside, &NONE_APPLY, "the selection contains spilled cells");

    let mut array_inside = blank();
    set_values(&mut array_inside, "A1", json!([[1, 2], [3, 4], [5, 6]]));
    select(&mut array_inside, "A1:B3");
    array_inside.execute("cell.set", json!({"cell": "A1", "input": "=1", "array": true})).expect("a legacy array over the selection");
    assert!(
        array_inside.active().expect("document").wb.active().expect("sheet").cells.has_array_anchors(),
        "the legacy array anchor exists in the selection"
    );
    select(&mut array_inside, "A1:B3");
    assert_flags(&array_inside, &NONE_APPLY, "the selection contains a legacy array anchor");
}

#[test]
fn pivot_trims_trailing_empty_columns_to_the_used_range() {
    let mut trailing = sample();
    select(&mut trailing, "A1:C3");
    let fit = command_fit::evaluate(&trailing);
    assert!(
        fit.is_applicable("insert.pivotTable"),
        "the engine intersects the multi-cell selection with the used range A1:B3 before reading headers and data"
    );

    let mut outside = blank();
    select(&mut outside, "D1:E2");
    assert!(!command_fit::evaluate(&outside).is_applicable("insert.pivotTable"), "an empty selection is not a pivot source");
}

#[test]
fn bottom_row_room_checks_follow_the_engine_for_autosum_and_tables() {
    let mut auto_ok = blank();
    set_values(&mut auto_ok, "A1048575", json!([[1, 2]]));
    select(&mut auto_ok, "A1048575:B1048575");
    assert!(command_fit::evaluate(&auto_ok).is_applicable("formulas.autoSum"), "the totals row at row 1048576 still fits");

    let mut auto_blocked = blank();
    set_values(&mut auto_blocked, "A1048576", json!([[1, 2]]));
    select(&mut auto_blocked, "A1048576:B1048576");
    assert!(
        !command_fit::evaluate(&auto_blocked).is_applicable("formulas.autoSum"),
        "a non-empty last selected row would need a totals row beyond MAX_ROWS"
    );

    let mut table_header = blank();
    set_values(&mut table_header, "A1048575", json!([["H1", "H2"], [1, 2]]));
    select(&mut table_header, "A1048575:B1048576");
    let fit = command_fit::evaluate(&table_header);
    assert!(fit.is_applicable("insert.table"), "existing text headers mean no row shift at the bottom");
    assert!(fit.is_applicable("home.formatAsTable"));

    let mut table_shift_blocked = blank();
    set_values(&mut table_shift_blocked, "A1", json!([[1, 2], [3, 4]]));
    set_values(&mut table_shift_blocked, "A1048576", json!([["guard", "value"]]));
    select(&mut table_shift_blocked, "A1:B2");
    let fit = command_fit::evaluate(&table_shift_blocked);
    assert!(!fit.is_applicable("insert.table"), "without a header row the shift would push the occupied last row off the sheet");
    assert!(!fit.is_applicable("home.formatAsTable"));
}

#[test]
fn legacy_array_range_intersecting_selection_blocks_table_commands_even_when_anchor_is_outside() {
    let mut session = blank();
    set_values(&mut session, "A1", json!([[1, 2], [3, 4]]));
    select(&mut session, "A1:B2");
    session.execute("cell.set", json!({"cell": "A1", "input": "=1", "array": true})).expect("legacy array A1:B2");
    select(&mut session, "B2:C3");

    assert_flags(&session, &NONE_APPLY, "the selection overlaps the legacy array range B2:C3 while its anchor A1 is outside the selection");
    assert!(
        session.execute("insert.table", json!({})).is_err(),
        "the engine refuses a table over a legacy array range whose anchor is outside the selection"
    );
    assert!(
        session.execute("home.formatAsTable", json!({})).is_err(),
        "the engine refuses format-as-table over a legacy array range whose anchor is outside the selection"
    );
}

#[test]
fn table_commands_ignore_below_obstacles_only_when_the_selection_has_an_inferred_header() {
    let mut below_table = blank();
    set_values(&mut below_table, "A1", json!([["H1", "H2"], ["a", 1]]));
    set_values(&mut below_table, "A5", json!([["Other", "Other2"], ["b", 2]]));
    select(&mut below_table, "A5:B6");
    below_table.execute("insert.table", json!({"range": "A5:B6", "header": true})).expect("a table below the selection");
    select(&mut below_table, "A1:B2");
    assert!(command_fit::evaluate(&below_table).is_applicable("insert.table"));
    assert!(command_fit::evaluate(&below_table).is_applicable("home.formatAsTable"));
    assert!(below_table.execute("insert.table", json!({})).is_ok(), "an inferred header does not shift the table below");

    let mut below_merge = blank();
    set_values(&mut below_merge, "A1", json!([["H1", "H2"], ["a", 1]]));
    select(&mut below_merge, "A5:B5");
    below_merge.execute("home.mergeCells", json!({"range": "A5:B5"})).expect("a merge below the selection");
    select(&mut below_merge, "A1:B2");
    assert!(command_fit::evaluate(&below_merge).is_applicable("insert.table"));
    assert!(command_fit::evaluate(&below_merge).is_applicable("home.formatAsTable"));
    assert!(below_merge.execute("insert.table", json!({})).is_ok(), "an inferred header does not shift the merge below");

    let mut no_header_table = blank();
    set_values(&mut no_header_table, "A1", json!([[1, 2], [3, 4]]));
    set_values(&mut no_header_table, "A5", json!([["Other", "Other2"], ["b", 2]]));
    select(&mut no_header_table, "A5:B6");
    no_header_table.execute("insert.table", json!({"range": "A5:B6", "header": true})).expect("a table below the selection");
    select(&mut no_header_table, "A1:B2");
    assert!(!command_fit::evaluate(&no_header_table).is_applicable("insert.table"), "without an inferred header a table below would be shifted");
    assert!(!command_fit::evaluate(&no_header_table).is_applicable("home.formatAsTable"));
    assert!(no_header_table.execute("insert.table", json!({})).is_err(), "the engine refuses to shift the table below without a header");

    let mut no_header_merge = blank();
    set_values(&mut no_header_merge, "A1", json!([[1, 2], [3, 4]]));
    select(&mut no_header_merge, "A5:B5");
    no_header_merge.execute("home.mergeCells", json!({"range": "A5:B5"})).expect("a merge below the selection");
    select(&mut no_header_merge, "A1:B2");
    assert!(!command_fit::evaluate(&no_header_merge).is_applicable("insert.table"), "without an inferred header a merge below stays blocked");
    assert!(!command_fit::evaluate(&no_header_merge).is_applicable("home.formatAsTable"));

    let mut filter = blank();
    set_values(&mut filter, "A1", json!([["H1", "H2"], ["a", 1]]));
    filter.execute("data.filter", json!({"range": "B1:C2"})).expect("a filter partly overlaps the selection");
    select(&mut filter, "A1:B2");
    assert!(!command_fit::evaluate(&filter).is_applicable("insert.table"), "a partial AutoFilter overlap still blocks an inferred-header selection");
    assert!(filter.execute("insert.table", json!({})).is_err(), "the engine refuses a partial AutoFilter overlap");
}

#[test]
fn fit_matches_actual_commands_for_tables_and_pivots() {
    let mut table = table_session();
    assert!(!command_fit::evaluate(&table).is_applicable("insert.table"));
    assert!(table.execute("insert.table", json!({})).is_err(), "insert.table creates: the engine refuses it over the selection's own existing table");

    let mut pivot_in_table = table_session();
    assert!(command_fit::evaluate(&pivot_in_table).is_applicable("insert.pivotTable"));
    assert!(pivot_in_table.execute("insert.pivotTable", json!({})).is_ok(), "the engine can pivot from the table at the active cell");

    let mut pivot_used = sample();
    select(&mut pivot_used, "A1:C3");
    assert!(command_fit::evaluate(&pivot_used).is_applicable("insert.pivotTable"));
    assert!(pivot_used.execute("insert.pivotTable", json!({})).is_ok(), "the engine trims the trailing empty column before creating the pivot");
}

#[test]
fn format_as_table_restyles_inside_one_table_while_creation_and_crossing_ranges_stay_blocked_ribbon1226() {
    // Inside one existing table — whole table, a sub-rectangle, or a single cell — the
    // style action applies and restyles that table; creation (`insert.table`) stays
    // blocked. A range crossing the table's edge is a genuine overlap for both.
    let mut in_table = table_session();
    for range in ["A1:B3", "A1:A2", "B2"] {
        select(&mut in_table, range);
        let fit = command_fit::evaluate(&in_table);
        assert!(fit.is_applicable("home.formatAsTable"), "{range}: wholly inside one table, the style action applies");
        assert!(!fit.is_applicable("insert.table"), "{range}: creating a table over an existing one stays blocked");
        let restyled = in_table
            .execute("home.formatAsTable", json!({"style": "TableStyleLight1"}))
            .unwrap_or_else(|e| panic!("{range}: restyling the table it sits in should succeed: {e}"));
        assert_eq!(restyled["table"], "Table1", "{range}: the existing table is the one restyled");
        assert_eq!(restyled["range"], "A1:B3", "{range}: the table keeps its range");
        let sheet = in_table.active().expect("document").wb.active().expect("sheet");
        assert_eq!(sheet.tables.len(), 1, "{range}: no second table was created");
        assert_eq!(sheet.tables[0].style, "TableStyleLight1", "{range}: only the style changed");
    }

    select(&mut in_table, "A1:C3");
    let fit = command_fit::evaluate(&in_table);
    assert!(!fit.is_applicable("home.formatAsTable"), "crossing the table edge stays blocked for the style action");
    assert!(!fit.is_applicable("insert.table"), "crossing the table edge stays blocked for creation");
    assert!(in_table.execute("home.formatAsTable", json!({})).is_err(), "the engine refuses a style range that partly overlaps the table");
}

#[test]
fn fit_matches_actual_commands_at_the_bottom_row() {
    let mut auto_ok = blank();
    set_values(&mut auto_ok, "A1048575", json!([[1, 2]]));
    select(&mut auto_ok, "A1048575:B1048575");
    assert!(command_fit::evaluate(&auto_ok).is_applicable("formulas.autoSum"));
    assert!(auto_ok.execute("formulas.autoSum", json!({})).is_ok(), "the block AutoSum totals fit in the last worksheet row");

    let mut auto_blocked = blank();
    set_values(&mut auto_blocked, "A1048576", json!([[1, 2]]));
    select(&mut auto_blocked, "A1048576:B1048576");
    assert!(!command_fit::evaluate(&auto_blocked).is_applicable("formulas.autoSum"));
    assert!(auto_blocked.execute("formulas.autoSum", json!({})).is_err(), "the block AutoSum has no row below the last row");

    let mut table_header = blank();
    set_values(&mut table_header, "A1048575", json!([["H1", "H2"], [1, 2]]));
    select(&mut table_header, "A1048575:B1048576");
    assert!(command_fit::evaluate(&table_header).is_applicable("insert.table"));
    assert!(table_header.execute("insert.table", json!({})).is_ok(), "text headers avoid the row shift and fit at the bottom");

    let mut table_shift = blank();
    set_values(&mut table_shift, "A1048576", json!([[1, 2]]));
    select(&mut table_shift, "A1048576:B1048576");
    assert!(!command_fit::evaluate(&table_shift).is_applicable("insert.table"));
    assert!(table_shift.execute("insert.table", json!({})).is_err(), "inserting a header row would push the last row off the sheet");
}

#[test]
fn cache_releases_the_old_sheet_without_a_document_or_after_a_switch() {
    let ctx = egui::Context::default();
    let mut closed = sample();
    let weak_closed = {
        let doc = closed.active().expect("document");
        Arc::downgrade(doc.wb.sheets.get(doc.wb.active_sheet).expect("sheet"))
    };
    let fit = command_fit::cached(&closed, &ctx);
    assert!(fit.is_applicable("formulas.autoSum"));
    let closed_index = closed.active_index();
    closed.close_document(closed_index);
    assert!(closed.active().is_none(), "closing the only document leaves no active document");
    let empty = command_fit::cached(&closed, &ctx);
    assert!(!empty.is_applicable("formulas.autoSum"));
    assert!(weak_closed.upgrade().is_none(), "the no-document cache clear releases the old sheet Arc");

    let mut switched = sample();
    let weak_old = {
        let doc = switched.active().expect("document");
        Arc::downgrade(doc.wb.sheets.get(doc.wb.active_sheet).expect("sheet"))
    };
    let old_fit = command_fit::cached(&switched, &ctx);
    assert!(old_fit.is_applicable("formulas.autoSum"));
    switched.execute("file.new", json!({})).expect("a second blank document becomes active");
    assert_eq!(switched.documents().len(), 2);
    let new_fit = command_fit::cached(&switched, &ctx);
    assert!(!new_fit.is_applicable("formulas.autoSum"), "the new blank document has no applicable selection");
    assert!(weak_old.upgrade().is_some(), "the old document is still open in the session");
    switched.close_document(0);
    assert_eq!(switched.documents().len(), 1);
    assert!(weak_old.upgrade().is_none(), "the switched-away cache entry was replaced before the old document closed");
}

#[test]
fn pivot_table_source_boundaries_cover_totals_header_and_cell_caps() {
    let mut totals = sample();
    totals.execute("insert.table", json!({"range": "A1:B3", "header": true})).expect("the sample becomes a table");
    totals.execute("table.totalRow", json!({"table": "Table1", "on": true})).expect("the table gains a totals row");
    select(&mut totals, "A1:B2");
    assert!(command_fit::evaluate(&totals).is_applicable("insert.pivotTable"), "a totals row is not the pivot data");
    assert!(totals.execute("insert.pivotTable", json!({})).is_ok(), "the engine pivots a table with a totals row");

    let mut no_header = table_session();
    {
        let doc = no_header.active_mut().expect("document");
        let wb = Arc::make_mut(&mut doc.wb);
        let sheet = Arc::make_mut(&mut wb.sheets[0]);
        sheet.tables[0].header_row = false;
    }
    assert!(!command_fit::evaluate(&no_header).is_applicable("insert.pivotTable"), "a table without its header row is not a pivot source");
    assert!(no_header.execute("insert.pivotTable", json!({})).is_err(), "the engine refuses a pivot source whose table has no header row");

    let mut budget_totals = blank();
    budget_totals.execute("insert.table", json!({"range": "A1:B25000", "header": true})).expect("a 50,000-cell table");
    set_values(&mut budget_totals, "A2", json!([[1, 2]]));
    select(&mut budget_totals, "A1:B2");
    budget_totals.execute("table.totalRow", json!({"table": "Table1", "on": true})).expect("the totals row grows the table to 50,002 cells");
    assert_eq!(
        budget_totals.active().expect("document").wb.active().expect("sheet").tables[0].range.count(),
        50_002,
        "the table range includes the totals row"
    );
    assert!(
        command_fit::evaluate(&budget_totals).is_applicable("insert.pivotTable"),
        "excluding the totals row leaves exactly the 50,000-cell source budget"
    );
    assert!(budget_totals.execute("insert.pivotTable", json!({})).is_ok(), "the engine pivots the exactly-budget table source");

    let mut over_budget = blank();
    over_budget.execute("insert.table", json!({"range": "A1:B25001", "header": true})).expect("a 50,002-cell table");
    set_values(&mut over_budget, "A2", json!([[1, 2]]));
    select(&mut over_budget, "A1:B2");
    assert!(!command_fit::evaluate(&over_budget).is_applicable("insert.pivotTable"), "50,002 source cells exceed the 50,000 budget");

    let mut over_cap = blank();
    over_cap.execute("insert.table", json!({"range": "A1:J1048576", "header": true})).expect("a full-height table over the pivot source cap");
    set_values(&mut over_cap, "A2", json!([[1, 2]]));
    select(&mut over_cap, "A1:B2");
    assert!(!command_fit::evaluate(&over_cap).is_applicable("insert.pivotTable"), "a table source over 10,000,000 cells is not applicable");
    assert!(over_cap.execute("insert.pivotTable", json!({})).is_err(), "the engine refuses a source larger than its 10m-cell cap");
}

#[test]
fn e1_malformed_reversed_and_extreme_ranges_fail_closed() {
    for range in [
        // Reversed row, then reversed column.
        RangeRef { start: CellRef::new(5, 1), end: CellRef::new(1, 2) },
        RangeRef { start: CellRef::new(1, 3), end: CellRef::new(2, 1) },
        // u32 extremes in both directions: count() subtracts start from end, so
        // these must be refused before any height/width arithmetic.
        RangeRef { start: CellRef::new(u32::MAX, u32::MAX), end: CellRef::new(0, 0) },
        RangeRef { start: CellRef::new(0, 0), end: CellRef::new(u32::MAX, u32::MAX) },
    ] {
        let mut session = sample();
        // Struct-literal ranges bypass RangeRef::new normalization, as a
        // deserialized hand-edited file could.
        session.doc_mut().expect("document").selection.ranges = vec![range];
        assert_flags(&session, &NONE_APPLY, &format!("malformed selection {range:?}"));
    }
}

#[test]
fn e1_malformed_out_of_bounds_end_with_inbounds_data_fails_closed() {
    // The data is entirely in bounds and the range is only six cells, so the
    // budget gate cannot be what refuses it: the end cell itself is outside.
    let mut bottom = blank();
    set_values(&mut bottom, "A1048575", json!([["Region", "Q1"], ["East", 10]]));
    bottom.doc_mut().expect("document").selection.ranges = vec![RangeRef { start: CellRef::new(MAX_ROWS - 2, 0), end: CellRef::new(MAX_ROWS, 1) }];
    assert_flags(&bottom, &NONE_APPLY, "one row past the last row, data in bounds");

    let mut right = blank();
    set_values(&mut right, "XFC1", json!([["Region", "Q1"], ["East", 10]]));
    right.doc_mut().expect("document").selection.ranges = vec![RangeRef { start: CellRef::new(0, MAX_COLS - 2), end: CellRef::new(1, MAX_COLS) }];
    assert_flags(&right, &NONE_APPLY, "one column past the last column, data in bounds");
}

#[test]
fn e1_malformed_guard_legal_boundary_still_applies() {
    // The last row and last column themselves are in bounds: the guard must
    // refuse only ends at or past MAX_ROWS/MAX_COLS, not the final cell.
    let mut session = blank();
    set_values(&mut session, "XFC1048574", json!([["Region", "Q1"], ["East", 10]]));
    session.doc_mut().expect("document").selection.ranges =
        vec![RangeRef { start: CellRef::new(MAX_ROWS - 3, MAX_COLS - 2), end: CellRef::new(MAX_ROWS - 1, MAX_COLS - 1) }];
    assert_flags(&session, &ALL_APPLY, "last row and last column are in bounds");
}

#[test]
fn e1_malformed_pivot_table_range_refused_despite_legal_selection() {
    for totals_row in [false, true] {
        let mut session = blank();
        set_values(&mut session, "A1048575", json!([["Region", "Q1"], ["East", 10]]));
        session.execute("insert.table", json!({"range": "A1048575:B1048576", "header": true})).expect("the sample becomes a table");
        select(&mut session, "A1048575:B1048576");
        {
            let doc = session.active_mut().expect("document");
            let wb = Arc::make_mut(&mut doc.wb);
            let sheet = Arc::make_mut(&mut wb.sheets[0]);
            // One row past the last worksheet row. With a totals row the
            // trimmed pivot source lands back on the last row, so only
            // checking the trimmed source would let this through.
            sheet.tables[0].range.end.row = MAX_ROWS;
            sheet.tables[0].totals_row = totals_row;
        }
        let fit = command_fit::evaluate(&session);
        assert!(!fit.is_applicable("insert.pivotTable"), "totals_row={totals_row}: an out-of-bounds table range is no pivot source");
        // The selection itself is legal, so the other families still apply:
        // only the pivot source is refused.
        assert!(fit.is_applicable("home.conditionalFormat"), "totals_row={totals_row}: the legal selection still applies");
    }
}

#[test]
fn fit_matches_actual_commands_for_format_as_table_and_conditional_format() {
    let mut format_ok = sample();
    assert!(command_fit::evaluate(&format_ok).is_applicable("home.formatAsTable"));
    assert!(format_ok.execute("home.formatAsTable", json!({})).is_ok(), "the engine formats the sample selection as a table");
    let mut format_in_table = table_session();
    assert!(
        command_fit::evaluate(&format_in_table).is_applicable("home.formatAsTable"),
        "the selection is the table whole: the style action applies as a restyle"
    );
    let restyled = format_in_table
        .execute("home.formatAsTable", json!({"style": "TableStyleLight1"}))
        .expect("the engine restyles the table the selection covers");
    assert_eq!(restyled["table"], "Table1", "the existing table is restyled, not replaced");
    assert_eq!(restyled["range"], "A1:B3");
    assert_eq!(format_in_table.active().expect("document").wb.active().expect("sheet").tables.len(), 1, "restyling creates no second table");

    // Recommended charts left the UI but the engine command stays (docs/product-scope.md):
    // programmatic execution still inserts the first recommendation, and still refuses
    // a selection without numbers.
    let mut chart_ok = sample();
    assert!(chart_ok.execute("insert.recommendedCharts", json!({})).is_ok(), "the engine inserts the first recommendation for numeric data");
    let mut chart_blocked = blank();
    set_values(&mut chart_blocked, "A1", json!([["Name", "City"], ["East", "West"]]));
    select(&mut chart_blocked, "A1:B2");
    assert!(chart_blocked.execute("insert.recommendedCharts", json!({})).is_err(), "the engine refuses a chart selection without numbers");

    let rule = json!({"type": "cellIs", "operator": "greaterThan", "value": "1", "preset": "lightRedFill"});
    let mut cf_ok = sample();
    assert!(command_fit::evaluate(&cf_ok).is_applicable("home.conditionalFormat"));
    assert!(
        cf_ok.execute("home.conditionalFormat", json!({"range": "A1:B3", "rule": rule.clone()})).is_ok(),
        "the engine adds a real conditional format rule to the sample selection"
    );
    let mut no_document = Session::new();
    assert!(!command_fit::evaluate(&no_document).is_applicable("home.conditionalFormat"));
    assert!(
        no_document.execute("home.conditionalFormat", json!({"range": "A1:B3", "rule": rule})).is_err(),
        "the same real rule command fails without a document"
    );
}

fn stored_cells(session: &Session) -> usize {
    session.active().expect("document").wb.active().expect("active sheet").cells.len()
}

/// Adds plain numeric cells in column A from row 5 down until the active sheet stores exactly
/// `target` cells. The boundary fixtures keep A5 and below free.
fn fill_stored_cells_to(session: &mut Session, target: usize) {
    let existing = stored_cells(session);
    assert!(existing <= target, "the fixture already stores {existing} cells, over the {target} target");
    let mut left = target - existing;
    let mut next_row = 5u32;
    while left > 0 {
        let rows = left.min(2_000);
        let end = next_row + rows as u32 - 1;
        let values: Vec<Vec<u32>> = (0..rows).map(|i| vec![next_row + i as u32]).collect();
        session
            .execute("range.setValues", json!({"range": format!("A{next_row}:A{end}"), "values": values}))
            .expect("the filler values are accepted");
        next_row = end + 1;
        left -= rows;
    }
}

/// A populated block at D1:E3 plus a legacy array at H1:I2 (disjoint), or an array at D1:E2
/// selected in full (intersecting). Both leave column A row 5 onward free for filler cells.
fn array_boundary_session(intersecting: bool) -> Session {
    let mut session = blank();
    if intersecting {
        set_values(&mut session, "D1", json!([[1, 2], [3, 4]]));
        select(&mut session, "D1:E2");
        session.execute("cell.set", json!({"cell": "D1", "input": "=1", "array": true})).expect("legacy array D1:E2");
        select(&mut session, "D1:E2");
    } else {
        set_values(&mut session, "D1", json!([["H1", "H2"], ["a", 1], ["b", 2]]));
        set_values(&mut session, "H1", json!([[1, 2], [3, 4]]));
        select(&mut session, "H1:I2");
        session.execute("cell.set", json!({"cell": "H1", "input": "=1", "array": true})).expect("legacy array H1:I2");
        select(&mut session, "D1:E3");
    }
    session
}

#[test]
fn legacy_array_scan_at_the_exact_budget_marks_a_disjoint_selection() {
    let mut session = array_boundary_session(false);
    fill_stored_cells_to(&mut session, 50_000);
    assert_eq!(stored_cells(&session), 50_000);
    assert_flags(&session, &ALL_APPLY, "exactly 50,000 stored cells with a disjoint legacy array");
}

#[test]
fn legacy_array_scan_at_the_exact_budget_rejects_an_intersecting_selection() {
    let mut session = array_boundary_session(true);
    fill_stored_cells_to(&mut session, 50_000);
    assert_eq!(stored_cells(&session), 50_000);
    assert_flags(&session, &NONE_APPLY, "exactly 50,000 stored cells with an array in the selection");
}

#[test]
fn legacy_array_scan_over_budget_stays_fail_closed() {
    let mut session = array_boundary_session(false);
    fill_stored_cells_to(&mut session, 50_001);
    assert_eq!(stored_cells(&session), 50_001);
    assert_flags(&session, &NONE_APPLY, "50,001 stored cells with a disjoint legacy array fail closed");
}

#[test]
fn legacy_array_scan_does_not_prime_the_page_cache() {
    let mut session = array_boundary_session(false);
    fill_stored_cells_to(&mut session, 500);
    {
        let doc = session.active_mut().expect("document");
        let wb = Arc::make_mut(&mut doc.wb);
        let sheet = Arc::make_mut(&mut wb.sheets[0]);
        assert!(sheet.cells.enable_paging_with_cache(64 << 20), "a temporary page file is created");
    }
    // Prime one band the way the viewport would; the legacy array walk must not load the rest.
    assert!(
        session.active().expect("document").wb.active().expect("active sheet").cells.get(CellRef::new(0, 3)).is_some(),
        "the fixture's D1 is stored"
    );
    let before = session.active().expect("document").wb.active().expect("active sheet").cells.page_cache_stats().expect("the sheet pages");
    let fit = command_fit::evaluate(&session);
    assert!(fit.is_applicable("home.conditionalFormat"), "the disjoint array leaves the selection applicable");
    let after = session.active().expect("document").wb.active().expect("active sheet").cells.page_cache_stats().expect("the sheet pages");
    assert_eq!((after.bytes, after.entries), (before.bytes, before.entries), "the legacy array scan charged nothing to the page cache");
    assert_eq!(
        (after.misses, after.evictions, after.corrupt),
        (before.misses, before.evictions, before.corrupt),
        "the legacy array scan decoded no additional band through the page cache"
    );
}

#[test]
fn selection_budget_precedes_the_command_cell_caps() {
    assert_eq!(BUDGET_CELLS, 50_000);
    let mut session = blank();
    set_values(&mut session, "A1", json!([["H1", "H2"], [1, 2]]));

    select(&mut session, "A1:B25001");
    assert_flags(&session, &NONE_APPLY, "50,002 cells are over the selection budget even though every command cap is higher");

    // One million cells is exactly the recommended-charts cap: without the 50,000-cell gate the
    // numeric selection would reach that branch; the selection gate must reject it first.
    select(&mut session, "A1:J100000");
    assert_flags(&session, &NONE_APPLY, "1,000,000 cells stay rejected before the 1,000,000-cell command cap is consulted");
}

type UiHarness = egui_kittest::Harness<'static, SheetApp>;

fn sheet_harness(session: Session) -> UiHarness {
    let app = SheetApp::new(session, Default::default());
    let mut h = egui_kittest::Harness::builder().with_os(OperatingSystem::Nix).with_size(vec2(1200.0, 800.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        app,
    );
    h.run_steps(2);
    h
}

/// Opens the real command search and types a query whose enabled whitelisted row makes it call
/// `command_fit::cached`, so the active sheet enters the cache.
fn open_search_with_whitelisted_query(h: &mut UiHarness) {
    h.state_mut().open_dialog("commandSearch", json!({}));
    h.run_steps(2);
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name.as_str()), Some("commandSearch"), "the command search opened");
    for ch in "sum".chars() {
        h.input_mut().events.push(Event::Text(ch.to_string()));
        h.run_steps(1);
    }
    h.run_steps(2);
}

#[test]
fn closing_command_search_releases_the_cached_sheet() {
    let session = sample();
    let weak = {
        let doc = session.active().expect("document");
        Arc::downgrade(doc.wb.sheets.get(doc.wb.active_sheet).expect("sheet"))
    };
    let mut h = sheet_harness(session);
    let before_search = weak.strong_count();
    open_search_with_whitelisted_query(&mut h);
    assert!(weak.strong_count() > before_search, "the open command search caches the active sheet");

    h.key_press(Key::Escape);
    h.run_steps(2);
    assert!(h.state().dialog.is_none(), "Escape closes the command search");

    h.state_mut().session.close_document(0);
    assert!(weak.upgrade().is_none(), "closing the search released the cached sheet, so closing the document frees it");
}

#[test]
fn removing_the_search_dialog_programmatically_releases_the_cached_sheet() {
    let session = sample();
    let weak = {
        let doc = session.active().expect("document");
        Arc::downgrade(doc.wb.sheets.get(doc.wb.active_sheet).expect("sheet"))
    };
    let mut h = sheet_harness(session);
    let before_search = weak.strong_count();
    open_search_with_whitelisted_query(&mut h);
    assert!(weak.strong_count() > before_search, "the open command search caches the active sheet");

    h.state_mut().dialog = None;
    h.run_steps(1);
    h.state_mut().session.close_document(0);
    assert!(weak.upgrade().is_none(), "a dialog dismissed outside the search's own keys also releases the cached sheet");
}
