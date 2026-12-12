//! A tabbed dialog's strip is reachable without the pointer: Ctrl+Tab and Ctrl+Shift+Tab cycle the
//! tabs, and Left/Right move along the strip once a tab has focus.

use cella_engine::Session;
use cella_ui_egui::SheetApp;
use egui::{Event, Key, Modifiers, vec2};
use serde_json::json;

type Harness = egui_kittest::Harness<'static, SheetApp>;

fn harness() -> Harness {
    let mut session = Session::new();
    session.new_workbook();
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

fn key(h: &mut Harness, k: Key, m: Modifiers) {
    h.input_mut().events.push(Event::Key { key: k, physical_key: Some(k), pressed: true, repeat: false, modifiers: m });
    h.input_mut().events.push(Event::Key { key: k, physical_key: Some(k), pressed: false, repeat: false, modifiers: m });
    h.run_steps(2);
}

fn tab(h: &Harness) -> String {
    h.state().dialog.as_ref().map(|d| d.tab.clone()).unwrap_or_default()
}

#[test]
fn ctrl_tab_cycles_the_tabs_of_a_dialog() {
    let mut h = harness();
    h.state_mut().open_dialog("formatCells", json!({}));
    h.run_steps(3);
    assert_eq!(tab(&h), "Number", "it opens on the first tab");

    key(&mut h, Key::Tab, Modifiers::CTRL);
    assert_eq!(tab(&h), "Alignment", "Ctrl+Tab goes to the next tab");

    key(&mut h, Key::Tab, Modifiers::CTRL | Modifiers::SHIFT);
    assert_eq!(tab(&h), "Number", "Ctrl+Shift+Tab comes back");

    // The last tab wraps round to the first.
    for _ in 0..5 {
        key(&mut h, Key::Tab, Modifiers::CTRL);
    }
    assert_eq!(tab(&h), "Protection", "six tabs: five steps from the first is the last");
    key(&mut h, Key::Tab, Modifiers::CTRL);
    assert_eq!(tab(&h), "Number", "and one more wraps to the first");
}
