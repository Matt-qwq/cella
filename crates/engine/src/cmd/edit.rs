//! Cell entry, selection, undo/redo, clipboard, clear, fill, find & replace.

use std::borrow::Cow;

use cella_core::{CellRef, MAX_COLS, MAX_ROWS, RangeRef, Value};
use cella_model::{Cell, Formula, Sheet, StyleId, Workbook};
use serde_json::{Value as Json, json};

use super::*;
use crate::selection::{current_region, jump};
use crate::{Clipboard, Session};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!("cell.set", "Enter Cell", [], None, "{cell?: \"B2\", input: \"text, number or =formula\", sheet?, array?: bool}", has_doc, cell_set),
        cmd!(
            "range.setValues",
            "Set Values",
            [],
            None,
            "{range?: \"A1\", values: [[...]] (rows of numbers/strings/bools/null; strings starting with = are formulas), raw?: false (write every string as text, with no number, date or formula parsing)}",
            has_doc,
            range_set_values
        ),
        cmd!(
            "range.fill",
            "Fill Range With Input",
            [],
            Some("Ctrl+Enter"),
            "{range?, input}: enters the same input in every selected cell (relative formulas adjust)",
            has_doc,
            range_fill
        ),
        cmd!(noundo "selection.set", "Select", [], None, "{range: \"A1:B2,D4\" | cell, active?: \"A1\", sheet?}", has_doc, selection_set),
        cmd!(noundo "selection.move", "Move Selection", [], None, "{dr, dc, extend?: bool, jump?: bool (Ctrl+arrow), page?: bool}", has_doc, selection_move),
        cmd!(noundo "selection.next", "Next Cell in Selection", [], None, "{forward?: true, byRow?: false} (Enter/Tab inside a selection)", has_doc, selection_next),
        cmd!(
            noundo "selection.nextCorner",
            "Next Corner of Selection",
            [],
            Some("Ctrl+."),
            "{} (the active cell moves clockwise to the next corner of the selected area, which stays selected; Ctrl+.)",
            has_doc,
            selection_next_corner
        ),
        cmd!(noundo "edit.selectAll", "Select All", ["Edit"], Some("Cmd+A"), "{} (current region first, then the whole sheet)", has_doc, select_all),
        cmd!(noundo "selection.currentRegion", "Select Current Region", [], Some("Ctrl+Shift+8"), "{}", has_doc, select_region),
        cmd!(noundo "selection.row", "Select Entire Row", [], Some("Shift+Space"), "{}", has_doc, select_row),
        cmd!(noundo "selection.column", "Select Entire Column", [], Some("Ctrl+Space"), "{}", has_doc, select_col),
        cmd!(noundo "edit.goTo", "Go To…", ["Home", "Editing", "Find & Select"], Some("Ctrl+G"), "{reference: \"B5\" | \"Sheet2!A1:C3\" | name}", has_doc, go_to),
        cmd!(noundo "edit.goToSpecial", "Go To Special…", ["Home", "Editing", "Find & Select"], None, "{kind: blanks|constants|formulas|comments|lastCell|currentRegion|visible|conditionalFormats|dataValidation|errors|numbers|text}", has_doc, go_to_special),
        cmd!(noundo "edit.undo", "Undo", ["Edit"], Some("Cmd+Z"), "{steps?: 1}", can_undo, undo),
        cmd!(noundo "edit.redo", "Redo", ["Edit"], Some("Cmd+Y"), "{steps?: 1}", can_redo, redo),
        cmd!(noundo "edit.copy", "Copy", ["Home", "Clipboard"], Some("Cmd+C"), "{range?, html?: bool} → {range, text, html?} (html: a styled HTML table, only when requested and small enough)", has_doc, copy),
        cmd!(noundo "edit.cut", "Cut", ["Home", "Clipboard"], Some("Cmd+X"), "{range?, html?: bool} → {range, text, html?} (html: a styled HTML table, only when requested and small enough)", has_doc, cut),
        cmd!(
            "edit.paste",
            "Paste",
            ["Home", "Clipboard"],
            Some("Cmd+V"),
            "{at?: \"C3\", text?: \"tab-separated text from the system clipboard\", html?: \"the clipboard's HTML flavour; cells the source recorded as numbers (x:num, sdval) stay numbers\"}",
            has_doc,
            paste
        ),
        cmd!(
            "range.move",
            "Drag and Drop",
            [],
            None,
            "{range?, to: \"C3\", overwrite?: bool} (dragging the selection's border: a cut and paste that adjusts the references that pointed at the moved cells and asks before replacing data unless overwrite)",
            has_doc,
            range_move
        ),
        cmd!(
            "edit.pasteSpecial",
            "Paste Special…",
            ["Home", "Clipboard"],
            Some("Ctrl+Cmd+V"),
            "{what: all|formulas|values|formats|comments|validation|allExceptBorders|columnWidths|formulasAndNumberFormats|valuesAndNumberFormats, operation?: none|add|subtract|multiply|divide, skipBlanks?, transpose?, link?}",
            has_clipboard,
            paste_special
        ),
        cmd!(noundo "edit.clearClipboard", "Cancel Copy", [], Some("Escape"), "{}", has_doc, clear_clipboard),
        cmd!("edit.clearAll", "Clear All", ["Home", "Editing", "Clear"], None, "{range?}", has_doc, |s, p| clear(s, p, "all")),
        cmd!("edit.clearFormats", "Clear Formats", ["Home", "Editing", "Clear"], None, "{range?}", has_doc, |s, p| clear(s, p, "formats")),
        cmd!("edit.clearContents", "Clear Contents", ["Home", "Editing", "Clear"], Some("Delete"), "{range?}", has_doc, |s, p| clear(
            s, p, "contents"
        )),
        cmd!("edit.clearComments", "Clear Comments and Notes", ["Home", "Editing", "Clear"], None, "{range?}", has_doc, |s, p| clear(
            s, p, "comments"
        )),
        cmd!("edit.clearHyperlinks", "Clear Hyperlinks", ["Home", "Editing", "Clear"], None, "{range?}", has_doc, |s, p| clear(s, p, "hyperlinks")),
        cmd!("edit.fillDown", "Fill Down", ["Home", "Editing", "Fill"], Some("Cmd+D"), "{range?}", has_doc, |s, p| fill_dir(s, p, 1, 0)),
        cmd!("edit.fillRight", "Fill Right", ["Home", "Editing", "Fill"], Some("Cmd+R"), "{range?}", has_doc, |s, p| fill_dir(s, p, 0, 1)),
        cmd!("edit.fillUp", "Fill Up", ["Home", "Editing", "Fill"], None, "{range?}", has_doc, |s, p| fill_dir(s, p, -1, 0)),
        cmd!("edit.fillLeft", "Fill Left", ["Home", "Editing", "Fill"], None, "{range?}", has_doc, |s, p| fill_dir(s, p, 0, -1)),
        cmd!(
            "edit.autoFill",
            "AutoFill",
            [],
            None,
            "{source: \"A1:A2\", target: \"A1:A10\", mode?: series|alternate|copy|formats|values|extend}: the fill-handle drag (alternate = Ctrl+drag: a lone number counts up, any other series copies; values = Fill Without Formatting: the series, targets keep their formats; extend = Fill Series: the series, and a lone number counts up)",
            has_doc,
            auto_fill
        ),
        cmd!(
            "edit.fillSeries",
            "Series…",
            ["Home", "Editing", "Fill"],
            None,
            "{range?, direction?: columns|rows, type?: linear|growth|date|autofill, step?: 1, stop?, dateUnit?: day|weekday|month|year}",
            has_doc,
            fill_series
        ),
        cmd!("edit.flashFill", "Flash Fill", ["Home", "Editing", "Fill"], Some("Ctrl+E"), "{range?}", has_doc, flash_fill),
        cmd!(noundo "edit.find", "Find…", ["Home", "Editing", "Find & Select"], Some("Cmd+F"), "{what, matchCase?, wholeCell?, lookIn?: formulas|values, byColumns?, all?: bool, within?: sheet|workbook}", has_doc, find),
        cmd!(
            "edit.replace",
            "Replace…",
            ["Home", "Editing", "Find & Select"],
            Some("Ctrl+H"),
            "{what, with, matchCase?, wholeCell?, all?: true, within?: sheet|workbook}",
            has_doc,
            replace
        ),
        cmd!(
            "edit.formatPainter",
            "Format Painter",
            ["Home", "Clipboard"],
            None,
            "{sticky?: bool} — first call picks up the selection's formats; with {apply: \"C3:D4\"} pastes them",
            has_doc,
            format_painter
        ),
        cmd!(noundo "edit.beginEdit", "Edit Cell", [], Some("F2"), "{}", has_doc, begin_edit),
    ]
}

// ---------------------------------------------------------------- entry

/// What typing `input` into a cell produces (constant or formula, plus an automatic number
/// format). Inherits the destination's cell, row or column style, including its number
/// format, before parsing. Errors when the formula can't be parsed.
pub(crate) fn input_to_cell(
    input: &str,
    sheet: usize,
    at: CellRef,
    wb: &mut cella_model::Workbook,
    shapes: &mut cella_formula::ShapeTable,
) -> Result<Option<Cell>> {
    let style = wb.sheet(sheet).map(|sh| sh.style_id(at)).unwrap_or_default();
    if input.is_empty() {
        let c = Cell { value: Value::Empty, formula: None, style };
        return Ok(if c.is_blank() { None } else { Some(c) });
    }
    let fmt_is_text = wb.styles.get(style).num_fmt.as_str() == "@";
    if fmt_is_text {
        return Ok(Some(Cell { value: Value::text(input), formula: None, style }));
    }
    let is_formula = input.starts_with('=')
        || (input.len() > 1
            && (input.starts_with('+') || input.starts_with('-'))
            && cella_core::parse::parse_number_text(input).is_none()
            && input.chars().nth(1).is_some_and(|c| c.is_ascii_alphabetic() || c == '('));
    if is_formula {
        let body = input.strip_prefix('=').unwrap_or(input);
        let expr = wb.name_call_case(parse_typed_formula(body)?);
        check_arg_counts(&expr)?;
        let rewrite = cella_xlsx::needs_file_rewrite(&expr);
        let mut cell = Cell::formula(Formula::from_expr_at(expr, at, shapes, rewrite));
        cell.style = style;
        // Formulas whose result is a date/time get a format from functions like TODAY().
        if wb.styles.get(style).num_fmt.as_str() == "General" {
            let f = cell.formula.as_ref().map(|f| f.text_at(at).unwrap_or_default().to_ascii_uppercase()).unwrap_or_default();
            let auto = if f.starts_with("TODAY(")
                || f.starts_with("DATE(")
                || f.starts_with("EDATE(")
                || f.starts_with("EOMONTH(")
                || f.starts_with("WORKDAY(")
            {
                Some("m/d/yyyy")
            } else if f.starts_with("NOW(") {
                Some("m/d/yyyy h:mm")
            } else if f.starts_with("TIME(") {
                Some("h:mm AM/PM")
            } else {
                None
            };
            if let Some(code) = auto {
                cell.style = wb.styles.derive(style, |s| s.num_fmt = cella_model::NumFmt::new(code));
            }
        }
        return Ok(Some(cell));
    }
    let mut parsed = cella_core::parse::parse_input(input, wb.date_system);
    // Like Excel's automatic percent entry: a bare number of 1 or more typed into a cell already
    // formatted as a percentage is a percent (3 -> 3%); smaller numbers are taken as fractions.
    if parsed.format.is_none()
        && !input.contains('%')
        && wb.styles.get(style).num_fmt.as_str().ends_with('%')
        && let Value::Number(n) = parsed.value
        && n.abs() >= 1.0
    {
        parsed.value = Value::Number(n / 100.0);
    }
    let mut style = style;
    if let Some(code) = parsed.format {
        let cur = wb.styles.get(style).num_fmt.as_str().to_string();
        if cur == "General" {
            style = wb.styles.derive(style, |s| s.num_fmt = cella_model::NumFmt::new(code));
        }
    }
    // Wrap text automatically when the input has line breaks (Alt+Enter).
    if input.contains('\n') && !wb.styles.get(style).align.wrap {
        style = wb.styles.derive(style, |s| s.align.wrap = true);
    }
    Ok(Some(Cell { value: parsed.value, formula: None, style }))
}

/// Parses a formula as it is typed (without the `=`). Excel closes missing parentheses for you,
/// and refuses a formula that still doesn't parse.
pub(crate) fn parse_typed_formula(body: &str) -> Result<cella_formula::Expr> {
    // Excel closes missing parentheses for you.
    let parsed = cella_formula::parse_closing_parens(body, cella_formula::parse);
    parsed.map_err(|e| EngineError::Other(format!("There's a problem with this formula: {e}")))
}

/// Like Excel, a formula that calls a built-in function with too few or too many arguments is
/// refused when it's entered, rather than stored to show `#VALUE!`. Functions the registry doesn't
/// hold (special forms like LET, LAMBDA, OFFSET, INDIRECT, SUBTOTAL), defined LAMBDA names and
/// unknown functions are skipped.
pub(crate) fn check_arg_counts(expr: &cella_formula::Expr) -> Result<()> {
    let mut bad = None;
    expr.walk(&mut |e| {
        if bad.is_none()
            && let cella_formula::Expr::Call(name, args) = e
            && let Some(spec) = cella_functions::lookup(name)
            && !spec.accepts(args.len())
        {
            let few = args.len() < spec.min_args;
            bad = Some(format!("{} has too {} arguments. Use {}", spec.name, if few { "few" } else { "many" }, spec.signature));
        }
    });
    match bad {
        Some(msg) => Err(EngineError::Other(msg)),
        None => Ok(()),
    }
}

/// Whether `range` touches a non-anchor cell of a merged area on `sh`: the anchor is the only
/// cell of a merge that may hold a value, so a write landing on any other cell of the merge
/// would break that. (An intersection that is exactly the anchor is fine.)
fn hits_merged_slave(sh: &Sheet, range: RangeRef) -> bool {
    sh.merges.iter().any(|m| match m.intersection(&range) {
        Some(r) => !(r.is_single() && r.start == m.start),
        None => false,
    })
}

/// The refusal for a style-changing write onto a locked cell while the sheet's `format_cells`
/// tick is off, or `None` when the write may proceed. The commit guard (`check_protection`)
/// only sees cells stored before the edit, so style-only writers (format painter,
/// paste-special formats) pre-check never-stored blanks themselves: a locked blank whose
/// effective style would change refuses whole here instead of slipping past the guard.
/// `style_changes` is the caller's content comparison of old vs new style.
fn locked_style_refusal(sh: &Sheet, wb: &Workbook, unlocked: &[(String, String)], c: CellRef, style_changes: bool) -> Option<String> {
    if !style_changes || !sh.is_protected() {
        return None;
    }
    if sh.protection.as_ref().is_some_and(|pr| pr.format_cells) {
        return None;
    }
    if !wb.styles.get(sh.style_id(c)).protection.locked {
        return None;
    }
    locked_cell_error(sh, c, unlocked)
}

fn cell_set(s: &mut Session, p: &Json) -> Result<Json> {
    let sheet = target_sheet(s, p)?;
    let at = match cell_param_on(s, p, "cell", sheet)? {
        Some(c) => c,
        None => s.doc()?.selection.active,
    };
    // Both spellings take a string, number or boolean, as typed (#697).
    let input = p.get("input").or_else(|| p.get("value")).map(json_to_input).ok_or_else(|| bad("cell.set", "missing `input` (or `value`)"))?;
    let array = bool_param(p, "array").unwrap_or(false);
    let d = s.doc()?;
    if let Some(sh) = d.wb.sheet(sheet)
        && sh.is_protected()
        && d.wb.styles.get(sh.style_id(at)).protection.locked
        && let Some(m) = locked_cell_error(sh, at, &d.unlocked_ranges)
    {
        return Err(EngineError::Other(m));
    }
    let active_sheet = s.doc()?.wb.active_sheet;
    edit(s, |cx| {
        if array {
            // Legacy Ctrl+Shift+Enter array formula over the selection, when the selection holds
            // the cell; a cell elsewhere (or on another sheet) gets a one-cell array.
            let selected = cx.sel.current();
            let range = if sheet == active_sheet && selected.contains(at) { selected } else { RangeRef::cell(at) };
            // A table header can't hold an array's value, and a table resizes under it.
            if !range.is_single() && cx.wb.sheet(sheet).is_some_and(|sh| sh.tables.iter().any(|t| t.range.intersects(&range))) {
                return Err(EngineError::Other("Multi-cell array formulas aren't allowed in tables.".into()));
            }
            // The array owns every cell of its range and its result is fitted to the range, but the
            // evaluator lays out at most `MAX_CELLS`. A larger range would be `#NUM!` and the cells
            // its range still covers would keep stale values that the save loses: the file says the
            // array owns them, so reading it back drops them (`sheet_read`'s legacy-array rule).
            // Excel refuses the entry too; an error here keeps every cell as it was.
            if range.count() > cella_calc::eval::MAX_CELLS {
                return Err(EngineError::Other(format!(
                    "An array formula can't cover more than {} cells. Select a smaller range.",
                    cella_calc::eval::MAX_CELLS
                )));
            }
            // An array entry writes only its anchor cell and clears cells holding a value or
            // formula (the loop below). A merge slave holds neither by construction — merges
            // live in `Sheet.merges`, arrays in the anchor cell's `Formula.array`, and the two
            // never share storage — so a slave inside the range is never written: the merge
            // merely blocks the array (#SPILL! at the anchor, the range still owned, its cells
            // protected later by the array check, not this one). Refuse only actual slave
            // writes: the anchor cell itself a slave, or a slave holding something the clear
            // loop would take.
            if let Some(sh) = cx.wb.sheet(sheet)
                && (hits_merged_slave(sh, RangeRef::cell(range.start))
                    || sh.merges.iter().any(|m| match m.intersection(&range) {
                        Some(r) => r.iter().any(|c| c != m.start && sh.cells.get(c).is_some_and(|x| !x.value.is_empty() || x.formula.is_some())),
                        None => false,
                    }))
            {
                return Err(EngineError::Other("Cannot change part of a merged cell.".into()));
            }
            let mut shapes = cella_formula::ShapeTable::default();
            let mut cell = input_to_cell(&input, sheet, range.start, &mut cx.wb, &mut shapes)?.unwrap_or_default();
            if let Some(f) = cell.formula.as_mut() {
                std::sync::Arc::make_mut(f).array = Some(Box::new(range));
            }
            let sh = cx.sheet_mut(sheet)?;
            // The array takes the whole range: other cells in it lose their contents. Every cell
            // that loses something is a change the recalc must see — a formula reading part of the
            // range (say `=MAX(A3:E10)-MIN(A3:E10)`) otherwise keeps its stale value while a full
            // recalc, which walks the whole sheet, gives the right one. Touching only the anchor was
            // exactly that bug (found by the command-sequence fuzzer, seed 295).
            let mut cleared: Vec<CellRef> = Vec::new();
            for c in range.iter().skip(1).take(1_000_000) {
                if let Some(old) = sh.cells.get(c).filter(|x| !x.value.is_empty() || x.formula.is_some()) {
                    let style = old.style;
                    sh.set_cell(c, Cell { style, ..Cell::default() });
                    cleared.push(c);
                }
            }
            sh.set_cell(range.start, cell);
            cx.touch(sheet, range.start);
            for c in cleared {
                cx.touch(sheet, c);
            }
            return Ok(Json::Null);
        }
        // The slave cell of a merge holds no value by construction; writing the target there
        // would put one there. The anchor (the merge's top-left) writes as usual.
        if let Some(sh) = cx.wb.sheet(sheet)
            && hits_merged_slave(sh, RangeRef::cell(at))
        {
            return Err(EngineError::Other("Cannot change part of a merged cell.".into()));
        }
        let mut shapes = cella_formula::ShapeTable::default();
        let cell = input_to_cell(&input, sheet, at, &mut cx.wb, &mut shapes)?;
        // Typing a non-blank value into the empty row directly below a table grows the
        // table by that row (Excel's auto-expansion), inside this same edit, so one undo
        // step takes back both the range and the typed value; the structured references
        // over the table then read the new row on the recalculation below.
        //
        // Geometry, pinned against how a totals row is stored: `Table.totals_range`
        // is the range's last row, so with a totals row the row directly below the data
        // *is* the totals row — typing there overwrites a totals cell and must not
        // expand — and the row below the totals row is not adjacent to the data area.
        // Only a table without a totals row expands here (its SUBTOTAL-free data range
        // ends at `range.end`, so the typed row is exactly the next data row); a totals
        // table never expands by typing, and its totals formulas are left untouched.
        // The right-edge analogue grows the table by the empty column directly right
        // when the typed cell lies within the table's rows, in the same edit. It is not
        // row expansion's mirror image, because a new column also needs a `TableColumn`
        // and, for a header-row table, a header cell: the name comes from the shared
        // header rule (`tables::header_names`) over the existing names plus the typed
        // text when the header row itself was typed, else a generated `ColumnN`; the
        // structural edit then lets the header reconciler write that name back into
        // the header cell and rename a duplicate the typed way. The refusals are pinned
        // where they are checked below: a totals-row slot is not a data column, a
        // non-text typing in the header row cannot name a column, and a column strip
        // that already holds values (or a merged slave) beside the table is never
        // claimed around them.
        let nonblank = cell.as_ref().is_some_and(|c| !c.value.is_empty() || c.formula.is_some());
        // The typed constant text, when the typing is one: the only thing that can name
        // a new column from the header row. A number, bool or formula typed there
        // expands nothing (its text rendering must not silently become a header).
        let typed_text = cell.as_ref().filter(|c| c.formula.is_none()).and_then(|c| c.value.as_text().map(|t| t.to_string()));
        let header_text_ok = typed_text.is_some();
        let grow_row = if nonblank {
            cx.wb.sheet(sheet).and_then(|sh| {
                if at.row >= MAX_ROWS || sh.cell(at).is_some_and(|x| !x.value.is_empty() || x.formula.is_some()) {
                    return None;
                }
                sh.tables.iter().position(|t| {
                    !t.totals_row
                        && at.row == t.range.end.row.saturating_add(1)
                        && (t.range.start.col..=t.range.end.col).contains(&at.col)
                        && !sh.tables.iter().any(|o| {
                            o.range.intersects(&RangeRef::new(CellRef::new(at.row, t.range.start.col), CellRef::new(at.row, t.range.end.col)))
                        })
                })
            })
        } else {
            None
        };
        let grow_col = if nonblank {
            cx.wb.sheet(sheet).and_then(|sh| {
                if sh.cell(at).is_some_and(|x| !x.value.is_empty() || x.formula.is_some()) {
                    return None;
                }
                sh.tables.iter().position(|t| {
                    at.col == t.range.end.col.saturating_add(1)
                        && (t.range.start.row..=t.range.end.row).contains(&at.row)
                        && !(t.totals_row && at.row == t.range.end.row)
                        && !(t.header_row && at.row == t.range.start.row && !header_text_ok)
                        && !sh.tables.iter().any(|o| {
                            o.range.intersects(&RangeRef::new(CellRef::new(t.range.start.row, at.col), CellRef::new(t.range.end.row, at.col)))
                        })
                        && (t.range.start.row..=t.range.end.row).all(|r| {
                            let c = CellRef::new(r, at.col);
                            c == at
                                || (sh.cell(c).is_none_or(|x| x.value.is_empty() && x.formula.is_none()) && !hits_merged_slave(sh, RangeRef::cell(c)))
                        })
                })
            })
        } else {
            None
        };
        if let Some(ti) = grow_row {
            let sh = cx.sheet_mut(sheet)?;
            // A sheet AutoFilter standing exactly over this table's filter range grows
            // with it, so the typed row is inside the range the filter menus read.
            let af_grows = sh.autofilter.as_ref().is_some_and(|af| sh.tables.get(ti).is_some_and(|t| af.range == t.filter_range()));
            if let Some(t) = sh.tables.get_mut(ti) {
                t.range.end.row = at.row;
            }
            if af_grows && let Some(af) = sh.autofilter.as_mut() {
                af.range.end.row = at.row;
            }
            cx.structural = true;
        }
        if let Some(ti) = grow_col {
            let sh = cx.sheet_mut(sheet)?;
            // A sheet AutoFilter standing exactly over this table's filter range grows
            // with it, as below. The name is minted before the range widens, by the
            // shared header rule over the existing names plus the typed header text
            // (when the header row itself was typed); the structural flag then runs
            // the header reconciler, which writes the same name into the header cell.
            let af_grows = sh.autofilter.as_ref().is_some_and(|af| sh.tables.get(ti).is_some_and(|t| af.range == t.filter_range()));
            let new_name = sh
                .tables
                .get(ti)
                .map(|t| {
                    let candidate = if t.header_row && at.row == t.range.start.row { typed_text.clone() } else { None };
                    let mut texts: Vec<Option<String>> = t.columns.iter().map(|c| Some(c.name.clone())).collect();
                    texts.push(candidate);
                    crate::tables::header_names(&texts).last().cloned().unwrap_or_default()
                })
                .unwrap_or_default();
            if let Some(t) = sh.tables.get_mut(ti) {
                t.range.end.col = at.col;
                t.columns.push(cella_model::TableColumn {
                    name: new_name,
                    totals: Default::default(),
                    totals_label: None,
                    formula: None,
                    unique_name: None,
                    xml: None,
                });
            }
            if af_grows && let Some(af) = sh.autofilter.as_mut() {
                af.range.end.col = at.col;
            }
            cx.structural = true;
        }
        let sh = cx.sheet_mut(sheet)?;
        match cell {
            Some(c) => sh.set_cell(at, c),
            None => {
                sh.remove_cell(at);
            }
        }
        cx.touch(sheet, at);
        Ok(Json::Null)
    })?;
    let v = s.doc()?.wb.sheet(sheet).map(|sh| sh.value(at)).unwrap_or_default();
    Ok(json!({"cell": at.a1(), "value": v.display()}))
}

pub(crate) fn json_to_input(v: &Json) -> String {
    match v {
        Json::Null => String::new(),
        Json::Bool(b) => {
            if *b {
                "TRUE".into()
            } else {
                "FALSE".into()
            }
        }
        Json::Number(n) => n.to_string(),
        Json::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// Coarse attribution for `CELLA_PROFILE` on a bulk write path: what it spends building cells
/// (dispatch, per-cell style reads, typed-input parsing, formula rewriting) against what it spends
/// writing them to the store. The clock is read at row boundaries only — never per cell — and
/// only when profiling. Attribution stays coarse on purpose: a row that mixes
/// stored cells with a blank writes its tail through `set_cell` inside the build segment.
struct WriteProfile {
    /// How the line the profile prints is labelled (`setValues`, `paste`).
    label: &'static str,
    build_ms: f64,
    write_ms: f64,
    last: std::time::Instant,
}

impl WriteProfile {
    fn start(label: &'static str) -> Option<Self> {
        std::env::var_os("CELLA_PROFILE")?;
        Some(Self { label, build_ms: 0.0, write_ms: 0.0, last: std::time::Instant::now() })
    }

    /// A row begins; the next segment is building its cells.
    fn row_started(&mut self) {
        self.last = std::time::Instant::now();
    }

    /// The row's cells are built; the next segment is the store write.
    fn built(&mut self) {
        let now = std::time::Instant::now();
        self.build_ms += now.duration_since(self.last).as_secs_f64() * 1000.0;
        self.last = now;
    }

    /// The row's cells are written.
    fn written(&mut self) {
        let now = std::time::Instant::now();
        self.write_ms += now.duration_since(self.last).as_secs_f64() * 1000.0;
        self.last = now;
    }

    fn print(&self, rows: usize, cells: usize) {
        eprintln!("{}: {rows} rows ({cells} cells), dispatch {:.1} ms, store write {:.1} ms", self.label, self.build_ms, self.write_ms);
    }
}

/// One pasted cell: written straight away, or buffered into the destination row it belongs to when
/// the paste walks rows left to right (`paste_special`'s `batch`), so the row reaches the store in
/// one call. A cell whose new picture is `None` buffers nothing for the picture buffer: the absence
/// is what the row's own write says, and eight million empty entries are a buffer the size of the
/// block.
fn write_cell(
    wb: &mut cella_model::Workbook,
    sheet: usize,
    dest: CellRef,
    new: Cell,
    picture: Option<std::sync::Arc<cella_model::CellPicture>>,
    batch: bool,
    buf: &mut Vec<(u32, Cell)>,
    pics: &mut Vec<(u32, std::sync::Arc<cella_model::CellPicture>)>,
) -> Result<()> {
    if batch {
        buf.push((dest.col, new));
        if let Some(picture) = picture {
            pics.push((dest.col, picture));
        }
        return Ok(());
    }
    let sh = wb.sheet_mut(sheet).ok_or_else(|| EngineError::Other("no such sheet".into()))?;
    sh.set_cell(dest, new);
    if let Some(picture) = picture {
        sh.cell_pictures.insert(dest, picture);
    }
    Ok(())
}

fn range_set_values(s: &mut Session, p: &Json) -> Result<Json> {
    let sheet = target_sheet(s, p)?;
    let start = target_range(s, p)?.start;
    let Some(rows) = p.get("values").and_then(Json::as_array) else { return Err(bad("range.setValues", "missing `values` (array of rows)")) };
    if rows.len() > MAX_ROWS as usize {
        return Err(bad("range.setValues", "too many rows"));
    }
    let cells: u64 = rows.iter().map(|row| row.as_array().map_or(1, |a| a.len()) as u64).sum();
    super::check_bulk(cells)?;
    // A bulk write lands on every cell of its block, slave cells included: refuse the whole
    // import rather than write a value into a merge's non-anchor cell.
    if let Some(sh) = s.doc()?.wb.sheet(sheet)
        && !sh.merges.is_empty()
    {
        for (ri, row) in rows.iter().enumerate() {
            let ncols = row.as_array().map_or(1, |a| a.len());
            for ci in 0..ncols {
                let Some(at) = start.offset(ri as i64, ci as i64) else { continue };
                if hits_merged_slave(sh, RangeRef::cell(at)) {
                    return Err(EngineError::Other("Cannot change part of a merged cell.".into()));
                }
            }
        }
    }
    // A data import writes what the source holds: "2024-03-04" stays that text instead of
    // becoming a serial number, and "=A1" stays that text instead of becoming a formula.
    let raw = bool_param(p, "raw").unwrap_or(false);
    let mut count = 0;
    // The shapes this command interns: a formula string written into a thousand cells is one
    // shape when it spells the same references (an absolute one, or a plain `=$A$1*2`), where
    // every cell used to hold its own tree.
    let mut shapes = cella_formula::ShapeTable::default();
    // A data import is mostly rows: the store builds a whole row in one pass (set_row_cells),
    // while a cell at a time pays a row lookup, a band lookup and a growth step each. A sheet
    // holding a cell picture keeps the per-cell way, because set_cell owns that rule.
    let row_batches = cells >= 64;
    let mut profile = WriteProfile::start("setValues");
    edit(s, |cx| {
        let mut batch: Vec<(u32, Cell)> = Vec::new();
        // Every cell below is built here, so its style is in hand: a bulk import that keeps the
        // destination's plain style owes no row a fit (see `Ctx::fit_plain`). A cell removed
        // (a null) or built with a wrapping/large style turns the claim off.
        cx.fit_plain = true;
        for (ri, row) in rows.iter().enumerate() {
            if let Some(prof) = profile.as_mut() {
                prof.row_started();
            }
            let cols: &[Json] = match row.as_array() {
                Some(a) => a,
                None => std::slice::from_ref(row),
            };
            batch.clear();
            let mut bulk = row_batches && cx.wb.sheet(sheet).is_some_and(|sh| sh.cell_pictures.is_empty());
            for (ci, v) in cols.iter().enumerate() {
                let Some(at) = start.offset(ri as i64, ci as i64) else { continue };
                let cell = match v {
                    Json::Number(n) => {
                        let style = cx.wb.sheet(sheet).map(|sh| sh.style_id(at)).unwrap_or_default();
                        Some(Cell { value: Value::number(n.as_f64().unwrap_or(0.0)), formula: None, style })
                    }
                    Json::Bool(b) => {
                        let style = cx.wb.sheet(sheet).map(|sh| sh.style_id(at)).unwrap_or_default();
                        Some(Cell { value: Value::Bool(*b), formula: None, style })
                    }
                    Json::String(t) if raw => {
                        let style = cx.wb.sheet(sheet).map(|sh| sh.style_id(at)).unwrap_or_default();
                        Some(Cell { value: Value::text(t.as_str()), formula: None, style })
                    }
                    // Only a typed input can be blank (an empty string) or a formula, and only a
                    // typed input needs its text built: a number's own spelling is never used.
                    _ => input_to_cell(&json_to_input(v), sheet, at, &mut cx.wb, &mut shapes)?,
                };
                if cx.fit_plain {
                    cx.fit_plain = match cell.as_ref() {
                        Some(c) => {
                            let st = cx.wb.styles.get(c.style);
                            st.font.size <= cella_model::DEFAULT_FONT_SIZE && !st.align.wrap
                        }
                        None => false,
                    };
                }
                match cell {
                    Some(c) if bulk => batch.push((at.col, c)),
                    Some(c) => cx.sheet_mut(sheet)?.set_cell(at, c),
                    None => {
                        // Flush the prefix before switching to individual writes for this row.
                        let sh = cx.sheet_mut(sheet)?;
                        if bulk && !batch.is_empty() {
                            // The batch overwrites these cells wholesale: drop their old rich
                            // runs, as `set_cell` does, or they stay as orphans spelling text
                            // that is no longer there. Only the batched columns — a neighbour
                            // this row never writes keeps its runs.
                            for (col, _) in &batch {
                                sh.rich_texts.remove(&CellRef::new(at.row, *col));
                                sh.external_caches.remove(&CellRef::new(at.row, *col));
                            }
                            sh.set_row_cells(at.row, &mut batch);
                        }
                        bulk = false;
                        sh.remove_cell(at);
                    }
                }
                cx.touch(sheet, at);
                count += 1;
            }
            if let Some(prof) = profile.as_mut() {
                prof.built();
            }
            if bulk && !batch.is_empty() {
                let mut batch = std::mem::take(&mut batch);
                if let Some(r) = start.row.checked_add(ri as u32) {
                    // Same rule as the prefix flush above: the batched cells are overwritten,
                    // so their old rich runs go with them — and only theirs.
                    let sh = cx.sheet_mut(sheet)?;
                    for (col, _) in &batch {
                        sh.rich_texts.remove(&CellRef::new(r, *col));
                        sh.external_caches.remove(&CellRef::new(r, *col));
                    }
                    sh.set_row_cells(r, &mut batch);
                }
            }
            if let Some(prof) = profile.as_mut() {
                prof.written();
            }
        }
        Ok(())
    })?;
    if let Some(prof) = profile {
        prof.print(rows.len(), count);
    }
    Ok(json!({"cells": count}))
}

fn range_fill(s: &mut Session, p: &Json) -> Result<Json> {
    let sheet = target_sheet(s, p)?;
    let ranges = target_ranges(s, p)?;
    let input = str_param(p, "input").unwrap_or("").to_string();
    let origin = s.doc()?.selection.active;
    edit(s, |cx| {
        // Each cell gets what typing the input there gives: the automatic number format where
        // it's General, its own format otherwise, text where it's Text. That depends only on
        // the cell's style, so the input is parsed once per style.
        // The input as it was entered, parsed once per style: every cell of the fill then shares
        // its shape and prints its own text from it.
        let mut by_style: std::collections::HashMap<StyleId, Option<Cell>> = std::collections::HashMap::new();
        let mut shapes = cella_formula::ShapeTable::default();
        // Filling a range writes every cell of it, slave cells included: refuse whole rather
        // than write into a merge's non-anchor cell.
        if let Some(sh) = cx.wb.sheet(sheet)
            && ranges.iter().any(|r| hits_merged_slave(sh, *r))
        {
            return Err(EngineError::Other("Cannot change part of a merged cell.".into()));
        }
        for r in &ranges {
            if r.count() > 2_000_000 {
                return Err(bad("range.fill", "range too large"));
            }
            for at in r.iter() {
                let style = cx.wb.sheet(sheet).map(|sh| sh.style_id(at)).unwrap_or_default();
                let base = match by_style.get(&style) {
                    Some(c) => c.clone(),
                    None => {
                        let mut c = input_to_cell(&input, sheet, at, &mut cx.wb, &mut shapes)?;
                        // The input is the text typed at the *active* cell, and every other cell of
                        // the selection adjusts from there — so its shape is the one interned at
                        // `origin`, not at whichever cell happened to carry this style first.
                        if let Some(formula) = c.as_mut().and_then(|cell| cell.formula.as_ref()).cloned() {
                            let rewrite = formula.shape().is_some_and(|s| s.file_rewrite);
                            // The text as it was entered at `at`, re-anchored at the origin the
                            // rest of the fill adjusts from.
                            let text = formula.text_at(at).unwrap_or_default();
                            let entered = Formula::new_at(&text, origin, &mut shapes, rewrite);
                            if let Some(cell) = c.as_mut() {
                                cell.formula = Some(std::sync::Arc::new(entered));
                            }
                        }
                        by_style.insert(style, c.clone());
                        c
                    }
                };
                let mut cell = base.unwrap_or_default();
                // One shape for the whole fill: the destination shares it and only prints its own
                // text, unless a reference of it would fall off the sheet (then it is materialised
                // with the `#REF!` Excel shows, once for that cell).
                if let Some(f) = &cell.formula
                    && let Some(moved) = f.copied_to(origin, at)
                {
                    cell.formula = Some(std::sync::Arc::new(moved));
                }
                cx.sheet_mut(sheet)?.set_cell(at, cell);
                cx.touch(sheet, at);
            }
        }
        Ok(Json::Null)
    })
}

// ---------------------------------------------------------------- selection

/// Whether the cell may be selected: a protected sheet can forbid selecting locked and/or unlocked cells.
fn cell_selectable(wb: &cella_model::Workbook, sheet: &cella_model::Sheet, c: CellRef) -> bool {
    let Some(p) = sheet.protection.as_ref() else { return true };
    if wb.styles.get(sheet.style_id(c)).protection.locked { p.select_locked } else { p.select_unlocked }
}

fn selection_set(s: &mut Session, p: &Json) -> Result<Json> {
    if p.get("sheet").is_some() {
        let i = target_any_sheet(s, p)?;
        s.doc_mut()?.wb_switch_sheet(i);
    } else if let Some(r) = str_param(p, "range").or_else(|| str_param(p, "cell"))
        && let (Some(_), _) = split_sheet(r)
    {
        let i = target_any_sheet(s, p)?;
        s.doc_mut()?.wb_switch_sheet(i);
    }
    let ranges = target_ranges(s, p)?;
    let active = cell_param(s, p, "active")?;
    let d = s.doc_mut()?;
    let active = active.or_else(|| ranges.last().map(|r| r.start)).unwrap_or_default();
    let mut sel = crate::Selection { active, anchor: ranges.last().map(|r| r.start).unwrap_or(active), ranges };
    if let Some(sh) = d.wb.active() {
        sel.expand_merges(sh);
        if !cell_selectable(&d.wb, sh, sel.active) {
            return Err(EngineError::Other("The cell you are trying to change is on a protected sheet that does not allow selecting it.".into()));
        }
    }
    d.selection = sel;
    Ok(json!({"selection": d.selection.a1(), "active": d.selection.active.a1()}))
}

impl crate::DocState {
    /// Switches the active sheet, remembering each sheet's selection.
    pub fn wb_switch_sheet(&mut self, i: usize) {
        if i >= self.wb.sheets.len() || i == self.wb.active_sheet {
            return;
        }
        let cur = self.wb.active_sheet;
        if self.sheet_selections.len() < self.wb.sheets.len() {
            self.sheet_selections.resize(self.wb.sheets.len(), crate::Selection::default());
        }
        if let Some(slot) = self.sheet_selections.get_mut(cur) {
            *slot = self.selection.clone();
        }
        // The active sheet is view state: change it without making the workbook dirty.
        let dirty = self.is_dirty();
        let wb = std::sync::Arc::make_mut(&mut self.wb);
        wb.active_sheet = i;
        if !dirty {
            self.saved = self.wb.clone();
        }
        self.selection = self.sheet_selections.get(i).cloned().unwrap_or_default();
    }
}

fn selection_move(s: &mut Session, p: &Json) -> Result<Json> {
    let dr = p.get("dr").and_then(Json::as_i64).unwrap_or(0);
    let dc = p.get("dc").and_then(Json::as_i64).unwrap_or(0);
    let extend = bool_param(p, "extend").unwrap_or(false);
    let jmp = bool_param(p, "jump").unwrap_or(false);
    let d = s.doc_mut()?;
    let Some(sheet) = d.wb.active() else { return Err(EngineError::NoDocument) };
    let sel = &mut d.selection;
    // Extension moves the far corner, not the active cell.
    let from = if extend { sel.moving_end() } else { sel.active };
    // Skip hidden rows/columns and step over merged areas.
    let mut to = if jmp {
        jump(sheet, from, dr.signum(), dc.signum())
    } else {
        let mut t = from.offset_clamped(dr, dc);
        let mut guard = 0;
        while (sheet.is_row_hidden(t.row) || sheet.is_col_hidden(t.col)) && guard < 100_000 {
            let n = t.offset_clamped(dr.signum(), dc.signum());
            if n == t {
                break;
            }
            t = n;
            guard += 1;
        }
        if !extend && let Some(m) = sheet.merge_at(from) {
            // Leaving a merged cell moves from its edge.
            if dr > 0 {
                t = CellRef::new(m.end.offset_clamped(dr, 0).row, from.col);
            } else if dc > 0 {
                t = CellRef::new(from.row, m.end.offset_clamped(0, dc).col);
            }
        }
        t
    };
    if let Some(m) = sheet.merge_at(to)
        && !extend
    {
        to = m.start;
    }
    if !extend && !cell_selectable(&d.wb, sheet, to) {
        // Step on to the next selectable cell in the same direction; stay put if there is none.
        let (sr, sc) = (dr.signum(), dc.signum());
        let mut t = to;
        let mut found = false;
        if !jmp && (sr, sc) != (0, 0) {
            for _ in 0..10_000 {
                let n = t.offset_clamped(sr, sc);
                if n == t {
                    break;
                }
                t = n;
                if !sheet.is_row_hidden(t.row) && !sheet.is_col_hidden(t.col) && cell_selectable(&d.wb, sheet, t) {
                    found = true;
                    break;
                }
            }
        }
        if !found {
            return Ok(json!({"selection": sel.a1(), "active": sel.active.a1()}));
        }
        to = t;
    }
    if extend {
        sel.extend_to(to);
        sel.expand_merges(sheet);
    } else {
        *sel = crate::Selection::at(to);
        if let Some(m) = sheet.merge_at(to) {
            sel.ranges = vec![m];
        }
    }
    Ok(json!({"selection": sel.a1(), "active": sel.active.a1()}))
}

/// Ctrl+. (Next Corner of Selection): the active cell moves to the next corner of the selected
/// area, clockwise, and becomes the anchor. The corners that are in a hidden line, that the
/// sheet's protection doesn't let you select, or that lead out of the area are skipped.
fn selection_next_corner(s: &mut Session, _: &Json) -> Result<Json> {
    let d = s.doc_mut()?;
    let Some(sheet) = d.wb.active() else { return Err(EngineError::NoDocument) };
    let area = d.selection.current();
    let stop = |c: CellRef| {
        Some(sheet.merge_at(c).map_or(c, |m| m.start))
            .filter(|c| area.contains(*c) && !sheet.is_row_hidden(c.row) && !sheet.is_col_hidden(c.col) && cell_selectable(&d.wb, sheet, *c))
    };
    let mut next = d.selection.clone();
    next.next_corner_by(stop);
    d.selection = next;
    Ok(json!({"active": d.selection.active.a1(), "selection": d.selection.a1()}))
}

fn selection_next(s: &mut Session, p: &Json) -> Result<Json> {
    let fwd = bool_param(p, "forward").unwrap_or(true);
    let by_row = bool_param(p, "byRow").unwrap_or(false);
    let d = s.doc_mut()?;
    d.selection.cycle(fwd, by_row);
    Ok(json!({"active": d.selection.active.a1()}))
}

fn select_all(s: &mut Session, _: &Json) -> Result<Json> {
    let d = s.doc_mut()?;
    let Some(sheet) = d.wb.active() else { return Err(EngineError::NoDocument) };
    let region = current_region(sheet, d.selection.active);
    let all = RangeRef::all();
    let r = if region.is_single() || d.selection.current() == region { all } else { region };
    let active = d.selection.active;
    d.selection = crate::Selection { active, anchor: r.start, ranges: vec![r] };
    Ok(json!({"selection": d.selection.a1()}))
}

fn select_region(s: &mut Session, _: &Json) -> Result<Json> {
    let d = s.doc_mut()?;
    let Some(sheet) = d.wb.active() else { return Err(EngineError::NoDocument) };
    let r = current_region(sheet, d.selection.active);
    let active = d.selection.active;
    d.selection = crate::Selection { active, anchor: r.start, ranges: vec![r] };
    Ok(json!({"selection": d.selection.a1()}))
}

fn select_row(s: &mut Session, _: &Json) -> Result<Json> {
    let d = s.doc_mut()?;
    let r = d.selection.current();
    let active = d.selection.active;
    d.selection = crate::Selection { active, anchor: CellRef::new(r.start.row, 0), ranges: vec![RangeRef::rows(r.start.row, r.end.row)] };
    Ok(json!({"selection": d.selection.a1()}))
}

fn select_col(s: &mut Session, _: &Json) -> Result<Json> {
    let d = s.doc_mut()?;
    let r = d.selection.current();
    let active = d.selection.active;
    d.selection = crate::Selection { active, anchor: CellRef::new(0, r.start.col), ranges: vec![RangeRef::cols(r.start.col, r.end.col)] };
    Ok(json!({"selection": d.selection.a1()}))
}

pub(super) fn go_to(s: &mut Session, p: &Json) -> Result<Json> {
    let Some(reference) = str_param(p, "reference").or_else(|| str_param(p, "range")) else { return Err(bad("edit.goTo", "missing `reference`")) };
    // A defined name or table?
    let d = s.doc()?;
    let resolved = if RangeRef::parse(split_sheet(reference).1).is_none() {
        let sheet = d.wb.active_sheet;
        if let Some(n) = d.wb.name(reference, sheet) {
            n.formula.clone()
        } else if let Some((si, ti)) = d.wb.table(reference) {
            // As in Excel, a table's name stands for its data, without the header and totals rows.
            let t = d.wb.sheet(si).and_then(|sh| sh.tables.get(ti)).map(|t| t.data_range().unwrap_or(t.range).a1()).unwrap_or_default();
            format!("{}!{}", cella_core::quote_sheet(&d.wb.sheet(si).map(|s| s.name.clone()).unwrap_or_default()), t)
        } else {
            return Err(EngineError::Other("Reference isn't valid.".into()));
        }
    } else {
        reference.to_string()
    };
    let resolved = resolved.replace('$', "");
    selection_set(s, &json!({"range": resolved}))
}

fn go_to_special(s: &mut Session, p: &Json) -> Result<Json> {
    let kind = str_param(p, "kind").unwrap_or("blanks");
    let d = s.doc()?;
    let Some(sheet) = d.wb.active() else { return Err(EngineError::NoDocument) };
    let scope = if d.selection.is_single_cell() { sheet.used_range().unwrap_or(RangeRef::cell(d.selection.active)) } else { d.selection.bounds() };
    if kind == "lastCell" {
        let c = sheet.used_range().map(|r| r.end).unwrap_or_default();
        return selection_set(s, &json!({"cell": c.a1()}));
    }
    if kind == "currentRegion" {
        return select_region(s, &json!({}));
    }
    let mut hits: Vec<CellRef> = Vec::new();
    if scope.count() > 4_000_000 {
        return Err(bad("edit.goToSpecial", "range too large"));
    }
    for c in scope.iter() {
        let cell = sheet.cell(c);
        let v = sheet.value(c);
        let ok = match kind {
            "blanks" => v.is_empty(),
            "constants" => cell.is_some_and(|x| x.formula.is_none() && !x.value.is_empty()),
            "formulas" => cell.is_some_and(|x| x.formula.is_some()),
            "comments" | "notes" => sheet.comments.contains_key(&c),
            "errors" => v.is_error(),
            "numbers" => v.is_number(),
            "text" => v.is_text(),
            "visible" => !sheet.is_row_hidden(c.row) && !sheet.is_col_hidden(c.col),
            "conditionalFormats" => sheet.cond_formats.iter().any(|cf| cf.ranges.iter().any(|r| r.contains(c))),
            "dataValidation" => sheet.validations.iter().any(|dv| dv.ranges.iter().any(|r| r.contains(c))),
            _ => return Err(bad("edit.goToSpecial", format!("unknown kind `{kind}`"))),
        };
        if ok {
            hits.push(c);
        }
    }
    if hits.is_empty() {
        return Err(EngineError::Other("No cells were found.".into()));
    }
    let ranges = coalesce(&hits);
    let d = s.doc_mut()?;
    d.selection = crate::Selection { active: hits[0], anchor: hits[0], ranges };
    Ok(json!({"selection": d.selection.a1(), "count": hits.len()}))
}

/// Merges cells into vertical runs per column (a compact multi-area selection).
fn coalesce(cells: &[CellRef]) -> Vec<RangeRef> {
    let mut sorted = cells.to_vec();
    sorted.sort_by_key(|c| (c.col, c.row));
    let mut out: Vec<RangeRef> = Vec::new();
    for c in sorted {
        if let Some(last) = out.last_mut()
            && last.start.col == c.col
            && last.end.col == c.col
            && last.end.row + 1 == c.row
        {
            last.end.row = c.row;
            continue;
        }
        out.push(RangeRef::cell(c));
    }
    if out.len() > 2000 {
        out.truncate(2000);
    }
    out
}

// ---------------------------------------------------------------- history

fn undo(s: &mut Session, p: &Json) -> Result<Json> {
    let steps = u32_param(p, "steps").unwrap_or(1).max(1);
    let d = s.doc_mut()?;
    let mut label = String::new();
    let now = d.wb.clone();
    // The formula cells the undone steps changed, when every one of them recorded them: a restore
    // that knows them re-inserts those nodes and reads the snapshot's formula for them alone — no
    // page of a spilled snapshot is decoded to find out what changed (see `Calc::restore_cells`).
    let mut cells: Option<Vec<(usize, cella_core::CellRef)>> = Some(Vec::new());
    for _ in 0..steps {
        let Some(mut e) = d.undo.pop() else { break };
        let cur_wb = d.wb.clone();
        // Redo goes back to the undone edit's cells, not wherever the user clicked before undoing (#1855).
        let cur_selection = e.selection.clone();
        label = e.label.clone();
        // A snapshot the byte budget spilled stays paged: it becomes the live workbook as it is,
        // and the pages are read as cells in them are read. Nothing is decoded here.
        let delta = e.formula_delta.take();
        match (cells.as_mut(), delta.as_ref()) {
            (Some(all), Some(delta)) => all.extend_from_slice(delta),
            _ => cells = None,
        }
        d.wb = e.wb;
        d.selection = e.selection;
        let (dropped, evicted) = crate::push_restored(&mut d.redo, label.clone(), cur_wb, &d.wb, cur_selection, delta);
        d.history_dropped += dropped as u64;
        d.defer_release(evicted);
    }
    super::extra::keep_watch_list(&now, &mut d.wb);
    // The snapshot carries the values the undone edit replaced, so nothing is recalculated: only
    // the graph the edit changed is put back (see `Calc::restore` and `Calc::restore_cells`).
    match cells {
        Some(cells) => d.calc.restore_cells(&d.wb, &cells),
        None => d.calc.restore(&now, &d.wb),
    };
    d.revision += 1;
    // An undone step can put an older model back (a query's load, a table removed), so the SQL
    // engine's copy of the model is stale from here.
    s.model_changed();
    Ok(json!({"undone": label}))
}

fn redo(s: &mut Session, p: &Json) -> Result<Json> {
    let steps = u32_param(p, "steps").unwrap_or(1).max(1);
    let d = s.doc_mut()?;
    let mut label = String::new();
    let now = d.wb.clone();
    let mut cells: Option<Vec<(usize, cella_core::CellRef)>> = Some(Vec::new());
    for _ in 0..steps {
        let Some(mut e) = d.redo.pop() else { break };
        let cur_wb = d.wb.clone();
        let cur_selection = d.selection.clone();
        label = e.label.clone();
        let delta = e.formula_delta.take();
        match (cells.as_mut(), delta.as_ref()) {
            (Some(all), Some(delta)) => all.extend_from_slice(delta),
            _ => cells = None,
        }
        d.wb = e.wb;
        d.selection = e.selection;
        let (dropped, evicted) = crate::push_restored(&mut d.undo, label.clone(), cur_wb, &d.wb, cur_selection, delta);
        d.history_dropped += dropped as u64;
        d.defer_release(evicted);
    }
    super::extra::keep_watch_list(&now, &mut d.wb);
    match cells {
        Some(cells) => d.calc.restore_cells(&d.wb, &cells),
        None => d.calc.restore(&now, &d.wb),
    };
    d.revision += 1;
    s.model_changed();
    Ok(json!({"redone": label}))
}

// ---------------------------------------------------------------- clipboard

/// The source rows a clipboard block reads, in paste order: the packed visible rows when
/// the copied range held filter-hidden rows (`Clipboard::packed_rows`), else every row of
/// the range in order.
fn clipboard_src_rows(clip: &Clipboard) -> Vec<u32> {
    if clip.packed_rows.is_empty() {
        (0..clip.range.height()).map(|i| clip.range.start.row.saturating_add(i)).collect()
    } else {
        clip.packed_rows.iter().map(|o| clip.range.start.row.saturating_add(*o)).collect()
    }
}

/// The packed row offsets of `range` on `sh`: `Some(offsets)` (possibly empty, when every
/// row is filter-hidden) if the range holds a row a filter hides, `None` when it holds
/// none and the whole range packs as-is. Rows hidden by hand are packed like visible rows
/// — the test is `is_row_filtered`, never plain hidden (`visible_ranges`).
fn packed_row_offsets(sh: &Sheet, range: RangeRef) -> Option<Vec<u32>> {
    if sh.filter_row_ranges().is_empty() {
        return None;
    }
    let vis = visible_ranges(sh, &[range]);
    if vis.len() == 1 && vis[0] == range {
        return None;
    }
    let mut offsets: Vec<u32> = Vec::new();
    for r in vis {
        for row in r.start.row..=r.end.row {
            offsets.push(row - range.start.row);
        }
    }
    Some(offsets)
}

/// The `count` destination rows a paste starting at `at_row` lands on, top to bottom:
/// successive rows no filter hides. A row hidden by hand counts like a visible row. The
/// list stops at the grid edge, so a paste that runs off the bottom comes back short.
fn dest_visible_rows(sh: Option<&Sheet>, at_row: u32, count: u32) -> Vec<u32> {
    let mut out: Vec<u32> = Vec::with_capacity((count as usize).min(1 << 20));
    let mut row = at_row;
    while out.len() < count as usize && row < MAX_ROWS {
        if sh.is_none_or(|sh| !sh.is_row_filtered(row)) {
            out.push(row);
        }
        row += 1;
    }
    out
}

fn copy_impl(s: &mut Session, p: &Json, cut: bool) -> Result<Json> {
    copy_impl_with(s, p, cut, true)
}

/// [`copy_impl`] with the tab-separated text under control. A move (`range_move`) cuts and pastes in
/// one command, so the text it would put on the system clipboard is never read — and building it
/// formats every cell of the block: seconds on a thousand-column sheet.
fn copy_impl_with(s: &mut Session, p: &Json, cut: bool, with_text: bool) -> Result<Json> {
    // The clock is read only when profiling (the `cfg!` is a constant, so the
    // branch does not survive compilation there), and only when `CELLA_PROFILE` asks for it.
    let probe = std::env::var_os("CELLA_PROFILE").is_some();
    let t_copy_start = probe.then(std::time::Instant::now);
    let multiple = || EngineError::Other("This action won't work on multiple selections.".into());
    let sheet = target_sheet(s, p)?;
    let ranges = target_ranges(s, p)?;
    if ranges.len() > 1 && cut {
        return Err(multiple());
    }
    // The selection as made (untrimmed), for Insert Copied Cells.
    let selected = ranges.first().copied().unwrap_or_default();
    let d = s.doc()?;
    let Some(sh) = d.wb.sheet(sheet) else { return Err(EngineError::NoDocument) };
    let trim = |range: RangeRef| {
        if range.is_full_cols() || range.is_full_rows() {
            let used = sh.used_range().unwrap_or(RangeRef::cell(range.start));
            range.intersection(&used.union(&RangeRef::cell(range.start))).unwrap_or(range)
        } else {
            range
        }
    };
    let (wb, range, areas) = if ranges.len() > 1 {
        let areas: Vec<RangeRef> = ranges.iter().map(|r| trim(*r)).collect();
        let (wb, block) = slide_together(&d.wb, sheet, &areas).ok_or_else(multiple)?;
        (std::sync::Arc::new(wb), block, areas)
    } else {
        (d.wb.clone(), trim(ranges.first().copied().unwrap_or_default()), Vec::new())
    };
    // A single-area copy packs only the rows no filter hides — the same rows the copied
    // text leaves out, except that a hand-hidden row is packed here: the internal
    // clipboard carries cells, and a hand-hidden row's cells are ordinary cells. A
    // multi-area copy packs physically in `slide_together` instead.
    let packed_rows: Vec<u32> = if ranges.len() == 1 {
        match d.wb.sheet(sheet).and_then(|src| packed_row_offsets(src, range)) {
            None => Vec::new(),
            Some(rows) if rows.is_empty() => {
                return Err(EngineError::Other("The copied area only contains rows hidden by a filter.".into()));
            }
            Some(rows) => rows,
        }
    } else {
        Vec::new()
    };
    let t_probe = probe.then(std::time::Instant::now);
    let text = if with_text { crate::display::range_text(&wb, sheet, range) } else { String::new() };
    if let (Some(t_probe), Some(t_copy_start)) = (t_probe, t_copy_start) {
        let (text_ms, all_ms) = (t_probe.elapsed().as_secs_f64() * 1000.0, t_copy_start.elapsed().as_secs_f64() * 1000.0);
        eprintln!("copy: text {text_ms:.0} ms, whole {all_ms:.0} ms, {} cells", range.count());
    }
    // The HTML rendering is for the host clipboard (UI); it can reach 4 MB, so agents and
    // scripts get it only when they ask for it.
    let html = if p.get("html").and_then(Json::as_bool) == Some(true) { crate::io::range_html(&wb, sheet, range, &text) } else { None };
    let clip = Clipboard { wb, sheet, range, selected, packed_rows, cut, doc_uid: d.uid, text: text.clone(), areas };
    s.clipboard = Some(clip);
    let mut result = json!({"range": range.a1(), "text": text});
    if let Some(html) = html {
        result["html"] = Json::String(html);
    }
    Ok(result)
}

/// Excel copies a multi-area selection only when the areas line up: all cover the same rows (they
/// slide together side by side, left to right) or all cover the same columns (stacked, top to
/// bottom), without overlapping. Returns a copy of the workbook whose sheet holds the areas packed
/// into one block at the first area's place, and that block. Formulas travel as their values, as
/// in Excel. `None` when the areas don't line up.
fn slide_together(wb: &cella_model::Workbook, sheet: usize, areas: &[RangeRef]) -> Option<(cella_model::Workbook, RangeRef)> {
    let first = *areas.first()?;
    let across = areas.iter().all(|a| a.start.row == first.start.row && a.end.row == first.end.row);
    let down = areas.iter().all(|a| a.start.col == first.start.col && a.end.col == first.end.col);
    let mut sorted = areas.to_vec();
    if across {
        sorted.sort_by_key(|a| a.start.col);
    } else if down {
        sorted.sort_by_key(|a| a.start.row);
    } else {
        return None;
    }
    if sorted.windows(2).any(|w| matches!(w, [a, b] if a.intersects(b))) {
        return None;
    }
    let anchor = sorted.first()?.start;
    // Rows a filter hides are not packed (a hand-hidden row is): across areas share one
    // row span, so they share its visible rows; stacked areas pack each area's visible
    // rows in turn. The block is only as tall as the rows actually packed.
    let src0 = wb.sheet(sheet)?;
    let visible_in = |span: &RangeRef| -> Vec<u32> { (span.start.row..=span.end.row).filter(|&r| !src0.is_row_filtered(r)).collect() };
    let common_visible: Vec<u32> = if across { visible_in(&first) } else { Vec::new() };
    let (h, w) = if across {
        (common_visible.len() as u32, sorted.iter().map(RangeRef::width).fold(0u32, u32::saturating_add))
    } else {
        (sorted.iter().map(|a| visible_in(a).len() as u32).fold(0u32, u32::saturating_add), first.width())
    };
    if h == 0 || w == 0 {
        return None;
    }
    let block = RangeRef::new(anchor, anchor.offset(i64::from(h) - 1, i64::from(w) - 1)?);
    let src = wb.sheet(sheet)?;
    let mut out = wb.clone();
    let dst = out.sheet_mut(sheet)?;
    dst.take_cells(block);
    dst.spill_values.retain(|a, _| !block.contains(*a));
    dst.spill_ranges.retain(|c, _| !block.contains(*c));
    dst.comments.retain(|c, _| !block.contains(*c));
    dst.merges.retain(|m| !m.intersects(&block));
    if across {
        dst.cols.remove_range(block.start.col, block.width());
    } else {
        dst.rows.remove_range(block.start.row, block.height());
    }
    let mut next = if across { anchor.col } else { anchor.row };
    for a in &sorted {
        // This area's packed rows, and where its first packed row lands in the block.
        let vis: Vec<u32> = if across { common_visible.clone() } else { visible_in(a) };
        let area_row0 = if across { anchor.row } else { next };
        let dc = if across { i64::from(next) - i64::from(a.start.col) } else { 0 };
        let packed_row = |row: u32| -> Option<u32> { vis.binary_search(&row).ok().map(|idx| area_row0.saturating_add(idx as u32)) };
        let cells = src
            .cells
            .iter_range(*a)
            .map(|(c, _)| c)
            .chain(src.spill_ranges.values().filter(|r| r.intersects(a)).flat_map(|r| r.iter()).filter(|c| a.contains(*c)));
        for c in cells {
            let (Some(dst_row), Some(to_col)) = (packed_row(c.row), c.offset(0, dc)) else { continue };
            let to = CellRef::new(dst_row, to_col.col);
            let style = src.cell(c).map(|x| x.style).unwrap_or_default();
            dst.set_cell(to, Cell { value: src.value(c), formula: None, style });
            if let Some(runs) = src.rich_texts.get(&c) {
                dst.rich_texts.insert(to, runs.clone());
            }
            if let Some(picture) = src.cell_pictures.get(&c) {
                dst.cell_pictures.insert(to, picture.clone());
            }
        }
        for (c, comment) in src.comments.iter().filter(|(c, _)| a.contains(**c)) {
            if let (Some(dst_row), Some(to_col)) = (packed_row(c.row), c.offset(0, dc)) {
                let to = CellRef::new(dst_row, to_col.col);
                dst.comments.insert(to, comment.clone());
            }
        }
        for m in src.merges.iter().filter(|m| a.contains_range(m)) {
            // A merge packed over filter-hidden rows shrinks to its visible rows.
            let start_idx = vis.partition_point(|&r| r < m.start.row);
            let end_past = vis.partition_point(|&r| r <= m.end.row);
            if start_idx < vis.len()
                && end_past > start_idx
                && let (Some(cs), Some(ce)) = (m.start.offset(0, dc), m.end.offset(0, dc))
            {
                let s = CellRef::new(area_row0.saturating_add(start_idx as u32), cs.col);
                let e = CellRef::new(area_row0.saturating_add((end_past - 1) as u32), ce.col);
                dst.merges.push(RangeRef::new(s, e));
            }
        }
        // Column widths (side by side) or row heights and hidden rows (stacked) follow their cells.
        if across {
            for (c, info) in src.cols.range(a.start.col..=a.end.col) {
                dst.cols.insert(next.saturating_add(c.saturating_sub(a.start.col)), *info);
            }
        } else {
            for (r, info) in src.rows.range(a.start.row..=a.end.row) {
                if let Some(dst_row) = packed_row(r) {
                    dst.rows.insert(dst_row, *info);
                }
            }
        }
        next = next.saturating_add(if across { a.width() } else { vis.len() as u32 });
    }
    Some((out, block))
}

fn copy(s: &mut Session, p: &Json) -> Result<Json> {
    copy_impl(s, p, false)
}
fn cut(s: &mut Session, p: &Json) -> Result<Json> {
    copy_impl(s, p, true)
}
fn clear_clipboard(s: &mut Session, _: &Json) -> Result<Json> {
    s.clipboard = None;
    s.format_painter = None;
    ok()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum What {
    All,
    Formulas,
    Values,
    Formats,
    Comments,
    Validation,
    AllExceptBorders,
    ColumnWidths,
    FormulasAndNumberFormats,
    ValuesAndNumberFormats,
}

fn paste(s: &mut Session, p: &Json) -> Result<Json> {
    // External text (from the system clipboard) when it differs from ours.
    if let Some(text) = str_param(p, "text")
        && s.clipboard.as_ref().is_none_or(|c| c.text.trim_end_matches(['\r', '\n']) != text.trim_end_matches(['\r', '\n']))
    {
        return paste_text(s, p, text);
    }
    if s.clipboard.is_none() {
        return Err(EngineError::Other("Nothing to paste.".into()));
    }
    paste_special(s, &json!({"what": "all", "at": p.get("at").cloned().unwrap_or(Json::Null)}))
}

fn paste_text(s: &mut Session, p: &Json, text: &str) -> Result<Json> {
    let sheet = target_sheet(s, p)?;
    let at = cell_param_on(s, p, "at", sheet)?.unwrap_or(s.doc()?.selection.current().start);
    let rows: Vec<Vec<String>> = parse_tsv(text);
    let h = rows.len();
    let w = rows.iter().map(Vec::len).max().unwrap_or(0);
    let mut shapes = cella_formula::ShapeTable::default();
    // The HTML flavour, when the host passed it: the number behind each cell's shown text. Read
    // only as far as the text's own shape, so spans in the markup can't expand without bound.
    let html = str_param(p, "html").map(|html| crate::clip_html::table_cells(html, h, w)).unwrap_or_default();
    // The text rows land on successive destination rows no filter hides (a hand-hidden
    // row counts like a visible one): the i-th text row goes to the i-th visible row.
    let dest_rows = dest_visible_rows(s.doc()?.wb.sheet(sheet), at.row, u32::try_from(h).unwrap_or(u32::MAX));
    // The cells this text lands on, through the visible-row mapping: a slave cell of a merge
    // the block covers whole is cleared instead of written; a slave the block only partly
    // covers refuses the paste outright, before anything is written.
    let mut covered_slaves: std::collections::HashSet<(u32, u32)> = std::collections::HashSet::new();
    if let Some(sh) = s.doc()?.wb.sheet(sheet)
        && !sh.merges.is_empty()
    {
        let mut dest_set: std::collections::HashSet<(u32, u32)> = std::collections::HashSet::new();
        for (ri, row) in rows.iter().enumerate() {
            let Some(&drow) = dest_rows.get(ri) else { continue };
            for ci in 0..row.len() {
                if let Some(col_ref) = at.offset(0, ci as i64) {
                    dest_set.insert((drow, col_ref.col));
                }
            }
        }
        let end_row = dest_rows.last().copied().unwrap_or(at.row);
        let end_col = if w > 0 { at.offset_clamped(0, w as i64 - 1).col } else { at.col };
        let footprint = RangeRef::new(CellRef::new(at.row, at.col), CellRef::new(end_row, end_col));
        for m in &sh.merges {
            if !m.intersects(&footprint) {
                continue;
            }
            let slaves_in: Vec<CellRef> = m.iter().filter(|&c| c != m.start && dest_set.contains(&(c.row, c.col))).collect();
            if slaves_in.is_empty() {
                continue;
            }
            if !m.iter().all(|c| dest_set.contains(&(c.row, c.col))) {
                return Err(EngineError::Other("Cannot change part of a merged cell.".into()));
            }
            covered_slaves.extend(slaves_in.iter().map(|c| (c.row, c.col)));
        }
    }
    edit(s, |cx| {
        for (ri, row) in rows.iter().enumerate() {
            let Some(&dest_row) = dest_rows.get(ri) else { continue };
            for (ci, v) in row.iter().enumerate() {
                let Some(col_ref) = at.offset(0, ci as i64) else { continue };
                let c = CellRef::new(dest_row, col_ref.col);
                let mut cell = input_to_cell(v, sheet, c, &mut cx.wb, &mut shapes).unwrap_or_else(|_| Some(Cell::value(Value::text(v.as_str()))));
                if let Some(cl) = cell.as_mut() {
                    numeric_from_html(cl, v, html.get(ri).and_then(|r| r.get(ci)), &mut cx.wb);
                }
                if covered_slaves.contains(&(c.row, c.col)) {
                    cell = None;
                }
                let sh = cx.sheet_mut(sheet)?;
                match cell {
                    Some(cell) => sh.set_cell(c, cell),
                    None => {
                        sh.remove_cell(c);
                    }
                }
                cx.touch(sheet, c);
            }
        }
        if h > 0 && w > 0 {
            let end_row = dest_rows.last().copied().unwrap_or(at.row);
            let end = CellRef::new(end_row, at.offset_clamped(0, w as i64 - 1).col);
            *cx.sel = crate::Selection { active: at, anchor: at, ranges: vec![RangeRef::new(at, end)] };
        }
        Ok(())
    })?;
    Ok(json!({"rows": h, "cols": w}))
}

/// A pasted cell that came out as text ("Rp10,000.00" isn't en-US input) becomes the number the
/// source recorded for it in its HTML, with a format that shows the same text when one can be
/// inferred and the cell has none. The HTML cell must show the same text as the tab-separated
/// field, so HTML that belongs to another copy (or a table laid out differently) changes nothing.
fn numeric_from_html(cell: &mut Cell, field: &str, html: Option<&crate::clip_html::HtmlCell>, wb: &mut cella_model::Workbook) {
    let Some(hc) = html else { return };
    let Some(n) = hc.num else { return };
    if cell.formula.is_some() || !matches!(cell.value, Value::Text(_)) || wb.styles.get(cell.style).num_fmt.as_str() == "@" {
        return;
    }
    if crate::clip_html::normalized(&hc.text) != crate::clip_html::normalized(field) {
        return;
    }
    cell.value = Value::number(n);
    if wb.styles.get(cell.style).num_fmt.as_str() == "General"
        && let Some(code) = crate::clip_html::format_for(field, n)
    {
        cell.style = wb.styles.derive(cell.style, |s| s.num_fmt = cella_model::NumFmt::new(&code));
    }
}

/// Tab-separated text with Excel-style quoting.
pub(crate) fn parse_tsv(text: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut chars = text.chars().peekable();
    let mut quoted = false;
    let mut at_start = true;
    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    field.push('"');
                    chars.next();
                } else {
                    quoted = false;
                }
            } else {
                field.push(c);
            }
            continue;
        }
        match c {
            '"' if at_start => {
                quoted = true;
                at_start = false;
            }
            '\t' => {
                row.push(std::mem::take(&mut field));
                at_start = true;
            }
            '\r' => {}
            '\n' => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
                at_start = true;
            }
            _ => {
                field.push(c);
                at_start = false;
            }
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

/// The parts of `outer` that `inner` does not cover, as rectangles (at most four).
///
/// A move's overwrite check asks whether the destination holds anything the source does not, and
/// the two overlap almost entirely: walking the whole destination to answer that was 1.3 s on a
/// thousand-column sheet, where the strips that actually differ are a few rows deep.
fn rect_difference(outer: RangeRef, inner: RangeRef) -> Vec<RangeRef> {
    let (r0, r1) = (outer.start.row, outer.end.row);
    let (c0, c1) = (outer.start.col, outer.end.col);
    let ir0 = inner.start.row.max(r0);
    let ir1 = inner.end.row.min(r1);
    let ic0 = inner.start.col.max(c0);
    let ic1 = inner.end.col.min(c1);
    if ir0 > ir1 || ic0 > ic1 {
        return vec![outer];
    }
    let mut out = Vec::new();
    if r0 < ir0 {
        out.push(RangeRef::new(CellRef::new(r0, c0), CellRef::new(ir0 - 1, c1)));
    }
    if ir1 < r1 {
        out.push(RangeRef::new(CellRef::new(ir1 + 1, c0), CellRef::new(r1, c1)));
    }
    if c0 < ic0 {
        out.push(RangeRef::new(CellRef::new(ir0, c0), CellRef::new(ir1, ic0 - 1)));
    }
    if ic1 < c1 {
        out.push(RangeRef::new(CellRef::new(ir0, ic1 + 1), CellRef::new(ir1, c1)));
    }
    out
}

/// Dragging the selection's border: a cut and paste, with the references that pointed at the
/// moved cells following them. It asks before replacing data — a programmatic caller that means
/// to replace says so with `overwrite: true`.
fn range_move(s: &mut Session, p: &Json) -> Result<Json> {
    let sheet = target_sheet(s, p)?;
    let to = cell_param_on(s, p, "to", sheet)?.ok_or_else(|| bad("range.move", "missing `to`: the cell the range is dropped on"))?;
    let kept = s.clipboard.take();
    let probe = std::env::var_os("CELLA_PROFILE").is_some();
    let started = probe.then(std::time::Instant::now);
    let moved = copy_impl_with(s, p, true, false).and_then(|_| {
        let now = |at: Option<std::time::Instant>| at.map(|t| t.elapsed().as_secs_f64());
        let t_copy = now(started).unwrap_or_default();
        let src = s.clipboard.as_ref().map(|c| c.range).unwrap_or_default();
        // A filtered source moves packed, so the footprint is as tall as its packed rows;
        // at a filtered destination it stretches over the rows the paste skips, and the
        // overwrite check covers that whole mapped footprint.
        let packed_h =
            s.clipboard.as_ref().map_or(src.height(), |c| if c.packed_rows.is_empty() { src.height() } else { c.packed_rows.len() as u32 });
        let dest = to.offset(0, i64::from(src.width()) - 1).and_then(|end_col| {
            let rows = dest_visible_rows(s.doc().ok()?.wb.sheet(sheet), to.row, packed_h);
            match (rows.first(), rows.last()) {
                (Some(f), Some(l)) => Some(RangeRef::new(CellRef::new(*f, to.col), CellRef::new(*l, end_col.col))),
                _ => None,
            }
        });
        if bool_param(p, "overwrite") != Some(true)
            && let Some(dest) = dest
            && let Some(sh) = s.doc()?.wb.sheet(sheet)
            && (rect_difference(dest, src).iter().any(|r| sh.cells.iter_range(*r).any(|(_, cell)| !cell.value.is_empty() || cell.formula.is_some()))
                || sh.spill_ranges.values().flat_map(|r| r.iter()).any(|c| dest.contains(c) && !src.contains(c)))
        {
            return Err(EngineError::Other("There's already data here. Pass `overwrite: true` to replace it.".into()));
        }
        let t_check = now(started).unwrap_or_default();
        // On the range's sheet, which `paste` would leave to the active one. The selection
        // belongs to the active sheet: it follows the moved cells only when they are on it.
        let selection = s.doc()?.selection.clone();
        let pasted = paste_special(s, &json!({"what": "all", "at": to.a1(), "sheet": sheet}))?;
        if let Some(now) = now(started) {
            eprintln!("move: copy {:.0} ms, check {:.0} ms, paste {:.0} ms", t_copy * 1000.0, (t_check - t_copy) * 1000.0, (now - t_check) * 1000.0);
        }
        if sheet != s.doc()?.wb.active_sheet {
            s.doc_mut()?.selection = selection;
        }
        Ok(pasted)
    });
    if moved.is_err() {
        s.clipboard = kept;
    }
    moved
}

fn paste_special(s: &mut Session, p: &Json) -> Result<Json> {
    let probe = std::env::var_os("CELLA_PROFILE").is_some();
    let Some(clip) = s.clipboard.clone() else { return Err(EngineError::Other("Nothing to paste.".into())) };
    let what = match str_param(p, "what").unwrap_or("all") {
        "all" => What::All,
        "formulas" => What::Formulas,
        "values" => What::Values,
        "formats" => What::Formats,
        "comments" | "notes" => What::Comments,
        "validation" => What::Validation,
        "allExceptBorders" => What::AllExceptBorders,
        "columnWidths" => What::ColumnWidths,
        "formulasAndNumberFormats" => What::FormulasAndNumberFormats,
        "valuesAndNumberFormats" => What::ValuesAndNumberFormats,
        other => return Err(bad("edit.pasteSpecial", format!("unknown `what`: {other}"))),
    };
    let op = str_param(p, "operation").unwrap_or("none").to_string();
    let skip_blanks = bool_param(p, "skipBlanks").unwrap_or(false);
    let transpose = bool_param(p, "transpose").unwrap_or(false);
    let link = bool_param(p, "link").unwrap_or(false);
    // The shapes this paste interns, for the cells a source shape cannot serve (a move to another
    // sheet qualifies its references, and a reference can clamp at the destination).
    let mut shapes = cella_formula::ShapeTable::default();
    if link && !clip.areas.is_empty() {
        return Err(EngineError::Other("This action won't work on multiple selections.".into()));
    }
    let dest_sheet = target_sheet(s, p)?;
    let sel = s.doc()?.selection.current();
    let at = cell_param_on(s, p, "at", dest_sheet)?.unwrap_or(sel.start);
    let src = clip.range;
    // The source rows this paste reads, packed: only the rows no filter hid at copy time
    // (a hand-hidden row was packed like a visible one). `src_h` replaces the range
    // height everywhere below — tiling, offsets, the read loop.
    let src_rows = clipboard_src_rows(&clip);
    let src_h = src_rows.len() as u32;
    let (h, w) = if transpose { (src.width(), src_h) } else { (src_h, src.width()) };
    if h == 0 || w == 0 {
        return Err(EngineError::Other("The copied area is empty.".into()));
    }
    // Tile the copy over a larger destination that is a multiple of its size.
    // At a filtered destination the multiple is counted in visible rows: the selection's
    // visible height (hand-hidden rows count) tile by tile.
    let tile_basic = !sel.is_single()
        && cell_param_on(s, p, "at", dest_sheet)?.is_none()
        && !sel.is_full_cols()
        && !sel.is_full_rows()
        && sel.count() <= 4_000_000
        && sel.width() % w == 0;
    let visible_sel_h: u64 = if tile_basic {
        match s.doc()?.wb.sheet(dest_sheet) {
            Some(sh) => visible_ranges(sh, &[sel]).iter().map(|r| u64::from(r.height())).sum(),
            None => u64::from(sel.height()),
        }
    } else {
        0
    };
    let tile = tile_basic && visible_sel_h > 0 && visible_sel_h.is_multiple_of(u64::from(h));
    let (tiles_r, tiles_c) = if tile { ((visible_sel_h / u64::from(h)) as u32, sel.width() / w) } else { (1, 1) };
    let same_doc = s.doc()?.uid == clip.doc_uid;
    let cut_move = clip.cut && same_doc && what == What::All;
    let src_wb = clip.wb.clone();
    let Some(src_sheet) = src_wb.sheet(clip.sheet) else { return Err(EngineError::Other("The copied sheet no longer exists.".into())) };
    let src_sheet_name = src_sheet.name.clone();
    // A sheet with no spill has no cell whose displayed value could differ from the value the cell
    // stores, so a paste need not read the same band twice for every cell.
    let src_has_spills = !src_sheet.spill_ranges.is_empty();
    // Destination rows, in order: every pasted row lands on the next row no filter hides,
    // across tiles as one sequence, so a filtered destination row is never written and
    // never consumes a source row. Hand-hidden destination rows are written like visible
    // ones.
    let total_dest_rows = tiles_r.saturating_mul(h);
    let dest_rows = dest_visible_rows(s.doc()?.wb.sheet(dest_sheet), at.row, total_dest_rows);
    let dest_has_gaps = dest_rows.iter().enumerate().any(|(i, row)| u64::from(*row) != u64::from(at.row) + i as u64);
    let source_packed = src_h != src.height();
    // References to a moved block are rewritten by rectangle below. That rewrite cannot
    // express a block scattered over filter-hidden destination rows (or transposed out of
    // packed rows), so when the workbook holds formulas (or names) that rewrite would
    // have to touch, refuse out loud instead of pointing them at the wrong cells.
    let rewrite_risk = s.doc()?.wb.sheets.iter().any(|sh| sh.cells.has_formulas()) || !s.doc()?.wb.names.is_empty();
    if cut_move && rewrite_risk && dest_has_gaps {
        return Err(EngineError::Other(
            "This cut would land on rows hidden by a filter, and the workbook's formulas would follow it to the wrong place; nothing was moved."
                .into(),
        ));
    }
    if cut_move && rewrite_risk && transpose && (source_packed || dest_has_gaps) {
        return Err(EngineError::Other(
            "This cut would be pasted transposed over rows hidden by a filter, and the workbook's formulas would follow it to the wrong place; nothing was moved."
                .into(),
        ));
    }
    if cut_move && dest_rows.len() < total_dest_rows as usize {
        return Err(EngineError::Other("The cut area doesn't fit at this position; nothing was moved.".into()));
    }
    // The reference rewrite below moves one visible band at a time; a destination
    // overlapping the source would let a later band's rewrite re-read cells an earlier
    // band already rewrote. Refuse that overlap out loud when formulas are at stake.
    if cut_move
        && rewrite_risk
        && source_packed
        && !transpose
        && let (Some(first), Some(last)) = (dest_rows.first(), dest_rows.last())
    {
        let end_col = at.col.saturating_add(tiles_c.saturating_mul(w).saturating_sub(1));
        let footprint = RangeRef::new(CellRef::new(*first, at.col), CellRef::new(*last, end_col));
        if footprint.intersects(&src) {
            return Err(EngineError::Other(
                "This cut overlaps its source over rows hidden by a filter, and the workbook's formulas would follow it to the wrong place; nothing was moved."
                    .into(),
            ));
        }
    }
    // A cut reads the live source, so the rows it will take must still be the packed rows
    // the clipboard was built from; if the filter (or the sheet) moved in between, taking
    // the live bands against the snapshot's rows would drop cells silently — refuse.
    if cut_move && let Some(sh) = s.doc()?.wb.sheet(clip.sheet) {
        let live_rows: Vec<u32> = visible_ranges(sh, &[src]).iter().flat_map(|r| r.start.row..=r.end.row).collect();
        if live_rows != src_rows {
            return Err(EngineError::Other("The rows this cut would take have changed since the cut was made; nothing was moved.".into()));
        }
    }
    // A merge wholly inside a cut range but crossing a filter-hidden row cannot be taken
    // with the visible rows alone; refuse rather than strip it from the rows left behind.
    if cut_move
        && !transpose
        && let Some(sh) = s.doc()?.wb.sheet(clip.sheet)
    {
        let vis = visible_ranges(sh, &[src]);
        if sh.merges.iter().any(|m| src.contains_range(m) && !vis.iter().any(|r| r.contains_range(m))) {
            return Err(EngineError::Other("A merged area in this cut crosses rows hidden by a filter; nothing was moved.".into()));
        }
    }
    if cut_move && at.offset((tiles_r * h).saturating_sub(1) as i64, (tiles_c * w).saturating_sub(1) as i64).is_none() {
        // Check the whole footprint before the source is emptied, so a move that overflows the grid loses nothing.
        return Err(EngineError::Other("The cut area doesn't fit at this position; nothing was moved.".into()));
    }
    // The mapped destination block, slave cells included: a paste that writes cell contents
    // refuses whole when the block touches a merge's non-anchor cell without covering the
    // merge whole; a block covering a merge whole writes its anchor and clears the slaves,
    // which keeps the non-anchor-empty invariant. Checked here, on the mapped destination
    // rows, before the edit takes anything (a cut's source included).
    let writes_cells = !matches!(what, What::Comments | What::Validation | What::ColumnWidths);
    let mut covered_slaves: std::collections::HashSet<(u32, u32)> = std::collections::HashSet::new();
    if writes_cells
        && let Some(sh) = s.doc()?.wb.sheet(dest_sheet)
        && !sh.merges.is_empty()
    {
        let end_col = at.offset_clamped(0, i64::from(tiles_c.saturating_mul(w)) - 1).col;
        let end_row = dest_rows.last().copied().unwrap_or(at.row);
        let footprint = RangeRef::new(CellRef::new(at.row, at.col), CellRef::new(end_row, end_col));
        let mut dest_set: std::collections::HashSet<(u32, u32)> = std::collections::HashSet::new();
        for pos in 0..total_dest_rows {
            let Some(&drow) = dest_rows.get(pos as usize) else { continue };
            for dc in 0..tiles_c.saturating_mul(w) {
                if let Some(col_ref) = at.offset(0, i64::from(dc)) {
                    dest_set.insert((drow, col_ref.col));
                }
            }
        }
        for m in &sh.merges {
            if !m.intersects(&footprint) {
                continue;
            }
            let slaves_in: Vec<CellRef> = m.iter().filter(|&c| c != m.start && dest_set.contains(&(c.row, c.col))).collect();
            if slaves_in.is_empty() {
                continue;
            }
            if !m.iter().all(|c| dest_set.contains(&(c.row, c.col))) {
                return Err(EngineError::Other("Cannot change part of a merged cell.".into()));
            }
            covered_slaves.extend(slaves_in.iter().map(|c| (c.row, c.col)));
        }
    }
    // A style-writing paste (all, formats, the number-format variants) onto a never-stored
    // locked blank slips past the commit guard (it only sees cells stored before the edit)
    // whenever the pasted content matches what is there — a blank onto a blank: refuse whole
    // here, on the mapped destination cells, when the style the loop below would land
    // changes a locked cell's style with the tick off. Modes that keep the destination's
    // style (values, formulas, link) never change a style and are not pre-checked.
    if !link && matches!(what, What::All | What::AllExceptBorders | What::Formats | What::FormulasAndNumberFormats | What::ValuesAndNumberFormats) {
        let d = s.doc()?;
        if let Some(sh) = d.wb.sheet(dest_sheet)
            && sh.is_protected()
        {
            for tr in 0..tiles_r {
                for tc in 0..tiles_c {
                    for r in 0..src_h {
                        for ci in 0..src.width() {
                            let (dr, dc) = if transpose { (ci, r) } else { (r, ci) };
                            let pos_row = tr.saturating_mul(h).saturating_add(dr);
                            let Some(&dest_row) = dest_rows.get(pos_row as usize) else { continue };
                            let Some(col_ref) = at.offset(0, i64::from(tc.saturating_mul(w).saturating_add(dc))) else { continue };
                            let dest = CellRef::new(dest_row, col_ref.col);
                            let src_row = src_rows.get(r as usize).copied().unwrap_or(src.start.row.saturating_add(r));
                            let sc = CellRef::new(src_row, src.start.col + ci);
                            let src_style = src_wb.styles.get(src_sheet.style_id(sc));
                            let dest_style = d.wb.styles.get(sh.style_id(dest));
                            // The style the loop below would land, per mode: the source style
                            // for all/formats; it with the destination cell's borders kept for
                            // allExceptBorders; the destination cell's own style (as the loop
                            // reads it: stored cell or default, never the band) with only the
                            // number format taken for the *NumberFormats modes.
                            let changes = match what {
                                What::All | What::Formats => src_style != dest_style,
                                What::AllExceptBorders => {
                                    let loop_old = d.wb.styles.get(sh.cell(dest).map_or(StyleId::default(), |c| c.style));
                                    let mut kept = src_style.clone();
                                    kept.borders = loop_old.borders;
                                    kept != *dest_style
                                }
                                What::FormulasAndNumberFormats | What::ValuesAndNumberFormats => {
                                    let mut landed = d.wb.styles.get(sh.cell(dest).map_or(StyleId::default(), |c| c.style)).clone();
                                    landed.num_fmt = src_style.num_fmt.clone();
                                    landed != *dest_style
                                }
                                _ => false,
                            };
                            if let Some(m) = locked_style_refusal(sh, &d.wb, &d.unlocked_ranges, dest, changes) {
                                return Err(EngineError::Other(m));
                            }
                        }
                    }
                }
            }
        }
    }
    edit(s, |cx| {
        // A cut takes cells out of a sheet and puts them somewhere else: a band over either place
        // would be left behind, so both are expanded first (gaps §32, slice 4).
        cx.materialise_bands(dest_sheet);
        cx.materialise_bands(clip.sheet);
        // Styles from another workbook must be re-interned.
        let mut style_map = std::collections::HashMap::new();
        let mut map_style = |id: StyleId, wb: &mut cella_model::Workbook| -> StyleId {
            if same_doc {
                return id;
            }
            *style_map.entry(id).or_insert_with(|| wb.styles.intern(src_wb.styles.get(id).clone()))
        };
        // The cells a move took out of the source, in row-major order — the order the paste reads
        // them in, so a cursor walks both lists together. A `BTreeMap` keyed by address cost 8M
        // insertions to build and 8M lookups to read on a thousand-column sheet.
        let mut moved_cells: Vec<(CellRef, Cell)> = Vec::new();
        let mut moved_pictures = std::collections::BTreeMap::new();
        let mut moved_rich = std::collections::BTreeMap::new();
        let mut moved_ext = std::collections::BTreeMap::new();
        if cut_move {
            // Remove the source first (contents and formats), and fix references to it.
            // Only the packed rows are taken: the visible bands of the range. A row a
            // filter hides keeps its cells, notes and links where they are.
            let vis_ranges: Vec<RangeRef> = cx.wb.sheet(clip.sheet).map_or_else(|| vec![src], |sh| visible_ranges(sh, &[src]));
            let in_vis = |c: CellRef| vis_ranges.iter().any(|r| r.contains(c));
            let source = cx.sheet_mut(clip.sheet)?;
            moved_pictures = source.cell_pictures.iter().filter(|(c, _)| in_vis(**c)).map(|(c, p)| (*c, p.clone())).collect();
            // Captured before `take_cells` drops the source entries: a move carries the
            // segments it took, from the same live sheet the cells themselves come from.
            moved_rich = source.rich_texts.iter().filter(|(c, _)| in_vis(**c)).map(|(c, r)| (*c, r.clone())).collect();
            moved_ext = source.external_caches.iter().filter(|(c, _)| in_vis(**c)).map(|(c, v)| (*c, v.clone())).collect();
            let cut_started = probe.then(std::time::Instant::now);
            let mut taken: Vec<(CellRef, Cell)> = Vec::new();
            for band in &vis_ranges {
                taken.extend(source.take_cells(*band));
            }
            if let Some(started) = cut_started {
                let ms = started.elapsed().as_secs_f64() * 1000.0;
                eprintln!("cut: take {ms:.0} ms, {} cells", taken.len());
            }
            // Notes, hyperlinks and merged areas sit beside the cells, and a cut takes them
            // with the block: the destination is written from the clipboard snapshot taken
            // before the cut, so removing them here loses nothing and leaves the old place
            // clean instead of leaving one merged block and one note behind.
            source.comments.retain(|c, _| !in_vis(*c));
            source.hyperlinks.retain(|c, _| !in_vis(*c));
            source.merges.retain(|m| !vis_ranges.iter().any(|r| r.contains_range(m)));
            for (c, _) in &taken {
                cx.touch(clip.sheet, *c);
            }
            moved_cells = taken;
        }
        let mut profile = WriteProfile::start("paste");
        // What a pasted cell can carry beside its value, asked once for the whole paste: a sheet
        // with no comment, hyperlink or validation rule on either side has nothing to look up and
        // nothing to clear, and asking once per cell was eight million answers to a question that
        // cannot change its shape mid-paste.
        let carry_notes = !src_sheet.comments.is_empty();
        let carry_links = !src_sheet.hyperlinks.is_empty();
        let carry_rules = !src_sheet.validations.is_empty() || cx.wb.sheet(dest_sheet).is_some_and(|sh| !sh.validations.is_empty());
        let takes_pictures = !moved_pictures.is_empty() || !src_sheet.cell_pictures.is_empty();
        // Runs exist on one side or the other: only then does a cell need its target runs
        // decided. A paste with no runs anywhere asks nothing per cell.
        let rich_aware =
            !src_sheet.rich_texts.is_empty() || !moved_rich.is_empty() || cx.wb.sheet(dest_sheet).is_some_and(|sh| !sh.rich_texts.is_empty());
        // `all` with no operation writes every field of a cell from the source, so the destination's
        // own cell is never read. Decided once, not once per cell.
        let fresh_paste = what == What::All && op == "none" && !link;
        // A paste without a transpose writes each destination row left to right, so the row can go
        // to the store in one call: a row the cut emptied is then built in one pass, where a cell at
        // a time inserts into the middle of the band's stripes and shifts the rows after it.
        let batch = !transpose;
        let single_tile = tiles_r == 1 && tiles_c == 1;
        let mut buf: Vec<(u32, Cell)> = Vec::with_capacity(src.width() as usize);
        let mut pics: Vec<(u32, std::sync::Arc<cella_model::CellPicture>)> = Vec::new();
        for tr in 0..tiles_r {
            for tc in 0..tiles_c {
                // The paste reads the source row by row, so the cursor starts over for each tile.
                let mut cursor = 0usize;
                for r in 0..src_h {
                    if let Some(prof) = profile.as_mut() {
                        prof.row_started();
                    }
                    // A sheet with no pictures anywhere — the ordinary sheet — has nothing to read
                    // for a cell's old picture, and asking its map eight million times is a tenth of
                    // the build. Checked once a row: the row's own writes only land at the flush.
                    let dest_pictures = cx.wb.sheet(dest_sheet).is_some_and(|sh| !sh.cell_pictures.is_empty());
                    for c in 0..src.width() {
                        let src_row = src_rows.get(r as usize).copied().unwrap_or(src.start.row.saturating_add(r));
                        let sc = CellRef::new(src_row, src.start.col + c);
                        let (dr, dc) = if transpose { (c, r) } else { (r, c) };
                        // The destination row is the next visible one in the mapped
                        // sequence (across tiles); the column stays physical.
                        let pos_row = tr.saturating_mul(h).saturating_add(dr);
                        let (Some(&dest_row), Some(col_ref)) =
                            (dest_rows.get(pos_row as usize), at.offset(0, i64::from(tc.saturating_mul(w).saturating_add(dc))))
                        else {
                            continue;
                        };
                        let dest = CellRef::new(dest_row, col_ref.col);
                        let src_cell = if cut_move {
                            while moved_cells.get(cursor).is_some_and(|(at, _)| *at < sc) {
                                cursor += 1;
                            }
                            // A single-tile paste reads each moved cell exactly once, so it can take
                            // it: a clone per cell is an `Arc` increment per text, and the block is
                            // eight million cells.
                            match moved_cells.get_mut(cursor) {
                                Some((at, cell)) if *at == sc => Some(if single_tile { std::mem::take(cell) } else { cell.clone() }),
                                _ => None,
                            }
                        } else {
                            src_sheet.cell(sc)
                        };
                        // The value a paste takes is the displayed one: with no spill on the source
                        // sheet that is the stored cell's own value, so the second read of the same
                        // band — one per pasted cell — is skipped. Only a values paste and
                        // `skipBlanks` read it: `all` writes the cell's own value below.
                        let needs_val = skip_blanks || matches!(what, What::Values | What::ValuesAndNumberFormats);
                        let src_val = if needs_val {
                            if src_has_spills { src_sheet.value(sc) } else { src_cell.as_ref().map_or(Value::Empty, |cell| cell.value.clone()) }
                        } else {
                            Value::Empty
                        };
                        let src_picture = if takes_pictures {
                            if cut_move { moved_pictures.get(&sc) } else { src_sheet.cell_pictures.get(&sc) }.cloned()
                        } else {
                            None
                        };
                        if skip_blanks && src_picture.is_none() && src_val.is_empty() && src_cell.as_ref().is_none_or(|x| x.formula.is_none()) {
                            continue;
                        }
                        // The destination's own cell has to be read only when the paste keeps part
                        // of it: `all` with no operation writes every field from the source, and
                        // asking the store for eight million cells to throw them away is a third of
                        // the dispatch on a wide block.
                        let old =
                            if fresh_paste { Cell::default() } else { cx.wb.sheet(dest_sheet).and_then(|sh| sh.cell(dest)).unwrap_or_default() };
                        let old_picture =
                            if dest_pictures { cx.wb.sheet(dest_sheet).and_then(|sh| sh.cell_pictures.get(&dest)).cloned() } else { None };
                        let mut new_picture = old_picture.clone();
                        let mut new = old.clone();
                        let mut shift = |cell: &Cell| -> Option<std::sync::Arc<Formula>> {
                            let f = cell.formula.as_ref()?;
                            if cut_move {
                                // A move rewrites its references below, workbook-wide; here the cell
                                // only takes the tree it reads, qualified when it leaves its sheet.
                                let e = f.expr_at(sc)?;
                                // A moved formula still reads cells on its original sheet. Qualify
                                // those references before the workbook-wide move adjustment below.
                                let e = if dest_sheet != clip.sheet {
                                    e.map(&mut |x| match x {
                                        cella_formula::Expr::Ref(mut r) if r.sheet == cella_formula::SheetSel::Current => {
                                            r.sheet = cella_formula::SheetSel::Named(src_sheet_name.clone());
                                            cella_formula::Expr::Ref(r)
                                        }
                                        other => other,
                                    })
                                } else {
                                    e
                                };
                                let rewrite = cella_xlsx::needs_file_rewrite(&e);
                                let mut moved = Formula::from_expr_at(e, dest, &mut shapes, rewrite);
                                // The array range moves with its formula.
                                let (dr, dc) = (dest.row as i64 - sc.row as i64, dest.col as i64 - sc.col as i64);
                                moved.array =
                                    f.array.as_deref().and_then(|a| Some(Box::new(RangeRef::new(a.start.offset(dr, dc)?, a.end.offset(dr, dc)?))));
                                moved.dynamic = f.dynamic;
                                return Some(std::sync::Arc::new(moved));
                            }
                            // A copy shares the source's shape when it fits the destination: one
                            // `Arc` and one print a cell, no tree built.
                            let mut moved = f.copied_to(sc, dest)?;
                            moved.dynamic = f.dynamic;
                            Some(std::sync::Arc::new(moved))
                        };
                        if link {
                            let sheet_prefix = if dest_sheet == clip.sheet && same_doc {
                                String::new()
                            } else {
                                format!("{}!", cella_formula::quote_sheet(&src_sheet_name))
                            };
                            // A plain sheet-qualified reference: no function, so no file spelling.
                            let link_text = format!("={sheet_prefix}{}", sc.a1());
                            new.formula = Some(std::sync::Arc::new(Formula::new_at(&link_text, dest, &mut shapes, false)));
                            new.value = Value::Empty;
                            new_picture = None;
                        } else {
                            let sc_cell = src_cell.unwrap_or_default();
                            match what {
                                What::All | What::AllExceptBorders => {
                                    new_picture = src_picture.clone();
                                    new.formula = shift(&sc_cell);
                                    let style = sc_cell.style;
                                    let st = map_style(style, &mut cx.wb);
                                    new.style = if what == What::AllExceptBorders {
                                        let borders = cx.wb.styles.get(old.style).borders;
                                        cx.wb.styles.derive(st, |s| s.borders = borders)
                                    } else {
                                        st
                                    };
                                    // The value is moved, not cloned: the source cell is not read
                                    // again.
                                    new.value = if new.formula.is_some() { Value::Empty } else { sc_cell.value };
                                }
                                What::Formulas | What::FormulasAndNumberFormats => {
                                    new_picture = src_picture.clone();
                                    new.formula = shift(&sc_cell);
                                    new.value = if new.formula.is_some() { Value::Empty } else { sc_cell.value.clone() };
                                    if what == What::FormulasAndNumberFormats {
                                        let nf = src_wb.styles.get(sc_cell.style).num_fmt.clone();
                                        new.style = cx.wb.styles.derive(old.style, |s| s.num_fmt = nf);
                                    }
                                }
                                What::Values | What::ValuesAndNumberFormats => {
                                    new_picture = src_picture.clone();
                                    new.formula = None;
                                    new.value = src_val.clone();
                                    if what == What::ValuesAndNumberFormats {
                                        let nf = src_wb.styles.get(sc_cell.style).num_fmt.clone();
                                        new.style = cx.wb.styles.derive(old.style, |s| s.num_fmt = nf);
                                    }
                                }
                                What::Formats => new.style = map_style(sc_cell.style, &mut cx.wb),
                                What::Comments | What::Validation | What::ColumnWidths => {}
                            }
                            // Operations combine numbers with what is already there.
                            if op != "none"
                                && matches!(what, What::All | What::Values | What::ValuesAndNumberFormats | What::Formulas)
                                && new.formula.is_none()
                            {
                                if old_picture.is_some() || new_picture.is_some() {
                                    new_picture = None;
                                    new.value = Value::Error(cella_core::CellError::Value);
                                }
                                let a = old.value.clone();
                                let b = new.value.clone();
                                // Numbers stored as text take part (multiplying by 1 turns them into
                                // numbers); other text and errors stay as they are.
                                if let (Ok(x), Ok(y)) = (a.to_number(), b.to_number())
                                    && (a.is_number() || a.is_empty() || a.is_text())
                                    && (b.is_number() || b.is_empty())
                                {
                                    new.value = match op.as_str() {
                                        "add" => Value::number(x + y),
                                        "subtract" => Value::number(x - y),
                                        "multiply" => Value::number(x * y),
                                        "divide" => {
                                            if y == 0.0 {
                                                Value::Error(cella_core::CellError::Div0)
                                            } else {
                                                Value::number(x / y)
                                            }
                                        }
                                        _ => b.clone(),
                                    };
                                } else if (a.is_text() || a.is_error()) && (b.is_number() || b.is_empty()) {
                                    new.value = a;
                                }
                                // A formula already there is kept and combined with the pasted number.
                                if let Some(f) = &old.formula
                                    && let Ok(y) = b.to_number()
                                    && (b.is_number() || b.is_empty())
                                    && let Some(sym) = match op.as_str() {
                                        "add" => Some('+'),
                                        "subtract" => Some('-'),
                                        "multiply" => Some('*'),
                                        "divide" => Some('/'),
                                        _ => None,
                                    }
                                {
                                    let text = format!("=({}){sym}{}", f.text_at(dest).unwrap_or_default(), cella_core::number_to_text(y));
                                    new.formula = Some(std::sync::Arc::new(Formula::new(&text)));
                                    new.value = Value::Empty;
                                }
                            }
                        }
                        // A slave of a merge this block covers whole takes no pasted value: the
                        // anchor carries it and the slave is cleared (a formats paste still
                        // styles it, its value untouched by construction).
                        let dest_is_covered_slave = covered_slaves.contains(&(dest.row, dest.col));
                        if dest_is_covered_slave && what != What::Formats {
                            new.value = Value::Empty;
                            new.formula = None;
                            new_picture = None;
                        }
                        // The runs this cell ends with, decided from `new` before it is written
                        // (the batched write would leave the row's old entries in place, and the
                        // direct one removes them): Formats and the cell-untouched modes keep the
                        // target's segments; a linked or formula result carries none; a Values
                        // paste takes the text without segments; All and its kin carry the source
                        // snapshot's segments while they still spell the pasted text. An operation
                        // that left the target's value untouched keeps its segments.
                        let rich_desired: Option<Option<std::sync::Arc<[cella_model::RichRun]>>> = if rich_aware {
                            let old_rich = cx.wb.sheet(dest_sheet).and_then(|sh| sh.rich_texts.get(&dest)).cloned();
                            let src_rich = if cut_move { moved_rich.get(&sc).cloned() } else { src_sheet.rich_texts.get(&sc).cloned() };
                            let preserve = !link && matches!(what, What::Formats | What::Comments | What::Validation | What::ColumnWidths);
                            let desired = if preserve {
                                old_rich
                            } else if link || new.formula.is_some() {
                                None
                            } else if op != "none" && new.value == old.value && new.formula.is_none() && old.formula.is_none() {
                                old_rich
                            } else if matches!(what, What::Values | What::ValuesAndNumberFormats) {
                                None
                            } else {
                                match (&src_rich, &new.value) {
                                    (Some(runs), Value::Text(t)) if cella_model::rich_runs_spell(runs, t) => Some(runs.clone()),
                                    _ => None,
                                }
                            };
                            Some(desired)
                        } else {
                            None
                        };
                        // The copied cell's validation rule replaces whatever rule the destination had.
                        if carry_rules && !dest_is_covered_slave && !link && matches!(what, What::All | What::AllExceptBorders | What::Validation) {
                            let rule = src_sheet.validations.iter().find(|dv| dv.ranges.iter().any(|r| r.contains(sc))).cloned();
                            let sh = cx.sheet_mut(dest_sheet)?;
                            super::data::remove_validation_cells(&mut sh.validations, &[RangeRef::new(dest, dest)]);
                            if let Some(mut dv) = rule {
                                // Relative references move with the rule, as pasted formulas do.
                                let first = dv.ranges.first().map_or(sc, |r| r.start);
                                dv.f1 = super::data::move_rule_formula(&dv.f1, first, dest);
                                dv.f2 = dv.f2.map(|f| super::data::move_rule_formula(&f, first, dest));
                                dv.ranges = vec![RangeRef::new(dest, dest)];
                                sh.validations.push(dv);
                            }
                        }
                        // A cut carries a pure external cell's saved result with it; a copy
                        // does not (the destination never had a result of its own in the file).
                        let carried_ext = if cut_move && new.formula.is_some() { moved_ext.get(&sc).cloned() } else { None };
                        if let Some(prof) = profile.as_mut() {
                            prof.built();
                        }
                        match what {
                            What::Comments => {
                                if let Some(cm) = src_sheet.comments.get(&sc).cloned() {
                                    cx.sheet_mut(dest_sheet)?.comments.insert(dest, cm);
                                }
                            }
                            What::ColumnWidths => {
                                if let Some(info) = src_sheet.cols.get(&sc.col).copied() {
                                    cx.sheet_mut(dest_sheet)?.cols.insert(dest.col, info);
                                }
                            }
                            What::All => {
                                if carry_notes && let Some(cm) = src_sheet.comments.get(&sc).cloned() {
                                    cx.sheet_mut(dest_sheet)?.comments.insert(dest, cm);
                                }
                                if carry_links && let Some(h) = src_sheet.hyperlinks.get(&sc).cloned() {
                                    cx.sheet_mut(dest_sheet)?.hyperlinks.insert(dest, h);
                                }
                                write_cell(&mut cx.wb, dest_sheet, dest, new, new_picture.take(), batch, &mut buf, &mut pics)?;
                            }
                            _ => write_cell(&mut cx.wb, dest_sheet, dest, new, new_picture.take(), batch, &mut buf, &mut pics)?,
                        }
                        if let Some(desired) = &rich_desired {
                            let sh = cx.sheet_mut(dest_sheet)?;
                            match desired {
                                Some(runs) => {
                                    sh.rich_texts.insert(dest, runs.clone());
                                }
                                None => {
                                    sh.rich_texts.remove(&dest);
                                }
                            }
                        }
                        if cut_move {
                            let sh = cx.sheet_mut(dest_sheet)?;
                            match &carried_ext {
                                Some(ec) => {
                                    sh.external_caches.insert(dest, ec.clone());
                                }
                                None => {
                                    sh.external_caches.remove(&dest);
                                }
                            }
                        }
                        if let Some(picture) = new_picture {
                            cx.sheet_mut(dest_sheet)?.cell_pictures.insert(dest, picture);
                        }
                        cx.touch(dest_sheet, dest);
                        if let Some(prof) = profile.as_mut() {
                            prof.written();
                        }
                    }
                    // One store call for the destination row: a row the cut emptied is built in one
                    // pass, where a cell at a time inserts into the middle of the band's stripes and
                    // shifts the rows after it.
                    if batch && !buf.is_empty() {
                        let row = dest_rows.get(tr.saturating_mul(h).saturating_add(r) as usize).copied().unwrap_or(at.row);
                        let sh = cx.sheet_mut(dest_sheet)?;
                        if !sh.cell_pictures.is_empty() {
                            for (col, _) in &buf {
                                sh.cell_pictures.remove(&CellRef::new(row, *col));
                            }
                        }
                        for (col, picture) in pics.drain(..) {
                            sh.cell_pictures.insert(CellRef::new(row, col), picture);
                        }
                        sh.set_row_cells(row, &mut buf);
                        buf.clear();
                    }
                }
            }
        }
        if let Some(prof) = profile {
            let rows = (tiles_r as usize).saturating_mul(tiles_c as usize).saturating_mul(src_h as usize);
            prof.print(rows, rows.saturating_mul(src.width() as usize));
        }
        // Merged areas inside the copied block travel with it.
        if matches!(what, What::All | What::Formats) && !transpose {
            let merges: Vec<RangeRef> = src_sheet.merges.iter().filter(|m| src.contains_range(m)).copied().collect();
            for m in merges {
                // Map the merge's rows through the packed source rows to the mapped
                // destination rows: a merge over filter-hidden source rows shrinks to
                // its visible rows, and over a filtered destination it lands on the
                // visible rows its cells landed on.
                let start_idx = src_rows.partition_point(|&row| row < m.start.row);
                let end_past = src_rows.partition_point(|&row| row <= m.end.row);
                if start_idx < src_rows.len() && end_past > start_idx {
                    let (Some(&ds), Some(&de)) = (dest_rows.get(start_idx), dest_rows.get(end_past - 1)) else { continue };
                    let (Some(cs), Some(ce)) =
                        (at.offset(0, i64::from(m.start.col - src.start.col)), at.offset(0, i64::from(m.end.col - src.start.col)))
                    else {
                        continue;
                    };
                    let nm = RangeRef::new(CellRef::new(ds, cs.col), CellRef::new(de, ce.col));
                    let sh = cx.sheet_mut(dest_sheet)?;
                    sh.merges.retain(|x| !x.intersects(&nm));
                    sh.merges.push(nm);
                }
            }
        }
        if cut_move {
            // References elsewhere to the moved block now point to its new place.
            let dest_name = cx.wb.sheet(dest_sheet).map(|s| s.name.clone()).unwrap_or_default();
            // With nothing to rewrite (no formula anywhere and no defined name) the
            // rectangle rewrite would be a no-op walk; skip it. Otherwise an un-packed
            // source moves as one rectangle, as before, and a packed source moves one
            // visible band at a time, each band to the destination rows its cells
            // landed on (the pre-flight above refused the cases this cannot express:
            // a gapped destination, a transpose, or an overlap with the source).
            let rewrite_risk = cx.wb.sheets.iter().any(|s| s.cells.has_formulas()) || !cx.wb.names.is_empty();
            if rewrite_risk && (transpose || !source_packed) {
                let e = if dest_sheet == clip.sheet {
                    cella_formula::adjust::Edit::Move { from: src, to_row: at.row, to_col: at.col }
                } else {
                    cella_formula::adjust::Edit::MoveToSheet { from: src, to_sheet: dest_name, to_row: at.row, to_col: at.col }
                };
                rewrite_all_formulas(&mut cx.wb, &src_sheet_name, &e);
            } else if rewrite_risk {
                let vis_ranges: Vec<RangeRef> = cx.wb.sheet(clip.sheet).map_or_else(|| vec![src], |sh| visible_ranges(sh, &[src]));
                for band in vis_ranges {
                    let idx = src_rows.partition_point(|&row| row < band.start.row);
                    let Some(&to_row) = dest_rows.get(idx) else { continue };
                    let e = if dest_sheet == clip.sheet {
                        cella_formula::adjust::Edit::Move { from: band, to_row, to_col: at.col }
                    } else {
                        cella_formula::adjust::Edit::MoveToSheet { from: band, to_sheet: dest_name.clone(), to_row, to_col: at.col }
                    };
                    rewrite_all_formulas(&mut cx.wb, &src_sheet_name, &e);
                }
            }
            // A workbook that holds no formula has nothing to re-evaluate and no spill to lay out
            // again, and the changed list was skipped above (a move says so in one flag instead):
            // asking for a full recalculation would rebuild an empty graph over eight million cells.
            cx.structural = cx.wb.sheets.iter().any(|s| s.cells.has_formulas());
        }
        let end_row = dest_rows.last().copied().unwrap_or(at.row);
        let end = CellRef::new(end_row, at.offset_clamped(0, i64::from(tiles_c.saturating_mul(w)) - 1).col);
        *cx.sel = crate::Selection { active: at, anchor: at, ranges: vec![RangeRef::new(at, end)] };
        Ok(())
    })?;
    if cut_move {
        s.clipboard = None;
    }
    Ok(json!({"pasted": s.doc()?.selection.a1()}))
}

/// One rewrite per **shape**, and a print per cell whose text changes: the rename half of S5 of
/// `plan/SHAPE-SHARING.md`. `map` rewrites a formula's tree and returns `None` when it leaves it
/// alone. A rename maps names — a sheet, a table, a defined name — and never coordinates, so its
/// answer is the same for every cell a shape serves, and one tree rewrite serves all of them.
///
/// `map` is given the index of the sheet the formula lives on, because a name can resolve
/// differently there (a sheet-scoped name hiding a workbook one) and because a rename may apply to
/// some sheets only.
///
/// A cell whose formula has no shape yet (text alone) or one that does not resolve where it sits
/// (a fill that clamped a relative part) takes the per-cell path: its text is parsed, rewritten
/// and interned at the cell, as before.
pub(crate) fn rewrite_shapes(wb: &mut cella_model::Workbook, map: impl Fn(usize, cella_formula::Expr) -> Option<cella_formula::Expr>) {
    let mut shapes = cella_formula::ShapeTable::default();
    for si in 0..wb.sheets.len() {
        let keys: Vec<(CellRef, std::sync::Arc<Formula>)> =
            wb.sheets.get(si).map(|s| s.cells.formulas().map(|(c, f, _)| (c, f)).collect()).unwrap_or_default();
        if keys.is_empty() {
            continue;
        }
        // One rewritten tree per shape, interned once. `None` is "the map left this shape alone".
        let mut planned: std::collections::HashMap<usize, Option<std::sync::Arc<cella_formula::Shape>>> = std::collections::HashMap::new();
        let Some(sheet) = wb.sheet_mut(si) else { continue };
        for (c, f) in keys {
            let shape = f.shape.clone().filter(|s| s.fits(c));
            if let Some(shape) = shape {
                let key = std::sync::Arc::as_ptr(&shape) as usize;
                let slot = planned
                    .entry(key)
                    .or_insert_with(|| map(si, shape.tree().clone()).and_then(|tree| shape.rewritten(tree)).map(|s| shapes.intern(s)));
                let Some(new) = slot.clone() else { continue };
                let Some(text) = new.print_at(c) else { continue };
                if f.text_at(c).as_deref() == Some(text.as_str()) && f.shape.as_ref().is_some_and(|old| std::sync::Arc::ptr_eq(old, &new)) {
                    continue;
                }
                if let Some(mut cell) = sheet.cells.get(c) {
                    let nf = Formula { text: None, shape: Some(new), array: f.array.clone(), dynamic: f.dynamic };
                    cell.formula = Some(std::sync::Arc::new(nf));
                    sheet.cells.set(c, cell);
                }
                continue;
            }
            // Text alone, or a shape that does not resolve here: the cell's own parse.
            let Some(tree) = f.text_tree_at(c) else { continue };
            let Some(new) = map(si, tree) else { continue };
            let text = cella_formula::print(&new);
            if let Some(mut cell) = sheet.cells.get(c) {
                let rewrite = cella_xlsx::needs_file_rewrite(&new);
                let mut nf = Formula::from_expr_at(new, c, &mut shapes, rewrite);
                nf.array = f.array.clone();
                nf.dynamic = f.dynamic;
                if f.text_at(c).as_deref() != Some(text.as_str()) {
                    cell.formula = Some(std::sync::Arc::new(nf));
                    sheet.cells.set(c, cell);
                }
            }
        }
    }
}

/// The cell a formula sat at before `e` moved it, in the same terms as the store's shift: the
/// position the cell's text was written for, which is the one its shape resolves at. `None` when
/// the position has no predecessor (the line an insert opened) or the edit is one that moves a
/// block rather than the lines a shape is anchored to.
fn cell_before(c: CellRef, e: &cella_formula::adjust::Edit) -> Option<CellRef> {
    use cella_formula::adjust::{Axis, Edit};
    // A cut re-creates each moved formula at its destination (`from_expr_at`, which prints the
    // source's tree there), so a Move has no "cell before": the text at the cell is the text the
    // adjustment must read.
    // Cells inserted or deleted inside a range: the band moves, the rest of the sheet stays.
    if let Edit::InsertCells { axis, range } | Edit::DeleteCells { axis, range } = e {
        let insert = matches!(e, Edit::InsertCells { .. });
        let line = |v: u32, lo: u32, hi: u32, count: u32| -> Option<u32> {
            if insert {
                if v > hi {
                    v.checked_sub(count)
                } else if v < lo {
                    Some(v)
                } else {
                    None
                }
            } else if v >= lo {
                v.checked_add(count)
            } else {
                Some(v)
            }
        };
        return match axis {
            Axis::Rows if c.col >= range.start.col && c.col <= range.end.col => {
                line(c.row, range.start.row, range.end.row, range.height()).map(|row| CellRef::new(row, c.col))
            }
            Axis::Cols if c.row >= range.start.row && c.row <= range.end.row => {
                line(c.col, range.start.col, range.end.col, range.width()).map(|col| CellRef::new(c.row, col))
            }
            _ => Some(c),
        };
    }
    let (axis, at, count) = match e {
        Edit::Insert { axis, at, count } | Edit::Delete { axis, at, count } => (*axis, *at, *count),
        _ => return None,
    };
    let insert = matches!(e, Edit::Insert { .. });
    let (row, col) = (c.row, c.col);
    let v = if axis == Axis::Rows { row } else { col };
    let before = if insert {
        if v >= at.checked_add(count)? {
            v - count
        } else if v < at {
            v
        } else {
            return None;
        }
    } else if v >= at {
        v.checked_add(count)?
    } else {
        v
    };
    let max = if axis == Axis::Rows { MAX_ROWS } else { MAX_COLS };
    if before >= max {
        return None;
    }
    Some(if axis == Axis::Rows { CellRef::new(before, col) } else { CellRef::new(row, before) })
}

/// What a shape says a cell becomes after `e`, when the shape level can say it: the shape rewritten
/// **once** per (shape, whether the edit moves the cell) — S5 of `plan/SHAPE-SHARING.md` — and the
/// cell's own text printed at the cell.
///
/// `None` is "only this cell can say": it holds no shape yet, its shape does not resolve where it
/// now sits, the edit moved a block rather than lines, or one of its references straddles the edit
/// ([`Shape::straddles`]) so its offset must change with the cell. The caller then parses,
/// adjusts and interns that one cell, exactly as before.
fn form_by_shape(
    f: &Formula,
    c: CellRef,
    host: &str,
    target: &str,
    e: &cella_formula::adjust::Edit,
    shapes: &mut cella_formula::ShapeTable,
    planned: &mut std::collections::HashMap<(usize, bool), Option<std::sync::Arc<cella_formula::Shape>>>,
) -> Option<(String, std::sync::Arc<cella_formula::Shape>)> {
    use cella_formula::{Adjusted, adjust::CellMove};
    let shape = f.shape.clone()?;
    // A cell only moves when the edit is on its own sheet. A formula on another sheet keeps its
    // position, so the text it holds is the one written for the cell it sits at — the "cell before"
    // a line edit answers for it belongs to a movement that did not happen, and reading the shape
    // there spells every reference the edit did not touch one band away (seed 189: a row delete on
    // a blank sheet moved another sheet's `=SUM(J19:N25)` to `=SUM(J17:N23)`). The shape level
    // still answers for it — unchanged, or per cell when a reference names the edited sheet.
    let on_target = host.eq_ignore_ascii_case(target);
    let old = if on_target {
        let old = cell_before(c, e)?;
        if shape.straddles(old, e) {
            return None;
        }
        old
    } else {
        c
    };
    let moves = old != c;
    let key = (std::sync::Arc::as_ptr(&shape) as usize, moves);
    let new = {
        let slot = planned.entry(key).or_insert_with(|| match shape.adjust(host, target, e, if moves { CellMove::Moves } else { CellMove::Stays }) {
            // Nothing of the shape moves: the cells keep the `Arc` they share, which is the whole
            // win — a million formulas of a fill keep one tree between them.
            Adjusted::Unchanged => Some(std::sync::Arc::clone(&shape)),
            Adjusted::Moved(s) => Some(shapes.intern(s)),
            Adjusted::PerCell => None,
        });
        slot.clone()?
    };
    let text = new.print_at(c)?;
    Some((text, new))
}

/// Applies a reference adjustment to every cell formula and defined name in the workbook.
///
/// The tree work is **one rewrite per shape** (S5 of `plan/SHAPE-SHARING.md`): the cells an edit
/// moves hold a handful of shapes, so a million formulas cost a handful of new trees and one print
/// per cell whose text really changed.
pub(crate) fn rewrite_all_formulas(wb: &mut cella_model::Workbook, target: &str, e: &cella_formula::adjust::Edit) {
    use cella_formula::adjust::Edit;
    // Rows and columns inserted or deleted on the target sheet move its legacy array ranges too
    // (a cut moves its arrays itself).
    let moves_arrays = matches!(e, Edit::Insert { .. } | Edit::Delete { .. } | Edit::InsertCells { .. } | Edit::DeleteCells { .. });
    // Every [`Edit`] variant moves cells: rows, columns or a block inserted or deleted, or a cut
    // pasted here or on another sheet. That is what the per-cell fallback needs to know: a shape is
    // a cache of (text, position), so a formula a cut moved is renamed onto the tree its text
    // spells even when that text does not change. The shape-level path (`form_by_shape`) reads the
    // cell's movement from the edit itself.
    let moves_cells = matches!(
        e,
        Edit::Insert { .. }
            | Edit::Delete { .. }
            | Edit::InsertCells { .. }
            | Edit::DeleteCells { .. }
            | Edit::Move { .. }
            | Edit::MoveToSheet { .. }
    );
    let mut shapes = cella_formula::ShapeTable::default();
    for si in 0..wb.sheets.len() {
        let host = wb.sheets.get(si).map(|s| s.name.clone()).unwrap_or_default();
        // The store yields formulas from its side tables, not by walking every cell: a
        // 10-million-cell sheet with no formulas must not make an insert walk 10 million cells.
        let keys: Vec<(CellRef, std::sync::Arc<Formula>)> =
            wb.sheets.get(si).map(|s| s.cells.formulas().map(|(c, f, _)| (c, f)).collect()).unwrap_or_default();
        if keys.is_empty() {
            continue;
        }
        let on_target = moves_arrays && host.eq_ignore_ascii_case(target);
        // One answer per shape — and per side of the edit, because a reference the edit leaves
        // alone is a line further away from a cell that moved (S5 of `plan/SHAPE-SHARING.md`).
        let mut planned: std::collections::HashMap<(usize, bool), Option<std::sync::Arc<cella_formula::Shape>>> = std::collections::HashMap::new();
        let Some(sheet) = wb.sheet_mut(si) else { continue };
        for (c, f) in keys {
            let array: Option<RangeRef> = match f.array.as_deref() {
                Some(a) if on_target => super::sheet::map_range(*a, e),
                a => a.copied(),
            };
            if let Some((text, shape)) = form_by_shape(&f, c, &host, target, e, &mut shapes, &mut planned) {
                let same_shape = f.shape.as_ref().is_some_and(|old| std::sync::Arc::ptr_eq(old, &shape));
                if f.text_at(c).as_deref() == Some(text.as_str()) && same_shape && array == f.array.as_deref().copied() {
                    continue;
                }
                if let Some(mut cell) = sheet.cells.get(c) {
                    let nf = Formula { text: None, shape: Some(shape), array: array.map(Box::new), dynamic: f.dynamic };
                    cell.formula = Some(std::sync::Arc::new(nf));
                    sheet.cells.set(c, cell);
                }
                continue;
            }
            // Only this cell can say (see `form_by_shape`): the cell's *text* spells the tree the
            // formula holds at the position it was written for, so the parse is the tree the edit
            // must adjust — this is the per-cell path S5 kept for what it cannot answer.
            // The text as the cell held it before the edit: for a cell a cut moved, its old
            // position (the shape prints the text it was written for, not the one its new
            // position implies), and for every other cell its own.
            // The same rule as `form_by_shape`: a formula on another sheet did not move.
            let before = if host.eq_ignore_ascii_case(target) { cell_before(c, e).unwrap_or(c) } else { c };
            let Some(expr) = f.text_tree_at(before) else { continue };
            let new = cella_formula::adjust::adjust(expr, &host, target, e);
            let text = cella_formula::print(&new);
            if (f.text_at(c).as_deref() != Some(text.as_str()) || array != f.array.as_deref().copied() || (moves_cells && f.shape.is_some()))
                && let Some(mut cell) = sheet.cells.get(c)
            {
                // Interned at the cell it sits at now, so `expr_at` is this tree again.
                let rewrite = cella_xlsx::needs_file_rewrite(&new);
                let mut nf = Formula::from_expr_at(new, c, &mut shapes, rewrite);
                nf.array = array.map(Box::new);
                nf.dynamic = f.dynamic;
                cell.formula = Some(std::sync::Arc::new(nf));
                sheet.cells.set(c, cell);
            }
        }
    }
    for n in wb.names.iter_mut() {
        if let Ok(expr) = cella_formula::parse_name(&n.formula) {
            // Names are workbook-level: unqualified refs don't occur; qualified ones adjust.
            let new = cella_formula::adjust::adjust(expr, "\u{0}", target, e);
            n.formula = cella_formula::print(&new);
        }
    }
}

/// [`rewrite_all_formulas`] for a **batch** of one-line row inserts done as one edit
/// (`data.subtotal`): every formula moves by the batch's step map, so each one is parsed,
/// adjusted and printed once instead of once per inserted line.
///
/// The batch takes the per-cell road: a shape is a cache of (text, position) and the position
/// every cell of a fill moved to is the batch's answer, which `Shape::straddles` — written for a
/// single insert — cannot see. The cost is a parse and a print a formula, against a whole pass a
/// group. A formula that did not move and whose text does not change keeps its shape: the shape is
/// canonical, so the one it held still spells the same formula at the cell it sits at now.
pub(crate) fn rewrite_all_formulas_inserts(wb: &mut cella_model::Workbook, target: &str, at: &[u32]) {
    use cella_formula::adjust::Axis;
    let mut shapes = cella_formula::ShapeTable::default();
    for si in 0..wb.sheets.len() {
        let host = wb.sheets.get(si).map(|s| s.name.clone()).unwrap_or_default();
        // The store yields formulas from its side tables, not by walking every cell: a sheet with
        // no formula must not make an insert walk ten million cells.
        let keys: Vec<(CellRef, std::sync::Arc<Formula>)> =
            wb.sheets.get(si).map(|s| s.cells.formulas().map(|(c, f, _)| (c, f)).collect()).unwrap_or_default();
        if keys.is_empty() {
            continue;
        }
        let on_target = host.eq_ignore_ascii_case(target);
        let Some(sheet) = wb.sheet_mut(si) else { continue };
        for (c, f) in keys {
            // The store has already moved the cells (the batch's shifts ran first): the position a
            // formula's text was written for is the batch's inverse map. No inserted row holds a
            // formula, so a stored formula always has one.
            let before = cell_before_inserts(c, at);
            let array: Option<RangeRef> = match f.array.as_deref() {
                Some(a) if on_target => super::sheet::map_range_inserts(*a, at),
                a => a.copied(),
            };
            let Some(expr) = f.text_tree_at(before) else { continue };
            let new = cella_formula::adjust::adjust_inserts(expr, &host, target, Axis::Rows, at);
            let text = cella_formula::print(&new);
            let array_changed = array != f.array.as_deref().copied();
            if before == c && !array_changed && f.text_at(before).as_deref() == Some(text.as_str()) {
                continue;
            }
            let Some(mut cell) = sheet.cells.get(c) else { continue };
            // A shape that still spells this text at this cell is the answer: the tree is
            // canonical, so the offsets the old shape holds are the ones the batch gives.
            if !array_changed && let Some(shape) = f.shape.as_ref().filter(|sh| sh.print_at(c).as_deref() == Some(text.as_str())) {
                let nf = Formula { text: None, shape: Some(std::sync::Arc::clone(shape)), array: array.map(Box::new), dynamic: f.dynamic };
                cell.formula = Some(std::sync::Arc::new(nf));
                sheet.cells.set(c, cell);
                continue;
            }
            let rewrite = cella_xlsx::needs_file_rewrite(&new);
            let mut nf = Formula::from_expr_at(new, c, &mut shapes, rewrite);
            nf.array = array.map(Box::new);
            nf.dynamic = f.dynamic;
            cell.formula = Some(std::sync::Arc::new(nf));
            sheet.cells.set(c, cell);
        }
    }
    for n in wb.names.iter_mut() {
        if let Ok(expr) = cella_formula::parse_name(&n.formula) {
            let new = cella_formula::adjust::adjust_inserts(expr, "\u{0}", target, Axis::Rows, at);
            n.formula = cella_formula::print(&new);
        }
    }
}

/// The row a cell at `c` stood on before a batch of one-line inserts ([`at`], ascending).
fn cell_before_inserts(c: CellRef, at: &[u32]) -> CellRef {
    let moved = at.partition_point(|&line| line <= c.row) as u32;
    CellRef::new(c.row.saturating_sub(moved), c.col)
}

// ---------------------------------------------------------------- clear

/// The parts of `ranges` that no filter hides, as sub-rectangles in the original columns.
///
/// A clear over a filtered range touches visible cells only (Excel/WPS), the same rule as a
/// vertical fill (`fill.rs`): a row hidden by a filter keeps its contents, formats, comments
/// and merges, while a row hidden by hand is cleared like a visible row — so the test is
/// `is_row_filtered`, never plain hidden. Only rows inside a filter body can be filter-hidden,
/// so the scan stays inside `filter_row_ranges` instead of walking a whole-column selection.
pub(super) fn visible_ranges(sh: &Sheet, ranges: &[RangeRef]) -> Vec<RangeRef> {
    let bodies = sh.filter_row_ranges();
    if bodies.is_empty() {
        return ranges.to_vec();
    }
    let mut out: Vec<RangeRef> = Vec::new();
    for r in ranges {
        let mut hidden: Vec<u32> = Vec::new();
        for &(a, b) in &bodies {
            let (lo, hi) = (a.max(r.start.row), b.min(r.end.row));
            if lo > hi {
                continue;
            }
            for row in lo..=hi {
                if sh.is_row_filtered(row) {
                    hidden.push(row);
                }
            }
        }
        if hidden.is_empty() {
            out.push(*r);
            continue;
        }
        // The sheet AutoFilter and a table filter can cover the same rows.
        hidden.sort_unstable();
        hidden.dedup();
        let mut cur = r.start.row;
        for f in hidden {
            if f > cur {
                out.push(RangeRef::new(CellRef::new(cur, r.start.col), CellRef::new(f - 1, r.end.col)));
            }
            cur = f.saturating_add(1);
            if cur > r.end.row {
                break;
            }
        }
        if cur <= r.end.row {
            out.push(RangeRef::new(CellRef::new(cur, r.start.col), r.end));
        }
    }
    out
}

fn clear(s: &mut Session, p: &Json, what: &str) -> Result<Json> {
    let sheet = target_sheet(s, p)?;
    let ranges = target_ranges(s, p)?;
    // Rows a filter hides are not part of the clear at all: every pass below (style bands,
    // comments/hyperlinks/merges, the whole-area fast paths and the per-cell scan) then runs
    // on visible sub-rectangles only, so nothing downstream needs to re-check. Undo/redo
    // restore the pre-clear workbook, so they need no separate handling.
    let ranges = match s.doc() {
        Ok(d) => d.wb.sheet(sheet).map_or_else(|| ranges.clone(), |sh| visible_ranges(sh, &ranges)),
        Err(_) => ranges.clone(),
    };
    // Delete on checkboxes works in two passes (as in Excel): checked boxes are unchecked first,
    // and only when every box in the selection is unchecked are the boxes removed. A workbook
    // with no checkbox style anywhere has no box to find, and this scan is every stored cell of
    // every target range, so it is only worth running when the format exists at all.
    let has_checkboxes = s.doc().is_ok_and(|d| d.wb.styles.iter().any(|(_, st)| st.num_fmt.as_str() == "checkbox"));
    let uncheck_only = what == "contents" && has_checkboxes && {
        let d = s.doc()?;
        d.wb.sheet(sheet).is_some_and(|sh| {
            ranges.iter().any(|r| {
                r.intersection(&sh.used_range().unwrap_or(RangeRef::cell(r.start))).is_some_and(|r| {
                    sh.cells.iter_range(r).any(|(c, x)| x.value == Value::Bool(true) && super::extra::is_checkbox_cell(&d.wb, sh, c))
                })
            })
        })
    };
    edit(s, |cx| {
        // Whether any formula could read a format. `CELL("format")` and `CELL("protect")` do, and
        // the recalculation learns about a style change from the changed list — so a clear that
        // skips the list may only do it in a workbook with no formula at all.
        let formula_readers = cx.wb.sheets.iter().any(|s| s.cells.has_formulas());
        // A range-level style answers `style_id` per cell and holds no cell, so a clear has to reach
        // it: each cleared range is subtracted from every band it touches, and the rest of the band
        // keeps the format (gaps §32, slice 5 — expanding the whole sheet was correct but wrote a
        // cell per blank cell of the rectangle).
        if what == "formats" || what == "all" {
            for r in &ranges {
                if let Some(sh) = cx.wb.sheet_mut(sheet) {
                    sh.clip_style_bands(*r);
                }
            }
        }
        for wanted in &ranges {
            // Comments, hyperlinks and merges can sit on cells the used range does not cover
            // (a note on a blank cell builds no cell), so their sweep answers to the wanted
            // range itself rather than the value-clipped one, and runs even when the range
            // reaches no stored cell. The maps are keyed by cell, so the sweep scans them:
            // a whole-column range costs a scan, never a per-cell expansion.
            if matches!(what, "all" | "comments" | "hyperlinks" | "formats") {
                let reached = cx.wb.sheet(sheet).and_then(|sh| sh.used_range()).and_then(|u| wanted.intersection(&u));
                let sh = cx.sheet_mut(sheet)?;
                if matches!(what, "all" | "comments") {
                    sh.comments.retain(|c, _| !wanted.contains(*c));
                }
                if matches!(what, "all" | "hyperlinks") {
                    sh.hyperlinks.retain(|c, _| !wanted.contains(*c));
                }
                if matches!(what, "all" | "formats") {
                    let mut unmerged = false;
                    sh.merges.retain(|m| {
                        let keep = !wanted.contains_range(m);
                        unmerged |= !keep;
                        keep
                    });
                    if unmerged && let Some(r) = reached {
                        // An empty merge can block a spill without storing any cells in this
                        // range. As in Unmerge, retry blocked formula anchors that could reach
                        // the freed area, scanned only as far as the used area the range reaches.
                        let reach = RangeRef::new(CellRef::new(0, 0), r.end);
                        let blocked: Vec<_> = sh
                            .cells
                            .iter_range(reach)
                            .filter(|(_, cell)| cell.formula.is_some() && cell.value == Value::Error(cella_core::CellError::Spill))
                            .map(|(c, _)| (sheet, c))
                            .collect();
                        cx.changed.extend(blocked);
                    }
                }
            }
            let Some(used) = cx.wb.sheet(sheet).and_then(|sh| sh.used_range()) else { continue };
            let Some(r) = wanted.intersection(&used) else { continue };
            // Whether the range spans every stored column: the store's run-level answers (a whole
            // row of styles, a whole row of cells) are only exact that way.
            let spans_columns = r.start.col <= used.start.col && r.end.col >= used.end.col;
            // Clear All over the whole used area: nothing survives, so the store is replaced rather
            // than emptied a cell at a time. A take per cell shifts every row of the band's side
            // tables, which is quadratic in a row's width: the thousand-column shape took 9.13 s
            // against 14 ms for a hundred sheets of the same eight million cells.
            let mut cells: Vec<(CellRef, Cell)> = Vec::new();
            if what == "all" && r == used {
                // Nothing survives, so the recalculation is told the sheet changed shape rather
                // than handed one address per stored cell: building that list was eight million
                // entries, and it walked the store to find them.
                let sh = cx.sheet_mut(sheet)?;
                // The wanted range, not the clipped one: a picture on a blank cell inside
                // the selection is Clear All's to take even where no stored cell reaches.
                sh.cell_pictures.retain(|c, _| !wanted.contains(*c));
                // Runs are content too: the whole-area clear drops them with the cells, as the
                // per-cell path's `remove_cell` does — otherwise they outlive their text.
                sh.rich_texts.retain(|c, _| !wanted.contains(*c));
                sh.external_caches.retain(|c, _| !wanted.contains(*c));
                sh.cells = cella_model::CellStore::default();
                cx.structural = true;
            } else if what == "contents"
                && r == used
                && !has_checkboxes
                // A picture is content and goes with the clear, so the whole-sheet path only
                // takes a range that already covers every one of them (a picture at a cell
                // with no value is not part of the used range).
                && cx.wb.sheet(sheet).is_none_or(|sh| sh.cell_pictures.keys().all(|c| r.contains(*c)))
            {
                // Nothing survives but what a blank already answers with (a style band, a row or
                // a column style), so the store is rebuilt from the surviving styled cells
                // instead of rewritten a cell at a time: a Delete over a whole sheet used to
                // collect 8M cells and write them back (5.4 s on a thousand-column sheet), and
                // the collectors are also why it held a second copy of the sheet's cells.
                let sh = cx.sheet_mut(sheet)?;
                sh.clear_contents_keeping_formats();
                // Every content in the range is gone, so its runs go too (see Clear All above).
                sh.rich_texts.retain(|c, _| !r.contains(*c));
                sh.external_caches.retain(|c, _| !r.contains(*c));
                cx.structural = true;
                continue;
            } else if what == "formats" && spans_columns && !formula_readers {
                // A row's styles are run-length encoded, so one row's runs collapse to a single
                // default run in one splice — where a cell-by-cell clear writes a thousand cells
                // through `put` (1.8 s over eight million cells on a thousand-column sheet). The
                // changed list is how the recalculation hears, so this path is taken only when no
                // formula can read a format (`CELL("format")`, `CELL("protect")`); a workbook that
                // has one keeps the cell-by-cell clear.
                cx.sheet_mut(sheet)?.cells.clear_styles_rows(r.start.row, r.end.row);
            } else {
                // A cell the clear would leave exactly as it is costs nothing to leave alone, and
                // the scan is the store's flat one (no per-band vector).
                let target = (what == "formats").then_some(StyleId::DEFAULT);
                cells = cx
                    .wb
                    .sheet(sheet)
                    .map(|sh| sh.cells.iter_scan(r).filter(|(_, x)| target.is_none_or(|t| x.style != t)).collect())
                    .unwrap_or_default();
                // Report every stored cell we touch, even beyond a million coordinates in a sparse
                // selection. Removed formula anchors must also reach calc so their spills disappear.
                cx.changed.extend(cells.iter().map(|(c, _)| (sheet, *c)));
            }
            if what == "contents" {
                for (_, cell) in cells.iter_mut() {
                    let checkbox = cx.wb.styles.get(cell.style).num_fmt.as_str() == "checkbox";
                    cell.formula = None;
                    if checkbox && uncheck_only {
                        cell.value = Value::Bool(false);
                    } else {
                        cell.value = Value::Empty;
                        if checkbox {
                            cell.style = cx.wb.styles.derive(cell.style, |st| st.num_fmt = cella_model::NumFmt::new("General"));
                        }
                    }
                }
            }
            let sh = cx.sheet_mut(sheet)?;
            for (c, mut cell) in cells {
                match what {
                    "all" => {
                        sh.remove_cell(c);
                    }
                    "contents" => {
                        sh.set_cell(c, cell);
                    }
                    "formats" => {
                        cell.style = StyleId::DEFAULT;
                        sh.cells.set(c, cell);
                    }
                    _ => {}
                }
            }
            // Comments, hyperlinks and merges were swept against the wanted range above,
            // before the value clipping: they can live where no stored cell reaches.
        }
        Ok(Json::Null)
    })
}

// ---------------------------------------------------------------- fill

fn fill_dir(s: &mut Session, p: &Json, dr: i64, dc: i64) -> Result<Json> {
    let sheet = target_sheet(s, p)?;
    let mut r = target_range(s, p)?;
    // Whole rows or columns fill only where the sheet has content (nothing on an empty sheet).
    if r.is_full_cols() || r.is_full_rows() {
        match s.doc()?.wb.sheet(sheet).and_then(|sh| content_in_lines(sh, r)) {
            Some(u) => r = u,
            None => return Ok(Json::Null),
        }
    }
    if r.count() > crate::fill::MAX_FILL_CELLS {
        return Err(bad("edit.fill", "range too large"));
    }
    // With one row selected, Fill Down copies from the row above (Excel behaviour).
    if dr == 1 && r.height() == 1 {
        r.start.row = r.start.row.saturating_sub(1);
    }
    if dc == 1 && r.width() == 1 {
        r.start.col = r.start.col.saturating_sub(1);
    }
    let src = if dr == 1 {
        RangeRef::new(r.start, CellRef::new(r.start.row, r.end.col))
    } else if dr == -1 {
        RangeRef::new(CellRef::new(r.end.row, r.start.col), r.end)
    } else if dc == 1 {
        RangeRef::new(r.start, CellRef::new(r.end.row, r.start.col))
    } else {
        RangeRef::new(CellRef::new(r.start.row, r.end.col), r.end)
    };
    edit(s, |cx| {
        crate::fill::fill(cx, sheet, src, r, crate::fill::FillMode::Copy)?;
        Ok(Json::Null)
    })
}

/// The content a whole-row/whole-column fill covers: the data in the lines being filled, not the
/// sheet's used-range box. The box is a bounding rectangle, so one cell at the bottom of another
/// column made `Fill Down` on two columns write a million rows (and, from the commit that added
/// the narrowing: "Fill Up and Fill Left ... filled up to row 1,048,576 even when the sheet had
/// data").
fn content_in_lines(sh: &crate::model::Sheet, r: RangeRef) -> Option<RangeRef> {
    let mut out: Option<RangeRef> = None;
    let mut add = |x: RangeRef| match out {
        Some(u) => out = Some(u.union(&x)),
        None => out = Some(x),
    };
    for (c, _) in sh.cells.iter_range(r) {
        add(RangeRef::cell(c));
    }
    // A spilled array's cells are content without being stored cells.
    for sr in sh.spill_ranges.values() {
        if let Some(x) = sr.intersection(&r) {
            add(x);
        }
    }
    out
}

fn auto_fill(s: &mut Session, p: &Json) -> Result<Json> {
    let sheet = target_sheet(s, p)?;
    let src = str_param(p, "source").and_then(RangeRef::parse).map_or_else(|| target_range(s, p), Ok)?;
    let Some(target) = str_param(p, "target").and_then(RangeRef::parse) else { return Err(bad("edit.autoFill", "missing `target`")) };
    let mode = match str_param(p, "mode").unwrap_or("series") {
        "copy" => crate::fill::FillMode::Copy,
        "alternate" => crate::fill::FillMode::Alternate,
        "formats" => crate::fill::FillMode::Formats,
        "values" => crate::fill::FillMode::ValuesOnly,
        "extend" => crate::fill::FillMode::Extend,
        _ => crate::fill::FillMode::Series,
    };
    if target.count() > crate::fill::MAX_FILL_CELLS || src.count() > crate::fill::MAX_FILL_CELLS {
        return Err(bad("edit.autoFill", "range too large"));
    }
    // Excel refuses a target that doesn't hold the source in a corner. Such targets used to fill
    // every source lane across the whole target extent: billions of cells for whole rows (`2:3`)
    // into whole columns (`A:A`).
    if !crate::fill::holds_source_in_corner(src, target) {
        return Err(bad("edit.autoFill", "the target must contain the source in one of its corners"));
    }
    edit(s, |cx| {
        crate::fill::fill(cx, sheet, src, target, mode)?;
        *cx.sel = crate::Selection { active: src.start, anchor: src.start, ranges: vec![target.union(&src)] };
        Ok(Json::Null)
    })
}

fn fill_series(s: &mut Session, p: &Json) -> Result<Json> {
    let sheet = target_sheet(s, p)?;
    let r = target_range(s, p)?;
    let rows = str_param(p, "direction").map(|d| d == "rows").unwrap_or(r.width() > r.height());
    let kind = str_param(p, "type").unwrap_or("linear").to_string();
    let step = f64_param(p, "step").unwrap_or(1.0);
    let stop = f64_param(p, "stop");
    let unit = str_param(p, "dateUnit").unwrap_or("day").to_string();
    edit(s, |cx| {
        crate::fill::series(cx, sheet, r, rows, &kind, step, stop, &unit)?;
        Ok(Json::Null)
    })
}

fn flash_fill(s: &mut Session, p: &Json) -> Result<Json> {
    let sheet = target_sheet(s, p)?;
    let r = target_range(s, p)?;
    let n = edit(s, |cx| crate::fill::flash_fill(cx, sheet, r.start))?;
    if n == 0 {
        return Err(EngineError::Other(
            "We looked at all the data next to your selection and didn't see a pattern for filling in values for you.".into(),
        ));
    }
    Ok(json!({"filled": n}))
}

// ---------------------------------------------------------------- find & replace

/// One `what`, prepared once for a whole scan: lowered when the search ignores case, and the
/// wildcard pattern parsed once instead of once per cell. A scan calls [`hit`](Self::hit) on every
/// stored cell — eight million of them — so nothing here allocates per call.
struct Needle {
    /// `what` as given: what a case-sensitive search compares against.
    what: String,
    /// `what.to_lowercase()`: what a case-insensitive search compares against.
    lower: Option<String>,
    /// The wildcard pattern as `(char, escaped)`, wrapped in `*…*` when the whole cell is not
    /// required. `None` when `what` holds no `*` or `?`.
    pattern: Option<Vec<(char, bool)>>,
    whole: bool,
}

impl Needle {
    fn new(what: &str, case: bool, whole: bool) -> Needle {
        let lower = (!case).then(|| what.to_lowercase());
        let pattern = what.contains(['*', '?']).then(|| {
            let mut p = parse_pattern(lower.as_deref().unwrap_or(what));
            if !whole {
                p.insert(0, ('*', false));
                p.push(('*', false));
            }
            p
        });
        Needle { what: what.to_string(), lower, pattern, whole }
    }

    /// Whether `hay` matches: a substring, the whole cell, or a `*`/`?` pattern, ignoring case
    /// unless the search asked to match it.
    fn hit(&self, hay: &str) -> bool {
        if let Some(pattern) = &self.pattern {
            return match &self.lower {
                Some(_) => wildcard_chars(&hay.to_lowercase(), pattern),
                None => wildcard_chars(hay, pattern),
            };
        }
        match &self.lower {
            Some(needle) if self.whole => eq_ignore_case(hay, needle),
            Some(needle) => contains_ignore_case(hay, needle),
            None if self.whole => hay == self.what,
            None => hay.contains(self.what.as_str()),
        }
    }
}

/// `hay == needle` ignoring case. Two ASCII strings compare byte by byte; anything else lowers the
/// text, which is what ignoring case means for the rest of Unicode.
fn eq_ignore_case(hay: &str, needle: &str) -> bool {
    if hay.is_ascii() && needle.is_ascii() { hay.eq_ignore_ascii_case(needle) } else { hay.to_lowercase() == needle }
}

/// `hay` contains `needle`, ignoring case.
fn contains_ignore_case(hay: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    if hay.is_ascii() && needle.is_ascii() {
        let (h, n) = (hay.as_bytes(), needle.as_bytes());
        h.len() >= n.len() && h.windows(n.len()).any(|w| w.eq_ignore_ascii_case(n))
    } else {
        hay.to_lowercase().contains(needle)
    }
}

/// `*`/`?` wildcard match with `~` escapes.
pub(crate) use cella_model::filter::wildcard;

/// The pattern of [`wildcard`], parsed once: each entry is a character and whether `~` escaped it.
fn parse_pattern(pat: &str) -> Vec<(char, bool)> {
    let mut p = Vec::new();
    let mut it = pat.chars();
    while let Some(c) = it.next() {
        if c == '~' {
            if let Some(n) = it.next() {
                p.push((n, true));
            }
        } else {
            p.push((c, false));
        }
    }
    p
}

/// [`wildcard`] against a pattern that was already parsed.
fn wildcard_chars(text: &str, p: &[(char, bool)]) -> bool {
    let t: Vec<char> = text.chars().collect();
    let (mut ti, mut pi) = (0usize, 0usize);
    let (mut star, mut mark) = (None, 0usize);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == ('?', false) || (p[pi].0 == t[ti] && p[pi] != ('*', false))) {
            ti += 1;
            pi += 1;
        } else if pi < p.len() && p[pi] == ('*', false) {
            star = Some(pi);
            mark = ti;
            pi += 1;
        } else if let Some(sp) = star {
            pi = sp + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == ('*', false) {
        pi += 1;
    }
    pi == p.len()
}

/// Every stored cell of a sheet: the range `find` and `replace` walk.
fn whole_sheet() -> RangeRef {
    RangeRef::new(CellRef::new(0, 0), CellRef::new(MAX_ROWS - 1, MAX_COLS - 1))
}

/// The text a stored cell shows, for matching: the formula when formulas are what is searched and
/// the sheet shows them, else the value with the cell's number format applied.
///
/// A text value under a format that leaves text alone is **borrowed** rather than rebuilt. A scan
/// that rebuilds it allocates one string per cell — eight million for a full sheet, and most of what
/// `edit.find` used to spend its time on.
fn text_of<'a>(wb: &Workbook, sh: &Sheet, c: CellRef, cell: &'a Cell, values: bool) -> Cow<'a, str> {
    if !values
        && sh.show_formulas
        && let Some(f) = &cell.formula
        && !crate::display::formula_hidden(wb, sh, c)
    {
        return Cow::Owned(format!("={}", f.text_at(c).unwrap_or_default()));
    }
    let code = wb.styles.get(cell.style).num_fmt.as_str();
    // A format's fourth section is its text section (`@`); with fewer than four sections
    // `format_text` hands the text back unchanged, so the cell's own text is what it shows. Counting
    // `;` can only over-count (a quoted literal may hold one), which takes the slow path.
    if let Value::Text(t) = &cell.value
        && code.matches(';').count() < 3
    {
        return Cow::Borrowed(t);
    }
    // A stored cell with no value and no formula still displays a spilled value, which is what
    // `Sheet::value` adds.
    let v = if cell.value.is_empty() && cell.formula.is_none() { sh.value(c) } else { cell.value.clone() };
    Cow::Owned(crate::display::value_text_as(wb, &v, code))
}

/// Where a cell sits in the scan order: row-major (`row`, `col`), or `col` first when the search
/// walks columns.
fn scan_key(si: usize, c: CellRef, by_cols: bool) -> (usize, u32, u32) {
    if by_cols { (si, c.col, c.row) } else { (si, c.row, c.col) }
}

/// The first matching cell of `sh` in row-major order, inside `rows` and accepted by `keep`, with
/// the text it matched on. Stops at that cell: the caller wanted one hit, not a list.
fn first_hit(wb: &Workbook, sh: &Sheet, needle: &Needle, values: bool, rows: RangeRef, keep: impl Fn(CellRef) -> bool) -> Option<(CellRef, String)> {
    for (c, cell) in sh.cells.iter_scan(rows) {
        if !keep(c) {
            continue;
        }
        let text = text_of(wb, sh, c, &cell, values);
        if needle.hit(&text) {
            return Some((c, text.into_owned()));
        }
    }
    None
}

/// The matching cell of `sh` that comes first in column-major order — the smallest `(col, row)` that
/// `keep` accepts. A column-first scan cannot stop at the first hit it meets, so this walks the
/// sheet once and keeps the best cell rather than every match.
fn first_hit_by_column(wb: &Workbook, sh: &Sheet, needle: &Needle, values: bool, keep: impl Fn(CellRef) -> bool) -> Option<(CellRef, String)> {
    let mut best: Option<(CellRef, String)> = None;
    for (c, cell) in sh.cells.iter_scan(whole_sheet()) {
        if !keep(c) || best.as_ref().is_some_and(|(b, _)| (b.col, b.row) <= (c.col, c.row)) {
            continue;
        }
        let text = text_of(wb, sh, c, &cell, values);
        if needle.hit(&text) {
            best = Some((c, text.into_owned()));
        }
    }
    best
}

fn find(s: &mut Session, p: &Json) -> Result<Json> {
    let what = str_param(p, "what").unwrap_or("").to_string();
    if what.is_empty() {
        return Err(bad("edit.find", "missing `what`"));
    }
    let case = bool_param(p, "matchCase").unwrap_or(false);
    let whole = bool_param(p, "wholeCell").unwrap_or(false);
    let values = str_param(p, "lookIn") == Some("values");
    let by_cols = bool_param(p, "byColumns").unwrap_or(false);
    let all = bool_param(p, "all").unwrap_or(false);
    let workbook = str_param(p, "within") == Some("workbook");
    s.last_find = Some(p.clone());
    let needle = Needle::new(&what, case, whole);
    let d = s.doc()?;
    let sheets: Vec<usize> = if workbook { (0..d.wb.sheets.len()).collect() } else { vec![d.wb.active_sheet] };
    let cur = (d.wb.active_sheet, d.selection.active);
    if all {
        let mut hits: Vec<(usize, CellRef, String)> = Vec::new();
        for si in sheets.iter().copied() {
            let Some(sh) = d.wb.sheet(si) else { continue };
            let mut cells: Vec<(CellRef, String)> = Vec::new();
            for (c, cell) in sh.cells.iter_scan(whole_sheet()) {
                let text = text_of(&d.wb, sh, c, &cell, values);
                if needle.hit(&text) {
                    cells.push((c, text.into_owned()));
                }
            }
            if by_cols {
                cells.sort_by_key(|(c, _)| (c.col, c.row));
            }
            hits.extend(cells.into_iter().map(|(c, t)| (si, c, t)));
        }
        if hits.is_empty() {
            return Err(EngineError::Other(format!("We couldn't find what you were looking for: {what}")));
        }
        let list: Vec<Json> =
            hits.iter().map(|(si, c, t)| json!({"sheet": d.wb.sheet(*si).map(|s| s.name.clone()), "cell": c.a1(), "value": t})).collect();
        return Ok(json!({"count": list.len(), "results": list}));
    }
    // Find Next: the first match after the active cell, else the first one in the sheet — the wrap
    // Excel does. Only that one cell is built, so a word with a million matches costs the distance
    // to the first of them.
    let mut found: Option<(usize, CellRef, String)> = None;
    if by_cols {
        // A column-first scan reads the whole sheet either way, so one walk collects both the next
        // match and (for the wrap) the first one.
        let (mut after, mut any) = (None, None);
        for si in sheets.iter().copied() {
            let Some(sh) = d.wb.sheet(si) else { continue };
            if after.is_none() {
                after = first_hit_by_column(&d.wb, sh, &needle, values, |c| scan_key(si, c, true) > scan_key(cur.0, cur.1, true))
                    .map(|(c, t)| (si, c, t));
            }
            if any.is_none() {
                any = first_hit_by_column(&d.wb, sh, &needle, values, |_| true).map(|(c, t)| (si, c, t));
            }
            if after.is_some() {
                break;
            }
        }
        found = after.or(any);
    } else {
        // Row-major: walk the rows from the active cell down, then the rows above it.
        for si in sheets.iter().copied() {
            if si < cur.0 {
                continue;
            }
            let Some(sh) = d.wb.sheet(si) else { continue };
            let hit = if si == cur.0 {
                let rows = RangeRef::new(CellRef::new(cur.1.row, 0), CellRef::new(MAX_ROWS - 1, MAX_COLS - 1));
                first_hit(&d.wb, sh, &needle, values, rows, |c| (c.row, c.col) > (cur.1.row, cur.1.col))
            } else {
                first_hit(&d.wb, sh, &needle, values, whole_sheet(), |_| true)
            };
            if let Some((c, t)) = hit {
                found = Some((si, c, t));
                break;
            }
        }
        if found.is_none() {
            for si in sheets.iter().copied() {
                if si > cur.0 {
                    break;
                }
                let Some(sh) = d.wb.sheet(si) else { continue };
                let hit = if si == cur.0 {
                    let rows = RangeRef::new(CellRef::new(0, 0), CellRef::new(cur.1.row, MAX_COLS - 1));
                    first_hit(&d.wb, sh, &needle, values, rows, |c| (c.row, c.col) <= (cur.1.row, cur.1.col))
                } else {
                    first_hit(&d.wb, sh, &needle, values, whole_sheet(), |_| true)
                };
                if let Some((c, t)) = hit {
                    found = Some((si, c, t));
                    break;
                }
            }
        }
    }
    let Some((si, c, t)) = found else {
        return Err(EngineError::Other(format!("We couldn't find what you were looking for: {what}")));
    };
    let dd = s.doc_mut()?;
    dd.wb_switch_sheet(si);
    dd.selection = crate::Selection::at(c);
    Ok(json!({"cell": c.a1(), "sheet": si, "value": t}))
}

fn replace(s: &mut Session, p: &Json) -> Result<Json> {
    let what = str_param(p, "what").unwrap_or("").to_string();
    let with = str_param(p, "with").unwrap_or("").to_string();
    if what.is_empty() {
        return Err(bad("edit.replace", "missing `what`"));
    }
    let case = bool_param(p, "matchCase").unwrap_or(false);
    let whole = bool_param(p, "wholeCell").unwrap_or(false);
    let all = bool_param(p, "all").unwrap_or(true);
    let workbook = str_param(p, "within") == Some("workbook");
    let active = s.doc()?.selection.active;
    let needle = Needle::new(&what, case, whole);
    let n = edit(s, |cx| {
        let sheets: Vec<usize> = if workbook { (0..cx.wb.sheets.len()).collect() } else { vec![cx.wb.active_sheet] };
        let mut shapes = cella_formula::ShapeTable::default();
        let mut n = 0;
        for si in sheets {
            let cells: Vec<(CellRef, String)> =
                cx.wb.sheet(si).map(|sh| sh.cells.iter().map(|(c, _)| (c, sh.input_text(c))).collect()).unwrap_or_default();
            for (c, text) in cells {
                if !all && c != active {
                    continue;
                }
                if !needle.hit(&text) {
                    continue;
                }
                let new = if whole {
                    with.clone()
                } else if case {
                    text.replace(&what, &with)
                } else {
                    replace_ci(&text, &what, &with)
                };
                let cell = input_to_cell(&new, si, c, &mut cx.wb, &mut shapes).unwrap_or_else(|_| Some(Cell::value(Value::text(new.as_str()))));
                let sh = cx.sheet_mut(si)?;
                match cell {
                    Some(cell) => sh.set_cell(c, cell),
                    None => {
                        sh.remove_cell(c);
                    }
                }
                cx.touch(si, c);
                n += 1;
            }
        }
        Ok(n)
    })?;
    Ok(json!({"replaced": n}))
}

/// Whether case-folding `s` maps every char to exactly one char of the same UTF-8 length, so
/// byte positions in the folded text still line up with the original's character boundaries.
fn folds_in_place(s: &str) -> bool {
    s.chars().all(|c| {
        let mut folded = c.to_lowercase();
        let first = folded.next();
        folded.next().is_none() && first.is_some_and(|l| l.len_utf8() == c.len_utf8())
    })
}

fn replace_ci(text: &str, what: &str, with: &str) -> String {
    let lower = text.to_lowercase();
    let w = what.to_lowercase();
    // Slicing `text` at positions found in `lower` is only sound when folding kept every byte
    // boundary: a length check alone misses foldings that keep the total length while shifting
    // boundaries (U+212A KELVIN SIGN shrinks 3→1 bytes, U+0130 grows 2→3), where the tail used
    // to be dropped. Those fall back to the case-sensitive replace, as length changes already do.
    if lower.len() != text.len() || w.is_empty() || !folds_in_place(text) || !folds_in_place(what) {
        return text.replace(what, with);
    }
    let mut out = String::new();
    let mut i = 0;
    while let Some(pos) = lower.get(i..).and_then(|s| s.find(&w)) {
        out.push_str(text.get(i..i + pos).unwrap_or(""));
        out.push_str(with);
        i += pos + w.len();
    }
    out.push_str(text.get(i..).unwrap_or(""));
    out
}

// ---------------------------------------------------------------- format painter

fn format_painter(s: &mut Session, p: &Json) -> Result<Json> {
    if let Some(dest) = str_param(p, "apply").and_then(RangeRef::parse) {
        let Some((wb, sheet, src, sticky)) = s.format_painter.clone() else { return Err(EngineError::Other("Pick up a format first.".into())) };
        let dest_sheet = s.doc()?.wb.active_sheet;
        let same = std::sync::Arc::ptr_eq(&wb, &s.doc()?.wb) || s.doc()?.wb.styles == wb.styles;
        // A style-only write to a never-stored locked blank slips past the commit guard (it
        // only sees cells stored before the edit): refuse here, before anything is painted,
        // when the picked-up format would change a locked cell's style with the tick off.
        // Whole-row/column destinations take the band path inside the edit and are not
        // pre-checked (whole-line Excel semantics).
        let (ph, pw) = (src.height(), src.width());
        let dest_range = if dest.is_single() { RangeRef::new(dest.start, dest.start.offset_clamped(ph as i64 - 1, pw as i64 - 1)) } else { dest };
        let band_dest = (dest_range.is_full_rows() && !dest_range.is_full_cols()) || (dest_range.is_full_cols() && !dest_range.is_full_rows());
        if !band_dest {
            let d = s.doc()?;
            if let Some(sh) = d.wb.sheet(dest_sheet)
                && sh.is_protected()
                && let Some(src_sheet) = wb.sheet(sheet)
            {
                let dest_rows: Vec<u32> = (dest_range.start.row..=dest_range.end.row).filter(|&row| !sh.is_row_filtered(row)).collect();
                let mut checked: u64 = 0;
                'check: for (vi, &dest_row) in dest_rows.iter().enumerate() {
                    for col in dest_range.start.col..=dest_range.end.col {
                        if checked >= 2_000_000 {
                            break 'check;
                        }
                        checked += 1;
                        let c = CellRef::new(dest_row, col);
                        let sc = CellRef::new(src.start.row + (vi as u32) % ph, src.start.col + (col - dest_range.start.col) % pw);
                        let changes = wb.styles.get(src_sheet.style_id(sc)) != d.wb.styles.get(sh.style_id(c));
                        if let Some(m) = locked_style_refusal(sh, &d.wb, &d.unlocked_ranges, c, changes) {
                            return Err(EngineError::Other(m));
                        }
                    }
                }
            }
        }
        edit(s, |cx| {
            let Some(src_sheet) = wb.sheet(sheet) else { return Ok(()) };
            let (h, w) = (src.height(), src.width());
            let dest = if dest.is_single() { RangeRef::new(dest.start, dest.start.offset_clamped(h as i64 - 1, w as i64 - 1)) } else { dest };
            // Whole rows or columns take a line format, as the ribbon's formatting commands give
            // them, instead of a style on each of their cells (a column alone has a million). The
            // line format comes from the first cell of the source pattern across the line; cells
            // already stored follow the pattern. Row heights and column widths stay as they are.
            let rows = dest.is_full_rows() && !dest.is_full_cols();
            let cols = dest.is_full_cols() && !dest.is_full_rows();
            let src_full = (rows && src.is_full_rows()) || (cols && src.is_full_cols());
            if rows || cols {
                let (first, src_first, n) = if rows { (dest.start.row, src.start.row, h) } else { (dest.start.col, src.start.col, w) };
                let lines = if rows { dest.start.row..=dest.end.row } else { dest.start.col..=dest.end.col };
                // Whole-column destinations paint every row of the column: the rows a filter
                // hides are left out of the per-cell pattern (and the pattern aligns by
                // visible-row index over this list), while a row hidden by hand counts like
                // a visible one — the `is_row_filtered` rule paste uses.
                let dest_rows: Vec<u32> = if cols {
                    match cx.wb.sheet(dest_sheet) {
                        Some(sh) => (dest.start.row..=dest.end.row).filter(|&row| !sh.is_row_filtered(row)).collect(),
                        None => (dest.start.row..=dest.end.row).collect(),
                    }
                } else {
                    Vec::new()
                };
                let mut vis_idx: u32 = 0;
                for line in lines {
                    if rows && cx.wb.sheet(dest_sheet).is_some_and(|sh| sh.is_row_filtered(line)) {
                        continue;
                    }
                    let sl = if rows { src_first + vis_idx % n } else { src_first + (line - first) % n };
                    vis_idx = vis_idx.saturating_add(1);
                    // The source cell for position `k` along the line.
                    let at = |k: u32| if rows { CellRef::new(sl, src.start.col + k % w) } else { CellRef::new(src.start.row + k % h, sl) };
                    let line_style = if src_full {
                        if rows { src_sheet.rows.get(&sl) } else { src_sheet.cols.get(&sl) }.and_then(|i| i.style)
                    } else {
                        Some(src_sheet.style_id(at(0)))
                    };
                    let line_style = line_style.map(|st| if same { st } else { cx.wb.styles.intern(wb.styles.get(st).clone()) });
                    let (dest_line, src_line) = if rows {
                        (RangeRef::rows(line, line), RangeRef::rows(sl, sl))
                    } else {
                        (RangeRef::cols(line, line), RangeRef::cols(sl, sl))
                    };
                    let mut cells: Vec<CellRef> =
                        cx.wb.sheet(dest_sheet).map(|sh| sh.cells.iter_range(dest_line).map(|(c, _)| c).collect()).unwrap_or_default();
                    if src_full {
                        cells.extend(
                            src_sheet
                                .cells
                                .iter_range(src_line)
                                .map(|(c, _)| if rows { CellRef::new(line, c.col) } else { CellRef::new(c.row, line) }),
                        );
                    }
                    if cols {
                        // A row format outranks a column format: the column's cells in formatted
                        // rows need a style of their own.
                        cells.extend(
                            cx.wb
                                .sheet(dest_sheet)
                                .into_iter()
                                .flat_map(|sh| sh.rows.iter().filter(|(_, i)| i.style.is_some()).map(|(r, _)| CellRef::new(r, line))),
                        );
                    }
                    let sh = cx.sheet_mut(dest_sheet)?;
                    // A whole column's band covers its filter-hidden rows too — the single
                    // column entry cannot spare them (Excel whole-column semantics), so the
                    // band is exempt from the hidden-row rule; the per-cell loop below still
                    // skips those rows. Whole rows need no exemption: the `continue` above
                    // never reaches here for a filter-hidden row.
                    (if rows { &mut sh.rows } else { &mut sh.cols }).entry(line).or_default().style = line_style;
                    for c in cells {
                        let sc = if rows {
                            at(c.col)
                        } else {
                            match dest_rows.binary_search(&c.row) {
                                Ok(vi) => CellRef::new(src.start.row + (vi as u32) % h, sl),
                                Err(_) => continue,
                            }
                        };
                        let st = src_sheet.style_id(sc);
                        let st = if same { st } else { cx.wb.styles.intern(wb.styles.get(st).clone()) };
                        cx.sheet_mut(dest_sheet)?.set_style(c, st);
                        cx.touch(dest_sheet, c);
                    }
                }
                *cx.sel = crate::Selection::range(dest);
                return Ok(());
            }
            // Rows a filter hides take no format (a row hidden by hand still does): the
            // pattern walks the visible destination rows in order, so the i-th visible
            // row takes the i-th pattern row, as paste's `dest_visible_rows` packs.
            let dest_rows: Vec<u32> = match cx.wb.sheet(dest_sheet) {
                Some(sh) => (dest.start.row..=dest.end.row).filter(|&row| !sh.is_row_filtered(row)).collect(),
                None => (dest.start.row..=dest.end.row).collect(),
            };
            let mut written: u64 = 0;
            'paint: for (vi, &dest_row) in dest_rows.iter().enumerate() {
                for col in dest.start.col..=dest.end.col {
                    if written >= 2_000_000 {
                        break 'paint;
                    }
                    written += 1;
                    let c = CellRef::new(dest_row, col);
                    let sc = CellRef::new(src.start.row + (vi as u32) % h, src.start.col + (col - dest.start.col) % w);
                    let st = src_sheet.style_id(sc);
                    let st = if same { st } else { cx.wb.styles.intern(wb.styles.get(st).clone()) };
                    cx.sheet_mut(dest_sheet)?.set_style(c, st);
                    cx.touch(dest_sheet, c);
                }
            }
            *cx.sel = crate::Selection::range(dest);
            Ok(())
        })?;
        if !sticky {
            s.format_painter = None;
        }
        return ok();
    }
    let sticky = bool_param(p, "sticky").unwrap_or(false);
    let d = s.doc()?;
    s.format_painter = Some((d.wb.clone(), d.wb.active_sheet, d.selection.current(), sticky));
    ok()
}

fn begin_edit(s: &mut Session, _: &Json) -> Result<Json> {
    s.ui_requests.push(crate::UiRequest::EditCell(None));
    ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A formula typed in the engine learns how a file spells it *when its shape is interned*: the
    /// `_xlfn.` table lives one crate above the model, so a shape interned without it would be saved
    /// under the model's own spelling — `XLOOKUP(...)` where Excel reads `_xlfn.XLOOKUP(...)` and
    /// repairs the file (SHAPE-SHARING.md §5.2 S3).
    #[test]
    fn a_typed_formula_knows_how_a_file_spells_it() {
        let mut s = Session::new();
        s.new_workbook();
        for (cell, input, rewrite) in
            [("A1", "=XLOOKUP(1,B:B,C:C)", true), ("A2", "=LET(x,1,x+1)", true), ("A3", "=B3*C3+D3", false), ("A4", "=SUM(B4:B9)", false)]
        {
            s.execute("cell.set", json!({"cell": cell, "input": input})).unwrap();
            let at = CellRef::parse(cell).unwrap();
            let sh = s.doc().unwrap().wb.active().unwrap();
            let f = sh.cells.get(at).and_then(|c| c.formula).expect("the formula is stored");
            // The syntax half the model can see, ORed with the file-format half only this crate can.
            let shape = f.shape().expect("a typed formula interns a shape");
            assert_eq!(shape.file_rewrite, rewrite, "{input}");
            assert_eq!(shape.print_at(at), f.text_at(at), "{input}");
        }
    }

    #[test]
    fn cell_set_takes_numbers_for_input_and_value() {
        // #697: a JSON number for `input` used to clear the cell instead of entering it.
        let mut s = Session::new();
        s.new_workbook();
        s.execute("cell.set", json!({"cell": "A1", "input": 123.5})).unwrap();
        s.execute("cell.set", json!({"cell": "A2", "value": 77})).unwrap();
        s.execute("cell.set", json!({"cell": "A3", "input": true})).unwrap();
        s.execute("cell.set", json!({"cell": "A4", "input": "=A1+A2"})).unwrap();
        let get = |s: &mut Session, a: &str| s.execute("cell.get", json!({"cell": a})).unwrap();
        assert_eq!(get(&mut s, "A1")["value"], json!(123.5));
        assert_eq!(get(&mut s, "A2")["value"], json!(77.0));
        assert_eq!(get(&mut s, "A3")["value"], json!(true));
        assert_eq!(get(&mut s, "A4")["value"], json!(200.5));
        assert!(s.execute("cell.set", json!({"cell": "A5"})).is_err());
    }

    #[test]
    fn legacy_array_entry() {
        let mut s = Session::new();
        s.new_workbook();
        s.execute("range.setValues", json!({"range": "B2", "values": [[1], [2]]})).unwrap();
        s.execute("cell.set", json!({"cell": "C4", "input": "old"})).unwrap();
        s.execute("selection.set", json!({"range": "C2:C4"})).unwrap();
        s.execute("cell.set", json!({"cell": "C2", "input": "=B2:B3*2", "array": true})).unwrap();
        let get = |s: &mut Session, a: &str| s.execute("cell.get", json!({"cell": a})).unwrap();
        assert_eq!(get(&mut s, "C3")["value"], json!(4.0));
        // Past the result Excel shows #N/A; the old content of the range is replaced.
        assert_eq!(get(&mut s, "C4")["text"], "#N/A");
        let bar = s.doc().unwrap().wb.active().unwrap().cell(CellRef::parse("C2").unwrap()).map(|c| c.bar_text_at(CellRef::parse("C2").unwrap()));
        assert_eq!(bar.as_deref(), Some("{=B2:B3*2}"));
    }

    #[test]
    fn an_array_entered_outside_the_selection_covers_only_its_cell() {
        // Found by the command-sequence fuzzer: the array took the selection's range even with
        // `cell` elsewhere (or on another sheet), so its formula sat outside its own range and the
        // selected cells were wiped.
        let mut s = Session::new();
        s.new_workbook();
        s.execute("cell.set", json!({"cell": "K20", "input": "keep"})).unwrap();
        s.execute("selection.set", json!({"range": "K20:K22"})).unwrap();
        s.execute("cell.set", json!({"cell": "H5", "input": "=1+1", "array": true})).unwrap();
        let sh = s.doc().unwrap().wb.active().unwrap();
        let f = sh.cell(CellRef::parse("H5").unwrap()).and_then(|c| c.formula.clone()).unwrap();
        assert_eq!(f.array.as_deref().copied(), RangeRef::parse("H5"));
        assert_eq!(sh.value(CellRef::parse("K20").unwrap()), Value::text("keep"));
    }

    #[test]
    fn wildcards() {
        assert!(wildcard("hello", "h*o"));
        assert!(wildcard("hello", "h?llo"));
        assert!(!wildcard("hello", "h?lo"));
        assert!(wildcard("a*b", "a~*b"));
        assert!(!wildcard("axb", "a~*b"));
        assert!(wildcard("", "*"));
    }

    #[test]
    fn tsv() {
        assert_eq!(parse_tsv("a\tb\n1\t2\n"), vec![vec!["a", "b"], vec!["1", "2"]]);
        assert_eq!(parse_tsv("\"x\ty\"\tz"), vec![vec!["x\ty", "z"]]);
        assert_eq!(parse_tsv("\"he said \"\"hi\"\"\""), vec![vec!["he said \"hi\""]]);
    }

    #[test]
    fn paste_special_operations_keep_text_errors_and_formulas() {
        let mut s = Session::new();
        s.new_workbook();
        s.execute(
            "range.setValues",
            json!({"range": "A1", "values": [["'123", "Total", "=NA()", "=B3*2", 5], [1, null, null, null, null], [null, 4, null, null, null]]}),
        )
        .unwrap();
        let get = |s: &mut Session, a: &str| s.execute("cell.get", json!({"cell": a})).unwrap();
        assert_eq!(get(&mut s, "A1")["value"], "123");
        s.execute("edit.copy", json!({"range": "A2"})).unwrap();
        s.execute("selection.set", json!({"range": "A1:E1"})).unwrap();
        s.execute("edit.pasteSpecial", json!({"what": "values", "operation": "multiply"})).unwrap();
        assert_eq!(get(&mut s, "A1")["value"], json!(123.0));
        assert_eq!(get(&mut s, "B1")["value"], "Total");
        assert_eq!(get(&mut s, "C1")["value"]["error"], "#N/A");
        assert_eq!(get(&mut s, "D1")["formula"], "=(B3*2)*1");
        assert_eq!(get(&mut s, "D1")["value"], json!(8.0));
        assert_eq!(get(&mut s, "E1")["value"], json!(5.0));
    }

    #[test]
    fn cut_paste_that_overflows_the_grid_moves_nothing() {
        // #997: the source was emptied first and the cells that fell off the grid were skipped.
        let mut s = Session::new();
        s.new_workbook();
        s.execute("range.setValues", json!({"range": "A1", "values": [[1], [2]]})).unwrap();
        let get = |s: &mut Session, a: &str| s.execute("cell.get", json!({"cell": a})).unwrap();
        s.execute("edit.cut", json!({"range": "A1:A2"})).unwrap();
        // Transposed, the 2 rows become 2 columns and the second one is past XFD.
        assert!(s.execute("edit.pasteSpecial", json!({"what": "all", "transpose": true, "at": "XFD1"})).is_err());
        assert_eq!(get(&mut s, "A1")["value"], json!(1.0));
        assert_eq!(get(&mut s, "A2")["value"], json!(2.0));
        // Not transposed, the second row would be past the last row.
        assert!(s.execute("edit.pasteSpecial", json!({"what": "all", "at": "A1048576"})).is_err());
        assert_eq!(get(&mut s, "A1")["value"], json!(1.0));
        assert_eq!(get(&mut s, "A2")["value"], json!(2.0));
        // Not transposed it still fits in column XFD.
        s.execute("edit.pasteSpecial", json!({"what": "all", "at": "XFD1"})).unwrap();
        assert_eq!(get(&mut s, "XFD1")["value"], json!(1.0));
        assert_eq!(get(&mut s, "XFD2")["value"], json!(2.0));
    }

    #[test]
    fn replace_case_insensitive() {
        assert_eq!(replace_ci("Apple apple APPLE", "apple", "pear"), "pear pear pear");
    }

    /// Moving a block that spans every column the sheet stores takes the rows whole — and leaves
    /// behind exactly what the rows did not hold.
    #[test]
    fn a_move_of_whole_rows_leaves_nothing_behind() {
        let mut s = Session::new();
        s.new_workbook();
        s.execute("range.setValues", json!({"range": "A1:C3", "values": [[1, 2, 3], [4, 5, 6], [7, 8, 9]]})).unwrap();
        let get = |s: &mut Session, a: &str| s.execute("cell.get", json!({"cell": a})).unwrap()["value"].clone();
        s.execute("range.move", json!({"range": "A1:C2", "to": "E5"})).unwrap();
        for a in ["A1", "B1", "C1", "A2", "B2", "C2"] {
            assert_eq!(get(&mut s, a), Json::Null, "{a} was moved away");
        }
        assert_eq!(get(&mut s, "E5"), json!(1.0));
        assert_eq!(get(&mut s, "G6"), json!(6.0));
        assert_eq!(get(&mut s, "A3"), json!(7.0), "the row below the block stays");
        assert_eq!(get(&mut s, "C3"), json!(9.0));
    }

    /// A move onto cells the source does not cover still asks — and the cells it asks about are the
    /// ones outside the overlap, not the whole destination.
    #[test]
    fn a_move_onto_data_asks_before_replacing_it() {
        let mut s = Session::new();
        s.new_workbook();
        s.execute("range.setValues", json!({"range": "A1:C2", "values": [[1, 2, 3], [4, 5, 6]]})).unwrap();
        s.execute("cell.set", json!({"cell": "A3", "input": "busy"})).unwrap();
        assert!(s.execute("range.move", json!({"range": "A1:C2", "to": "A3"})).is_err(), "no overlap at all");
        // B2:D3 covers B2:C2 of the source; D2 and row 3 are the cells that differ.
        s.execute("cell.set", json!({"cell": "D2", "input": "busy"})).unwrap();
        assert!(s.execute("range.move", json!({"range": "A1:C2", "to": "B2"})).is_err(), "a cell beside the overlap");
        s.execute("cell.set", json!({"cell": "D2", "input": ""})).unwrap();
        s.execute("range.move", json!({"range": "A1:C2", "to": "B2", "overwrite": true})).unwrap();
        let get = |s: &mut Session, a: &str| s.execute("cell.get", json!({"cell": a})).unwrap()["value"].clone();
        assert_eq!(get(&mut s, "B2"), json!(1.0));
        assert_eq!(get(&mut s, "D3"), json!(6.0));
        assert_eq!(get(&mut s, "A3"), json!("busy"), "the row outside the move stays");
    }

    /// A three-by-three sheet with three `x` cells, laid out so row order and column order disagree:
    /// row-major finds B1, A2, B3; column-major finds A2, B1, B3.
    fn three_x() -> Session {
        let mut s = Session::new();
        s.new_workbook();
        s.execute("range.setValues", json!({"range": "A1:C3", "values": [["a", "x", "b"], ["x", "c", "d"], ["e", "x", "f"]]})).unwrap();
        s
    }

    /// Find Next answers with the first match after the active cell, wraps to the top when there is
    /// none, and walks rows first — or columns first when `byColumns` asks for it.
    #[test]
    fn find_walks_in_scan_order_and_wraps() {
        let mut s = three_x();
        let at = |s: &mut Session, p: Json| s.execute("edit.find", p).unwrap()["cell"].as_str().unwrap_or_default().to_string();
        let cursor = |s: &mut Session, a: &str| s.execute("selection.set", json!({"range": a})).unwrap();
        for (from, want) in [("A1", "B1"), ("B1", "A2"), ("C3", "B1"), ("B3", "B1")] {
            cursor(&mut s, from);
            assert_eq!(at(&mut s, json!({"what": "x"})), want, "row-major from {from}");
        }
        for (from, want) in [("A1", "A2"), ("B1", "B3"), ("C1", "A2")] {
            cursor(&mut s, from);
            assert_eq!(at(&mut s, json!({"what": "x", "byColumns": true})), want, "column-major from {from}");
        }
    }

    /// `all` still collects every match, in scan order.
    #[test]
    fn find_all_collects_every_match_in_scan_order() {
        let mut s = three_x();
        let cells = |s: &mut Session, by_cols: bool| -> Vec<String> {
            let r = s.execute("edit.find", json!({"what": "x", "all": true, "byColumns": by_cols})).unwrap();
            assert_eq!(r["count"], 3);
            r["results"].as_array().map(|a| a.iter().filter_map(|x| x["cell"].as_str().map(str::to_string)).collect()).unwrap_or_default()
        };
        assert_eq!(cells(&mut s, false), ["B1", "A2", "B3"]);
        assert_eq!(cells(&mut s, true), ["A2", "B1", "B3"]);
    }

    /// Within a workbook the search starts at the active sheet and wraps round the sheets.
    #[test]
    fn find_wraps_round_the_workbook() {
        let mut s = Session::new();
        s.new_workbook();
        s.execute("range.setValues", json!({"range": "A1", "values": [["here", "here"]]})).unwrap();
        s.execute("home.insertSheet", json!({"name": "Second"})).unwrap();
        s.execute("range.setValues", json!({"range": "A1", "values": [["here", "here"]]})).unwrap();
        let p = json!({"what": "here", "within": "workbook"});
        // The new sheet is the active one, so its B1 (after the active cell A1) is the first hit.
        assert_eq!(s.execute("edit.find", p.clone()).unwrap()["sheet"], json!(1), "the active sheet first");
        assert_eq!(s.execute("edit.find", p).unwrap()["sheet"], json!(0), "then the sheets before it");
    }

    /// What a cell is matched on is what it shows: a number format's literal counts, and so does a
    /// text section. The fast path that borrows a text value's own text must not skip either.
    #[test]
    fn find_matches_the_text_a_format_shows() {
        let mut s = Session::new();
        s.new_workbook();
        s.execute("cell.set", json!({"cell": "A1", "input": 5})).unwrap();
        s.execute("home.numberFormat", json!({"range": "A1", "code": "0\" units\""})).unwrap();
        s.execute("cell.set", json!({"cell": "A2", "input": "abc"})).unwrap();
        s.execute("home.numberFormat", json!({"range": "A2", "code": "0;0;0;\"text:\"@"})).unwrap();
        let find = |s: &mut Session, what: &str| -> String {
            s.execute("edit.find", json!({"what": what})).unwrap()["value"].as_str().unwrap_or_default().to_string()
        };
        assert_eq!(find(&mut s, "units"), "5 units");
        assert_eq!(find(&mut s, "text:abc"), "text:abc");
        assert_eq!(find(&mut s, "abc"), "text:abc", "a text section still holds the text");
    }

    #[test]
    fn replace_case_insensitive_keeps_text_when_folding_moves_boundaries() {
        // U+212A KELVIN SIGN folds to `k` (3→1 bytes) while U+0130 folds to `i` plus a
        // combining dot (2→3 bytes): the folded text is the same length but its byte positions
        // no longer line up with the original, and the old slicing dropped the tail.
        let mut s = Session::new();
        s.new_workbook();
        let text = "\u{212A}\u{0130}\u{0130}";
        s.execute("cell.set", json!({"cell": "A1", "input": text})).unwrap();
        s.execute("edit.replace", json!({"what": "k", "with": "x"})).unwrap();
        let sh = s.doc().unwrap().wb.active().unwrap();
        assert_eq!(sh.value(CellRef::new(0, 0)), Value::text(text));
    }
}
