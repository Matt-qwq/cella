use super::controls::{act, anchor_keytip, checkbox_on, control_keytip, invoke, menu_items, popup_command, sep};
use super::galleries::{paint_table_swatch, table_gallery};

use egui::{Color32, Sense, Stroke, StrokeKind, Ui, vec2};
use serde_json::json;

use crate::SheetApp;
use crate::icons::Icon;
use crate::theme::Tokens;
use crate::widgets::{big_button, icon_button, tr};

pub(super) fn table_design(app: &mut SheetApp, ui: &mut Ui) {
    let Some((tname, header, totals, banded, banded_c, first, last, filter, style)) = app.session.active().and_then(|d| {
        let sh = d.wb.active()?;
        let t = sh.table_at(d.selection.active)?;
        Some((t.name.clone(), t.header_row, t.totals_row, t.banded_rows, t.banded_cols, t.first_col, t.last_col, t.filter_button, t.style.clone()))
    }) else {
        return;
    };
    ui.vertical(|ui| {
        ui.label(egui::RichText::new(crate::widgets::tr(ui, "Table Name:")).small());
        let field = egui::Id::new(("cella.table_name", &tname));
        if let Some(name) = crate::widgets::committed_text(ui, field, &tname, Some(120.0))
            && name != tname
        {
            act(app, "table.rename", json!({"table": tname, "name": name}));
        }
    });
    let __k = big_button(ui, Icon::Table, "Resize\nTable", "Resize Table", false);
    control_keytip(app, ui, &__k, "dialog:tableResize");
    if __k.clicked() {
        app.open_dialog("tableResize", json!({}));
    }
    sep(ui);
    let __k = big_button(ui, Icon::Duplicates, "Remove\nDuplicates", "Remove Duplicates", false);
    control_keytip(app, ui, &__k, "data.removeDuplicates");
    if __k.clicked() {
        act(app, "data.removeDuplicates", json!({}));
    }
    let __k = big_button(ui, Icon::Table, "Convert\nto Range", "Convert to Range", false);
    control_keytip(app, ui, &__k, "table.convertToRange");
    if __k.clicked() {
        act(app, "table.convertToRange", json!({"table": tname}));
    }
    sep(ui);
    let isl = big_button(ui, Icon::Filter, "Insert\nSlicer", "Insert Slicer", false);
    control_keytip(app, ui, &isl, "table.insertSlicer");
    if isl.clicked() {
        act(app, "table.insertSlicer", json!({"table": tname}));
    }
    sep(ui);
    ui.vertical(|ui| {
        for (label, cmd, v) in [
            ("Header Row", "table.headerRow", header && filter),
            ("Total Row", "table.totalRow", totals),
            ("Banded Rows", "table.bandedRows", banded),
        ] {
            let mut on = v;
            let resp = ui.checkbox(&mut on, tr(ui, label));
            control_keytip(app, ui, &resp, cmd);
            if resp.changed() || invoke(app, cmd) {
                act(app, cmd, json!({"table": tname, "on": checkbox_on(resp.changed(), on)}));
            }
        }
    });
    ui.vertical(|ui| {
        for (label, cmd, v) in [
            ("First Column", "table.firstColumn", first),
            ("Last Column", "table.lastColumn", last),
            ("Banded Columns", "table.bandedColumns", banded_c),
        ] {
            let mut on = v;
            let resp = ui.checkbox(&mut on, tr(ui, label));
            control_keytip(app, ui, &resp, cmd);
            if resp.changed() || invoke(app, cmd) {
                act(app, cmd, json!({"table": tname, "on": checkbox_on(resp.changed(), on)}));
            }
        }
    });
    sep(ui);
    table_style_strip(app, ui, &tname, &style);
}

/// The first page of Excel's Table Styles gallery, drawn in the ribbon. The More arrow opens the
/// full gallery (Light, Medium, Dark) as a popup.
const RIBBON_TABLE_STYLES: [&str; 7] =
    ["TableStyleLight1", "TableStyleLight2", "TableStyleLight3", "TableStyleLight4", "TableStyleLight5", "TableStyleLight6", "TableStyleLight7"];

fn table_style_strip(app: &mut SheetApp, ui: &mut Ui, tname: &str, current: &str) {
    let t = Tokens::get(ui.ctx());
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        // Borrow the workbook only while painting; the session must be free for `act` afterwards.
        let clicked = {
            let Some(d) = app.session.active() else { return };
            let wb = &d.wb;
            let mut clicked = None;
            for name in RIBBON_TABLE_STYLES {
                let (r, resp) = ui.allocate_exact_size(vec2(52.0, 40.0), Sense::click());
                paint_table_swatch(ui, r, wb, name);
                if name == current {
                    ui.painter().rect_stroke(r.expand(2.5), 2.0, Stroke::new(2.0, t.accent), StrokeKind::Outside);
                }
                if resp.hovered() {
                    ui.painter().rect_stroke(r.expand(1.0), 2.0, Stroke::new(2.0, Color32::from_rgb(0xE8, 0x7D, 0x2B)), StrokeKind::Outside);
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
        let more = icon_button(ui, Icon::Chevron, t.text_dim, "More Table Styles", vec2(18.0, 40.0));
        anchor_keytip(app, ui, &more, &["table.style"]);
        egui::Popup::menu(&more).show(|ui| table_gallery(app, ui, "table.style"));
    });
}

pub(super) fn chart_design(app: &mut SheetApp, ui: &mut Ui) {
    let Some(id) = app.selected_chart else { return };
    let ae = big_button(ui, Icon::Chart, "Add Chart\nElement", "Add Chart Element", true);
    control_keytip(app, ui, &ae, "chart.addElementMenu");
    egui::Popup::menu(&ae).open_memory(popup_command(invoke(app, "chart.addElementMenu"), ae.clicked())).show(|ui| {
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
    let __k = big_button(ui, Icon::Redo, "Switch\nRow/Column", "Switch Row/Column", false);
    control_keytip(app, ui, &__k, "chart.switchRowColumn");
    if __k.clicked() {
        act(app, "chart.switchRowColumn", json!({"chart": id}));
    }
    let sd = big_button(ui, Icon::Table, "Select\nData", "Select Data", false);
    control_keytip(app, ui, &sd, "dialog:selectData");
    if sd.clicked() {
        app.open_dialog("selectData", json!({"chart": id}));
    }
    let ct = big_button(ui, Icon::ChartBar, "Change\nChart Type", "Change Chart Type", true);
    control_keytip(app, ui, &ct, "chart.changeTypeMenu");
    egui::Popup::menu(&ct).open_memory(popup_command(invoke(app, "chart.changeTypeMenu"), ct.clicked())).show(|ui| {
        for (label, k, s) in [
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
        ] {
            if ui.button(tr(ui, label)).clicked() {
                act(app, "chart.set", json!({"chart": id, "type": k, "subtype": s}));
            }
        }
    });
    let st = big_button(ui, Icon::Save, "Save as\nTemplate", "Save as Template", false);
    if st.clicked() {
        act(app, "chart.saveTemplate", json!({"chart": id}));
    }
    let at = big_button(ui, Icon::Format, "Apply\nTemplate", "Apply Chart Template", false);
    if at.clicked() {
        act(app, "chart.applyTemplate", json!({"chart": id}));
    }
    let fp = big_button(ui, Icon::Settings, "Format\nPane", "Format Chart pane", false);
    control_keytip(app, ui, &fp, "chartFormatPane");
    if fp.clicked() || invoke(app, "chartFormatPane") {
        app.grid.pane = Some("formatChart".into());
    }
    let __k = big_button(ui, Icon::TextBox, "Chart\nTitle", "Edit chart title", false);
    control_keytip(app, ui, &__k, "chartTitle");
    if __k.clicked() || invoke(app, "chartTitle") {
        app.open_dialog("chartTitle", json!({"chart": id}));
    }
    let mc = big_button(ui, Icon::Sheet, "Move\nChart", "Move the chart to a chart sheet of its own, or back onto a worksheet", false);
    control_keytip(app, ui, &mc, "dialog:moveChart");
    // A painted label needs its accessibility name: readers, the control channel and the tests
    // find the button by it. Translated outside the closure, which runs under the context lock.
    let mc_label = tr(ui, "Move Chart");
    mc.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), mc_label));
    if mc.clicked() {
        app.open_dialog("moveChart", json!({"chart": id}));
    }
    let __k = big_button(ui, Icon::Delete, "Delete\nChart", "Delete chart", false);
    control_keytip(app, ui, &__k, "chart.delete");
    if __k.clicked() {
        act(app, "chart.delete", json!({"chart": id}));
        app.selected_chart = None;
    }
}
