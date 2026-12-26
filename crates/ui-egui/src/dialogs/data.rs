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
    // Only a stock list rule edited as a list carries its prompt/error visibility: the
    // optional showInput/showError command params are backfilled from the stored rule
    // so OK does not silently turn a silenced prompt/alert back on. Fresh and non-list
    // rules carry neither key and keep the command's default.
    if dv.kind == cella_engine::model::ValidationKind::List {
        v["showInput"] = json!(dv.show_input);
        v["showError"] = json!(dv.show_error);
    }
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
            // The Source leads a list rule: the mode buttons are drawn above the form, so
            // the Source sits directly under them and stays in view in short windows
            // (at 320x210 the Allow combo below it is the part that scrolls away). Every
            // other kind keeps Allow first, as before.
            fields.insert(0, Text { key: "formula1", label: "Source:" });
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
    // Owned copies: borrowing `kind`/`operator` out of `d.values` while the body closure
    // mutates `d` is the borrow error (E0500) this form used to fail to compile with.
    let kind = d.values.get("type").and_then(Json::as_str).unwrap_or("any").to_string();
    let operator = d.values.get("operator").and_then(Json::as_str).unwrap_or("between").to_string();
    d.fields = data_validation_fields(&kind, &operator);
    // The rule type decides how many controls the form shows (Any value has four, a whole-number
    // rule eight). Reserve the tallest rule's height so switching Allow between List and a number
    // changes the fields, not the dialog's size. Excel's Data Validation is one fixed box too.
    let body = ui.spacing().interact_size.y * 4.0 + 340.0;
    // The body scrolls; OK/Cancel below never do. The viewport budget is the window height
    // minus the fixed chrome around the body (the header row and its gap, the frame margins,
    // the footer row), floored so a sliver stays scrollable at 320x210. On a tall window the
    // budget exceeds the reserved body and the dialog keeps its usual size.
    let screen = ui.ctx().content_rect();
    // Compact at narrow/short windows (320x210 logical points is the measured case): the
    // mode row then also carries Pick range and uses compact buttons, so Source and Pick
    // stay on screen instead of below the scroll fold.
    let compact = screen.width() < 400.0 || screen.height() < 400.0;
    let footer = super::show::BUTTON_GAP + ui.spacing().interact_size.y + ui.spacing().item_spacing.y;
    // A refusal's reason is drawn below the scroll body, above OK/Cancel (never inside the
    // scroll area, where at narrow heights it sat hundreds of pixels below the fold and a
    // refused OK looked dead). Its wrapped height at the actual width is measured here and
    // budgeted out of the scroll viewport, so the buttons are never squeezed off screen;
    // with no error showing the budget is exactly what it was.
    let error_allowance = d.list_error.map_or(0.0, |err| {
        let mut job = egui::text::LayoutJob::default();
        job.wrap.max_width = ui.available_width().max(1.0);
        job.append(
            crate::widgets::tr(ui, err),
            0.0,
            egui::text::TextFormat::simple(crate::theme::ui_font(13.0), crate::theme::Tokens::get(ui.ctx()).danger),
        );
        ui.painter().layout_job(job).size().y + ui.spacing().item_spacing.y
    });
    let viewport_floor = if d.list_error.is_some() { 24.0 } else { 48.0 };
    let viewport = (screen.height() - (38.0 + 28.0 + footer) - error_allowance).max(viewport_floor);
    egui::ScrollArea::vertical().id_salt("data_validation_body").max_height(viewport).auto_shrink([true, true]).show(ui, |ui| {
        // Keep the right edge clear of the scroll bar, as Format Cells does.
        let gutter = ui.spacing().scroll.bar_width + ui.spacing().scroll.bar_inner_margin;
        ui.set_max_width((ui.available_width() - gutter).max(0.0));
        reserve_height(ui, body, |ui| {
            if kind.as_str() == "list" {
                // Source mode above the list fields: manual comma list or cell range
                // reference. UI-only state on the Dialog; never a command value. The
                // shared dialog button is the mode switch (the active mode is primary);
                // no raw radio widget is drawn here.
                let manual = d.list_manual;
                // In a compact window the mode row also carries Pick range (compact
                // buttons, so the English labels fit one row at 320 wide); on a tall
                // window Pick keeps its own row below, as before.
                let mode_button = |ui: &mut egui::Ui, label: &str, primary: bool| {
                    if compact {
                        crate::widgets::text_button_compact(ui, label, primary, true)
                    } else {
                        super::show::dialog_button(ui, label, primary, true)
                    }
                };
                ui.horizontal(|ui| {
                    if compact {
                        ui.spacing_mut().item_spacing.x = 4.0;
                    }
                    // Switching mode invalidates the last refusal's reason: the same
                    // text now parses the other way, so the stale error clears here.
                    if mode_button(ui, crate::widgets::tr(ui, "Manual entry"), manual).clicked() && !manual {
                        d.list_manual = true;
                        d.list_error = None;
                    }
                    if mode_button(ui, crate::widgets::tr(ui, "Cell range"), !manual).clicked() && manual {
                        d.list_manual = false;
                        d.list_error = None;
                    }
                    if compact && !d.list_manual && mode_button(ui, crate::widgets::tr(ui, "Pick range"), false).clicked() {
                        d.pick_requested = true;
                    }
                });
                if !compact && !d.list_manual {
                    ui.horizontal(|ui| {
                        if super::show::dialog_button(ui, crate::widgets::tr(ui, "Pick range"), false, true).clicked() {
                            d.pick_requested = true;
                        }
                    });
                }
            }
            // Editing the Source invalidates the last refusal's reason, whatever it
            // was (bad list text, a switched sheet): clear it as the text changes and
            // let the next OK re-derive it against the current sheet and text.
            let source_before = d.values.get("formula1").cloned();
            form_fields(ui, d);
            if d.values.get("formula1") != source_before.as_ref() {
                d.list_error = None;
            }
        });
    });
    if let Some(err) = d.list_error {
        ui.label(egui::RichText::new(crate::widgets::tr(ui, err)).color(crate::theme::Tokens::get(ui.ctx()).danger));
    }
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
    // The range this dialog was opened on (the Sort Warning's choice, or the region the
    // engine picked), when it has one: its columns are the offer, labelled from its first row.
    let chosen = d.values.get("range").and_then(Json::as_str).and_then(|r| cella_engine::core::RangeRef::parse(cella_engine::core::split_sheet(r).1));
    // Columns of the region around the active cell, labelled with their header (or first value).
    let columns: Vec<(String, String)> = app
        .session
        .active()
        .and_then(|d| {
            let sh = d.wb.active()?;
            let region = chosen.unwrap_or_else(|| cella_engine::selection::current_region(sh, d.selection.active));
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
        // Stale scope (sheet/document switched, workbook changed, selection moved since
        // open): refuse instead of sorting the locked range wherever it now lands.
        if let Some(e) = super::sort_scope_error(d, app) {
            app.message = Some((d.title.clone(), crate::widgets::tr(ui, e).to_string()));
            open = false;
        } else {
            // The range the dialog opened on: sorting it, never whatever the selection has
            // drifted to since (the Sort Warning's choice is the whole point of carrying it).
            let mut params = json!({"header": header, "keys": levels});
            if let Some(range) = d.values.get("range").and_then(Json::as_str).filter(|r| !r.is_empty()) {
                params["range"] = json!(range);
            }
            app.run_or_alert("data.sort", params);
        }
    }
    if !open {
        *confirm = true;
    }
}

/// The Sort Warning: an interactive sort was asked for on only part of the surrounding
/// data, so nothing has been sorted yet. Expanding to the surrounding data is the default
/// (Enter takes it); continuing with the current selection is the other choice; Cancel
/// runs nothing. Confirming re-runs the pending command — its key column or levels intact
/// — with the chosen range named, which the engine sorts without asking again (for Custom
/// Sort that re-run opens the Sort dialog on the chosen range).
pub(super) fn sort_warning(app: &mut SheetApp, ui: &mut egui::Ui, d: &mut Dialog, confirm: &mut bool) {
    let selection = d.values.get("selectionRange").and_then(Json::as_str).unwrap_or_default().to_string();
    let expanded = d.values.get("expandedRange").and_then(Json::as_str).unwrap_or_default().to_string();
    ui.label(crate::widgets::tr(
        ui,
        "The selection is only part of the surrounding data. Sorting only the selected cells can split rows that belong together.",
    ));
    if d.values.get("multiBlock").and_then(Json::as_bool) == Some(true) {
        ui.label(
            crate::widgets::tr(ui, "The selection spans more than one block of data, separated by blank rows or columns. Expanding sorts everything in {expanded} together, including the blocks on both sides of the blank lines.")
                .replace("{expanded}", &expanded),
        );
    }
    let mut expand = d.values.get("expand").and_then(Json::as_bool).unwrap_or(true);
    ui.radio_value(
        &mut expand,
        true,
        crate::widgets::tr(ui, "Expand the selection to {expanded} and sort all of the surrounding data").replace("{expanded}", &expanded),
    );
    ui.radio_value(&mut expand, false, crate::widgets::tr(ui, "Sort only the selected cells ({selection})").replace("{selection}", &selection));
    d.values.insert("expand".into(), json!(expand));
    let mut open = true;
    ok_cancel(ui, confirm, &mut open);
    if *confirm {
        // Stale scope: the locked ranges name no sheet, so confirming after a switch
        // would sort them on the now-active sheet. Refuse; cancel still just closes.
        if let Some(e) = super::sort_scope_error(d, app) {
            app.message = Some((d.title.clone(), crate::widgets::tr(ui, e).to_string()));
            open = false;
        } else {
            let command = d.values.get("command").and_then(Json::as_str).filter(|c| !c.is_empty()).unwrap_or("data.sort").to_string();
            let chosen = if expand { &expanded } else { &selection };
            let mut params = d.values.get("pending").cloned().unwrap_or_else(|| json!({}));
            if !params.is_object() {
                params = json!({});
            }
            if let Some(obj) = params.as_object_mut() {
                obj.remove("warnPartial");
                obj.insert("range".into(), json!(chosen));
            }
            app.run_or_alert(&command, params);
        }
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
