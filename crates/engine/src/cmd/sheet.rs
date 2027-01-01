//! Worksheets and structure: insert/delete rows, columns and cells; sheet tabs.

use std::sync::Arc;

use cella_core::{CellRef, MAX_COLS, MAX_ROWS, RangeRef};
use cella_formula::adjust::{Axis, Edit};
use cella_model::{Anchor, AnchorMode, CfRule, Formula, Sheet, Visibility};
use serde_json::{Value as Json, json};

use super::*;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(
            "home.insertRows",
            "Insert Sheet Rows",
            ["Home", "Cells", "Insert"],
            Some("Ctrl+Shift+="),
            "{rows?: \"3:5\", count?}",
            has_doc,
            |s, p| insert_lines(s, p, Axis::Rows)
        ),
        cmd!(
            "home.insertColumns",
            "Insert Sheet Columns",
            ["Home", "Cells", "Insert"],
            Some("Ctrl+Shift+="),
            "{cols?: \"B:C\", count?}",
            has_doc,
            |s, p| insert_lines(s, p, Axis::Cols)
        ),
        cmd!("home.deleteRows", "Delete Sheet Rows", ["Home", "Cells", "Delete"], Some("Cmd+-"), "{rows?}", has_doc, |s, p| delete_lines(
            s,
            p,
            Axis::Rows
        )),
        cmd!("home.deleteColumns", "Delete Sheet Columns", ["Home", "Cells", "Delete"], Some("Cmd+-"), "{cols?}", has_doc, |s, p| delete_lines(
            s,
            p,
            Axis::Cols
        )),
        cmd!("sheet.moveColumns", "Move Columns", [], None, "{cols?: \"B:C\", before: zero-based column index}", has_doc, move_columns),
        cmd!("home.insertCells", "Insert Cells…", ["Home", "Cells", "Insert"], None, "{range?, shift: right|down|row|column}", has_doc, insert_cells),
        cmd!(
            "home.insertCopiedCells",
            "Insert Copied Cells",
            ["Home", "Cells", "Insert"],
            None,
            "{at?: \"B3\", shift?: down|right}: inserts the copied cells at `at` (the active cell) and pastes them there. Whole copied rows or columns insert whole rows or columns; other blocks shift the cells at `at` down (default) or right. A cut of whole rows or columns moves them (Insert Cut Cells)",
            has_clipboard,
            insert_copied_cells
        ),
        cmd!("home.deleteCells", "Delete Cells…", ["Home", "Cells", "Delete"], None, "{range?, shift: left|up|row|column}", has_doc, delete_cells),
        cmd!("home.insertSheet", "Insert Sheet", ["Home", "Cells", "Insert"], Some("Shift+F11"), "{name?, before?: index}", has_doc, insert_sheet),
        cmd!("home.deleteSheet", "Delete Sheet", ["Home", "Cells", "Delete"], None, "{sheet?}", has_doc, delete_sheet),
        cmd!("sheet.rename", "Rename Sheet", ["Home", "Cells", "Format"], None, "{sheet?, name}", has_doc, rename_sheet),
        cmd!(
            "sheet.move",
            "Move or Copy Sheet…",
            ["Home", "Cells", "Format"],
            None,
            "{sheet? | sheets?, to: index, copy?: bool}",
            has_doc,
            move_sheet
        ),
        cmd!("sheet.tabColor", "Tab Color", ["Home", "Cells", "Format"], None, "{sheet? | sheets?, color: \"#FF0000\"|\"none\"}", has_doc, tab_color),
        cmd!("sheet.hide", "Hide Sheet", ["Home", "Cells", "Format", "Hide & Unhide"], None, "{sheet?}", has_doc, hide_sheet),
        cmd!("sheet.unhide", "Unhide Sheet…", ["Home", "Cells", "Format", "Hide & Unhide"], None, "{sheet}", has_doc, unhide_sheet),
        cmd!(noundo "sheet.activate", "Activate Sheet", [], None, "{sheet: index | name}", has_doc, activate),
        cmd!(noundo "sheet.next", "Next Sheet", [], Some("Ctrl+PageDown"), "{}", has_doc, |s, _| step_sheet(s, 1)),
        cmd!(noundo "sheet.previous", "Previous Sheet", [], Some("Ctrl+PageUp"), "{}", has_doc, |s, _| step_sheet(s, -1)),
    ]
}

fn lines(s: &Session, p: &Json, axis: Axis) -> Result<(u32, u32)> {
    let key = if axis == Axis::Rows { "rows" } else { "cols" };
    let r = match str_param(p, key).or_else(|| str_param(p, "range")) {
        Some(t) => parse_lines(t).ok_or_else(|| bad(key, format!("not a range: {t}")))?,
        None => s.doc()?.selection.current(),
    };
    let (a, b) = if axis == Axis::Rows { (r.start.row, r.end.row) } else { (r.start.col, r.end.col) };
    let count = u32_param(p, "count").unwrap_or(b - a + 1).max(1);
    Ok((a, count))
}

/// Bottom-right line of an anchor (the `to` marker of a two-cell anchor) and the offset of that
/// corner inside it, in points. Measured against `sh`'s current geometry.
fn anchor_corner(sh: &Sheet, a: &Anchor) -> (u32, u32, f32, f32) {
    let x2 = sh.col_left(a.cell.col) + a.dx as f64 + a.width.max(0.0) as f64;
    let y2 = sh.row_top(a.cell.row) + a.dy as f64 + a.height.max(0.0) as f64;
    let tc = sh.col_at(x2);
    let tr = sh.row_at(y2);
    (tc, tr, (x2 - sh.col_left(tc)) as f32, (y2 - sh.row_top(tr)) as f32)
}

/// Repositions one floating object's anchor for a structural insert/delete, honouring its
/// [`AnchorMode`]: absolute objects ("Don't move or size with cells") stay put; "move but don't
/// size" follows its cell and keeps its size; "move and size" is re-fitted to the lines it lands
/// on. `corner` is the pre-edit bottom-right line/offset (from [`anchor_corner`]); a line deleted
/// out from under an edge collapses that edge onto `at`. `sh` is the post-edit grid, used to
/// measure the re-fitted size.
fn shift_anchor(sh: &Sheet, a: Anchor, corner: (u32, u32, f32, f32), axis: Axis, at: u32, map_line: &impl Fn(u32) -> Option<u32>) -> Anchor {
    if a.mode == AnchorMode::Absolute {
        return a;
    }
    let main = if axis == Axis::Rows { a.cell.row } else { a.cell.col };
    // A deleted anchor line collapses onto the line that takes its place.
    let nmain = map_line(main).unwrap_or(at);
    let (nr, nc) = if axis == Axis::Rows { (nmain, a.cell.col) } else { (a.cell.row, nmain) };
    if a.mode == AnchorMode::MoveOnly {
        return Anchor { cell: CellRef::new(nr, nc), ..a };
    }
    // Move and size: re-fit to the lines the object lands on. A far edge whose line was deleted
    // collapses onto the near cell, shrinking the object.
    let (tc, tr, tdx, tdy) = corner;
    let far = if axis == Axis::Rows { tr } else { tc };
    let nfar = map_line(far).unwrap_or(nmain);
    let (nbr, nbc) = if axis == Axis::Rows { (nfar, tc) } else { (tr, nfar) };
    let x1 = sh.col_left(nc) + a.dx as f64;
    let y1 = sh.row_top(nr) + a.dy as f64;
    let xn = sh.col_left(nbc) + tdx as f64;
    let yn = sh.row_top(nbr) + tdy as f64;
    Anchor { cell: CellRef::new(nr, nc), dx: a.dx, dy: a.dy, width: (xn - x1).max(0.0) as f32, height: (yn - y1).max(0.0) as f32, mode: a.mode }
}

/// Shifts everything that has a position on the sheet for an insert/delete.
fn shift_sheet_features(sh: &mut Sheet, axis: Axis, at: u32, count: u32, insert: bool) {
    let map_line = |v: u32| -> Option<u32> {
        if insert {
            if v >= at { v.checked_add(count) } else { Some(v) }
        } else if v < at {
            Some(v)
        } else if v >= at + count {
            Some(v - count)
        } else {
            None
        }
    };
    let e = if insert { Edit::Insert { axis, at, count } } else { Edit::Delete { axis, at, count } };
    let map_range = |r: RangeRef| map_range(r, &e);
    let map_cell = |c: CellRef| -> Option<CellRef> {
        match axis {
            Axis::Rows => map_line(c.row).map(|r| CellRef::new(r, c.col)),
            Axis::Cols => map_line(c.col).map(|x| CellRef::new(c.row, x)),
        }
    };
    // Floating objects: snapshot their bottom-right corners against the pre-shift geometry, so a
    // re-fit after the shift measures against the grid the object actually lands on.
    let obj_corners: Vec<(u32, u32, f32, f32)> = sh
        .charts
        .iter()
        .map(|o| &o.anchor)
        .chain(sh.images.iter().map(|o| &o.anchor))
        .chain(sh.shapes.iter().map(|o| &o.anchor))
        .chain(sh.equations.iter().map(|o| &o.anchor))
        .map(|a| anchor_corner(sh, a))
        .collect();
    // Line info. The entries live under physical ids now, so a structural edit only moves the
    // logical→physical runs; the deleted lines' entries are dropped by `delete_lines`.
    {
        let lines = if axis == Axis::Rows { &mut sh.rows } else { &mut sh.cols };
        if insert {
            lines.insert_lines(at, count);
        } else {
            lines.delete_lines(at, count);
        }
    }
    // A filter's hidden rows are a bitmap over logical rows, not entries of that map, so they move
    // with it. Without this the rows below an insert stay hidden one row early, the line info the
    // filter parked comes back on the wrong row, and the file saves rows hidden at indices the
    // model disagrees with (the command-sequence fuzzer's "rows differ after reload").
    if axis == Axis::Rows {
        if insert {
            sh.filter_hidden.insert_rows(at, count);
        } else {
            sh.filter_hidden.delete_rows(at, count);
        }
    }
    sh.merges = sh.merges.iter().filter_map(|m| map_range(*m)).filter(|m| !m.is_single()).collect();
    // Rule formulas are written for the first cell of their sqref (conditional formats are
    // evaluated from there, validations likewise), so they move with that anchor while the
    // sqref itself moves: a relative part by the anchor's movement, an absolute part by the
    // edit itself. See `adjust_rule_text`.
    let host = sh.name.clone();
    for cf in sh.cond_formats.iter_mut() {
        let old_start = cf.ranges.first().map(|r| r.start);
        cf.ranges = cf.ranges.iter().filter_map(|r| map_range(*r)).collect();
        let new_start = cf.ranges.first().map(|r| r.start);
        if let (Some(old), Some(new)) = (old_start, new_start) {
            let delta = anchor_delta(old, new, axis);
            adjust_cf_formula(&mut cf.rule, &host, &e, axis, delta);
        }
    }
    for er in sh.edit_ranges.iter_mut() {
        er.ranges = er.ranges.iter().filter_map(|r| map_range(*r)).collect();
    }
    sh.edit_ranges.retain(|er| !er.ranges.is_empty());
    sh.cond_formats.retain(|cf| !cf.ranges.is_empty());
    for dv in sh.validations.iter_mut() {
        let old_start = dv.ranges.first().map(|r| r.start);
        dv.ranges = dv.ranges.iter().filter_map(|r| map_range(*r)).collect();
        let new_start = dv.ranges.first().map(|r| r.start);
        if let (Some(old), Some(new)) = (old_start, new_start) {
            let delta = anchor_delta(old, new, axis);
            adjust_dv_formula(dv, &host, &e, axis, delta);
        }
    }
    sh.validations.retain(|dv| !dv.ranges.is_empty());
    for t in sh.tables.iter_mut() {
        if let Some(r) = map_range(t.range) {
            if axis == Axis::Cols {
                shift_table_columns(t, at, count, insert);
            }
            t.range = r;
        } else {
            t.range = RangeRef::default();
        }
    }
    sh.tables.retain(|t| t.range != RangeRef::default() && !t.columns.is_empty());
    if let Some(af) = sh.autofilter.as_mut() {
        match map_range(af.range) {
            Some(r) => af.range = r,
            None => sh.autofilter = None,
        }
    }
    sh.cell_pictures =
        std::mem::take(&mut sh.cell_pictures).into_iter().filter_map(|(c, v)| map_cell(c).filter(CellRef::is_valid).map(|c| (c, v))).collect();
    sh.comments = std::mem::take(&mut sh.comments).into_iter().filter_map(|(c, v)| map_cell(c).map(|c| (c, v))).collect();
    sh.hyperlinks = std::mem::take(&mut sh.hyperlinks).into_iter().filter_map(|(c, v)| map_cell(c).map(|c| (c, v))).collect();
    sh.rich_texts = std::mem::take(&mut sh.rich_texts).into_iter().filter_map(|(c, v)| map_cell(c).map(|c| (c, v))).collect();
    sh.external_caches = std::mem::take(&mut sh.external_caches).into_iter().filter_map(|(c, v)| map_cell(c).map(|c| (c, v))).collect();
    // Floating objects follow their anchor lines per their [`AnchorMode`]. Corners were snapshotted
    // as charts ++ images ++ shapes ++ equations, matching the four slices below. New anchors are
    // computed against the post-shift grid first (the re-fit needs its sizes), then written back.
    let anchored = |ui: usize, a: Anchor| -> Anchor { obj_corners.get(ui).map_or(a, |&corner| shift_anchor(sh, a, corner, axis, at, &map_line)) };
    let new_charts: Vec<Anchor> = sh.charts.iter().enumerate().map(|(i, o)| anchored(i, o.anchor)).collect();
    let new_images: Vec<Anchor> = sh.images.iter().enumerate().map(|(i, o)| anchored(new_charts.len() + i, o.anchor)).collect();
    let base = new_charts.len() + new_images.len();
    let new_shapes: Vec<Anchor> = sh.shapes.iter().enumerate().map(|(i, o)| anchored(base + i, o.anchor)).collect();
    let base = base + new_shapes.len();
    let new_equations: Vec<Anchor> = sh.equations.iter().enumerate().map(|(i, o)| anchored(base + i, o.anchor)).collect();
    for (o, a) in sh.charts.iter_mut().zip(new_charts) {
        o.anchor = a;
    }
    for (o, a) in sh.images.iter_mut().zip(new_images) {
        o.anchor = a;
    }
    for (o, a) in sh.shapes.iter_mut().zip(new_shapes) {
        o.anchor = a;
    }
    for (o, a) in sh.equations.iter_mut().zip(new_equations) {
        o.anchor = a;
    }
    for sp in sh.sparklines.iter_mut() {
        if let Some(c) = map_cell(sp.cell) {
            sp.cell = c;
        }
    }
    if let Some(pa) = sh.print.print_area {
        sh.print.print_area = map_range(pa);
    }
    // PivotTables follow their report cells. A deleted anchor line collapses onto the line that
    // takes its place; a report deleted entirely has no last area until the next refresh.
    for pt in sh.pivots.iter_mut() {
        pt.anchor = map_cell(pt.anchor).unwrap_or_else(|| match axis {
            Axis::Rows => CellRef::new(at, pt.anchor.col),
            Axis::Cols => CellRef::new(pt.anchor.row, at),
        });
        pt.last_range = pt.last_range.and_then(map_range);
    }
    // Last, because the filter ranges just moved: a delete shrinks what a filter covers, and the
    // rows below moving up can land a filtered row on a table's totals row (or past its last data
    // row). Such a row is not filtered by anything any more, and keeping it would write it as a
    // hand-hidden row — not what the model holds, so the file would not reopen identical.
    let ranges = sh.filter_row_ranges();
    sh.filter_hidden.retain(|row| ranges.iter().any(|(a, b)| row >= *a && row <= *b));
}

/// How far a rule's anchor (the first cell of its sqref) moved on `axis`.
fn anchor_delta(old: CellRef, new: CellRef, axis: Axis) -> i64 {
    match axis {
        Axis::Rows => i64::from(new.row) - i64::from(old.row),
        Axis::Cols => i64::from(new.col) - i64::from(old.col),
    }
}

/// The formula-bearing fields of a conditional-format rule, rewritten for `e` (see
/// [`adjust_rule_text`]): the expression formula and the CellIs thresholds, which are
/// likewise written for the sqref's first cell.
fn adjust_cf_formula(rule: &mut CfRule, host: &str, e: &Edit, axis: Axis, delta: i64) {
    match rule {
        CfRule::Expression { formula, .. } => {
            let fixed = adjust_rule_text(formula, host, e, axis, delta);
            *formula = fixed;
        }
        CfRule::CellIs { a, b, .. } => {
            let fixed = adjust_rule_text(a, host, e, axis, delta);
            *a = fixed;
            let fixed_b = b.as_deref().map(|v| adjust_rule_text(v, host, e, axis, delta));
            *b = fixed_b;
        }
        _ => {}
    }
}

/// A validation's `f1`/`f2`, rewritten for `e` (see [`adjust_rule_text`]): a custom formula,
/// a list source range or a bound that names cells, written for the sqref's first cell.
/// Constants and literal lists are left exactly as they are by `adjust_rule_text`.
fn adjust_dv_formula(dv: &mut cella_model::Validation, host: &str, e: &Edit, axis: Axis, delta: i64) {
    let fixed = adjust_rule_text(&dv.f1, host, e, axis, delta);
    dv.f1 = fixed;
    let fixed_f2 = dv.f2.as_deref().map(|v| adjust_rule_text(v, host, e, axis, delta));
    dv.f2 = fixed_f2;
}

/// Rewrites one rule formula for a structural edit `e` on sheet `host`, whose sqref anchor
/// moved by `delta` on `axis`. A rule formula is written for its anchor cell: at every other
/// cell of the sqref its relative parts shift by that cell's offset from the anchor, so a
/// relative part moves by the anchor's movement and an absolute part by the edit itself (the
/// movement [`cella_formula::adjust::adjust`] gives a cell formula) — deleting the anchor's
/// own line therefore re-bases the relative parts on the line that takes its place instead of
/// turning them `#REF!`, while an absolute part on a deleted line still goes `#REF!` with the
/// cell. Text that does not parse, and formulas the edit leaves alone (constants, literal
/// lists), keep their exact text.
fn adjust_rule_text(text: &str, host: &str, e: &Edit, axis: Axis, delta: i64) -> String {
    let (prefix, body) = match text.strip_prefix('=') {
        Some(rest) => ("=", rest),
        None => ("", text),
    };
    let Ok(expr) = cella_formula::parse(body) else {
        return text.to_string();
    };
    let before = cella_formula::print(&expr);
    let adjusted = expr.map(&mut |x| match x {
        cella_formula::Expr::Ref(r) if rule_ref_on_sheet(&r, host) => match adjust_rule_ref(&r, host, e, axis, delta) {
            Some(kind) => cella_formula::Expr::Ref(cella_formula::Reference { sheet: r.sheet, kind }),
            None => cella_formula::Expr::Error(cella_core::CellError::Ref),
        },
        other => other,
    });
    let after = cella_formula::print(&adjusted);
    if after == before { text.to_string() } else { format!("{prefix}{after}") }
}

/// Whether `r`, in a formula living on sheet `host`, points into `host` itself.
fn rule_ref_on_sheet(r: &cella_formula::Reference, host: &str) -> bool {
    match &r.sheet {
        cella_formula::SheetSel::Current => true,
        cella_formula::SheetSel::Named(name) => name.eq_ignore_ascii_case(host),
        _ => false,
    }
}

/// One reference of a rule formula after `e`: absolute parts take the structural movement
/// `adjust` gives them, relative parts the anchor's movement `delta` (via `shift_relative`).
/// `None` when the part the edit decides leaves the sheet.
fn adjust_rule_ref(r: &cella_formula::Reference, host: &str, e: &Edit, axis: Axis, delta: i64) -> Option<cella_formula::RefKind> {
    use cella_formula::RefKind;
    let structural = match cella_formula::adjust::adjust(cella_formula::Expr::Ref(r.clone()), host, host, e) {
        cella_formula::Expr::Ref(s) => Some(s.kind),
        _ => None,
    };
    let (dr, dc) = match axis {
        Axis::Rows => (delta, 0),
        Axis::Cols => (0, delta),
    };
    let shifted = match cella_formula::adjust::shift_relative(cella_formula::Expr::Ref(r.clone()), dr, dc) {
        cella_formula::Expr::Ref(s) => Some(s.kind),
        _ => None,
    };
    // The part on the edited axis: absolute from the structural movement, relative from the anchor's.
    let part = |abs: bool, structural_v: Option<i32>, shifted_v: Option<i32>| if abs { structural_v } else { shifted_v };
    let cell_kind = |kind: &Option<RefKind>| match kind {
        Some(RefKind::Cell(a)) => Some(*a),
        _ => None,
    };
    let range_kind = |kind: &Option<RefKind>| match kind {
        Some(RefKind::Range(a, b)) => Some((*a, *b)),
        _ => None,
    };
    let lines_kind = |kind: &Option<RefKind>, rows: bool| match kind {
        Some(RefKind::Rows(a, _, b, _)) if rows => Some((*a, *b)),
        Some(RefKind::Cols(a, _, b, _)) if !rows => Some((*a, *b)),
        _ => None,
    };
    match &r.kind {
        RefKind::Cell(a) => {
            let v = part(axis_abs(a, axis), cell_kind(&structural).map(|s| axis_val(&s, axis)), cell_kind(&shifted).map(|s| axis_val(&s, axis)))?;
            Some(RefKind::Cell(set_axis_val(*a, axis, v)))
        }
        RefKind::Range(a, b) => {
            let s_range = range_kind(&structural);
            let sh_range = range_kind(&shifted);
            let va = part(axis_abs(a, axis), s_range.map(|(s, _)| axis_val(&s, axis)), sh_range.map(|(s, _)| axis_val(&s, axis)))?;
            let vb = part(axis_abs(b, axis), s_range.map(|(_, s)| axis_val(&s, axis)), sh_range.map(|(_, s)| axis_val(&s, axis)))?;
            Some(RefKind::Range(set_axis_val(*a, axis, va), set_axis_val(*b, axis, vb)))
        }
        RefKind::Rows(r0, a0, r1, a1) if axis == Axis::Rows => {
            let s_lines = lines_kind(&structural, true);
            let sh_lines = lines_kind(&shifted, true);
            Some(RefKind::Rows(
                part(*a0, s_lines.map(|(v, _)| v), sh_lines.map(|(v, _)| v))?,
                *a0,
                part(*a1, s_lines.map(|(_, v)| v), sh_lines.map(|(_, v)| v))?,
                *a1,
            ))
        }
        RefKind::Cols(c0, a0, c1, a1) if axis == Axis::Cols => {
            let s_lines = lines_kind(&structural, false);
            let sh_lines = lines_kind(&shifted, false);
            Some(RefKind::Cols(
                part(*a0, s_lines.map(|(v, _)| v), sh_lines.map(|(v, _)| v))?,
                *a0,
                part(*a1, s_lines.map(|(_, v)| v), sh_lines.map(|(_, v)| v))?,
                *a1,
            ))
        }
        RefKind::Rows(..) | RefKind::Cols(..) => Some(r.kind.clone()),
    }
}

/// The coordinate and `$` flag of one reference end on `axis`.
fn axis_val(a: &cella_formula::Anchor, axis: Axis) -> i32 {
    match axis {
        Axis::Rows => a.row,
        Axis::Cols => a.col,
    }
}

fn axis_abs(a: &cella_formula::Anchor, axis: Axis) -> bool {
    match axis {
        Axis::Rows => a.row_abs,
        Axis::Cols => a.col_abs,
    }
}

fn set_axis_val(mut a: cella_formula::Anchor, axis: Axis, v: i32) -> cella_formula::Anchor {
    match axis {
        Axis::Rows => a.row = v,
        Axis::Cols => a.col = v,
    }
    a
}

/// Rewrites every formula reference (and chart series) for a structural edit on `target`.
pub(super) fn rewrite(wb: &mut cella_model::Workbook, target: &str, e: &Edit) {
    super::edit::rewrite_all_formulas(wb, target, e);
    rewrite_objects(wb, |expr, host| cella_formula::adjust::adjust(expr, host, target, e));
}

/// [`rewrite`] for a **batch** of one-line row inserts run as one edit (`data.subtotal`): the
/// formulas move by the batch's step map, and so do the objects that spell a range.
pub(super) fn rewrite_inserts(wb: &mut cella_model::Workbook, target: &str, at: &[u32]) {
    super::edit::rewrite_all_formulas_inserts(wb, target, at);
    rewrite_objects(wb, |expr, host| cella_formula::adjust::adjust_inserts(expr, host, target, Axis::Rows, at));
}

/// The chart series, sparklines and PivotTable sources of every sheet, their ranges moved by
/// `adjust`.
fn rewrite_objects(wb: &mut cella_model::Workbook, adjust: impl Fn(cella_formula::Expr, &str) -> cella_formula::Expr) {
    for si in 0..wb.sheets.len() {
        let host = wb.sheets.get(si).map(|s| s.name.clone()).unwrap_or_default();
        let Some(sh) = wb.sheet_mut(si) else { continue };
        let fix = |text: &str| -> String {
            match cella_formula::parse(text) {
                Ok(expr) => cella_formula::print(&adjust(expr, &host)),
                Err(_) => text.to_string(),
            }
        };
        for ch in sh.charts.iter_mut() {
            // The source block moves with its cells; one that was deleted is dropped.
            ch.source = ch.source.as_deref().map(fix).filter(|s| !s.contains("#REF!"));
            for se in ch.series.iter_mut() {
                se.values = fix(&se.values);
                se.categories = se.categories.as_deref().map(fix);
                se.name = se.name.as_deref().map(fix);
            }
        }
        for sp in sh.sparklines.iter_mut() {
            sp.source = fix(&sp.source);
        }
        // PivotTable sources (a range, table or defined name) are only rewritten when the edit
        // moves them, so table and name sources keep their text.
        for pt in sh.pivots.iter_mut() {
            let body = pt.source.trim().trim_start_matches('=');
            if let Ok(expr) = cella_formula::parse(body) {
                let before = cella_formula::print(&expr);
                let after = cella_formula::print(&adjust(expr, &host));
                if after != before {
                    pt.source = after;
                }
            }
        }
    }
}

/// Inserting or deleting cells moves the copied block away from the stored source range, so, like
/// Excel, it cancels copy/cut mode for this workbook (a later paste would take the wrong cells).
pub(super) fn cancel_copy_mode(s: &mut Session) {
    let uid = s.doc().map(|d| d.uid).ok();
    if s.clipboard.as_ref().is_some_and(|c| Some(c.doc_uid) == uid) {
        s.clipboard = None;
    }
}

fn insert_lines(s: &mut Session, p: &Json, axis: Axis) -> Result<Json> {
    let key = if axis == Axis::Rows { "rows" } else { "cols" };
    let cmd = if axis == Axis::Rows { "home.insertRows" } else { "home.insertColumns" };
    let limit = if axis == Axis::Rows { MAX_ROWS } else { MAX_COLS };
    // The areas to insert at, `(first line, count)`, last line first so inserting one never
    // shifts a later one's coordinates — the same reverse order `delete_areas` uses. Three
    // sources: an explicit `count` keeps the single `lines()` area it always meant; an
    // explicit comma list (`"B:B,D:D"`, the form the UI's insert-to-the-right builds for
    // several areas) inserts at every listed span, each span's own width; and with no
    // explicit lines at all the selection's areas are the targets (Excel: every selected
    // area gets that many blank lines above/left of it), merged and reversed by
    // `delete_areas`.
    let areas: Vec<(u32, u32)> = if u32_param(p, "count").is_some() {
        vec![lines(s, p, axis)?]
    } else if let Some(t) = str_param(p, key).or_else(|| str_param(p, "range")) {
        if t.contains(',') {
            let mut spans: Vec<(u32, u32)> = t
                .split(',')
                .map(|part| {
                    let r = parse_lines(part).ok_or_else(|| bad(key, format!("not a range: {part}")))?;
                    let (a, b) = if axis == Axis::Rows { (r.start.row, r.end.row) } else { (r.start.col, r.end.col) };
                    let (lo, hi) = (a.min(b), a.max(b));
                    Ok((lo, hi.saturating_sub(lo).saturating_add(1)))
                })
                .collect::<Result<_>>()?;
            spans.sort_unstable_by_key(|y| std::cmp::Reverse(y.0));
            spans
        } else {
            vec![lines(s, p, axis)?]
        }
    } else {
        let areas = delete_areas(s, p, axis)?;
        if areas.is_empty() { vec![lines(s, p, axis)?] } else { areas }
    };
    for &(at, count) in &areas {
        if at.checked_add(count).is_none_or(|end| end > limit) {
            return Err(bad(cmd, "the inserted lines would extend past the end of the worksheet"));
        }
        check_lines_protection(s, p, axis, at, count, true)?;
    }
    let sheet = target_sheet(s, p)?;
    // Refuse to push data off the sheet: the last used line moves by every inserted line at
    // or above it.
    if let Some(u) = s.doc()?.wb.sheet(sheet).and_then(|sh| sh.used_range()) {
        let last = if axis == Axis::Rows { u.end.row } else { u.end.col };
        let pushed: u64 = areas.iter().filter(|&&(at, _)| at <= last).map(|&(_, count)| count as u64).sum();
        if pushed > 0 && last as u64 + pushed >= limit as u64 {
            return Err(EngineError::Other("To prevent possible loss of data, Excel cannot shift nonblank cells off of the worksheet.".into()));
        }
    }
    // One edit for every area: `commit` clones the workbook and only installs it when the
    // closure returns Ok, so a failure part-way leaves nothing inserted.
    let out = edit(s, |cx| {
        let name = cx.wb.sheet(sheet).map(|s| s.name.clone()).unwrap_or_default();
        cx.protection_checked = true;
        cx.materialise_bands(sheet);
        for (at, count) in areas {
            {
                let sh = cx.sheet_mut(sheet)?;
                match axis {
                    Axis::Rows => sh.cells.shift_rows(at, count as i64),
                    Axis::Cols => sh.cells.shift_cols(at, count as i64),
                }
                shift_sheet_features(sh, axis, at, count, true);
                // New lines take the format of the line before (Excel's "Format Same As
                // Above"). Areas run last-first, so the line above each insert still holds
                // its pre-edit contents when it is read.
                if at > 0 {
                    let prev = if axis == Axis::Rows { sh.rows.get(&(at - 1)).copied() } else { sh.cols.get(&(at - 1)).copied() };
                    if let Some(info) = prev {
                        let info = cella_model::LineInfo { hidden: false, outline: 0, collapsed: false, ..info };
                        let map = if axis == Axis::Rows { &mut sh.rows } else { &mut sh.cols };
                        map.insert_range(at, count, &info);
                    }
                }
            }
            rewrite(&mut cx.wb, &name, &Edit::Insert { axis, at, count });
        }
        cx.structural = true;
        Ok(Json::Null)
    })?;
    cancel_copy_mode(s);
    Ok(out)
}

/// Opens one blank row before each index of `at` (ascending) on `sheet`, inside the caller's own
/// commit: the same movement of features and line info as `home.insertRows`, done for a whole
/// batch so the workbook is copied, rewritten and recalculated **once** (`data.subtotal`).
///
/// The inserts run from the bottom up, so every index is in the coordinates the sheet had before
/// the batch: the j-th (ascending) lands at `at[j] + j`, which is where the caller writes its rows.
pub(super) fn insert_rows_at(cx: &mut Ctx, sheet: usize, at: &[u32]) -> Result<()> {
    for &line in at.iter().rev() {
        let sh = cx.sheet_mut(sheet)?;
        sh.cells.shift_rows(line, 1);
        shift_sheet_features(sh, Axis::Rows, line, 1, true);
        // New lines take the format of the line before (Excel's "Format Same As Above"). The line
        // above is untouched: the batch runs downwards from the last insert.
        if line > 0
            && let Some(info) = sh.rows.get(&(line - 1)).copied()
        {
            let info = cella_model::LineInfo { hidden: false, outline: 0, collapsed: false, ..info };
            sh.rows.insert_range(line, 1, &info);
        }
    }
    Ok(())
}

/// The areas a line delete/insert targets as `(first line, count)`, merged and sorted from the
/// last line to the first so deleting one never shifts the next. A comma-separated list
/// (`"3:3,7:8"`) or a multi-area selection yields several; `count` forces the single-area form.
fn delete_areas(s: &Session, p: &Json, axis: Axis) -> Result<Vec<(u32, u32)>> {
    let key = if axis == Axis::Rows { "rows" } else { "cols" };
    let spans: Vec<(u32, u32)> = if u32_param(p, "count").is_some() {
        let (at, count) = lines(s, p, axis)?;
        let limit = if axis == Axis::Rows { MAX_ROWS } else { MAX_COLS };
        // Deleting past the last line only removes up to the end of the worksheet.
        let count = count.min(limit.saturating_sub(at)).max(1);
        vec![(at, at.saturating_add(count - 1))]
    } else if let Some(t) = str_param(p, key).or_else(|| str_param(p, "range")) {
        t.split(',')
            .map(|part| {
                let r = parse_lines(part).ok_or_else(|| bad(key, format!("not a range: {part}")))?;
                Ok(if axis == Axis::Rows { (r.start.row, r.end.row) } else { (r.start.col, r.end.col) })
            })
            .collect::<Result<_>>()?
    } else {
        s.doc()?.selection.ranges.iter().map(|r| if axis == Axis::Rows { (r.start.row, r.end.row) } else { (r.start.col, r.end.col) }).collect()
    };
    let mut spans: Vec<(u32, u32)> = spans.into_iter().map(|(a, b)| (a.min(b), a.max(b))).collect();
    spans.sort_unstable();
    let mut merged: Vec<(u32, u32)> = Vec::new();
    for (a, b) in spans {
        match merged.last_mut() {
            Some(last) if a <= last.1.saturating_add(1) => last.1 = last.1.max(b),
            _ => merged.push((a, b)),
        }
    }
    Ok(merged.into_iter().rev().map(|(a, b)| (a, b - a + 1)).collect())
}

/// Visible `(first row, count)` segments inside `lo..=hi`: rows a filter hides are left out,
/// rows hidden by hand stay in (the `is_row_filtered` rule clear and fill use).
fn visible_row_segments(sh: &Sheet, lo: u32, hi: u32) -> Vec<(u32, u32)> {
    super::edit::visible_ranges(sh, &[RangeRef::rows(lo, hi)]).iter().map(|r| (r.start.row, r.height())).collect()
}

/// Whether any row in `lo..=hi` is hidden by a filter. The scan stays inside the filter
/// bodies, so a tall span costs the body, not the span.
fn filtered_row_in(sh: &Sheet, lo: u32, hi: u32) -> bool {
    sh.filter_row_ranges().iter().any(|&(a, b)| {
        let (lo, hi) = (a.max(lo), b.min(hi));
        lo <= hi && (lo..=hi).any(|row| sh.is_row_filtered(row))
    })
}

fn delete_lines(s: &mut Session, p: &Json, axis: Axis) -> Result<Json> {
    // A delete named by its lines (`rows`, `count`, `range`) is a physical delete of exactly
    // those lines — the caller named them, hidden or not. A delete taken from the selection
    // is the ribbon/menu gesture on a filtered list, where the selection rectangle spans
    // rows nobody can see: only its visible rows are deleted, one visible segment at a time,
    // so a filter-hidden row is never removed and the rows below it (hidden rows included)
    // move up whole, contents and hidden state together.
    let key = if axis == Axis::Rows { "rows" } else { "cols" };
    let explicit = u32_param(p, "count").is_some() || str_param(p, key).is_some() || str_param(p, "range").is_some();
    delete_lines_visible(s, p, axis, !explicit)
}

fn delete_lines_visible(s: &mut Session, p: &Json, axis: Axis, visible_only: bool) -> Result<Json> {
    let areas = delete_areas(s, p, axis)?;
    let sheet = target_sheet(s, p)?;
    let areas = if visible_only && axis == Axis::Rows {
        let mut out: Vec<(u32, u32)> = Vec::new();
        match s.doc()?.wb.sheet(sheet) {
            Some(sh) => {
                // Areas arrive last-first and each area's segments go last-first too, so a
                // deletion never moves a segment still to be deleted.
                for &(at, count) in &areas {
                    let end = at.saturating_add(count - 1).min(MAX_ROWS - 1);
                    let mut segments = visible_row_segments(sh, at, end);
                    segments.reverse();
                    out.extend(segments);
                }
                out
            }
            None => areas,
        }
    } else {
        areas
    };
    for &(at, count) in &areas {
        check_lines_protection(s, p, axis, at, count, false)?;
    }
    let out = edit(s, |cx| {
        let name = cx.wb.sheet(sheet).map(|s| s.name.clone()).unwrap_or_default();
        cx.protection_checked = true;
        cx.materialise_bands(sheet);
        // Last area first, so the earlier ones keep their positions.
        for (at, count) in areas {
            {
                let sh = cx.sheet_mut(sheet)?;
                let block = match axis {
                    Axis::Rows => RangeRef::rows(at, (at + count - 1).min(MAX_ROWS - 1)),
                    Axis::Cols => RangeRef::cols(at, (at + count - 1).min(MAX_COLS - 1)),
                };
                sh.take_cells(block);
                match axis {
                    Axis::Rows => sh.cells.shift_rows(at + count, -(count as i64)),
                    Axis::Cols => sh.cells.shift_cols(at + count, -(count as i64)),
                }
                shift_sheet_features(sh, axis, at, count, false);
            }
            rewrite(&mut cx.wb, &name, &Edit::Delete { axis, at, count });
        }
        cx.structural = true;
        Ok(Json::Null)
    })?;
    cancel_copy_mode(s);
    Ok(out)
}

/// Reorders a contiguous block of whole columns without replacing the destination columns.
/// `before` is a boundary in the original sheet: moving B:C before E produces A,D,B,C,E.
fn move_columns(s: &mut Session, p: &Json) -> Result<Json> {
    let (from, count) = lines(s, p, Axis::Cols)?;
    let before = u32_param(p, "before").ok_or_else(|| bad("sheet.moveColumns", "missing `before`"))?;
    let end =
        from.checked_add(count).filter(|end| *end <= MAX_COLS).ok_or_else(|| bad("sheet.moveColumns", "source columns are outside the worksheet"))?;
    if before >= MAX_COLS || before.checked_add(count).is_none_or(|end| end > MAX_COLS) {
        return Err(bad("sheet.moveColumns", "destination columns are outside the worksheet"));
    }
    if (from..=end).contains(&before) {
        return Ok(json!({"cols": RangeRef::cols(from, end.saturating_sub(1)).a1()}));
    }
    let sheet = target_sheet(s, p)?;
    if let Some(u) = s.doc()?.wb.sheet(sheet).and_then(|sh| sh.used_range())
        && u.end.col >= before
        && u.end.col as u64 + count as u64 >= MAX_COLS as u64
    {
        return Err(EngineError::Other("To prevent possible loss of data, columns cannot be shifted off of the worksheet.".into()));
    }
    check_lines_protection(s, &json!({"cols": RangeRef::cols(before, before).a1()}), Axis::Cols, before, count, true)?;
    check_lines_protection(s, &json!({"cols": RangeRef::cols(from, end - 1).a1()}), Axis::Cols, from, count, false)?;

    let moved_from = if before <= from { from + count } else { from };
    if moved_from.checked_add(count).is_none_or(|end| end > MAX_COLS) {
        return Err(bad("sheet.moveColumns", "the move is too close to the worksheet boundary"));
    }
    let destination = before;
    let delete_at = moved_from;
    let final_start = if before > from { before - count } else { before };
    let active_row = s.doc()?.selection.active.row;
    let source = RangeRef::cols(moved_from, moved_from + count - 1);
    let out = edit(s, |cx| {
        let name = cx.wb.sheet(sheet).map(|sh| sh.name.clone()).unwrap_or_default();
        cx.protection_checked = true;
        cx.materialise_bands(sheet);

        {
            let sh = cx.sheet_mut(sheet)?;
            sh.cells.shift_cols(before, count as i64);
            shift_sheet_features(sh, Axis::Cols, before, count, true);
        }
        rewrite(&mut cx.wb, &name, &Edit::Insert { axis: Axis::Cols, at: before, count });

        let mut touched = Vec::new();
        {
            let sh = cx.sheet_mut(sheet)?;
            let pictures: Vec<_> =
                sh.cell_pictures.iter().filter(|(cell, _)| source.contains(**cell)).map(|(cell, picture)| (*cell, picture.clone())).collect();
            let cells = sh.take_cells(source);
            let moved_lines: Vec<_> = (0..count).filter_map(|offset| sh.cols.remove(&(moved_from + offset)).map(|info| (offset, info))).collect();
            let movement = Edit::Move { from: source, to_row: 0, to_col: destination };
            shift_cell_features(sh, &movement);
            for object in sh
                .charts
                .iter_mut()
                .map(|o| &mut o.anchor)
                .chain(sh.images.iter_mut().map(|o| &mut o.anchor))
                .chain(sh.shapes.iter_mut().map(|o| &mut o.anchor))
            {
                if object.mode != AnchorMode::Absolute && (moved_from..moved_from + count).contains(&object.cell.col) {
                    object.cell.col = destination + (object.cell.col - moved_from);
                }
            }
            // A formula's shape is a cache of (text, position), so the one a moved cell carries
            // does not resolve at the destination -- a formula that lands left of every cell it
            // reads clamps there, and the cell holds no text at all (it showed #REF!, saved as an
            // empty formula and the round trip read another cell's, gaps §6). Intern the tree the
            // cell reads at the source at the destination, which is the re-basing a cut does.
            let mut shapes = cella_formula::ShapeTable::default();
            for (cell, mut value) in cells {
                let dest = CellRef::new(cell.row, destination + (cell.col - moved_from));
                let rebased = value.formula.as_ref().and_then(|f| {
                    let e = f.expr_at(cell)?;
                    let rewrite = cella_xlsx::needs_file_rewrite(&e);
                    let mut nf = Formula::from_expr_at(e, dest, &mut shapes, rewrite);
                    nf.array = f.array.clone();
                    nf.dynamic = f.dynamic;
                    Some(std::sync::Arc::new(nf))
                });
                if rebased.is_some() {
                    value.formula = rebased;
                }
                sh.cells.set(dest, value);
                touched.extend([cell, dest]);
            }
            for (cell, picture) in pictures {
                let dest = CellRef::new(cell.row, destination + (cell.col - moved_from));
                sh.cell_pictures.insert(dest, picture);
            }
            for (offset, info) in moved_lines {
                sh.cols.insert(destination + offset, info);
            }
        }
        for cell in touched {
            cx.touch(sheet, cell);
        }
        rewrite(&mut cx.wb, &name, &Edit::Move { from: source, to_row: 0, to_col: destination });

        {
            let sh = cx.sheet_mut(sheet)?;
            sh.cells.shift_cols(delete_at + count, -(count as i64));
            shift_sheet_features(sh, Axis::Cols, delete_at, count, false);
        }
        rewrite(&mut cx.wb, &name, &Edit::Delete { axis: Axis::Cols, at: delete_at, count });
        *cx.sel = crate::Selection {
            active: CellRef::new(active_row, final_start),
            anchor: CellRef::new(active_row, final_start),
            ranges: vec![RangeRef::cols(final_start, final_start + count - 1)],
        };
        cx.structural = true;
        Ok(json!({"cols": RangeRef::cols(final_start, final_start + count - 1).a1()}))
    })?;
    cancel_copy_mode(s);
    Ok(out)
}

fn insert_cells(s: &mut Session, p: &Json) -> Result<Json> {
    let shift = str_param(p, "shift").unwrap_or("down");
    let r = target_range(s, p)?;
    match shift {
        "row" | "entireRow" => return insert_lines(s, &json!({"rows": format!("{}:{}", r.start.row + 1, r.end.row + 1)}), Axis::Rows),
        "column" | "entireColumn" => return insert_lines(s, &json!({"cols": RangeRef::cols(r.start.col, r.end.col).a1()}), Axis::Cols),
        _ => {}
    }
    let e = Edit::InsertCells { axis: if shift == "right" { Axis::Cols } else { Axis::Rows }, range: r };
    let sheet = target_sheet(s, p)?;
    if let Some(sh) = s.doc()?.wb.sheet(sheet) {
        check_table_shift(sh, &e)?;
        if cuts_a_merge(sh, &e) {
            return Err(EngineError::Other("Cannot change part of a merged cell.".into()));
        }
        // Refuse to push data off the sheet: cells in the last `width`/`height` positions would be dropped.
        let doomed = if shift == "right" {
            RangeRef::new(CellRef::new(r.start.row, r.start.col.max(MAX_COLS.saturating_sub(r.width()))), CellRef::new(r.end.row, MAX_COLS - 1))
        } else {
            RangeRef::new(CellRef::new(r.start.row.max(MAX_ROWS.saturating_sub(r.height())), r.start.col), CellRef::new(MAX_ROWS - 1, r.end.col))
        };
        if sh.cells.iter_range(doomed).any(|(_, x)| x.formula.is_some() || !x.value.is_empty()) {
            return Err(EngineError::Other("To prevent possible loss of data, Excel cannot shift nonblank cells off of the worksheet.".into()));
        }
        // Shifting down moves every stored cell below the selection down by the selection's
        // physical height. If a filter-hidden row sits at or below the selection (inside
        // the used range), that move would push a visible cell onto the hidden row and the
        // hidden row's own cell off its place — there is no segment split that keeps both,
        // because the donors have to cross the hidden rows. Refuse rather than misalign
        // silently; inserting whole rows (above) is the way to add cells to a filtered
        // list. Shifting right never crosses a row, so it is segmented per visible row
        // below instead.
        if shift != "right" {
            let used_end = sh.used_range().map_or(r.end.row, |u| u.end.row);
            if used_end >= r.start.row && filtered_row_in(sh, r.start.row, used_end) {
                return Err(EngineError::Other(
                    "Cannot shift cells down through rows hidden by a filter. Insert the whole rows instead, or clear the filter first.".into(),
                ));
            }
        }
    }
    let right = shift == "right";
    let out = edit(s, |cx| {
        let name = cx.wb.sheet(sheet).map(|s| s.name.clone()).unwrap_or_default();
        cx.materialise_bands(sheet);
        // Shift right runs per visible row segment: a filter-hidden row keeps its cells
        // exactly where they are, and each visible row shifts within itself. With no
        // filtered row in the range this is the single original segment.
        let segments: Vec<RangeRef> = if right {
            match cx.wb.sheet(sheet) {
                Some(sh) => visible_row_segments(sh, r.start.row, r.end.row)
                    .into_iter()
                    .map(|(at, count)| RangeRef::new(CellRef::new(at, r.start.col), CellRef::new(at + count - 1, r.end.col)))
                    .collect(),
                None => vec![r],
            }
        } else {
            vec![r]
        };
        for seg in &segments {
            let seg_e = Edit::InsertCells { axis: if right { Axis::Cols } else { Axis::Rows }, range: *seg };
            {
                let sh = cx.sheet_mut(sheet)?;
                if right {
                    sh.cells.shift_cols_in_rows(seg.start.row, seg.end.row, seg.start.col, seg.width() as i64);
                } else {
                    sh.cells.shift_rows_in_cols(r.start.col, r.end.col, r.start.row, r.height() as i64);
                }
                shift_cell_features(sh, &seg_e);
            }
            rewrite(&mut cx.wb, &name, &seg_e);
        }
        cx.structural = true;
        Ok(Json::Null)
    })?;
    cancel_copy_mode(s);
    Ok(out)
}

fn delete_cells(s: &mut Session, p: &Json) -> Result<Json> {
    let shift = str_param(p, "shift").unwrap_or("up");
    let r = target_range(s, p)?;
    match shift {
        // The range the user selected in the dialog is a selection, not a physical line
        // delete: visible segments only, as in `delete_lines` on a selection.
        "row" | "entireRow" => {
            return delete_lines_visible(s, &json!({"rows": format!("{}:{}", r.start.row + 1, r.end.row + 1)}), Axis::Rows, true);
        }
        "column" | "entireColumn" => return delete_lines(s, &json!({"cols": RangeRef::cols(r.start.col, r.end.col).a1()}), Axis::Cols),
        _ => {}
    }
    let e = Edit::DeleteCells { axis: if shift == "left" { Axis::Cols } else { Axis::Rows }, range: r };
    let sheet = target_sheet(s, p)?;
    if let Some(sh) = s.doc()?.wb.sheet(sheet) {
        check_table_shift(sh, &e)?;
        if cuts_a_merge(sh, &e) {
            return Err(EngineError::Other("Cannot change part of a merged cell.".into()));
        }
        // Shifting up moves every stored cell below the selection up by the selection's
        // physical height. If a filter-hidden row sits at or below the selection (inside
        // the used range), that move would land a visible cell on the hidden row and the
        // hidden row's own cell on a visible one — there is no segment split that keeps
        // both, because the donors have to cross the hidden rows. Refuse rather than
        // misalign silently; deleting whole visible rows (above) is the way to remove
        // cells from a filtered list. Shifting left never crosses a row, so it is
        // segmented per visible row below instead.
        if shift != "left" {
            let used_end = sh.used_range().map_or(r.end.row, |u| u.end.row);
            if used_end >= r.start.row && filtered_row_in(sh, r.start.row, used_end) {
                return Err(EngineError::Other(
                    "Cannot shift cells up through rows hidden by a filter. Delete the whole visible rows instead, or clear the filter first.".into(),
                ));
            }
        }
    }
    let left = shift == "left";
    let out = edit(s, |cx| {
        let name = cx.wb.sheet(sheet).map(|s| s.name.clone()).unwrap_or_default();
        cx.materialise_bands(sheet);
        // Shift left runs per visible row segment: a filter-hidden row keeps its cells
        // exactly where they are, and each visible row shifts within itself. With no
        // filtered row in the range this is the single original segment.
        let segments: Vec<RangeRef> = if left {
            match cx.wb.sheet(sheet) {
                Some(sh) => visible_row_segments(sh, r.start.row, r.end.row)
                    .into_iter()
                    .map(|(at, count)| RangeRef::new(CellRef::new(at, r.start.col), CellRef::new(at + count - 1, r.end.col)))
                    .collect(),
                None => vec![r],
            }
        } else {
            vec![r]
        };
        for seg in &segments {
            let seg_e = Edit::DeleteCells { axis: if left { Axis::Cols } else { Axis::Rows }, range: *seg };
            {
                let sh = cx.sheet_mut(sheet)?;
                sh.take_cells(*seg);
                if left {
                    sh.cells.shift_cols_in_rows(seg.start.row, seg.end.row, seg.end.col + 1, -(seg.width() as i64));
                } else {
                    sh.cells.shift_rows_in_cols(r.start.col, r.end.col, r.end.row + 1, -(r.height() as i64));
                }
                shift_cell_features(sh, &seg_e);
            }
            // References into the deleted cells become #REF!; the rest move.
            rewrite(&mut cx.wb, &name, &seg_e);
        }
        cx.structural = true;
        Ok(Json::Null)
    })?;
    cancel_copy_mode(s);
    Ok(out)
}

/// Insert Copied Cells / Insert Cut Cells: makes room at the destination, then pastes (or, for a
/// cut, moves) the clipboard there, as one undo step.
fn insert_copied_cells(s: &mut Session, p: &Json) -> Result<Json> {
    let Some(clip) = s.clipboard.clone() else { return Err(EngineError::Other("Nothing to paste.".into())) };
    let sheet = target_sheet(s, p)?;
    let d = s.doc()?;
    let at = cell_param_on(s, p, "at", sheet)?.unwrap_or(d.selection.current().start);
    let shift = str_param(p, "shift").unwrap_or("down");
    if shift != "down" && shift != "right" {
        return Err(bad("home.insertCopiedCells", format!("unknown `shift`: {shift} (down or right)")));
    }
    let sel = clip.selected;
    let rows = sel.is_full_rows();
    let cols = sel.is_full_cols();
    if rows && cols {
        return Err(EngineError::Other("The copy area is the whole sheet; there is no room to insert it.".into()));
    }
    let same_doc = d.uid == clip.doc_uid;
    let cut = clip.cut && same_doc;
    if cut && !rows && !cols {
        return Err(EngineError::Other("Insert Cut Cells works on whole rows or columns; cut whole rows or columns, or use Paste.".into()));
    }
    // A moved block can't be inserted inside itself.
    if cut && clip.sheet == sheet {
        let inside = if rows { at.row > sel.start.row && at.row <= sel.end.row } else { at.col > sel.start.col && at.col <= sel.end.col };
        if inside {
            return Err(EngineError::Other("The cut rows or columns can't be inserted inside themselves.".into()));
        }
    }
    let revision = d.revision;
    let before = (d.wb.clone(), d.selection.clone());
    let result = insert_copied_steps(s, &clip, sheet, at, shift, cut);
    let d = s.doc_mut()?;
    // The nested steps collapse into this command's single undo step.
    for _ in 0..d.revision.saturating_sub(revision) {
        d.undo.pop();
    }
    match result {
        Ok((final_range, out)) => {
            d.selection = crate::Selection { active: final_range.start, anchor: final_range.start, ranges: vec![final_range] };
            // Like inserting cells, this ends copy mode (the copied block may have moved).
            cancel_copy_mode(s);
            Ok(out)
        }
        Err(e) => {
            d.wb = before.0;
            d.selection = before.1;
            d.calc.rebuild(&d.wb);
            s.clipboard = Some(clip);
            Err(e)
        }
    }
}

fn insert_copied_steps(s: &mut Session, clip: &crate::Clipboard, sheet: usize, at: CellRef, shift: &str, cut: bool) -> Result<(RangeRef, Json)> {
    let sel = clip.selected;
    let rows = sel.is_full_rows();
    let cols = sel.is_full_cols();
    // Where the copied block's top-left lands, relative to the (untrimmed) copied lines.
    let (inserted, paste_at) = if rows {
        let h = sel.height();
        let start = at.row;
        let r = format!("{}:{}", start as u64 + 1, start as u64 + h as u64);
        s.execute("home.insertRows", json!({"rows": r, "sheet": sheet}))?;
        let dr = clip.range.start.row.saturating_sub(sel.start.row);
        (RangeRef::rows(start, start.saturating_add(h - 1).min(MAX_ROWS - 1)), CellRef::new(start.saturating_add(dr), clip.range.start.col))
    } else if cols {
        let w = sel.width();
        let start = at.col;
        let end = start.saturating_add(w - 1).min(MAX_COLS - 1);
        s.execute("home.insertColumns", json!({"cols": RangeRef::cols(start, end).a1(), "sheet": sheet}))?;
        let dc = clip.range.start.col.saturating_sub(sel.start.col);
        (RangeRef::cols(start, end), CellRef::new(clip.range.start.row, start.saturating_add(dc)))
    } else {
        let end = at
            .offset(clip.range.height() as i64 - 1, clip.range.width() as i64 - 1)
            .ok_or_else(|| EngineError::Other("The copied cells don't fit on the sheet at this position.".into()))?;
        let block = RangeRef::new(at, end);
        s.execute("home.insertCells", json!({"range": block.a1(), "shift": shift, "sheet": sheet}))?;
        (block, at)
    };
    // Inserting ended copy mode; bring the clipboard back for the paste. A cut reads the live
    // workbook, so it follows the source if the insert pushed it along.
    let mut clip = clip.clone();
    if cut {
        let pushed = clip.sheet == sheet && if rows { sel.start.row >= at.row } else { sel.start.col >= at.col };
        if pushed {
            let (dr, dc) = if rows { (inserted.height() as i64, 0) } else { (0, inserted.width() as i64) };
            clip.range = RangeRef::new(clip.range.start.offset_clamped(dr, dc), clip.range.end.offset_clamped(dr, dc));
            clip.selected = RangeRef::new(sel.start.offset_clamped(dr, dc), sel.end.offset_clamped(dr, dc));
        }
        clip.wb = s.doc()?.wb.clone();
    }
    let source_lines = clip.selected;
    s.clipboard = Some(clip.clone());
    let out = s.execute("edit.pasteSpecial", json!({"what": "all", "at": paste_at.a1(), "sheet": sheet}))?;
    if !cut {
        return Ok((inserted, out));
    }
    // Close the gap the moved lines left behind.
    let (removed, before_dest) = if rows {
        s.execute(
            "home.deleteRows",
            json!({"rows": format!("{}:{}", source_lines.start.row as u64 + 1, source_lines.end.row as u64 + 1), "sheet": clip.sheet}),
        )?;
        (source_lines.height(), clip.sheet == sheet && source_lines.start.row < inserted.start.row)
    } else {
        s.execute("home.deleteColumns", json!({"cols": RangeRef::cols(source_lines.start.col, source_lines.end.col).a1(), "sheet": clip.sheet}))?;
        (source_lines.width(), clip.sheet == sheet && source_lines.start.col < inserted.start.col)
    };
    let moved = if before_dest {
        let (dr, dc) = if rows { (-(removed as i64), 0) } else { (0, -(removed as i64)) };
        RangeRef::new(inserted.start.offset_clamped(dr, dc), inserted.end.offset_clamped(dr, dc))
    } else {
        inserted
    };
    Ok((moved, out))
}

fn insert_sheet(s: &mut Session, p: &Json) -> Result<Json> {
    if s.doc()?.wb.protected_structure {
        return Err(EngineError::Other("The workbook is protected and cannot be changed.".into()));
    }
    let name = match str_param(p, "name") {
        Some(n) => n.to_string(),
        None => s.doc()?.wb.next_sheet_name(),
    };
    s.doc()?.wb.check_sheet_name(&name, None).map_err(EngineError::Other)?;
    let d = s.doc_mut()?;
    let before = p.get("before").and_then(Json::as_u64).map(|v| v as usize);
    let idx = edit_doc(d, |cx| {
        // Excel inserts before the active sheet; the "+" button appends after it.
        let at = before.unwrap_or(cx.wb.active_sheet + 1).min(cx.wb.sheets.len());
        cx.wb.sheets.insert(at, Arc::new(Sheet::new(name.clone())));
        // Names scoped to later sheets shift.
        for n in cx.wb.names.iter_mut() {
            if let Some(sc) = n.scope.as_mut()
                && *sc >= at
            {
                *sc += 1;
            }
        }
        cx.wb.active_sheet = at;
        *cx.sel = crate::Selection::default();
        cx.structural = true;
        Ok(at)
    })?;
    d.sheet_selections.insert(idx.min(d.sheet_selections.len()), crate::Selection::default());
    Ok(json!({"index": idx, "name": name}))
}

fn edit_doc<R>(d: &mut crate::DocState, f: impl FnOnce(&mut Ctx) -> Result<R>) -> Result<R> {
    super::commit(d, f)
}

/// Removes sheet `i` from the workbook model, the way Delete Sheet does: formulas anywhere that
/// name it become `#REF!`, the names scoped to it go, later scopes shift down, and the active
/// sheet moves back. The caller resets the selection, sets `structural` and drops the sheet's own
/// saved selection. A chart sheet is removed with it: deleting a chart sheet deletes its chart.
pub(crate) fn drop_sheet(cx: &mut Ctx, i: usize) {
    let Some(sheet) = cx.wb.sheet(i) else { return };
    let name = sheet.name.clone();
    let order: Vec<String> = cx.wb.sheets.iter().map(|s| s.name.clone()).collect();
    cx.wb.sheets.remove(i);
    // Every formula that names the sheet becomes `#REF!`, rewritten one shape at a time (S5 of
    // `plan/SHAPE-SHARING.md`): a 3-D span shrinks to its neighbour by the tab order, which no
    // cell's position decides.
    super::edit::rewrite_shapes(&mut cx.wb, |_, e| Some(cella_formula::adjust::delete_sheet(e, &name, &order)));
    cx.wb.names.retain(|n| n.scope != Some(i));
    for n in cx.wb.names.iter_mut() {
        if let Some(sc) = n.scope.as_mut()
            && *sc > i
        {
            *sc -= 1;
        }
        // Names referring to the sheet become #REF!.
        if let Ok(e) = cella_formula::parse_name(&n.formula) {
            let ne = cella_formula::adjust::delete_sheet(e.clone(), &name, &order);
            if ne != e {
                n.formula = cella_formula::print(&ne);
            }
        }
    }
    if cx.wb.active_sheet >= cx.wb.sheets.len() || cx.wb.active_sheet > i {
        cx.wb.active_sheet = cx.wb.active_sheet.saturating_sub(1).min(cx.wb.sheets.len().saturating_sub(1));
    }
}

/// Sheet protection for inserting or deleting rows/columns: the protection must allow it, and
/// deleted lines must not hold locked cells.
pub(super) fn check_lines_protection(s: &Session, p: &Json, axis: Axis, at: u32, count: u32, insert: bool) -> Result<()> {
    let sheet = target_sheet(s, p)?;
    let wb = &s.doc()?.wb;
    let Some(sh) = wb.sheet(sheet) else { return Ok(()) };
    let Some(pr) = &sh.protection else { return Ok(()) };
    let allowed = match (axis, insert) {
        (Axis::Rows, true) => pr.insert_rows,
        (Axis::Rows, false) => pr.delete_rows,
        (Axis::Cols, true) => pr.insert_columns,
        (Axis::Cols, false) => pr.delete_columns,
    };
    let locked = |st: cella_model::StyleId| wb.styles.get(st).protection.locked;
    let refuse = || EngineError::Other(PROTECTED.into());
    if !allowed {
        return Err(refuse());
    }
    if insert {
        return Ok(());
    }
    let end = at.saturating_add(count - 1).min(if axis == Axis::Rows { MAX_ROWS - 1 } else { MAX_COLS - 1 });
    let infos = if axis == Axis::Rows { &sh.rows } else { &sh.cols };
    if (at..=end).any(|i| locked(infos.get(&i).and_then(|x| x.style).unwrap_or_default())) {
        return Err(refuse());
    }
    let block = if axis == Axis::Rows { RangeRef::rows(at, end) } else { RangeRef::cols(at, end) };
    if sh.cells.iter_range(block).any(|(_, cell)| locked(cell.style)) {
        return Err(refuse());
    }
    Ok(())
}

/// The sheets a command acts on: every entry of `sheets` when given (index or name), else the one
/// `sheet` the parameters name, else the active sheet. Duplicates collapse.
fn target_sheets(s: &Session, p: &Json, cmd: &str) -> Result<Vec<usize>> {
    let Some(list) = p.get("sheets").and_then(|v| v.as_array()) else {
        return Ok(vec![target_any_sheet(s, p)?]);
    };
    if list.is_empty() {
        return Err(bad(cmd, "`sheets` names no sheet"));
    }
    let wb = &s.doc()?.wb;
    let mut out: Vec<usize> = Vec::new();
    for v in list {
        let i = match (v.as_u64(), v.as_str()) {
            (Some(n), _) => usize::try_from(n).unwrap_or(usize::MAX),
            (None, Some(name)) => wb.sheets.iter().position(|sh| sh.name == name).unwrap_or(usize::MAX),
            (None, None) => usize::MAX,
        };
        if i >= wb.sheets.len() {
            return Err(bad(cmd, "a sheet in `sheets` does not exist"));
        }
        if !out.contains(&i) {
            out.push(i);
        }
    }
    Ok(out)
}

fn delete_sheet(s: &mut Session, p: &Json) -> Result<Json> {
    let targets = target_sheets(s, p, "home.deleteSheet")?;
    let d = s.doc()?;
    if d.wb.protected_structure {
        return Err(EngineError::Other("The workbook is protected and cannot be changed.".into()));
    }
    let visible = d.wb.sheets.iter().filter(|s| s.visibility == Visibility::Visible).count();
    let going = targets.iter().filter(|i| d.wb.sheets.get(**i).is_some_and(|s| s.visibility == Visibility::Visible)).count();
    if visible <= going {
        return Err(EngineError::Other("A workbook must contain at least one visible worksheet.".into()));
    }
    // Highest index first: dropping one sheet renumbers the sheets after it.
    let order: Vec<usize> = {
        let mut o = targets;
        o.sort_unstable_by(|a, b| b.cmp(a));
        o
    };
    let d = s.doc_mut()?;
    edit_doc(d, |cx| {
        for i in &order {
            drop_sheet(cx, *i);
        }
        *cx.sel = crate::Selection::default();
        cx.structural = true;
        Ok(())
    })?;
    for i in &order {
        if *i < d.sheet_selections.len() {
            d.sheet_selections.remove(*i);
        }
    }
    ok()
}

fn rename_sheet(s: &mut Session, p: &Json) -> Result<Json> {
    if s.doc()?.wb.protected_structure {
        return Err(EngineError::Other("The workbook is protected and cannot be changed.".into()));
    }
    let i = target_any_sheet(s, p)?;
    let Some(name) = str_param(p, "name").map(|n| n.trim().to_string()) else { return Err(bad("sheet.rename", "missing `name`")) };
    s.doc()?.wb.check_sheet_name(&name, Some(i)).map_err(EngineError::Other)?;
    let old_name = s.doc()?.wb.sheet(i).map(|s| s.name.clone()).unwrap_or_default();
    edit(s, |cx| {
        let old = cx.wb.sheet(i).map(|s| s.name.clone()).unwrap_or_default();
        cx.sheet_mut(i)?.name = name.clone();
        // Saved SQL queries bound to this sheet follow the rename; explicit table mappings that
        // name the sheet as a range are rewritten as a reference, never by replacing SQL text
        // (strings, comments and aliases that happen to match stay untouched).
        for q in cx.wb.sql_queries.iter_mut() {
            if q.sheet.eq_ignore_ascii_case(&old) {
                q.sheet = name.clone();
            }
            for (_, reference) in q.tables.iter_mut() {
                let (sheet_part, body) = super::split_sheet(reference);
                if let Some(sheet_part) = sheet_part
                    && sheet_part.eq_ignore_ascii_case(&old)
                {
                    *reference = format!("{}!{body}", cella_core::quote_sheet(&name));
                }
            }
        }
        // One tree rewrite per shape, one text per cell that names the sheet (S5 of
        // `plan/SHAPE-SHARING.md`: a rename maps names, never coordinates, so every cell a shape
        // serves spells the same answer).
        super::edit::rewrite_shapes(&mut cx.wb, |_, e| Some(cella_formula::adjust::rename_sheet(e, &old, &name)));
        for si in 0..cx.wb.sheets.len() {
            let Some(sh) = cx.wb.sheet_mut(si) else { continue };
            let fix = |t: &str| {
                cella_formula::parse(t)
                    .map(|e| cella_formula::print(&cella_formula::adjust::rename_sheet(e, &old, &name)))
                    .unwrap_or_else(|_| t.to_string())
            };
            for ch in sh.charts.iter_mut() {
                for se in ch.series.iter_mut() {
                    se.values = fix(&se.values);
                    se.categories = se.categories.as_deref().map(fix);
                    se.name = se.name.as_deref().map(fix);
                }
                // A PivotChart follows its PivotTable's sheet.
                if let Some((sheet, pivot)) = ch.pivot.as_deref().and_then(crate::pivot::parse_chart_link)
                    && sheet.eq_ignore_ascii_case(&old)
                {
                    ch.pivot = Some(crate::pivot::chart_link(&name, &pivot));
                }
            }
        }
        for n in cx.wb.names.iter_mut() {
            if let Ok(e) = cella_formula::parse_name(&n.formula) {
                n.formula = cella_formula::print(&cella_formula::adjust::rename_sheet(e, &old, &name));
            }
        }
        cx.structural = true;
        Ok(Json::Null)
    })?;
    // Runtime provenance follows the renamed result sheet and mappings; the sheet-epoch sync at
    // the end of the command assigns the renamed sheet its new epoch to the records.
    if let Ok(d) = s.doc_mut() {
        for rec in &mut d.sql_outputs {
            if rec.sheet.eq_ignore_ascii_case(&old_name) {
                rec.sheet = name.clone();
                rec.sheet_epoch = 0;
            }
            for (_, reference) in rec.tables.iter_mut() {
                let (sheet_part, body) = super::split_sheet(reference);
                if let Some(sheet_part) = sheet_part
                    && sheet_part.eq_ignore_ascii_case(&old_name)
                {
                    *reference = format!("{}!{body}", cella_core::quote_sheet(&name));
                }
            }
        }
    }
    Ok(Json::Null)
}

fn move_sheet(s: &mut Session, p: &Json) -> Result<Json> {
    if s.doc()?.wb.protected_structure {
        return Err(EngineError::Other("The workbook is protected and cannot be changed.".into()));
    }
    // A grouped move/copy: targets in workbook order (the list's own order does not
    // reorder the block), moved as one block in one undo step. `to` keeps the
    // single-sheet meaning per kind: for a move it is the final index of the block's
    // first sheet; for a copy it is the index the copies are inserted at. The block
    // becomes active, as the one moved/copied sheet did before batches existed.
    let mut targets = target_sheets(s, p, "sheet.move")?;
    targets.sort_unstable();
    let copy = bool_param(p, "copy").unwrap_or(false);
    let to = p.get("to").and_then(Json::as_u64).map(|v| v as usize).ok_or_else(|| bad("sheet.move", "missing `to`"))?;
    let n0 = s.doc()?.wb.sheets.len();
    let k = targets.len();
    // Move only: where each old index lands (old → new), for the sheet-scoped names
    // below and the per-sheet selections after the edit.
    let new_index_of_old: Vec<usize> = if copy {
        Vec::new()
    } else {
        let at = to.min(n0.saturating_sub(k));
        let mut order: Vec<usize> = (0..n0).filter(|i| !targets.contains(i)).collect();
        for (off, t) in targets.iter().enumerate() {
            order.insert(at + off, *t);
        }
        let mut inv = vec![0usize; n0];
        for (new_i, old_i) in order.into_iter().enumerate() {
            if let Some(v) = inv.get_mut(old_i) {
                *v = new_i;
            }
        }
        inv
    };
    edit(s, |cx| {
        let n = cx.wb.sheets.len();
        if copy {
            let at = to.min(n);
            // Clone the sources first: each insert renumbers the sheets after it.
            let mut srcs = Vec::with_capacity(k);
            for i in &targets {
                match cx.wb.sheets.get(*i) {
                    Some(src) => srcs.push(src.clone()),
                    None => return Err(bad("sheet.move", "no such sheet")),
                }
            }
            for (off, (oi, src)) in targets.iter().zip(srcs.iter()).enumerate() {
                let pos = at + off;
                let mut sh = (**src).clone();
                let base = sh.name.clone();
                // `Name (2)`: the name is shortened so the suffix fits in Excel's 31 characters.
                let name = (2..)
                    .map(|k| {
                        let suffix = format!(" ({k})");
                        let keep = 31usize.saturating_sub(suffix.chars().count());
                        format!("{}{suffix}", base.chars().take(keep).collect::<String>().trim_end())
                    })
                    .find(|nm| cx.wb.sheet_index(nm).is_none())
                    .unwrap_or(base.clone());
                sh.name = name;
                sh.tables.clear(); // table names must be unique
                sh.preserved = None; // kept file content (form controls, OLE objects…) stays with the original
                // The original's current index: earlier copies in this batch sit at
                // `at..pos`, all at or before it when it stood at or after `at`.
                let cur = if *oi >= at { *oi + off } else { *oi };
                // The copy gets its own copies of the sheet's names, referring to the copy.
                let copies: Vec<cella_model::DefinedName> = cx
                    .wb
                    .names
                    .iter()
                    .filter(|nm| nm.scope == Some(cur))
                    .map(|nm| {
                        let formula = cella_formula::parse_name(&nm.formula)
                            .map(|e| cella_formula::print(&cella_formula::adjust::rename_sheet(e, &base, &sh.name)))
                            .unwrap_or_else(|_| nm.formula.clone());
                        cella_model::DefinedName { scope: Some(pos), formula, ..nm.clone() }
                    })
                    .collect();
                for nm in cx.wb.names.iter_mut() {
                    if let Some(sc) = nm.scope.as_mut()
                        && *sc >= pos
                    {
                        *sc += 1;
                    }
                }
                cx.wb.names.extend(copies);
                cx.wb.sheets.insert(pos, Arc::new(sh));
            }
            cx.wb.active_sheet = at;
        } else {
            let at = to.min(n.saturating_sub(k));
            let block: Vec<_> = targets.iter().filter_map(|i| cx.wb.sheets.get(*i).cloned()).collect();
            if block.len() != k {
                return Err(bad("sheet.move", "no such sheet"));
            }
            let mut rest: Vec<_> = cx.wb.sheets.iter().enumerate().filter(|(idx, _)| !targets.contains(idx)).map(|(_, sh)| sh.clone()).collect();
            let tail = rest.split_off(at.min(rest.len()));
            let mut out: Vec<_> = Vec::with_capacity(n);
            out.extend(rest);
            out.extend(block);
            out.extend(tail);
            cx.wb.sheets = out;
            cx.wb.active_sheet = at;
            // Sheet-level names follow their sheet, by the same permutation.
            for nm in cx.wb.names.iter_mut() {
                if let Some(sc) = nm.scope.as_mut()
                    && let Some(nw) = new_index_of_old.get(*sc)
                {
                    *sc = *nw;
                }
            }
        }
        cx.structural = true;
        Ok(Json::Null)
    })?;
    // The per-sheet selections follow their sheets (a copy starts from the default
    // selection, as an inserted sheet does).
    {
        let d = s.doc_mut()?;
        if copy {
            for off in 0..k {
                let pos = (to.min(n0) + off).min(d.sheet_selections.len());
                d.sheet_selections.insert(pos, crate::Selection::default());
            }
        } else if !new_index_of_old.is_empty() && n0 > 0 {
            if d.sheet_selections.len() < n0 {
                d.sheet_selections.resize(n0, crate::Selection::default());
            }
            let old = std::mem::take(&mut d.sheet_selections);
            let mut slots = vec![crate::Selection::default(); n0];
            for (old_i, entry) in old.into_iter().enumerate() {
                if let Some(slot) = new_index_of_old.get(old_i).and_then(|ni| slots.get_mut(*ni)) {
                    *slot = entry;
                }
            }
            d.sheet_selections = slots;
        }
    }
    Ok(Json::Null)
}

fn tab_color(s: &mut Session, p: &Json) -> Result<Json> {
    let targets = target_sheets(s, p, "sheet.tabColor")?;
    let c = super::format::color_param(p.get("color"));
    edit(s, |cx| {
        for i in &targets {
            cx.sheet_mut(*i)?.tab_color = c.filter(|c| *c != cella_model::Color::Auto);
        }
        Ok(Json::Null)
    })
}

fn hide_sheet(s: &mut Session, p: &Json) -> Result<Json> {
    if s.doc()?.wb.protected_structure {
        return Err(EngineError::Other("The workbook is protected and cannot be changed.".into()));
    }
    let targets = target_sheets(s, p, "sheet.hide")?;
    {
        let d = s.doc()?;
        let visible = d.wb.sheets.iter().filter(|s| s.visibility == Visibility::Visible).count();
        let going = targets.iter().filter(|i| d.wb.sheets.get(**i).is_some_and(|s| s.visibility == Visibility::Visible)).count();
        if visible <= going {
            return Err(EngineError::Other("A workbook must contain at least one visible worksheet.".into()));
        }
    }
    edit(s, |cx| {
        for i in &targets {
            if let Ok(sh) = cx.sheet_mut(*i) {
                sh.visibility = Visibility::Hidden;
            }
        }
        if targets.contains(&cx.wb.active_sheet) {
            cx.wb.active_sheet = cx.wb.sheets.iter().position(|s| s.visibility == Visibility::Visible).unwrap_or(0);
        }
        Ok(Json::Null)
    })
}

fn unhide_sheet(s: &mut Session, p: &Json) -> Result<Json> {
    if s.doc()?.wb.protected_structure {
        return Err(EngineError::Other("The workbook is protected and cannot be changed.".into()));
    }
    if p.get("sheet").is_none() {
        let hidden: Vec<String> = s.doc()?.wb.sheets.iter().filter(|s| s.visibility != Visibility::Visible).map(|s| s.name.clone()).collect();
        if hidden.is_empty() {
            return Err(EngineError::Other("No sheets are hidden.".into()));
        }
        s.ui_requests.push(crate::UiRequest::Dialog("unhideSheet".into(), json!({"sheets": hidden})));
        return ok();
    }
    let i = target_any_sheet(s, p)?;
    edit(s, |cx| {
        cx.sheet_mut(i)?.visibility = Visibility::Visible;
        cx.wb.active_sheet = i;
        Ok(Json::Null)
    })
}

fn activate(s: &mut Session, p: &Json) -> Result<Json> {
    let i = target_any_sheet(s, p)?;
    let d = s.doc_mut()?;
    d.wb_switch_sheet(i);
    Ok(json!({"sheet": i, "name": d.wb.active().map(|s| s.name.clone())}))
}

fn step_sheet(s: &mut Session, dir: isize) -> Result<Json> {
    let d = s.doc()?;
    let mut i = d.wb.active_sheet;
    while let Some(next) = i.checked_add_signed(dir) {
        let Some(sheet) = d.wb.sheet(next) else { break };
        if sheet.visibility == Visibility::Visible {
            s.doc_mut()?.wb_switch_sheet(next);
            return ok();
        }
        i = next;
    }
    // No visible sheet in this direction: keep the current sheet and its selection.
    ok()
}

/// Where a range of the edited sheet goes after a structural edit (`None` = deleted).
pub(crate) fn map_range(r: RangeRef, e: &Edit) -> Option<RangeRef> {
    let (Some(start), Some(end)) = (cella_formula::Anchor::at(r.start, false, false), cella_formula::Anchor::at(r.end, false, false)) else {
        // A range outside the sheet is not one the editor can hold; leave it where it is.
        return Some(r);
    };
    let expr = cella_formula::Expr::Ref(cella_formula::Reference {
        sheet: cella_formula::SheetSel::Current,
        kind: cella_formula::RefKind::Range(start, end),
    });
    match cella_formula::adjust::adjust(expr, "S", "S", e) {
        cella_formula::Expr::Ref(r) => Some(r.range()),
        _ => None,
    }
}

/// [`map_range`] for a batch of one-line row inserts: each end moves by the inserts at or above
/// it, so a range holding an insert grows and one below every insert stays put.
pub(crate) fn map_range_inserts(r: RangeRef, at: &[u32]) -> Option<RangeRef> {
    let (Some(start), Some(end)) = (cella_formula::Anchor::at(r.start, false, false), cella_formula::Anchor::at(r.end, false, false)) else {
        return Some(r);
    };
    let expr = cella_formula::Expr::Ref(cella_formula::Reference {
        sheet: cella_formula::SheetSel::Current,
        kind: cella_formula::RefKind::Range(start, end),
    });
    match cella_formula::adjust::adjust_inserts(expr, "S", "S", Axis::Rows, at) {
        cella_formula::Expr::Ref(r) => Some(r.range()),
        _ => None,
    }
}

/// Whether shoving the cells of `e` sideways or down would cut a merged area in two: part of it
/// would move with the shifted band and the rest would not. Excel refuses such an edit, and keeping
/// both halves at their old coordinates would leave two merges overlapping (found by the
/// command-sequence fuzzer: a merge over whole rows, cells inserted over a few of its columns).
fn cuts_a_merge(sh: &Sheet, e: &Edit) -> bool {
    let (axis, range) = match *e {
        Edit::InsertCells { axis, range } | Edit::DeleteCells { axis, range } => (axis, range),
        _ => return false,
    };
    sh.merges.iter().any(|m| {
        let (lo, hi, mlo, mhi, mstart, mend, at) = match axis {
            Axis::Rows => (range.start.col, range.end.col, m.start.col, m.end.col, m.start.row, m.end.row, range.start.row),
            Axis::Cols => (range.start.row, range.end.row, m.start.row, m.end.row, m.start.col, m.end.col, range.start.col),
        };
        if mlo > hi || mhi < lo || mend < at {
            return false;
        }
        // Partly inside the shifted band, or entirely inside but crossing the insertion line.
        mlo < lo || mhi > hi || (mstart < at && mend >= at)
    })
}

/// Shifts what Insert/Delete Cells moves along with the cells: merged areas, conditional
/// format, validation, table, filter and print-area ranges, notes, links and sparklines.
pub(super) fn shift_cell_features(sh: &mut Sheet, e: &Edit) {
    let map_cell = |c: CellRef| map_range(RangeRef::cell(c), e).map(|r| r.start);
    sh.merges = sh.merges.iter().filter_map(|m| map_range(*m, e)).filter(|m| !m.is_single()).collect();
    // Same rule formulas as `shift_sheet_features`: they are written for the sqref's first
    // cell, so they follow that anchor as far as this edit maps it. Only an Insert/Delete
    // Cells edit has a single-axis anchor movement; another edit reaching here (the Move of
    // `sheet.moveColumns`, whose surrounding whole-column insert/delete steps already adjust
    // rule formulas) has none, and its formulas are left alone.
    let axis = match e {
        Edit::InsertCells { axis, .. } | Edit::DeleteCells { axis, .. } => Some(*axis),
        _ => None,
    };
    let host = sh.name.clone();
    for cf in sh.cond_formats.iter_mut() {
        let old_start = cf.ranges.first().map(|r| r.start);
        cf.ranges = cf.ranges.iter().filter_map(|r| map_range(*r, e)).collect();
        let new_start = cf.ranges.first().map(|r| r.start);
        if let (Some(axis), Some(old), Some(new)) = (axis, old_start, new_start) {
            let delta = anchor_delta(old, new, axis);
            adjust_cf_formula(&mut cf.rule, &host, e, axis, delta);
        }
    }
    for er in sh.edit_ranges.iter_mut() {
        er.ranges = er.ranges.iter().filter_map(|r| map_range(*r, e)).collect();
    }
    sh.edit_ranges.retain(|er| !er.ranges.is_empty());
    sh.cond_formats.retain(|cf| !cf.ranges.is_empty());
    for dv in sh.validations.iter_mut() {
        let old_start = dv.ranges.first().map(|r| r.start);
        dv.ranges = dv.ranges.iter().filter_map(|r| map_range(*r, e)).collect();
        let new_start = dv.ranges.first().map(|r| r.start);
        if let (Some(axis), Some(old), Some(new)) = (axis, old_start, new_start) {
            let delta = anchor_delta(old, new, axis);
            adjust_dv_formula(dv, &host, e, axis, delta);
        }
    }
    sh.validations.retain(|dv| !dv.ranges.is_empty());
    for t in sh.tables.iter_mut() {
        // Cells inserted or deleted across a table's full height add or remove table columns.
        if let Edit::InsertCells { axis: Axis::Cols, range } | Edit::DeleteCells { axis: Axis::Cols, range } = *e
            && range.start.row <= t.range.start.row
            && range.end.row >= t.range.end.row
        {
            shift_table_columns(t, range.start.col, range.width(), matches!(e, Edit::InsertCells { .. }));
        }
        t.range = map_range(t.range, e).unwrap_or_default();
    }
    sh.tables.retain(|t| t.range != RangeRef::default() && !t.columns.is_empty());
    if let Some(af) = sh.autofilter.as_mut() {
        match map_range(af.range, e) {
            Some(r) => af.range = r,
            None => sh.autofilter = None,
        }
    }
    sh.cell_pictures =
        std::mem::take(&mut sh.cell_pictures).into_iter().filter_map(|(c, v)| map_cell(c).filter(CellRef::is_valid).map(|c| (c, v))).collect();
    sh.comments = std::mem::take(&mut sh.comments).into_iter().filter_map(|(c, v)| map_cell(c).map(|c| (c, v))).collect();
    sh.hyperlinks = std::mem::take(&mut sh.hyperlinks).into_iter().filter_map(|(c, v)| map_cell(c).map(|c| (c, v))).collect();
    sh.rich_texts = std::mem::take(&mut sh.rich_texts).into_iter().filter_map(|(c, v)| map_cell(c).map(|c| (c, v))).collect();
    sh.external_caches = std::mem::take(&mut sh.external_caches).into_iter().filter_map(|(c, v)| map_cell(c).map(|c| (c, v))).collect();
    for sp in sh.sparklines.iter_mut() {
        if let Some(c) = map_cell(sp.cell) {
            sp.cell = c;
        }
    }
    if let Some(pa) = sh.print.print_area {
        sh.print.print_area = map_range(pa, e);
    }
}

/// Columns inserted inside a table become new table columns (with names no other column has);
/// deleted ones leave it.
fn shift_table_columns(t: &mut cella_model::Table, at: u32, count: u32, insert: bool) {
    if insert {
        if at > t.range.start.col && at <= t.range.end.col {
            let idx = (at - t.range.start.col) as usize;
            let mut n = t.columns.len();
            for k in 0..count as usize {
                let name = loop {
                    n += 1;
                    let name = format!("Column{n}");
                    if !t.columns.iter().any(|c| c.name.eq_ignore_ascii_case(&name)) {
                        break name;
                    }
                };
                let col =
                    cella_model::TableColumn { name, totals: Default::default(), totals_label: None, formula: None, unique_name: None, xml: None };
                t.columns.insert((idx + k).min(t.columns.len()), col);
            }
        }
        return;
    }
    let lo = at.max(t.range.start.col);
    let hi = at.saturating_add(count).min(t.range.end.col + 1);
    if hi > lo {
        let a = (lo - t.range.start.col) as usize;
        let b = (hi - t.range.start.col) as usize;
        if b <= t.columns.len() {
            t.columns.drain(a..b);
        }
    }
}

/// Like Excel, Insert/Delete Cells never shifts part of a table: cells shifted up or down must
/// hold whole table columns, cells shifted left or right whole table rows, and deleting cells
/// never takes a table's header row without the whole table.
pub(crate) fn check_table_shift(sh: &Sheet, e: &Edit) -> Result<()> {
    let (axis, r, delete) = match *e {
        Edit::InsertCells { axis, range } => (axis, range, false),
        Edit::DeleteCells { axis, range } => (axis, range, true),
        _ => return Ok(()),
    };
    for t in &sh.tables {
        let tr = t.range;
        let ok = match axis {
            Axis::Rows => {
                let moves = tr.end.row >= r.start.row && tr.start.col <= r.end.col && tr.end.col >= r.start.col;
                let header_alone = delete && t.header_row && r.start.row <= tr.start.row && r.end.row >= tr.start.row && r.end.row < tr.end.row;
                !moves || (r.start.col <= tr.start.col && r.end.col >= tr.end.col && !header_alone)
            }
            Axis::Cols => {
                let moves = tr.end.col >= r.start.col && tr.start.row <= r.end.row && tr.end.row >= r.start.row;
                !moves || (r.start.row <= tr.start.row && r.end.row >= tr.end.row)
            }
        };
        if !ok {
            return Err(EngineError::Other("This operation isn't allowed: it would shift cells in a table on your worksheet.".into()));
        }
    }
    Ok(())
}

#[cfg(test)]
mod multi_sheet_tests {
    use super::*;

    fn three() -> Session {
        let mut s = Session::new();
        s.new_workbook();
        s.execute("home.insertSheet", json!({"name": "Two"})).unwrap();
        s.execute("home.insertSheet", json!({"name": "Three"})).unwrap();
        s
    }

    fn four() -> Session {
        let mut s = three();
        s.execute("home.insertSheet", json!({"name": "Four"})).unwrap();
        s
    }

    fn names(s: &Session) -> Vec<String> {
        s.doc().map(|d| d.wb.sheets.iter().map(|sh| sh.name.clone()).collect()).unwrap_or_default()
    }

    #[test]
    fn deleting_several_sheets_is_one_undo_step() {
        let mut s = three();
        let before = names(&s);
        s.execute("home.deleteSheet", json!({"sheets": ["Two", "Three"]})).unwrap();
        assert_eq!(names(&s).len(), before.len() - 2);
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(names(&s), before, "one undo brings both sheets back");
    }

    #[test]
    fn a_delete_that_would_leave_no_visible_sheet_is_refused() {
        let mut s = three();
        let all = names(&s);
        let err = s.execute("home.deleteSheet", json!({"sheets": all})).unwrap_err();
        assert!(err.to_string().contains("at least one visible"), "{err}");
        assert_eq!(names(&s), all, "nothing was deleted");
    }

    #[test]
    fn hiding_several_sheets_keeps_one_visible_and_one_undo_brings_them_back() {
        let mut s = three();
        s.execute("sheet.hide", json!({"sheets": [1, 2]})).unwrap();
        let vis = |s: &Session| s.doc().map(|d| d.wb.sheets.iter().filter(|sh| sh.visibility == Visibility::Visible).count()).unwrap_or(0);
        assert_eq!(vis(&s), 1);
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(vis(&s), 3);
    }

    #[test]
    fn an_unknown_sheet_in_the_list_is_an_error_and_not_a_partial_delete() {
        let mut s = three();
        let before = names(&s);
        assert!(s.execute("home.deleteSheet", json!({"sheets": ["Two", "Nope"]})).is_err());
        assert_eq!(names(&s), before);
    }

    #[test]
    fn moving_several_sheets_moves_the_block_together_in_one_undo_step() {
        // Scattered targets [0, 2] keep their relative order and land as one block whose
        // first sheet ends at `to` (1): rest [1, 3] with [0, 2] inserted at 1.
        let mut s = four();
        let b = names(&s);
        assert_eq!(b.len(), 4);
        s.execute("sheet.move", json!({"sheets": [0, 2], "to": 1})).unwrap();
        assert_eq!(names(&s), [b[1].clone(), b[0].clone(), b[2].clone(), b[3].clone()]);
        assert_eq!(s.doc().unwrap().wb.active_sheet, 1, "the block's first sheet is active");
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(names(&s), b, "one undo puts the whole block back");
    }

    #[test]
    fn copying_several_sheets_inserts_the_copies_as_a_block() {
        let mut s = four();
        let b = names(&s);
        s.execute("sheet.move", json!({"sheets": [0, 1], "to": 4, "copy": true})).unwrap();
        let after = names(&s);
        assert_eq!(after.len(), 6);
        assert_eq!(&after[..4], &b[..], "the originals keep their places");
        assert_eq!(after[4], format!("{} (2)", b[0]));
        assert_eq!(after[5], format!("{} (2)", b[1]));
        assert_eq!(s.doc().unwrap().wb.active_sheet, 4, "the first copy is active");
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(names(&s), b, "one undo removes both copies");
    }

    #[test]
    fn an_unknown_sheet_in_a_move_list_moves_nothing() {
        let mut s = three();
        let before = names(&s);
        assert!(s.execute("sheet.move", json!({"sheets": [0, "Nope"], "to": 0})).is_err());
        assert_eq!(names(&s), before);
    }

    #[test]
    fn tab_color_applies_to_the_whole_list_and_clears_together() {
        let mut s = three();
        s.execute("sheet.tabColor", json!({"sheets": [0, 2], "color": "#FF0000"})).unwrap();
        let colors: Vec<_> = s.doc().unwrap().wb.sheets.iter().map(|sh| sh.tab_color).collect();
        assert!(colors[0].is_some() && colors[0] == colors[2], "both listed sheets carry the colour: {colors:?}");
        assert!(colors[1].is_none(), "the unlisted sheet is untouched");
        s.execute("sheet.tabColor", json!({"sheets": ["Two", "Three"], "color": "none"})).unwrap();
        // "Two" is index 1 (never coloured), "Three" is index 2: clearing by name hits it.
        let colors: Vec<_> = s.doc().unwrap().wb.sheets.iter().map(|sh| sh.tab_color).collect();
        assert!(colors[2].is_none(), "the named clear took Three's colour off");
        assert!(colors[0].is_some(), "sheet 0 keeps its colour");
        s.execute("edit.undo", json!({})).unwrap();
        let colors: Vec<_> = s.doc().unwrap().wb.sheets.iter().map(|sh| sh.tab_color).collect();
        assert!(colors[2].is_some(), "one undo brings the cleared colour back");
    }

    fn val(s: &Session, cell: &str) -> cella_core::Value {
        s.doc().unwrap().wb.active().unwrap().value(CellRef::parse(cell).unwrap())
    }

    /// Several whole-row areas selected at once (the ribbon/menu gesture, no explicit
    /// `rows`): every area gets that many blank rows above it, inserted bottom-up so the
    /// lower area's rows land where they started from. Row 3 is hidden by hand and moves
    /// down whole, hidden state included; formulas follow the cells they read.
    #[test]
    fn inserting_rows_at_several_selected_areas_shifts_each_area_once() {
        let mut s = Session::new();
        s.new_workbook();
        for (cell, v) in [("A1", 10.0), ("A2", 20.0), ("A3", 30.0), ("A4", 40.0), ("A5", 50.0)] {
            s.execute("range.setValues", json!({"range": cell, "values": [[v]]})).unwrap();
        }
        s.execute("cell.set", json!({"cell": "B3", "input": "=A5+100"})).unwrap();
        s.execute("selection.set", json!({"range": "3:3"})).unwrap();
        s.execute("home.hideRows", json!({})).unwrap();
        s.execute("selection.set", json!({"range": "2:2,4:5"})).unwrap();
        s.execute("home.insertRows", json!({})).unwrap();
        assert_eq!(val(&s, "A1"), cella_core::Value::Number(10.0));
        assert_eq!(val(&s, "A2"), cella_core::Value::Empty, "one blank row over old row 2");
        assert_eq!(val(&s, "A3"), cella_core::Value::Number(20.0));
        assert_eq!(val(&s, "A4"), cella_core::Value::Number(30.0), "the hand-hidden row moved down whole");
        assert_eq!(val(&s, "A5"), cella_core::Value::Empty, "two blank rows over old rows 4-5");
        assert_eq!(val(&s, "A6"), cella_core::Value::Empty);
        assert_eq!(val(&s, "A7"), cella_core::Value::Number(40.0));
        assert_eq!(val(&s, "A8"), cella_core::Value::Number(50.0));
        assert_eq!(val(&s, "B4"), cella_core::Value::Number(150.0), "the formula followed old A5 to A8");
        let sh = s.doc().unwrap().wb.active().unwrap();
        assert!(!sh.is_row_hidden(2) && sh.is_row_hidden(3), "the hidden row's hidden state moved with it");
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(val(&s, "A3"), cella_core::Value::Number(30.0), "one undo step brings every area back");
        assert_eq!(val(&s, "A5"), cella_core::Value::Number(50.0));
    }

    /// The column twin: several whole-column areas each get that many blank columns to
    /// their left, right-to-left, and a formula follows the column it reads.
    #[test]
    fn inserting_columns_at_several_selected_areas_shifts_each_area_once() {
        let mut s = Session::new();
        s.new_workbook();
        s.execute("range.setValues", json!({"range": "A1", "values": [[1.0, 2.0, 3.0, 4.0, 5.0]]})).unwrap();
        s.execute("cell.set", json!({"cell": "A2", "input": "=E1+100"})).unwrap();
        s.execute("selection.set", json!({"range": "B:B,D:E"})).unwrap();
        s.execute("home.insertColumns", json!({})).unwrap();
        assert_eq!(val(&s, "A1"), cella_core::Value::Number(1.0));
        assert_eq!(val(&s, "B1"), cella_core::Value::Empty, "one blank column left of old B");
        assert_eq!(val(&s, "C1"), cella_core::Value::Number(2.0));
        assert_eq!(val(&s, "D1"), cella_core::Value::Number(3.0));
        assert_eq!(val(&s, "E1"), cella_core::Value::Empty, "two blank columns left of old D:E");
        assert_eq!(val(&s, "F1"), cella_core::Value::Empty);
        assert_eq!(val(&s, "G1"), cella_core::Value::Number(4.0));
        assert_eq!(val(&s, "H1"), cella_core::Value::Number(5.0));
        assert_eq!(val(&s, "A2"), cella_core::Value::Number(105.0), "the formula followed E1 to H1");
    }
}
