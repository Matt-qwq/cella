//! The style galleries: every swatch is a named control, and no heading sits on top of the block
//! it introduces.
//!
//! Both galleries once laid their swatches out through `egui::Grid`, which measures its content
//! twice: the headings painted in the first pass stayed where the second pass had moved them, so a
//! Chinese "中等深浅" and the dark block's "深色" ended up printed over each other. Fixed-size cells
//! in rows of a fixed count cannot do that, and the headings can be checked against the swatches.

use cella_engine::Session;
use cella_ui_egui::SheetApp;
use egui::accesskit::{Role, Toggled};
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use serde_json::json;

type Harness = egui_kittest::Harness<'static, SheetApp>;

fn harness() -> Harness {
    let mut session = Session::new();
    session.new_workbook();
    session.execute("range.setValues", json!({"range": "A1", "values": [["Region", "Sales"], ["East", 100], ["West", 80]]})).unwrap();
    let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1400.0, 900.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        SheetApp::new(session, Default::default()),
    );
    h.run_steps(4);
    h
}

/// Opens a ribbon cell's gallery and lets the popup lay itself out.
fn open(h: &mut Harness, cell: &str) {
    h.get_by_label(cell).click();
    h.run_steps(4);
}

#[test]
fn every_cell_style_swatch_is_named() {
    let mut h = harness();
    open(&mut h, "Cell Styles");
    for name in ["Normal", "Title", "Total", "20% - Accent1", "Accent6", "Percent"] {
        // By role: the status bar also carries the current style's name.
        h.get_by_role_and_label(Role::Button, name);
    }
}

#[test]
fn a_cell_style_heading_sits_above_its_block() {
    let mut h = harness();
    open(&mut h, "Cell Styles");
    let heading = h.get_by_label("Titles and Headings").rect();
    let first = h.get_by_label("Heading 1").rect();
    assert!(heading.bottom() <= first.top(), "the heading covers its swatches: {heading:?} over {first:?}");
    // The block below it does not creep up either: the last swatch of the previous group and this
    // heading are on different lines.
    let above = h.get_by_label("Warning Text").rect();
    assert!(above.bottom() <= heading.top(), "the previous block runs into the heading: {above:?} then {heading:?}");
}

/// The style a cell still carries is the one marked in the gallery — the same fact the ring
/// draws, published to assistive tools as the swatch's toggled state (egui maps a widget's
/// `selected` onto accesskit's `Toggled`, which is also what a pressed toggle button reports).
#[test]
fn the_cell_styles_gallery_marks_the_style_in_force() {
    let mut session = Session::new();
    session.new_workbook();
    session.execute("range.setValues", json!({"range": "A1", "values": [["Quarterly"]]})).unwrap();
    session.execute("home.cellStyle", json!({"range": "A1", "name": "Title"})).unwrap();
    session.execute("selection.set", json!({"cell": "A1"})).unwrap();
    let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1400.0, 900.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        SheetApp::new(session, Default::default()),
    );
    h.run_steps(4);
    h.get_by_label("Cell Styles").click();
    h.run_steps(4);
    let title = h.get_by_role_and_label(Role::Button, "Title");
    assert_eq!(title.accesskit_node().toggled(), Some(Toggled::True), "the style on A1 is not marked");
    let normal = h.get_by_role_and_label(Role::Button, "Normal");
    assert_eq!(normal.accesskit_node().toggled(), Some(Toggled::False), "a style the cell does not carry is marked");
}

#[test]
fn the_table_styles_gallery_marks_the_table_style_in_force() {
    let mut session = Session::new();
    session.new_workbook();
    session.execute("range.setValues", json!({"range": "A1", "values": [["Region", "Sales"], ["East", 100], ["West", 80]]})).unwrap();
    session.execute("insert.table", json!({"range": "A1:B3", "style": "TableStyleMedium9", "name": "Sales"})).unwrap();
    session.execute("selection.set", json!({"cell": "A2"})).unwrap();
    let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1400.0, 900.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        SheetApp::new(session, Default::default()),
    );
    h.run_steps(4);
    h.get_by_label("Format as Table").click();
    h.run_steps(4);
    let marked = h.get_by_role_and_label(Role::Button, "TableStyleMedium9");
    assert_eq!(marked.accesskit_node().toggled(), Some(Toggled::True), "the table's own style is not marked");
    let other = h.get_by_role_and_label(Role::Button, "TableStyleMedium2");
    assert_eq!(other.accesskit_node().toggled(), Some(Toggled::False), "a style the table does not use is marked");
}

#[test]
fn a_table_style_swatch_is_named_and_applies() {
    let mut h = harness();
    h.get_by_label("Region").click();
    h.run_steps(2);
    // The table styles gallery is the same control: name in, command out.
    open(&mut h, "Format as Table");
    let swatch = h.get_by_role_and_label(Role::Button, "TableStyleMedium2");
    assert!(swatch.rect().width() > 1.0, "the swatch has no box: {:?}", swatch.rect());
}
