//! Right-hand task panes: Comments, Watch Window, Selection Pane, Format Chart and Queries &
//! Connections.

pub(crate) mod pane_width;

use egui::{Ui, vec2};
use serde_json::{Value as Json, json};

use crate::theme::{self, Tokens};
use crate::{PaneKind, SheetApp};

/// The square every per-row action button takes (bring forward, send backward, delete). A row
/// reserves these and their gaps before it hands the rest to [`crate::widgets::list_row`].
const ROW_ACTION: f32 = 22.0;

/// Below this content width, a comment's actions move to a wrapping row of their own. The two
/// compact buttons then fit one at a time instead of pushing each other and the address out.
const COMPACT_COMMENT_WIDTH: f32 = 220.0;

/// The temporary store of unsent comment replies, keyed by document, sheet and cell address.
fn comment_drafts_id() -> egui::Id {
    egui::Id::unique("cella.comment_reply_drafts")
}

/// Drop every unsent comment reply. A closed Comments pane owns no draft: the comment a draft
/// belonged to may be deleted and another created in its cell before the pane is opened again.
fn clear_comment_drafts(ctx: &egui::Context) {
    ctx.data_mut(|data| {
        data.remove_temp::<std::collections::HashMap<(u64, String, String), String>>(comment_drafts_id());
    });
}

pub fn show(app: &mut SheetApp, ui: &mut Ui) {
    // The Comments pane is engine state (`review.showComments`, so agents can drive it); the other
    // panes are UI state. One pane shows at a time: opening another one closes Comments.
    if app.grid.pane.as_deref() == Some("comments") {
        app.grid.pane = None;
        app.run_or_alert("review.showComments", json!({"on": true}));
    } else if app.grid.pane.is_some() && app.session.comments_pane {
        app.run_or_alert("review.showComments", json!({"on": false}));
    }
    let pane = app.grid.pane.clone().or_else(|| app.session.comments_pane.then(|| "comments".to_string()));
    let Some(pane) = pane else {
        // No Comments pane: it was closed by command, by another pane, or by a window switch.
        clear_comment_drafts(ui.ctx());
        return;
    };
    if pane != "comments" {
        clear_comment_drafts(ui.ctx());
    }
    let t = Tokens::get(ui.ctx());
    let kind = match pane.as_str() {
        "comments" => PaneKind::Comments,
        "watch" => PaneKind::Watch,
        "selection" => PaneKind::Selection,
        "formatChart" => PaneKind::FormatChart,
        "queries" => PaneKind::Queries,
        _ => return,
    };
    let title = match kind {
        PaneKind::Comments => "Comments",
        PaneKind::Watch => "Watch Window",
        PaneKind::Selection => "Selection",
        PaneKind::FormatChart => format_pane_title(app),
        PaneKind::Queries => "Queries & Connections",
        PaneKind::PivotFields => "PivotTable Fields",
    };
    let frame = egui::Frame::NONE.fill(t.ribbon).inner_margin(10);
    pane_width::pane_panel(app, ui, kind, "task_pane", frame, |app, ui| {
        ui.horizontal(|ui| {
            // The close button claims its corner first. The title gets the rest and truncates
            // there, so a long title can never push the close button out of a narrow pane.
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let close = crate::widgets::icon_button(ui, crate::icons::Icon::Close, t.text_dim, "Close", vec2(22.0, 22.0));
                let title_room = ui.available_width();
                ui.allocate_ui_with_layout(vec2(title_room, 22.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(egui::Label::new(egui::RichText::new(crate::widgets::tr(ui, title)).font(theme::ui_bold(15.0))).truncate());
                });
                if close.clicked() {
                    if pane == "comments" {
                        app.run_or_alert("review.showComments", json!({"on": false}));
                        // Clear before the ScrollArea below draws this closing frame, so the
                        // comment list cannot write the unsent draft back after it is dropped.
                        clear_comment_drafts(ui.ctx());
                    }
                    app.grid.pane = None;
                }
            });
        });
        ui.separator();
        egui::ScrollArea::vertical().show(ui, |ui| match pane.as_str() {
            "comments" => comments(app, ui),
            "watch" => watch(app, ui),
            "selection" => selection(app, ui),
            "formatChart" => format_chart(app, ui),
            "queries" => queries(app, ui),
            _ => {}
        });
    });
}

/// The Format pane's title: the same pane serves a chart, a shape and a picture, and Excel names it
/// after the selected object.
fn format_pane_title(app: &SheetApp) -> &'static str {
    let kind =
        app.session.active().and_then(|d| d.wb.active()).and_then(|sh| crate::grid::selected_object(sh, app.selected_chart)).map(|(kind, _, _)| kind);
    title_of(kind)
}

/// The title for a selected object kind (`grid::selected_object`'s first field).
fn title_of(kind: Option<&str>) -> &'static str {
    match kind {
        Some("shape") => "Format Shape",
        Some("image") => "Format Picture",
        _ => "Format Chart Area",
    }
}

fn comments(app: &mut SheetApp, ui: &mut Ui) {
    let Some(d) = app.session.active() else { return };
    let Some(sh) = d.wb.active() else { return };
    let t = Tokens::get(ui.ctx());
    // The pane is a column, not a content-sized box: clamp this frame to the width it was given,
    // as the old per-card frame did, so a long author or the shared reply field cannot ask the
    // resizable panel to widen by a few points.
    ui.set_width(ui.available_width());
    let doc_uid = d.uid;
    let sheet = sh.name.clone();
    let list: Vec<(String, cella_engine::model::Comment)> = sh.comments.iter().map(|(c, m)| (c.a1(), m.clone())).collect();
    // An unfinished reply is transient interface state, so it is keyed by document, sheet and
    // cell instead of by the address alone: the same cell on another sheet is another comment.
    // Drafts whose comment no longer exists are dropped, so a reply is never handed to the next
    // comment that lands in that cell (deleted here or by any other command).
    let drafts_id = comment_drafts_id();
    let mut drafts: std::collections::HashMap<(u64, String, String), String> = ui.ctx().data_mut(|data| data.get_temp(drafts_id)).unwrap_or_default();
    // Drop only the drafts whose own document, sheet and cell no longer holds a comment. Checking
    // the drafts themselves is bounded by what the user started typing, not by every sheet and
    // comment in the workbook, and leaves the drafts of other open workbooks alone.
    drafts.retain(|(doc, sheet, cell), reply| {
        if reply.is_empty() {
            return false;
        }
        let Some(document) = app.session.documents().iter().find(|d| d.uid == *doc) else { return false };
        let Some(open) = document.wb.sheets.iter().find(|s| s.name == *sheet) else { return false };
        cella_engine::core::CellRef::parse(cell).is_some_and(|at| open.comments.contains_key(&at))
    });

    if list.is_empty() {
        ui.label(egui::RichText::new(crate::widgets::tr(ui, "There are no comments on this sheet.")).color(t.text_dim));
        ui.add_space(8.0);
        if crate::widgets::text_button(ui, "New Comment…", false, true).clicked() {
            app.open_dialog("comment", json!({"threaded": true}));
        }
        ui.ctx().data_mut(|data| data.insert_temp(drafts_id, drafts));
        return;
    }

    for (cell, c) in list {
        let key = (doc_uid, sheet.clone(), cell.clone());
        let mut draft = drafts.remove(&key).unwrap_or_default();
        let field_id = egui::Id::unique(("cella.comment_reply_field", doc_uid, sheet.as_str(), cell.as_str()));
        let mut deleted = false;

        // The item is flat on the pane: no card, no second surface. At a normal width the address
        // and author take the left side and wrap, while the row's actions keep their columns on
        // the right. Narrower than that, the actions get a wrapping row of their own so they can
        // never be squeezed out of reach or widen the panel.
        if ui.available_width() < COMPACT_COMMENT_WIDTH {
            ui.horizontal_wrapped(|ui| comment_meta(app, ui, &cell, &c, &t));
            ui.horizontal_wrapped(|ui| {
                comment_resolve_button(app, ui, &cell, c.resolved);
                comment_delete_button(app, ui, &cell, &mut deleted);
            });
        } else {
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                    comment_delete_button(app, ui, &cell, &mut deleted);
                    comment_resolve_button(app, ui, &cell, c.resolved);
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::TOP), |ui| {
                        ui.horizontal_wrapped(|ui| comment_meta(app, ui, &cell, &c, &t));
                    });
                });
            });
        }

        ui.label(egui::RichText::new(&c.text).color(t.text));
        for (a, txt) in &c.replies {
            // Indent the reply and name its author, rather than a glyph the interface font may
            // not carry: the arrow this drew was a font-dependent icon in content.
            ui.horizontal_wrapped(|ui| {
                ui.add_space(12.0);
                ui.label(egui::RichText::new(format!("{a}:")).color(t.text_dim));
                ui.label(egui::RichText::new(txt).color(t.text));
            });
        }

        // The reply is the shared field, named for assistive technology, and keeps its full row:
        // Resolve/Delete stay in the header and Send gets its own line below the field.
        let width = ui.available_width();
        // Enter surrenders the field's focus inside the TextEdit. Remember the focus before and
        // after the field is drawn: the response the shared field returns is the hover wrapper's
        // union and does not carry the TextEdit's id, so its own lost_focus() cannot answer this.
        let was_focused = ui.memory(|m| m.has_focus(field_id));
        let field = crate::widgets::text_field(ui, field_id, "Reply…", &mut draft, width, false);
        let focused = ui.memory(|m| m.has_focus(field_id));
        if draft.is_empty() && !focused {
            // The shared field has no placeholder slot; paint the hint inside its empty box in
            // the secondary token, so the placeholder still reads at body contrast.
            ui.painter().text(
                egui::pos2(field.rect.left() + 6.0, field.rect.center().y),
                egui::Align2::LEFT_CENTER,
                crate::widgets::tr(ui, "Reply…"),
                theme::ui_font(13.0),
                t.text_dim,
            );
        }
        let entered = was_focused && !focused && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if entered {
            // On Enter the field surrenders focus before the grid is drawn later in the frame.
            // Take that key out of the frame so the grid does not read it as Move Down/confirm
            // just because the reply field let go of the keyboard.
            ui.input_mut(|i| {
                i.consume_key(egui::Modifiers::NONE, egui::Key::Enter);
            });
        }
        let can_send = !draft.trim().is_empty();
        let mut send = false;
        // The row owns its 22 px height: a bare with_layout in the top-down pane would centre the
        // button in all the space left below it, far away from the field it sends from.
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if crate::widgets::text_button_compact(ui, "Send", false, can_send).clicked() {
                    send = true;
                }
            });
        });
        if can_send && (send || entered) {
            app.run_or_alert("review.replyComment", json!({"cell": cell, "text": draft}));
            draft.clear();
        }
        if !deleted && !draft.is_empty() {
            drafts.insert(key, draft);
        }
        ui.add_space(12.0);
    }
    ui.ctx().data_mut(|data| data.insert_temp(drafts_id, drafts));
}

/// The address, author and resolved marker of one comment. The caller owns the wrapping layout,
/// because the same metadata sits on the wide row and on its own narrow row.
fn comment_meta(app: &mut SheetApp, ui: &mut Ui, cell: &str, c: &cella_engine::model::Comment, t: &Tokens) {
    ui.scope(|ui| {
        // The address is the one way into the comment: keep it cobalt, and underline it at rest,
        // not only under the pointer.
        ui.visuals_mut().hyperlink_color = t.accent;
        if ui.link(egui::RichText::new(cell).strong().color(t.accent).underline()).clicked() {
            let _ = app.run("selection.set", json!({"cell": cell}));
            app.grid.ensure_visible = true;
        }
    });
    let room = ui.available_size_before_wrap().x;
    let author_width = ui.painter().layout_no_wrap(c.author.clone(), theme::ui_font(13.0), t.text_dim).size().x;
    if author_width > room {
        // Start the author on a line of its own so it never squeezes the address or the row's
        // actions. end_row, not a zero-height spacer: a zero-height allocation is not a row break
        // in a wrapping layout.
        ui.end_row();
    }
    ui.label(egui::RichText::new(&c.author).color(t.text_dim));
    if c.resolved {
        ui.label(egui::RichText::new(crate::widgets::tr(ui, "Resolved")).small().color(t.text_dim));
    }
}

fn comment_resolve_button(app: &mut SheetApp, ui: &mut Ui, cell: &str, resolved: bool) {
    if crate::widgets::text_button_compact(ui, if resolved { "Reopen" } else { "Resolve" }, false, true).clicked() {
        app.run_or_alert("review.resolveComment", json!({"cell": cell, "resolved": !resolved}));
    }
}

fn comment_delete_button(app: &mut SheetApp, ui: &mut Ui, cell: &str, deleted: &mut bool) {
    if crate::widgets::danger_button_compact(ui, "Delete", true).clicked() {
        app.run_or_alert("review.deleteComment", json!({"cell": cell}));
        *deleted = true;
    }
}

fn watch(app: &mut SheetApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    if crate::widgets::text_button(ui, "Add Watch (active cell)", false, true).clicked()
        && let Some(d) = app.session.active()
        && let Some(sh) = d.wb.active()
    {
        let r = format!("{}!{}", cella_engine::formula::quote_sheet(&sh.name), d.selection.active.a1());
        let _ = app.session.run("formulas.watchWindow", json!({"add": r}));
    }
    let list = app.session.run("formulas.watchWindow", json!({})).unwrap_or(Json::Null);
    egui::Grid::new("watch_grid").striped(true).num_columns(4).show(ui, |ui| {
        ui.strong(crate::widgets::tr(ui, "Cell"));
        ui.strong(crate::widgets::tr(ui, "Value"));
        ui.strong(crate::widgets::tr(ui, "Formula"));
        ui.label("");
        ui.end_row();
        for w in list.as_array().cloned().unwrap_or_default() {
            let cell = w["cell"].as_str().unwrap_or("").to_string();
            ui.label(&cell);
            ui.label(w["value"].as_str().unwrap_or(""));
            ui.label(w["formula"].as_str().unwrap_or(""));
            if crate::widgets::icon_button(ui, crate::icons::Icon::Close, t.text_dim, "Delete Watch", vec2(20.0, 20.0)).clicked() {
                let _ = app.session.run("formulas.watchWindow", json!({"remove": cell}));
            }
            ui.end_row();
        }
    });
}

fn selection(app: &mut SheetApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    let list = app.session.run("arrange.selectionPane", json!({})).unwrap_or(Json::Null);
    let items = list.as_array().cloned().unwrap_or_default();
    // PivotTable slicers and timelines live in their own sheet lists, which `arrange.selectionPane`
    // does not carry (the arrange commands stack charts, pictures and shapes only). They are read
    // from the sheet here so they can be selected and deleted from the same pane; bring forward /
    // send backward has no meaning for a widget outside that stacking order.
    let widgets: Vec<(String, u32)> = app
        .session
        .active()
        .and_then(|d| d.wb.active())
        .map(|sh| {
            sh.pivot_slicers
                .iter()
                .map(|s| (crate::widgets::tr(ui, "Slicer {}").replace("{}", &s.name), s.id))
                .chain(sh.pivot_timelines.iter().map(|t| (crate::widgets::tr(ui, "Timeline {}").replace("{}", &t.name), t.id)))
                .collect()
        })
        .unwrap_or_default();
    if items.is_empty() && widgets.is_empty() {
        ui.label(egui::RichText::new(crate::widgets::tr(ui, "There are no shapes, pictures, charts or slicers on this sheet.")).italics());
    }
    for it in items.iter().rev() {
        let kind = it["kind"].as_str().unwrap_or("").to_string();
        let id = it["id"].as_u64().unwrap_or(0) as u32;
        ui.horizontal(|ui| {
            let sel = app.selected_chart == Some(id);
            // The row is the shared list row, as wide as what the three buttons and their gaps
            // leave it: the pane is a list of objects, and a list is not a menu. The gaps are part
            // of the reservation — a row that leaves them out overflows by a few points a frame,
            // and a resizable panel widens to fit its content, so the pane crept to its maximum.
            let gap = ui.spacing().item_spacing.x;
            let room = (ui.available_width() - 3.0 * ROW_ACTION - 3.0 * gap - 1.0).max(60.0);
            let name = it["name"].as_str().unwrap_or("").to_string();
            if crate::widgets::list_row(ui, &name, None, sel, false, room).clicked() {
                app.selected_chart = Some(id);
            }
            let size = vec2(ROW_ACTION, ROW_ACTION);
            if crate::widgets::icon_button(ui, crate::icons::Icon::ChevronUp, t.text, "Bring Forward", size).clicked() {
                app.run_or_alert("arrange.bringForward", json!({"kind": kind, "id": id}));
            }
            if crate::widgets::icon_button(ui, crate::icons::Icon::Chevron, t.text, "Send Backward", size).clicked() {
                app.run_or_alert("arrange.sendBackward", json!({"kind": kind, "id": id}));
            }
            if crate::widgets::icon_button(ui, crate::icons::Icon::Close, t.text_dim, "Delete", size).clicked() {
                app.run_or_alert("object.delete", json!({"kind": kind, "id": id}));
            }
        });
    }
    for (name, id) in widgets {
        ui.horizontal(|ui| {
            let gap = ui.spacing().item_spacing.x;
            let room = (ui.available_width() - ROW_ACTION - gap - 1.0).max(60.0);
            if crate::widgets::list_row(ui, &name, None, app.selected_chart == Some(id), false, room).clicked() {
                app.selected_chart = Some(id);
            }
            if crate::widgets::icon_button(ui, crate::icons::Icon::Close, t.text_dim, "Delete", vec2(ROW_ACTION, ROW_ACTION)).clicked() {
                app.run_or_alert("slicer.delete", json!({"slicer": id}));
                if app.selected_chart == Some(id) {
                    app.selected_chart = None;
                }
            }
        });
    }
}

fn format_chart(app: &mut SheetApp, ui: &mut Ui) {
    crate::chart_format::show(app, ui);
}

/// Queries & Connections: the saved Get & Transform queries, their steps and a preview of what
/// they produce. Every button runs a `data.query.*` command, so the pane is a view of engine state
/// and nothing it does is unreachable from the control channel.
fn queries(app: &mut SheetApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    let list = app.session.run("data.query.list", json!({})).unwrap_or(Json::Null);
    let queries = list.as_array().cloned().unwrap_or_default();
    ui.horizontal(|ui| {
        if crate::widgets::text_button(ui, "Refresh All", false, true).clicked() {
            let lang = app.ui.language;
            let outcome = app.session.run("data.refreshAll", json!({}));
            match outcome {
                Ok(v) => {
                    let feedback = crate::sql_feedback::refresh_feedback(lang, &v, true);
                    if feedback.problem {
                        if let Some(message) = feedback.message {
                            app.message = Some(("SQL".into(), message));
                        }
                    } else if let Some(toast) = feedback.toast {
                        app.toast = Some((toast, crate::now_ms()));
                    } else {
                        let n = v["queries"].as_array().map_or(0, Vec::len);
                        app.toast = Some((crate::widgets::tr(ui, "Refreshed {}").replace("{}", &n.to_string()), crate::now_ms()));
                    }
                }
                Err(e) => app.message = Some(("Cella".into(), crate::clean_error(&e))),
            }
        }
        if crate::widgets::text_button(ui, "Add from file to model…", false, true).clicked()
            && let Some(path) = app.services.pick_open.as_ref().and_then(|pick| pick())
        {
            // A file the model keeps as a file: the engine reads its rows, so the table may be
            // bigger than a sheet — and bigger than the model caches in the document.
            match app.session.run("data.model.loadFile", json!({"path": path})) {
                Ok(v) => {
                    let rows = v["rows"].as_u64().unwrap_or(0);
                    app.toast = Some((crate::widgets::tr(ui, "Loaded {} rows").replace("{}", &rows.to_string()), crate::now_ms()));
                }
                Err(e) => app.message = Some(("Cella".into(), crate::clean_error(&e))),
            }
        }
        if crate::widgets::text_button(ui, "New query from file…", false, true).clicked()
            && let Some(path) = app.services.pick_open.as_ref().and_then(|pick| pick())
        {
            // A query is a recipe over a file, so the pane asks for the file and keeps the recipe:
            // the Data tab's Get Data opens the same file as a workbook instead.
            match app.session.run("data.query.add", json!({"source": source_for_path(&path)})) {
                Ok(_) => app.toast = Some((crate::widgets::tr(ui, "Query added").to_string(), crate::now_ms())),
                Err(e) => app.message = Some(("Cella".into(), crate::clean_error(&e))),
            }
        }
    });
    // SQL queries saved with the workbook are connections too: the pane lists them so one can be
    // refreshed on its own instead of reaching for Refresh All.
    let sql = app.session.run("data.sqlList", json!({})).unwrap_or(Json::Null);
    let sql_queries = sql["queries"].as_array().cloned().unwrap_or_default();
    if !sql_queries.is_empty() {
        ui.add_space(6.0);
        ui.label(egui::RichText::new(crate::widgets::tr(ui, "SQL queries")).font(theme::ui_bold(12.0)).color(t.text_dim));
        for q in &sql_queries {
            let name = q["name"].as_str().unwrap_or("").to_string();
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(&name).font(theme::ui_bold(13.0)));
                if crate::widgets::text_button(ui, "Refresh", false, true).clicked() {
                    let lang = app.ui.language;
                    let outcome = app.session.run("data.sqlRefresh", json!({"name": name}));
                    crate::sql_feedback::apply_refresh_outcome(app, lang, outcome, false);
                }
                let sheet = q["sheet"].as_str().unwrap_or("");
                ui.label(egui::RichText::new(format!("→ {sheet}")).small().weak());
                if !q["authorized"].as_bool().unwrap_or(false) {
                    ui.label(egui::RichText::new(crate::widgets::tr(ui, "needs authorization")).small().weak());
                    if crate::widgets::text_button_compact(ui, "Review…", false, true).clicked() {
                        app.open_dialog("sqlQuery", json!({"reviewQuery": name}));
                    }
                }
            });
        }
    }
    ui.add_space(4.0);
    if queries.is_empty() {
        // A workbook may hold only saved SQL queries: saying there are no queries at all would be
        // wrong, and the list above already shows them.
        if sql_queries.is_empty() {
            ui.label(egui::RichText::new(crate::widgets::tr(ui, "No queries yet. Get Data (Text/CSV) makes one.")).color(t.text_dim));
        }
        // A model can hold tables with no query beside them (a file added from the button above),
        // and the pane is where what is in it is read.
        model_section(app, ui);
        return;
    }
    for q in &queries {
        let name = q["name"].as_str().unwrap_or("").to_string();
        let selected = app.grid.query_selected.as_deref() == Some(name.as_str());
        let kind = q["kind"].as_str().unwrap_or("");
        let path = q["path"].as_str().unwrap_or("");
        let sheet = q["sheet"].as_str().unwrap_or("");
        let steps = q["steps"].as_array().cloned().unwrap_or_default();
        let columns = q["columns"].as_array().cloned().unwrap_or_default();
        egui::Frame::NONE.fill(if selected { t.sel_fill } else { t.ribbon }).inner_margin(8).corner_radius(5.0).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                // A chevron that turns when the card is open, drawn from the icon set.
                let (caret, turn) = if selected { (crate::icons::Icon::ChevronUp, "Collapse") } else { (crate::icons::Icon::Chevron, "Expand") };
                let r = crate::widgets::icon_button(ui, caret, t.text_dim, turn, vec2(20.0, 20.0));
                if r.clicked() {
                    app.grid.query_selected = if selected { None } else { Some(name.clone()) };
                }
                let title = egui::RichText::new(&name).font(theme::ui_bold(13.0));
                if ui.selectable_label(selected, title).clicked() {
                    app.grid.query_selected = if selected { None } else { Some(name.clone()) };
                }
                if crate::widgets::text_button(ui, "Refresh", false, true).clicked() {
                    match app.session.run("data.query.refresh", json!({"name": name})) {
                        Ok(_) => app.toast = Some((crate::widgets::tr(ui, "Refreshed {}").replace("{}", "1"), crate::now_ms())),
                        Err(e) => app.message = Some(("Cella".into(), crate::clean_error(&e))),
                    }
                }
                if crate::widgets::text_button_compact(ui, "Delete", false, true).clicked() {
                    match app.session.run("data.query.delete", json!({"name": name})) {
                        Ok(_) => {
                            if selected {
                                app.grid.query_selected = None;
                            }
                            app.toast = Some((crate::widgets::tr(ui, "Query deleted").to_string(), crate::now_ms()));
                        }
                        Err(e) => app.message = Some(("Cella".into(), crate::clean_error(&e))),
                    }
                }
            });
            // Where the data comes from, in one line: kind, file, and the sheet it loads onto.
            let mut detail = kind.to_string();
            if !path.is_empty() {
                detail.push_str(" · ");
                detail.push_str(path);
            }
            if !sheet.is_empty() {
                detail.push_str(&format!(" → {sheet}"));
            }
            ui.label(egui::RichText::new(detail).color(t.text_dim).size(11.0));
            if selected {
                ui.add_space(4.0);
                ui.label(egui::RichText::new(crate::widgets::tr(ui, "Steps")).strong());
                for (i, step) in steps.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(format!("{}. {}", i + 1, crate::widgets::tr(ui, step.as_str().unwrap_or("")))).size(12.0));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if crate::widgets::icon_button(ui, crate::icons::Icon::Close, t.text_dim, "Remove step", vec2(16.0, 16.0)).clicked() {
                                match app.session.run("data.query.removeStep", json!({"name": name, "index": i})) {
                                    Ok(_) => app.toast = Some((crate::widgets::tr(ui, "Step removed").to_string(), crate::now_ms())),
                                    Err(e) => app.message = Some(("Cella".into(), crate::clean_error(&e))),
                                }
                            }
                        });
                    });
                }
                if !columns.is_empty() {
                    ui.add_space(4.0);
                    preview(app, ui, &name);
                }
            }
        });
        ui.add_space(4.0);
    }
    model_section(app, ui);
}

/// The data model, as the pane shows it: the tables a query loaded without a sheet, and the
/// measures defined over them. Read-only here — the relationships and formulas are commands and a
/// field list is the next round — but seeing what is in the model is what makes a measure that
/// reads it explicable.
fn model_section(app: &mut SheetApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    let tables = app.session.run("data.model.tables", json!({})).unwrap_or(Json::Null);
    let measures = app.session.run("data.measure.list", json!({})).unwrap_or(Json::Null);
    let tables = tables.as_array().cloned().unwrap_or_default();
    let measures = measures.as_array().cloned().unwrap_or_default();
    if tables.is_empty() && measures.is_empty() {
        return;
    }
    ui.add_space(6.0);
    ui.separator();
    ui.label(egui::RichText::new(crate::widgets::tr(ui, "Data model")).font(theme::ui_bold(13.0)));
    for table in &tables {
        let name = table["name"].as_str().unwrap_or("");
        let rows = table["rows"].as_u64().unwrap_or(0);
        let cols = table["columns"].as_array().map_or(0, Vec::len);
        // A table whose rows are a file's says so: its size is the file's, not the document's.
        let line = if table["file"].as_bool().unwrap_or(false) {
            format!("{name}  ·  {rows} × {cols}  ·  {}", crate::widgets::tr(ui, "file"))
        } else {
            format!("{name}  ·  {rows} × {cols}")
        };
        ui.label(egui::RichText::new(line).size(12.0));
    }
    if !measures.is_empty() {
        ui.add_space(4.0);
        ui.label(egui::RichText::new(crate::widgets::tr(ui, "Measures")).strong());
        for m in &measures {
            let name = m["name"].as_str().unwrap_or("");
            let formula = m["formula"].as_str().unwrap_or("");
            ui.label(egui::RichText::new(format!("{name} = {formula}")).size(12.0).color(t.text_dim));
        }
    }
}

/// The query source a picked file becomes, by extension: a csv (a tab-delimited text file gets a
/// tab), a json, an xlsx sheet or a parquet file. Anything else is read as csv, which is what the
/// extension-less export of most tools is.
fn source_for_path(path: &str) -> Json {
    let ext = std::path::Path::new(path).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "json" => json!({"kind": "json", "path": path}),
        "xlsx" | "xlsm" => json!({"kind": "xlsx", "path": path}),
        "parquet" => json!({"kind": "parquet", "path": path}),
        "tsv" | "txt" => json!({"kind": "csv", "path": path, "delimiter": "	"}),
        _ => json!({"kind": "csv", "path": path}),
    }
}

/// The first rows of a query, as the pipeline leaves them: the editor's whole point is that a step
/// can be judged by what it does to the data, and a failing step is reported where it stops.
fn preview(app: &mut SheetApp, ui: &mut Ui, name: &str) {
    let t = Tokens::get(ui.ctx());
    let pv = match app.session.run("data.query.preview", json!({"name": name, "limit": 10})) {
        Ok(v) => v,
        Err(e) => {
            ui.label(egui::RichText::new(e).color(t.danger).size(11.0));
            return;
        }
    };
    if let Some(failed) = pv["failed"].as_object() {
        let msg = failed.get("error").and_then(Json::as_str).unwrap_or("");
        ui.label(egui::RichText::new(crate::widgets::tr(ui, msg)).color(t.danger).size(11.0));
    }
    let columns = pv["columns"].as_array().cloned().unwrap_or_default();
    let rows = pv["rows"].as_array().cloned().unwrap_or_default();
    egui::ScrollArea::horizontal().id_salt(("query_preview", name)).show(ui, |ui| {
        egui::Grid::new(("query_preview_grid", name)).striped(true).show(ui, |ui| {
            for c in &columns {
                ui.strong(c.as_str().unwrap_or(""));
            }
            ui.end_row();
            for row in &rows {
                for cell in row.as_array().cloned().unwrap_or_default() {
                    let text = match cell {
                        Json::Null => String::new(),
                        Json::String(s) => s,
                        other => other.to_string(),
                    };
                    ui.label(text);
                }
                ui.end_row();
            }
        });
    });
    let total = pv["total"].as_u64().unwrap_or(0);
    let mut footer = crate::widgets::tr(ui, "{} rows").replace("{}", &total.to_string());
    if pv["truncated"].as_bool().unwrap_or(false) {
        footer.push_str(&format!(" ({})", crate::widgets::tr(ui, "first 10 shown")));
    }
    ui.label(egui::RichText::new(footer).color(t.text_dim).size(11.0));
}

#[cfg(test)]
mod tests {
    use super::title_of;

    #[test]
    fn the_format_pane_is_titled_after_the_object() {
        assert_eq!(title_of(Some("shape")), "Format Shape");
        assert_eq!(title_of(Some("image")), "Format Picture");
        // A chart, a slicer and an empty selection all keep the chart title the pane shipped with.
        for other in [Some("chart"), Some("slicer"), Some("timeline"), None] {
            assert_eq!(title_of(other), "Format Chart Area", "{other:?}");
        }
    }
}
