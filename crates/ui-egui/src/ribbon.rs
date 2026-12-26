//! Title bar (Quick Access Toolbar), ribbon tabs and ribbon groups, and keyboard shortcuts.

use egui::{Align2, Color32, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use serde_json::json;

use crate::SheetApp;
use crate::chrome;
use crate::icons::{self, Icon};
use crate::keytips::keytip_table;
use crate::theme::{self, Tokens};
use crate::widgets::{icon_button, small_button, tr};

mod automate;
mod band;
mod contextual;
mod controls;
mod data;
mod draw;
mod formulas;
mod galleries;
mod home;
mod insert;
mod page_layout;
mod review;
mod shortcuts;
mod view;

use automate::automate;
pub(crate) use band::{Band, Cell};
use contextual::{chart_design, table_design};
pub(crate) use controls::{ComboResult, control_keytip, editable_combo, invoke, popup_command};

use controls::{act, keytip};
use data::data;
use draw::draw;
use formulas::formulas;
pub use home::FONTS;

use home::home;
use insert::insert;
use page_layout::page_layout;
use review::review;
pub use shortcuts::shortcut;

use view::view;

pub const TABS: &[&str] = &["Home", "Insert", "Draw", "Page Layout", "Formulas", "Data", "Review", "View", "Automate"];

/// macOS draws the window into the title bar (`with_fullsize_content_view`) and AppKit paints the
/// traffic lights itself, centred in its standard 28 pt title-bar band. Moving them would take
/// AppKit calls (`unsafe`, forbidden here), so on macOS the title bar is that band: the lights sit
/// vertically centred in it, with the controls beside them (#170).
const MAC: bool = cfg!(target_os = "macos");
pub const MAC_TITLE_BAR: f32 = 28.0;
/// The traffic lights as AppKit lays them out: button diameter, centre-to-centre pitch and the
/// first button's left edge (8–10 pt depending on the macOS version; the larger value keeps the
/// gap after them from shrinking).
const MAC_LIGHT: f32 = 12.0;
const MAC_LIGHT_PITCH: f32 = 20.0;
const MAC_LIGHTS_LEFT: f32 = 10.0;
/// Where title-bar content starts on macOS: the end of the three lights plus the gap the lights
/// keep from the top of the window.
pub const MAC_CONTENT_LEFT: f32 = MAC_LIGHTS_LEFT + 2.0 * MAC_LIGHT_PITCH + MAC_LIGHT + (MAC_TITLE_BAR - MAC_LIGHT) / 2.0;

/// Leave room for the macOS traffic lights when the content extends into the title bar.
pub const TITLE_LEFT_PAD: f32 = if MAC { MAC_CONTENT_LEFT } else { 8.0 };
const TITLE_BAR_H: f32 = if MAC { MAC_TITLE_BAR } else { 38.0 };
/// The tallest title-bar controls, smaller on macOS to keep a margin in the shorter bar.
const TITLE_CONTROL_H: f32 = if MAC { 22.0 } else { 26.0 };
const _: () = assert!(TITLE_CONTROL_H < TITLE_BAR_H, "title-bar controls keep a margin above and below");

/// Below this width the labelled command-search entry would cut too far into the centred title's
/// room, so the magnifier with its tooltip is the entry instead.
const SEARCH_ENTRY_MIN_W: f32 = 1200.0;

/// Item spacing in the compact title bar. The row is measured before it is drawn, so the narrower
/// spacing only applies when the full-size controls do not fit.
const TITLE_BAR_COMPACT_SPACING: f32 = 2.0;

#[derive(Clone, Copy)]
struct TitleBarOverflow {
    autosave: bool,
    home: bool,
    undo_list: bool,
    share: bool,
    comments: bool,
    dark_mode: bool,
}

impl TitleBarOverflow {
    fn any(self) -> bool {
        self.autosave || self.home || self.undo_list || self.share || self.comments || self.dark_mode
    }
}

fn title_bar_text_width(ui: &Ui, text: &str) -> f32 {
    ui.painter().layout_no_wrap(text.to_string(), theme::ui_font(12.5), Color32::PLACEHOLDER).size().x
}

/// The width the shared `small_button` takes for `label`, measured before the title-bar layout is
/// decided.
fn title_bar_small_button_width(ui: &Ui, label: &str, dropdown: bool) -> f32 {
    let tw = if label.is_empty() { 0.0 } else { title_bar_text_width(ui, label) + 6.0 };
    24.0 + tw + if dropdown { 12.0 } else { 0.0 }
}

/// Whether a title bar `width` wide can hold the labelled command-search entry.
fn search_entry_wide(width: f32) -> bool {
    width >= SEARCH_ENTRY_MIN_W
}

/// Space a floating search window or filter menu keeps from the window edges and the title bar.
const POPUP_MARGIN: f32 = 8.0;

fn title_bar_bottom_id(ctx: &egui::Context) -> egui::Id {
    egui::Id::unique(("cella.title_bar_bottom", ctx.viewport_id()))
}

/// The screen-space rectangle a floating search window or filter menu may occupy this frame:
/// the content rect inset by `POPUP_MARGIN`, with its top below the title bar's measured outer
/// bottom (plus the same margin) when a title bar was drawn this frame. Without a title bar, or
/// before one has been measured this pass, only the window margin applies. Tiny windows are
/// clamped to zero or more on both axes so callers never receive an inverted rectangle. The
/// rectangle bounds a floating surface's outer frame, so callers count their own inner padding
/// inside it.
pub(crate) fn popup_safe_rect(ctx: &egui::Context) -> Rect {
    let screen = ctx.content_rect();
    let left = screen.left();
    let right = screen.right().max(left);
    let top = screen.top();
    let bottom = screen.bottom().max(top);
    let mx = POPUP_MARGIN.min((right - left) * 0.5);
    let my = POPUP_MARGIN.min((bottom - top) * 0.5);
    let mut safe = Rect::from_min_max(pos2(left + mx, top + my), pos2(right - mx, bottom - my));
    let stamp = ctx.cumulative_frame_nr();
    let id = title_bar_bottom_id(ctx);
    if let Some((bar_frame, bar_bottom)) = ctx.data(|d| d.get_temp::<(u64, f32)>(id))
        && bar_frame == stamp
    {
        safe.min.y = (bar_bottom + POPUP_MARGIN).clamp(safe.min.y, safe.max.y);
    }
    safe
}

/// The command palette's only keyboard shortcut: the macOS native menu's accelerator. Windows and
/// Linux bind none, so the title bar shows no shortcut there rather than one that is not wired.
fn command_search_shortcut(mac: bool) -> Option<&'static str> {
    mac.then_some("⌘⇧P")
}

/// The command-search entry's text: the localized action name, followed by its real shortcut when
/// there is one, in the same "(shortcut)" form the ribbon tooltips use.
fn command_search_text(lang: crate::i18n::Language, mac: bool) -> String {
    let name = lang.tr("Search commands").to_string();
    match command_search_shortcut(mac) {
        Some(keys) => lang.tr("{name} ({keys})").replace("{name}", &name).replace("{keys}", keys),
        None => name,
    }
}

fn menu_activation_keys(ui: &mut Ui, response: &egui::Response) -> bool {
    let clicked = response.clicked();
    if clicked {
        ui.input_mut(|i| {
            i.consume_key(egui::Modifiers::NONE, egui::Key::Enter);
            i.consume_key(egui::Modifiers::NONE, egui::Key::Space);
        });
    }
    clicked
}

fn close_after_menu_activation(ui: &mut Ui, response: &egui::Response) -> bool {
    if menu_activation_keys(ui, response) {
        ui.close();
        true
    } else {
        false
    }
}

fn restore_menu_focus(app: &SheetApp, ui: &Ui, target: Option<egui::Id>) {
    if app.dialog.is_some() || app.message.is_some() || app.backstage.is_some() {
        return;
    }
    if let Some(id) = target {
        ui.ctx().memory_mut(|m| m.request_focus(id));
    }
}

fn keep_menu_row_visible(response: &egui::Response) {
    if response.gained_focus() {
        response.scroll_to_me(Some(egui::Align::Center));
    }
}

fn set_menu_row_toggle_state(response: &egui::Response, on: bool) {
    let state = if on { egui::accesskit::Toggled::True } else { egui::accesskit::Toggled::False };
    response.ctx.accesskit_node_builder(response.id, |node| node.set_toggled(state));
}

fn title_undo_list_menu(app: &mut SheetApp, ui: &mut Ui, return_focus: Option<egui::Id>) {
    let labels: Vec<String> = app.session.active().map(|d| d.undo.iter().rev().take(20).map(|e| e.label.clone()).collect()).unwrap_or_default();
    if labels.is_empty() {
        ui.label(tr(ui, "Can't Undo"));
    }
    for (i, l) in labels.iter().enumerate() {
        let response = ui.button(tr(ui, "Undo {}").replace("{}", l));
        if close_after_menu_activation(ui, &response) {
            app.run_or_alert("edit.undo", json!({"steps": i + 1}));
            restore_menu_focus(app, ui, return_focus);
        }
    }
}

fn title_share_menu(app: &mut SheetApp, ui: &mut Ui, return_focus: Option<egui::Id>) {
    let response = ui.button(tr(ui, "Export as PDF…"));
    if close_after_menu_activation(ui, &response) {
        app.run_or_alert("file.exportPdf", json!({}));
        restore_menu_focus(app, ui, return_focus);
    }
    for (label, fmt) in [("Save a Copy as Excel Workbook (.xlsx)…", "xlsx"), ("Export as CSV…", "csv"), ("Export as Web Page (.html)…", "html")]
    {
        let response = ui.button(tr(ui, label));
        if close_after_menu_activation(ui, &response) {
            app.open_dialog("saveCopy", json!({"format": fmt}));
            restore_menu_focus(app, ui, return_focus);
        }
    }
}

/// The title bar's More commands menu. In the compact bar the actions that no longer fit are
/// listed first so they stay visible when the menu needs to scroll; the long-standing menu content
/// follows.
fn titlebar_more_commands(app: &mut SheetApp, ui: &mut Ui, overflow: TitleBarOverflow, return_focus: egui::Id) {
    if overflow.any() {
        let names: Vec<&'static str> = [
            ("AutoSave", overflow.autosave),
            ("Home", overflow.home),
            ("Undo list", overflow.undo_list),
            ("Share", overflow.share),
            ("Comments", overflow.comments),
            ("Dark Mode", overflow.dark_mode),
        ]
        .into_iter()
        .filter_map(|(name, shown)| shown.then_some(name))
        .collect();
        let labels: Vec<&str> = names.iter().map(|name| tr(ui, name)).collect();
        let width = crate::widgets::menu_width(ui, &labels, 0.0);
        if overflow.autosave {
            let on = app.ui.autosave;
            let response = crate::widgets::menu_row(ui, tr(ui, "AutoSave"), None, true, on, width);
            set_menu_row_toggle_state(&response, on);
            keep_menu_row_visible(&response);
            if close_after_menu_activation(ui, &response) {
                app.toggle_autosave();
                restore_menu_focus(app, ui, Some(return_focus));
            }
        }
        if overflow.home {
            let response = crate::widgets::menu_row(ui, tr(ui, "Home"), None, true, false, width);
            keep_menu_row_visible(&response);
            if close_after_menu_activation(ui, &response) {
                app.open_dialog("start", json!({}));
                restore_menu_focus(app, ui, Some(return_focus));
            }
        }
        if overflow.undo_list {
            let response = crate::widgets::menu_submenu(ui, tr(ui, "Undo list"), None, None, true, width, |ui| {
                title_undo_list_menu(app, ui, Some(return_focus))
            });
            keep_menu_row_visible(&response);
            let _ = menu_activation_keys(ui, &response);
        }
        if overflow.share {
            let response =
                crate::widgets::menu_submenu(ui, tr(ui, "Share"), None, None, true, width, |ui| title_share_menu(app, ui, Some(return_focus)));
            keep_menu_row_visible(&response);
            let _ = menu_activation_keys(ui, &response);
        }
        if overflow.comments {
            let response = crate::widgets::menu_row(ui, tr(ui, "Comments"), None, true, false, width);
            keep_menu_row_visible(&response);
            if close_after_menu_activation(ui, &response) {
                app.open_dialog("comments", json!({}));
                restore_menu_focus(app, ui, Some(return_focus));
            }
        }
        if overflow.dark_mode {
            let dark = ui.ctx().theme() == egui::Theme::Dark;
            let response = crate::widgets::menu_row(ui, tr(ui, "Dark Mode"), None, true, dark, width);
            set_menu_row_toggle_state(&response, dark);
            keep_menu_row_visible(&response);
            if close_after_menu_activation(ui, &response) {
                act(app, "view.darkMode", json!({}));
                restore_menu_focus(app, ui, Some(return_focus));
            }
        }
        crate::widgets::menu_separator(ui, width);
    }
    for (label, id) in [
        ("New Workbook", "file.new"),
        ("Open…", "file.open"),
        ("Save As…", "file.saveAs"),
        ("Sort A to Z", "data.sortAscending"),
        ("Calculate Now", "formulas.calculateNow"),
    ] {
        let response = ui.button(tr(ui, label));
        keep_menu_row_visible(&response);
        if close_after_menu_activation(ui, &response) {
            app.run_or_alert(id, json!({}));
            restore_menu_focus(app, ui, Some(return_focus));
        }
    }
    let response = ui.button(tr(ui, "Print…"));
    keep_menu_row_visible(&response);
    if close_after_menu_activation(ui, &response) {
        app.print_now(json!({}));
        restore_menu_focus(app, ui, Some(return_focus));
    }
}

pub fn title_bar(app: &mut SheetApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    let ch = TITLE_CONTROL_H;
    // No separator line under the strip: it and the ribbon's tab row are one surface, the way
    // a caption and the Quick Access Toolbar are one row in Excel. The ribbon below keeps its own
    // line against the sheet.
    let bar =
        egui::Panel::top("title_bar").exact_size(TITLE_BAR_H).show_separator_line(false).frame(egui::Frame::NONE.fill(t.window)).show(ui, |ui| {
            let rect = ui.max_rect();
            let search_wide = search_entry_wide(rect.width());
            let search_text = command_search_text(app.ui.language, MAC);
            let (compact, include_autosave, include_home, include_undo_list, include_share, include_comments, include_dark_mode) = {
                let spacing = ui.spacing().item_spacing.x;
                let window_w = if chrome::host().frame == chrome::Frame::Client { chrome::BUTTONS_W } else { 0.0 };
                let window_gap = if window_w > 0.0 { 6.0 } else { 8.0 };
                let search_w = if search_wide { title_bar_small_button_width(ui, &search_text, false) } else { 28.0 };
                let autosave_label_w = title_bar_text_width(ui, tr(ui, "AutoSave"));
                let share_label_w = title_bar_small_button_width(ui, tr(ui, "Share"), true);
                let icon_w = 26.0;
                let undo_list_w = 14.0;
                let full_left = TITLE_LEFT_PAD
                    + autosave_label_w
                    + spacing
                    + 30.0
                    + spacing
                    + 6.0
                    + icon_w
                    + spacing
                    + icon_w
                    + spacing
                    + icon_w
                    + spacing
                    + undo_list_w
                    + spacing
                    + icon_w
                    + spacing
                    + icon_w
                    + spacing;
                let full_right = (if window_w > 0.0 { window_w + spacing } else { 0.0 })
                    + window_gap
                    + search_w
                    + spacing
                    + share_label_w
                    + spacing
                    + 28.0
                    + spacing
                    + 28.0;
                let full_fits = full_left + full_right <= rect.width() + 0.5;
                let mut include_autosave = true;
                let mut include_home = true;
                let mut include_undo_list = true;
                let mut include_share = true;
                let mut include_comments = true;
                let mut include_dark_mode = true;
                if !full_fits {
                    let compact_spacing = TITLE_BAR_COMPACT_SPACING;
                    let compact_left =
                        TITLE_LEFT_PAD + icon_w + compact_spacing + icon_w + compact_spacing + icon_w + compact_spacing + icon_w + compact_spacing;
                    let compact_right = (if window_w > 0.0 { window_w + compact_spacing } else { 0.0 }) + window_gap + search_w;
                    loop {
                        let need = compact_left
                            + compact_right
                            + if include_autosave { 30.0 + compact_spacing + 6.0 } else { 0.0 }
                            + if include_home { icon_w + compact_spacing } else { 0.0 }
                            + if include_undo_list { undo_list_w + compact_spacing } else { 0.0 }
                            + if include_share { compact_spacing + 28.0 } else { 0.0 }
                            + if include_comments { compact_spacing + 28.0 } else { 0.0 }
                            + if include_dark_mode { compact_spacing + 28.0 } else { 0.0 };
                        if need <= rect.width() + 0.5 {
                            break;
                        }
                        if include_dark_mode {
                            include_dark_mode = false;
                        } else if include_comments {
                            include_comments = false;
                        } else if include_share {
                            include_share = false;
                        } else if include_home {
                            include_home = false;
                        } else if include_autosave {
                            include_autosave = false;
                        } else if include_undo_list {
                            include_undo_list = false;
                        } else {
                            break;
                        }
                    }
                }
                (!full_fits, include_autosave, include_home, include_undo_list, include_share, include_comments, include_dark_mode)
            };
            let overflow = TitleBarOverflow {
                autosave: !include_autosave,
                home: !include_home,
                undo_list: !include_undo_list,
                share: !include_share,
                comments: !include_comments,
                dark_mode: !include_dark_mode,
            };
            if compact {
                ui.spacing_mut().item_spacing.x = TITLE_BAR_COMPACT_SPACING;
            }
            // Dragging the empty title area moves the window.
            let bg = ui.interact(rect, ui.scope_id().with("drag_title"), Sense::click_and_drag());
            if bg.drag_started() {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }
            if bg.double_clicked() {
                let max = ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false));
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(!max));
            }
            ui.horizontal_centered(|ui| {
                ui.add_space(TITLE_LEFT_PAD);
                // AutoSave toggle (saves after each change when the workbook has a file).
                if include_autosave {
                    if !compact {
                        // Painted, not a label widget: the toggle below already carries the
                        // "AutoSave" accessible name, and a second Label node would announce
                        // the switch twice.
                        let autosave_text = app.ui.language.tr("AutoSave");
                        let (label_rect, _) = ui.allocate_exact_size(vec2(title_bar_text_width(ui, autosave_text), ch), Sense::hover());
                        ui.painter().text(label_rect.center(), egui::Align2::CENTER_CENTER, autosave_text, theme::ui_font(12.5), t.text_dim);
                    }
                    let on = app.ui.autosave;
                    let (r, resp) = ui.allocate_exact_size(vec2(30.0, 16.0), Sense::click());
                    ui.painter().rect_filled(r, 8.0, if on { t.accent } else { Color32::TRANSPARENT });
                    ui.painter().rect_stroke(r, 8.0, Stroke::new(1.0, if on { t.accent } else { t.text_dim }), StrokeKind::Inside);
                    let knob = if on { pos2(r.right() - 8.0, r.center().y) } else { pos2(r.left() + 8.0, r.center().y) };
                    ui.painter().circle_filled(knob, 5.0, if on { Color32::WHITE } else { t.text_dim });
                    let name = app.ui.language.tr("AutoSave").to_string();
                    let enabled = ui.is_enabled();
                    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, enabled, on, name.clone()));
                    if resp.on_hover_text(app.ui.language.tr("AutoSave: save after every change (workbooks saved to a file)")).clicked() {
                        app.toggle_autosave();
                    }
                    ui.add_space(6.0);
                }
                if include_home {
                    let __k = icon_button(ui, Icon::Home, t.text_dim, "Home", vec2(26.0, ch));
                    control_keytip(app, ui, &__k, "start");
                    if __k.clicked() {
                        app.open_dialog("start", json!({}));
                    }
                }
                if icon_button(ui, Icon::Save, t.text_dim, "Save", vec2(26.0, ch)).clicked()
                // File operations must include the cell the user is still editing (as the File > Save menu item already does).
                && app.commit_edit(0, 0, false, false)
                {
                    app.run_or_alert("file.save", json!({}));
                }
                let can_undo = app.session.active().is_some_and(|d| !d.undo.is_empty());
                let can_redo = app.session.active().is_some_and(|d| !d.redo.is_empty());
                if icon_button(ui, Icon::Undo, if can_undo { t.text_dim } else { t.text_disabled }, "Undo", vec2(26.0, ch)).clicked() && can_undo {
                    app.run_or_alert("edit.undo", json!({}));
                }
                if include_undo_list {
                    let undo_list = icon_button(ui, Icon::Chevron, t.text_dim, "Undo list", vec2(14.0, ch));
                    let undo_list_id = undo_list.id;
                    egui::Popup::menu(&undo_list).show(|ui| title_undo_list_menu(app, ui, Some(undo_list_id)));
                }
                if icon_button(ui, Icon::Redo, if can_redo { t.text_dim } else { t.text_disabled }, "Redo", vec2(26.0, ch)).clicked() && can_redo {
                    app.run_or_alert("edit.redo", json!({}));
                }
                let more = icon_button(ui, Icon::More, t.text_dim, "More commands", vec2(26.0, ch));
                let more_id = more.id;
                let more_popup_id = egui::Popup::default_response_id(&more);
                let more_was_open = egui::Popup::is_id_open(ui.ctx(), more_popup_id);
                let more_menu_max_h = {
                    let margin = ui.style().spacing.menu_margin.sum().y;
                    let stroke = ui.style().visuals.window_stroke().width;
                    (crate::ribbon::popup_safe_rect(ui.ctx()).bottom() - more.rect.bottom() - margin - 2.0 * stroke).max(0.0)
                };
                egui::Popup::menu(&more).show(|ui| {
                    if overflow.any() {
                        egui::ScrollArea::vertical()
                            .id_salt("titlebar_more_commands")
                            .max_height(more_menu_max_h)
                            .auto_shrink([true, true])
                            .show(ui, |ui| titlebar_more_commands(app, ui, overflow, more_id));
                    } else {
                        titlebar_more_commands(app, ui, overflow, more_id);
                    }
                });
                if more_was_open && !egui::Popup::is_id_open(ui.ctx(), more_popup_id) && ui.ctx().input(|i| i.key_pressed(egui::Key::Escape)) {
                    ui.ctx().memory_mut(|m| m.request_focus(more_id));
                }
                let left_end = ui.min_rect().right();
                let right = ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    // Where the app owns the frame, the caption's own buttons take the window's
                    // corner; they come first in this right-to-left row.
                    let buttons = chrome::window_buttons(ui, rect);
                    ui.add_space(if buttons > 0.0 { 6.0 } else { 8.0 });
                    // A labelled button where the bar is wide enough; elsewhere the magnifier with
                    // the same localized name (and real shortcut, on macOS) as its tooltip. It is a
                    // button either way: the command palette opens in a dialog, so no text entry is
                    // faked here.
                    let __k = if search_wide {
                        small_button(ui, Icon::Search, &search_text, &search_text, false)
                    } else {
                        icon_button(ui, Icon::Search, t.text_dim, &search_text, vec2(28.0, ch))
                    };
                    control_keytip(app, ui, &__k, "commandSearch");
                    if __k.clicked() {
                        app.open_dialog("commandSearch", json!({}));
                    }
                    if include_share {
                        let share = if compact {
                            icon_button(ui, Icon::Share, t.text_dim, "Share", vec2(28.0, ch))
                        } else {
                            small_button(ui, Icon::Share, "Share", "Share: export or save a copy", true)
                        };
                        let share_id = share.id;
                        egui::Popup::menu(&share).show(|ui| title_share_menu(app, ui, Some(share_id)));
                    }
                    if include_comments {
                        let __k = icon_button(ui, Icon::Comment, t.text_dim, "Comments", vec2(28.0, ch));
                        control_keytip(app, ui, &__k, "comments");
                        if __k.clicked() {
                            app.open_dialog("comments", json!({}));
                        }
                    }
                    if include_dark_mode {
                        // Quick light/dark switch (#194); right-click offers System as well. The same
                        // choice lives in File › Display theme and the View tab.
                        let lang = app.ui.language;
                        let theme = icon_button(ui, Icon::Appearance, t.text_dim, "Dark Mode", vec2(28.0, 26.0));
                        let dark = ui.ctx().theme() == egui::Theme::Dark;
                        theme.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, dark, lang.tr("Dark Mode")));
                        if theme.clicked() {
                            act(app, "view.darkMode", json!({}));
                        }
                        theme.context_menu(|ui| theme_choices(app, ui));
                    }
                    ui.min_rect().left()
                });
                // The workbook's name, centred and cut with "…" so it never runs under the controls
                // on either side. Where the system caption carries the name already (Windows) the
                // strip leaves it out: the same title twice in two rows is what #170 was about.
                if !chrome::host().caption_title {
                    let title = app.session.active().map(|d| d.display_title()).unwrap_or_default();
                    let dirty = app.session.active().is_some_and(|d| d.is_dirty());
                    let max_w = title_max_width(rect.center().x, left_end, right.inner);
                    paint_title(ui, rect.center(), &title, dirty, max_w, t.text);
                }
            });
        });
    // The panel's response is the outer rect the frame actually drew, including any margin or
    // border; floating surfaces read this rather than assuming a platform's title-bar height.
    let ctx = ui.ctx().clone();
    let stamp = ctx.cumulative_frame_nr();
    let id = title_bar_bottom_id(&ctx);
    let bottom = bar.response.rect.bottom();
    ctx.data_mut(|d| d.insert_temp(id, (stamp, bottom)));
}

/// Lay out the title truncated to fit `max_w` together with the unsaved marker (when `dirty`).
fn title_galleys(
    painter: &egui::Painter,
    title: &str,
    dirty: bool,
    max_w: f32,
    color: Color32,
) -> (std::sync::Arc<egui::Galley>, Option<std::sync::Arc<egui::Galley>>) {
    let font = theme::ui_bold(13.0);
    let empty = || painter.layout_no_wrap(String::new(), font.clone(), color);
    if max_w <= 0.0 {
        return (empty(), None);
    }
    let layout_title = |budget: f32| {
        let mut job = egui::text::LayoutJob::simple_singleline(title.to_string(), font.clone(), color);
        job.wrap = egui::text::TextWrapping::truncate_at_width(budget.max(0.0));
        painter.layout_job(job)
    };
    let has_text =
        |galley: &egui::Galley| galley.rows.iter().flat_map(|row| row.glyphs.iter()).any(|glyph| glyph.chr != '…' && !glyph.chr.is_whitespace());
    let dot = dirty.then(|| painter.layout_no_wrap(" •".to_string(), font.clone(), color));
    let dot_w = dot.as_ref().map_or(0.0, |g| g.size().x);
    let title_budget = if dot.is_some() { (max_w - dot_w).max(0.0) } else { max_w };
    let with_dot = layout_title(title_budget);
    let with_dot_total = with_dot.size().x + dot_w;
    if has_text(&with_dot) && with_dot_total <= max_w + 0.5 {
        return (with_dot, dot);
    }
    if dot.is_some() && dot_w <= max_w + 0.5 {
        return (empty(), dot);
    }
    let title_only = layout_title(max_w);
    if has_text(&title_only) && title_only.size().x <= max_w + 0.5 {
        return (title_only, None);
    }
    (empty(), None)
}

/// Gap kept between the title and the controls beside it.
const TITLE_GAP: f32 = 12.0;
/// The widest the centred title may be without reaching the controls that end at `left_end` or
/// start at `right_start`.
fn title_max_width(center_x: f32, left_end: f32, right_start: f32) -> f32 {
    let half = (center_x - left_end).min(right_start - center_x) - TITLE_GAP;
    (2.0 * half).max(0.0)
}

/// Paint the workbook title centred on `center`, truncated with "…" to `max_w`. When the title
/// cannot show any real text, keep the unsaved marker only if it fits; never paint outside `max_w`.
fn paint_title(ui: &Ui, center: egui::Pos2, title: &str, dirty: bool, max_w: f32, color: Color32) {
    let (galley, dot) = title_galleys(ui.painter(), title, dirty, max_w, color);
    let galley_w = galley.size().x;
    if galley_w <= 0.0 && dot.is_none() {
        return;
    }
    let dot_w = dot.as_ref().map_or(0.0, |g| g.size().x);
    let w = galley_w + dot_w;
    let left = center.x - w / 2.0;
    let top = center.y - galley.size().y / 2.0;
    if galley_w > 0.0 {
        ui.painter().galley(pos2(left, top), galley, color);
    }
    if let Some(dot) = dot {
        let dot_top = if galley_w > 0.0 { top } else { center.y - dot.size().y / 2.0 };
        ui.painter().galley(pos2(left + galley_w, dot_top), dot, color);
    }
}

/// Heights of the rows under the ribbon that must stay on screen when the window is too short
/// for the band: the formula bar (its two sizes), the status bar, the sheet tabs, and the info
/// bar when a notice is showing. The first three mirror the panels that draw them and the notice
/// row is a transient allowance; the ribbon measures them here because egui lays the top rows out
/// before the bottom rows take their share.
const FORMULA_BAR_H: f32 = 30.0;
const FORMULA_BAR_EXPANDED_H: f32 = 72.0;
const STATUS_BAR_H: f32 = 26.0;
const SHEET_TABS_H: f32 = 32.0;
const NOTICE_BAR_H: f32 = 24.0;

/// One column heading plus one default data row: the least sheet area the expanded band must
/// leave. Both numbers come from the grid's own layout constants, so the automatic collapse can
/// never be what turns the sheet into a band of chrome with no cells at all.
const MIN_SHEET_H: f32 = crate::grid::COL_HEADER_H + cella_engine::model::DEFAULT_ROW_HEIGHT;

/// Whether the expanded ribbon fits in the height left under the title bar with the rows below
/// it still on screen and at least one sheet row still visible. A false answer makes this frame
/// draw only the tab strip: the preference itself is never written, so the band returns as soon
/// as the height does, and a manual collapse remains the user's.
fn expanded_ribbon_fits(ui: &Ui, app: &SheetApp) -> bool {
    let available = ui.available_height();
    if !available.is_finite() {
        return true;
    }
    let mut needed = TABS_H + band::BAND_H + 1.0;
    if app.session.prefs.formula_bar {
        needed += if app.ui.formula_bar_expanded { FORMULA_BAR_EXPANDED_H } else { FORMULA_BAR_H };
    }
    if app.notice.is_some() {
        needed += NOTICE_BAR_H;
    }
    if app.ui.status_bar {
        needed += STATUS_BAR_H;
    }
    needed += SHEET_TABS_H;
    needed += MIN_SHEET_H;
    // A point of slack absorbs panel-border and hairline rounding without moving a window that
    // has room for the actual rows.
    available >= needed + 1.0
}

/// Remember or forget the per-window, non-persisted request that a short-window tab click keeps
/// the floating band visible. Keeping it in egui's temporary data means the saved preference is
/// untouched; it is dropped when the window can hold the band again or the user closes it.
fn set_temporary_band_open(ui: &Ui, id: egui::Id, open: bool) {
    if open {
        ui.ctx().data_mut(|d| d.insert_temp(id, true));
    } else {
        ui.ctx().data_mut(|d| d.remove::<bool>(id));
    }
}

/// Draw one ribbon band into `area`: the normal expanded ribbon calls this inside its panel,
/// and the short-window temporary view calls it from a floating Area of the same size. Sharing
/// the body keeps controls, scrolling, menus and keytips identical while only the panel version
/// takes layout height.
fn ribbon_band(app: &mut SheetApp, ui: &mut Ui, area: Rect, t: &Tokens) {
    // The tools' own surface, on the backplate: the title and tab strip stay cool blue-gray
    // while the band beneath them is the lighter tool layer.
    ui.painter().rect_filled(area, 0.0, t.ribbon);
    ui.painter().line_segment([pos2(area.left(), area.bottom().floor()), pos2(area.right(), area.bottom().floor())], Stroke::new(1.0, t.separator));
    let tab = app.ui.ribbon_tab.clone();
    // A band wider than the window scrolls sideways, the way WPS's does: every control
    // keeps its size, the band is clipped at the edges, and a chevron on each side that
    // has more content moves it one page at a time, starting on a control's own edge so a
    // page never cuts a control in half. A `»` menu that re-laid the band out in a popup
    // made the commands jump between two layouts; a scroll keeps one.
    // The band publishes its measurement under the tab's own key, so the paper view's band
    // (drawn later in the frame) cannot overwrite the ribbon's.
    let band_key = egui::Id::unique("ribbon_band_key");
    ui.ctx().data_mut(|d| d.insert_temp(band_key, tab.clone()));
    // Armed keytips are the keyboard's map of the tab: while they are up the band hides
    // nothing, so a brace of letters can reach and show a command the first page cut off.
    // The action frame is included: `finish` clears the prefix as it hands the action over,
    // and the control that receives it (HFS, a menu) must still be rendered and enabled.
    let invoke_pending = app.ui.keytip_invoke.is_some();
    let armed = app.keytips.prefix().is_some() || invoke_pending;
    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique("ribbon_keytips_armed"), armed));
    // Whether the band overflows is the ribbon's own measure (content versus viewport), not
    // the band's guess: a band that fits must not reserve the rail. Last frame's answer is
    // the one the band can act on, because this frame's width is only known after layout.
    // The band has to know the real viewport (left, width) and whether the band is
    // scrolled: its clip rect is not the window. Last frame's numbers are the ones it can
    // act on, because this frame's width is only known after layout.
    let view_key = egui::Id::unique(("ribbon_view", tab.as_str()));
    let last_view: Option<(f32, f32, bool)> = ui.ctx().data(|d| d.get_temp(view_key));
    let band_view = egui::Id::unique("ribbon_band_view");
    ui.ctx().data_mut(|d| d.insert_temp(band_view, last_view));
    let overflow_key = egui::Id::unique(("ribbon_overflow", tab.as_str()));
    let overflow: bool = ui.ctx().data(|d| d.get_temp(overflow_key).unwrap_or(false));
    let band_overflow = egui::Id::unique("ribbon_band_overflow");
    ui.ctx().data_mut(|d| d.insert_temp(band_overflow, overflow));
    let scroll_key = egui::Id::unique(("ribbon_scroll", tab.as_str()));
    let mut offset: f32 = ui.ctx().data(|d| d.get_temp(scroll_key).unwrap_or(0.0));
    // A keytip that lands on a control brings the band back to its first page: the fields a
    // sequence reaches (font size, table name) live there, and a control focused off the
    // page would take the keystrokes with nothing on screen to show for it.
    if invoke_pending {
        offset = 0.0;
    }
    let (mut content_w, mut view_w) = (0.0, 0.0);
    ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
        let out = egui::ScrollArea::horizontal()
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .horizontal_scroll_offset(offset)
            .show(ui, |ui| {
                if flat_band(&tab) {
                    tab_content(app, ui);
                } else {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
                        ui.add_space(4.0);
                        tab_content(app, ui);
                    });
                }
            });
        content_w = out.content_size.x;
        view_w = out.inner_rect.width();
        // What the wheel or the trackpad did last frame is the offset this frame starts
        // from, so the chevrons and the wheel never fight over it.
        offset = out.state.clamped_offset().x;
    });
    // The stamp was only for the band's own layout: any later surface falls back to the
    // default slot.
    ui.ctx().data_mut(|d| {
        d.insert_temp(band_key, String::new());
        d.insert_temp(band_overflow, false);
        d.insert_temp(band_view, None::<(f32, f32, bool)>);
        d.insert_temp(view_key, (area.left(), view_w, offset > 0.5));
    });
    let max = (content_w - view_w).max(0.0);
    // The band's natural width, without the rail this frame's flag paid for: comparing the
    // railed width against the viewport would keep the rail alive forever once the window
    // grew, costing a fitting band its last 22 px.
    let content_natural = content_w - if overflow { band::RAIL } else { 0.0 };
    ui.ctx().data_mut(|d| d.insert_temp(overflow_key, content_natural > view_w + 1.0));
    offset = offset.clamp(0.0, max);
    if max > 1.0 {
        let step = (view_w * 0.5).max(120.0);
        // The band publishes where its controls begin, in content coordinates: a page
        // starts on one of those edges rather than a half control in.
        let breaks: Vec<f32> = ui.ctx().data(|d| d.get_temp::<Vec<f32>>(egui::Id::unique(("ribbon_band_breaks", tab.as_str())))).unwrap_or_default();
        // The widest control on the band: two pages must overlap by at least its width, so
        // a control that sits at a page boundary is still whole on one of the two pages.
        let widest: f32 = ui.ctx().data(|d| d.get_temp::<f32>(egui::Id::unique(("ribbon_band_max_cell", tab.as_str())))).unwrap_or(0.0);
        let mut moved = false;
        let chevron = |ui: &mut Ui, left: bool, offset: f32| -> Option<f32> {
            let w = 18.0;
            let r = Rect::from_min_size(
                pos2(if left { area.left() + 2.0 } else { area.right() - w - 2.0 }, area.top() + 4.0),
                vec2(w, area.height() - 8.0),
            );
            let resp = ui.interact(r, egui::Id::unique(("ribbon_scroll_btn", tab.as_str(), left)), egui::Sense::click());
            let hint = if left { "Scroll the ribbon left" } else { "Scroll the ribbon right" };
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, app.ui.language.tr(hint)));
            let hovered = resp.hovered();
            ui.painter().rect_filled(r, 9.0, if hovered { t.hover } else { t.window });
            ui.painter().rect_stroke(r, 9.0, Stroke::new(1.0, t.ribbon_border), egui::StrokeKind::Inside);
            ui.painter().text(
                r.center(),
                Align2::CENTER_CENTER,
                if left { "\u{2039}" } else { "\u{203a}" },
                theme::ui_font(16.0),
                if hovered { t.text } else { t.text_dim },
            );
            resp.clicked().then(|| page_offset(offset, step, view_w, max, widest, &breaks, left))
        };
        if offset > 0.5
            && let Some(next) = chevron(ui, true, offset)
        {
            offset = next;
            moved = true;
        }
        if offset < max - 0.5
            && let Some(next) = chevron(ui, false, offset)
        {
            offset = next;
            moved = true;
        }
        if moved {
            ui.ctx().request_repaint();
        }
    }
    ui.ctx().data_mut(|d| d.insert_temp(scroll_key, offset));
}

/// The short-window tab click opens the band as a floating layer under the tab strip. It paints
/// the same band and takes its own click surface, but gives no height to the bottom rows: the
/// status bar and sheet tabs stay exactly where the collapsed layout put them.
fn temporary_ribbon_band_overlay(app: &mut SheetApp, ui: &mut Ui, band_area: Rect, t: &Tokens) {
    let id = ui.scope_id().with("ribbon_temporary_band_area");
    egui::Area::new(id).order(egui::Order::Middle).movable(false).fixed_pos(band_area.min).default_size(band_area.size()).show(ui.ctx(), |ui| {
        // Clicks on the band's empty surface must not fall through to the sheet it floats above.
        let _ = ui.interact(band_area, id.with("surface"), Sense::click());
        ui.set_min_size(band_area.size());
        ribbon_band(app, ui, band_area, t);
    });
}

pub fn show(app: &mut SheetApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    let fits = expanded_ribbon_fits(ui, app);
    let temporary_id = ui.scope_id().with("ribbon_temporary_band");
    let keytip_hold_id = ui.scope_id().with("ribbon_keytip_band_popup");
    let previous_collapsed_id = ui.scope_id().with("ribbon_previous_collapsed");
    let remembered = ui.ctx().data(|d| d.get_temp::<bool>(temporary_id).unwrap_or(false));
    let keytip_hold = ui.ctx().data(|d| d.get_temp::<bool>(keytip_hold_id).unwrap_or(false));
    let previous_collapsed = ui.ctx().data(|d| d.get_temp::<bool>(previous_collapsed_id));
    let preference_changed = previous_collapsed.is_some_and(|before| before != app.ui.ribbon_collapsed);
    ui.ctx().data_mut(|d| d.insert_temp(previous_collapsed_id, app.ui.ribbon_collapsed));
    // The short-window band is either opened by a tab click (remembered until the user closes
    // it) or reached by a keytip sequence (F10 W B). The keytip view is borrowed only for the
    // frames that need it and must never be saved as a click-opened band. A preference change
    // (view.collapseRibbon / Ctrl+F1) dismisses the clicked temporary view instead of letting it
    // hang on over a collapsed ribbon.
    let keytip_invoked = app.ui.keytip_invoke.is_some();
    let keytip_frame = !fits && !app.ui.ribbon_collapsed && (app.keytips.prefix().is_some_and(|prefix| !prefix.is_empty()) || keytip_invoked);
    let popup_was_open = egui::Popup::is_any_open(ui.ctx());
    let keytip_band = keytip_frame || (keytip_hold && popup_was_open && !fits && !app.ui.ribbon_collapsed);
    let mut click_overlay = remembered && !fits && !preference_changed;
    // A window that cannot hold the expanded band together with the rows below it and one sheet
    // row keeps only the tab strip this frame. This is a layout decision, not a preference
    // change: the tab row, its menus and the expanded preference stay as they were, and the band
    // returns when the height does. A ribbon the user folded by hand is already collapsed and is
    // left exactly that way. In a short window a tab click opens the band as a temporary floating
    // layer instead, so it can move neither the saved preference nor the bottom rows.
    let collapsed = app.ui.ribbon_collapsed || !fits;
    // The tab strip rides the window's backplate; the band below is the white tool surface, no
    // card and no rounded corners, with one hairline against the sheet, as in the reference.
    let h = if collapsed { TABS_H } else { TABS_H + band::BAND_H + 1.0 };
    egui::Panel::top("ribbon")
        .exact_size(h)
        .frame(egui::Frame::NONE.fill(t.window).inner_margin(egui::Margin { left: 6, right: 6, top: 0, bottom: 0 }))
        .show(ui, |ui| {
            // Both rows are clamped to what is actually visible: at the minimum window size the
            // app's content must not lay itself out wider than the window.
            let clip = ui.clip_rect();
            let row_w = ui.available_width().min(clip.right() - ui.cursor().min.x).max(120.0);
            let tabs_rect = Rect::from_min_size(ui.cursor().min, vec2(row_w, TABS_H - 2.0));
            let mut tabs: Vec<&str> = TABS.to_vec();
            let ctx_tabs = contextual_tabs(app);
            tabs.extend(ctx_tabs.iter());
            let tab_font = theme::ui_font(13.5);
            let tab_widths: Vec<f32> = tabs
                .iter()
                .map(|tab| {
                    let label = app.ui.language.tr(tab);
                    ui.painter().layout_no_wrap(label.to_string(), tab_font.clone(), t.text).size().x + TAB_PADDING
                })
                .collect();
            let active_idx = tabs.iter().position(|tab| *tab == app.ui.ribbon_tab.as_str());
            let all_tabs: Vec<usize> = (0..tabs.len()).collect();
            let natural_w = tab_row_width(app.chrome.file_tab, &tab_widths, &all_tabs);
            let overflowing = natural_w > row_w + 0.5;
            let more_w = if overflowing { more_tabs_width(ui) } else { 0.0 };
            let (visible, hidden) = if overflowing {
                let available = row_w - more_w - TAB_GAP;
                let visible = visible_tab_indices(&tab_widths, app.chrome.file_tab, active_idx, available);
                let hidden: Vec<usize> = (0..tabs.len()).filter(|i| !visible.contains(i)).collect();
                (visible, hidden)
            } else {
                (all_tabs, Vec::new())
            };
            ui.scope_builder(egui::UiBuilder::new().max_rect(tabs_rect), |ui| {
                ui.horizontal(|ui| {
                    // A 6 px gap between tabs, 12 px inside each: the strip reads as a row of
                    // words with air between them, not as one long run.
                    ui.spacing_mut().item_spacing.x = TAB_GAP;
                    ui.add_space(TAB_LEADING);
                    if app.chrome.file_tab {
                        file_menu(app, ui);
                    }
                    for &idx in &visible {
                        let Some(&tab) = tabs.get(idx) else { continue };
                        let Some(&tab_w) = tab_widths.get(idx) else { continue };
                        let active = app.ui.ribbon_tab == tab;
                        let contextual = ctx_tabs.contains(&tab);
                        let label = app.ui.language.tr(tab);
                        let tw = (tab_w - TAB_PADDING).max(0.0);
                        let (r, resp) = ui.allocate_exact_size(vec2(tab_w, TAB_HEIGHT), Sense::click());
                        if resp.hovered() && !active {
                            ui.painter().rect_filled(r.shrink2(vec2(0.0, 4.0)), 5.0, t.hover);
                        }
                        let color = if contextual {
                            t.accent
                        } else if active {
                            t.text
                        } else {
                            t.text_dim
                        };
                        ui.painter().text(
                            r.center(),
                            Align2::CENTER_CENTER,
                            label,
                            if active { theme::ui_bold(13.5) } else { tab_font.clone() },
                            color,
                        );
                        if active {
                            // A 2 px rule under the word, the width of the word plus 6: a
                            // marker, not a block.
                            let ul = Rect::from_center_size(pos2(r.center().x, r.bottom() - 4.0), vec2(tw + 6.0, 2.0));
                            ui.painter().rect_filled(ul, 1.0, t.accent);
                        }
                        let name = label.to_string();
                        let enabled = ui.is_enabled();
                        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Tab, enabled, name.clone()));
                        resp.ctx.accesskit_node_builder(resp.id, |node| {
                            node.set_selected(active);
                            node.clear_toggled();
                        });
                        let key_activated = resp.has_focus()
                            && ui.input_mut(|i| {
                                i.consume_key(egui::Modifiers::NONE, egui::Key::Enter) || i.consume_key(egui::Modifiers::NONE, egui::Key::Space)
                            });
                        let activated = resp.clicked() || key_activated;
                        if activated {
                            if fits {
                                if active && !collapsed {
                                    app.ui.ribbon_collapsed = true;
                                } else {
                                    app.ui.ribbon_tab = tab.to_string();
                                    app.ui.ribbon_collapsed = false;
                                }
                            } else if active {
                                click_overlay = !click_overlay;
                            } else {
                                app.ui.ribbon_tab = tab.to_string();
                                click_overlay = true;
                            }
                        }
                        if fits && resp.double_clicked() {
                            app.ui.ribbon_collapsed = !collapsed;
                        }
                        if app.keytips.prefix() == Some("")
                            && let Some(sequence) = keytip_table::tab_sequence(tab)
                        {
                            keytip(app, ui, sequence, pos2(r.center().x, r.bottom() - 1.0));
                        }
                    }
                });
                if !hidden.is_empty() {
                    let more_h = 23.0;
                    let band = Rect::from_min_size(pos2(tabs_rect.left(), tabs_rect.center().y - more_h * 0.5), vec2(tabs_rect.width(), more_h));
                    let mut more_ui = ui.new_child(
                        egui::UiBuilder::new().id_salt("ribbon_more_tabs").max_rect(band).layout(egui::Layout::right_to_left(egui::Align::Center)),
                    );
                    let more = small_button(&mut more_ui, Icon::More, "More tabs", "More tabs", true);
                    let ctx = ui.ctx().clone();
                    let popup_id = egui::Popup::default_response_id(&more);
                    let focus_id = egui::Id::unique(("ribbon_more_tab_nav", ctx.viewport_id()));
                    let was_open = egui::Popup::is_id_open(&ctx, popup_id);
                    let clicked = more.clicked();
                    let (opened_by_arrow, opened_by_enter) = if more.has_focus() {
                        ui.input_mut(|i| {
                            let enter =
                                i.consume_key(egui::Modifiers::NONE, egui::Key::Enter) || i.consume_key(egui::Modifiers::NONE, egui::Key::Space);
                            let arrow = !was_open && i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown);
                            (arrow, enter && !was_open)
                        })
                    } else {
                        (false, false)
                    };
                    let open_by_key = opened_by_arrow || opened_by_enter;
                    // Enter/Space on the focused button is already a primary click, and `Popup::menu`
                    // toggles from that click. Opening here as well would toggle it straight closed.
                    if open_by_key && !clicked {
                        egui::Popup::open_id(&ctx, popup_id);
                    }
                    if clicked || open_by_key {
                        ctx.data_mut(|d| d.remove::<usize>(focus_id));
                    }
                    let labels: Vec<String> = hidden.iter().map(|&i| app.ui.language.tr(tabs[i]).to_string()).collect();
                    let menu_max_h = {
                        let margin = ui.style().spacing.menu_margin.sum().y;
                        let stroke = ui.style().visuals.window_stroke().width;
                        let rows_h = hidden.len() as f32 * crate::widgets::MENU_ROW_HEIGHT;
                        let below = crate::ribbon::popup_safe_rect(ui.ctx()).bottom() - more.rect.bottom() - margin - 2.0 * stroke;
                        rows_h.min(below.max(0.0))
                    };
                    let mut chosen_tab: Option<&str> = None;
                    let more_id = more.id;
                    egui::Popup::menu(&more).show(|ui| {
                        let len = hidden.len();
                        let (home, end, enter) = ui.input_mut(|i| {
                            (
                                i.consume_key(egui::Modifiers::NONE, egui::Key::Home),
                                i.consume_key(egui::Modifiers::NONE, egui::Key::End),
                                i.consume_key(egui::Modifiers::NONE, egui::Key::Enter) || i.consume_key(egui::Modifiers::NONE, egui::Key::Space),
                            )
                        });
                        ui.spacing_mut().item_spacing.y = 0.0;
                        let label_refs: Vec<&str> = labels.iter().map(String::as_str).collect();
                        let content_width = crate::widgets::menu_width(ui, &label_refs, 0.0);
                        let rows_h = hidden.len() as f32 * crate::widgets::MENU_ROW_HEIGHT;
                        let gutter = if rows_h > menu_max_h + 0.5 { ui.style().spacing.scroll.allocated_width() } else { 0.0 };
                        let width = content_width + gutter;
                        ui.set_width(width);
                        let rows: Vec<crate::widgets::MenuRow> = hidden
                            .iter()
                            .enumerate()
                            .filter_map(|(n, &i)| tabs.get(i).map(|tab| crate::widgets::MenuRow::new(label_refs[n], tab)))
                            .collect();
                        let focus_before = ui.ctx().data(|d| d.get_temp::<usize>(focus_id)).filter(|i| *i < len);
                        let mut focused_row: Option<usize> = None;
                        let mut first_row: Option<egui::Id> = None;
                        let mut last_row: Option<egui::Id> = None;
                        let clicked_row = egui::ScrollArea::vertical()
                            .id_salt("ribbon_more_tabs_rows")
                            .max_height(menu_max_h)
                            .max_width(width)
                            .auto_shrink([true, true])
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
                        let focus_target = if home {
                            first_row
                        } else if end {
                            last_row
                        } else if opened_by_enter && focused_row.is_none() {
                            first_row
                        } else {
                            None
                        };
                        if let Some(id) = focus_target {
                            ui.ctx().memory_mut(|m| m.request_focus(id));
                        }
                        ui.ctx().data_mut(|d| match focused_row {
                            Some(i) => {
                                d.insert_temp(focus_id, i);
                            }
                            None => {
                                d.remove::<usize>(focus_id);
                            }
                        });
                        let picked = clicked_row.or_else(|| if enter && len > 0 { Some(focused_row.unwrap_or(0)) } else { None });
                        if let Some(i) = picked.and_then(|i| hidden.get(i).copied()) {
                            chosen_tab = tabs.get(i).copied();
                            ui.close();
                        }
                    });
                    if let Some(tab) = chosen_tab {
                        app.ui.ribbon_tab = tab.to_string();
                        if fits {
                            app.ui.ribbon_collapsed = false;
                        } else {
                            click_overlay = true;
                        }
                    }
                    if chosen_tab.is_some() || (was_open && ctx.input(|i| i.key_pressed(egui::Key::Escape))) {
                        ctx.memory_mut(|m| m.request_focus(more_id));
                    }
                }
            });
            let band_area = Rect::from_min_size(ui.cursor().min, vec2(row_w, band::BAND_H));
            if collapsed {
                // A click on the same tab, a click outside the band and tab row, or Escape closes
                // the click-opened floating band; an open menu first takes its own Escape or
                // click. The keytip view is borrowed and ends with its own menu. None of this
                // writes the saved ribbon preference.
                if click_overlay {
                    let outside_click = !popup_was_open
                        && ui.input(|i| {
                            i.pointer.primary_clicked()
                                && i.pointer.interact_pos().is_some_and(|pos| !band_area.contains(pos) && !tabs_rect.contains(pos))
                        });
                    let escape = !popup_was_open && ui.input(|i| i.key_pressed(egui::Key::Escape));
                    if outside_click || escape {
                        click_overlay = false;
                    }
                }
                if click_overlay || keytip_band {
                    temporary_ribbon_band_overlay(app, ui, band_area, &t);
                }
                return;
            }
            ribbon_band(app, ui, band_area, &t);
        });
    // Keep a keytip-opened band alive only while the popup its control opened is still up. The
    // click-opened band has its own lifetime and is the only one saved across frames.
    let keytip_holding_popup = !fits && !app.ui.ribbon_collapsed && (keytip_invoked || keytip_hold) && egui::Popup::is_any_open(ui.ctx());
    set_temporary_band_open(ui, keytip_hold_id, keytip_holding_popup);
    set_temporary_band_open(ui, temporary_id, !fits && click_overlay);
}

/// The offset a chevron page starts at: a control's left edge, so a page never begins inside a
/// control. `from` is the page the press moves away from, `step` how far one press may travel,
/// `page` the visible width, `max` the furthest offset the band allows, and `breaks` the cells'
/// left edges in content coordinates (sorted). A page never travels further than one viewport
/// minus the chevron's rail, or the content between two pages would never be shown.
fn page_offset(from: f32, step: f32, page: f32, max: f32, widest: f32, breaks: &[f32], left: bool) -> f32 {
    let from = from.clamp(0.0, max);
    if max <= 0.5 {
        return 0.0;
    }
    if breaks.is_empty() {
        // No measurement to snap to yet (the first frame of a tab): move a plain step.
        return if left { (from - step).max(0.0) } else { (from + step).min(max) };
    }
    // Two pages overlap by a whole control plus both rails, so a control at a page boundary is
    // still whole on one of them: nothing the band holds can fall between two pages.
    let reach = (page - 2.0 * band::RAIL - widest.max(0.0)).max(60.0);
    if left {
        let floor = (from - reach).max(0.0);
        if floor <= 0.5 {
            return 0.0;
        }
        // The largest control edge in [floor, from - rail]: the page starts on a control that the
        // page before it was already showing whole.
        breaks
            .iter()
            .copied()
            .filter(|b| *b >= floor - 0.5 && *b <= from - band::RAIL + 0.5)
            .fold(None, |best: Option<f32>, b| Some(best.map_or(b, |a| a.max(b))))
            .unwrap_or(floor)
    } else {
        let cap = (from + step).min(from + reach).min(max);
        if max <= cap + 0.5 {
            return max;
        }
        match breaks
            .iter()
            .copied()
            .filter(|b| *b > from + band::RAIL - 0.5 && *b <= cap + 0.5)
            .fold(None, |best: Option<f32>, b| Some(best.map_or(b, |a| a.max(b))))
        {
            Some(b) => b,
            // The band is inside one control wider than a page: step a plain page rather than
            // make the chevron a dead button.
            None => (from + step).min(max),
        }
    }
}

/// Whether a tab draws the two-row band. Every tab does now, Header & Footer included.
fn flat_band(tab: &str) -> bool {
    matches!(
        tab,
        "Home"
            | "Insert"
            | "Draw"
            | "Page Layout"
            | "Formulas"
            | "Data"
            | "Review"
            | "View"
            | "Automate"
            | "Table Design"
            | "Chart Design"
            | crate::paper_view::TAB
    )
}

/// The tab strip's height: one row of tabs, no rule under it (it and the band are one surface).
const TABS_H: f32 = 34.0;
/// Space before the first tab, between tabs, and inside each tab label.
const TAB_LEADING: f32 = 8.0;
const TAB_GAP: f32 = 6.0;
const TAB_PADDING: f32 = 24.0;
const TAB_HEIGHT: f32 = 30.0;
/// The File button's minimum width, also reserved when measuring the row.
const FILE_TAB_W: f32 = 46.0;

/// The width of the row's left-aligned items: leading space, File when present, then the chosen
/// tab indices with the row's gap between items.
fn tab_row_width(file_tab: bool, widths: &[f32], indices: &[usize]) -> f32 {
    let mut used = TAB_LEADING;
    let mut started = false;
    if file_tab {
        used += FILE_TAB_W;
        started = true;
    }
    for &index in indices {
        if started {
            used += TAB_GAP;
        }
        used += widths.get(index).copied().unwrap_or(0.0);
        started = true;
    }
    used
}

/// The longest original-order prefix that fits beside the More tabs button. The active tab is
/// appended when it lies past the prefix, so File and the current tab always stay in the row and
/// the visible tabs keep their relative order.
fn visible_tab_indices(widths: &[f32], file_tab: bool, active: Option<usize>, available: f32) -> Vec<usize> {
    for prefix_len in (0..=widths.len()).rev() {
        let mut candidate: Vec<usize> = (0..prefix_len).collect();
        if let Some(active) = active
            && active >= prefix_len
        {
            candidate.push(active);
        }
        if tab_row_width(file_tab, widths, &candidate) <= available + 0.5 {
            return candidate;
        }
    }
    Vec::new()
}

/// The width the shared `widgets::small_button` will take for "More tabs", measured before the
/// button is drawn so the left-hand tabs can be chosen without registering the button ahead of
/// them in the Tab order.
fn more_tabs_width(ui: &Ui) -> f32 {
    let label = tr(ui, "More tabs");
    let font = theme::ui_font(12.5);
    let text = ui.painter().layout_no_wrap(label.to_string(), font, Color32::PLACEHOLDER).size().x;
    24.0 + text + 6.0 + 12.0
}

/// The active tab's commands, in one row (or wrapped, in the » popup).
fn tab_content(app: &mut SheetApp, ui: &mut Ui) {
    match app.ui.ribbon_tab.as_str() {
        "Home" => home(app, ui),
        "Insert" => insert(app, ui),
        "Draw" => draw(app, ui),
        "Page Layout" => page_layout(app, ui),
        "Formulas" => formulas(app, ui),
        "Data" => data(app, ui),
        "Review" => review(app, ui),
        "View" => view(app, ui),
        "Automate" => automate(app, ui),
        "Table Design" => table_design(app, ui),
        "Chart Design" => chart_design(app, ui),
        crate::paper_view::TAB => crate::paper_view::ribbon_tab(app, ui),
        _ => home(app, ui),
    }
}

/// The File tab opens the Backstage view (New, Open, Info, Save As, Print, Export, Options…), like
/// Excel's; the ribbon's tab and collapsed state are left as they were for when it closes.
fn file_menu(app: &mut SheetApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    let label = egui::RichText::new(app.ui.language.tr("File")).font(theme::ui_font(13.5)).color(t.accent);
    let file = ui.add(egui::Button::new(label).frame(false).min_size(vec2(FILE_TAB_W, TAB_HEIGHT)));
    if file.clicked() {
        app.open_backstage(crate::backstage::Page::Home);
    }
    if app.keytips.prefix() == Some("")
        && let Some(sequence) = keytip_table::tab_sequence("File")
    {
        keytip(app, ui, sequence, pos2(file.rect.center().x, file.rect.bottom() - 1.0));
    }
}

/// System / Light / Dark, as in the View tab's Display theme box (`view.theme`).
fn theme_choices(app: &mut SheetApp, ui: &mut Ui) {
    let lang = app.ui.language;
    let mode = app.ui.theme_mode();
    for (value, label) in [("system", "System"), ("light", "Light"), ("dark", "Dark")] {
        if ui.radio(mode == value, lang.tr(label)).clicked() {
            act(app, "view.theme", json!({"mode": value}));
            ui.close();
        }
    }
}

fn contextual_tabs(app: &SheetApp) -> Vec<&'static str> {
    let mut v = Vec::new();
    if let Some(d) = app.session.active()
        && let Some(sh) = d.wb.active()
    {
        if sh.table_at(d.selection.active).is_some() {
            v.push("Table Design");
        }
        if app.selected_chart.is_some_and(|id| sh.charts.iter().any(|c| c.id == id)) {
            v.push("Chart Design");
        }
        if app.grid.hf_edit.is_some() {
            v.push(crate::paper_view::TAB);
        }
    }
    v
}

/// Whether a key tip may switch to `tab`: the standard tabs always, a contextual tab only while
/// its context exists (Table Design with a table, Chart Design with a selected chart, Header &
/// Footer while editing one). Excel ignores the keytip rather than opening an empty tab.
pub(crate) fn tab_available(app: &SheetApp, tab: &str) -> bool {
    !matches!(tab, "Table Design" | "Chart Design" | crate::paper_view::TAB) || contextual_tabs(app).contains(&tab)
}

#[allow(dead_code)]
fn unused(_: &Tokens, _: Icon) {
    let _ = icons::GREEN;
}

#[cfg(test)]
mod title_bar_tests {
    use super::*;

    #[test]
    fn mac_title_bar_centres_and_clears_the_traffic_lights() {
        // The lights are centred in the bar, and content keeps the same gap after them.
        let margin = (MAC_TITLE_BAR - MAC_LIGHT) / 2.0;
        let lights_end = MAC_LIGHTS_LEFT + 2.0 * MAC_LIGHT_PITCH + MAC_LIGHT;
        assert_eq!(MAC_CONTENT_LEFT - lights_end, margin);
    }

    #[test]
    fn title_fits_between_the_controls() {
        // Room limited by the nearer side, symmetric about the centre.
        assert_eq!(title_max_width(500.0, 300.0, 900.0), 2.0 * (200.0 - TITLE_GAP));
        assert_eq!(title_max_width(500.0, 100.0, 650.0), 2.0 * (150.0 - TITLE_GAP));
        // Controls overlapping the centre leave no room rather than a negative width.
        assert_eq!(title_max_width(500.0, 520.0, 900.0), 0.0);
    }

    /// Lay out a title in a real egui frame, returning (title text, title width, dot width).
    fn layout_title(title: &str, dirty: bool, max_w: f32) -> (String, f32, f32) {
        let ctx = egui::Context::default();
        ctx.set_fonts(theme::font_definitions());
        let mut out = (String::new(), 0.0, 0.0);
        let mut frame = ctx.run_ui(egui::RawInput::default(), |ui| {
            let (galley, dot) = title_galleys(ui.painter(), title, dirty, max_w, Color32::WHITE);
            // The glyphs actually drawn: `galley.text()` is the untruncated source.
            let shown = galley.rows.iter().flat_map(|r| r.glyphs.iter().map(|g| g.chr)).collect();
            out = (shown, galley.size().x, dot.map_or(0.0, |d| d.size().x));
        });
        frame.textures_delta.clear(); // nothing consumes the atlas in a headless test
        out
    }

    #[test]
    fn long_title_is_truncated_with_an_ellipsis() {
        let long = format!("upload-{}-cleaned (1).xlsx", "3FMyNTYg2gDaANiAAACq20AAAAQMBqug".repeat(4));
        let (text, w, _) = layout_title(&long, false, 300.0);
        assert!(text.ends_with('…'), "truncated title ends with an ellipsis: {text:?}");
        assert!(text.chars().count() < long.chars().count());
        assert!(w <= 300.0, "title stays within its room: {w}");
    }

    #[test]
    fn short_title_is_left_whole() {
        let (text, _, _) = layout_title("Book1.xlsx", false, 300.0);
        assert_eq!(text, "Book1.xlsx");
    }

    #[test]
    fn unsaved_dot_survives_truncation() {
        let long = "a very long workbook name ".repeat(20);
        let (text, w, dot_w) = layout_title(&long, true, 200.0);
        assert!(dot_w > 0.0, "the unsaved marker is laid out");
        assert!(text.ends_with('…'));
        assert!(w + dot_w <= 200.0, "title and marker fit together: {}", w + dot_w);
    }

    #[test]
    fn no_room_draws_nothing_but_does_not_crash() {
        let (text, w, dot_w) = layout_title("Book1.xlsx", true, 0.0);
        assert!(text.is_empty(), "a zero-width slot paints no title glyphs, not even an ellipsis: {text:?}");
        assert!(w <= f32::EPSILON, "a zero-width slot reserves no title width: {w}");
        assert!(dot_w <= f32::EPSILON, "a zero-width slot paints no unsaved dot: {dot_w}");
    }

    #[test]
    fn the_search_entry_is_labelled_only_when_the_bar_is_wide_enough() {
        assert!(!search_entry_wide(1000.0), "the 1000 px window keeps the magnifier and its tooltip");
        assert!(!search_entry_wide(SEARCH_ENTRY_MIN_W - 1.0));
        assert!(search_entry_wide(SEARCH_ENTRY_MIN_W));
        assert!(search_entry_wide(1440.0), "the 1440 px window shows the localized text, icon and shortcut");
    }

    #[test]
    fn the_search_entry_only_shows_a_shortcut_the_app_actually_binds() {
        // Cmd+Shift+P is the macOS native menu's Command Palette accelerator; the other platforms
        // have no such binding, so there is no shortcut to show there.
        assert_eq!(command_search_shortcut(true), Some("⌘⇧P"));
        assert_eq!(command_search_shortcut(false), None);
    }

    #[test]
    fn the_search_entry_is_localized_and_keeps_the_shortcut_inside_the_translated_sentence() {
        use crate::i18n::Language;
        assert_eq!(command_search_text(Language::En, false), "Search commands");
        assert_eq!(command_search_text(Language::En, true), "Search commands (⌘⇧P)");
        assert_eq!(command_search_text(Language::Zh, false), "搜索命令");
        assert_eq!(command_search_text(Language::Zh, true), "搜索命令（⌘⇧P）");
    }
}

#[cfg(test)]
mod page_tests {
    use super::*;

    /// A miniature band: controls a hundred pixels apart, twenty of them.
    fn edges() -> Vec<f32> {
        (0..20).map(|i| i as f32 * 100.0).collect()
    }

    const PAGE: f32 = 1000.0;

    /// The widest control the mini band holds, a hundred pixels.
    const WIDEST: f32 = 100.0;

    #[test]
    fn a_right_page_starts_on_a_control_edge() {
        let edges = edges();
        let next = page_offset(0.0, 500.0, PAGE, 1000.0, WIDEST, &edges, false);
        assert!(edges.contains(&next), "a page starts on a control edge: {next}");
        assert!(next > 0.0, "the chevron moves the band: {next}");
    }

    #[test]
    fn a_page_starts_past_the_rail_and_overlaps_the_one_before() {
        // The step asks for 900 px. A page leaves both rails to the chevrons and overlaps the page
        // before it by the widest control, so whatever sits at the boundary is whole on one of the
        // two pages and nothing falls between them.
        let next = page_offset(0.0, 900.0, PAGE, 4000.0, WIDEST, &edges(), false);
        assert!(next >= band::RAIL - 0.5, "the new page starts past the left rail: {next}");
        assert!(next <= PAGE - 2.0 * band::RAIL - WIDEST + 0.5, "pages overlap by the widest control: {next}");
    }

    #[test]
    fn a_wider_control_shrinks_the_page() {
        let narrow = page_offset(0.0, 900.0, PAGE, 4000.0, 0.0, &edges(), false);
        let wide = page_offset(0.0, 900.0, PAGE, 4000.0, 300.0, &edges(), false);
        assert!(wide < narrow, "a wider control needs more overlap: {wide} vs {narrow}");
    }

    #[test]
    fn the_last_page_is_the_end_and_the_first_is_the_start() {
        assert_eq!(page_offset(700.0, 500.0, PAGE, 1000.0, WIDEST, &edges(), false), 1000.0);
        assert_eq!(page_offset(300.0, 500.0, PAGE, 1000.0, WIDEST, &edges(), true), 0.0);
    }

    #[test]
    fn a_left_page_lands_on_an_edge_too() {
        let edges = edges();
        let next = page_offset(800.0, 500.0, PAGE, 1000.0, WIDEST, &edges, true);
        assert!(next == 0.0 || edges.contains(&next), "a left page starts on a control edge: {next}");
        assert!(next < 800.0, "and it moves back: {next}");
    }

    #[test]
    fn with_no_measured_edges_a_page_moves_a_plain_step() {
        assert_eq!(page_offset(0.0, 300.0, PAGE, 1000.0, 0.0, &[], false), 300.0);
        assert_eq!(page_offset(500.0, 300.0, PAGE, 1000.0, 0.0, &[], true), 200.0);
    }

    #[test]
    fn a_band_that_fits_never_pages() {
        assert_eq!(page_offset(0.0, 500.0, PAGE, 0.0, WIDEST, &edges(), false), 0.0);
    }
}
