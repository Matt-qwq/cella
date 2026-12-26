//! Find and Replace stays open while the user goes back to the sheet (Excel's modeless Find):
//! click a cell, copy it, click back into "Find what" and paste the cell there — the paste must
//! land in the field, never on the grid, and focus must return to the field. Arrows and Escape
//! on the sheet belong to the sheet while Find is open; Enter in the field runs Find Next,
//! wraps, and scrolls the match into view.

use std::cell::RefCell;
use std::rc::Rc;

use cella_engine::Session;
use cella_engine::core::{CellRef, Value};
use cella_ui_egui::{Services, SheetApp, grid::Geo};
use egui::accesskit::Role;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, vec2};
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use serde_json::json;

type Harness = egui_kittest::Harness<'static, SheetApp>;

fn harness_with(setup: impl FnOnce(&mut Session)) -> (Harness, Rc<RefCell<Vec<String>>>) {
    let copied = Rc::new(RefCell::new(Vec::new()));
    let received = copied.clone();
    let mut session = Session::new();
    session.new_workbook();
    setup(&mut session);
    let services = Services {
        copy_html: Some(Box::new(move |_html, text| {
            received.borrow_mut().push(text.to_string());
            Ok(())
        })),
        ..Default::default()
    };
    let mut h = egui_kittest::Harness::builder().with_size(vec2(1200.0, 800.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            app.logic(&ui.ctx().clone());
            app.ui(ui);
        },
        SheetApp::new(session, services),
    );
    h.run_steps(4);
    (h, copied)
}

fn open_find(h: &mut Harness) {
    h.state_mut().open_dialog("find", json!({}));
    h.run_steps(6);
}

fn dialog_rect(h: &Harness) -> Rect {
    h.ctx.memory(|m| m.area_rect(egui::Id::unique("dialog").with("find"))).expect("the find dialog has drawn a window")
}

fn cell_center(h: &Harness, a1: &str) -> Pos2 {
    let app = h.state();
    let sheet = app.session.active().unwrap().wb.active().unwrap();
    Geo::new(sheet, app.grid.rect.unwrap(), app.view().scroll).screen_cell_rect(sheet, CellRef::parse(a1).unwrap()).center()
}

fn frame(h: &mut Harness, event: Event) {
    h.input_mut().events.push(event);
    h.run_steps(1);
}

fn click_cell(h: &mut Harness, a1: &str) {
    let pos = cell_center(h, a1);
    if let Some(rect) = h.ctx.memory(|m| m.area_rect(egui::Id::unique("dialog").with("find"))) {
        assert!(!rect.contains(pos), "{a1} must be clickable outside the dialog");
    }
    frame(h, Event::PointerMoved(pos));
    frame(h, Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    frame(h, Event::PointerButton { pos, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(3);
}

fn click_find_what(h: &mut Harness) {
    let rect = dialog_rect(h);
    {
        let field = h.get_all_by_role(Role::TextInput).find(|n| rect.contains(n.rect().center())).expect("the Find what field");
        field.click();
    }
    h.run_steps(3);
    assert!(
        h.get_all_by_role(Role::TextInput).any(|n| rect.contains(n.rect().center()) && n.is_focused()),
        "the Find what field holds keyboard focus after clicking back into it"
    );
}

fn selection_a1(h: &Harness) -> String {
    h.state().session.active().map(|d| d.selection.active.a1()).unwrap_or_default()
}

fn cell_value(h: &Harness, a1: &str) -> Option<Value> {
    let c = CellRef::parse(a1).unwrap();
    h.state().session.active().and_then(|d| d.wb.active().map(|s| s.value(c)))
}

fn what(h: &Harness) -> serde_json::Value {
    h.state().dialog.as_ref().expect("find dialog is open").values.get("what").cloned().unwrap_or(serde_json::Value::Null)
}

fn paste(h: &mut Harness, text: &str) {
    h.input_mut().events.push(Event::Paste(text.to_string()));
    h.run_steps(3);
}

fn copy(h: &mut Harness) {
    h.input_mut().events.push(Event::Copy);
    h.run_steps(2);
}

#[test]
fn search21_copy_cell_then_paste_into_find_what_then_enter_finds_and_wraps() {
    let needle = "needle-1234567890-long";
    let (mut h, copied) = harness_with(|s| {
        s.execute("range.setValues", json!({"range": "A1", "values": [[needle, "x"], ["y", needle]]})).unwrap();
        s.execute("selection.set", json!({"cell": "A1"})).unwrap();
    });
    open_find(&mut h);

    // Back to the sheet: pick the second match cell and copy it.
    click_cell(&mut h, "B2");
    assert_eq!(selection_a1(&h), "B2", "a sheet click selects while Find stays open");
    copy(&mut h);
    assert!(copied.borrow().iter().any(|t| t.contains(needle)), "Ctrl+C on the sheet copied the cell: {:?}", copied.borrow());
    assert!(h.state().dialog.is_some(), "Find stayed open");
    // The exact text the copy published to the system clipboard: range text carries a
    // trailing newline per row, and the real paste path must still find the cell.
    let real_clipboard_text = copied.borrow().last().cloned().expect("the copy published clipboard text");
    assert!(real_clipboard_text.ends_with('\n'), "copied range text ends with a row newline: {real_clipboard_text:?}");

    // Back into Find what: the paste lands in the field, not on the grid.
    click_find_what(&mut h);
    paste(&mut h, &real_clipboard_text);
    assert_eq!(what(&h), json!(needle), "the copied cell text is in Find what");
    assert_eq!(selection_a1(&h), "B2", "pasting into the field did not touch the sheet selection");
    assert!(cell_value(&h, "A3").is_some_and(|v| v.is_empty()), "nothing was pasted onto the grid");

    // Enter runs Find Next from B2 and wraps to the first match at A1.
    h.key_press(Key::Enter);
    h.run_steps(6);
    assert_eq!(selection_a1(&h), "A1", "Enter found the next match, wrapping to the top");
    assert!(h.state().dialog.is_some(), "Find stayed open after Enter");
}

#[test]
fn search21_grid_arrows_and_copy_work_while_find_open() {
    let (mut h, copied) = harness_with(|s| {
        s.execute("range.setValues", json!({"range": "A1", "values": [["a", "b"], ["c", "d"], ["e", "mark-me"]]})).unwrap();
    });
    open_find(&mut h);
    click_cell(&mut h, "B2");
    h.key_press(Key::ArrowDown);
    h.run_steps(3);
    assert_eq!(selection_a1(&h), "B3", "ArrowDown moved the sheet selection while Find is open");
    copy(&mut h);
    assert!(copied.borrow().iter().any(|t| t.contains("mark-me")), "copying B3 published its text");
    assert!(h.state().dialog.is_some(), "Find stayed open");
}

#[test]
fn search21_paste_and_copy_stay_in_the_field_while_it_is_focused() {
    let (mut h, _copied) = harness_with(|s| {
        s.execute("range.setValues", json!({"range": "A1", "values": [["keep-me"]]})).unwrap();
    });
    open_find(&mut h);
    // The field is focused on open: a paste goes there and the sheet is untouched.
    paste(&mut h, "pasted-needle");
    assert_eq!(what(&h), json!("pasted-needle"));
    assert_eq!(selection_a1(&h), "A1");
    assert_eq!(cell_value(&h, "A1"), Some(Value::text("keep-me")));
    // Ctrl+C with the field focused must not copy the sheet selection either.
    copy(&mut h);
    assert!(h.state().session.clipboard.is_none(), "no sheet copy while the field owns the keyboard");
}

#[test]
fn search21_escape_on_the_sheet_cancels_the_copy_not_the_dialog() {
    let (mut h, _copied) = harness_with(|s| {
        s.execute("range.setValues", json!({"range": "A1", "values": [["keep-me"]]})).unwrap();
    });
    open_find(&mut h);
    click_cell(&mut h, "A1");
    copy(&mut h);
    assert!(h.state().session.clipboard.is_some(), "the copy marked the range");
    h.key_press(Key::Escape);
    h.run_steps(4);
    assert!(h.state().session.clipboard.is_none(), "Escape on the sheet cancels the copy (marching ants end)");
    assert!(h.state().dialog.is_some(), "Escape on the sheet does not close Find");
}

#[test]
fn search21_find_all_lists_matches_and_clicking_one_selects_it() {
    let (mut h, _copied) = harness_with(|s| {
        s.execute("range.setValues", json!({"range": "A1", "values": [["multi-one", "x"], ["y", "multi-two"]]})).unwrap();
    });
    open_find(&mut h);
    for ch in "multi".chars() {
        h.input_mut().events.push(Event::Text(ch.to_string()));
        h.run_steps(1);
    }
    h.get_by_label("Find All").click();
    h.run_steps(4);
    let count = h.state().dialog.as_ref().and_then(|d| d.result.as_ref()).and_then(|r| r["count"].as_u64());
    assert_eq!(count, Some(2), "Find All collected both matches");
    h.get_all_by_label_contains("Sheet1  B2").find(|n| n.rect().width() > 80.0).expect("the B2 result row").click();
    h.run_steps(4);
    assert_eq!(selection_a1(&h), "B2", "clicking a Find All result selects that cell");
    assert!(h.state().dialog.is_some(), "Find stayed open");
}

#[test]
fn search21_workbook_scope_wraps_and_scrolls_the_match_into_view() {
    let (mut h, _copied) = harness_with(|s| {
        s.execute("range.setValues", json!({"range": "A1", "values": [["wb-needle"]]})).unwrap();
        s.execute("home.insertSheet", json!({"name": "Second"})).unwrap();
        s.execute("range.setValues", json!({"range": "A300", "values": [["wb-needle"]]})).unwrap();
        s.execute("selection.set", json!({"cell": "A1"})).unwrap();
    });
    open_find(&mut h);
    h.get_by_label("Within workbook").click();
    h.run_steps(3);
    click_find_what(&mut h);
    for ch in "wb-needle".chars() {
        h.input_mut().events.push(Event::Text(ch.to_string()));
        h.run_steps(1);
    }
    h.key_press(Key::Enter);
    h.run_steps(8);
    let active_sheet = h.state().session.active().map(|d| d.wb.active_sheet).unwrap_or_default();
    assert_eq!(active_sheet, 1, "the match is on the second sheet");
    assert_eq!(selection_a1(&h), "A300");
    let visible: Vec<String> = h.get_all_by_role(Role::GridCell).map(|n| n.accesskit_node()).filter_map(|n| n.description()).collect();
    assert!(visible.iter().any(|d| d.starts_with("A300")), "the match scrolled into view: {visible:?}");

    // Next wraps round the workbook back to the first sheet's match.
    h.key_press(Key::Enter);
    h.run_steps(8);
    let active_sheet = h.state().session.active().map(|d| d.wb.active_sheet).unwrap_or_default();
    assert_eq!(active_sheet, 0, "wrap returned to the first sheet");
    assert_eq!(selection_a1(&h), "A1");
}

#[test]
fn search21_engine_find_matches_numbers_long_text_and_wraps() {
    let mut s = Session::new();
    s.new_workbook();
    // The long digit string must be stored as text, not typed input (typed, it parses to an
    // f64 and leading zeros/precision die): Text format first, then the digits verbatim.
    s.execute("home.numberFormat", json!({"range": "A1", "code": "@"})).unwrap();
    s.execute("cell.set", json!({"cell": "A1", "input": "0012345678901234567890123"})).unwrap();
    s.execute("cell.set", json!({"cell": "B1", "input": 9876543210u64})).unwrap();

    let long = s.execute("edit.find", json!({"what": "2345678901234567"})).unwrap();
    assert_eq!(long["cell"], json!("A1"), "a substring of a long numeric text cell matches");

    s.execute("selection.set", json!({"cell": "A1"})).unwrap();
    let num = s.execute("edit.find", json!({"what": "765432"})).unwrap();
    assert_eq!(num["cell"], json!("B1"), "a substring of a number's shown text matches");

    s.execute("selection.set", json!({"cell": "A1"})).unwrap();
    let whole = s.execute("edit.find", json!({"what": "9876543210", "wholeCell": true})).unwrap();
    assert_eq!(whole["cell"], json!("B1"), "the whole shown number matches");

    // From B1 the next long-text match wraps back to A1.
    s.execute("selection.set", json!({"cell": "B1"})).unwrap();
    let wrapped = s.execute("edit.find", json!({"what": "2345678901234567"})).unwrap();
    assert_eq!(wrapped["cell"], json!("A1"), "find wrapped to the top");
}

#[test]
fn search21_f2_edit_while_find_open_types_commits_and_grid_refocuses() {
    let (mut h, _copied) = harness_with(|s| {
        s.execute("range.setValues", json!({"range": "A1", "values": [["a", "b"], ["c", "old"]]})).unwrap();
    });
    open_find(&mut h);
    click_cell(&mut h, "B2");
    h.key_press(Key::F2);
    h.run_steps(6);
    assert!(h.state().editor.is_some(), "F2 opened the cell editor while Find is open");
    h.input_mut().events.push(Event::Text("xyz".into()));
    h.run_steps(3);
    assert_eq!(
        h.state().editor.as_ref().map(|e| e.text.clone()),
        Some("oldxyz".to_string()),
        "typing after F2 reached the editor instead of being swallowed"
    );
    h.key_press(Key::Enter);
    h.run_steps(6);
    assert!(h.state().editor.is_none(), "Enter committed the edit");
    assert_eq!(cell_value(&h, "B2"), Some(Value::text("oldxyz")), "the full edited text landed in B2");
    assert_eq!(selection_a1(&h), "B3", "Enter commit moved down as usual");
    assert!(h.state().dialog.is_some(), "Find stayed open");
    // Focus is back on the grid without another click: arrows move the selection again.
    h.key_press(Key::ArrowDown);
    h.run_steps(3);
    assert_eq!(selection_a1(&h), "B4", "grid keyboard works again after the edit, no click needed");
}

#[test]
fn search21_typing_edit_while_find_open_escape_cancels_without_touching_grid() {
    let (mut h, _copied) = harness_with(|s| {
        s.execute("range.setValues", json!({"range": "A1", "values": [["a", "b"], ["c", "keep"]]})).unwrap();
    });
    open_find(&mut h);
    click_cell(&mut h, "B2");
    h.input_mut().events.push(Event::Text("z".into()));
    h.run_steps(6);
    assert_eq!(h.state().editor.as_ref().map(|e| e.text.clone()), Some("z".to_string()), "typing opened a replacement edit");
    h.input_mut().events.push(Event::Text("q".into()));
    h.run_steps(3);
    assert_eq!(
        h.state().editor.as_ref().map(|e| e.text.clone()),
        Some("zq".to_string()),
        "the second typed character reached the editor, not swallowed"
    );
    h.key_press(Key::Escape);
    h.run_steps(4);
    assert!(h.state().editor.is_none(), "Escape cancelled the edit");
    assert_eq!(cell_value(&h, "B2"), Some(Value::text("keep")), "the cancelled edit never touched the cell");
    assert_eq!(selection_a1(&h), "B2", "cancel did not move the selection");
    assert!(h.state().dialog.is_some(), "Escape cancelled the edit, not Find");
}

#[test]
fn search21_edit_before_find_commits_when_find_field_takes_focus() {
    let (mut h, _copied) = harness_with(|s| {
        s.execute("range.setValues", json!({"range": "A1", "values": [["a", "b"], ["c", "old"]]})).unwrap();
    });
    // Start (but do not finish) editing B2 before Find opens.
    click_cell(&mut h, "B2");
    h.key_press(Key::F2);
    h.run_steps(4);
    h.input_mut().events.push(Event::Text("!".into()));
    h.run_steps(3);
    assert_eq!(h.state().editor.as_ref().map(|e| e.text.clone()), Some("old!".to_string()));
    open_find(&mut h);
    h.run_steps(3);
    assert!(h.state().editor.is_none(), "opening Find committed the pending edit instead of orphaning it unfocused");
    assert_eq!(cell_value(&h, "B2"), Some(Value::text("old!")), "the pending edit text was committed, not lost");
    assert!(h.state().dialog.is_some(), "Find is open");
    // And the keyboard is Find's now: typing fills the query.
    h.input_mut().events.push(Event::Text("o".into()));
    h.run_steps(3);
    assert_eq!(what(&h), json!("o"), "typing after the commit goes to Find what");
}
