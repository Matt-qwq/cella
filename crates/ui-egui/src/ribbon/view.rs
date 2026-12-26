//! The View tab on the band: view modes, what the sheet shows, zoom, windows, and the two
//! settings that belong to the window rather than the workbook.

use super::band::{Band, Cell};
use super::controls::{ComboResult, act, invoke, list_combo, menu_items};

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
        // The three view modes are three big buttons in the reference: an icon over its name,
        // not one big button with two verbs floating beside it on the lower row.
        let breaks =
            g.cell(Cell::new(Icon::PageBreak, "view.pageBreakPreview").label(lang.tr("Page Break Preview")).primary().tip("Page Break Preview"));
        if breaks.clicked() {
            act(app, "view.pageBreakPreview", json!({}));
        }
        let layout = g.cell(Cell::new(Icon::PageLayout, "view.pageLayout").label(lang.tr("Page Layout")).primary().tip("Page Layout"));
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
        // The first cell of the group's lower row: at 640 px the band's first page still shows it,
        // so the F10 W B badge is discoverable. The tip is the label because the band uses one text
        // for the tooltip and the accessible name, and this button must be named "Status Bar".
        let status_bar = g.cell(Cell::new(Icon::Settings, "view.statusBarMenu").row(1).label(lang.tr("Status Bar")).caret());
        let invoked = invoke(app, "view.statusBarMenu");
        crate::tabs::status_menu(g.ui(), app, &status_bar, invoked);
        let heads = g.cell(Cell::new(Icon::Sheet, "view.headings").row(1).label(lang.tr("Headings")).on(flags.1).tip("Headings"));
        if heads.clicked() || invoke(app, "view.headings") {
            act(app, "view.headings", json!({"on": !flags.1}));
        }
        // G: highlight the active cell's visible row and column. The ribbon shows the short name
        // ("Focus Cell" / "行列高亮"); the tooltip/accessible name is the long name ("Highlight
        // Active Row and Column" / "高亮当前行列") as asked by the G design brief.
        let focus = app.focus_crosshair;
        let focus_cell = g.cell(
            Cell::new(Icon::Gridlines, "view.focusCrosshair").row(1).label(lang.tr("Focus Cell")).on(focus).tip("Highlight Active Row and Column"),
        );
        if focus_cell.clicked() || invoke(app, "view.focusCrosshair") {
            act(app, "view.focusCrosshair", json!({"on": !focus}));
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
            ui.spacing_mut().item_spacing.y = 0.0;
            let windows = app.session.windows();
            let active = app.session.active_window();
            // The windows that are showing, as (index, name, current): the menu is a check list,
            // like the status bar's, so the window you are in is ticked.
            let shown: Vec<(usize, String, bool)> = windows
                .iter()
                .enumerate()
                .filter(|(_, (_, w))| !w.hidden)
                .map(|(i, (_, w))| (i, app.window_label(w.id), active == Some(w.id)))
                .collect();
            // Every window hidden leaves an empty list, as it always has: nothing is drawn, so
            // nothing is given a width either.
            if !shown.is_empty() {
                let labels: Vec<&str> = shown.iter().map(|(_, label, _)| label.as_str()).collect();
                // 220 px: the narrowest width a ribbon dropdown is drawn at (controls::menu_items).
                let width = crate::widgets::menu_width(ui, &labels, 220.0);
                ui.set_min_width(width);
                let rows: Vec<crate::widgets::MenuRow> =
                    shown.iter().map(|(_, label, on)| crate::widgets::MenuRow::checked(label, label, *on)).collect();
                if let Some(chosen) = crate::widgets::menu_list(ui, &rows, None, width)
                    && let Some((i, _, _)) = shown.get(chosen)
                {
                    act(app, "window.activate", json!({"index": i}));
                    ui.close();
                }
            }
        });
        let hide = g.cell(Cell::new(Icon::Minus, "view.hideWindow").row(1).label(lang.tr("Hide")).tip("Hide this window; the document stays open"));
        if hide.clicked() || invoke(app, "view.hideWindow") {
            act(app, "view.hideWindow", json!({}));
        }
        let unhide = g.cell(Cell::new(Icon::Plus, "view.unhideWindow").row(1).label(lang.tr("Unhide")).tip("Show a hidden window again"));
        if unhide.clicked() || invoke(app, "view.unhideWindow") {
            act(app, "view.unhideWindow", json!({}));
        }
        let close = g.cell(
            Cell::new(Icon::Close, "view.closeWindow")
                .row(1)
                .label(lang.tr("Close Window"))
                .tip("Close this window (its document closes with the last one)"),
        );
        if close.clicked() || invoke(app, "view.closeWindow") {
            act(app, "view.closeWindow", json!({}));
        }
    });

    // Window settings: the theme, the interface size and the interface language. They are band
    // fields, not stock ComboBoxes: the stock combo stood a different height with a different
    // caret on the same strip.
    band.group(|g| {
        let mode = app.ui.theme_mode();
        let label = match mode {
            "system" => "System",
            "dark" => "Dark",
            _ => "Light",
        };
        let theme = g.cell(Cell::field(lang.tr(label), 96.0, "view.theme"));
        let themes = [("system", lang.tr("System").to_string()), ("light", lang.tr("Light").to_string()), ("dark", lang.tr("Dark").to_string())];
        if let ComboResult::Picked(value) = list_combo(g.ui(), &theme, theme.rect, "theme_band", mode, &themes) {
            act(app, "view.theme", json!({"mode": value}));
        }
        let current = app.ui.interface_scale;
        let text = |v: u16| if v == 100 { lang.tr("Auto").to_string() } else { format!("{v}%") };
        let scale = g.cell(Cell::field(&text(current), 84.0, "view.interfaceScale"));
        let options: Vec<(String, String)> = [100u16, 75, 90, 110, 125, 150, 175, 200].iter().map(|v| (v.to_string(), text(*v))).collect();
        let items: Vec<(&str, String)> = options.iter().map(|(v, d)| (v.as_str(), d.clone())).collect();
        let shown = current.to_string();
        if let ComboResult::Picked(value) = list_combo(g.ui(), &scale, scale.rect, "scale_band", &shown, &items)
            && let Ok(percent) = value.parse::<u16>()
        {
            act(app, "view.interfaceScale", json!({"percent": percent}));
        }
        // The language field spans the two fields above it, on the lower row: both rows of the
        // group then end on the same edge, so the separator has content on both sides.
        let language = g.cell(Cell::field(lang.name(), 180.0, "app.language.set").row(1));
        let languages: Vec<(&str, String)> = crate::i18n::Language::ALL.iter().map(|l| (l.code(), l.name().to_string())).collect();
        if let ComboResult::Picked(value) = list_combo(g.ui(), &language, language.rect, "language_band", lang.code(), &languages) {
            act(app, "app.language.set", json!({"language": value}));
        }
    });

    band.finish();
}
