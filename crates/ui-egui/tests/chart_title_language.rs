//! A new chart's placeholder title is interface text, not data: Excel and WPS write it in the
//! window's language, so a Chinese window does not fill every new chart with "Chart Title".

use cella_engine::Session;
use cella_ui_egui::SheetApp;
use cella_ui_egui::i18n::Language;
use egui_kittest::kittest::Queryable as _;
use serde_json::json;

fn harness(language: Language) -> egui_kittest::Harness<'static, SheetApp> {
    let mut session = Session::new();
    session.new_workbook();
    session.execute("range.setValues", json!({"range": "A1", "values": [["Region", "Q1", "Q2"], ["North", 1, 2], ["South", 3, 4]]})).unwrap();
    session.execute("selection.set", json!({"range": "A1:C3"})).unwrap();
    let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1200.0, 800.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            app.logic(ui.ctx());
            app.ui(ui);
        },
        {
            let mut app = SheetApp::new(session, Default::default());
            app.ui.language = language;
            app
        },
    );
    h.run_steps(3);
    h
}

fn title(h: &egui_kittest::Harness<'static, SheetApp>) -> Option<String> {
    h.state().session.active().unwrap().wb.active().unwrap().charts.first().and_then(|c| c.title.clone())
}

#[test]
fn a_chart_of_several_series_is_titled_in_the_interface_language() {
    let mut h = harness(Language::Zh);
    h.state_mut().run("insert.chart", json!({"type": "column"})).unwrap();
    assert_eq!(title(&h).as_deref(), Some("图表标题"));

    let mut h = harness(Language::En);
    h.state_mut().run("insert.chart", json!({"type": "column"})).unwrap();
    assert_eq!(title(&h).as_deref(), Some("Chart Title"));
}

#[test]
fn one_series_is_still_titled_by_its_own_name() {
    let mut h = harness(Language::Zh);
    h.state_mut().run("selection.set", json!({"range": "A1:B3"})).unwrap();
    h.state_mut().run("insert.chart", json!({"type": "column"})).unwrap();
    assert_eq!(title(&h).as_deref(), Some("Q1"), "the placeholder never replaces a real name");
}

#[test]
fn the_insert_chart_dialog_previews_the_same_title() {
    // Two series in the selection, so the chart has no name of its own.
    let mut h = harness(Language::Zh);
    h.state_mut().open_dialog("insertChart", json!({"tab": "All Charts"}));
    h.run_steps(3);
    // The dialog draws the chart it would insert; its title is painted as text.
    let texts: Vec<String> = h
        .output()
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(t) => Some(t.galley.text().to_string()),
            _ => None,
        })
        .collect();
    assert!(texts.iter().any(|t| t == "图表标题"), "the preview shows the localized placeholder: {texts:?}");
    assert!(!texts.iter().any(|t| t == "Chart Title"), "and not the English one");
    assert!(h.query_by_label_contains("确定").is_some(), "the dialog is open");
}
