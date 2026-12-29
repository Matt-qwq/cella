//! Formatting: Home › Font, Alignment, Number, Styles, Cells › Format.

use cella_core::{CellRef, RangeRef};
use cella_model::*;
use serde_json::{Value as Json, json};

use super::*;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        // Font
        cmd!("home.bold", "Bold", ["Home", "Font"], Some("Cmd+B"), "{range?, on?: bool}", has_doc, |s, p| toggle(
            s,
            p,
            |st| st.font.bold,
            |st, v| st.font.bold = v
        )),
        cmd!("home.italic", "Italic", ["Home", "Font"], Some("Cmd+I"), "{range?, on?}", has_doc, |s, p| toggle(
            s,
            p,
            |st| st.font.italic,
            |st, v| st.font.italic = v
        )),
        cmd!(
            "home.underline",
            "Underline",
            ["Home", "Font"],
            Some("Cmd+U"),
            "{range?, on?, style?: single|double|singleAccounting|doubleAccounting}",
            has_doc,
            underline
        ),
        cmd!("home.doubleUnderline", "Double Underline", ["Home", "Font"], None, "{range?}", has_doc, |s, p| underline(
            s,
            &with(p, "style", json!("double"))
        )),
        cmd!("home.strikethrough", "Strikethrough", ["Home", "Font"], Some("Cmd+Shift+X"), "{range?, on?}", has_doc, |s, p| toggle(
            s,
            p,
            |st| st.font.strike,
            |st, v| st.font.strike = v
        )),
        cmd!("home.superscript", "Superscript", ["Home", "Font"], None, "{range?, on?}", has_doc, |s, p| toggle(
            s,
            p,
            |st| st.font.vert == VertAlign::Superscript,
            |st, v| st.font.vert = if v { VertAlign::Superscript } else { VertAlign::Baseline }
        )),
        cmd!("home.subscript", "Subscript", ["Home", "Font"], None, "{range?, on?}", has_doc, |s, p| toggle(
            s,
            p,
            |st| st.font.vert == VertAlign::Subscript,
            |st, v| st.font.vert = if v { VertAlign::Subscript } else { VertAlign::Baseline }
        )),
        cmd!("home.fontName", "Font", ["Home", "Font"], None, "{range?, name: \"Calibri\"}", has_doc, font_name),
        cmd!("home.fontSize", "Font Size", ["Home", "Font"], None, "{range?, size: 11}", has_doc, font_size),
        cmd!("home.increaseFontSize", "Increase Font Size", ["Home", "Font"], Some("Cmd+Shift+>"), "{range?}", has_doc, |s, p| step_font(s, p, true)),
        cmd!("home.decreaseFontSize", "Decrease Font Size", ["Home", "Font"], Some("Cmd+Shift+<"), "{range?}", has_doc, |s, p| step_font(
            s, p, false
        )),
        cmd!(
            "home.fontColor",
            "Font Color",
            ["Home", "Font"],
            None,
            "{range?, color: \"#C00000\" | \"auto\" | {theme: 4, tint: -0.25}}",
            has_doc,
            font_color
        ),
        cmd!("home.fillColor", "Fill Color", ["Home", "Font"], None, "{range?, color: \"#FFFF00\" | \"none\" | {theme, tint}}", has_doc, fill_color),
        cmd!(
            "home.borders",
            "Borders",
            ["Home", "Font"],
            None,
            "{range?, preset: bottom|top|left|right|none|all|outside|thickOutside|thickBottom|doubleBottom|topBottom|topThickBottom|topDoubleBottom|insideHorizontal|insideVertical|inside|diagonalDown|diagonalUp, style?: thin|medium|thick|dashed|dotted|double|hair…, color?}",
            has_doc,
            borders
        ),
        cmd!(
            "home.formatCells",
            "Format Cells…",
            ["Home", "Cells", "Format"],
            Some("Cmd+1"),
            "{range?, style: {font?, fill?, borders?, align?, numFmt?, protection?}} (partial Style JSON merged in)",
            has_doc,
            format_cells
        ),
        // Alignment
        cmd!("home.alignLeft", "Align Left", ["Home", "Alignment"], Some("Cmd+L"), "{range?}", has_doc, |s, p| halign(s, p, HAlign::Left)),
        cmd!("home.alignCenter", "Center", ["Home", "Alignment"], Some("Cmd+E"), "{range?}", has_doc, |s, p| halign(s, p, HAlign::Center)),
        cmd!("home.alignRight", "Align Right", ["Home", "Alignment"], None, "{range?}", has_doc, |s, p| halign(s, p, HAlign::Right)),
        cmd!("home.justify", "Justify", ["Home", "Alignment"], None, "{range?}", has_doc, |s, p| halign(s, p, HAlign::Justify)),
        cmd!("home.alignTop", "Top Align", ["Home", "Alignment"], None, "{range?}", has_doc, |s, p| valign(s, p, VAlign::Top)),
        cmd!("home.alignMiddle", "Middle Align", ["Home", "Alignment"], None, "{range?}", has_doc, |s, p| valign(s, p, VAlign::Center)),
        cmd!("home.alignBottom", "Bottom Align", ["Home", "Alignment"], None, "{range?}", has_doc, |s, p| valign(s, p, VAlign::Bottom)),
        cmd!("home.wrapText", "Wrap Text", ["Home", "Alignment"], None, "{range?, on?}", has_doc, |s, p| toggle(
            s,
            p,
            |st| st.align.wrap,
            |st, v| st.align.wrap = v
        )),
        cmd!("home.shrinkToFit", "Shrink to Fit", [], None, "{range?, on?}", has_doc, |s, p| toggle(
            s,
            p,
            |st| st.align.shrink,
            |st, v| st.align.shrink = v
        )),
        cmd!("home.increaseIndent", "Increase Indent", ["Home", "Alignment"], Some("Ctrl+Alt+Tab"), "{range?}", has_doc, |s, p| indent(s, p, 1)),
        cmd!("home.decreaseIndent", "Decrease Indent", ["Home", "Alignment"], Some("Ctrl+Alt+Shift+Tab"), "{range?}", has_doc, |s, p| indent(
            s, p, -1
        )),
        cmd!(
            "home.orientation",
            "Orientation",
            ["Home", "Alignment"],
            None,
            "{range?, angle: -90..90 | \"vertical\" | \"counterclockwise\" | \"clockwise\" | \"up\" | \"down\" | 0}",
            has_doc,
            orientation
        ),
        cmd!("home.mergeCenter", "Merge & Center", ["Home", "Alignment"], None, "{range?}", has_doc, |s, p| merge(s, p, "center")),
        cmd!("home.mergeAcross", "Merge Across", ["Home", "Alignment"], None, "{range?}", has_doc, |s, p| merge(s, p, "across")),
        cmd!("home.mergeCells", "Merge Cells", ["Home", "Alignment"], None, "{range?}", has_doc, |s, p| merge(s, p, "cells")),
        cmd!("home.unmergeCells", "Unmerge Cells", ["Home", "Alignment"], None, "{range?}", has_doc, |s, p| merge(s, p, "unmerge")),
        // Number
        cmd!(
            "home.numberFormat",
            "Number Format",
            ["Home", "Number"],
            None,
            "{range?, format: \"General\"|\"Number\"|\"Currency\"|\"Accounting\"|\"Short Date\"|\"Long Date\"|\"Time\"|\"Percentage\"|\"Fraction\"|\"Scientific\"|\"Text\" | code: \"0.00\"}",
            has_doc,
            number_format
        ),
        cmd!("home.accounting", "Accounting Number Format", ["Home", "Number"], None, "{range?, symbol?: \"$\"}", has_doc, accounting),
        cmd!("home.percent", "Percent Style", ["Home", "Number"], Some("Ctrl+Shift+%"), "{range?}", has_doc, |s, p| set_fmt(s, p, "0%")),
        cmd!("home.comma", "Comma Style", ["Home", "Number"], None, "{range?}", has_doc, |s, p| set_fmt(s, p, COMMA)),
        cmd!("home.increaseDecimal", "Increase Decimal", ["Home", "Number"], None, "{range?}", has_doc, |s, p| decimals(s, p, 1)),
        cmd!("home.decreaseDecimal", "Decrease Decimal", ["Home", "Number"], None, "{range?}", has_doc, |s, p| decimals(s, p, -1)),
        // Styles
        cmd!(
            "home.cellStyle",
            "Cell Styles",
            ["Home", "Styles"],
            None,
            "{range?, name: \"Good\"|\"Bad\"|\"Neutral\"|\"Heading 1\"|\"Title\"|\"Total\"|\"Accent1\"…|\"Normal\"}",
            has_doc,
            cell_style
        ),
        // Cells › Format
        cmd!(
            "home.rowHeight",
            "Row Height…",
            ["Home", "Cells", "Format"],
            None,
            "{sheet?, rows?: \"2:5\" | \"2:2,4:5\" | \"Sheet2!2:5\", height: 20 (pixels) | points: 15}",
            has_doc,
            row_height
        ),
        cmd!(
            "home.columnWidth",
            "Column Width…",
            ["Home", "Cells", "Format"],
            None,
            "{sheet?, cols?: \"B:D\" | \"B:B,D:F\" | \"Sheet2!B:D\", width: 64 (pixels, max 1785) | chars: 8.43}",
            has_doc,
            col_width
        ),
        cmd!("home.autofitRowHeight", "AutoFit Row Height", ["Home", "Cells", "Format"], None, "{sheet?, rows?}", has_doc, autofit_rows),
        cmd!("home.autofitColumnWidth", "AutoFit Column Width", ["Home", "Cells", "Format"], None, "{sheet?, cols?}", has_doc, autofit_cols),
        cmd!(
            "home.defaultWidth",
            "Default Width…",
            ["Home", "Cells", "Format"],
            None,
            "{sheet?, width: 64 (pixels, max 1785)}",
            has_doc,
            default_width
        ),
        cmd!("home.hideRows", "Hide Rows", ["Home", "Cells", "Format", "Hide & Unhide"], Some("Cmd+9"), "{sheet?, rows?}", has_doc, |s, p| hide(
            s, p, true, true
        )),
        cmd!("home.hideColumns", "Hide Columns", ["Home", "Cells", "Format", "Hide & Unhide"], Some("Cmd+0"), "{sheet?, cols?}", has_doc, |s, p| {
            hide(s, p, false, true)
        }),
        cmd!(
            "home.unhideRows",
            "Unhide Rows",
            ["Home", "Cells", "Format", "Hide & Unhide"],
            Some("Cmd+Shift+9"),
            "{sheet?, rows?}",
            has_doc,
            |s, p| hide(s, p, true, false)
        ),
        cmd!(
            "home.unhideColumns",
            "Unhide Columns",
            ["Home", "Cells", "Format", "Hide & Unhide"],
            Some("Cmd+Shift+0"),
            "{sheet?, cols?}",
            has_doc,
            |s, p| hide(s, p, false, false)
        ),
        cmd!("home.lockCell", "Lock Cell", ["Home", "Cells", "Format"], None, "{range?, on?}", has_doc, |s, p| toggle(
            s,
            p,
            |st| st.protection.locked,
            |st, v| st.protection.locked = v
        )),
    ]
}

const ACCOUNTING: &str = "_(\"$\"* #,##0.00_);_(\"$\"* \\(#,##0.00\\);_(\"$\"* \"-\"??_);_(@_)";
const COMMA: &str = "_(* #,##0.00_);_(* \\(#,##0.00\\);_(* \"-\"??_);_(@_)";

/// Accounting Number Format with the currency symbol to use (Excel's own button takes the system
/// currency; `symbol` is how the control channel picks another one, e.g. `"L"` for lempiras).
fn accounting(s: &mut Session, p: &Json) -> Result<Json> {
    let symbol = str_param(p, "symbol").unwrap_or("$");
    // The symbol goes into a quoted literal: a quote or a backslash would end it, and a control
    // character would reach the format's text as-is.
    if symbol.contains(['"', '\\']) || symbol.chars().any(char::is_control) {
        return Err(bad("home.accounting", "the symbol can't contain a quote, a backslash or a control character"));
    }
    set_fmt(s, p, &accounting_format(symbol))
}

fn accounting_format(symbol: &str) -> String {
    let symbol = format!("\"{symbol}\"");
    format!("_({symbol}* #,##0.00_);_({symbol}* \\(#,##0.00\\);_({symbol}* \"-\"??_);_(@_)")
}

fn with(p: &Json, key: &str, v: Json) -> Json {
    let mut m = p.as_object().cloned().unwrap_or_default();
    m.insert(key.into(), v);
    Json::Object(m)
}

/// The one style every **blank** cell of `r` reads, when there is one — the answer a range-level
/// style has to be able to give (gaps §32), and the base a band over `r` must derive from.
///
/// That is the whole precedence of `Sheet::blank_style`, proved
/// uniform over the rectangle instead of assumed: the newest style band meeting `r` wins for the
/// blanks it covers, so it is uniform only when that band covers all of `r` (a newer band meeting
/// part of `r` answers differently there, and this stays `None`). With no band meeting `r`, a row
/// style (the line map's, or the one a filter-hidden row parked) beats a column style, so the
/// rectangle is uniform when every row carries the same effective style; with no row styles it is
/// uniform when every column carries the same style, or none does. `None` is "the patch would land
/// differently per cell", which keeps the per-cell path.
fn line_style_of(sh: &cella_model::Sheet, r: RangeRef) -> Option<StyleId> {
    for b in sh.style_bands.iter().rev() {
        if b.range.intersects(&r) {
            return b.range.contains_range(&r).then_some(b.style);
        }
    }
    // A row's effective style is its line style, else the one its filter-hidden parked entry
    // saved (exactly `blank_style`'s precedence). Rows only in the saved map are counted in the
    // second loop; a row in both was already counted with its line style winning.
    let mut rows_with = 0u32;
    let mut row_style: Option<StyleId> = None;
    let track = |rows_with: &mut u32, row_style: &mut Option<StyleId>, st: StyleId| match row_style {
        None => {
            *rows_with += 1;
            *row_style = Some(st);
            true
        }
        Some(s) if *s == st => {
            *rows_with += 1;
            true
        }
        Some(_) => false,
    };
    for (row, info) in sh.rows.range(r.start.row..=r.end.row) {
        let st = info.style.or_else(|| sh.filter_hidden.saved().get(&row).and_then(|i| i.style));
        if let Some(st) = st
            && !track(&mut rows_with, &mut row_style, st)
        {
            return None;
        }
    }
    for (row, info) in sh.filter_hidden.saved().range(r.start.row..=r.end.row) {
        if sh.rows.get(row).is_none()
            && let Some(st) = info.style
            && !track(&mut rows_with, &mut row_style, st)
        {
            return None;
        }
    }
    if let Some(st) = row_style {
        return (rows_with == r.height()).then_some(st);
    }
    let mut cols_with = 0u32;
    let mut col_style: Option<StyleId> = None;
    for info in sh.cols.range(r.start.col..=r.end.col).map(|(_, i)| i) {
        if let Some(st) = info.style {
            cols_with += 1;
            match col_style {
                None => col_style = Some(st),
                Some(s) if s == st => {}
                Some(_) => return None,
            }
        }
    }
    match (cols_with, col_style) {
        (0, _) => Some(StyleId::default()),
        (n, Some(st)) if n == r.width() => Some(st),
        _ => None,
    }
}

/// Most by-id slots [`StyleCache`] will ever hold. A derived-style cache is per command, and its
/// ids come from the interned table the command itself reads — but an id past this bound (a
/// table a long session grew, or a corrupt one) goes to the overflow map instead of sizing the
/// vector, so the cache's memory is capped by construction, never by trust in the ids.
const STYLE_CACHE_CAP: usize = 8192;

/// Per-command derived-style cache: one `derive` per distinct base style, then the answer is
/// reused for every cell carrying it. Ids below [`STYLE_CACHE_CAP`] index a vector (no hashing
/// a cell at a time); ids at or past it fall back to a map, same answers, bounded memory.
struct StyleCache {
    by_id: Vec<Option<StyleId>>,
    overflow: std::collections::HashMap<StyleId, StyleId>,
}

impl StyleCache {
    fn new() -> Self {
        StyleCache { by_id: Vec::new(), overflow: std::collections::HashMap::new() }
    }

    fn derive(&mut self, styles: &mut StyleTable, id: StyleId, f: &impl Fn(&mut Style)) -> StyleId {
        let slot = id.0 as usize;
        if slot < STYLE_CACHE_CAP {
            if slot >= self.by_id.len() {
                self.by_id.resize(slot + 1, None);
            }
            if let Some(v) = self.by_id[slot] {
                return v;
            }
            let v = styles.derive(id, |st| f(st));
            self.by_id[slot] = Some(v);
            v
        } else {
            *self.overflow.entry(id).or_insert_with(|| styles.derive(id, |st| f(st)))
        }
    }
}

/// Applies `f` to the style of every targeted cell (whole rows/columns set the line format too).
pub(crate) fn apply_style(s: &mut Session, p: &Json, f: impl Fn(&mut Style)) -> Result<Json> {
    apply_style_ex(s, p, f, false)
}

/// `region` with `cut` taken out of it: up to four strips (above/below run the region's whole
/// width, left/right only the cut rows), the same decomposition `clip_style_bands` uses.
fn rect_subtract(region: RangeRef, cut: RangeRef) -> Vec<RangeRef> {
    let Some(inter) = region.intersection(&cut) else { return vec![region] };
    let (s, e) = (region.start, region.end);
    let mut out = Vec::with_capacity(4);
    let mut push = |a: CellRef, z: CellRef| {
        if a.row <= z.row && a.col <= z.col {
            out.push(RangeRef::new(a, z));
        }
    };
    push(s, CellRef::new(inter.start.row.saturating_sub(1), e.col));
    push(CellRef::new(inter.end.row.saturating_add(1), s.col), e);
    push(CellRef::new(inter.start.row, s.col), CellRef::new(inter.end.row, inter.start.col.saturating_sub(1)));
    push(CellRef::new(inter.start.row, inter.end.col.saturating_add(1)), CellRef::new(inter.end.row, e.col));
    out
}

/// [`apply_style`] with the row-fit decision made by the caller. `never_fit` is only for a
/// caller that can prove, from what `f` is, that no row's automatic height can change — today
/// the pure horizontal alignments and the pure fill, which set one field (`align.h`, `fill`)
/// that `auto_row_height` never reads. Anything naming a font, wrap, rotation or a merged
/// style stays on the fitting path: guessing from a partial field list is how a row that
/// should grow stops growing.
fn apply_style_ex(s: &mut Session, p: &Json, f: impl Fn(&mut Style), never_fit: bool) -> Result<Json> {
    let sheet = target_sheet(s, p)?;
    let ranges = target_ranges(s, p)?;
    if s.doc()?.wb.sheet(sheet).is_some_and(|sh| sh.protection.as_ref().is_some_and(|pr| !pr.format_cells)) {
        return Err(EngineError::Other("The cell or chart you're trying to change is on a protected sheet.".into()));
    }
    edit(s, |cx| {
        let mut cache = StyleCache::new();
        for r in &ranges {
            let full_rows = r.is_full_rows();
            let full_cols = r.is_full_cols();
            if full_rows || full_cols {
                // Line formats.
                let lines: Vec<u32> = if full_rows && !full_cols { (r.start.row..=r.end.row).collect() } else { (r.start.col..=r.end.col).collect() };
                for line in lines {
                    let cur = {
                        let sh = cx.wb.sheet(sheet);
                        let info = if full_rows && !full_cols { sh.and_then(|s| s.rows.get(&line)) } else { sh.and_then(|s| s.cols.get(&line)) };
                        info.and_then(|i| i.style).unwrap_or_default()
                    };
                    let new = cache.derive(&mut cx.wb.styles, cur, &f);
                    let sh = cx.sheet_mut(sheet)?;
                    let map = if full_rows && !full_cols { &mut sh.rows } else { &mut sh.cols };
                    map.entry(line).or_default().style = Some(new);
                }
                // Blanks a band already covers keep reading the band — it beats the line style
                // blank_style answers with — so a whole-line format also lays a derived band over
                // every strip where an existing band meets these lines: one band per piece,
                // derived from the band that answered there, newest band first so a newer
                // band's piece keeps its own derivation (claimed regions are subtracted from the
                // older ones). No band meets the lines, no work; stored cells below are derived
                // from their own styles exactly as before, and the parts of a band outside the
                // lines are never touched.
                {
                    let strip = if full_rows && !full_cols {
                        RangeRef::new(CellRef::new(r.start.row, 0), CellRef::new(r.end.row, cella_core::MAX_COLS - 1))
                    } else if full_cols && !full_rows {
                        RangeRef::new(CellRef::new(0, r.start.col), CellRef::new(cella_core::MAX_ROWS - 1, r.end.col))
                    } else {
                        RangeRef::all()
                    };
                    let bands: Vec<(usize, RangeRef, StyleId)> = cx
                        .wb
                        .sheet(sheet)
                        .map(|sh| {
                            sh.style_bands
                                .iter()
                                .enumerate()
                                .filter_map(|(i, b)| b.range.intersection(&strip).map(|inter| (i, inter, b.style)))
                                .collect()
                        })
                        .unwrap_or_default();
                    let mut claimed: Vec<RangeRef> = Vec::new();
                    let mut overlays: Vec<(RangeRef, StyleId, usize)> = Vec::new();
                    for (idx, inter, style) in bands.iter().rev() {
                        let mut regions = vec![*inter];
                        for cut in &claimed {
                            regions = regions.into_iter().flat_map(|reg| rect_subtract(reg, *cut)).collect();
                            if regions.is_empty() {
                                break;
                            }
                        }
                        for region in regions {
                            let derived = cache.derive(&mut cx.wb.styles, *style, &f);
                            if derived != *style {
                                overlays.push((region, derived, *idx));
                            }
                            claimed.push(region);
                        }
                    }
                    for (region, derived, src) in overlays {
                        let sh = cx.sheet_mut(sheet)?;
                        // A band wholly inside the strip and older than the band this overlay
                        // derives from was already shadowed there; dropping it keeps repeated
                        // whole-line formats from stacking bands. Newer bands stay: their own
                        // overlay (pushed earlier above) still answers their piece.
                        let mut i = 0usize;
                        sh.style_bands.retain(|b| {
                            let drop_old = i < src && region.contains_range(&b.range);
                            i += 1;
                            !drop_old
                        });
                        sh.style_bands.push(cella_model::StyleBand { range: region, style: derived });
                    }
                }
                // Existing cells in those lines.
                let cells: Vec<(CellRef, StyleId)> =
                    cx.wb.sheet(sheet).map(|sh| sh.cells.iter_range(*r).map(|(c, x)| (c, x.style)).collect()).unwrap_or_default();
                for (c, st) in &cells {
                    let new = cache.derive(&mut cx.wb.styles, *st, &f);
                    cx.sheet_mut(sheet)?.set_style(*c, new);
                }
                // Formatting touched these cells: re-fit their rows (Excel auto-fits).
                if !never_fit {
                    cx.fit_rows.extend(cells.iter().map(|(c, _)| (sheet, c.row)));
                }
                continue;
            }
            // One style a rectangle instead of a cell a blank (gaps §32, slice 2 of
            // plan/STYLE-BANDS.md): the cap is an interaction budget, and a rectangle whose
            // unstored cells all read one style is one answer, not {count} of them. Past the cap
            // that is the only way through; below it, a large rectangle takes the same band
            // because the per-cell walk materialised a stored cell for every blank — 300k cells
            // of stored blanks for one alignment click, each one copied into the undo snapshot
            // the click pushed. The band carries the blanks; stored cells keep their own style
            // (it beats the band), so they are derived exactly as the per-cell path derives them.
            let count = r.count();
            let base = cx.wb.sheet(sheet).and_then(|sh| line_style_of(sh, *r));
            if count > MAX_CELL_STYLES && base.is_none() {
                return Err(bad(
                    "format",
                    format!(
                        "selection too large to format cell by cell: {} cells, and the limit is {MAX_CELL_STYLES}; \
                         format whole rows or columns (one style each), or split the range",
                        count
                    ),
                ));
            }
            let chart = cx.wb.sheet(sheet).is_some_and(|sh| sh.is_chart_sheet());
            if let Some(base) = base.filter(|_| count > MAX_CELL_STYLES || (count >= MIN_BAND_CELLS && !chart)) {
                let band = cache.derive(&mut cx.wb.styles, base, &f);
                if band != base {
                    let sh = cx.sheet_mut(sheet)?;
                    // No identical-band shortcut: an older band with this range and the derived
                    // style can sit shadowed under the newer covering band `base` came from, and
                    // skipping the push then would leave the blanks reading `base` — the new
                    // style never lands. The retain prunes every band wholly inside, the push
                    // replaces them; re-applying the same style derives band == base above and
                    // never reaches here, so bands still do not stack.
                    sh.style_bands.retain(|b| !r.contains_range(&b.range));
                    sh.style_bands.push(cella_model::StyleBand { range: *r, style: band });
                }
                // Stored cells only, written a row at a time: one band lookup a row instead of a
                // get+set pair a cell, and the clones `iter_range` already made are the write-back.
                let cells: Vec<(CellRef, cella_model::Cell)> = cx.wb.sheet(sheet).map(|sh| sh.cells.iter_range(*r).collect()).unwrap_or_default();
                let mut row_buf: Vec<(u32, cella_model::Cell)> = Vec::new();
                let mut buf_row: Option<u32> = None;
                for (c, mut cell) in cells {
                    let new = cache.derive(&mut cx.wb.styles, cell.style, &f);
                    if new == cell.style {
                        continue;
                    }
                    if buf_row != Some(c.row) {
                        if let Some(row) = buf_row.take()
                            && !row_buf.is_empty()
                        {
                            cx.sheet_mut(sheet)?.set_row_cells(row, &mut row_buf);
                        }
                        buf_row = Some(c.row);
                        if !never_fit {
                            cx.fit_rows.push((sheet, c.row));
                        }
                    }
                    cell.style = new;
                    row_buf.push((c.col, cell));
                }
                if let Some(row) = buf_row.take()
                    && !row_buf.is_empty()
                {
                    cx.sheet_mut(sheet)?.set_row_cells(row, &mut row_buf);
                }
                continue;
            }
            let mut last_fit_row: Option<u32> = None;
            for c in r.iter() {
                let st = cx.wb.sheet(sheet).map(|sh| sh.style_id(c)).unwrap_or_default();
                let new = cache.derive(&mut cx.wb.styles, st, &f);
                if new != st {
                    cx.sheet_mut(sheet)?.set_style(c, new);
                    // Only a row a stored cell changed can have a new automatic height; fitting
                    // every row of the rectangle re-walked each one's cells for nothing (and,
                    // where the walk materialised blanks, found the blanks it had just made).
                    if !never_fit && last_fit_row != Some(c.row) {
                        cx.fit_rows.push((sheet, c.row));
                        last_fit_row = Some(c.row);
                    }
                }
            }
        }
        Ok(Json::Null)
    })
}

/// Cells one selection may touch when the format is written per cell — Excel applies a format to a
/// whole sheet, Cella stores a style per cell, so a rectangle is O(cells) work and stored cells.
///
/// Measured on 11-26 (`crates/engine/examples/format_range.rs`, release, 1M rows × 8 or 16 columns):
/// a bold pass over **4M cells is 0.4 s** (the cap), **8M 0.82 s**, **16M 1.52 s** — and a pass that
/// changes nothing is 0.18 s at 8M, so the writes are most of it. The cap stays at 4M: a quarter of a
/// second for a rectangle is the interaction budget. The fix for whole-sheet formatting is a
/// range-level style (one style a rectangle, expanded by the renderer, the writer and `cell.get`),
/// which is a design change, not a bigger number (gaps §32).
///
/// Whole **rows and columns** do not come here: the line-style path above stores one style a row or a
/// column, so "select all, bold" on a full sheet is a 16,384-column walk, not 17 billion cells.
const MAX_CELL_STYLES: u64 = 4_000_000;

/// Rectangles at least this large take one style band instead of a stored cell a blank, when
/// every blank in them reads one style (see the band branch in `apply_style`). 65,536 cells is
/// where the per-cell walk stops being a sub-millisecond detail: past it, materialising the
/// blanks costs more than the band's one push plus the stored cells' own derives, and every
/// stored blank is also copied into the undo snapshot and expanded again by the file writer.
/// Below it, ordinary selections keep their per-cell cells, so a save or a structural edit has
/// no band to expand for a range nobody will format twice.
const MIN_BAND_CELLS: u64 = 65_536;

/// The style of the active cell (what toggles read).
pub(crate) fn active_style(s: &Session) -> Result<Style> {
    let d = s.doc()?;
    let sh = d.wb.active().ok_or(EngineError::NoDocument)?;
    Ok(d.wb.styles.get(sh.style_id(d.selection.active)).clone())
}

fn toggle(s: &mut Session, p: &Json, get: fn(&Style) -> bool, set: fn(&mut Style, bool)) -> Result<Json> {
    let on = match bool_param(p, "on") {
        Some(v) => v,
        None => !get(&active_style(s)?),
    };
    apply_style(s, p, |st| set(st, on))?;
    Ok(json!({"on": on}))
}

fn underline(s: &mut Session, p: &Json) -> Result<Json> {
    // Naming a style is a choice, not a toggle: the menu's "Double Underline" sets a double line
    // even on a cell that already has a single one. Without a style it is the button, and a
    // button turns any underline off before it turns one on again.
    let named = str_param(p, "style").is_some();
    let style = match str_param(p, "style").unwrap_or("single") {
        "double" => Underline::Double,
        "singleAccounting" => Underline::SingleAccounting,
        "doubleAccounting" => Underline::DoubleAccounting,
        "none" => Underline::None,
        _ => Underline::Single,
    };
    let cur = active_style(s)?.font.underline;
    let on = bool_param(p, "on").unwrap_or(named || cur == Underline::None);
    let u = if on { style } else { Underline::None };
    apply_style(s, p, |st| st.font.underline = u)?;
    Ok(json!({"on": on}))
}

fn font_name(s: &mut Session, p: &Json) -> Result<Json> {
    let Some(name) = str_param(p, "name").map(str::to_string) else { return Err(bad("home.fontName", "missing `name`")) };
    apply_style(s, p, |st| {
        st.font.name = name.clone();
        st.font.charset = None;
        st.font.family = None;
    })
}

fn font_size(s: &mut Session, p: &Json) -> Result<Json> {
    let size = f64_param(p, "size").ok_or_else(|| bad("home.fontSize", "missing `size`"))?;
    if !(1.0..=409.0).contains(&size) {
        return Err(EngineError::Other("The number must be between 1 and 409.".into()));
    }
    let size = ((size * 2.0).round() / 2.0) as f32;
    apply_style(s, p, |st| st.font.size = size)
}

const SIZES: [f32; 16] = [8.0, 9.0, 10.0, 11.0, 12.0, 14.0, 16.0, 18.0, 20.0, 24.0, 28.0, 36.0, 48.0, 72.0, 96.0, 409.0];

fn step_font(s: &mut Session, p: &Json, up: bool) -> Result<Json> {
    let cur = active_style(s)?.font.size;
    let next =
        if up { SIZES.iter().copied().find(|x| *x > cur).unwrap_or(409.0) } else { SIZES.iter().rev().copied().find(|x| *x < cur).unwrap_or(1.0) };
    apply_style(s, p, |st| st.font.size = next)?;
    Ok(json!({"size": next}))
}

pub(crate) fn color_param(v: Option<&Json>) -> Option<Color> {
    match v? {
        Json::String(s) if s.eq_ignore_ascii_case("auto") || s.eq_ignore_ascii_case("automatic") || s.eq_ignore_ascii_case("none") => {
            Some(Color::Auto)
        }
        Json::String(s) => Color::from_hex(s),
        Json::Object(o) => {
            let theme = o.get("theme")?.as_u64()? as u8;
            let tint = o.get("tint").and_then(Json::as_f64).unwrap_or(0.0);
            Some(Color::Theme(theme.min(11), (tint.clamp(-1.0, 1.0) * 1000.0) as i16))
        }
        _ => None,
    }
}

fn font_color(s: &mut Session, p: &Json) -> Result<Json> {
    let c = color_param(p.get("color")).ok_or_else(|| bad("home.fontColor", "missing or invalid `color`"))?;
    apply_style(s, p, |st| st.font.color = c)
}

fn fill_color(s: &mut Session, p: &Json) -> Result<Json> {
    let c = color_param(p.get("color")).ok_or_else(|| bad("home.fillColor", "missing or invalid `color`"))?;
    apply_style_ex(s, p, |st| st.fill = if c == Color::Auto { Fill::default() } else { Fill::solid(c) }, true)
}

fn border_style(name: &str) -> BorderStyle {
    match name {
        "medium" => BorderStyle::Medium,
        "thick" => BorderStyle::Thick,
        "dashed" => BorderStyle::Dashed,
        "dotted" => BorderStyle::Dotted,
        "double" => BorderStyle::Double,
        "hair" => BorderStyle::Hair,
        "mediumDashed" => BorderStyle::MediumDashed,
        "dashDot" => BorderStyle::DashDot,
        "mediumDashDot" => BorderStyle::MediumDashDot,
        "dashDotDot" => BorderStyle::DashDotDot,
        "slantDashDot" => BorderStyle::SlantDashDot,
        "none" => BorderStyle::None,
        _ => BorderStyle::Thin,
    }
}

fn borders(s: &mut Session, p: &Json) -> Result<Json> {
    let preset = str_param(p, "preset").unwrap_or("bottom").to_string();
    let color = color_param(p.get("color")).unwrap_or(Color::Auto);
    let base = border_style(str_param(p, "style").unwrap_or("thin"));
    let sheet = target_sheet(s, p)?;
    let ranges = target_ranges(s, p)?;
    if s.doc()?.wb.sheet(sheet).is_some_and(|sh| sh.protection.as_ref().is_some_and(|pr| !pr.format_cells)) {
        return Err(EngineError::Other("The cell or chart you're trying to change is on a protected sheet.".into()));
    }
    edit(s, |cx| {
        for r in &ranges {
            if r.count() > 2_000_000 {
                return Err(bad("home.borders", "selection too large"));
            }
            for c in r.iter() {
                let (top, bottom, left, right) = (c.row == r.start.row, c.row == r.end.row, c.col == r.start.col, c.col == r.end.col);
                let st = cx.wb.sheet(sheet).map(|sh| sh.style_id(c)).unwrap_or_default();
                let line = |style: BorderStyle| BorderLine { style, color };
                let new = cx.wb.styles.derive(st, |s| {
                    let b = &mut s.borders;
                    match preset.as_str() {
                        "none" => *b = Borders::default(),
                        "all" => {
                            b.top = line(base);
                            b.bottom = line(base);
                            b.left = line(base);
                            b.right = line(base);
                        }
                        "outside" | "thickOutside" => {
                            let st = if preset == "thickOutside" { BorderStyle::Thick } else { base };
                            if top {
                                b.top = line(st);
                            }
                            if bottom {
                                b.bottom = line(st);
                            }
                            if left {
                                b.left = line(st);
                            }
                            if right {
                                b.right = line(st);
                            }
                        }
                        "inside" | "insideHorizontal" | "insideVertical" => {
                            if preset != "insideVertical" {
                                if !top {
                                    b.top = line(base);
                                }
                                if !bottom {
                                    b.bottom = line(base);
                                }
                            }
                            if preset != "insideHorizontal" {
                                if !left {
                                    b.left = line(base);
                                }
                                if !right {
                                    b.right = line(base);
                                }
                            }
                        }
                        "top" if top => b.top = line(base),
                        "bottom" if bottom => b.bottom = line(base),
                        "left" if left => b.left = line(base),
                        "right" if right => b.right = line(base),
                        "thickBottom" if bottom => b.bottom = line(BorderStyle::Thick),
                        "doubleBottom" if bottom => b.bottom = line(BorderStyle::Double),
                        "topBottom" => {
                            if top {
                                b.top = line(base);
                            }
                            if bottom {
                                b.bottom = line(base);
                            }
                        }
                        "topThickBottom" => {
                            if top {
                                b.top = line(base);
                            }
                            if bottom {
                                b.bottom = line(BorderStyle::Thick);
                            }
                        }
                        "topDoubleBottom" => {
                            if top {
                                b.top = line(base);
                            }
                            if bottom {
                                b.bottom = line(BorderStyle::Double);
                            }
                        }
                        "diagonalDown" => b.diag_down = line(base),
                        "diagonalUp" => b.diag_up = line(base),
                        _ => {}
                    }
                });
                cx.sheet_mut(sheet)?.set_style(c, new);
                if preset == "none" {
                    // A shared line can be stored on either cell. Selected cells are handled
                    // by this loop; remove only facing edges outside this range.
                    for (boundary, dr, dc) in [(top, -1, 0), (bottom, 1, 0), (left, 0, -1), (right, 0, 1)] {
                        if !boundary {
                            continue;
                        }
                        let Some(neighbor) = c.offset(dr, dc) else { continue };
                        let st = cx.wb.sheet(sheet).map(|sh| sh.style_id(neighbor)).unwrap_or_default();
                        let new = cx.wb.styles.derive(st, |s| {
                            let edge = match (dr, dc) {
                                (-1, _) => &mut s.borders.bottom,
                                (1, _) => &mut s.borders.top,
                                (_, -1) => &mut s.borders.right,
                                _ => &mut s.borders.left,
                            };
                            *edge = BorderLine::default();
                        });
                        if new != st {
                            cx.sheet_mut(sheet)?.set_style(neighbor, new);
                        }
                    }
                }
            }
        }
        Ok(Json::Null)
    })
}

fn format_cells(s: &mut Session, p: &Json) -> Result<Json> {
    let Some(patch) = p.get("style").map(snake_case_keys) else {
        // Menu invocation without params: the UI opens the dialog.
        s.ui_requests.push(crate::UiRequest::Dialog("formatCells".into(), json!({})));
        return ok();
    };
    // Validate by merging into the active style once.
    let base = serde_json::to_value(active_style(s)?).map_err(|e| EngineError::Other(e.to_string()))?;
    let merged = merge_json(base, &patch);
    let _: Style = serde_json::from_value(merged).map_err(|e| bad("home.formatCells", e.to_string()))?;
    apply_style(s, p, |st| {
        if let Ok(cur) = serde_json::to_value(&*st)
            && let Ok(new) = serde_json::from_value::<Style>(merge_json(cur, &patch))
        {
            *st = new;
        }
    })
}

/// The style patch with camelCase keys (`numFmt`, `diagDown`, as documented) renamed to the
/// style's own snake_case (`num_fmt`, `diag_down`). Keys starting with a capital (`Rgb`) stay.
fn snake_case_keys(v: &Json) -> Json {
    match v {
        Json::Object(m) => Json::Object(
            m.iter()
                .map(|(k, v)| {
                    let key = if k.starts_with(|c: char| c.is_ascii_lowercase()) {
                        k.chars().fold(String::new(), |mut out, c| {
                            if c.is_ascii_uppercase() {
                                out.push('_');
                            }
                            out.push(c.to_ascii_lowercase());
                            out
                        })
                    } else {
                        k.clone()
                    };
                    (key, snake_case_keys(v))
                })
                .collect(),
        ),
        other => other.clone(),
    }
}

/// Deep-merges `patch` into `base` (objects merge, everything else replaces).
pub(crate) fn merge_json(mut base: Json, patch: &Json) -> Json {
    match (&mut base, patch) {
        (Json::Object(b), Json::Object(p)) => {
            for (k, v) in p {
                let cur = b.remove(k).unwrap_or(Json::Null);
                b.insert(k.clone(), merge_json(cur, v));
            }
            base
        }
        (_, p) => p.clone(),
    }
}

fn halign(s: &mut Session, p: &Json, a: HAlign) -> Result<Json> {
    // Clicking the alignment the cell already has leaves it alone, the way Excel does: the button
    // is a choice of one of three, not a toggle, so pressing the pressed one is a no-op. (It used
    // to fall back to General, which looked like a stray click had wiped the formatting.)
    apply_style_ex(s, p, |st| st.align.h = a, true)
}

fn valign(s: &mut Session, p: &Json, a: VAlign) -> Result<Json> {
    apply_style(s, p, |st| st.align.v = a)
}

fn indent(s: &mut Session, p: &Json, d: i32) -> Result<Json> {
    apply_style(s, p, |st| {
        st.align.indent = (st.align.indent as i32 + d).clamp(0, 250) as u8;
        if st.align.indent > 0 && matches!(st.align.h, HAlign::General | HAlign::Center | HAlign::Fill | HAlign::Justify | HAlign::CenterAcross) {
            st.align.h = HAlign::Left;
        }
    })
}

fn orientation(s: &mut Session, p: &Json) -> Result<Json> {
    let angle: i16 = match p.get("angle") {
        Some(Json::Number(n)) => n.as_f64().unwrap_or(0.0).clamp(-90.0, 90.0) as i16,
        Some(Json::String(t)) => match t.as_str() {
            "vertical" => 255,
            "counterclockwise" => 45,
            "clockwise" => -45,
            "up" => 90,
            "down" => -90,
            _ => 0,
        },
        _ => 0,
    };
    apply_style(s, p, |st| st.align.rotation = angle)
}

/// Most rows Merge Across will merge in one call. Whole-column selections are clipped to the used
/// range first (an empty row has nothing to merge), and past this many rows the command refuses
/// instead of spending a million merge ranges on a selection that large.
const MAX_MERGE_ACROSS_ROWS: u32 = 100_000;

/// The last row Merge Across touches for `r`: the selection stops at the sheet's used range, so
/// `F:G` on a two-row sheet merges two rows, not 1,048,576.
fn across_last_row(r: RangeRef, used_end: Option<u32>) -> u32 {
    used_end.map_or(r.start.row, |end| end.max(r.start.row)).min(r.end.row)
}

fn merge(s: &mut Session, p: &Json, how: &str) -> Result<Json> {
    let sheet = target_sheet(s, p)?;
    let ranges = target_ranges(s, p)?;
    let how =
        if how == "center" && s.doc()?.wb.sheet(sheet).is_some_and(|sh| ranges.iter().all(|r| sh.merges.contains(r))) { "unmerge" } else { how };
    if how == "across" {
        // Checked before the edit, so a refused selection leaves the sheet as it was.
        let d = s.doc()?;
        let used_end = d.wb.sheet(sheet).and_then(|sh| sh.used_range()).map(|u| u.end.row);
        let rows: u64 = ranges.iter().map(|r| u64::from(across_last_row(*r, used_end) - r.start.row) + 1).sum();
        if rows > u64::from(MAX_MERGE_ACROSS_ROWS) {
            return Err(bad(
                "home.mergeAcross",
                format!("Merge Across over {rows} rows would make that many merged cells; select at most {MAX_MERGE_ACROSS_ROWS} rows."),
            ));
        }
    }
    edit(s, |cx| {
        let mut touched = Vec::new();
        // Areas whose merging changes: a merged cell blocks a dynamic array's spill.
        let mut areas: Vec<RangeRef> = ranges.clone();
        for r in &ranges {
            let sh = cx.sheet_mut(sheet)?;
            areas.extend(sh.merges.iter().filter(|m| m.intersects(r)));
            sh.merges.retain(|m| !m.intersects(r));
            match how {
                "unmerge" => {}
                "across" => {
                    let used_end = sh.used_range().map(|u| u.end.row);
                    for row in r.start.row..=across_last_row(*r, used_end) {
                        let m = RangeRef::new(CellRef::new(row, r.start.col), CellRef::new(row, r.end.col));
                        if !m.is_single() {
                            sh.merges.push(m);
                            // As below: only the first value of each row survives.
                            let others: Vec<CellRef> = sh.cells.iter_range(m).map(|(c, _)| c).filter(|c| *c != m.start).collect();
                            for c in others {
                                if let Some(mut cell) = sh.cells.get(c) {
                                    cell.value = cella_core::Value::Empty;
                                    cell.formula = None;
                                    sh.set_cell(c, cell);
                                }
                                touched.push((sheet, c));
                            }
                        }
                    }
                }
                _ => {
                    if !r.is_single() {
                        sh.merges.push(*r);
                    }
                    // Only the upper-left value survives (Excel warns about this).
                    if r.count() <= 1_000_000 {
                        let others: Vec<CellRef> = sh.cells.iter_range(*r).map(|(c, _)| c).filter(|c| *c != r.start).collect();
                        for c in others {
                            if let Some(mut cell) = sh.cells.get(c) {
                                cell.value = cella_core::Value::Empty;
                                cell.formula = None;
                                sh.set_cell(c, cell);
                            }
                            touched.push((sheet, c));
                        }
                    }
                }
            }
        }
        // Spills over the areas, and blocked ones that could reach them, are evaluated again. The
        // blocked scan is one pass over the areas' bounding box, not one per area: Merge Across of
        // a many-row selection would otherwise walk the sheet once per row (a hang the fuzzer found).
        let sh = cx.sheet_mut(sheet)?;
        for a in &areas {
            touched.extend(sh.spill_ranges.iter().filter(|(_, r)| r.intersects(a)).map(|(anchor, _)| (sheet, *anchor)));
        }
        let reach_end =
            areas.iter().fold(None::<CellRef>, |acc, a| Some(acc.map_or(a.end, |e| CellRef::new(e.row.max(a.end.row), e.col.max(a.end.col)))));
        if let Some(end) = reach_end {
            let reach = RangeRef::new(CellRef::new(0, 0), end);
            let blocked =
                sh.cells.iter_range(reach).filter(|(_, x)| x.formula.is_some() && x.value == cella_core::Value::Error(cella_core::CellError::Spill));
            touched.extend(blocked.map(|(c, _)| (sheet, c)));
        }
        cx.changed.extend(touched);
        Ok(())
    })?;
    if how == "center" {
        apply_style(s, p, |st| st.align.h = HAlign::Center)?;
    }
    ok()
}

/// Ribbon format names → codes.
pub fn format_code_for(name: &str) -> &str {
    match name {
        "General" => "General",
        "Number" => "0.00",
        "Currency" => "\"$\"#,##0.00",
        "Accounting" => ACCOUNTING,
        "Short Date" => "m/d/yyyy",
        "Long Date" => "[$-F800]dddd, mmmm dd, yyyy",
        "Time" => "[$-F400]h:mm:ss AM/PM",
        "Percentage" => "0.00%",
        "Fraction" => "# ?/?",
        "Scientific" => "0.00E+00",
        "Text" => "@",
        "Comma" => COMMA,
        other => other,
    }
}

fn number_format(s: &mut Session, p: &Json) -> Result<Json> {
    let code = str_param(p, "code")
        .map(str::to_string)
        .or_else(|| str_param(p, "format").map(|f| format_code_for(f).to_string()))
        .ok_or_else(|| bad("home.numberFormat", "missing `format` or `code`"))?;
    set_fmt(s, p, &code)
}

fn set_fmt(s: &mut Session, p: &Json, code: &str) -> Result<Json> {
    let nf = NumFmt::new(code);
    apply_style(s, p, |st| st.num_fmt = nf.clone())
}

/// Adds or removes one decimal place in the number format (Increase/Decrease Decimal).
pub fn adjust_decimals(code: &str, value: &cella_core::Value, delta: i32) -> String {
    if code == "General" {
        // Start from the displayed number of decimals.
        let text = value.as_f64().map(cella_core::number_to_text).unwrap_or_default();
        let dec = text.split_once('.').map_or(0, |(_, d)| d.len()) as i32;
        let n = (dec + delta).max(0) as usize;
        return if n == 0 { "0".into() } else { format!("0.{}", "0".repeat(n)) };
    }
    let sections: Vec<String> = code
        .split(';')
        .map(|sec| {
            // Find the last digit placeholder run before any exponent / percent etc.
            let chars: Vec<char> = sec.chars().collect();
            let mut in_quote = false;
            let mut in_bracket = false;
            let mut last_digit = None;
            let mut point = None;
            for (i, c) in chars.iter().enumerate() {
                if *c == '"' {
                    in_quote = !in_quote;
                }
                if *c == '[' && !in_quote {
                    in_bracket = true;
                }
                if *c == ']' && !in_quote {
                    in_bracket = false;
                    continue;
                }
                if in_quote || in_bracket {
                    continue;
                }
                if matches!(c, '0' | '#' | '?') {
                    last_digit = Some(i);
                }
                if *c == '.' && point.is_none() {
                    point = Some(i);
                }
                if matches!(c, 'E' | 'e') {
                    break;
                }
            }
            let Some(ld) = last_digit else { return sec.to_string() };
            let mut out: Vec<char> = chars.clone();
            if delta > 0 {
                match point {
                    Some(_) => out.insert(ld + 1, '0'),
                    None => {
                        out.insert(ld + 1, '0');
                        out.insert(ld + 1, '.');
                    }
                }
            } else if let Some(pt) = point
                && ld > pt
            {
                out.remove(ld);
                if ld == pt + 1 {
                    out.remove(pt);
                }
            }
            out.into_iter().collect()
        })
        .collect();
    sections.join(";")
}

fn decimals(s: &mut Session, p: &Json, delta: i32) -> Result<Json> {
    let d = s.doc()?;
    let sh = d.wb.active().ok_or(EngineError::NoDocument)?;
    let a = d.selection.active;
    let code = d.wb.styles.get(sh.style_id(a)).num_fmt.as_str().to_string();
    let new = adjust_decimals(&code, &sh.value(a), delta);
    set_fmt(s, p, &new)
}

/// Built-in cell styles (our own palette).
pub fn builtin_cell_style(name: &str, theme: &Theme) -> Option<Style> {
    let _ = theme;
    let mut s = Style::default();
    let accent = |i: u8, tint: i16| Color::Theme(i, tint);
    match name {
        "Normal" => {}
        "Good" => {
            s.fill = Fill::solid(Color::rgb(0xC6, 0xEF, 0xCE));
            s.font.color = Color::rgb(0x00, 0x61, 0x00);
        }
        "Bad" => {
            s.fill = Fill::solid(Color::rgb(0xFF, 0xC7, 0xCE));
            s.font.color = Color::rgb(0x9C, 0x00, 0x06);
        }
        "Neutral" => {
            s.fill = Fill::solid(Color::rgb(0xFF, 0xEB, 0x9C));
            s.font.color = Color::rgb(0x9C, 0x57, 0x00);
        }
        "Calculation" => {
            s.fill = Fill::solid(Color::rgb(0xF2, 0xF2, 0xF2));
            s.font.color = Color::rgb(0xFA, 0x7D, 0x00);
            s.font.bold = true;
            let l = BorderLine { style: BorderStyle::Thin, color: Color::rgb(0x7F, 0x7F, 0x7F) };
            s.borders = Borders { left: l, right: l, top: l, bottom: l, ..Default::default() };
        }
        "Check Cell" => {
            s.fill = Fill::solid(Color::rgb(0xA5, 0xA5, 0xA5));
            s.font.color = Color::rgb(0xFF, 0xFF, 0xFF);
            s.font.bold = true;
            let l = BorderLine { style: BorderStyle::Double, color: Color::rgb(0x3F, 0x3F, 0x3F) };
            s.borders = Borders { left: l, right: l, top: l, bottom: l, ..Default::default() };
        }
        "Explanatory Text" => {
            s.font.italic = true;
            s.font.color = Color::rgb(0x7F, 0x7F, 0x7F);
        }
        "Input" => {
            s.fill = Fill::solid(Color::rgb(0xFF, 0xCC, 0x99));
            s.font.color = Color::rgb(0x3F, 0x3F, 0x76);
            let l = BorderLine { style: BorderStyle::Thin, color: Color::rgb(0x7F, 0x7F, 0x7F) };
            s.borders = Borders { left: l, right: l, top: l, bottom: l, ..Default::default() };
        }
        "Linked Cell" => {
            s.font.color = Color::rgb(0xFA, 0x7D, 0x00);
            s.borders.bottom = BorderLine { style: BorderStyle::Double, color: Color::rgb(0xFF, 0x80, 0x01) };
        }
        "Note" => {
            s.fill = Fill::solid(Color::rgb(0xFF, 0xFF, 0xCC));
            let l = BorderLine { style: BorderStyle::Thin, color: Color::rgb(0xB2, 0xB2, 0xB2) };
            s.borders = Borders { left: l, right: l, top: l, bottom: l, ..Default::default() };
        }
        "Output" => {
            s.fill = Fill::solid(Color::rgb(0xF2, 0xF2, 0xF2));
            s.font.color = Color::rgb(0x3F, 0x3F, 0x3F);
            s.font.bold = true;
            let l = BorderLine { style: BorderStyle::Thin, color: Color::rgb(0x3F, 0x3F, 0x3F) };
            s.borders = Borders { left: l, right: l, top: l, bottom: l, ..Default::default() };
        }
        "Warning Text" => s.font.color = Color::rgb(0xFF, 0x00, 0x00),
        "Title" => {
            s.font.size = 18.0;
            s.font.color = Color::Theme(3, 0);
            s.font.name = theme.major_font.clone();
        }
        "Heading 1" => {
            s.font.size = 15.0;
            s.font.bold = true;
            s.font.color = Color::Theme(3, 0);
            s.borders.bottom = BorderLine { style: BorderStyle::Thick, color: accent(4, 0) };
        }
        "Heading 2" => {
            s.font.size = 13.0;
            s.font.bold = true;
            s.font.color = Color::Theme(3, 0);
            s.borders.bottom = BorderLine { style: BorderStyle::Thick, color: accent(4, 500) };
        }
        "Heading 3" => {
            s.font.bold = true;
            s.font.color = Color::Theme(3, 0);
            s.borders.bottom = BorderLine { style: BorderStyle::Medium, color: accent(4, 400) };
        }
        "Heading 4" => {
            s.font.bold = true;
            s.font.color = Color::Theme(3, 0);
        }
        "Total" => {
            s.font.bold = true;
            s.borders.top = BorderLine { style: BorderStyle::Thin, color: accent(4, 0) };
            s.borders.bottom = BorderLine { style: BorderStyle::Double, color: accent(4, 0) };
        }
        "Currency" => s.num_fmt = NumFmt::new(ACCOUNTING),
        "Comma" => s.num_fmt = NumFmt::new(COMMA),
        "Percent" => s.num_fmt = NumFmt::new("0%"),
        "Currency [0]" => s.num_fmt = NumFmt::new("_(\"$\"* #,##0_);_(\"$\"* \\(#,##0\\);_(\"$\"* \"-\"_);_(@_)"),
        "Comma [0]" => s.num_fmt = NumFmt::new("_(* #,##0_);_(* \\(#,##0\\);_(* \"-\"_);_(@_)"),
        n => {
            // AccentN, 20%/40%/60% - AccentN
            let (pct, rest) = match n.split_once("% - ") {
                Some((p, r)) => (p.parse::<i16>().ok(), r),
                None => (None, n),
            };
            let i: u8 = rest.strip_prefix("Accent")?.parse().ok()?;
            if !(1..=6).contains(&i) {
                return None;
            }
            match pct {
                None => {
                    s.fill = Fill::solid(accent(3 + i, 0));
                    s.font.color = Color::Theme(0, 0);
                }
                Some(p) => {
                    s.fill = Fill::solid(accent(3 + i, (1000 - p * 10).clamp(0, 1000)));
                    s.font.color = if p >= 60 { Color::Theme(0, 0) } else { Color::Theme(1, 0) };
                }
            }
        }
    }
    Some(s)
}

pub const CELL_STYLE_NAMES: &[&str] = &[
    "Normal",
    "Bad",
    "Good",
    "Neutral",
    "Calculation",
    "Check Cell",
    "Explanatory Text",
    "Input",
    "Linked Cell",
    "Note",
    "Output",
    "Warning Text",
    "Heading 1",
    "Heading 2",
    "Heading 3",
    "Heading 4",
    "Title",
    "Total",
    "20% - Accent1",
    "20% - Accent2",
    "20% - Accent3",
    "20% - Accent4",
    "20% - Accent5",
    "20% - Accent6",
    "40% - Accent1",
    "40% - Accent2",
    "40% - Accent3",
    "40% - Accent4",
    "40% - Accent5",
    "40% - Accent6",
    "60% - Accent1",
    "60% - Accent2",
    "60% - Accent3",
    "60% - Accent4",
    "60% - Accent5",
    "60% - Accent6",
    "Accent1",
    "Accent2",
    "Accent3",
    "Accent4",
    "Accent5",
    "Accent6",
    "Comma",
    "Comma [0]",
    "Currency",
    "Currency [0]",
    "Percent",
];

fn cell_style(s: &mut Session, p: &Json) -> Result<Json> {
    let name = str_param(p, "name").unwrap_or("Normal").to_string();
    let d = s.doc()?;
    let style =
        d.wb.cell_styles
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(&name))
            .map(|(_, s)| s.clone())
            .or_else(|| builtin_cell_style(&name, &d.wb.theme));
    let Some(style) = style else { return Err(bad("home.cellStyle", format!("unknown cell style `{name}`"))) };
    // Number-format styles only change the number format.
    let only_fmt = matches!(name.as_str(), "Comma" | "Comma [0]" | "Currency" | "Currency [0]" | "Percent");
    apply_style(s, p, move |st| {
        if only_fmt {
            st.num_fmt = style.num_fmt.clone();
        } else {
            let keep_fmt = st.num_fmt.clone();
            *st = style.clone();
            if style.num_fmt.as_str() == "General" {
                st.num_fmt = keep_fmt;
            }
        }
    })
}

// ---------------------------------------------------------------- sizes

/// The sheet and the row (or column) spans a size or visibility command works on. The lines are
/// `rows`/`cols` (`"2:5"`, `"B:B,D:F"`, optionally `Sheet!`-prefixed), else the selection's; the
/// sheet is `sheet`, else the prefix, else the active one. The selection belongs to the active
/// sheet, so another sheet needs explicit lines.
fn line_targets(s: &Session, p: &Json, rows: bool) -> Result<(usize, Vec<(u32, u32)>)> {
    let key = if rows { "rows" } else { "cols" };
    let mut sheet = target_sheet(s, p)?;
    if let Some(t) = str_param(p, key) {
        let (prefix, body) = split_sheet(t);
        if let Some(name) = prefix {
            let named = s.doc()?.wb.sheet_index(&name).ok_or_else(|| bad(key, format!("no sheet named `{name}`")))?;
            if p.get("sheet").is_some_and(|v| !v.is_null()) && named != sheet {
                return Err(bad(key, format!("`{t}` names a sheet other than `sheet`")));
            }
            sheet = named;
        }
        // A comma-separated list ("B:B,D:F") targets several areas, like a multi-area selection.
        let lines = body
            .split(',')
            .map(|part| {
                let r = parse_lines(part).ok_or_else(|| bad(key, format!("not a range: {part}")))?;
                Ok(if rows { (r.start.row, r.end.row) } else { (r.start.col, r.end.col) })
            })
            .collect::<Result<Vec<_>>>()?;
        return Ok((sheet, lines));
    }
    let d = s.doc()?;
    if sheet != d.wb.active_sheet {
        return Err(bad(key, format!("missing `{key}`: the selection is on the active sheet")));
    }
    Ok((sheet, d.selection.ranges.iter().map(|r| if rows { (r.start.row, r.end.row) } else { (r.start.col, r.end.col) }).collect()))
}

/// Sizes are pixels at 96 dpi, the model's unit (header drags send pixels). `points` (row height)
/// and `chars` (column width) take Excel's units, those of its Row Height and Column Width dialogs
/// and of the file (`ht` is in points).
fn row_height(s: &mut Session, p: &Json) -> Result<Json> {
    let h = match (f64_param(p, "height"), f64_param(p, "points")) {
        (Some(h), _) => {
            if !(0.0..=546.0).contains(&h) {
                return Err(EngineError::Other("Row height must be between 0 and 546 pixels (409.5 points).".into()));
            }
            h
        }
        (None, Some(pt)) => {
            if !(0.0..=409.5).contains(&pt) {
                return Err(EngineError::Other("Row height must be between 0 and 409.5 points.".into()));
            }
            pt * 4.0 / 3.0
        }
        _ => return Err(bad("home.rowHeight", "missing `height` (pixels) or `points`")),
    };
    let (si, lines) = line_targets(s, p, true)?;
    edit(s, |cx| {
        let sh = cx.sheet_mut(si)?;
        for (a, b) in lines {
            for r in a..=b.min(a.saturating_add(1_048_575)) {
                let e = sh.rows.entry(r).or_default();
                e.size = Some(h as f32);
                e.hidden = h == 0.0;
                e.custom = true;
            }
        }
        cx.visibility = true; // setting a height shows or hides rows: SUBTOTAL(10x) depends on it
        Ok(Json::Null)
    })
}

fn col_width(s: &mut Session, p: &Json) -> Result<Json> {
    let w = match (f64_param(p, "width"), f64_param(p, "chars")) {
        (Some(w), _) => {
            if !(0.0..=max_col_width()).contains(&w) {
                return Err(EngineError::Other(format!("Column width must be between 0 and {} pixels.", max_col_width())));
            }
            w
        }
        (None, Some(c)) => {
            if !(0.0..=255.0).contains(&c) {
                return Err(EngineError::Other("Column width must be between 0 and 255 characters.".into()));
            }
            // 255 characters is the widest the file format stores (and reads back as 1785 px):
            // a request for more pixels than that is the format's maximum, not a wider column.
            chars_to_points(c).min(max_col_width())
        }
        _ => return Err(bad("home.columnWidth", "missing `width` (pixels) or `chars`")),
    };
    // The file stores a width in 1/256 characters and a whole number of pixels, so a fractional
    // one would silently change on the next save: keep the width the file will give back.
    let w = w.round();
    let (si, lines) = line_targets(s, p, false)?;
    edit(s, |cx| {
        let sh = cx.sheet_mut(si)?;
        for (a, b) in lines {
            for c in a..=b {
                let e = sh.cols.entry(c).or_default();
                e.size = Some(w as f32);
                e.hidden = w == 0.0;
            }
        }
        Ok(Json::Null)
    })
}

/// The widest column the file format holds, in pixels: 255 characters (its maximum stored width)
/// at 7 px each plus the 5 px of padding, which is the width the reader gives back as 1785 px. The
/// 1800 px limit this replaces accepted widths the writer silently shrank on save.
pub(crate) const fn max_col_width() -> f64 {
    1785.0
}

/// Excel column width in characters (of the default font's digit width, 7 px) → pixels.
pub fn chars_to_points(c: f64) -> f64 {
    if c <= 0.0 {
        0.0
    } else if c < 1.0 {
        (c * 12.0).round()
    } else {
        (c * 7.0 + 5.0).round()
    }
}

pub use cella_model::points_to_chars;

/// Approximate text width in points for autofit (no font metrics in the engine: average glyph
/// widths for the default font; a front end with fonts measures instead, see `Session::text_width`).
pub fn approx_text_width(text: &str, size: f32, bold: bool) -> f32 {
    let mut w = 0.0;
    for c in text.chars() {
        w += match c {
            'i' | 'l' | 'j' | '\'' | '.' | ',' | ':' | ';' | '!' | '|' => 0.28,
            'f' | 't' | 'r' | 'I' | ' ' | '(' | ')' | '-' => 0.38,
            'm' | 'w' | 'M' | 'W' => 0.85,
            c if c.is_ascii_uppercase() => 0.65,
            c if c.is_ascii_digit() => 0.56,
            c if c.is_ascii() => 0.52,
            _ => 1.0,
        };
    }
    w * size * if bold { 1.07 } else { 1.0 } * 96.0 / 72.0
}

/// Distinct texts AutoFit measures exactly; past this many, `Session::text_width` is asked for a
/// quick measure so a huge column doesn't lay out every value.
const EXACT_TEXT_WIDTHS: usize = 2_000;

fn autofit_cols(s: &mut Session, p: &Json) -> Result<Json> {
    let (si, lines) = line_targets(s, p, false)?;
    let measure = s.text_width.clone();
    edit(s, |cx| {
        let Some(sh) = cx.wb.sheet(si) else { return Ok(Json::Null) };
        let mut widths = Vec::new();
        let mut measured: std::collections::HashMap<StyleId, std::collections::HashMap<String, f32>> = Default::default();
        let mut distinct = 0usize;
        let used = sh.used_range();
        for (a, b) in lines {
            for c in a..=b.min(a + 16383) {
                let Some(u) = used else { continue };
                let col = RangeRef::new(CellRef::new(u.start.row, c), CellRef::new(u.end.row, c));
                let mut max: f32 = 0.0;
                for (cell, _) in sh.cells.iter_range(col) {
                    if sh.merge_at(cell).is_some_and(|m| !m.is_single()) {
                        continue;
                    }
                    let id = sh.style_id(cell);
                    let st = cx.wb.styles.get(id);
                    let text = crate::display::cell_text(&cx.wb, sh, cell);
                    for line in text.lines() {
                        let w = match &measure {
                            Some(m) => {
                                let known = measured.entry(id).or_default();
                                match known.get(line) {
                                    Some(w) => *w,
                                    None => {
                                        let w = m(line, &st.font, distinct < EXACT_TEXT_WIDTHS);
                                        known.insert(line.to_owned(), w);
                                        distinct += 1;
                                        w
                                    }
                                }
                            }
                            None => approx_text_width(line, st.font.size, st.font.bold),
                        };
                        max = max.max(w + 6.0 + st.align.indent as f32 * 9.0 + sh.filter_button_space(cell));
                    }
                }
                if max > 0.0 {
                    widths.push((c, max.clamp(8.0, max_col_width() as f32)));
                }
            }
        }
        let sh = cx.sheet_mut(si)?;
        for (c, w) in widths {
            let e = sh.cols.entry(c).or_default();
            e.size = Some(w.ceil());
            e.hidden = false;
        }
        Ok(Json::Null)
    })
}

fn autofit_rows(s: &mut Session, p: &Json) -> Result<Json> {
    let (si, lines) = line_targets(s, p, true)?;
    edit(s, |cx| {
        for (a, b) in lines {
            let b = b.min(a + 100_000);
            if let Some(sh) = cx.wb.sheet_mut(si) {
                for r in a..=b {
                    if let Some(e) = sh.rows.get_mut(&r) {
                        e.custom = false;
                        e.hidden = false;
                    }
                }
            }
            cx.fit_rows.extend((a..=b).map(|r| (si, r)));
        }
        cx.visibility = true; // autofit reveals hidden rows: SUBTOTAL(10x) depends on it
        Ok(Json::Null)
    })
}

fn default_width(s: &mut Session, p: &Json) -> Result<Json> {
    let w = f64_param(p, "width").ok_or_else(|| bad("home.defaultWidth", "missing `width`"))?;
    let si = target_sheet(s, p)?;
    edit(s, |cx| {
        cx.sheet_mut(si)?.default_col_width = w.clamp(0.0, max_col_width()).round() as f32;
        Ok(Json::Null)
    })
}

fn hide(s: &mut Session, p: &Json, rows: bool, on: bool) -> Result<Json> {
    let (si, lines) = line_targets(s, p, rows)?;
    edit(s, |cx| {
        let sh = cx.sheet_mut(si)?;
        // A row the filter is already hiding belongs to its bitmap: no line-map entry, and any
        // line info it carried is parked with the bitmap (found by the command-sequence fuzz:
        // a filter over a selection, then `home.hideRows` on rows inside it). A row the filter is
        // still showing and the command hides by hand is not the filter's: it stays in the
        // ordinary line map, so Clear Filter keeps it hidden, Unhide Rows can show it, and the
        // filter menu does not mistake it for a filtered row.
        let by_filter =
            if on && rows { rows_a_filter_covers(sh, &lines).into_iter().filter(|i| sh.filter_hidden.contains(*i)).collect() } else { Vec::new() };
        if !by_filter.is_empty() {
            let mut hidden: Vec<u32> = sh.filter_hidden.rows().collect();
            let mut saved = sh.filter_hidden.take_saved();
            for i in &by_filter {
                if let Some(info) = sh.rows.remove(i) {
                    // Parking over an already-parked entry merges instead of replacing: a
                    // style parked by the filter and a height set since both survive.
                    let merged = match saved.remove(i) {
                        Some(parked) => info.filled_from(parked),
                        None => info,
                    };
                    saved.insert(*i, merged);
                }
                hidden.push(*i);
            }
            hidden.sort_unstable();
            hidden.dedup();
            sh.filter_hidden = FilterHidden::build(hidden, saved);
        }
        // Unhiding also gives back the rows the filter's bitmap holds: a row inside a filter's
        // range is hidden there (above), and without this `home.hideRows` off would do nothing to
        // it while Clear Filter still would.
        let mut shown: Vec<(u32, u32)> = Vec::new();
        for (a, b) in lines {
            // Unhiding a single selected line also reveals hidden neighbours (Excel needs the
            // lines on both sides selected; we're forgiving).
            let (a, b) = if !on && a == b { (a.saturating_sub(1), b + 1) } else { (a, b) };
            if !on && rows {
                shown.push((a, b.min(a.saturating_add(1_048_575))));
            }
            for i in a..=b.min(a.saturating_add(1_048_575)) {
                if by_filter.binary_search(&i).is_ok() {
                    continue;
                }
                let map = if rows { &mut sh.rows } else { &mut sh.cols };
                if on {
                    map.entry(i).or_default().hidden = true;
                } else if let Some(e) = map.get_mut(&i) {
                    e.hidden = false;
                    if e.size == Some(0.0) {
                        e.size = None;
                    }
                }
            }
        }
        if !shown.is_empty() {
            let released: std::collections::BTreeSet<u32> =
                sh.filter_hidden.rows().filter(|row| shown.iter().any(|(a, b)| row >= a && row <= b)).collect();
            if !released.is_empty() {
                let saved = sh.filter_hidden.take_saved();
                sh.filter_hidden.retain(|row| !released.contains(&row));
                for (row, info) in saved {
                    if released.contains(&row) {
                        // Unhide Rows shows the row even if the filter still covers it: the
                        // merged entry's hidden flag is cleared with the release, whatever
                        // either half carried.
                        let cur = sh.rows.entry(row).or_default();
                        *cur = (*cur).filled_from(info);
                        cur.hidden = false;
                    } else {
                        sh.filter_hidden.save(row, info);
                    }
                }
            }
        }
        cx.visibility = true; // SUBTOTAL(10x) depends on hidden rows
        Ok(Json::Null)
    })
}

/// The rows in `lines` an applied filter covers — the ones it counts as its own (ascending).
fn rows_a_filter_covers(sh: &Sheet, lines: &[(u32, u32)]) -> Vec<u32> {
    let ranges = sh.filter_row_ranges();
    if ranges.is_empty() {
        return Vec::new();
    }
    let mut out: Vec<u32> = Vec::new();
    for (a, b) in lines {
        let (a, b) = (*a, *b);
        for i in a..=b.min(a.saturating_add(1_048_575)) {
            if ranges.iter().any(|(x, y)| i >= *x && i <= *y) {
                out.push(i);
            }
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_across_keeps_the_first_value_of_each_row() {
        let mut s = crate::Session::new();
        s.new_workbook();
        s.execute("range.setValues", json!({"range": "A1", "values": [[1, 2], [3, 4]]})).unwrap();
        s.execute("cell.set", json!({"cell": "D1", "input": "=SUM(A1:B2)"})).unwrap();
        s.execute("home.mergeAcross", json!({"range": "A1:B2"})).unwrap();
        let v = |s: &mut crate::Session, a: &str| s.execute("cell.get", json!({"cell": a})).unwrap()["value"].clone();
        assert_eq!(v(&mut s, "B1"), Json::Null);
        assert_eq!(v(&mut s, "B2"), Json::Null);
        assert_eq!(v(&mut s, "D1"), json!(4.0));
    }

    #[test]
    fn merge_across_of_whole_columns_stops_at_the_used_range() {
        let mut s = crate::Session::new();
        s.new_workbook();
        s.execute("range.setValues", json!({"range": "A1", "values": [[1, 2], [3, 4]]})).unwrap();
        // F:G used to merge all 1,048,576 rows, which the fuzzer found as a hang.
        s.execute("home.mergeAcross", json!({"range": "F:G"})).unwrap();
        let merges = s.doc().unwrap().wb.active().unwrap().merges.clone();
        assert_eq!(merges.len(), 2, "{merges:?}");
        assert!(merges.iter().all(|m| (m.start.col, m.end.col, m.end.row) == (5, 6, m.start.row)), "{merges:?}");
        // A used range past the cap is refused, and the refusal leaves the sheet alone.
        s.execute("cell.set", json!({"cell": "A200000", "input": "1"})).unwrap();
        let err = s.execute("home.mergeAcross", json!({"range": "B:C"})).unwrap_err().to_string();
        assert!(err.contains("at most"), "{err}");
        assert_eq!(s.doc().unwrap().wb.active().unwrap().merges.len(), 2);
    }

    /// A rectangle's style must reach the **blank** cells it covers, and keep reaching them after a
    /// save: a styled blank is a stored cell the writer emits as `<c r="C3" s="2"/>`, and that is
    /// what makes the format survive a reopen — the half a range-level style (gaps §32) has to keep
    /// doing however it stores the rectangle.
    /// A style band is a live-model answer; the file has no range style, so a save must expand it
    /// into cells — a blank inside the band keeps its format through the round trip (slice 3 of
    /// `plan/STYLE-BANDS.md`; the lazy per-row expansion comes later, the answer must not differ).
    /// A rectangle past the per-cell cap is **one band**, not five million cells: the blank cells
    /// read the band and no stored cell is made for them, while the cells the rectangle already
    /// holds keep their own derived styles (gaps §32, slice 2 of plan/STYLE-BANDS.md).
    #[test]
    fn an_oversized_rectangle_is_one_band() {
        let mut s = crate::Session::new();
        s.new_workbook();
        s.execute("cell.set", json!({"cell": "A1", "input": "1"})).unwrap();
        // 1,000,000 × 5 = 5,000,000 cells: past the 4,000,000 cap, and one line style.
        s.execute("home.formatCells", json!({"range": "A1:E1000000", "style": {"font": {"bold": true}}})).unwrap();
        let d = s.doc().unwrap();
        let sh = d.wb.sheet(0).unwrap();
        assert_eq!(sh.style_bands.len(), 1, "one style a rectangle");
        let blank = CellRef::parse("E999999").unwrap();
        assert!(d.wb.styles.get(sh.style_id(blank)).font.bold, "a blank reads the band");
        assert!(sh.cells.get(blank).is_none(), "and nothing was stored for it");
        assert!(d.wb.styles.get(sh.style_id(CellRef::parse("A1").unwrap())).font.bold, "the stored cell was derived as before");
    }

    #[test]
    fn a_large_blank_rectangle_aligns_as_one_band_and_undoes_as_one() {
        // 300k blanks (问题18/19 的量级): one alignment click is one band, not 300k stored
        // cells — and one undo step, restoring the default with nothing stored anywhere.
        let mut s = crate::Session::new();
        s.new_workbook();
        s.execute("home.alignRight", json!({"range": "A1:AD10000"})).unwrap();
        let right = |s: &crate::Session| {
            let d = s.doc().unwrap();
            let sh = d.wb.sheet(0).unwrap();
            let c = CellRef::parse("AD10000").unwrap();
            (
                sh.style_bands.len(),
                sh.cells.iter_range(cella_core::RangeRef::parse("A1:AD10000").unwrap()).count(),
                sh.cells.get(c).is_none(),
                d.wb.styles.get(sh.style_id(c)).align.h,
            )
        };
        assert_eq!(right(&s), (1, 0, true, cella_model::HAlign::Right), "one band, no stored blanks, blanks read Right");
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(right(&s).3, cella_model::HAlign::General, "undo took the alignment back");
        assert_eq!(s.doc().unwrap().wb.sheet(0).unwrap().style_bands.len(), 0, "and the band with it");
        s.execute("edit.redo", json!({})).unwrap();
        assert_eq!(right(&s), (1, 0, true, cella_model::HAlign::Right), "redo put the one band back");
    }

    #[test]
    fn a_banded_fill_then_an_alignment_derives_from_the_band() {
        // The second pass over a banded rectangle derives from the band's style — fill kept,
        // alignment added — and replaces the band instead of stacking a second one on it.
        let mut s = crate::Session::new();
        s.new_workbook();
        s.execute("home.fillColor", json!({"range": "A1:AD10000", "color": "#FFFF00"})).unwrap();
        s.execute("home.alignCenter", json!({"range": "A1:AD10000"})).unwrap();
        let d = s.doc().unwrap();
        let sh = d.wb.sheet(0).unwrap();
        assert_eq!(sh.style_bands.len(), 1, "one band replaced the other, not stacked on it");
        let c = CellRef::parse("C3").unwrap();
        let st = d.wb.styles.get(sh.style_id(c));
        assert_eq!(st.align.h, cella_model::HAlign::Center);
        assert_eq!(st.fill, Fill::solid(Color::from_hex("#FFFF00").unwrap()), "the fill the band carried survives the alignment");
        assert!(sh.cells.get(c).is_none(), "the blank is still only the band");
        // And the band reaches the file: a save expands it to cells, and the alignment and the
        // fill both survive the reopen on a cell that was never stored.
        let saved = s.execute("file.saveBytes", json!({"format": "xlsx"})).unwrap();
        s.execute("file.open", json!({"name": "banded-fill.xlsx", "base64": saved["base64"]})).unwrap();
        let d = s.doc().unwrap();
        let sh = d.wb.sheet(0).unwrap();
        assert!(sh.style_bands.is_empty(), "the file carries cells, not a band");
        let st = d.wb.styles.get(sh.style_id(c));
        assert_eq!(st.align.h, cella_model::HAlign::Center, "the alignment survived the save");
        assert_eq!(st.fill, Fill::solid(Color::from_hex("#FFFF00").unwrap()), "and so did the fill");
    }

    #[test]
    fn dense_values_survive_a_banded_alignment_and_its_undo() {
        // 300×300 stored values: a banded alignment rewrites styles row-wise and touches no
        // value; undo and redo move only the styles.
        let mut s = crate::Session::new();
        s.new_workbook();
        for chunk in 0..3u32 {
            let vals: Vec<Vec<f64>> = (0..100).map(|i| vec![(chunk * 100 + i + 1) as f64; 300]).collect();
            s.execute("range.setValues", json!({"range": format!("A{}", chunk * 100 + 1), "values": vals})).unwrap();
        }
        let last = CellRef::new(299, 299).a1();
        let sample = |s: &crate::Session| {
            let d = s.doc().unwrap();
            let sh = d.wb.sheet(0).unwrap();
            let c = CellRef::parse("A1").unwrap();
            (sh.cells.get(c).map(|x| x.value), d.wb.styles.get(sh.style_id(c)).align.h)
        };
        s.execute("home.alignRight", json!({"range": format!("A1:{last}")})).unwrap();
        assert_eq!(sample(&s), (Some(cella_core::Value::Number(1.0)), cella_model::HAlign::Right), "value kept, style aligned");
        assert!(s.doc().unwrap().wb.sheet(0).unwrap().cells.get(CellRef::new(299, 299)).is_some(), "every value still stored");
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(sample(&s), (Some(cella_core::Value::Number(1.0)), cella_model::HAlign::General), "undo: value and old style");
        s.execute("edit.redo", json!({})).unwrap();
        assert_eq!(sample(&s).1, cella_model::HAlign::Right, "redo realigns");
    }

    #[test]
    fn non_uniform_blank_rows_stay_per_cell_and_correct() {
        // Rows carrying different line styles make the blanks non-uniform: no band may cover
        // them, and the per-cell path still lands each row's own style plus the alignment.
        let mut s = crate::Session::new();
        s.new_workbook();
        s.execute("home.formatCells", json!({"range": "1:1", "style": {"font": {"bold": true}}})).unwrap();
        s.execute("home.formatCells", json!({"range": "2:2", "style": {"font": {"italic": true}}})).unwrap();
        s.execute("home.alignCenter", json!({"range": "A1:AD3000"})).unwrap();
        let d = s.doc().unwrap();
        let sh = d.wb.sheet(0).unwrap();
        assert!(sh.style_bands.is_empty(), "no band over non-uniform blanks");
        let at = |a: &str| {
            let c = CellRef::parse(a).unwrap();
            let st = d.wb.styles.get(sh.style_id(c));
            (st.font.bold, st.font.italic, st.align.h)
        };
        assert_eq!(at("B1"), (true, false, cella_model::HAlign::Center), "row 1: bold kept, centred");
        assert_eq!(at("B2"), (false, true, cella_model::HAlign::Center), "row 2: italic kept, centred");
        assert_eq!(at("B3"), (false, false, cella_model::HAlign::Center), "row 3: centred only");
    }

    #[test]
    fn banded_font_size_fits_stored_rows_only_and_keeps_manual_heights() {
        // The fit narrowing, locked in: a banded font-size pass grows a row that holds a stored
        // cell, leaves a blank-only row at the default height (its blanks carry the size only
        // through the band, which no row fit reads), and never overrides a manual height.
        // Undo restores the automatic height and the old size; the manual height was never
        // part of the format, so it stays.
        let mut s = crate::Session::new();
        s.new_workbook();
        s.execute("cell.set", json!({"cell": "A1", "input": "x"})).unwrap();
        s.execute("cell.set", json!({"cell": "A3", "input": "y"})).unwrap();
        {
            let d = s.doc_mut().unwrap();
            let wb = std::sync::Arc::make_mut(&mut d.wb);
            wb.sheet_mut(0).unwrap().rows.insert(2, LineInfo { size: Some(99.0), custom: true, ..Default::default() });
        }
        s.execute("home.fontSize", json!({"range": "A1:AD3000", "size": 30})).unwrap();
        let heights = |s: &crate::Session| {
            let d = s.doc().unwrap();
            let sh = d.wb.sheet(0).unwrap();
            (sh.row_height(0), sh.row_height(1), sh.row_height(2), sh.default_row_height)
        };
        let (h1, h2, h3, def) = heights(&s);
        assert!(h1 > def, "the stored row grew for its 30pt cell: {h1} vs default {def}");
        assert_eq!(h2, def, "the blank-only row stayed at the default height");
        assert_eq!(h3, 99.0, "the manual height kept");
        s.execute("edit.undo", json!({})).unwrap();
        let (h1, h2, h3, def) = heights(&s);
        assert_eq!(h1, def, "undo restored the automatic height");
        assert_eq!(h2, def);
        assert_eq!(h3, 99.0, "the manual height survives undoing the format");
        let d = s.doc().unwrap();
        let sh = d.wb.sheet(0).unwrap();
        assert_eq!(d.wb.styles.get(sh.style_id(CellRef::parse("A1").unwrap())).font.size, cella_model::DEFAULT_FONT_SIZE, "and the size itself");
    }

    #[test]
    fn pure_alignment_and_fill_do_not_refit_rows() {
        // A horizontal alignment and a pure fill set fields no automatic height reads, so they
        // must not refit: a stale automatic height a fit would clear stays exactly as it was,
        // through both commands and both undos (the fit decision is the caller's, made once).
        let mut s = crate::Session::new();
        s.new_workbook();
        s.execute("cell.set", json!({"cell": "A1", "input": "x"})).unwrap();
        {
            let d = s.doc_mut().unwrap();
            let wb = std::sync::Arc::make_mut(&mut d.wb);
            wb.sheet_mut(0).unwrap().rows.insert(0, LineInfo { size: Some(99.0), custom: false, ..Default::default() });
        }
        s.execute("home.alignRight", json!({"range": "A1:AD3000"})).unwrap();
        let sh = s.doc().unwrap().wb.sheet(0).unwrap().clone();
        assert_eq!(sh.row_height(0), 99.0, "pure alignment left the row height alone");
        assert_eq!(s.doc().unwrap().wb.styles.get(sh.style_id(CellRef::parse("A1").unwrap())).align.h, cella_model::HAlign::Right);
        s.execute("home.fillColor", json!({"range": "A1:AD3000", "color": "#FFFF00"})).unwrap();
        let d = s.doc().unwrap();
        let sh = d.wb.sheet(0).unwrap();
        assert_eq!(sh.row_height(0), 99.0, "pure fill left the row height alone");
        assert_eq!(d.wb.styles.get(sh.style_id(CellRef::parse("A1").unwrap())).fill, Fill::solid(Color::from_hex("#FFFF00").unwrap()));
        s.execute("edit.undo", json!({})).unwrap();
        s.execute("edit.undo", json!({})).unwrap();
        let d = s.doc().unwrap();
        let sh = d.wb.sheet(0).unwrap();
        assert_eq!(sh.row_height(0), 99.0, "undoing both kept the height");
        let st = d.wb.styles.get(sh.style_id(CellRef::parse("A1").unwrap()));
        assert_eq!((st.align.h, st.fill), (cella_model::HAlign::General, Fill::default()), "and took both formats back");
    }

    #[test]
    fn style_cache_never_indexes_an_untrusted_id() {
        // The by-id cache is capped: a huge id goes to the overflow map and derives from the
        // clamped style the table itself answers, never sizing the vector by the id's say-so.
        let mut styles = cella_model::StyleTable::default();
        let mut cache = StyleCache::new();
        let bold = |st: &mut Style| st.font.bold = true;
        let huge = StyleId(1_000_000);
        let a = cache.derive(&mut styles, huge, &bold);
        assert_eq!(cache.derive(&mut styles, huge, &bold), a, "the overflow answer is cached too");
        assert!(styles.get(a).font.bold, "derived from the clamped base");
        assert!(cache.by_id.len() <= STYLE_CACHE_CAP, "the vector stayed within its cap: {}", cache.by_id.len());
        let c = cache.derive(&mut styles, StyleId::DEFAULT, &bold);
        assert_eq!(c, a, "the same clamped base derives the same style on the by-id path");
        assert_eq!(cache.derive(&mut styles, StyleId::DEFAULT, &bold), c, "and caches there");
    }

    #[test]
    fn whole_column_format_over_a_band_reaches_the_blanks() {
        // A band's blanks answer with the band, which beats the column line style — so formatting
        // the whole column must lay its derivation over the covered strip, or the blanks stay
        // red under a blue column. The neighbouring column keeps the band untouched.
        let mut s = crate::Session::new();
        s.new_workbook();
        s.execute("cell.set", json!({"cell": "A1", "input": "1"})).unwrap();
        let red = Fill::solid(Color::from_hex("#FF0000").unwrap());
        let blue = Fill::solid(Color::from_hex("#0000FF").unwrap());
        let fill_at = |s: &crate::Session, a: &str| {
            let d = s.doc().unwrap();
            let sh = d.wb.sheet(0).unwrap();
            d.wb.styles.get(sh.style_id(CellRef::parse(a).unwrap())).fill
        };
        s.execute("home.fillColor", json!({"range": "A1:B40000", "color": "#FF0000"})).unwrap();
        assert_eq!(fill_at(&s, "A1"), red);
        assert_eq!(fill_at(&s, "B1"), red);
        s.execute("home.fillColor", json!({"range": "A:A", "color": "#0000FF"})).unwrap();
        assert_eq!(fill_at(&s, "A1"), blue, "the column's blanks took the blue, band or not");
        assert_eq!(fill_at(&s, "A40000"), blue);
        assert_eq!(fill_at(&s, "B1"), red, "the neighbouring column kept the band's red");
        assert_eq!(fill_at(&s, "B40000"), red);
        let d = s.doc().unwrap();
        let sh = d.wb.sheet(0).unwrap();
        assert_eq!(
            sh.cells.get(CellRef::parse("A1").unwrap()).map(|c| c.value),
            Some(cella_core::Value::Number(1.0)),
            "the stored value rode through both formats"
        );
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(fill_at(&s, "A1"), red, "undoing the column format brings the band's red back");
        assert_eq!(fill_at(&s, "B1"), red);
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(fill_at(&s, "A1"), Fill::default(), "and undoing the band format clears it");
        assert_eq!(fill_at(&s, "B1"), Fill::default());
    }

    #[test]
    fn whole_row_format_over_a_band_reaches_the_blanks() {
        // The row twin of the column case: the covered strip of the formatted row takes the new
        // derivation, the rows above and below keep the band exactly as it was.
        let mut s = crate::Session::new();
        s.new_workbook();
        let red = Fill::solid(Color::from_hex("#FF0000").unwrap());
        let green = Fill::solid(Color::from_hex("#00FF00").unwrap());
        let fill_at = |s: &crate::Session, a: &str| {
            let d = s.doc().unwrap();
            let sh = d.wb.sheet(0).unwrap();
            d.wb.styles.get(sh.style_id(CellRef::parse(a).unwrap())).fill
        };
        s.execute("home.fillColor", json!({"range": "A1:B40000", "color": "#FF0000"})).unwrap();
        s.execute("home.fillColor", json!({"range": "2:2", "color": "#00FF00"})).unwrap();
        assert_eq!(fill_at(&s, "A2"), green, "row 2's covered blanks took the green");
        assert_eq!(fill_at(&s, "B2"), green);
        assert_eq!(fill_at(&s, "A1"), red, "row 1 kept the band");
        assert_eq!(fill_at(&s, "A3"), red, "and so did row 3");
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(fill_at(&s, "A2"), red, "undo restores the band's answer on row 2");
    }

    #[test]
    fn a_shadowed_identical_band_does_not_block_a_rectangle_format() {
        // The dedup that must not skip: an older band with the very style about to be derived
        // sits shadowed under a newer covering band. Skipping the push because the derived
        // style already exists somewhere in the list would leave the blanks reading the newer
        // band — the format never lands.
        let mut s = crate::Session::new();
        s.new_workbook();
        {
            let d = s.doc_mut().unwrap();
            let wb = std::sync::Arc::make_mut(&mut d.wb);
            let red = wb.styles.derive(StyleId::DEFAULT, |st| st.fill = Fill::solid(Color::from_hex("#FF0000").unwrap()));
            let centered_red = wb.styles.derive(red, |st| st.align.h = HAlign::Center);
            let rect = RangeRef::parse("A1:AD3000").unwrap();
            let sh = wb.sheet_mut(0).unwrap();
            sh.style_bands.push(cella_model::StyleBand { range: rect, style: centered_red });
            sh.style_bands.push(cella_model::StyleBand { range: rect, style: red });
        }
        s.execute("home.alignCenter", json!({"range": "A1:AD3000"})).unwrap();
        let d = s.doc().unwrap();
        let sh = d.wb.sheet(0).unwrap();
        let c = CellRef::parse("C3").unwrap();
        let st = d.wb.styles.get(sh.style_id(c));
        assert_eq!(st.align.h, HAlign::Center, "the alignment landed despite the shadowed identical band");
        assert_eq!(st.fill, Fill::solid(Color::from_hex("#FF0000").unwrap()), "derived from the covering band, fill kept");
        assert_eq!(sh.style_bands.len(), 1, "the shadowed bands were pruned, not stacked");
    }

    #[test]
    fn a_style_band_reaches_the_file_as_cells() {
        let mut s = crate::Session::new();
        s.new_workbook();
        s.execute("cell.set", json!({"cell": "A1", "input": "1"})).unwrap();
        let bold = {
            let d = s.doc_mut().unwrap();
            let wb = std::sync::Arc::make_mut(&mut d.wb);
            let style = wb.styles.derive(cella_model::StyleId::DEFAULT, |st| st.font.bold = true);
            let sh = wb.sheet_mut(0).unwrap();
            sh.style_bands.push(cella_model::StyleBand { range: cella_core::RangeRef::parse("B2:D3").unwrap(), style });
            style
        };
        let bold_at = |s: &crate::Session, a: &str| {
            let d = s.doc().unwrap();
            let c = cella_core::CellRef::parse(a).unwrap();
            let sh = d.wb.sheet(0).unwrap();
            (sh.style_id(c) == bold, d.wb.styles.get(sh.style_id(c)).font.bold)
        };
        assert_eq!(bold_at(&s, "C3"), (true, true), "the band answers in the live model");
        let saved = s.execute("file.saveBytes", json!({"format": "xlsx"})).unwrap();
        s.execute("file.open", json!({"name": "band.xlsx", "base64": saved["base64"]})).unwrap();
        let d = s.doc().unwrap();
        let sh = d.wb.sheet(0).unwrap();
        assert!(sh.style_bands.is_empty(), "the file carries cells, not a band");
        assert_eq!(bold_at(&s, "C3"), (true, true), "the blank kept its format through the save");
        assert!(!bold_at(&s, "A1").1, "and the cell outside the band did not");
    }

    #[test]
    fn a_rectangle_formats_the_blank_cells_it_covers_through_a_save() {
        let mut s = crate::Session::new();
        s.new_workbook();
        s.execute("cell.set", json!({"cell": "A1", "input": "1"})).unwrap();
        s.execute("home.formatCells", json!({"range": "A1:C3", "style": {"font": {"bold": true}}})).unwrap();
        let bold = |s: &crate::Session, a: &str| {
            let d = s.doc().unwrap();
            let c = cella_core::CellRef::parse(a).unwrap();
            d.wb.styles.get(d.wb.sheet(0).unwrap().style_id(c)).font.bold
        };
        assert!(bold(&s, "C3"), "the blank corner took the format");
        let saved = s.execute("file.saveBytes", json!({"format": "xlsx"})).unwrap();
        s.execute("file.open", json!({"name": "formats.xlsx", "base64": saved["base64"]})).unwrap();
        assert!(bold(&s, "C3"), "the format of a blank cell survives the file");
    }

    #[test]
    fn the_default_symbol_reproduces_the_accounting_format() {
        assert_eq!(accounting_format("$"), ACCOUNTING);
    }

    #[test]
    fn decimal_steps() {
        let v = cella_core::Value::Number(1.5);
        assert_eq!(adjust_decimals("General", &v, 1), "0.00");
        assert_eq!(adjust_decimals("General", &v, -1), "0");
        assert_eq!(adjust_decimals("0", &v, 1), "0.0");
        assert_eq!(adjust_decimals("0.00", &v, -1), "0.0");
        assert_eq!(adjust_decimals("0.0", &v, -1), "0");
        assert_eq!(adjust_decimals("#,##0.00;[Red]-#,##0.00", &v, 1), "#,##0.000;[Red]-#,##0.000");
        assert_eq!(adjust_decimals("0%", &v, 1), "0.0%");
    }

    #[test]
    fn format_cells_takes_the_documented_keys() {
        let mut s = crate::Session::new();
        s.new_workbook();
        s.execute("cell.set", json!({"cell": "A1", "input": "5"})).unwrap();
        s.execute("home.formatCells", json!({"range": "A1", "style": {"numFmt": "0.0", "borders": {"diagUp": {"style": "Thin"}}}})).unwrap();
        let st = &s.execute("cell.get", json!({"cell": "A1"})).unwrap()["style"];
        assert_eq!(st["num_fmt"], "0.0");
        assert_eq!(st["borders"]["diag_up"]["style"], "Thin");
        // The style's own snake_case keys keep working.
        s.execute("home.formatCells", json!({"range": "A1", "style": {"num_fmt": "0.00"}})).unwrap();
        assert_eq!(s.execute("cell.get", json!({"cell": "A1"})).unwrap()["style"]["num_fmt"], "0.00");
    }

    #[test]
    fn width_units() {
        assert_eq!(chars_to_points(8.43), 64.0);
        assert!((points_to_chars(64.0) - 8.43).abs() < 0.01);
    }

    /// Clear Formats has to reach a band: the rectangle is expanded into cells first, so the
    /// cleared cells go back to the default style and the rest of the rectangle keeps the format
    /// (gaps §32, slice 5).
    /// A structural edit expands a band before it moves cells (`Ctx::materialise_bands`): an
    /// inserted row above the rectangle must leave the format where it was, not shift the rectangle
    /// away from it (gaps §32, slice 4 of plan/STYLE-BANDS.md).
    #[test]
    fn a_structural_edit_expands_a_band_before_moving_cells() {
        let mut s = crate::Session::new();
        s.new_workbook();
        // 1,048,569 rows × 4 columns: past the cap, and one row of headroom for the insert below.
        s.execute("home.formatCells", json!({"range": "B2:E1048570", "style": {"font": {"bold": true}}})).unwrap();
        assert_eq!(s.doc().unwrap().wb.sheet(0).unwrap().style_bands.len(), 1, "one band");
        s.execute("home.insertRows", json!({"rows": "1:1"})).unwrap();
        let d = s.doc().unwrap();
        let sh = d.wb.sheet(0).unwrap();
        assert!(sh.style_bands.is_empty(), "the band was expanded before the rows moved");
        let bold = |a: &str| d.wb.styles.get(sh.style_id(CellRef::parse(a).unwrap())).font.bold;
        assert!(!bold("B1"), "the new first row is above the rectangle");
        assert!(bold("B3") && bold("E1048571"), "the rectangle moved with its rows");
    }

    #[test]
    fn clearing_formats_reaches_a_banded_rectangle() {
        let mut s = crate::Session::new();
        s.new_workbook();
        s.execute("home.formatCells", json!({"range": "A1:E1000000", "style": {"font": {"bold": true}}})).unwrap();
        assert_eq!(s.doc().unwrap().wb.sheet(0).unwrap().style_bands.len(), 1, "one band");
        s.execute("edit.clearFormats", json!({"range": "B2:C5"})).unwrap();
        let d = s.doc().unwrap();
        let sh = d.wb.sheet(0).unwrap();
        assert!(!sh.style_bands.is_empty(), "the band was clipped, not expanded: {len}", len = sh.style_bands.len());
        let bold = |a: &str| d.wb.styles.get(sh.style_id(CellRef::parse(a).unwrap())).font.bold;
        assert!(!bold("B3") && !bold("C5"), "the cleared cells lost the format");
        assert!(bold("D3"), "the strip beside the clear kept it");
        assert!(bold("E999999") && bold("B6"), "and the rest of the rectangle did");
    }

    #[test]
    fn a_rectangle_past_the_limit_that_is_not_one_style_says_so_and_names_the_way_round_it() {
        // A rectangle past the cap whose unstored cells all read one line style is **one band** now
        // (gaps §32, slice 2); one whose rows or columns already carry different formats is still
        // refused, before a single cell is touched, and the message says how many cells, what the
        // limit is and what to do instead.
        let mut s = Session::new();
        s.new_workbook();
        s.execute("home.bold", json!({"range": "A:A", "on": true})).unwrap();
        let err = s.execute("home.formatCells", json!({"range": "A1:H1000000", "style": {"font": {"italic": true}}})).unwrap_err().to_string();
        assert!(err.contains("too large to format cell by cell"), "{err}");
        assert!(err.contains("8000000 cells"), "the message names the size: {err}");
        assert!(err.contains(&MAX_CELL_STYLES.to_string()), "and the limit: {err}");
        assert!(err.contains("whole rows or columns"), "and the way round it: {err}");
        // Nothing was formatted: a refusal must not half-apply.
        let d = s.doc().unwrap();
        let sh = d.wb.active().unwrap();
        assert!(sh.style_bands.is_empty(), "no band was made");
        assert!(!d.wb.styles.get(sh.style_id(CellRef::parse("A1").unwrap())).font.italic);
    }

    #[test]
    fn select_all_takes_the_line_style_path_not_seventeen_billion_cells() {
        // Excel applies a format to a whole sheet; so does Cella, as one style a column. Proved by
        // the time: 17 billion cells cell by cell is not a number that finishes, and this is a walk
        // over the sheet's 16,384 columns.
        let mut s = Session::new();
        s.new_workbook();
        let last_col = CellRef::new(0, cella_core::MAX_COLS - 1).a1().trim_end_matches(|c: char| c.is_ascii_digit()).to_string();
        let all = format!("A1:{last_col}{}", cella_core::MAX_ROWS);
        let t = std::time::Instant::now();
        s.execute("home.formatCells", json!({"range": all, "style": {"font": {"bold": true}}})).expect("select all, bold");
        // A per-cell walk of 17 billion cells would not finish; 16,384 line styles is milliseconds.
        assert!(t.elapsed().as_secs_f64() < 5.0, "select all took {:?}", t.elapsed());
        let d = s.doc().unwrap();
        let sh = d.wb.active().unwrap();
        for at in ["A1", "XFD1048576", "ALL500000"] {
            let c = CellRef::parse(at).unwrap();
            assert!(d.wb.styles.get(sh.style_id(c)).font.bold, "{at} is bold");
        }
    }

    /// 22 号: the ribbon dropdown's eleven names, applied exactly as the ribbon applies them
    /// (`home.numberFormat` with `format` and no range, over the selection), must store the
    /// entry's code and change what the cell shows — Time and Scientific included. The Text
    /// entry keeps a long leading-zero entry as text, digit for digit, never coerced via f64.
    #[test]
    fn every_dropdown_name_stores_its_code_and_shows_its_text() {
        let flat = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ");
        for (name, input, shown) in [
            ("General", "1234.567", "1234.567"),
            ("Number", "1234.567", "1234.57"),
            ("Currency", "1234.567", "$1,234.57"),
            ("Accounting", "1234.567", "$ 1,234.57"),
            ("Short Date", "46023", "1/1/2026"),
            ("Long Date", "46023", "Thursday, January 01, 2026"),
            ("Time", "0.5", "12:00:00 PM"),
            ("Percentage", "0.125", "12.50%"),
            ("Fraction", "1.5", "1 1/2"),
            ("Scientific", "1234567.89", "1.23E+06"),
            ("Text", "1234.567", "1234.567"),
        ] {
            let mut s = crate::Session::new();
            s.new_workbook();
            s.execute("cell.set", json!({"cell": "A1", "input": input})).unwrap();
            s.execute("selection.set", json!({"range": "A1"})).unwrap();
            s.execute("home.numberFormat", json!({"format": name})).unwrap();
            let d = s.doc().unwrap();
            let sh = d.wb.active().unwrap();
            let at = CellRef::parse("A1").unwrap();
            assert_eq!(d.wb.styles.get(sh.style_id(at)).num_fmt.as_str(), format_code_for(name), "{name} stores its code");
            assert_eq!(flat(&crate::display::cell_text(&d.wb, sh, at)), shown, "{name} shows {shown}");
        }
        // Text format first, then a long number with leading zeros: it stays the text it was
        // typed as (no f64 round trip, no lost zeros, no lost precision).
        let mut s = crate::Session::new();
        s.new_workbook();
        s.execute("home.numberFormat", json!({"range": "A1", "format": "Text"})).unwrap();
        s.execute("cell.set", json!({"cell": "A1", "input": "007123456789012345678"})).unwrap();
        let got = s.execute("cell.get", json!({"cell": "A1"})).unwrap();
        assert_eq!(got["type"], "text", "the long leading-zero entry stays text: {got}");
        assert_eq!(got["text"], "007123456789012345678");
    }
}
