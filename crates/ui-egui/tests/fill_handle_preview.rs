//! The fill handle says where the new values will go and which fill command the release will
//! send, without scanning the source or predicting its sequence.
//!
//! The hint names only the cells added beyond the source, follows the live Ctrl/Cmd modifier,
//! stays inside the pane that shows it, hides itself when there is no safe place, and cancels
//! without a write when the pointer leaves the grid. The release and the hint share the same
//! command mode; the engine still owns the value series and protection failure.

use cella_engine::Session;
use cella_engine::core::{CellRef, RangeRef, Value};
use cella_ui_egui::i18n::Language;
use cella_ui_egui::{SheetApp, grid::Geo};
use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, accesskit::Role, pos2, vec2};
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use serde_json::json;

type Harness = egui_kittest::Harness<'static, SheetApp>;

fn harness(setup: impl FnOnce(&mut Session), language: Language) -> Harness {
    harness_at(vec2(1200.0, 800.0), setup, language)
}

fn harness_at(size: egui::Vec2, setup: impl FnOnce(&mut Session), language: Language) -> Harness {
    let mut session = Session::new();
    session.new_workbook();
    setup(&mut session);
    let app = {
        let mut app = SheetApp::new(session, Default::default());
        app.ui.language = language;
        app
    };
    let mut h = egui_kittest::Harness::builder().with_step_dt(1.0 / 60.0).with_size(size).build_ui_state(
        |ui, app: &mut SheetApp| {
            app.logic(ui.ctx());
            app.ui(ui);
        },
        app,
    );
    h.run_steps(4);
    h
}

fn values_block(s: &mut Session) {
    s.execute(
        "range.setValues",
        json!({
            "range": "A1",
            "values": [
                [1, 2, 3, 4, 5],
                [6, 7, 8, 9, 10],
                [11, 12, 13, 14, 15],
                [16, 17, 18, 19, 20],
                [21, 22, 23, 24, 25]
            ]
        }),
    )
    .unwrap();
}

fn one_two(s: &mut Session) {
    s.execute("range.setValues", json!({"range": "B1", "values": [[1], [2]]})).unwrap();
    s.execute("selection.set", json!({"range": "B1:B2"})).unwrap();
}

fn single_number(s: &mut Session) {
    s.execute("cell.set", json!({"cell": "B1", "input": "5"})).unwrap();
    s.execute("selection.set", json!({"cell": "B1"})).unwrap();
}

fn overwritten(s: &mut Session) {
    s.execute("range.setValues", json!({"range": "B1", "values": [[1], [2], [9], [10]]})).unwrap();
    s.execute("home.bold", json!({"range": "B3", "on": true})).unwrap();
    s.execute("selection.set", json!({"range": "B1:B2"})).unwrap();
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
    let geo = geo(h);
    geo.mirror_rect(geo.cells)
}

fn corner_at(h: &Harness, cell: CellRef) -> Pos2 {
    let app = h.state();
    let sh = app.session.active().unwrap().wb.active().unwrap();
    let geo = Geo::new(sh, app.grid.rect.unwrap(), app.view().scroll);
    geo.cell_rect(sh, cell).right_bottom() - vec2(1.0, 1.0)
}

fn corner(h: &Harness, cell: &str) -> Pos2 {
    corner_at(h, CellRef::parse(cell).unwrap())
}

fn center_at(h: &Harness, cell: CellRef) -> Pos2 {
    let app = h.state();
    let sh = app.session.active().unwrap().wb.active().unwrap();
    let geo = Geo::new(sh, app.grid.rect.unwrap(), app.view().scroll);
    geo.cell_rect(sh, cell).center()
}

fn center(h: &Harness, cell: &str) -> Pos2 {
    center_at(h, CellRef::parse(cell).unwrap())
}

fn press(h: &mut Harness, pos: Pos2, button: PointerButton) {
    h.input_mut().events.extend([Event::PointerMoved(pos), Event::PointerButton { pos, button, pressed: true, modifiers: Modifiers::NONE }]);
    h.step();
}

fn move_to(h: &mut Harness, from: Pos2, to: Pos2) {
    for i in 1..=10 {
        h.input_mut().events.push(Event::PointerMoved(from + (to - from) * (i as f32 / 10.0)));
        h.step();
    }
    h.run_steps(2);
}

fn release(h: &mut Harness, pos: Pos2, button: PointerButton, modifiers: Modifiers) {
    h.input_mut().events.push(Event::PointerButton { pos, button, pressed: false, modifiers });
    h.run_steps(3);
}

/// Moves the pointer and releases the button in the same frame: the target must follow that
/// position, not the last frame that reported a drag.
fn release_after_move(h: &mut Harness, pos: Pos2, button: PointerButton) {
    h.input_mut().events.extend([Event::PointerMoved(pos), Event::PointerButton { pos, button, pressed: false, modifiers: Modifiers::NONE }]);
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

fn hint_rects(h: &Harness, text: &str) -> Vec<Rect> {
    h.query_all_by_value(text).filter(|node| node.accesskit_node().role() == Role::Label).map(|node| node.rect()).collect()
}

fn hint_rect(h: &Harness, text: &str) -> Option<Rect> {
    hint_rects(h, text).into_iter().next()
}

fn gap(a: Rect, b: Rect) -> f32 {
    (a.left() - b.right()).max(b.left() - a.right()).max(a.top() - b.bottom()).max(b.top() - a.bottom())
}

fn inside(inner: Rect, outer: Rect) -> bool {
    inner.left() >= outer.left() && inner.right() <= outer.right() && inner.top() >= outer.top() && inner.bottom() <= outer.bottom()
}

fn assert_hint(h: &Harness, label: &str, write: RangeRef, source: Option<RangeRef>, pointer: Pos2) {
    let rects = hint_rects(h, label);
    assert_eq!(rects.len(), 1, "the fill hint is shown once: {label}");
    let rect = rects[0];
    let write_rect = screen_range(h, write);
    let affected = source.map_or(write_rect, |src| screen_range(h, src).union(write_rect));
    assert!(!rect.intersects(write_rect), "the hint must not cover cells it will write: {label}, {rect:?} against {write_rect:?}");
    if let Some(src) = source {
        assert!(!rect.intersects(screen_range(h, src)), "the hint must not cover the source either: {label}");
    }
    assert!(!rect.intersects(affected), "the hint must sit outside the whole fill target: {label}");
    assert!(gap(rect, affected) <= 12.0, "the hint sits next to the fill target: {label}, {rect:?} against {affected:?}");
    assert!(inside(rect, grid_rect(h)), "the hint stays inside the grid: {label}");
    assert!(!rect.contains(pointer), "the hint stays clear of the pointer");
    assert!(rect.height() <= 24.0, "the hint is compact: {rect:?}");
}

fn value(h: &Harness, cell: &str) -> Value {
    h.state().session.active().unwrap().wb.active().unwrap().value(CellRef::parse(cell).unwrap())
}

fn values(h: &Harness, cells: &[&str]) -> Vec<Value> {
    cells.iter().map(|cell| value(h, cell)).collect()
}

fn bold(h: &Harness, cell: &str) -> bool {
    let d = h.state().session.active().unwrap();
    let sh = d.wb.active().unwrap();
    d.wb.styles.get(sh.style_id(CellRef::parse(cell).unwrap())).font.bold
}

fn selection(h: &Harness) -> String {
    h.state().session.active().unwrap().selection.a1()
}

fn fills(h: &Harness) -> usize {
    h.state().session.journal.iter().filter(|(id, _)| id == "edit.autoFill").count()
}

fn undo_len(h: &Harness) -> usize {
    h.state().session.active().unwrap().undo.len()
}

fn outside_below(h: &Harness) -> Pos2 {
    let g = geo(h);
    pos2(g.cells.center().x, g.cells.bottom() + 8.0)
}

fn answer_summary(h: &Harness) -> String {
    h.state()
        .session
        .journal
        .iter()
        .filter(|(id, _)| id == "edit.autoFill")
        .filter_map(|(_, p)| p.get("mode").and_then(|v| v.as_str()))
        .collect::<Vec<_>>()
        .join(",")
}

#[test]
fn left_drag_hints_only_the_new_written_range_in_all_four_directions() {
    // (direction, source, handle, pointer destination, cells that will be written)
    let cases = [
        ("down", "B1:C2", "C2", "C4", "B3:C4"),
        ("up", "B4:C5", "C5", "C2", "B2:C3"),
        ("right", "B1:C2", "C2", "E2", "D1:E2"),
        ("left", "D1:E2", "E2", "B2", "B1:C2"),
    ];
    for (direction, source, handle, destination, written) in cases {
        let mut h = harness(
            |s| {
                values_block(s);
                s.execute("selection.set", json!({"range": source})).unwrap();
            },
            Language::Zh,
        );
        let (start, end) = (corner(&h, handle), center(&h, destination));
        press(&mut h, start, PointerButton::Primary);
        move_to(&mut h, start, end);

        let label = format!("自动填充 {written}");
        assert_hint(&h, &label, RangeRef::parse(written).unwrap(), Some(RangeRef::parse(source).unwrap()), end);
        assert!(hint_rect(&h, &format!("自动填充 {source}")).is_none(), "{direction}: the hint names the written cells, not the source");

        release(&mut h, end, PointerButton::Primary, Modifiers::NONE);
        assert!(hint_rects(&h, &label).is_empty(), "{direction}: the hint goes on release");
        assert_eq!(fills(&h), 1, "{direction}: one edit.autoFill");
    }
}

#[test]
fn single_cell_write_uses_the_short_address() {
    let mut h = harness(one_two, Language::Zh);
    let (start, end) = (corner(&h, "B2"), center(&h, "B3"));
    press(&mut h, start, PointerButton::Primary);
    move_to(&mut h, start, end);

    assert_hint(&h, "自动填充 B3", RangeRef::parse("B3").unwrap(), Some(RangeRef::parse("B1:B2").unwrap()), end);
    assert!(hint_rect(&h, "自动填充 B3:B3").is_none(), "a single cell is not written as a range");
}

#[test]
fn modifier_switches_the_alternate_label_live_and_release_uses_it() {
    let mut h = harness(one_two, Language::Zh);
    let (start, end) = (corner(&h, "B2"), center(&h, "B6"));
    press(&mut h, start, PointerButton::Primary);
    move_to(&mut h, start, end);

    let write = RangeRef::parse("B3:B6").unwrap();
    let source = Some(RangeRef::parse("B1:B2").unwrap());
    assert_hint(&h, "自动填充 B3:B6", write, source, end);

    hold(&mut h, Modifiers::COMMAND);
    assert_hint(&h, "切换填充方式 B3:B6", write, source, end);
    assert!(hint_rect(&h, "自动填充 B3:B6").is_none(), "the default wording gives way to the modifier wording");

    hold(&mut h, Modifiers::NONE);
    assert_hint(&h, "自动填充 B3:B6", write, source, end);
    assert!(hint_rect(&h, "切换填充方式 B3:B6").is_none(), "releasing the modifier restores the default wording");

    hold(&mut h, Modifiers::COMMAND);
    release(&mut h, end, PointerButton::Primary, Modifiers::COMMAND);

    assert!(hint_rects(&h, "切换填充方式 B3:B6").is_empty(), "the hint goes on release");
    assert_eq!(fills(&h), 1);
    assert_eq!(answer_summary(&h), "alternate");
    assert_eq!(values(&h, &["B3", "B4", "B5", "B6"]), vec![Value::Number(1.0), Value::Number(2.0), Value::Number(1.0), Value::Number(2.0)]);
    assert_eq!(selection(&h), "B1:B6");
}

#[test]
fn mode_label_names_the_command_not_the_detected_pattern() {
    // One number copies under the default mode and counts up under Ctrl/Cmd; the label must
    // name the mode the command receives rather than guess what the values will do.
    let cases = [(Modifiers::NONE, "自动填充 B2:B4", [5.0, 5.0, 5.0]), (Modifiers::COMMAND, "切换填充方式 B2:B4", [6.0, 7.0, 8.0])];
    for (modifiers, label, expected) in cases {
        let mut h = harness(single_number, Language::Zh);
        let (start, end) = (corner(&h, "B1"), center(&h, "B4"));
        press(&mut h, start, PointerButton::Primary);
        move_to(&mut h, start, end);
        if modifiers != Modifiers::NONE {
            hold(&mut h, modifiers);
        }
        assert_hint(&h, label, RangeRef::parse("B2:B4").unwrap(), Some(RangeRef::parse("B1").unwrap()), end);

        release(&mut h, end, PointerButton::Primary, modifiers);
        let expected = expected.map(Value::Number).to_vec();
        assert_eq!(values(&h, &["B2", "B3", "B4"]), expected, "{label}");
    }
}

#[test]
fn escape_cancels_before_release_and_leaves_no_history() {
    let mut h = harness(one_two, Language::Zh);
    let undo = undo_len(&h);
    let (start, end) = (corner(&h, "B2"), center(&h, "B6"));
    press(&mut h, start, PointerButton::Primary);
    move_to(&mut h, start, end);
    assert!(hint_rect(&h, "自动填充 B3:B6").is_some(), "the drag preview is up before Esc");

    escape(&mut h);
    assert!(hint_rects(&h, "自动填充 B3:B6").is_empty(), "Esc drops the hint");
    release(&mut h, end, PointerButton::Primary, Modifiers::NONE);

    assert_eq!(fills(&h), 0);
    assert_eq!(values(&h, &["B3", "B6"]), vec![Value::Empty, Value::Empty]);
    assert_eq!(undo_len(&h), undo, "a cancelled fill records no undo step");
    assert!(h.state().grid.fill_menu.is_none());
}

#[test]
fn moving_outside_then_releasing_cancels_without_writing() {
    let mut h = harness(one_two, Language::Zh);
    let undo = undo_len(&h);
    let (start, end) = (corner(&h, "B2"), center(&h, "B6"));
    press(&mut h, start, PointerButton::Primary);
    move_to(&mut h, start, end);
    assert!(hint_rect(&h, "自动填充 B3:B6").is_some());

    let outside = outside_below(&h);
    h.input_mut().events.push(Event::PointerMoved(outside));
    h.run_steps(2);
    release(&mut h, outside, PointerButton::Primary, Modifiers::NONE);

    assert_eq!(fills(&h), 0);
    assert_eq!(values(&h, &["B3", "B6"]), vec![Value::Empty, Value::Empty]);
    assert_eq!(undo_len(&h), undo, "releasing outside the grid records no undo step");
    assert!(h.state().grid.fill_menu.is_none());
    assert!(h.query_all_by_label_contains("自动填充").next().is_none(), "no hint survives the cancel");
}

#[test]
fn releasing_on_a_sudden_move_outside_the_grid_cancels_without_writing() {
    let mut h = harness(one_two, Language::Zh);
    let undo = undo_len(&h);
    let (start, end) = (corner(&h, "B2"), center(&h, "B6"));
    press(&mut h, start, PointerButton::Primary);
    move_to(&mut h, start, end);
    assert!(hint_rect(&h, "自动填充 B3:B6").is_some(), "the last drag frame targets B3:B6");

    let outside = outside_below(&h);
    h.input_mut().events.extend([
        Event::PointerMoved(outside),
        Event::PointerButton { pos: outside, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE },
    ]);
    h.run_steps(3);

    assert_eq!(fills(&h), 0, "the stale target from the previous frame must not fill");
    assert_eq!(values(&h, &["B3", "B6"]), vec![Value::Empty, Value::Empty]);
    assert_eq!(undo_len(&h), undo);
    assert!(h.state().grid.fill_menu.is_none());
}

#[test]
fn a_left_fill_uses_the_cell_first_seen_on_the_release_frame() {
    let mut h = harness(one_two, Language::Zh);
    let (start, end) = (corner(&h, "B2"), center(&h, "B6"));
    press(&mut h, start, PointerButton::Primary);
    move_to(&mut h, start, end);
    assert!(hint_rect(&h, "自动填充 B3:B6").is_some(), "the last drag frame targets B3:B6");

    let late = center(&h, "B8");
    release_after_move(&mut h, late, PointerButton::Primary);

    assert_eq!(fills(&h), 1);
    assert_eq!(
        values(&h, &["B3", "B4", "B5", "B6", "B7", "B8"]),
        vec![Value::Number(3.0), Value::Number(4.0), Value::Number(5.0), Value::Number(6.0), Value::Number(7.0), Value::Number(8.0)],
        "the release cell B8 is the target, not the last dragged frame's B6"
    );
    assert_eq!(selection(&h), "B1:B8");
    assert!(h.query_all_by_label_contains("自动填充").next().is_none());
}

#[test]
fn a_left_fill_released_back_inside_the_source_cancels_after_an_earlier_extent() {
    let mut h = harness(one_two, Language::Zh);
    let undo = undo_len(&h);
    let (start, end) = (corner(&h, "B2"), center(&h, "B6"));
    press(&mut h, start, PointerButton::Primary);
    move_to(&mut h, start, end);
    assert!(hint_rect(&h, "自动填充 B3:B6").is_some(), "the last drag frame targets B3:B6");

    let back = center(&h, "B1");
    release_after_move(&mut h, back, PointerButton::Primary);

    assert_eq!(fills(&h), 0, "a release back inside the source writes nothing");
    assert_eq!(values(&h, &["B3", "B6"]), vec![Value::Empty, Value::Empty]);
    assert_eq!(undo_len(&h), undo);
    assert!(h.state().grid.fill_menu.is_none());
    assert!(h.query_all_by_label_contains("自动填充").next().is_none());
}

#[test]
fn a_right_fill_uses_the_cell_first_seen_on_the_release_frame() {
    let mut h = harness(one_two, Language::Zh);
    let undo = undo_len(&h);
    let (start, end) = (corner(&h, "B2"), center(&h, "B6"));
    press(&mut h, start, PointerButton::Secondary);
    move_to(&mut h, start, end);
    assert!(hint_rect(&h, "松开选择填充方式 B3:B6").is_some(), "the last drag frame targets B3:B6");

    let late = center(&h, "B8");
    release_after_move(&mut h, late, PointerButton::Secondary);

    assert_eq!(fills(&h), 0, "the menu still opens without writing");
    assert_eq!(values(&h, &["B3", "B6"]), vec![Value::Empty, Value::Empty]);
    assert_eq!(
        h.state().grid.fill_menu.map(|(src, target, _)| (src, target)),
        Some((RangeRef::parse("B1:B2").unwrap(), RangeRef::parse("B1:B8").unwrap())),
        "the menu carries the release cell B8, not the last dragged frame's B6"
    );
    assert_eq!(undo_len(&h), undo, "opening the menu adds no undo step");
}

#[test]
fn a_right_fill_released_back_inside_the_source_opens_no_menu() {
    let mut h = harness(one_two, Language::Zh);
    let undo = undo_len(&h);
    let (start, end) = (corner(&h, "B2"), center(&h, "B6"));
    press(&mut h, start, PointerButton::Secondary);
    move_to(&mut h, start, end);
    assert!(hint_rect(&h, "松开选择填充方式 B3:B6").is_some(), "the last drag frame targets B3:B6");

    let back = center(&h, "B1");
    release_after_move(&mut h, back, PointerButton::Secondary);

    assert_eq!(fills(&h), 0);
    assert_eq!(values(&h, &["B3", "B6"]), vec![Value::Empty, Value::Empty]);
    assert!(h.state().grid.fill_menu.is_none(), "a release back inside the source opens no menu");
    assert_eq!(undo_len(&h), undo);
    assert!(h.query_all_by_label_contains("松开选择填充方式").next().is_none());
}

#[test]
fn a_right_drag_released_outside_opens_no_menu_and_writes_nothing() {
    let mut h = harness(one_two, Language::Zh);
    let undo = undo_len(&h);
    let (start, end) = (corner(&h, "B2"), center(&h, "B6"));
    press(&mut h, start, PointerButton::Secondary);
    move_to(&mut h, start, end);
    assert!(hint_rect(&h, "松开选择填充方式 B3:B6").is_some(), "the right-drag hint is up before leaving");

    let outside = outside_below(&h);
    h.input_mut().events.extend([
        Event::PointerMoved(outside),
        Event::PointerButton { pos: outside, button: PointerButton::Secondary, pressed: false, modifiers: Modifiers::NONE },
    ]);
    h.run_steps(3);

    assert_eq!(fills(&h), 0);
    assert_eq!(values(&h, &["B3", "B6"]), vec![Value::Empty, Value::Empty]);
    assert_eq!(undo_len(&h), undo);
    assert!(h.state().grid.fill_menu.is_none(), "a release outside must not open the fill menu");
    assert!(h.query_all_by_label_contains("松开选择填充方式").next().is_none(), "no hint survives the cancel");
}

#[test]
fn a_release_near_an_edge_inside_the_grid_still_fills() {
    let mut h = harness(one_two, Language::Zh);
    let undo = undo_len(&h);
    let scrolled = h.state().view().scroll.y;
    let (start, inside) = {
        let g = geo(&h);
        (corner(&h, "B2"), pos2(g.cells.right() - 2.0, g.cells.bottom() - 2.0))
    };
    press(&mut h, start, PointerButton::Primary);
    move_to(&mut h, start, inside);

    assert!(h.state().view().scroll.y > scrolled, "the in-grid near-edge drag still auto-scrolls");
    release(&mut h, inside, PointerButton::Primary, Modifiers::NONE);

    assert_eq!(fills(&h), 1, "a release inside the grid still fills");
    assert_eq!(undo_len(&h), undo + 1, "the fill is one undo step");
    assert!(h.state().grid.fill_menu.is_none());
    assert!(h.query_all_by_label_contains("自动填充").next().is_none());
}

#[test]
fn one_undo_restores_the_overwritten_cells_and_selection() {
    let mut h = harness(overwritten, Language::Zh);
    let undo = undo_len(&h);
    let (start, end) = (corner(&h, "B2"), center(&h, "B4"));
    press(&mut h, start, PointerButton::Primary);
    move_to(&mut h, start, end);
    release(&mut h, end, PointerButton::Primary, Modifiers::NONE);

    assert_eq!(values(&h, &["B3", "B4"]), vec![Value::Number(3.0), Value::Number(4.0)]);
    assert!(!bold(&h, "B3"), "the fill took the source style");
    assert_eq!(undo_len(&h), undo + 1, "one fill is one undo step");

    h.state_mut().run("edit.undo", json!({})).unwrap();
    assert_eq!(values(&h, &["B3", "B4"]), vec![Value::Number(9.0), Value::Number(10.0)], "undo restores the overwritten values");
    assert!(bold(&h, "B3"), "undo restores the overwritten style");
    assert!(!bold(&h, "B4"));
    assert_eq!(selection(&h), "B1:B2", "undo restores the selection before the fill");
    assert_eq!(undo_len(&h), undo);

    h.state_mut().run("edit.redo", json!({})).unwrap();
    assert_eq!(values(&h, &["B3", "B4"]), vec![Value::Number(3.0), Value::Number(4.0)]);
    assert!(!bold(&h, "B3"), "redo restores the filled style");
}

#[test]
fn right_drag_hints_the_written_range_and_a_menu_choice_is_one_undo() {
    let mut h = harness(one_two, Language::Zh);
    let undo = undo_len(&h);
    let (start, end) = (corner(&h, "B2"), center(&h, "B6"));
    press(&mut h, start, PointerButton::Secondary);
    move_to(&mut h, start, end);

    assert_hint(&h, "松开选择填充方式 B3:B6", RangeRef::parse("B3:B6").unwrap(), Some(RangeRef::parse("B1:B2").unwrap()), end);
    assert_eq!(fills(&h), 0, "a right drag writes nothing before the menu");
    assert!(h.state().grid.fill_menu.is_none(), "the menu opens on release");
    assert_eq!(values(&h, &["B3", "B6"]), vec![Value::Empty, Value::Empty]);

    release(&mut h, end, PointerButton::Secondary, Modifiers::NONE);
    assert!(hint_rects(&h, "松开选择填充方式 B3:B6").is_empty(), "the hint goes when the menu opens");
    assert!(h.state().grid.fill_menu.is_some());
    assert_eq!(fills(&h), 0, "opening the menu writes nothing");

    h.get_by_label("复制单元格").click();
    h.run_steps(3);
    assert_eq!(values(&h, &["B3", "B4", "B5", "B6"]), vec![Value::Number(1.0), Value::Number(2.0), Value::Number(1.0), Value::Number(2.0)]);
    assert_eq!(undo_len(&h), undo + 1, "the chosen mode is one undo step");
    assert_eq!(fills(&h), 1);

    h.state_mut().run("edit.undo", json!({})).unwrap();
    assert_eq!(values(&h, &["B3", "B6"]), vec![Value::Empty, Value::Empty]);
    assert_eq!(selection(&h), "B1:B2");
    assert_eq!(undo_len(&h), undo);
}

#[test]
fn frozen_panes_keep_the_fill_hint_inside_the_scrolling_pane() {
    let mut h = harness(
        |s| {
            values_block(s);
            s.execute("view.freezePanes", json!({"cell": "A4"})).unwrap();
            s.execute("selection.set", json!({"range": "A6:B6"})).unwrap();
        },
        Language::Zh,
    );
    let frozen_bottom = geo(&h).cells.top() + geo(&h).frozen_h;
    let (start, end) = (corner(&h, "B6"), center(&h, "A2"));
    press(&mut h, start, PointerButton::Primary);
    move_to(&mut h, start, end);

    let label = "自动填充 A2:B5";
    assert_hint(&h, label, RangeRef::parse("A2:B5").unwrap(), Some(RangeRef::parse("A6:B6").unwrap()), end);
    let label_rect = hint_rect(&h, label).expect("the fill hint is shown");
    assert!(label_rect.top() >= frozen_bottom, "the hint stays below the frozen rows: {label_rect:?} against {frozen_bottom}");
}

#[test]
fn the_hint_hides_when_the_write_range_leaves_no_safe_space() {
    let mut h = harness_at(vec2(640.0, 420.0), |_| {}, Language::Zh);
    let sh = h.state().session.active().unwrap().wb.active().unwrap();
    let g = geo(&h);
    let mut last_col = g.col_at(sh, g.cells.right() - 1.0);
    while last_col > 0 && g.x(sh, last_col + 1) > g.cells.right() + 0.5 {
        last_col -= 1;
    }
    let mut last_row = g.row_at(sh, g.cells.bottom() - 1.0);
    while last_row > 2 && g.cell_rect(sh, CellRef::new(last_row, 0)).center().y > g.cells.bottom() - 1.0 {
        last_row -= 1;
    }

    let source = RangeRef::new(CellRef::new(0, 0), CellRef::new(1, last_col));
    let source_text = source.a1();
    let source = RangeRef::parse(&source_text).unwrap();
    h.state_mut().session.execute("selection.set", json!({"range": source_text})).unwrap();
    h.run_steps(2);

    let start = corner_at(&h, CellRef::new(1, last_col));
    let mid = center_at(&h, CellRef::new(2, last_col));
    press(&mut h, start, PointerButton::Primary);
    move_to(&mut h, start, mid);
    let small = RangeRef::new(CellRef::new(2, 0), CellRef::new(2, last_col));
    let small_label = format!("自动填充 {}", small.a1());
    assert_hint(&h, &small_label, small, Some(source), mid);

    let far = center_at(&h, CellRef::new(last_row, last_col));
    move_to(&mut h, mid, far);
    let full = RangeRef::new(CellRef::new(2, 0), CellRef::new(last_row, last_col));
    assert!(hint_rect(&h, &format!("自动填充 {}", full.a1())).is_none(), "no safe place: the hint is hidden");
    assert!(h.query_all_by_label_contains("自动填充").next().is_none(), "the hint does not fall back to covering cells");
}

#[test]
fn a_protected_sheet_keeps_the_preview_and_reports_the_existing_cancel_error() {
    let mut h = harness(
        |s| {
            one_two(s);
            s.execute("review.protectSheet", json!({})).unwrap();
        },
        Language::Zh,
    );
    let undo = undo_len(&h);
    let (start, end) = (corner(&h, "B2"), center(&h, "B6"));
    press(&mut h, start, PointerButton::Primary);
    move_to(&mut h, start, end);
    assert_hint(&h, "自动填充 B3:B6", RangeRef::parse("B3:B6").unwrap(), Some(RangeRef::parse("B1:B2").unwrap()), end);

    release(&mut h, end, PointerButton::Primary, Modifiers::NONE);
    assert_eq!(fills(&h), 0, "the protected sheet refuses the fill");
    assert_eq!(values(&h, &["B3", "B6"]), vec![Value::Empty, Value::Empty]);
    assert_eq!(undo_len(&h), undo, "a refused fill records no undo step");
    assert_eq!(selection(&h), "B1:B2");
    assert!(
        h.state().message.as_ref().is_some_and(|(_, message)| message.contains("protected") || message.contains("受保护")),
        "the refusal is not silent; it uses the existing message: {:?}",
        h.state().message
    );
}

#[test]
fn english_labels_name_the_write_range_and_the_alternate_mode() {
    let mut h = harness(one_two, Language::En);
    let (start, end) = (corner(&h, "B2"), center(&h, "B6"));
    press(&mut h, start, PointerButton::Primary);
    move_to(&mut h, start, end);
    let write = RangeRef::parse("B3:B6").unwrap();
    let source = Some(RangeRef::parse("B1:B2").unwrap());
    assert_hint(&h, "AutoFill B3:B6", write, source, end);

    hold(&mut h, Modifiers::COMMAND);
    assert_hint(&h, "Alternate fill B3:B6", write, source, end);
    release(&mut h, end, PointerButton::Primary, Modifiers::COMMAND);
    assert_eq!(answer_summary(&h), "alternate");

    let mut h = harness(one_two, Language::En);
    let (start, end) = (corner(&h, "B2"), center(&h, "B6"));
    press(&mut h, start, PointerButton::Secondary);
    move_to(&mut h, start, end);
    assert_hint(&h, "Release to choose fill mode B3:B6", write, source, end);
}
