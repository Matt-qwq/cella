//! The cell context menu offers to refresh a saved SQL query whose answer it was opened on.

use cella_engine::Session;
use cella_ui_egui::SheetApp;
use egui::vec2;
use egui_kittest::kittest::Queryable;
use serde_json::json;

fn harness() -> egui_kittest::Harness<'static, SheetApp> {
    let mut session = Session::new();
    session.new_workbook();
    session.execute("range.setValues", json!({"range": "A1:A2", "values": [["a"], ["b"]]})).unwrap();
    // A saved query's recipe, without needing the SQL engine: the menu keys off the recipe.
    {
        let wb = std::sync::Arc::make_mut(&mut session.doc_mut().expect("a document").wb);
        wb.sql_queries.push(cella_engine::model::sql::SqlQuery {
            name: "Rows".into(),
            sql: "SELECT 1".into(),
            tables: Vec::new(),
            header: true,
            starred: false,
            sheet: wb.sheets[0].name.clone(),
            at: "C1".into(),
            rows: 3,
            cols: 1,
        });
    }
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
fn the_menu_offers_a_refresh_inside_the_answer_and_not_outside_it() {
    let mut h = harness();
    // No menu yet: the state the grid sets when a right-click lands in the answer.
    h.state_mut().grid.menu_cell = Some(cella_engine::core::CellRef { row: 2, col: 2 });
    h.state_mut().grid.context_menu = Some(egui::pos2(300.0, 300.0));
    h.run_steps(4);
    assert!(h.query_by_label("Refresh Query").is_some(), "the item is drawn for the area it marks");
    h.state_mut().grid.menu_cell = None;
    h.state_mut().grid.context_menu = Some(egui::pos2(300.0, 300.0));
    h.run_steps(4);
    assert!(h.query_by_label("Refresh Query").is_none(), "and not for an ordinary cell");
}
