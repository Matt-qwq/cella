//! Pick From List is a list, so it takes the keys: Up/Down walk the values, Enter takes the row
//! with the cursor, Escape closes the dialog without changing the cell.

use cella_engine::Session;
use cella_ui_egui::SheetApp;
use egui::{Event, Key, Modifiers, vec2};
use serde_json::json;

type Harness = egui_kittest::Harness<'static, SheetApp>;

fn harness() -> Harness {
    let mut session = Session::new();
    session.new_workbook();
    session.execute("range.setValues", json!({"range": "A1", "values": [["North"], ["South"], ["East"]]})).unwrap();
    session.execute("selection.set", json!({"range": "A4"})).unwrap();
    let mut h = egui_kittest::Harness::builder().with_size(vec2(1200.0, 800.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            app.logic(ui.ctx());
            app.ui(ui);
        },
        SheetApp::new(session, Default::default()),
    );
    h.run_steps(4);
    h
}

fn key(h: &mut Harness, k: Key) {
    h.input_mut().events.push(Event::Key { key: k, physical_key: Some(k), pressed: true, repeat: false, modifiers: Modifiers::NONE });
    h.input_mut().events.push(Event::Key { key: k, physical_key: Some(k), pressed: false, repeat: false, modifiers: Modifiers::NONE });
    h.run_steps(2);
}

fn a4(h: &Harness) -> String {
    let d = h.state().session.active().unwrap();
    d.wb.active().unwrap().value(cella_engine::core::CellRef::parse("A4").unwrap()).display()
}

#[test]
fn the_arrows_and_enter_pick_a_value() {
    let mut h = harness();
    h.state_mut().open_dialog("pickList", json!({}));
    h.run_steps(3);
    assert_eq!(a4(&h), "", "opening the list changes nothing yet");

    // The values are sorted: East, North, South. The cursor starts on the first.
    key(&mut h, Key::ArrowDown);
    key(&mut h, Key::ArrowDown);
    key(&mut h, Key::Enter);
    assert_eq!(a4(&h), "South", "two rows down is the third value, and Enter takes it");
    assert!(h.state().dialog.is_none(), "and the dialog closes");
}

#[test]
fn up_stops_at_the_first_value() {
    let mut h = harness();
    h.state_mut().open_dialog("pickList", json!({}));
    h.run_steps(3);
    key(&mut h, Key::ArrowUp);
    key(&mut h, Key::Enter);
    assert_eq!(a4(&h), "East", "Up at the top stays on the first value");
}
