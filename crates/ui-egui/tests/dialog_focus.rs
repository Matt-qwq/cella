//! Form dialogs open ready to type, as in Excel: Alt+H, O, W then a number and Enter sets the
//! column width without clicking into the field first.
//!
//! The dialog shell also owns its keyboard and its chrome: Format Cells keeps a target size,
//! fixed tabs and a fixed footer around a scrolling body, holds Tab and Escape inside the window,
//! gives up a focused field on the first Escape, and puts the keyboard back on the grid when it
//! closes.

use cella_engine::Session;
use cella_engine::core::CellRef;
use cella_ui_egui::SheetApp;
use egui::{Event, Key, Modifiers, MouseWheelUnit, TouchPhase, Vec2, vec2};
use egui_kittest::kittest::Queryable as _;
use serde_json::json;

fn harness() -> egui_kittest::Harness<'static, SheetApp> {
    harness_at(vec2(1200.0, 800.0))
}

fn harness_at(size: Vec2) -> egui_kittest::Harness<'static, SheetApp> {
    let mut session = Session::new();
    session.new_workbook();
    session.execute("selection.set", json!({"cell": "C3"})).unwrap();
    let mut h = egui_kittest::Harness::builder().with_size(size).build_ui_state(
        |ui, app: &mut SheetApp| {
            app.logic(&ui.ctx().clone());
            app.ui(ui);
        },
        SheetApp::new(session, Default::default()),
    );
    h.run_steps(6);
    h
}

/// The outer rectangle of a dialog window.
fn dialog_rect(h: &egui_kittest::Harness<'static, SheetApp>, name: &str) -> egui::Rect {
    h.ctx.memory(|m| m.area_rect(egui::Id::unique("dialog").with(name))).expect("the dialog has drawn a window")
}

fn type_and_enter(h: &mut egui_kittest::Harness<'static, SheetApp>, text: &str) {
    for c in text.chars() {
        h.input_mut().events.push(Event::Text(c.to_string()));
        h.run_steps(1);
    }
    h.key_press(Key::Enter);
    h.run_steps(6);
}

#[test]
fn column_width_opens_with_the_width_ready_to_type() {
    let mut h = harness();
    h.state_mut().open_dialog("columnWidth", json!({}));
    h.run_steps(6);
    type_and_enter(&mut h, "12");
    assert!(h.state().dialog.is_none(), "Enter confirmed the dialog");
    let chars = {
        let d = h.state().session.active().unwrap();
        let sheet = d.wb.active().unwrap();
        cella_engine::cmd::format::points_to_chars(sheet.col_width(CellRef::parse("C3").unwrap().col) as f64)
    };
    assert!((chars - 12.0).abs() < 0.2, "column C is 12 characters wide, got {chars}");
}

#[test]
fn row_height_opens_with_the_height_ready_to_type() {
    let mut h = harness();
    h.state_mut().open_dialog("rowHeight", json!({}));
    h.run_steps(6);
    type_and_enter(&mut h, "40");
    assert!(h.state().dialog.is_none(), "Enter confirmed the dialog");
    let height = {
        let d = h.state().session.active().unwrap();
        d.wb.active().unwrap().row_height(CellRef::parse("C3").unwrap().row)
    };
    assert!((height as f64 - 40.0).abs() < 0.6, "row 3 is 40 high, got {height}");
}

#[test]
fn command_search_arrow_and_page_keys_move_the_selection_and_keep_the_search_focused() {
    let mut h = harness();
    h.state_mut().open_dialog("commandSearch", json!({}));
    h.run_steps(6);
    h.input_mut().events.push(Event::Text("a".into()));
    h.run_steps(3);
    assert_eq!(h.state().dialog.as_ref().map(|d| d.list_index), Some(0));
    for _ in 0..2 {
        h.key_press(Key::ArrowDown);
        h.run_steps(2);
    }
    assert_eq!(h.state().dialog.as_ref().map(|d| d.list_index), Some(2), "two ArrowDown presses");
    h.key_press(Key::PageDown);
    h.run_steps(2);
    let after_page = h.state().dialog.as_ref().map(|d| d.list_index).unwrap_or(0);
    assert!(after_page > 2, "PageDown moved past the third row, got {after_page}");
    assert!(h.ctx.memory(|m| m.focused()).is_some(), "the search field kept focus");
}
#[test]
fn format_cells_opens_at_560_by_496_with_reachable_buttons() {
    let mut h = harness();
    h.state_mut().run("selection.set", json!({"cell": "C5"})).unwrap();
    h.state_mut().open_dialog("formatCells", json!({}));
    h.run_steps(6);
    let rect = dialog_rect(&h, "formatCells");
    assert!((rect.width() - 560.0).abs() <= 2.0, "format dialog width is {}, not 560", rect.width());
    assert!((rect.height() - 496.0).abs() <= 2.0, "format dialog height is {}, not 496", rect.height());
    let screen = h.ctx.content_rect();
    assert!(screen.contains(rect.min) && screen.contains(rect.max), "the window sits on screen: {rect:?} in {screen:?}");
    for label in ["OK", "Cancel"] {
        let b = h.get_by_label(label).rect();
        assert!(rect.contains(b.center()), "{label} sits inside the dialog: {b:?} in {rect:?}");
        assert!(screen.contains(b.center()), "{label} is on screen: {b:?}");
    }
    let app = h.state();
    let sh = app.session.active().unwrap().wb.active().unwrap();
    let geo = app.grid.geo.as_ref().expect("the grid has geometry");
    let cell = geo.cell_rect(sh, CellRef::parse("C5").unwrap());
    assert!(!rect.intersects(cell), "the dialog opens beside the active cell, not on it: {rect:?} vs {cell:?}");
}

#[test]
fn format_cells_fits_a_640_by_420_window_and_keeps_buttons_clickable() {
    let mut h = harness_at(vec2(640.0, 420.0));
    h.state_mut().run("selection.set", json!({"cell": "C5"})).unwrap();
    h.state_mut().open_dialog("formatCells", json!({}));
    h.run_steps(6);
    let rect = dialog_rect(&h, "formatCells");
    let screen = h.ctx.content_rect();
    assert!(rect.width() <= 561.0, "format dialog is {} wide at 640x420", rect.width());
    assert!(rect.height() <= 396.5, "format dialog is {} tall at 640x420, over the 396 budget", rect.height());
    assert!(rect.height() >= 300.0, "format dialog still shows a usable body: {} tall", rect.height());
    assert!(screen.contains(rect.min) && screen.contains(rect.max), "the whole window fits: {rect:?} in {screen:?}");
    for label in ["OK", "Cancel"] {
        let b = h.get_by_label(label).rect();
        assert!(rect.contains(b.center()), "{label} stays in the dialog: {b:?} in {rect:?}");
        assert!(screen.contains(b.center()), "{label} stays on screen: {b:?}");
    }
    h.get_by_label("Cancel").click();
    h.run_steps(4);
    assert!(h.state().dialog.is_none(), "Cancel is clickable at 640x420");
    h.state_mut().open_dialog("formatCells", json!({}));
    h.run_steps(6);
    h.get_by_label("OK").click();
    h.run_steps(4);
    assert!(h.state().dialog.is_none(), "OK is clickable at 640x420");
}

#[test]
fn format_cells_scrolls_the_body_between_fixed_tabs_and_footer() {
    let mut h = harness_at(vec2(640.0, 420.0));
    h.state_mut().open_dialog("formatCells", json!({"tab": "Border"}));
    h.run_steps(6);
    let dialog = dialog_rect(&h, "formatCells");
    let tab = h.get_by_label("Border").rect();
    let ok = h.get_by_label("OK").rect();
    let none_before = h.get_by_label("None").rect();
    // The pointer is over the body, between the fixed tab row and the fixed footer.
    let body = egui::pos2(dialog.center().x, (tab.bottom() + ok.top()) * 0.5);
    h.input_mut().events.push(Event::PointerMoved(body));
    h.run_steps(2);
    h.input_mut().events.push(Event::MouseWheel {
        unit: MouseWheelUnit::Line,
        delta: vec2(0.0, -4.0),
        phase: TouchPhase::Move,
        modifiers: Modifiers::NONE,
        source: egui::MouseWheelSource::Wheel,
    });
    h.run_steps(20);
    let none_after = h.query_by_label("None").map(|n| n.rect().top());
    assert!(
        none_after.is_none_or(|y| y < none_before.top() - 10.0),
        "the wheel scrolls the body: None was at {}, now {none_after:?}",
        none_before.top()
    );
    assert_eq!(h.get_by_label("Border").rect(), tab, "the tab strip stays fixed while the body scrolls");
    assert_eq!(h.get_by_label("OK").rect(), ok, "the footer stays fixed while the body scrolls");
    assert!(dialog.contains(h.get_by_label("OK").rect().center()), "the footer stays inside the dialog");
}

#[test]
fn escape_releases_a_focused_field_before_cancelling_the_dialog() {
    let mut h = harness();
    h.state_mut().run("selection.set", json!({"cell": "C5"})).unwrap();
    h.state_mut().open_dialog("formatCells", json!({}));
    h.run_steps(6);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Format code").click();
    h.run_steps(2);
    assert!(h.ctx.text_edit_focused(), "clicking the format code field focuses it");
    h.key_press(Key::Escape);
    h.run_steps(4);
    assert!(h.state().dialog.is_some(), "the first Escape only leaves the field");
    assert!(!h.ctx.text_edit_focused(), "the focused field gave up the keyboard");
    h.key_press(Key::Escape);
    h.run_steps(4);
    assert!(h.state().dialog.is_none(), "the second Escape cancels the dialog");
    let after = h.state_mut().run("cell.get", json!({"cell": "C5"})).unwrap();
    assert_eq!(after["style"]["num_fmt"], json!("General"), "Cancel did not write the format");
}

#[test]
fn other_dialogs_keep_closing_on_one_escape_even_with_a_focused_field() {
    let mut h = harness();
    h.state_mut().open_dialog("columnWidth", json!({}));
    h.run_steps(6);
    assert!(h.ctx.text_edit_focused(), "the form opens with its field focused");
    let before = h.state().session.active().unwrap().wb.active().unwrap().col_width(CellRef::parse("C3").unwrap().col);
    h.key_press(Key::Escape);
    h.run_steps(4);
    assert!(h.state().dialog.is_none(), "a form dialog still cancels on the first Escape");
    let after = h.state().session.active().unwrap().wb.active().unwrap().col_width(CellRef::parse("C3").unwrap().col);
    assert_eq!(after, before, "Cancel left the column width alone");
}

#[test]
fn escape_closes_without_a_focused_field_and_then_focus_returns_to_the_grid() {
    let mut h = harness();
    h.state_mut().run("selection.set", json!({"cell": "C5"})).unwrap();
    h.state_mut().open_dialog("formatCells", json!({}));
    h.run_steps(6);
    assert!(!h.ctx.text_edit_focused(), "Format Cells opens without a focused field");
    h.key_press(Key::Escape);
    h.run_steps(4);
    assert!(h.state().dialog.is_none(), "one Escape cancels when no field is focused");
    let grid_rect = h.state().grid.rect.expect("the grid has drawn");
    let focused = h.ctx.memory(|m| m.focused()).expect("the grid takes the keyboard after the dialog closes");
    let response = h.ctx.read_response(focused).expect("the focused widget has a rect");
    assert!((response.rect.center() - grid_rect.center()).length() < 2.0, "focus returned to the grid: {:?} vs {:?}", response.rect, grid_rect);
}

#[test]
fn tab_stays_in_the_dialog_and_does_not_move_the_sheet_selection() {
    let mut h = harness();
    h.state_mut().run("selection.set", json!({"cell": "C5"})).unwrap();
    h.state_mut().open_dialog("formatCells", json!({}));
    h.run_steps(6);
    for _ in 0..8 {
        h.key_press(Key::Tab);
        h.run_steps(2);
        if let Some(id) = h.ctx.memory(|m| m.focused())
            && let Some(response) = h.ctx.read_response(id)
        {
            assert!(response.layer_id.order >= egui::Order::Middle, "focus fell through to a widget behind the dialog: {:?}", response.layer_id);
        }
        assert_eq!(h.state().session.active().unwrap().selection.active.a1(), "C5", "Tab left the sheet selection alone");
        assert!(h.state().editor.is_none(), "Tab did not start a cell edit");
    }
    assert!(h.state().dialog.is_some(), "Tab did not close the dialog");
}

#[test]
fn format_cells_ok_writes_the_style_once_and_cancel_writes_nothing() {
    let mut h = harness();
    h.state_mut().run("cell.set", json!({"cell": "C5", "input": "48200"})).unwrap();
    h.state_mut().run("selection.set", json!({"cell": "C5"})).unwrap();
    h.state_mut().open_dialog("formatCells", json!({}));
    h.run_steps(6);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Currency").click();
    h.run_steps(2);
    h.get_by_label("Cancel").click();
    h.run_steps(4);
    assert!(h.state().dialog.is_none(), "Cancel closes the dialog");
    let before = h.state_mut().run("cell.get", json!({"cell": "C5"})).unwrap();
    assert_eq!(before["style"]["num_fmt"], json!("General"), "Cancel does not write the format");
    let cancels = h.state().session.journal.iter().filter(|(id, _)| id == "home.formatCells").count();
    assert_eq!(cancels, 0, "Cancel adds no command to the journal");

    h.state_mut().open_dialog("formatCells", json!({}));
    h.run_steps(6);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Currency").click();
    h.run_steps(2);
    h.get_by_label("OK").click();
    h.run_steps(4);
    assert!(h.state().dialog.is_none(), "OK closes the dialog");
    let after = h.state_mut().run("cell.get", json!({"cell": "C5"})).unwrap();
    let expected = cella_engine::cmd::format::format_code_for("Currency");
    assert_eq!(after["style"]["num_fmt"], json!(expected), "OK writes the chosen format");
    let runs = h.state().session.journal.iter().filter(|(id, _)| id == "home.formatCells").count();
    assert_eq!(runs, 1, "the style is written by exactly one command");
}

#[test]
fn format_cells_ok_without_edits_keeps_dirty_history_and_style_unchanged() {
    // Open the real dialog on C5 with an existing currency format and press OK without touching
    // any control: nothing about the sheet, the undo history or the revision may change.
    let mut h = harness();
    h.state_mut().run("cell.set", json!({"cell": "C5", "input": "48200"})).unwrap();
    h.state_mut().run("selection.set", json!({"cell": "C5"})).unwrap();
    h.state_mut().run("home.formatCells", json!({"style": {"numFmt": "\"$\"#,##0"}})).unwrap();
    let fmt_before = h.state_mut().run("cell.get", json!({"cell": "C5"})).unwrap()["style"]["num_fmt"].clone();
    let (dirty, undo, redo, revision) = {
        let doc = h.state().session.active().unwrap();
        (doc.is_dirty(), doc.undo.len(), doc.redo.len(), doc.revision)
    };
    h.state_mut().open_dialog("formatCells", json!({}));
    h.run_steps(6);
    h.get_by_label("OK").click();
    h.run_steps(4);
    assert!(h.state().dialog.is_none(), "OK closes the dialog");
    let fmt_after = h.state_mut().run("cell.get", json!({"cell": "C5"})).unwrap()["style"]["num_fmt"].clone();
    let (dirty_after, undo_after, redo_after, revision_after) = {
        let doc = h.state().session.active().unwrap();
        (doc.is_dirty(), doc.undo.len(), doc.redo.len(), doc.revision)
    };
    assert_eq!(fmt_after, fmt_before, "OK without edits changed C5's format");
    assert_eq!(dirty_after, dirty, "OK without edits changed the dirty flag");
    assert_eq!(undo_after, undo, "OK without edits added an undo step");
    assert_eq!(redo_after, redo, "OK without edits changed redo history");
    assert_eq!(revision_after, revision, "OK without edits changed the document revision");
}

#[test]
fn format_cells_number_only_change_keeps_mixed_selection_fonts_and_fills_and_undoes_once() {
    let mut h = harness();
    h.state_mut().run("cell.set", json!({"cell": "C5", "input": "48200"})).unwrap();
    h.state_mut().run("cell.set", json!({"cell": "C6", "input": "39000"})).unwrap();
    h.state_mut()
        .run("home.formatCells", json!({"range": "C5", "style": {"font": {"bold": true}, "fill": {"pattern": "Solid", "fg": {"Rgb": 16773836}}}}))
        .unwrap();
    h.state_mut()
        .run("home.formatCells", json!({"range": "C6", "style": {"font": {"italic": true}, "fill": {"pattern": "Solid", "fg": {"Rgb": 13434879}}}}))
        .unwrap();
    h.state_mut().run("selection.set", json!({"range": "C5:C6"})).unwrap();
    let before5 = h.state_mut().run("cell.get", json!({"cell": "C5"})).unwrap()["style"].clone();
    let before6 = h.state_mut().run("cell.get", json!({"cell": "C6"})).unwrap()["style"].clone();
    let undo_before = h.state().session.active().unwrap().undo.len();

    h.state_mut().open_dialog("formatCells", json!({}));
    h.run_steps(6);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Currency").click();
    h.run_steps(2);
    h.get_by_label("OK").click();
    h.run_steps(4);
    assert!(h.state().dialog.is_none(), "OK closes the dialog");

    let code = cella_engine::cmd::format::format_code_for("Currency");
    let after5 = h.state_mut().run("cell.get", json!({"cell": "C5"})).unwrap()["style"].clone();
    let after6 = h.state_mut().run("cell.get", json!({"cell": "C6"})).unwrap()["style"].clone();
    let mut expected5 = before5.clone();
    expected5["num_fmt"] = json!(code);
    let mut expected6 = before6.clone();
    expected6["num_fmt"] = json!(code);
    assert_eq!(after5, expected5, "C5 keeps its own font and fill");
    assert_eq!(after6, expected6, "C6 keeps its own font and fill; only the number format changes");
    let undo_after = h.state().session.active().unwrap().undo.len();
    assert_eq!(undo_after, undo_before + 1, "the mixed-selection number format is one undo step");
    h.state_mut().run("edit.undo", json!({})).unwrap();
    assert_eq!(h.state_mut().run("cell.get", json!({"cell": "C5"})).unwrap()["style"], before5);
    assert_eq!(h.state_mut().run("cell.get", json!({"cell": "C6"})).unwrap()["style"], before6);
}

#[test]
fn format_cells_ok_without_edits_on_a_mixed_selection_writes_nothing() {
    let mut h = harness();
    h.state_mut().run("cell.set", json!({"cell": "C5", "input": "48200"})).unwrap();
    h.state_mut().run("cell.set", json!({"cell": "C6", "input": "39000"})).unwrap();
    h.state_mut().run("selection.set", json!({"cell": "C5"})).unwrap();
    h.state_mut().run("home.formatCells", json!({"style": {"font": {"bold": true}, "fill": {"pattern": "Solid", "fg": {"Rgb": 16773836}}}})).unwrap();
    h.state_mut().run("selection.set", json!({"cell": "C6"})).unwrap();
    h.state_mut()
        .run("home.formatCells", json!({"style": {"font": {"italic": true}, "fill": {"pattern": "Solid", "fg": {"Rgb": 13434879}}}}))
        .unwrap();
    h.state_mut().run("selection.set", json!({"range": "C5:C6"})).unwrap();
    let before5 = h.state_mut().run("cell.get", json!({"cell": "C5"})).unwrap()["style"].clone();
    let before6 = h.state_mut().run("cell.get", json!({"cell": "C6"})).unwrap()["style"].clone();
    let (dirty, undo, revision) = {
        let doc = h.state().session.active().unwrap();
        (doc.is_dirty(), doc.undo.len(), doc.revision)
    };

    h.state_mut().open_dialog("formatCells", json!({}));
    h.run_steps(6);
    h.get_by_label("OK").click();
    h.run_steps(4);
    assert!(h.state().dialog.is_none(), "OK closes the dialog");
    assert_eq!(h.state_mut().run("cell.get", json!({"cell": "C5"})).unwrap()["style"], before5, "C5 is untouched");
    assert_eq!(h.state_mut().run("cell.get", json!({"cell": "C6"})).unwrap()["style"], before6, "C6 is untouched");
    let (dirty_after, undo_after, revision_after) = {
        let doc = h.state().session.active().unwrap();
        (doc.is_dirty(), doc.undo.len(), doc.revision)
    };
    assert_eq!(dirty_after, dirty, "an untouched mixed selection does not dirty the workbook");
    assert_eq!(undo_after, undo, "an untouched mixed selection adds no undo step");
    assert_eq!(revision_after, revision, "an untouched mixed selection changes no revision");
}

#[test]
fn format_cells_choosing_the_active_cells_format_still_formats_only_the_number() {
    let mut h = harness();
    h.state_mut().run("cell.set", json!({"cell": "C5", "input": "48200"})).unwrap();
    h.state_mut().run("cell.set", json!({"cell": "C6", "input": "39000"})).unwrap();
    let code = cella_engine::cmd::format::format_code_for("Currency");
    h.state_mut().run("selection.set", json!({"cell": "C5"})).unwrap();
    h.state_mut()
        .run("home.formatCells", json!({"style": {"numFmt": code, "font": {"bold": true}, "fill": {"pattern": "Solid", "fg": {"Rgb": 16773836}}}}))
        .unwrap();
    h.state_mut().run("selection.set", json!({"cell": "C6"})).unwrap();
    h.state_mut()
        .run("home.formatCells", json!({"style": {"font": {"italic": true}, "fill": {"pattern": "Solid", "fg": {"Rgb": 13434879}}}}))
        .unwrap();
    h.state_mut().run("selection.set", json!({"range": "C5:C6"})).unwrap();
    let before5 = h.state_mut().run("cell.get", json!({"cell": "C5"})).unwrap()["style"].clone();
    let before6 = h.state_mut().run("cell.get", json!({"cell": "C6"})).unwrap()["style"].clone();
    let undo_before = h.state().session.active().unwrap().undo.len();

    h.state_mut().open_dialog("formatCells", json!({}));
    h.run_steps(6);
    // The active cell already has this format; picking it is still an explicit choice.
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Currency").click();
    h.run_steps(2);
    h.get_by_label("OK").click();
    h.run_steps(4);
    assert!(h.state().dialog.is_none(), "OK closes the dialog");
    let after5 = h.state_mut().run("cell.get", json!({"cell": "C5"})).unwrap()["style"].clone();
    let after6 = h.state_mut().run("cell.get", json!({"cell": "C6"})).unwrap()["style"].clone();
    let mut expected6 = before6.clone();
    expected6["num_fmt"] = json!(code);
    assert_eq!(after5, before5, "C5 keeps its own font and fill");
    assert_eq!(after6, expected6, "C6 gets the number format but keeps its own font and fill");
    let undo_after = h.state().session.active().unwrap().undo.len();
    assert_eq!(undo_after, undo_before + 1, "applying the chosen number format is one undo step");
    h.state_mut().run("edit.undo", json!({})).unwrap();
    assert_eq!(h.state_mut().run("cell.get", json!({"cell": "C6"})).unwrap()["style"], before6);
}

#[test]
fn format_cells_change_on_another_tab_still_sends_the_full_style() {
    let mut h = harness();
    h.state_mut().run("cell.set", json!({"cell": "C5", "input": "48200"})).unwrap();
    h.state_mut().run("selection.set", json!({"cell": "C5"})).unwrap();
    h.state_mut().run("home.formatCells", json!({"style": {"font": {"bold": true}, "fill": {"pattern": "Solid", "fg": {"Rgb": 16773836}}}})).unwrap();
    let before = h.state_mut().run("cell.get", json!({"cell": "C5"})).unwrap()["style"].clone();
    h.state_mut().open_dialog("formatCells", json!({}));
    h.run_steps(6);
    h.get_by_role_and_label(egui::accesskit::Role::Tab, "Font").click();
    h.run_steps(2);
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Bold").click();
    h.run_steps(2);
    h.get_by_label("OK").click();
    h.run_steps(4);
    assert!(h.state().dialog.is_none(), "OK closes the dialog");
    let after = h.state_mut().run("cell.get", json!({"cell": "C5"})).unwrap()["style"].clone();
    assert_eq!(after["font"]["bold"], json!(false), "the Font page's explicit clear of bold is committed");
    assert_eq!(after["fill"], before["fill"], "the fill the Font page did not touch is kept");
}

#[test]
fn format_cells_close_button_writes_nothing() {
    let mut h = harness();
    h.state_mut().run("cell.set", json!({"cell": "C5", "input": "48200"})).unwrap();
    h.state_mut().run("selection.set", json!({"cell": "C5"})).unwrap();
    let undo_before = h.state().session.active().unwrap().undo.len();
    h.state_mut().open_dialog("formatCells", json!({}));
    h.run_steps(6);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Currency").click();
    h.run_steps(2);
    let rect = dialog_rect(&h, "formatCells");
    // The app's own window caption also has a Close button; take the one inside the dialog.
    let close =
        h.query_all_by(|n| n.label().as_deref() == Some("Close")).find(|n| rect.contains(n.rect().center())).expect("the dialog's own Close button");
    close.click();
    h.run_steps(4);
    assert!(h.state().dialog.is_none(), "the window's close button closes the dialog");
    let after = h.state_mut().run("cell.get", json!({"cell": "C5"})).unwrap();
    assert_eq!(after["style"]["num_fmt"], json!("General"), "the close button does not write the draft");
    assert_eq!(h.state().session.active().unwrap().undo.len(), undo_before, "the close button adds no undo step");
    let runs = h.state().session.journal.iter().filter(|(id, _)| id == "home.formatCells").count();
    assert_eq!(runs, 0, "the close button adds no command");
}

#[test]
fn format_cells_browsing_another_tab_is_not_an_edit() {
    let mut h = harness();
    h.state_mut().run("cell.set", json!({"cell": "C5", "input": "48200"})).unwrap();
    h.state_mut().run("cell.set", json!({"cell": "C6", "input": "39000"})).unwrap();
    h.state_mut().run("selection.set", json!({"cell": "C5"})).unwrap();
    h.state_mut().run("home.formatCells", json!({"style": {"font": {"bold": true}, "fill": {"pattern": "Solid", "fg": {"Rgb": 16773836}}}})).unwrap();
    h.state_mut().run("selection.set", json!({"cell": "C6"})).unwrap();
    h.state_mut()
        .run("home.formatCells", json!({"style": {"font": {"italic": true}, "fill": {"pattern": "Solid", "fg": {"Rgb": 13434879}}}}))
        .unwrap();
    h.state_mut().run("selection.set", json!({"range": "C5:C6"})).unwrap();
    let before5 = h.state_mut().run("cell.get", json!({"cell": "C5"})).unwrap()["style"].clone();
    let before6 = h.state_mut().run("cell.get", json!({"cell": "C6"})).unwrap()["style"].clone();
    let undo_before = h.state().session.active().unwrap().undo.len();

    h.state_mut().open_dialog("formatCells", json!({}));
    h.run_steps(6);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Currency").click();
    h.run_steps(2);
    // Look at the Font page without touching a control: that is browsing, not an edit.
    h.get_by_role_and_label(egui::accesskit::Role::Tab, "Font").click();
    h.run_steps(2);
    h.get_by_label("OK").click();
    h.run_steps(4);
    assert!(h.state().dialog.is_none(), "OK closes the dialog");
    let code = cella_engine::cmd::format::format_code_for("Currency");
    let after5 = h.state_mut().run("cell.get", json!({"cell": "C5"})).unwrap()["style"].clone();
    let after6 = h.state_mut().run("cell.get", json!({"cell": "C6"})).unwrap()["style"].clone();
    let mut expected5 = before5.clone();
    expected5["num_fmt"] = json!(code);
    let mut expected6 = before6.clone();
    expected6["num_fmt"] = json!(code);
    assert_eq!(after5, expected5, "browsing Font does not replace C5's font and fill");
    assert_eq!(after6, expected6, "browsing Font does not replace C6's font and fill");
    assert_eq!(h.state().session.active().unwrap().undo.len(), undo_before + 1, "the number format change is one undo step");
}

#[test]
fn format_cells_border_none_on_a_mixed_selection_clears_the_border() {
    let mut h = harness();
    h.state_mut().run("cell.set", json!({"cell": "C5", "input": "48200"})).unwrap();
    h.state_mut().run("cell.set", json!({"cell": "C6", "input": "39000"})).unwrap();
    h.state_mut().run("selection.set", json!({"cell": "C6"})).unwrap();
    h.state_mut().run("home.formatCells", json!({"range": "C6", "style": {"borders": {"top": {"style": "Thin"}}}})).unwrap();
    h.state_mut().run("selection.set", json!({"range": "C5:C6"})).unwrap();
    assert_eq!(h.state().session.active().unwrap().selection.active.a1(), "C5", "the mixed selection's active cell is C5");
    let before5 = h.state_mut().run("cell.get", json!({"cell": "C5"})).unwrap()["style"].clone();
    let before6 = h.state_mut().run("cell.get", json!({"cell": "C6"})).unwrap()["style"].clone();
    assert_eq!(before6["borders"]["top"]["style"], json!("Thin"), "C6 starts with a top border");
    let undo_before = h.state().session.active().unwrap().undo.len();

    h.state_mut().open_dialog("formatCells", json!({"tab": "Border"}));
    h.run_steps(6);
    h.get_by_label("None").click();
    h.run_steps(2);
    h.get_by_label("OK").click();
    h.run_steps(4);
    assert!(h.state().dialog.is_none(), "OK closes the dialog");
    let after5 = h.state_mut().run("cell.get", json!({"cell": "C5"})).unwrap()["style"].clone();
    let after6 = h.state_mut().run("cell.get", json!({"cell": "C6"})).unwrap()["style"].clone();
    assert_eq!(after5, before5, "C5 keeps its style");
    assert_eq!(after6["borders"]["top"]["style"], json!("None"), "the explicit Border None clears C6's top border");
    let undo_after = h.state().session.active().unwrap().undo.len();
    assert_eq!(undo_after, undo_before + 1, "clearing borders on the selection is one undo step");
    h.state_mut().run("edit.undo", json!({})).unwrap();
    assert_eq!(h.state_mut().run("cell.get", json!({"cell": "C6"})).unwrap()["style"], before6);
}

#[test]
fn a_long_sheet_name_keeps_the_format_title_close_button_reachable() {
    let mut h = harness();
    h.state_mut().run("sheet.rename", json!({"name": "季度销售看板与很长的表名测试一二三四五六七八九十甲乙丙丁戊己庚"})).unwrap();
    h.state_mut().open_dialog("formatCells", json!({}));
    h.run_steps(6);
    let rect = dialog_rect(&h, "formatCells");
    // The app's own window caption also has a Close button; take the one inside the dialog.
    let close =
        h.query_all_by(|n| n.label().as_deref() == Some("Close")).find(|n| rect.contains(n.rect().center())).expect("the dialog's own Close button");
    let close_rect = close.rect();
    assert!(rect.contains(close_rect.center()), "the close button stays inside the title bar: {close_rect:?} in {rect:?}");
    close.click();
    h.run_steps(4);
    assert!(h.state().dialog.is_none(), "the close button still closes the dialog");
}
