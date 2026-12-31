//! Sheet tabs and the status bar.

use std::sync::Arc;

use cella_engine::model::{Sheet, Visibility};
use egui::{Align2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use serde_json::json;

use crate::SheetApp;
use crate::grid::{PendingStats, STATS_SYNC_CELLS};
use crate::icons::{self, Icon};
use crate::theme::{self, Tokens};
use crate::{StatusItem, StatusNumberFormat};

/// Space a chart sheet's tab gives its chart glyph before the name, in screen points.
const TAB_GLYPH: f32 = 16.0;

/// The active tab's rule is a full statement; a grouped member gets a hairline of the same ink so
/// the two states read as one family without the group claiming to be the active sheet.
const ACTIVE_TAB_RULE: f32 = 2.5;
const GROUP_TAB_RULE: f32 = 1.0;

fn tab_rule_width(active: bool, grouped: bool) -> Option<f32> {
    if active {
        Some(ACTIVE_TAB_RULE)
    } else if grouped {
        Some(GROUP_TAB_RULE)
    } else {
        None
    }
}

/// Which edge of the tab viewport the active tab is hiding behind, if it is out of view at all.
/// True is the left edge. Used by the strip's one affordance for getting back to it.
fn reveal_side(active: Option<Rect>, viewport: Rect) -> Option<bool> {
    let active = active?;
    if active.left() < viewport.left() {
        Some(true)
    } else if active.right() > viewport.right() {
        Some(false)
    } else {
        None
    }
}

/// How many of the status bar's figures fit in the budget: the caller passes them in the order it
/// is willing to lose them, so the last optional figure goes first when the window narrows.
fn figures_that_fit(widths: &[f32], gap: f32, budget: f32) -> usize {
    let mut used = 0.0;
    let mut shown = 0usize;
    for (i, w) in widths.iter().enumerate() {
        let next = if i == 0 { *w } else { gap + *w };
        if used + next > budget {
            break;
        }
        used += next;
        shown += 1;
    }
    shown
}

/// The rename field asks for focus only while it has not got it yet. Asking again on the frame it lost focus (Enter or a click elsewhere)
/// would keep the field focused after it is closed, so the keyboard stayed stuck in the sheet name.
fn rename_needs_focus(has_focus: bool, lost_focus: bool) -> bool {
    !has_focus && !lost_focus
}

/// The status bar's Accessibility entry: its label and the issue count from
/// `review.checkAccessibility`. The count is cached per document revision, because the check walks
/// every sheet's cells and objects and the status bar runs every frame.
fn accessibility_status(app: &mut SheetApp) -> (String, usize) {
    let Some(key) = app.session.active().map(|d| (d.uid, d.revision)) else {
        return (app.ui.language.tr("Accessibility").to_string(), 0);
    };
    if app.grid.a11y.as_ref().is_none_or(|(k, _)| *k != key) {
        let n = app.session.run("review.checkAccessibility", json!({})).ok().and_then(|v| v.as_array().map(Vec::len)).unwrap_or(0);
        app.grid.a11y = Some((key, n));
    }
    let n = app.grid.a11y.as_ref().map(|(_, n)| *n).unwrap_or(0);
    // No new string for the empty case: the entry reads "Accessibility" alone when there is
    // nothing to fix, and "Accessibility: N" otherwise (Excel shows "Good to go" instead). The
    // count joins the name through a template, which is how Chinese gets its fullwidth colon.
    let label = if n == 0 {
        app.ui.language.tr("Accessibility").to_string()
    } else {
        app.ui.language.tr("{label}: {n}").replace("{label}", app.ui.language.tr("Accessibility")).replace("{n}", &n.to_string())
    };
    (label, n)
}

/// The status bar's Average / Count / Sum for the current selection, or `None` when the entry
/// does not show (no document, a chart sheet, a single cell). `display::stats` walks every
/// selected cell, so its answer is cached per (document uid, revision, sheet) and selection — a
/// repaint reads the cache, an edit or a selection change recomputes once. The key carries the
/// revision *and* the selection: a stale Sum is a wrong answer, worse than the stall it saves.
fn selection_stats(app: &mut SheetApp, ctx: &egui::Context) -> Option<cella_engine::display::Stats> {
    let d = app.session.active()?;
    if d.selection.is_single_cell() {
        return None;
    }
    // The sheet's `Arc` identity joins the key: a recalculation replaces its cells without
    // bumping the revision, and the bar must follow F9 (paper_view's cache key carries the same guard).
    let si = d.wb.active_sheet;
    let sheet = d.wb.sheets.get(si)?.clone();
    let key = (d.uid, d.revision, si, Arc::as_ptr(&sheet) as usize);
    if let Some((k, sel, st)) = &app.grid.stats
        && *k == key
        && *sel == d.selection
    {
        return Some(st.clone());
    }
    // A big selection is measured off the UI thread: a whole column is a walk over a million cells
    // (57 ms of the first frame), and a stall there is felt as a dropped frame. Until the answer
    // arrives the bar shows nothing — a stale Sum is a wrong answer, worse than a short gap.
    let cells: u64 = {
        let used = sheet.used_range();
        d.selection.ranges.iter().filter_map(|r| used.and_then(|u| r.intersection(&u))).map(|r| r.count()).sum()
    };
    if cells > STATS_SYNC_CELLS {
        // Poll the job that is already running for exactly this answer.
        let same_job = app.grid.pending_stats.as_ref().is_some_and(|p| p.key == key && p.selection == d.selection);
        if let Some(p) = app.grid.pending_stats.as_mut()
            && same_job
        {
            if let Ok(st) = p.rx.try_recv() {
                app.grid.pending_stats = None;
                app.grid.stats = Some((key, d.selection.clone(), st.clone()));
                return Some(st);
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
            return None;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let ranges = d.selection.ranges.clone();
        let worker = sheet.clone();
        std::thread::spawn(move || {
            let st = cella_engine::display::stats(&worker, &ranges);
            let _ = tx.send(st);
        });
        app.grid.pending_stats = Some(PendingStats { key, selection: d.selection.clone(), rx });
        ctx.request_repaint_after(std::time::Duration::from_millis(16));
        return None;
    }
    let st = cella_engine::display::stats(&sheet, &d.selection.ranges);
    app.grid.stats = Some((key, d.selection.clone(), st.clone()));
    Some(st)
}

/// Rows of the All Sheets navigator as `(workbook index, name)`. Hidden sheets stay out, like on the tab strip:
/// Unhide is the way to reach them.
fn navigator_items(sheets: &[Arc<Sheet>]) -> Vec<(String, String)> {
    sheets.iter().enumerate().filter(|(_, s)| s.visibility == Visibility::Visible).map(|(i, s)| (i.to_string(), s.name.clone())).collect()
}

/// Switch to sheet `i` from the tab strip or the navigator. In point mode the formula being typed keeps going on the
/// other sheet; otherwise the edit is committed first.
fn activate_sheet(app: &mut SheetApp, i: usize) {
    if app.editor.as_ref().is_some_and(|e| e.can_point()) {
        let _ = app.session.run("sheet.activate", json!({"sheet": i}));
    } else {
        if app.editor.is_some() && !app.commit_edit(0, 0, false, false) {
            return;
        }
        app.run_or_alert("sheet.activate", json!({"sheet": i}));
    }
}

/// A tab released with Ctrl held (Cmd on macOS, as for the fill handle) drops a copy of the sheet. Excel for Mac uses
/// Option for this, so Option copies there too.
fn drop_copies_sheet(m: egui::Modifiers, mac: bool) -> bool {
    m.command || (mac && m.alt)
}

/// `sheet.move` params for tab `i` dropped `steps` tabs away, or `None` when it lands where it started.
fn tab_drop(i: usize, steps: i64, copy: bool) -> Option<serde_json::Value> {
    if steps == 0 {
        return None;
    }
    let to = (i as i64 + steps).max(0) as usize;
    if copy {
        // A move indexes the list without the sheet, a copy the list with it: to the right, the copy goes one further.
        let to = if steps > 0 { to + 1 } else { to };
        return Some(json!({"sheet": i, "to": to, "copy": true}));
    }
    Some(json!({"sheet": i, "to": to}))
}

pub fn sheet_tabs(app: &mut SheetApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    // File › Options › Advanced, "Display options for this workbook": the tabs and the
    // horizontal scroll bar (which lives in this bar) can be hidden and saved so.
    let view = app.session.active().map(|d| d.wb.view).unwrap_or_default();
    // A right-to-left sheet mirrors its tab bar too (Excel keeps the sheet's direction for the
    // strip): the navigation buttons move to the right end, the tabs run right to left, the new
    // sheet button sits at the left end and the horizontal scrollbar's track ends where the grid
    // does on the other side.
    let mirror = app.session.active().is_some_and(|d| d.wb.sheets.get(d.wb.active_sheet).is_some_and(|s| s.right_to_left));
    egui::Panel::bottom("sheet_tabs").exact_size(32.0).frame(egui::Frame::NONE.fill(t.tab_bar)).show(ui, |ui| {
        let rect = ui.max_rect();
        ui.painter().line_segment([rect.left_top(), rect.right_top()], Stroke::new(1.0, t.ribbon_border));
        let body = |ui: &mut Ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            // A narrow bar gives the tabs the four points the outer margins used to take; the
            // navigation buttons and New sheet are fixed so they stay reachable.
            let narrow = ui.available_width() < 760.0;
            let pad = if narrow { 4.0 } else { 8.0 };
            if view.show_sheet_tabs {
                ui.add_space(pad);
                if crate::widgets::icon_button(ui, Icon::Left, t.text_dim, app.ui.language.tr("Previous sheet"), vec2(24.0, 24.0)).clicked() {
                    app.run_or_alert("sheet.previous", json!({}));
                }
                if crate::widgets::icon_button(ui, Icon::Right, t.text_dim, app.ui.language.tr("Next sheet"), vec2(24.0, 24.0)).clicked() {
                    app.run_or_alert("sheet.next", json!({}));
                }
                let all = crate::widgets::icon_button(ui, Icon::SheetList, t.text_dim, app.ui.language.tr("All sheets"), vec2(24.0, 24.0));
                all.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, app.ui.language.tr("All sheets")));
                let items = app.session.active().map(|d| navigator_items(&d.wb.sheets)).unwrap_or_default();
                let active = app.session.active().map(|d| d.wb.active_sheet.to_string()).unwrap_or_default();
                let rows: Vec<(&str, String)> = items.iter().map(|(i, name)| (i.as_str(), name.clone())).collect();
                if let crate::ribbon::ComboResult::Picked(i) = crate::ribbon::editable_combo(ui, &all, "sheet_navigator", &active, &rows, false)
                    && let Ok(i) = i.parse::<usize>()
                {
                    activate_sheet(app, i);
                }
                ui.add_space(pad);
            }
            let Some(d) = app.session.active() else { return };
            // No tabs: the strip has no cells, so it takes no room and the horizontal scroll
            // bar below keeps the bar to itself (as in Excel, the bar stays when the tabs go).
            let sheets: Vec<(usize, String, Option<[u8; 3]>, bool, bool)> = if view.show_sheet_tabs {
                d.wb.sheets
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| s.visibility == Visibility::Visible)
                    .map(|(i, s)| (i, s.name.clone(), s.tab_color.and_then(|c| c.resolve(&d.wb.theme)), i == d.wb.active_sheet, s.is_chart_sheet()))
                    .collect()
            } else {
                Vec::new()
            };
            // Keep worksheet tabs in their own horizontally scrollable viewport. As in Excel, the
            // tabs get up to 60% of the bar and the grid's horizontal scrollbar the rest; a strip
            // that needs less shrinks to its tabs, so New sheet (+) sits right after the last one.
            let tabs_width = (ui.available_width() * 0.6).max(100.0);
            // Reveal the selected sheet after navigation or layout changes, but
            // allow browsing other tabs without snapping back on every frame.
            let reveal_key = egui::Id::unique((d.uid, d.wb.active_sheet, &sheets, tabs_width.to_bits()));
            let reveal_id = ui.scope_id().with("worksheet_tabs_reveal");
            let reveal_now = ui.scope_id().with("worksheet_tabs_reveal_now");
            let reveal_active = ui.ctx().data_mut(|data| {
                // The edge affordance sets this flag instead of removing the key: removing a
                // temporary value asks for Default, which Id does not implement.
                let asked = data.get_temp::<bool>(reveal_now).unwrap_or(false);
                data.insert_temp(reveal_now, false);
                let changed = asked || data.get_temp::<egui::Id>(reveal_id) != Some(reveal_key);
                data.insert_temp(reveal_id, reveal_key);
                changed
            });
            let strip_layout =
                if mirror { egui::Layout::right_to_left(egui::Align::Center) } else { egui::Layout::left_to_right(egui::Align::Center) };
            // Where the active tab was painted this frame, in screen points: after the scroll area
            // we can tell whether it is inside the viewport and offer the way back to it in a slot
            // of the bar's own, beside the strip rather than over a tab.
            let mut active_rect: Option<Rect> = None;
            let mut reveal: Option<bool> = None;
            ui.allocate_ui_with_layout(vec2(tabs_width, 30.0), strip_layout, |ui| {
                // Translate vertical wheel movement into horizontal
                // worksheet-tab scrolling.
                let wheel_scroll = if ui.rect_contains_pointer(ui.max_rect()) {
                    ui.input(|i| {
                        let d = i.smooth_scroll_delta;
                        if d.x.abs() > d.y.abs() { d.x } else { d.y }
                    })
                } else {
                    0.0
                };

                let out = egui::ScrollArea::horizontal()
                    .id_salt("worksheet_tabs_horizontal")
                    .auto_shrink([true, false])
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |ui| {
                        if wheel_scroll.abs() > 0.0 {
                            ui.scroll_with_delta(vec2(wheel_scroll, 0.0));
                        }
                        let tab_layout =
                            if mirror { egui::Layout::right_to_left(egui::Align::Center) } else { egui::Layout::left_to_right(egui::Align::Center) };
                        ui.with_layout(tab_layout, |ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            for (i, name, color, active, chart_sheet) in sheets {
                                let renaming = app.grid.renaming_tab == Some(i);
                                let grouped = app.grid.sheet_group.contains(&i);
                                // The active tab is the only bold one: a group member is told by
                                // its tint, its accent outline and its hairline, so grouping a
                                // tab does not widen it and move the tabs beside it.
                                let font = if active { theme::ui_bold(13.0) } else { theme::ui_font(13.0) };
                                let tw = ui.painter().layout_no_wrap(name.clone(), font.clone(), t.text).size().x;
                                // A chart sheet (one chart, no cells) is marked like Excel marks it,
                                // with a chart glyph before its name.
                                let glyph = if chart_sheet { TAB_GLYPH } else { 0.0 };
                                let w = (tw + glyph + 32.0).max(72.0);
                                let (alloc, _) = ui.allocate_exact_size(vec2(w, 30.0), Sense::hover());
                                let r = alloc.shrink2(vec2(0.0, 1.0));
                                // Every selected state paints this same surface — up to the bar's
                                // top edge, where a selected tab attaches to the sheet, and down to
                                // one point above the strip's bottom. The active tab and a group
                                // member then share one top edge, and the click target is exactly
                                // the surface drawn (not a point above it that has no tab).
                                let surface = Rect::from_min_max(pos2(r.left(), r.top() - 2.0), r.max);
                                if active {
                                    active_rect = Some(surface);
                                }
                                let resp = ui.interact(surface, ui.scope_id().with(("sheet_tab", i)), Sense::click_and_drag());
                                // The tab's name is what a screen reader reads for it; a chart
                                // sheet says so, as its glyph does on screen.
                                let label = if chart_sheet { format!("{}, {}", name, app.ui.language.tr("Chart sheet")) } else { name.clone() };
                                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
                                if active && reveal_active {
                                    resp.scroll_to_me(None);
                                }
                                if active {
                                    ui.painter().rect_filled(surface, 4.0, t.tab_active);
                                    ui.painter().rect_stroke(surface, 4.0, Stroke::new(1.0, t.ribbon_border), StrokeKind::Inside);
                                } else if grouped {
                                    // A member of a Ctrl-click group: the selected surface tinted
                                    // and outlined in the accent, so the group is a shape and a
                                    // colour, not a second active tab. The user's own tab colour
                                    // stays underneath at the bottom edge.
                                    ui.painter().rect_filled(surface, 4.0, t.accent_soft);
                                    ui.painter().rect_stroke(surface, 4.0, Stroke::new(1.0, t.accent), StrokeKind::Inside);
                                } else if resp.hovered() {
                                    ui.painter().rect_filled(r, 4.0, t.hover);
                                }
                                // The rule is drawn for the active tab and for group members, on
                                // top of a user colour when there is one: a coloured tab keeps its
                                // band and still says whether it is active.
                                if let Some(width) = tab_rule_width(active, grouped) {
                                    let y = if color.is_some() { r.bottom() - 7.0 } else { r.bottom() - 3.0 };
                                    let rule = Rect::from_center_size(pos2(r.center().x, y), vec2(tw.clamp(10.0, 48.0), width));
                                    ui.painter().rect_filled(rule, if active { 1.0 } else { 0.0 }, t.accent);
                                }
                                if let Some(c) = color {
                                    let band = Rect::from_min_size(pos2(r.left() + 6.0, r.bottom() - 4.0), vec2(r.width() - 12.0, 3.0));
                                    ui.painter().rect_filled(band, 1.0, theme::color32(c));
                                }
                                if renaming {
                                    let mut text = app.grid.rename_text.clone();
                                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink2(vec2(6.0, 5.0))));
                                    let ed =
                                        child.add(egui::TextEdit::singleline(&mut text).font(theme::ui_font(13.0)).desired_width(r.width() - 12.0));
                                    app.grid.rename_text = text.clone();
                                    if rename_needs_focus(ed.has_focus(), ed.lost_focus()) {
                                        ed.request_focus();
                                    }
                                    if ed.lost_focus() {
                                        if !ui.input(|i| i.key_pressed(egui::Key::Escape)) && text != name {
                                            app.run_or_alert("sheet.rename", json!({"sheet": i, "name": text}));
                                        }
                                        app.grid.renaming_tab = None;
                                    }
                                } else {
                                    let ink = if active { t.accent } else { t.text };
                                    if chart_sheet {
                                        let glyph_rect =
                                            Rect::from_center_size(pos2(r.center().x - tw / 2.0 - glyph / 4.0, r.center().y), vec2(14.0, 14.0));
                                        icons::paint(ui.painter(), glyph_rect, Icon::Chart, if active { t.accent } else { t.text_dim });
                                    }
                                    ui.painter().text(pos2(r.center().x + glyph / 4.0, r.center().y), Align2::CENTER_CENTER, &name, font, ink);
                                }
                                // A right-click activates the tab too, as in Excel, so the menu's sheet commands (Protect
                                // Sheet, Select All Sheets) act on the sheet that was clicked rather than the one that was active.
                                // Ctrl+click adds or removes a tab from the group, Shift+click takes
                                // the run from the active sheet; a plain click is one sheet again.
                                if resp.clicked() {
                                    let mods = ui.input(|i| i.modifiers);
                                    let anchor = app.session.active().map(|d| d.wb.active_sheet).unwrap_or(i);
                                    group_after_click(&mut app.grid.sheet_group, i, anchor, mods);
                                    activate_sheet(app, i);
                                } else if resp.secondary_clicked() && !active {
                                    activate_sheet(app, i);
                                }
                                if resp.double_clicked() {
                                    app.grid.renaming_tab = Some(i);
                                    app.grid.rename_text = name.clone();
                                }
                                // Drag to reorder; with the copy modifier held, drop a copy instead.
                                let copy = drop_copies_sheet(ui.input(|inp| inp.modifiers), ui.ctx().os() == egui::os::OperatingSystem::Mac);
                                if resp.dragged() && copy {
                                    ui.ctx().set_cursor_icon(egui::CursorIcon::Copy);
                                }
                                if resp.drag_stopped()
                                    && let Some(p) = ui.input(|inp| inp.pointer.interact_pos())
                                {
                                    let dx = p.x - r.center().x;
                                    let steps = ((if mirror { -dx } else { dx }) / w).round() as i64;
                                    if let Some(params) = tab_drop(i, steps, copy) {
                                        app.run_or_alert("sheet.move", params);
                                        // A drag moves only the dragged tab even out of a group
                                        // (WPS, probed 2026-12-30), and the move renumbers the
                                        // sheets after it: the group's indices would now point
                                        // at different sheets, so the group is spent.
                                        app.grid.sheet_group.clear();
                                    }
                                }
                                // A batch command acts on the whole group when the clicked tab is
                                // part of one; otherwise on the tab alone.
                                let batch: Vec<usize> = if app.grid.sheet_group.len() > 1 && app.grid.sheet_group.contains(&i) {
                                    app.grid.sheet_group.clone()
                                } else {
                                    vec![i]
                                };
                                let many = batch.len() > 1;
                                resp.context_menu(|ui| {
                                    ui.spacing_mut().item_spacing.y = 0.0;
                                    // The rows as data: translated label for the eye, the English
                                    // label for the letter. `widgets::menu_row` draws the letter at
                                    // the right edge, so every menu in the app shows its keys.
                                    const KEYS: &[&str] = &[
                                        "Insert Sheet",
                                        "Delete",
                                        "Rename",
                                        "Move or Copy…",
                                        "Duplicate",
                                        "Tab Color",
                                        "-",
                                        "Hide",
                                        "Unhide…",
                                        "-",
                                        "Protect Sheet…",
                                        "Select All Sheets",
                                    ];
                                    let letters = crate::widgets::menu_letters(KEYS);
                                    let typed = crate::widgets::typed_menu_letter(ui);
                                    let lang = app.ui.language;
                                    let hit = |n: usize| typed.is_some() && typed == letters.get(n).copied().flatten();
                                    // The rows' labels are settled before the first row is drawn, so
                                    // the whole menu is as wide as its widest row (the count in
                                    // "Delete (3)" included) and every letter keeps one column.
                                    let delete_label =
                                        if many { format!("{} ({})", lang.tr("Delete"), batch.len()) } else { lang.tr("Delete").to_string() };
                                    let hide_label =
                                        if many { format!("{} ({})", lang.tr("Hide"), batch.len()) } else { lang.tr("Hide").to_string() };
                                    let duplicate_label =
                                        if many { format!("{} ({})", lang.tr("Duplicate"), batch.len()) } else { lang.tr("Duplicate").to_string() };
                                    let hidden = app
                                        .session
                                        .active()
                                        .is_some_and(|d| d.wb.sheets.iter().any(|s| s.visibility != cella_engine::model::Visibility::Visible));
                                    let protected = app.active_sheet_protected();
                                    let protect_label = if protected { lang.tr("Unprotect Sheet…") } else { lang.tr("Protect Sheet…") };
                                    let labels = [
                                        lang.tr("Insert Sheet"),
                                        delete_label.as_str(),
                                        lang.tr("Rename"),
                                        lang.tr("Move or Copy…"),
                                        duplicate_label.as_str(),
                                        lang.tr("Tab Color"),
                                        lang.tr("Hide"),
                                        hide_label.as_str(),
                                        lang.tr("Unhide…"),
                                        protect_label,
                                        lang.tr("Select All Sheets"),
                                    ];
                                    let width = crate::widgets::menu_width(ui, &labels, 170.0);
                                    ui.set_min_width(width);
                                    let row = |ui: &mut egui::Ui, n: usize, label: &str, enabled: bool| {
                                        crate::widgets::menu_row(ui, label, letters.get(n).copied().flatten(), enabled, false, width)
                                    };
                                    if row(ui, 0, lang.tr("Insert Sheet"), true).clicked() || hit(0) {
                                        app.run_or_alert("home.insertSheet", json!({"before": i}));
                                    }
                                    if row(ui, 1, &delete_label, true).clicked() || hit(1) {
                                        app.run_or_alert("home.deleteSheet", json!({"sheets": &batch}));
                                        app.grid.sheet_group.clear();
                                    }
                                    if row(ui, 2, lang.tr("Rename"), true).clicked() || hit(2) {
                                        app.grid.renaming_tab = Some(i);
                                        app.grid.rename_text = name.clone();
                                    }
                                    if row(ui, 3, lang.tr("Move or Copy…"), true).clicked() || hit(3) {
                                        // The dialog captures the batch now; the group itself is
                                        // spent — after the move its indices point at other sheets.
                                        app.open_dialog("moveSheet", json!({"sheets": &batch}));
                                        app.grid.sheet_group.clear();
                                    }
                                    if row(ui, 4, &duplicate_label, true).clicked() || hit(4) {
                                        // Copies land as one block after the group's last sheet
                                        // (for one sheet, right after it, as before).
                                        let to = batch.last().copied().unwrap_or(i) + 1;
                                        app.run_or_alert("sheet.move", json!({"sheets": &batch, "to": to, "copy": true}));
                                        app.grid.sheet_group.clear();
                                    }
                                    // A palette, not an action: the one row that opens a submenu, so
                                    // it carries the arrow beside its letter and the keys of its own
                                    // rows, in the same row the others use.
                                    crate::widgets::menu_submenu(
                                        ui,
                                        lang.tr("Tab Color"),
                                        letters.get(5).copied().flatten(),
                                        typed,
                                        true,
                                        width,
                                        |ui| {
                                            let colors = app.session.active().map(|d| d.wb.theme.colors).unwrap_or_default();
                                            if let Some(c) = crate::widgets::color_palette_fixed(ui, &colors, lang.tr("No Color")) {
                                                app.run_or_alert("sheet.tabColor", json!({"sheets": &batch, "color": c}));
                                                ui.close();
                                            }
                                        },
                                    );
                                    crate::widgets::menu_separator(ui, width);
                                    if row(ui, 7, &hide_label, true).clicked() || hit(7) {
                                        app.run_or_alert("sheet.hide", json!({"sheets": &batch}));
                                        app.grid.sheet_group.clear();
                                    }
                                    if row(ui, 8, lang.tr("Unhide…"), hidden).clicked() || (hidden && hit(8)) {
                                        app.run_or_alert("sheet.unhide", json!({}));
                                    }
                                    crate::widgets::menu_separator(ui, width);
                                    if row(ui, 10, protect_label, true).clicked() || hit(10) {
                                        app.open_dialog("protectSheet", json!({}));
                                    }
                                    if row(ui, 11, lang.tr("Select All Sheets"), true).clicked() || hit(11) {
                                        let n = app.session.active().map(|d| d.wb.sheets.len()).unwrap_or(0);
                                        app.grid.sheet_group = (0..n).collect();
                                    }
                                });
                            }
                        });
                    });
                reveal = reveal_side(active_rect, out.inner_rect).filter(|_| out.content_size.x > out.inner_rect.width() + 1.0);
            });
            // When browsing has carried the active tab out of the viewport, one fixed slot beside
            // the strip brings it back without changing which sheet is active. It is outside the
            // scroll viewport, so a drag that starts on it cannot reach a tab and reorder sheets.
            if let Some(left) = reveal {
                let (at, _) = ui.allocate_exact_size(vec2(18.0, 26.0), Sense::hover());
                ui.painter().rect_filled(at, 4.0, t.tab_bar);
                ui.painter().rect_stroke(at, 4.0, Stroke::new(1.0, t.ribbon_border), StrokeKind::Inside);
                let mut slot = ui.new_child(egui::UiBuilder::new().max_rect(at).layout(egui::Layout::left_to_right(egui::Align::Center)));
                let icon = if left { Icon::Left } else { Icon::Right };
                let back = crate::widgets::icon_button(&mut slot, icon, t.accent, "Go To", vec2(18.0, 26.0));
                if back.clicked() {
                    // Ask the next frame to scroll the active tab back into view; no sheet is
                    // activated and no command runs.
                    ui.ctx().data_mut(|data| data.insert_temp(reveal_now, true));
                    ui.ctx().request_repaint();
                }
            }
            if view.show_sheet_tabs {
                ui.add_space(6.0);
                if crate::widgets::icon_button(ui, Icon::Plus, t.text_dim, app.ui.language.tr("New sheet (⇧F11)"), vec2(26.0, 26.0)).clicked() {
                    app.run_or_alert("home.insertSheet", json!({}));
                }
            }
            // The track ends where the grid does, so it stops under the vertical scrollbar.
            let avail = ui.available_rect_before_wrap();
            let right = app.grid.rect.map_or(avail.right(), |r| r.right()).min(avail.right());
            let track = if mirror {
                Rect::from_min_max(
                    pos2(app.grid.rect.map_or(avail.left(), |r| r.left()).max(avail.left()), avail.center().y - 7.0),
                    pos2(avail.right() - 8.0, avail.center().y + 7.0),
                )
            } else {
                Rect::from_min_max(pos2(avail.left() + 8.0, avail.center().y - 7.0), pos2(right, avail.center().y + 7.0))
            };
            if view.show_horizontal_scroll {
                crate::grid::horizontal_scrollbar(app, ui, track, &t);
            }
        };
        if mirror { ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), body) } else { ui.horizontal_centered(body) }
    });
}

#[derive(Clone, Copy)]
enum StatusMenuAction {
    Toggle(StatusItem),
    NumberFormat(StatusNumberFormat),
    ResetStatusBar,
    ResetPaneWidths,
    ResetDialogPositions,
}

struct StatusMenuEntry {
    row: crate::widgets::MenuRow<'static>,
    action: Option<StatusMenuAction>,
}

const STATUS_MENU_STATS: [(StatusItem, &str); 6] = [
    (StatusItem::Sum, "Sum"),
    (StatusItem::Average, "Average"),
    (StatusItem::Count, "Count"),
    (StatusItem::NumericalCount, "Numerical Count"),
    (StatusItem::Min, "Min"),
    (StatusItem::Max, "Max"),
];

const STATUS_MENU_GROUPS: [(StatusItem, &str); 3] =
    [(StatusItem::ViewSwitch, "View Shortcuts"), (StatusItem::Zoom, "Zoom"), (StatusItem::Accessibility, "Accessibility")];

/// The three figure formats, as WPS spells them in the stats menu (probed 2026-12-30).
/// They are radios: checking one clears the others, and clicking the checked one returns
/// to plain digits.
const STATUS_MENU_FORMATS: [(StatusNumberFormat, &str); 3] = [
    (StatusNumberFormat::ChineseUnits, "With Chinese Unit Separator"),
    (StatusNumberFormat::Thousand, "Use Thousand Separator"),
    (StatusNumberFormat::TenThousand, "Use Ten Thousand Separator"),
];

const STATUS_MENU_RESETS: [(StatusMenuAction, &str); 3] = [
    (StatusMenuAction::ResetStatusBar, "Reset Status Bar"),
    (StatusMenuAction::ResetPaneWidths, "Reset Pane Widths"),
    (StatusMenuAction::ResetDialogPositions, "Reset Dialog Positions"),
];

/// The entries of the one customization menu: six figures, one separator, the three number
/// formats, one separator, the three display groups, one separator, the three independent
/// resets. Separators are not actionable rows and never enter the keyboard index.
fn status_menu_entries(ui: &Ui, app: &SheetApp) -> Vec<StatusMenuEntry> {
    let mut entries = Vec::with_capacity(18);
    for (item, label) in STATUS_MENU_STATS {
        entries.push(StatusMenuEntry {
            row: crate::widgets::MenuRow::checked(crate::widgets::tr(ui, label), label, app.ui.status_item(item)),
            action: Some(StatusMenuAction::Toggle(item)),
        });
    }
    entries.push(StatusMenuEntry { row: crate::widgets::MenuRow::new("-", "-"), action: None });
    for (mode, label) in STATUS_MENU_FORMATS {
        entries.push(StatusMenuEntry {
            row: crate::widgets::MenuRow::checked(crate::widgets::tr(ui, label), label, app.ui.status_number_format() == mode),
            action: Some(StatusMenuAction::NumberFormat(mode)),
        });
    }
    entries.push(StatusMenuEntry { row: crate::widgets::MenuRow::new("-", "-"), action: None });
    for (item, label) in STATUS_MENU_GROUPS {
        entries.push(StatusMenuEntry {
            row: crate::widgets::MenuRow::checked(crate::widgets::tr(ui, label), label, app.ui.status_item(item)),
            action: Some(StatusMenuAction::Toggle(item)),
        });
    }
    entries.push(StatusMenuEntry { row: crate::widgets::MenuRow::new("-", "-"), action: None });
    for (action, label) in STATUS_MENU_RESETS {
        entries.push(StatusMenuEntry { row: crate::widgets::MenuRow::new(crate::widgets::tr(ui, label), label), action: Some(action) });
    }
    entries
}

fn status_menu_focus_id(ctx: &egui::Context, popup_id: egui::Id) -> egui::Id {
    egui::Id::unique(("status_menu_nav", ctx.viewport_id(), popup_id))
}

fn status_menu_pointer_id(popup_id: egui::Id) -> egui::Id {
    popup_id.with("pointer_position")
}

/// Shift+F10 — and the Menu key, which carries the same meaning — is read from the key
/// event itself, not from `InputState::modifiers`: test harnesses and some hosts send
/// the modifier on the key event without a separate `ModifiersChanged`.
fn context_menu_key_pressed(ui: &Ui) -> bool {
    ui.input(|i| {
        i.events.iter().any(|event| {
            matches!(
                event,
                egui::Event::Key { key: egui::Key::F10, pressed: true, modifiers, .. }
                    if modifiers.shift && !modifiers.ctrl && !modifiers.command && !modifiers.alt
            ) || matches!(
                event,
                egui::Event::Key { key: egui::Key::Menu, pressed: true, modifiers, .. }
                    if !modifiers.ctrl && !modifiers.command && !modifiers.alt
            )
        })
    })
}

/// The shared status-bar customization menu. `anchor` supplies the stable popup id and the default
/// opening position; a right-click on the figures uses the same id at the pointer. `invoked` is the
/// keyboard force (F10 W B, Shift+F10 on the end button), while a click toggles. The menu stays
/// open while its check rows are toggled and closes after a reset.
pub(crate) fn status_menu(ui: &mut Ui, app: &mut SheetApp, anchor: &egui::Response, invoked: bool) {
    status_menu_for(ui, app, anchor, invoked, None);
}

fn status_menu_for(ui: &mut Ui, app: &mut SheetApp, anchor: &egui::Response, invoked: bool, pointer_at: Option<egui::Pos2>) {
    let ctx = ui.ctx().clone();
    let popup_id = egui::Popup::default_response_id(anchor);
    let was_open = egui::Popup::is_id_open(&ctx, popup_id);
    let clicked = anchor.clicked() || anchor.secondary_clicked() || pointer_at.is_some();
    let opening = !was_open && (invoked || clicked);
    let pointer_id = status_menu_pointer_id(popup_id);
    let return_focus_id = popup_id.with("return_focus");
    if let Some(pos) = pointer_at {
        // A secondary click on the figures uses the end entry's stable popup id but remembers the
        // click position, so it opens there and stays there when a toggle removes the figures.
        ctx.data_mut(|d| d.insert_temp(pointer_id, pos));
    } else if opening {
        // A key or anchor click puts the same popup at its anchor, never at a stale point.
        ctx.data_mut(|d| d.remove::<egui::Pos2>(pointer_id));
    }
    let pointer_pos = ctx.data(|d| d.get_temp::<egui::Pos2>(pointer_id));
    let menu_anchor = pointer_pos.map_or(anchor.rect, egui::Rect::from_pos);
    if opening {
        // A key entry remembers what owned the keyboard before the menu took it: F10 W B must
        // return to the grid, while Shift+F10/Menu on the end button and a click return to their entry.
        let focused = ctx.memory(|m| m.focused());
        let return_to = if invoked && focused.is_some() { focused } else { Some(anchor.id) };
        let focus_id = status_menu_focus_id(&ctx, popup_id);
        ctx.data_mut(|d| {
            d.insert_temp(return_focus_id, return_to);
            d.remove::<usize>(focus_id);
        });
        anchor.request_focus();
    }
    let open_command = if invoked || pointer_at.is_some() {
        // A secondary click on the figures is a force-open, like a context menu: a second
        // right-click moves the same menu rather than closing it.
        Some(egui::SetOpenCommand::Bool(true))
    } else if clicked {
        Some(egui::SetOpenCommand::Toggle)
    } else {
        None
    };
    let mut reset = false;
    let mut popup = egui::Popup::menu(anchor).id(popup_id).open_memory(open_command).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
    if let Some(pos) = pointer_pos {
        popup = popup.at_position(pos);
    }
    popup.show(|ui| status_menu_content(ui, app, menu_anchor, popup_id, &mut reset, opening || pointer_at.is_some()));

    let is_open = egui::Popup::is_id_open(&ctx, popup_id);
    if was_open && !is_open {
        // Escape and a reset both return focus to wherever the menu was opened from. A click
        // elsewhere leaves focus with the clicked widget, and a click on the anchor already has it.
        if (ctx.input(|i| i.key_pressed(egui::Key::Escape)) || reset)
            && let Some(id) = ctx.data(|d| d.get_temp::<Option<egui::Id>>(return_focus_id)).flatten()
        {
            ctx.memory_mut(|m| m.request_focus(id));
        }
    }
    if !is_open {
        let focus_id = status_menu_focus_id(&ctx, popup_id);
        ctx.data_mut(|d| {
            d.remove::<Option<egui::Id>>(return_focus_id);
            d.remove::<usize>(focus_id);
            d.remove::<egui::Pos2>(pointer_id);
        });
    }
}

fn status_menu_content(ui: &mut Ui, app: &mut SheetApp, menu_anchor: egui::Rect, popup_id: egui::Id, reset: &mut bool, fresh: bool) {
    let ctx = ui.ctx().clone();
    let entries = status_menu_entries(ui, app);
    let labels: Vec<&str> = entries.iter().map(|e| e.row.label).collect();
    let rows: Vec<crate::widgets::MenuRow<'static>> = entries.iter().map(|e| e.row).collect();
    let content_width = crate::widgets::menu_width(ui, &labels, 150.0);
    let rows_h = entries.len() as f32 * crate::widgets::MENU_ROW_HEIGHT;
    let margin = ui.style().spacing.menu_margin.sum().y;
    let stroke = ui.style().visuals.window_stroke().width;
    let safe = crate::ribbon::popup_safe_rect(&ctx);
    let above = (menu_anchor.top() - safe.top() - margin - 2.0 * stroke).max(0.0);
    let below = (safe.bottom() - menu_anchor.bottom() - margin - 2.0 * stroke).max(0.0);
    let room = if menu_anchor.center().y > safe.center().y { above } else { below };
    let menu_max_h = rows_h.min(room.max(0.0));
    let needs_scroll = rows_h > menu_max_h + 0.5;
    if needs_scroll {
        // egui's default floating bar is fully transparent until the scroll area is hovered, so
        // visibility alone would still give no hint. Use the solid built-in bar: visible at rest
        // and given its own lane instead of floating over the rows' letter hints.
        ui.style_mut().spacing.scroll = egui::style::ScrollStyle::solid();
    }
    let gutter = if needs_scroll { ui.style().spacing.scroll.allocated_width() } else { 0.0 };
    // The shared row adds its tick column itself; leave that column, the scroll-bar lane and a
    // little air inside the scroll viewport without re-drawing or re-sizing any row.
    let width = content_width + 24.0 + gutter;
    ui.set_width(width);
    ui.spacing_mut().item_spacing.y = 0.0;

    let focus_id = status_menu_focus_id(&ctx, popup_id);
    let focus_before = ctx.data(|d| d.get_temp::<usize>(focus_id)).filter(|i| *i < entries.len());
    let (home, end) = ui.input_mut(|i| (i.consume_key(egui::Modifiers::NONE, egui::Key::Home), i.consume_key(egui::Modifiers::NONE, egui::Key::End)));
    let mut focused_row: Option<usize> = None;
    let mut first_row: Option<egui::Id> = None;
    let mut last_row: Option<egui::Id> = None;
    let mut scroll =
        egui::ScrollArea::vertical().id_salt(("status_menu_rows", popup_id)).max_height(menu_max_h).max_width(width).auto_shrink([true, true]);
    if fresh {
        scroll = scroll.vertical_scroll_offset(0.0);
    }
    if needs_scroll {
        scroll = scroll.scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible);
    }
    let clicked_row = scroll
        .show(ui, |ui| {
            crate::widgets::menu_list_with(ui, &rows, focus_before, content_width, |i, response, _| {
                if first_row.is_none() {
                    first_row = Some(response.id);
                }
                last_row = Some(response.id);
                if response.has_focus() {
                    focused_row = Some(i);
                    if focus_before != Some(i) || response.gained_focus() {
                        response.scroll_to_me(Some(egui::Align::Center));
                    }
                }
            })
        })
        .inner;
    if let Some(id) = if home {
        first_row
    } else if end {
        last_row
    } else {
        None
    } {
        ctx.memory_mut(|m| m.request_focus(id));
    }
    ctx.data_mut(|d| match focused_row {
        Some(i) => {
            d.insert_temp(focus_id, i);
        }
        None => {
            d.remove::<usize>(focus_id);
        }
    });

    if clicked_row.is_some() {
        // A row was activated. Swallow its Enter/Space before the grid gets this frame's input:
        // a reset closes the menu and hands focus back, and the same key would otherwise move
        // the selection like a bare grid Enter/Space.
        ui.input_mut(|i| {
            i.consume_key(egui::Modifiers::NONE, egui::Key::Enter);
            i.consume_key(egui::Modifiers::NONE, egui::Key::Space);
        });
    }

    if let Some(action) = clicked_row.and_then(|i| entries.get(i)).and_then(|e| e.action) {
        match action {
            StatusMenuAction::Toggle(item) => {
                let on = app.ui.status_item(item);
                app.ui.set_status_item(item, !on);
            }
            StatusMenuAction::NumberFormat(mode) => {
                // A radio, as WPS keeps it: choosing the current format returns to plain.
                let next = if app.ui.status_number_format() == mode { StatusNumberFormat::Plain } else { mode };
                app.ui.set_status_number_format(next);
            }
            StatusMenuAction::ResetStatusBar => {
                app.ui.reset_status_bar_items();
                *reset = true;
                ui.close();
            }
            StatusMenuAction::ResetPaneWidths => {
                app.ui.reset_pane_widths();
                *reset = true;
                ui.close();
            }
            StatusMenuAction::ResetDialogPositions => {
                app.ui.reset_dialog_positions();
                *reset = true;
                ui.close();
            }
        }
    }
}

/// Regroups the digits of a plain decimal string (`-1234567.89`) the way the status-bar
/// figure format asks (WPS, probed 2026-12-30): commas every three digits, spaces every
/// four, or Chinese 万/亿 sections — groups of four from the right, lower sections
/// zero-padded, a decimal tail riding after the last section (58万0178.57142857). Anything
/// that is not plain digits with an optional sign and fraction passes through unchanged.
fn format_status_value(raw: &str, mode: StatusNumberFormat) -> String {
    if mode == StatusNumberFormat::Plain {
        return raw.to_string();
    }
    let (sign, rest) = match raw.strip_prefix('-') {
        Some(r) => ("-", r),
        None => ("", raw),
    };
    let (int, frac) = match rest.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (rest, None),
    };
    if int.is_empty() || !int.bytes().all(|b| b.is_ascii_digit()) {
        return raw.to_string();
    }
    let grouped = |size: usize, sep: &str| -> String {
        let mut parts: Vec<&str> = Vec::new();
        let mut end = int.len();
        while end > 0 {
            let start = end.saturating_sub(size);
            parts.push(&int[start..end]);
            end = start;
        }
        parts.reverse();
        parts.join(sep)
    };
    let body = match mode {
        StatusNumberFormat::Plain => int.to_string(),
        StatusNumberFormat::Thousand => grouped(3, ","),
        StatusNumberFormat::TenThousand => grouped(4, " "),
        StatusNumberFormat::ChineseUnits => {
            if int.len() <= 4 {
                int.to_string()
            } else {
                let mut parts: Vec<&str> = Vec::new();
                let mut end = int.len();
                while end > 0 {
                    let start = end.saturating_sub(4);
                    parts.push(&int[start..end]);
                    end = start;
                }
                parts.reverse();
                let n = parts.len();
                let mut out = String::new();
                for (i, part) in parts.iter().enumerate() {
                    let from_right = n - 1 - i;
                    if i > 0 {
                        out.push_str(&format!("{part:0>4}"));
                    } else {
                        out.push_str(part);
                    }
                    match from_right {
                        0 => {}
                        1 => out.push('万'),
                        p if p % 2 == 0 => out.push('亿'),
                        _ => out.push('万'),
                    }
                }
                out
            }
        }
    };
    match frac {
        Some(f) => format!("{sign}{body}.{f}"),
        None => format!("{sign}{body}"),
    }
}

/// The (shown, total) body-row count of the active sheet's filter, while any criterion is
/// applied — the same numbers the filter dropdown states. Walking a million-row filter
/// range every frame would stall the bar, so the count is cached per (document, revision,
/// sheet) with the sheet's identity in the key, as [`selection_stats`] caches its figures.
fn filtered_record_counts(app: &SheetApp, ctx: &egui::Context) -> Option<(u32, u32)> {
    let d = app.session.active()?;
    let si = d.wb.active_sheet;
    let sheet = d.wb.sheets.get(si)?;
    let af = sheet.autofilter.as_ref()?;
    if af.criteria.is_empty() {
        return None;
    }
    let key = egui::Id::unique(("status_filter_counts", d.uid, d.revision, si, Arc::as_ptr(sheet) as usize));
    if let Some(v) = ctx.data(|data| data.get_temp::<(u32, u32)>(key)) {
        return Some(v);
    }
    let v = crate::grid::filter_menu::visible_row_counts(sheet, &af.range);
    ctx.data_mut(|data| data.insert_temp(key, v));
    Some(v)
}

pub fn status_bar(app: &mut SheetApp, ui: &mut Ui) {
    // H: while the Data Validation list picker owns an ultra-short window (whole content
    // height <= 240), this frame's 26px goes to the sheet instead: at 320x210 the cells area
    // is only ~13px tall, less than the one 20px row the picker's follow must show whole.
    // A per-frame skip derived from the picker state — the status-bar preference is never
    // written, and the bar returns the frame picking ends.
    if app.dialog.as_ref().is_some_and(|d| d.list_pick.is_some()) && ui.ctx().content_rect().height() <= 240.0 {
        return;
    }
    let t = Tokens::get(ui.ctx());
    egui::Panel::bottom("status_bar").exact_size(26.0).frame(egui::Frame::NONE.fill(t.status_bar).inner_margin(egui::Margin::symmetric(12, 0))).show(
        ui,
        |ui| {
            ui.horizontal_centered(|ui| {
                let mode = match app.session.mode {
                    cella_engine::Mode::Ready => "Ready",
                    cella_engine::Mode::Enter => "Enter",
                    cella_engine::Mode::Edit => "Edit",
                    cella_engine::Mode::Point => "Point",
                };
                ui.label(egui::RichText::new(app.ui.language.tr(mode)).font(theme::ui_font(12.5)).color(t.text_dim));
                // What the last undo, redo or paste touched, in words: the one answer that survives
                // a range bigger than the window.
                if let Some((note, at)) = app.flash_note.clone() {
                    if crate::now_ms() - at < 1600.0 {
                        ui.add_space(12.0);
                        ui.label(egui::RichText::new(note).font(theme::ui_font(12.5)).color(t.text_dim));
                    } else {
                        app.flash_note = None;
                    }
                }
                // A command that has proven slow: the status bar says what is happening while it
                // runs, instead of a window that looks frozen (the frame that put this up is the
                // one the screen shows until the command returns).
                // A modal busy state has its own card over the sheet; the status bar repeating it
                // would be two spinners saying one thing.
                if let Some(busy) = app.busy.clone().filter(|b| !b.modal) {
                    ui.add_space(12.0);
                    ui.add(egui::Spinner::new().size(12.0));
                    ui.label(egui::RichText::new(&busy.label).font(theme::ui_font(12.5)).color(t.text_dim));
                    // A track either fills (work that knows its stages) or carries a block along it
                    // (work with no length yet). Both are one rect, so the animation is a few
                    // filled quads and never a layout pass.
                    let (track, _) = ui.allocate_exact_size(egui::vec2(120.0, 6.0), egui::Sense::hover());
                    ui.painter().rect_filled(track, 2.0, t.hover);
                    let fill = match busy.fraction {
                        Some(f) => egui::Rect::from_min_size(track.min, egui::vec2(track.width() * f.clamp(0.0, 1.0), track.height())),
                        None => {
                            let phase = ((crate::now_ms() - busy.started) / 700.0).rem_euclid(1.0) as f32;
                            let w = track.width() * 0.3;
                            egui::Rect::from_min_size(track.min + egui::vec2((track.width() - w) * phase, 0.0), egui::vec2(w, track.height()))
                        }
                    };
                    ui.painter().rect_filled(fill, 2.0, t.accent);
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(16));
                }
                if let Some(d) = app.session.active() {
                    if d.wb.vba_project.is_some() {
                        ui.add_space(12.0);
                        ui.label(
                            egui::RichText::new(crate::widgets::tr(ui, "Macros preserved (not executed)")).font(theme::ui_font(12.5)).color(t.danger),
                        );
                    }
                    if d.wb.calc.mode == cella_engine::model::CalcMode::Manual {
                        ui.add_space(12.0);
                        ui.label(egui::RichText::new(app.ui.language.tr("Calculate")).font(theme::ui_font(12.5)).color(t.text_dim));
                    }
                    if !d.calc.circular.is_empty() {
                        ui.add_space(12.0);
                        let (si, c) = d.calc.circular[0];
                        let name = d.wb.sheet(si).map(|s| s.name.clone()).unwrap_or_default();
                        let text = crate::widgets::tr(ui, "Circular References: {name}!{}").replace("{name}", &name).replace("{}", &c.a1());
                        ui.label(egui::RichText::new(text).font(theme::ui_font(12.5)).color(t.danger));
                    }
                    if app.session.clipboard.is_some() && app.editor.is_none() {
                        ui.add_space(12.0);
                        ui.label(
                            egui::RichText::new(app.ui.language.tr("Select destination and press Enter or choose Paste"))
                                .font(theme::ui_font(12.5))
                                .color(t.text_dim),
                        );
                    }
                    // While the active sheet's filter criteria hide rows, the bar states how
                    // many records they leave (WPS, probed 2026-12-30: 在 5 个记录中筛选出 1 个),
                    // counted exactly as the filter dropdown counts its rows.
                    if let Some((shown, total)) = filtered_record_counts(app, ui.ctx()) {
                        ui.add_space(12.0);
                        let text = crate::widgets::tr(ui, "Filtered {shown} of {total} records")
                            .replace("{shown}", &shown.to_string())
                            .replace("{total}", &total.to_string());
                        ui.label(egui::RichText::new(text).font(theme::ui_font(12.5)).color(t.text_dim));
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    // The cluster's gaps are explicit — one value between groups, a smaller one
                    // inside a group — so the figures, the accessibility entry and the zoom
                    // control read as one row with one rhythm.
                    ui.spacing_mut().item_spacing.x = 0.0;
                    // The customization entry is always at the end. It is the menu's stable anchor,
                    // so the menu survives every figure and every optional group being hidden.
                    let customize = crate::widgets::icon_button(ui, Icon::Settings, t.text_dim, "Customize Status Bar", vec2(18.0, 18.0));
                    ui.add_space(6.0);

                    // Zoom percentage and slider.
                    if app.ui.status_item(StatusItem::Zoom) {
                        let zoom = app.session.active().and_then(|d| d.wb.active().map(|s| s.zoom)).unwrap_or(100);
                        let zl = ui.add(
                            egui::Label::new(egui::RichText::new(format!("{zoom}%")).font(theme::ui_font(12.5)).color(t.text_dim))
                                .sense(Sense::click()),
                        );
                        if zl.clicked() {
                            app.open_dialog("zoom", json!({}));
                        }
                        ui.add_space(6.0);
                        if crate::widgets::icon_button(ui, Icon::Plus, t.text_dim, "Zoom In", vec2(18.0, 18.0)).clicked() {
                            let z = ((zoom as f32 / 10.0).floor() * 10.0 + 10.0).min(400.0);
                            app.run_or_alert("view.zoom", json!({"percent": z}));
                        }
                        ui.add_space(6.0);
                        let mut z = zoom as f32;
                        let slider = ui.add(egui::Slider::new(&mut z, 10.0..=400.0).show_value(false).logarithmic(true));
                        let name = crate::widgets::tr(ui, "Zoom");
                        let enabled = ui.is_enabled();
                        slider.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, enabled, name));
                        if slider.changed() {
                            let _ = app.session.run("view.zoom", json!({"percent": z.round()}));
                        }
                        ui.add_space(6.0);
                        if crate::widgets::icon_button(ui, Icon::Minus, t.text_dim, "Zoom Out", vec2(18.0, 18.0)).clicked() {
                            let z = ((zoom as f32 / 10.0).ceil() * 10.0 - 10.0).max(10.0);
                            app.run_or_alert("view.zoom", json!({"percent": z}));
                        }
                    }

                    // The optional groups give way before the zoom cluster and the permanent end
                    // entry. Keep enough room for the first figure, so a 640 px bar still shows
                    // Sum after the customization entry took its pixels.
                    let want_view = app.ui.status_item(StatusItem::ViewSwitch);
                    let want_a11y = app.ui.status_item(StatusItem::Accessibility);
                    let (a11y_label, issues) = if want_a11y { accessibility_status(app) } else { (String::new(), 0) };
                    let a11y_width =
                        if want_a11y { ui.painter().layout_no_wrap(a11y_label.clone(), theme::ui_font(12.5), t.text_dim).size().x } else { 0.0 };
                    let mut optional_width = 0.0;
                    if want_view {
                        optional_width += 16.0 + 3.0 * 26.0 + 2.0 * 6.0;
                    }
                    if want_a11y {
                        optional_width += 16.0 + a11y_width;
                    }
                    let figure_room = if app.ui.status_stats().iter().any(|on| *on) { 128.0 } else { 0.0 };
                    let show_optional = ui.available_width() >= optional_width + figure_room;

                    if show_optional && want_view {
                        ui.add_space(16.0);
                        for (n, (icon, tip, mode, cmd)) in [
                            (Icon::PageBreak, "Page Break Preview", "pageBreakPreview", "view.pageBreakPreview"),
                            (Icon::PageLayout, "Page Layout", "pageLayout", "view.pageLayout"),
                            (Icon::Normal, "Normal", "normal", "view.normal"),
                        ]
                        .into_iter()
                        .enumerate()
                        {
                            if n > 0 {
                                ui.add_space(6.0);
                            }
                            let (r, resp) = ui.allocate_exact_size(vec2(26.0, 20.0), Sense::click());
                            let cur = app.session.active().and_then(|d| d.wb.active().map(|s| s.view.as_str())).unwrap_or("normal");
                            if cur == mode {
                                ui.painter().rect_filled(r, 3.0, t.pressed);
                            } else if resp.hovered() {
                                ui.painter().rect_filled(r, 3.0, t.hover);
                            }
                            icons::paint(ui.painter(), Rect::from_center_size(r.center(), vec2(14.0, 14.0)), icon, t.text_dim);
                            if resp.on_hover_text(crate::widgets::tr(ui, tip)).clicked() {
                                app.run_or_alert(cmd, json!({}));
                            }
                        }
                    }
                    if show_optional && want_a11y {
                        ui.add_space(16.0);
                        // Accessibility: the issue count, opening the same Check Accessibility
                        // dialog the Review tab does (Excel shows this entry in its status bar too).
                        // The count is a hint, not an error: red belongs to things that block a save.
                        let color = if issues == 0 { t.text_dim } else { t.text };
                        // A framed-off button would add its padding inside the gap; the entry sits
                        // on the text's own width so the space before the figures is the 16 added.
                        let padding = ui.spacing().button_padding;
                        ui.spacing_mut().button_padding.x = 0.0;
                        let entry = egui::Button::new(egui::RichText::new(a11y_label).font(theme::ui_font(12.5)).color(color)).frame(false);
                        let a11y = ui.add(entry).on_hover_text(app.ui.language.tr("Check Accessibility"));
                        ui.spacing_mut().button_padding = padding;
                        if a11y.clicked() {
                            app.open_dialog("accessibility", json!({}));
                        }
                    }

                    ui.add_space(16.0);
                    let mut stats_pointer: Option<egui::Pos2> = None;
                    // Average / Count / Sum, from the per-revision cache: the walk covers every
                    // selected cell (see `selection_stats`).
                    if let Some(st) = selection_stats(app, ui.ctx())
                        && let Some(d) = app.session.active()
                        && let Some(sh) = d.wb.active()
                    {
                        let fmt = |v: f64| {
                            let code = d.wb.styles.get(sh.style_id(d.selection.active)).num_fmt.as_str().to_string();
                            if code == "General" {
                                // A General active cell: the figure is the plain digits regrouped
                                // by the chosen format (WPS), not a cell format code.
                                let raw = cella_engine::display::format(&cella_engine::core::Value::Number(v), "0.##########", &d.wb)
                                    .text
                                    .trim_end_matches('.')
                                    .to_string();
                                return format_status_value(&raw, app.ui.status_number_format());
                            }
                            cella_engine::display::format(&cella_engine::core::Value::Number(v), &code, &d.wb).text.trim_end_matches('.').to_string()
                        };
                        // Which figures show is the user's choice, as in Excel and WPS: the
                        // defaults are Excel's, and a right-click on the figures opens the menu.
                        let choice = app.ui.status_stats();
                        let mut parts: Vec<String> = Vec::new();
                        if choice[0] && st.numeric > 0 {
                            parts.push(crate::widgets::tr(ui, "Sum: {}").replace("{}", &fmt(st.sum)));
                        }
                        if choice[1]
                            && let Some(a) = st.average
                        {
                            parts.push(crate::widgets::tr(ui, "Average: {}").replace("{}", &fmt(a)));
                        }
                        if choice[2] && st.count > 0 {
                            parts.push(crate::widgets::tr(ui, "Count: {}").replace("{}", &st.count.to_string()));
                        }
                        if choice[3] && st.numeric > 0 {
                            parts.push(crate::widgets::tr(ui, "Numerical Count: {}").replace("{}", &st.numeric.to_string()));
                        }
                        if choice[4] && st.numeric > 0 {
                            parts.push(crate::widgets::tr(ui, "Min: {}").replace("{}", &fmt(st.min)));
                        }
                        if choice[5] && st.numeric > 0 {
                            parts.push(crate::widgets::tr(ui, "Max: {}").replace("{}", &fmt(st.max)));
                        }
                        // The figures never buy their room from the zoom cluster: only the
                        // ones that fit in what the cluster has left are painted, and the last
                        // optional figure is the first to go. Sum stays longest.
                        let figure_font = theme::ui_font(12.5);
                        let widths: Vec<f32> =
                            parts.iter().map(|p| ui.painter().layout_no_wrap(p.clone(), figure_font.clone(), t.text_dim).size().x).collect();
                        let keep = figures_that_fit(&widths, 10.0, (ui.available_width() - 6.0).max(0.0));
                        // The press target is the box the figures actually occupy, taken from
                        // their responses rather than from the cursor: the cluster is laid out
                        // right to left, and a cursor pair would have to be reversed to mean a
                        // rect. Widened by half the gap, so the spaces are part of the target.
                        let mut figures: Option<egui::Rect> = None;
                        for (n, p) in parts.iter().take(keep).enumerate() {
                            if n > 0 {
                                ui.add_space(10.0);
                            }
                            let drawn = ui.label(egui::RichText::new(p).font(figure_font.clone()).color(t.text_dim));
                            figures = Some(figures.map_or(drawn.rect, |r: egui::Rect| r.union(drawn.rect)));
                        }
                        if let Some(rect) = figures {
                            let target = rect.expand2(vec2(5.0, 2.0));
                            let resp = ui.interact(target, ui.scope_id().with("status_stats"), egui::Sense::click());
                            if resp.secondary_clicked() {
                                stats_pointer = Some(
                                    resp.interact_pointer_pos()
                                        .or_else(|| ui.ctx().pointer_interact_pos())
                                        .or_else(|| ui.ctx().pointer_latest_pos())
                                        .unwrap_or(rect.center()),
                                );
                            }
                        }
                    }
                    // Read the real key event, and only when the end entry owns focus: from the
                    // grid the same Shift+F10/Menu stays with the grid's cell menu, because the grid
                    // runs after the status bar and sees that another widget has focus.
                    let keyboard_open = customize.has_focus() && context_menu_key_pressed(ui);
                    status_menu_for(ui, app, &customize, keyboard_open, stats_pointer);
                });
            });
        },
    );
}

#[cfg(test)]
mod tests {
    use super::{activate_sheet, drop_copies_sheet, navigator_items, rename_needs_focus, tab_drop};
    use crate::SheetApp;
    use cella_engine::model::{Sheet, Visibility};
    use egui::Modifiers;
    use serde_json::json;
    use std::sync::Arc;

    fn workbook_abc() -> SheetApp {
        let mut session = cella_engine::Session::default();
        session.new_workbook();
        let mut app = SheetApp::new(session, Default::default());
        app.run("home.insertSheet", json!({})).unwrap();
        app.run("home.insertSheet", json!({})).unwrap();
        for (i, name) in ["A", "B", "C"].into_iter().enumerate() {
            app.run("sheet.rename", json!({"sheet": i, "name": name})).unwrap();
        }
        app
    }

    fn names(app: &SheetApp) -> Vec<String> {
        app.session.active().unwrap().wb.sheets.iter().map(|s| s.name.clone()).collect()
    }

    #[test]
    fn copy_drop_modifier_is_ctrl_or_cmd_or_option_on_mac() {
        // egui reports Ctrl as `command` too off macOS, and Cmd as `mac_cmd` and `command` on macOS.
        assert!(drop_copies_sheet(Modifiers::CTRL | Modifiers::COMMAND, false));
        assert!(!drop_copies_sheet(Modifiers::ALT, false));
        assert!(drop_copies_sheet(Modifiers::MAC_CMD | Modifiers::COMMAND, true));
        assert!(drop_copies_sheet(Modifiers::ALT, true));
        assert!(!drop_copies_sheet(Modifiers::CTRL, true), "Ctrl+click is the context menu on macOS");
        assert!(!drop_copies_sheet(Modifiers::NONE, false));
    }

    #[test]
    fn tab_dropped_with_the_copy_modifier_leaves_a_copy_where_a_move_would_land() {
        let mut app = workbook_abc();
        app.run("sheet.move", tab_drop(0, 1, true).unwrap()).unwrap();
        assert_eq!(names(&app), ["A", "B", "A (2)", "C"]);

        let mut app = workbook_abc();
        app.run("sheet.move", tab_drop(2, -1, true).unwrap()).unwrap();
        assert_eq!(names(&app), ["A", "C (2)", "B", "C"]);

        let mut app = workbook_abc();
        app.run("sheet.move", tab_drop(0, 1, false).unwrap()).unwrap();
        assert_eq!(names(&app), ["B", "A", "C"]);
        assert!(tab_drop(1, 0, true).is_none());
    }

    #[test]
    fn rename_field_takes_focus_once_and_lets_go_on_commit() {
        assert!(rename_needs_focus(false, false), "first frame: grab focus");
        assert!(!rename_needs_focus(true, false), "already focused: do not ask again");
        assert!(!rename_needs_focus(false, true), "Enter or click-away: must not take focus back");
    }

    #[test]
    fn navigator_lists_visible_sheets_by_workbook_index() {
        let mut hidden = Sheet::new("Hidden");
        hidden.visibility = Visibility::Hidden;
        let mut very_hidden = Sheet::new("VeryHidden");
        very_hidden.visibility = Visibility::VeryHidden;
        let sheets = [Sheet::new("Data"), hidden, very_hidden, Sheet::new("Summary")].map(Arc::new);
        assert_eq!(navigator_items(&sheets), vec![("0".to_string(), "Data".to_string()), ("3".to_string(), "Summary".to_string())]);
    }

    #[test]
    fn a_rejected_commit_keeps_the_sheet_and_the_edit() {
        let mut session = cella_engine::Session::new();
        session.new_workbook();
        session.execute("home.insertSheet", json!({})).unwrap();
        session.execute("sheet.activate", json!({"sheet": 0})).unwrap();
        let rule = json!({"range": "A1", "type": "whole", "operator": "between", "formula1": "1", "formula2": "10"});
        session.execute("data.validation", rule).unwrap();
        let mut app = crate::SheetApp::new(session, Default::default());
        app.begin_edit(Some("99".into()), false);
        activate_sheet(&mut app, 1);
        assert_eq!(app.session.active().unwrap().wb.active_sheet, 0, "a value the validation stops must not leave its sheet");
        assert!(app.editor.is_some(), "the edit stays open to be corrected");
        app.editor.as_mut().unwrap().text = "7".into();
        activate_sheet(&mut app, 1);
        assert_eq!(app.session.active().unwrap().wb.active_sheet, 1, "the corrected value commits and the sheet changes");
        let a1 = cella_engine::core::CellRef::parse("A1").unwrap();
        assert!(app.session.active().unwrap().wb.sheet(0).unwrap().cell(a1).is_some(), "the value lands on the first sheet");
    }
}

#[cfg(test)]
mod status_stats_tests {
    use super::selection_stats;
    use crate::SheetApp;
    use serde_json::json;

    /// The status bar's statistics read a context for the repaint request a pending job makes; the
    /// tests only need one to pass in.
    fn ctx() -> egui::Context {
        egui::Context::default()
    }

    fn app_with_values() -> SheetApp {
        let mut session = cella_engine::Session::default();
        session.new_workbook();
        let mut app = SheetApp::new(session, Default::default());
        app.run("sheet.rename", json!({"sheet": 0, "name": "Data"})).unwrap();
        for (cell, input) in [("A1", "1"), ("A2", "2"), ("B1", "10")] {
            app.run("cell.set", json!({"cell": cell, "input": input})).unwrap();
        }
        app.run("selection.set", json!({"range": "A1:A2"})).unwrap();
        app
    }

    /// A selection bigger than the threshold is measured on a worker: the first call returns
    /// nothing (rather than blocking the frame), and the answer arrives on a later one.
    #[test]
    fn a_big_selection_is_measured_off_the_frame() {
        let mut app = app_with_values();
        // The threshold counts *stored* cells inside the selection: a big selection over empty
        // rows is cheap and stays on the frame, which is the right answer.
        let values: Vec<serde_json::Value> = (0..60_000).map(|n| json!([n])).collect();
        app.run("range.setValues", json!({"range": "A1:A60000", "values": values})).unwrap();
        app.run("selection.set", json!({"range": "A1:A60000"})).unwrap();
        assert!(selection_stats(&mut app, &ctx()).is_none(), "nothing to show on the frame that starts the job");
        assert!(app.grid.pending_stats.is_some(), "the job is running");
        // The worker answers within a few milliseconds; the bar picks it up on the next frame.
        let mut st = None;
        for _ in 0..1000 {
            if let Some(answer) = selection_stats(&mut app, &ctx()) {
                st = Some(answer);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let st = st.expect("the worker answers within five seconds");
        assert_eq!(st.count, 60_000);
        assert_eq!(st.sum, (0..60_000u64).map(|n| n as f64).sum::<f64>());
        assert!(app.grid.pending_stats.is_none(), "the job is done");
        // And the answer is cached like the small ones.
        assert_eq!(selection_stats(&mut app, &ctx()).map(|s| s.count), Some(60_000));
    }

    #[test]
    fn the_status_bar_statistics_follow_edits_and_selection_changes() {
        let mut app = app_with_values();
        let st = selection_stats(&mut app, &ctx()).expect("two selected cells show statistics");
        assert_eq!((st.count, st.numeric), (2, 2));
        assert_eq!(st.sum, 3.0);
        assert_eq!(st.average, Some(1.5));
        // A repaint without a change reads the cache rather than walking the selection again.
        let revision = app.session.active().unwrap().revision;
        let cached = app.grid.stats.as_ref().map(|(k, ..)| *k);
        assert_eq!(selection_stats(&mut app, &ctx()).unwrap().sum, 3.0);
        assert_eq!(app.grid.stats.as_ref().map(|(k, ..)| *k), cached, "the same selection keeps its entry");

        // An edit recomputes: the stale Sum is the failure mode this cache risks.
        app.run("cell.set", json!({"cell": "A2", "input": "40"})).unwrap();
        assert_ne!(app.session.active().unwrap().revision, revision, "the edit bumps the revision");
        let st = selection_stats(&mut app, &ctx()).expect("still two selected cells");
        assert_eq!(st.sum, 41.0, "the Sum follows the edit");
        assert_eq!(st.average, Some(20.5));

        // So does a selection change: `selection.set` leaves the revision alone, so the selection
        // is part of the key on its own.
        let revision = app.session.active().unwrap().revision;
        app.run("selection.set", json!({"range": "B1:B2"})).unwrap();
        assert_eq!(app.session.active().unwrap().revision, revision, "a selection change is not an edit");
        let st = selection_stats(&mut app, &ctx()).expect("two selected cells");
        assert_eq!((st.count, st.numeric), (1, 1), "B2 is empty");
        assert_eq!(st.sum, 10.0, "the Sum follows the selection");

        // Another sheet has its own numbers even though the document revision did not change.
        app.run("home.insertSheet", json!({})).unwrap();
        app.run("cell.set", json!({"cell": "A1", "input": "7"})).unwrap();
        app.run("selection.set", json!({"range": "A1:A1"})).unwrap();
        assert!(selection_stats(&mut app, &ctx()).is_none(), "a single cell shows no statistics");
    }

    #[test]
    fn a_recalculation_refreshes_the_statistics_without_an_edit() {
        let mut app = app_with_values();
        // Manual calculation: an edited cell is evaluated on its own, its dependents wait for
        // `formulas.calculateNow` — which recalculates without an undo step, so the revision does
        // not move while B1's answer changes under the same selection.
        app.run("formulas.calculationOptions", json!({"mode": "manual"})).unwrap();
        app.run("cell.set", json!({"cell": "B1", "input": "=A1*10"})).unwrap();
        app.run("cell.set", json!({"cell": "A1", "input": "7"})).unwrap();
        app.run("selection.set", json!({"range": "A1:B2"})).unwrap();
        let before = selection_stats(&mut app, &ctx()).unwrap();
        let revision = app.session.active().unwrap().revision;
        app.run("formulas.calculateNow", json!({})).unwrap();
        assert_eq!(app.session.active().unwrap().revision, revision, "a recalculation is not an edit");
        let fresh = {
            let d = app.session.active().unwrap();
            cella_engine::display::stats(d.wb.active().unwrap(), &d.selection.ranges)
        };
        assert_ne!(fresh.sum, before.sum, "B1 waited for the calculation: the scenario is stale on purpose");
        let st = selection_stats(&mut app, &ctx()).unwrap();
        assert_eq!(st, fresh, "the bar shows what the sheet now holds, not what it held before F9");
    }

    #[test]
    fn the_cache_does_not_outlive_its_document() {
        let mut app = app_with_values();
        assert_eq!(selection_stats(&mut app, &ctx()).unwrap().sum, 3.0);
        let first = app.session.active().unwrap().uid;
        app.run("file.new", json!({})).and_then(|_| app.run("cell.set", json!({"cell": "A1", "input": "5"}))).unwrap();
        app.run("selection.set", json!({"range": "A1:A2"})).unwrap();
        if let Some(d) = app.session.active() {
            assert_ne!(d.uid, first, "a new workbook is a new document");
        }
        let st = selection_stats(&mut app, &ctx()).unwrap();
        assert_eq!((st.count, st.sum), (1, 5.0), "the new document's own numbers, not the old one's");
    }
}

#[cfg(test)]
mod a11y_status_tests {
    use super::accessibility_status;
    use crate::SheetApp;
    use serde_json::json;

    fn app_with_sheets() -> SheetApp {
        let mut session = cella_engine::Session::default();
        session.new_workbook();
        SheetApp::new(session, Default::default())
    }

    #[test]
    fn the_status_bar_runs_the_accessibility_check() {
        let mut app = app_with_sheets();
        let ctx = egui::Context::default();
        ctx.set_fonts(crate::theme::font_definitions());
        let mut out = ctx.run_ui(Default::default(), |ui| super::status_bar(&mut app, ui));
        out.textures_delta.clear(); // nothing consumes the atlas in a headless test
        assert!(app.grid.a11y.is_some(), "the bar asked for the issue count");
    }

    #[test]
    fn the_status_bar_entry_counts_issues_once_per_revision() {
        let mut app = app_with_sheets();
        // A default sheet name is an issue of its own; name it first.
        app.run("sheet.rename", json!({"sheet": 0, "name": "Data"})).unwrap();
        // A merged range is one of the issues `review.checkAccessibility` reports.
        app.run("selection.set", json!({"range": "A1:B2"})).unwrap();
        app.run("home.mergeCells", json!({})).unwrap();
        let (label, issues) = accessibility_status(&mut app);
        assert!(issues >= 1, "{label}");
        assert!(label.contains(&issues.to_string()), "{label}");
        // The count is cached: a second frame without an edit does not run the command again.
        let revision = app.session.active().unwrap().revision;
        let cached = app.grid.a11y;
        assert!(cached.is_some());
        assert_eq!(accessibility_status(&mut app).1, issues);
        assert_eq!(app.grid.a11y, cached);
        assert_eq!(app.session.active().unwrap().revision, revision);
        // An edit invalidates it, and a sheet with no issues says so instead of "0".
        app.run("home.unmergeCells", json!({})).unwrap();
        let (label, issues) = accessibility_status(&mut app);
        assert_eq!(issues, 0, "{label}");
        assert_eq!(label, "Accessibility", "nothing to fix: no count");
    }
}

/// What a click on tab `i` does to the group: a plain click leaves one sheet (no group), Ctrl
/// adds or removes the tab, Shift takes the run between the active sheet and the one clicked.
fn group_after_click(group: &mut Vec<usize>, i: usize, anchor: usize, mods: egui::Modifiers) {
    if mods.command {
        // The first Ctrl-click groups the tab it lands on *with the one that was active*: starting
        // from an empty list grouped one sheet only, which looked like nothing happened.
        if group.is_empty() && anchor != i {
            group.push(anchor);
        }
        match group.iter().position(|x| *x == i) {
            Some(at) => {
                group.remove(at);
            }
            None => group.push(i),
        }
    } else if mods.shift {
        let (lo, hi) = (anchor.min(i), anchor.max(i));
        *group = (lo..=hi).collect();
    } else {
        group.clear();
    }
}

#[cfg(test)]
mod layout_tests {
    use super::{ACTIVE_TAB_RULE, GROUP_TAB_RULE, figures_that_fit, reveal_side, tab_rule_width};
    use egui::{Rect, pos2};

    #[test]
    fn the_active_and_grouped_tabs_take_two_weights_of_one_rule() {
        assert_eq!(tab_rule_width(true, true), Some(ACTIVE_TAB_RULE), "the active tab keeps the full rule");
        assert_eq!(tab_rule_width(false, true), Some(GROUP_TAB_RULE), "a group member gets the hairline");
        assert_eq!(tab_rule_width(false, false), None, "an unselected tab has no rule");
    }

    #[test]
    fn the_reveal_affordance_points_at_the_hidden_edge() {
        let view = Rect::from_min_max(pos2(100.0, 0.0), pos2(300.0, 30.0));
        let at = |a: f32, b: f32| Rect::from_min_max(pos2(a, 0.0), pos2(b, 30.0));
        assert_eq!(reveal_side(Some(at(40.0, 90.0)), view), Some(true), "the tab is behind the left edge");
        assert_eq!(reveal_side(Some(at(310.0, 360.0)), view), Some(false), "the tab is behind the right edge");
        assert_eq!(reveal_side(Some(at(150.0, 200.0)), view), None, "a visible tab needs no affordance");
        assert_eq!(reveal_side(None, view), None);
    }

    #[test]
    fn status_figures_fit_the_room_the_zoom_cluster_leaves() {
        assert_eq!(figures_that_fit(&[40.0, 40.0, 40.0], 10.0, 100.0), 2, "the third figure would not fit");
        assert_eq!(figures_that_fit(&[40.0], 10.0, 100.0), 1);
        assert_eq!(figures_that_fit(&[140.0], 10.0, 100.0), 0, "a figure wider than the room is dropped");
        assert_eq!(figures_that_fit(&[], 10.0, 100.0), 0);
    }
}

#[cfg(test)]
mod group_tests {
    use super::*;

    #[test]
    fn ctrl_adds_and_removes_shift_takes_the_run_and_a_plain_click_clears() {
        let mut g = Vec::new();
        group_after_click(&mut g, 1, 0, egui::Modifiers::COMMAND);
        assert_eq!(g, vec![0, 1], "the first Ctrl-click groups the tab with the active one");
        group_after_click(&mut g, 2, 1, egui::Modifiers::COMMAND);
        assert_eq!(g, vec![0, 1, 2], "a second Ctrl-click adds to the group already made");
        group_after_click(&mut g, 2, 2, egui::Modifiers::COMMAND);
        assert_eq!(g, vec![0, 1], "ctrl+click again takes the tab back out");
        group_after_click(&mut g, 3, 1, egui::Modifiers::SHIFT);
        assert_eq!(g, vec![1, 2, 3], "shift+click takes the run from the active sheet");
        group_after_click(&mut g, 0, 3, egui::Modifiers::SHIFT);
        assert_eq!(g, vec![0, 1, 2, 3]);
        group_after_click(&mut g, 2, 2, egui::Modifiers::NONE);
        assert!(g.is_empty(), "a plain click selects one sheet");
    }
}

#[cfg(test)]
mod status_number_format_tests {
    use super::{StatusNumberFormat, format_status_value};

    /// The WPS figures, measured live 2026-12-30 on the selection 1234567 + 7654321.
    #[test]
    fn the_three_formats_match_the_measured_wps_figures() {
        assert_eq!(format_status_value("8888888", StatusNumberFormat::ChineseUnits), "888万8888");
        assert_eq!(format_status_value("4444444", StatusNumberFormat::ChineseUnits), "444万4444");
        assert_eq!(format_status_value("1234567", StatusNumberFormat::ChineseUnits), "123万4567");
        assert_eq!(format_status_value("8888888", StatusNumberFormat::Thousand), "8,888,888");
        assert_eq!(format_status_value("4444444", StatusNumberFormat::Thousand), "4,444,444");
        assert_eq!(format_status_value("8888888", StatusNumberFormat::TenThousand), "888 8888");
        assert_eq!(format_status_value("8888888", StatusNumberFormat::Plain), "8888888");
    }

    #[test]
    fn chinese_units_pad_lower_sections_and_carry_the_decimal_tail() {
        // 683962624 and 580178.57142857 are the shapes WPS sources show.
        assert_eq!(format_status_value("683962624", StatusNumberFormat::ChineseUnits), "6亿8396万2624");
        assert_eq!(format_status_value("580178.57142857", StatusNumberFormat::ChineseUnits), "58万0178.57142857");
        assert_eq!(format_status_value("10500", StatusNumberFormat::ChineseUnits), "1万0500");
        assert_eq!(format_status_value("9999", StatusNumberFormat::ChineseUnits), "9999");
        assert_eq!(format_status_value("10000", StatusNumberFormat::ChineseUnits), "1万0000");
        assert_eq!(format_status_value("-8888888", StatusNumberFormat::ChineseUnits), "-888万8888");
    }

    #[test]
    fn grouping_keeps_sign_and_fraction_and_passes_the_rest_through() {
        assert_eq!(format_status_value("-1234.5", StatusNumberFormat::Thousand), "-1,234.5");
        assert_eq!(format_status_value("12345678", StatusNumberFormat::TenThousand), "1234 5678");
        assert_eq!(format_status_value("0.5", StatusNumberFormat::Thousand), "0.5");
        assert_eq!(format_status_value("1e21", StatusNumberFormat::Thousand), "1e21");
    }
}
