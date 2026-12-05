//! Deterministic stills for the report page: the state each screenshot is about is built here,
//! not guessed at through flags.
//!
//! `cargo run -q -p cella-ui-egui --example gallery --features sql-engine -- sql|links out-dir`

use cella_engine::Session;
use cella_ui_egui::SheetApp;
use egui::vec2;
use serde_json::json;

fn harness(session: Session) -> egui_kittest::Harness<'static, SheetApp> {
    let mut h = egui_kittest::Harness::builder().with_size(vec2(900.0, 600.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            app.logic(&ui.ctx().clone());
            app.ui(ui);
        },
        SheetApp::new(session, Default::default()),
    );
    h.run_steps(6);
    h
}

fn right_click(h: &mut egui_kittest::Harness<'static, SheetApp>, pos: egui::Pos2) {
    for pressed in [true, false] {
        h.input_mut().events.push(egui::Event::PointerButton { pos, button: egui::PointerButton::Secondary, pressed, modifiers: Default::default() });
        h.run_steps(2);
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let case = args.first().cloned().unwrap_or_else(|| "sql".to_string());
    let out = args.get(1).cloned().unwrap_or_else(|| "gallery.png".to_string());

    let mut session = Session::new();
    session.new_workbook();
    match case.as_str() {
        "sql" => {
            session
                .execute("range.setValues", json!({"range": "A1:B4", "values": [["region","amount"],["west",10],["east",5],["west",7]]}))
                .expect("values");
            match session.execute(
                "data.sqlQuery",
                json!({"sql": "SELECT region, SUM(amount) AS total FROM Sheet1 GROUP BY region ORDER BY total DESC", "to": "Summary", "name": "Totals"}),
            ) {
                Ok(v) => eprintln!("query: {v}"),
                Err(e) => eprintln!("query failed: {e} (build with --features sql-engine)"),
            }
            let _ = session.execute("sheet.activate", json!({"sheet": "Summary"}));
            let mut h = harness(session);
            h.run_steps(4);
            let img = h.render().expect("render");
            img.save(format!("{out}/gallery-badge.png")).expect("save");
            // The result area's own window: the menu opens inside it, over B2.
            right_click(&mut h, egui::pos2(120.0, 250.0));
            {}
            let img = h.render().expect("render");
            img.save(format!("{out}/gallery-menu.png")).expect("save");
            eprintln!("wrote gallery-badge.png and gallery-menu.png");
        }
        "links" => {
            use cella_engine::model::preserved::{Preserved, PreservedPart, PreservedRel};
            let xml = concat!(
                "<externalLink><externalBook r:id=\"rId1\"><sheetNames><sheetName val=\"Sheet1\"/></sheetNames>",
                "<sheetDataSet><sheetData sheetId=\"0\"><row r=\"1\"><cell r=\"A1\"><v>10</v></cell></row></sheetData></sheetDataSet>",
                "</externalBook></externalLink>"
            );
            let part = PreservedPart {
                name: "xl/externalLinks/externalLink1.xml".into(),
                content_type: "application/vnd.openxmlformats-officedocument.spreadsheetml.externalLink+xml".into(),
                data: std::sync::Arc::from(xml.as_bytes()),
                rels: vec![PreservedRel {
                    id: "rId1".into(),
                    rel_type: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/externalLinkPath".into(),
                    target: "budget.xlsx".into(),
                    external: true,
                }],
            };
            {
                let doc = session.doc_mut().expect("a document");
                std::sync::Arc::make_mut(&mut doc.wb).preserved = Some(std::sync::Arc::new(Preserved { parts: vec![part], ..Default::default() }));
            }
            let mut h = harness(session);
            h.state_mut().open_dialog("editLinks", json!({}));
            h.run_steps(6);
            let img = h.render().expect("render");
            img.save(format!("{out}/gallery-links.png")).expect("save");
            // Breaking it from the dialog leaves an empty list.
            let _ = h.state_mut().run("links.breakLink", json!({"index": 1}));
            h.state_mut().dialog.as_mut().map(|d| d.values.remove("links"));
            h.run_steps(6);
            let img = h.render().expect("render");
            img.save(format!("{out}/gallery-links-broken.png")).expect("save");
            eprintln!("wrote gallery-links.png and gallery-links-broken.png");
        }
        other => eprintln!("unknown case {other}"),
    }
}
