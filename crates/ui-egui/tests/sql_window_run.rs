//! The SQL window's Run button, clicked for real (kittest pointer events through the
//! embedded fallback window): the click must reach `data.sqlQuery`, write the result
//! sheet and show the outcome in the dialog — and a bad query must show the engine's
//! error inline with the SQL kept. These exist because the unit tests only cover the
//! window's helper functions: a button that never fires passes all of them.

use cella_engine::Session;
use cella_engine::core::{CellRef, Value};
use cella_ui_egui::SheetApp;
use egui::accesskit::Role;
use egui::vec2;
use egui_kittest::kittest::Queryable as _;
use serde_json::json;

type Harness = egui_kittest::Harness<'static, SheetApp>;

fn harness() -> Harness {
    let mut session = Session::new();
    session.new_workbook();
    session.execute("range.setValues", json!({"range": "A1", "values": [["Name", "Amount"], ["alpha", 3]]})).unwrap();
    let mut h = egui_kittest::Harness::builder().with_size(vec2(1200.0, 800.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            app.logic(&ui.ctx().clone());
            app.ui(ui);
        },
        SheetApp::new(session, Default::default()),
    );
    h.run_steps(4);
    h
}

fn open_sql_window(h: &mut Harness) {
    h.state_mut().open_dialog("sqlQuery", json!({}));
    h.run_steps(6);
    let dialog = h.state().dialog.as_ref().expect("the SQL window is open");
    assert_eq!(dialog.name, "sqlQuery");
}

/// Clicks the window's Run button by its (translated) label, through the harness's
/// synthesized pointer events — the same path a real click takes.
fn click_run(h: &mut Harness) {
    let label = h.state().ui.language.tr("Run").to_string();
    h.get_by_role_and_label(Role::Button, &label).click();
    h.run_steps(6);
}

fn sheet_value(h: &Harness, sheet: &str, a1: &str) -> Option<Value> {
    let idx = h.state().session.active()?.wb.sheet_index(sheet)?;
    let sh = h.state().session.active()?.wb.sheet(idx)?;
    Some(sh.value(CellRef::parse(a1).unwrap()))
}

#[test]
fn sqlui_run_button_click_writes_the_query_sheet_and_shows_the_result() {
    let mut h = harness();
    open_sql_window(&mut h);
    click_run(&mut h);

    // The dialog stays open and carries the outcome in its values.
    let dialog = h.state().dialog.as_ref().expect("the SQL window stays open after a run");
    let error = dialog.values.get("error").and_then(|v| v.as_str()).unwrap_or_default().to_string();
    if error.contains("no SQL engine") {
        // Built without the sql-engine feature (qa runs this file with it for the full
        // path): the click still reached the command, and its refusal is shown inline
        // with the SQL kept — which is this test's wiring claim either way.
        let sql = dialog.values.get("sql").and_then(|v| v.as_str()).unwrap_or_default();
        assert!(!sql.trim().is_empty(), "the seeded SQL survives a refused run: {error}");
        return;
    }
    assert!(error.is_empty(), "a good run shows no error: {error}");
    let done = dialog.values.get("done").and_then(|v| v.as_str()).unwrap_or_default();
    assert!(done.contains("1 rows"), "the result line counts the data rows: {done}");
    // And the answer landed on its sheet: header row, then the one data row.
    assert_eq!(sheet_value(&h, "Query", "A1"), Some(Value::Text("Name".into())));
    assert_eq!(sheet_value(&h, "Query", "B1"), Some(Value::Text("Amount".into())));
    assert_eq!(sheet_value(&h, "Query", "A2"), Some(Value::Text("alpha".into())));
}

#[test]
fn sqlui_run_button_click_shows_the_engine_error_and_keeps_the_sql() {
    let mut h = harness();
    open_sql_window(&mut h);
    // A query over a table that is not in this workbook, typed into the dialog values
    // the way the editor keeps it.
    let bad_sql = "SELECT * FROM NopeNotHere";
    h.state_mut().dialog.as_mut().expect("the SQL window is open").values.insert("sql".into(), json!(bad_sql));
    click_run(&mut h);

    let dialog = h.state().dialog.as_ref().expect("the SQL window stays open after a failed run");
    let error = dialog.values.get("error").and_then(|v| v.as_str()).unwrap_or_default();
    assert!(!error.is_empty(), "the engine's refusal is shown inline, not swallowed");
    assert_eq!(dialog.values.get("sql").and_then(|v| v.as_str()), Some(bad_sql), "a failed run keeps the SQL for the next try");
    assert!(h.state().session.active().is_some_and(|d| d.wb.sheet_index("Query").is_none()), "no result sheet was written");
}

fn set_sql(h: &mut Harness, sql: &str) {
    h.state_mut().dialog.as_mut().expect("the SQL window is open").values.insert("sql".into(), json!(sql));
}

fn dialog_value(h: &Harness, key: &str) -> Option<serde_json::Value> {
    h.state().dialog.as_ref().and_then(|d| d.values.get(key).cloned())
}

fn no_engine(h: &Harness) -> bool {
    dialog_value(h, "error").and_then(|v| v.as_str().map(str::to_string)).is_some_and(|e| e.contains("no SQL engine"))
}

#[test]
fn sqlui_run_button_second_run_executes_with_changed_sql() {
    let mut h = harness();
    open_sql_window(&mut h);
    click_run(&mut h);
    if no_engine(&h) {
        // Without the sql-engine feature the second click must still reach the command
        // and surface its refusal, with the new SQL kept.
        set_sql(&mut h, "SELECT * FROM Sheet1 WHERE Amount > 100");
        click_run(&mut h);
        assert!(no_engine(&h), "the second run reaches the command too");
        assert_eq!(dialog_value(&h, "sql").and_then(|v| v.as_str().map(str::to_string)).as_deref(), Some("SELECT * FROM Sheet1 WHERE Amount > 100"));
        return;
    }
    let done = dialog_value(&h, "done").and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
    assert!(done.contains("1 rows"), "the first run answers: {done}");

    // Change the SQL, then click Run again through the real button: it must execute
    // afresh (0 rows now) and replace the outcome, in the fixed top row's button.
    set_sql(&mut h, "SELECT * FROM Sheet1 WHERE Amount > 100");
    click_run(&mut h);
    let dialog = h.state().dialog.as_ref().expect("the SQL window stays open");
    assert!(dialog.values.get("error").is_none(), "the second run succeeds: {:?}", dialog.values.get("error"));
    let done = dialog.values.get("done").and_then(|v| v.as_str()).unwrap_or_default();
    assert!(done.contains("0 rows"), "the second run's count replaces the first: {done}");
    assert_eq!(dialog.values.get("resultColumns"), Some(&json!(["Name", "Amount"])));
    assert_eq!(dialog.values.get("previewLines").and_then(|v| v.as_array()).map(Vec::len), Some(0), "no preview rows for an empty answer");
}

#[test]
fn sqlui_run_button_failed_second_run_clears_the_previous_preview() {
    let mut h = harness();
    open_sql_window(&mut h);
    click_run(&mut h);
    if no_engine(&h) {
        // Seed the stale success the failure must clear, as a prior run would leave it.
        let dialog = h.state_mut().dialog.as_mut().expect("the SQL window is open");
        dialog.values.insert("done".into(), json!("1 rows × Query"));
        dialog.values.insert("resultColumns".into(), json!(["Name", "Amount"]));
        dialog.values.insert("previewLines".into(), json!(["alpha | 3"]));
        dialog.values.insert("skippedLines".into(), json!(["Big: 9 / 4"]));
    } else {
        let dialog = h.state().dialog.as_ref().expect("the SQL window stays open");
        assert!(dialog.values.get("previewLines").is_some(), "the first run left a preview to clear");
    }

    set_sql(&mut h, "SELECT * FROM NopeNotHere");
    click_run(&mut h);

    let dialog = h.state().dialog.as_ref().expect("the SQL window stays open after the failed run");
    let error = dialog.values.get("error").and_then(|v| v.as_str()).unwrap_or_default();
    assert!(!error.is_empty(), "the failed run shows its error inline: {error}");
    for key in ["done", "resultColumns", "previewLines", "skippedLines"] {
        assert!(dialog.values.get(key).is_none(), "the previous outcome's {key} is cleared by the failure");
    }
    assert_eq!(dialog.values.get("sql").and_then(|v| v.as_str()), Some("SELECT * FROM NopeNotHere"), "the failed SQL is kept");
}
