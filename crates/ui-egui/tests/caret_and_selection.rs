//! The caret and selection gestures a spreadsheet user has in their fingers (the feel round's F4):
//! Home / Ctrl+Home, Ctrl+Arrow to the edge of a block, Shift+Click, and double-click to edit.
use cella_engine::Session;
use cella_engine::core::CellRef;
use cella_ui_egui::{SheetApp, grid::Geo};
use egui::{Event, Key, Modifiers, PointerButton, Pos2, vec2};
use serde_json::json;

type Harness = egui_kittest::Harness<'static, SheetApp>;

const CTRL: Modifiers = Modifiers { alt: false, ctrl: true, shift: false, mac_cmd: false, command: true };
const SHIFT: Modifiers = Modifiers { alt: false, ctrl: false, shift: true, mac_cmd: false, command: false };
const ALT: Modifiers = Modifiers { alt: true, ctrl: false, shift: false, mac_cmd: false, command: false };

/// A1:C3 with numbers, and A5 alone: one contiguous block and a second one below it.
fn harness() -> Harness {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [[1, 2, 3], [4, 5, 6], [7, 8, 9]]})).unwrap();
    s.execute("range.setValues", json!({"range": "A5", "values": [[50]]})).unwrap();
    s.execute("selection.set", json!({"cell": "C1"})).unwrap();
    let mut h = egui_kittest::Harness::builder().with_step_dt(1.0 / 60.0).with_size(vec2(1200.0, 800.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            app.logic(ui.ctx());
            app.ui(ui);
        },
        SheetApp::new(s, Default::default()),
    );
    h.run_steps(4);
    h
}

fn key(h: &mut Harness, k: Key, m: Modifiers) {
    h.input_mut().events.push(Event::Key { key: k, physical_key: Some(k), pressed: true, repeat: false, modifiers: m });
    h.input_mut().events.push(Event::Key { key: k, physical_key: Some(k), pressed: false, repeat: false, modifiers: m });
    h.run_steps(2);
}

fn cell(h: &Harness, a1: &str) -> Pos2 {
    let app = h.state();
    let sheet = app.session.active().unwrap().wb.active().unwrap();
    let geo = Geo::new(sheet, app.grid.rect.unwrap(), app.view().scroll);
    geo.cell_rect(sheet, CellRef::parse(a1).unwrap()).center()
}

fn button(h: &mut Harness, pos: Pos2, pressed: bool) {
    h.input_mut().events.push(Event::PointerMoved(pos));
    h.input_mut().events.push(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    h.step();
}

/// egui tracks modifiers only through `ModifiersChanged`, not the modifiers a pointer event carries.
fn modifiers(h: &mut Harness, m: Modifiers) {
    h.input_mut().events.push(Event::ModifiersChanged(m));
    h.step();
}

fn active(h: &Harness) -> String {
    h.state().session.active().unwrap().selection.a1()
}

#[test]
fn home_goes_to_column_a_of_the_row_and_ctrl_home_to_the_corner() {
    let mut h = harness();
    key(&mut h, Key::Home, Modifiers::NONE);
    assert_eq!(active(&h), "A1", "Home from C1: column A of the row");
    h.state_mut().session.execute("selection.set", json!({"cell": "D5"})).unwrap();
    h.run_steps(2);
    key(&mut h, Key::Home, Modifiers::NONE);
    assert_eq!(active(&h), "A5", "Home keeps the row");
    key(&mut h, Key::Home, CTRL);
    assert_eq!(active(&h), "A1", "Ctrl+Home is the corner");
}

#[test]
fn ctrl_arrow_jumps_to_the_edge_of_the_block() {
    let mut h = harness();
    h.state_mut().session.execute("selection.set", json!({"cell": "A1"})).unwrap();
    h.run_steps(2);
    key(&mut h, Key::ArrowDown, CTRL);
    assert_eq!(active(&h), "A3", "Ctrl+Down from the top of a block lands on its last cell");
    key(&mut h, Key::ArrowDown, CTRL);
    assert_eq!(active(&h), "A5", "the next block below is one more Ctrl+Down away");
    key(&mut h, Key::ArrowUp, CTRL);
    assert_eq!(active(&h), "A3", "and Ctrl+Up comes back to the block above");
}

#[test]
fn shift_click_extends_the_selection_from_its_anchor() {
    let mut h = harness();
    let b2 = cell(&h, "B2");
    button(&mut h, b2, true);
    button(&mut h, b2, false);
    assert_eq!(active(&h), "B2");
    let d4 = cell(&h, "D4");
    modifiers(&mut h, SHIFT);
    button(&mut h, d4, true);
    button(&mut h, d4, false);
    modifiers(&mut h, Modifiers::NONE);
    assert_eq!(active(&h), "B2:D4", "Shift+Click extends from the anchor");
    assert_eq!(h.state().session.active().unwrap().selection.anchor, CellRef::parse("B2").unwrap());
}

#[test]
fn a_double_click_on_a_cell_starts_editing_it() {
    let mut h = harness();
    let b2 = cell(&h, "B2");
    button(&mut h, b2, true);
    button(&mut h, b2, false);
    h.step(); // an idle frame between the clicks, as a real double click has
    button(&mut h, b2, true);
    button(&mut h, b2, false);
    h.run_steps(2);
    assert!(h.state().editor.is_some(), "a double click opens the cell editor");
    assert_eq!(h.state().editor.as_ref().map(|e| e.text.as_str()), Some("5"));
}

#[test]
fn alt_enter_breaks_the_line_inside_the_cell() {
    let mut h = harness();
    h.state_mut().begin_edit(Some(String::new()), false);
    h.run_steps(2);
    h.input_mut().events.push(Event::Text("a".into()));
    h.run_steps(2);
    key(&mut h, Key::Enter, ALT);
    h.input_mut().events.push(Event::Text("b".into()));
    h.run_steps(2);
    assert_eq!(h.state().editor.as_ref().map(|e| e.text.as_str()), Some("a\nb"));
}
