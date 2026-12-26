//! Dragging the selection's border shows where it will land, says whether it will move or copy,
//! and can be cancelled with Esc. The preview, the label and the drop use one target: the label
//! names the range the cells actually reach, and the modifier that makes the release copy also
//! changes the label.

use cella_engine::Session;
use cella_engine::core::{CellRef, RangeRef, Value};
use cella_ui_egui::i18n::Language;
use cella_ui_egui::{SheetApp, grid::Drag, grid::Geo};
use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, accesskit::Role, pos2, vec2};
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use serde_json::json;

type Harness = egui_kittest::Harness<'static, SheetApp>;

fn harness(setup: impl FnOnce(&mut Session), language: Language, high_contrast: bool) -> Harness {
    let mut session = Session::new();
    session.new_workbook();
    setup(&mut session);
    let app = {
        let mut app = SheetApp::new(session, Default::default());
        app.ui.language = language;
        app.ui.high_contrast = high_contrast;
        app
    };
    let mut h = egui_kittest::Harness::builder().with_step_dt(1.0 / 60.0).with_size(vec2(1200.0, 800.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            app.logic(ui.ctx());
            app.ui(ui);
        },
        app,
    );
    h.run_steps(4);
    h
}

fn two_columns(s: &mut Session) {
    s.execute("range.setValues", json!({"range": "A2", "values": [["left", "right"]]})).unwrap();
    s.execute("selection.set", json!({"range": "A2:B2"})).unwrap();
}

fn one_cell(s: &mut Session) {
    s.execute("range.setValues", json!({"range": "A2", "values": [["copy me"]]})).unwrap();
    s.execute("selection.set", json!({"cell": "A2"})).unwrap();
}

fn lower_pair(s: &mut Session) {
    s.execute("range.setValues", json!({"range": "C5", "values": [["one", "two"]]})).unwrap();
    s.execute("selection.set", json!({"range": "C5:D6"})).unwrap();
}

fn below_one_frozen_row(s: &mut Session) {
    s.execute("view.freezePanes", json!({"cell": "A2"})).unwrap();
    s.execute("range.setValues", json!({"range": "A6", "values": [["above", "row"]]})).unwrap();
    s.execute("selection.set", json!({"range": "A6:B6"})).unwrap();
}

fn geo(h: &Harness) -> Geo {
    let app = h.state();
    let sh = app.session.active().unwrap().wb.active().unwrap();
    Geo::new(sh, app.grid.rect.unwrap(), app.view().scroll)
}

fn screen_range(h: &Harness, range: RangeRef) -> Rect {
    let sh = h.state().session.active().unwrap().wb.active().unwrap();
    let geo = geo(h);
    geo.mirror_rect(geo.range_rect(sh, range))
}

fn grid_rect(h: &Harness) -> Rect {
    geo(h).mirror_rect(geo(h).cells)
}

fn cell_center(h: &Harness, cell: &str) -> Pos2 {
    let sh = h.state().session.active().unwrap().wb.active().unwrap();
    let geo = geo(h);
    geo.screen_cell_rect(sh, CellRef::parse(cell).unwrap()).center()
}

/// A point on the top border of the current selection, in screen coordinates.
fn selection_border(h: &Harness) -> Pos2 {
    let range = h.state().session.active().unwrap().selection.current();
    let rect = screen_range(h, range);
    pos2(rect.left() + 10.0, rect.top() + 1.0)
}

fn press(h: &mut Harness, at: Pos2) {
    h.input_mut().events.extend([
        Event::PointerMoved(at),
        Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE },
    ]);
    h.step();
}

fn move_to(h: &mut Harness, from: Pos2, to: Pos2) {
    for i in 1..=10 {
        h.input_mut().events.push(Event::PointerMoved(from + (to - from) * (i as f32 / 10.0)));
        h.step();
    }
    h.run_steps(2);
}

fn release(h: &mut Harness, at: Pos2, modifiers: Modifiers) {
    h.input_mut().events.push(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: false, modifiers });
    h.run_steps(3);
}

fn hold(h: &mut Harness, modifiers: Modifiers) {
    h.input_mut().events.push(Event::ModifiersChanged(modifiers));
    h.run_steps(2);
}

fn escape(h: &mut Harness) {
    h.input_mut().events.extend([
        Event::Key { key: Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE },
        Event::Key { key: Key::Escape, physical_key: None, pressed: false, repeat: false, modifiers: Modifiers::NONE },
    ]);
    h.run_steps(2);
}

/// The gap between two non-overlapping rectangles, measured along the axis that separates them.
fn gap(a: Rect, b: Rect) -> f32 {
    (a.left() - b.right()).max(b.left() - a.right()).max(a.top() - b.bottom()).max(b.top() - a.bottom())
}

fn inside(inner: Rect, outer: Rect) -> bool {
    inner.left() >= outer.left() && inner.right() <= outer.right() && inner.top() >= outer.top() && inner.bottom() <= outer.bottom()
}

/// The hint's label node. A label's text also has a `TextRun` child with the same value, so the
/// query names the node's role instead of taking whichever copy comes first.
fn hint_rect(h: &Harness, text: &str) -> Option<Rect> {
    h.query_all_by_value(text).filter(|node| node.accesskit_node().role() == Role::Label).map(|node| node.rect()).next()
}

fn assert_near_the_target(h: &Harness, label: &str, target: RangeRef, pointer: Pos2) {
    let label_rect = hint_rect(h, label).unwrap_or_else(|| panic!("the {label:?} hint is not shown"));
    let target = screen_range(h, target);
    assert!(!label_rect.intersects(target), "the label must sit outside the target: {label_rect:?} against {target:?}");
    assert!(gap(label_rect, target) <= 12.0, "the label must sit next to the target: {label_rect:?} against {target:?}");
    assert!(inside(label_rect, grid_rect(h)), "the label stays inside the grid: {label_rect:?}");
    assert!(!label_rect.contains(pointer), "the label stays clear of the pointer");
    assert!(label_rect.height() <= 24.0, "the label is compact: {label_rect:?}");
}

#[test]
fn the_move_hint_names_the_range_the_drop_lands_in() {
    let mut h = harness(two_columns, Language::En, false);
    let start = selection_border(&h);
    let end = cell_center(&h, "G8");

    press(&mut h, start);
    move_to(&mut h, start, end);

    let Drag::Move { to: Some(to), .. } = &h.state().grid.drag else { panic!("the border drag is not in move state") };
    assert_eq!(to.a1(), "G8");
    assert_near_the_target(&h, "Move to G8:H8", RangeRef::parse("G8:H8").unwrap(), end);

    release(&mut h, end, Modifiers::NONE);

    assert_eq!(h.state().grid.drag, Drag::None);
    assert!(hint_rect(&h, "Move to G8:H8").is_none(), "the hint goes with the drag");
    let sh = h.state().session.active().unwrap().wb.active().unwrap();
    assert_eq!(sh.value(CellRef::parse("A2").unwrap()), Value::Empty);
    assert_eq!(sh.value(CellRef::parse("B2").unwrap()), Value::Empty);
    assert_eq!(sh.value(CellRef::parse("G8").unwrap()), Value::from("left"));
    assert_eq!(sh.value(CellRef::parse("H8").unwrap()), Value::from("right"));
}

#[test]
fn the_copy_hint_follows_the_command_modifier_and_a_single_cell_is_not_a_range() {
    let mut h = harness(one_cell, Language::En, false);
    let start = selection_border(&h);
    let end = cell_center(&h, "G8");

    press(&mut h, start);
    move_to(&mut h, start, end);
    assert_near_the_target(&h, "Move to G8", RangeRef::parse("G8").unwrap(), end);

    hold(&mut h, Modifiers::COMMAND);
    assert!(hint_rect(&h, "Move to G8").is_none(), "the held modifier changes the action");
    assert_near_the_target(&h, "Copy to G8", RangeRef::parse("G8").unwrap(), end);

    release(&mut h, end, Modifiers::COMMAND);
    hold(&mut h, Modifiers::NONE);

    let sh = h.state().session.active().unwrap().wb.active().unwrap();
    assert_eq!(sh.value(CellRef::parse("A2").unwrap()), Value::from("copy me"), "a copy leaves the source alone");
    assert_eq!(sh.value(CellRef::parse("G8").unwrap()), Value::from("copy me"));
    assert!(hint_rect(&h, "Copy to G8").is_none());
}

#[test]
fn escape_cancels_the_move_and_leaves_no_history_or_data_behind() {
    let mut h = harness(two_columns, Language::En, false);
    let start = selection_border(&h);
    let end = cell_center(&h, "G8");
    let undo_before = h.state().session.active().unwrap().undo.len();

    press(&mut h, start);
    move_to(&mut h, start, end);
    assert!(hint_rect(&h, "Move to G8:H8").is_some(), "the preview is up before Esc");

    escape(&mut h);
    assert_eq!(h.state().grid.drag, Drag::None, "Esc ends the drag");
    assert!(hint_rect(&h, "Move to G8:H8").is_none(), "the hint does not outlive the drag");

    release(&mut h, end, Modifiers::NONE);

    let d = h.state().session.active().unwrap();
    let sh = d.wb.active().unwrap();
    assert_eq!(sh.value(CellRef::parse("A2").unwrap()), Value::from("left"));
    assert_eq!(sh.value(CellRef::parse("B2").unwrap()), Value::from("right"));
    assert_eq!(sh.value(CellRef::parse("G8").unwrap()), Value::Empty);
    assert_eq!(sh.value(CellRef::parse("H8").unwrap()), Value::Empty);
    assert_eq!(d.undo.len(), undo_before, "a cancelled move records no undo step");
    assert!(h.state().session.clipboard.is_none(), "the move did not take the clipboard");
}

#[test]
fn the_hint_flips_below_at_the_top_edge_and_speaks_chinese_in_high_contrast() {
    let mut h = harness(lower_pair, Language::Zh, true);
    let start = selection_border(&h);
    let end = cell_center(&h, "A1");

    press(&mut h, start);
    move_to(&mut h, start, end);

    let target = RangeRef::parse("A1:B2").unwrap();
    let label_rect = hint_rect(&h, "移动到 A1:B2").expect("the Chinese hint is shown");
    let target_rect = screen_range(&h, target);
    assert!(label_rect.top() >= target_rect.bottom(), "no room above the first row: the label flips below");
    assert_near_the_target(&h, "移动到 A1:B2", target, end);
    assert!(inside(label_rect, grid_rect(&h)), "the high-contrast hint is still inside the grid");
}

#[test]
fn the_hint_stays_in_the_scrolling_pane_below_the_frozen_row() {
    let mut h = harness(below_one_frozen_row, Language::En, false);
    let start = selection_border(&h);
    let end = cell_center(&h, "D2");

    press(&mut h, start);
    move_to(&mut h, start, end);

    let target = RangeRef::parse("D2:E2").unwrap();
    let label_rect = hint_rect(&h, "Move to D2:E2").expect("the scrolling-pane hint is shown");
    let target_rect = screen_range(&h, target);
    let frozen_bottom = geo(&h).cells.top() + geo(&h).frozen_h;
    assert!(label_rect.top() >= target_rect.bottom(), "the frozen row above leaves the hint to flip below");
    assert_near_the_target(&h, "Move to D2:E2", target, end);
    assert!(label_rect.top() >= frozen_bottom, "the label stays in the scrolling pane");
}
