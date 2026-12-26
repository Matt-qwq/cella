//! The formula bar (Name Box, ✕ ✓ fx, formula field) and the shared cell editor widget.

use egui::{Color32, FontId, Key, Rect, Sense, Stroke, StrokeKind, TextEdit, pos2, vec2};
use serde_json::json;

use crate::SheetApp;
use crate::editor::{REF_COLORS, formula_refs};
use crate::icons::{self, Icon};
use crate::text::Line;
use crate::theme::{self, Tokens};

/// The Name Box's width is a stable tier of the bar, not a function of the address: selecting a
/// range or typing a long name must not move the left edge of the formula field. A narrow window
/// drops one tier so the formula keeps the rest of the row.
fn name_box_width(available: f32) -> f32 {
    if available >= 1100.0 {
        118.0
    } else if available >= 760.0 {
        100.0
    } else {
        88.0
    }
}

/// A focused formula field is a 2 px accent ring; idle it is the one-pixel input border.
fn formula_border_width(editing: bool) -> f32 {
    if editing { 2.0 } else { 1.0 }
}

/// Rows of the expanded formula field that fit at once: the whole rows in the height the
/// field offers, at least one, and never more than the four the field always reserved. The
/// editing widget's minimum height is its reserved rows, so reserving a row that does not
/// fit would open its scroll area on even a short entry.
fn expanded_editor_rows(available_height: f32, line_height: f32) -> usize {
    if line_height.is_nan() || line_height <= 0.0 {
        return 1;
    }
    ((available_height / line_height).floor() as usize).clamp(1, 4)
}

/// The cell whose content the idle field shows, as (sheet, row, column): merged ranges and
/// spill children show their anchor's entry, so moving inside one keeps the same key.
fn displayed_anchor(app: &SheetApp) -> Option<(usize, u32, u32)> {
    let d = app.session.active()?;
    let sh = d.wb.active()?;
    let a = sh.merge_at(d.selection.active).map(|m| m.start).unwrap_or(d.selection.active);
    let a = sh.spill_anchor(a).unwrap_or(a);
    Some((d.wb.active_sheet, a.row, a.col))
}

/// Whether the idle scroll viewport must restart at the first row, recording the shown
/// cell for the next frame: it restarts when the displayed cell changes, and only then, so
/// scrolling within one cell keeps its place across frames.
fn idle_anchor_changed(ctx: &egui::Context, anchor: Option<(usize, u32, u32)>) -> bool {
    let Some(anchor) = anchor else { return false };
    let key = egui::Id::unique("cella.formula_bar_text_anchor");
    let changed = ctx.data(|d| d.get_temp::<(usize, u32, u32)>(key)) != Some(anchor);
    if changed {
        ctx.data_mut(|d| d.insert_temp(key, anchor));
    }
    changed
}

pub fn show(app: &mut SheetApp, ui: &mut egui::Ui) {
    let t = Tokens::get(ui.ctx());
    let expanded = app.ui.formula_bar_expanded;
    let h = if expanded { 72.0 } else { 30.0 };
    egui::Panel::top("formula_bar")
        .exact_size(h)
        // The bar is the ribbon's surface continued: one white tool plane from the tabs to the
        // formula field, with the fields' own borders carrying the boundaries.
        .frame(egui::Frame::NONE.fill(t.ribbon).inner_margin(egui::Margin { left: 8, right: 8, top: 4, bottom: 4 }))
        .show(ui, |ui| {
            // Every fixed control gives up a little air on a narrow window; the formula field is
            // the one that has to keep the rest, so the Name Box measures itself against the bar.
            let narrow = ui.available_width() < 760.0;
            let gap = if narrow { 2.0 } else { 4.0 };
            let button = if narrow { 20.0 } else { 22.0 };
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                name_box(app, ui, &t);
                let editing = app.editor.is_some();
                // A disabled icon still says what it will do once an edit is open: egui hides an
                // enabled tooltip on a disabled widget, so the two state buttons carry the same
                // localised tip through `on_disabled_hover_text` as well.
                let cancel_tip = crate::widgets::tooltip_text(ui, "Cancel edit");
                let confirm_tip = crate::widgets::tooltip_text(ui, "Enter");
                // Cancel and Enter are live only while an edit is open: a dim icon is a state, a
                // disabled one cannot be pressed by accident.
                let cancel = ui
                    .add_enabled_ui(editing, |ui| {
                        crate::widgets::icon_button(
                            ui,
                            Icon::Close,
                            if editing { t.danger } else { t.text_disabled },
                            "Cancel edit",
                            vec2(button, 22.0),
                        )
                    })
                    .inner
                    .on_disabled_hover_text(cancel_tip);
                if cancel.clicked() && editing {
                    app.cancel_edit();
                }
                let confirm = ui
                    .add_enabled_ui(editing, |ui| {
                        crate::widgets::icon_button(ui, Icon::Check, if editing { t.accent } else { t.text_disabled }, "Enter", vec2(button, 22.0))
                    })
                    .inner
                    .on_disabled_hover_text(confirm_tip);
                if confirm.clicked() && editing {
                    app.commit_edit(0, 0, false, false);
                }
                if crate::widgets::icon_button(ui, Icon::Fx, t.text, "Insert Function", vec2(if narrow { 24.0 } else { 26.0 }, 22.0)).clicked() {
                    app.open_dialog("insertFunction", json!({}));
                }
                ui.add_space(gap);
                // The formula field. Collapsed it matches the buttons (22); expanded it fills the
                // panel, since that is where a long formula is edited.
                let avail = (ui.available_width() - 20.0).max(80.0);
                let field_h = if expanded { h - 8.0 } else { 22.0 };
                let field = Rect::from_min_size(ui.cursor().min, vec2(avail, field_h));
                let read_only = active_spill_anchor(app).is_some();
                let editing_here = app.editor.as_ref().is_some_and(|e| e.from_formula_bar);
                let hot = !read_only && ui.rect_contains_pointer(field);
                // The field's boundary is the state: a 2 px accent ring while the bar owns the
                // edit, the one-pixel input border at rest, and a hover tint that says it is the
                // same field as the one the rest of the app uses.
                ui.painter().rect_filled(field, 4.0, if hot && !editing_here { t.hover } else { t.input_bg });
                ui.painter().rect_stroke(
                    field,
                    4.0,
                    Stroke::new(formula_border_width(editing_here), if editing_here { t.accent } else { t.input_border }),
                    StrokeKind::Inside,
                );
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(field.shrink2(vec2(6.0, 2.0))));
                let id = egui::Id::unique("cella.formula_bar");
                if app.editor.is_some() {
                    editor_widget(app, &mut child, id, theme::ui_font(13.0), expanded, field.width() - 12.0);
                } else {
                    // Show the active cell's content; clicking starts editing in the bar. A picture
                    // in the cell shows its own placeholder, in the frame's language.
                    let text = match active_picture(app) {
                        Some(alt) if alt.is_empty() => crate::widgets::tr(ui, "Picture in cell").to_string(),
                        Some(alt) => crate::widgets::tr(ui, "Picture: {}").replace("{}", &alt),
                        None => active_input(app),
                    };
                    let color = if read_only { t.text_disabled } else { t.text };
                    // Expanded, the idle text takes the same top-left, wrapped layout the
                    // editing widget uses, in a scroll area over the later rows; collapsed
                    // it stays one truncated row, as before.
                    let resp = if expanded {
                        // The scroll state is keyed by the field, not the cell: without the
                        // offset reset, a long entry scrolled down would show the next
                        // cell's text starting mid-way. A different displayed cell restarts
                        // at its first row; the same cell keeps the user's scroll place.
                        let mut scroll = egui::ScrollArea::vertical()
                            .id_salt("cella.formula_bar_text")
                            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
                            .max_height(field_h - 4.0)
                            // Same 64 px ScrollArea minimum as the editing viewport:
                            // it must not push this viewport past the field's bottom.
                            .min_scrolled_height(field_h - 4.0)
                            .auto_shrink([false, false]);
                        if idle_anchor_changed(child.ctx(), displayed_anchor(app)) {
                            scroll = scroll.vertical_scroll_offset(0.0);
                        }
                        scroll
                            .show(&mut child, move |ui| {
                                ui.add(
                                    egui::Label::new(egui::RichText::new(text).font(theme::ui_font(13.0)).color(color)).wrap().sense(Sense::click()),
                                )
                            })
                            .inner
                    } else {
                        child
                            .add(egui::Label::new(egui::RichText::new(text).font(theme::ui_font(13.0)).color(color)).truncate().sense(Sense::click()))
                    };
                    let click = child.interact(field, id.with("click"), Sense::click());
                    if !read_only && (resp.clicked() || click.clicked()) {
                        app.begin_edit(None, true);
                    }
                }
                ui.allocate_space(vec2(avail, field_h));
                let chevron = if expanded { Icon::ChevronUp } else { Icon::Chevron };
                // The button folds the bar away once it is open, so its tip names what it does.
                let tip = if expanded { "Collapse formula bar" } else { "Expand formula bar" };
                if crate::widgets::icon_button(ui, chevron, t.text_dim, tip, vec2(20.0, 22.0)).clicked() {
                    app.ui.formula_bar_expanded = !app.ui.formula_bar_expanded;
                    // The field's layout kind just flipped (one row, or the wrapped scroll
                    // viewport): push the caret back in so the new layout scrolls to it -
                    // the end of a long entry, where opening the edit left it - instead of
                    // leaving it past the field's edge until the next keypress.
                    if let Some(ed) = app.editor.as_mut() {
                        ed.sync_caret = true;
                    }
                }
            });
        });
}

/// Resolve ownership on every frame; never cache a spill range in presentation state.
pub(crate) fn active_spill_anchor(app: &SheetApp) -> Option<cella_engine::core::CellRef> {
    let d = app.session.active()?;
    let sh = d.wb.active()?;
    let at = sh.merge_at(d.selection.active).map(|m| m.start).unwrap_or(d.selection.active);
    sh.spill_anchor(at)
}

fn active_input(app: &SheetApp) -> String {
    let Some(d) = app.session.active() else { return String::new() };
    let Some(sh) = d.wb.active() else { return String::new() };
    let a = sh.merge_at(d.selection.active).map(|m| m.start).unwrap_or(d.selection.active);
    if let Some(anchor) = sh.spill_anchor(a) {
        if cella_engine::display::formula_hidden(&d.wb, sh, anchor) {
            return String::new();
        }
        return sh
            .cell(anchor)
            .map(|c| crate::formula_locale::display(&c.input_text_at(anchor), app.ui.language.formula_locale(), &d.wb, d.wb.active_sheet))
            .unwrap_or_default();
    }
    if let Some(c) = sh.cell(a) {
        if c.formula.is_some() && d.wb.styles.get(c.style).protection.hidden && sh.is_protected() {
            return String::new();
        }
        return if let Some(f) = &c.formula {
            let shown = crate::formula_locale::display(&c.input_text_at(a), app.ui.language.formula_locale(), &d.wb, d.wb.active_sheet);
            // A legacy array formula shows in braces (`{=A1:A2*2}`), as `Cell::bar_text` does.
            if f.array.is_some() { format!("{{{shown}}}") } else { shown }
        } else {
            cella_engine::display::edit_text(&d.wb, sh, a)
        };
    }
    String::new()
}

/// The alt text of the picture the active cell holds, when the bar shows a placeholder instead of
/// a value. The wording is translated where it is drawn.
fn active_picture(app: &SheetApp) -> Option<String> {
    let d = app.session.active()?;
    let sh = d.wb.active()?;
    let a = sh.merge_at(d.selection.active).map(|m| m.start).unwrap_or(d.selection.active);
    sh.cell_pictures.get(&a).map(|picture| picture.alt.clone())
}

fn name_box(app: &mut SheetApp, ui: &mut egui::Ui, t: &Tokens) {
    let id = egui::Id::unique("cella.name_box");
    let shown = app.name_box_text();
    let mut text = app.name_box.clone().unwrap_or(shown.clone());
    // The width comes from the bar's tier, not from the address: the field's left edge stays put
    // when the selection grows or a long name is typed, and a narrow bar gives the formula more.
    let font = theme::ui_bold(12.5);
    let width = name_box_width(ui.available_width());
    let rect = Rect::from_min_size(ui.cursor().min, vec2(width, 22.0));
    let hot = ui.rect_contains_pointer(rect);
    ui.painter().rect_filled(rect, 4.0, if hot { t.hover } else { t.input_bg });
    let text_w = (width - 24.0).max(40.0);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(rect.min + vec2(6.0, 2.0), vec2(text_w, 18.0))));
    // While a cell or the bar is being edited, the address takes the same accent as the active
    // header and the selection border: the line runs from the name box to the cell.
    child.visuals_mut().override_text_color = Some(if app.editor.is_some() { t.accent } else { t.text });
    let resp = child.add(TextEdit::singleline(&mut text).id(id).frame(egui::Frame::NONE).font(font).desired_width(text_w));
    // A field with no name is a field a screen reader cannot announce (egui's own kittest checks
    // this since 0.37).
    let name = crate::widgets::tr(ui, "Name Box");
    let enabled = ui.is_enabled();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, enabled, name));
    // Focus is a 2 px accent ring, as on the formula field: the two fields say which one owns the
    // keyboard with the same boundary.
    let border = if resp.has_focus() { Stroke::new(2.0, t.accent) } else { Stroke::new(1.0, t.input_border) };
    ui.painter().rect_stroke(rect, 4.0, border, StrokeKind::Inside);
    if resp.gained_focus() {
        app.name_box = Some(shown.clone());
    }
    if resp.changed() {
        app.name_box = Some(text.clone());
    }
    if resp.lost_focus() {
        if ui.input(|i| i.key_pressed(Key::Enter)) {
            // The Enter that commits the Name Box is used up here. Left in the frame's input, the
            // grid (drawn after the formula bar, and focused again now the box let go) would read
            // it as its own Enter and move the active cell one row down from the jump target (#247).
            ui.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Key { key: Key::Enter, .. })));
            let target = text.trim().to_string();
            if !target.is_empty() && target != shown {
                // A new name for the selection, or a place to go.
                let is_ref = cella_engine::core::RangeRef::parse(target.split('!').next_back().unwrap_or("")).is_some();
                let known = app.session.active().is_some_and(|d| d.wb.name(&target, d.wb.active_sheet).is_some() || d.wb.table(&target).is_some());
                let r = if is_ref || known {
                    app.run("edit.goTo", json!({"reference": target}))
                } else {
                    app.run("formulas.defineName", json!({"name": target}))
                };
                if let Err(e) = r {
                    app.message = Some(("Cella".into(), crate::clean_error(&e)));
                }
                app.grid.ensure_visible = true;
            }
        }
        app.name_box = None;
    }
    ui.allocate_space(vec2(width, 24.0));
    // Dropdown of names, as the shared value list: no letter column, the row height every list
    // shares, and a scroll area so a workbook with many names keeps them reachable.
    let names: Vec<String> =
        app.session.active().map(|d| d.wb.names.iter().filter(|n| !n.hidden).map(|n| n.name.clone()).collect()).unwrap_or_default();
    let mb = Rect::from_min_size(pos2(rect.right() - 16.0, rect.top() + 4.0), vec2(14.0, 16.0));
    icons::paint(ui.painter(), mb, Icon::Chevron, t.text_dim);
    let r = ui.interact(mb, id.with("drop"), Sense::click());
    egui::Popup::menu(&r).show(|ui| {
        if names.is_empty() {
            ui.label(egui::RichText::new(crate::widgets::tr(ui, "No names defined")).italics());
            return;
        }
        let row_font = theme::ui_font(13.0);
        let row_w = names.iter().map(|n| ui.painter().layout_no_wrap(n.clone(), row_font.clone(), t.text).size().x).fold(120.0_f32, f32::max) + 24.0;
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.set_min_width(row_w);
        egui::ScrollArea::vertical().max_height(crate::widgets::MENU_ROW_HEIGHT * 9.0).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for n in &names {
                if crate::widgets::list_row(ui, n, None, false, false, row_w).clicked() {
                    let _ = app.run("edit.goTo", json!({"reference": n}));
                    app.grid.ensure_visible = true;
                    ui.close();
                }
            }
        });
    });
}

/// Backspace and Delete take back the AutoComplete proposal (Excel's selected rest), not a typed character.
fn dismiss_completion(i: &mut egui::InputState, completion: &mut Option<String>) {
    if completion.is_some() && (i.consume_key(egui::Modifiers::NONE, Key::Backspace) || i.consume_key(egui::Modifiers::NONE, Key::Delete)) {
        *completion = None;
    }
}

/// Column AutoComplete proposes only after typing: deleting characters (Backspace, Delete) brings no proposal back, as in Excel.
fn entry_shrank(chars_before: usize, text: &str) -> bool {
    text.chars().count() < chars_before
}

/// The text editor used in the cell and in the formula bar (they share `app.editor`).
pub fn editor_widget(app: &mut SheetApp, ui: &mut egui::Ui, id: egui::Id, font: FontId, multiline: bool, width: f32) {
    let Some(mut ed) = app.editor.take() else { return };
    let mine = ed.from_formula_bar == (id == egui::Id::unique("cella.formula_bar"));
    // Keys the editor handles itself (before the TextEdit sees them), only where it has focus.
    let focused = ui.ctx().memory(|m| m.focused());
    let has_focus = focused == Some(id) || (mine && (ed.request_focus || focused.is_none()));
    let mut action: Option<(i64, i64, bool, bool)> = None;
    let mut arrow = false;
    let mut cancel = false;
    // Mixed-direction text in the in-cell editor: egui lays text out without the bidi algorithm,
    // so its glyphs, caret and selection highlight would sit in stored order. The field keeps the
    // buffer, the keyboard and the undo stack; the shaped line, the selection and the caret are
    // drawn here from the same engine the grid paints cells with. Text the shaper cannot reorder
    // (Latin, Cyrillic, CJK, a wrapped or multi-line cell) keeps egui's own editing untouched.
    let sheet_rtl = app.session.active().and_then(|d| d.wb.sheet(ed.sheet)).is_some_and(|s| s.right_to_left);
    let in_cell = id == egui::Id::unique("cella.cell_editor");
    let cell_text_color = if in_cell { Color32::BLACK } else { Tokens::get(ui.ctx()).text };
    let direction = crate::text::base_direction(&ed.text, sheet_rtl);
    let engine = std::sync::Arc::clone(&app.text);
    let shaped_line = (in_cell && !multiline && !ed.text.contains('\n') && crate::text::needs_shaping(&ed.text, direction))
        .then(|| engine.line(ui.ctx(), &font, &ed.text, direction, cell_text_color));
    let caret_map = shaped_line.as_ref().and_then(|line| engine.caret_map(&ed.text, line));
    let visual = shaped_line.as_ref().is_some_and(Line::visual_order_differs) && caret_map.is_some();
    let selection_color = ui.visuals().selection.bg_fill;
    let caret_color = ui.visuals().text_cursor.stroke.color;
    if visual {
        // egui's own highlight and caret would sit at the stored-order positions: hide them.
        ui.visuals_mut().selection.bg_fill = Color32::TRANSPARENT;
        ui.visuals_mut().text_cursor.stroke.color = Color32::TRANSPARENT;
    }
    // An IME composition owns Enter/Esc while it is up (the platform's candidate window takes
    // them): taking Esc would cancel the whole cell instead of the composition. The state is read
    // from this frame's events, so the frame that commits stops guarding in the same pass. An
    // empty preedit in this frame is the tail of a cancellation: the press that caused it
    // (usually Esc, delivered in this same batch) still belongs to the composition, so this
    // frame stays guarded even though the composition is over — the next press is a fresh one.
    // Only the slot that owns this edit syncs the flag: the other slot may draw the same editor
    // state in the same frame, and its pass must not clear what this one guards on. Keys are
    // judged at their position in the batch: a press delivered while composing — or anywhere
    // before the batch's first Commit, whose arrival proves the IME had a composition the
    // application may never have seen a preedit for (commit-only IMEs) — belongs to the IME;
    // a press after the Commit is a fresh one.
    let was_composing = ed.ime;
    let (ime, cancelled, guarded_idx) = if mine {
        ui.input(|i| {
            let first_commit = i.events.iter().position(|e| matches!(e, egui::Event::Ime(egui::ImeEvent::Commit(_))));
            let mut state: Option<bool> = None;
            let mut composing = was_composing;
            let mut cancelled = false;
            let mut guarded_idx: Vec<usize> = Vec::new();
            for (idx, event) in i.events.iter().enumerate() {
                let before_first_commit = first_commit.is_some_and(|c| idx < c);
                match event {
                    egui::Event::Ime(egui::ImeEvent::Preedit { text, .. }) => {
                        cancelled = text.is_empty() && composing;
                        composing = !text.is_empty();
                        state = Some(composing);
                    }
                    egui::Event::Ime(egui::ImeEvent::Commit(_)) => {
                        composing = false;
                        cancelled = false;
                        state = Some(false);
                    }
                    egui::Event::Key { key, pressed: true, .. }
                        if matches!(key, Key::Enter | Key::Tab | Key::Escape) && (composing || before_first_commit) =>
                    {
                        guarded_idx.push(idx);
                    }
                    _ => {}
                }
            }
            (state, cancelled, guarded_idx)
        })
    } else {
        (None, false, Vec::new())
    };
    if let Some(composing) = ime {
        ed.ime = composing;
    }
    let composing_now = ed.ime || cancelled;
    // Remove exactly the guarded presses (by position, so a real Enter/Tab after the Commit
    // in the same batch survives): left in place, the text widget would act on them itself
    // (Enter ends its IME state, and the Commit the IME sends next lands nowhere). A message
    // box over the editor keeps its Enter/Esc — it is drawn later and reads them from the
    // stream, so while one is up nothing is removed.
    if !guarded_idx.is_empty() && has_focus && mine && app.message.is_none() {
        ui.input_mut(|i| {
            // guarded_idx is ascending (pushed in event order): walk it with a cursor.
            let mut n = 0;
            let mut g = 0;
            i.events.retain(|_| {
                let drop = guarded_idx.get(g) == Some(&n);
                if drop {
                    g += 1;
                }
                n += 1;
                !drop
            });
        });
    }
    // A message box over the editor (a data validation alert, a formula error) gets Enter and Esc;
    // the editor used to take them, so the first Esc cancelled the edit behind the message.
    if mine && ed.fresh {
        // New edit session: drop the previous sessions' undo steps before the widget
        // processes any key this frame. Both slots are cleared now, not only the one
        // shown first: switching between the cell and formula-bar slots mid-edit must
        // not resurrect the previous session's steps from the other slot, while
        // `fresh` is consumed here so this session's own undo history is kept.
        for slot_id in [egui::Id::unique("cella.cell_editor"), egui::Id::unique("cella.formula_bar")] {
            if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), slot_id) {
                state.clear_undoer();
                state.store(ui.ctx(), slot_id);
            }
        }
        ed.fresh = false;
    }
    if has_focus && mine && app.message.is_none() && !composing_now {
        let (enter, tab, esc, alt_enter, cmd_enter, ctrl_shift_enter, shift) = ui.input_mut(|i| {
            let m = i.modifiers;
            let alt_enter =
                i.consume_key(egui::Modifiers::ALT, Key::Enter) || i.consume_key(egui::Modifiers::CTRL | egui::Modifiers::ALT, Key::Enter);
            let ctrl_shift_enter = i.consume_key(egui::Modifiers::CTRL | egui::Modifiers::SHIFT, Key::Enter);
            let cmd_enter = i.consume_key(egui::Modifiers::COMMAND, Key::Enter);
            let enter = i.consume_key(egui::Modifiers::NONE, Key::Enter) || i.consume_key(egui::Modifiers::SHIFT, Key::Enter);
            let tab = i.consume_key(egui::Modifiers::NONE, Key::Tab) || i.consume_key(egui::Modifiers::SHIFT, Key::Tab);
            let esc = i.consume_key(egui::Modifiers::NONE, Key::Escape);
            dismiss_completion(i, &mut ed.completion);
            (enter, tab, esc, alt_enter, cmd_enter, ctrl_shift_enter, m.shift)
        });
        if alt_enter {
            let b = ed.text.char_indices().nth(ed.caret).map(|(i, _)| i).unwrap_or(ed.text.len());
            ed.text.insert(b, '\n');
            ed.caret += 1;
            ed.caret_to_end = false;
            ed.sync_caret = true;
        }
        if !ed.autocomplete.is_empty() && tab {
            ed.accept_autocomplete();
        } else if enter {
            action = Some((if shift { -1 } else { 1 }, 0, false, false));
        } else if tab {
            action = Some((0, if shift { -1 } else { 1 }, false, false));
        }
        if cmd_enter {
            action = Some((0, 0, false, true));
        }
        if ctrl_shift_enter {
            action = Some((0, 0, true, false));
        }
        if esc {
            if !ed.autocomplete.is_empty() {
                ed.autocomplete.clear();
            } else if ed.completion.is_some() {
                ed.completion = None;
            } else {
                cancel = true;
            }
        }
        // Arrow keys: autocomplete navigation, point mode, or (Enter mode) commit and move.
        let arrows = ui.input(|i| {
            (
                i.key_pressed(Key::ArrowUp),
                i.key_pressed(Key::ArrowDown),
                i.key_pressed(Key::ArrowLeft),
                i.key_pressed(Key::ArrowRight),
                i.modifiers.shift,
            )
        });
        let (up, down, left, right, ashift) = arrows;
        if (up || down) && !ed.autocomplete.is_empty() {
            ui.input_mut(|i| {
                i.consume_key(egui::Modifiers::NONE, Key::ArrowUp);
                i.consume_key(egui::Modifiers::NONE, Key::ArrowDown);
            });
            let n = ed.autocomplete.len();
            ed.ac_index = if down { (ed.ac_index + 1) % n } else { (ed.ac_index + n - 1) % n };
        } else if ed.enter_mode && (up || down || left || right) && !ed.from_formula_bar {
            let (dr, dc) = if up {
                (-1, 0)
            } else if down {
                (1, 0)
            } else if left {
                (0, -1)
            } else {
                (0, 1)
            };
            // Left/Right follow the screen on a right-to-left sheet.
            let rtl = app.session.active().and_then(|d| d.wb.active()).is_some_and(|s| s.right_to_left);
            let dc = if rtl { -dc } else { dc };
            if ed.can_point() {
                ui.input_mut(|i| {
                    for k in [Key::ArrowUp, Key::ArrowDown, Key::ArrowLeft, Key::ArrowRight] {
                        i.consume_key(egui::Modifiers::NONE, k);
                        i.consume_key(egui::Modifiers::SHIFT, k);
                    }
                });
                crate::grid::point_move(app, &mut ed, dr, dc, ashift);
            } else {
                action = Some((dr, dc, false, false));
                arrow = true;
            }
        }
        // F4 cycles $ anchors of the reference before the caret.
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::F4)) {
            cycle_anchor(&mut ed);
        }
        // Left/Right in mixed-direction text: the caret moves through the *visual* clusters, so it
        // follows what the reader sees instead of the stored byte order. Shift extends from where
        // the selection started. Only the caret moves; the buffer and the insertion point stay
        // logical (typing still inserts at character `ed.caret`).
        if visual && !ed.enter_mode {
            let (left, right, shift) = ui.input_mut(|i| {
                let shift = i.modifiers.shift;
                let left = i.consume_key(egui::Modifiers::NONE, Key::ArrowLeft) || i.consume_key(egui::Modifiers::SHIFT, Key::ArrowLeft);
                let right = i.consume_key(egui::Modifiers::NONE, Key::ArrowRight) || i.consume_key(egui::Modifiers::SHIFT, Key::ArrowRight);
                (left, right, shift)
            });
            if (left || right)
                && let Some(map) = &caret_map
            {
                let from = ed.caret;
                let focus = map.step(from, right);
                if focus != from || shift {
                    // Shift keeps the anchor where the selection started; a plain move collapses it.
                    ed.caret_anchor = if shift { Some(ed.caret_anchor.unwrap_or(from)) } else { None };
                    ed.caret = focus;
                    ed.caret_to_end = false;
                    ed.sync_caret = true;
                }
            }
        }
        // Ctrl+Shift+A (Control+Shift+A on a Mac) inserts the argument names. Consumed anywhere,
        // as in Excel, so it never falls through to the text's select-all.
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::CTRL | egui::Modifiers::SHIFT, Key::A)) {
            let (text, caret) = (ed.text.clone(), ed.caret);
            if ed.insert_argument_names(app.ui.language)
                && let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), id)
            {
                // The text edit records an undo point only once typing pauses: mark the text
                // before the shortcut so one Undo takes back just the inserted names.
                let mut undoer = state.undoer();
                let cursor = state.cursor.char_range().unwrap_or(egui::text::CCursorRange::one(egui::text::CCursor::new(caret)));
                undoer.add_undo(&(cursor, text));
                state.set_undoer(undoer);
                state.store(ui.ctx(), id);
            }
        }
    }
    // The text widget.
    let refs = formula_refs(&ed.text);
    let text_color = Tokens::get(ui.ctx()).text;
    let in_cell = id == egui::Id::unique("cella.cell_editor");
    let cell_text_color = if in_cell { Color32::BLACK } else { text_color };
    let font2 = font.clone();
    let glyph_color = if visual { Color32::TRANSPARENT } else { cell_text_color };
    let mut layouter = move |ui: &egui::Ui, buf: &dyn egui::TextBuffer, wrap_width: f32| {
        let s = buf.as_str();
        let mut job = egui::text::LayoutJob::default();
        let mut pos = 0usize;
        let mut spans: Vec<(usize, usize, usize)> = refs.iter().filter(|r| r.1 <= s.len()).map(|r| (r.0, r.1, r.4)).collect();
        spans.sort();
        for (a, b, idx) in spans {
            if a < pos || !s.is_char_boundary(a) || !s.is_char_boundary(b) {
                continue;
            }
            job.append(s.get(pos..a).unwrap_or(""), 0.0, egui::text::TextFormat::simple(font2.clone(), glyph_color));
            job.append(s.get(a..b).unwrap_or(""), 0.0, egui::text::TextFormat::simple(font2.clone(), REF_COLORS[idx]));
            pos = b;
        }
        job.append(s.get(pos..).unwrap_or(""), 0.0, egui::text::TextFormat::simple(font2.clone(), glyph_color));
        job.wrap.max_width = if multiline { wrap_width } else { f32::INFINITY };
        ui.fonts_mut(|f| f.layout_job(job))
    };
    let chars_before = ed.text.chars().count();
    // The expanded formula field is a fixed-height viewport, so in that slot only the
    // multiline widget sits in a scroll area over its later rows (the cell editor keeps
    // growing with its lines), reserving just the rows that fit. Both scroll areas keep
    // their scrollbar gutter always, so the idle and editing layouts wrap at the same
    // width and no first-frame rewrap can push the caret back out of the viewport. A caret
    // the edit state pushes in (opening the edit, F4, accepting a
    // completion) is scrolled into that viewport explicitly: the widget scrolls only for
    // changes it sees itself, and the first frame's pushed caret is one it has not seen.
    let scrollable = id == egui::Id::unique("cella.formula_bar") && multiline;
    let line_height = ui.fonts_mut(|f| f.row_height(&font)) + ui.spacing().extra_text_line_spacing;
    let rows = if in_cell {
        1
    } else if scrollable {
        expanded_editor_rows(ui.available_height(), line_height)
    } else {
        4
    };
    let sync_caret_at = (mine && (ed.request_focus || ed.sync_caret)).then_some(ed.caret);
    let edit =
        if multiline || ed.text.contains('\n') { TextEdit::multiline(&mut ed.text).desired_rows(rows) } else { TextEdit::singleline(&mut ed.text) };
    let alloc_bottom = ui.min_rect().bottom();
    let view_height = ui.available_height().max(1.0);
    // Not a `move` closure: `edit` lends `layouter` for its own lifetime, so the layouter
    // must stay in this scope (outliving the widget) instead of being moved into the
    // closure, whose captured copy would be dropped while the widget still borrows it.
    let run = |ui: &mut egui::Ui| {
        edit.id(id)
            .frame(egui::Frame::NONE)
            .font(font)
            .desired_width(width)
            .layouter(&mut layouter)
            .lock_focus(true)
            .event_filter(egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true })
            .show(ui)
    };
    let mut output = if scrollable {
        egui::ScrollArea::vertical()
            .id_salt("cella.formula_bar_editor")
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
            .max_height(view_height)
            // egui's ScrollArea defaults to a 64 px minimum scrolled size: with a
            // 60 px field that forced the viewport 4 px past the field's inner
            // bottom, so the scrolled-to caret row ended below the border.
            .min_scrolled_height(view_height)
            .auto_shrink([false, false])
            .show(ui, move |ui| {
                let out = run(ui);
                if let Some(at) = sync_caret_at {
                    // Scroll to the caret's whole row, not only its ascent/descent rect:
                    // the row's full line box extends a little below that rect, and
                    // aligning the smaller rect to the viewport bottom clips the last
                    // line's bottom inside the field. The row comes from the layout
                    // cursor: `pos_from_cursor`'s y is row-local, so searching the rows
                    // by it would always find the first row and never scroll at all.
                    let caret = egui::text::CCursor::new(at);
                    let layout = out.galley.layout_from_cursor(caret);
                    let target = out.galley.rows.get(layout.row).map_or_else(|| out.galley.pos_from_cursor(caret), |r| r.rect());
                    ui.scroll_to_rect(target.translate(out.galley_pos.to_vec2() - vec2(out.galley.rect.left(), 0.0)), None);
                }
                out
            })
            .inner
    } else {
        run(ui)
    };
    if mine && has_focus && app.x11_ime_spot {
        // The candidate window must open below the edit area, never over it: X11 takes
        // only the IME cursor rect's minimum as the spot location, so move that minimum
        // below the deepest painted edge — the editor allocation, this widget, and (in
        // the cell) the cell itself, since the text widget alone is only as tall as its
        // text while the painted frame and tall cells reach further. The +2 covers the
        // shrink both callers apply to the child scope, reaching the painted frame.
        // X and height are kept for rect-aware platforms.
        let cell_bottom = if in_cell {
            app.grid.geo.as_ref().and_then(|geo| {
                let d = app.session.active()?;
                let sh = d.wb.sheet(ed.sheet)?;
                Some(geo.screen_cell_rect(sh, ed.cell).bottom())
            })
        } else {
            None
        };
        let bottom = alloc_bottom.max(output.response.rect.bottom()).max(cell_bottom.unwrap_or(0.0)) + 2.0;
        ui.ctx().output_mut(|o| {
            if let Some(ime) = &mut o.ime {
                let min = ime.cursor_rect.min;
                ime.cursor_rect = Rect::from_min_size(pos2(min.x, bottom), vec2(ime.cursor_rect.width(), ime.cursor_rect.height()));
            }
        });
    }
    let resp = output.response.clone();
    let synced = mine && (ed.request_focus || ed.sync_caret);
    let mut range = output.cursor_range.unwrap_or_else(|| egui::text::CCursorRange::one(egui::text::CCursor::new(ed.caret)));
    let mut store_cursor = false;
    if synced {
        // While a composition that opened the edit is still running, do not take focus yet:
        // gaining it interrupts (cancels) the composition in egui. The grid routes the
        // preedit/commit into the text until the commit, then this request goes through.
        if ed.request_focus && !ed.opened_by_ime {
            // Never steal egui focus from a competing owner (dialog, message box, menus)
            // or from a user-focused field: the request stays pending and is honoured
            // once the competitor clears or focus returns to the grid/editor itself.
            // Find and Replace is modeless: an edit begun on the sheet while it is open (F2 or
            // typing, which the grid keyboard allows only when the grid holds focus) must get
            // real focus here, or it hangs unfocused — typing lost, Enter still committing the
            // truncated text. The focused-check below still protects a focused Find field: this
            // request only lands while focus is nowhere, on this editor, or on the grid.
            let competing = (app.dialog.is_some() && !crate::grid::find_dialog_open(app))
                || app.message.is_some()
                || app.grid.filter_menu.is_some()
                || app.grid.fill_menu.is_some()
                || app.grid.context_menu.is_some()
                || app.grid.header_menu.is_some()
                || matches!(app.grid.drag, crate::grid::Drag::Fill { menu: true, .. });
            let focused = ui.ctx().memory(|m| m.focused());
            if !competing && focused.is_none_or(|f| f == id || Some(f) == app.grid.grid_resp_id) {
                resp.request_focus();
                ed.request_focus = false;
            }
        }
        ed.sync_caret = false;
        range = egui::text::CCursorRange::one(egui::text::CCursor::new(ed.caret));
        if let Some(anchor) = ed.caret_anchor.filter(|a| *a != ed.caret) {
            range.secondary = egui::text::CCursor::new(anchor);
        }
        output.state.cursor.set_char_range(Some(range));
        store_cursor = true;
    } else if resp.clicked() || resp.gained_focus() {
        // Clicking into the other editor moves editing there.
        ed.from_formula_bar = id == egui::Id::unique("cella.formula_bar");
        ed.enter_mode = false;
        app.session.mode = cella_engine::Mode::Edit;
    }
    if !synced && let Some(r) = output.cursor_range {
        ed.caret = r.primary.index.into();
        ed.caret_anchor = (r.primary != r.secondary).then(|| r.secondary.index.into());
    }
    // A click or a drag into mixed-direction text selects the cluster under the pointer: the
    // stored-order glyph x egui would pick is not the one on screen.
    if visual
        && let Some(map) = &caret_map
        && (resp.clicked() || resp.dragged())
        && let Some(p) = resp.interact_pointer_pos()
    {
        let focus = map.index_at_x(p.x - output.galley_pos.x);
        let anchor = if resp.dragged() { ed.caret_anchor.unwrap_or(focus) } else { focus };
        ed.caret = focus;
        ed.caret_anchor = (anchor != focus).then_some(anchor);
        range = egui::text::CCursorRange::one(egui::text::CCursor::new(focus));
        if let Some(anchor) = ed.caret_anchor {
            range.secondary = egui::text::CCursor::new(anchor);
        }
        output.state.cursor.set_char_range(Some(range));
        store_cursor = true;
    }
    if store_cursor {
        output.state.store(ui.ctx(), id);
    }
    if resp.changed() {
        ed.caret_anchor = None;
        ed.completion = None;
        if app.ui.autocomplete
            && !ed.is_formula()
            && !entry_shrank(chars_before, &ed.text)
            && ed.caret == ed.text.chars().count()
            && let Some(sh) = app.session.active().and_then(|d| d.wb.sheet(ed.sheet))
        {
            ed.completion = crate::editor::column_completion(sh, ed.cell, &ed.text);
        }
        ed.point = None;
        ed.point_anchor = None;
        // Typing ends the pointing: the next arrow starts again from the edited cell, as in Excel.
        ed.point_cell = None;
        let names: Vec<String> = function_names()
            .iter()
            .map(|name| {
                app.session.active().map(|d| crate::formula_locale::completion_name(name, ed.locale, &d.wb, ed.sheet)).unwrap_or(name).to_string()
            })
            .collect();
        ed.update_autocomplete(&names);
        app.session.mode = if ed.can_point() {
            cella_engine::Mode::Point
        } else if ed.enter_mode {
            cella_engine::Mode::Enter
        } else {
            cella_engine::Mode::Edit
        };
    }
    // The shaped line, its selection islands and its caret. egui's own glyphs are transparent and
    // its highlight and caret hidden (see above), so this is the whole picture of the text.
    if visual && let (Some(line), Some(map)) = (&shaped_line, &caret_map) {
        let focus: usize = range.primary.index.into();
        let anchor: usize = range.secondary.index.into();
        let (lo, hi) = (focus.min(anchor), focus.max(anchor));
        let painter = ui.painter().with_clip_rect(resp.rect);
        let top = output.galley_pos.y;
        let bottom = top + output.galley.rect.height();
        for (x0, x1) in map.selection_spans(lo, hi) {
            let r = egui::Rect::from_min_max(pos2(output.galley_pos.x + x0, top), pos2(output.galley_pos.x + x1, bottom));
            painter.rect_filled(r, 0.0, selection_color);
        }
        line.paint(&painter, output.galley_pos, cell_text_color);
        let x = output.galley_pos.x + map.caret_x(focus);
        painter.line_segment([pos2(x, top), pos2(x, bottom)], Stroke::new(1.0, caret_color));
    }
    // Column AutoComplete: the rest of the suggested entry, shown selected after the caret.
    if let Some(full) = &ed.completion
        && let Some(rest) = crate::editor::completion_rest(full, &ed.text)
    {
        let pos = resp.rect.left_top() + egui::vec2(output.galley.rect.width(), 0.0);
        let g = ui.painter().layout_no_wrap(
            rest.to_string(),
            output.galley.job.sections.first().map(|s| s.format.font_id.clone()).unwrap_or_default(),
            Color32::WHITE,
        );
        let r = egui::Rect::from_min_size(pos, g.size());
        ui.painter().rect_filled(r, 0.0, Color32::from_rgb(0x2E, 0x6F, 0xD8));
        ui.painter().galley(pos, g, Color32::WHITE);
    }
    // Autocomplete list and argument hint under the editor.
    if mine && ui.is_rect_visible(resp.rect) && (!ed.autocomplete.is_empty() || ed.current_function().is_some()) {
        let below = resp.rect.left_bottom() + vec2(0.0, 4.0);
        let language = app.ui.language;
        // Areas have their own clip rect: keep cell helpers inside the worksheet.
        let bounds = if ed.from_formula_bar { ui.ctx().content_rect() } else { ui.clip_rect() };
        egui::Area::new(id.with("ac")).fixed_pos(below).constrain_to(bounds).order(egui::Order::Tooltip).show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).inner_margin(4.0).show(ui, |ui| {
                if !ed.autocomplete.is_empty() {
                    let mut pick = None;
                    for (i, n) in ed.autocomplete.iter().enumerate() {
                        let sel = i == ed.ac_index;
                        let r = ui.add(
                            egui::Button::selectable(sel, egui::RichText::new(format!("ƒ  {n}")).font(theme::ui_font(12.5)))
                                .min_size(vec2(220.0, 20.0)),
                        );
                        if r.clicked() {
                            pick = Some(i);
                        }
                        if sel && let Some(desc) = crate::formula_locale::description(n, ed.locale, language) {
                            r.on_hover_text(desc);
                        }
                    }
                    if let Some(desc) = ed.autocomplete.get(ed.ac_index).and_then(|n| crate::formula_locale::description(n, ed.locale, language)) {
                        ui.separator();
                        ui.add(egui::Label::new(egui::RichText::new(desc).small()).wrap());
                    }
                    if let Some(i) = pick {
                        ed.ac_index = i;
                        ed.accept_autocomplete();
                        ed.request_focus = true;
                    }
                } else if let Some((name, arg)) = ed.current_function()
                    && let Some(sig) = crate::formula_locale::signature(&name, ed.locale, language)
                {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        let (head, rest) = sig.split_once('(').unwrap_or((&sig, ""));
                        ui.label(egui::RichText::new(format!("{head}(")).font(theme::ui_font(12.0)));
                        let inner = rest.trim_end_matches(')');
                        let parts: Vec<&str> = inner.split(&format!("{} ", ed.locale.list_separator())).collect();
                        for (i, part) in parts.iter().enumerate() {
                            let is_cur = i == arg.min(parts.len().saturating_sub(1)) || (part.contains("...") && arg >= i);
                            let txt = egui::RichText::new(*part).font(if is_cur { theme::ui_bold(12.0) } else { theme::ui_font(12.0) });
                            ui.label(txt);
                            if i + 1 < parts.len() {
                                ui.label(egui::RichText::new(format!("{} ", ed.locale.list_separator())).font(theme::ui_font(12.0)));
                            }
                        }
                        ui.label(egui::RichText::new(")").font(theme::ui_font(12.0)));
                    });
                    // The description too, so values an argument takes (DATEDIF's units, #363) show
                    // while it's typed; wrapped to the hint's width.
                    if let Some(desc) = crate::formula_locale::description(&name, ed.locale, language) {
                        ui.set_max_width(ui.min_rect().width().max(220.0));
                        ui.separator();
                        ui.add(egui::Label::new(egui::RichText::new(desc).small()).wrap());
                    }
                }
            });
        });
    }
    app.editor = Some(ed);
    if cancel || action.is_some() {
        // The editor is about to disappear: hand focus back instead of letting egui's
        // fallback land it on the next focusable widget (the grid's scrollbar), which
        // would leave the grid keyboard dead until the next click.
        ui.ctx().memory_mut(|m| m.surrender_focus(id));
    }
    if cancel {
        app.cancel_edit();
    } else if let Some((dr, dc, array, fill)) = action {
        if arrow {
            app.commit_edit_arrow(dr, dc);
        } else {
            app.commit_edit(dr, dc, array, fill);
        }
    }
    if crate::grid::find_dialog_open(app)
        && app.editor.is_none()
        && let Some(grid_id) = app.grid.grid_resp_id
    {
        // The edit ended while modeless Find stays open: the surrender above left focus
        // nowhere, and the grid's own nowhere-focus reclaim stays suppressed behind Find, so
        // hand the keyboard straight back to the grid. A commit that failed (the edit is
        // restored, `app.editor` is some again) skips this and keeps its own retry path.
        ui.ctx().memory_mut(|m| m.request_focus(grid_id));
    }
}

fn cycle_anchor(ed: &mut crate::editor::EditState) {
    let caret_b = ed.text.char_indices().nth(ed.caret).map(|(i, _)| i).unwrap_or(ed.text.len());
    for (a, b, ..) in formula_refs(&ed.text) {
        if a <= caret_b && caret_b <= b {
            let Some(r) = ed.text.get(a..b) else { return };
            let cycled: String = r
                .split(':')
                .map(|part| {
                    let p = part.split('!').next_back().unwrap_or(part);
                    let prefix = &part[..part.len() - p.len()];
                    let bare = p.replace('$', "");
                    let letters: String = bare.chars().take_while(|c| c.is_ascii_alphabetic()).collect();
                    let digits = &bare[letters.len()..];
                    let state = (p.starts_with('$'), p[letters.len().min(p.len())..].contains('$') || p.trim_start_matches('$').contains('$'));
                    let next = match state {
                        (false, false) => format!("${letters}${digits}"),
                        (true, true) => format!("{letters}${digits}"),
                        (false, true) => format!("${letters}{digits}"),
                        (true, false) => format!("{letters}{digits}"),
                    };
                    format!("{prefix}{next}")
                })
                .collect::<Vec<_>>()
                .join(":");
            let (Some(x), Some(y)) = (ed.text.get(..a), ed.text.get(b..)) else { return };
            ed.text = format!("{x}{cycled}{y}");
            ed.caret = ed.text.get(..a + cycled.len()).map(|s| s.chars().count()).unwrap_or(ed.caret);
            ed.caret_to_end = false;
            ed.request_focus = true;
            ed.sync_caret = true;
            return;
        }
    }
}

fn function_names() -> Vec<String> {
    static NAMES: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    NAMES.get_or_init(|| cella_engine::cmd::formulas::function_list().iter().filter_map(|f| f["name"].as_str().map(str::to_string)).collect()).clone()
}

fn function_info(name: &str) -> Option<serde_json::Value> {
    static LIST: std::sync::OnceLock<Vec<serde_json::Value>> = std::sync::OnceLock::new();
    LIST.get_or_init(cella_engine::cmd::formulas::function_list)
        .iter()
        .find(|f| f["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(name)))
        .cloned()
}

pub fn function_signature(name: &str) -> Option<String> {
    function_info(name).and_then(|f| f["signature"].as_str().map(str::to_string))
}

pub fn function_description(name: &str) -> Option<String> {
    function_info(name).and_then(|f| f["description"].as_str().map(str::to_string))
}

#[cfg(test)]
mod spill_tests {
    use super::*;
    use cella_engine::Session;

    fn app() -> SheetApp {
        let mut s = Session::new();
        s.new_workbook();
        SheetApp::new(s, Default::default())
    }

    fn set(app: &mut SheetApp, cell: &str, input: &str) {
        app.run("cell.set", json!({"cell": cell, "input": input})).unwrap();
    }

    fn select(app: &mut SheetApp, cell: &str) {
        app.cancel_edit();
        app.run("selection.set", json!({"cell": cell})).unwrap();
    }

    fn check(app: &mut SheetApp, cell: &str, text: &str, read_only: bool) {
        select(app, cell);
        assert_eq!(active_input(app), text);
        assert_eq!(active_spill_anchor(app).is_some(), read_only);
        app.begin_edit(None, true);
        assert_eq!(app.editor.is_none(), read_only);
        app.cancel_edit();
        if read_only {
            app.begin_edit(Some("=SUM(1,2)".into()), true);
            assert!(app.editor.is_none());
        }
    }

    #[test]
    fn selection_restores_editing_and_keeps_spill_formulas_only_at_anchor() {
        let mut app = app();
        set(&mut app, "A1", "=SEQUENCE(5,1,10,10)");
        set(&mut app, "D1", "=SUM(1,2)");
        set(&mut app, "D2", "hello");
        for cell in ["A2", "A3", "A4", "A5"] {
            check(&mut app, cell, "=SEQUENCE(5,1,10,10)", true);
        }
        check(&mut app, "A1", "=SEQUENCE(5,1,10,10)", false);
        check(&mut app, "D1", "=SUM(1,2)", false);
        check(&mut app, "D2", "hello", false);
        check(&mut app, "E1", "", false);
        let sh = app.session.active().unwrap().wb.active().unwrap();
        assert!(sh.cell(cella_engine::core::CellRef::parse("A2").unwrap()).and_then(|c| c.formula).is_none());
        // Intentional grid replacement retains the existing entry behavior.
        select(&mut app, "A2");
        app.begin_edit(Some("replacement".into()), false);
        assert!(app.editor.is_some());
    }

    #[test]
    fn spill_ownership_follows_recalculation_and_obstructions() {
        let mut app = app();
        set(&mut app, "D1", "2");
        set(&mut app, "A1", "=SEQUENCE(D1,2)");
        check(&mut app, "B2", "=SEQUENCE(D1,2)", true);
        set(&mut app, "D1", "4");
        check(&mut app, "B4", "=SEQUENCE(D1,2)", true);
        set(&mut app, "D1", "1");
        check(&mut app, "B4", "", false);
        check(&mut app, "B1", "=SEQUENCE(D1,2)", true);
        set(&mut app, "A1", "");
        check(&mut app, "B1", "", false);
        set(&mut app, "B2", "blocked");
        set(&mut app, "A1", "=SEQUENCE(3,2)");
        check(&mut app, "A2", "", false);
        check(&mut app, "B2", "blocked", false);
        set(&mut app, "B2", "");
        check(&mut app, "B2", "=SEQUENCE(3,2)", true);
    }

    #[test]
    fn formatted_children_and_other_dynamic_array_functions() {
        let mut app = app();
        app.run("home.bold", json!({"range": "A2"})).unwrap();
        set(&mut app, "D1", "3");
        set(&mut app, "D2", "1");
        set(&mut app, "D3", "3");
        for formula in ["=SORT(D1:D3)", "=UNIQUE(D1:D3)", "=FILTER(D1:D3,D1:D3>0)"] {
            set(&mut app, "A1", formula);
            check(&mut app, "A2", formula, true);
        }
        app.run("home.insertSheet", json!({"name": "Other"})).unwrap();
        set(&mut app, "A1", "=SORT(Sheet1!D1:D3)");
        check(&mut app, "A2", "=SORT(Sheet1!D1:D3)", true);
        app.run("sheet.activate", json!({"sheet": "Sheet1"})).unwrap();
        check(&mut app, "A2", "=FILTER(D1:D3,D1:D3>0)", true);
    }
    #[test]
    fn formula_bar_click_and_theme_presentation() {
        use egui_kittest::kittest::Queryable as _;
        for dark in [false, true] {
            let mut app = app();
            set(&mut app, "A1", "=SEQUENCE(3)");
            select(&mut app, "A2");
            let mut fonts_ready = false;
            let mut h = egui_kittest::Harness::builder().with_size(vec2(900.0, 100.0)).build_ui_state(
                move |ui, app: &mut SheetApp| {
                    if !fonts_ready {
                        ui.ctx().set_fonts(theme::font_definitions());
                        fonts_ready = true;
                        return;
                    }
                    ui.ctx().set_visuals(if dark { egui::Visuals::dark() } else { egui::Visuals::light() });
                    show(app, ui);
                },
                app,
            );
            h.run_steps(3);
            let disabled = Tokens::get(&h.ctx).text_disabled;
            assert!(h.output().shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t)
                if t.galley.job.text == "=SEQUENCE(3)" && t.galley.job.sections.iter().all(|section| section.format.color == disabled))));
            h.get_by_label("=SEQUENCE(3)").click();
            h.run_steps(3);
            assert!(h.state().editor.is_none());
            select(h.state_mut(), "A1");
            h.run_steps(3);
            h.get_by_label("=SEQUENCE(3)").click();
            h.run_steps(3);
            assert!(h.state().editor.as_ref().is_some_and(|e| e.from_formula_bar));
        }
    }

    /// The Name Box takes one of three widths of the bar, never the address's: selecting a range
    /// or typing a long name cannot move the formula field's left edge.
    #[test]
    fn a_narrow_bar_measures_the_name_box_before_the_formula() {
        assert_eq!(name_box_width(1440.0), 118.0, "a wide window keeps the old 118 px");
        assert_eq!(name_box_width(1000.0), 100.0, "a 1000 px bar gives the formula 18 px back");
        assert_eq!(name_box_width(640.0), 88.0, "the narrow tier leaves the formula the rest");
        assert_eq!(name_box_width(760.0), 100.0, "the tier boundary is stable");
        assert_eq!(name_box_width(759.0), 88.0, "one point below it is the narrow tier");
    }

    /// A frame of the formula bar with one value in A1, ready to click.
    fn bar_with_hello() -> (egui_kittest::Harness<'static, SheetApp>, egui::Color32) {
        let mut app = app();
        set(&mut app, "A1", "hello");
        select(&mut app, "A1");
        let mut fonts_ready = false;
        let mut h = egui_kittest::Harness::builder().with_size(vec2(760.0, 100.0)).build_ui_state(
            move |ui, app: &mut SheetApp| {
                if !fonts_ready {
                    ui.ctx().set_fonts(theme::font_definitions());
                    fonts_ready = true;
                    return;
                }
                show(app, ui);
            },
            app,
        );
        h.run_steps(3);
        let accent = Tokens::get(&h.ctx).accent;
        (h, accent)
    }

    fn accent_ring(h: &egui_kittest::Harness<'static, SheetApp>, accent: egui::Color32) -> bool {
        h.output().shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Rect(r) if r.stroke.width == 2.0 && r.stroke.color == accent))
    }

    /// The bar's field has a boundary only when the bar owns the edit, and the address beside it
    /// takes the location ink while the edit is open: the same accent as the header and selection.
    #[test]
    fn the_edited_bar_rings_its_field_and_marks_the_address() {
        use egui_kittest::kittest::Queryable as _;
        let (mut h, accent) = bar_with_hello();
        assert!(!accent_ring(&h, accent), "an idle bar draws no 2 px ring");
        h.get_by_label("hello").click();
        h.run_steps(3);
        assert!(h.state().editor.as_ref().is_some_and(|e| e.from_formula_bar), "the click edits in the bar");
        assert!(accent_ring(&h, accent), "the field that owns the edit is ringed");
        let address = h.output().shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(text) if text.galley.job.text == "A1" => text.galley.job.sections.first().map(|section| section.format.color),
            _ => None,
        });
        assert_eq!(address, Some(accent), "the address takes the location ink while editing");
    }

    /// Cancel and Enter are states, not always-live icons: at rest a press changes nothing; while
    /// editing, Cancel drops the draft and Enter commits it. The cell never sees the cancelled text.
    #[test]
    fn cancel_and_enter_are_live_only_while_the_bar_is_editing() {
        use egui_kittest::kittest::Queryable as _;
        let (mut h, _) = bar_with_hello();
        h.get_by_label("Cancel edit").click();
        h.run_steps(3);
        assert!(h.state().editor.is_none(), "a disabled Cancel starts no edit");
        h.get_by_label("hello").click();
        h.run_steps(3);
        h.state_mut().editor.as_mut().expect("the bar owns an edit").text = "changed".into();
        h.get_by_label("Cancel edit").click();
        h.run_steps(3);
        assert!(h.state().editor.is_none(), "Cancel closes the edit");
        assert_eq!(cell_text(h.state(), "A1"), "hello", "the cancelled draft never reaches the cell");
        h.get_by_label("hello").click();
        h.run_steps(3);
        h.state_mut().editor.as_mut().expect("the bar owns an edit").text = "world".into();
        h.get_by_label("Enter").click();
        h.run_steps(3);
        assert_eq!(cell_text(h.state(), "A1"), "world", "Enter commits the draft");
    }

    /// Regression (repair-1226/04): expanded, a long entry must lay out from the field's
    /// top-left corner, wrapped at the field width, in the idle and the editing states alike,
    /// with the caret end scrolled into view while editing; collapsed it stays one row. The
    /// idle branch used to truncate to a single centred line, and the editing widget grew
    /// past the field with no way to reach its later rows. Switching the displayed cell
    /// also restarts the idle scroll at its first row (audit defect 2), while staying on
    /// the same cell keeps the user's scroll place.
    #[test]
    fn expanded_formula_bar_wraps_long_text_from_the_top_left_and_scrolls() {
        let long = "alpha beta gamma delta ".repeat(30);
        let other = "omega sigma theta lambda ".repeat(30);
        let mut app = app();
        set(&mut app, "A1", &long);
        set(&mut app, "B1", &other);
        select(&mut app, "A1");
        app.ui.formula_bar_expanded = true;
        let mut fonts_ready = false;
        let mut h = egui_kittest::Harness::builder().with_size(vec2(760.0, 140.0)).build_ui_state(
            move |ui, app: &mut SheetApp| {
                if !fonts_ready {
                    ui.ctx().set_fonts(theme::font_definitions());
                    fonts_ready = true;
                    return;
                }
                show(app, ui);
            },
            app,
        );
        h.run_steps(3);
        // The expanded field is the only bar rect 64 px tall.
        let field = h
            .output()
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Rect(r) if (r.rect.height() - 64.0).abs() < 0.5 => Some(r.rect),
                _ => None,
            })
            .expect("the expanded field is drawn");
        let idle = h
            .output()
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.job.text == long => Some((t.pos, t.galley.rows.len(), t.galley.elided)),
                _ => None,
            })
            .expect("the long entry is drawn");
        assert!(idle.1 > 1, "expanded idle text wraps onto several rows, got {}", idle.1);
        assert!(!idle.2, "expanded idle text is not truncated to one row");
        assert!(
            idle.0.x >= field.left() && idle.0.x <= field.left() + 8.0,
            "expanded idle text starts at the field's left edge: x {} in {field:?}",
            idle.0.x
        );
        assert!(
            idle.0.y >= field.top() && idle.0.y <= field.top() + 8.0,
            "expanded idle text starts at the field's top edge, not centred: y {} in {field:?}",
            idle.0.y
        );
        // Scrolling the idle field within A1 moves its first row above the field, and the
        // place is kept while A1 stays selected; switching to B1 restarts at B1's first row,
        // and switching back restarts at A1's. Regression (audit defect 2): the scroll
        // state outlived the cell, so the next cell started mid-text.
        let shown_top = |h: &egui_kittest::Harness<'static, SheetApp>, text: &str| {
            let shape = h
                .output()
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.job.text == text => Some(t),
                    _ => None,
                })
                .expect("the entry is drawn");
            shape.pos.y + shape.galley.rows.first().map(|r| r.rect().top()).unwrap_or(0.0)
        };
        h.input_mut().events.push(egui::Event::PointerMoved(field.center()));
        h.run_steps(2);
        h.input_mut().events.push(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: vec2(0.0, -3.0),
            phase: egui::TouchPhase::Move,
            modifiers: egui::Modifiers::NONE,
            source: egui::MouseWheelSource::Wheel,
        });
        h.run_steps(20);
        assert!(shown_top(&h, &long) < field.top() - 10.0, "the wheel scrolls the idle field within A1");
        h.state_mut().run("selection.set", json!({"cell": "A1"})).unwrap();
        h.run_steps(4);
        assert!(shown_top(&h, &long) < field.top() - 10.0, "reselecting the same cell keeps the scroll place");
        h.state_mut().run("selection.set", json!({"cell": "B1"})).unwrap();
        h.run_steps(4);
        let switched_rows = h
            .output()
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.job.text == other => Some(t.galley.rows.len()),
                _ => None,
            })
            .expect("the switched-to entry is drawn");
        assert!(switched_rows > 1, "the switched-to entry wraps onto several rows");
        let switched_top = shown_top(&h, &other);
        assert!(
            switched_top >= field.top() && switched_top <= field.top() + 8.0,
            "switching cells restarts at the new cell's first row: top {switched_top} in {field:?}"
        );
        h.state_mut().run("selection.set", json!({"cell": "A1"})).unwrap();
        h.run_steps(4);
        assert!(shown_top(&h, &long) >= field.top(), "returning to A1 also restarts at its first row");
        // Editing lays the same entry out wrapped, and the end-of-text caret that opening
        // the edit places is scrolled into the field instead of past its bottom edge.
        h.state_mut().begin_edit(None, true);
        h.run_steps(12);
        assert!(h.state().editor.as_ref().is_some_and(|e| e.from_formula_bar), "the edit opens in the bar");
        let edited = h
            .output()
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.job.text == long => Some((t.pos, t.galley.clone())),
                _ => None,
            })
            .expect("the edited entry is drawn");
        assert!(edited.1.rows.len() > 1, "expanded editing wraps onto several rows");
        assert!(!edited.1.elided, "expanded editing does not truncate");
        let first_top = edited.0.y + edited.1.rows.first().map(|r| r.rect().top()).unwrap_or(0.0);
        let last_bottom = edited.0.y + edited.1.rows.last().map(|r| r.rect().bottom()).unwrap_or(0.0);
        assert!(last_bottom <= field.bottom() + 1.0, "the caret at the end is scrolled into the field: last row bottom {last_bottom} in {field:?}");
        assert!(first_top < field.top(), "earlier rows scrolled above the field: first row top {first_top}");
        // Collapsed, the same entry is one truncated row again.
        h.state_mut().cancel_edit();
        h.state_mut().ui.formula_bar_expanded = false;
        h.run_steps(4);
        let collapsed = h
            .output()
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.job.text == long => Some(t.galley.rows.len()),
                _ => None,
            })
            .expect("the collapsed entry is drawn");
        assert_eq!(collapsed, 1, "collapsed text stays on one row");
    }

    fn cell_text(app: &SheetApp, cell: &str) -> String {
        // A test helper must fail loudly: an empty fallback would make the assertion below read
        // like a wrong commit instead of a broken fixture.
        let d = app.session.active().expect("the test has an active document");
        let sh = d.wb.active().expect("the test has an active sheet");
        let at = cella_engine::core::CellRef::parse(cell).expect("the test names a valid cell reference");
        cella_engine::display::cell_text(&d.wb, sh, at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(key: Key) -> egui::RawInput {
        let mut raw = egui::RawInput::default();
        raw.events.push(egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE });
        raw
    }

    #[test]
    fn backspace_and_delete_dismiss_completion() {
        let ctx = egui::Context::default();
        for key in [Key::Backspace, Key::Delete] {
            let mut completion = Some("SomeText".to_string());
            let mut out = ctx.run_ui(press(key), |ui| ui.input_mut(|i| dismiss_completion(i, &mut completion)));
            out.textures_delta.clear(); // nothing consumes the atlas in a headless test
            assert_eq!(completion, None, "{key:?} must drop the proposal");
        }
        let mut completion = Some("SomeText".to_string());
        let mut out = ctx.run_ui(press(Key::A), |ui| ui.input_mut(|i| dismiss_completion(i, &mut completion)));
        out.textures_delta.clear();
        assert!(completion.is_some());
    }

    /// The expanded editor reserves only the rows that fit the field: a taller reservation
    /// would open a scrollbar on a short entry, and none at all would hide the caret row.
    #[test]
    fn expanded_editor_rows_fit_the_field() {
        assert_eq!(expanded_editor_rows(60.0, 20.0), 3);
        assert_eq!(expanded_editor_rows(64.0, 16.0), 4);
        assert_eq!(expanded_editor_rows(10.0, 20.0), 1, "a field shorter than one row still shows one");
        assert_eq!(expanded_editor_rows(600.0, 20.0), 4, "never more than the old four rows");
        assert_eq!(expanded_editor_rows(60.0, 0.0), 1, "a degenerate line height cannot divide by zero");
    }

    #[test]
    fn only_typing_proposes_completion() {
        assert!(!entry_shrank(4, "SomeT"));
        // Backspacing "Some" to "Som" must not bring "SomeText" back.
        assert!(entry_shrank(4, "Som"));
        assert!(!entry_shrank(4, "Same"));
    }
}
