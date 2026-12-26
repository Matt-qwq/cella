use super::Dialog;
use super::show::tabs;

use crate::SheetApp;
use crate::theme;

/// The six Format Cells tabs. The shell owns the tab strip's place above the scrolling body; the
/// entries stay here with the dialog's words and keep the English tab keys that open_dialog uses.
pub(super) fn format_cells_tabs(ui: &mut egui::Ui, d: &mut Dialog) {
    let lang = crate::i18n::current(ui.ctx());
    let entries = [
        ("Number", lang.tr("Number")),
        ("Alignment", lang.tr("Alignment")),
        ("Font", lang.tr("Font")),
        ("Border", lang.tr("Border")),
        ("Fill", lang.tr("Format Cells|Fill")),
        ("Protection", lang.tr("Protection")),
    ];
    let entries: Vec<(&str, &str)> = entries.iter().map(|(k, l)| (*k, *l)).collect();
    tabs(ui, &mut d.tab, &entries);
}

/// One Current/Preview value: a single 18 px line truncated with an ellipsis when the amount is wider
/// than its column. Hovering shows the whole value; the full text is produced only while the tooltip
/// is open, so an ordinary frame pays for one displayed string and no tooltip copy.
fn value_label(ui: &mut egui::Ui, text: String, full: impl FnOnce() -> String) {
    // The built-in elided tooltip copies the full value on every elided frame; our own hover UI asks
    // for the full text only while a pointer is actually resting on the value.
    let label = egui::Label::new(egui::RichText::new(text).font(theme::ui_font(18.0))).truncate().show_tooltip_when_elided(false);
    ui.add(label).on_hover_ui(|ui| {
        ui.label(full());
    });
}

/// Draws only the current tab's body. The dialog shell owns the title and its selection address, the
/// fixed tab strip, the one scrolling body and the fixed OK/Cancel row. This updates the drafted
/// style in d.values every frame; OK sends it as one home.formatCells command, and Cancel never does.
pub(super) fn format_cells_body(app: &mut SheetApp, ui: &mut egui::Ui, d: &mut Dialog) {
    let lang = app.ui.language;
    let mut st: cella_engine::model::Style = d.values.get("style").and_then(|v| serde_json::from_value(v.clone()).ok()).unwrap_or_default();
    let sample = app.session.active().and_then(|doc| doc.wb.active().map(|s| s.value(doc.selection.active))).unwrap_or_default();
    // Non-number pages mark explicit actions (including same-value clears such as Border None or
    // Fill No Color) so the shell can commit them for a mixed selection. Browsing, expanding a
    // list and focusing a control do not mark anything.
    let mut other_touched = false;
    match d.tab.as_str() {
        "Number" => {
            let mut code = st.num_fmt.as_str().to_string();
            // Explicit user actions only: the shell's OK path decides whether to send just the
            // number format or a full draft, so opening, hovering, focusing and switching tabs
            // must not mark the number format as touched.
            let mut touched = false;
            // Current reads the sheet's format and never the draft: only Preview follows the code box
            // and the category rows. Both columns use the active cell's value and one 18 px size.
            let current_code = app
                .session
                .active()
                .and_then(|doc| doc.wb.active().map(|sh| doc.wb.styles.get(sh.style_id(doc.selection.active)).num_fmt.as_str().to_string()))
                .unwrap_or_else(|| st.num_fmt.as_str().to_string());
            let current = app.session.active().map(|doc| cella_engine::display::format(&sample, &current_code, &doc.wb).text).unwrap_or_default();
            let preview = app.session.active().map(|doc| cella_engine::display::format(&sample, &code, &doc.wb).text).unwrap_or_default();
            let tokens = theme::Tokens::get(ui.ctx());
            // The draft code stays a reference for the preview's hover text: only the strings being
            // displayed move into the labels, and hovering recomputes the full value instead of
            // copying it into a tooltip every frame.
            let code_for_hover = &code;

            let strip = egui::Frame::NONE.fill(tokens.hover).corner_radius(6.0).inner_margin(egui::Margin::symmetric(12, 12)).show(ui, move |ui| {
                ui.set_min_height(24.0);
                // 12 px of outer padding and 12 px either side of the centre rule: the column
                // spacing leaves the gap the painter draws the rule into.
                ui.spacing_mut().item_spacing.x = 24.0;
                ui.columns(2, move |cols| {
                    cols[0].horizontal(|ui| {
                        ui.label(egui::RichText::new(lang.tr("Format Cells|Current")).strong().color(tokens.text_dim));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            value_label(ui, current, || {
                                app.session
                                    .active()
                                    .map(|doc| cella_engine::display::format(&sample, &current_code, &doc.wb).text)
                                    .unwrap_or_default()
                            });
                        });
                    });
                    cols[1].horizontal(|ui| {
                        ui.label(egui::RichText::new(lang.tr("Preview")).strong().color(tokens.accent));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            value_label(ui, preview, || {
                                app.session
                                    .active()
                                    .map(|doc| cella_engine::display::format(&sample, code_for_hover, &doc.wb).text)
                                    .unwrap_or_default()
                            });
                        });
                    });
                });
            });
            let strip_rect = strip.response.rect;
            ui.painter().line_segment(
                [egui::pos2(strip_rect.center().x, strip_rect.top() + 12.0), egui::pos2(strip_rect.center().x, strip_rect.bottom() - 12.0)],
                egui::Stroke::new(1.0, tokens.separator),
            );
            ui.add_space(8.0);

            ui.columns(2, |cols| {
                cols[0].label(egui::RichText::new(lang.tr("Category:")).strong());
                for name in
                    ["General", "Number", "Currency", "Accounting", "Short Date", "Long Date", "Time", "Percentage", "Fraction", "Scientific", "Text"]
                {
                    let c = cella_engine::cmd::format::format_code_for(name).to_string();
                    let width = cols[0].available_width();
                    if crate::widgets::list_row(&mut cols[0], lang.tr(name), None, code == c, false, width).clicked() {
                        code = c;
                        touched = true;
                    }
                }
                // The shell's body scroll is the only scroll for the presets: none of them is hidden
                // behind a nested scroll of this page.
                cols[1].label(egui::RichText::new(lang.tr("Format code")).strong());
                let width = cols[1].available_width();
                let id = cols[1].make_persistent_id("format_cells_code");
                if crate::widgets::text_field(&mut cols[1], id, "Format code", &mut code, width, false).changed() {
                    touched = true;
                }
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
                    let width = cols[1].available_width();
                    if crate::widgets::list_row(&mut cols[1], c, None, code == c, false, width).clicked() {
                        code = c.to_string();
                        touched = true;
                    }
                }
            });
            if touched {
                d.format_number_touched = true;
            }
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
                    if ui.radio_value(&mut st.align.h, h, lang.tr(n)).clicked() {
                        other_touched = true;
                    }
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
                    if ui.radio_value(&mut st.align.v, v, lang.tr(n)).clicked() {
                        other_touched = true;
                    }
                }
            });
            // Labels above their controls, the same rhythm as the form dialogs: egui's own
            // slider text sits after the control, which read as an unlabelled row.
            // Sliders are drafts until the user edits them. Existing legal values outside the
            // slider's range (indent 250) and the vertical-text sentinel (rotation 255) must survive
            // a browse, and Edits clamping keeps a drag inside the range without touching a value
            // the user never moved.
            let mut indent = st.align.indent as f32;
            ui.label(lang.tr("Indent"));
            let response = ui.add(egui::Slider::new(&mut indent, 0.0..=15.0).clamping(egui::SliderClamping::Edits));
            if response.changed() {
                st.align.indent = indent as u8;
                other_touched = true;
            }
            let mut rot = if st.align.rotation == 255 { 0.0 } else { st.align.rotation as f32 };
            ui.label(lang.tr("Orientation (degrees)"));
            let response = ui.add(egui::Slider::new(&mut rot, -90.0..=90.0).clamping(egui::SliderClamping::Edits));
            if response.changed() {
                st.align.rotation = rot as i16;
                other_touched = true;
            }
            if ui.checkbox(&mut st.align.wrap, lang.tr("Wrap text")).changed() {
                other_touched = true;
            }
            if ui.checkbox(&mut st.align.shrink, lang.tr("Shrink to fit")).changed() {
                other_touched = true;
            }
        }
        "Font" => {
            ui.label(lang.tr("Font"));
            let mut picked_font = false;
            let combo = egui::ComboBox::from_id_salt("format_cells_font").selected_text(st.font.name.clone()).width(240.0).show_ui(ui, |ui| {
                for f in crate::fonts::families() {
                    if ui.selectable_value(&mut st.font.name, f.clone(), f.clone()).clicked() {
                        picked_font = true;
                    }
                }
            });
            if picked_font {
                other_touched = true;
            }
            // The label is a sibling, not the combo's own text: name the control so assistive
            // technology (and the tests) can tell which box this is.
            combo.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, lang.tr("Font")));
            // Keyed by context: Page Setup's "Size" is paper size, this one is type size.
            ui.label(lang.tr("Format Cells|Size"));
            let mut size = st.font.size;
            let response = ui.add(egui::Slider::new(&mut size, 6.0..=72.0).clamping(egui::SliderClamping::Edits));
            if response.changed() {
                st.font.size = size;
                other_touched = true;
            }
            ui.horizontal(|ui| {
                if ui.checkbox(&mut st.font.bold, lang.tr("Bold")).changed() {
                    other_touched = true;
                }
                if ui.checkbox(&mut st.font.italic, lang.tr("Italic")).changed() {
                    other_touched = true;
                }
                if ui.checkbox(&mut st.font.strike, lang.tr("Strikethrough")).changed() {
                    other_touched = true;
                }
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
                    if ui.radio_value(&mut st.font.underline, u, lang.tr(n)).clicked() {
                        other_touched = true;
                    }
                }
            });
            ui.horizontal(|ui| {
                if ui.radio_value(&mut st.font.vert, VertAlign::Baseline, lang.tr("Normal")).clicked() {
                    other_touched = true;
                }
                if ui.radio_value(&mut st.font.vert, VertAlign::Superscript, lang.tr("Superscript")).clicked() {
                    other_touched = true;
                }
                if ui.radio_value(&mut st.font.vert, VertAlign::Subscript, lang.tr("Subscript")).clicked() {
                    other_touched = true;
                }
            });
            ui.label(lang.tr("Color:"));
            let colors = app.session.active().map(|doc| doc.wb.theme.colors).unwrap_or_default();
            if let Some(c) = crate::widgets::color_palette(ui, &colors, lang.tr("Automatic")) {
                st.font.color =
                    if c == "none" { cella_engine::model::Color::Auto } else { cella_engine::model::Color::from_hex(&c).unwrap_or_default() };
                other_touched = true;
            }
        }
        "Border" => {
            use cella_engine::model::{BorderLine, BorderStyle};
            let line = BorderLine { style: BorderStyle::Thin, color: cella_engine::model::Color::Auto };
            ui.horizontal(|ui| {
                if ui.button(lang.tr("None")).clicked() {
                    st.borders = Default::default();
                    other_touched = true;
                }
                if ui.button(lang.tr("Format Cells|Outline")).clicked() {
                    st.borders.top = line;
                    st.borders.bottom = line;
                    st.borders.left = line;
                    st.borders.right = line;
                    other_touched = true;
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
                        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::RadioButton, ui.is_enabled(), format!("{n} {label}")));
                        if response.clicked() {
                            slot.style = s;
                            other_touched = true;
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
                other_touched = true;
            }
        }
        "Protection" => {
            if ui.checkbox(&mut st.protection.locked, lang.tr("Locked")).changed() {
                other_touched = true;
            }
            if ui.checkbox(&mut st.protection.hidden, lang.tr("Hidden")).changed() {
                other_touched = true;
            }
            ui.label(
                egui::RichText::new(
                    lang.tr("Locking cells or hiding formulas has no effect until you protect the worksheet (Review › Protect Sheet)."),
                )
                .small(),
            );
        }
        _ => {}
    }
    if other_touched {
        d.format_other_touched = true;
    }
    if let Ok(v) = serde_json::to_value(&st) {
        d.values.insert("style".into(), v);
    }
}
