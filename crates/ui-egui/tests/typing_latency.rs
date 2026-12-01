//! A keystroke lands in the cell editor in the frame it is sent, and Enter commits in its own
//! frame: no input is deferred to the next frame (the feel round's typing latency, `docs/feel.md`).
use cella_engine::Session;
use cella_ui_egui::SheetApp;
use egui::{Context, Event, Key, Modifiers, RawInput, Rect, pos2, vec2};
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

/// The first printable key both starts the edit and is in it when the frame ends.
#[test]
fn the_first_key_lands_in_the_editor_in_its_own_frame() {
    let (ctx, mut app) = app();
    frame(&ctx, &mut app, 0.05, vec![Event::Text("h".into())]);
    assert_eq!(typed(&app), "h", "the key is in the editor before the frame ends");
}

/// Every later key lands in the frame it is sent, not the one after it.
#[test]
fn every_later_key_lands_in_its_own_frame() {
    let (ctx, mut app) = app();
    frame(&ctx, &mut app, 0.05, vec![Event::Text("h".into())]);
    let mut want = String::from("h");
    for (i, ch) in "ello".chars().enumerate() {
        frame(&ctx, &mut app, 0.06 + i as f64 * 0.01, vec![Event::Text(ch.to_string())]);
        want.push(ch);
        assert_eq!(typed(&app), want, "{ch} after {want:?} is one frame behind");
    }
}

/// Enter commits the typed value in the frame it is sent: the cell holds it before the next frame.
#[test]
fn enter_commits_in_its_own_frame() {
    let (ctx, mut app) = app();
    frame(&ctx, &mut app, 0.05, vec![Event::Text("4".into())]);
    frame(&ctx, &mut app, 0.06, vec![Event::Text("2".into())]);
    frame(&ctx, &mut app, 0.07, vec![key(Key::Enter, Modifiers::NONE)]);
    assert!(app.editor.is_none(), "the edit ended in the Enter frame");
    let got = app.run("cell.get", json!({"cell": "A1"})).expect("cell.get");
    assert_eq!(got["text"], json!("42"));
    assert_eq!(got["value"], json!(42.0));
}
