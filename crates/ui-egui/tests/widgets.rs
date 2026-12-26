//! Ribbon widget paint tests, using egui's bundled fonts on every platform.

use cella_ui_egui::{icons::Icon, theme, widgets};
use egui::{FontDefinitions, FontFamily, Rect, Shape, pos2, vec2};

fn render_big_button(label: &str, dropdown: bool) -> (Rect, Vec<Shape>) {
    let ctx = egui::Context::default();
    let mut fonts = FontDefinitions::default();
    let proportional = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    fonts.families.insert(FontFamily::Name(theme::UI.into()), proportional);
    ctx.set_fonts(fonts);
    let mut rect = Rect::NOTHING;
    let mut output = ctx
        .run_ui(egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 200.0))), ..Default::default() }, |ui| {
            rect = widgets::big_button(ui, Icon::More, label, "test button", dropdown).rect
        });
    output.textures_delta.clear();
    (rect, output.shapes.into_iter().map(|shape| shape.shape).collect())
}

#[test]
fn big_dropdown_paints_chevron_beside_final_label_line() {
    for label in ["Paste", "Conditional\nFormatting", "Longer first line\nGo"] {
        let (rect, shapes) = render_big_button(label, true);
        let texts: Vec<_> = shapes.iter().filter_map(|shape| if let Shape::Text(text) = shape { Some(text) } else { None }).collect();
        assert_eq!(texts.iter().map(|text| text.galley.job.text.as_str()).collect::<Vec<_>>(), label.split('\n').collect::<Vec<_>>());
        let paths: Vec<_> = shapes.iter().filter_map(|shape| if let Shape::Path(path) = shape { Some(path) } else { None }).collect();
        assert_eq!(paths.len(), 1, "dropdown indicator must be painted independently of font glyphs");
        let chevron = paths[0];
        assert_eq!(chevron.points.len(), 3);
        assert!(chevron.points[0].x < chevron.points[1].x && chevron.points[1].x < chevron.points[2].x);
        assert!(chevron.points[1].y > chevron.points[0].y && chevron.points[1].y > chevron.points[2].y);
        let last = texts.last().unwrap();
        let last_rect = last.galley.rect.translate(last.pos.to_vec2());
        assert!(chevron.points[0].x > last_rect.right(), "arrow must not overlap the label");
        assert!((chevron.points[1].y - last_rect.center().y).abs() < 3.0, "arrow must align with the final line");
        assert!(rect.right() - chevron.points[2].x >= 6.0, "button must reserve space for the arrow and padding");
        assert!(last_rect.left() - rect.left() >= 6.0);
        assert!(((last_rect.left() + chevron.points[2].x) / 2.0 - rect.center().x).abs() < 2.0, "label and arrow must be centered together");
        for text in texts.iter().take(texts.len() - 1) {
            let text_rect = text.galley.rect.translate(text.pos.to_vec2());
            assert!((text_rect.center().x - rect.center().x).abs() < 0.01, "earlier lines remain centered");
        }
    }
}

#[test]
fn big_button_without_dropdown_keeps_centered_labels_and_width() {
    for label in ["Paste", "Conditional\nFormatting"] {
        let (rect, shapes) = render_big_button(label, false);
        assert!(!shapes.iter().any(|shape| matches!(shape, Shape::Path(_))), "plain button must not paint an arrow");
        let mut widest: f32 = 0.0;
        for shape in shapes {
            if let Shape::Text(text) = shape {
                let text_rect = text.galley.rect.translate(text.pos.to_vec2());
                assert!((text_rect.center().x - rect.center().x).abs() < 0.01);
                widest = widest.max(text_rect.width());
            }
        }
        assert!((rect.width() - (widest + 12.0).max(44.0)).abs() < 0.01);
    }
}

/// One visible field is one input node: the hover wrapper must not publish a second, unnamed
/// TextInput beside the real TextEdit, which is the node a screen reader (and kittest) acts on.
#[test]
fn a_text_field_publishes_one_named_input_with_its_value() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable as _;

    // The bare harness has no SheetApp to scan and install the theme fonts, and the first frame
    // draws before any post-build setup: give the UI family the default proportional faces inside
    // the frame, then let the next frame draw the field.
    let mut fonts_ready = false;
    let mut h = egui_kittest::Harness::builder().with_size(vec2(320.0, 80.0)).build_ui_state(
        move |ui, text: &mut String| {
            if !fonts_ready {
                let mut fonts = FontDefinitions::default();
                let proportional = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
                fonts.families.insert(FontFamily::Name(theme::UI.into()), proportional);
                ui.ctx().set_fonts(fonts);
                fonts_ready = true;
                return;
            }
            ui.spacing_mut().interact_size.y = 22.0;
            widgets::text_field(ui, egui::Id::unique("widgets_text_field_test"), "Field name:", text, 200.0, false);
        },
        "typed value".to_owned(),
    );
    // Draw the field after the font frame, then let run() (unlike run_steps) also run the
    // harness's accessibility check: an unnamed input node would fail this test outright.
    h.run_steps(3);
    h.run();
    let field = h.get_by_role_and_label(Role::TextInput, "Field name");
    assert_eq!(field.value().as_deref(), Some("typed value"), "the named node is the real text edit");
    assert!((field.rect().height() - 22.0).abs() < 0.01, "the field's accessible box stays CONTROL_H tall, got {}", field.rect().height());
    assert_eq!(h.get_all_by_role(Role::TextInput).count(), 1, "the hover wrapper publishes no second input node");
}

/// The ring follows the real TextEdit's focus, and the hover tint stays under the value: the unioned
/// response carries the wrapper's id, so asking it after the union lost the accent ring, and
/// painting the tint after the TextEdit covered the text.
#[test]
fn a_focused_text_field_has_an_accent_ring_and_keeps_its_text_on_top() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable as _;

    let mut fonts_ready = false;
    let mut h = egui_kittest::Harness::builder().with_size(vec2(320.0, 80.0)).build_ui_state(
        move |ui, text: &mut String| {
            if !fonts_ready {
                let mut fonts = FontDefinitions::default();
                let proportional = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
                fonts.families.insert(FontFamily::Name(theme::UI.into()), proportional);
                ui.ctx().set_fonts(fonts);
                fonts_ready = true;
                return;
            }
            ui.spacing_mut().interact_size.y = 22.0;
            widgets::text_field(ui, egui::Id::unique("widgets_text_field_focus_test"), "Field name:", text, 200.0, false);
        },
        "typed value".to_owned(),
    );
    h.run_steps(3);
    h.get_by_role_and_label(Role::TextInput, "Field name").click();
    h.run_steps(3);

    let t = theme::Tokens::get(&h.ctx);
    let shapes: Vec<_> = h.output().shapes.iter().collect();
    assert!(
        shapes.iter().any(|s| matches!(&s.shape, Shape::Rect(r) if r.stroke.width == 1.0 && r.stroke.color == t.accent)),
        "a focused field draws the accent ring"
    );
    let text = shapes.iter().position(|s| matches!(&s.shape, Shape::Text(g) if g.galley.job.text == "typed value"));
    let fill = shapes.iter().position(|s| matches!(&s.shape, Shape::Rect(r) if r.fill == t.hover && r.rect.width() > 150.0));
    assert!(text.is_some(), "the field draws its value");
    assert!(fill.is_some(), "a focused field is hot and tinted");
    assert!(fill < text, "the tint is painted under the value, not over it");
}

/// The Comments pane's Delete is a destructive row action: it stays a named compact button and
/// reports when it is disabled. Two buttons share the label so one harness proves both states.
#[test]
fn a_danger_button_keeps_its_name_and_reports_when_it_is_disabled() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT as _, Queryable as _};

    let mut h = egui_kittest::Harness::builder().with_size(vec2(320.0, 80.0)).build_ui_state(
        |ui, _: &mut ()| {
            widgets::danger_button_compact(ui, "Delete", true);
            widgets::danger_button_compact(ui, "Delete", false);
        },
        (),
    );
    h.run_steps(3);
    let buttons: Vec<_> = h.query_all_by_role_and_label(Role::Button, "Delete").collect();
    assert_eq!(buttons.len(), 2, "both buttons publish the label as their accessible name");
    assert_eq!(buttons.iter().filter(|b| b.accesskit_node().is_disabled()).count(), 1, "the disabled button says so");
    assert_eq!(buttons.iter().filter(|b| !b.accesskit_node().is_disabled()).count(), 1, "the enabled button stays actionable");
}

/// The enabled danger button paints [`theme::Tokens::danger`]; disabled it keeps the family's dim
/// ink. Reading the drawn galleys is the same check the ribbon tests make on their rows.
#[test]
fn a_danger_button_paints_danger_only_while_it_can_run() {
    let ctx = egui::Context::default();
    ctx.set_visuals(egui::Visuals::light());
    let mut output =
        ctx.run_ui(egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(320.0, 80.0))), ..Default::default() }, |ui| {
            widgets::danger_button_compact(ui, "Delete", true);
            widgets::danger_button_compact(ui, "Delete", false);
        });
    output.textures_delta.clear();
    let mut inks: Vec<(f32, egui::Color32)> = output
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            Shape::Text(text) if text.galley.job.text == "Delete" => {
                text.galley.job.sections.first().map(|section| (text.pos.y, section.format.color))
            }
            _ => None,
        })
        .collect();
    inks.sort_by(|a, b| a.0.total_cmp(&b.0));
    let t = theme::Tokens::light();
    assert_eq!(inks.iter().map(|(_, ink)| *ink).collect::<Vec<_>>(), vec![t.danger, t.text_dim]);
}
