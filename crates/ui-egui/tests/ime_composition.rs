//! IME composition (F2, `docs/feel.md`): the platform's commit reaches the cell, a composition
//! owns Enter/Esc until it commits, and the preedit and the commit replace each other rather than
//! piling up.
use cella_engine::Session;
use cella_ui_egui::SheetApp;
use egui::{Context, Event, ImeEvent, Key, Modifiers, RawInput, Rect, pos2, vec2};
use serde_json::json;

fn frame(ctx: &Context, app: &mut SheetApp, time: f64, events: Vec<Event>) {
    let mut output = ctx.run_ui(
        RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1200.0, 800.0))), time: Some(time), events, ..Default::default() },
        |ui| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
    );
    output.textures_delta.clear();
}

fn key(key: Key, modifiers: Modifiers) -> Event {
    Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }
}

fn preedit(text: &str) -> Event {
    Event::Ime(ImeEvent::Preedit { text: text.into(), active_range_chars: None })
}

fn commit(text: &str) -> Event {
    Event::Ime(ImeEvent::Commit(text.into()))
}

fn typed(app: &SheetApp) -> &str {
    app.editor.as_ref().map(|e| e.text.as_str()).unwrap_or("<no editor>")
}

fn app() -> (Context, SheetApp) {
    let ctx = Context::default();
    let mut session = Session::new();
    session.new_workbook();
    let mut app = SheetApp::new(session, Default::default());
    for t in 0..4 {
        frame(&ctx, &mut app, f64::from(t) * 0.01, vec![]);
    }
    (ctx, app)
}

/// A commit with no editor open starts the cell edit and lands in it: this is how a Chinese, Japanese
/// or Korean keystroke reaches a cell at all, because the platform sends no `Text` event for it.
#[test]
fn a_commit_with_no_editor_starts_the_edit_and_lands_in_the_cell() {
    let (ctx, mut app) = app();
    frame(&ctx, &mut app, 0.05, vec![commit("你好")]);
    assert_eq!(typed(&app), "你好", "the committed characters are in the edit");
    frame(&ctx, &mut app, 0.06, vec![key(Key::Enter, Modifiers::NONE)]);
    let got = app.run("cell.get", json!({"cell": "A1"})).expect("cell.get");
    assert_eq!(got["text"], json!("你好"));
}

/// A composition opens the edit, its later updates replace the text rather than appending, and the
/// commit replaces the preedit.
#[test]
fn a_composition_opens_the_edit_and_its_updates_replace_each_other() {
    let (ctx, mut app) = app();
    frame(&ctx, &mut app, 0.05, vec![preedit("n")]);
    assert!(app.editor.is_some(), "the composition opened the cell edit");
    frame(&ctx, &mut app, 0.06, vec![preedit("ni")]);
    frame(&ctx, &mut app, 0.07, vec![preedit("nih")]);
    assert_eq!(typed(&app), "nih", "the preedit is one string, not three");
    frame(&ctx, &mut app, 0.08, vec![commit("你好")]);
    assert_eq!(typed(&app), "你好", "the commit replaced the preedit");
}

/// Esc belongs to the composition while it is up: the edit survives that Esc and is cancelled by the
/// next one, once the composition committed.
#[test]
fn an_esc_while_composing_keeps_the_edit() {
    let (ctx, mut app) = app();
    frame(&ctx, &mut app, 0.05, vec![preedit("n")]);
    frame(&ctx, &mut app, 0.06, vec![preedit("ni")]);
    frame(&ctx, &mut app, 0.07, vec![key(Key::Escape, Modifiers::NONE)]);
    assert!(app.editor.is_some(), "Esc cancelled the composition, not the cell");
    frame(&ctx, &mut app, 0.08, vec![commit("你")]);
    frame(&ctx, &mut app, 0.09, vec![key(Key::Escape, Modifiers::NONE)]);
    assert!(app.editor.is_none(), "with no composition up, Esc cancels the edit");
}

/// The formula bar takes a composition the same way the cell does.
#[test]
fn a_composition_in_the_formula_bar_commits_there() {
    let (ctx, mut app) = app();
    app.begin_edit(None, true);
    for t in 4..7 {
        frame(&ctx, &mut app, f64::from(t) * 0.01, vec![]);
    }
    frame(&ctx, &mut app, 0.08, vec![preedit("ni")]);
    frame(&ctx, &mut app, 0.09, vec![commit("你好")]);
    assert_eq!(typed(&app), "你好");
}
