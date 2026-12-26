//! E2b engine characterization for the insert.sparkline command (existing behavior, probed
//! before any quick-analysis product work). These tests document what the engine itself
//! guarantees today: it validates only parameter presence and the location cell reference
//! (with an optional same-sheet prefix), stores the source range verbatim, and replaces an
//! existing sparkline at the same cell. Overwrite protection, source shape, and constant-only
//! source rules therefore belong to the UI applicability gate, not to the engine command.

use cella_engine::Session;
use cella_engine::core::CellRef;
use cella_engine::model::SparklineKind;
use serde_json::json;

fn fixture() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "B2", "values": [[1, 2, 3, 4]]})).expect("fixture values");
    s.execute("selection.set", json!({"range": "B2:E2"})).expect("fixture selection");
    s
}

#[test]
fn default_insert_writes_one_line_sparkline_without_markers_in_one_undo_step() {
    let mut s = fixture();
    let undo_before = s.doc().expect("document").undo.len();
    s.execute("insert.sparkline", json!({"range": "B2:E2", "location": "F2"})).expect("default insert");
    let sh = s.doc().expect("document").wb.sheet(0).expect("sheet");
    assert_eq!(sh.sparklines.len(), 1);
    assert_eq!(sh.sparklines[0].cell, CellRef::parse("F2").expect("F2"));
    assert_eq!(sh.sparklines[0].source, "B2:E2");
    assert_eq!(sh.sparklines[0].kind, SparklineKind::Line);
    assert!(!sh.sparklines[0].markers);
    assert_eq!(s.doc().expect("document").undo.len(), undo_before + 1, "one undo step");
    s.execute("edit.undo", json!({})).expect("undo");
    assert!(s.doc().expect("document").wb.sheet(0).expect("sheet").sparklines.is_empty(), "undo removes the sparkline");
}

#[test]
fn second_insert_at_the_same_cell_replaces_rather_than_refuses() {
    let mut s = fixture();
    s.execute("insert.sparkline", json!({"range": "B2:E2", "location": "F2"})).expect("first insert");
    s.execute("insert.sparkline", json!({"range": "B3:E3", "location": "F2", "type": "column"})).expect("second insert");
    let sh = s.doc().expect("document").wb.sheet(0).expect("sheet");
    assert_eq!(sh.sparklines.len(), 1, "the engine keeps one sparkline per cell by replacement");
    assert_eq!(sh.sparklines[0].source, "B3:E3", "the earlier sparkline is silently replaced");
    assert_eq!(sh.sparklines[0].kind, SparklineKind::Column);
}

#[test]
fn engine_accepts_formula_text_and_blank_sources_verbatim() {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "B2", "values": [["=1+1", "text", null, 4]]})).expect("mixed values");
    // The engine command performs no source validation at all today. Rendering gaps empty
    // cells (the xlsx writer emits displayEmptyCellsAs gap) and formula cells contribute
    // their computed numeric value, so the quick-analysis gate must be stricter than the engine.
    s.execute("insert.sparkline", json!({"range": "B2:E2", "location": "F2"})).expect("engine accepts the mixed source");
    let sh = s.doc().expect("document").wb.sheet(0).expect("sheet");
    assert_eq!(sh.sparklines.len(), 1);
    assert_eq!(sh.sparklines[0].source, "B2:E2");
}

#[test]
fn engine_stores_an_unparseable_source_range_verbatim() {
    let mut s = fixture();
    s.execute("insert.sparkline", json!({"range": "not-a-range", "location": "F2"})).expect("engine stores the source as given");
    let sh = s.doc().expect("document").wb.sheet(0).expect("sheet");
    assert_eq!(sh.sparklines[0].source, "not-a-range", "shape validation is the job of the caller today");
}

#[test]
fn missing_or_invalid_params_fail_without_side_effects() {
    let mut s = fixture();
    let undo_before = s.doc().expect("document").undo.len();
    let journal_before = s.journal.len();
    for params in [json!({}), json!({"range": "B2:E2"}), json!({"range": "B2:E2", "location": "??"})] {
        assert!(s.execute("insert.sparkline", params).is_err(), "invalid params must error");
        let sh = s.doc().expect("document").wb.sheet(0).expect("sheet");
        assert!(sh.sparklines.is_empty(), "a refused insert writes nothing");
        assert_eq!(s.doc().expect("document").undo.len(), undo_before, "a refused insert adds no undo step");
        assert_eq!(s.journal.len(), journal_before, "a refused insert adds no journal entry");
    }
}

#[test]
fn location_sheet_prefix_must_name_the_active_sheet() {
    let mut s = fixture();
    assert!(
        s.execute("insert.sparkline", json!({"range": "B2:E2", "location": "OtherSheet!F2"})).is_err(),
        "a location on another sheet is refused by cell_param"
    );
    assert!(s.doc().expect("document").wb.sheet(0).expect("sheet").sparklines.is_empty());
    s.execute("insert.sparkline", json!({"range": "B2:E2", "location": "Sheet1!F2"})).expect("same-sheet prefix is accepted");
    let sh = s.doc().expect("document").wb.sheet(0).expect("sheet");
    assert_eq!(sh.sparklines[0].cell, CellRef::parse("F2").expect("F2"));
}

#[test]
fn type_and_markers_params_are_stored_and_unknown_type_defaults_to_line() {
    let mut s = fixture();
    s.execute("insert.sparkline", json!({"range": "B2:E2", "location": "F2", "type": "winLoss", "markers": true})).expect("winLoss insert");
    let sh = s.doc().expect("document").wb.sheet(0).expect("sheet");
    assert_eq!(sh.sparklines[0].kind, SparklineKind::WinLoss);
    assert!(sh.sparklines[0].markers);
    s.execute("insert.sparkline", json!({"range": "B2:E2", "location": "G2", "type": "bogus"})).expect("bogus type insert");
    let sh = s.doc().expect("document").wb.sheet(0).expect("sheet");
    let g2 = sh.sparklines.iter().find(|sp| sp.cell == CellRef::parse("G2").expect("G2")).expect("G2 sparkline");
    assert_eq!(g2.kind, SparklineKind::Line, "unknown type falls back to line");
    assert!(!g2.markers);
}

fn occupancy_kind(s: &Session, target: &str) -> &'static str {
    let sh = s.doc().expect("document").wb.sheet(0).expect("sheet");
    let cell = CellRef::parse(target).expect("target");
    if sh.sparklines.iter().any(|sp| sp.cell == cell) {
        return "sparkline";
    }
    if sh.table_at(cell).is_some() {
        return "table";
    }
    if sh.merge_at(cell).is_some() {
        return "merged";
    }
    if sh.spill_ranges.values().any(|r| r.contains(cell)) {
        return "spill";
    }
    if sh.is_col_hidden(cell.col) {
        return "hidden-column";
    }
    if sh.is_row_hidden(cell.row) {
        return "hidden-row";
    }
    if !matches!(sh.value(cell), cella_engine::core::Value::Empty) {
        return "value";
    }
    if sh.charts.iter().any(|c| c.anchor.cell == cell) {
        return "chart";
    }
    "free"
}

#[test]
fn read_only_occupancy_probe_detects_each_occupant_kind_on_existing_model() {
    assert_eq!(occupancy_kind(&fixture(), "F2"), "free");
    let mut s = fixture();
    s.execute("range.setValues", json!({"range": "F2", "values": [[99]]})).expect("target value");
    assert_eq!(occupancy_kind(&s, "F2"), "value");
    let mut s = fixture();
    s.execute("insert.sparkline", json!({"range": "B2:E2", "location": "F2"})).expect("target sparkline");
    assert_eq!(occupancy_kind(&s, "F2"), "sparkline");
    let mut s = fixture();
    s.execute("range.setValues", json!({"range": "F1", "values": [["H1", "H2"], [1, 2], [3, 4]]})).expect("table values");
    s.execute("insert.table", json!({"range": "F1:G3", "header": true, "name": "ProbeT"})).expect("target table");
    assert_eq!(occupancy_kind(&s, "F2"), "table");
    let mut s = fixture();
    s.execute("insert.chart", json!({"type": "column", "at": "F2", "width": 300, "height": 200})).expect("target chart");
    assert_eq!(occupancy_kind(&s, "F2"), "chart");
    let mut s = fixture();
    s.execute("selection.set", json!({"range": "F2:G2"})).expect("merge selection");
    s.execute("home.mergeCells", json!({})).expect("target merge");
    assert_eq!(occupancy_kind(&s, "F2"), "merged");
    let mut s = fixture();
    s.execute("home.hideColumns", json!({"cols": "F:F"})).expect("hide target column");
    assert_eq!(occupancy_kind(&s, "F2"), "hidden-column");
}

#[test]
fn spill_probe_target_inside_dynamic_array_spill() {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "B2", "values": [[1, 2, 3]]})).expect("source values");
    s.execute("range.setValues", json!({"range": "F1", "values": [["=SEQUENCE(3,1,1,1)"]]})).expect("spill anchor");
    assert_eq!(occupancy_kind(&s, "F2"), "spill", "F2 sits inside the F1 spill range");
}

#[test]
fn formula_cells_compute_numbers_and_blanks_stay_empty_for_gap_rendering() {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "B2", "values": [["=1+1", null, "text", 4]]})).expect("mixed source");
    let sh = s.doc().expect("document").wb.sheet(0).expect("sheet");
    assert_eq!(
        sh.value(CellRef::parse("B2").expect("B2")),
        cella_engine::core::Value::Number(2.0),
        "a formula cell contributes its computed number to sparkline rendering"
    );
    assert_eq!(
        sh.value(CellRef::parse("C2").expect("C2")),
        cella_engine::core::Value::Empty,
        "a blank stays empty, the gap case (the xlsx writer emits displayEmptyCellsAs gap)"
    );
    assert_eq!(sh.value(CellRef::parse("D2").expect("D2")), cella_engine::core::Value::Text("text".into()));
    s.execute("insert.sparkline", json!({"range": "B2:E2", "location": "F2"})).expect("store sparkline over the mixed source");
    assert_eq!(s.doc().expect("document").wb.sheet(0).expect("sheet").sparklines.len(), 1);
}
