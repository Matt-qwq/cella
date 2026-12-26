//! Round 4 keyboard safety probes, written red-first from read-only source review.
//!
//! These tests drive the real `SheetApp` and accessibility tree through only the existing public
//! API. They assert the data, command journal and real keyboard focus; they do not introduce a
//! product API for the tests. The harness is run by QA after this file lands.

use std::sync::{Arc, Mutex};

use cella_engine::Session;
use cella_ui_egui::i18n::Language;
use cella_ui_egui::{Services, SheetApp};
use egui::accesskit::Role;
use egui::{Event, ImeEvent, Key, Modifiers, Rect, Vec2, vec2};
use egui_kittest::kittest::Queryable as _;
use serde_json::json;

type Harness = egui_kittest::Harness<'static, SheetApp>;

fn new_session() -> Session {
    let mut session = Session::new();
    session.new_workbook();
    session
}

fn harness_with(session: Session, services: Services, size: Vec2, language: Language, percent: u16) -> Harness {
    let mut app = SheetApp::new(session, services);
    app.ui.language = language;
    app.ui.interface_scale = percent;
    let mut h = egui_kittest::Harness::builder().with_size(size).build_ui_state(
        |ui, app: &mut SheetApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        app,
    );
    h.run_steps(6);
    h
}

fn narrow_more_commands_harness() -> Harness {
    let mut app =
        SheetApp::new(new_session(), Services { pick_save: Some(Box::new(|_suggested: &str| -> Option<String> { None })), ..Default::default() });
    app.ui.language = Language::En;
    app.ui.interface_scale = 200;
    app.ui.ribbon_tab = "Home".into();
    let mut h = egui_kittest::Harness::builder().with_size(vec2(640.0, 420.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        app,
    );
    h.ctx.set_fonts(cella_ui_egui::theme::font_definitions());
    h.run_steps(6);
    assert!(
        (h.ctx.content_rect().width() - 320.0).abs() <= 1.0,
        "the test reproduces the 320 logical px narrow window, got {}",
        h.ctx.content_rect().width()
    );
    h
}

fn dialog_rect(h: &Harness, name: &str) -> Rect {
    h.ctx.memory(|m| m.area_rect(egui::Id::unique("dialog").with(name))).expect("the dialog has drawn a window")
}

fn key_event(key: Key, pressed: bool) -> Event {
    Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers: Modifiers::NONE }
}

fn key(h: &mut Harness, key: Key, modifiers: Modifiers) {
    h.input_mut().events.push(Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers });
    h.input_mut().events.push(Event::Key { key, physical_key: Some(key), pressed: false, repeat: false, modifiers });
    h.run_steps(2);
}

fn type_text(h: &mut Harness, text: &str) {
    for ch in text.chars() {
        h.input_mut().events.push(Event::Text(ch.to_string()));
        h.run_steps(1);
    }
    h.run_steps(1);
}

/// Gives a dialog field real pointer/keyboard focus through Kittest.
fn click_field(h: &mut Harness, role: Role, dialog: Rect) {
    {
        let field = h.get_all_by_role(role).find(|n| dialog.contains(n.rect().center())).expect("the dialog's field is in the accessibility tree");
        field.click();
    }
    h.run_steps(2);
    assert!(h.get_all_by_role(role).any(|n| dialog.contains(n.rect().center()) && n.is_focused()), "the dialog's field holds real keyboard focus");
}

fn services_counting_save_picks() -> (Services, Arc<Mutex<usize>>) {
    let picks = Arc::new(Mutex::new(0usize));
    let counter = Arc::clone(&picks);
    let services = Services {
        pick_save: Some(Box::new(move |_suggested: &str| -> Option<String> {
            *counter.lock().unwrap() += 1;
            None
        })),
        ..Default::default()
    };
    (services, picks)
}

fn enter_in_multiline_dialog_adds_newline(threaded: bool, name: &str, command: &str) {
    let mut h = harness_with(new_session(), Services::default(), vec2(1200.0, 800.0), Language::En, 100);
    h.state_mut().open_dialog("comment", json!({"threaded": threaded}));
    h.run_steps(6);
    {
        let dialog = h.state().dialog.as_ref().expect("the comment/note dialog opens");
        assert_eq!(dialog.name, name, "the threaded flag picks the comment or note dialog");
        assert_eq!(dialog.command, Some(command), "the dialog is attached to its command");
    }
    let rect = dialog_rect(&h, name);
    click_field(&mut h, Role::MultilineTextInput, rect);
    type_text(&mut h, "First line");
    let journal_before = h.state().session.journal.len();
    key(&mut h, Key::Enter, Modifiers::NONE);
    h.run_steps(2);
    let Some(dialog) = h.state().dialog.as_ref() else {
        panic!("{name}: Enter in the multiline field closed the dialog instead of adding a newline");
    };
    let text = dialog.values.get("text").and_then(|v| v.as_str()).unwrap_or_default().to_string();
    assert!(text.contains('\n'), "{name}: Enter adds a newline to the dialog text, got {text:?}");
    let committed = h.state().session.active().and_then(|d| d.wb.active().and_then(|sh| sh.comments.get(&d.selection.active).cloned()));
    assert!(committed.is_none(), "{name}: the still-open dialog has not written a comment or note");
    assert_eq!(h.state().session.journal.len(), journal_before, "{name}: Enter in the multiline field runs no command");
}

#[test]
fn enter_in_comment_multiline_field_adds_a_newline_instead_of_confirming() {
    enter_in_multiline_dialog_adds_newline(true, "comment", "review.newComment");
}

#[test]
fn enter_in_note_multiline_field_adds_a_newline_instead_of_confirming() {
    enter_in_multiline_dialog_adds_newline(false, "note", "review.newNote");
}

#[test]
fn enter_on_a_focused_cancel_button_cancels_a_single_line_dialog_without_confirming() {
    let (services, picks) = services_counting_save_picks();
    let mut h = harness_with(new_session(), services, vec2(1200.0, 800.0), Language::En, 100);
    h.state_mut().open_dialog("saveCopy", json!({"format": "xlsx"}));
    h.run_steps(6);
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name()), Some("saveCopy"), "the single-line dialog opens");
    let rect = dialog_rect(&h, "saveCopy");
    assert_eq!(
        h.get_all_by_role(Role::TextInput).filter(|n| rect.contains(n.rect().center())).count(),
        1,
        "Save a Copy has its single-line path field"
    );
    assert!(!h.query_all_by_role(Role::MultilineTextInput).any(|n| rect.contains(n.rect().center())), "Save a Copy is a single-line dialog");
    let journal_before = h.state().session.journal.len();
    {
        let cancel = h.get_by_role_and_label(Role::Button, "Cancel");
        cancel.focus();
    }
    h.run_steps(2);
    assert!(h.get_by_role_and_label(Role::Button, "Cancel").is_focused(), "Cancel has real keyboard focus");
    // Once the first field has taken focus on open, Save a Copy must stop asking for it, or moving
    // the keyboard to Cancel would be undone on the next frame.
    h.run_steps(4);
    assert!(
        h.get_by_role_and_label(Role::Button, "Cancel").is_focused(),
        "Save a Copy stops requesting the first field after its initial focus lands"
    );
    key(&mut h, Key::Enter, Modifiers::NONE);
    h.run_steps(2);
    assert!(h.state().dialog.is_none(), "Enter on Cancel closes the dialog through Cancel");
    assert_eq!(*picks.lock().unwrap(), 0, "Enter on focused Cancel confirmed the dialog and requested the save picker");
    assert_eq!(h.state().session.journal.len(), journal_before, "Enter on focused Cancel ran a save command");
}

#[test]
fn ime_preedit_or_commit_with_enter_does_not_confirm_a_normal_dialog() {
    let (services, picks) = services_counting_save_picks();
    let mut h = harness_with(new_session(), services, vec2(1200.0, 800.0), Language::En, 100);
    h.state_mut().open_dialog("saveCopy", json!({"format": "xlsx"}));
    h.run_steps(6);
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name()), Some("saveCopy"), "the ordinary single-line dialog is open");
    let rect = dialog_rect(&h, "saveCopy");
    click_field(&mut h, Role::TextInput, rect);
    let journal_before = h.state().session.journal.len();

    // Enter arriving in the same frame as an IME preedit must not run the dialog's command.
    h.input_mut().events.push(Event::Ime(ImeEvent::Preedit { text: "pin".into(), active_range_chars: None }));
    h.input_mut().events.extend([key_event(Key::Enter, true), key_event(Key::Enter, false)]);
    h.run_steps(3);
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name()), Some("saveCopy"), "Enter in an IME preedit frame must not confirm a normal dialog");
    let preedit_text = h.state().dialog.as_ref().and_then(|d| d.values.get("path")).and_then(|v| v.as_str()).unwrap_or_default().to_string();
    assert!(preedit_text.contains("pin"), "the preedit reached the single-line field, got {preedit_text:?}");
    assert_eq!(*picks.lock().unwrap(), 0, "the preedit frame's Enter did not confirm the dialog or request the save picker");
    assert_eq!(h.state().session.journal.len(), journal_before, "the preedit frame's Enter ran no command");

    // Enter arriving in the same frame as an IME commit must likewise not submit the dialog.
    h.input_mut().events.push(Event::Ime(ImeEvent::Commit("中文".into())));
    h.input_mut().events.extend([key_event(Key::Enter, true), key_event(Key::Enter, false)]);
    h.run_steps(3);
    let Some(dialog) = h.state().dialog.as_ref() else {
        panic!("Enter in an IME commit frame confirmed a normal dialog");
    };
    let text = dialog.values.get("path").and_then(|v| v.as_str()).unwrap_or_default().to_string();
    assert!(text.contains("中文"), "the IME commit reached the dialog field, got {text:?}");
    assert!(!text.contains("pin"), "the IME commit replaced the preedit, got {text:?}");
    assert_eq!(*picks.lock().unwrap(), 0, "the commit frame's Enter did not confirm the dialog or request the save picker");
    assert_eq!(h.state().session.journal.len(), journal_before, "the commit frame's Enter ran no command");
}

#[test]
fn enter_on_a_later_frame_while_preedit_is_active_does_not_confirm() {
    let (services, picks) = services_counting_save_picks();
    let mut h = harness_with(new_session(), services, vec2(1200.0, 800.0), Language::En, 100);
    h.state_mut().open_dialog("saveCopy", json!({"format": "xlsx"}));
    h.run_steps(6);
    let rect = dialog_rect(&h, "saveCopy");
    click_field(&mut h, Role::TextInput, rect);
    let journal_before = h.state().session.journal.len();

    h.input_mut().events.push(Event::Ime(ImeEvent::Preedit { text: "pin".into(), active_range_chars: None }));
    h.run_steps(3);
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name()), Some("saveCopy"), "the preedit frame leaves the single-line dialog open");

    key(&mut h, Key::Enter, Modifiers::NONE);
    h.run_steps(2);
    assert_eq!(
        h.state().dialog.as_ref().map(|d| d.name()),
        Some("saveCopy"),
        "Enter on a later frame while the preedit is still active must not confirm the dialog"
    );
    assert_eq!(*picks.lock().unwrap(), 0, "the later-frame Enter did not request the save picker");
    assert_eq!(h.state().session.journal.len(), journal_before, "the later-frame Enter ran no command");
}

#[test]
fn ime_commit_across_frames_then_a_fresh_enter_confirms() {
    let (services, picks) = services_counting_save_picks();
    let mut h = harness_with(new_session(), services, vec2(1200.0, 800.0), Language::En, 100);
    h.state_mut().open_dialog("saveCopy", json!({"format": "xlsx"}));
    h.run_steps(6);
    let rect = dialog_rect(&h, "saveCopy");
    click_field(&mut h, Role::TextInput, rect);
    let journal_before = h.state().session.journal.len();

    h.input_mut().events.push(Event::Ime(ImeEvent::Preedit { text: "pin".into(), active_range_chars: None }));
    h.run_steps(3);
    h.input_mut().events.push(Event::Ime(ImeEvent::Commit("中文".into())));
    h.run_steps(3);
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name()), Some("saveCopy"), "a commit in a later frame leaves the dialog open");
    let path = h.state().dialog.as_ref().and_then(|d| d.values.get("path")).and_then(|v| v.as_str()).unwrap_or_default().to_string();
    assert!(path.contains("中文"), "the later-frame commit reached the path field, got {path:?}");
    assert!(!path.contains("pin"), "the later-frame commit replaced the preedit, got {path:?}");
    assert_eq!(*picks.lock().unwrap(), 0, "the commit frame did not request the save picker");

    key(&mut h, Key::Enter, Modifiers::NONE);
    h.run_steps(2);
    assert!(h.state().dialog.is_none(), "a fresh Enter after the IME commit confirms the single-line dialog");
    assert_eq!(*picks.lock().unwrap(), 1, "the fresh Enter asks the save picker once");
    assert_eq!(h.state().session.journal.len(), journal_before, "the cancelled save picker ran no save command");
}

#[allow(deprecated)]
#[test]
fn ime_cancel_or_disable_event_ends_composition_so_a_fresh_enter_confirms() {
    let cancel_events = [ImeEvent::Preedit { text: String::new(), active_range_chars: None }, ImeEvent::Disabled];
    for cancel in cancel_events {
        let (services, picks) = services_counting_save_picks();
        let mut h = harness_with(new_session(), services, vec2(1200.0, 800.0), Language::En, 100);
        h.state_mut().open_dialog("saveCopy", json!({"format": "xlsx"}));
        h.run_steps(6);
        let rect = dialog_rect(&h, "saveCopy");
        click_field(&mut h, Role::TextInput, rect);
        let journal_before = h.state().session.journal.len();

        h.input_mut().events.push(Event::Ime(ImeEvent::Preedit { text: "pin".into(), active_range_chars: None }));
        h.run_steps(3);
        h.input_mut().events.push(Event::Ime(cancel));
        h.run_steps(3);
        assert_eq!(h.state().dialog.as_ref().map(|d| d.name()), Some("saveCopy"), "dismissing the IME leaves the single-line dialog open");
        assert_eq!(*picks.lock().unwrap(), 0, "the dismissal frame did not request the save picker");

        key(&mut h, Key::Enter, Modifiers::NONE);
        h.run_steps(2);
        assert!(h.state().dialog.is_none(), "a fresh Enter after the IME is dismissed confirms the dialog");
        assert_eq!(*picks.lock().unwrap(), 1, "the fresh Enter asks the save picker once");
        assert_eq!(h.state().session.journal.len(), journal_before, "the cancelled save picker ran no save command");
    }
}

#[test]
fn share_save_a_copy_focuses_the_first_field_without_confirming() {
    let (services, picks) = services_counting_save_picks();
    let mut h = harness_with(new_session(), services, vec2(1200.0, 800.0), Language::En, 100);
    let journal_before = h.state().session.journal.len();

    {
        let share = h.get_by_role_and_label(Role::Button, "Share");
        share.focus();
    }
    h.run_steps(2);
    assert!(h.get_by_role_and_label(Role::Button, "Share").is_focused(), "Share takes keyboard focus");
    key(&mut h, Key::Enter, Modifiers::NONE);
    h.run_steps(3);

    let copy_label = "Save a Copy as Excel Workbook (.xlsx)…";
    {
        let item = h.get_by_role_and_label(Role::Button, copy_label);
        item.focus();
    }
    h.run_steps(2);
    assert!(h.get_by_role_and_label(Role::Button, copy_label).is_focused(), "Save a Copy takes keyboard focus in Share");
    key(&mut h, Key::Enter, Modifiers::NONE);
    h.run_steps(5);

    assert_eq!(
        h.state().dialog.as_ref().map(|d| d.name()),
        Some("saveCopy"),
        "Share > Save a Copy opens its dialog and the activating Enter does not confirm it"
    );
    assert_eq!(*picks.lock().unwrap(), 0, "opening Save a Copy must not request the save picker");
    assert_eq!(h.state().session.journal.len(), journal_before, "opening Save a Copy must not run a save command");
    assert_eq!(
        h.state().dialog.as_ref().and_then(|d| d.values.get("path")).and_then(|v| v.as_str()),
        Some(""),
        "Save a Copy stays at its empty path input"
    );

    let rect = dialog_rect(&h, "saveCopy");
    assert_eq!(
        h.get_all_by_role(Role::TextInput).filter(|n| rect.contains(n.rect().center())).count(),
        1,
        "Save a Copy has exactly one single-line field inside its dialog"
    );
    let field = h
        .get_all_by_role(Role::TextInput)
        .find(|n| rect.contains(n.rect().center()))
        .expect("Save a Copy's first field is in the accessibility tree");
    assert!(field.is_focused(), "Save a Copy opens with its first field focused");
}

#[test]
fn escape_closes_the_narrow_more_commands_menu_and_returns_focus_to_its_trigger() {
    let mut h = narrow_more_commands_harness();
    {
        let trigger = h.get_by_role_and_label(Role::Button, "More commands");
        trigger.focus();
    }
    h.run_steps(2);
    assert!(h.get_by_role_and_label(Role::Button, "More commands").is_focused(), "More commands takes keyboard focus");
    key(&mut h, Key::Enter, Modifiers::NONE);
    h.run_steps(4);
    assert!(h.query_all_by_label("AutoSave").next().is_some(), "Enter opens the narrow More commands menu");
    {
        let row = h.get_by_label("AutoSave");
        row.focus();
    }
    h.run_steps(2);
    assert!(h.get_by_label("AutoSave").is_focused(), "AutoSave takes keyboard focus in the More commands menu");
    let autosave_before = h.state().ui.autosave;
    let journal_before = h.state().session.journal.len();
    key(&mut h, Key::Escape, Modifiers::NONE);
    h.run_steps(2);
    assert!(h.query_all_by_label("AutoSave").next().is_none(), "Escape closes the narrow More commands menu");
    assert!(h.get_by_role_and_label(Role::Button, "More commands").is_focused(), "Escape returns focus to the More commands trigger");
    assert_eq!(h.state().ui.autosave, autosave_before, "Escape does not toggle AutoSave");
    assert_eq!(h.state().session.journal.len(), journal_before, "Escape runs no command");
}
