use super::show::{form_fields, ok_cancel, ok_cancel_enabled, reserve_height};
use super::{Dialog, Field};

use egui::vec2;
use serde_json::{Value as Json, json};

use crate::SheetApp;

/// Initial values of the Data Validation form: the rule stored on the active cell, so OK without
/// edits keeps it; a plain list rule when the cell has none.
pub(super) fn validation_defaults(app: &SheetApp) -> Json {
    let mut v = json!({"type": "any", "operator": "between", "ignoreBlank": true, "dropdown": true, "errorStyle": "stop"});
    let Some(doc) = app.session.active() else { return v };
    let Some(dv) = doc.wb.active().and_then(|s| s.validations.iter().find(|d| d.ranges.iter().any(|r| r.contains(doc.selection.active)))) else {
        return v;
    };
    // The enums serialize as their variant names; the command takes them in camelCase.
    let camel = |x: Json| {
        let name = x.as_str().unwrap_or_default();
        let mut chars = name.chars();
        chars.next().map(|c| c.to_lowercase().chain(chars).collect::<String>()).unwrap_or_default()
    };
    v["type"] = json!(camel(json!(dv.kind)));
    v["operator"] = json!(camel(json!(dv.op)));
    v["errorStyle"] = json!(camel(json!(dv.error_style)));
    v["formula1"] = json!(dv.f1);
    if let Some(f2) = &dv.f2 {
        v["formula2"] = json!(f2);
    }
    v["ignoreBlank"] = json!(dv.allow_blank);
    v["dropdown"] = json!(dv.in_cell_dropdown);
    v["inputTitle"] = json!(dv.input_title);
    v["inputMessage"] = json!(dv.input_message);
    v["errorTitle"] = json!(dv.error_title);
    v["errorMessage"] = json!(dv.error_message);
    v
}

/// The range Remove Duplicates starts with. A block selection is used as given; with only the
/// cursor placed, the table's data rows or the current region, as the command picks when it gets
/// no range (a single-cell range would remove nothing).
pub(super) fn remove_duplicates_range(app: &SheetApp, sel: &str) -> String {
    let Some(d) = app.session.active() else { return sel.to_string() };
    let Some(sh) = d.wb.active() else { return sel.to_string() };
    if !d.selection.current().is_single() {
        return sel.to_string();
    }
    let range = match sh.table_at(d.selection.active) {
        Some(t) => t.data_range().map(|dr| cella_engine::core::RangeRef::new(t.range.start, dr.end)).unwrap_or(t.range),
        None => cella_engine::selection::current_region(sh, d.selection.active),
    };
    range.a1()
}

pub(super) fn abs(r: &cella_engine::core::RangeRef) -> String {
    let a = |c: cella_engine::core::CellRef| format!("${}${}", cella_engine::core::col_to_letters(c.col), c.row + 1);
    if r.is_single() { a(r.start) } else { format!("{}:{}", a(r.start), a(r.end)) }
}

/// The criterion controls in Excel's Settings tab depend on both Allow and Data.
/// `formula1` is the sole source for a list or custom rule; `formula2` is a
/// second bound only for Between and Not between.
pub(super) fn data_validation_fields(kind: &str, operator: &str) -> Vec<Field> {
    use Field::*;
    let mut fields = vec![Choice {
        key: "type",
        label: "Allow",
        options: vec![
            ("any", "Any value"),
            ("whole", "Whole number"),
            ("decimal", "Decimal"),
            ("list", "List"),
            ("date", "Date"),
            ("time", "Time"),
            ("textLength", "Text length"),
            ("custom", "Custom"),
        ],
    }];
    let two_bounds = matches!(operator, "between" | "notBetween");
    match kind {
        "list" => {
            fields.push(Text { key: "formula1", label: "Source:" });
            fields.push(Check { key: "ignoreBlank", label: "Ignore blank" });
            fields.push(Check { key: "dropdown", label: "In-cell dropdown" });
        }
        "custom" => {
            fields.push(Text { key: "formula1", label: "Formula:" });
            fields.push(Check { key: "ignoreBlank", label: "Ignore blank" });
        }
        "whole" | "decimal" | "date" | "time" | "textLength" => {
            fields.push(Choice {
                key: "operator",
                label: "Data",
                options: vec![
                    ("between", "between"),
                    ("notBetween", "not between"),
                    ("equal", "equal to"),
                    ("notEqual", "not equal to"),
                    ("greater", "greater than"),
                    ("less", "less than"),
                    ("greaterOrEqual", "greater than or equal to"),
                    ("lessOrEqual", "less than or equal to"),
                ],
            });
            let lower = matches!(operator, "greater" | "greaterOrEqual");
            let (first, second) = match kind {
                "date" => (
                    if two_bounds || lower {
                        "Start date:"
                    } else if matches!(operator, "less" | "lessOrEqual") {
                        "End date:"
                    } else {
                        "Date:"
                    },
                    "End date:",
                ),
                "time" => (
                    if two_bounds || lower {
                        "Start time:"
                    } else if matches!(operator, "less" | "lessOrEqual") {
                        "End time:"
                    } else {
                        "Time:"
                    },
                    "End time:",
                ),
                _ => (
                    if two_bounds || lower {
                        "Minimum:"
                    } else if matches!(operator, "less" | "lessOrEqual") {
                        "Maximum:"
                    } else {
                        "Value:"
                    },
                    "Maximum:",
                ),
            };
            fields.push(Text { key: "formula1", label: first });
            if two_bounds {
                fields.push(Text { key: "formula2", label: second });
            }
            fields.push(Check { key: "ignoreBlank", label: "Ignore blank" });
        }
        _ => {}
    }
    fields.push(Text { key: "inputMessage", label: "Input message:" });
    fields.push(Choice {
        key: "errorStyle",
        label: "Error style",
        options: vec![("stop", "Stop"), ("warning", "Warning"), ("information", "Information")],
    });
    fields.push(Text { key: "errorMessage", label: "Error message:" });
    fields
}

pub(super) fn data_validation_form(ui: &mut egui::Ui, d: &mut Dialog, confirm: &mut bool, open: &mut bool) {
    let kind = d.values.get("type").and_then(Json::as_str).unwrap_or("any");
    let operator = d.values.get("operator").and_then(Json::as_str).unwrap_or("between");
    d.fields = data_validation_fields(kind, operator);
    // The rule type decides how many controls the form shows (Any value has four, a whole-number
    // rule eight). Reserve the tallest rule's height so switching Allow between List and a number
    // changes the fields, not the dialog's size. Excel's Data Validation is one fixed box too.
    let body = ui.spacing().interact_size.y * 4.0 + 320.0;
    reserve_height(ui, body, |ui| form_fields(ui, d));
    ok_cancel(ui, confirm, open);
}

pub(super) fn advanced_filter_form(ui: &mut egui::Ui, d: &mut Dialog, confirm: &mut bool, open: &mut bool) {
    use Field::*;
    let copy = d.values.get("action").and_then(Json::as_str) == Some("copy");
    d.fields = vec![
        Choice {
            key: "action",
            label: "Action",
            options: vec![("inPlace", "Show matching rows in place"), ("copy", "Copy matching rows elsewhere")],
        },
        Text { key: "range", label: "List range:" },
        Text { key: "criteria", label: "Criteria range (optional):" },
    ];
    if copy {
        d.fields.push(Text { key: "copyTo", label: "Copy to:" });
    }
    d.fields.push(Check { key: "unique", label: "Unique rows only" });
    form_fields(ui, d);
    ok_cancel(ui, confirm, open);
}

pub(super) fn sort(app: &mut SheetApp, ui: &mut egui::Ui, d: &mut Dialog, confirm: &mut bool) {
    ui.spacing_mut().item_spacing.y = 8.0;
    let mut header = d.values.get("header").and_then(Json::as_bool).unwrap_or(true);
    ui.checkbox(&mut header, crate::widgets::tr(ui, "My list has headers"));
    d.values.insert("header".into(), json!(header));
    let mut levels: Vec<Json> = d.values.get("levels").and_then(Json::as_array).cloned().unwrap_or_default();
    // Columns of the region around the active cell, labelled with their header (or first value).
    let columns: Vec<(String, String)> = app
        .session
        .active()
        .and_then(|d| {
            let sh = d.wb.active()?;
            let region = cella_engine::selection::current_region(sh, d.selection.active);
            Some(
                (region.start.col..=region.end.col)
                    .map(|c| {
                        let letter = cella_engine::core::col_to_letters(c);
                        // The region starts at the header row when one is present, so the
                        // label always comes from start.row: header text with headers on,
                        // first data value with them off.
                        let label_row = region.start.row;
                        let text = cella_engine::display::cell_text(&d.wb, sh, cella_engine::core::CellRef::new(label_row, c));
                        let text: String = text.chars().take(24).collect();
                        (letter.clone(), if text.is_empty() { letter } else { format!("{letter}: {text}") })
                    })
                    .collect(),
            )
        })
        .unwrap_or_default();
    let mut remove = None;
    for (i, lv) in levels.iter_mut().enumerate() {
        // One level in two lines: the words, the column and the sort-on choice, then the order.
        // Squeezed onto one line the row was wider than the dialog, so Sort used to open at a
        // different width from every other form.
        ui.horizontal(|ui| {
            ui.allocate_ui_with_layout(vec2(56.0, ui.spacing().interact_size.y), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.label(crate::widgets::tr(ui, if i == 0 { "Sort by" } else { "Then by" }));
            });
            let mut col = lv["column"].as_str().unwrap_or("A").to_string();
            if columns.is_empty() {
                ui.add(egui::TextEdit::singleline(&mut col).desired_width(126.0));
            } else {
                egui::ComboBox::from_id_salt(("sort_col", i)).width(126.0).selected_text(col.clone()).show_ui(ui, |ui| {
                    for (letter, label) in &columns {
                        ui.selectable_value(&mut col, letter.clone(), label.as_str());
                    }
                });
            }
            lv["column"] = json!(col.to_ascii_uppercase());
            let mut by = lv["by"].as_str().unwrap_or("values").to_string();
            egui::ComboBox::from_id_salt(("by", i))
                .width(110.0)
                .selected_text(match by.as_str() {
                    "cellColor" => crate::widgets::tr(ui, "Cell Color"),
                    "fontColor" => crate::widgets::tr(ui, "Font Color"),
                    _ => crate::widgets::tr(ui, "Cell Values"),
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut by, "values".into(), crate::widgets::tr(ui, "Cell Values"));
                    ui.selectable_value(&mut by, "cellColor".into(), crate::widgets::tr(ui, "Cell Color"));
                    ui.selectable_value(&mut by, "fontColor".into(), crate::widgets::tr(ui, "Font Color"));
                });
            lv["by"] = json!(by);
            if ui.small_button("✕").clicked() {
                remove = Some(i);
            }
        });
        ui.horizontal(|ui| {
            ui.add_space(56.0 + 6.0);
            let mut desc = lv["order"].as_str() == Some("desc");
            ui.radio_value(&mut desc, false, crate::widgets::tr(ui, "A to Z"));
            ui.radio_value(&mut desc, true, crate::widgets::tr(ui, "Z to A"));
            lv["order"] = json!(if desc { "desc" } else { "asc" });
        });
    }
    if let Some(i) = remove
        && levels.len() > 1
    {
        levels.remove(i);
    }
    if ui.button(crate::widgets::tr(ui, "+ Add Level")).clicked() {
        let used: Vec<String> = levels.iter().filter_map(|l| l.get("column").and_then(Json::as_str).map(str::to_string)).collect();
        let next = columns
            .iter()
            .map(|(l, _)| l)
            .find(|l| !used.contains(l))
            .cloned()
            .or_else(|| columns.last().map(|(l, _)| l.clone()))
            .unwrap_or_else(|| "B".into());
        levels.push(json!({"column": next, "order": "asc"}));
    }
    d.values.insert("levels".into(), Json::Array(levels.clone()));
    let mut open = true;
    ok_cancel(ui, confirm, &mut open);
    if *confirm {
        app.run_or_alert("data.sort", json!({"header": header, "keys": levels}));
    }
    if !open {
        *confirm = true;
    }
}

/// Links to other workbooks: what the file carries, in the order a formula's `[n]` names them. A
/// source can be pointed elsewhere, or the link broken by substituting its cached values.
pub(super) fn edit_links(app: &mut SheetApp, ui: &mut egui::Ui, d: &mut Dialog, open: &mut bool) {
    if !d.values.contains_key("links") {
        let listed = app.run("links.list", json!({})).unwrap_or(Json::Null);
        d.values.insert("links".into(), listed);
    }
    let links = d.values.get("links").and_then(|v| v.get("links")).and_then(Json::as_array).cloned().unwrap_or_default();
    let mut selected = d.values.get("selected").and_then(Json::as_u64).map(|n| n as usize).unwrap_or(0).min(links.len().saturating_sub(1));
    if links.is_empty() {
        ui.label(crate::widgets::tr(ui, "This workbook has no links to other workbooks."));
    } else {
        ui.label(crate::widgets::tr(ui, "Sources:"));
        egui::ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
            for (i, l) in links.iter().enumerate() {
                let index = l.get("index").and_then(Json::as_u64).unwrap_or(0);
                let file = l.get("file").and_then(Json::as_str).unwrap_or_default();
                let path = l.get("path").and_then(Json::as_str).unwrap_or_default();
                let sheets: Vec<String> = l
                    .get("sheets")
                    .and_then(Json::as_array)
                    .map(|a| a.iter().filter_map(Json::as_str).map(str::to_string).collect())
                    .unwrap_or_default();
                let text = format!("[{index}] {file}  —  {path}");
                if ui
                    .selectable_label(i == selected, text)
                    .on_hover_text(format!("{}: {}", crate::widgets::tr(ui, "Sheets"), sheets.join(", ")))
                    .clicked()
                {
                    selected = i;
                }
            }
        });
        ui.add_space(4.0);
        // Pointing the selected link at another workbook: only the target in the link's own
        // relationship changes, so the formulas keep their [n] and the linked sheet names stand.
        let mut path = d.values.get("source").and_then(Json::as_str).unwrap_or_default().to_string();
        ui.horizontal(|ui| {
            ui.label(crate::widgets::tr(ui, "New source:"));
            ui.add(egui::TextEdit::singleline(&mut path).desired_width(300.0));
            let ready = !path.trim().is_empty();
            if ui.add_enabled(ready, egui::Button::new(crate::widgets::tr(ui, "Change Source"))).clicked() {
                let params = json!({"index": selected + 1, "path": path.trim()});
                if app.run("links.setSource", params).is_ok() {
                    d.values.remove("links");
                    d.values.insert("source".into(), json!(""));
                } else {
                    d.values.insert("source".into(), json!(path));
                }
            }
            // Breaking replaces every reference to the link with its cached value and drops the link
            // from the file, so it is the "I am keeping these numbers as they are" button.
            if ui.button(crate::widgets::tr(ui, "Break Link")).clicked() && app.run("links.breakLink", json!({"index": selected + 1})).is_ok() {
                d.values.remove("links");
            }
        });
        d.values.insert("source".into(), json!(path));
    }
    ui.add_space(6.0);
    ui.label(
        egui::RichText::new(crate::widgets::tr(
            ui,
            "A link keeps its [n] and its sheet names when its source changes. Breaking one replaces its formulas with the values the workbook cached.",
        ))
        .small()
        .weak(),
    );
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        if ui.button(crate::widgets::tr(ui, "Close")).clicked() {
            *open = false;
        }
    });
    d.values.insert("selected".into(), json!(selected));
}

/// The Compare Ranges dialog: two ranges, the two modes and an optional report sheet. Each range
/// field has a pick button, which hands the sheet over for choosing the range.
pub(super) fn compare_ranges(app: &mut SheetApp, ui: &mut egui::Ui, d: &mut Dialog, confirm: &mut bool, open: &mut bool) {
    let lang = crate::i18n::current(ui.ctx());
    let mut picking_here = false;
    // Label above field, like every other form: the inline rows had to be as wide as the longest
    // sentence in the dialog, which made Compare Ranges twice the width of its neighbours.
    ui.spacing_mut().item_spacing.y = 4.0;
    const PICK_WIDTH: f32 = 26.0;
    const FIELD_WIDTH: f32 = 310.0;
    for (key, label) in [("left", "First range:"), ("right", "Second range:")] {
        let active = app.ui.picking.as_ref().is_some_and(|(name, k)| *name == d.name && k == key);
        if active {
            // The field follows the selection while the sheet is picking for it.
            let text = app.selection_text();
            if !text.is_empty() {
                d.values.insert(key.into(), json!(text));
            }
            picking_here = true;
        }
        ui.label(lang.tr(label));
        ui.horizontal(|ui| {
            let mut text = d.values.get(key).and_then(Json::as_str).unwrap_or_default().to_string();
            if ui.add(egui::TextEdit::singleline(&mut text).desired_width(FIELD_WIDTH)).changed() {
                d.values.insert(key.into(), json!(text));
            }
            // A drawn icon, not "⊞": a glyph nothing installed can draw is a tofu box at best and,
            // since egui 0.38, a panic in tests. Maximize reads as "pick on the sheet", Restore as
            // "stop picking".
            let btn = ui.add_sized(vec2(PICK_WIDTH, ui.spacing().interact_size.y), egui::Button::new("").selected(active));
            let ink = crate::theme::Tokens::get(ui.ctx()).text;
            crate::icons::paint(
                ui.painter(),
                btn.rect.shrink(6.0),
                if active { crate::icons::Icon::Restore } else { crate::icons::Icon::Maximize },
                ink,
            );
            if btn.on_hover_text(lang.tr("Pick the range on the sheet")).clicked() {
                app.ui.picking = if active { None } else { Some((d.name.clone(), key.to_string())) };
            }
        });
        ui.add_space(6.0);
    }
    let mode = d.values.get("mode").and_then(Json::as_str).unwrap_or("rows").to_string();
    // The mode's sentences are long; wrapped, they stay inside the dialog instead of widening it
    // past the fields above.
    ui.horizontal_wrapped(|ui| {
        ui.label(lang.tr("Compare"));
        let mut m = mode.clone();
        ui.radio_value(&mut m, "rows".to_string(), lang.tr("Rows: what one list has and the other does not"));
        ui.radio_value(&mut m, "cells".to_string(), lang.tr("Cells: the same layout, side by side"));
        if m != mode {
            d.values.insert("mode".into(), json!(m));
        }
    });
    ui.add_space(6.0);
    ui.label(lang.tr("Report sheet (leave empty to only mark):"));
    let mut to = d.values.get("to").and_then(Json::as_str).unwrap_or_default().to_string();
    if ui.add(egui::TextEdit::singleline(&mut to).desired_width(FIELD_WIDTH)).changed() {
        d.values.insert("to".into(), json!(to));
    }
    let ready = d.values.get("left").and_then(Json::as_str).is_some_and(|t| !t.trim().is_empty())
        && d.values.get("right").and_then(Json::as_str).is_some_and(|t| !t.trim().is_empty());
    ok_cancel_enabled(ui, confirm, open, ready);
    if *confirm {
        *open = false;
        app.ui.picking = None;
        let mut params = d.values.clone();
        params
            .retain(|k, v| matches!(k.as_str(), "left" | "right" | "mode" | "to") && !(k == "to" && v.as_str().is_none_or(|t| t.trim().is_empty())));
        app.run_or_alert("data.compareRanges", Json::Object(params));
    }
    let _ = picking_here;
}

/// The SQL dialog: a query over the workbook's sheets, with the tables it can name listed under it.
pub(super) fn sql_dialog(app: &mut SheetApp, ui: &mut egui::Ui, d: &mut Dialog, open: &mut bool) {
    let lang = crate::i18n::current(ui.ctx());
    let mut sql = d.values.get("sql").and_then(Json::as_str).unwrap_or_default().to_string();
    if sql.is_empty() {
        sql = "SELECT * FROM Sheet1".to_string();
    }
    ui.label(lang.tr("Query (each sheet's used range is a table named after the sheet):"));
    if ui.add(egui::TextEdit::multiline(&mut sql).desired_rows(6).desired_width(520.0).code_editor()).changed() {
        d.values.insert("sql".into(), json!(sql));
    }
    let sheets: Vec<String> = app.session.active().map(|doc| doc.wb.sheets.iter().map(|s| s.name.clone()).collect()).unwrap_or_default();
    ui.horizontal_wrapped(|ui| {
        ui.label(egui::RichText::new(lang.tr("Tables:")).small().weak());
        for name in &sheets {
            ui.label(egui::RichText::new(name).small().monospace());
        }
    });
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(lang.tr("Result sheet:"));
        let mut to = d.values.get("to").and_then(Json::as_str).unwrap_or("Query").to_string();
        if ui.add(egui::TextEdit::singleline(&mut to).desired_width(160.0)).changed() {
            d.values.insert("to".into(), json!(to));
        }
        ui.label(lang.tr("at"));
        let mut at = d.values.get("at").and_then(Json::as_str).unwrap_or("A1").to_string();
        if ui.add(egui::TextEdit::singleline(&mut at).desired_width(56.0)).changed() {
            d.values.insert("at".into(), json!(at));
        }
    });
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(lang.tr("Save as:"));
        let mut name = d.values.get("name").and_then(Json::as_str).unwrap_or_default().to_string();
        if ui.add(egui::TextEdit::singleline(&mut name).desired_width(160.0)).changed() {
            d.values.insert("name".into(), json!(name));
        }
        ui.label(egui::RichText::new(lang.tr("a saved query refreshes with the sheet it reads")).small().weak());
    });
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        let run = ui.add(egui::Button::new(format!(" {} ", lang.tr("Run"))).fill(crate::theme::Tokens::get(ui.ctx()).accent));
        if run.clicked() {
            let mut params = d.values.clone();
            params.retain(|k, v| matches!(k.as_str(), "sql" | "to" | "at") || (k == "name" && v.as_str().is_some_and(|n| !n.trim().is_empty())));
            match app.run("data.sqlQuery", Json::Object(params)) {
                Ok(r) => {
                    d.values.insert("error".into(), Json::Null);
                    d.values.insert("done".into(), json!(format!("{} {} × {}", r["rows"], lang.tr("rows"), r["sheet"].as_str().unwrap_or_default())));
                }
                Err(e) => {
                    d.values.insert("error".into(), json!(e));
                }
            }
        }
        if ui.button(format!(" {} ", lang.tr("Refresh saved"))).clicked() {
            match app.run("data.sqlRefresh", json!({})) {
                Ok(r) => {
                    d.values.insert("error".into(), Json::Null);
                    d.values.insert("done".into(), json!(format!("{} refreshed", r["refreshed"])));
                }
                Err(e) => {
                    d.values.insert("error".into(), json!(e));
                }
            }
        }
        if ui.button(format!(" {} ", lang.tr("Close"))).clicked() {
            *open = false;
        }
    });
    if let Some(err) = d.values.get("error").and_then(Json::as_str) {
        ui.add_space(4.0);
        ui.colored_label(crate::theme::Tokens::get(ui.ctx()).danger, err);
    } else if let Some(done) = d.values.get("done").and_then(Json::as_str) {
        ui.add_space(4.0);
        ui.label(egui::RichText::new(done).small().weak());
    }
}
