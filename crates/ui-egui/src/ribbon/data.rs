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

    // The report this tab works on, and the connections behind it: two pair columns, so
    // all four verbs carry their words and both rows share their edges inside the band's
    // usual double-row height. (This group used to be one tall PivotTable cell with three
    // bare icons stranded in the bottom row: nothing to read, and the top row empty.)
    band.group(|g| {
        let ((pivot, _), (queries, _)) = g.pair(
            Cell::new(Icon::PivotTable, "insert.pivotTable").label(lang.tr("PivotTable")).tip("PivotTable"),
            Cell::new(Icon::Table, "data.queriesConnections").row(1).label(lang.tr("Queries & Connections")).tip("Queries & Connections"),
        );
        if pivot.clicked() {
            act(app, "insert.pivotTable", json!({}));
        }
        if queries.clicked() {
            app.grid.pane = Some("queries".into());
        }
        // The workbook's links to other files: listed, not edited (Cella keeps them as written).
        let ((refresh, _), (links, _)) = g.pair(
            Cell::new(Icon::Redo, "data.refreshAll").label(lang.tr("Refresh All")).tip("Refresh All"),
            Cell::new(Icon::Link, "links.list").row(1).label(lang.tr("Edit Links")).tip("Edit Links"),
        );
        if refresh.clicked() {
            act(app, "data.refreshAll", json!({}));
        }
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
        // The two revisit-the-filter icons ride the sort line; Filter and Show All keep the label
        // line under them. The group's two rows then end within one button of each other, instead
        // of the top row stopping at 排序 and the separator hugging the five lower controls.
        let reapply = g.cell(Cell::new(Icon::Redo, "data.reapply").tip("Reapply"));
        if reapply.clicked() {
            act(app, "data.reapply", json!({}));
        }
        let advanced = g.cell(Cell::new(Icon::Filter, "data.advancedFilter").tip("Advanced Filter"));
        if advanced.clicked() {
            app.open_dialog("advancedFilter", json!({}));
        }
        let filtering = app.session.active().and_then(|d| d.wb.active().map(|s| s.autofilter.is_some())).unwrap_or(false);
        let filter = g.cell(Cell::new(Icon::Filter, "data.filter").row(1).label(lang.tr("Filter")).on(filtering).tip("Filter"));
        if filter.clicked() {
            act(app, "data.filter", json!({}));
        }
        let show = g.cell(Cell::new(Icon::Eraser, "data.clearFilter").row(1).label(lang.tr("Show All")).tip("Show All"));
        if show.clicked() {
            act(app, "data.clearFilter", json!({}));
        }
    });

    // Data tools: two rows, one idea per column, so the rows share their edges and no column is
    // left with a wide gap under a narrow button.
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
        let ((flash, _), (sql, _)) = g.pair(
            Cell::new(Icon::FillDown, "edit.flashFill").label(lang.tr("Flash Fill")),
            Cell::new(Icon::Table, "data.sqlQuery").row(1).label(lang.tr("SQL")),
        );
        if flash.clicked() {
            act(app, "edit.flashFill", json!({}));
        }
        if sql.clicked() {
            app.open_dialog("sqlQuery", json!({}));
        }
        let ((dup, _), (validation, validation_menu)) = g.pair(
            Cell::new(Icon::Duplicates, "data.removeDuplicates").label(lang.tr("Duplicates")),
            Cell::new(Icon::Validation, "data.validation").row(1).label(lang.tr("Validation")).split(),
        );
        if dup.clicked() {
            app.open_dialog("removeDuplicates", json!({}));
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
                    // The same dialog, opened on the list rule: a dropdown list is a list rule,
                    // not a second button that does what the first one does.
                    ("Dropdown List…", "data.dropdownList", json!({})),
                    ("Circle Invalid Data", "data.circleInvalid", json!({})),
                    ("Clear Validation", "data.validation", json!({"clear": true})),
                ],
            );
        });
    });

    // What-If: its own group, as in Excel's Data tab, paired with the forecast sheet.
    band.group(|g| {
        let ((_, what_if_menu), (forecast, _)) =
            g.pair(Cell::new(Icon::Calc, "data.goalSeek").label(lang.tr("What-If")).caret(), Cell::new(Icon::ChartLine, "data.forecastSheet").row(1));
        // One popup for the cell: Popup::menu toggles its open state on the click that opened it,
        // so a second show on the same response in the same frame toggled the menu shut again and
        // it flashed for a single frame.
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
