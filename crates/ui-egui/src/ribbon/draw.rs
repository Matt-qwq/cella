//! The Draw tab on the band.

use super::band::{Band, Cell};
use super::controls::act;

use egui::Ui;
use serde_json::json;

use crate::SheetApp;
use crate::icons::Icon;
use crate::theme::Tokens;

/// The four pens, as the band's menu offers them: (label, ink colour, width).
const PENS: &[(&str, &str, f32)] =
    &[("Pen\nBlue", "#1F5FC9", 2.0), ("Pen\nBlack", "#000000", 2.0), ("Pen\nRed", "#D13B2F", 2.0), ("Highlighter", "#F2E33A", 12.0)];

pub(super) fn draw(app: &mut SheetApp, ui: &mut Ui) {
    let lang = app.ui.language;
    let prefix = app.keytips.prefix().unwrap_or_default().to_string();
    let mut band = Band::new(ui, &prefix);
    let tool = app.session.draw_tool.clone();
    let colour = app.session.draw_color.clone();

    // The pen, with its colours behind the caret; the rubber and the two tools under it.
    band.group(|g| {
        let pen_on = tool == "pen";
        let tint = cella_engine::model::Color::from_hex(&colour).and_then(|c| c.resolve(&Default::default())).map(crate::theme::color32);
        let (pen, pen_menu) = g.split(Cell::new(Icon::Pen, "draw.pen").label(lang.tr("Pen")).split().on(pen_on).swatch(tint).tip("Pen"));
        if pen.clicked() {
            act(app, "draw.pen", json!({"on": !pen_on, "color": colour, "width": 2.0}));
        }
        egui::Popup::menu(&pen_menu).show(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            // The pens' translations are keyed with a line break ("Pen\nBlue" => "笔\n蓝色"),
            // which a one-line row cannot show: the row's label is that translation flattened to
            // one line, and the English key still gives the row its letter.
            let names: Vec<String> = PENS.iter().map(|(label, _, _)| lang.tr(label).replace('\n', " ")).collect();
            let labels: Vec<&str> = names.iter().map(String::as_str).collect();
            // 220 px: the narrowest width a ribbon dropdown is drawn at (controls::menu_items).
            let width = crate::widgets::menu_width(ui, &labels, 220.0);
            ui.set_min_width(width);
            let rows: Vec<crate::widgets::MenuRow> =
                PENS.iter().zip(&names).map(|((label, _, _), name)| crate::widgets::MenuRow::new(name, label)).collect();
            if let Some(chosen) = crate::widgets::menu_list(ui, &rows, None, width)
                && let Some((_, ink, stroke)) = PENS.get(chosen)
            {
                act(app, "draw.pen", json!({"on": true, "color": ink, "width": stroke}));
                ui.close();
            }
        });
    });

    // The tools: selecting what is on the sheet, the polyline eraser, and ink that becomes a shape.
    band.group(|g| {
        let lasso = g.cell(Cell::new(Icon::Shapes, "draw.lasso").label(lang.tr("Select Objects")).tip("Select and move ink and shapes"));
        if lasso.clicked() {
            act(app, "draw.lasso", json!({}));
        }
        let eraser = g.cell(Cell::new(Icon::Eraser, "draw.eraser").label(lang.tr("Eraser")).on(tool == "eraser").tip("Erase ink strokes"));
        if eraser.clicked() {
            act(app, "draw.eraser", json!({}));
        }
        let to_shape =
            g.cell(Cell::new(Icon::Shapes, "draw.inkToShape").row(1).label(lang.tr("Ink to Shape")).tip("Convert the last ink stroke to a shape"));
        if to_shape.clicked() {
            act(app, "draw.inkToShape", json!({}));
        }
    });

    band.finish();
    let _ = Tokens::get(ui.ctx());
}
