//! IME candidate anchoring (`docs/feel.md`): the platform positions its candidate window
//! from the published IME cursor rect. X11 takes only that rect's minimum (the spot
//! location), so the spot must sit at or below the edit area's bottom edge — otherwise the
//! candidate window opens over the cell (or formula field) being composed in. The rect
//! itself stays the active cell / field rectangle other platforms anchor to.
use cella_engine::Session;
use cella_ui_egui::SheetApp;
use cella_ui_egui::i18n::Language;
use egui::{Context, Event, ImeEvent, Key, Modifiers, MouseWheelUnit, RawInput, Rect, TouchPhase, pos2, vec2};
use serde_json::json;

fn frame(ctx: &Context, app: &mut SheetApp, time: f64, events: Vec<Event>) {
    let _ = frame_ime(ctx, app, time, events);
}

fn frame_ime(ctx: &Context, app: &mut SheetApp, time: f64, events: Vec<Event>) -> Option<egui::output::IMEOutput> {
    let mut output = ctx.run_ui(
        RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1200.0, 800.0))), time: Some(time), events, ..Default::default() },
        |ui| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
    );
    output.textures_delta.clear();
    output.platform_output.ime
}

fn key(key: Key, modifiers: Modifiers) -> Event {
    Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }
}

fn preedit(text: &str) -> Event {
    Event::Ime(ImeEvent::Preedit { text: text.into(), active_range_chars: None })
}

fn app() -> (Context, SheetApp) {
    let ctx = Context::default();
    let mut session = Session::new();
    session.new_workbook();
    let mut app = SheetApp::new(session, Default::default());
    app.x11_ime_spot = true;
    for t in 0..4 {
        frame(&ctx, &mut app, f64::from(t) * 0.01, vec![]);
    }
    (ctx, app)
}

fn active_cell_rect(app: &SheetApp) -> Rect {
    let d = app.session.active().expect("a document");
    let sh = d.wb.active().expect("an active sheet");
    let geo = app.grid.geo.as_ref().expect("the grid has drawn");
    geo.screen_cell_rect(sh, d.selection.active)
}

type Kittest = egui_kittest::Harness<'static, SheetApp>;

fn harness_with(session: Session) -> Kittest {
    let mut app = SheetApp::new(session, Default::default());
    app.x11_ime_spot = true;
    app.ui.language = Language::En;
    let mut h = egui_kittest::Harness::builder().with_size(vec2(1200.0, 800.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        app,
    );
    h.run_steps(8);
    h
}

fn ime_of(h: &Kittest) -> Option<egui::output::IMEOutput> {
    h.output().platform_output.ime
}

/// Before the first key the grid publishes the anchor: its spot (cursor rect minimum, what
/// X11 uses) must begin at the active cell's bottom edge, never at its top — the candidate
/// window would otherwise open over the cell. The full rect stays the cell rectangle.
#[test]
fn grid_anchor_spot_sits_at_the_active_cell_bottom() {
    let mut session = Session::new();
    session.new_workbook();
    session.execute("selection.set", json!({"cell": "B2"})).unwrap();
    let h = harness_with(session);
    let ime = ime_of(&h).expect("grid publishes an IME anchor");
    let cell = active_cell_rect(h.state());
    assert_eq!(ime.rect, cell, "the full anchor rect stays the active cell");
    assert_eq!(ime.cursor_rect.min.y, cell.bottom(), "the spot sits at the cell's bottom edge, not its top: {ime:?}");
    assert_eq!(ime.cursor_rect.min.x, cell.left(), "the spot x is the insertion point at the cell's left edge (LTR)");
    assert_eq!(ime.cursor_rect.height(), cell.height(), "the cursor rect keeps its height for rect-aware platforms");
}

/// A composition that opens the cell edit (typing path): the TextEdit's own published rect
/// must also spot at the cell bottom, following the caret horizontally.
#[test]
fn typing_editor_spot_sits_at_the_cell_bottom() {
    let (ctx, mut app) = app();
    frame(&ctx, &mut app, 0.05, vec![preedit("n")]);
    assert!(app.editor.is_some(), "the composition opened the cell edit");
    let ime = frame_ime(&ctx, &mut app, 0.06, vec![preedit("ni")]).expect("the editor publishes IME");
    let cell = active_cell_rect(&app);
    assert!(
        ime.cursor_rect.min.y >= cell.bottom() - 0.5 && ime.cursor_rect.min.y <= cell.bottom() + ime.cursor_rect.height() + 0.5,
        "spot at the cell bottom edge: spot_y={} cell={cell:?} ime={ime:?}",
        ime.cursor_rect.min.y
    );
    assert!(
        ime.cursor_rect.min.x >= cell.left() - 0.5 && ime.cursor_rect.min.x <= cell.right() + 0.5,
        "spot x follows the caret inside the cell: {ime:?}"
    );
}

/// F2 (Edit mode, caret after existing text): same bottom rule, and the spot x is the caret
/// after the text, not the cell edge.
#[test]
fn f2_editor_spot_sits_at_the_cell_bottom_after_the_text() {
    let (ctx, mut app) = app();
    app.run("cell.set", json!({"cell": "A1", "input": "hello"})).expect("set A1");
    app.run("selection.set", json!({"cell": "A1"})).expect("select A1");
    frame(&ctx, &mut app, 0.05, vec![key(Key::F2, Modifiers::NONE)]);
    assert!(app.editor.is_some(), "F2 opened the cell edit");
    let ime = frame_ime(&ctx, &mut app, 0.06, vec![]).expect("the F2 editor publishes IME");
    let cell = active_cell_rect(&app);
    assert!(ime.cursor_rect.min.y >= cell.bottom() - 0.5, "spot at the cell bottom edge: spot_y={} cell={cell:?}", ime.cursor_rect.min.y);
    assert!(ime.cursor_rect.min.x > cell.left() + 4.0, "caret is after the existing text, not at the cell edge: {ime:?} cell={cell:?}");
}

/// The formula bar field: its spot must sit at the field's bottom edge, so the candidate
/// window opens below the field instead of over the text being composed.
#[test]
fn formula_bar_spot_sits_at_the_field_bottom() {
    let (ctx, mut app) = app();
    app.begin_edit(None, true);
    for t in 4..7 {
        frame(&ctx, &mut app, f64::from(t) * 0.01, vec![]);
    }
    let ime = frame_ime(&ctx, &mut app, 0.08, vec![preedit("ni")]).expect("the formula field publishes IME");
    assert!(
        ime.cursor_rect.min.y >= ime.rect.bottom() - 0.5 && ime.cursor_rect.min.y <= ime.rect.bottom() + ime.cursor_rect.height() + 0.5,
        "spot at the formula field's bottom edge: spot_y={} field={:?}",
        ime.cursor_rect.min.y,
        ime.rect
    );
    assert!(ime.cursor_rect.min.x >= ime.rect.left() - 0.5 && ime.cursor_rect.min.x <= ime.rect.right() + 0.5, "spot x inside the field: {ime:?}");
}

/// Scrolled and zoomed layouts derive the spot from the same geometry: after scrolling the
/// active cell to a new screen position, and after zooming, the spot tracks its bottom.
#[test]
fn scrolled_and_zoomed_anchor_spot_tracks_the_cell_bottom() {
    let mut session = Session::new();
    session.new_workbook();
    session.execute("selection.set", json!({"cell": "A45"})).unwrap();
    let mut h = harness_with(session);
    let grid_center = h.state().grid.rect.expect("grid rect").center();
    h.input_mut().events.push(Event::PointerMoved(grid_center));
    h.input_mut().events.push(Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(0.0, -400.0),
        phase: TouchPhase::Move,
        modifiers: Modifiers::NONE,
        source: egui::MouseWheelSource::Wheel,
    });
    h.run_steps(4);
    let sh = h.state().session.active().unwrap().wb.active().unwrap().clone();
    let geo = h.state().grid.geo.clone().expect("geo");
    let active = h.state().session.active().unwrap().selection.active;
    let cell = geo.screen_cell_rect(&sh, active).intersect(h.state().grid.rect.expect("grid rect"));
    assert!(cell.is_positive() && cell.width() >= 1.0 && cell.height() >= 1.0, "A45 must be on screen after the scroll: {cell:?}");
    let ime = ime_of(&h).expect("anchor after scrolling");
    assert_eq!(ime.cursor_rect.min.y, cell.bottom(), "scrolled: spot at the visible cell bottom: {ime:?} cell={cell:?}");

    h.state_mut().run("view.zoom", json!({"percent": 150})).expect("zoom to 150%");
    h.run_steps(2);
    // At 150% the same point scroll shows fewer rows; wheel back toward the top so A45 is in view again.
    h.input_mut().events.push(Event::PointerMoved(grid_center));
    h.input_mut().events.push(Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(0.0, -300.0),
        phase: TouchPhase::Move,
        modifiers: Modifiers::NONE,
        source: egui::MouseWheelSource::Wheel,
    });
    h.run_steps(4);
    let sh = h.state().session.active().unwrap().wb.active().unwrap().clone();
    let geo = h.state().grid.geo.clone().expect("geo");
    let active = h.state().session.active().unwrap().selection.active;
    let cell = geo.screen_cell_rect(&sh, active).intersect(h.state().grid.rect.expect("grid rect"));
    assert!(cell.is_positive() && cell.width() >= 1.0 && cell.height() >= 1.0, "A45 must stay on screen at 150%: {cell:?}");
    let ime = ime_of(&h).expect("anchor at 150% zoom");
    assert_eq!(ime.cursor_rect.min.y, cell.bottom(), "zoomed: spot at the cell bottom: {ime:?} cell={cell:?}");
}

/// A tall row: the editor widget's own rect is only as tall as its text, far short of the
/// cell's bottom edge. The spot must clear the deeper of the cell and the editor area.
#[test]
fn tall_row_f2_spot_sits_below_the_full_cell_and_editor() {
    let (ctx, mut app) = app();
    app.run("home.rowHeight", json!({"rows": "1:1", "height": 60})).expect("tall row");
    app.run("cell.set", json!({"cell": "A1", "input": "hello"})).expect("set A1");
    app.run("selection.set", json!({"cell": "A1"})).expect("select A1");
    frame(&ctx, &mut app, 0.05, vec![key(Key::F2, Modifiers::NONE)]);
    assert!(app.editor.is_some(), "F2 opened the cell edit");
    let ime = frame_ime(&ctx, &mut app, 0.06, vec![]).expect("the F2 editor publishes IME");
    let cell = active_cell_rect(&app);
    assert!(cell.height() >= 55.0, "precondition: row 1 is tall: {cell:?}");
    assert!(
        ime.cursor_rect.min.y >= cell.bottom() - 0.5,
        "spot below the full tall cell, not just the text-height editor: spot_y={} cell={cell:?}",
        ime.cursor_rect.min.y
    );
    assert!(ime.cursor_rect.min.y <= cell.bottom() + ime.cursor_rect.height() + 2.5, "spot not runaway below the cell: {ime:?}");
}

/// Off the X11 backend the published cursor rect is exactly the original one: the spot
/// adjustment must not move it (other platforms anchor candidates from the whole rect).
#[test]
fn non_x11_spot_stays_at_the_original_rect() {
    let mut session = Session::new();
    session.new_workbook();
    session.execute("selection.set", json!({"cell": "B2"})).unwrap();
    let mut h = harness_with(session);
    h.state_mut().x11_ime_spot = false;
    h.run_steps(3);
    let ime = ime_of(&h).expect("anchor still published");
    let cell = active_cell_rect(h.state());
    assert_eq!(ime.cursor_rect.min.y, cell.top(), "non-X11: grid cursor rect untouched: {ime:?}");

    let (ctx, mut app) = app();
    app.x11_ime_spot = false;
    frame(&ctx, &mut app, 0.05, vec![preedit("n")]);
    let ime = frame_ime(&ctx, &mut app, 0.06, vec![preedit("ni")]).expect("editor publishes IME");
    let cell = active_cell_rect(&app);
    assert!(ime.cursor_rect.min.y < cell.bottom() - 1.0, "non-X11: editor spot not shifted: spot_y={} cell={cell:?}", ime.cursor_rect.min.y);
}

#[test]
fn env_rule_mirrors_winit_backend_choice() {
    use cella_ui_egui::{DisplayBackend, x11_ime_spot_for_backend, x11_ime_spot_from_env};
    use std::ffi::OsStr;
    let d = Some(OsStr::new(":0"));
    let wd = Some(OsStr::new("wayland-1"));
    let ws = Some(OsStr::new("3"));
    let empty = Some(OsStr::new(""));
    // pure X11
    assert!(x11_ime_spot_from_env(d, None, None));
    // native Wayland
    assert!(!x11_ime_spot_from_env(None, wd, None));
    // dual DISPLAY + WAYLAND_DISPLAY -> Wayland
    assert!(!x11_ime_spot_from_env(d, wd, None));
    // WAYLAND_SOCKET fd + DISPLAY -> Wayland (winit prefers it over X11)
    assert!(!x11_ime_spot_from_env(d, None, ws));
    // empty WAYLAND_DISPLAY counts as unset -> X11
    assert!(x11_ime_spot_from_env(d, empty, None));
    // empty DISPLAY -> no X11
    assert!(!x11_ime_spot_from_env(empty, None, None));
    // nothing set
    assert!(!x11_ime_spot_from_env(None, None, None));
    // actual handle wins over env guessing
    assert_eq!(x11_ime_spot_for_backend(DisplayBackend::X11), Some(true));
    assert_eq!(x11_ime_spot_for_backend(DisplayBackend::Wayland), Some(false));
    assert_eq!(x11_ime_spot_for_backend(DisplayBackend::Other), None);
}

#[test]
fn wayland_decision_is_actual_wayland_only() {
    use cella_ui_egui::{DisplayBackend, wayland_ime_for_backend, wayland_ime_from_env};
    use std::ffi::OsStr;
    let wd = Some(OsStr::new("wayland-1"));
    let ws = Some(OsStr::new("3"));
    let empty = Some(OsStr::new(""));
    assert!(wayland_ime_from_env(wd, None));
    assert!(wayland_ime_from_env(None, ws));
    assert!(wayland_ime_from_env(wd, ws));
    assert!(!wayland_ime_from_env(empty, None));
    assert!(!wayland_ime_from_env(None, empty));
    assert!(!wayland_ime_from_env(None, None));
    // Only an actual Wayland display counts; other platforms are never Wayland by negation.
    assert_eq!(wayland_ime_for_backend(DisplayBackend::Wayland), Some(true));
    assert_eq!(wayland_ime_for_backend(DisplayBackend::X11), Some(false));
    assert_eq!(wayland_ime_for_backend(DisplayBackend::Other), None);
}
