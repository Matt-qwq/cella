//! Two WPS/Excel habits: F4 repeats the last edit on the current selection, and a double-click on
//! the fill handle fills down to the extent of the adjacent data.

use cella_engine::Session;
use cella_engine::core::CellRef;
use cella_ui_egui::SheetApp;
use egui::{Event, Modifiers};
use serde_json::json;

type Harness = egui_kittest::Harness<'static, SheetApp>;

fn harness() -> Harness {
    let mut session = Session::new();
    session.new_workbook();
    for (cell, v) in [("A1", "a"), ("A2", "b"), ("C1", "x")] {
        session.execute("range.setValues", json!({"range": cell, "values": [[v]]})).unwrap();
    }
    let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(900.0, 700.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            app.logic(ui.ctx());
            app.ui(ui);
        },
        SheetApp::new(session, Default::default()),
    );
    h.run_steps(4);
    h
}

fn key(h: &mut Harness, k: egui::Key, mods: Modifiers) {
    h.input_mut().events.push(Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: mods });
    h.run_steps(2);
    h.input_mut().events.push(Event::Key { key: k, physical_key: None, pressed: false, repeat: false, modifiers: mods });
    h.run_steps(2);
}

fn input_at(h: &Harness, a1: &str) -> String {
    let d = h.state().session.active().unwrap();
    let sh = d.wb.active().unwrap();
    sh.cell(CellRef::parse(a1).unwrap()).map(|c| c.input_text_at(CellRef::parse(a1).unwrap())).unwrap_or_default()
}

#[test]
fn f4_repeats_the_last_format_on_the_current_selection() {
    let mut h = harness();
    h.state_mut().run("selection.set", json!({"cell": "A1"})).unwrap();
    h.state_mut().run("home.bold", json!({"range": "A1"})).unwrap();
    h.state_mut().run("selection.set", json!({"cell": "C1"})).unwrap();
    let _ = input_at(&h, "C1");
    key(&mut h, egui::Key::F4, Modifiers::NONE);
    let d = h.state().session.active().unwrap();
    let sh = d.wb.active().unwrap();
    let c = CellRef::parse("C1").unwrap();
    assert!(d.wb.styles.get(sh.style_id(c)).font.bold, "F4 bolds the current cell too");
}

/// The two Data tab entries are not the same dialog: Data Validation opens on the cell's rule
/// (Any value when it has none), the dropdown-list entry opens on a list with its Source field.
#[test]
fn the_validation_dialog_opens_on_the_rule_its_entry_names() {
    let mut h = harness();
    h.state_mut().open_dialog("dataValidation", json!({}));
    let any = h.state().dialog.as_ref().expect("the dialog opens");
    assert_eq!(any.values["type"], json!("any"));
    assert!(
        !any.fields.iter().any(|f| matches!(f, cella_ui_egui::dialogs::Field::Text { key, .. } if *key == "formula1")),
        "Any value asks for no source"
    );

    h.state_mut().open_dialog("dataValidation", json!({"type": "list"}));
    let list = h.state().dialog.as_ref().unwrap();
    assert_eq!(list.values["type"], json!("list"));
    assert!(
        list.fields.iter().any(|f| matches!(f, cella_ui_egui::dialogs::Field::Text { key, .. } if *key == "formula1")),
        "a list asks for its source"
    );
}
