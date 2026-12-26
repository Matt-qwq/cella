//! Round 4 Find and Replace keyboard safety probes.
//!
//! The tests drive the real `SheetApp`, the real dialog widgets and real keyboard focus through the
//! existing public surface. They assert the cell values, command journal, undo and selection, not
//! snapshots or implementation details.

use cella_engine::Session;
use cella_engine::core::CellRef;
use cella_ui_egui::SheetApp;
use egui::accesskit::Role;
use egui::{Event, ImeEvent, Key, Modifiers, Rect, vec2};
use egui_kittest::kittest::Queryable as _;
use serde_json::{Value as Json, json};

type Harness = egui_kittest::Harness<'static, SheetApp>;

/// Three identical matching cells with the first one selected, so a Replace or Find Next that
/// moves twice is visible and the next match is unambiguous.
fn replace_session() -> Session {
    let mut session = Session::new();
    session.new_workbook();
    session.execute("range.setValues", json!({"range": "A1:A3", "values": [["x"], ["x"], ["x"]]})).expect("three matching cells");
    session.execute("selection.set", json!({"cell": "A1"})).expect("the selection starts on the first match");
    session
}

fn harness(session: Session, compact: bool) -> Harness {
    let (size, scale) = if compact { (vec2(360.0, 700.0), 100) } else { (vec2(1200.0, 800.0), 100) };
    let mut app = SheetApp::new(session, Default::default());
    app.ui.interface_scale = scale;
    let mut h = egui_kittest::Harness::builder().with_size(size).build_ui_state(
        |ui, app: &mut SheetApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        app,
    );
    h.ctx.set_fonts(cella_ui_egui::theme::font_definitions());
    h.run_steps(6);
    let width = h.ctx.content_rect().width();
    if compact {
        assert!(width < 400.0, "the compact fixture must be narrower than 400 logical points, got {width}");
    } else {
        assert!(width >= 400.0, "the regular fixture must be at least 400 logical points wide, got {width}");
    }
    h
}

fn open_find(h: &mut Harness, replace: bool) {
    h.state_mut().open_dialog("find", json!({"replace": replace}));
    h.run_steps(6);
    let dialog = h.state().dialog.as_ref().expect("the Find dialog opens");
    assert_eq!(dialog.name, "find");
    assert_eq!(dialog.tab.as_str(), if replace { "Replace" } else { "Find" });
}

fn set_find_values(h: &mut Harness, what: &str, with: &str) {
    {
        let dialog = h.state_mut().dialog.as_mut().expect("the Find dialog is open");
        dialog.values.insert("what".into(), json!(what));
        dialog.values.insert("with".into(), json!(with));
    }
    h.run_steps(3);
}

fn dialog_rect(h: &Harness) -> Rect {
    h.ctx.memory(|m| m.area_rect(egui::Id::unique("dialog").with("find"))).expect("the Find dialog has drawn a window")
}

fn focus_dialog_button(h: &mut Harness, label: &str) {
    let rect = dialog_rect(h);
    {
        let button = h
            .query_all_by_role_and_label(Role::Button, label)
            .find(|n| rect.contains(n.rect().center()))
            .unwrap_or_else(|| panic!("the Find dialog has a {label:?} button"));
        button.focus();
    }
    h.run_steps(2);
    let rect = dialog_rect(h);
    assert!(
        h.query_all_by_role_and_label(Role::Button, label).any(|n| rect.contains(n.rect().center()) && n.is_focused()),
        "the Find dialog's {label:?} button holds real keyboard focus"
    );
}

fn key_event(key: Key, pressed: bool) -> Event {
    Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers: Modifiers::NONE }
}

fn press_key(h: &mut Harness, key: Key) {
    h.input_mut().events.extend([key_event(key, true), key_event(key, false)]);
    h.run_steps(3);
}

fn journal_since(h: &Harness, from: usize) -> Vec<(String, Json)> {
    h.state().session.journal.iter().skip(from).cloned().collect()
}

fn cell_text(h: &Harness, address: &str) -> String {
    let at = CellRef::parse(address).expect("a cell address");
    h.state().session.active().and_then(|d| d.wb.active().map(|sh| sh.input_text(at))).unwrap_or_default()
}

fn selected_a1(h: &Harness) -> String {
    h.state().session.active().map(|doc| doc.selection.a1()).unwrap_or_default()
}

fn undo_len(h: &Harness) -> usize {
    h.state().session.active().map(|d| d.undo.len()).unwrap_or(0)
}

fn dialog_text(h: &Harness, key: &str) -> Option<String> {
    h.state().dialog.as_ref().and_then(|d| d.values.get(key)).and_then(Json::as_str).map(str::to_owned)
}

fn assert_replace_enter(compact: bool) {
    let mut h = harness(replace_session(), compact);
    open_find(&mut h, true);
    set_find_values(&mut h, "x", "y");
    focus_dialog_button(&mut h, "Replace");
    let journal_before = h.state().session.journal.len();
    let undo_before = undo_len(&h);

    press_key(&mut h, Key::Enter);

    assert_eq!(cell_text(&h, "A1"), "y", "Replace replaces the current matching cell");
    assert_eq!(cell_text(&h, "A2"), "x", "Replace must not skip to and replace the next cell");
    assert_eq!(cell_text(&h, "A3"), "x", "Replace leaves the third match alone");
    assert_eq!(selected_a1(&h), "A2", "Replace moves to the next match exactly once");
    let new = journal_since(&h, journal_before);
    assert_eq!(
        new.iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>(),
        vec!["edit.replace", "edit.find"],
        "Replace runs one replacement and one Find Next, with no extra Find Next"
    );
    assert_eq!(undo_len(&h), undo_before + 1, "the Replace press adds one undo step");
    h.state_mut().run("edit.undo", json!({})).expect("one undo reverts the replace");
    h.run_steps(2);
    for address in ["A1", "A2", "A3"] {
        assert_eq!(cell_text(&h, address), "x", "one undo restores {address}");
    }
}

fn assert_ime_same_frame_does_not_search(compact: bool) {
    let mut h = harness(replace_session(), compact);
    open_find(&mut h, false);
    assert!(h.get_by_role_and_label(Role::TextInput, "Find what").is_focused(), "the Find what field holds real keyboard focus");
    let journal_before = h.state().session.journal.len();

    h.input_mut().events.push(Event::Ime(ImeEvent::Preedit { text: "x".into(), active_range_chars: None }));
    h.input_mut().events.extend([key_event(Key::Enter, true), key_event(Key::Enter, false)]);
    h.run_steps(3);
    assert_eq!(selected_a1(&h), "A1", "Enter in the same frame as an IME preedit must not search");
    assert!(journal_since(&h, journal_before).is_empty(), "Enter in the same frame as an IME preedit runs no command");
    assert_eq!(dialog_text(&h, "what").as_deref(), Some("x"), "the IME preedit reached the Find what field");

    h.input_mut().events.push(Event::Ime(ImeEvent::Commit("x".into())));
    h.run_steps(3);
    press_key(&mut h, Key::Enter);
    assert_eq!(selected_a1(&h), "A2", "a fresh Enter after the IME commit runs Find Next");
    assert_eq!(
        journal_since(&h, journal_before).iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>(),
        vec!["edit.find"],
        "the fresh Enter runs one Find Next"
    );
}

fn assert_ime_across_frames_does_not_search(compact: bool) {
    let mut h = harness(replace_session(), compact);
    open_find(&mut h, false);
    assert!(h.get_by_role_and_label(Role::TextInput, "Find what").is_focused(), "the Find what field holds real keyboard focus");
    let journal_before = h.state().session.journal.len();

    h.input_mut().events.push(Event::Ime(ImeEvent::Preedit { text: "x".into(), active_range_chars: None }));
    h.run_steps(3);
    assert_eq!(dialog_text(&h, "what").as_deref(), Some("x"), "the IME preedit reached the Find what field");
    assert_eq!(selected_a1(&h), "A1", "a preedit frame alone must not search");

    press_key(&mut h, Key::Enter);
    assert_eq!(selected_a1(&h), "A1", "Enter on a later frame while the preedit is active must not search");
    assert!(journal_since(&h, journal_before).is_empty(), "the later-frame Enter runs no command");

    h.input_mut().events.push(Event::Ime(ImeEvent::Commit("x".into())));
    h.run_steps(3);
    press_key(&mut h, Key::Enter);
    assert_eq!(selected_a1(&h), "A2", "a fresh Enter after the IME commit runs Find Next");
    assert_eq!(
        journal_since(&h, journal_before).iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>(),
        vec!["edit.find"],
        "the fresh Enter runs one Find Next"
    );
}

fn assert_find_all_enter_does_not_move(compact: bool) {
    let mut h = harness(replace_session(), compact);
    open_find(&mut h, false);
    set_find_values(&mut h, "x", "");
    focus_dialog_button(&mut h, "Find All");
    let journal_before = h.state().session.journal.len();

    press_key(&mut h, Key::Enter);

    assert_eq!(selected_a1(&h), "A1", "Find All must not move the selection");
    let new = journal_since(&h, journal_before);
    assert_eq!(new.len(), 1, "focused Find All runs exactly one search");
    assert_eq!(new[0].0, "edit.find");
    assert_eq!(new[0].1.get("all").and_then(Json::as_bool), Some(true), "the one search is the all-results search");
    let count = h.state().dialog.as_ref().and_then(|d| d.result.as_ref()).and_then(|r| r["count"].as_u64());
    assert_eq!(count, Some(3), "Find All still reports all three matches");
}

fn assert_close_enter_does_not_search(compact: bool) {
    let mut h = harness(replace_session(), compact);
    open_find(&mut h, false);
    set_find_values(&mut h, "x", "");
    focus_dialog_button(&mut h, "Close");
    let journal_before = h.state().session.journal.len();

    press_key(&mut h, Key::Enter);

    assert!(h.state().dialog.is_none(), "the focused Close button still closes the Find dialog");
    assert_eq!(selected_a1(&h), "A1", "Enter on Close must not run Find Next");
    assert!(journal_since(&h, journal_before).is_empty(), "Enter on Close runs no search");
}

#[test]
fn regular_replace_button_enter_replaces_current_cell_once_moves_once_and_undoes() {
    assert_replace_enter(false);
}

#[test]
fn compact_replace_button_enter_replaces_current_cell_once_moves_once_and_undoes() {
    assert_replace_enter(true);
}

#[test]
fn regular_ime_preedit_enter_in_the_same_frame_does_not_search_and_a_fresh_enter_does() {
    assert_ime_same_frame_does_not_search(false);
}

#[test]
fn compact_ime_preedit_enter_in_the_same_frame_does_not_search_and_a_fresh_enter_does() {
    assert_ime_same_frame_does_not_search(true);
}

#[test]
fn regular_ime_preedit_across_frames_does_not_search_and_a_fresh_enter_does() {
    assert_ime_across_frames_does_not_search(false);
}

#[test]
fn compact_ime_preedit_across_frames_does_not_search_and_a_fresh_enter_does() {
    assert_ime_across_frames_does_not_search(true);
}

#[test]
fn regular_find_all_button_enter_does_not_move_the_selection() {
    assert_find_all_enter_does_not_move(false);
}

#[test]
fn compact_find_all_button_enter_does_not_move_the_selection() {
    assert_find_all_enter_does_not_move(true);
}

#[test]
fn regular_close_button_enter_does_not_search() {
    assert_close_enter_does_not_search(false);
}

#[test]
fn compact_close_button_enter_does_not_search() {
    assert_close_enter_does_not_search(true);
}
