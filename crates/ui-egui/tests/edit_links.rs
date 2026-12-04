//! The Edit Links dialog lists a workbook's links and changes or breaks one.

use std::sync::Arc;

use cella_engine::Session;
use cella_engine::model::Workbook;
use cella_engine::model::preserved::{Preserved, PreservedPart, PreservedRel};
use cella_ui_egui::SheetApp;
use egui::vec2;
use egui_kittest::kittest::Queryable;
use serde_json::json;

/// A workbook carrying one link whose cache holds A1 = 10.
fn linked() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    let xml = "<externalLink><externalBook r:id=\"rId1\"><sheetNames><sheetName val=\"Sheet1\"/></sheetNames><sheetDataSet><sheetData sheetId=\"0\"><row r=\"1\"><cell r=\"A1\"><v>10</v></cell></row></sheetData></sheetDataSet></externalBook></externalLink>";
    let part = PreservedPart {
        name: "xl/externalLinks/externalLink1.xml".into(),
        content_type: "application/vnd.openxmlformats-officedocument.spreadsheetml.externalLink+xml".into(),
        data: Arc::from(xml.as_bytes()),
        rels: vec![PreservedRel {
            id: "rId1".into(),
            rel_type: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/externalLinkPath".into(),
            target: "budget.xlsx".into(),
            external: true,
        }],
    };
    let wb = Workbook { preserved: Some(Arc::new(Preserved { parts: vec![part], ..Default::default() })), ..Default::default() };
    *std::sync::Arc::make_mut(&mut s.doc_mut().expect("a document").wb) = wb;
    s
}

fn harness() -> egui_kittest::Harness<'static, SheetApp> {
    let mut h = egui_kittest::Harness::builder().with_size(vec2(1200.0, 800.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            app.logic(&ui.ctx().clone());
            app.ui(ui);
        },
        SheetApp::new(linked(), Default::default()),
    );
    h.run_steps(6);
    h
}

fn paths(h: &egui_kittest::Harness<'static, SheetApp>) -> Vec<String> {
    let r = h.state().session.doc().expect("a document").wb.clone();
    cella_engine::cmd::links::links(&r).into_iter().map(|l| l.path).collect()
}

#[test]
fn the_dialog_lists_the_link_and_breaks_it() {
    let mut h = harness();
    h.state_mut().open_dialog("editLinks", json!({}));
    h.run_steps(6);
    // The row names the link by its number, file name and path.
    assert!(h.query_by_label("[1] budget.xlsx  —  budget.xlsx").is_some(), "the list shows the link");
    h.get_by_label("Break Link").click();
    h.run_steps(8);
    assert!(paths(&h).is_empty(), "the link left the workbook");
    assert!(h.query_by_label("[1] budget.xlsx  —  budget.xlsx").is_none(), "the row is gone from the list");
}

#[test]
fn the_dialog_changes_a_links_source() {
    let mut h = harness();
    h.state_mut().open_dialog("editLinks", json!({}));
    h.run_steps(6);
    // The field is the dialog's only text input; typing into it is what the button reads.
    // The dialog draws after the formula bar, so its field is the last text input.
    let field = h.get_all_by_role(egui::accesskit::Role::TextInput).last().expect("the dialog's field");
    field.click();
    field.type_text("//share/new.xlsx");
    h.run_steps(4);
    h.get_by_label("Change Source").click();
    h.run_steps(8);
    assert_eq!(paths(&h), vec!["//share/new.xlsx".to_string()]);
}
