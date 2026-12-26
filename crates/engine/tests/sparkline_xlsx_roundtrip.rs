//! E2c regression baseline: a sparkline created through the real `insert.sparkline`
//! command survives a genuine XLSX byte round trip (write_xlsx -> read_xlsx).
//! Read/execute the public Session commands and cella_xlsx read/write only; no product API added.
//! Synthetic data only.
//!
//! Expected source spelling after the round trip: the engine stores the source range
//! verbatim (no sheet prefix), and the XLSX writer prefixes it with the worksheet name
//! when it contains no `!` (crates/xlsx/src/sheet_write.rs, sparklineGroups). The reader
//! keeps the prefixed text, so read-back sources are the sheet-qualified form, exactly
//! as the model-level fixture in crates/xlsx/src/tests/roundtrip.rs already pins.

use cella_engine::Session;
use cella_engine::core::{CellRef, Value};
use cella_engine::model::{Color, Sparkline, SparklineKind, Workbook};
use serde_json::json;

fn session() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "B2", "values": [[1, 2, 3, 4], [5, 6, 7, 8]]})).expect("fixture values");
    s
}

fn sparklines(s: &Session) -> Vec<Sparkline> {
    s.doc().expect("document").wb.sheet(0).expect("sheet").sparklines.clone()
}

fn roundtrip(wb: &Workbook) -> (Workbook, cella_xlsx::ReadReport) {
    let bytes = cella_xlsx::write_xlsx(wb).expect("write xlsx bytes");
    cella_xlsx::read_xlsx(&bytes).expect("read back xlsx bytes")
}

/// The source text the reader returns for a bare range on sheet 0: the writer's
/// sheet-qualified spelling (quoted when the sheet name needs it).
fn expected_source(wb: &Workbook, range: &str) -> String {
    let name = &wb.sheet(0).expect("sheet").name;
    format!("{}!{range}", cella_engine::formula::quote_sheet(name))
}

fn assert_sparkline(sp: &Sparkline, cell: &str, source: &str, kind: SparklineKind, markers: bool) {
    assert_eq!(sp.cell, CellRef::parse(cell).expect("cell"), "sparkline cell");
    assert_eq!(sp.source, source, "sparkline source after round trip");
    assert_eq!(sp.kind, kind, "sparkline kind");
    assert_eq!(sp.markers, markers, "sparkline markers");
    assert_eq!(sp.color, Color::Theme(4, 0), "command-created sparklines carry theme accent 1");
}

#[test]
fn command_created_default_sparkline_survives_xlsx_roundtrip() {
    let mut s = session();
    // The exact parameters the quick-analysis panel sends: no `type`, no `markers`.
    s.execute("insert.sparkline", json!({"range": "B2:E2", "location": "F2"})).expect("insert sparkline");
    let before = sparklines(&s);
    assert_eq!(before.len(), 1);
    assert_sparkline(&before[0], "F2", "B2:E2", SparklineKind::Line, false);

    let wb = s.doc().expect("document").wb.clone();
    let expected = expected_source(&wb, "B2:E2");
    let (wb2, report) = roundtrip(&wb);
    assert!(report.warnings.is_empty(), "round trip warnings: {:?}", report.warnings);

    let sh2 = wb2.sheet(0).expect("sheet");
    assert_eq!(sh2.sparklines.len(), 1);
    assert_sparkline(&sh2.sparklines[0], "F2", &expected, SparklineKind::Line, false);
    assert_eq!(sh2.value(CellRef::parse("B2").expect("B2")), Value::Number(1.0));
    assert_eq!(sh2.value(CellRef::parse("E2").expect("E2")), Value::Number(4.0));
}

#[test]
fn command_created_type_and_markers_sparklines_survive_xlsx_roundtrip() {
    let mut s = session();
    s.execute("insert.sparkline", json!({"range": "B2:E2", "location": "F2", "type": "column", "markers": true})).expect("insert column sparkline");
    s.execute("insert.sparkline", json!({"range": "B3:E3", "location": "F3", "type": "winLoss"})).expect("insert winLoss sparkline");

    let wb = s.doc().expect("document").wb.clone();
    assert_eq!(wb.sheet(0).expect("sheet").sparklines.len(), 2);
    let (wb2, report) = roundtrip(&wb);
    assert!(report.warnings.is_empty(), "round trip warnings: {:?}", report.warnings);

    let sh2 = wb2.sheet(0).expect("sheet");
    assert_eq!(sh2.sparklines.len(), 2);
    assert_sparkline(&sh2.sparklines[0], "F2", &expected_source(&wb, "B2:E2"), SparklineKind::Column, true);
    assert_sparkline(&sh2.sparklines[1], "F3", &expected_source(&wb, "B3:E3"), SparklineKind::WinLoss, false);
}

#[test]
fn sparkline_on_quoted_sheet_name_survives_xlsx_roundtrip() {
    let mut s = session();
    s.execute("sheet.rename", json!({"name": "Sales Data"})).expect("rename sheet");
    s.execute("insert.sparkline", json!({"range": "B2:E2", "location": "F2"})).expect("insert sparkline");

    let wb = s.doc().expect("document").wb.clone();
    assert_eq!(wb.sheet(0).expect("sheet").name, "Sales Data");
    assert_eq!(wb.sheet(0).expect("sheet").sparklines[0].source, "B2:E2");

    let (wb2, report) = roundtrip(&wb);
    assert!(report.warnings.is_empty(), "round trip warnings: {:?}", report.warnings);

    let sh2 = wb2.sheet(0).expect("sheet");
    assert_eq!(sh2.name, "Sales Data");
    assert_eq!(sh2.sparklines.len(), 1);
    assert_sparkline(&sh2.sparklines[0], "F2", "'Sales Data'!B2:E2", SparklineKind::Line, false);
}

#[test]
fn multiple_command_sparklines_survive_and_second_write_is_stable() {
    let mut s = session();
    s.execute("insert.sparkline", json!({"range": "B2:E2", "location": "F2"})).expect("first sparkline");
    s.execute("insert.sparkline", json!({"range": "B3:E3", "location": "F3", "type": "column", "markers": true})).expect("second sparkline");

    let wb = s.doc().expect("document").wb.clone();
    assert_eq!(wb.sheet(0).expect("sheet").sparklines.len(), 2);

    let (wb2, report) = roundtrip(&wb);
    assert!(report.warnings.is_empty(), "first round trip warnings: {:?}", report.warnings);
    let first = wb2.sheet(0).expect("sheet").sparklines.clone();
    assert_eq!(first.len(), 2);
    assert_sparkline(&first[0], "F2", &expected_source(&wb, "B2:E2"), SparklineKind::Line, false);
    assert_sparkline(&first[1], "F3", &expected_source(&wb, "B3:E3"), SparklineKind::Column, true);

    // The read-back sources already carry the sheet prefix, so writing the read-back
    // workbook again must not prefix them a second time: full-struct fixed point.
    let (wb3, report2) = roundtrip(&wb2);
    assert!(report2.warnings.is_empty(), "second round trip warnings: {:?}", report2.warnings);
    assert_eq!(wb3.sheet(0).expect("sheet").sparklines, first, "second write/read is stable");
}
