//! IME composition (F2, `docs/feel.md`): the platform's commit reaches the cell, a composition
//! owns Enter/Esc until it commits, and the preedit and the commit replace each other rather than
//! piling up.
use cella_engine::Session;
use cella_ui_egui::SheetApp;
use cella_ui_egui::i18n::Language;
use egui::accesskit::Role;
use egui::{Context, Event, ImeEvent, Key, Modifiers, PointerButton, RawInput, Rect, pos2, vec2};
use egui_kittest::kittest::Queryable as _;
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

/// The opening preedit itself is kept as the edit text: on a real platform the editor widget
/// does not hold focus yet on the frame the composition opens it, so the preedit event would
/// otherwise be dropped (and the focus change interrupts the composition), losing the first
/// syllable of a cold-start composition entirely.
#[test]
fn the_opening_preedit_is_seeded_into_the_edit_it_opens() {
    let (ctx, mut app) = app();
    app.wayland_ime = true;
    app.x11_ime_spot = false;
    frame(&ctx, &mut app, 0.05, vec![preedit("n")]);
    assert_eq!(typed(&app), "n", "the opening preedit is the edit text, not dropped");
    frame(&ctx, &mut app, 0.06, vec![preedit("ni")]);
    assert_eq!(typed(&app), "ni", "later preedit updates replace the seeded text");
    // The IME clears its composition with a trailing empty preedit in the same batch as the
    // commit; that empty update must not erase the just-committed text.
    frame(&ctx, &mut app, 0.07, vec![commit("你"), preedit("")]);
    assert_eq!(typed(&app), "你", "the commit replaces the seeded preedit and survives the trailing empty preedit");
    // Frames after the commit (the editor widget takes focus only now): the committed text
    // must survive the focus change and later frames untouched.
    frame(&ctx, &mut app, 0.08, vec![]);
    assert_eq!(typed(&app), "你", "the committed text survives the editor taking focus");
    frame(&ctx, &mut app, 0.09, vec![]);
    assert_eq!(typed(&app), "你", "the committed text survives later frames");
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

// ---------------------------------------------------------------------------------------------
// Grid-owned IME: `PlatformOutput.ime` (through egui's real `FullOutput`) belongs to the grid
// whenever it owns the keyboard and the active cell is visible. Other controls keep their own
// anchor; the grid creates no editor, takes no focus and replays no key before the first key.
// ---------------------------------------------------------------------------------------------
type Kittest = egui_kittest::Harness<'static, SheetApp>;

fn harness_with(session: Session) -> Kittest {
    let mut app = SheetApp::new(session, Default::default());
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

fn press_key(h: &mut Kittest, k: Key, m: Modifiers) {
    h.input_mut().events.push(Event::Key { key: k, physical_key: Some(k), pressed: true, repeat: false, modifiers: m });
    h.input_mut().events.push(Event::Key { key: k, physical_key: Some(k), pressed: false, repeat: false, modifiers: m });
    h.run_steps(2);
}

fn active_cell_rect(h: &Kittest) -> Rect {
    let app = h.state();
    let d = app.session.active().expect("a document");
    let sh = d.wb.active().expect("an active sheet");
    let geo = app.grid.geo.as_ref().expect("the grid has drawn");
    geo.screen_cell_rect(sh, d.selection.active)
}

fn ime_of(h: &Kittest) -> Option<egui::output::IMEOutput> {
    h.output().platform_output.ime
}

fn cell_value(h: &mut Kittest, a1: &str) -> cella_engine::core::Value {
    let d = h.state().session.active().expect("a document");
    let sh = d.wb.active().expect("an active sheet");
    sh.value(cella_engine::core::CellRef::parse(a1).expect("A1"))
}

#[test]
fn grid_owns_the_ime_before_the_first_key_without_an_editor_or_a_focus_change() {
    let mut session = Session::new();
    session.new_workbook();
    session.execute("selection.set", json!({"cell": "B2"})).unwrap();
    let mut h = harness_with(session);
    let focused_before = h.ctx.memory(|m| m.focused());
    let journal_before = h.state().session.journal.len();
    let ime = ime_of(&h).expect("the grid publishes PlatformOutput.ime on a focused visible cell");
    assert_eq!(ime.purpose, egui::IMEPurpose::Normal);
    assert_eq!(ime.rect, active_cell_rect(&h), "the candidate window is anchored to the visible active cell");
    assert!(!ime.should_interrupt_composition);
    assert!(h.state().editor.is_none(), "no cell editor exists before the first key");
    assert_eq!(h.ctx.memory(|m| m.focused()), focused_before, "the grid did not change focus");
    assert_eq!(h.state().session.journal.len(), journal_before, "no command was run to publish the anchor");
    // The next frame still anchors the same cell; nothing was replayed into an edit.
    h.run_steps(3);
    assert_eq!(ime_of(&h).expect("still anchored").rect, active_cell_rect(&h));
    assert!(h.state().editor.is_none());
}

#[test]
fn a_scrolled_out_or_hidden_active_cell_publishes_no_ime_anchor() {
    let mut session = Session::new();
    session.new_workbook();
    session.execute("selection.set", json!({"cell": "A1"})).unwrap();
    let mut h = harness_with(session);
    assert!(ime_of(&h).is_some(), "A1 starts visible");
    // Scroll far enough that the active cell leaves the visible cell window.
    let grid_center = h.state().grid.rect.expect("grid rect").center();
    h.input_mut().events.push(Event::PointerMoved(grid_center));
    h.input_mut().events.push(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, -5000.0),
        phase: egui::TouchPhase::Move,
        modifiers: Modifiers::NONE,
        source: egui::MouseWheelSource::Wheel,
    });
    h.run_steps(4);
    let sh = h.state().session.active().unwrap().wb.active().unwrap().clone();
    let geo = h.state().grid.geo.clone().expect("geo");
    let active = h.state().session.active().unwrap().selection.active;
    let r = geo.screen_cell_rect(&sh, active).intersect(h.state().grid.rect.expect("grid rect"));
    assert!(!r.is_positive() || r.width() < 1.0 || r.height() < 1.0, "the wheel scrolled A1 out of view: {r:?}");
    assert!(ime_of(&h).is_none(), "an active cell scrolled out of view is not an IME anchor");
    // A hidden row or column likewise has no anchor.
    let mut session = Session::new();
    session.new_workbook();
    session.execute("selection.set", json!({"cell": "A2"})).unwrap();
    session.execute("home.hideRows", json!({"rows": "2:2"})).unwrap();
    let h2 = harness_with(session);
    assert!(ime_of(&h2).is_none(), "a hidden active cell is not visible, so no anchor is published");
    let mut session = Session::new();
    session.new_workbook();
    session.execute("selection.set", json!({"cell": "B2"})).unwrap();
    session.execute("home.hideColumns", json!({"cols": "B:B"})).unwrap();
    let h3 = harness_with(session);
    assert!(ime_of(&h3).is_none(), "a hidden active column is not visible, so no anchor is published");
}

#[test]
fn grid_ime_page_layout_anchors_visible_page_cell_only() {
    let mut session = Session::new();
    session.new_workbook();
    session.execute("selection.set", json!({"cell": "A1"})).unwrap();
    session.execute("view.pageLayout", json!({})).unwrap();
    let h = harness_with(session);
    let ime = ime_of(&h).expect("A1 is on the visible first page");
    let geo = h.state().grid.geo.clone().expect("geo");
    assert!(geo.paper.is_some());
    assert!(geo.cells.contains(ime.rect.center()));
    // A far-away cell has no page in view: verify the geometry is truly off-screen first,
    // then assert no anchor is published.
    let mut h2 = h;
    h2.state_mut().run("selection.set", json!({"cell": "ZZ500"})).unwrap();
    h2.run_steps(4);
    let geo2 = h2.state().grid.geo.clone().expect("geo");
    let sh2 = h2.state().session.active().unwrap().wb.active().unwrap().clone();
    let far = cella_engine::core::CellRef::parse("ZZ500").unwrap();
    let far_rect = geo2.screen_cell_rect(&sh2, far).intersect(geo2.cells);
    assert!(
        !(far_rect.is_positive() && far_rect.width() >= 1.0 && far_rect.height() >= 1.0),
        "ZZ500 must be off-screen for the no-anchor assertion: {far_rect:?}"
    );
    assert!(ime_of(&h2).is_none(), "a far page cell outside the rendered page publishes no anchor");
}

#[test]
fn other_controls_keep_their_ime_anchor_and_never_are_overwritten_by_the_grid() {
    // Command search: its focused TextEdit owns the IME; the grid does not start an editor.
    let mut session = Session::new();
    session.new_workbook();
    let mut h = harness_with(session);
    h.state_mut().open_dialog("commandSearch", json!({}));
    h.run_steps(6);
    let field = h
        .query_all_by_role(Role::TextInput)
        .filter(|n| n.rect().width() > 100.0)
        .max_by(|a, b| a.rect().width().total_cmp(&b.rect().width()))
        .expect("command search field")
        .rect();
    let ime = ime_of(&h).expect("the search field owns IME events");
    assert!(ime.rect.width() > 20.0, "the anchor is the field, not the grid cell: {ime:?}");
    assert_ne!(ime.rect, active_cell_rect(&h));
    let _ = field;
    assert!(h.state().editor.is_none(), "no editor behind the dialog");
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name.as_str()), Some("commandSearch"));
    press_key(&mut h, Key::Escape, Modifiers::NONE);
    h.run_steps(3);
    assert!(h.state().dialog.is_none(), "Esc closes the command search");
    assert_eq!(ime_of(&h).expect("grid regains the IME after the dialog closes").rect, active_cell_rect(&h));

    // Formula bar focus: the field is its own anchor; returning focus restores the cell anchor.
    session = Session::new();
    session.new_workbook();
    let mut h = harness_with(session);
    let grid_anchor = ime_of(&h).expect("grid anchor").rect;
    h.state_mut().begin_edit(None, true);
    h.run_steps(4);
    let field = h.state_mut().session.journal.len();
    let bar_anchor = ime_of(&h).expect("the formula field owns the IME while focused").rect;
    assert_ne!(bar_anchor, grid_anchor);
    assert!(bar_anchor.bottom() < grid_anchor.top(), "the bar anchor is the field above the grid: {bar_anchor:?} vs {grid_anchor:?}");
    assert_eq!(h.state().session.journal.len(), field);
    press_key(&mut h, Key::Escape, Modifiers::NONE);
    h.run_steps(3);
    assert_eq!(ime_of(&h).expect("grid anchor after leaving the bar").rect, grid_anchor);

    // A message box and a context menu are grid popups; neither receives the grid's IME anchor.
    session = Session::new();
    session.new_workbook();
    let mut h = harness_with(session);
    let grid_anchor = ime_of(&h).expect("grid anchor").rect;
    let grid_rect = h.state().grid.rect.expect("grid rect");
    let cell = h.state().session.active().unwrap().selection.active;
    let geo = h.state().grid.geo.clone().expect("geo");
    let sh = h.state().session.active().unwrap().wb.active().unwrap().clone();
    let p = geo.cell_rect(&sh, cell).center();
    h.input_mut().events.push(Event::PointerMoved(p));
    for pressed in [true, false] {
        h.input_mut().events.push(Event::PointerButton { pos: p, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE });
    }
    h.run_steps(4);
    assert!(h.state().grid.context_menu.is_some(), "right click opened the cell context menu");
    assert_ne!(ime_of(&h).map(|ime| ime.rect), Some(grid_anchor), "the grid does not claim IME under its own context menu");
    assert!(grid_rect.contains(p));
}

#[test]
fn right_click_menu_does_not_publish_a_grid_ime_anchor_on_its_opening_frame() {
    let mut session = Session::new();
    session.new_workbook();
    let mut h = harness_with(session);
    let cell = h.state().session.active().unwrap().selection.active;
    let geo = h.state().grid.geo.clone().expect("geo");
    let sh = h.state().session.active().unwrap().wb.active().unwrap().clone();
    let p = geo.cell_rect(&sh, cell).center();
    h.input_mut().events.push(Event::PointerMoved(p));
    h.step();
    let mut opened = false;
    for pressed in [true, false] {
        h.input_mut().events.push(Event::PointerButton { pos: p, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE });
        h.step();
        if h.state().grid.context_menu.is_some() && !opened {
            opened = true;
            assert!(ime_of(&h).is_none(), "the grid must not publish an anchor on the frame right-click first opens the menu");
        }
    }
    assert!(opened, "the right-click opened its menu on the press or release frame");
    assert!(h.state().grid.context_menu.is_some(), "the right-click menu stays open");
    h.run_steps(2);
    assert!(ime_of(&h).is_none(), "the open menu owns the keyboard, not the grid");
}

#[test]
fn shift_f10_menu_does_not_publish_a_grid_ime_anchor_on_its_opening_frame() {
    let mut session = Session::new();
    session.new_workbook();
    let mut h = harness_with(session);
    h.input_mut().events.push(Event::Key { key: Key::F10, physical_key: Some(Key::F10), pressed: true, repeat: false, modifiers: Modifiers::SHIFT });
    h.step();
    assert!(h.state().grid.context_menu.is_some(), "Shift+F10 opened the cell context menu");
    assert!(ime_of(&h).is_none(), "Shift+F10 opening the cell menu must not leave the grid anchor published on that frame");
    h.run_steps(2);
    assert!(ime_of(&h).is_none(), "the open Shift+F10 menu owns the keyboard");
}

#[test]
fn multi_area_selection_keeps_the_ime_anchor_on_its_active_cell() {
    let mut session = Session::new();
    session.new_workbook();
    session.execute("selection.set", json!({"range": "A1:B2,D4", "active": "D4"})).unwrap();
    let h = harness_with(session);
    let ime = ime_of(&h).expect("multi-area selection has a visible active cell to type into");
    assert_eq!(ime.rect, active_cell_rect(&h), "the anchor follows the active corner in the last area");
    assert_eq!(
        ime.rect,
        h.state()
            .grid
            .geo
            .as_ref()
            .expect("geo")
            .screen_cell_rect(h.state().session.active().unwrap().wb.active().unwrap(), cella_engine::core::CellRef::parse("D4").unwrap())
    );
}

#[test]
fn composition_commits_into_the_cell_and_one_undo_restores_it_once() {
    let mut session = Session::new();
    session.new_workbook();
    session.execute("selection.set", json!({"cell": "B2"})).unwrap();
    let mut h = harness_with(session);
    let before = cell_value(&mut h, "B2");
    h.input_mut().events.push(preedit("ni"));
    h.run_steps(2);
    assert!(h.state().editor.is_some(), "preedit opens the in-cell edit");
    h.input_mut().events.push(commit("你好"));
    h.run_steps(2);
    assert_eq!(typed(h.state()), "你好", "the commit replaces the preedit");
    assert!(ime_of(&h).is_some(), "the editor now owns PlatformOutput.ime");
    press_key(&mut h, Key::Enter, Modifiers::NONE);
    assert_eq!(cell_value(&mut h, "B2"), cella_engine::core::Value::Text("你好".into()));
    h.state_mut().run("edit.undo", json!({})).unwrap();
    assert_eq!(cell_value(&mut h, "B2"), before, "one undo removes the whole committed text");
    h.state_mut().run("edit.redo", json!({})).unwrap();
    assert_eq!(cell_value(&mut h, "B2"), cella_engine::core::Value::Text("你好".into()));
    h.state_mut().run("edit.undo", json!({})).unwrap();
    assert_eq!(cell_value(&mut h, "B2"), before, "the edit is exactly one undo step");
}

#[test]
fn xim_commit_without_preedit_lands_once_and_undoes_once() {
    let mut session = Session::new();
    session.new_workbook();
    session.execute("selection.set", json!({"cell": "C3"})).unwrap();
    let mut h = harness_with(session);
    let before = cell_value(&mut h, "C3");
    // XIM often delivers only Commit; no Preedit and no Text event precede it.
    h.input_mut().events.push(commit("你好"));
    h.run_steps(2);
    assert_eq!(typed(h.state()), "你好");
    assert!(h.state().session.journal.iter().all(|(id, _)| id != "cell.set"), "nothing committed yet");
    press_key(&mut h, Key::Enter, Modifiers::NONE);
    assert_eq!(cell_value(&mut h, "C3"), cella_engine::core::Value::Text("你好".into()));
    h.state_mut().run("edit.undo", json!({})).unwrap();
    assert_eq!(cell_value(&mut h, "C3"), before, "the XIM commit-only edit is one undo step");
}

#[test]
fn grid_ime_anchor_covers_multi_cell_selection_and_corner_visibility() {
    let mut session = Session::new();
    session.new_workbook();
    session.execute("selection.set", json!({"range": "A1:C2", "active": "B2"})).unwrap();
    let h = harness_with(session);
    let ime = ime_of(&h).expect("a single-area multi-cell selection can still be typed over");
    assert_eq!(ime.rect, active_cell_rect(&h), "the active corner is the anchor");
    assert!(h.state().editor.is_none(), "the selection alone opens no editor");

    // Hiding the active row removes the anchor; unhiding restores it on the same frame data.
    let mut session = Session::new();
    session.new_workbook();
    session.execute("selection.set", json!({"cell": "B2"})).unwrap();
    session.execute("home.hideRows", json!({"rows": "2:2"})).unwrap();
    let mut h = harness_with(session);
    assert!(ime_of(&h).is_none(), "the hidden row's active cell publishes no anchor");
    h.state_mut().run("home.unhideRows", json!({"rows": "2:2"})).unwrap();
    h.run_steps(2);
    assert_eq!(ime_of(&h).expect("unhiding the row restores the visible anchor").rect, active_cell_rect(&h));
}

#[test]
fn grid_ime_cursor_is_on_the_rtl_start_edge() {
    let mut session = Session::new();
    session.new_workbook();
    session.execute("selection.set", json!({"cell": "B2"})).unwrap();
    session.execute("view.rightToLeft", json!({"on": true})).unwrap();
    let h = harness_with(session);
    let ime = ime_of(&h).expect("right-to-left grid publishes an anchor");
    assert!(
        ime.cursor_rect.left() >= ime.rect.right() - ime.rect.width().min(1.0) - 0.01,
        "the RTL insertion cursor is on the visual right edge: {ime:?}"
    );
    assert!(h.state().editor.is_none(), "anchoring does not open an editor");
}

#[test]
fn keyboard_typing_and_shortcuts_still_work_after_the_grid_ime_anchor() {
    let mut session = Session::new();
    session.new_workbook();
    session.execute("selection.set", json!({"cell": "A1"})).unwrap();
    let mut h = harness_with(session);
    h.input_mut().events.push(Event::Text("x".into()));
    h.run_steps(2);
    assert_eq!(typed(h.state()), "x", "plain text after the anchor starts the edit");
    press_key(&mut h, Key::Enter, Modifiers::NONE);
    assert_eq!(cell_value(&mut h, "A1"), cella_engine::core::Value::Text("x".into()));
    assert_eq!(h.state().session.active().unwrap().selection.active.a1(), "A2", "Enter moves to the next cell");
    // Return focus to the grid (a click in any visible cell) and move with a normal arrow.
    let p = active_cell_rect(&h).center();
    h.input_mut().events.push(Event::PointerMoved(p));
    for pressed in [true, false] {
        h.input_mut().events.push(Event::PointerButton { pos: p, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    }
    h.run_steps(4);
    press_key(&mut h, Key::ArrowDown, Modifiers::NONE);
    assert_eq!(h.state().session.active().unwrap().selection.active.a1(), "A3");
    h.run_steps(2);
    assert_eq!(ime_of(&h).expect("after the shortcut the next frame anchors the cell").rect, active_cell_rect(&h));
}

#[test]
fn selected_object_keeps_the_same_direct_typing_path_for_english_and_ime() {
    let mut session = Session::new();
    session.new_workbook();
    session.execute("cell.set", json!({"cell": "A1", "input": "1"})).unwrap();
    session.execute("cell.set", json!({"cell": "A2", "input": "2"})).unwrap();
    session.execute("selection.set", json!({"range": "A1:A2"})).unwrap();
    let chart = session.execute("insert.chart", json!({"type": "column", "at": "D3", "width": 300, "height": 200})).unwrap();
    let id = chart["chart"].as_u64().unwrap() as u32;
    let mut h = harness_with(session);
    h.state_mut().selected_chart = Some(id);
    h.run_steps(2);
    assert!(h.state().selected_chart.is_some(), "an object selection is present before typing");

    // English text enters the active cell through the existing keyboard contract.
    h.input_mut().events.push(Event::Text("x".into()));
    h.run_steps(2);
    assert_eq!(typed(h.state()), "x", "plain English typing still starts the cell editor");
    assert!(ime_of(&h).is_some(), "the editor owns the IME while editing");
    h.state_mut().cancel_edit();
    h.run_steps(2);
    assert!(h.state().selected_chart.is_some(), "cancelling the edit leaves the object selection");

    // The IME commit takes the same direct-entry path while the object remains selected.
    h.input_mut().events.push(commit("你好"));
    h.run_steps(2);
    assert_eq!(typed(h.state()), "你好", "IME commit lands in the same active-cell editor");
    assert!(ime_of(&h).is_some(), "the editor owns the anchor after the commit");
    assert!(h.state().selected_chart.is_some(), "typing preserved the object selection");
}

/// Real-platform sequence around a commit that lands while the editor widget is not yet
/// focused: the focus gain interrupts (disable+enable) right after the commit. The committed
/// text must survive the whole sequence.
#[test]
#[allow(deprecated)]
fn committed_text_survives_the_focus_gain_interrupt_flap() {
    let (ctx, mut app) = app();
    app.wayland_ime = true;
    app.x11_ime_spot = false;
    frame(&ctx, &mut app, 0.05, vec![preedit("n")]);
    frame(&ctx, &mut app, 0.06, vec![preedit("ni hao")]);
    assert_eq!(typed(&app), "ni hao");
    frame(&ctx, &mut app, 0.07, vec![commit("你好")]);
    assert_eq!(typed(&app), "你好", "commit applied");
    frame(&ctx, &mut app, 0.08, vec![Event::Ime(egui::ImeEvent::Disabled), Event::Ime(egui::ImeEvent::Enabled)]);
    assert_eq!(typed(&app), "你好", "the interrupt flap must not clear the committed text");
    frame(&ctx, &mut app, 0.09, vec![]);
    assert_eq!(typed(&app), "你好", "and it stays gone-clear on later frames");
}

/// Wayland opening composition, ordered-batch semantics (docs/feel.md): a commit riding in
/// the SAME batch as the preedit that opened the edit must land (not be dropped with the
/// opening frame), a second commit in the batch replaces the first, an empty preedit
/// cancels the composition and hands the edit back to normal typing, and Enter while
/// composing never commits the uncommitted preedit as cell data.
#[test]
fn same_frame_preedit_then_commit_lands_the_commit() {
    let (ctx, mut app) = app();
    app.wayland_ime = true;
    app.x11_ime_spot = false;
    frame(&ctx, &mut app, 0.05, vec![preedit("n"), commit("你")]);
    assert_eq!(typed(&app), "你", "the same-batch commit replaced the opening preedit");
    assert!(app.editor.as_ref().is_some_and(|e| !e.opened_by_ime), "the composition is over after its commit");
}

#[test]
fn two_commits_in_one_batch_concatenate_in_order() {
    let (ctx, mut app) = app();
    app.wayland_ime = true;
    app.x11_ime_spot = false;
    frame(&ctx, &mut app, 0.05, vec![preedit("n")]);
    frame(&ctx, &mut app, 0.06, vec![commit("你"), commit("好")]);
    assert_eq!(typed(&app), "你好", "both commits applied in order, concatenated");
}

#[test]
fn commit_then_new_preedit_in_one_batch_keeps_both() {
    let (ctx, mut app) = app();
    app.wayland_ime = true;
    app.x11_ime_spot = false;
    frame(&ctx, &mut app, 0.05, vec![preedit("n")]);
    frame(&ctx, &mut app, 0.06, vec![commit("你"), preedit("hao")]);
    assert_eq!(typed(&app), "你hao", "the committed segment plus the new preedit segment");
    assert!(app.editor.as_ref().is_some_and(|e| e.opened_by_ime), "the new composition is still in flight");
    frame(&ctx, &mut app, 0.07, vec![commit("好")]);
    assert_eq!(typed(&app), "你好", "the second segment commits after the first");
    assert!(app.editor.as_ref().is_some_and(|e| !e.opened_by_ime), "composition over after the final commit");
}

#[test]
fn cancelled_opening_composition_restores_the_original_cell_text() {
    let (ctx, mut app) = app();
    app.wayland_ime = true;
    app.x11_ime_spot = false;
    app.run("cell.set", json!({"cell": "A1", "input": "orig"})).expect("cell.set");
    frame(&ctx, &mut app, 0.05, vec![preedit("he")]);
    assert_eq!(typed(&app), "he");
    frame(&ctx, &mut app, 0.06, vec![preedit("")]);
    assert_eq!(typed(&app), "orig", "the cancel restores the original text, never a submittable empty edit");
    assert!(app.editor.as_ref().is_some_and(|e| !e.opened_by_ime), "handed back to the normal path");
    frame(&ctx, &mut app, 0.07, vec![key(Key::Escape, Modifiers::NONE)]);
    assert!(app.editor.is_none(), "Escape now cancels the (restored) edit normally");
    let got = app.run("cell.get", json!({"cell": "A1"})).expect("cell.get");
    assert_eq!(got["text"], json!("orig"), "the cell value was never touched by the aborted composition");
}

#[test]
fn a_competing_owner_abandons_the_opening_composition_to_the_original_text() {
    let (ctx, mut app) = app();
    app.wayland_ime = true;
    app.x11_ime_spot = false;
    app.run("cell.set", json!({"cell": "A1", "input": "orig"})).expect("cell.set");
    frame(&ctx, &mut app, 0.05, vec![preedit("he")]);
    assert_eq!(typed(&app), "he");
    app.message = Some(("Title".into(), "body".into()));
    frame(&ctx, &mut app, 0.06, vec![]);
    assert_eq!(typed(&app), "orig", "the message box owning the IME abandons the composition to the original text");
    assert!(app.editor.as_ref().is_some_and(|e| !e.opened_by_ime), "no longer routing IME updates");
}

#[test]
fn empty_preedit_cancels_the_opening_composition_and_typing_resumes() {
    let (ctx, mut app) = app();
    app.wayland_ime = true;
    app.x11_ime_spot = false;
    frame(&ctx, &mut app, 0.05, vec![preedit("he")]);
    assert_eq!(typed(&app), "he");
    assert!(app.editor.as_ref().is_some_and(|e| e.opened_by_ime), "the opening composition is in flight");
    frame(&ctx, &mut app, 0.06, vec![preedit("")]);
    assert_eq!(typed(&app), "", "the cancellation clears the seeded preedit");
    assert!(app.editor.as_ref().is_some_and(|e| !e.opened_by_ime), "the edit is handed back to the normal path");
    frame(&ctx, &mut app, 0.07, vec![]);
    frame(&ctx, &mut app, 0.08, vec![Event::Text("x".into())]);
    assert_eq!(typed(&app), "x", "ordinary typing works again after the cancel");
}

#[test]
fn enter_while_composing_never_commits_the_preedit() {
    let (ctx, mut app) = app();
    app.wayland_ime = true;
    app.x11_ime_spot = false;
    frame(&ctx, &mut app, 0.05, vec![preedit("he")]);
    frame(&ctx, &mut app, 0.06, vec![key(Key::Enter, Modifiers::NONE)]);
    assert!(app.editor.is_some(), "Enter belongs to the composition: the edit stays open");
    assert_eq!(typed(&app), "he", "the uncommitted preedit is not committed by Enter");
    frame(&ctx, &mut app, 0.07, vec![commit("你好")]);
    frame(&ctx, &mut app, 0.08, vec![key(Key::Enter, Modifiers::NONE)]);
    assert!(app.editor.is_none(), "Enter after the commit commits the committed text");
    let got = app.run("cell.get", json!({"cell": "A1"})).expect("cell.get");
    assert_eq!(got["text"], json!("你好"));
}

/// Counterexample 1: a competing owner (message box) must block the opening pass entirely —
/// the IME pass may not open an edit (and steal the keystroke) while another widget owns
/// the keyboard. Clearing the competitor lets the same preedit open normally again.
#[test]
fn competing_owner_blocks_the_opening_pass_until_it_clears() {
    let (ctx, mut app) = app();
    app.wayland_ime = true;
    app.x11_ime_spot = false;
    app.message = Some(("Title".into(), "body".into()));
    frame(&ctx, &mut app, 0.05, vec![preedit("n")]);
    assert!(app.editor.is_none(), "the competing message box owns the IME: no edit opened");
    app.message = None;
    frame(&ctx, &mut app, 0.06, vec![preedit("n")]);
    assert_eq!(typed(&app), "n", "once clear, the opening preedit routes normally");
}

/// Counterexample 2: Commit -> new segment -> empty preedit in ONE batch cancels only the
/// new segment; the committed prefix survives (the trailing-empty after a bare commit must
/// still be ignored, but an empty that ends a NEW segment is a cancellation).
#[test]
fn commit_then_new_segment_then_empty_cancels_only_the_new_segment() {
    let (ctx, mut app) = app();
    app.wayland_ime = true;
    app.x11_ime_spot = false;
    frame(&ctx, &mut app, 0.05, vec![preedit("n")]);
    frame(&ctx, &mut app, 0.06, vec![commit("你"), preedit("hao"), preedit("")]);
    assert_eq!(typed(&app), "你", "the committed segment stands, the cancelled segment is gone");
    assert!(app.editor.as_ref().is_some_and(|e| !e.opened_by_ime), "handed back to the normal path");
    frame(&ctx, &mut app, 0.07, vec![]);
    frame(&ctx, &mut app, 0.08, vec![preedit("h")]);
    assert_eq!(typed(&app), "你h", "the focused editor takes the next preedit itself");
}

/// Counterexample 3: an edit opened by a bare Commit, followed in the same batch by a new
/// preedit segment, must stay in grid routing next frame (not fall to the not-yet-focused
/// widget, which would garble the segment): segment updates replace, the final commit
/// lands after the first.
#[test]
fn commit_open_then_new_segment_stays_routed_until_its_commit() {
    let (ctx, mut app) = app();
    app.wayland_ime = true;
    app.x11_ime_spot = false;
    frame(&ctx, &mut app, 0.05, vec![commit("你"), preedit("hao")]);
    assert_eq!(typed(&app), "你hao", "commit-open plus the new segment, in order");
    assert!(app.editor.as_ref().is_some_and(|e| e.opened_by_ime), "the new segment keeps routing");
    frame(&ctx, &mut app, 0.06, vec![preedit("ha")]);
    assert_eq!(typed(&app), "你ha", "the segment update replaces only the segment, still routed");
    frame(&ctx, &mut app, 0.07, vec![commit("好")]);
    assert_eq!(typed(&app), "你好", "the second segment commits after the first");
    assert!(app.editor.as_ref().is_some_and(|e| !e.opened_by_ime), "composition over");
}

/// Abandoning an opening composition must not steal egui focus from a competing owner:
/// the pending focus request waits until the competitor clears, then fires.
#[test]
fn abandoned_composition_does_not_steal_focus_from_a_competing_owner() {
    let (ctx, mut app) = app();
    app.wayland_ime = true;
    app.x11_ime_spot = false;
    app.run("cell.set", json!({"cell": "A1", "input": "orig"})).expect("cell.set");
    frame(&ctx, &mut app, 0.05, vec![preedit("he")]);
    assert_eq!(typed(&app), "he");
    app.message = Some(("Title".into(), "body".into()));
    frame(&ctx, &mut app, 0.06, vec![]);
    frame(&ctx, &mut app, 0.07, vec![]);
    let editor_id = egui::Id::unique("cella.cell_editor");
    assert_eq!(typed(&app), "orig", "the composition was abandoned to the original text");
    assert_ne!(ctx.memory(|m| m.focused()), Some(editor_id), "the editor must not steal focus while the message box owns the keyboard");
    app.message = None;
    if let Some(f) = ctx.memory(|m| m.focused()) {
        ctx.memory_mut(|m| m.surrender_focus(f));
    }
    frame(&ctx, &mut app, 0.08, vec![]);
    assert_eq!(ctx.memory(|m| m.focused()), Some(editor_id), "the pending focus request fires once the competitor clears");
}

/// The IME clears its composition with an empty preedit immediately BEFORE the commit in
/// the same batch: that empty update is the commit's tail, not a cancellation — the
/// committed text must land alone, never prefixed by the restored original cell text.
#[test]
fn empty_preedit_followed_by_commit_in_one_batch_lands_only_the_commit() {
    let (ctx, mut app) = app();
    app.wayland_ime = true;
    app.x11_ime_spot = false;
    app.run("cell.set", json!({"cell": "A1", "input": "orig"})).expect("cell.set");
    frame(&ctx, &mut app, 0.05, vec![preedit("n")]);
    frame(&ctx, &mut app, 0.06, vec![preedit("ni hao")]);
    assert_eq!(typed(&app), "ni hao");
    frame(&ctx, &mut app, 0.07, vec![preedit(""), commit("你好")]);
    assert_eq!(typed(&app), "你好", "only the committed text stands, the original is not prepended");
    assert!(app.editor.as_ref().is_some_and(|e| !e.opened_by_ime), "composition over after the commit");
}

/// Typing-open commits are word commits, not cell commits (acceptance live
/// finding, IBus/libpinyin on X11): a composition that opens the edit from the
/// grid must not submit the cell when a Commit lands. Space/Enter-style word
/// selection, a click on a candidate, or a second consecutive Commit all stay
/// in the same editor; only an explicit Enter key commits the cell.
#[test]
fn typing_open_commits_wait_for_explicit_enter() {
    let (ctx, mut app) = app();
    app.wayland_ime = false;
    app.x11_ime_spot = true;
    app.run("cell.set", json!({"cell": "A1", "input": "orig"})).expect("cell.set");
    frame(&ctx, &mut app, 0.05, vec![preedit("n")]);
    assert!(app.editor.is_some(), "preedit opened the edit");
    frame(&ctx, &mut app, 0.06, vec![]);
    // Empty preedit immediately before the Commit in the same batch: the commit
    // lands as text, but neither the cell nor the selection changes.
    frame(&ctx, &mut app, 0.07, vec![preedit(""), commit("\u{4f60}\u{597d}")]);
    assert_eq!(typed(&app), "\u{4f60}\u{597d}");
    assert!(app.editor.is_some(), "a Commit alone does not submit the cell");
    let got = app.run("cell.get", json!({"cell": "A1"})).unwrap();
    assert_eq!(got.get("input").and_then(|v| v.as_str()), Some("orig"), "cell untouched by the Commit");
    assert_eq!(app.session.active().unwrap().selection.a1(), "A1", "selection did not move");
    // A second consecutive Commit stays in the same editor session.
    frame(&ctx, &mut app, 0.08, vec![commit("\u{4e16}\u{754c}")]);
    assert_eq!(typed(&app), "\u{4f60}\u{597d}\u{4e16}\u{754c}");
    assert!(app.editor.is_some(), "second Commit still editing");
    // Only the explicit Enter key commits the cell.
    frame(&ctx, &mut app, 0.09, vec![key(Key::Enter, Modifiers::NONE)]);
    assert!(app.editor.is_none(), "Enter committed the typing-open edit");
    let got = app.run("cell.get", json!({"cell": "A1"})).unwrap();
    assert_eq!(got.get("input").and_then(|v| v.as_str()), Some("\u{4f60}\u{597d}\u{4e16}\u{754c}"));
}
