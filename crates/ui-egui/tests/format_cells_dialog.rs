//! Format Cells ▸ Number: the current/preview columns, the shared format-code field, and edits
//! that stay in the dialog until OK.
//!
//! The cases use the real sales sample, whose C5 is 48200 with the code `"$"#,##0` and shows
//! `$48,200`. The design handoff calls for that value in the current and preview columns, with
//! Currency changing only the preview to `$48,200.00`.

use cella_engine::Session;
use cella_engine::core::CellRef;
use cella_engine::display::cell_text;
use cella_engine::model::Style;
use cella_ui_egui::SheetApp;
use egui::{Event, Key, Modifiers, Shape, accesskit::Role, vec2};
use egui_kittest::kittest::Queryable as _;
use serde_json::json;

type Harness = egui_kittest::Harness<'static, SheetApp>;

/// The sales sample with C5 active: 48200, code `"$"#,##0`, displayed as `$48,200`.
fn sales_harness() -> Harness {
    let mut session = Session::new();
    session.execute("file.new", json!({"sample": "sales"})).unwrap();
    session.execute("selection.set", json!({"cell": "C5"})).unwrap();
    let mut app = SheetApp::new(session, Default::default());
    // The assertions read the drawn text from its shapes; the subpixel path paints quads instead.
    app.ui.subpixel_text = false;
    let mut h = egui_kittest::Harness::builder().with_size(vec2(1200.0, 800.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            app.logic(ui.ctx());
            app.ui(ui);
        },
        app,
    );
    h.run_steps(6);
    h
}

fn open_number(h: &mut Harness) {
    open_tab(h, "Number");
}

fn open_tab(h: &mut Harness, tab: &str) {
    h.state_mut().open_dialog("formatCells", json!({"tab": tab}));
    h.run_steps(4);
}

fn style_of(h: &Harness, a1: &str) -> Style {
    let d = h.state().session.active().unwrap();
    let sh = d.wb.active().unwrap();
    d.wb.styles.get(sh.style_id(CellRef::parse(a1).unwrap())).clone()
}

fn shown(h: &Harness, a1: &str) -> String {
    let d = h.state().session.active().unwrap();
    cell_text(&d.wb, d.wb.active().unwrap(), CellRef::parse(a1).unwrap())
}

fn undo_len(h: &Harness) -> usize {
    h.state().session.active().unwrap().undo.len()
}

fn dirty(h: &Harness) -> bool {
    h.state().session.active().unwrap().is_dirty()
}

/// The point sizes of the drawn text shapes carrying `text`.
fn text_sizes(h: &Harness, text: &str) -> Vec<f32> {
    h.output()
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            Shape::Text(t) if t.galley.job.text == text => t.galley.job.sections.first().map(|section| section.format.font_id.size),
            _ => None,
        })
        .collect()
}

const CATEGORIES: [&str; 11] =
    ["General", "Number", "Currency", "Accounting", "Short Date", "Long Date", "Time", "Percentage", "Fraction", "Scientific", "Text"];

const PRESETS: [&str; 16] = [
    "0",
    "0.00",
    "#,##0",
    "#,##0.00",
    "#,##0;[Red]-#,##0",
    "0%",
    "0.00%",
    "0.00E+00",
    "# ?/?",
    "m/d/yyyy",
    "d-mmm-yy",
    "mmmm d, yyyy",
    "h:mm AM/PM",
    "h:mm:ss",
    "[h]:mm:ss",
    "@",
];

/// The accessibility blocker: the format-code box was a bare TextEdit with no name. It is now the
/// shared field, 22 px tall, named with the visible `Format code` label and holding the cell's code.
#[test]
fn the_format_code_field_is_named_and_is_the_shared_22px_field() {
    let mut h = sales_harness();
    open_number(&mut h);
    // Unlike run_steps, run() runs the harness accessibility check: an unnamed field fails here.
    h.run();
    let field = h.get_by_role_and_label(Role::TextInput, "Format code");
    assert!((field.rect().height() - 22.0).abs() < 0.01, "the shared text_field is CONTROL_H tall, got {}", field.rect().height());
    assert!(h.get_all_by_role(Role::TextInput).any(|n| n.value().as_deref() == Some("\"$\"#,##0")), "the dialog shows the cell's own format code");
}

/// Opening the Number tab shows the active cell's real amount in both columns (the same example and
/// the same 18 px size). Choosing a category changes only the preview; the current column keeps the
/// cell's format.
#[test]
fn the_number_tab_shows_current_and_preview_and_currency_only_changes_the_preview() {
    let mut h = sales_harness();
    open_number(&mut h);
    assert!(h.query_by_label("Current").is_some(), "the current column is labelled");
    assert!(h.query_by_label("Preview").is_some(), "the preview column is labelled");
    assert_eq!(h.query_all_by_label("$48,200").count(), 2, "both columns open on the active cell's amount: {:?}", text_sizes(&h, "$48,200"));

    h.get_by_role_and_label(Role::Button, "Currency").click();
    h.run_steps(3);
    assert_eq!(h.query_all_by_label("$48,200").count(), 1, "Current keeps the cell's real amount");
    assert!(h.query_by_label("$48,200.00").is_some(), "Preview shows the chosen Currency code's output");

    let current_label = h.get_by_label("Current").rect();
    let preview_label = h.get_by_label("Preview").rect();
    assert!(
        (current_label.center().y - preview_label.center().y).abs() < 1.0,
        "Current and Preview share a row: {current_label:?} vs {preview_label:?}"
    );
    assert!(current_label.right() < preview_label.left(), "Current is the left column, Preview the right");

    let current_value = h.get_by_label("$48,200").rect();
    let preview_value = h.get_by_label("$48,200.00").rect();
    assert!((current_value.center().y - preview_value.center().y).abs() < 1.0, "the two amounts share a row");
    assert!(current_value.left() > current_label.left() && preview_value.left() > preview_label.left(), "each amount follows its label");
    assert!(current_value.right() < preview_value.left(), "each amount stays in its own column");

    for text in ["$48,200", "$48,200.00"] {
        let sizes = text_sizes(&h, text);
        assert!(sizes.iter().any(|size| (*size - 18.0).abs() < 0.01), "{text} is drawn at 18 px, got {sizes:?}");
    }
}

/// Typing a draft code updates the preview; the current column, the cell and the workbook stay as
/// they were, with no undo step and no dirty mark.
#[test]
fn typing_a_code_changes_only_the_preview() {
    let mut h = sales_harness();
    open_number(&mut h);
    let before_style = style_of(&h, "C5");
    let before_display = shown(&h, "C5");
    let before_undo = undo_len(&h);
    let before_dirty = dirty(&h);

    h.get_by_role_and_label(Role::TextInput, "Format code").click();
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.run_steps(1);
    for c in "0.00".chars() {
        h.input_mut().events.push(Event::Text(c.to_string()));
        h.run_steps(2);
    }
    h.run_steps(2);

    assert!(h.query_by_label("$48,200").is_some(), "Current keeps the cell's real amount");
    assert!(h.query_by_label("48200.00").is_some(), "Preview follows the typed code");
    assert_eq!(style_of(&h, "C5").num_fmt.as_str(), before_style.num_fmt.as_str(), "the sheet style is untouched");
    assert_eq!(shown(&h, "C5"), before_display, "the cell still shows its real amount");
    assert_eq!(undo_len(&h), before_undo, "previewing adds no undo step");
    assert_eq!(dirty(&h), before_dirty, "previewing does not dirty the workbook");
}

/// Cancel drops the draft: the cell's format, its display, the undo stack and the dirty state are
/// exactly as they were before the dialog opened.
#[test]
fn cancel_closes_without_writing_the_preview_or_adding_an_undo_step() {
    let mut h = sales_harness();
    open_number(&mut h);
    let before_style = style_of(&h, "C5");
    let before_display = shown(&h, "C5");
    let before_undo = undo_len(&h);
    let before_dirty = dirty(&h);

    h.get_by_role_and_label(Role::Button, "Currency").click();
    h.run_steps(3);
    assert!(h.query_by_label("$48,200.00").is_some(), "the preview shows the draft currency format");

    h.get_by_label("Cancel").click();
    h.run_steps(4);
    assert!(h.state().dialog.is_none(), "Cancel closes the dialog");
    assert_eq!(style_of(&h, "C5").num_fmt.as_str(), before_style.num_fmt.as_str(), "Cancel does not write the draft");
    assert_eq!(shown(&h, "C5"), before_display, "the cell keeps its display");
    assert_eq!(undo_len(&h), before_undo, "Cancel adds no undo step");
    assert_eq!(dirty(&h), before_dirty, "Cancel leaves the dirty state alone");
}

/// OK commits the draft exactly once: one undo entry, one command's effect, and one undo restores
/// the original code and display.
#[test]
fn ok_commits_the_draft_once_and_one_undo_restores_the_cells_format() {
    let mut h = sales_harness();
    open_number(&mut h);
    let before_code = style_of(&h, "C5").num_fmt.as_str().to_string();
    let before_display = shown(&h, "C5");
    let before_undo = undo_len(&h);

    h.get_by_role_and_label(Role::Button, "Currency").click();
    h.run_steps(3);
    assert_eq!(shown(&h, "C5"), before_display, "the preview has not touched the cell");

    h.get_by_label("OK").click();
    h.run_steps(4);
    assert!(h.state().dialog.is_none(), "OK closes the dialog");
    assert_eq!(style_of(&h, "C5").num_fmt.as_str(), "\"$\"#,##0.00", "OK applies the chosen code");
    assert_eq!(shown(&h, "C5"), "$48,200.00", "the cell shows the new format");
    assert_eq!(undo_len(&h), before_undo + 1, "OK is a single undo step");

    h.state_mut().run("edit.undo", json!({})).unwrap();
    h.run_steps(3);
    assert_eq!(style_of(&h, "C5").num_fmt.as_str(), before_code.as_str(), "one undo restores the old code");
    assert_eq!(shown(&h, "C5"), before_display, "one undo restores the old display");
    assert_eq!(undo_len(&h), before_undo, "the undo stack is back where it started");
}

/// Every category and every preset code stays on the Number tab; the preset list no longer has its
/// own scroll area, so all of it is reachable through the dialog's one body scroll.
#[test]
fn the_number_tab_keeps_every_category_and_preset_code() {
    let mut h = sales_harness();
    open_number(&mut h);
    for name in CATEGORIES {
        assert!(h.query_all_by_role_and_label(Role::Button, name).next().is_some(), "the Number tab keeps the {name} category");
    }
    for code in PRESETS {
        assert!(h.query_all_by_role_and_label(Role::Button, code).next().is_some(), "the Number tab keeps the {code} preset");
    }
}

/// A long value stays on one 18 px line in its own column instead of wrapping and pushing the code
/// field down; hovering the shortened label shows the whole text.
#[test]
fn long_values_stay_one_line_and_hover_shows_the_whole_value() {
    let mut h = sales_harness();
    let long = "A deliberately long value that would wrap into several lines and push the format code field out of the Number page";
    h.state_mut().run("cell.set", json!({"cell": "C5", "input": long})).unwrap();
    h.run_steps(2);
    open_number(&mut h);
    let expected = {
        let d = h.state().session.active().unwrap();
        let sh = d.wb.active().unwrap();
        cella_engine::display::format(&sh.value(CellRef::parse("C5").unwrap()), "\"$\"#,##0", &d.wb).text
    };
    assert!(expected.chars().count() > 80, "the example is longer than either column: {expected}");

    let prefix = "A deliberately long value";
    // The formula bar above the dialog shows the same text; only the dialog's own nodes (from the
    // Current/Preview row down) belong to this assertion.
    let header_top = h.get_by_label("Current").rect().top();
    let in_dialog = |rect: egui::Rect| rect.top() >= header_top - 8.0;
    let values: Vec<egui::Rect> = h.query_all_by_label_contains(prefix).map(|n| n.rect()).filter(|r| in_dialog(*r)).collect();
    assert_eq!(values.len(), 2, "Current and Preview both hold the long value: {values:?}");
    for rect in &values {
        assert!(rect.height() < 40.0, "the value stays on one line: {rect:?}");
        assert!(rect.width() < 240.0, "the value is held to its own column: {rect:?}");
    }
    let full_before = h.query_all_by_label(&expected).map(|n| n.rect()).filter(|r| in_dialog(*r)).count();
    assert_eq!(full_before, 2, "both elided labels still expose the whole value to assistive technology");

    h.ctx.all_styles_mut(|s| s.interaction.tooltip_delay = 0.0);
    h.hover_at(values[0].center());
    h.run_steps(3);
    let full_after = h.query_all_by_label(&expected).map(|n| n.rect()).filter(|r| in_dialog(*r)).count();
    assert!(full_after > full_before, "hovering an elided value shows the full text in a tooltip");
}

fn dialog_style(h: &Harness) -> Style {
    serde_json::from_value(h.state().dialog.as_ref().expect("the format dialog").values["style"].clone()).expect("the draft style")
}

/// Merely opening and moving between tabs keeps the cell's legal original values: the Font size
/// slider must not clamp 409 pt to 72, and the Alignment sliders must not clamp indent 250 or turn
/// the vertical-text sentinel (rotation 255) into 0.
#[test]
fn browsing_font_and_alignment_tabs_keeps_legal_original_values() {
    let mut h = sales_harness();
    h.state_mut()
        .run("home.formatCells", json!({"range": "C5", "style": {"font": {"size": 409.0}, "align": {"indent": 250, "rotation": 255}}}))
        .unwrap();
    h.run_steps(2);

    h.state_mut().open_dialog("formatCells", json!({"tab": "Font"}));
    h.run_steps(4);
    assert_eq!(dialog_style(&h).font.size, 409.0, "opening the Font tab must not clamp 409 pt to 72");

    h.get_by_label("Alignment").click();
    h.run_steps(3);
    let draft = dialog_style(&h);
    assert_eq!(draft.align.indent, 250, "opening the Alignment tab must not clamp indent 250 to 15");
    assert_eq!(draft.align.rotation, 255, "opening the Alignment tab must keep the vertical-text sentinel");
    assert_eq!(draft.font.size, 409.0, "moving tabs must not clamp the Font size");

    h.get_by_label("Font").click();
    h.run_steps(3);
    let draft = dialog_style(&h);
    assert_eq!(draft.font.size, 409.0, "returning to the Font tab must not clamp the original size");
    assert_eq!(draft.align.indent, 250);
    assert_eq!(draft.align.rotation, 255);
}

/// A same-value clear is still an explicit action: on a mixed selection the active cell's fill is
/// already None, so only clicking No Color can tell the shell to apply that clear to the others.
#[test]
fn explicit_fill_no_color_commits_on_a_mixed_selection() {
    let mut h = sales_harness();
    h.state_mut().run("home.fillColor", json!({"range": "C5", "color": "none"})).unwrap();
    h.state_mut().run("home.fillColor", json!({"range": "C6", "color": "#FF0000"})).unwrap();
    h.state_mut().run("selection.set", json!({"range": "C5:C6", "active": "C5"})).unwrap();
    h.run_steps(2);
    assert_ne!(style_of(&h, "C6").fill, Default::default(), "setup: C6 carries a fill");

    open_tab(&mut h, "Fill");
    h.get_by_role_and_label(Role::Button, "No Color").click();
    h.run_steps(2);
    h.get_by_label("OK").click();
    h.run_steps(4);
    assert!(h.state().dialog.is_none(), "OK closes the dialog");
    assert_eq!(style_of(&h, "C6").fill, Default::default(), "the mixed selection's fill is explicitly cleared");
}

/// The same rule for Font ▸ Automatic: the active cell's font colour is already Automatic, so a
/// same-value click has to mark the clear explicitly or the mixed selection keeps its colour.
#[test]
fn explicit_font_automatic_commits_on_a_mixed_selection() {
    let mut h = sales_harness();
    h.state_mut().run("home.fontColor", json!({"range": "C5", "color": "auto"})).unwrap();
    h.state_mut().run("home.fontColor", json!({"range": "C6", "color": "#C00000"})).unwrap();
    h.state_mut().run("selection.set", json!({"range": "C5:C6", "active": "C5"})).unwrap();
    h.run_steps(2);
    assert_ne!(style_of(&h, "C6").font.color, cella_engine::model::Color::Auto, "setup: C6 carries a font colour");

    open_tab(&mut h, "Font");
    h.get_by_role_and_label(Role::Button, "Automatic").click();
    h.run_steps(2);
    h.get_by_label("OK").click();
    h.run_steps(4);
    assert!(h.state().dialog.is_none(), "OK closes the dialog");
    assert_eq!(style_of(&h, "C6").font.color, cella_engine::model::Color::Auto, "Automatic explicitly clears the mixed selection's font colour");
}

/// The new captions follow the interface language: Current becomes 当前, Preview 预览, and the
/// shared field is named 格式代码.
#[test]
fn the_number_tab_captions_follow_the_interface_language() {
    let mut h = sales_harness();
    h.state_mut().run("app.language.set", json!({"language": "zh"})).unwrap();
    h.run_steps(2);
    open_number(&mut h);
    assert!(h.query_by_label("当前").is_some(), "the current column is translated");
    assert!(h.query_by_label("预览").is_some(), "the preview column is translated");
    assert!(h.query_by_role_and_label(Role::TextInput, "格式代码").is_some(), "the code field's accessible name is translated");
}
