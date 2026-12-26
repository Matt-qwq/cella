//! G entry regressions: the real `view.focusCrosshair` command and the View ▸ Show ribbon switch.
//! The default is off; toggling never touches the workbook, selection, undo history or journal.

use cella_engine::Session;
use cella_ui_egui::i18n::Language;
use cella_ui_egui::{Services, SheetApp, UiState};
use egui::accesskit::Role;
use egui::{Event, Key, Pos2};
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use serde_json::json;

type Harness = egui_kittest::Harness<'static, SheetApp>;

fn localized(language: Language, english: &'static str, chinese: &'static str) -> &'static str {
    match language {
        Language::Zh => chinese,
        Language::En => english,
    }
}

fn session_with_values() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s.run("cell.set", json!({"cell": "A1", "input": "地区"})).unwrap();
    s.run("cell.set", json!({"cell": "B1", "input": "城市"})).unwrap();
    s.run("cell.set", json!({"cell": "B2", "input": 12800})).unwrap();
    s.run("selection.set", json!({"range": "A1", "active": "B3"})).unwrap();
    s
}

fn harness(session: Session, ui: UiState, size: egui::Vec2) -> Harness {
    let mut app = SheetApp::new(session, Services::default());
    app.ui = ui;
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

#[test]
fn view_focus_crosshair_is_off_by_default_and_toggles() {
    let mut app = SheetApp::new(session_with_values(), Services::default());
    assert!(!app.focus_crosshair, "the highlight starts off by default");
    let sel0 = app.session.active().unwrap().selection.a1();
    let active0 = app.session.active().unwrap().selection.active.a1();
    let dirty0 = app.session.active().unwrap().is_dirty();
    let undo0 = app.session.active().unwrap().undo.len();
    let journal0 = app.session.journal.len();
    assert!(dirty0 && undo0 > 0 && journal0 > 0, "fixture state is non-zero: dirty={dirty0} undo={undo0} journal={journal0}");
    assert_eq!(active0, "B3", "fixture active cell");

    let on = app.run("view.focusCrosshair", json!({})).expect("empty params toggle the highlight");
    assert!(app.focus_crosshair, "empty params switch it on");
    assert_eq!(on, json!({"on": true}), "the command reports its new state");
    let off = app.run("view.focusCrosshair", json!({})).expect("a second toggle switches it off");
    assert!(!app.focus_crosshair, "empty params switch it off again");
    assert_eq!(off, json!({"on": false}));

    app.run("view.focusCrosshair", json!({"on": true})).expect("explicit on");
    assert!(app.focus_crosshair, "explicit on sets true");
    app.run("view.focusCrosshair", json!({"on": true})).expect("explicit on is idempotent");
    assert!(app.focus_crosshair, "explicit on again stays true");
    app.run("view.focusCrosshair", json!({"on": false})).expect("explicit off");
    assert!(!app.focus_crosshair, "explicit false sets false");

    let doc = app.session.active().unwrap();
    assert_eq!(doc.selection.a1(), sel0, "the selection did not move");
    assert_eq!(doc.selection.active.a1(), active0, "the active cell did not move");
    assert_eq!(doc.is_dirty(), dirty0, "dirty did not change");
    assert_eq!(doc.undo.len(), undo0, "no undo step is added");
    assert_eq!(app.session.journal.len(), journal0, "no journal entry is added");
}

fn view_button_rect(h: &Harness, language: Language) -> egui::Rect {
    // The ribbon cell's accessible name is its tooltip (the long G name): Focus Cell's short
    // label is the visible text, the long name is the hint.
    let label = localized(language, "Highlight Active Row and Column", "高亮当前行列");
    h.get_by_role_and_label(egui::accesskit::Role::Button, label).rect()
}

fn click_at(h: &mut Harness, pos: Pos2) {
    for pressed in [true, false] {
        h.input_mut().events.push(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    h.run_steps(3);
}

#[test]
fn view_show_ribbon_focus_cell_button_exists_after_headings_and_toggles_the_same_switch() {
    for language in [Language::En, Language::Zh] {
        let ui = UiState { language, ribbon_tab: "View".into(), ..Default::default() };
        let mut h = harness(session_with_values(), ui, egui::vec2(1440.0, 900.0));
        let headings = localized(language, "Headings", "标题");
        let stereo = h.get_by_role_and_label(egui::accesskit::Role::Button, headings).rect();
        let focus = view_button_rect(&h, language);
        assert!(focus.width() > 0.0 && focus.height() > 0.0, "{language:?}: the Focus Cell button is laid out: {focus:?}");
        assert!(stereo.width() > 0.0, "{language:?}: Headings button is laid out: {stereo:?}");
        assert!(
            focus.left() >= stereo.right(),
            "{language:?}: Focus Cell sits after Headings in the Show group: headings {stereo:?} focus {focus:?}"
        );
        assert_eq!(focus.top(), stereo.top(), "{language:?}: Focus Cell shares the Headings row: {focus:?} vs {stereo:?}");

        assert!(!h.state().focus_crosshair, "{language:?}: default off");
        click_at(&mut h, focus.center());
        assert!(h.state().focus_crosshair, "{language:?}: the ribbon button switches the highlight on");
        let focus = view_button_rect(&h, language);
        click_at(&mut h, focus.center());
        assert!(!h.state().focus_crosshair, "{language:?}: the ribbon button switches it off again");
    }
}

#[test]
fn focus_crosshair_ribbon_button_does_not_touch_the_workbook_or_the_status_bar() {
    let ui = UiState { language: Language::En, ribbon_tab: "View".into(), ..Default::default() };
    let mut h = harness(session_with_values(), ui, egui::vec2(1200.0, 800.0));
    let doc = h.state().session.active().unwrap();
    let before = (doc.selection.a1(), doc.selection.active.a1(), doc.is_dirty(), doc.undo.len(), h.state().session.journal.len());
    let status = h.get_by_role_and_label(egui::accesskit::Role::Button, "Status Bar").rect();
    assert!(status.width() > 0.0, "the status bar entry is present");
    let focus_button = view_button_rect(&h, Language::En);
    click_at(&mut h, focus_button.center());
    assert!(h.state().focus_crosshair);
    let doc = h.state().session.active().unwrap();
    let after = (doc.selection.a1(), doc.selection.active.a1(), doc.is_dirty(), doc.undo.len(), h.state().session.journal.len());
    assert_eq!(before, after, "toggling the highlight leaves the workbook and journal alone");
    assert!(h.get_by_role_and_label(egui::accesskit::Role::Button, "Status Bar").rect().width() > 0.0, "the status bar entry stays in place");
}

fn open_search(h: &mut Harness) {
    h.state_mut().open_dialog("commandSearch", json!({}));
    h.run_steps(6);
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name.as_str()), Some("commandSearch"));
}

fn type_text(h: &mut Harness, text: &str) {
    for ch in text.chars() {
        h.input_mut().events.push(Event::Text(ch.to_string()));
        h.run_steps(1);
    }
    h.run_steps(1);
}

/// The result rows are the dialog's Button nodes; their label starts with the row's command name.
fn search_labels_painted(h: &Harness) -> Vec<String> {
    h.query_all_by(|n| n.role() == Role::Button).filter_map(|n| n.accesskit_node().label()).collect()
}

#[test]
fn command_search_reaches_focus_cell_by_short_long_id_chinese_and_english() {
    for language in [Language::En, Language::Zh] {
        for query in ["Focus Cell", "Highlight Active Row and Column", "view.focusCrosshair", "行列高亮", "高亮当前行列"] {
            let ui = UiState { language, ..Default::default() };
            let mut h = harness(session_with_values(), ui, egui::vec2(1200.0, 800.0));
            assert!(!h.state().focus_crosshair);
            open_search(&mut h);
            type_text(&mut h, query);
            let labels = search_labels_painted(&h);
            assert!(
                labels.iter().any(|l| l.contains("Focus Cell") || l.contains("行列高亮")),
                "{language:?} query {query:?}: Focus Cell result is shown: {labels:?}"
            );
            // All five names (short, long, id, both Chinese names) are exact hits, so the
            // regular auto-target runs on Enter with no ArrowDown.
            h.key_press(Key::Enter);
            h.run_steps(4);
            assert!(h.state().focus_crosshair, "{language:?} query {query:?}: Enter ran view.focusCrosshair");
            assert!(h.state().dialog.is_none(), "{language:?} query {query:?}: the search closes after running");
        }
    }
}

#[test]
fn command_search_escape_leaves_focus_crosshair_untouched() {
    let ui = UiState { language: Language::En, ..Default::default() };
    let mut h = harness(session_with_values(), ui, egui::vec2(1200.0, 800.0));
    open_search(&mut h);
    type_text(&mut h, "Focus Cell");
    h.key_press(Key::Escape);
    h.run_steps(4);
    assert!(!h.state().focus_crosshair, "Esc closes the search and does not toggle the highlight");
    assert!(h.state().dialog.is_none(), "Esc closes the search");
}
