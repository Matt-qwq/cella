use super::Dialog;
use super::show::ok_cancel;

use serde_json::json;

use crate::SheetApp;
use crate::theme;
use egui::vec2;

/// One row of a list in a dialog: the label at the left, a full-width hover and, when selected,
/// the accent's soft fill with its dark ink. `Button::selectable` centres its text and fills the
/// whole row in the accent, which reads as a pressed button rather than a list selection.
fn list_row(ui: &mut egui::Ui, selected: bool, label: &str) -> bool {
    let t = theme::Tokens::get(ui.ctx());
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), egui::Sense::click());
    if selected {
        ui.painter().rect_filled(rect.shrink2(vec2(0.0, 1.0)), 4.0, t.accent_soft);
    } else if resp.hovered() {
        ui.painter().rect_filled(rect.shrink2(vec2(0.0, 1.0)), 4.0, t.hover);
    }
    ui.painter().text(
        egui::pos2(rect.left() + 8.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        theme::ui_font(13.0),
        // The fill says "selected"; the text stays body colour, which reads on both themes.
        t.text,
    );
    let info = label.to_string();
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, selected, info.clone()));
    resp.clicked()
}

pub(super) fn format_cells(app: &mut SheetApp, ui: &mut egui::Ui, d: &mut Dialog, confirm: &mut bool) {
    // `d.tab` stays the English name (it is what `open_dialog` and tests pass); only the drawn
    // labels are translated. The Fill tab is keyed by context: the Alignment tab's "Fill" is a
    // different word in some languages.
    let lang = app.ui.language;
    {
        let lang = app.ui.language;
        let entries = [
            ("Number", lang.tr("Number")),
            ("Alignment", lang.tr("Alignment")),
            ("Font", lang.tr("Font")),
            ("Border", lang.tr("Border")),
            ("Fill", lang.tr("Format Cells|Fill")),
            ("Protection", lang.tr("Protection")),
        ];
        let entries: Vec<(&str, &str)> = entries.iter().map(|(k, l)| (*k, *l)).collect();
        super::show::tabs(ui, &mut d.tab, &entries);
    }
    let mut st: cella_engine::model::Style = d.values.get("style").and_then(|v| serde_json::from_value(v.clone()).ok()).unwrap_or_default();
    let sample = app.session.active().and_then(|doc| doc.wb.active().map(|s| s.value(doc.selection.active))).unwrap_or_default();
    // The six tabs reserve one body height, so switching tabs swaps the controls without the
    // dialog changing size (Protection used to be less than half the height of Font).
    let body = 448.0;
    let top = ui.cursor().top();
    match d.tab.as_str() {
        "Number" => {
            let mut code = st.num_fmt.as_str().to_string();
            ui.columns(2, |cols| {
                cols[0].label(egui::RichText::new(lang.tr("Category:")).strong());
                cols[0].spacing_mut().interact_size.y = 20.0;
                for name in
                    ["General", "Number", "Currency", "Accounting", "Short Date", "Long Date", "Time", "Percentage", "Fraction", "Scientific", "Text"]
                {
                    let c = cella_engine::cmd::format::format_code_for(name).to_string();
                    if list_row(&mut cols[0], code == c, lang.tr(name)) {
                        code = c;
                    }
                }
                // Keyed by context: the sheet tab menu's "Sample" is not this dialog's preview.
                cols[1].label(egui::RichText::new(lang.tr("Format Cells|Sample")).strong());
                let preview = app.session.active().map(|doc| cella_engine::display::format(&sample, &code, &doc.wb).text).unwrap_or_default();
                cols[1].label(egui::RichText::new(preview).font(theme::ui_font(15.0)));
                cols[1].add_space(8.0);
                cols[1].label(lang.tr("Type (custom format code):"));
                cols[1].text_edit_singleline(&mut code);
                cols[1].spacing_mut().interact_size.y = 20.0;
                egui::ScrollArea::vertical().max_height(240.0).auto_shrink([false, true]).show(&mut cols[1], |ui| {
                    for c in [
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
                    ] {
                        if list_row(ui, code == c, c) {
                            code = c.to_string();
                        }
                    }
                });
            });
            st.num_fmt = cella_engine::model::NumFmt::new(&code);
        }
        "Alignment" => {
            use cella_engine::model::{HAlign, VAlign};
            ui.label(egui::RichText::new(lang.tr("Horizontal")).strong());
            ui.horizontal_wrapped(|ui| {
                for (h, n) in [
                    (HAlign::General, "General"),
                    (HAlign::Left, "Left"),
                    (HAlign::Center, "Center"),
                    (HAlign::Right, "Right"),
                    (HAlign::Fill, "Fill"),
                    (HAlign::Justify, "Justify"),
                    (HAlign::CenterAcross, "Center Across Selection"),
                    (HAlign::Distributed, "Distributed"),
                ] {
                    ui.radio_value(&mut st.align.h, h, lang.tr(n));
                }
            });
            ui.label(egui::RichText::new(lang.tr("Vertical")).strong());
            ui.horizontal_wrapped(|ui| {
                for (v, n) in [
                    (VAlign::Top, "Top"),
                    (VAlign::Center, "Center"),
                    (VAlign::Bottom, "Bottom"),
                    (VAlign::Justify, "Justify"),
                    (VAlign::Distributed, "Distributed"),
                ] {
                    ui.radio_value(&mut st.align.v, v, lang.tr(n));
                }
            });
            // Labels above their controls, the same rhythm as the form dialogs: egui's own
            // slider text sits after the control, which read as an unlabelled row.
            let mut indent = st.align.indent as f32;
            ui.label(lang.tr("Indent"));
            ui.add(egui::Slider::new(&mut indent, 0.0..=15.0));
            st.align.indent = indent as u8;
            let mut rot = if st.align.rotation == 255 { 0.0 } else { st.align.rotation as f32 };
            ui.label(lang.tr("Orientation (degrees)"));
            ui.add(egui::Slider::new(&mut rot, -90.0..=90.0));
            st.align.rotation = rot as i16;
            ui.checkbox(&mut st.align.wrap, lang.tr("Wrap text"));
            ui.checkbox(&mut st.align.shrink, lang.tr("Shrink to fit"));
        }
        "Font" => {
            ui.label(lang.tr("Font"));
            let combo = egui::ComboBox::from_id_salt("format_cells_font").selected_text(st.font.name.clone()).width(240.0).show_ui(ui, |ui| {
                for f in crate::fonts::families() {
                    ui.selectable_value(&mut st.font.name, f.clone(), f.clone());
                }
            });
            // The label is a sibling, not the combo's own text: name the control so assistive
            // technology (and the tests) can tell which box this is.
            combo.response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, true, lang.tr("Font")));
            // Keyed by context: Page Setup's "Size" is paper size, this one is type size.
            ui.label(lang.tr("Format Cells|Size"));
            ui.add(egui::Slider::new(&mut st.font.size, 6.0..=72.0));
            ui.horizontal(|ui| {
                ui.checkbox(&mut st.font.bold, lang.tr("Bold"));
                ui.checkbox(&mut st.font.italic, lang.tr("Italic"));
                ui.checkbox(&mut st.font.strike, lang.tr("Strikethrough"));
            });
            use cella_engine::model::{Underline, VertAlign};
            ui.horizontal(|ui| {
                for (u, n) in [
                    (Underline::None, "None"),
                    (Underline::Single, "Single"),
                    (Underline::Double, "Double"),
                    (Underline::SingleAccounting, "Single Accounting"),
                    (Underline::DoubleAccounting, "Double Accounting"),
                ] {
                    ui.radio_value(&mut st.font.underline, u, lang.tr(n));
                }
            });
            ui.horizontal(|ui| {
                ui.radio_value(&mut st.font.vert, VertAlign::Baseline, lang.tr("Normal"));
                ui.radio_value(&mut st.font.vert, VertAlign::Superscript, lang.tr("Superscript"));
                ui.radio_value(&mut st.font.vert, VertAlign::Subscript, lang.tr("Subscript"));
            });
            ui.label(lang.tr("Color:"));
            let colors = app.session.active().map(|doc| doc.wb.theme.colors).unwrap_or_default();
            if let Some(c) = crate::widgets::color_palette(ui, &colors, lang.tr("Automatic")) {
                st.font.color =
                    if c == "none" { cella_engine::model::Color::Auto } else { cella_engine::model::Color::from_hex(&c).unwrap_or_default() };
            }
        }
        "Border" => {
            use cella_engine::model::{BorderLine, BorderStyle};
            let line = BorderLine { style: BorderStyle::Thin, color: cella_engine::model::Color::Auto };
            ui.horizontal(|ui| {
                if ui.button(lang.tr("None")).clicked() {
                    st.borders = Default::default();
                }
                if ui.button(lang.tr("Format Cells|Outline")).clicked() {
                    st.borders.top = line;
                    st.borders.bottom = line;
                    st.borders.left = line;
                    st.borders.right = line;
                }
            });
            // Keyed by context: the Alignment tab's "Top" and "Left" are cell alignment, these are
            // the four border sides ("上框线 细线", not "靠上 细线").
            for (n, slot) in [
                ("Format Cells|Top", &mut st.borders.top),
                ("Format Cells|Bottom", &mut st.borders.bottom),
                ("Format Cells|Left", &mut st.borders.left),
                ("Format Cells|Right", &mut st.borders.right),
                ("Diagonal ↘", &mut st.borders.diag_down),
                ("Diagonal ↗", &mut st.borders.diag_up),
            ] {
                let n = lang.tr(n);
                ui.horizontal(|ui| {
                    ui.label(format!("{n}:"));
                    for (s, label) in [
                        (BorderStyle::None, "none"),
                        (BorderStyle::Thin, "thin"),
                        (BorderStyle::Medium, "medium"),
                        (BorderStyle::Thick, "thick"),
                        (BorderStyle::Dashed, "dashed"),
                        (BorderStyle::Dotted, "dotted"),
                        (BorderStyle::Double, "double"),
                    ] {
                        let label = lang.tr(label);
                        let response = ui.selectable_label(slot.style == s, label);
                        response
                            .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::SelectableLabel, ui.is_enabled(), format!("{n} {label}")));
                        if response.clicked() {
                            slot.style = s;
                        }
                    }
                });
            }
            let theme = app.session.active().map(|doc| &doc.wb.theme).cloned().unwrap_or_default();
            crate::border_preview::sample(ui, &st.borders, &theme);
        }
        "Fill" => {
            let colors = app.session.active().map(|doc| doc.wb.theme.colors).unwrap_or_default();
            ui.label(lang.tr("Background Color:"));
            if let Some(c) = crate::widgets::color_palette(ui, &colors, lang.tr("No Color")) {
                st.fill = if c == "none" {
                    Default::default()
                } else {
                    cella_engine::model::Fill::solid(cella_engine::model::Color::from_hex(&c).unwrap_or_default())
                };
            }
        }
        "Protection" => {
            ui.checkbox(&mut st.protection.locked, lang.tr("Locked"));
            ui.checkbox(&mut st.protection.hidden, lang.tr("Hidden"));
            ui.label(
                egui::RichText::new(
                    lang.tr("Locking cells or hiding formulas has no effect until you protect the worksheet (Review › Protect Sheet)."),
                )
                .small(),
            );
        }
        _ => {}
    }
    // Pad the body to the tallest tab so switching tabs does not resize the dialog.
    let used = (ui.min_rect().bottom() - top).max(0.0);
    if used < body {
        ui.allocate_space(vec2(0.0, body - used));
    }
    if let Ok(v) = serde_json::to_value(&st) {
        d.values.insert("style".into(), v);
    }
    let mut open = true;
    ok_cancel(ui, confirm, &mut open);
    if *confirm && let Some(style) = d.values.get("style").cloned() {
        app.run_or_alert("home.formatCells", json!({"style": style}));
    }
    if !open {
        app.dialog = None;
        *confirm = true; // closes
    }
}
