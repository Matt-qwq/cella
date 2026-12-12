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

pub fn title_bar(app: &mut SheetApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    let ch = TITLE_CONTROL_H;
    // No separator line under the strip: it and the ribbon's tab row are one surface, the way
    // a caption and the Quick Access Toolbar are one row in Excel. The ribbon below keeps its own
    // line against the sheet.
    egui::Panel::top("title_bar").exact_size(TITLE_BAR_H).show_separator_line(false).frame(egui::Frame::NONE.fill(t.window)).show(ui, |ui| {
        let rect = ui.max_rect();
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
            ui.label(egui::RichText::new(app.ui.language.tr("AutoSave")).font(theme::ui_font(12.5)).color(t.text_dim));
            let on = app.ui.autosave;
            let (r, resp) = ui.allocate_exact_size(vec2(30.0, 16.0), Sense::click());
            ui.painter().rect_filled(r, 8.0, if on { t.accent } else { Color32::TRANSPARENT });
            ui.painter().rect_stroke(r, 8.0, Stroke::new(1.0, if on { t.accent } else { t.text_dim }), StrokeKind::Inside);
            let knob = if on { pos2(r.right() - 8.0, r.center().y) } else { pos2(r.left() + 8.0, r.center().y) };
            ui.painter().circle_filled(knob, 5.0, if on { Color32::WHITE } else { t.text_dim });
            if resp.on_hover_text(app.ui.language.tr("AutoSave: save after every change (workbooks saved to a file)")).clicked() {
                app.toggle_autosave();
            }
            ui.add_space(6.0);
            let __k = icon_button(ui, Icon::Home, t.text_dim, "Home", vec2(26.0, ch));
            control_keytip(app, ui, &__k, "start");
            if __k.clicked() {
                app.open_dialog("start", json!({}));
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
            let undo_list = icon_button(ui, Icon::Chevron, t.text_dim, "Undo list", vec2(14.0, ch));
            egui::Popup::menu(&undo_list).show(|ui| {
                let labels: Vec<String> =
                    app.session.active().map(|d| d.undo.iter().rev().take(20).map(|e| e.label.clone()).collect()).unwrap_or_default();
                if labels.is_empty() {
                    ui.label(tr(ui, "Can't Undo"));
                }
                for (i, l) in labels.iter().enumerate() {
                    if ui.button(tr(ui, "Undo {}").replace("{}", l)).clicked() {
                        app.run_or_alert("edit.undo", json!({"steps": i + 1}));
                    }
                }
            });
            if icon_button(ui, Icon::Redo, if can_redo { t.text_dim } else { t.text_disabled }, "Redo", vec2(26.0, ch)).clicked() && can_redo {
                app.run_or_alert("edit.redo", json!({}));
            }
            let more = icon_button(ui, Icon::More, t.text_dim, "More commands", vec2(26.0, ch));
            egui::Popup::menu(&more).show(|ui| {
                for (label, id) in [
                    ("New Workbook", "file.new"),
                    ("Open…", "file.open"),
                    ("Save As…", "file.saveAs"),
                    ("Sort A to Z", "data.sortAscending"),
                    ("Calculate Now", "formulas.calculateNow"),
                ] {
                    if ui.button(tr(ui, label)).clicked() {
                        app.run_or_alert(id, json!({}));
                    }
                }
                if ui.button(tr(ui, "Print…")).clicked() {
                    app.print_now(json!({}));
                }
            });
            let left_end = ui.min_rect().right();
            let right = ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // Where the app owns the frame, the caption's own buttons take the window's
                // corner; they come first in this right-to-left row.
                let buttons = chrome::window_buttons(ui, rect);
                ui.add_space(if buttons > 0.0 { 6.0 } else { 8.0 });
                let __k = icon_button(ui, Icon::Search, t.text_dim, "Search commands", vec2(28.0, ch));
                control_keytip(app, ui, &__k, "commandSearch");
                if __k.clicked() {
                    app.open_dialog("commandSearch", json!({}));
                }
                let share = small_button(ui, Icon::Share, "Share", "Share: export or save a copy", true);
                egui::Popup::menu(&share).show(|ui| {
                    if ui.button(tr(ui, "Export as PDF…")).clicked() {
                        app.run_or_alert("file.exportPdf", json!({}));
                    }
                    for (label, fmt) in
                        [("Save a Copy as Excel Workbook (.xlsx)…", "xlsx"), ("Export as CSV…", "csv"), ("Export as Web Page (.html)…", "html")]
                    {
                        if ui.button(tr(ui, label)).clicked() {
                            app.open_dialog("saveCopy", json!({"format": fmt}));
                        }
                    }
                });
                let __k = icon_button(ui, Icon::Comment, t.text_dim, "Comments", vec2(28.0, ch));
                control_keytip(app, ui, &__k, "comments");
                if __k.clicked() {
                    app.open_dialog("comments", json!({}));
                }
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
    let dot = dirty.then(|| painter.layout_no_wrap(" •".to_string(), font.clone(), color));
    let dot_w = dot.as_ref().map_or(0.0, |g| g.size().x);
    let mut job = egui::text::LayoutJob::simple_singleline(title.to_string(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width((max_w - dot_w).max(0.0));
    (painter.layout_job(job), dot)
}

/// Gap kept between the title and the controls beside it.
const TITLE_GAP: f32 = 12.0;
/// The widest the centred title may be without reaching the controls that end at `left_end` or
/// start at `right_start`.
fn title_max_width(center_x: f32, left_end: f32, right_start: f32) -> f32 {
    let half = (center_x - left_end).min(right_start - center_x) - TITLE_GAP;
    (2.0 * half).max(0.0)
}

/// Paint the workbook title centred on `center`, truncated with "…" to `max_w`. The unsaved
/// marker stays visible however short the title gets.
fn paint_title(ui: &Ui, center: egui::Pos2, title: &str, dirty: bool, max_w: f32, color: Color32) {
    let (galley, dot) = title_galleys(ui.painter(), title, dirty, max_w, color);
    let dot_w = dot.as_ref().map_or(0.0, |g| g.size().x);
    let w = galley.size().x + dot_w;
    let left = center.x - w / 2.0;
    let top = center.y - galley.size().y / 2.0;
    let galley_w = galley.size().x;
    ui.painter().galley(pos2(left, top), galley, color);
    if let Some(dot) = dot {
        ui.painter().galley(pos2(left + galley_w, top), dot, color);
    }
}

pub fn show(app: &mut SheetApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    let collapsed = app.ui.ribbon_collapsed;
    // The tab strip, then one flat band. The band is the window's own surface: no card, no
    // rounded corners, one hairline against the sheet, as in the reference.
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
            ui.scope_builder(egui::UiBuilder::new().max_rect(tabs_rect), |ui| {
                ui.horizontal(|ui| {
                    // A 6 px gap between tabs, 12 px inside each: the strip reads as a row of
                    // words with air between them, not as one long run.
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.add_space(8.0);
                    if app.chrome.file_tab {
                        file_menu(app, ui);
                    }
                    let mut tabs: Vec<&str> = TABS.to_vec();
                    let ctx_tabs = contextual_tabs(app);
                    tabs.extend(ctx_tabs.iter());
                    for tab in tabs {
                        let active = app.ui.ribbon_tab == tab;
                        let contextual = ctx_tabs.contains(&tab);
                        let font = theme::ui_font(13.5);
                        let label = app.ui.language.tr(tab);
                        let tw = ui.painter().layout_no_wrap(label.to_string(), font.clone(), t.text).size().x;
                        let (r, resp) = ui.allocate_exact_size(vec2(tw + 24.0, 30.0), Sense::click());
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
                        ui.painter().text(r.center(), Align2::CENTER_CENTER, label, if active { theme::ui_bold(13.5) } else { font }, color);
                        if active {
                            // A 2 px rule under the word, the width of the word plus 6: a
                            // marker, not a block.
                            let ul = Rect::from_center_size(pos2(r.center().x, r.bottom() - 4.0), vec2(tw + 6.0, 2.0));
                            ui.painter().rect_filled(ul, 1.0, t.accent);
                        }
                        if resp.clicked() {
                            if active && !collapsed {
                                app.ui.ribbon_collapsed = true;
                            } else {
                                app.ui.ribbon_tab = tab.to_string();
                                app.ui.ribbon_collapsed = false;
                            }
                        }
                        if resp.double_clicked() {
                            app.ui.ribbon_collapsed = !collapsed;
                        }
                        if app.keytips.prefix() == Some("")
                            && let Some(sequence) = keytip_table::tab_sequence(tab)
                        {
                            keytip(app, ui, sequence, pos2(r.center().x, r.bottom() - 1.0));
                        }
                    }
                });
            });
            if collapsed {
                return;
            }
            // One band. Tabs that have not moved to the two-row layout yet keep their one-row
            // controls in the same strip, so switching tabs never moves the sheet.
            let area = Rect::from_min_size(ui.cursor().min, vec2(row_w, band::BAND_H));
            ui.painter()
                .line_segment([pos2(area.left(), area.bottom().floor()), pos2(area.right(), area.bottom().floor())], Stroke::new(1.0, t.separator));
            let tab = app.ui.ribbon_tab.clone();
            // A band wider than the window scrolls sideways, the way WPS's does: every control
            // keeps its size, the band is clipped at the edges, and a chevron on each side that
            // has more content moves it by half a window. A `»` menu that re-laid the band out in
            // a popup made the commands jump between two layouts; a scroll keeps one.
            let scroll_key = egui::Id::unique(("ribbon_scroll", tab.as_str()));
            let mut offset: f32 = ui.ctx().data(|d| d.get_temp(scroll_key).unwrap_or(0.0));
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
            let max = (content_w - view_w).max(0.0);
            offset = offset.clamp(0.0, max);
            if max > 1.0 {
                let step = (view_w * 0.5).max(120.0);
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
                    resp.clicked().then(|| if left { (offset - step).max(0.0) } else { (offset + step).min(max) })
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
        });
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
    let file = ui.add(egui::Button::new(label).frame(false).min_size(vec2(46.0, 30.0)));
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
        let (_, w, _) = layout_title("Book1.xlsx", true, 0.0);
        assert!(w <= 20.0, "a zero-width slot leaves at most the ellipsis: {w}");
    }
}
