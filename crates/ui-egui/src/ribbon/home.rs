//! The Home tab, laid out as the WPS-shaped band: two rows, verbs on the controls, carets only
//! for variants of the action next to them.

use super::band::{Band, Cell, Group};
use super::controls::{ComboResult, act, active_style, control_keytip, editable_combo, invoke, list_combo, menu_items, popup_command, theme_colors};
use super::galleries::{cell_style_gallery, table_gallery};

use cella_engine::model::{HAlign, Style, VAlign};
use egui::{Key, Modifiers, Rect, Ui, vec2};
use serde_json::json;

use crate::SheetApp;
use crate::icons::Icon;
use crate::theme;
use crate::widgets::{color_palette, tr};

/// The Accounting Number Format dropdown: label and the code Excel applies for that symbol.
const ACCOUNTING_SYMBOLS: &[(&str, &str)] = &[
    ("$ English (United States)", "_(\"$\"* #,##0.00_);_(\"$\"* \\(#,##0.00\\);_(\"$\"* \"-\"??_);_(@_)"),
    ("£ English (United Kingdom)", "_-[$£-809]* #,##0.00_-;-[$£-809]* #,##0.00_-;_-[$£-809]* \"-\"??_-;_-@_-"),
    ("€ Euro", "_-[$€-x-euro2] * #,##0.00_-;-[$€-x-euro2] * #,##0.00_-;_-[$€-x-euro2] * \"-\"??_-;_-@_-"),
    ("¥ Japanese", "_-[$¥-411]* #,##0_-;-[$¥-411]* #,##0_-;_-[$¥-411]* \"-\"_-;_-@_-"),
    ("¥ Chinese (PRC)", "_-[$¥-804]* #,##0.00_-;-[$¥-804]* #,##0.00_-;_-[$¥-804]* \"-\"??_-;_-@_-"),
    ("₹ English (India)", "_-[$₹-4009]* #,##0.00_-;-[$₹-4009]* #,##0.00_-;_-[$₹-4009]* \"-\"??_-;_-@_-"),
    ("CHF German (Switzerland)", "_-[$CHF-807]* #,##0.00_-;-[$CHF-807]* #,##0.00_-;_-[$CHF-807]* \"-\"??_-;_-@_-"),
    ("Rp Indonesian", "_-[$Rp-421]* #,##0.00_-;-[$Rp-421]* #,##0.00_-;_-[$Rp-421]* \"-\"??_-;_-@_-"),
    ("₩ Korean", "_-[$₩-412]* #,##0_-;-[$₩-412]* #,##0_-;_-[$₩-412]* \"-\"_-;_-@_-"),
    ("R$ Portuguese (Brazil)", "_-[$R$-416]* #,##0.00_-;-[$R$-416]* #,##0.00_-;_-[$R$-416]* \"-\"??_-;_-@_-"),
    ("₽ Russian", "_-[$₽-419]* #,##0.00_-;-[$₽-419]* #,##0.00_-;_-[$₽-419]* \"-\"??_-;_-@_-"),
];

pub(super) fn home(app: &mut SheetApp, ui: &mut Ui) {
    let st = active_style(app);
    let lang = app.ui.language;
    let ctx = ui.ctx().clone();
    let prefix = app.keytips.prefix().unwrap_or_default().to_string();
    let mut band = Band::new(ui, &prefix);

    // Clipboard: the format painter, then paste, with cut and copy beside them — the reference's
    // order.
    band.group(|g| {
        let fp_on = app.session.format_painter.is_some();
        let painter = lang.tr("Format Painter");
        let fp = g.cell(Cell::new(Icon::Brush, "edit.formatPainter").label(painter).primary().on(fp_on).tip("Format Painter"));
        if fp.double_clicked() {
            act(app, "edit.formatPainter", json!({"sticky": true}));
        } else if fp.clicked() {
            if fp_on {
                app.session.format_painter = None;
            } else {
                act(app, "edit.formatPainter", json!({}));
            }
        }
        let label = lang.tr("Paste");
        let paste = g.cell(Cell::new(Icon::Paste, "edit.paste").label(label).primary().caret().tip("Paste"));
        // A keytip-opened menu stays anchored to the button when the pointer click that cancels
        // keytips has already happened.
        let paste_keys = matches!(app.keytips.prefix(), Some("HV" | "E"));
        let anchor_id = paste.id.with("keytip_anchor");
        let paste_secondary_clicked = paste.secondary_clicked();
        let anchored = ui_data_anchor(&ctx, anchor_id, paste_keys, paste_secondary_clicked);
        let mut paste_popup = egui::Popup::context_menu(&paste);
        if anchored {
            paste_popup = paste_popup.anchor(&paste);
        }
        if paste_keys {
            paste_popup = paste_popup.open_memory(egui::SetOpenCommand::Bool(true));
        }
        paste_popup.show(|ui| {
            menu_items(
                app,
                ui,
                &[
                    ("Paste", "edit.paste", json!({})),
                    ("Paste Values", "edit.pasteSpecial", json!({"what": "values"})),
                    ("Paste Formulas", "edit.pasteSpecial", json!({"what": "formulas"})),
                    ("Paste Formatting", "edit.pasteSpecial", json!({"what": "formats"})),
                    ("Transpose", "edit.pasteSpecial", json!({"what": "all", "transpose": true})),
                    ("Paste Link", "edit.pasteSpecial", json!({"what": "all", "link": true})),
                    ("-", "", json!(null)),
                    ("Paste Special…", "dialog:pasteSpecial", json!({})),
                ],
            );
        });
        if paste.clicked() {
            app.paste_from_clipboard();
        }
        // Cut and copy are icons on the top row, as in the reference: they need no label to be
        // recognised, and leaving the second row empty keeps the group narrow.
        if g.cell(Cell::new(Icon::Cut, "edit.cut").tip("Cut")).clicked() {
            app.copy_to_clipboard(&ctx, "edit.cut");
        }
        if g.cell(Cell::new(Icon::Copy, "edit.copy").tip("Copy")).clicked() {
            app.copy_to_clipboard(&ctx, "edit.copy");
        }
    });

    // Font: the two fields on top, the toggles under them.
    band.group(|g| {
        let name = st.font.name.clone();
        let font = g.cell(Cell::field(&name, 168.0, "home.fontName"));
        font_combo(app, g, &font, &name);
        let size_text = if st.font.size.fract() == 0.0 { format!("{}", st.font.size as i32) } else { format!("{}", st.font.size) };
        g.widget(0, 52.0, |ui, rect| size_box(app, ui, rect, &size_text));
        let plus = lang.tr("Increase Font Size");
        if g.cell(Cell::new(Icon::Plus, "home.increaseFontSize").tip(plus)).clicked() {
            act(app, "home.increaseFontSize", json!({}));
        }
        let minus = lang.tr("Decrease Font Size");
        if g.cell(Cell::new(Icon::Minus, "home.decreaseFontSize").tip(minus)).clicked() {
            act(app, "home.decreaseFontSize", json!({}));
        }
        let bold = g.cell(Cell::new(Icon::Bold, "home.bold").row(1).on(st.font.bold).tip("Bold"));
        if bold.clicked() {
            act(app, "home.bold", json!({}));
        }
        let italic = g.cell(Cell::new(Icon::Italic, "home.italic").row(1).on(st.font.italic).tip("Italic"));
        if italic.clicked() {
            act(app, "home.italic", json!({}));
        }
        let underlined = st.font.underline != cella_engine::model::Underline::None;
        let (u, ua) = g.split(Cell::new(Icon::Underline, "home.underline").row(1).split().on(underlined).tip("Underline"));
        if u.clicked() {
            act(app, "home.underline", json!({}));
        }
        egui::Popup::menu(&ua).show(|ui| {
            menu_items(
                app,
                ui,
                &[("Underline", "home.underline", json!({"style": "single"})), ("Double Underline", "home.underline", json!({"style": "double"}))],
            );
        });
        let strike = g.cell(Cell::new(Icon::Strike, "home.strikethrough").row(1).on(st.font.strike).tip("Strikethrough"));
        if strike.clicked() {
            act(app, "home.strikethrough", json!({}));
        }
        let borders_arrow = lang.tr("Border presets");
        let (b, ba) = g.split(Cell::new(Icon::Borders, "home.borders").row(1).split().tip("Borders").arrow(borders_arrow));
        if b.clicked() {
            act(app, "home.borders", json!({"preset": app.grid.last_border.clone()}));
        }
        egui::Popup::menu(&ba).show(|ui| {
            // The presets are a gallery of diagrams, four to a row, the way the reference lays them
            // out: as a column they were fourteen full-width rows, a 640-point list of pictures.
            const PRESETS: [(&str, &str); 14] = [
                ("Bottom Border", "bottom"),
                ("Top Border", "top"),
                ("Left Border", "left"),
                ("Right Border", "right"),
                ("No Border", "none"),
                ("All Borders", "all"),
                ("Outside Borders", "outside"),
                ("Thick Outside Borders", "thickOutside"),
                ("Bottom Double Border", "doubleBottom"),
                ("Thick Bottom Border", "thickBottom"),
                ("Top and Bottom Border", "topBottom"),
                ("Top and Thick Bottom Border", "topThickBottom"),
                ("Top and Double Bottom Border", "topDoubleBottom"),
                ("Inside Borders", "inside"),
            ];
            for row in PRESETS.chunks(4) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                    for (label, preset) in row {
                        if crate::border_preview::preset_cell(ui, label, preset).clicked() {
                            app.grid.last_border = preset.to_string();
                            act(app, "home.borders", json!({"preset": preset}));
                        }
                    }
                });
                ui.add_space(4.0);
            }
            // The presets are a gallery and keep their own rows; the command under them is a menu
            // row like every other dropdown's, as wide as the gallery above it.
            let width = ui.min_rect().width();
            crate::widgets::menu_separator(ui, width);
            if crate::widgets::menu_row(ui, lang.tr("More Borders…"), None, true, false, width).clicked() {
                app.open_dialog("formatCells", json!({"tab": "Border"}));
            }
        });
        let fill = app.grid.last_fill.clone();
        let fill_c = cella_engine::model::Color::from_hex(&fill).and_then(|c| c.resolve(&Default::default())).map(theme::color32);
        let (f, fa) = g.split(Cell::new(Icon::Fill, "home.fillColor").row(1).split().swatch(fill_c).tip("Fill Color"));
        if f.clicked() {
            act(app, "home.fillColor", json!({"color": fill}));
        }
        let forced = invoke(app, "home.fillColor");
        egui::Popup::menu(&fa).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).open_memory(popup_command(forced, fa.clicked())).show(
            |ui| {
                if let Some(c) = color_palette(ui, &theme_colors(app), "No Fill") {
                    // The remembered colour is what the button's main half applies next, so
                    // "No Fill" has to be remembered too.
                    app.grid.last_fill = c.clone();
                    act(app, "home.fillColor", json!({"color": c}));
                    ui.close();
                }
            },
        );
        let fc = app.grid.last_font_color.clone();
        let fc_c = cella_engine::model::Color::from_hex(&fc).and_then(|c| c.resolve(&Default::default())).map(theme::color32);
        let (c, ca) = g.split(Cell::new(Icon::FontColor, "home.fontColor").row(1).split().swatch(fc_c).tip("Font Color"));
        if c.clicked() {
            act(app, "home.fontColor", json!({"color": fc}));
        }
        let forced = invoke(app, "home.fontColor");
        egui::Popup::menu(&ca).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).open_memory(popup_command(forced, ca.clicked())).show(
            |ui| {
                if let Some(c) = color_palette(ui, &theme_colors(app), "Automatic") {
                    app.grid.last_font_color = if c == "none" { "auto".to_string() } else { c.clone() };
                    act(app, "home.fontColor", json!({"color": if c == "none" { "auto".to_string() } else { c }}));
                    ui.close();
                }
            },
        );
        // The reference ends the font row with the eraser: one click clears the formats, the caret
        // holds the other things to clear.
        let clear_label = lang.tr("Clear Formats");
        let (clear, clear_menu) = g.split(Cell::new(Icon::Eraser, "edit.clearFormats").row(1).split().tip(clear_label));
        if clear.clicked() {
            act(app, "edit.clearFormats", json!({}));
        }
        egui::Popup::menu(&clear_menu).show(|ui| {
            menu_items(
                app,
                ui,
                &[
                    ("Clear All", "edit.clearAll", json!({})),
                    ("Clear Formats", "edit.clearFormats", json!({})),
                    ("Clear Contents", "edit.clearContents", json!({})),
                    ("Clear Comments and Notes", "edit.clearComments", json!({})),
                    ("Clear Hyperlinks", "edit.clearHyperlinks", json!({})),
                ],
            );
        });
    });

    // Alignment: the controls that flow text (align, indent, orientation) on top, the ones that
    // place the block and its rows (wrap, vertical align, merge) under them. Each row ends within
    // one button's width of the other, so the separator never stands beside one row alone.
    band.group(|g| {
        for (icon, h, id, tip) in [
            (Icon::AlignLeft, HAlign::Left, "home.alignLeft", "Align Left"),
            (Icon::AlignCenter, HAlign::Center, "home.alignCenter", "Center"),
            (Icon::AlignRight, HAlign::Right, "home.alignRight", "Align Right"),
        ] {
            let label = lang.tr(tip);
            let cell = g.cell(Cell::new(icon, id).on(st.align.h == h).tip(label));
            if cell.clicked() {
                act(app, id, json!({}));
            }
        }
        let dec = lang.tr("Decrease Indent");
        if g.cell(Cell::new(Icon::IndentDec, "home.decreaseIndent").tip(dec)).clicked() {
            act(app, "home.decreaseIndent", json!({}));
        }
        let inc = lang.tr("Increase Indent");
        if g.cell(Cell::new(Icon::IndentInc, "home.increaseIndent").tip(inc)).clicked() {
            act(app, "home.increaseIndent", json!({}));
        }
        let orient = g.cell(Cell::new(Icon::Orientation, "home.orientation").caret().tip("Orientation"));
        let forced = invoke(app, "home.orientation");
        egui::Popup::menu(&orient).open_memory(popup_command(forced, orient.clicked())).show(|ui| {
            menu_items(
                app,
                ui,
                &[
                    ("Angle Counterclockwise", "home.orientation", json!({"angle": "counterclockwise"})),
                    ("Angle Clockwise", "home.orientation", json!({"angle": "clockwise"})),
                    ("Vertical Text", "home.orientation", json!({"angle": "vertical"})),
                    ("Rotate Text Up", "home.orientation", json!({"angle": "up"})),
                    ("Rotate Text Down", "home.orientation", json!({"angle": "down"})),
                    ("Horizontal", "home.orientation", json!({"angle": 0})),
                    ("-", "", json!(null)),
                    ("Format Cell Alignment…", "dialog:formatCells", json!({"tab": "Alignment"})),
                ],
            );
        });
        let wrap_label = lang.tr("Wrap");
        // Icon with a tooltip, not icon + the word: on the second row the label pushed the whole
        // band past the default 1440 px window in English, and "Wrap" repeated what the tooltip
        // and the keytip already say.
        let _ = &wrap_label;
        let wrap = g.cell(Cell::new(Icon::Wrap, "home.wrapText").row(1).on(st.align.wrap).tip("Wrap Text"));
        if wrap.clicked() {
            act(app, "home.wrapText", json!({}));
        }
        for (icon, v, id, tip) in [
            (Icon::AlignTop, VAlign::Top, "home.alignTop", "Top Align"),
            (Icon::AlignMiddle, VAlign::Center, "home.alignMiddle", "Middle Align"),
            (Icon::AlignBottom, VAlign::Bottom, "home.alignBottom", "Bottom Align"),
        ] {
            let label = lang.tr(tip);
            let cell = g.cell(Cell::new(icon, id).row(1).on(st.align.v == v).tip(label));
            if cell.clicked() {
                act(app, id, json!({}));
            }
        }
        let (merge, merge_menu) = g.split(Cell::new(Icon::Merge, "home.mergeCenter").row(1).split().label(lang.tr("Merge")).tip("Merge & Center"));
        if merge.clicked() {
            act(app, "home.mergeCenter", json!({}));
        }
        egui::Popup::menu(&merge_menu).show(|ui| {
            menu_items(
                app,
                ui,
                &[
                    ("Merge & Center", "home.mergeCenter", json!({})),
                    ("Merge Across", "home.mergeAcross", json!({})),
                    ("Merge Cells", "home.mergeCells", json!({})),
                    ("Unmerge Cells", "home.unmergeCells", json!({})),
                ],
            );
        });
    });

    // Number: the format field on top, the one-click formats under it.
    band.group(|g| {
        number_combo(app, g, &st);
        let (c, ca) = g.split(Cell::new(Icon::Currency, "home.accounting").row(1).split().tip("Accounting Number Format"));
        if c.clicked() {
            act(app, "home.accounting", json!({}));
        }
        egui::Popup::menu(&ca).show(|ui| {
            let mut items: Vec<_> = ACCOUNTING_SYMBOLS.iter().map(|(label, code)| (*label, "home.numberFormat", json!({"code": code}))).collect();
            items.push(("-", "", json!(null)));
            items.push(("More Accounting Formats…", "dialog:formatCells", json!({"tab": "Number"})));
            menu_items(app, ui, &items);
        });
        let percent = lang.tr("Percent Style");
        if g.cell(Cell::new(Icon::Percent, "home.percent").row(1).tip(percent)).clicked() {
            act(app, "home.percent", json!({}));
        }
        let comma = lang.tr("Comma Style");
        if g.cell(Cell::new(Icon::Comma, "home.comma").row(1).tip(comma)).clicked() {
            act(app, "home.comma", json!({}));
        }
        let inc = lang.tr("Increase Decimal");
        if g.cell(Cell::new(Icon::DecInc, "home.increaseDecimal").row(1).tip(inc)).clicked() {
            act(app, "home.increaseDecimal", json!({}));
        }
        let dec = lang.tr("Decrease Decimal");
        if g.cell(Cell::new(Icon::DecDec, "home.decreaseDecimal").row(1).tip(dec)).clicked() {
            act(app, "home.decreaseDecimal", json!({}));
        }
    });

    // Insert: rows and columns on top, worksheets under them, as the reference has them.
    band.group(|g| {
        // The English band has to stay inside the default window; the Chinese one is narrow enough
        // for the reference's fuller name, so the two catalogues word this button differently.
        let rows_label = if lang == crate::i18n::Language::Zh { lang.tr("Rows & Columns") } else { lang.tr("Rows") };
        let rows_cell = Cell::new(Icon::Insert, "home.insertRows").label(rows_label).tip("Insert Sheet Rows").caret();
        let sheet_cell = Cell::new(Icon::Sheet, "home.insertSheet").row(1).label(lang.tr("Sheet")).tip("Insert Sheet").caret();
        // One column, so the two rows share an edge however long the translations are.
        let ((rows, _), (sheet, _)) = g.pair(rows_cell, sheet_cell);
        egui::Popup::menu(&rows).show(|ui| {
            menu_items(
                app,
                ui,
                &[
                    ("Insert Sheet Rows", "home.insertRows", json!({})),
                    ("Insert Sheet Columns", "home.insertColumns", json!({})),
                    ("Insert Cells…", "dialog:insertCells", json!({})),
                    ("-", "", json!(null)),
                    ("Delete Sheet Rows", "home.deleteRows", json!({})),
                    ("Delete Sheet Columns", "home.deleteColumns", json!({})),
                    ("Delete Cells…", "dialog:deleteCells", json!({})),
                    ("-", "", json!(null)),
                    ("Row Height…", "dialog:rowHeight", json!({})),
                    ("AutoFit Row Height", "home.autofitRowHeight", json!({})),
                    ("Column Width…", "dialog:columnWidth", json!({})),
                    ("AutoFit Column Width", "home.autofitColumnWidth", json!({})),
                    ("-", "", json!(null)),
                    ("Format Cells…", "dialog:formatCells", json!({})),
                ],
            );
        });
        egui::Popup::menu(&sheet).show(|ui| {
            // Hide from here acts on the tab group too, when one is active.
            let hide_params = if app.grid.sheet_group.len() > 1 { json!({"sheets": app.grid.sheet_group.to_vec()}) } else { json!({}) };
            menu_items(
                app,
                ui,
                &[
                    ("Insert Sheet", "home.insertSheet", json!({})),
                    ("Rename Sheet", "dialog:renameSheet", json!({})),
                    ("Move or Copy Sheet…", "dialog:moveSheet", json!({})),
                    ("-", "", json!(null)),
                    ("Hide Sheet", "sheet.hide", hide_params),
                    ("Unhide Sheet…", "sheet.unhide", json!({})),
                ],
            );
        });
    });

    // Format: conditional formatting on top, the two style galleries under it.
    band.group(|g| {
        let cf_label = lang.tr("Conditional Formatting");
        let cf_cell = Cell::new(Icon::CondFormat, "home.conditionalFormat").label(cf_label).tip("Conditional Formatting").caret();
        let ft_cell = Cell::new(Icon::FormatTable, "table.style").row(1).label(lang.tr("Table Styles")).tip("Format as Table").caret();
        let ((cf, _), (ft, _)) = g.pair(cf_cell, ft_cell);
        egui::Popup::menu(&cf).show(|ui| cf_menu(app, ui));
        egui::Popup::menu(&ft).show(|ui| table_gallery(app, ui, "home.formatAsTable"));
        let cs = g.cell(Cell::new(Icon::CellStyles, "home.newCellStyle").row(1).label(lang.tr("Cell Styles")).tip("Cell Styles").caret());
        egui::Popup::menu(&cs).show(|ui| cell_style_gallery(app, ui));
    });

    // Data: fill, sort and freeze on top; sum, filter and find under them — the reference's order.
    // Each pair shares a column, so row 0 and row 1 keep the same edges.
    band.group(|g| {
        // Named for the half that runs: the caret lists the other directions (a bare "Fill" is
        // also the Format pane's section header, and the pane asks for that name).
        let fill_cell = Cell::new(Icon::FillDown, "edit.fillDown").label(lang.tr("Fill")).tip("Fill Down").caret();
        let sum_cell = Cell::new(Icon::Sum, "formulas.autoSum").row(1).split().label(lang.tr("Sum")).tip("AutoSum");
        let ((fill, _), (sum, sum_menu)) = g.pair(fill_cell, sum_cell);
        egui::Popup::menu(&fill).show(|ui| {
            menu_items(
                app,
                ui,
                &[
                    ("Down", "edit.fillDown", json!({})),
                    ("Right", "edit.fillRight", json!({})),
                    ("Up", "edit.fillUp", json!({})),
                    ("Left", "edit.fillLeft", json!({})),
                    ("Series…", "dialog:series", json!({})),
                    ("Flash Fill", "edit.flashFill", json!({})),
                ],
            );
        });
        if sum.clicked() {
            act(app, "formulas.autoSum", json!({}));
        }
        egui::Popup::menu(&sum_menu).show(|ui| {
            // Function names are not translated, as Excel keeps them in every language.
            let mut items: Vec<_> =
                ["SUM", "AVERAGE", "COUNT", "MAX", "MIN"].iter().map(|f| (*f, "formulas.autoSum", json!({"function": f}))).collect();
            items.push(("-", "", json!(null)));
            items.push(("More Functions…", "dialog:insertFunction", json!({})));
            menu_items(app, ui, &items);
        });

        let sort_cell = Cell::new(Icon::SortAsc, "data.sortAscending").label(lang.tr("Sort")).tip("Sort & Filter").caret();
        // Filter is a split button, as in WPS: the face toggles the filter on the selection, the
        // arrow opens the menu. With a caret alone the face only opened the menu, so turning the
        // filter on took a second click on "Filter".
        let filter_cell = Cell::new(Icon::Filter, "data.filter").row(1).label(lang.tr("Filter")).tip("Toggle Filter").split();
        let ((sort, _), (filter, filter_menu)) = g.pair(sort_cell, filter_cell);
        if filter.clicked() {
            act(app, "data.filter", json!({}));
        }
        egui::Popup::menu(&sort).show(|ui| {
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
        egui::Popup::menu(&filter_menu).show(|ui| {
            menu_items(
                app,
                ui,
                &[
                    ("Filter", "data.filter", json!({})),
                    ("Show All", "data.clearFilter", json!({})),
                    ("Reapply", "data.reapply", json!({})),
                    ("-", "", json!(null)),
                    ("Advanced Filter…", "dialog:advancedFilter", json!({})),
                ],
            );
        });

        let freeze_cell = Cell::new(Icon::Freeze, "view.freezePanes").label(lang.tr("Freeze")).tip("Freeze Panes").caret();
        let find_cell = Cell::new(Icon::Find, "dialog:find").row(1).label(lang.tr("Find")).tip("Find & Select").caret();
        let ((freeze, _), (find, _)) = g.pair(freeze_cell, find_cell);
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
        egui::Popup::menu(&find).show(|ui| {
            menu_items(
                app,
                ui,
                &[
                    ("Find…", "dialog:find", json!({})),
                    ("Replace…", "dialog:find", json!({"replace": true})),
                    ("Go To…", "dialog:goTo", json!({})),
                    ("Go To Special…", "dialog:goToSpecial", json!({})),
                    ("-", "", json!(null)),
                    ("Formulas", "edit.goToSpecial", json!({"kind": "formulas"})),
                    ("Notes", "edit.goToSpecial", json!({"kind": "notes"})),
                    ("Conditional Formatting", "edit.goToSpecial", json!({"kind": "conditionalFormats"})),
                    ("Constants", "edit.goToSpecial", json!({"kind": "constants"})),
                    ("Data Validation", "edit.goToSpecial", json!({"kind": "dataValidation"})),
                ],
            );
        });
    });

    band.finish();
}

/// Remember (or forget) that a popup was opened from the keyboard, so a pointer click that
/// cancels keytips does not also close the menu.
fn ui_data_anchor(ctx: &egui::Context, id: egui::Id, keys: bool, secondary: bool) -> bool {
    ctx.data_mut(|data| {
        let anchored = if keys {
            true
        } else if secondary {
            false
        } else {
            data.get_temp::<bool>(id).unwrap_or(false)
        };
        data.insert_temp(id, anchored);
        anchored
    })
}

pub const FONTS: &[&str] = &[
    "Aptos",
    "Aptos Narrow",
    "Arial",
    "Calibri",
    "Cambria",
    "Candara",
    "Consolas",
    "Courier New",
    "Garamond",
    "Georgia",
    "Helvetica",
    "Helvetica Neue",
    "Segoe UI",
    "Tahoma",
    "Times New Roman",
    "Trebuchet MS",
    "Verdana",
];

/// The font name box: a field whose list narrows as you type.
fn font_combo(app: &mut SheetApp, g: &mut Group, resp: &egui::Response, name: &str) {
    let forced = invoke(app, "home.fontName");
    let items: Vec<(&str, String)> = FONTS.iter().map(|f| (*f, f.to_string())).collect();
    let ui = g.ui();
    if let ComboResult::Picked(value) = editable_combo(ui, resp, "font", name, &items, forced) {
        act(app, "home.fontName", json!({"name": value}));
    }
}

/// The number format box: every format with a live preview of the active cell.
fn number_combo(app: &mut SheetApp, g: &mut Group, st: &Style) {
    let code = st.num_fmt.as_str().to_string();
    let names = ["General", "Number", "Currency", "Accounting", "Short Date", "Long Date", "Time", "Percentage", "Fraction", "Scientific", "Text"];
    // The box names the entry whose code the cell carries, not the format's kind: Short Date
    // and Long Date are both the Date kind the kind alone cannot tell apart, and a face that
    // matches no entry ("Date") also left the popup's highlighted row at General, so Enter
    // there reset the format. A code no entry owns — a file's "h:mm:ss AM/PM", a custom code
    // — keeps the kind's name, as before.
    let kind = cella_engine::display::number_format(&code).kind();
    let matched = names.iter().find(|n| cella_engine::cmd::format::format_code_for(n) == code.as_str()).copied();
    // The face shows the entry, or the kind's name when no entry owns the code. The popup's
    // current value is the entry only on an exact code match: a kind-fallback name ("Number"
    // for a custom "0.000", "Time" for a file's "h:mm:ss AM/PM") must not pre-select that
    // entry, or Enter in the open dropdown would rewrite the format the user never chose
    // (audit N1). Time/Scientific as the dropdown applies them match exactly and keep their
    // current row.
    let face = matched.map(|n| n.to_string()).unwrap_or_else(|| format!("{kind:?}"));
    let lang = app.ui.language;
    let sample = app.session.active().and_then(|d| d.wb.active().map(|sh| sh.value(d.selection.active))).unwrap_or_default();
    let shown = lang.tr(&face);
    // 139 px is the width of the five format buttons under it: the field's edge then lands on the
    // same column as the buttons', so the group ends level on both rows.
    let resp = g.cell(Cell::field(shown, 139.0, "home.numberFormat"));
    let forced = invoke(app, "home.numberFormat");
    let items: Vec<(&str, String)> = names
        .iter()
        .map(|n| {
            let code = cella_engine::cmd::format::format_code_for(n);
            let preview = app.session.active().map(|d| cella_engine::display::format(&sample, code, &d.wb).text).unwrap_or_default();
            // The tab splits the row into its label and its preview column; the list draws the
            // preview right-aligned, so it lines up whatever the label's width (CJK included).
            (*n, format!("{}\t{preview}", lang.tr(n)))
        })
        .chain(std::iter::once(("__more", lang.tr("More Number Formats…").to_string())))
        .collect();
    let ui = g.ui();
    if let ComboResult::Picked(value) = editable_combo(ui, &resp, "number", matched.unwrap_or(""), &items, forced) {
        match value.as_str() {
            "__more" => app.open_dialog("formatCells", json!({"tab": "Number"})),
            n => act(app, "home.numberFormat", json!({"format": n})),
        }
    }
}

/// The size box: type a size and press Enter for exactly that number (the command refuses sizes
/// outside 1 to 409), Escape or clicking away reverts; the arrow opens the standard sizes.
fn size_box(app: &mut SheetApp, ui: &mut Ui, frame: Rect, current: &str) {
    // The frame is painted with the same helper as the font-name and number-format boxes: one
    // CONTROL_H, the 8 px value inset, the chevron 11 px from the right edge, and the same hover
    // tint, so the three fields on Home read as one control type.
    let hot = ui.rect_contains_pointer(frame);
    let frame = super::band::field_frame(ui, frame, hot);
    // Per host `Ui`: the same band is drawn again inside the » popup, and a fixed id would move
    // between layers (egui asserts on that, and two live text edits would share state).
    let field = ui.make_persistent_id("cella.font_size_box");
    let draft = field.with("draft");
    let mut text = ui.data_mut(|d| d.get_temp::<String>(draft)).unwrap_or_else(|| current.to_string());
    let text_rect =
        Rect::from_min_max(egui::pos2(frame.left() + super::band::FIELD_TEXT_INSET, frame.top()), egui::pos2(frame.right() - 20.0, frame.bottom()));
    // The arrow segment is part of the field's hit area: hovering it lights the whole box once.
    let arrow_rect = Rect::from_min_max(egui::pos2(frame.right() - 18.0, frame.top()), frame.max);
    let mut field_ui = ui.new_child(egui::UiBuilder::new().max_rect(text_rect).layout(egui::Layout::left_to_right(egui::Align::Center)));
    let out = egui::TextEdit::singleline(&mut text)
        .id(field)
        .font(theme::ui_font(12.5))
        .frame(egui::Frame::NONE)
        .margin(egui::Margin::ZERO)
        .desired_width(text_rect.width())
        .show(&mut field_ui);
    let resp = out.response;
    // The field is painted into the band, so egui cannot name it from a label: name it here, as the
    // band's own fields name themselves.
    let field_name = tr(ui, "Font Size");
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, ui.is_enabled(), field_name));
    control_keytip(app, ui, &resp, "home.fontSize");
    if invoke(app, "home.fontSize") {
        ui.memory_mut(|m| m.request_focus(field));
    }
    if resp.gained_focus() {
        // Typing replaces the size, as in Excel, whether the box was clicked or reached by keytip.
        let mut state = out.state;
        state.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(text.chars().count()))));
        state.store(ui.ctx(), field);
    }
    if resp.lost_focus() {
        ui.data_mut(|d| d.remove::<String>(draft));
        // Consume the Enter so the grid behind does not also move the active cell down.
        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter))
            && let Some(v) = text.trim().parse::<f64>().ok().filter(|v| v.is_finite())
        {
            act(app, "home.fontSize", json!({"size": v}));
        }
    } else if resp.has_focus() {
        ui.data_mut(|d| d.insert_temp(draft, text));
    } else {
        ui.data_mut(|d| d.remove::<String>(draft));
    }
    let arrow = ui.interact(arrow_rect, ui.make_persistent_id("cella.font_size_arrow"), egui::Sense::click());
    super::band::field_caret(ui, frame);
    if resp.has_focus() {
        ui.painter().rect_stroke(frame, 4.0, ui.style().visuals.selection.stroke, egui::StrokeKind::Inside);
    }
    let size_label = tr(ui, "Font Size");
    arrow.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), size_label));
    let sizes = [8.0, 9.0, 10.0, 11.0, 12.0, 14.0, 16.0, 18.0, 20.0, 22.0, 24.0, 26.0, 28.0, 36.0, 48.0, 72.0];
    let labels: Vec<String> = sizes.iter().map(|s| format!("{}", *s as i32)).collect();
    let items: Vec<(&str, String)> = labels.iter().map(|s| (s.as_str(), s.clone())).collect();
    if let ComboResult::Picked(value) = list_combo(ui, &arrow, frame, "size", current, &items)
        && let Ok(v) = value.parse::<f32>()
    {
        act(app, "home.fontSize", json!({"size": v}));
    }
}

/// The Conditional Formatting dropdown: the five groups of rules as submenu rows, then the three
/// commands on the rules themselves. Every row is the shared menu row, as in a right-click menu.
fn cf_menu(app: &mut SheetApp, ui: &mut Ui) {
    // Rows touch, as in a menu, and the separators carry the breathing room.
    ui.spacing_mut().item_spacing.y = 0.0;
    // The rows as data: translated label for the eye, the English label for the letter.
    const KEYS: &[&str] =
        &["Highlight Cells Rules", "Top/Bottom Rules", "Data Bars", "Color Scales", "Icon Sets", "-", "New Rule…", "Clear Rules", "Manage Rules…"];
    let lang = app.ui.language;
    let labels: Vec<&str> = KEYS.iter().map(|key| lang.tr(key)).collect();
    let letters = crate::widgets::menu_letters(KEYS);
    // A typed letter belongs to the deepest menu that is open: reading it consumes the event, so
    // while one of the groups is open this menu leaves it for that group's rows.
    let group_open = egui::containers::menu::MenuState::from_ui(ui, |state, _| state.open_item.is_some());
    let typed = if group_open { None } else { crate::widgets::typed_menu_letter(ui) };
    // The rows' labels are settled before the first row is drawn, so the whole menu is as wide as
    // its widest row and every letter keeps one column.
    let width = crate::widgets::menu_width(ui, &labels, 220.0);
    ui.set_min_width(width);
    let accel = |n: usize| letters.get(n).copied().flatten();
    let hit = |n: usize| typed.is_some() && typed == accel(n);

    crate::widgets::menu_submenu(ui, labels[0], accel(0), typed, true, width, |ui| {
        menu_items(
            app,
            ui,
            &[
                ("Greater Than…", "dialog:cfQuick", json!({"type": "cellIs", "operator": "greater", "title": "Greater Than…"})),
                ("Less Than…", "dialog:cfQuick", json!({"type": "cellIs", "operator": "less", "title": "Less Than…"})),
                ("Between…", "dialog:cfQuick", json!({"type": "cellIs", "operator": "between", "title": "Between…"})),
                ("Equal To…", "dialog:cfQuick", json!({"type": "cellIs", "operator": "equal", "title": "Equal To…"})),
                ("Text that Contains…", "dialog:cfQuick", json!({"type": "containsText", "title": "Text that Contains"})),
                ("A Date Occurring…", "dialog:cfQuick", json!({"type": "timePeriod", "title": "A Date Occurring"})),
                ("Duplicate Values…", "home.conditionalFormat", json!({"rule": {"type": "duplicate"}})),
            ],
        );
    });
    crate::widgets::menu_submenu(ui, labels[1], accel(1), typed, true, width, |ui| {
        menu_items(
            app,
            ui,
            &[
                ("Top 10 Items", "home.conditionalFormat", json!({"rule": {"type": "top10", "rank": 10}})),
                ("Top 10%", "home.conditionalFormat", json!({"rule": {"type": "top10", "rank": 10, "percent": true}})),
                ("Bottom 10 Items", "home.conditionalFormat", json!({"rule": {"type": "top10", "rank": 10, "bottom": true}})),
                ("Bottom 10%", "home.conditionalFormat", json!({"rule": {"type": "top10", "rank": 10, "bottom": true, "percent": true}})),
                ("Above Average", "home.conditionalFormat", json!({"rule": {"type": "aboveAverage"}})),
                ("Below Average", "home.conditionalFormat", json!({"rule": {"type": "aboveAverage", "below": true}})),
            ],
        );
    });
    crate::widgets::menu_submenu(ui, labels[2], accel(2), typed, true, width, |ui| {
        let items: Vec<_> =
            [("Blue", "#638EC6"), ("Green", "#63BE7B"), ("Red", "#F8696B"), ("Orange", "#FFB628"), ("Light Blue", "#008AEF"), ("Purple", "#D6007B")]
                .iter()
                .map(|(label, c)| (*label, "home.conditionalFormat", json!({"rule": {"type": "dataBar", "color": c}})))
                .collect();
        menu_items(app, ui, &items);
    });
    crate::widgets::menu_submenu(ui, labels[3], accel(3), typed, true, width, |ui| {
        let items: Vec<_> = [
            ("Green - Yellow - Red", vec!["#63BE7B", "#FFEB84", "#F8696B"]),
            ("Red - Yellow - Green", vec!["#F8696B", "#FFEB84", "#63BE7B"]),
            ("Green - White - Red", vec!["#63BE7B", "#FCFCFF", "#F8696B"]),
            ("Blue - White - Red", vec!["#5A8AC6", "#FCFCFF", "#F8696B"]),
            ("White - Green", vec!["#FCFCFF", "#63BE7B"]),
            ("White - Red", vec!["#FCFCFF", "#F8696B"]),
        ]
        .iter()
        .map(|(label, cols)| (*label, "home.conditionalFormat", json!({"rule": {"type": "colorScale", "colors": cols}})))
        .collect();
        menu_items(app, ui, &items);
    });
    crate::widgets::menu_submenu(ui, labels[4], accel(4), typed, true, width, |ui| {
        let items: Vec<_> = [
            ("3 Arrows", "3Arrows"),
            ("3 Traffic Lights", "3TrafficLights1"),
            ("3 Symbols", "3Symbols"),
            ("4 Ratings", "4Rating"),
            ("5 Arrows", "5Arrows"),
            ("5 Quarters", "5Quarters"),
        ]
        .iter()
        .map(|(label, set)| (*label, "home.conditionalFormat", json!({"rule": {"type": "iconSet", "set": set}})))
        .collect();
        menu_items(app, ui, &items);
    });
    crate::widgets::menu_separator(ui, width);
    if crate::widgets::menu_row(ui, labels[6], accel(6), true, false, width).clicked() || hit(6) {
        app.open_dialog("cfQuick", json!({"type": "expression", "title": "New Formatting Rule"}));
        // A click closes the menu by itself; a typed letter has to say so, as `menu_items` does.
        ui.close();
    }
    crate::widgets::menu_submenu(ui, labels[7], accel(7), typed, true, width, |ui| {
        menu_items(
            app,
            ui,
            &[
                ("Clear Rules from Selected Cells", "home.clearRules", json!({})),
                ("Clear Rules from Entire Sheet", "home.clearRules", json!({"sheet": true})),
            ],
        );
    });
    if crate::widgets::menu_row(ui, labels[8], accel(8), true, false, width).clicked() || hit(8) {
        app.open_dialog("manageRules", json!({}));
        ui.close();
    }
}

#[cfg(test)]
mod accounting_symbol_tests {
    use super::*;
    use cella_engine::core::{DateSystem, Value};
    use cella_engine::numfmt::{NumberFormat, format_value};

    #[test]
    fn accounting_dropdown_offers_the_issue_currencies_with_excel_codes() {
        // #1063: label, Excel's [$symbol-LCID] tag, and 1234.5 as Excel shows it (fill and the
        // - padding aside). The yen and won have no minor unit, so their codes show no decimals.
        for (label, tag, shown) in [
            ("Rp Indonesian", "[$Rp-421]", "Rp1,234.50"),
            ("₹ English (India)", "[$₹-4009]", "₹1,234.50"),
            ("₩ Korean", "[$₩-412]", "₩1,235"),
            ("¥ Chinese (PRC)", "[$¥-804]", "¥1,234.50"),
            ("¥ Japanese", "[$¥-411]", "¥1,235"),
        ] {
            let code = ACCOUNTING_SYMBOLS.iter().find(|(l, _)| *l == label).map(|(_, c)| *c);
            let Some(code) = code else { panic!("{label} is not in the Accounting dropdown") };
            assert!(code.split(';').take(3).all(|section| section.contains(tag)), "{label}: {code}");
            let out = format_value(&Value::Number(1234.5), &NumberFormat::parse(code), DateSystem::D1900);
            assert_eq!(out.text.trim(), shown, "{label}");
            let symbol = tag.trim_start_matches("[$").split('-').next().unwrap_or_default();
            assert_eq!(out.fill.map(|(c, at)| (c, out.text[..at].trim_start())), Some((' ', symbol)), "{label}");
        }
    }
}
