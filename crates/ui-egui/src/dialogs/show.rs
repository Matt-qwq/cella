use super::about::about;
use super::accessibility::accessibility;
use super::agent_control::agent_control;
use super::analysis::{analysis_toolpak, comments_view, error_checking_view, evaluate_view, goal_seek, solver, solver_results, statistics_view};
use super::charts::{move_chart, recommended_charts, select_data};
use super::command_search::command_search;
use super::cond_format_rules::manage_rules;
use super::data::{advanced_filter_form, compare_ranges, data_validation_form, edit_links, sort, sql_dialog};
use super::external_data::{from_database, from_web};
use super::find::{find, go_to};
use super::format_cells::format_cells;
use super::insert_function::insert_function;
use super::macros::macros;
use super::names::name_manager;
use super::paste::{paste_special, paste_special_shortcuts};
use super::spelling::spelling;
use super::zoom::zoom;
use super::{Dialog, Field};

use egui::{Key, vec2};
use serde_json::{Map, Value as Json, json};

use crate::SheetApp;

/// Builds the command params from form values for dialogs that need translation.
/// The parameters OK sends to the dialog's command: its field values, reshaped per dialog.
pub(crate) fn build_params(d: &Dialog) -> Json {
    let mut v = Json::Object(d.values.clone());
    match d.name.as_str() {
        "advancedFilter" => {
            if let Some(m) = v.as_object_mut() {
                m.remove("action");
                if d.values.get("action").and_then(Json::as_str) != Some("copy") {
                    m.remove("copyTo");
                }
                if m.get("criteria").and_then(Json::as_str).is_some_and(|s| s.trim().is_empty()) {
                    m.remove("criteria");
                }
            }
        }
        "dataValidation" => {
            let kind = d.values.get("type").and_then(Json::as_str).unwrap_or("any");
            let operator = d.values.get("operator").and_then(Json::as_str).unwrap_or("between");
            if let Some(m) = v.as_object_mut() {
                if !matches!(operator, "between" | "notBetween") || matches!(kind, "any" | "list" | "custom") {
                    m.remove("formula2");
                }
                if matches!(kind, "any" | "list" | "custom") {
                    m.remove("operator");
                }
                if kind == "any" {
                    m.remove("formula1");
                }
                if kind != "list" {
                    m.remove("dropdown");
                }
            }
        }
        "textToColumns" => {
            let mut delims = Vec::new();
            for (k, c) in [("tab", "\t"), ("semicolon", ";"), ("comma", ","), ("space", " ")] {
                if d.values.get(k).and_then(Json::as_bool) == Some(true) {
                    delims.push(json!(c));
                }
            }
            v["delimiters"] = Json::Array(delims);
        }
        "removeDuplicates" => {
            // The ticks are the columns; unticking every one is refused (the command needs at
            // least one), and ticking them all means the whole row is compared, which is what
            // leaving `columns` out says.
            let mut total = 0;
            let mut ticked = Vec::new();
            for (key, value) in &d.values {
                if let Some(letter) = key.strip_prefix("col_") {
                    total += 1;
                    if value.as_bool() == Some(true) {
                        ticked.push(json!(letter));
                    }
                }
            }
            if ticked.len() < total {
                // A range edited while the form was open leaves ticks outside it: those would name
                // columns the command refuses, so they are dropped here rather than failing the OK.
                if let Some(r) =
                    v.get("range").and_then(Json::as_str).map(|r| cella_engine::core::split_sheet(r).1).and_then(cella_engine::core::RangeRef::parse)
                {
                    ticked.retain(|c| {
                        c.as_str().and_then(cella_engine::core::letters_to_col).is_some_and(|col| (r.start.col..=r.end.col).contains(&col))
                    });
                }
                v["columns"] = Json::Array(ticked);
            }
            if let Some(m) = v.as_object_mut() {
                m.retain(|k, _| !k.starts_with("col_") && !k.starts_with("__") && k != "columnsText");
            }
        }
        "subtotal" => {
            if let Some(t) = d.values.get("columnsText").and_then(Json::as_str).filter(|t| !t.trim().is_empty()) {
                v["columns"] = Json::Array(t.split(',').map(|c| json!(c.trim().to_ascii_uppercase())).collect());
            }
        }
        "allowEditRanges" => {
            if let Some(m) = v.as_object_mut() {
                // Blank fields mean "unchanged"; the check box clears a password.
                m.retain(|_, x| x.as_str().is_none_or(|s| !s.trim().is_empty()));
                if m.remove("removePassword").and_then(|x| x.as_bool()) == Some(true) {
                    m.insert("password".into(), json!(""));
                }
            }
        }
        "cfQuick" => {
            let mut rule = Map::new();
            for (k, val) in &d.values {
                rule.insert(k.clone(), val.clone());
            }
            v = json!({"rule": Json::Object(rule)});
        }
        "series" => {
            if let Some(s) = d.values.get("stop").and_then(Json::as_str).and_then(|s| s.parse::<f64>().ok()) {
                v["stop"] = json!(s);
            } else if let Some(m) = v.as_object_mut() {
                m.remove("stop");
            }
        }
        "moveChart" => {
            // Each choice runs its own command and takes only that command's parameters; a blank
            // name means the workbook's next ChartN, which the command picks itself.
            if let Some(m) = v.as_object_mut() {
                m.remove("where");
                m.remove("sheets");
                if d.command == Some("chart.moveToObject") {
                    m.remove("chart");
                    m.remove("name");
                } else {
                    m.remove("sheet");
                    let name = m.get("name").and_then(Json::as_str).map(str::trim).unwrap_or("").to_string();
                    if name.is_empty() {
                        m.remove("name");
                    } else {
                        m.insert("name".into(), json!(name));
                    }
                }
            }
        }
        "defineName" => {
            if let Some(m) = v.as_object_mut() {
                for key in ["scope", "oldScope"] {
                    if m.get(key).and_then(Json::as_str) == Some("Workbook") {
                        m.remove(key);
                    }
                }
            }
        }
        _ => {}
    }
    v
}

pub fn show(app: &mut SheetApp, ctx: &egui::Context) {
    let Some(mut d) = app.dialog.take() else { return };
    if d.name == "pasteSpecial" {
        paste_special_shortcuts(&mut d, ctx);
    }
    let mut open = true;
    let mut win_open = true;
    let mut confirm = false;
    let width = match d.name.as_str() {
        "formatCells" => 560.0,
        "about" => 660.0,
        "insertFunction" | "commandSearch" | "nameManager" | "manageRules" | "journal" | "agents" | "macros" => 520.0,
        "recommendedCharts" => 600.0,
        "analysisToolPak" => 420.0,
        "solver" => 460.0,
        "zoom" => 220.0,
        "fromWeb" => 420.0,
        "fromDatabase" => 540.0,
        "pasteSpecial" => 480.0,
        _ => 380.0,
    };
    let t = crate::theme::Tokens::get(ctx);
    // The dialog's own surface: the app's window colour, a 10 px corner, a hairline border and a
    // shadow with an offset, so it sits above the sheet instead of looking pasted on it.
    let frame = egui::Frame::window(&ctx.style_of(egui::Theme::Light))
        .fill(t.menu_bg)
        .stroke(egui::Stroke::new(1.0, t.separator))
        .corner_radius(10.0)
        .inner_margin(egui::Margin::same(14))
        .shadow(egui::epaint::Shadow { offset: [0, 12], blur: 32, spread: 0, color: t.shadow });
    let window = egui::Window::new(egui::RichText::new(app.ui.language.tr(&d.title)).size(15.0).strong())
        .id(egui::Id::unique("dialog").with(&d.name))
        .frame(frame)
        // The header is drawn below, in the app's own type and surface: egui's title bar carries
        // its own grey strip, which read as a second product pasted into this one.
        .title_bar(false)
        // Without a title bar egui only moves the window from a drag area it knows about.
        .drag_area(egui::WindowDrag::Anywhere)
        .collapsible(false)
        .resizable(false)
        .default_width(width)
        // A default position, not an anchor: egui anchors can't be dragged, and dialogs move by their title bar.
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center() + vec2(0.0, -40.0));
    let window = match d.name.as_str() {
        "insertPicture" => window.default_height(240.0),
        "advancedFilter" => window.default_height(0.0),
        _ => window,
    };
    window.show(ctx, |ui| {
        // One control vocabulary for every dialog: 22 px tall, 4 px corners, the app's 13 px type,
        // and the accent's soft fill for a selection. egui's defaults (18 px, sharper corners,
        // a blue selection) were showing through in every form.
        {
            let t = crate::theme::Tokens::get(ui.ctx());
            let style = ui.style_mut();
            style.spacing.interact_size.y = 22.0;
            style.text_styles.insert(egui::TextStyle::Button, crate::theme::ui_font(13.0));
            style.text_styles.insert(egui::TextStyle::Body, crate::theme::ui_font(13.0));
            style.visuals.selection.bg_fill = t.accent_soft;
            style.visuals.selection.stroke = egui::Stroke::new(1.0, t.accent);
            for w in [
                &mut style.visuals.widgets.inactive,
                &mut style.visuals.widgets.hovered,
                &mut style.visuals.widgets.active,
                &mut style.visuals.widgets.open,
            ] {
                w.corner_radius = egui::CornerRadius::same(4);
            }
        }
        ui.set_min_width(width - 20.0);
        // Header: title at the left, ✕ at the right, a hairline under both; dragging it moves the
        // window, the job egui's title bar did.
        {
            let t = crate::theme::Tokens::get(ui.ctx());
            // Click only: the window's own drag area handles moving it, and a drag sense here would
            // swallow that gesture.
            let (rect, drag) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), egui::Sense::click());
            if drag.double_clicked() {
                let max = ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false));
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(!max));
            }
            ui.painter().text(
                rect.left_center() + vec2(0.0, -2.0),
                egui::Align2::LEFT_CENTER,
                app.ui.language.tr(&d.title),
                crate::theme::ui_bold(15.0),
                t.text,
            );
            let close_rect = egui::Rect::from_center_size(egui::pos2(rect.right() - 11.0, rect.center().y - 2.0), vec2(22.0, 22.0));
            let close = ui.interact(close_rect, ui.scope_id().with("dialog_close"), egui::Sense::click());
            let close_label = crate::i18n::current(ui.ctx()).tr("Close");
            close.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, close_label));
            let c = if close.hovered() { t.text } else { t.text_dim };
            if close.hovered() {
                ui.painter().rect_filled(close_rect, 5.0, t.hover);
            }
            crate::icons::paint(ui.painter(), close_rect.shrink(4.0), crate::icons::Icon::Close, c);
            if close.clicked() {
                win_open = false;
            }
            let line = egui::Rect::from_min_size(egui::pos2(rect.left(), rect.bottom() - 1.0), vec2(rect.width(), 1.0));
            ui.painter().rect_filled(line, 0.0, t.separator);
            ui.add_space(8.0);
        }
        match d.name.as_str() {
            "formatCells" => format_cells(app, ui, &mut d, &mut confirm),
            "removeDuplicates" => remove_duplicates_form(app, ui, &mut d, &mut confirm, &mut open),
            "dataValidation" => data_validation_form(ui, &mut d, &mut confirm, &mut open),
            "advancedFilter" => advanced_filter_form(ui, &mut d, &mut confirm, &mut open),
            "insertFunction" => insert_function(app, ui, &mut d, &mut confirm),
            "find" => find(app, ui, &mut d),
            "goTo" => go_to(app, ui, &mut d, &mut confirm),
            "zoom" => zoom(ui, &mut d, &mut confirm, &mut open),
            "fromWeb" => from_web(app, ui, &mut d, &mut confirm),
            "fromDatabase" => from_database(app, ui, &mut d, &mut confirm),
            "sort" => sort(app, ui, &mut d, &mut confirm),
            "nameManager" => name_manager(app, ui, &mut d, &mut open),
            "compareRanges" => compare_ranges(app, ui, &mut d, &mut confirm, &mut open),
            "sqlQuery" => sql_dialog(app, ui, &mut d, &mut open),
            "editLinks" => edit_links(app, ui, &mut d, &mut open),
            "manageRules" => manage_rules(app, ui),
            "recommendedCharts" => recommended_charts(app, ui, &mut d, &mut confirm, &mut open),
            "selectData" => select_data(app, ui, &mut d, &mut confirm, &mut open),
            "moveChart" => move_chart(app, ui, &mut d, &mut confirm, &mut open),
            "commandSearch" => command_search(app, ui, &mut d, &mut confirm),
            "goalSeek" => goal_seek(app, ui, &mut d, &mut confirm),
            "pasteSpecial" => paste_special(app, ui, &mut d, &mut confirm, &mut open),
            "analysisToolPak" => analysis_toolpak(app, ui, &mut d, &mut confirm, &mut open),
            "solver" => solver(ui, &mut d, &mut confirm, &mut open),
            "solverResults" => solver_results(app, ui, &mut d, &mut open),
            "spelling" => spelling(app, ui, &mut d, &mut open),
            "agents" => {
                agent_control(app, ui);
            }
            "about" => about(ui, &mut d),
            "journal" => {
                // What already ran is the raw material for a script: the journal is the record, and a
                // script is its replayable form (Automate > Macros edits it afterwards).
                ui.horizontal(|ui| {
                    ui.label(crate::widgets::tr(ui, "Save these steps as a script:"));
                    let mut name = d.values.get("scriptName").and_then(Json::as_str).unwrap_or("").to_string();
                    if name.is_empty() {
                        name = format!("Script {}", app.session.journal.len());
                    }
                    if ui.add(egui::TextEdit::singleline(&mut name).desired_width(160.0)).changed() {
                        d.values.insert("scriptName".into(), json!(name));
                    }
                    if ui.button(crate::widgets::tr(ui, "Save as script")).clicked() {
                        match app.session.run("automate.scriptFromJournal", json!({"name": name})) {
                            Ok(r) => {
                                let n = r["steps"].as_u64().unwrap_or(0);
                                app.toast =
                                    Some((crate::widgets::tr(ui, "Saved {n} steps as a script").replace("{n}", &n.to_string()), crate::now_ms()));
                            }
                            Err(e) => app.message = Some(("Cella".into(), crate::clean_error(&e))),
                        }
                    }
                });
                ui.separator();
                egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                    for (id, p) in app.session.journal.iter().rev().take(500) {
                        ui.monospace(format!("{id} {p}"));
                    }
                });
            }
            "macros" => macros(app, ui, &mut d),
            "accessibility" => accessibility(app, ui, &mut d),
            "statistics" => statistics_view(ui, &d),
            "errorChecking" => error_checking_view(ui, d.result.as_ref()),
            "evaluateFormula" => evaluate_view(ui, d.result.as_ref()),
            "comments" => comments_view(app, ui),
            "insertPicture" => {
                // A private inbox dies with this dialog; late browser results
                // cannot affect a later picture choice or another workbook.
                let arrived = d.picture_inbox.as_ref().and_then(|inbox| inbox.lock().unwrap_or_else(std::sync::PoisonError::into_inner).pop());
                if let Some((name, bytes)) = arrived {
                    d.picture_inbox = None;
                    if bytes.len() > 16 * 1024 * 1024 {
                        app.message = Some((d.title.clone(), "Choose a PNG or JPEG no larger than 16 MB.".into()));
                    } else {
                        d.values.remove("path");
                        d.values.insert("alt".into(), json!(name));
                        d.values.insert("base64".into(), json!(cella_engine::io::base64_encode(&bytes)));
                    }
                }
                if app.services.pick_picture_async.is_some() {
                    let name = d.values.get("alt").and_then(Json::as_str).unwrap_or("No picture selected");
                    ui.label(crate::widgets::tr(ui, name));
                } else {
                    ui.label(crate::widgets::tr(ui, "Picture file path (PNG or JPEG):"));
                    let mut path = d.values.get("path").and_then(Json::as_str).unwrap_or("").to_string();
                    if ui.text_edit_singleline(&mut path).changed() {
                        d.values.remove("base64");
                        d.values.insert("path".into(), json!(path));
                    }
                }
                if (app.services.pick_picture.is_some() || app.services.pick_picture_async.is_some())
                    && ui.button(crate::widgets::tr(ui, "Browse…")).clicked()
                {
                    if let Some(start) = &app.services.pick_picture_async {
                        let inbox = crate::Inbox::default();
                        start(inbox.clone());
                        d.picture_inbox = Some(inbox);
                    } else if let Some(pick) = &app.services.pick_picture
                        && let Some(path) = pick()
                    {
                        d.values.remove("base64");
                        let alt = std::path::Path::new(&path).file_name().and_then(|name| name.to_str()).unwrap_or("");
                        d.values.insert("alt".into(), json!(alt));
                        d.values.insert("path".into(), json!(path));
                    }
                }
                ui.label(crate::widgets::tr(ui, "Description (optional):"));
                let mut alt = d.values.get("alt").and_then(Json::as_str).unwrap_or("").to_string();
                if ui.text_edit_singleline(&mut alt).changed() {
                    d.values.insert("alt".into(), json!(alt));
                }
                if d.values.get("placement").and_then(Json::as_str) == Some("cell") {
                    ui.label(egui::RichText::new(crate::widgets::tr(ui, "Fits inside the selected cell and moves with its content.")).small());
                }
                ok_cancel(ui, &mut confirm, &mut open);
            }
            "pickList" => {
                let items: Vec<String> = app
                    .session
                    .active()
                    .and_then(|doc| {
                        let sh = doc.wb.active()?;
                        let a = doc.selection.active;
                        let mut seen = std::collections::BTreeSet::new();
                        let mut r = a.row;
                        while r > 0 && !sh.value(cella_engine::core::CellRef::new(r - 1, a.col)).is_empty() {
                            r -= 1;
                            seen.insert(sh.value(cella_engine::core::CellRef::new(r, a.col)).display());
                        }
                        Some(seen.into_iter().collect())
                    })
                    .unwrap_or_default();
                if items.is_empty() {
                    // An empty box under a title says nothing about why it is empty.
                    ui.label(
                        egui::RichText::new(crate::widgets::tr(ui, "There are no values above this cell to pick from."))
                            .color(crate::theme::Tokens::get(ui.ctx()).text_dim),
                    );
                }
                // The values are a list, not a menu: the same row the Alt+Down list on the cell
                // uses, so the two say the same thing the same way. Up/Down walk it, Enter takes
                // the row with the cursor — the list is what the dialog is for, so it opens with
                // the first value under the cursor and the keys act on it straight away.
                let last = items.len().saturating_sub(1);
                let mut at = d.values.get("pick").and_then(Json::as_u64).unwrap_or(0) as usize;
                at = at.min(last);
                if ui.ctx().input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown)) {
                    at = (at + 1).min(last);
                }
                if ui.ctx().input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp)) {
                    at = at.saturating_sub(1);
                }
                d.values.insert("pick".into(), json!(at));
                let enter = ui.ctx().input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
                let width = ui.available_width();
                for (i, it) in items.into_iter().enumerate() {
                    let row = crate::widgets::list_row(ui, &it, None, false, i == at, width);
                    if i == at {
                        row.scroll_to_me(Some(egui::Align::Center));
                    }
                    if row.clicked() || (enter && i == at) {
                        app.run_or_alert("cell.set", json!({"input": it}));
                        open = false;
                    }
                }
            }
            "saveCopy" => {
                let fmt = d.values.get("format").and_then(Json::as_str).unwrap_or("xlsx").to_string();
                ui.label(crate::widgets::tr(ui, "Save a copy as .{format}").replace("{format}", &fmt));
                let mut path = d.values.get("path").and_then(Json::as_str).unwrap_or("").to_string();
                ui.text_edit_singleline(&mut path);
                d.values.insert("path".into(), json!(path.clone()));
                ok_cancel(ui, &mut confirm, &mut open);
                if confirm {
                    // A bare name has no folder: written as typed it would land in the
                    // process's working directory (`/` from the Finder, the install folder on
                    // Windows), never where the user looks. The picker chooses the folder.
                    let pick = app.services.pick_save.as_ref();
                    let target = if path.is_empty() {
                        pick.and_then(|f| f(&format!("Copy.{fmt}")))
                    } else if let Some(f) = pick.filter(|_| std::path::Path::new(&path).is_relative()) {
                        f(&if path.ends_with(&format!(".{fmt}")) { path } else { format!("{path}.{fmt}") })
                    } else {
                        Some(path)
                    };
                    if let Some(t) = target {
                        let id = match fmt.as_str() {
                            "csv" => "file.exportCsv",
                            "html" => "file.exportHtml",
                            _ => "file.saveAs",
                        };
                        app.run_or_alert(id, json!({"path": t}));
                    }
                }
            }
            "saveChanges" => {
                let title = d.values.get("title").and_then(Json::as_str).unwrap_or("");
                let ask = if title.is_empty() {
                    crate::widgets::tr(ui, "Do you want to save the changes you made to {title}?")
                        .replace("{title}", crate::widgets::tr(ui, "this workbook"))
                } else {
                    crate::widgets::tr(ui, "Do you want to save the changes you made to {title}?").replace("{title}", title)
                };
                ui.label(ask);
                // Asked while quitting: once answered, the next unsaved workbook is asked about.
                let quitting = d.values.get("quit").and_then(Json::as_bool) == Some(true);
                // The same right-aligned row as every other dialog's, with Save the primary
                // action: the three buttons used to sit against the left edge in egui's own style.
                let buttons = button_row(ui, &[("Save", true, true), ("Cancel", false, true), ("Don't Save", false, true)]);
                if buttons[2].clicked() {
                    app.run_or_alert("file.close", json!({"force": true}));
                    if quitting {
                        app.continue_quit(ui.ctx());
                    }
                    open = false;
                }
                if buttons[1].clicked() {
                    open = false;
                }
                // File operations must include the cell the user is still editing (as the File > Save menu item already does).
                if buttons[0].clicked() && app.commit_edit(0, 0, false, false) {
                    // Synchronously: the close below depends on the save having happened, and
                    // the deferred save behind the progress bar would leave the workbook dirty
                    // for one more frame -- long enough for the window never to close.
                    if let Err(e) = app.run("file.save", json!({})) {
                        app.alert(e);
                    }
                    if app.session.active().is_some_and(|x| !x.is_dirty()) {
                        app.run_or_alert("file.close", json!({"force": true}));
                        if quitting {
                            app.continue_quit(ui.ctx());
                        }
                    }
                    open = false;
                }
            }
            "start" => {
                ui.heading(crate::widgets::tr(ui, "Start a new workbook"));
                ui.horizontal_wrapped(|ui| {
                    if ui.button(crate::widgets::tr(ui, "Blank workbook")).clicked() {
                        app.run_or_alert("file.new", json!({}));
                        open = false;
                    }
                    for (n, t) in cella_engine::sample::SAMPLES {
                        if ui.button(crate::widgets::tr(ui, t)).clicked() {
                            app.run_or_alert("file.new", json!({"sample": n}));
                            open = false;
                        }
                    }
                });
                ui.separator();
                ui.label(egui::RichText::new(crate::widgets::tr(ui, "Recent")).strong());
                for path in app.ui.recent.clone() {
                    if ui.link(&path).clicked() {
                        app.open_path(&path);
                        open = false;
                    }
                }
                if ui.button(crate::widgets::tr(ui, "Open…")).clicked() {
                    app.open_dialog("open", json!({}));
                    open = false;
                }
            }
            _ => form(ui, &mut d, &mut confirm, &mut open),
        }
    });
    // Hyperlinks inside dialogs (About ▸ Contributors) open through the host's `open_url`, since
    // the native shell has no browser integration of its own.
    if let Some(open_url) = &app.services.open_url {
        let urls: Vec<String> = ctx.output_mut(|o| {
            let mut urls = vec![];
            o.commands.retain(|c| match c {
                egui::OutputCommand::OpenUrl(u) => {
                    urls.push(u.url.clone());
                    false
                }
                _ => true,
            });
            urls
        });
        for u in urls {
            open_url(&u);
        }
    }
    if ctx.input(|i| i.key_pressed(Key::Escape)) || !win_open {
        open = false;
    }
    if confirm && d.name == "insertPicture" && d.picture_target != app.view_key() {
        app.message = Some((d.title.clone(), "Return to the original worksheet to insert this picture, or cancel and choose another cell.".into()));
        confirm = false;
    }
    if confirm && let Some(cmd) = d.command {
        let params = build_params(&d);
        match app.run(cmd, params) {
            Ok(r) => {
                open = false;
                // Removing duplicates is silent in the sheet: the rows are simply gone. Say how many,
                // because "nothing happened" and "nothing to remove" look the same without it.
                if matches!(cmd, "data.removeDuplicates" | "table.removeDuplicates") {
                    app.toast = Some((duplicates_toast(ctx, &r), crate::now_ms()));
                }
                if d.name == "solver" {
                    app.open_dialog("solverResults", r);
                } else if d.name == "openPassword" {
                    let path = d.values.get("path").and_then(Json::as_str).map(str::to_string);
                    app.after_open(path.as_deref(), &r);
                }
            }
            // Data Analysis asks before replacing data in its output range.
            Err(e) if d.name == "analysisToolPak" && e.contains(cella_engine::cmd::analysis::OVERWRITE_ERROR) => {
                d.values.insert("askOverwrite".into(), json!(true));
            }
            // A wrong password: say so, clear the field and stay open for another try.
            Err(e) if d.name == "openPassword" => {
                d.values.insert("password".into(), json!(""));
                app.message = Some((d.title.clone(), crate::clean_error(&e)));
            }
            Err(e) => app.message = Some((d.title.clone(), crate::clean_error(&e))),
        }
    } else if confirm {
        open = false;
    }
    if let Some(child) = app.dialog.as_mut() {
        // The body opened another dialog (Name Manager › New…). It takes over; this one waits
        // behind it and comes back when it closes, as Excel returns to the Name Manager. Go To
        // hands over to Go To Special for good, as in Excel.
        if open && d.name != "goTo" {
            child.back = Some(Box::new(d));
        } else if child.back.is_none() {
            child.back = d.back.take();
        }
        return;
    }
    if open {
        app.dialog = Some(d);
    } else if let Some(back) = d.back.take() {
        app.dialog = Some(*back);
    }
}

/// A dialog's tab strip: words with an accent rule under the current one, the marker the ribbon
/// and the filter menu use. `entries` are (key, label); the key is what the dialog stores.
///
/// The strip draws its own full-width rule at the bottom of its 28 px row, with the active tab's
/// accent segment sitting on it. Every tabbed dialog (Format Cells, Find and Replace, About) gets
/// one underline from here instead of one here plus a `Separator` of its own, so the rule is the
/// same distance below the words and no dialog shows two parallel lines.
pub(super) fn tabs(ui: &mut egui::Ui, current: &mut String, entries: &[(&str, &str)]) {
    let t = crate::theme::Tokens::get(ui.ctx());
    // Ctrl+Tab and Ctrl+Shift+Tab cycle the tabs. A tabbed dialog is many rows deep and a tab is not
    // where the pointer usually is, so the cycle is the shortcut rather than a walk down the tab
    // order; it is taken before any field is drawn, so the field's own Tab never sees it.
    // The shift case is asked first: `consume_key` matches Ctrl+Shift against Ctrl as well, and
    // the first branch that matches wins.
    let step: isize = ui.ctx().input_mut(|i| {
        if i.consume_key(egui::Modifiers::CTRL | egui::Modifiers::SHIFT, egui::Key::Tab) {
            -1
        } else if i.consume_key(egui::Modifiers::CTRL, egui::Key::Tab) {
            1
        } else {
            0
        }
    });
    let chosen = if step == 0 {
        None
    } else {
        let at = entries.iter().position(|(key, _)| key == current).unwrap_or(0) as isize;
        let n = entries.len() as isize;
        usize::try_from((at + step).rem_euclid(n)).ok()
    };
    let row = ui
        .horizontal(|ui| {
            for (key, label) in entries {
                let active = current == key;
                let galley = ui.painter().layout_no_wrap(label.to_string(), crate::theme::ui_font(13.0), t.text);
                let (r, _) = ui.allocate_exact_size(vec2(galley.size().x + 16.0, 28.0), egui::Sense::hover());
                let tab_id = egui::Id::unique(("cella.dialog_tab", *key));
                let resp = ui.interact(r, tab_id, egui::Sense::click());
                if resp.hovered() && !active {
                    ui.painter().rect_filled(r.shrink2(vec2(0.0, 2.0)), 5.0, t.hover);
                }
                let colour = if active { t.text } else { t.text_dim };
                let font = if active { crate::theme::ui_bold(13.0) } else { crate::theme::ui_font(13.0) };
                ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, label, font, colour);
                let info = label.to_string();
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, active, info.clone()));
                if active {
                    // On the rule, not three pixels above it: two lines 11 px apart read as a
                    // stray border between the tabs and their content.
                    ui.painter().rect_filled(
                        egui::Rect::from_center_size(egui::pos2(r.center().x, r.bottom() - 1.0), vec2(galley.size().x + 6.0, 2.0)),
                        1.0,
                        t.accent,
                    );
                }
                if resp.clicked() {
                    // A clicked tab holds the keyboard, which is what makes the arrows work next.
                    resp.request_focus();
                    *current = key.to_string();
                }
            }
        })
        .response
        .rect;
    if let Some(next) = chosen
        && let Some((key, _)) = entries.get(next)
    {
        *current = (*key).to_string();
        // Keep the keyboard on the strip, so the next Tab out of it goes on into the body.
        ui.ctx().memory_mut(|m| m.request_focus(egui::Id::unique(("cella.dialog_tab", *key))));
        ui.ctx().request_repaint();
    }
    let line = egui::Rect::from_min_size(egui::pos2(ui.max_rect().left(), row.bottom() - 1.0), vec2(ui.max_rect().width(), 1.0));
    ui.painter().rect_filled(line, 0.0, t.separator);
    // Same distance from the rule to the first field in every tabbed dialog.
    ui.add_space(8.0);
}

/// The gap between a form's last control and its OK/Cancel row. Every dialog uses it, so the
/// buttons sit the same distance from the content whether the last row is a field, a check or a
/// note.
pub(super) const BUTTON_GAP: f32 = 12.0;

pub(super) fn ok_cancel(ui: &mut egui::Ui, confirm: &mut bool, open: &mut bool) {
    ok_cancel_enabled(ui, confirm, open, true);
}

/// One dialog button: [`crate::widgets::text_button`], which is the same shape a pane's action
/// uses. Every dialog's buttons come through here, so a row of them never mixes shapes.
pub(crate) fn dialog_button(ui: &mut egui::Ui, label: &str, primary: bool, enabled: bool) -> egui::Response {
    crate::widgets::text_button(ui, label, primary, enabled)
}

/// A dialog's button row: [`BUTTON_GAP`] under the content, the buttons against the right edge in
/// the order they are given (the primary one first, so it sits furthest right). A row as tall as
/// the buttons, because a right-to-left layout straight in the window takes all the height it is
/// offered, which stretched every form dialog to the screen's height.
pub(crate) fn button_row(ui: &mut egui::Ui, buttons: &[(&str, bool, bool)]) -> Vec<egui::Response> {
    ui.add_space(BUTTON_GAP);
    let mut out = Vec::with_capacity(buttons.len());
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            for (n, (label, primary, enabled)) in buttons.iter().enumerate() {
                if n > 0 {
                    ui.add_space(8.0);
                }
                out.push(dialog_button(ui, label, *primary, *enabled));
            }
        });
    });
    out
}

/// A dialog that only reports something: one OK, where every other dialog has its buttons.
pub(super) fn ok_only(ui: &mut egui::Ui, open: &mut bool) {
    if button_row(ui, &[("OK", true, true)])[0].clicked() {
        *open = false;
    }
}

/// `ok_cancel` with the accent button greyed out while the dialog's input is incomplete (Compare
/// Ranges needs both ranges before it can run).
pub(super) fn ok_cancel_enabled(ui: &mut egui::Ui, confirm: &mut bool, open: &mut bool, enabled: bool) {
    let buttons = button_row(ui, &[("OK", true, enabled), ("Cancel", false, true)]);
    if enabled && (buttons[0].clicked() || ui.input(|i| i.key_pressed(Key::Enter))) {
        *confirm = true;
    }
    if buttons[1].clicked() {
        *open = false;
    }
}

pub(super) fn form(ui: &mut egui::Ui, d: &mut Dialog, confirm: &mut bool, open: &mut bool) {
    form_fields(ui, d);
    ok_cancel(ui, confirm, open);
}

/// Gives keyboard focus to the first text or number field the first time a form is drawn. A
/// focused number field is in typing mode with its value selected, so Alt+H, O, W then 12 and
/// Enter sets the width, as in Excel.
/// Keeps asking until the field really has focus: a new window's first frame is an invisible
/// sizing pass where a focus request is ignored.
fn take_first_focus(d: &mut Dialog, r: &egui::Response) {
    if !d.focus_first_field {
        return;
    }
    if !r.has_focus() {
        r.request_focus();
        return;
    }
    // Focus has landed, and the field is now a text box: select its whole value so typing
    // replaces it (the field's own select-on-focus fired before it was a text box).
    let mut state = egui::text_edit::TextEditState::load(&r.ctx, r.id).unwrap_or_default();
    let all = egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(usize::MAX / 2));
    state.cursor.set_char_range(Some(all));
    state.store(&r.ctx, r.id);
    d.focus_first_field = false;
}

/// Draws `add` and then pads the dialog to at least `height` px below the point it started at.
/// Used by the tabbed and rule-driven bodies so a shorter tab or rule leaves the window the same
/// size instead of making it jump when the content changes.
pub(super) fn reserve_height(ui: &mut egui::Ui, height: f32, add: impl FnOnce(&mut egui::Ui)) {
    let top = ui.cursor().top();
    add(ui);
    let used = (ui.min_rect().bottom() - top).max(0.0);
    if used < height {
        ui.allocate_space(vec2(0.0, height - used));
    }
}

/// Draws a dialog's `fields`, editing its values.
pub(super) fn form_fields(ui: &mut egui::Ui, d: &mut Dialog) {
    // Field labels, choices and notes are English source strings, translated as they are drawn.
    let lang = crate::i18n::current(ui.ctx());
    let tokens = crate::theme::Tokens::get(ui.ctx());
    // One rhythm for every form: 4 px between a label and its field, 10 px from a field to the
    // next label. The row pitch is set by the Grid rather than left to egui's default item
    // spacing, so a five-row form and a twelve-row form breathe alike.
    ui.spacing_mut().item_spacing.y = 4.0;
    // Number fields share a label column and a right edge: sized to the widest label in this
    // dialog, then the same 64 px field. Page Setup's six margins used to start wherever their
    // label ended, so no two of them lined up.
    let label_font = crate::theme::ui_font(13.0);
    let number_label_width = d
        .fields
        .iter()
        .filter_map(|f| match f {
            Field::Number { label, .. } => Some(*label),
            _ => None,
        })
        .map(|label| ui.painter().layout_no_wrap(lang.tr(label).to_string(), label_font.clone(), tokens.text).size().x)
        .fold(0.0_f32, f32::max);
    let number_label = |label: &str, ui: &mut egui::Ui| {
        let used = ui.painter().layout_no_wrap(lang.tr(label).to_string(), label_font.clone(), tokens.text).size().x;
        ui.label(lang.tr(label));
        ui.add_space((number_label_width - used).max(0.0));
    };
    egui::Grid::new("form").num_columns(1).spacing(vec2(8.0, 10.0)).show(ui, |ui| {
        for f in d.fields.clone() {
            match f {
                Field::Text { key, label } => {
                    ui.vertical(|ui| {
                        ui.label(lang.tr(label));
                        let mut s = d
                            .values
                            .get(key)
                            .map(|v| v.as_str().map(str::to_string).unwrap_or_else(|| if v.is_null() { String::new() } else { v.to_string() }))
                            .unwrap_or_default();
                        // Multi-line text keeps egui's own box (a four-row field); a single line is
                        // drawn in the app's frame, the one the ribbon's fields use.
                        let multiline = key == "text";
                        let r = if multiline {
                            ui.add(egui::TextEdit::multiline(&mut s).desired_rows(4).desired_width(320.0))
                        } else {
                            crate::widgets::text_field(ui, ui.make_persistent_id(("form_field", key)), label, &mut s, 320.0, false)
                        };
                        take_first_focus(d, &r);
                        if r.changed() {
                            d.values.insert(key.into(), json!(s));
                        }
                    });
                }
                Field::Password { key, label } => {
                    // Masked as typed (Excel shows dots); "Show password" reveals it on purpose.
                    ui.vertical(|ui| {
                        ui.label(lang.tr(label));
                        let mut s = d.values.get(key).and_then(Json::as_str).unwrap_or_default().to_string();
                        let r = crate::widgets::text_field(ui, ui.make_persistent_id(("form_password", key)), label, &mut s, 320.0, !d.show_password);
                        if r.changed() {
                            d.values.insert(key.into(), json!(s));
                        }
                        ui.checkbox(&mut d.show_password, lang.tr("Show password"));
                    });
                }
                Field::Number { key, label } => {
                    ui.horizontal(|ui| {
                        number_label(label, ui);
                        ui.allocate_ui_with_layout(
                            vec2(64.0, ui.spacing().interact_size.y),
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                let mut n = d.values.get(key).and_then(Json::as_f64).unwrap_or(0.0);
                                // Typed values count straight away: otherwise Enter or OK in the same frame
                                // confirms the old value, because a number field only commits when it loses focus.
                                let r = ui.add(egui::DragValue::new(&mut n).speed(0.5).update_while_editing(true));
                                // A spin button is named for the field it sets: the label beside it is
                                // a separate node.
                                let name = lang.tr(label).trim_end_matches([':', '：']).to_string();
                                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::SpinButton, r.enabled(), name.clone()));
                                take_first_focus(d, &r);
                                if r.changed() {
                                    d.values.insert(key.into(), json!(n));
                                }
                            },
                        );
                    });
                }
                Field::Choice { key, label, options } => {
                    ui.vertical(|ui| {
                        ui.label(egui::RichText::new(lang.tr(label)).strong());
                        let cur = d.values.get(key).and_then(Json::as_str).unwrap_or("").to_string();
                        if d.name == "dataValidation" {
                            let selected = options.iter().find(|(val, _)| *val == cur).map(|(_, text)| lang.tr(text)).unwrap_or("");
                            // The same 320 px as the form's text fields; a combo 20 px narrower
                            // broke the right edge of every Data Validation form.
                            egui::ComboBox::from_id_salt(("dataValidation", key)).selected_text(selected).width(320.0).show_ui(ui, |ui| {
                                for (val, text) in options {
                                    if ui.selectable_label(cur == val, lang.tr(text)).clicked() {
                                        d.set_value(key, json!(val));
                                    }
                                }
                            });
                        } else {
                            for (val, text) in options {
                                if ui.radio(cur == val, lang.tr(text)).clicked() {
                                    d.set_value(key, json!(val));
                                }
                            }
                        }
                    });
                }
                Field::Check { key, label } => {
                    let mut b = d.values.get(key).and_then(Json::as_bool).unwrap_or(false);
                    if ui.checkbox(&mut b, lang.tr(label)).changed() {
                        d.values.insert(key.into(), json!(b));
                    }
                }
                Field::ColumnCheck { key, label } => {
                    // The label is the column's own header text, so it is shown, not translated.
                    let mut b = d.values.get(key.as_str()).and_then(Json::as_bool).unwrap_or(true);
                    if ui.checkbox(&mut b, label.clone()).changed() {
                        d.values.insert(key.clone(), json!(b));
                    }
                }
                Field::Note(t) => {
                    // A note can carry user data (a URL, a file or sheet name); `tr` reads a `|` as a
                    // context separator, so such a note is shown as it is.
                    let text = if t.contains('|') { t.as_str() } else { lang.tr(&t) };
                    ui.label(egui::RichText::new(text).small());
                }
            }
            ui.end_row();
        }
    });
}

/// The Remove Duplicates body: the form, with its column list rebuilt whenever the area or the
/// header switch changes. The ticks carry over by column letter, so widening or narrowing the range
/// keeps what the user already picked.
fn remove_duplicates_form(app: &mut SheetApp, ui: &mut egui::Ui, d: &mut Dialog, confirm: &mut bool, open: &mut bool) {
    let range = d.values.get("range").and_then(Json::as_str).unwrap_or("").trim().to_string();
    let header = d.values.get("header").and_then(Json::as_bool).unwrap_or(true);
    let key = crate::dialogs::columns_key(&range, header);
    if d.values.get("__columnsFor").and_then(Json::as_str) != Some(key.as_str()) {
        let before: std::collections::HashMap<String, bool> = d
            .values
            .iter()
            .filter_map(|(k, v)| k.strip_prefix("col_").map(|letter| (format!("col_{letter}"), v.as_bool().unwrap_or(true))))
            .collect();
        d.fields = crate::dialogs::remove_duplicates_fields(app, &range, header);
        d.values.retain(|k, _| !k.starts_with("col_"));
        for f in &d.fields {
            if let crate::dialogs::Field::ColumnCheck { key, .. } = f {
                let ticked = before.get(key).copied().unwrap_or(true);
                d.values.insert(key.clone(), json!(ticked));
            }
        }
        d.values.insert("__columnsFor".into(), json!(key));
    }
    form_fields(ui, d);
    // The command compares at least one column: with every tick gone there is nothing to press.
    let any = d.values.iter().any(|(k, v)| k.starts_with("col_") && v.as_bool() == Some(true));
    ok_cancel_enabled(ui, confirm, open, any);
}

/// "Removed 4 duplicate rows, kept 5" — the sentence a sheet with no message cannot say.
pub(crate) fn duplicates_toast(ctx: &egui::Context, r: &Json) -> String {
    let lang = crate::i18n::current(ctx);
    let removed = r["removed"].as_u64().unwrap_or(0);
    let kept = r["remaining"].as_u64().unwrap_or(0);
    if removed == 0 {
        return lang.tr("No duplicate rows found").to_string();
    }
    lang.tr("Removed {removed} duplicate rows, kept {kept}").replace("{removed}", &removed.to_string()).replace("{kept}", &kept.to_string())
}
