//! The Formulas tab on the band: the function library, defined names, auditing, calculation.

use super::band::{Band, Cell};
use super::controls::{act, invoke, menu_items, popup_command};

use egui::Ui;
use serde_json::json;

use crate::SheetApp;
use crate::icons::Icon;

pub(super) fn formulas(app: &mut SheetApp, ui: &mut Ui) {
    let lang = app.ui.language;
    let prefix = app.keytips.prefix().unwrap_or_default().to_string();
    let mut band = Band::new(ui, &prefix);

    // Function library: the dialog, and the sum people press all day under it.
    band.group(|g| {
        let insert =
            g.cell(Cell::new(Icon::Function, "dialog:insertFunction").label(lang.tr("Insert Function")).primary().tip("Insert Function (Shift+F3)"));
        if insert.clicked() {
            app.open_dialog("insertFunction", json!({}));
        }
        let sum = g.cell(Cell::new(Icon::Sum, "formulas.autoSum").row(1).label(lang.tr("AutoSum")).tip("AutoSum"));
        if sum.clicked() {
            act(app, "formulas.autoSum", json!({}));
        }
    });

    // The seven categories. Each one is its own icon (they share no glyph), the tooltip names the
    // category, and the menu under it lists its functions.
    band.group(|g| {
        for (row, (icon, cat, cid, tip)) in [
            (0, (Icon::Currency, "Financial", "formulas.financial", "Financial")),
            (0, (Icon::Validation, "Logical", "formulas.logical", "Logical")),
            (0, (Icon::TextBox, "Text", "formulas.text", "Text")),
            (0, (Icon::Calendar, "DateTime", "formulas.dateTime", "Date & Time")),
            (1, (Icon::Search, "Lookup", "formulas.lookup", "Lookup & Reference")),
            (1, (Icon::Sum, "MathTrig", "formulas.mathTrig", "Math & Trig")),
            (1, (Icon::More, "Statistical", "formulas.moreFunctions", "More Functions")),
        ] {
            let cell = g.cell(Cell::new(icon, cid).row(row).caret().tip(tip));
            let forced = invoke(app, cid);
            egui::Popup::menu(&cell).open_memory(popup_command(forced, cell.clicked())).show(|ui| {
                ui.set_max_height(420.0);
                ui.spacing_mut().item_spacing.y = 0.0;
                // The category's functions, in the catalog's order: the name as the formula bar
                // writes it, the catalog's own name (the letter's key) and the function's help.
                let locale = app.ui.language.formula_locale();
                let mut functions: Vec<(String, String, String)> = Vec::new();
                for f in cella_engine::cmd::formulas::function_list() {
                    if f["category"].as_str() == Some(cat)
                        && let Some(n) = f["name"].as_str()
                    {
                        let name =
                            app.session.active().map(|d| crate::formula_locale::completion_name(n, locale, &d.wb, d.wb.active_sheet)).unwrap_or(n);
                        let desc = crate::formula_locale::description(n, locale, app.ui.language).unwrap_or_default();
                        functions.push((name.to_string(), n.to_string(), desc));
                    }
                }
                let keys: Vec<&str> = functions.iter().map(|(_, n, _)| n.as_str()).collect();
                let labels: Vec<&str> = functions.iter().map(|(name, _, _)| name.as_str()).collect();
                let letters = crate::widgets::menu_letters(&keys);
                let typed = crate::widgets::typed_menu_letter(ui);
                // 220 px: the narrowest width a ribbon dropdown is drawn at (controls::menu_items).
                let width = crate::widgets::menu_width(ui, &labels, 220.0);
                ui.set_min_width(width);
                let enabled = ui.is_enabled();
                let mut chosen = None;
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for (i, (name, n, desc)) in functions.iter().enumerate() {
                        let accel = letters.get(i).copied().flatten();
                        let row = crate::widgets::menu_row(ui, name, accel, enabled, false, width);
                        // A function with no help in this language gets no empty tooltip box.
                        let row = if desc.is_empty() { row } else { row.on_hover_text(desc) };
                        if row.clicked() || (typed.is_some() && typed == accel) {
                            chosen = Some(n.clone());
                        }
                    }
                });
                if let Some(n) = chosen {
                    app.run_or_alert("formulas.insertFunction", json!({"name": n}));
                    ui.close();
                }
            });
        }
    });

    // Defined names.
    band.group(|g| {
        let manager = g.cell(Cell::new(Icon::Name, "dialog:nameManager").label(lang.tr("Name Manager")).tip("Name Manager"));
        if manager.clicked() {
            app.open_dialog("nameManager", json!({}));
        }
        let define = g.cell(Cell::new(Icon::Name, "dialog:defineName").label(lang.tr("Define Name")).tip("Define Name"));
        if define.clicked() {
            app.open_dialog("defineName", json!({}));
        }
        let use_in = g.cell(Cell::new(Icon::Function, "formulas.useInFormula").row(1).label(lang.tr("Use in Formula")).caret().tip("Use in Formula"));
        egui::Popup::menu(&use_in).show(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let names: Vec<String> = app.session.active().map(|d| d.wb.names.iter().map(|n| n.name.clone()).collect()).unwrap_or_default();
            // A workbook with no defined names opens an empty list, as it always has: nothing is
            // drawn, so nothing is given a width either.
            if !names.is_empty() {
                let labels: Vec<&str> = names.iter().map(String::as_str).collect();
                // 220 px: the narrowest width a ribbon dropdown is drawn at (controls::menu_items).
                let width = crate::widgets::menu_width(ui, &labels, 220.0);
                ui.set_min_width(width);
                let rows: Vec<crate::widgets::MenuRow> = names.iter().map(|n| crate::widgets::MenuRow::new(n, n)).collect();
                if let Some(chosen) = crate::widgets::menu_list(ui, &rows, None, width)
                    && let Some(n) = names.get(chosen)
                {
                    let cur = app.editor.as_ref().map(|e| e.text.clone()).unwrap_or_else(|| "=".into());
                    app.begin_edit(Some(format!("{cur}{n}")), false);
                    ui.close();
                }
            }
        });
        let from_selection = g
            .cell(Cell::new(Icon::Table, "formulas.createFromSelection").row(1).label(lang.tr("Create from Selection")).tip("Create from Selection"));
        if from_selection.clicked() {
            act(app, "formulas.createFromSelection", json!({}));
        }
    });

    // Auditing: the three arrow commands, then the diagnostics.
    band.group(|g| {
        let precedents = g.cell(Cell::new(Icon::Trace, "formulas.tracePrecedents").label(lang.tr("Trace Precedents")).tip("Trace Precedents"));
        if precedents.clicked()
            && let Ok(r) = app.run("formulas.tracePrecedents", json!({}))
        {
            app.grid.trace = Some(r);
        }
        let dependents = g.cell(Cell::new(Icon::Trace, "formulas.traceDependents").label(lang.tr("Trace Dependents")).tip("Trace Dependents"));
        if dependents.clicked()
            && let Ok(r) = app.run("formulas.traceDependents", json!({}))
        {
            app.grid.trace = Some(r);
        }
        let arrows = g.cell(Cell::new(Icon::Close, "formulas.removeArrows").label(lang.tr("Remove Arrows")).tip("Remove Arrows"));
        if arrows.clicked() {
            app.grid.trace = None;
        }
        let show = g.cell(Cell::new(Icon::Fx, "formulas.showFormulas").label(lang.tr("Show Formulas")).tip("Show Formulas (Ctrl+Backtick)"));
        if show.clicked() {
            act(app, "formulas.showFormulas", json!({}));
        }
        let errors = g.cell(Cell::new(Icon::Validation, "dialog:errorChecking").row(1).label(lang.tr("Error Checking")).tip("Error Checking"));
        if errors.clicked() {
            app.open_dialog("errorChecking", json!({}));
        }
        let evaluate = g.cell(Cell::new(Icon::Calc, "dialog:evaluateFormula").row(1).label(lang.tr("Evaluate Formula")).tip("Evaluate Formula"));
        if evaluate.clicked() {
            app.open_dialog("evaluateFormula", json!({}));
        }
        let watch = g.cell(Cell::new(Icon::Search, "formulas.watchWindow").row(1).label(lang.tr("Watch Window")).tip("Watch Window"));
        if watch.clicked() {
            app.grid.pane = Some("watch".into());
        }
    });

    // Calculation.
    band.group(|g| {
        let options =
            g.cell(Cell::new(Icon::Calc, "formulas.calculationOptions").label(lang.tr("Calculation Options")).caret().tip("Calculation Options"));
        egui::Popup::menu(&options).show(|ui| {
            menu_items(
                app,
                ui,
                &[
                    ("Automatic", "formulas.calculationOptions", json!({"mode": "automatic"})),
                    ("Automatic Except for Data Tables", "formulas.calculationOptions", json!({"mode": "automaticExceptTables"})),
                    ("Manual", "formulas.calculationOptions", json!({"mode": "manual"})),
                ],
            );
        });
        let now = g.cell(Cell::new(Icon::Calc, "formulas.calculateNow").row(1).label(lang.tr("Calculate Now")).tip("Calculate Now (F9)"));
        if now.clicked() {
            act(app, "formulas.calculateNow", json!({}));
        }
        let sheet =
            g.cell(Cell::new(Icon::Sheet, "formulas.calculateSheet").row(1).label(lang.tr("Calculate Sheet")).tip("Calculate Sheet (Shift+F9)"));
        if sheet.clicked() {
            act(app, "formulas.calculateSheet", json!({}));
        }
    });

    band.finish();
}
