//! The contextual tabs (Table Design, Chart Design) on the band.

use super::band::{Band, Cell};
use super::controls::{act, invoke, menu_items, popup_command};
use super::galleries::{paint_table_swatch, table_gallery};

use egui::{Color32, Sense, Stroke, StrokeKind, Ui, vec2};
use serde_json::json;

use crate::SheetApp;
use crate::icons::Icon;
use crate::theme::Tokens;

pub(super) fn table_design(app: &mut SheetApp, ui: &mut Ui) {
    let Some((tname, header, totals, banded, banded_c, first, last, filter, style)) = app.session.active().and_then(|d| {
        let sh = d.wb.active()?;
        let t = sh.table_at(d.selection.active)?;
        Some((t.name.clone(), t.header_row, t.totals_row, t.banded_rows, t.banded_cols, t.first_col, t.last_col, t.filter_button, t.style.clone()))
    }) else {
        return;
    };
    let lang = app.ui.language;
    let prefix = app.keytips.prefix().unwrap_or_default().to_string();
    let mut band = Band::new(ui, &prefix);

    // The table's name, and the two structural actions beside it.
    band.group(|g| {
        g.widget(0, 140.0, |ui, rect| {
            let field = egui::Id::unique("cella.table_name_band");
            if let Some(name) = crate::widgets::committed_text(ui, field, "Table Name", &tname, Some(rect.width() - 8.0))
                && name != tname
            {
                act(app, "table.rename", json!({"table": tname, "name": name}));
            }
        });
        let resize = g.cell(Cell::new(Icon::Table, "dialog:tableResize").row(1).label(lang.tr("Resize Table")).tip("Resize Table"));
        if resize.clicked() {
            app.open_dialog("tableResize", json!({}));
        }
        let range = g.cell(Cell::new(Icon::Table, "table.convertToRange").label(lang.tr("Convert to Range")).tip("Convert to Range"));
        if range.clicked() {
            act(app, "table.convertToRange", json!({"table": tname}));
        }
    });

    // What the table can do.
    band.group(|g| {
        let dup = g.cell(Cell::new(Icon::Duplicates, "data.removeDuplicates").label(lang.tr("Remove Duplicates")).tip("Remove Duplicates"));
        if dup.clicked() {
            act(app, "data.removeDuplicates", json!({}));
        }
        let slicer = g.cell(Cell::new(Icon::Filter, "table.insertSlicer").label(lang.tr("Insert Slicer")).tip("Insert Slicer"));
        if slicer.clicked() {
            act(app, "table.insertSlicer", json!({"table": tname}));
        }
    });

    // The six style options, as toggles.
    band.group(|g| {
        for (row, (label, cmd, on)) in [
            (0, ("Header Row", "table.headerRow", header && filter)),
            (0, ("Total Row", "table.totalRow", totals)),
            (0, ("Banded Rows", "table.bandedRows", banded)),
            (1, ("First Column", "table.firstColumn", first)),
            (1, ("Last Column", "table.lastColumn", last)),
            (1, ("Banded Columns", "table.bandedColumns", banded_c)),
        ] {
            let cell = g.cell(Cell::new(Icon::Table, cmd).row(row).label(lang.tr(label)).on(on).tip(label));
            if cell.clicked() || invoke(app, cmd) {
                act(app, cmd, json!({"table": tname, "on": !on}));
            }
        }
    });

    // The first page of the style gallery, with the full one behind the arrow.
    band.group(|g| {
        g.widget(0, 300.0, |ui, rect| table_style_strip(app, ui, rect, &tname, &style));
    });

    band.finish();
}

// The first page of the table style gallery. The More arrow opens the full one.
const RIBBON_TABLE_STYLES: [&str; 7] =
    ["TableStyleLight1", "TableStyleLight2", "TableStyleLight3", "TableStyleLight4", "TableStyleLight5", "TableStyleLight6", "TableStyleLight7"];

fn table_style_strip(app: &mut SheetApp, ui: &mut Ui, rect: egui::Rect, tname: &str, current: &str) {
    let t = Tokens::get(ui.ctx());
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::left_to_right(egui::Align::Center)));
    child.spacing_mut().item_spacing.x = 3.0;
    // Borrow the workbook only while painting; the session must be free for the command after.
    let clicked = {
        let Some(d) = app.session.active() else { return };
        let wb = &d.wb;
        let mut clicked = None;
        for name in RIBBON_TABLE_STYLES {
            let (r, resp) = child.allocate_exact_size(vec2(30.0, 22.0), Sense::click());
            paint_table_swatch(&child, r, wb, name);
            if name == current {
                child.painter().rect_stroke(r.expand(1.5), 2.0, Stroke::new(2.0, t.accent), StrokeKind::Outside);
            }
            if resp.hovered() {
                child.painter().rect_stroke(r.expand(1.0), 2.0, Stroke::new(2.0, Color32::from_rgb(0xE8, 0x7D, 0x2B)), StrokeKind::Outside);
            }
            if resp.on_hover_text(name).clicked() {
                clicked = Some(name);
            }
        }
        clicked
    };
    if let Some(name) = clicked {
        act(app, "table.style", json!({"table": tname, "style": name}));
    }
    let more = crate::widgets::icon_button(&mut child, Icon::Chevron, t.text_dim, "More Table Styles", vec2(18.0, 22.0));
    egui::Popup::menu(&more).show(|ui| table_gallery(app, ui, "table.style"));
}

pub(super) fn chart_design(app: &mut SheetApp, ui: &mut Ui) {
    let Some(id) = app.selected_chart else { return };
    let lang = app.ui.language;
    let prefix = app.keytips.prefix().unwrap_or_default().to_string();
    let mut band = Band::new(ui, &prefix);

    // What the chart shows.
    band.group(|g| {
        let elements =
            g.cell(Cell::new(Icon::Chart, "chart.addElementMenu").label(lang.tr("Add Chart Element")).primary().caret().tip("Add Chart Element"));
        egui::Popup::menu(&elements).open_memory(popup_command(invoke(app, "chart.addElementMenu"), elements.clicked())).show(|ui| {
            menu_items(
                app,
                ui,
                &[
                    ("Legend: Bottom", "chart.set", json!({"chart": id, "legend": "bottom"})),
                    ("Legend: Right", "chart.set", json!({"chart": id, "legend": "right"})),
                    ("Legend: Top", "chart.set", json!({"chart": id, "legend": "top"})),
                    ("Legend: None", "chart.set", json!({"chart": id, "legend": "none"})),
                    ("-", "", json!(null)),
                    ("Data Labels: Show", "chart.set", json!({"chart": id, "dataLabels": true})),
                    ("Data Labels: None", "chart.set", json!({"chart": id, "dataLabels": false})),
                    ("Gridlines: Show", "chart.set", json!({"chart": id, "gridlines": true})),
                    ("Gridlines: None", "chart.set", json!({"chart": id, "gridlines": false})),
                ],
            );
        });
        let switch = g.cell(Cell::new(Icon::Redo, "chart.switchRowColumn").row(1).label(lang.tr("Switch Row/Column")).tip("Switch Row/Column"));
        if switch.clicked() {
            act(app, "chart.switchRowColumn", json!({"chart": id}));
        }
        let data = g.cell(Cell::new(Icon::Table, "dialog:selectData").row(1).label(lang.tr("Select Data")).tip("Select Data"));
        if data.clicked() {
            app.open_dialog("selectData", json!({"chart": id}));
        }
    });

    // Its type, its title and where it lives.
    band.group(|g| {
        let kind = g.cell(Cell::new(Icon::ChartBar, "chart.changeTypeMenu").label(lang.tr("Change Chart Type")).caret().tip("Change Chart Type"));
        egui::Popup::menu(&kind).open_memory(popup_command(invoke(app, "chart.changeTypeMenu"), kind.clicked())).show(|ui| {
            let items: Vec<(&str, &str, serde_json::Value)> = [
                ("Clustered Column", "column", ""),
                ("Stacked Column", "column", "stacked"),
                ("Bar", "bar", ""),
                ("Line", "line", "markers"),
                ("Area", "area", ""),
                ("Pie", "pie", ""),
                ("Doughnut", "doughnut", ""),
                ("Scatter", "scatter", ""),
                ("Radar", "radar", ""),
                ("Waterfall", "waterfall", ""),
                ("Funnel", "funnel", ""),
                ("Treemap", "treemap", ""),
            ]
            .into_iter()
            .map(|(label, k, s)| (label, "chart.set", json!({"chart": id, "type": k, "subtype": s})))
            .collect();
            menu_items(app, ui, &items);
        });
        let title = g.cell(Cell::new(Icon::TextBox, "chartTitle").row(1).label(lang.tr("Edit chart title")).tip("Edit chart title"));
        if title.clicked() || invoke(app, "chartTitle") {
            app.open_dialog("chartTitle", json!({"chart": id}));
        }
        let pane = g.cell(Cell::new(Icon::Settings, "chartFormatPane").row(1).label(lang.tr("Format Chart pane")).tip("Format Chart pane"));
        if pane.clicked() || invoke(app, "chartFormatPane") {
            app.grid.pane = Some("formatChart".into());
        }
        let move_chart = g.cell(Cell::new(Icon::Sheet, "dialog:moveChart").row(1).label(lang.tr("Move Chart")).tip("Move Chart"));
        if move_chart.clicked() {
            app.open_dialog("moveChart", json!({"chart": id}));
        }
        let save = g.cell(Cell::new(Icon::Save, "chart.saveTemplate").row(1).label(lang.tr("Save as Template")).tip("Save as Template"));
        if save.clicked() {
            act(app, "chart.saveTemplate", json!({"chart": id}));
        }
        let apply = g.cell(Cell::new(Icon::Format, "chart.applyTemplate").row(1).label(lang.tr("Apply Chart Template")).tip("Apply Chart Template"));
        if apply.clicked() {
            act(app, "chart.applyTemplate", json!({"chart": id}));
        }
        let delete = g.cell(Cell::new(Icon::Delete, "chart.delete").row(1).label(lang.tr("Delete chart")).tip("Delete chart"));
        if delete.clicked() {
            act(app, "chart.delete", json!({"chart": id}));
            app.selected_chart = None;
        }
    });

    band.finish();
}
