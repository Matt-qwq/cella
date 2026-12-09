//! The Insert tab on the band.

use super::band::{Band, Cell};
use super::controls::{act, invoke, popup_command};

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
            for (label, placement) in [("Place in Cell", "cell"), ("Place over Cells", "overCells")] {
                if ui.button(crate::widgets::tr(ui, label)).clicked() {
                    app.open_dialog("insertPicture", json!({"placement": placement}));
                    ui.close();
                }
            }
        });
        let shapes = g.cell(Cell::new(Icon::Shapes, "insert.shape").label(lang.tr("Shapes")).caret().tip("Shapes"));
        egui::Popup::menu(&shapes).show(|ui| {
            for (label, kind) in [
                ("Rectangle", "rectangle"),
                ("Rounded Rectangle", "roundedRectangle"),
                ("Oval", "ellipse"),
                ("Triangle", "triangle"),
                ("Line", "line"),
                ("Arrow", "arrow"),
                ("Text Box", "textBox"),
            ] {
                if ui.button(crate::widgets::tr(ui, label)).clicked() {
                    act(app, "insert.shape", json!({"kind": kind}));
                }
            }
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
        // Three families on each row: a row of six bare icons under one label left the top row
        // empty for 200 px and the separator standing beside the lower row alone.
        for (n, (icon, tip, cid, subs)) in families().into_iter().enumerate() {
            let cell = g.cell(Cell::new(icon, cid).row(n % 2).caret().tip(tip));
            let forced = invoke(app, cid);
            egui::Popup::menu(&cell).open_memory(popup_command(forced, cell.clicked())).show(|ui| {
                for (label, k, s) in &subs {
                    if ui.button(crate::widgets::tr(ui, label)).clicked() {
                        act(app, "insert.chart", json!({"type": k, "subtype": s}));
                    }
                }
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
            for (label, kind) in [("Line", "line"), ("Column", "column"), ("Win/Loss", "winLoss")] {
                if ui.button(crate::widgets::tr(ui, label)).clicked() {
                    app.open_dialog("sparkline", json!({"type": kind}));
                }
            }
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
