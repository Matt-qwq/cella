//! The Compare Ranges dialog: typed ranges, and a pick button that takes the range from the sheet.

use cella_engine::Session;
use cella_ui_egui::SheetApp;
use egui::vec2;
use egui_kittest::kittest::Queryable;
use serde_json::json;

fn harness() -> egui_kittest::Harness<'static, SheetApp> {
    let mut session = Session::new();
    session.new_workbook();
    session.execute("range.setValues", json!({"range": "A1:B2", "values": [["a", "1"], ["b", "2"]]})).unwrap();
    session.execute("range.setValues", json!({"range": "D1:E2", "values": [["a", "1"], ["b", "3"]]})).unwrap();
    let mut h = egui_kittest::Harness::builder().with_size(vec2(1200.0, 800.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            app.logic(&ui.ctx().clone());
            app.ui(ui);
        },
        SheetApp::new(session, Default::default()),
    );
    h.run_steps(6);
    h
}

#[test]
fn the_pick_button_takes_the_range_from_the_sheet() {
    let mut h = harness();
    h.state_mut().open_dialog("compareRanges", json!({}));
    h.run_steps(6);
    // The first field's pick button starts a pick; selecting on the sheet fills the field.
    let buttons: Vec<String> = h.state().dialog.as_ref().map(|d| d.values.keys().cloned().collect()).unwrap_or_default();
    assert!(buttons.iter().any(|k| k == "left"), "the dialog holds a first range: {buttons:?}");
    // Choose D1:E2 as the second range and A1:B2 as the first, the way the picker does it.
    h.state_mut().ui.picking = Some(("compareRanges".to_string(), "left".to_string()));
    h.state_mut().run("selection.set", json!({"range": "A1:B2"})).unwrap();
    h.run_steps(4);
    let left = h.state().dialog.as_ref().and_then(|d| d.values.get("left")).and_then(|v| v.as_str()).map(str::to_string);
    assert_eq!(left.as_deref(), Some("A1:B2"), "the field follows the selection");
    h.state_mut().ui.picking = Some(("compareRanges".to_string(), "right".to_string()));
    h.state_mut().run("selection.set", json!({"range": "D1:E2"})).unwrap();
    h.run_steps(4);
    let right = h.state().dialog.as_ref().and_then(|d| d.values.get("right")).and_then(|v| v.as_str()).map(str::to_string);
    assert_eq!(right.as_deref(), Some("D1:E2"));
    h.state_mut().ui.picking = None;
    // OK compares them: the pair of rows that differ is marked on the first range.
    h.get_by_label("   OK   ").click();
    h.run_steps(8);
    assert!(h.state().dialog.is_none(), "the dialog closes on OK");
}
