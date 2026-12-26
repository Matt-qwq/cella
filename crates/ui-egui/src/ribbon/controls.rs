use cella_engine::model::Style;
use egui::{Rect, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::SheetApp;
use crate::keytips::keytip_table;
use crate::theme::{self, Tokens};
use crate::widgets::tr;

pub(super) fn active_style(app: &SheetApp) -> Style {
    app.session
        .active()
        .and_then(|d| {
            let sh = d.wb.active()?;
            Some(d.wb.styles.get(sh.style_id(d.selection.active)).clone())
        })
        .unwrap_or_default()
}

pub(super) fn theme_colors(app: &SheetApp) -> [u32; 12] {
    app.session.active().map(|d| d.wb.theme.colors).unwrap_or(cella_engine::model::Theme::default().colors)
}

/// Runs a command from a ribbon click (menu-style: no params may open a dialog).
pub(super) fn act(app: &mut SheetApp, id: &str, params: serde_json::Value) {
    app.run_or_alert(id, params);
}

/// Keytips are painted, not focusable widgets: the grid retains keyboard focus.
pub(super) fn keytip(app: &SheetApp, ui: &Ui, sequence: &str, at: egui::Pos2) {
    let Some(rest) = app.keytips.prefix().and_then(|prefix| sequence.strip_prefix(prefix)).filter(|s| !s.is_empty()) else { return };
    paint_keytip(ui, rest, at);
}

/// Paint the rest of a sequence **centred** on `at`: the badge sits on the control's icon the
/// way Excel's stickers do.
pub(super) fn keytip_at_corner(ui: &Ui, prefix: &str, sequence: &str, corner: egui::Pos2) {
    let Some(rest) = sequence.strip_prefix(prefix).filter(|s| !s.is_empty()) else { return };
    paint_keytip_corner(ui, rest, corner);
}

fn paint_keytip_corner(ui: &Ui, rest: &str, corner: egui::Pos2) {
    let t = Tokens::get(ui.ctx());
    // The badge hangs above its control, which can be outside that control's clip rect (the band
    // clips to its own content), so it paints into the window and is clipped by the window only.
    let painter =
        ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("ribbon_keytips"))).with_clip_rect(ui.ctx().content_rect());
    let text = painter.layout_no_wrap(rest.to_string(), theme::ui_bold(10.5), t.text);
    let size = text.size() + vec2(7.0, 3.0);
    let rect = egui::Rect::from_center_size(corner, size);
    painter.rect_filled(rect, 2.0, t.input_bg);
    painter.rect_stroke(rect, 2.0, Stroke::new(1.0, t.text_dim), StrokeKind::Inside);
    painter.galley(rect.min + vec2(3.5, 1.5), text, t.text);
}

/// Paint the rest of a sequence at `at`.
fn paint_keytip(ui: &Ui, rest: &str, at: egui::Pos2) {
    let t = Tokens::get(ui.ctx());
    let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("ribbon_keytips"))).with_clip_rect(ui.clip_rect());
    let text = painter.layout_no_wrap(rest.to_string(), theme::ui_bold(10.5), t.text);
    let rect = Rect::from_center_size(at, text.size() + vec2(7.0, 3.0));
    painter.rect_filled(rect, 2.0, t.input_bg);
    painter.rect_stroke(rect, 2.0, Stroke::new(1.0, t.text_dim), StrokeKind::Inside);
    painter.galley(rect.min + vec2(3.5, 1.5), text, t.text);
}

/// Paint the badge for a control that runs command `id`, when the armed prefix matches.
pub(crate) fn control_keytip(app: &SheetApp, ui: &Ui, response: &egui::Response, id: &str) {
    if let Some(sequence) = keytip_table::control_badge(app.keytips.prefix().unwrap_or_default(), id) {
        keytip_at_corner(ui, app.keytips.prefix().unwrap_or_default(), sequence, response.rect.right_top() + vec2(1.0, -1.0));
    }
}

/// Consume a one-shot keytip request for control `id` (set by `Action::Control`).
pub(crate) fn invoke(app: &mut SheetApp, id: &str) -> bool {
    if app.ui.keytip_invoke == Some(id) {
        app.ui.keytip_invoke = None;
        true
    } else {
        false
    }
}

/// Force-open command for a popup: either a keytip invoke (open it) or a click (toggle).
pub(crate) fn popup_command(forced: bool, clicked: bool) -> Option<egui::SetOpenCommand> {
    if forced { Some(egui::SetOpenCommand::Bool(true)) } else { clicked.then_some(egui::SetOpenCommand::Toggle) }
}

/// Per-control state of an [`editable_combo`]: the filter text and highlighted row.
#[derive(Clone, Default)]
struct ComboState {
    text: String,
    sel: i32,
    was_open: bool,
}

/// What the user did with an [`editable_combo`].
pub(crate) enum ComboResult {
    None,
    /// A row was applied: clicked or Enter on the highlighted row.
    Picked(String),
}

/// Excel-style dropdown: a filter field (type to narrow the list) plus arrow/Enter selection.
/// `items` are `(value, display)`; the value is what comes back. When `forced` (keytip invoke)
/// or clicked, the popup opens, focuses the filter field, and selects its text.
pub(crate) fn editable_combo(
    ui: &mut Ui,
    anchor: &egui::Response,
    salt: &'static str,
    current_value: &str,
    items: &[(&str, String)],
    forced: bool,
) -> ComboResult {
    combo_popup(ui, anchor, salt, current_value, items, forced, true, None)
}

/// The dropdown of [`editable_combo`] without the filter field: the whole list, picked by click or
/// arrows and Enter. It drops directly below `under` and is as wide as it, like Excel's Font Size
/// list under its box.
pub(super) fn list_combo(
    ui: &mut Ui,
    anchor: &egui::Response,
    under: Rect,
    salt: &'static str,
    current_value: &str,
    items: &[(&str, String)],
) -> ComboResult {
    combo_popup(ui, anchor, salt, current_value, items, false, false, Some(under))
}

fn combo_popup(
    ui: &mut Ui,
    anchor: &egui::Response,
    salt: &'static str,
    current_value: &str,
    items: &[(&str, String)],
    forced: bool,
    filter: bool,
    under: Option<Rect>,
) -> ComboResult {
    let popup_id = anchor.id.with("popup");
    let state_id = anchor.id.with(salt).with("__combo_state");
    let mut st = ui.data_mut(|d| d.get_temp::<ComboState>(state_id)).unwrap_or_default();
    let open_now = egui::Popup::is_id_open(ui.ctx(), popup_id);
    if open_now && !st.was_open {
        st.text = String::new();
        // No entry owns the current value: nothing is implicitly selected (-1), so Enter
        // before any explicit pick (click, arrow, typed filter) applies nothing instead of
        // falling back to the first row (22 号残留, audit N1).
        st.sel = items.iter().position(|(v, _)| *v == current_value).map(|i| i as i32).unwrap_or(-1);
        // The reset lands on the frame AFTER the popup opens, which usually has no input of
        // its own — without a repaint request the stale filtered list stays on screen.
        ui.ctx().request_repaint();
    }
    st.was_open = open_now;
    let mut result = ComboResult::None;
    let mut popup = egui::Popup::menu(anchor).open_memory(popup_command(forced, anchor.clicked()));
    if let Some(r) = under {
        popup = popup.anchor(r).align(egui::RectAlign::BOTTOM_START).width(r.width());
    }
    let row_w = under.map_or(220.0, |r| r.width() - 12.0);
    popup.show(|ui| {
        // Arrows and Enter navigate the list, not the filter field's cursor. Capture them and
        // strip them from the input so the TextEdit never sees them.
        let (mut down, mut up, mut enter) = (false, false, false);
        ui.input(|i| {
            down = i.key_pressed(egui::Key::ArrowDown);
            up = i.key_pressed(egui::Key::ArrowUp);
            enter = i.key_pressed(egui::Key::Enter);
        });
        if down || up || enter {
            ui.ctx().input_mut(|i| {
                i.events.retain(|e| {
                    !matches!(e, egui::Event::Key { key: egui::Key::ArrowDown | egui::Key::ArrowUp | egui::Key::Enter, pressed: true, .. })
                });
            });
        }
        if filter {
            let text_id = anchor.id.with(salt).with("__combo_text");
            let te = ui.add(egui::TextEdit::singleline(&mut st.text).id(text_id).desired_width(220.0).hint_text(tr(ui, "Type to filter…")));
            if open_now && !te.has_focus() {
                ui.ctx().memory_mut(|m| m.request_focus(text_id));
                // Select all once focus lands so typing replaces the filter.
                if let Some(mut s) = egui::text_edit::TextEditState::load(ui.ctx(), text_id) {
                    let len = st.text.chars().count();
                    s.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(len))));
                    s.store(ui.ctx(), text_id);
                }
            }
        }
        let lower = st.text.to_lowercase();
        let filtered: Vec<usize> = items.iter().enumerate().filter(|(_, (_, d))| d.to_lowercase().contains(&lower)).map(|(i, _)| i).collect();
        if !filtered.is_empty() {
            let n = filtered.len() as i32;
            // From no implicit selection, typing a filter chooses the first matching row;
            // the arrows choose from either end. Until one of those happens, Enter is inert.
            if st.sel < 0 && !lower.is_empty() {
                st.sel = 0;
            }
            if st.sel >= 0 {
                st.sel = st.sel.clamp(0, n - 1);
            }
            if down {
                st.sel = (st.sel + 1).rem_euclid(n);
            }
            if up {
                st.sel = if st.sel < 0 { n - 1 } else { (st.sel - 1).rem_euclid(n) };
            }
        }
        if enter && st.sel >= 0 && !filtered.is_empty() {
            let idx = filtered[st.sel.clamp(0, filtered.len() as i32 - 1) as usize];
            result = ComboResult::Picked(items[idx].0.to_string());
        }
        if filter {
            ui.separator();
        }
        // The list is the shared menu row: rows touch, each is MENU_ROW_HEIGHT tall, and nine of
        // them fit before it scrolls.
        let row_h = crate::widgets::MENU_ROW_HEIGHT;
        let max_rows = 9.0_f32;
        let desired_h = (filtered.len() as f32 * row_h).min(max_rows * row_h);

        ui.set_min_height(desired_h);

        egui::ScrollArea::vertical().max_height(desired_h).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (pos, i) in filtered.iter().enumerate() {
                let (value, disp) = &items[*i];
                // A display with a tab in it is a label and a preview column ("Currency\t$1,234.50"):
                // the preview is right-aligned in the dim ink, so it lines up down the list.
                let (label, detail) = disp.split_once('\t').map_or((disp.as_str(), None), |(label, detail)| (label, Some(detail)));

                let row = crate::widgets::list_row(ui, label, detail, *value == current_value, pos as i32 == st.sel, row_w);

                if (down || up) && pos as i32 == st.sel && !ui.clip_rect().contains_rect(row.rect) {
                    row.scroll_to_me(Some(if down { egui::Align::Max } else { egui::Align::Min }));
                }

                if row.clicked() {
                    result = ComboResult::Picked(value.to_string());
                }

                if row.hovered() {
                    st.sel = pos as i32;
                }
            }
        });
        if !matches!(result, ComboResult::None) {
            ui.close();
        }
    });
    ui.data_mut(|d| d.insert_temp(state_id, st));
    result
}

/// A ribbon dropdown's rows, drawn by the shared menu renderer: the same 20 px rows, inset, hover
/// fill and letter column as a right-click menu. `-` is a separator; a typed letter runs its item,
/// as Excel and WPS menus do even when their labels are Chinese; and while keytips are armed, an
/// item that has a sequence shows its badge on its row.
pub(super) fn menu_items(app: &mut SheetApp, ui: &mut Ui, items: &[(&str, &str, serde_json::Value)]) {
    // Rows touch, as in a menu, and the separators carry the breathing room.
    ui.spacing_mut().item_spacing.y = 0.0;
    let lang = app.ui.language;
    let rows: Vec<crate::widgets::MenuRow> = items.iter().map(|(label, _, _)| crate::widgets::MenuRow::new(lang.tr(label), label)).collect();
    let prefix = app.keytips.prefix().unwrap_or_default();
    let chosen = crate::widgets::menu_list_with(ui, &rows, None, 220.0, |n, response, ui| {
        if let Some(sequence) = items.get(n).and_then(|(_, id, _)| keytip_table::item_letter(prefix, id)) {
            keytip(app, ui, sequence, pos2(response.rect.right() - 10.0, response.rect.center().y));
        }
    });
    if let Some((_, id, p)) = chosen.and_then(|n| items.get(n)) {
        if let Some(d) = id.strip_prefix("dialog:") {
            app.open_dialog(d, p.clone());
        } else if *id == "edit.paste" {
            app.paste_from_clipboard();
        } else {
            act(app, id, p.clone());
        }
        // A click closes the popup by itself (egui's menus close on any click); a typed letter
        // has to say so, or the menu would stay open over the thing its item just did.
        ui.close();
    }
}
