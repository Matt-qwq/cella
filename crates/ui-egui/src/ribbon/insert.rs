//! The Insert tab on the band.

use super::band::{Band, Cell};
use super::controls::{act, invoke, menu_items, popup_command};

use egui::{Sense, Ui, vec2};
use serde_json::json;

use crate::SheetApp;
use crate::icons::{self, Icon};
use crate::theme::Tokens;

pub(super) fn insert(app: &mut SheetApp, ui: &mut Ui) {
    let lang = app.ui.language;
    let prefix = app.keytips.prefix().unwrap_or_default().to_string();
    let mut band = Band::new(ui, &prefix);

    // Tables: the two objects a list becomes.
    band.group(|g| {
        let label = lang.tr("PivotTable");
        let pivot = g.cell(Cell::new(Icon::PivotTable, "insert.pivotTable").label(label).primary().tip("PivotTable"));
        if pivot.clicked() {
            act(app, "insert.pivotTable", json!({}));
        }
        let table = g.cell(Cell::new(Icon::Table, "insert.table").row(1).label(lang.tr("Table")).tip("Table"));
        if table.clicked() {
            act(app, "insert.table", json!({}));
        }
    });

    // Illustrations, and the two text objects that behave like them.
    band.group(|g| {
        let pictures = g.cell(Cell::new(Icon::Picture, "insert.picture").label(lang.tr("Pictures")).caret().tip("Pictures"));
        egui::Popup::menu(&pictures).show(|ui| {
            menu_items(
                app,
                ui,
                &[
                    ("Place in Cell", "dialog:insertPicture", json!({"placement": "cell"})),
                    ("Place over Cells", "dialog:insertPicture", json!({"placement": "overCells"})),
                ],
            );
        });
        let shapes = g.cell(Cell::new(Icon::Shapes, "insert.shape").label(lang.tr("Shapes")).caret().tip("Shapes"));
        egui::Popup::menu(&shapes).show(|ui| {
            menu_items(
                app,
                ui,
                &[
                    ("Rectangle", "insert.shape", json!({"kind": "rectangle"})),
                    ("Rounded Rectangle", "insert.shape", json!({"kind": "roundedRectangle"})),
                    ("Oval", "insert.shape", json!({"kind": "ellipse"})),
                    ("Triangle", "insert.shape", json!({"kind": "triangle"})),
                    ("Line", "insert.shape", json!({"kind": "line"})),
                    ("Arrow", "insert.shape", json!({"kind": "arrow"})),
                    ("Text Box", "insert.shape", json!({"kind": "textBox"})),
                ],
            );
        });
        let icons_cell = g.cell(Cell::new(Icon::Theme, "insert.icons").label(lang.tr("Icons")).caret().tip("Icons"));
        egui::Popup::menu(&icons_cell).show(|ui| {
            ui.set_width(260.0);
            egui::Grid::new("icon_lib").show(ui, |ui| {
                for (i, (name, icon)) in icons::LIBRARY.iter().enumerate() {
                    let (r, resp) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::click());
                    if resp.hovered() {
                        ui.painter().rect_filled(r, 4.0, Tokens::get(ui.ctx()).hover);
                    }
                    icons::paint(ui.painter(), r.shrink(6.0), *icon, Tokens::get(ui.ctx()).text);
                    if resp.on_hover_text(crate::widgets::tr(ui, name)).clicked() {
                        act(app, "insert.icons", json!({"name": name}));
                        ui.close();
                    }
                    if (i + 1) % 6 == 0 {
                        ui.end_row();
                    }
                }
            });
        });
        let text_box = g.cell(Cell::new(Icon::TextBox, "insert.textBox").row(1).label(lang.tr("Text Box")).tip("Text Box"));
        if text_box.clicked() {
            act(app, "insert.textBox", json!({}));
        }
        let wordart = g.cell(Cell::new(Icon::WordArt, "insert.wordArt").row(1).label(lang.tr("WordArt")).caret().tip("WordArt"));
        egui::Popup::menu(&wordart).show(|ui| crate::wordart::gallery(app, ui));
        let symbol = g.cell(Cell::new(Icon::Symbol, "insert.symbol").row(1).label(lang.tr("Symbol")).caret().tip("Symbol"));
        egui::Popup::menu(&symbol).show(|ui| {
            ui.set_width(260.0);
            ui.horizontal_wrapped(|ui| {
                for ch in [
                    "€", "£", "¥", "©", "®", "™", "±", "≠", "≤", "≥", "÷", "×", "∞", "µ", "α", "β", "π", "Σ", "Ω", "°", "•", "…", "→", "←", "↑", "↓",
                    "✓", "★", "½", "¼",
                ] {
                    if ui.button(ch).clicked() {
                        act(app, "insert.symbol", json!({"char": ch}));
                    }
                }
            });
        });
    });

    // Charts: the dialog on top, the six families under it, each one click from its menu.
    band.group(|g| {
        let label = lang.tr("Charts");
        let charts = g.cell(Cell::new(Icon::Chart, "insert.recommendedCharts").label(label).primary().tip("Recommended Charts"));
        if charts.clicked() {
            // Menu-style: with no chart type, run_or_alert opens the Insert Chart dialog.
            act(app, "insert.recommendedCharts", json!({}));
        }
        // Three families on each row, each named beside its glyph like every other control in the
        // band: six bare icons said nothing about what they insert.
        for (n, (icon, tip, cid, subs)) in families().into_iter().enumerate() {
            let cell = g.cell(Cell::new(icon, cid).row(n % 2).label(lang.tr(tip)).caret().tip(tip));
            let forced = invoke(app, cid);
            egui::Popup::menu(&cell).open_memory(popup_command(forced, cell.clicked())).show(|ui| {
                let items: Vec<(&str, &str, serde_json::Value)> =
                    subs.iter().map(|(label, k, s)| (*label, "insert.chart", json!({"type": k, "subtype": s}))).collect();
                menu_items(app, ui, &items);
            });
        }
    });

    // The one-click filters, the sparklines, and the cell control Excel keeps beside them.
    band.group(|g| {
        let slicer = g.cell(Cell::new(Icon::Filter, "insert.slicer").label(lang.tr("Slicer")).tip("Insert a slicer to filter a table"));
        if slicer.clicked() {
            act(app, "insert.slicer", json!({}));
        }
        let sparkline = g.cell(Cell::new(Icon::Sparkline, "insert.sparkline").label(lang.tr("Sparklines")).caret().tip("Sparklines"));
        egui::Popup::menu(&sparkline).show(|ui| {
            menu_items(
                app,
                ui,
                &[
                    ("Line", "dialog:sparkline", json!({"type": "line"})),
                    ("Column", "dialog:sparkline", json!({"type": "column"})),
                    ("Win/Loss", "dialog:sparkline", json!({"type": "winLoss"})),
                ],
            );
        });
        let checkbox =
            g.cell(Cell::new(Icon::Checkbox, "insert.checkbox").row(1).label(lang.tr("Checkbox")).tip("Insert checkboxes in the selected cells"));
        if checkbox.clicked() {
            act(app, "insert.checkbox", json!({}));
        }
    });

    // Links, comments and the header band.
    band.group(|g| {
        let link = g.cell(Cell::new(Icon::Link, "dialog:insertLink").label(lang.tr("Link")).tip("Insert Link"));
        if link.clicked() {
            app.open_dialog("insertLink", json!({}));
        }
        let comment = g.cell(Cell::new(Icon::Comment, "dialog:comment").label(lang.tr("Comment")).tip("New Comment"));
        if comment.clicked() {
            app.open_dialog("comment", json!({"threaded": true}));
        }
        let header = g.cell(Cell::new(Icon::PageLayout, "dialog:headerFooter").row(1).label(lang.tr("Header & Footer")).tip("Header & Footer"));
        if header.clicked() {
            // As in Excel: Page Layout view, editing the header in place (the dialog is under Page Setup).
            crate::paper_view::start_editing(app);
        }
    });

    band.finish();
}

/// The chart families and the subtypes under each: (icon, tooltip, menu id, entries).
fn families() -> Vec<(Icon, &'static str, &'static str, Vec<(&'static str, &'static str, &'static str)>)> {
    vec![
        (
            Icon::ChartBar,
            "Column or Bar",
            "insert.chart.column",
            vec![
                ("Clustered Column", "column", ""),
                ("Stacked Column", "column", "stacked"),
                ("100% Stacked Column", "column", "stacked100"),
                ("Clustered Bar", "bar", ""),
                ("Stacked Bar", "bar", "stacked"),
            ],
        ),
        (
            Icon::ChartLine,
            "Line or Area",
            "insert.chart.line",
            vec![
                ("Line", "line", ""),
                ("Line with Markers", "line", "markers"),
                ("Stacked Line", "line", "stacked"),
                ("Area", "area", ""),
                ("Stacked Area", "area", "stacked"),
            ],
        ),
        (Icon::ChartPie, "Pie or Doughnut", "insert.chart.pie", vec![("Pie", "pie", ""), ("Doughnut", "doughnut", "")]),
        (
            Icon::ChartScatter,
            "Scatter or Bubble",
            "insert.chart.scatter",
            vec![("Scatter", "scatter", ""), ("Scatter with Lines", "scatter", "lines"), ("Bubble", "bubble", "")],
        ),
        (Icon::Chart, "Statistic", "insert.chart.statistic", vec![("Histogram", "histogram", ""), ("Box & Whisker", "boxWhisker", "")]),
        (
            Icon::Theme,
            "Hierarchy & more",
            "insert.chart.hierarchy",
            vec![
                ("Treemap", "treemap", ""),
                ("Sunburst", "sunburst", ""),
                ("Waterfall", "waterfall", ""),
                ("Funnel", "funnel", ""),
                ("Radar", "radar", ""),
                ("Stock", "stock", ""),
                ("Combo", "combo", ""),
            ],
        ),
    ]
}
