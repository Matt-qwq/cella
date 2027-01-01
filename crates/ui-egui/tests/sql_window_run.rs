//! The SQL window's real buttons, clicked through the embedded fallback window with kittest
//! pointer events: Run only previews (the workbook is untouched), Write to sheet writes the
//! stored preview once as one undo step, and a failed or changed run never writes.

use std::time::Duration;

use cella_engine::Session;
use cella_engine::core::{CellRef, Value};
use cella_ui_egui::SheetApp;
use egui::accesskit::Role;
use egui::vec2;
use egui_kittest::kittest::Queryable as _;
use serde_json::{Value as Json, json};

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

fn label(h: &Harness, text: &str) -> String {
    h.state().ui.language.tr(text).to_string()
}

fn dialog_value(h: &Harness, key: &str) -> Option<Json> {
    h.state().dialog.as_ref().and_then(|d| d.values.get(key).cloned())
}

fn has_result(h: &Harness) -> bool {
    dialog_value(h, "resultId").and_then(|v| v.as_u64()).is_some()
}

fn has_failure(h: &Harness) -> bool {
    dialog_value(h, "error").and_then(|v| v.as_str().map(|s| !s.is_empty())).unwrap_or(false)
}

fn no_engine(h: &Harness) -> bool {
    dialog_value(h, "error").and_then(|v| v.as_str().map(str::to_string)).is_some_and(|e| e.contains("no SQL engine"))
}

/// Runs frames until the background preview finishes (result or error / cancellation).
fn wait_for_run(h: &mut Harness) {
    for _ in 0..600 {
        if has_result(h) || has_failure(h) || dialog_value(h, "cancelled").is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
        h.run_steps(2);
    }
    h.run_steps(4);
}

fn click_run_and_wait(h: &mut Harness) {
    let run = label(h, "Run");
    h.get_by_role_and_label(Role::Button, &run).click();
    h.run_steps(2);
    wait_for_run(h);
}

fn set_sql(h: &mut Harness, sql: &str) {
    h.state_mut().dialog.as_mut().expect("the SQL window is open").values.insert("sql".into(), json!(sql));
    h.run_steps(2);
}

fn sheet_value(h: &Harness, sheet: &str, a1: &str) -> Option<Value> {
    let idx = h.state().session.active()?.wb.sheet_index(sheet)?;
    let sh = h.state().session.active()?.wb.sheet(idx)?;
    Some(sh.value(CellRef::parse(a1).unwrap()))
}

fn sheet_count(h: &Harness) -> usize {
    h.state().session.active().map(|d| d.wb.sheets.len()).unwrap_or(0)
}

fn scroll_undo_len(h: &Harness) -> usize {
    h.state().session.active().map(|d| d.undo.len()).unwrap_or(0)
}

#[test]
fn sqlui_run_only_previews_and_write_to_sheet_writes_once() {
    let mut h = harness();
    open_sql_window(&mut h);
    let sheets = sheet_count(&h);
    let undo = scroll_undo_len(&h);
    let selection = h.state().session.active().unwrap().selection.clone();
    let revision = h.state().session.active().unwrap().revision;

    click_run_and_wait(&mut h);
    if no_engine(&h) {
        // Built without the sql-engine feature: the click reached the command and the refusal is
        // shown inline, with the SQL and the workbook untouched.
        let sql = dialog_value(&h, "sql").and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
        assert!(!sql.trim().is_empty());
        assert_eq!(sheet_count(&h), sheets);
        assert!(!has_result(&h));
        return;
    }
    assert!(!has_failure(&h), "a good preview shows no error: {:?}", dialog_value(&h, "error"));
    assert!(has_result(&h), "the preview produced a result: {:?}", h.state().dialog.as_ref().map(|d| d.values.clone()));
    assert_eq!(dialog_value(&h, "resultRows"), Some(json!(1)), "one data row");
    assert_eq!(dialog_value(&h, "resultColumns"), Some(json!(["Name", "Amount"])));
    // Preview writes nothing: no result sheet, no recipe, no undo step, no selection change.
    assert_eq!(sheet_count(&h), sheets, "Run creates no result sheet");
    let d = h.state().session.active().unwrap();
    assert!(d.wb.sql_queries.is_empty(), "Run saves no recipe");
    assert_eq!(d.undo.len(), undo, "Run adds no undo step");
    assert_eq!(d.selection, selection, "Run does not move the selection");
    assert_eq!(d.revision, revision, "Run does not change the workbook revision");
    assert_eq!(d.wb.sheets.len(), sheets);
    assert!(sheet_value(&h, "Query", "A1").is_none());

    // Nine more runs change none of that.
    for _ in 0..9 {
        click_run_and_wait(&mut h);
        assert!(has_result(&h), "run produced a result");
        assert_eq!(sheet_count(&h), sheets);
        let d = h.state().session.active().unwrap();
        assert!(d.wb.sql_queries.is_empty());
        assert_eq!(d.undo.len(), undo);
        assert_eq!(d.selection, selection);
        assert_eq!(d.revision, revision);
    }

    // Explicit write: expand the panel, then click its Write button.
    let write_panel = label(&h, "Write to sheet…");
    h.get_by_role_and_label(Role::Button, &write_panel).click();
    h.run_steps(3);
    let write = label(&h, "Write");
    h.get_by_role_and_label(Role::Button, &write).click();
    h.run_steps(6);
    assert_eq!(sheet_value(&h, "Query", "A1"), Some(Value::Text("Name".into())), "header written");
    assert_eq!(sheet_value(&h, "Query", "B1"), Some(Value::Text("Amount".into())));
    assert_eq!(sheet_value(&h, "Query", "A2"), Some(Value::Text("alpha".into())));
    assert_eq!(sheet_value(&h, "Query", "B2"), Some(Value::number(3.0)));
    assert_eq!(sheet_count(&h), sheets + 1, "the result sheet was created once");
    let done = dialog_value(&h, "done").and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
    assert!(done.contains("Query"), "the write is reported: {done}");
    // One undo removes the new sheet.
    h.state_mut().session.execute("edit.undo", json!({})).unwrap();
    assert_eq!(sheet_count(&h), sheets, "one undo removes the sheet the write created");
    assert!(sheet_value(&h, "Query", "A1").is_none());
}

#[test]
fn sqlui_failed_run_shows_error_and_clears_the_old_preview() {
    let mut h = harness();
    open_sql_window(&mut h);
    click_run_and_wait(&mut h);
    if no_engine(&h) {
        set_sql(&mut h, "SELECT * FROM NopeNotHere");
        click_run_and_wait(&mut h);
        assert!(no_engine(&h), "the second run reaches the command too");
        assert_eq!(dialog_value(&h, "sql").and_then(|v| v.as_str().map(str::to_string)), Some("SELECT * FROM NopeNotHere".into()));
        return;
    }
    assert!(has_result(&h));
    set_sql(&mut h, "SELECT * FROM NopeNotHere");
    click_run_and_wait(&mut h);
    let err = dialog_value(&h, "error").and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
    assert!(!err.is_empty(), "the failed run's error is shown inline");
    assert_eq!(dialog_value(&h, "sql").and_then(|v| v.as_str().map(str::to_string)), Some("SELECT * FROM NopeNotHere".into()));
    assert!(!has_result(&h), "the previous preview is gone, not shown as this run's result");
    assert!(dialog_value(&h, "resultId").is_none());
    assert!(sheet_value(&h, "Query", "A1").is_none(), "a failed run writes nothing");
}

#[test]
fn sqlui_changing_sql_marks_the_preview_stale_and_blocks_write() {
    let mut h = harness();
    open_sql_window(&mut h);
    click_run_and_wait(&mut h);
    if no_engine(&h) {
        return;
    }
    assert!(has_result(&h));
    // Open the write panel first, then change the SQL: the panel must refuse to write the stale
    // result until the query is run again.
    let write_panel = label(&h, "Write to sheet…");
    h.get_by_role_and_label(Role::Button, &write_panel).click();
    h.run_steps(3);
    let write = label(&h, "Write");
    assert!(h.query_by_role_and_label(Role::Button, &write).is_some(), "the panel offers Write before the edit");
    set_sql(&mut h, "SELECT Name FROM Sheet1");
    h.run_steps(3);
    assert!(h.query_by_role_and_label(Role::Button, &write).is_none(), "a stale preview cannot be written");
    assert!(has_result(&h), "the old result stays visible while stale");
    assert!(sheet_value(&h, "Query", "A1").is_none(), "nothing was written");
}

#[test]
fn sqlui_second_run_replaces_the_first_preview() {
    let mut h = harness();
    open_sql_window(&mut h);
    click_run_and_wait(&mut h);
    if no_engine(&h) {
        return;
    }
    assert_eq!(dialog_value(&h, "resultRows"), Some(json!(1)));
    set_sql(&mut h, "SELECT Name FROM Sheet1 WHERE Amount > 100");
    click_run_and_wait(&mut h);
    assert!(!has_failure(&h));
    assert_eq!(dialog_value(&h, "resultRows"), Some(json!(0)), "the second preview replaces the first");
    assert_eq!(dialog_value(&h, "resultColumns"), Some(json!(["Name"])));
    // Zero rows still writes its header and can be written.
    let write_panel = label(&h, "Write to sheet…");
    h.get_by_role_and_label(Role::Button, &write_panel).click();
    h.run_steps(3);
    let write = label(&h, "Write");
    h.get_by_role_and_label(Role::Button, &write).click();
    h.run_steps(6);
    assert_eq!(sheet_value(&h, "Query", "A1"), Some(Value::Text("Name".into())));
    assert!(matches!(sheet_value(&h, "Query", "A2"), None | Some(Value::Empty)), "header only");
}

#[test]
fn sqlui_runs_only_the_statement_at_the_cursor() {
    let mut h = harness();
    open_sql_window(&mut h);
    let sql = "SELECT Name FROM Sheet1;\nSELECT Amount FROM Sheet1;";
    set_sql(&mut h, sql);
    // Move the real editor caret into the second statement; Run uses the stored caret.
    let cursor = sql.chars().position(|c| c == 'A').unwrap_or(sql.chars().count());
    h.state_mut().dialog.as_mut().expect("the SQL window is open").values.insert("__sqlCursorSet".into(), json!(cursor));
    h.run_steps(3);
    click_run_and_wait(&mut h);
    if no_engine(&h) {
        return;
    }
    assert!(!has_failure(&h), "{:?}", dialog_value(&h, "error"));
    assert_eq!(dialog_value(&h, "resultColumns"), Some(json!(["Amount"])), "only the second statement ran");
    assert_eq!(dialog_value(&h, "resultRows"), Some(json!(1)));
    assert_eq!(dialog_value(&h, "sql"), Some(json!(sql)), "the editor keeps both statements");

    // Select a bare identifier in the first statement with the keyboard: it is not a complete
    // query, so the engine must refuse and write nothing.
    h.state_mut().dialog.as_mut().expect("the SQL window is open").values.insert("__sqlCursorSet".into(), json!(7));
    h.run_steps(3);
    for _ in 0..4 {
        h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::ArrowRight);
        h.run_steps(1);
    }
    h.run_steps(2);
    click_run_and_wait(&mut h);
    if no_engine(&h) {
        return;
    }
    assert!(has_failure(&h), "a bare identifier selection cannot run as a query");
    assert_eq!(dialog_value(&h, "resultId"), None, "failed selection leaves no result");
}

#[test]
fn sqlui_format_is_idempotent_and_save_definition_writes_no_cell() {
    let mut h = harness();
    open_sql_window(&mut h);
    let messy = "select \"Name\",\"Amount\" from \"Sheet1\" where \"Amount\">1 order by \"Amount\" desc";
    set_sql(&mut h, messy);
    let format = label(&h, "Format");
    h.get_by_role_and_label(Role::Button, &format).click();
    h.run_steps(3);
    let once = dialog_value(&h, "sql").and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
    assert!(once.contains("SELECT \"Name\","), "{once}");
    assert!(once.contains("FROM \"Sheet1\""), "{once}");
    assert!(once.contains("WHERE \"Amount\" > 1"), "{once}");
    assert!(once.contains("ORDER BY \"Amount\" DESC"), "{once}");
    // Formatting again is the same text; the query's tokens are unchanged.
    h.get_by_role_and_label(Role::Button, &format).click();
    h.run_steps(3);
    assert_eq!(dialog_value(&h, "sql").and_then(|v| v.as_str().map(str::to_string)), Some(once.clone()));

    // Save the definition via the prompt: an empty name is refused; a named save adds the recipe
    // and no cell, sheet or preview is written.
    let before_cells = {
        let d = h.state().session.active().unwrap();
        let sh = d.wb.sheet(0).unwrap();
        sh.value(CellRef::parse("A1").unwrap())
    };
    let sheets = sheet_count(&h);
    let save_query = label(&h, "Save query…");
    h.get_by_role_and_label(Role::Button, &save_query).click();
    h.run_steps(3);
    let save = label(&h, "Save");
    // There may be several "Save" labelled buttons in the main window (ribbon Save); pick the one
    // inside the SQL window by clicking the last match.
    let save_nodes: Vec<_> = h.query_all_by_role_and_label(Role::Button, &save).collect();
    assert!(!save_nodes.is_empty(), "the save panel shows its Save button");
    save_nodes[save_nodes.len() - 1].click();
    h.run_steps(3);
    assert!(dialog_value(&h, "saveError").is_some(), "a blank name is refused");
    assert!(h.state().session.active().unwrap().wb.sql_queries.is_empty());
    h.state_mut().dialog.as_mut().expect("the SQL window is open").values.insert("name".into(), json!("SavedOnly"));
    h.run_steps(2);
    let save_nodes: Vec<_> = h.query_all_by_role_and_label(Role::Button, &save).collect();
    save_nodes[save_nodes.len() - 1].click();
    h.run_steps(4);
    let d = h.state().session.active().unwrap();
    assert_eq!(d.wb.sql_queries.len(), 1, "the definition is saved");
    assert_eq!(d.wb.sql_queries[0].name, "SavedOnly");
    assert_eq!(d.wb.sql_queries[0].sql, once);
    assert_eq!(d.wb.sql_queries[0].rows, 0, "a definition-only save has no result area");
    assert_eq!(d.wb.sheets.len(), sheets, "saving creates no sheet");
    let sh = d.wb.sheet(0).unwrap();
    assert_eq!(sh.value(CellRef::parse("A1").unwrap()), before_cells, "saving writes no cell");
    assert!(dialog_value(&h, "resultId").is_none(), "saving does not run the query");
    // One undo removes the definition again.
    h.state_mut().session.execute("edit.undo", json!({})).unwrap();
    assert!(h.state().session.active().unwrap().wb.sql_queries.is_empty());
}

#[test]
fn sqlui_tabs_keep_their_own_text_and_history_clears_without_writing() {
    let mut h = harness();
    open_sql_window(&mut h);
    let first = "SELECT Name FROM Sheet1";
    set_sql(&mut h, first);
    // A new tab starts with the starter query, and switching back restores the first tab's text.
    let new_tab = format!("+ {}", label(&h, "New tab"));
    h.get_by_role_and_label(Role::Button, &new_tab).click();
    h.run_steps(3);
    let second = dialog_value(&h, "sql").and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
    assert_ne!(second, first, "a new tab has its own text: {second}");
    set_sql(&mut h, "SELECT Amount FROM Sheet1");
    let tab1 = format!("{} 1", label(&h, "Query"));
    h.get_by_role_and_label(Role::Button, &tab1).click();
    h.run_steps(3);
    assert_eq!(dialog_value(&h, "sql").and_then(|v| v.as_str().map(str::to_string)), Some(first.to_string()), "the first tab's text is kept");
    let tab2 = format!("{} 2", label(&h, "Query"));
    h.get_by_role_and_label(Role::Button, &tab2).click();
    h.run_steps(3);
    assert_eq!(dialog_value(&h, "sql").and_then(|v| v.as_str().map(str::to_string)), Some("SELECT Amount FROM Sheet1".to_string()));
    // Run in tab 2: a success is recorded in this workbook's history, not in the file's workbook state.
    click_run_and_wait(&mut h);
    if no_engine(&h) {
        return;
    }
    assert_eq!(dialog_value(&h, "resultColumns"), Some(json!(["Amount"])));
    let history = h.state_mut().session.execute("data.sqlHistory", json!({})).unwrap();
    assert_eq!(history["count"], json!(1), "{history}");
    assert_eq!(history["history"][0]["status"], json!("ok"), "{history}");
    assert_eq!(history["history"][0]["sql"], json!("SELECT Amount FROM Sheet1"), "the executed statement is recorded");
    assert!(h.state().session.active().unwrap().wb.sheets.iter().all(|s| s.name != "Query"), "previewing never writes a sheet");
    // The history panel opens from the action row; Clear history empties this session's history.
    let hist_btn = label(&h, "History");
    h.get_by_role_and_label(Role::Button, &hist_btn).click();
    h.run_steps(3);
    let clear = label(&h, "Clear history");
    h.get_by_role_and_label(Role::Button, &clear).click();
    h.run_steps(3);
    let history = h.state_mut().session.execute("data.sqlHistory", json!({})).unwrap();
    assert_eq!(history["count"], json!(0), "clear empties the history: {history}");
}
