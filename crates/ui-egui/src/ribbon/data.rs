//! The Data tab on the band: every primary action is its own button, as the reference has it.
//!
//! Owner, 2026-12-02: "人家的东西一点就能用，很高效". A caret is only for variants of the action it
//! sits beside (sort directions, the What-If tools, the validation commands), never for hiding the
//! action itself.

use super::band::{Band, Cell};
use super::controls::{act, menu_items};

use egui::Ui;
use serde_json::json;

use crate::SheetApp;
use crate::icons::Icon;

pub(super) fn data(app: &mut SheetApp, ui: &mut Ui) {
    let lang = app.ui.language;
    let prefix = app.keytips.prefix().unwrap_or_default().to_string();
    let mut band = Band::new(ui, &prefix);

    // The report this tab works on, and the connections behind it.
    band.group(|g| {
        let label = lang.tr("PivotTable");
        let pivot = g.cell(Cell::new(Icon::PivotTable, "insert.pivotTable").label(label).primary().tip("PivotTable"));
        if pivot.clicked() {
            act(app, "insert.pivotTable", json!({}));
        }
        let queries = g.cell(Cell::new(Icon::Table, "data.queriesConnections").row(1).tip("Queries & Connections"));
        if queries.clicked() {
            app.grid.pane = Some("queries".into());
        }
        let refresh = g.cell(Cell::new(Icon::Redo, "data.refreshAll").row(1).tip("Refresh All"));
        if refresh.clicked() {
            act(app, "data.refreshAll", json!({}));
        }
        // The workbook's links to other files: listed, not edited (Cella keeps them as written).
        let links = g.cell(Cell::new(Icon::Link, "links.list").row(1).tip("Edit Links"));
        if links.clicked() {
            app.open_dialog("editLinks", json!({}));
        }
    });

    // Where the data comes from: one click opens the file dialog, which is the only source
    // this tab can take today.
    band.group(|g| {
        // A headline button (icon over its verb), so its label sits on the same line as the
        // PivotTable button beside it instead of floating at the top of the band.
        let get = g.cell(Cell::new(Icon::Folder, "data.getData").label(lang.tr("Get Data")).primary().tip("Get Data"));
        if get.clicked() {
            app.open_dialog("open", json!({}));
        }
    });

    // Sort and filter: the three actions people press here, one click each.
    band.group(|g| {
        // The main half sorts A to Z in one click; the caret lists the other directions.
        let (sort, sort_menu) = g.split(Cell::new(Icon::SortFilter, "data.sortAscending").label(lang.tr("Sort")).split().tip("Sort"));
        if sort.clicked() {
            act(app, "data.sortAscending", json!({}));
        }
        egui::Popup::menu(&sort_menu).show(|ui| {
            menu_items(
                app,
                ui,
                &[
                    ("Sort A to Z", "data.sortAscending", json!({})),
                    ("Sort Z to A", "data.sortDescending", json!({})),
                    ("Custom Sort…", "dialog:sort", json!({})),
                ],
            );
        });
        let filtering = app.session.active().and_then(|d| d.wb.active().map(|s| s.autofilter.is_some())).unwrap_or(false);
        let filter = g.cell(Cell::new(Icon::Filter, "data.filter").row(1).label(lang.tr("Filter")).on(filtering).tip("Filter"));
        if filter.clicked() {
            act(app, "data.filter", json!({}));
        }
        let show = g.cell(Cell::new(Icon::Eraser, "data.clearFilter").row(1).label(lang.tr("Show All")).tip("Show All"));
        if show.clicked() {
            act(app, "data.clearFilter", json!({}));
        }
        let reapply = g.cell(Cell::new(Icon::Redo, "data.reapply").row(1).tip("Reapply"));
        if reapply.clicked() {
            act(app, "data.reapply", json!({}));
        }
        let advanced = g.cell(Cell::new(Icon::Filter, "data.advancedFilter").row(1).tip("Advanced Filter"));
        if advanced.clicked() {
            app.open_dialog("advancedFilter", json!({}));
        }
    });

    // Data tools: two rows of buttons, each column a pair, so the rows share their edges instead
    // of drifting (the reference pairs 排序 over 筛选 the same way).
    band.group(|g| {
        let ((split, _), (compare, _)) = g.pair(
            Cell::new(Icon::TextColumns, "data.textToColumns").label(lang.tr("Split")),
            Cell::new(Icon::Table, "data.compareRanges").row(1).label(lang.tr("Compare")),
        );
        if split.clicked() {
            app.open_dialog("textToColumns", json!({}));
        }
        if compare.clicked() {
            app.open_dialog("compareRanges", json!({}));
        }
        // SQL over the sheets: the join/group/rank a formula makes awkward to write.
        let ((dup, _), (sql, _)) = g.pair(
            Cell::new(Icon::Duplicates, "data.removeDuplicates").label(lang.tr("Duplicates")),
            Cell::new(Icon::Table, "data.sqlQuery").row(1).label(lang.tr("SQL")),
        );
        if dup.clicked() {
            app.open_dialog("removeDuplicates", json!({}));
        }
        if sql.clicked() {
            app.open_dialog("sqlQuery", json!({}));
        }
        let ((flash, _), (validation, validation_menu)) = g.pair(
            Cell::new(Icon::FillDown, "edit.flashFill"),
            Cell::new(Icon::Validation, "data.validation").row(1).label(lang.tr("Validation")).split(),
        );
        if flash.clicked() {
            act(app, "edit.flashFill", json!({}));
        }
        if validation.clicked() {
            app.open_dialog("dataValidation", json!({}));
        }
        egui::Popup::menu(&validation_menu).show(|ui| {
            menu_items(
                app,
                ui,
                &[
                    ("Data Validation…", "dialog:dataValidation", json!({})),
                    ("Circle Invalid Data", "data.circleInvalid", json!({})),
                    ("Clear Validation", "data.validation", json!({"clear": true})),
                ],
            );
        });
        // One click makes the selection a dropdown: the source is asked for in the dialog.
        let dropdown = g.cell(Cell::new(Icon::Filter, "data.dropdownList").row(1).label(lang.tr("Dropdown")).tip("Dropdown List…"));
        if dropdown.clicked() {
            act(app, "data.dropdownList", json!({}));
        }
    });

    // What-If: its own group, as in Excel's Data tab, paired with the forecast sheet.
    band.group(|g| {
        let ((what_if, what_if_menu), (forecast, _)) =
            g.pair(Cell::new(Icon::Calc, "data.goalSeek").label(lang.tr("What-If")).caret(), Cell::new(Icon::ChartLine, "data.forecastSheet").row(1));
        egui::Popup::menu(&what_if_menu).show(|ui| {
            menu_items(
                app,
                ui,
                &[
                    ("Goal Seek…", "dialog:goalSeek", json!({})),
                    ("Scenario Manager…", "data.scenarioManager", json!({})),
                    ("Data Table…", "data.dataTable", json!({})),
                ],
            );
        });
        if what_if.clicked() {
            egui::Popup::menu(&what_if_menu).show(|_| {});
        }
        if forecast.clicked() {
            app.open_dialog("forecastSheet", json!({}));
        }
    });

    // Outline: subtotal and the group controls, the two detail switches beside them.
    band.group(|g| {
        // The headline button of the group, so it stands as tall as its neighbours.
        let subtotal = g.cell(Cell::new(Icon::Subtotal, "data.subtotal").label(lang.tr("Subtotal")).primary().tip("Subtotal"));
        if subtotal.clicked() {
            app.open_dialog("subtotal", json!({}));
        }
        let ((group, _), (ungroup, _)) = g.pair(
            Cell::new(Icon::Group, "data.group").label(lang.tr("Group")),
            Cell::new(Icon::Ungroup, "data.ungroup").row(1).label(lang.tr("Ungroup")),
        );
        if group.clicked() {
            act(app, "data.group", json!({}));
        }
        if ungroup.clicked() {
            act(app, "data.ungroup", json!({}));
        }
        let show = g.cell(Cell::new(Icon::Plus, "data.showDetail").row(1).tip("Show Detail"));
        if show.clicked() {
            act(app, "data.showDetail", json!({}));
        }
        let hide = g.cell(Cell::new(Icon::Minus, "data.hideDetail").row(1).tip("Hide Detail"));
        if hide.clicked() {
            act(app, "data.hideDetail", json!({}));
        }
    });

    // Analysis: the two add-ins Excel keeps at the far end of this tab.
    band.group(|g| {
        let analysis = g.cell(Cell::new(Icon::ChartBar, "dialog:analysisToolPak").label(lang.tr("Analysis")).primary().tip("Data Analysis"));
        if analysis.clicked() {
            app.open_dialog("analysisToolPak", json!({}));
        }
        let solver = g.cell(Cell::new(Icon::Function, "dialog:solver").label(lang.tr("Solver")).primary().tip("Solver"));
        if solver.clicked() {
            app.open_dialog("solver", json!({}));
        }
    });

    band.finish();
}
