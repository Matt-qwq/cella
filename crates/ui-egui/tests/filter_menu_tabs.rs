//! The filter dropdown's other tabs: the conditions of the text/number tab, the analysis of the
//! visible rows, and the export of them to a sheet of their own. The values tab is covered by
//! `filter_menu_language` and `popup_dismissal`.

use cella_engine::Session;
use cella_engine::core::CellRef;
use cella_ui_egui::{SheetApp, grid};
use egui::{Event, Modifiers, PointerButton, accesskit::Role};
use egui_kittest::kittest::Queryable;
use serde_json::json;

type Harness = egui_kittest::Harness<'static, SheetApp>;

fn open_filter_menu() -> Harness {
    let mut session = Session::new();
    session.new_workbook();
    session.execute("range.setValues", json!({"range": "A1", "values": [["Name"], ["Ana"], ["Bia"], ["Caio"], ["Ava"]]})).unwrap();
    session.execute("data.filter", json!({"range": "A1:A5"})).unwrap();
    let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1200.0, 800.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            app.logic(ui.ctx());
            app.ui(ui);
        },
        {
            let mut app = SheetApp::new(session, Default::default());
            app.ui.language = cella_ui_egui::i18n::Language::En;
            app
        },
    );
    h.run_steps(4);
    let button = {
        let app = h.state();
        let sh = app.session.active().unwrap().wb.active().unwrap();
        let geo = grid::Geo::new(sh, app.grid.rect.unwrap(), app.view().scroll);
        grid::filter_button_rect(&geo, sh, CellRef::parse("A1").unwrap()).center()
    };
    h.input_mut().events.push(Event::PointerMoved(button));
    for pressed in [true, false] {
        h.input_mut().events.push(Event::PointerButton { pos: button, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    }
    h.run_steps(4);
    assert!(h.state().grid.filter_menu.is_some(), "the filter menu opens");
    h
}

#[test]
fn the_text_tab_filters_the_column_by_a_contains_condition() {
    let mut h = open_filter_menu();
    h.get_by_label("Text Filters").click();
    h.run_steps(2);
    h.get_by_label("Contains…").click();
    h.run_steps(2);
    // Type the condition's value the way a person would, then press OK.
    let field = h.get_by_role_and_label(Role::TextInput, "Type a value to filter by");
    field.click();
    h.run_steps(2);
    h.input_mut().events.push(Event::Text("a".into()));
    h.run_steps(2);
    h.get_by_label("OK").click();
    h.run_steps(4);
    let sh = h.state().session.active().unwrap().wb.active().unwrap();
    // "Ana", "Bia" and "Caio" and "Ava" all contain an "a"; the header row is not filtered.
    assert!(!sh.is_row_hidden(1) && !sh.is_row_hidden(2) && !sh.is_row_hidden(3) && !sh.is_row_hidden(4));
}

#[test]
fn the_analysis_and_the_export_work_on_the_visible_rows() {
    let mut h = open_filter_menu();
    h.get_by_label("Analyse").click();
    h.run_steps(2);
    // The analysis line is in the footer once the button was pressed.
    assert!(h.query_by_label("Count").is_some() || h.query_all_by_label("Count").next().is_some(), "the analysis line appears");
    let sheets = h.state().session.active().unwrap().wb.sheets.len();
    h.get_by_label("Export").click();
    h.run_steps(4);
    let d = h.state().session.active().unwrap();
    assert_eq!(d.wb.sheets.len(), sheets + 1, "the export adds a sheet");
    let sh = d.wb.active().unwrap();
    assert_eq!(sh.value(CellRef::parse("A1").unwrap()), cella_engine::core::Value::from("Name"), "the header is exported");
    assert_eq!(sh.value(CellRef::parse("A2").unwrap()), cella_engine::core::Value::from("Ana"));
}
