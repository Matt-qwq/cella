//! The View tab on the band: view modes, what the sheet shows, zoom, windows, and the two
//! settings that belong to the window rather than the workbook.

use super::band::{Band, Cell};
use super::controls::{act, invoke, menu_items, popup_command};

use egui::Ui;
use serde_json::json;

use crate::SheetApp;
use crate::icons::Icon;

pub(super) fn view(app: &mut SheetApp, ui: &mut Ui) {
    let lang = app.ui.language;
    let prefix = app.keytips.prefix().unwrap_or_default().to_string();
    let mut band = Band::new(ui, &prefix);

    // The three view modes.
    band.group(|g| {
        let normal = g.cell(Cell::new(Icon::Normal, "view.normal").label(lang.tr("Normal")).primary().tip("Normal"));
        if normal.clicked() {
            act(app, "view.normal", json!({}));
        }
        let breaks =
            g.cell(Cell::new(Icon::PageBreak, "view.pageBreakPreview").row(1).label(lang.tr("Page Break Preview")).tip("Page Break Preview"));
        if breaks.clicked() {
            act(app, "view.pageBreakPreview", json!({}));
        }
        let layout = g.cell(Cell::new(Icon::PageLayout, "view.pageLayout").row(1).label(lang.tr("Page Layout")).tip("Page Layout"));
        if layout.clicked() {
            act(app, "view.pageLayout", json!({}));
        }
    });

    // What the sheet shows.
    band.group(|g| {
        let flags = app.session.active().and_then(|d| d.wb.active().map(|s| (s.show_gridlines, s.show_headings))).unwrap_or((true, true));
        let page_layout =
            app.session.active().and_then(|d| d.wb.active().map(|s| s.view == cella_engine::model::SheetViewMode::PageLayout)).unwrap_or(false);
        let ruler = !app.session.hide_ruler;
        let ruler_cell = g.cell(Cell::new(Icon::Margins, "view.ruler").label(lang.tr("Ruler")).on(ruler && page_layout).tip("Ruler"));
        if ruler_cell.clicked() || invoke(app, "view.ruler") {
            act(app, "view.ruler", json!({"on": !ruler}));
        }
        let grid = g.cell(Cell::new(Icon::Gridlines, "view.gridlines").label(lang.tr("Gridlines")).on(flags.0).tip("Gridlines"));
        if grid.clicked() || invoke(app, "view.gridlines") {
            act(app, "view.gridlines", json!({"on": !flags.0}));
        }
        let bar = app.session.prefs.formula_bar;
        let formula_bar = g.cell(Cell::new(Icon::Fx, "view.formulaBar").label(lang.tr("Formula Bar")).on(bar).tip("Formula Bar"));
        if formula_bar.clicked() || invoke(app, "view.formulaBar") {
            act(app, "view.formulaBar", json!({"on": !bar}));
        }
        let heads = g.cell(Cell::new(Icon::Sheet, "view.headings").row(1).label(lang.tr("Headings")).on(flags.1).tip("Headings"));
        if heads.clicked() || invoke(app, "view.headings") {
            act(app, "view.headings", json!({"on": !flags.1}));
        }
        let hc = app.ui.high_contrast;
        let contrast = g.cell(Cell::new(Icon::Appearance, "view.highContrast").row(1).label(lang.tr("High Contrast")).on(hc).tip("High Contrast"));
        if contrast.clicked() || invoke(app, "view.highContrast") {
            act(app, "view.highContrast", json!({"on": !hc}));
        }
    });

    // Zoom.
    band.group(|g| {
        let zoom = g.cell(Cell::new(Icon::Zoom, "dialog:zoom").label(lang.tr("Zoom")).caret().tip("Zoom"));
        if zoom.clicked() {
            app.open_dialog("zoom", json!({}));
        }
        let hundred = g.cell(Cell::new(Icon::Search, "view.zoom").label(lang.tr("100%")).tip("Zoom to 100%"));
        if hundred.clicked() || invoke(app, "view.zoom") {
            act(app, "view.zoom", json!({"percent": 100}));
        }
        let selection = g.cell(Cell::new(Icon::Zoom, "view.zoomToSelection").row(1).label(lang.tr("Zoom to Selection")).tip("Zoom to Selection"));
        if selection.clicked() {
            let r = app.grid.cells_rect.unwrap_or(egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1200.0, 700.0)));
            act(app, "view.zoomToSelection", json!({"viewWidth": r.width(), "viewHeight": r.height()}));
        }
    });

    // Freezing, and the windows the workbook can be open in.
    band.group(|g| {
        let freeze = g.cell(Cell::new(Icon::Freeze, "view.freezePanes").label(lang.tr("Freeze Panes")).caret().tip("Freeze Panes"));
        egui::Popup::menu(&freeze).show(|ui| {
            menu_items(
                app,
                ui,
                &[
                    ("Freeze Panes", "view.freezePanes", json!({})),
                    ("Freeze Top Row", "view.freezeTopRow", json!({})),
                    ("Freeze First Column", "view.freezeFirstColumn", json!({})),
                    ("Unfreeze Panes", "view.unfreezePanes", json!({})),
                ],
            );
        });
        let new = g.cell(Cell::new(Icon::Book, "view.newWindow").label(lang.tr("New Window")).tip("Another window on this workbook"));
        if new.clicked() || invoke(app, "view.newWindow") {
            act(app, "view.newWindow", json!({}));
        }
        let switching =
            g.cell(Cell::new(Icon::SheetList, "view.switchWindows").row(1).label(lang.tr("Switch Windows")).caret().tip("Switch Windows"));
        egui::Popup::menu(&switching).show(|ui| {
            let windows = app.session.windows();
            let active = app.session.active_window();
            for (i, (_, w)) in windows.iter().enumerate() {
                if w.hidden {
                    continue;
                }
                let label = app.window_label(w.id);
                if ui.selectable_label(active == Some(w.id), label).clicked() {
                    act(app, "window.activate", json!({"index": i}));
                }
            }
        });
        let hide = g.cell(Cell::new(Icon::Minus, "view.hideWindow").row(1).tip("Hide this window; the document stays open"));
        if hide.clicked() || invoke(app, "view.hideWindow") {
            act(app, "view.hideWindow", json!({}));
        }
        let unhide = g.cell(Cell::new(Icon::Plus, "view.unhideWindow").row(1).tip("Show a hidden window again"));
        if unhide.clicked() || invoke(app, "view.unhideWindow") {
            act(app, "view.unhideWindow", json!({}));
        }
        let close = g.cell(Cell::new(Icon::Close, "view.closeWindow").row(1).tip("Close this window (its document closes with the last one)"));
        if close.clicked() || invoke(app, "view.closeWindow") {
            act(app, "view.closeWindow", json!({}));
        }
    });

    // Window settings: the theme, the interface size and the interface language.
    band.group(|g| {
        g.widget(0, 96.0, |ui, rect| {
            let mode = app.ui.theme_mode();
            let label = match mode {
                "system" => "System",
                "dark" => "Dark",
                _ => "Light",
            };
            egui::ComboBox::from_id_salt("view_theme_band")
                .width(rect.width() - 8.0)
                .selected_text(egui::RichText::new(lang.tr(label)).font(crate::theme::ui_font(12.0)))
                .show_ui(ui, |ui| {
                    for (value, label) in [("system", "System"), ("light", "Light"), ("dark", "Dark")] {
                        if ui.selectable_label(mode == value, lang.tr(label)).clicked() {
                            act(app, "view.theme", json!({"mode": value}));
                        }
                    }
                });
        });
        g.widget(0, 84.0, |ui, rect| {
            let current = app.ui.interface_scale;
            let text = |v: u16| if v == 100 { lang.tr("Auto").to_string() } else { format!("{v}%") };
            egui::ComboBox::from_id_salt("view_scale_band")
                .width(rect.width() - 8.0)
                .selected_text(egui::RichText::new(text(current)).font(crate::theme::ui_font(12.0)))
                .show_ui(ui, |ui| {
                    for v in [100, 75, 90, 110, 125, 150, 175, 200] {
                        if ui.selectable_label(v == current, text(v)).clicked() {
                            act(app, "view.interfaceScale", json!({"percent": v}));
                        }
                    }
                });
        });
        g.widget(1, 96.0, |ui, rect| {
            egui::ComboBox::from_id_salt("view_language_band")
                .width(rect.width() - 8.0)
                .selected_text(egui::RichText::new(lang.name()).font(crate::theme::ui_font(12.0)))
                .show_ui(ui, |ui| {
                    for l in crate::i18n::Language::ALL {
                        if ui.selectable_label(l == lang, l.name()).clicked() {
                            act(app, "app.language.set", json!({"language": l.code()}));
                        }
                    }
                });
        });
    });

    band.finish();
    let _ = popup_command(false, false);
}
