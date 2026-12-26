//! The PivotTable Fields task pane: shown on the right when the active cell is in a pivot
//! report. Ticking a field adds it (text → Rows, numbers → Values); each area lists its fields
//! with move/remove menus. Fields also drag: from the list into an area, between areas, and
//! within an area to reorder — the menu stays as the keyboard-accessible path. Everything runs
//! `pivot.*` commands.
//!
//! The pane stays up while its own commands recompute the report: ticking a field off can
//! shrink the report away from the active cell, and a failed field-list refresh must not
//! unmount the pane for a frame. It closes from its own close button, and reopens when the
//! selection moves into a pivot report again.

use egui::{Ui, vec2};
use serde_json::{Value as Json, json};

use crate::PaneKind;
use crate::SheetApp;
use crate::i18n;
use crate::theme::{self, Tokens};

/// Whether the active cell is inside a pivot report (so the pane should show).
pub fn active_pivot(app: &SheetApp) -> Option<String> {
    let d = app.session.active()?;
    let sh = d.wb.active()?;
    let a = d.selection.active;
    sh.pivots.iter().find(|p| p.last_range.is_some_and(|r| r.contains(a)) || p.anchor == a).map(|p| p.name.clone())
}

/// Σ Values (two or more value fields) sits in Rows or Columns; it moves only between them.
/// It is the pane's own pseudo-field name, not a source field's.
const VALUES_FIELD: &str = "Σ Values";

/// The height every area box shows, whatever it holds. A box that grew or shrank with its
/// fields pushed the areas below it down on every tick; the box is now this tall always and
/// its rows scroll inside it.
const AREA_VIEW_H: f32 = 88.0;

/// One field row's height, shared by the area rows and the insertion line between them.
const AREA_ROW_H: f32 = 20.0;

/// The four areas by their command names.
const AREAS: [(&str, &str); 4] = [("filters", "Filters"), ("columns", "Columns"), ("rows", "Rows"), ("values", "Values")];

fn area_static(name: &str) -> Option<&'static str> {
    AREAS.iter().find(|(k, _)| *k == name).map(|(k, _)| *k)
}

/// What a drag carries: the field (a source name from the list, a caption from Values, or Σ
/// Values) and the area it started in — `None` for a field the list has not placed yet.
#[derive(Clone, Debug, PartialEq, Eq)]
struct DraggedField {
    field: String,
    from: Option<&'static str>,
}

/// What releasing a drag over an area should run. `position` is an engine index: for a move
/// within one area it counts after the field is taken out (the engine removes, then inserts).
/// `Stay` is a legal drop back onto the field's own place (nothing runs, and the area takes
/// the accent insertion line, not the danger outline); `Invalid` is a target that cannot
/// take the field at all (Σ Values outside Rows/Columns) and draws that outline.
#[derive(Clone, Debug, PartialEq, Eq)]
enum DropAction {
    Add { area: &'static str, position: usize },
    Move { from: &'static str, to: &'static str, position: usize },
    MoveValues { to: &'static str, position: Option<usize> },
    Stay,
    Invalid,
}

/// Where `display_insert` (a slot in the shown list, Σ Values included) lands in engine
/// indexes: Σ Values is not a real field, so slots past it count one less. Moving within the
/// same area counts past the dragged field too, because the engine takes it out first.
fn engine_position(display_insert: usize, display: &[String], drag: &DraggedField, same_area: bool) -> usize {
    let sigma = display.iter().position(|f| f == VALUES_FIELD);
    let past_sigma = |slot: usize| slot - usize::from(sigma.is_some_and(|s| s < slot));
    let mut at = past_sigma(display_insert);
    if same_area && let Some(shown) = display.iter().position(|f| f.eq_ignore_ascii_case(&drag.field)) {
        let dragged = past_sigma(shown);
        if dragged < at {
            at -= 1;
        }
    }
    at
}

/// The action for dropping `drag` into the area showing `display`, at the slot
/// `display_insert` (0 = above the first row). `sigma_real` is the Σ Values position the
/// engine reports (its index among the real Rows fields), when Values sits in Rows.
fn drop_action(drag: &DraggedField, to: &'static str, display: &[String], display_insert: usize, sigma_real: Option<usize>) -> DropAction {
    if drag.field == VALUES_FIELD {
        if !matches!(to, "rows" | "columns") {
            return DropAction::Invalid;
        }
        if to == "columns" {
            if drag.from == Some("columns") {
                // Already last in Columns: dropping it there again changes nothing.
                return DropAction::Stay;
            }
            // In Columns Σ Values always follows the last column field.
            return DropAction::MoveValues { to, position: None };
        }
        let sigma = display.iter().position(|f| f == VALUES_FIELD);
        let real_len = display.len() - usize::from(sigma.is_some());
        let mut real = display_insert;
        if sigma.is_some_and(|s| s < display_insert) {
            real -= 1;
        }
        let position = (real < real_len).then_some(real);
        if drag.from == Some("rows") && position == sigma_real {
            return DropAction::Stay;
        }
        return DropAction::MoveValues { to, position };
    }
    match drag.from {
        None => DropAction::Add { area: to, position: engine_position(display_insert, display, drag, false) },
        Some(from) if from == to => {
            let position = engine_position(display_insert, display, drag, true);
            // Back on its own slot (either side of its centre) is where it already is.
            let sigma = display.iter().position(|f| f == VALUES_FIELD);
            let own =
                display.iter().position(|f| f.eq_ignore_ascii_case(&drag.field)).map(|shown| shown - usize::from(sigma.is_some_and(|s| s < shown)));
            if own == Some(position) { DropAction::Stay } else { DropAction::Move { from, to, position } }
        }
        Some(from) => DropAction::Move { from, to, position: engine_position(display_insert, display, drag, false) },
    }
}

/// The slot a pointer at `y` falls in: above a row's centre is before it, below is after it.
fn insert_slot(y: f32, rows: &[egui::Rect]) -> usize {
    rows.iter().filter(|r| y > r.center().y).count()
}

/// The pane's pinned state, kept in egui's temp data: which pivots the user closed from the
/// pane (per document), and each document's last active cell, so a selection move back into
/// a report reopens its pane. A closed pane that the active cell merely stays inside — the
/// tick that removes the last field shrinks the report around it — stays closed.
#[derive(Clone, Default)]
struct PanePin {
    closed: std::collections::HashSet<(u64, String)>,
    selection: std::collections::HashMap<u64, (u32, u32)>,
}

fn pin_id() -> egui::Id {
    egui::Id::unique("cella.pivot_pane_pin")
}

fn pivot_exists(app: &SheetApp, name: &str) -> bool {
    app.session.active().and_then(|d| d.wb.active()).is_some_and(|sh| sh.pivots.iter().any(|p| p.name.eq_ignore_ascii_case(name)))
}

/// Runs a drop as the same command its menu entry runs, with the landing position added.
fn run_drop(app: &mut SheetApp, pivot: &str, drag: &DraggedField, action: DropAction) {
    match action {
        DropAction::Add { area, position } => {
            app.run_or_alert("pivot.addField", json!({"pivot": pivot, "field": drag.field, "area": area, "position": position}));
        }
        DropAction::Move { from, to, position } => {
            app.run_or_alert("pivot.moveField", json!({"pivot": pivot, "field": drag.field, "from": from, "to": to, "position": position}));
        }
        DropAction::MoveValues { to, position } => {
            if let Some(from) = drag.from {
                let mut params = json!({"pivot": pivot, "field": VALUES_FIELD, "from": from, "to": to});
                if let Some(position) = position {
                    params["position"] = json!(position);
                }
                app.run_or_alert("pivot.moveField", params);
            }
        }
        DropAction::Stay | DropAction::Invalid => {}
    }
}

/// The line between rows where a drop at `insert_at` will land, clipped to the area box
/// (a row scrolled out of view shows no line rather than one in the wrong place).
fn paint_insert_line(painter: &egui::Painter, zone: egui::Rect, rows: &[egui::Rect], insert_at: usize, color: egui::Color32) {
    let y = if rows.is_empty() {
        zone.top() + AREA_ROW_H / 2.0
    } else if insert_at == 0 {
        rows[0].top()
    } else if insert_at >= rows.len() {
        rows[rows.len() - 1].bottom()
    } else {
        (rows[insert_at - 1].bottom() + rows[insert_at].top()) / 2.0
    };
    if y < zone.top() || y > zone.bottom() {
        return;
    }
    painter.rect_filled(egui::Rect::from_min_max(egui::pos2(zone.left() + 3.0, y - 1.0), egui::pos2(zone.right() - 3.0, y + 1.0)), 1.0, color);
}

/// A full outline (never a one-sided bar) in `color` around an area that cannot take the drop.
fn paint_zone_outline(painter: &egui::Painter, zone: egui::Rect, color: egui::Color32) {
    let w = 2.0;
    painter.rect_filled(egui::Rect::from_min_max(zone.min, egui::pos2(zone.right(), zone.top() + w)), 1.0, color);
    painter.rect_filled(egui::Rect::from_min_max(egui::pos2(zone.left(), zone.bottom() - w), zone.max), 1.0, color);
    painter.rect_filled(egui::Rect::from_min_max(zone.min, egui::pos2(zone.left() + w, zone.bottom())), 1.0, color);
    painter.rect_filled(egui::Rect::from_min_max(egui::pos2(zone.right() - w, zone.top()), zone.max), 1.0, color);
}

pub fn show(app: &mut SheetApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    let lang = i18n::current(ui.ctx());
    let Some(uid) = app.session.active().map(|d| d.uid) else { return };
    // Reopen on a selection move: closed from the pane, the pane stays closed while the
    // active cell stays put (however the report moves around it), and returns when the
    // selection moves into a report again.
    let mut pin: PanePin = ui.ctx().data_mut(|data| data.get_temp::<PanePin>(pin_id())).unwrap_or_default();
    let active_name = active_pivot(app);
    let cell = app.session.active().map(|d| (d.selection.active.row, d.selection.active.col));
    let selection_moved = pin.selection.get(&uid) != cell.as_ref();
    if let Some(cell) = cell {
        pin.selection.insert(uid, cell);
    }
    if selection_moved && let Some(n) = &active_name {
        pin.closed.remove(&(uid, n.clone()));
    }
    ui.ctx().data_mut(|data| data.insert_temp(pin_id(), pin.clone()));
    // The pivot this pane shows: the one at the active cell, or — when the last command
    // this pane ran shrank the report away from the active cell — the one it already shows.
    let name = match active_name {
        Some(n) => n,
        None => match app.grid.pivot_fields.as_ref() {
            Some(((cached_uid, _, cached), _)) if *cached_uid == uid => cached.clone(),
            _ => return,
        },
    };
    if pin.closed.contains(&(uid, name.clone())) {
        return;
    }
    let Some(revision) = app.session.active().map(|d| d.revision) else { return };
    let key = (uid, revision, name.clone());
    if app.grid.pivot_fields.as_ref().is_none_or(|(k, _)| *k != key) {
        match app.session.run("pivot.fields", json!({"pivot": name})) {
            Ok(info) => app.grid.pivot_fields = Some((key, info)),
            // A failed refresh keeps the last good list on screen (the pane must not
            // unmount for a frame) — unless the pivot itself is gone.
            Err(_) => {
                let stale = app.grid.pivot_fields.as_ref().is_some_and(|((u, _, n), _)| *u == uid && n.eq_ignore_ascii_case(&name));
                if !stale {
                    if !pivot_exists(app, &name) {
                        app.grid.pivot_fields = None;
                    }
                    return;
                }
            }
        }
    }
    let Some((_, info)) = app.grid.pivot_fields.clone() else { return };
    let frame = egui::Frame::NONE.fill(t.ribbon).inner_margin(10);
    crate::panes::pane_width::pane_panel(app, ui, PaneKind::PivotFields, "pivot_pane", frame, |app, ui| {
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let close = crate::widgets::icon_button(ui, crate::icons::Icon::Close, t.text_dim, "Close", vec2(22.0, 22.0));
                let title_room = ui.available_width();
                ui.allocate_ui_with_layout(vec2(title_room, 22.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(egui::Label::new(egui::RichText::new(lang.tr("PivotTable Fields")).font(theme::ui_bold(15.0))).truncate());
                });
                if close.clicked() {
                    // Pin it closed for this document; a selection move reopens it (above).
                    let mut pin: PanePin = ui.ctx().data_mut(|data| data.get_temp::<PanePin>(pin_id())).unwrap_or_default();
                    pin.closed.insert((uid, name.clone()));
                    ui.ctx().data_mut(|data| data.insert_temp(pin_id(), pin));
                }
            });
        });
        let list_title_rect = ui.label(egui::RichText::new(lang.tr("Choose fields to add to report:")).small().color(t.text_dim)).rect;
        ui.add_space(4.0);
        let fields = info["fields"].as_array().cloned().unwrap_or_default();
        // No scrollbar widget on the field list: an animating scrollbar (shown while the
        // pointer is over the list) registers a drag widget over the rows and can steal
        // the field drag itself (qa7 diag: dragged id ended in the scroll area's
        // "vscroll" widget). The list still scrolls; it just carries no thumb to grab.
        let list_out = egui::ScrollArea::vertical()
            .max_height(220.0)
            .auto_shrink([false, true])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .scroll_source(egui::scroll_area::ScrollSource::MOUSE_WHEEL)
            .id_salt("pv_fields")
            .show(ui, |ui| {
                for f in &fields {
                    let fname = f["name"].as_str().unwrap_or("").to_string();
                    let areas: Vec<String> =
                        f["areas"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
                    let mut on = !areas.is_empty();
                    let numeric = f["numeric"].as_bool().unwrap_or(false);
                    // The row drags as well as ticks: starting a drag carries the field (and
                    // the area it is in, if any) to whichever area it is dropped on. A plain
                    // click still ticks, and Space on the focused box still toggles it.
                    //
                    // The row is the same construction as the area rows below: the
                    // click_and_drag row widget is allocated first (it carries the drag
                    // payload), and the checkbox is drawn inside it afterwards so egui's hit
                    // test reports the click to the checkbox and the drag to the row. Drawing
                    // the checkbox first and overlaying a drag widget on top of it (the two
                    // earlier attempts, qa5/qa6) never landed the drop.
                    let from = areas.first().and_then(|a| area_static(a));
                    let samples: Vec<String> =
                        f["samples"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
                    let (rect, row) = ui.allocate_exact_size(vec2(ui.available_width(), AREA_ROW_H), egui::Sense::click_and_drag());
                    row.dnd_set_drag_payload(DraggedField { field: fname.clone(), from });
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
                    let r = child.checkbox(&mut on, egui::RichText::new(&fname).font(theme::ui_font(13.0)));
                    // A click on the box is the checkbox's own (it already flipped `on`); a
                    // click on the rest of the row lands on the row widget, so flip here.
                    // The hit test gives the click to exactly one of them, never both.
                    if row.clicked() && !r.changed() {
                        on = !on;
                    }
                    if r.changed() || row.clicked() {
                        let res = if on {
                            app.run("pivot.addField", json!({"pivot": name, "field": fname, "area": if numeric { "values" } else { "rows" }}))
                        } else {
                            app.run("pivot.removeField", json!({"pivot": name, "field": fname}))
                        };
                        if let Err(e) = res {
                            app.message = Some((lang.tr("PivotTable").to_string(), crate::clean_error(&e)));
                        }
                    }
                    row.on_hover_text(samples.join(", "));
                }
            });
        ui.separator();
        let list_hint_rect =
            ui.label(egui::RichText::new(lang.tr("Drag fields into an area, or use a field's menu:")).small().color(t.text_dim)).rect;
        // Dragging a placed field back onto the list removes it from the report (the
        // drag-out path, next to unticking its box). The whole list block accepts the
        // drop — its heading above the rows and the hint below them included, not just
        // the rows' own height: the scroll viewport reports its full max height, which
        // would reach down over the Filters heading and swallow its drops, so the rect
        // is instead bounded by the heading and hint labels and the viewport's width.
        // Σ Values is not a field, so it cannot be dropped here — it takes the danger
        // outline, like Filters/Values.
        let list_rect = egui::Rect::from_x_y_ranges(list_out.inner_rect.x_range(), egui::Rangef::new(list_title_rect.min.y, list_hint_rect.max.y));
        let list_hit = ui.interact(list_rect, ui.make_persistent_id("pv_field_list_drop"), egui::Sense::hover());
        if let Some(drag) = list_hit.dnd_hover_payload::<DraggedField>() {
            let color = if drag.field == VALUES_FIELD { t.danger } else { t.accent };
            paint_zone_outline(ui.painter(), list_rect, color);
        }
        if let Some(drag) = list_hit.dnd_release_payload::<DraggedField>()
            && drag.field != VALUES_FIELD
            && let Some(from) = drag.from
        {
            app.run_or_alert("pivot.removeField", json!({"pivot": name, "field": drag.field, "area": from}));
        }
        let area = |key: &str| -> Vec<String> {
            info["pivot"][key]
                .as_array()
                .or(info[key].as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x["name"].as_str().or(x["field"].as_str()).or(x["sourceCol"].as_str()).or(x.as_str()).map(str::to_string))
                        .collect()
                })
                .unwrap_or_default()
        };
        let values_key = if info["valuesOnRows"].as_bool().unwrap_or(false) { "rows" } else { "columns" };
        let values_at = info["valuesPosition"].as_u64().map(|p| p as usize);
        let area_with_values = |key: &str| -> Vec<String> {
            let mut v = area(key);
            if key == values_key && area("values").len() > 1 {
                let at = values_at.unwrap_or(v.len()).min(v.len());
                v.insert(at, VALUES_FIELD.to_string());
            }
            v
        };
        ui.columns(2, |cols| {
            for (i, (key, label)) in AREAS.iter().enumerate() {
                let ui = &mut cols[i % 2];
                let header_rect = ui.label(egui::RichText::new(lang.tr(label)).strong()).rect;
                let display = area_with_values(key);
                let dest = area_static(key).unwrap_or("rows");
                let mut row_rects: Vec<egui::Rect> = Vec::with_capacity(display.len());
                let zone = egui::Frame::NONE.fill(t.window).corner_radius(4.0).inner_margin(4.0).show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt(("pv_area", *key))
                        .max_height(AREA_VIEW_H)
                        .auto_shrink([false, false])
                        // Wheel-only scrolling, as on the field list: a scrollbar thumb
                        // widget must never be able to steal a field row's drag.
                        .scroll_source(egui::scroll_area::ScrollSource::MOUSE_WHEEL)
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            for f in &display {
                                let is_values = f.as_str() == VALUES_FIELD;
                                // Σ Values is the pane's own pseudo-field name, not a source field's, so the
                                // button shows it in this language while the command still gets the English.
                                let shown = if is_values { lang.tr(VALUES_FIELD) } else { f.as_str() };
                                // The field is a row, and its menu is the app's menu: the shared rows with
                                // their letters, so a pivot field's menu looks like the cell's.
                                let (rect, b) = ui.allocate_exact_size(vec2(ui.available_width(), AREA_ROW_H), egui::Sense::click_and_drag());
                                row_rects.push(rect);
                                // Dragging this row carries the field; a click still opens its menu.
                                b.dnd_set_drag_payload(DraggedField { field: f.clone(), from: Some(dest) });
                                if b.hovered() {
                                    ui.painter().rect_filled(rect, 4.0, t.hover);
                                }
                                if b.dragged() {
                                    ui.painter().rect_filled(rect, 4.0, t.pressed);
                                }
                                ui.painter().text(
                                    egui::pos2(rect.left() + 8.0, rect.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    shown,
                                    theme::ui_font(12.5),
                                    t.text,
                                );
                                crate::icons::paint(
                                    ui.painter(),
                                    egui::Rect::from_center_size(egui::pos2(rect.right() - 8.0, rect.center().y), vec2(9.0, 9.0)),
                                    crate::icons::Icon::Chevron,
                                    t.text_dim,
                                );
                                b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, shown));
                                egui::Popup::menu(&b).show(|ui| {
                                    // Every row is `(English label, what it runs)`; the label is translated
                                    // as it is drawn and its first free letter is the menu's key.
                                    let mut rows: Vec<(&str, Option<(&str, &str)>)> = Vec::new();
                                    for (to, l) in [
                                        ("rows", "Move to Row Labels"),
                                        ("columns", "Move to Column Labels"),
                                        ("filters", "Move to Report Filter"),
                                        ("values", "Move to Values"),
                                    ] {
                                        if to != *key && (!is_values || matches!(to, "rows" | "columns")) {
                                            rows.push((l, Some(("move", to))));
                                        }
                                    }
                                    if *key == "values" && !is_values {
                                        rows.push(("-", None));
                                        for (func, l) in [
                                            ("sum", "Summarize by Sum"),
                                            ("count", "Summarize by Count"),
                                            ("average", "Summarize by Average"),
                                            ("max", "Summarize by Max"),
                                            ("min", "Summarize by Min"),
                                        ] {
                                            rows.push((l, Some(("func", func))));
                                        }
                                        for (sa, l) in [
                                            ("normal", "Show as No Calculation"),
                                            ("percentOfGrandTotal", "Show as % of Grand Total"),
                                            ("runningTotal", "Show as Running Total"),
                                            ("rank", "Show as Rank"),
                                        ] {
                                            rows.push((l, Some(("showAs", sa))));
                                        }
                                    } else if !is_values {
                                        rows.push(("-", None));
                                        for (o, l) in [("asc", "Sort A to Z"), ("desc", "Sort Z to A")] {
                                            rows.push((l, Some(("sort", o))));
                                        }
                                        for (g, l) in [
                                            ("years", "Group by Years"),
                                            ("quarters", "Group by Quarters"),
                                            ("months", "Group by Months"),
                                            ("none", "Ungroup"),
                                        ] {
                                            rows.push((l, Some(("group", g))));
                                        }
                                    }
                                    rows.push(("-", None));
                                    rows.push(("Remove Field", Some(("remove", ""))));
                                    let labels: Vec<String> = rows.iter().map(|(l, _)| lang.tr(l).to_string()).collect();
                                    let menu: Vec<crate::widgets::MenuRow<'_>> =
                                        rows.iter().zip(labels.iter()).map(|((l, _), shown)| crate::widgets::MenuRow::new(shown, l)).collect();
                                    let borrows: Vec<&str> = labels.iter().map(String::as_str).collect();
                                    let width = crate::widgets::menu_width(ui, &borrows, 200.0);
                                    let Some(i) = crate::widgets::menu_list(ui, &menu, None, width) else { return };
                                    let Some((_, Some((action, arg)))) = rows.get(i) else { return };
                                    match *action {
                                        "move" => app.run_or_alert("pivot.moveField", json!({"pivot": name, "field": f, "from": key, "to": arg})),
                                        "func" => app.run_or_alert("pivot.valueSettings", json!({"pivot": name, "field": f, "func": arg})),
                                        "showAs" => app.run_or_alert("pivot.valueSettings", json!({"pivot": name, "field": f, "showAs": arg})),
                                        "sort" => app.run_or_alert("pivot.sort", json!({"pivot": name, "field": f, "order": arg})),
                                        "group" => app.run_or_alert("pivot.group", json!({"pivot": name, "field": f, "by": arg})),
                                        _ => app.run_or_alert("pivot.removeField", json!({"pivot": name, "field": f, "area": key})),
                                    }
                                });
                            }
                        });
                });
                // Drop feedback and the drop itself: a valid target shows the insertion
                // line where the field will land, an invalid one (Σ Values outside Rows
                // and Columns) outlines the area in the danger ink. Releasing anywhere
                // else, or pressing Escape, runs nothing.
                // The whole box accepts the drop — heading included, not just the strip
                // under it: hit-test an explicit hover widget over heading + frame union
                // (hover sense only, so row clicks and drags above it are untouched).
                let hit_rect = header_rect.union(zone.response.rect);
                let hit = ui.interact(hit_rect, ui.make_persistent_id(("pv_drop", dest)), egui::Sense::hover());
                let pointer_y = ui.input(|i| i.pointer.interact_pos()).map(|p| p.y);
                if let Some(drag) = hit.dnd_hover_payload::<DraggedField>()
                    && let Some(y) = pointer_y
                {
                    let at = insert_slot(y, &row_rects);
                    match drop_action(&drag, dest, &display, at, values_at) {
                        DropAction::Invalid => paint_zone_outline(ui.painter(), zone.response.rect, t.danger),
                        _ => paint_insert_line(ui.painter(), zone.response.rect, &row_rects, at, t.accent),
                    }
                }
                if let Some(drag) = hit.dnd_release_payload::<DraggedField>()
                    && let Some(y) = pointer_y
                {
                    let action = drop_action(&drag, dest, &display, insert_slot(y, &row_rects), values_at);
                    run_drop(app, &name, &drag, action);
                }
            }
        });
        ui.separator();
        ui.horizontal(|ui| {
            if ui.button(lang.tr("Refresh")).clicked() {
                app.run_or_alert("pivot.refresh", json!({"pivot": name}));
            }
            if ui.button(lang.tr("Calculated Field…")).clicked() {
                app.run_or_alert("pivot.calculatedField", json!({"pivot": name}));
            }
            let layout = egui::ComboBox::from_id_salt("pv_layout").selected_text(lang.tr("Report Layout")).show_ui(ui, |ui| {
                for (l, v) in [("Compact", "compact"), ("Outline", "outline"), ("Tabular", "tabular")] {
                    if ui.button(lang.tr(l)).clicked() {
                        app.run_or_alert("pivot.layout", json!({"pivot": name, "layout": v}));
                    }
                }
            });
            // A combo shows its value, not what it sets: name it for assistive tech.
            let name = lang.tr("Report Layout");
            layout.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, ui.is_enabled(), name));
        });
        let _: Option<Json> = None;
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::kittest::Queryable as _;
    use serde_json::json;

    fn drag(field: &str, from: Option<&'static str>) -> DraggedField {
        DraggedField { field: field.to_string(), from }
    }

    #[test]
    fn drop_from_the_field_list_adds_at_the_shown_position() {
        // An unused field dropped into an empty area lands at 0; dropped below the
        // second row it is appended after it (the engine inserts at `position`).
        assert_eq!(drop_action(&drag("Sales", None), "values", &[], 0, None), DropAction::Add { area: "values", position: 0 });
        assert_eq!(
            drop_action(&drag("Product", None), "rows", &["Region".into(), "Category".into()], 2, None),
            DropAction::Add { area: "rows", position: 2 }
        );
        // Dropping between Region and Category inserts at index 1.
        assert_eq!(
            drop_action(&drag("Product", None), "rows", &["Region".into(), "Category".into()], 1, None),
            DropAction::Add { area: "rows", position: 1 }
        );
    }

    #[test]
    fn drop_across_areas_moves_with_a_position() {
        // Region from Rows to the bottom of Columns.
        assert_eq!(
            drop_action(&drag("Region", Some("rows")), "columns", &["Product".into()], 1, None),
            DropAction::Move { from: "rows", to: "columns", position: 1 }
        );
        // Σ Values never lands in Filters or Values, however it is dropped.
        assert_eq!(drop_action(&drag(VALUES_FIELD, Some("columns")), "filters", &[], 0, None), DropAction::Invalid);
        assert_eq!(drop_action(&drag(VALUES_FIELD, Some("rows")), "values", &["Sum of Sales".into()], 1, Some(0)), DropAction::Invalid);
    }

    #[test]
    fn drop_within_an_area_reorders_after_removal() {
        let rows = vec!["Region".to_string(), "Product".into(), "Category".into()];
        // Dragging Region below Category: the engine removes it first, so the
        // insertion index past the removed row is 2 (the end of [Product, Category]).
        assert_eq!(drop_action(&drag("Region", Some("rows")), "rows", &rows, 3, None), DropAction::Move { from: "rows", to: "rows", position: 2 });
        // Dragging Category to the top inserts at 0.
        assert_eq!(drop_action(&drag("Category", Some("rows")), "rows", &rows, 0, None), DropAction::Move { from: "rows", to: "rows", position: 0 });
        // Dropping a field back onto its own slot is Stay (legal, nothing runs: no command,
        // no undo step, and the feedback is the accent line) — not Invalid (no danger outline).
        assert_eq!(drop_action(&drag("Product", Some("rows")), "rows", &rows, 1, None), DropAction::Stay);
        assert_eq!(drop_action(&drag("Product", Some("rows")), "rows", &rows, 2, None), DropAction::Stay);
    }

    #[test]
    fn sigma_values_drop_positions_skip_its_own_slot() {
        // Σ Values shown between Region and Product in Rows (valuesPosition 1):
        // dropping it below Product puts it last (position None = the end), dropping
        // it above Region puts it first.
        let rows = vec!["Region".to_string(), VALUES_FIELD.into(), "Product".into()];
        assert_eq!(drop_action(&drag(VALUES_FIELD, Some("rows")), "rows", &rows, 3, Some(1)), DropAction::MoveValues { to: "rows", position: None });
        assert_eq!(
            drop_action(&drag(VALUES_FIELD, Some("rows")), "rows", &rows, 0, Some(1)),
            DropAction::MoveValues { to: "rows", position: Some(0) }
        );
        // Onto its own slot (either side of its centre) is the place it already is: Stay,
        // in Rows just as in Columns — only Filters/Values are Invalid for Σ Values.
        assert_eq!(drop_action(&drag(VALUES_FIELD, Some("rows")), "rows", &rows, 1, Some(1)), DropAction::Stay);
        assert_eq!(drop_action(&drag(VALUES_FIELD, Some("rows")), "rows", &rows, 2, Some(1)), DropAction::Stay);
        assert_eq!(drop_action(&drag(VALUES_FIELD, Some("columns")), "columns", &["Product".into(), VALUES_FIELD.into()], 2, None), DropAction::Stay);
        // From Columns to the end of Rows has no position (it is last in Rows too).
        assert_eq!(
            drop_action(&drag(VALUES_FIELD, Some("columns")), "rows", &["Region".into()], 1, None),
            DropAction::MoveValues { to: "rows", position: None }
        );
    }

    #[test]
    fn a_field_dropped_below_sigma_values_in_columns_counts_real_fields_only() {
        // Columns shows [Product, Σ Values]; dropping Region above Σ Values inserts
        // after Product (engine position 1), not after the pseudo-field.
        let cols = vec!["Product".to_string(), VALUES_FIELD.into()];
        assert_eq!(
            drop_action(&drag("Region", Some("rows")), "columns", &cols, 1, None),
            DropAction::Move { from: "rows", to: "columns", position: 1 }
        );
        assert_eq!(
            drop_action(&drag("Region", Some("rows")), "columns", &cols, 2, None),
            DropAction::Move { from: "rows", to: "columns", position: 1 }
        );
    }

    fn harness(session: cella_engine::Session) -> egui_kittest::Harness<'static, SheetApp> {
        let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1200.0, 800.0)).build_ui_state(
            |ui, app: &mut SheetApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            SheetApp::new(session, Default::default()),
        );
        h.ctx.set_fonts(crate::theme::font_definitions());
        h.run_steps(2);
        h
    }

    fn pivot_harness() -> egui_kittest::Harness<'static, SheetApp> {
        let mut s = cella_engine::Session::new();
        s.new_workbook();
        let mut h = harness(s);
        h.state_mut().run("range.setValues", json!({"range": "A1:B3", "values": [["Region", "Sales"], ["North", 10], ["South", 20]]})).unwrap();
        h.state_mut().run("insert.pivotTable", json!({"source": "Sheet1!$A$1:$B$3", "rows": ["Region"], "destination": "Sheet1!D1"})).unwrap();
        h.run_steps(3);
        h
    }

    fn field_areas(h: &mut egui_kittest::Harness<'static, SheetApp>, field: &str) -> Vec<String> {
        let name = h.state().grid.pivot_fields.as_ref().map(|(_, info)| info["name"].as_str().unwrap_or("").to_string()).unwrap_or_default();
        // Ask the engine directly: after a drag the pane's cache refreshes next frame.
        let info = h.state_mut().run("pivot.fields", json!({"pivot": name})).expect("pivot.fields answers");
        info["fields"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|f| f["name"] == field)
            .and_then(|f| f["areas"].as_array())
            .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
            .unwrap_or_default()
    }

    fn rightmost_rect(h: &egui_kittest::Harness<'static, SheetApp>, label: &str) -> egui::Rect {
        h.get_all_by_label(label)
            .map(|n| n.rect())
            .max_by(|a, b| a.center().x.partial_cmp(&b.center().x).unwrap_or(std::cmp::Ordering::Equal))
            .unwrap_or_else(|| panic!("no widget labelled {label:?}"))
    }

    fn drag_between(h: &mut egui_kittest::Harness<'static, SheetApp>, from: egui::Pos2, to: egui::Pos2) {
        drag_between_steps(h, from, to, 6);
    }

    fn drag_between_steps(h: &mut egui_kittest::Harness<'static, SheetApp>, from: egui::Pos2, to: egui::Pos2, steps: usize) {
        use egui::{Event, Modifiers, PointerButton};
        let press = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        h.input_mut().events.push(Event::PointerMoved(from));
        h.run_steps(2);
        h.input_mut().events.push(press(from, true));
        h.step();
        for i in 1..=steps {
            let t = i as f32 / steps as f32;
            h.input_mut().events.push(Event::PointerMoved(from + (to - from) * t));
            h.step();
        }
        h.input_mut().events.push(press(to, false));
        h.run_steps(3);
    }

    #[test]
    fn dragging_a_field_from_the_list_into_values_adds_it_there() {
        let mut h = pivot_harness();
        assert!(field_areas(&mut h, "Sales").is_empty(), "Sales starts unused");
        let sales = h.get_by_label("Sales").rect();
        // Grab the row widget itself, right of the checkbox: a press on the checkbox
        // rect is that widget's click (it toggles on release) and never starts the
        // row's drag — egui hit-testing gives the press to the topmost widget. A real
        // drag of a field-list row starts on the row beside the checkbox.
        let from = egui::pos2(sales.right() + 40.0, sales.center().y);
        // Below the Values heading is the Values drop area.
        let to = rightmost_rect(&h, "Values").center() + egui::vec2(0.0, 40.0);
        drag_between(&mut h, from, to);
        assert_eq!(field_areas(&mut h, "Sales"), ["values"], "the dropped field lands in Values");
        // The checkbox now shows it used, and the pane never unmounted.
        assert!(h.query_by_label("Sales").is_some(), "the field list still shows Sales");
    }

    #[test]
    fn dragging_a_field_across_areas_moves_it() {
        let mut h = pivot_harness();
        assert_eq!(field_areas(&mut h, "Region"), ["rows"]);
        let from = h.get_by_role_and_label(egui::accesskit::Role::Button, "Region").rect().center();
        let to = rightmost_rect(&h, "Columns").center() + egui::vec2(0.0, 40.0);
        drag_between(&mut h, from, to);
        assert_eq!(field_areas(&mut h, "Region"), ["columns"], "Region moved Rows -> Columns");
    }

    #[test]
    fn releasing_a_drag_outside_the_areas_and_pressing_escape_change_nothing() {
        let mut h = pivot_harness();
        let from = h.get_by_role_and_label(egui::accesskit::Role::Button, "Region").rect().center();
        // Release over the grid: not a drop target, so nothing moves.
        drag_between(&mut h, from, egui::pos2(200.0, 300.0));
        assert_eq!(field_areas(&mut h, "Region"), ["rows"], "a release outside every area is a cancel");
        // Escape mid-drag cancels too: press, move halfway to Columns, Esc, release there.
        use egui::{Event, Key, Modifiers, PointerButton};
        let to = rightmost_rect(&h, "Columns").center() + egui::vec2(0.0, 40.0);
        h.input_mut().events.push(Event::PointerMoved(from));
        h.run_steps(2);
        h.input_mut().events.push(Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
        h.step();
        for i in 1..=3 {
            let t = i as f32 / 6.0;
            h.input_mut().events.push(Event::PointerMoved(from + (to - from) * t));
            h.step();
        }
        h.input_mut().events.push(Event::Key { key: Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE });
        h.input_mut().events.push(Event::Key { key: Key::Escape, physical_key: None, pressed: false, repeat: false, modifiers: Modifiers::NONE });
        h.run_steps(2);
        h.input_mut().events.push(Event::PointerButton { pos: to, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
        h.run_steps(3);
        assert_eq!(field_areas(&mut h, "Region"), ["rows"], "Escape cancels the drag");
    }

    #[test]
    fn dropping_a_field_back_on_its_own_slot_runs_no_command() {
        // Audit defect 3 (repair-1226): a real pointer drag of Region straight down inside
        // its own Rows area lands back on its own slot. That is Stay: no command runs (the
        // undo stack does not grow) and the feedback classification is Stay, not Invalid,
        // so no danger outline is drawn (the paint branch keys off exactly this enum).
        let mut h = pivot_harness();
        assert_eq!(field_areas(&mut h, "Region"), ["rows"]);
        let undo0 = h.state().session.active().map(|d| d.undo.len()).unwrap_or(0);
        let from = h.get_by_role_and_label(egui::accesskit::Role::Button, "Region").rect().center();
        drag_between(&mut h, from, from + egui::vec2(0.0, 40.0));
        assert_eq!(field_areas(&mut h, "Region"), ["rows"], "the field stays where it was");
        assert_eq!(h.state().session.active().map(|d| d.undo.len()), Some(undo0), "a stay-drop leaves no undo step");
    }

    fn pivot_harness3(rows: &[&str], cols: &[&str], vals: &[&str], filters: &[&str]) -> egui_kittest::Harness<'static, SheetApp> {
        let mut s = cella_engine::Session::new();
        s.new_workbook();
        let mut h = harness(s);
        h.state_mut()
            .run(
                "range.setValues",
                json!({"range": "A1:C4", "values": [["Region", "Category", "Sales"], ["North", "Phones", 10], ["South", "Phones", 20], ["North", "Laptops", 30]]}),
            )
            .unwrap();
        h.state_mut().run("insert.pivotTable", json!({"source": "Sheet1!$A$1:$C$4", "destination": "Sheet1!E1"})).unwrap();
        for (area, fields) in [("rows", rows), ("columns", cols), ("values", vals), ("filters", filters)] {
            for f in fields {
                h.state_mut().run("pivot.addField", json!({"field": f, "area": area})).unwrap();
            }
        }
        h.run_steps(3);
        h
    }

    fn area_order(h: &mut egui_kittest::Harness<'static, SheetApp>, area: &str) -> Vec<String> {
        let name = h.state().grid.pivot_fields.as_ref().map(|(_, info)| info["name"].as_str().unwrap_or("").to_string()).unwrap_or_default();
        let info = h.state_mut().run("pivot.fields", json!({"pivot": name})).expect("pivot.fields answers");
        info[area]
            .as_array()
            .map(|a| a.iter().filter_map(|x| x["field"].as_str().or(x["name"].as_str()).or(x["sourceCol"].as_str()).map(str::to_string)).collect())
            .unwrap_or_default()
    }

    /// A point in the middle of an area box: just inside its left edge, half the box down
    /// from its heading. This is where a user aims, not the strip under the heading.
    fn zone_point(h: &egui_kittest::Harness<'static, SheetApp>, header: &str, left_column: bool) -> egui::Pos2 {
        let rect = if left_column {
            h.get_all_by_label(header)
                .map(|n| n.rect())
                .min_by(|a, b| a.center().x.partial_cmp(&b.center().x).unwrap_or(std::cmp::Ordering::Equal))
                .unwrap_or_else(|| panic!("no widget labelled {header:?}"))
        } else {
            rightmost_rect(h, header)
        };
        egui::pos2(rect.left() + 14.0, rect.bottom() + 44.0)
    }

    fn list_drag_to_empty_area_lands(header: &str, left_column: bool, field: &str, area: &str) {
        let mut h = pivot_harness3(&[], &[], &[], &[]);
        assert!(field_areas(&mut h, field).is_empty(), "{field} starts unused");
        let from = h.get_by_label(field).rect().center();
        let to = zone_point(&h, header, left_column);
        drag_between(&mut h, from, to);
        assert_eq!(field_areas(&mut h, field), [area], "the dropped field lands in {area}");
    }

    fn list_drag_to_nonempty_area_appends(header: &str, left_column: bool, existing: (&str, &str), dropped: &str, area: &str) {
        // existing: (source field already in the area, its shown row label)
        let (mut rows, mut cols, mut vals, mut filters): (Vec<&str>, Vec<&str>, Vec<&str>, Vec<&str>) = (vec![], vec![], vec![], vec![]);
        match area {
            "rows" => rows.push(existing.0),
            "columns" => cols.push(existing.0),
            "values" => vals.push(existing.0),
            _ => filters.push(existing.0),
        }
        let mut h = pivot_harness3(&rows, &cols, &vals, &filters);
        let from = h.get_by_label(dropped).rect().center();
        // Aim just below the existing row's centre so the drop appends after it; the
        // point must stay inside the box (header + heading + frame).
        let row = h.get_by_role_and_label(egui::accesskit::Role::Button, existing.1).rect();
        let to = egui::pos2(row.left() + 14.0, row.bottom() + 6.0);
        let _ = (header, left_column);
        drag_between(&mut h, from, to);
        assert_eq!(
            area_order(&mut h, area),
            [existing.0.to_string(), dropped.to_string()],
            "{dropped} appends in {area} after {existing0}",
            existing0 = existing.0
        );
    }

    #[test]
    fn dragging_from_the_list_to_rows_empty_area_middle_lands_it() {
        list_drag_to_empty_area_lands("Rows", true, "Category", "rows");
    }

    #[test]
    fn dragging_from_the_list_to_columns_empty_area_middle_lands_it() {
        list_drag_to_empty_area_lands("Columns", false, "Category", "columns");
    }

    #[test]
    fn dragging_from_the_list_to_filters_empty_area_middle_lands_it() {
        list_drag_to_empty_area_lands("Filters", true, "Category", "filters");
    }

    #[test]
    fn dragging_from_the_list_to_values_empty_area_middle_lands_it() {
        list_drag_to_empty_area_lands("Values", false, "Category", "values");
    }

    #[test]
    fn dragging_from_the_list_to_nonempty_rows_appends() {
        list_drag_to_nonempty_area_appends("Rows", true, ("Region", "Region"), "Category", "rows");
    }

    #[test]
    fn dragging_from_the_list_to_nonempty_columns_appends() {
        list_drag_to_nonempty_area_appends("Columns", false, ("Region", "Region"), "Category", "columns");
    }

    #[test]
    fn dragging_from_the_list_to_nonempty_filters_appends() {
        list_drag_to_nonempty_area_appends("Filters", true, ("Region", "Region"), "Category", "filters");
    }

    #[test]
    fn dragging_from_the_list_to_nonempty_values_appends() {
        list_drag_to_nonempty_area_appends("Values", false, ("Sales", "Sum of Sales"), "Category", "values");
    }

    #[test]
    fn dragging_between_areas_moves_fields() {
        let mut h = pivot_harness3(&["Region"], &[], &["Sales"], &["Category"]);
        // Region: Rows -> Values (middle of the Values box).
        let from = h.get_by_role_and_label(egui::accesskit::Role::Button, "Region").rect().center();
        let to = zone_point(&h, "Values", false);
        drag_between(&mut h, from, to);
        assert_eq!(field_areas(&mut h, "Region"), ["values"], "Region moved Rows -> Values");
        // Sum of Sales: Values -> Rows (middle of the Rows box).
        let from = h.get_by_role_and_label(egui::accesskit::Role::Button, "Sum of Sales").rect().center();
        let to = zone_point(&h, "Rows", true);
        drag_between(&mut h, from, to);
        assert_eq!(field_areas(&mut h, "Sales"), ["rows"], "Sales moved Values -> Rows");
        // Category: Filters -> Columns (middle of the Columns box).
        let from = h.get_by_role_and_label(egui::accesskit::Role::Button, "Category").rect().center();
        let to = zone_point(&h, "Columns", false);
        drag_between(&mut h, from, to);
        assert_eq!(field_areas(&mut h, "Category"), ["columns"], "Category moved Filters -> Columns");
    }

    #[test]
    fn dragging_a_field_back_to_the_list_removes_it() {
        let mut h = pivot_harness3(&["Region"], &[], &[], &[]);
        assert_eq!(field_areas(&mut h, "Region"), ["rows"]);
        let from = h.get_by_role_and_label(egui::accesskit::Role::Button, "Region").rect().center();
        // Drop it on an unused field's row in the field list: that is the drag-out remove.
        let to = h.get_by_label("Sales").rect().center();
        drag_between(&mut h, from, to);
        assert_eq!(field_areas(&mut h, "Region"), [] as [&str; 0], "dragging out to the field list removes the field");
    }

    #[test]
    fn rows_zone_accepts_drops_on_its_heading_and_its_bottom_edge() {
        // The whole box accepts the drop, heading included: one field lands on the
        // "Rows" heading itself, the next at the frame's bottom strip.
        let mut h = pivot_harness3(&[], &[], &[], &[]);
        let header = h.get_by_label("Rows").rect();
        let from = h.get_by_label("Category").rect().center();
        drag_between(&mut h, from, header.center());
        assert_eq!(field_areas(&mut h, "Category"), ["rows"], "a drop on the heading lands in Rows");
        // The checkbox node's rect lags the layout change from the first drop, so press
        // the row body right of the checkbox text instead of the stale centre: the row
        // widget spans the full width and a real press there is the same grab.
        let sales_rect = h.get_by_label("Sales").rect();
        let from = egui::pos2(sales_rect.center().x + 60.0, sales_rect.center().y);
        let to = egui::pos2(header.left() + 14.0, header.bottom() + 84.0);
        drag_between(&mut h, from, to);
        assert_eq!(area_order(&mut h, "rows"), ["Category".to_string(), "Sales".to_string()], "a drop at the frame bottom appends in Rows");
    }

    #[test]
    fn dragging_in_one_jump_to_rows_lands_it() {
        // Sequence B: press, one jump straight to the target, release next frame.
        let mut h = pivot_harness3(&[], &[], &[], &[]);
        let from = h.get_by_label("Category").rect().center();
        let to = zone_point(&h, "Rows", true);
        drag_between_steps(&mut h, from, to, 1);
        assert_eq!(field_areas(&mut h, "Category"), ["rows"], "a one-jump drag lands in Rows");
    }

    #[test]
    fn dragging_in_twelve_steps_to_rows_lands_it() {
        // Sequence A: press, twelve interpolated moves (the real-mouse shape), release.
        let mut h = pivot_harness3(&[], &[], &[], &[]);
        let from = h.get_by_label("Category").rect().center();
        let to = zone_point(&h, "Rows", true);
        drag_between_steps(&mut h, from, to, 12);
        assert_eq!(field_areas(&mut h, "Category"), ["rows"], "a twelve-step drag lands in Rows");
    }

    fn settled_rect(h: &mut egui_kittest::Harness<'static, SheetApp>, label: &str) -> egui::Rect {
        // The pane width settles over the first frames; press coordinates taken from a
        // node rect measured mid-settle land off the row. Wait until the rect stops moving.
        let mut rect = h.get_by_label(label).rect();
        for _ in 0..12 {
            h.run_steps(2);
            let next = h.get_by_label(label).rect();
            if (next.min - rect.min).length() < 1.0 && (next.max - rect.max).length() < 1.0 {
                return next;
            }
            rect = next;
        }
        rect
    }

    #[test]
    fn dragging_from_the_left_of_the_row_starts_a_drag() {
        let mut h = pivot_harness3(&[], &[], &[], &[]);
        let node = settled_rect(&mut h, "Category");
        // Left portion of the row (on the checkbox text). The harness freezes the pane's
        // opening slide, which leaves the drawn row ~27px left of the panel's reserved
        // rect and the grid's scrollbar track covering its first ~27px; +40 clears that
        // overlap while staying on the left part of the row in either geometry.
        let from = egui::pos2(node.left() + 40.0, node.center().y);
        let to = zone_point(&h, "Rows", true);
        drag_between(&mut h, from, to);
        assert_eq!(field_areas(&mut h, "Category"), ["rows"], "a press at the row's left edge drags");
    }

    #[test]
    fn dragging_from_the_right_of_the_row_starts_a_drag() {
        let mut h = pivot_harness3(&[], &[], &[], &[]);
        let node = h.get_by_label("Category").rect();
        let from = egui::pos2(node.right() + 80.0, node.center().y);
        let to = zone_point(&h, "Rows", true);
        drag_between(&mut h, from, to);
        assert_eq!(field_areas(&mut h, "Category"), ["rows"], "a press at the row's right end drags");
    }

    #[test]
    fn pressing_a_field_row_without_moving_still_ticks_it() {
        use egui::{Event, Modifiers, PointerButton};
        let mut h = pivot_harness3(&[], &[], &[], &[]);
        // Row body right of the checkbox text (the +40..60 band clears the same frozen
        // slide overlap as the left-origin drag); a click there toggles via the row.
        let rect = settled_rect(&mut h, "Sales");
        let at = egui::pos2(rect.center().x + 60.0, rect.center().y);
        let press = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        h.input_mut().events.push(Event::PointerMoved(at));
        h.run_steps(2);
        h.input_mut().events.push(press(at, true));
        h.step();
        h.input_mut().events.push(press(at, false));
        h.run_steps(3);
        assert_eq!(field_areas(&mut h, "Sales"), ["values"], "press-release in place ticks Sales into Values");
    }

    #[test]
    fn dragging_values_chips_back_to_the_list_removes_them() {
        // The whole list block is the drag-out target: heading above the rows and the
        // hint below them included, not just the rows themselves.
        let mut h = pivot_harness3(&[], &[], &["Sales", "Category"], &[]);
        assert_eq!(field_areas(&mut h, "Sales"), ["values"]);
        let from = h.get_by_role_and_label(egui::accesskit::Role::Button, "Sum of Sales").rect().center();
        let to = h.get_by_label("Choose fields to add to report:").rect().center();
        drag_between(&mut h, from, to);
        assert_eq!(field_areas(&mut h, "Sales"), [] as [&str; 0], "dropping a values chip on the list heading removes it");
        let from = h.get_by_role_and_label(egui::accesskit::Role::Button, "Count of Category").rect().center();
        let to = h.get_by_label("Drag fields into an area, or use a field's menu:").rect().center();
        drag_between(&mut h, from, to);
        assert_eq!(field_areas(&mut h, "Category"), [] as [&str; 0], "dropping a values chip on the hint removes it");
    }

    #[test]
    fn dragging_a_values_chip_by_its_right_end_moves_it() {
        // The chevron at a chip's right end is painted, not a widget: a press there
        // still starts the row's drag.
        let mut h = pivot_harness3(&[], &[], &["Sales"], &[]);
        let chip = h.get_by_role_and_label(egui::accesskit::Role::Button, "Sum of Sales").rect();
        let from = egui::pos2(chip.right() - 6.0, chip.center().y);
        let to = zone_point(&h, "Rows", true);
        drag_between(&mut h, from, to);
        assert_eq!(field_areas(&mut h, "Sales"), ["rows"], "a press at the chip's right end drags");
    }

    #[test]
    fn the_pane_stays_when_toggling_fields_shrinks_the_report_away_from_the_active_cell() {
        // Regression: ticking/unticking recomputes the report; when the active cell
        // fell outside the shrunken report the pane unmounted (the flicker), taking
        // the field list and its focus with it.
        let mut h = pivot_harness();
        h.state_mut().run("pivot.addField", json!({"field": "Sales", "area": "values"})).unwrap();
        h.run_steps(3);
        // Put the active cell in the report's last row, then untick the row field:
        // the report shrinks to its grand total and the active cell is outside it.
        let last = h
            .state()
            .session
            .active()
            .and_then(|d| d.wb.active())
            .and_then(|sh| sh.pivots.first())
            .and_then(|p| p.last_range)
            .expect("the report is written");
        h.state_mut().run("selection.set", json!({"range": last.end.a1()})).unwrap();
        h.run_steps(2);
        assert!(h.query_by_label("Sales").is_some(), "the pane lists the fields while the report is whole");
        h.state_mut().run("pivot.removeField", json!({"field": "Region"})).unwrap();
        h.run_steps(3);
        assert!(h.query_by_label("Sales").is_some(), "the pane does not vanish when the report shrinks away from the active cell");
        assert!(h.query_by_label("Region").is_some(), "the unticked field stays visible and tickable");
    }
}
