//! The Page Layout tab on the band.

use super::band::{Band, Cell};
use super::controls::{act, invoke, menu_items};

use egui::{Color32, Rect, Ui, pos2, vec2};
use serde_json::json;

use crate::SheetApp;
use crate::i18n::Language;
use crate::icons::Icon;

/// A built-in theme's name as the menu shows it, in the interface language. The serialized
/// name (`themes()`'s own spelling, written to the workbook and taken by `pageLayout.theme`)
/// never changes with the language: only this display text does.
fn theme_label(lang: Language, name: &str) -> &str {
    match name {
        "Craft" => lang.tr("Craft"),
        "Slate" => lang.tr("Slate"),
        "Meadow" => lang.tr("Meadow"),
        "Ember" => lang.tr("Ember"),
        "Ocean" => lang.tr("Ocean"),
        "Orchid" => lang.tr("Orchid"),
        "Graphite" => lang.tr("Graphite"),
        other => lang.tr(other),
    }
}

pub(super) fn page_layout(app: &mut SheetApp, ui: &mut Ui) {
    let lang = app.ui.language;
    let prefix = app.keytips.prefix().unwrap_or_default().to_string();
    let mut band = Band::new(ui, &prefix);
    let sh = app
        .session
        .active()
        .and_then(|d| d.wb.active().map(|s| (s.show_gridlines, s.show_headings, s.print.gridlines, s.print.headings)))
        .unwrap_or((true, true, false, false));

    // Themes and the three page-setup menus.
    band.group(|g| {
        let themes = g.cell(Cell::new(Icon::Theme, "pageLayout.theme").label(lang.tr("Themes")).primary().caret().tip("Themes"));
        egui::Popup::menu(&themes).show(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let themes = cella_engine::cmd::view::themes();
            // Letters come from the serialized English names, so a Chinese menu still
            // answers to the same Latin key as the English one.
            let names: Vec<&str> = themes.iter().map(|(name, _)| *name).collect();
            let labels: Vec<&str> = names.iter().map(|name| theme_label(lang, name)).collect();
            let letters = crate::widgets::menu_letters(&names);
            let typed = crate::widgets::typed_menu_letter(ui);
            // A plain row, plus the strip's own room: the label keeps the same air before the strip
            // that a plain row keeps before its letter, and the strip ends where the widest label
            // of a plain row would, so the letters stay in their column.
            let chip = 12.0_f32;
            let gap = ui.spacing().item_spacing.x;
            let strip = 6.0 * chip + 5.0 * gap;
            // 220 px: the narrowest width a ribbon dropdown is drawn at (controls::menu_items).
            let width = crate::widgets::menu_width(ui, &labels, 220.0) + crate::widgets::MENU_LETTER_ROOM + strip;
            ui.set_min_width(width);
            let enabled = ui.is_enabled();
            for (i, (name, colors)) in themes.iter().enumerate() {
                let accel = letters.get(i).copied().flatten();
                let row = crate::widgets::menu_row(ui, theme_label(lang, name), accel, enabled, false, width);
                let x = row.rect.right() - crate::widgets::MENU_LETTER_RIGHT - crate::widgets::MENU_LETTER_ROOM - strip;
                for (n, c) in colors.iter().skip(4).take(6).enumerate() {
                    let at = Rect::from_min_size(pos2(x + n as f32 * (chip + gap), row.rect.center().y - chip / 2.0), vec2(chip, chip));
                    ui.painter().rect_filled(at, 1.0, Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, *c as u8));
                }
                if row.clicked() || (typed.is_some() && typed == accel) {
                    act(app, "pageLayout.theme", json!({"name": name}));
                    ui.close();
                }
            }
        });
        // Page setup reads as three big buttons, as in the reference: icon over name, one row of
        // labels, so the group does not leave the top row empty over the two verbs.
        let margins = g.cell(Cell::new(Icon::Margins, "pageLayout.margins").label(lang.tr("Margins")).primary().caret().tip("Margins"));
        egui::Popup::menu(&margins).show(|ui| {
            menu_items(
                app,
                ui,
                &[
                    ("Normal", "pageLayout.margins", json!({"preset": "normal"})),
                    ("Wide", "pageLayout.margins", json!({"preset": "wide"})),
                    ("Narrow", "pageLayout.margins", json!({"preset": "narrow"})),
                    ("Custom Margins…", "dialog:pageSetup", json!({})),
                ],
            );
        });
        let orientation =
            g.cell(Cell::new(Icon::Orient, "pageLayout.orientation").label(lang.tr("Orientation")).primary().caret().tip("Page Layout|Orientation"));
        egui::Popup::menu(&orientation).show(|ui| {
            menu_items(
                app,
                ui,
                &[
                    ("Portrait", "pageLayout.orientation", json!({"orientation": "portrait"})),
                    ("Landscape", "pageLayout.orientation", json!({"orientation": "landscape"})),
                ],
            );
        });
    });

    // Paper, what prints, and where the breaks fall.
    band.group(|g| {
        let size = g.cell(Cell::new(Icon::Paper, "pageLayout.size").label(lang.tr("Size")).caret().tip("Paper Size"));
        egui::Popup::menu(&size).show(|ui| {
            // B4/B5/B6 are the JIS sizes Japanese Excel uses; the ISO ones stay selectable by name.
            let items: Vec<(&str, &str, serde_json::Value)> = [
                "Letter",
                "Legal",
                "Tabloid",
                "Executive",
                "A3",
                "A4",
                "A5",
                "A6",
                "B4",
                "B5",
                "B6",
                "Japanese Postcard",
                "Japanese Double Postcard",
                "Japanese Envelope #3",
                "Japanese Envelope #4",
                "Japanese Envelope Kaku #2",
                "Japanese Envelope Kaku #3",
                "B4 (ISO)",
                "B5 (ISO)",
                "B6 (ISO)",
            ]
            .into_iter()
            .map(|p| (p, "pageLayout.size", json!({"paper": p})))
            .collect();
            menu_items(app, ui, &items);
        });
        let area = g.cell(Cell::new(Icon::PrintArea, "pageLayout.printArea").label(lang.tr("Print Area")).caret().tip("Print Area"));
        egui::Popup::menu(&area).show(|ui| {
            menu_items(
                app,
                ui,
                &[("Set Print Area", "pageLayout.printArea", json!({})), ("Clear Print Area", "pageLayout.printArea", json!({"clear": true}))],
            );
        });
        let breaks = g.cell(Cell::new(Icon::PageBreak, "pageLayout.breaks").row(1).label(lang.tr("Breaks")).caret().tip("Page Breaks"));
        egui::Popup::menu(&breaks).show(|ui| {
            menu_items(
                app,
                ui,
                &[
                    ("Insert Page Break", "pageLayout.breaks", json!({"insert": true})),
                    ("Remove Page Break", "pageLayout.breaks", json!({"remove": true})),
                    ("Reset All Page Breaks", "pageLayout.breaks", json!({"reset": true})),
                ],
            );
        });
        let titles = g.cell(Cell::new(Icon::Sheet, "pageLayout.printTitles").row(1).label(lang.tr("Print Titles")).tip("Print Titles"));
        if titles.clicked() {
            app.open_dialog("pageSetup", json!({"tab": "Sheet"}));
        }
    });

    // Sheet options: what shows on screen, and the same choice for the printed page.
    band.group(|g| {
        let grid = g.cell(Cell::new(Icon::Gridlines, "view.gridlines").label(lang.tr("Gridlines")).on(sh.0).tip("View Gridlines"));
        if grid.clicked() || invoke(app, "view.gridlines") {
            act(app, "view.gridlines", json!({"on": !sh.0}));
        }
        let heads = g.cell(Cell::new(Icon::Sheet, "view.headings").label(lang.tr("Headings")).on(sh.1).tip("View Headings"));
        if heads.clicked() || invoke(app, "view.headings") {
            act(app, "view.headings", json!({"on": !sh.1}));
        }
        let print_grid =
            g.cell(Cell::new(Icon::Print, "pageLayout.printGridlines").row(1).label(lang.tr("Print Gridlines")).on(sh.2).tip("Print Gridlines"));
        if print_grid.clicked() || invoke(app, "pageLayout.printGridlines") {
            act(app, "pageLayout.printGridlines", json!({"on": !sh.2}));
        }
        let print_heads =
            g.cell(Cell::new(Icon::Print, "pageLayout.printHeadings").row(1).label(lang.tr("Print Headings")).on(sh.3).tip("Print Headings"));
        if print_heads.clicked() || invoke(app, "pageLayout.printHeadings") {
            act(app, "pageLayout.printHeadings", json!({"on": !sh.3}));
        }
    });

    // A sheet that reads right to left.
    band.group(|g| {
        let rtl = app.session.active().and_then(|d| d.wb.active()).is_some_and(|s| s.right_to_left);
        let cell = g.cell(Cell::new(Icon::SheetRtl, "view.rightToLeft").label(lang.tr("Sheet Right-to-Left")).on(rtl).tip("Sheet Right-to-Left"));
        if cell.clicked() {
            act(app, "view.rightToLeft", json!({"on": !rtl}));
        }
    });

    band.finish();
}
