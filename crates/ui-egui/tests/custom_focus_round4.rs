//! Round 4 custom-drawn dialog keyboard safety probes.
//!
//! These tests drive the real `SheetApp` and dialogs through the existing public surface. They
//! give real focused controls keyboard focus, send the real key/IME events, and assert the cells,
//! chart placement and command journal; they do not use snapshots or assume a new API.

use cella_engine::Session;
use cella_ui_egui::SheetApp;
use egui::accesskit::Role;
use egui::{Event, ImeEvent, Key, Modifiers, Rect, vec2};
use egui_kittest::kittest::Queryable as _;
use serde_json::{Value as Json, json};

type Harness = egui_kittest::Harness<'static, SheetApp>;

fn harness(session: Session) -> Harness {
    let app = SheetApp::new(session, Default::default());
    let mut h = egui_kittest::Harness::builder().with_size(vec2(1200.0, 800.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        app,
    );
    h.ctx.set_fonts(cella_ui_egui::theme::font_definitions());
    h.run_steps(6);
    h
}

fn dialog_area(h: &Harness, name: &str) -> Rect {
    h.ctx.memory(|m| m.area_rect(egui::Id::unique("dialog").with(name))).expect("the dialog has a window")
}

fn key_event(key: Key, pressed: bool) -> Event {
    Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers: Modifiers::NONE }
}

fn press_key(h: &mut Harness, key: Key) {
    h.input_mut().events.extend([key_event(key, true), key_event(key, false)]);
    h.run_steps(3);
}

fn focus_dialog_button(h: &mut Harness, dialog: &str, label: &str) {
    let area = dialog_area(h, dialog);
    {
        let button = h
            .query_all_by_role_and_label(Role::Button, label)
            .find(|n| area.contains(n.rect().center()))
            .unwrap_or_else(|| panic!("the {dialog} dialog has a {label:?} button"));
        button.focus();
    }
    h.run_steps(2);
    let area = dialog_area(h, dialog);
    assert!(
        h.query_all_by_role_and_label(Role::Button, label).any(|n| area.contains(n.rect().center()) && n.is_focused()),
        "the {dialog} dialog's {label:?} button holds real keyboard focus"
    );
}

fn dialog_text_field_rects(h: &Harness, dialog: &str) -> Vec<Rect> {
    let area = dialog_area(h, dialog);
    let mut fields: Vec<Rect> = h.get_all_by_role(Role::TextInput).map(|n| n.rect()).filter(|r| area.contains(r.center())).collect();
    fields.sort_by(|a, b| a.top().total_cmp(&b.top()));
    fields
}

fn click_dialog_text_field(h: &mut Harness, dialog: &str, index: usize) -> Rect {
    let fields = dialog_text_field_rects(h, dialog);
    let rect = *fields.get(index).unwrap_or_else(|| panic!("the {dialog} dialog has a text field #{index}"));
    {
        let field = h.get_all_by_role(Role::TextInput).find(|n| n.rect() == rect).expect("the dialog's text field node");
        field.click();
    }
    h.run_steps(2);
    assert!(
        h.get_all_by_role(Role::TextInput).any(|n| n.rect() == rect && n.is_focused()),
        "the {dialog} dialog's text field holds real keyboard focus"
    );
    rect
}

fn journal_since(h: &Harness, from: usize) -> Vec<(String, Json)> {
    h.state().session.journal.iter().skip(from).cloned().collect()
}

fn cell(h: &mut Harness, address: &str) -> Json {
    h.state_mut().session.execute("cell.get", json!({"cell": address})).expect("cell.get")
}

fn assert_no_command(h: &Harness, from: usize, id: &str, what: &str) {
    assert!(
        journal_since(h, from).iter().all(|(command, _)| command != id),
        "{what}: the journal must not contain {id:?}: {:?}",
        journal_since(h, from)
    );
}

fn paste_special_harness() -> Harness {
    let mut session = Session::new();
    session.new_workbook();
    session.execute("range.setValues", json!({"range": "A1", "values": [[2], [3]]})).unwrap();
    session.execute("range.setValues", json!({"range": "C1", "values": [[10], [10]]})).unwrap();
    session.execute("edit.copy", json!({"range": "A1:A2"})).unwrap();
    session.execute("selection.set", json!({"cell": "C1"})).unwrap();
    let mut h = harness(session);
    h.state_mut().open_dialog("pasteSpecial", json!({}));
    h.run_steps(5);
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name()), Some("pasteSpecial"), "Paste Special opens");
    assert!(h.state().session.clipboard.is_some(), "the fixture has copied cells to paste");
    h
}

#[test]
fn paste_special_cancel_focused_enter_does_not_paste() {
    let mut h = paste_special_harness();
    let journal_before = h.state().session.journal.len();
    focus_dialog_button(&mut h, "pasteSpecial", "Cancel");

    press_key(&mut h, Key::Enter);

    assert!(h.state().dialog.is_none(), "the focused Cancel button closes Paste Special");
    assert!(h.state().message.is_none(), "Cancel + Enter raises no message");
    assert_eq!(cell(&mut h, "C1")["value"], json!(10.0), "Cancel + Enter must not paste the copied value into C1");
    assert_eq!(cell(&mut h, "C2")["value"], json!(10.0), "Cancel + Enter must not paste the copied value into C2");
    assert_no_command(&h, journal_before, "edit.pasteSpecial", "Cancel + Enter");
}

fn chart_session() -> (Session, u32) {
    let mut session = Session::new();
    session.new_workbook();
    session.execute("range.setValues", json!({"range": "A1", "values": [["Region", "Q1"], ["North", 48], ["South", 39], ["East", 55]]})).unwrap();
    session.execute("selection.set", json!({"range": "A1:B4"})).unwrap();
    let chart = session.execute("insert.chart", json!({"type": "column", "at": "D3", "width": 320, "height": 220})).unwrap();
    let id = u32::try_from(chart["chart"].as_u64().unwrap()).unwrap();
    (session, id)
}

fn move_chart_harness() -> (Harness, u32) {
    let (session, id) = chart_session();
    let mut h = harness(session);
    h.state_mut().selected_chart = Some(id);
    h.state_mut().open_dialog("moveChart", json!({"chart": id}));
    h.run_steps(5);
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name()), Some("moveChart"), "Move Chart opens");
    (h, id)
}

fn chart_still_on_worksheet(h: &Harness, id: u32) -> bool {
    let Ok(doc) = h.state().session.doc() else { return false };
    let wb = &doc.wb;
    wb.sheets.len() == 1
        && wb.active_sheet == 0
        && wb.sheet(0).is_some_and(|sheet| !sheet.is_chart_sheet() && sheet.charts.iter().any(|chart| chart.id == id))
}

#[test]
fn move_chart_cancel_focused_enter_does_not_move_the_chart() {
    let (mut h, id) = move_chart_harness();
    assert!(chart_still_on_worksheet(&h, id), "the chart starts on its worksheet");
    let journal_before = h.state().session.journal.len();
    focus_dialog_button(&mut h, "moveChart", "Cancel");

    press_key(&mut h, Key::Enter);

    assert!(h.state().dialog.is_none(), "the focused Cancel button closes Move Chart");
    assert!(h.state().message.is_none(), "Cancel + Enter raises no message");
    assert!(chart_still_on_worksheet(&h, id), "Cancel + Enter must not move the chart");
    assert_no_command(&h, journal_before, "chart.moveToSheet", "Move Chart Cancel + Enter");
    assert_no_command(&h, journal_before, "chart.moveToObject", "Move Chart Cancel + Enter");
}

#[test]
fn move_chart_ime_preedit_enter_does_not_move_the_chart() {
    let (mut h, id) = move_chart_harness();
    assert!(chart_still_on_worksheet(&h, id), "the chart starts on its worksheet");
    let journal_before = h.state().session.journal.len();
    click_dialog_text_field(&mut h, "moveChart", 0);

    h.input_mut().events.push(Event::Ime(ImeEvent::Preedit { text: "x".into(), active_range_chars: None }));
    h.input_mut().events.extend([key_event(Key::Enter, true), key_event(Key::Enter, false)]);
    h.run_steps(3);

    assert!(h.state().dialog.is_some(), "Enter in an IME preedit frame must not close Move Chart");
    assert!(h.state().message.is_none(), "IME Enter raises no message");
    assert!(chart_still_on_worksheet(&h, id), "IME Enter must not move the chart");
    assert_no_command(&h, journal_before, "chart.moveToSheet", "Move Chart IME Enter");
    assert_no_command(&h, journal_before, "chart.moveToObject", "Move Chart IME Enter");
}

fn goal_seek_harness() -> Harness {
    let mut session = Session::new();
    session.new_workbook();
    session.execute("cell.set", json!({"cell": "A1", "input": "1"})).unwrap();
    session.execute("cell.set", json!({"cell": "B1", "input": "=A1*2"})).unwrap();
    session.execute("selection.set", json!({"cell": "B1"})).unwrap();
    let mut h = harness(session);
    h.state_mut().open_dialog("goalSeek", json!({}));
    h.run_steps(5);
    let dialog = h.state().dialog.as_ref().expect("Goal Seek opens");
    assert_eq!(dialog.name, "goalSeek");
    assert_eq!(dialog.values.get("set").and_then(Json::as_str), Some("B1"), "Goal Seek starts from the active cell");
    h.state_mut().dialog.as_mut().unwrap().values.insert("to".into(), json!("10"));
    h.run_steps(2);
    assert_eq!(h.state().dialog.as_ref().and_then(|d| d.values.get("to")).and_then(Json::as_str), Some("10"), "the target value is in the dialog");
    h
}

#[test]
fn goal_seek_ime_preedit_then_enter_does_not_run_goal_seek() {
    let mut h = goal_seek_harness();
    assert_eq!(cell(&mut h, "A1")["value"], json!(1.0), "the changing cell starts at 1");
    let journal_before = h.state().session.journal.len();
    // The third field is "By changing cell"; the preedit supplies a valid cell name.
    click_dialog_text_field(&mut h, "goalSeek", 2);

    h.input_mut().events.push(Event::Ime(ImeEvent::Preedit { text: "A1".into(), active_range_chars: None }));
    h.run_steps(3);
    assert_eq!(
        h.state().dialog.as_ref().and_then(|d| d.values.get("changing")).and_then(Json::as_str),
        Some("A1"),
        "the preedit reached the By changing cell field"
    );

    press_key(&mut h, Key::Enter);

    assert!(h.state().dialog.is_some(), "Enter after an IME preedit must not confirm Goal Seek");
    assert!(h.state().message.is_none(), "IME Enter raises no message");
    assert_eq!(cell(&mut h, "A1")["value"], json!(1.0), "IME Enter must not run Goal Seek and change A1");
    assert_no_command(&h, journal_before, "data.goalSeek", "Goal Seek IME Enter");
}

fn command_count(h: &Harness, from: usize, id: &str) -> usize {
    journal_since(h, from).iter().filter(|(command, _)| command == id).count()
}

#[test]
fn paste_special_initial_enter_without_focusing_ok_pastes_once() {
    let mut h = paste_special_harness();
    let journal_before = h.state().session.journal.len();

    // This test deliberately focuses no control: it presses Enter in the dialog's freshly opened
    // state. The dialog must still confirm through its default OK action, exactly once.
    press_key(&mut h, Key::Enter);

    assert_eq!(command_count(&h, journal_before, "edit.pasteSpecial"), 1, "initial Enter pastes exactly once");
    assert!(h.state().dialog.is_none(), "initial Enter closes Paste Special");
    assert!(h.state().message.is_none(), "initial Enter raises no message");
    assert_eq!(cell(&mut h, "C1")["value"], json!(2.0), "Paste Special pasted the copied 2 into C1");
    assert_eq!(cell(&mut h, "C2")["value"], json!(3.0), "Paste Special pasted the copied 3 into C2");
}

#[test]
fn move_chart_name_field_enter_moves_once() {
    let (mut h, id) = move_chart_harness();
    let journal_before = h.state().session.journal.len();
    click_dialog_text_field(&mut h, "moveChart", 0);

    press_key(&mut h, Key::Enter);

    assert_eq!(command_count(&h, journal_before, "chart.moveToSheet"), 1, "Enter in the valid Name field moves once");
    assert!(h.state().dialog.is_none(), "Enter in the Name field closes Move Chart");
    assert!(h.state().message.is_none(), "Enter in the Name field raises no message");
    let wb = &h.state().session.doc().expect("active workbook").wb;
    assert_eq!(wb.sheets.len(), 2, "the chart moved to one new chart sheet");
    assert!(wb.sheet(1).is_some_and(|sheet| sheet.is_chart_sheet() && sheet.name == "Chart1"), "the new chart sheet holds the chart");
    assert!(wb.sheet(0).is_some_and(|sheet| sheet.charts.iter().all(|chart| chart.id != id)), "the chart left its worksheet");
    assert_eq!(wb.active_sheet, 1, "the new chart sheet is active");
}

#[test]
fn move_chart_initial_enter_without_focus_confirms_by_default() {
    let (mut h, id) = move_chart_harness();
    let journal_before = h.state().session.journal.len();

    // No field or button is focused by hand: a freshly opened dialog keeps its default Enter.
    press_key(&mut h, Key::Enter);

    assert_eq!(command_count(&h, journal_before, "chart.moveToSheet"), 1, "initial Enter moves the chart exactly once");
    assert!(h.state().dialog.is_none(), "initial Enter closes Move Chart");
    assert!(h.state().message.is_none(), "initial Enter raises no message");
    let wb = &h.state().session.doc().expect("active workbook").wb;
    assert_eq!(wb.sheets.len(), 2, "the chart moved to one new chart sheet");
    assert!(wb.sheet(1).is_some_and(|sheet| sheet.is_chart_sheet() && sheet.name == "Chart1"), "the new chart sheet holds the chart");
    assert!(wb.sheet(0).is_some_and(|sheet| sheet.charts.iter().all(|chart| chart.id != id)), "the chart left its worksheet");
    assert_eq!(wb.active_sheet, 1, "the new chart sheet is active");
}

#[test]
fn goal_seek_valid_fields_non_ime_enter_runs_once() {
    let mut h = goal_seek_harness();
    h.state_mut().dialog.as_mut().expect("Goal Seek is open").values.insert("changing".into(), json!("A1"));
    h.run_steps(2);
    assert_eq!(
        h.state().dialog.as_ref().and_then(|d| d.values.get("changing")).and_then(Json::as_str),
        Some("A1"),
        "the valid changing cell is in the dialog"
    );
    let journal_before = h.state().session.journal.len();
    click_dialog_text_field(&mut h, "goalSeek", 1);

    press_key(&mut h, Key::Enter);

    assert_eq!(command_count(&h, journal_before, "data.goalSeek"), 1, "Enter in a valid Goal Seek field runs once");
    assert!(h.state().dialog.is_none(), "valid Goal Seek Enter closes the dialog");
    assert!(h.state().message.is_none(), "valid Goal Seek Enter raises no message");
    assert_eq!(cell(&mut h, "A1")["value"], json!(5.0), "Goal Seek solved B1 = A1*2 for 10");
}

#[test]
fn format_cells_format_code_ime_preedit_enter_does_not_confirm() {
    let mut session = Session::new();
    session.new_workbook();
    let mut h = harness(session);
    h.state_mut().open_dialog("formatCells", json!({}));
    h.run_steps(6);
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name()), Some("formatCells"), "Format Cells opens");

    // Make a real draft change so a buggy confirm would run home.formatCells, then put the
    // keyboard in the shared Format code field and start an IME composition there.
    let area = dialog_area(&h, "formatCells");
    h.query_all_by_role_and_label(Role::Button, "Currency")
        .find(|n| area.contains(n.rect().center()))
        .expect("Format Cells has its Currency category")
        .click();
    h.run_steps(2);
    let journal_before = h.state().session.journal.len();
    click_dialog_text_field(&mut h, "formatCells", 0);
    h.input_mut().events.push(Event::Ime(ImeEvent::Preedit { text: "0".into(), active_range_chars: None }));
    h.run_steps(3);

    press_key(&mut h, Key::Enter);

    assert!(h.state().dialog.is_some(), "Enter after an IME preedit must not confirm Format Cells");
    assert!(h.state().message.is_none(), "IME Enter raises no message");
    assert_no_command(&h, journal_before, "home.formatCells", "Format Cells IME Enter");
}

#[test]
fn select_data_ime_preedit_enter_does_not_confirm() {
    let (session, id) = chart_session();
    let mut h = harness(session);
    h.state_mut().selected_chart = Some(id);
    h.state_mut().open_dialog("selectData", json!({"chart": id}));
    h.run_steps(5);
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name()), Some("selectData"), "Select Data opens");
    let journal_before = h.state().session.journal.len();
    click_dialog_text_field(&mut h, "selectData", 0);
    h.input_mut().events.push(Event::Ime(ImeEvent::Preedit { text: "A1:B3".into(), active_range_chars: None }));
    h.run_steps(3);

    press_key(&mut h, Key::Enter);

    assert!(h.state().dialog.is_some(), "Enter after an IME preedit must not confirm Select Data");
    assert!(h.state().message.is_none(), "IME Enter raises no message");
    assert_no_command(&h, journal_before, "chart.selectData", "Select Data IME Enter");
}

#[test]
fn from_web_ime_preedit_enter_does_not_confirm() {
    let mut session = Session::new();
    session.new_workbook();
    let mut h = harness(session);
    h.state_mut().open_dialog("fromWeb", json!({}));
    h.run_steps(5);
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name()), Some("fromWeb"), "From Web opens");
    assert_eq!(h.state().dialog.as_ref().and_then(|d| d.values.get("url")).and_then(Json::as_str), Some(""), "the address starts empty");
    let journal_before = h.state().session.journal.len();
    click_dialog_text_field(&mut h, "fromWeb", 0);
    // A space-only preedit keeps a buggy confirm on the blank-address error path: the engine
    // trims it and rejects it before any web request can be made.
    h.input_mut().events.push(Event::Ime(ImeEvent::Preedit { text: " ".into(), active_range_chars: None }));
    h.run_steps(3);

    press_key(&mut h, Key::Enter);

    assert!(h.state().dialog.is_some(), "Enter after an IME preedit must not confirm From Web");
    assert!(h.state().message.is_none(), "IME Enter raises no message");
    assert_no_command(&h, journal_before, "data.fromWeb", "From Web IME Enter");
    assert_no_command(&h, journal_before, "data.query.add", "From Web IME Enter");
}

#[test]
fn insert_picture_ime_preedit_enter_does_not_confirm() {
    let mut session = Session::new();
    session.new_workbook();
    let mut h = harness(session);
    h.state_mut().open_dialog("insertPicture", json!({}));
    h.run_steps(5);
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name()), Some("insertPicture"), "Insert Picture opens");
    assert_eq!(h.state().dialog.as_ref().and_then(|d| d.values.get("path")).and_then(Json::as_str), Some(""), "the picture path starts empty");
    let journal_before = h.state().session.journal.len();
    // The second field is the optional description: composing there leaves the file path empty,
    // so a buggy confirm still has no file to read.
    click_dialog_text_field(&mut h, "insertPicture", 1);
    h.input_mut().events.push(Event::Ime(ImeEvent::Preedit { text: "x".into(), active_range_chars: None }));
    h.run_steps(3);

    press_key(&mut h, Key::Enter);

    assert!(h.state().dialog.is_some(), "Enter after an IME preedit must not confirm Insert Picture");
    assert!(h.state().message.is_none(), "IME Enter raises no message");
    assert_no_command(&h, journal_before, "insert.picture", "Insert Picture IME Enter");
    assert_eq!(h.state().dialog.as_ref().and_then(|d| d.values.get("path")).and_then(Json::as_str), Some(""), "the picture path stays empty");
}
