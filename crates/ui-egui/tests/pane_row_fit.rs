//! A task pane's width is the user's, not its content's.
//!
//! The Selection pane's rows reserve room for their three action buttons before they draw the
//! shared list row into what is left. The reservation once left out the gaps between the buttons,
//! so each row was a few points wider than the pane; a resizable panel widens to fit its content,
//! so the pane crept to its maximum over a handful of frames and the last button was clipped at
//! the window edge. A pane that moves between frames is that bug, whatever the numbers say.

use cella_engine::Session;
use cella_ui_egui::SheetApp;
use egui_kittest::kittest::Queryable as _;
use serde_json::json;

type Harness = egui_kittest::Harness<'static, SheetApp>;

fn harness() -> Harness {
    let mut session = Session::new();
    session.new_workbook();
    session.execute("range.setValues", json!({"range": "A1", "values": [["Region", "Sales"], ["East", 100], ["West", 80]]})).unwrap();
    session.execute("insert.chart", json!({"type": "column", "at": "D2", "width": 400, "height": 240})).unwrap();
    let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1400.0, 900.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        {
            let mut app = SheetApp::new(session, Default::default());
            app.grid.pane = Some("selection".to_string());
            app
        },
    );
    h.run_steps(4);
    h
}

fn object_row(h: &Harness) -> egui::Rect {
    h.get_by_label("Chart 1").rect()
}

#[test]
fn the_selection_pane_holds_its_width() {
    let mut h = harness();
    let first = object_row(&h);
    h.run_steps(8);
    let later = object_row(&h);
    assert!(
        (first.left() - later.left()).abs() < 0.5 && (first.width() - later.width()).abs() < 0.5,
        "the pane moved between frames: {first:?} then {later:?}"
    );
    // The row still stops short of the pane's edge, so the last action button is inside it.
    assert!(later.right() <= 1400.0 - 10.0, "the row runs past the pane: {later:?}");
}

/// The comment card puts the reply field on its own line and the actions below it; the field asks
/// for the row's whole width, which is the same way a pane grows if the row it is given is wider
/// than the card.
#[test]
fn the_comments_pane_holds_its_width() {
    let mut session = Session::new();
    session.new_workbook();
    session.execute("range.setValues", json!({"range": "A1", "values": [["Region", "Sales"], ["East", 100]]})).unwrap();
    session.execute("review.newNote", json!({"cell": "A2", "text": "Check the East figure."})).unwrap();
    let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1400.0, 900.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        {
            let mut app = SheetApp::new(session, Default::default());
            app.grid.pane = Some("comments".to_string());
            app
        },
    );
    h.run_steps(4);
    let first = h.get_by_label("Send").rect();
    h.run_steps(8);
    let later = h.get_by_label("Send").rect();
    assert!(
        (first.left() - later.left()).abs() < 0.5 && (first.right() - later.right()).abs() < 0.5,
        "the pane moved between frames: {first:?} then {later:?}"
    );
    assert!(later.right() <= 1400.0 - 10.0, "the actions run past the pane: {later:?}");
}
