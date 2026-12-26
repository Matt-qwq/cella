use super::Dialog;
use super::show::ok_cancel;

use egui::{Color32, Key, Sense, Stroke, StrokeKind, vec2};
use serde_json::{Value as Json, json};

use crate::SheetApp;
use crate::icons::{self, Icon};
use crate::theme;

/// Every chart type the All Charts tab offers: `(type, subtype, label)` for `insert.chart`.
const ALL_CHARTS: [(&str, &str, &str); 20] = [
    ("column", "", "Clustered Column"),
    ("column", "stacked", "Stacked Column"),
    ("column", "stacked100", "100% Stacked Column"),
    ("bar", "", "Clustered Bar"),
    ("bar", "stacked", "Stacked Bar"),
    ("bar", "stacked100", "100% Stacked Bar"),
    ("line", "", "Line"),
    ("line", "markers", "Line with Markers"),
    ("line", "stacked", "Stacked Line"),
    ("pie", "", "Pie"),
    ("doughnut", "", "Doughnut"),
    ("area", "", "Area"),
    ("area", "stacked", "Stacked Area"),
    ("scatter", "", "Scatter"),
    ("scatter", "lines", "Scatter with Lines"),
    ("radar", "", "Radar"),
    ("histogram", "", "Histogram"),
    ("waterfall", "", "Waterfall"),
    ("funnel", "", "Funnel"),
    ("combo", "", "Combo"),
];

/// Every chart type the Insert Chart dialog offers.
fn chart_choices() -> Vec<(String, String, String)> {
    ALL_CHARTS.iter().map(|(t, s, l)| (t.to_string(), s.to_string(), l.to_string())).collect()
}

/// Selects entry `i` of the chart list: OK inserts it.
pub(super) fn select_chart(d: &mut Dialog, i: usize) {
    let Some((t, sub, _)) = chart_choices().into_iter().nth(i) else { return };
    d.list_index = i;
    d.values.insert("type".into(), json!(t));
    d.values.insert("subtype".into(), json!(sub));
}

fn chart_icon(t: &str) -> Icon {
    match t {
        "column" | "bar" | "histogram" | "waterfall" | "funnel" | "combo" => Icon::ChartBar,
        "line" | "area" | "radar" => Icon::ChartLine,
        "pie" | "doughnut" => Icon::ChartPie,
        "scatter" | "bubble" => Icon::ChartScatter,
        _ => Icon::Chart,
    }
}

pub(super) fn insert_chart(app: &mut SheetApp, ui: &mut egui::Ui, d: &mut Dialog, confirm: &mut bool, open: &mut bool) {
    let choices = chart_choices();
    let t = crate::theme::Tokens::get(ui.ctx());
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(190.0);
            egui::ScrollArea::vertical().id_salt("chart_choices").max_height(300.0).show(ui, |ui| {
                for (i, (kind, _, label)) in choices.iter().enumerate() {
                    let resp = ui
                        .horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
                            icons::paint(ui.painter(), r.shrink(2.0), chart_icon(kind), t.text);
                            ui.selectable_label(i == d.list_index, crate::widgets::tr(ui, label.as_str()))
                        })
                        .inner;
                    if resp.clicked() {
                        select_chart(d, i);
                    }
                    if resp.double_clicked() {
                        select_chart(d, i);
                        *confirm = true;
                    }
                }
            });
        });
        ui.add_space(12.0);
        ui.vertical(|ui| {
            let label = choices.get(d.list_index).map(|c| c.2.clone()).unwrap_or_default();
            ui.strong(crate::widgets::tr(ui, &label));
            let (rect, _) = ui.allocate_exact_size(vec2(360.0, 216.0), Sense::hover());
            ui.painter().rect_filled(rect, 2.0, Color32::WHITE);
            ui.painter().rect_stroke(rect, 2.0, Stroke::new(1.0, t.separator), StrokeKind::Inside);
            let params = json!({"type": d.values.get("type").cloned().unwrap_or(Json::Null), "subtype": d.values.get("subtype").cloned().unwrap_or(Json::Null), "placeholderTitle": crate::widgets::tr(ui, "Chart Title")});
            if let Some(doc) = app.session.active()
                && let Ok((sheet, chart)) = cella_engine::cmd::insert::build_chart(&app.session, &params)
            {
                crate::chartview::paint_chart(ui.painter(), rect, &doc.wb, sheet, &chart, Some(&app.text));
            }
        });
    });
    ok_cancel(ui, confirm, open);
    if *confirm {
        *confirm = false;
        let params =
            json!({"type": d.values.get("type").cloned().unwrap_or(Json::Null), "subtype": d.values.get("subtype").cloned().unwrap_or(Json::Null)});
        match app.run("insert.chart", params) {
            Ok(r) => {
                // The new chart is selected, as after inserting any object.
                app.selected_chart = r.get("chart").and_then(Json::as_u64).and_then(|id| u32::try_from(id).ok());
                *open = false;
            }
            Err(e) => app.message = Some((d.title.clone(), crate::clean_error(&e))),
        }
    }
}

pub(super) fn select_data(app: &mut SheetApp, ui: &mut egui::Ui, d: &mut Dialog, confirm: &mut bool, open: &mut bool) {
    let text = |d: &Dialog, k: &str| d.values.get(k).and_then(Json::as_str).unwrap_or("").to_string();
    let edit = |ui: &mut egui::Ui, d: &mut Dialog, key: &str, label: &str| {
        ui.label(crate::widgets::tr(ui, label));
        let mut v = text(d, key);
        if ui.add(egui::TextEdit::singleline(&mut v).desired_width(420.0)).changed() {
            d.values.insert(key.into(), json!(v));
        }
    };
    edit(ui, d, "range", "Chart data range:");
    ui.add_space(6.0);
    ui.strong(crate::widgets::tr(ui, "Legend Entries (Series)"));
    let names: Vec<String> =
        d.values.get("names").and_then(Json::as_array).map(|a| a.iter().map(|n| n.as_str().unwrap_or("").to_string()).collect()).unwrap_or_default();
    let mut remove: Vec<u64> =
        d.values.get("remove").and_then(Json::as_array).map(|a| a.iter().filter_map(Json::as_u64).collect()).unwrap_or_default();
    let kept = names.len().saturating_sub(remove.len());
    egui::ScrollArea::vertical().id_salt("series").max_height(160.0).show(ui, |ui| {
        for (i, name) in names.iter().enumerate() {
            let i = i as u64;
            let removed = remove.contains(&i);
            ui.horizontal(|ui| {
                let label = if name.is_empty() { crate::widgets::tr(ui, "Series{n}").replace("{n}", &(i + 1).to_string()) } else { name.clone() };
                ui.label(if removed { egui::RichText::new(label).strikethrough().weak() } else { egui::RichText::new(label) });
                if removed {
                    if ui.small_button(crate::widgets::tr(ui, "Keep")).clicked() {
                        remove.retain(|x| *x != i);
                    }
                } else if ui.add_enabled(kept > 1, egui::Button::new(crate::widgets::tr(ui, "Remove")).small()).clicked() {
                    remove.push(i);
                }
            });
        }
    });
    d.values.insert("remove".into(), json!(remove));
    ui.add_space(6.0);
    edit(ui, d, "categories", "Horizontal (Category) Axis Labels:");
    ok_cancel(ui, confirm, open);
    if *confirm {
        *confirm = false;
        let mut params = serde_json::Map::new();
        params.insert("chart".into(), d.values.get("chart").cloned().unwrap_or(Json::Null));
        let range_changed = text(d, "range") != text(d, "range0");
        if range_changed {
            params.insert("range".into(), json!(text(d, "range")));
        } else if !remove.is_empty() {
            // A new range rebuilds the series; removals only apply to the current ones.
            params.insert("removeSeries".into(), json!(remove));
        }
        if text(d, "categories") != text(d, "categories0") || (range_changed && !text(d, "categories").is_empty()) {
            params.insert("categories".into(), json!(text(d, "categories")));
        }
        if params.len() == 1 {
            *open = false;
            return;
        }
        match app.run("chart.selectData", Json::Object(params)) {
            Ok(_) => *open = false,
            Err(e) => app.message = Some((d.title.clone(), crate::clean_error(&e))),
        }
    }
}

/// Chart Design ▸ Move Chart (Excel's Move Chart dialog): the chart onto a chart sheet of its own,
/// or a chart sheet's chart back onto a worksheet as a floating object. Both choices are always
/// drawn, as in Excel; the chart's own state only decides which one is proposed.
pub(super) fn move_chart(app: &mut SheetApp, ui: &mut egui::Ui, d: &mut Dialog, confirm: &mut bool, open: &mut bool) {
    let lang = app.ui.language;
    let t = theme::Tokens::get(ui.ctx());
    let object = |d: &Dialog| d.values.get("where").and_then(Json::as_str) == Some("object");
    // Read focus and let a composing IME remove Enter before the Name field draws. The field
    // gives up focus when it handles Enter itself, so the button row cannot decide from focus
    // afterwards; it also must not read an Enter the IME still owns.
    let ime_owns_enter = super::show::dialog_ime_owns_enter(ui);
    let focused_before = ui.memory(|m| m.focused());
    ui.add_space(4.0);
    if ui.radio(!object(d), lang.tr("New sheet")).clicked() {
        d.set_value("where", json!("newSheet"));
    }
    // A taken name is refused here, before OK runs the command (Excel's rule); a blank one falls
    // back to the workbook's next ChartN, which the command itself picks.
    let mut refusal = None;
    let mut name_was_focused = false;
    if !object(d) {
        ui.horizontal(|ui| {
            ui.add_space(22.0);
            ui.label(lang.tr("Name:"));
            let mut name = d.values.get("name").and_then(Json::as_str).unwrap_or("").to_string();
            let field = ui.add(egui::TextEdit::singleline(&mut name).desired_width(220.0));
            name_was_focused = focused_before.is_some_and(|id| id == field.id);
            if field.changed() {
                d.values.insert("name".into(), json!(name));
            }
        });
        refusal = app.session.active().and_then(|doc| {
            let name = d.values.get("name").and_then(Json::as_str).unwrap_or("").trim().to_string();
            if name.is_empty() { None } else { doc.wb.check_sheet_name(&name, None).err() }
        });
        if let Some(why) = &refusal {
            ui.horizontal(|ui| {
                ui.add_space(22.0);
                ui.label(egui::RichText::new(lang.tr(why)).color(t.danger));
            });
        }
    }
    ui.horizontal(|ui| {
        if ui.radio(object(d), lang.tr("Object in")).clicked() {
            d.set_value("where", json!("object"));
        }
        // A chart sheet holds its own chart and no objects: only worksheets are offered. The list
        // is refreshed every frame (a sheet can be added behind the dialog) and kept in the values
        // so the control channel can read what the dropdown holds.
        if object(d) {
            let sheets: Vec<String> = app
                .session
                .active()
                .map(|doc| doc.wb.sheets.iter().filter(|s| !s.is_chart_sheet()).map(|s| s.name.clone()).collect())
                .unwrap_or_default();
            d.values.insert("sheets".into(), json!(sheets));
            let cur = d.values.get("sheet").and_then(Json::as_str).unwrap_or("").to_string();
            egui::ComboBox::from_id_salt(("moveChart", "sheet")).selected_text(cur.as_str()).width(220.0).show_ui(ui, |ui| {
                for name in &sheets {
                    if ui.selectable_label(*name == cur, name).clicked() {
                        d.values.insert("sheet".into(), json!(name));
                    }
                }
            });
        }
    });
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let ok = super::show::dialog_button(ui, "OK", true, refusal.is_none());
            // Start with the default button focused so a fresh dialog still confirms plain Enter.
            // The sizing pass can ignore the request, so keep asking until OK has focus; a disabled
            // OK is not focused, and after the first real focus a click on another control wins.
            if refusal.is_none() && !d.focus_initialized {
                if ok.has_focus() {
                    d.focus_initialized = true;
                } else {
                    ok.request_focus();
                }
            }
            ui.add_space(8.0);
            let cancel = super::show::dialog_button(ui, "Cancel", false, true);
            // Cancel wins the same Enter that also lands on the button row, and an Enter that
            // belongs to the Name field only confirms when OK is enabled. Other focused controls
            // keep their own click and do not submit this dialog.
            let cancel_takes_enter = cancel.has_focus() || cancel.clicked();
            let enter_confirms =
                !cancel_takes_enter && name_was_focused && !ime_owns_enter && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter));
            if refusal.is_none() && !cancel_takes_enter && (ok.clicked() || enter_confirms) {
                *confirm = true;
            }
            if cancel.clicked() {
                *open = false;
            }
        });
    });
}
