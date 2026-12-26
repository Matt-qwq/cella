//! Round 4 D geometry: task-pane widths and the Find and Replace dialog.
//!
//! These are black-box egui_kittest tests written against the current public surface only: the
//! existing `SheetApp`, `UiState`'s serde form, existing commands and the live widgets. A true
//! preference is checked by serialising `app.ui`, deserialising it into a brand-new `SheetApp`
//! and building a brand-new harness, so egui memory from the same harness cannot make it pass.

use std::sync::OnceLock;

use cella_engine::Session;
use cella_engine::core::CellRef;
use cella_ui_egui::{Chrome, SheetApp};
use egui::accesskit::Role;
use egui::{Event, Key, Modifiers, MouseWheelUnit, PointerButton, Pos2, Rect, TouchPhase, Vec2, pos2, vec2};
use egui_kittest::kittest::Queryable;
use serde_json::{Value as Json, json};

type Harness = egui_kittest::Harness<'static, SheetApp>;

/// Ctrl on Windows and Linux sets both `ctrl` and `command`.
const CTRL: Modifiers = Modifiers { alt: false, ctrl: true, shift: false, mac_cmd: false, command: true };

fn session() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s
}

/// A synthetic sheet with two "needle" cells, enough rows to scroll, and a selection away from
/// both matches so Find Next has somewhere to move.
fn needle_session() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    let rows: Vec<Vec<String>> = (0..60)
        .map(|row| {
            vec![
                if row == 0 { "needle".to_string() } else { format!("A{row}") },
                if row == 1 { "needle".to_string() } else { format!("B{row}") },
                format!("C{row}"),
            ]
        })
        .collect();
    s.execute("range.setValues", json!({"range": "A1:C60", "values": rows})).expect("the synthetic worksheet fills");
    s.execute("selection.set", json!({"cell": "C4"})).expect("the synthetic selection is set");
    s
}

fn harness(app: SheetApp, size: Vec2) -> Harness {
    let mut h = egui_kittest::Harness::builder().with_step_dt(1.0 / 60.0).with_size(size).build_ui_state(
        |ui, app: &mut SheetApp| {
            app.logic(ui.ctx());
            app.ui(ui);
        },
        app,
    );
    h.ctx.set_fonts(cella_ui_egui::theme::font_definitions());
    h.run_steps(6);
    h
}

fn harness_for(session: Session, size: Vec2, scale: u16) -> Harness {
    let mut app = SheetApp::new(session, Default::default());
    app.ui.interface_scale = scale;
    harness(app, size)
}

fn saved_ui(h: &Harness) -> Json {
    serde_json::to_value(&h.state().ui).expect("UiState serialises")
}

fn without_dialog_positions(mut saved: Json) -> Json {
    if let Some(map) = saved.as_object_mut() {
        map.remove("dialogPositions");
    }
    saved
}

/// A brand-new app (fresh workbook, fresh egui Context) loaded from the previous app's saved
/// `UiState`, as an application restart does.
fn restored_harness(saved: &Json, session: Session, size: Vec2, scale: u16) -> Harness {
    let mut app = SheetApp::new(session, Default::default());
    app.ui = serde_json::from_value(saved.clone()).expect("the saved UiState deserialises");
    app.ui.interface_scale = scale;
    harness(app, size)
}

fn title_bar_height() -> f32 {
    static HEIGHT: OnceLock<f32> = OnceLock::new();
    *HEIGHT.get_or_init(|| {
        let paste_top = |chrome: Chrome| {
            let mut h = harness_for(session(), vec2(1200.0, 800.0), 100);
            h.state_mut().chrome = chrome;
            h.run_steps(4);
            h.get_by_label("Paste").rect().top()
        };
        paste_top(Chrome::default()) - paste_top(Chrome { title_bar: false, file_tab: true })
    })
}

/// The measured title-bar plus 8px inset safe area, on all four sides of the content rectangle.
/// egui_kittest sits the app 8pt below the screen top, so the title bar the product draws starts
/// at `screen.top() + HARNESS_OUTER_MARGIN`; without that term the top check accepts a dialog that
/// touches the real title bar.
fn safe_rect(h: &Harness) -> Rect {
    let screen = h.ctx.content_rect();
    let mx = 8.0_f32.min(screen.width() * 0.5);
    let my = 8.0_f32.min(screen.height() * 0.5);
    let mut safe = Rect::from_min_max(pos2(screen.left() + mx, screen.top() + my), pos2(screen.right() - mx, screen.bottom() - my));
    safe.min.y = (screen.top() + HARNESS_OUTER_MARGIN + title_bar_height() + 8.0).clamp(safe.min.y, safe.max.y);
    safe
}

fn inside(outer: Rect, inner: Rect) -> bool {
    outer.expand(0.75).contains_rect(inner)
}

fn pointer_event(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }
}

fn pointer_button(h: &mut Harness, pos: Pos2, pressed: bool) {
    h.input_mut().events.extend([Event::PointerMoved(pos), pointer_event(pos, pressed)]);
    h.step();
}

fn click_pointer(h: &mut Harness, at: Pos2) {
    h.input_mut().events.push(Event::PointerMoved(at));
    for pressed in [true, false] {
        h.input_mut().events.push(pointer_event(at, pressed));
    }
    h.run_steps(4);
}

fn double_click(h: &mut Harness, at: Pos2) {
    pointer_button(h, at, true);
    pointer_button(h, at, false);
    h.step();
    pointer_button(h, at, true);
    pointer_button(h, at, false);
    h.run_steps(3);
}

fn drag(h: &mut Harness, from: Pos2, to: Pos2) {
    h.input_mut().events.extend([Event::PointerMoved(from), pointer_event(from, true)]);
    h.step();
    for i in 1..=6 {
        let t = i as f32 / 6.0;
        h.input_mut().events.push(Event::PointerMoved(from + (to - from) * t));
        h.step();
    }
    h.input_mut().events.push(pointer_event(to, false));
    h.run_steps(4);
}

fn drag_dialog(h: &mut Harness, name: &str, by: Vec2) {
    let start = dialog_rect(h, name).center_top() + vec2(0.0, 10.0);
    h.input_mut().events.push(Event::PointerMoved(start));
    h.run_steps(2);
    h.input_mut().events.push(pointer_event(start, true));
    h.run_steps(2);
    for step in 1..=4 {
        h.input_mut().events.push(Event::PointerMoved(start + by * (step as f32 / 4.0)));
        h.step();
    }
    h.input_mut().events.push(pointer_event(start + by, false));
    h.run_steps(10);
}

fn press_ctrl(h: &mut Harness, key: Key) {
    h.input_mut().events.push(Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers: CTRL });
    h.input_mut().events.push(Event::Key { key, physical_key: Some(key), pressed: false, repeat: false, modifiers: CTRL });
    h.run_steps(6);
}

fn open_find(h: &mut Harness, replace: bool) {
    press_ctrl(h, if replace { Key::H } else { Key::F });
    let d = h.state().dialog.as_ref().unwrap_or_else(|| panic!("Ctrl+{} must open Find and Replace", if replace { 'H' } else { 'F' }));
    assert_eq!(d.name, "find");
    assert_eq!(d.tab.as_str(), if replace { "Replace" } else { "Find" });
}

fn open_go_to(h: &mut Harness) {
    h.state_mut().open_dialog("goTo", json!({}));
    h.run_steps(6);
    let d = h.state().dialog.as_ref().unwrap_or_else(|| panic!("Go To must open"));
    assert_eq!(d.name, "goTo");
}

fn open_status_menu(h: &mut Harness) {
    h.get_by_role_and_label(Role::Button, "Customize Status Bar").click();
    h.run_steps(3);
    assert!(
        h.query_all_by_role_and_label(Role::Button, "Reset Dialog Positions").next().is_some(),
        "Customize Status Bar opens the menu with Reset Dialog Positions"
    );
}

fn reset_dialog_positions_from_menu(h: &mut Harness) {
    open_status_menu(h);
    {
        let reset = h.get_by_role_and_label(Role::Button, "Reset Dialog Positions");
        reset.click();
    }
    h.run_steps(3);
    if h.query_all_by_role_and_label(Role::Button, "Reset Dialog Positions").next().is_some() {
        h.key_press(Key::Escape);
        h.run_steps(3);
    }
}

fn dialog_rect(h: &Harness, name: &str) -> Rect {
    h.ctx.memory(|m| m.area_rect(egui::Id::unique("dialog").with(name))).unwrap_or_else(|| panic!("the {name:?} dialog has no on-screen rect"))
}

fn button_rect(h: &Harness, label: &str) -> Option<Rect> {
    h.query_all_by_role_and_label(Role::Button, label).next().map(|n| n.rect())
}

fn dialog_close_rect_for(h: &Harness, name: &str) -> Rect {
    let dialog = dialog_rect(h, name);
    h.query_all_by_role_and_label(Role::Button, "Close")
        .map(|n| n.rect())
        .find(|rect| inside(dialog, *rect))
        .unwrap_or_else(|| panic!("the {name} dialog's Close button must be inside {dialog:?}"))
}

fn dialog_close_rect(h: &Harness) -> Rect {
    dialog_close_rect_for(h, "find")
}

fn close_dialog_named(h: &mut Harness, name: &str) {
    let close = dialog_close_rect_for(h, name);
    click_pointer(h, close.center());
    assert!(h.state().dialog.is_none(), "the {name} dialog's Close button closes it");
}

fn close_dialog(h: &mut Harness) {
    close_dialog_named(h, "find");
}

fn focused_text_rect(h: &Harness) -> Option<Rect> {
    h.query_all_by_role(Role::TextInput).find(|node| node.is_focused()).map(|node| node.rect())
}

fn dialog_text(h: &Harness, key: &str) -> Option<String> {
    h.state().dialog.as_ref().and_then(|d| d.values.get(key)).and_then(Json::as_str).map(str::to_owned)
}

fn scroll_wheel(h: &mut Harness, at: Pos2, dy: f32) {
    h.input_mut().events.push(Event::PointerMoved(at));
    h.run_steps(2);
    h.input_mut().events.push(Event::MouseWheel {
        unit: MouseWheelUnit::Line,
        delta: vec2(0.0, dy),
        phase: TouchPhase::Move,
        modifiers: Modifiers::NONE,
        source: egui::MouseWheelSource::Wheel,
    });
    h.run_steps(12);
}

fn scroll_dialog(h: &mut Harness, dy: f32) {
    let at = dialog_rect(h, "find").center();
    scroll_wheel(h, at, dy);
}

/// The visible vertical range of the Find dialog's scrolling body. The body's scroll bar carries
/// the ScrollArea's viewport y-range even while its handle is small or its content is scrolled.
fn find_body_viewport(h: &Harness) -> Rect {
    let dialog = dialog_rect(h, "find");
    let title = h.state().dialog.as_ref().map(|d| h.state().ui.language.tr(&d.title).to_string()).unwrap_or_default();
    let window = h
        .query_all_by(|node| node.role() == Role::Window && node.label().as_deref() == Some(title.as_str()))
        .next()
        .unwrap_or_else(|| panic!("the {title:?} dialog window must be in the accessibility tree"));
    let bar = window
        .query_all_by_role(Role::ScrollBar)
        .map(|node| node.rect())
        .find(|rect| rect.height() > rect.width())
        .unwrap_or_else(|| panic!("the {title:?} dialog must expose the visible vertical scroll body"));
    Rect::from_x_y_ranges(dialog.x_range(), bar.y_range())
}

/// A focused field must be inside the scrolling body itself, not merely somewhere inside the safe
/// rectangle: the compact body is much shorter than the dialog. Reaching it by wheel is never
/// allowed here; opening Find or pressing Tab must already have scrolled it into view.
fn assert_focused_text_in_body(h: &Harness, safe: Rect, body: Rect, what: &str) -> Rect {
    let field = focused_text_rect(h).unwrap_or_else(|| panic!("{what}: a text field must be focused"));
    assert!(
        inside(safe, field) && inside(body, field),
        "{what}: the focused field {field:?} must be fully inside the visible scroll body {body:?} and safe area {safe:?} without scrolling"
    );
    field
}

/// Move the visible body with small wheel steps until every named action is fully inside it. The
/// caller still has to click the real widget and see its effect; being geometrically inside the
/// dialog or safe rectangle is not enough, because the fixed footer can cover it.
fn scroll_buttons_into_body(h: &mut Harness, labels: &[&str], safe: Rect, body: Rect) {
    // A tenth of a wheel line is 4pt at egui's native 40pt/line speed. That is fine enough for
    // the 28pt action row to land fully inside the tiny body instead of stepping over it.
    for _ in 0..160 {
        let dialog = dialog_rect(h, "find");
        let all_visible =
            labels.iter().all(|label| button_rect(h, label).is_some_and(|rect| inside(safe, rect) && inside(dialog, rect) && inside(body, rect)));
        if all_visible {
            return;
        }
        let direction = labels
            .iter()
            .filter_map(|label| button_rect(h, label))
            .find_map(|rect| {
                if rect.top() < body.top() {
                    Some(0.1)
                } else if rect.bottom() > body.bottom() {
                    Some(-0.1)
                } else {
                    None
                }
            })
            .unwrap_or(-0.1);
        scroll_dialog(h, direction);
    }
    let state: Vec<_> = labels.iter().map(|label| (label, button_rect(h, label))).collect();
    panic!("small scroll steps must bring {labels:?} fully into the visible Find body: {state:?} inside {body:?} / {safe:?}");
}

fn assert_position(got: Pos2, want: Pos2, what: &str) {
    assert!((got - want).length() <= 2.0, "{what}: got {got:?}, wanted {want:?}");
}

fn assert_width(got: f32, want: f32, what: &str) {
    assert!((got - want).abs() <= 2.5, "{what}: got {got} logical px, wanted {want}");
}

fn resize_handle(h: &Harness) -> Pos2 {
    h.query_all_by_role_and_label(Role::Splitter, "Resize panel").next().expect("the task pane's resize handle").rect().center()
}

/// egui_kittest 0.38.0 wraps the app in `Frame::central_panel(ui.style()).outer_margin(8.0)`
/// (`src/app_kind.rs` of the locked crate). The margin is measured in logical points, so it is
/// still 8 at 200% interface scale: 640x420@200 gives a 320x210 content rect and a 304x194 area
/// for the app itself. Its top edge shifts the title bar (see `safe_rect`) and its right edge
/// shifts a right-hand pane, so subtract it from `Context::content_rect().right()` to get the
/// pane's real outer width (the value preferences store), never the width including the test
/// harness's empty border.
const HARNESS_OUTER_MARGIN: f32 = 8.0;

fn pane_width(h: &Harness) -> f32 {
    h.ctx.content_rect().right() - HARNESS_OUTER_MARGIN - resize_handle(h).x
}

fn drag_pane_to(h: &mut Harness, target: f32) {
    let handle = resize_handle(h);
    let from = handle + vec2(2.0, 0.0);
    let by = pane_width(h) - target;
    drag(h, from, from + vec2(by, 0.0));
}

fn open_comments(h: &mut Harness) {
    h.state_mut().grid.pane = None;
    h.state_mut().run("review.showComments", json!({"on": true})).expect("the Comments pane opens");
    h.run_steps(4);
}

fn open_watch(h: &mut Harness) {
    h.state_mut().grid.pane = Some("watch".into());
    h.run_steps(4);
    assert!(!h.state().session.comments_pane, "switching panes closes the Comments pane");
}

fn close_grid_pane(h: &mut Harness) {
    h.state_mut().grid.pane = None;
    h.run_steps(4);
}

fn assert_find_chrome(h: &Harness, safe: Rect, what: &str) -> Rect {
    let dialog = dialog_rect(h, "find");
    assert!(inside(safe, dialog), "{what}: the whole dialog {dialog:?} must stay inside the 8px safe area {safe:?}");
    let close = dialog_close_rect(h);
    assert!(inside(safe, close) && inside(dialog, close), "{what}: Close {close:?} must stay inside the safe dialog");
    assert!(close.center().y < dialog.top() + 80.0, "{what}: Close must stay in the dialog's title row, got {close:?} in {dialog:?}");
    let next = button_rect(h, "Find Next").unwrap_or_else(|| panic!("{what}: Find Next is missing"));
    assert!(inside(safe, next) && inside(dialog, next), "{what}: Find Next {next:?} must always be inside the safe dialog; it must stay clickable");
    dialog
}

fn assert_find_safe(h: &Harness, safe: Rect, what: &str) {
    assert_find_chrome(h, safe, what);
}

/// At a normal 640x420 window both pages must fit with no scrolling at all.
fn assert_page_fits_without_scrolling(h: &mut Harness, safe: Rect, replace: bool, what: &str) {
    let dialog = assert_find_chrome(h, safe, what);
    let field = focused_text_rect(h).unwrap_or_else(|| panic!("{what}: the Find what field must start focused"));
    assert!(inside(safe, field), "{what}: Find what {field:?} must be fully visible");
    let find_all = button_rect(h, "Find All").unwrap_or_else(|| panic!("{what}: Find All is missing"));
    assert!(inside(safe, find_all) && inside(dialog, find_all), "{what}: Find All {find_all:?} must be visible without scrolling");
    if replace {
        for label in ["Replace All", "Replace"] {
            let rect = button_rect(h, label).unwrap_or_else(|| panic!("{what}: {label} is missing"));
            assert!(inside(safe, rect) && inside(dialog, rect), "{what}: {label} {rect:?} must be visible without scrolling");
        }
        h.key_press(Key::Tab);
        h.run_steps(3);
        let with_field = focused_text_rect(h).unwrap_or_else(|| panic!("{what}: Tab must focus Replace with"));
        assert!(inside(safe, with_field), "{what}: Replace with {with_field:?} must be fully visible");
    }
}

#[derive(Debug, PartialEq)]
struct SheetGuard {
    selection: String,
    scroll: Vec2,
    dirty: bool,
    undo: usize,
    redo: usize,
    revision: u64,
    b2: String,
}

fn mark_saved(h: &mut Harness) {
    let doc = h.state_mut().session.active_mut().expect("an active document");
    let wb = doc.wb.clone();
    doc.saved = wb;
}

fn scroll_grid(h: &mut Harness, to: Vec2) {
    h.state_mut().view_mut().expect("a sheet view").scroll = to;
    h.run_steps(2);
}

fn sheet_guard(h: &Harness) -> SheetGuard {
    let app = h.state();
    let doc = app.session.active().expect("an active document");
    let cell = CellRef::parse("B2").expect("B2 is a cell address");
    SheetGuard {
        selection: doc.selection.a1(),
        scroll: app.view().scroll,
        dirty: doc.is_dirty(),
        undo: doc.undo.len(),
        redo: doc.redo.len(),
        revision: doc.revision,
        b2: doc.wb.active().map(|sheet| sheet.input_text(cell)).unwrap_or_default(),
    }
}

fn cell_text(h: &Harness, address: &str) -> String {
    let at = CellRef::parse(address).expect("a cell address");
    h.state().session.active().and_then(|doc| doc.wb.active().map(|sheet| sheet.input_text(at))).unwrap_or_default()
}

fn selected_a1(h: &Harness) -> String {
    h.state().session.active().map(|doc| doc.selection.a1()).unwrap_or_default()
}

#[test]
fn comments_width_persists_across_a_rebuild_and_double_click_resets_to_300() {
    let mut h = harness_for(session(), vec2(1200.0, 800.0), 100);
    open_comments(&mut h);
    let default_width = pane_width(&h);
    assert!((default_width - 300.0).abs() <= 2.5, "the Comments pane opens at its 300px default, got {default_width}");

    drag_pane_to(&mut h, 430.0);
    let dragged = pane_width(&h);
    assert!(dragged > default_width + 80.0, "the real splitter drag widens the pane: {default_width} -> {dragged}");

    // A fresh SheetApp and a fresh egui Context: only the saved UiState can bring the width back.
    let saved = saved_ui(&h);
    let mut restarted = restored_harness(&saved, session(), vec2(1200.0, 800.0), 100);
    assert!(!restarted.state().session.comments_pane, "a restart must not reopen the Comments pane");
    assert!(
        restarted.query_all_by_role_and_label(Role::Splitter, "Resize panel").next().is_none(),
        "no pane widget may exist before the user opens the pane"
    );
    open_comments(&mut restarted);
    assert_width(pane_width(&restarted), dragged, "the dragged Comments width after a rebuild");

    let handle = resize_handle(&restarted);
    double_click(&mut restarted, handle);
    assert_width(pane_width(&restarted), 300.0, "double-clicking the splitter resets to the 300px default");

    // The reset must be the saved preference too, not just egui's in-session panel memory.
    let reset_saved = saved_ui(&restarted);
    let mut third = restored_harness(&reset_saved, session(), vec2(1200.0, 800.0), 100);
    open_comments(&mut third);
    assert_width(pane_width(&third), 300.0, "the reset width survives another rebuild");
}

#[test]
fn each_task_pane_keeps_its_own_width() {
    let mut h = harness_for(session(), vec2(1200.0, 800.0), 100);
    open_comments(&mut h);
    drag_pane_to(&mut h, 430.0);
    let comments = pane_width(&h);
    assert!(comments > 400.0, "the Comments pane was dragged wide, got {comments}");

    open_watch(&mut h);
    let watch_default = pane_width(&h);
    assert_width(watch_default, 300.0, "Watch opens at its own default, not at the Comments width");
    drag_pane_to(&mut h, 360.0);
    let watch = pane_width(&h);
    assert!((watch - 360.0).abs() <= 4.0, "the Watch pane was dragged to 360, got {watch}");

    close_grid_pane(&mut h);
    open_comments(&mut h);
    assert_width(pane_width(&h), comments, "Comments keeps its own width after Watch was resized");

    let saved = saved_ui(&h);
    let mut restarted = restored_harness(&saved, session(), vec2(1200.0, 800.0), 100);
    open_comments(&mut restarted);
    assert_width(pane_width(&restarted), comments, "Comments width after a rebuild");
    open_watch(&mut restarted);
    assert_width(pane_width(&restarted), watch, "Watch width after a rebuild");
}

#[test]
fn comments_width_is_capped_by_half_a_narrow_window_without_losing_the_wide_preference() {
    let mut wide = harness_for(session(), vec2(1200.0, 800.0), 100);
    open_comments(&mut wide);
    drag_pane_to(&mut wide, 430.0);
    let wide_width = pane_width(&wide);
    assert!(wide_width > 400.0, "the wide preference was set, got {wide_width}");
    let saved = saved_ui(&wide);

    // 640x420 at 200% leaves a 320x210 content rect (and a 304x194 app rect after egui_kittest's
    // 8px outer margin, which `pane_width` discounts). For the stated 320-point window, 50% is
    // 160. The ribbon is folded so the sheet stays visible.
    let mut narrow = restored_harness(&saved, session(), vec2(640.0, 420.0), 200);
    narrow.state_mut().ui.ribbon_collapsed = true;
    narrow.run_steps(4);
    let content = narrow.ctx.content_rect();
    assert!(
        (content.width() - 320.0).abs() <= 1.0 && (content.height() - 210.0).abs() <= 1.0,
        "640x420 at 200% must leave 320x210 logical points, got {content:?}"
    );
    assert!(!narrow.state().session.comments_pane, "the restart must not reopen the Comments pane before the user asks");
    open_comments(&mut narrow);
    let visible = pane_width(&narrow);
    let cap = content.width() * 0.5;
    assert!(visible > 0.0, "the Comments pane is still visible in the narrow window");
    assert!(visible <= cap + 1.0, "the window's 50% cap is a hard limit: visible {visible}, cap {cap}, saved {wide_width}");
    assert!(visible < 220.0, "the 50% cap must win over the 220px minimum: visible {visible}");

    // The narrow display must not write its clamped width back into the preference.
    let narrow_saved = saved_ui(&narrow);
    let mut wide_again = restored_harness(&narrow_saved, session(), vec2(1200.0, 800.0), 100);
    assert!(!wide_again.state().session.comments_pane, "a rebuild must not reopen the pane");
    open_comments(&mut wide_again);
    assert_width(pane_width(&wide_again), wide_width, "restoring the wide window must restore the saved preference");
}

#[test]
fn comments_preference_returns_when_the_same_window_widens_again() {
    let mut h = harness_for(session(), vec2(1200.0, 800.0), 100);
    open_comments(&mut h);
    drag_pane_to(&mut h, 430.0);
    let wide = pane_width(&h);
    assert!(wide > 400.0, "the Comments preference is set, got {wide}");

    // No rebuild and no second harness: the narrow window only changes what is visible.
    h.set_size(vec2(420.0, 400.0));
    h.run_steps(8);
    let narrow = pane_width(&h);
    assert!(narrow > 0.0, "the Comments pane is still visible after narrowing the same window");
    assert!(narrow < wide - 80.0, "narrowing clamps the visible pane: {wide} -> {narrow}");
    assert!(narrow < 220.0, "the 50% cap wins over the 220px minimum in the same harness, got {narrow}");

    h.set_size(vec2(1200.0, 800.0));
    h.run_steps(8);
    assert_width(pane_width(&h), wide, "the saved Comments width returns when the same window widens again");
}

#[test]
fn find_replace_and_go_to_keep_their_own_persisted_positions_across_a_rebuild() {
    let mut h = harness_for(session(), vec2(1200.0, 800.0), 100);
    open_find(&mut h, false);
    let start = dialog_rect(&h, "find").min;
    drag_dialog(&mut h, "find", vec2(120.0, 80.0));
    let find_position = dialog_rect(&h, "find").min;
    assert!((find_position - start).length() > 50.0, "the Find title bar was really dragged: {start:?} -> {find_position:?}");
    close_dialog(&mut h);

    // Ctrl+H is the same stable dialog type `find`, so it opens at the Find position.
    open_find(&mut h, true);
    assert_position(dialog_rect(&h, "find").min, find_position, "Ctrl+H opens at the dragged Find position");
    drag_dialog(&mut h, "find", vec2(-70.0, 40.0));
    let replace_position = dialog_rect(&h, "find").min;
    assert!((replace_position - find_position).length() > 20.0, "the Replace dialog was really dragged too");
    close_dialog(&mut h);

    // A different stable dialog type has its own position; Go To must not follow Find.
    open_go_to(&mut h);
    let go_to_start = dialog_rect(&h, "goTo").min;
    drag_dialog(&mut h, "goTo", vec2(-150.0, 60.0));
    let go_to_position = dialog_rect(&h, "goTo").min;
    assert!((go_to_position - go_to_start).length() > 50.0, "the Go To title bar was really dragged: {go_to_start:?} -> {go_to_position:?}");
    assert!((go_to_position - replace_position).length() > 20.0, "Go To and Find must not occupy the same position");
    close_dialog_named(&mut h, "goTo");
    let saved = saved_ui(&h);

    let mut started_again = restored_harness(&saved, session(), vec2(1200.0, 800.0), 100);
    assert!(started_again.state().dialog.is_none(), "a restart must not reopen the dialog");
    open_find(&mut started_again, false);
    assert_position(dialog_rect(&started_again, "find").min, replace_position, "Ctrl+F returns to the position last set on Replace");
    close_dialog(&mut started_again);
    open_go_to(&mut started_again);
    assert_position(dialog_rect(&started_again, "goTo").min, go_to_position, "Go To returns to its own dragged position, not Find's");
    close_dialog_named(&mut started_again, "goTo");
    open_find(&mut started_again, true);
    assert_position(dialog_rect(&started_again, "find").min, replace_position, "Ctrl+H returns to the same saved position");
}

#[test]
fn reset_dialog_positions_returns_find_to_default_and_preserves_other_preferences() {
    let mut h = harness_for(session(), vec2(1200.0, 800.0), 100);
    open_comments(&mut h);
    drag_pane_to(&mut h, 430.0);
    let pane_before_reset = pane_width(&h);
    assert!(pane_before_reset > 400.0, "the Comments pane has a non-default width to preserve, got {pane_before_reset}");

    h.state_mut().open_dialog("find", json!({}));
    h.run_steps(6);
    assert!(h.state().dialog.is_some(), "Find opens before the reset test");
    let default_position = dialog_rect(&h, "find").min;
    drag_dialog(&mut h, "find", vec2(120.0, 90.0));
    let dragged = dialog_rect(&h, "find").min;
    assert!((dragged - default_position).length() > 50.0, "Find was dragged away from its default: {default_position:?} -> {dragged:?}");
    close_dialog(&mut h);
    let before = saved_ui(&h);

    reset_dialog_positions_from_menu(&mut h);
    assert!(h.state().dialog.is_none(), "resetting dialog positions must not open a dialog");
    assert_width(pane_width(&h), pane_before_reset, "Reset Dialog Positions must leave the Comments width alone");
    assert_eq!(
        without_dialog_positions(saved_ui(&h)),
        without_dialog_positions(before),
        "Reset Dialog Positions must not change pane widths, status items or any other preference"
    );

    // Open the same dialog again in the same harness: the reset must also clear the live position
    // rather than only the stored preference.
    h.state_mut().open_dialog("find", json!({}));
    h.run_steps(6);
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name.as_str()), Some("find"), "Find opens again after the reset");
    assert_position(dialog_rect(&h, "find").min, default_position, "Find reopens at its default position after Reset Dialog Positions");
}

#[test]
fn find_dialog_reopens_in_the_safe_area_after_a_window_shrink_without_touching_the_sheet() {
    let mut h = harness_for(needle_session(), vec2(1200.0, 800.0), 100);
    scroll_grid(&mut h, vec2(0.0, 140.0));
    mark_saved(&mut h);
    h.run_steps(2);
    let before = sheet_guard(&h);

    open_find(&mut h, false);
    drag_dialog(&mut h, "find", vec2(120.0, 230.0));
    let dragged = dialog_rect(&h, "find").min;
    close_dialog(&mut h);
    assert_eq!(sheet_guard(&h), before, "opening, dragging and closing Find must not touch the sheet");

    h.set_size(vec2(640.0, 420.0));
    h.run_steps(8);
    assert_eq!(sheet_guard(&h), before, "shrinking the window must not touch selection, scroll, data, dirty state or undo");

    open_find(&mut h, false);
    let safe = safe_rect(&h);
    assert_find_safe(&h, safe, "Find at 640x420");
    let clamped = dialog_rect(&h, "find").min;
    assert!(
        (clamped - dragged).length() > 10.0,
        "reopening in the smaller window must clamp the old off-screen position: dragged {dragged:?}, now {clamped:?}"
    );
    assert_page_fits_without_scrolling(&mut h, safe, false, "Find at 640x420");
    close_dialog(&mut h);
    assert_eq!(sheet_guard(&h), before, "closing the clamped Find dialog must not touch the sheet");

    open_find(&mut h, true);
    let safe = safe_rect(&h);
    assert_page_fits_without_scrolling(&mut h, safe, true, "Replace at 640x420");
    close_dialog(&mut h);
    assert_eq!(sheet_guard(&h), before, "closing the clamped Replace dialog must not touch the sheet");

    // Reopening in the original room must restore the user's dragged position: a shrink may clamp
    // what is shown, but it must not overwrite the preference.
    let narrow_saved = saved_ui(&h);
    let mut wide_again = restored_harness(&narrow_saved, session(), vec2(1200.0, 800.0), 100);
    assert!(wide_again.state().dialog.is_none(), "a restart must not reopen the dialog");
    open_find(&mut wide_again, false);
    assert_position(dialog_rect(&wide_again, "find").min, dragged, "the dragged position must survive shrinking and a rebuild");
}

#[test]
fn find_page_is_safe_and_usable_at_320x210_logical() {
    let mut h = harness_for(needle_session(), vec2(640.0, 420.0), 200);
    let content = h.ctx.content_rect();
    assert!(
        (content.width() - 320.0).abs() <= 1.0 && (content.height() - 210.0).abs() <= 1.0,
        "640x420 at 200% must leave 320x210 logical points, got {content:?}"
    );
    h.state_mut().ui.ribbon_collapsed = true;
    h.run_steps(4);

    open_find(&mut h, false);
    h.run_steps(4);
    let safe = safe_rect(&h);
    assert_find_safe(&h, safe, "Find at 320x210");
    let body = find_body_viewport(&h);
    assert_focused_text_in_body(&h, safe, body, "Find at 320x210: Find what opens focused and visible");
    h.input_mut().events.push(Event::Text("needle".into()));
    h.run_steps(2);
    assert_eq!(dialog_text(&h, "what").as_deref(), Some("needle"), "the reached Find what field takes typed text");

    let next = button_rect(&h, "Find Next").expect("the always-visible Find Next button");
    let before_selection = selected_a1(&h);
    click_pointer(&mut h, next.center());
    let after_selection = selected_a1(&h);
    assert_ne!(after_selection, before_selection, "Find Next is clickable at 320x210 and runs the search");
    assert!(matches!(after_selection.as_str(), "A1" | "B2"), "Find Next selected one of the synthetic matches, got {after_selection:?}");

    scroll_buttons_into_body(&mut h, &["Find All"], safe, body);
    let find_all = button_rect(&h, "Find All").expect("Find All is in the compact body");
    let dialog = dialog_rect(&h, "find");
    assert!(
        inside(body, find_all) && inside(dialog, find_all),
        "Find All reached by scrolling is fully in the visible body and dialog: {find_all:?} vs {body:?} / {dialog:?}"
    );
    let next_after_scroll = button_rect(&h, "Find Next").expect("Find Next stays present while the body scrolls");
    assert!(inside(safe, next_after_scroll), "Find Next stays clickable while the dialog body scrolls: {next_after_scroll:?}");
    click_pointer(&mut h, find_all.center());
    h.run_steps(4);
    let result = h.state().dialog.as_ref().and_then(|d| d.result.clone()).expect("Find All publishes its result");
    assert!(result["results"].as_array().is_some_and(|rows| !rows.is_empty()), "Find All finds the synthetic matches: {result}");
    assert_find_safe(&h, safe, "Find after searching at 320x210");
}

#[test]
fn replace_page_is_safe_and_usable_at_320x210_logical() {
    let mut h = harness_for(needle_session(), vec2(640.0, 420.0), 200);
    let content = h.ctx.content_rect();
    assert!(
        (content.width() - 320.0).abs() <= 1.0 && (content.height() - 210.0).abs() <= 1.0,
        "640x420 at 200% must leave 320x210 logical points, got {content:?}"
    );
    h.state_mut().ui.ribbon_collapsed = true;
    h.run_steps(4);

    open_find(&mut h, true);
    h.run_steps(4);
    let safe = safe_rect(&h);
    assert_find_safe(&h, safe, "Replace at 320x210");
    let body = find_body_viewport(&h);
    assert_focused_text_in_body(&h, safe, body, "Replace at 320x210: Find what opens focused and visible");
    h.input_mut().events.push(Event::Text("needle".into()));
    h.run_steps(2);
    assert_eq!(dialog_text(&h, "what").as_deref(), Some("needle"), "Find what takes typed text at 320x210");

    h.key_press(Key::Tab);
    h.run_steps(8);
    assert_focused_text_in_body(&h, safe, body, "Replace at 320x210: Replace with auto-scrolls into view after Tab");
    h.input_mut().events.push(Event::Text("replacement".into()));
    h.run_steps(2);
    assert_eq!(dialog_text(&h, "with").as_deref(), Some("replacement"), "Tab reaches the Replace with field and it takes typed text");

    let next = button_rect(&h, "Find Next").expect("the always-visible Find Next button");
    let before_selection = selected_a1(&h);
    click_pointer(&mut h, next.center());
    let after_selection = selected_a1(&h);
    assert_ne!(after_selection, before_selection, "Find Next is clickable on the Replace page at 320x210");
    assert!(matches!(after_selection.as_str(), "A1" | "B2"), "Find Next selected one of the synthetic matches, got {after_selection:?}");

    let selected_at_find_all = selected_a1(&h);
    scroll_buttons_into_body(&mut h, &["Find All", "Replace", "Replace All"], safe, body);
    let dialog = dialog_rect(&h, "find");
    for label in ["Find All", "Replace", "Replace All"] {
        let rect = button_rect(&h, label).unwrap_or_else(|| panic!("the {label} action must be in the compact body"));
        assert!(
            inside(body, rect) && inside(dialog, rect),
            "{label} reached by small scroll steps must be fully in the visible body: {rect:?} vs {body:?} / {dialog:?}"
        );
    }
    let next_after_scroll = button_rect(&h, "Find Next").expect("Find Next stays present while the body scrolls");
    assert!(inside(safe, next_after_scroll), "Find Next stays clickable while the body scrolls: {next_after_scroll:?}");

    // Click the real widgets. A control that is only geometrically inside the dialog but covered
    // by the footer will not produce its effect, so each effect below would fail.
    let find_all = button_rect(&h, "Find All").expect("Find All is in the compact body");
    click_pointer(&mut h, find_all.center());
    h.run_steps(4);
    let result = h.state().dialog.as_ref().and_then(|d| d.result.clone()).expect("Find All publishes its result");
    assert!(result["results"].as_array().is_some_and(|rows| !rows.is_empty()), "Find All finds the synthetic matches: {result}");
    assert_eq!(selected_a1(&h), selected_at_find_all, "Find All does not move the selection");

    scroll_buttons_into_body(&mut h, &["Find All", "Replace", "Replace All"], safe, body);
    let replace = button_rect(&h, "Replace").expect("Replace is in the compact body");
    let dialog = dialog_rect(&h, "find");
    assert!(
        inside(body, replace) && inside(dialog, replace),
        "Replace reached by small scroll steps must be fully in the visible body: {replace:?} vs {body:?} / {dialog:?}"
    );
    let undo_before_replace = h.state().session.active().expect("an active document").undo.len();
    let selected_before_replace = selected_a1(&h);
    click_pointer(&mut h, replace.center());
    h.run_steps(4);
    assert_eq!(cell_text(&h, &selected_before_replace), "replacement", "Replace changed the current match");
    let other = if selected_before_replace == "A1" { "B2" } else { "A1" };
    assert_eq!(cell_text(&h, other), "needle", "Replace changed only the current match");
    let undo_after_replace = h.state().session.active().expect("an active document").undo.len();
    assert_eq!(undo_after_replace, undo_before_replace + 1, "Replace is one undo step");

    scroll_buttons_into_body(&mut h, &["Find All", "Replace", "Replace All"], safe, body);
    let replace_all = button_rect(&h, "Replace All").expect("Replace All is in the compact body");
    let dialog = dialog_rect(&h, "find");
    assert!(
        inside(body, replace_all) && inside(dialog, replace_all),
        "Replace All reached by small scroll steps must be fully in the visible body: {replace_all:?} vs {body:?} / {dialog:?}"
    );
    let undo_before_replace_all = h.state().session.active().expect("an active document").undo.len();
    click_pointer(&mut h, replace_all.center());
    h.run_steps(4);
    assert_eq!(cell_text(&h, "A1"), "replacement", "Replace All changed the first match");
    assert_eq!(cell_text(&h, "B2"), "replacement", "Replace All changed the second match");
    let undo_after_replace_all = h.state().session.active().expect("an active document").undo.len();
    assert_eq!(undo_after_replace_all, undo_before_replace_all + 1, "Replace All is one undo step");

    let next_after_replace = button_rect(&h, "Find Next").expect("Find Next stays present while the body scrolls");
    assert!(inside(safe, next_after_replace), "Find Next stays clickable while the body scrolls: {next_after_replace:?}");
    assert_find_safe(&h, safe, "Replace after scrolling and replacing at 320x210");
}

/// REVIEW.md item 3: the compact Find window is as wide as the safe area, so a sideways title-bar
/// drag cannot move it. That drag must not replace the wide window's earlier dragged preference
/// with the clamped position.
#[test]
fn compact_find_drag_does_not_overwrite_the_wide_dragged_position() {
    let mut h = harness_for(session(), vec2(1200.0, 800.0), 100);
    let wide_safe = safe_rect(&h);
    open_find(&mut h, false);
    let initial = dialog_rect(&h, "find");
    assert!(inside(wide_safe, initial), "the wide Find dialog starts inside the safe area: {initial:?} vs {wide_safe:?}");
    drag_dialog(&mut h, "find", vec2(140.0, 90.0));
    let dragged = dialog_rect(&h, "find");
    assert!(inside(wide_safe, dragged), "the dragged wide Find dialog stays in the safe area: {dragged:?} vs {wide_safe:?}");
    assert!((dragged.min - initial.min).length() > 40.0, "the wide drag moved Find: {initial:?} -> {dragged:?}");
    close_dialog(&mut h);
    let after_wide = saved_ui(&h);

    let mut compact = restored_harness(&after_wide, session(), vec2(640.0, 420.0), 200);
    compact.state_mut().ui.ribbon_collapsed = true;
    compact.run_steps(4);
    open_find(&mut compact, false);
    let safe = safe_rect(&compact);
    let before = dialog_rect(&compact, "find");
    assert!(inside(safe, before), "the compact Find dialog starts inside the safe area: {before:?} vs {safe:?}");
    assert!(
        (before.width() - safe.width()).abs() <= 1.0,
        "the compact Find dialog is as wide as the safe area, so a horizontal title-bar drag cannot move it: {before:?} vs {safe:?}"
    );
    // Drag only sideways: the width uses the whole safe area, so this makes no assumption about
    // how much vertical room the compact dialog leaves.
    drag_dialog(&mut compact, "find", vec2(120.0, 0.0));
    let after_drag = dialog_rect(&compact, "find");
    assert_position(after_drag.min, before.min, "dragging the full-width compact Find window must leave it in place");
    close_dialog(&mut compact);
    let after_compact = saved_ui(&compact);

    let mut wide_again = restored_harness(&after_compact, session(), vec2(1200.0, 800.0), 100);
    assert!(wide_again.state().dialog.is_none(), "restoring the wide window must not reopen the dialog");
    open_find(&mut wide_again, false);
    assert_position(
        dialog_rect(&wide_again, "find").min,
        dragged.min,
        "a compact drag that could not move Find must not overwrite the earlier wide dragged position",
    );
}

/// REVIEW.md item 4: a tall Find All result list is remembered in egui's area memory. The next
/// plain open must use its short height and stay at the saved bottom position.
#[test]
fn find_all_height_must_not_shift_the_next_plain_find_open() {
    let mut h = harness_for(needle_session(), vec2(1200.0, 800.0), 100);
    open_find(&mut h, false);
    let safe = safe_rect(&h);
    let initial = dialog_rect(&h, "find");
    let short_height = initial.height();
    let target_y = safe.bottom() - short_height - 4.0;
    assert!(
        target_y > safe.top(),
        "the wide safe area must have room for the short Find dialog near its bottom: {safe:?}, short height {short_height}"
    );
    let target = pos2(initial.min.x, target_y);
    drag_dialog(&mut h, "find", target - initial.min);
    let dragged = dialog_rect(&h, "find");
    assert_position(dragged.min, target, "the drag leaves Find four points above the safe bottom");
    assert!(inside(safe, dragged), "the short Find dialog fits at the dragged bottom position: {dragged:?} vs {safe:?}");
    close_dialog(&mut h);

    open_find(&mut h, false);
    h.run_steps(4);
    assert_position(dialog_rect(&h, "find").min, dragged.min, "reopening the short Find before searching must keep the dragged position");
    h.input_mut().events.push(Event::Text("needle".into()));
    h.run_steps(2);
    assert_eq!(dialog_text(&h, "what").as_deref(), Some("needle"), "Find what receives the query before Find All");
    let find_all = button_rect(&h, "Find All").expect("Find All is present on the normal Find dialog");
    click_pointer(&mut h, find_all.center());
    h.run_steps(4);
    let result = h.state().dialog.as_ref().and_then(|d| d.result.clone()).expect("Find All publishes its result");
    assert!(result["results"].as_array().is_some_and(|rows| !rows.is_empty()), "Find All finds the synthetic matches: {result}");
    let grown = dialog_rect(&h, "find");
    assert!(grown.height() > short_height + 4.0, "Find All grows Find more than the bottom margin: {grown:?} vs short height {short_height}");
    assert!(
        dragged.top() + grown.height() > safe.bottom(),
        "the Find All-tall dialog would not fit at the saved bottom position: saved {dragged:?}, tall height {}, safe {safe:?}",
        grown.height()
    );
    close_dialog(&mut h);

    open_find(&mut h, false);
    h.run_steps(4);
    let reopened = h.state().dialog.as_ref().expect("the Find dialog is open again");
    assert!(reopened.result.is_none(), "a reopened Find has no result list to keep the dialog tall");
    let final_rect = dialog_rect(&h, "find");
    assert!(
        (final_rect.height() - short_height).abs() <= 2.0,
        "the reopened plain Find has its short default height: {final_rect:?} vs {short_height}"
    );
    assert!(inside(safe, final_rect), "the short Find fits at the saved bottom position: {final_rect:?} vs {safe:?}");
    assert_position(final_rect.min, dragged.min, "closing the Find All-tall dialog must not push the next plain Find open up");
}
