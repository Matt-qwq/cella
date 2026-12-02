//! Sheet tabs select several and act on all of them.

use cella_engine::Session;
use cella_ui_egui::SheetApp;
use egui::{Event, Modifiers, PointerButton};
use egui_kittest::kittest::Queryable as _;
use serde_json::json;

fn harness() -> egui_kittest::Harness<'static, SheetApp> {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("home.insertSheet", json!({"name": "Two"})).unwrap();
    s.execute("home.insertSheet", json!({"name": "Three"})).unwrap();
    let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1200.0, 800.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            app.logic(&ui.ctx().clone());
            app.ui(ui);
        },
        SheetApp::new(s, Default::default()),
    );
    h.run_steps(6);
    h
}

fn right_click(h: &mut egui_kittest::Harness<'static, SheetApp>, pos: egui::Pos2) {
    h.input_mut().events.push(Event::PointerButton { pos, button: PointerButton::Secondary, pressed: true, modifiers: Modifiers::NONE });
    h.run_steps(2);
    h.input_mut().events.push(Event::PointerButton { pos, button: PointerButton::Secondary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(2);
}

#[test]
fn the_menu_deletes_the_whole_group_in_one_undo() {
    let mut h = harness();
    // A group of two, as Ctrl+click builds it (the modifier path is unit-tested where it lives).
    h.state_mut().grid.sheet_group = vec![1, 2];
    // The tab strip is the lowest thing that answers to a sheet's name.
    let pos = h.get_all_by_label("Three").map(|n| n.rect().center()).max_by(|a, b| a.y.total_cmp(&b.y)).unwrap();
    right_click(&mut h, pos);
    h.get_by_label("Delete (2)").click();
    h.run_steps(3);
    assert_eq!(h.state().session.doc().unwrap().wb.sheets.len(), 1, "both tabs go at once");
    assert!(h.state().grid.sheet_group.is_empty(), "the group is cleared after the batch");
    h.state_mut().run("edit.undo", json!({})).unwrap();
    h.run_steps(2);
    assert_eq!(h.state().session.doc().unwrap().wb.sheets.len(), 3, "one undo brings both back");
}

#[test]
fn a_single_tab_still_deletes_alone() {
    let mut h = harness();
    let pos = h.get_by_label("Two").rect().center();
    right_click(&mut h, pos);
    h.get_by_label("Delete").click();
    h.run_steps(3);
    assert_eq!(h.state().session.doc().unwrap().wb.sheets.len(), 2);
}
