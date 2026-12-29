//! Data tab: sort, filter, remove duplicates, text to columns, data validation, outline.

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::sync::Arc;

use cella_core::{CellRef, RangeRef, Value, col_to_letters, sort_compare};
use cella_model::*;
use serde_json::{Value as Json, json};

use super::*;
use crate::outline;
use crate::selection::current_region;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(
            "data.sortAscending",
            "Sort A to Z",
            ["Data", "Sort & Filter"],
            None,
            "{range?, column?: \"B\", warnPartial?: bool (interactive only: ask before sorting part of the surrounding data)}",
            has_doc,
            |s, p| quick_sort(s, p, true)
        ),
        cmd!(
            "data.sortDescending",
            "Sort Z to A",
            ["Data", "Sort & Filter"],
            None,
            "{range?, column?, warnPartial?: bool (interactive only: ask before sorting part of the surrounding data)}",
            has_doc,
            |s, p| quick_sort(s, p, false)
        ),
        cmd!(
            "data.sortByColor",
            "Sort by Color",
            ["Data", "Sort & Filter"],
            None,
            "{range?, column?, by?: \"cellColor\"|\"fontColor\", order?: [\"#RRGGBB\"], desc?}",
            has_doc,
            sort_by_color
        ),
        cmd!(
            "data.sort",
            "Sort…",
            ["Data", "Sort & Filter"],
            None,
            "{range?, header?: bool, keys: [{column: \"B\", order: asc|desc, by?: values|cellColor|fontColor, customList?: [..]}], orientation?: rows|columns, matchCase?, warnPartial?: bool (interactive only: ask before sorting part of the surrounding data)}",
            has_doc,
            sort
        ),
        cmd!(
            "data.filter",
            "Filter",
            ["Data", "Sort & Filter"],
            Some("Ctrl+Shift+L"),
            "{range?} toggles AutoFilter on the current region",
            has_doc,
            toggle_filter
        ),
        cmd!(
            "data.filterBy",
            "Filter Column",
            [],
            None,
            "{range?: \"A1:B3\" (a filter-button table's header-to-data range, for its first filter), column: \"B\" (or 0-based offset), values?: [..], blanks?: bool, custom?: {op: \">\", value: \"10\", op2?, value2?, and?}, top?: {count, bottom?, percent?}, aboveAverage?: bool, clear?: bool}",
            has_doc,
            filter_by
        ),
        cmd!("data.clearFilter", "Clear", ["Data", "Sort & Filter"], None, "{}", has_doc, clear_filter),
        cmd!("data.reapply", "Reapply", ["Data", "Sort & Filter"], None, "{}", has_doc, reapply),
        cmd!(
            "data.removeDuplicates",
            "Remove Duplicates",
            ["Data", "Data Tools"],
            None,
            "{range?, columns?: [\"A\",\"C\"], header?: bool}",
            has_doc,
            remove_duplicates
        ),
        cmd!(
            query "data.checkDuplicates",
            "Check Duplicates",
            [],
            None,
            "{range?, columns?: [\"A\",\"C\"], header?: bool} → {duplicates, remaining, rows, truncated, header, range} (checks only, changes nothing)",
            has_doc,
            check_duplicates
        ),
        cmd!(
            "data.textToColumns",
            "Text to Columns",
            ["Data", "Data Tools"],
            None,
            "{range?, delimiters?: [\",\", \"\\t\", \" \", \";\"], other?: \"|\", fixedWidths?: [5, 10], treatConsecutive?: bool, textQualifier?: \"\\\"\", destination?: \"B1\"}",
            has_doc,
            text_to_columns
        ),
        cmd!(
            "data.validation",
            "Data Validation…",
            ["Data", "Data Tools"],
            None,
            "{range?, type: any|whole|decimal|list|date|time|textLength|custom, operator?: between|notBetween|equal|notEqual|greater|less|greaterOrEqual|lessOrEqual, formula1, formula2?, ignoreBlank?, dropdown?, showInput?, showError?, inputTitle?, inputMessage?, errorStyle?: stop|warning|information, errorTitle?, errorMessage?, clear?: bool}",
            has_doc,
            validation
        ),
        cmd!(
            "data.dropdownList",
            "Dropdown List…",
            ["Data", "Data Tools"],
            None,
            "{range?, source?: \"A1:A3\" | \"a,b,c\"}: makes the selection a list; with no source it opens Data Validation on the list type",
            has_doc,
            dropdown_list
        ),
        cmd!(query "data.validate", "Check Value Against Validation", [], None, "{cell?, input} → {ok, message?}", has_doc, validate_cmd),
        cmd!(noundo "data.circleInvalid", "Circle Invalid Data", ["Data", "Data Tools", "Data Validation"], None, "{} → invalid cells", has_doc, circle_invalid),
        cmd!(
            "data.group",
            "Group",
            ["Data", "Outline"],
            Some("Alt+Shift+Right"),
            "{rows?: \"2:5\" | cols?: \"B:C\" | by?: rows|cols (the selection's rows or columns; a block of cells groups rows by default), sheet?}",
            has_doc,
            |s, p| group(s, p, true)
        ),
        cmd!("data.ungroup", "Ungroup", ["Data", "Outline"], Some("Alt+Shift+Left"), "{rows? | cols? | by?: rows|cols, sheet?}", has_doc, |s, p| {
            group(s, p, false)
        }),
        cmd!(
            "data.hideDetail",
            "Hide Detail",
            ["Data", "Outline"],
            None,
            "{rows? | cols? | by?, level?: 1-7} (the innermost group, or the one at `level`, holding the lines or summarised by them)",
            has_doc,
            |s, p| detail(s, p, true)
        ),
        cmd!("data.showDetail", "Show Detail", ["Data", "Outline"], None, "{rows? | cols? | by?, level?: 1-7}", has_doc, |s, p| detail(s, p, false)),
        cmd!(
            "data.showLevels",
            "Show Outline Levels",
            [],
            None,
            "{rows?: 1-8, cols?: 1-8} (1 shows only the top-level summaries, as the outline's level buttons)",
            has_doc,
            show_levels
        ),
        cmd!(
            "data.outlineSettings",
            "Outline Settings",
            ["Data", "Outline"],
            None,
            "{sheet?, summaryBelow?: bool, summaryRight?: bool} (summary rows below their detail, summary columns right of it; off puts them above / left) → {summaryBelow, summaryRight}. Stored on the sheet and saved with the file (`<outlinePr>`); the outline's grouping itself is read as summaries below / right, as Excel's default has it.",
            has_doc,
            outline_settings
        ),
        cmd!(
            "data.subtotal",
            "Subtotal",
            ["Data", "Outline"],
            None,
            "{range?, groupBy: \"A\", function?: sum|count|average|max|min|product, columns: [\"C\"], header?: true}",
            has_doc,
            subtotal
        ),
        cmd!("data.flashFill", "Flash Fill", ["Data", "Data Tools"], None, "{range?}", has_doc, |s, p| s.execute("edit.flashFill", p.clone())),
    ]
}

fn col_param(v: Option<&Json>, base: u32) -> Option<u32> {
    match v? {
        Json::String(s) => cella_core::letters_to_col(s.trim_start_matches('$')),
        Json::Number(n) => n.as_u64().and_then(|o| u32::try_from(o).ok()).and_then(|o| base.checked_add(o)),
        _ => None,
    }
}

/// The range a data command works on: the selection when it's a block, else the current
/// region (trimmed to the used range for whole columns).
fn data_range(s: &Session, p: &Json) -> Result<RangeRef> {
    let d = s.doc()?;
    let sh = d.wb.active().ok_or(EngineError::NoDocument)?;
    if p.get("range").is_some() {
        return target_range(s, p);
    }
    if let Some(t) = sh.table_at(d.selection.active) {
        return Ok(t.data_range().map(|dr| RangeRef::new(t.range.start, dr.end)).unwrap_or(t.range));
    }
    let sel = d.selection.current();
    if !sel.is_single() {
        // An empty sheet has no data to work on: just the active cell.
        let Some(used) = sh.used_range() else { return Ok(RangeRef::cell(d.selection.active)) };
        return Ok(sel.intersection(&used).unwrap_or(sel));
    }
    Ok(current_region(sh, d.selection.active))
}

/// The sheet and range a data command works on: the sheet `sheet` or a `Sheet!` prefix on `range`
/// names, else the active one. The selection belongs to the active sheet, so another sheet needs `range`.
fn data_target(s: &Session, p: &Json, cmd: &str) -> Result<(usize, RangeRef)> {
    let sheet = target_sheet(s, p)?;
    let d = s.doc()?;
    if let Some(t) = str_param(p, "range")
        && let (Some(name), _) = split_sheet(t)
        && d.wb.sheet_index(&name) != Some(sheet)
    {
        return Err(bad(cmd, format!("`{t}` names a sheet other than `sheet`")));
    }
    if sheet != d.wb.active_sheet && p.get("range").is_none() {
        return Err(bad(cmd, "missing `range`: the selection is on the active sheet"));
    }
    Ok((sheet, data_range(s, p)?))
}

/// Excel's header guess: the first row is text over a column of numbers, or is bold.
fn guess_header(wb: &Workbook, sh: &Sheet, r: RangeRef) -> bool {
    if let Some(t) = sh.table_at(r.start) {
        return t.header_row;
    }
    if r.height() < 2 {
        return false;
    }
    let mut votes = 0i32;
    for c in r.start.col..=r.end.col {
        let a = sh.value(CellRef::new(r.start.row, c));
        let b = sh.value(CellRef::new(r.start.row + 1, c));
        if a.is_text() && !b.is_text() && !b.is_empty() {
            votes += 1;
        }
        if wb.styles.get(sh.style_id(CellRef::new(r.start.row, c))).font.bold
            != wb.styles.get(sh.style_id(CellRef::new(r.start.row + 1, c))).font.bold
        {
            votes += 1;
        }
        if a.is_text() && b.is_text() {
            votes -= 0;
        }
    }
    votes > 0
}

#[derive(Clone)]
struct SortKey {
    col: u32,
    desc: bool,
    by: String,
    list: Option<Vec<String>>,
    /// For a colour sort: the colours in the order they are to be stacked (0xRRGGBB, and `u32::MAX`
    /// for "no fill"). A colour not listed sorts after the listed ones.
    colour_rank: Option<Vec<u32>>,
}

/// One line's key at one level, read from the sheet once and compared from memory: the value, the
/// colour a colour sort orders on, and the key's position in the sort's custom list (looked up once
/// per cell; it used to be scanned again on every comparison).
struct SortCell {
    value: Value,
    color: u32,
    list: u32,
}

/// The most keys one sort may hold at once (lines x levels). Keys are kept for the whole sort, so
/// this is a memory cap like [`super::MAX_BULK_CELLS`]: a million rows by six levels sits far under
/// it, a 64-level sort of a whole sheet is refused rather than grown to gigabytes.
const MAX_SORT_KEY_CELLS: u64 = 24_000_000;

/// The sheet and range a sort works on: the sheet `sheet` or a `Sheet!` prefix on `range` names,
/// else the active one. The selection belongs to the active sheet, so another sheet needs `range`.
fn sort_target(s: &Session, p: &Json) -> Result<(usize, RangeRef)> {
    let sheet = target_sheet(s, p)?;
    let d = s.doc()?;
    if let Some(t) = str_param(p, "range")
        && let (Some(name), _) = split_sheet(t)
        && d.wb.sheet_index(&name) != Some(sheet)
    {
        return Err(bad("data.sort", format!("`{t}` names a sheet other than `sheet`")));
    }
    if sheet != d.wb.active_sheet && p.get("range").is_none() {
        return Err(bad("data.sort", "missing `range`: the selection is on the active sheet"));
    }
    Ok((sheet, data_range(s, p)?))
}

/// Whether `outer` covers every cell of `inner`.
fn range_covers(outer: RangeRef, inner: RangeRef) -> bool {
    outer.start.row <= inner.start.row && outer.start.col <= inner.start.col && inner.end.row <= outer.end.row && inner.end.col <= outer.end.col
}

/// The distinct contiguous data regions touching the selection, found from its start, its
/// active cell and its end. Each is one `current_region` growth, which walks only the lines
/// next to the growing region — linear in the region's lines, never a sheet-wide cell scan:
/// a blank seed far from data stops at its first empty neighbour. A seed that grows nowhere
/// (a lone blank cell) is not a data region, and neither is a region the growth reached
/// without touching the selection.
fn data_regions_touching(sh: &Sheet, sel: RangeRef, active: CellRef) -> Vec<RangeRef> {
    let mut regions: Vec<RangeRef> = Vec::new();
    for seed in [sel.start, active, sel.end] {
        let region = current_region(sh, seed);
        let touches =
            region.start.row <= sel.end.row && region.end.row >= sel.start.row && region.start.col <= sel.end.col && region.end.col >= sel.start.col;
        let has_data = !region.is_single() || sh.cell(seed).is_some_and(|x| !x.value.is_empty() || x.formula.is_some()) || sh.spilled(seed).is_some();
        if touches && has_data && !regions.contains(&region) {
            regions.push(region);
        }
    }
    regions
}

/// The selection, the area it would expand to, and whether that area spans several data
/// blocks, when an interactive sort (`warnPartial`) was asked for on only part of the
/// surrounding data. `None` — sort as asked, no question — for every case that is not
/// that: programmatic calls (no `warnPartial`), an explicit `range` (the filter menu and
/// every confirm re-run name theirs), a single active cell (already the whole region),
/// the whole region or filter range already selected, a multi-area selection, a selection
/// reaching past every region it touches without entering a second one, and a table
/// (whose sort range is the table's, selection or not). The filter range bounds the
/// expansion when the selection sits inside it, so filter sorting expands to the filter,
/// never past it. A selection crossing a blank line into a second block asks too, with
/// the bounding range over every touched block as the expansion: sorting it unasked
/// would pull rows out of the second block into the first block's sort.
fn partial_sort_scope(s: &Session, p: &Json, sheet: usize) -> Option<(RangeRef, RangeRef, bool)> {
    if bool_param(p, "warnPartial") != Some(true) || p.get("range").is_some() {
        return None;
    }
    let d = s.doc().ok()?;
    if sheet != d.wb.active_sheet {
        return None;
    }
    let sh = d.wb.sheet(sheet)?;
    let sel = d.selection.current();
    if d.selection.ranges.len() != 1 || sel.is_single() || sh.table_at(d.selection.active).is_some() {
        return None;
    }
    if let Some(af) = &sh.autofilter
        && range_covers(af.range, sel)
    {
        return (af.range != sel).then_some((sel, af.range, false));
    }
    let regions = data_regions_touching(sh, sel, d.selection.active);
    if let Some(one) = regions.iter().find(|r| range_covers(**r, sel)) {
        return (*one != sel).then_some((sel, *one, false));
    }
    if regions.len() >= 2 {
        let mut expanded = sel;
        for r in &regions {
            expanded = expanded.union(r);
        }
        return Some((sel, expanded, true));
    }
    None
}

/// Queues the Sort Warning instead of sorting: the pending command (with its key column or
/// levels intact, `warnPartial` removed so the confirm re-run cannot ask twice) plus the
/// selection and the surrounding area it may expand to. Nothing is modified; cancelling the
/// dialog is the whole answer. A headless caller queues this into the void and sorts
/// nothing — which is why only the interactive UI sets `warnPartial`; programmatic calls
/// sort the selection they named (see [`partial_sort_scope`]).
fn warn_partial_sort(s: &mut Session, command: &str, pending: Json, sel: RangeRef, expanded: RangeRef, multi_block: bool) -> Result<Json> {
    s.ui_requests.push(crate::UiRequest::Dialog(
        "sortWarning".into(),
        json!({
            "command": command,
            "pending": pending,
            "selectionRange": sel.a1(),
            "expandedRange": expanded.a1(),
            "multiBlock": multi_block,
            "expand": true,
        }),
    ));
    Ok(json!({"needsConfirmation": true, "selectionRange": sel.a1(), "expandedRange": expanded.a1(), "multiBlock": multi_block}))
}

fn quick_sort(s: &mut Session, p: &Json, asc: bool) -> Result<Json> {
    let (sheet, r) = sort_target(s, p)?;
    let col = col_param(p.get("column"), r.start.col).unwrap_or(s.doc()?.selection.active.col).clamp(r.start.col, r.end.col);
    if let Some((sel, expanded, multi_block)) = partial_sort_scope(s, p, sheet) {
        let command = if asc { "data.sortAscending" } else { "data.sortDescending" };
        return warn_partial_sort(s, command, json!({"column": col_to_letters(col)}), sel, expanded, multi_block);
    }
    let d = s.doc()?;
    let sh = d.wb.sheet(sheet).ok_or(EngineError::NoDocument)?;
    let header = guess_header(&d.wb, sh, r);
    do_sort(s, sheet, r, header, vec![SortKey { col, desc: !asc, by: "values".into(), list: None, colour_rank: None }], false, false)
}

/// The fill colours present in a filtered column, in the order they first appear, with how many
/// rows hold each. The colour tab of the filter dropdown lists them; `Color::Auto` (no fill) is
/// last, the way WPS puts it under the swatches.
pub fn filter_fill_colours(wb: &Workbook, sheet: usize, col: u32) -> Vec<(cella_model::style::Color, u32)> {
    let Some(sh) = wb.sheet(sheet) else { return vec![] };
    let Some(af) = &sh.autofilter else { return vec![] };
    let theme = &wb.theme;
    let mut seen: Vec<(cella_model::style::Color, u32)> = Vec::new();
    for row in af.range.start.row + 1..=af.range.end.row.min(af.range.start.row + 1_000_000) {
        let c = CellRef::new(row, col);
        let fill = wb.styles.get(sh.style_id(c)).fill.fg;
        // The same resolved colour is one entry: a theme slot and its explicit twin are one swatch.
        let key = fill.resolve(theme).map(|[r, g, b]| u32::from_be_bytes([0, r, g, b]));
        match seen.iter_mut().find(|(k, _)| k.resolve(theme).map(|[r, g, b]| u32::from_be_bytes([0, r, g, b])) == key) {
            Some((_, n)) => *n = n.saturating_add(1),
            None => {
                if seen.len() >= 64 {
                    break;
                }
                seen.push((fill, 1));
            }
        }
    }
    seen
}

/// `data.sortByColor`: stack the rows of the filter range by the colour of one column, in the
/// order the colours are given (or, without one, the order they first appear in the column).
fn sort_by_color(s: &mut Session, p: &Json) -> Result<Json> {
    let (sheet, r) = sort_target(s, p)?;
    let col = col_param(p.get("column"), r.start.col).unwrap_or(s.doc()?.selection.active.col).clamp(r.start.col, r.end.col);
    let d = s.doc()?;
    let sh = d.wb.sheet(sheet).ok_or(EngineError::NoDocument)?;
    let header = guess_header(&d.wb, sh, r);
    let by = if str_param(p, "by") == Some("fontColor") { "fontColor" } else { "cellColor" };
    let theme = &d.wb.theme;
    let mut rank: Vec<u32> = Vec::new();
    for hex in p.get("order").and_then(Json::as_array).map(Vec::as_slice).unwrap_or_default() {
        if let Some([r8, g8, b8]) = hex.as_str().and_then(cella_model::style::Color::from_hex).and_then(|c| c.resolve(theme)) {
            let v = u32::from_be_bytes([0, r8, g8, b8]);
            if !rank.contains(&v) {
                rank.push(v);
            }
        }
    }
    // Everything the caller did not order goes after it, by first appearance in the column.
    for (c, _) in filter_fill_colours(&d.wb, sheet, col) {
        if let Some([r8, g8, b8]) = c.resolve(theme) {
            let v = u32::from_be_bytes([0, r8, g8, b8]);
            if !rank.contains(&v) {
                rank.push(v);
            }
        }
    }
    let keys = vec![SortKey { col, desc: bool_param(p, "desc").unwrap_or(false), by: by.to_string(), list: None, colour_rank: Some(rank) }];
    do_sort(s, sheet, r, header, keys, false, false)
}

fn sort(s: &mut Session, p: &Json) -> Result<Json> {
    let (sheet, r) = sort_target(s, p)?;
    let d = s.doc()?;
    let sh = d.wb.sheet(sheet).ok_or(EngineError::NoDocument)?;
    let header = bool_param(p, "header").unwrap_or_else(|| guess_header(&d.wb, sh, r));
    let by_cols = str_param(p, "orientation") == Some("columns");
    let case = bool_param(p, "matchCase").unwrap_or(false);
    let mut keys: Vec<SortKey> = Vec::new();
    for k in p.get("keys").and_then(Json::as_array).map(Vec::as_slice).unwrap_or_default() {
        let col = if by_cols {
            let row = match k.get("row").and_then(Json::as_u64) {
                // Worksheet rows are 1-based; 0 (or a value past u32) has no coordinate.
                Some(n) => {
                    let row = u32::try_from(n).ok().and_then(|n| n.checked_sub(1));
                    Some(row.ok_or_else(|| bad("data.sort", "sort key row must be 1 or greater"))?)
                }
                None => None,
            };
            row.or_else(|| col_param(k.get("column"), r.start.row))
        } else {
            col_param(k.get("column"), r.start.col)
        };
        let Some(col) = col else { continue };
        keys.push(SortKey {
            col,
            desc: k.get("order").and_then(Json::as_str) == Some("desc"),
            by: k.get("by").and_then(Json::as_str).unwrap_or("values").to_string(),
            list: k.get("customList").and_then(Json::as_array).map(|l| l.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()),
            colour_rank: None,
        });
    }
    if keys.is_empty() {
        // Custom Sort from a menu: on only part of the surrounding data the warning comes
        // first; its confirm re-run names the chosen range and lands here again, opening
        // the Sort dialog on that range (header guessed for the chosen range).
        if let Some((sel, expanded, multi_block)) = partial_sort_scope(s, p, sheet) {
            return warn_partial_sort(s, "data.sort", json!({}), sel, expanded, multi_block);
        }
        s.ui_requests.push(crate::UiRequest::Dialog("sort".into(), json!({"range": r.a1(), "header": header})));
        return ok();
    }
    if keys.len() > 64 {
        return Err(bad("data.sort", "too many sort levels (64 max)"));
    }
    if let Some((sel, expanded, multi_block)) = partial_sort_scope(s, p, sheet) {
        // The levels (and header/orientation flags) ride along untouched; the confirm
        // re-runs this command with the chosen range added.
        let mut pending = p.clone();
        if let Some(o) = pending.as_object_mut() {
            o.remove("warnPartial");
        }
        return warn_partial_sort(s, "data.sort", pending, sel, expanded, multi_block);
    }
    do_sort(s, sheet, r, header, keys, by_cols, case)
}

/// Coarse boundaries for CELLA_PROFILE; no clock reads inside comparisons or cell walks.
struct SortProfile {
    last: std::time::Instant,
    phases: Vec<(&'static str, f64)>,
}

impl SortProfile {
    fn start() -> Option<Self> {
        // As in cmd::commit: the clock is read only when profiling.
        std::env::var_os("CELLA_PROFILE")?;
        Some(Self { last: std::time::Instant::now(), phases: Vec::with_capacity(12) })
    }

    fn mark(profile: &mut Option<Self>, phase: &'static str) {
        if let Some(p) = profile {
            let now = std::time::Instant::now();
            p.phases.push((phase, now.duration_since(p.last).as_secs_f64() * 1000.0));
            p.last = now;
        }
    }

    fn report(profile: Option<Self>, n: u32, nk: usize, by_cols: bool, identity: bool) {
        if let Some(p) = profile {
            eprintln!("sort: {n} lines, {nk} keys, by_cols={by_cols}, identity={identity}, phases (ms) {:?}", p.phases);
        }
    }
}

/// How many distinct formula-shape patterns a sort's block may hold before the bookkeeping that
/// says whether the permutation moved the dependency graph stops paying for itself. A block of one
/// table holds one or two — its first line's chain, say, and every other line's; a patchwork of
/// many means the cell-by-cell relabel is the right answer anyway.
const MAX_LINE_PATTERNS: usize = 8;

/// How many rows outside the sorted body the rebuild path writes back unchanged: a header row, a
/// table's totals row, a label or two. More than that and the sheet is much bigger than the sort, so
/// the per-cell path — which leaves everything outside the body alone — is the right one.
const REBUILD_MAX_OUTSIDE_ROWS: u32 = 64;

/// The two states of a cell's formula that a shape pointer cannot name, for [`LineShapes`]: a cell
/// that holds no formula at all, and one whose formula carries no shape (a text-only cell, whose
/// tree comes from parsing its text). Neither can collide with a real identity — a `Shape` is an
/// allocation, so its address is aligned and at least a word past zero.
const NO_FORMULA: usize = 0;
const NO_SHAPE: usize = 1;

/// A cell's formula identity for [`LineShapes`]: the interned shape it holds — one shape is one
/// tree, so one pointer says "the same formula" at the same address.
fn shape_identity(cell: Option<&Cell>) -> usize {
    cell.and_then(|c| c.formula.as_ref()).map_or(NO_FORMULA, |f| shape_of(f))
}

/// [shape_identity] of a formula alone.
fn shape_of(f: &Formula) -> usize {
    f.shape.as_ref().map_or(NO_SHAPE, |s| Arc::as_ptr(s) as usize)
}

/// The formula shapes a sort's block holds, line by line: what makes "did the permutation move the
/// dependency graph" a question a sort answers in a constant per line.
///
/// A graph node is (the shape a formula holds, the address it sits at) — the cells a formula reads
/// are its offsets resolved at the cell it lives in — so a permutation that gives an address back
/// the shape it held leaves that node exactly as it was. A block whose lines all hold the same
/// shapes on every line (a table of `=B*C+D` down G and the chained one down H) moves no node at
/// all, and one whose lines hold different shapes moves only the ones where two shapes traded
/// places — see [`Calc::cells_moved`](cella_calc::Calc::cells_moved).
///
/// A line's pattern is the shape identity of each of its lanes, interned so two lines holding the
/// same formula in the same columns compare equal; the sort records the pattern each source line
/// had *before* the move and the one it has *after* it, and compares the line landing on a
/// destination with the line it displaces.
#[derive(Default)]
struct LineShapes {
    /// One id per source line: the pattern it held, and the pattern the move gives it.
    before: Vec<u32>,
    after: Vec<u32>,
    /// The distinct patterns seen, by id (see [`MAX_LINE_PATTERNS`]).
    patterns: Vec<Vec<usize>>,
    /// The line being read: its shape identities as the store holds them, and after the move.
    lane_before: Vec<usize>,
    lane_after: Vec<usize>,
    /// Set when a line carries a formula with no shape, or when the block holds more patterns than
    /// [`MAX_LINE_PATTERNS`]: the question has no constant answer then, and the caller re-indexes
    /// every changed cell as it always did.
    gave_up: bool,
}

impl LineShapes {
    /// Starts reading a line.
    fn begin(&mut self) {
        self.lane_before.clear();
        self.lane_after.clear();
    }

    /// Closes the line just read, giving it the ids of its two patterns.
    fn end(&mut self) {
        match (Self::intern(&mut self.patterns, &self.lane_before), Self::intern(&mut self.patterns, &self.lane_after)) {
            (Some(before), Some(after)) => {
                self.before.push(before);
                self.after.push(after);
            }
            _ => self.gave_up = true,
        }
    }

    /// The id of a pattern among the ones seen, adding it when it is new. `None` once the block
    /// holds more than [`MAX_LINE_PATTERNS`].
    fn intern(patterns: &mut Vec<Vec<usize>>, lanes: &[usize]) -> Option<u32> {
        if let Some(id) = patterns.iter().position(|known| known.as_slice() == lanes) {
            return u32::try_from(id).ok();
        }
        if patterns.len() >= MAX_LINE_PATTERNS {
            return None;
        }
        patterns.push(lanes.to_vec());
        u32::try_from(patterns.len().saturating_sub(1)).ok()
    }

    /// The addresses whose formula the permutation replaced: every destination whose line lands
    /// with a different shape in some lane than the line it displaces held there. `None` when the
    /// block could not be described (see [`LineShapes::gave_up`]).
    ///
    /// `order` is the sort's permutation — `order[dst]` is the source line that lands on `dst` —
    /// and `lanes` the columns (or rows, for a column sort) the block spans.
    fn relabelled(&self, order: &[u32], lanes: &[u32], sheet: usize, line: impl Fn(u32, u32) -> CellRef) -> Option<Vec<Key>> {
        if self.gave_up || self.before.len() != order.len() || self.after.len() != order.len() {
            return None;
        }
        let mut out = Vec::new();
        for (dst, &src) in order.iter().enumerate() {
            let (Some(&new_id), Some(&old_id)) = (self.after.get(src as usize), self.before.get(dst)) else { return None };
            // The usual answer: the line landing here holds the shapes the line it displaces held,
            // in every lane. Nothing about this address changed but the value.
            if new_id == old_id {
                continue;
            }
            let (Some(new), Some(old)) = (self.patterns.get(new_id as usize), self.patterns.get(old_id as usize)) else { return None };
            if new.len() != lanes.len() || old.len() != lanes.len() {
                return None;
            }
            let dst = u32::try_from(dst).ok()?;
            for (at, &k) in lanes.iter().enumerate() {
                if new.get(at) != old.get(at) {
                    out.push((sheet, line(dst, k)));
                }
            }
        }
        Some(out)
    }
}

fn do_sort(s: &mut Session, sheet: usize, r: RangeRef, header: bool, keys: Vec<SortKey>, by_cols: bool, case: bool) -> Result<Json> {
    // Protect Sheet ▸ Sort. Both Sort… and the A-to-Z buttons come through here.
    super::refuse_unless_allowed(s, sheet, "Sorting", |p| p.sort)?;
    let body = if by_cols {
        if header && r.width() > 1 { RangeRef::new(CellRef::new(r.start.row, r.start.col + 1), r.end) } else { r }
    } else if header && r.height() > 1 {
        RangeRef::new(CellRef::new(r.start.row + 1, r.start.col), r.end)
    } else {
        r
    };
    // A table's totals row is its range's last row and never sorts: the in-table quick
    // sort reaches the same shape through `data_range` (which ends at the last data
    // row, header included, totals excluded). When the body is exactly a table's
    // data+totals (the header split above has run) or its whole header+data+totals
    // range, split the totals row off here — before the filter-hidden guard below
    // reads the body — so the data sorts and the totals stay put, instead of the
    // totals row being sorted in as a data row. A body that only overlaps a table,
    // starts or ends mid-table, or covers more than the table is an ordinary-range
    // sort and keeps every row it named. Row sorts only in the sense that the totals
    // row is the body's last row; a column sort's body ends at the same row and the
    // split keeps that row's cells out of every lane the same way.
    let split_totals = !body.is_single()
        && s.doc().is_ok_and(|d| {
            d.wb.sheet(sheet).is_some_and(|sh| {
                sh.tables.iter().any(|t| {
                    t.totals_row
                        && t.range.end.row == body.end.row
                        && t.range.end.col == body.end.col
                        && (body.start.col == t.range.start.col || (by_cols && t.range.start.col.checked_add(1) == Some(body.start.col)))
                        && (body.start.row == t.range.start.row || t.range.start.row.checked_add(t.header_row as u32) == Some(body.start.row))
                })
            })
        });
    let body = if split_totals {
        match body.end.row.checked_sub(1) {
            Some(end) if end >= body.start.row => RangeRef::new(body.start, CellRef::new(end, body.end.col)),
            _ => body,
        }
    } else {
        body
    };
    super::check_bulk(body.count())?;
    // A sort moves whole lines, but a row an AutoFilter hides stays hidden in place while its
    // data moves — the hidden state does not travel with the row, so sorting a body that holds
    // a filter-hidden row is refused outright (the filter menus disable their sort buttons the
    // same way; this is the engine-level twin so the ribbon A→Z buttons and direct
    // `data.sortAscending` calls cannot bypass it). A row hidden by hand sorts normally: only
    // `is_row_filtered` rows refuse. The check runs on `body`, so a header row split off above
    // is not itself a refusal.
    {
        let d = s.doc()?;
        if d.wb.sheet(sheet).is_some_and(|sh| (body.start.row..=body.end.row).any(|r| sh.is_row_filtered(r))) {
            return Err(EngineError::Other("Clear the filter before sorting.".into()));
        }
    }
    edit(s, |cx| {
        cx.materialise_bands(sheet);
        let mut profile = SortProfile::start();
        // A store an undo handed back keeps its bands as pages and reads one at a time. A sort reads
        // the whole range in an order that has nothing to do with the bands (a permutation), so on a
        // paged store each line would decode the band it lands in and evict the one it just read:
        // the sheet comes back into memory once, up front, and the move runs on live bands.
        //
        // The command layer's other bulk walks were audited and none needs this: a walk that goes
        // forward through rows or down a column is a walk up the bands (a band is 64 consecutive
        // rows), a walk backwards is the same walk in reverse, and every write materializes the band
        // it lands in and keeps it live, so a write-driven pass decodes each band once whatever
        // order it visits them in. That leaves the sort as the one command that reorders cells, and
        // the ones above as safe: Remove Duplicates (rows ascending), Fill and the value batch (band
        // by band), paste and its transpose (the destination moves, the source is read row by row),
        // and a whole-sheet clear (writes only).
        if let Some(paged) = cx.wb.sheet_mut(sheet)
            && paged.cells.paged_band_count() > 0
        {
            paged.cells.expand_pages();
        }
        let Some(sh) = cx.wb.sheet(sheet) else { return Ok(Json::Null) };
        if sh.merges.iter().any(|m| m.intersects(&body) && !m.is_single()) {
            return Err(EngineError::Other("To do this, all the merged cells need to be the same size.".into()));
        }
        SortProfile::mark(&mut profile, "page_and_validate");
        let n = if by_cols { body.width() } else { body.height() };
        let line = |i: u32, k: u32| if by_cols { CellRef::new(k, body.start.col + i) } else { CellRef::new(body.start.row + i, k) };
        let theme = cx.wb.theme.clone();
        let styles = &cx.wb.styles;
        let key_val = |i: u32, k: &SortKey| -> (Value, u32) {
            let c = line(i, k.col);
            let v = sh.value(c);
            let color = match k.by.as_str() {
                "cellColor" => {
                    styles.get(sh.style_id(c)).fill.fg.resolve(&theme).map(|[r, g, b]| u32::from_be_bytes([0, r, g, b])).unwrap_or(u32::MAX)
                }
                "fontColor" => {
                    styles.get(sh.style_id(c)).font.color.resolve(&theme).map(|[r, g, b]| u32::from_be_bytes([0, r, g, b])).unwrap_or(u32::MAX)
                }
                _ => 0,
            };
            (v, color)
        };
        // Every key of every line in one buffer, laid out line by line. A `Vec` per line is a
        // million allocations on a big sort, and the comparator runs about n log n times, so each
        // key is read from the sheet once and compared from here.
        let nk = keys.len();
        let total = (n as usize).saturating_mul(nk);
        if total as u64 > MAX_SORT_KEY_CELLS {
            return Err(EngineError::Other(format!("The sort is too large ({n} lines x {nk} levels).")));
        }
        let mut keyed: Vec<SortCell> = Vec::with_capacity(total);
        for i in 0..n {
            for k in &keys {
                let (value, color) = key_val(i, k);
                let list = match (&k.list, value.as_text()) {
                    (Some(l), Some(t)) => l.iter().position(|x| x.eq_ignore_ascii_case(t)).and_then(|p| u32::try_from(p).ok()).unwrap_or(u32::MAX),
                    _ => u32::MAX,
                };
                keyed.push(SortCell { value, color, list });
            }
        }
        SortProfile::mark(&mut profile, "extract_keys");
        let mut order: Vec<u32> = (0..n).collect();
        // A stable sort of the permutation: equal keys keep the order they were in, and the rows
        // themselves are moved once, afterwards.
        order.sort_by(|&a, &b| {
            for (ki, k) in keys.iter().enumerate() {
                let (Some(sa), Some(sb)) = (keyed.get(a as usize * nk + ki), keyed.get(b as usize * nk + ki)) else {
                    return Ordering::Equal;
                };
                let (va, vb) = (&sa.value, &sb.value);
                let o = if k.by != "values" {
                    match &k.colour_rank {
                        // The colours the sort was given, in that order; one it was not given (or
                        // "no fill") goes last.
                        Some(rank) => {
                            let pos = |c: u32| rank.iter().position(|x| *x == c).unwrap_or(usize::MAX);
                            pos(sa.color).cmp(&pos(sb.color))
                        }
                        None => sa.color.cmp(&sb.color),
                    }
                } else if k.list.is_some() {
                    sa.list.cmp(&sb.list)
                } else if case && va.is_text() && vb.is_text() {
                    sort_compare(va, vb).then_with(|| case_order(va.as_text().unwrap_or(""), vb.as_text().unwrap_or("")))
                } else {
                    sort_compare(va, vb)
                };
                // Blanks always sort last, whatever the order.
                let o = if k.desc && !(va.is_empty() || vb.is_empty()) { o.reverse() } else { o };
                if o != Ordering::Equal {
                    return o;
                }
            }
            Ordering::Equal
        });
        SortProfile::mark(&mut profile, "compare");
        let identity = order.iter().enumerate().all(|(i, &o)| i as u32 == o);
        SortProfile::mark(&mut profile, "check_identity");
        if identity {
            SortProfile::report(profile, n, nk, by_cols, true);
            return Ok(Json::Null);
        }
        // Move whole lines (cells with formulas adjusted for relative references).
        let lanes: Vec<u32> = if by_cols { (body.start.row..=body.end.row).collect() } else { (body.start.col..=body.end.col).collect() };
        // Notes and hyperlinks hang off a cell, not a row, so they travel with the row they
        // describe — the way cell pictures and row heights do. Collect them before inserting,
        // so a swap can't resurrect one from a destination that is also a source.
        // A sheet with no notes (or no links, or no pictures) skips the walk: it is one line-lane
        // pair per cell of the body, which on a million rows is six million lookups into nothing.
        let side: Vec<(CellRef, Comment)> = if sh.comments.is_empty() {
            Vec::new()
        } else {
            order
                .iter()
                .enumerate()
                .flat_map(|(dst_i, &src_i)| lanes.iter().map(move |&k| (src_i, dst_i as u32, k)))
                .filter_map(|(src_i, dst_i, k)| sh.comments.get(&line(src_i, k)).map(|cm| (line(dst_i, k), cm.clone())))
                .collect()
        };
        let links: Vec<(CellRef, Hyperlink)> = if sh.hyperlinks.is_empty() {
            Vec::new()
        } else {
            order
                .iter()
                .enumerate()
                .flat_map(|(dst_i, &src_i)| lanes.iter().map(move |&k| (src_i, dst_i as u32, k)))
                .filter_map(|(src_i, dst_i, k)| sh.hyperlinks.get(&line(src_i, k)).map(|h| (line(dst_i, k), h.clone())))
                .collect()
        };
        // Rich-text runs hang off a cell exactly like notes and links do: collect them the same
        // way (the Arc clone is a refcount bump, not a copy of the segments).
        let richs: Vec<(CellRef, std::sync::Arc<[cella_model::RichRun]>)> = if sh.rich_texts.is_empty() {
            Vec::new()
        } else {
            order
                .iter()
                .enumerate()
                .flat_map(|(dst_i, &src_i)| lanes.iter().map(move |&k| (src_i, dst_i as u32, k)))
                .filter_map(|(src_i, dst_i, k)| sh.rich_texts.get(&line(src_i, k)).map(|rich| (line(dst_i, k), rich.clone())))
                .collect()
        };
        SortProfile::mark(&mut profile, "gather_notes_links");
        // Reordering is the inverse of `order`: `dst_of[src] = dst`.
        let dst_of: Vec<u32> = {
            let mut v = vec![0u32; order.len()];
            for (dst_i, &src_i) in order.iter().enumerate() {
                if let Some(slot) = v.get_mut(src_i as usize) {
                    *slot = dst_i as u32;
                }
            }
            v
        };
        // The body's cells in destination order (line by line, lane by lane). An absent cell stays
        // `None`: the destination is emptied rather than written as a blank.
        let mut moved: Vec<Option<Cell>> = Vec::with_capacity(body.count() as usize);
        let mut pictures = Vec::new();
        // A legacy array or a dynamic array re-spills from its new anchor, and the cells it spilled
        // are derived state the permutation does not move.
        let mut body_arrays = false;
        // Whether the block held a formula at all: when it did not, the permutation carries values
        // only and the recalculation can skip the graph update every changed cell would pay for
        // (see Calc::cells_changed_values_only).
        let mut body_had_formula = false;
        // The formula shapes the block holds, line by line — what decides whether the permutation
        // moves the dependency graph at all (see `LineShapes`).
        let mut shapes = LineShapes::default();
        // The destination cells that hold a formula, in destination (row-major) order: the
        // recalculation's seed hint, so it does not probe the dependency graph for the six values
        // that share a row with every formula the sort moved (see `Ctx::formula_seeds`).
        let mut moved_formulas: Vec<Key> = Vec::new();
        // How many of them the block holds: the buffer below is reserved for them once, so it does
        // not grow and copy its way to two million keys on the write-back.
        let mut formulas_in_body = 0usize;
        let row_reader = (!by_cols).then(|| sh.cells.row_reader(body.start.col, body.end.col));
        let has_pictures = !sh.cell_pictures.is_empty();
        // A sheet that has never held a formula cannot move a dependency-graph node, so the pattern
        // book above has nothing to describe: skipping it drops two pushes per cell (sixteen
        // million over a wide block), which is a tenth of the gather.
        let track_shapes = sh.cells.has_formulas();
        if let Some(read) = &row_reader {
            // The read runs in **source** order and scatters each line into its destination slot.
            // A destination-order read of a permutation lands in a different band every line, and
            // the bands are what the store packs cells by; that random walk was most of the
            // gather. A source-order read walks the bands once, forwards, and pays one scattered
            // write of a line's cells into the buffer the write-back then walks forwards.
            moved.resize(body.count() as usize, None);
            let stride = lanes.len();
            let mut scratch: Vec<Option<Cell>> = Vec::with_capacity(stride);
            for src_i in 0..n {
                scratch.clear();
                read(body.start.row + src_i, &mut scratch);
                let dst_i = dst_of.get(src_i as usize).copied().unwrap_or(src_i);
                let base = dst_i as usize * stride;
                shapes.begin();
                for (j, (&k, slot)) in lanes.iter().zip(scratch.iter_mut()).enumerate() {
                    let mut cell = slot.take();
                    // What this lane held before the move, for the pattern comparison below.
                    let held = shape_identity(cell.as_ref());
                    if track_shapes {
                        shapes.lane_before.push(held);
                        // A formula that carries no shape has no identity a pointer can compare; the
                        // block takes the cell-by-cell path.
                        shapes.gave_up |= held == NO_SHAPE;
                    }
                    let had_formula = cell.as_ref().is_some_and(|c| c.formula.is_some());
                    body_had_formula |= had_formula;
                    if had_formula {
                        formulas_in_body += 1;
                    }
                    if let Some(c) = cell.as_mut()
                        && let Some(f) = &c.formula
                    {
                        body_arrays |= f.array.is_some() || f.dynamic;
                        // A row permutation is the **identity** in R1C1: `=A1` in row 2 moving to
                        // row 1 says `=A2`, and the shape is the same one. Only a reference that
                        // would leave the sheet changes it, and only that cell materialises a
                        // private shape with the `#REF!` Excel shows (SHAPE-SHARING.md §4.9).
                        match f.copied_to(line(src_i, k), line(dst_i, k)) {
                            Some(moved) => {
                                if track_shapes {
                                    shapes.lane_after.push(shape_of(&moved));
                                }
                                c.formula = Some(Arc::new(moved));
                            }
                            // The formula cannot be moved at all (its text does not parse): the
                            // cell keeps the one it has, which this path cannot describe.
                            None => {
                                shapes.gave_up = true;
                                if track_shapes {
                                    shapes.lane_after.push(held);
                                }
                            }
                        }
                    } else if track_shapes {
                        shapes.lane_after.push(NO_FORMULA);
                    }
                    if has_pictures && let Some(picture) = sh.cell_pictures.get(&line(src_i, k)) {
                        pictures.push((line(dst_i, k), picture.clone()));
                    }
                    if let Some(slot) = moved.get_mut(base + j) {
                        *slot = cell;
                    }
                }
                if track_shapes {
                    shapes.end();
                }
            }
        } else {
            // A column sort moves whole columns; there is no row reader, and the cells go in one
            // at a time in destination order.
            for (dst_i, &src_i) in order.iter().enumerate() {
                let start = moved.len();
                moved.extend(lanes.iter().map(|&k| sh.cell(line(src_i, k))));
                for (&k, cell) in lanes.iter().zip(moved.get_mut(start..).into_iter().flatten()) {
                    body_had_formula |= cell.as_ref().is_some_and(|c| c.formula.is_some());
                    if let Some(c) = cell.as_mut()
                        && let Some(f) = &c.formula
                    {
                        body_arrays |= f.array.is_some() || f.dynamic;
                        if let Some(moved) = f.copied_to(line(src_i, k), line(dst_i as u32, k)) {
                            c.formula = Some(Arc::new(moved));
                        }
                    }
                    if has_pictures && let Some(picture) = sh.cell_pictures.get(&line(src_i, k)) {
                        pictures.push((line(dst_i as u32, k), picture.clone()));
                    }
                }
            }
        }
        drop(row_reader);
        // Which addresses the permutation re-shaped — usually none, and the two lines where a
        // block's first formula (a chain's head, say) trades places with another's. None when the
        // block cannot be described in these terms, and the recalculation then re-indexes every
        // changed cell as it always did.
        let relabelled = if body_had_formula { shapes.relabelled(&order, &lanes, sheet, line) } else { None };
        SortProfile::mark(&mut profile, "gather_cells_and_adjust_formulas");
        // Spilled cells and the ranges they come from are not part of the permutation either, so a
        // body that holds one gets the full recalculation that lays the spills out again. A legacy
        // array that merely overlaps the body counts too: an edit of part of an array is not
        // something a sort may do quietly, and the store answers "is there one at all" in O(1).
        let spilled = sh.any_spilled_in(body);
        let arrays = body_arrays
            || (sh.cells.has_array_anchors()
                && sh.cells.formulas().any(|(c, f, _)| f.array.as_deref().is_some_and(|r| r.start == c && !r.is_single() && r.intersects(&body))));
        // Row heights travel with rows.
        let heights: Vec<Option<LineInfo>> =
            if by_cols { vec![] } else { order.iter().map(|&i| sh.rows.get(&(body.start.row + i)).copied()).collect() };
        // Floating objects anchored inside the sorted body travel with their lines, unless they
        // are pinned absolutely ("Don't move or size with cells", `editAs="absolute"`). Reordering
        // is the inverse of `order`: `dst_of[src] = dst`, built with the gather above.
        // The object's own geometry (its top-left anchor cell, offset and size) is read from the
        // pre-sort `sh`; a two-cell object's bottom-right cell is derived from its size here so it
        // can be re-fitted to the lines it spans after the sort.
        let objs: Vec<Anchor> =
            sh.images.iter().map(|o| o.anchor).chain(sh.charts.iter().map(|o| o.anchor)).chain(sh.shapes.iter().map(|o| o.anchor)).collect();
        let descs: Vec<(u32, u32, f32, f32)> = objs
            .iter()
            .map(|a| {
                let x2 = sh.col_left(a.cell.col) + a.dx as f64 + a.width.max(0.0) as f64;
                let y2 = sh.row_top(a.cell.row) + a.dy as f64 + a.height.max(0.0) as f64;
                let tc = sh.col_at(x2);
                let tr = sh.row_at(y2);
                (tc, tr, (x2 - sh.col_left(tc)) as f32, (y2 - sh.row_top(tr)) as f32)
            })
            .collect();
        SortProfile::mark(&mut profile, "prepare_metadata");
        // A sort is a permutation of the body, so when the body holds every cell the sheet stores in
        // its columns, the write-back can build the store in destination order instead of putting
        // eight million cells back one at a time. Each `put` keeps the band's run bookkeeping
        // straight cell by cell — `runs_set` may split a run, and every split re-points the offsets
        // of all 64 rows of the band — which was 6.1 s of a 7.4 s sort on a thousand columns. The
        // few rows the body leaves outside it (a header, a totals row) are written back unchanged
        // first, so the whole store is one forward pass.
        let used = sh.cells.used_range();
        let rebuild = used.is_some_and(|used| {
            let outside = used.start.row.saturating_sub(body.start.row) + used.end.row.saturating_sub(body.end.row);
            !by_cols && outside <= REBUILD_MAX_OUTSIDE_ROWS && used.start.col >= body.start.col && used.end.col <= body.end.col
        });
        let kept: Vec<(u32, Vec<(u32, Cell)>)> = match used {
            Some(used) if rebuild => {
                let mut kept = Vec::new();
                for row in used.start.row..=used.end.row {
                    if row >= body.start.row && row <= body.end.row {
                        continue;
                    }
                    let mut cells = Vec::new();
                    for col in used.start.col..=used.end.col {
                        if let Some(c) = sh.cell(CellRef::new(row, col)) {
                            cells.push((col, c));
                        }
                    }
                    kept.push((row, cells));
                }
                kept
            }
            _ => Vec::new(),
        };
        let any_formulas = cx.wb.sheets.iter().any(|s| s.cells.has_formulas());
        SortProfile::mark(&mut profile, "detect_formulas");
        {
            let shm = cx.sheet_mut(sheet)?;
            // The hint buffer is filled below, once per formula the block holds: reserved here so it
            // never grows and copies its way to two million keys.
            moved_formulas.reserve(formulas_in_body);
            // Written back a whole destination row at a time: the store packs cells by row, so that is
            // one band and row lookup instead of one per cell, and the write-back was most of the
            // sort's own time. A column sort's destinations are columns, so its cells go one at a time.
            let mut buf: Vec<(u32, Cell)> = Vec::with_capacity(lanes.len());
            let mut i = 0usize;
            if rebuild {
                // Every stored cell is written once, in destination order, into a store that starts
                // empty: the bands' stripes are appended to, never split or shifted.
                shm.cells = cella_model::CellStore::default();
                for (row, mut cells) in kept {
                    shm.set_row_cells(row, &mut cells);
                }
                for dst_i in 0..n {
                    buf.clear();
                    for &k in &lanes {
                        let dst = line(dst_i, k);
                        if let Some(cell) = moved.get_mut(i).and_then(Option::take) {
                            if cell.formula.is_some() {
                                moved_formulas.push((sheet, dst));
                            }
                            buf.push((dst.col, cell));
                        }
                        i += 1;
                    }
                    shm.set_row_cells(body.start.row + dst_i, &mut buf);
                }
            } else {
                for dst_i in 0..n {
                    buf.clear();
                    for &k in &lanes {
                        let dst = line(dst_i, k);
                        match moved.get_mut(i).and_then(Option::take) {
                            Some(cell) if by_cols => shm.set_cell(dst, cell),
                            Some(cell) => {
                                if cell.formula.is_some() {
                                    // Destination order: the list is row-major, the order the closure
                                    // walks best — a list in the source order the gather reads
                                    // scatters its 2M probes over the graph and costs more than the
                                    // values' probes it saves (see `Ctx::formula_seeds`).
                                    moved_formulas.push((sheet, dst));
                                }
                                buf.push((dst.col, cell));
                            }
                            None => {
                                shm.remove_cell(dst);
                            }
                        }
                        i += 1;
                    }
                    if !by_cols && !buf.is_empty() {
                        shm.set_row_cells(body.start.row + dst_i, &mut buf);
                    }
                }
            }
            SortProfile::mark(&mut profile, "write_cells");
            // Every cell of the body is the destination of exactly one source cell, so clearing the
            // body and inserting the permuted entries is the same permutation the cells went through.
            for c in body.iter() {
                shm.comments.remove(&c);
                shm.hyperlinks.remove(&c);
            }
            for (at, cm) in side {
                shm.comments.insert(at, cm);
            }
            for (at, h) in links {
                shm.hyperlinks.insert(at, h);
            }
            // Pictures travel with their cells: the body's own entries go (each of them was collected
            // above, from the line it moves with) and the collected ones are put back.
            shm.cell_pictures.retain(|c, _| !body.contains(*c));
            shm.cell_pictures.extend(pictures);
            shm.rich_texts.retain(|c, _| !body.contains(*c));
            shm.rich_texts.extend(richs);
            for (i, h) in heights.into_iter().enumerate() {
                let row = body.start.row + i as u32;
                match h {
                    Some(info) => {
                        shm.rows.insert(row, LineInfo { hidden: shm.rows.get(&row).is_some_and(|x| x.hidden), ..info });
                    }
                    None => {
                        if let Some(e) = shm.rows.get_mut(&row) {
                            e.size = None;
                        }
                    }
                }
            }
            // Re-anchor floating objects now that the row heights are final. `objs` was collected as
            // images ++ charts ++ shapes, so the same index maps straight onto each vec.
            // Only objects anchored inside the sorted block move: within its lines on the sort axis
            // and within its span on the other axis (a picture beside the block stays put).
            let (b0, b1) = if by_cols { (body.start.col, body.end.col) } else { (body.start.row, body.end.row) };
            let (o0, o1) = if by_cols { (body.start.row, body.end.row) } else { (body.start.col, body.end.col) };
            let ni = shm.images.len();
            let nch = shm.charts.len();
            for (i, (a, desc)) in objs.into_iter().zip(descs).enumerate() {
                let other = if by_cols { a.cell.row } else { a.cell.col };
                if other < o0 || other > o1 {
                    continue;
                }
                let na = sorted_anchor(shm, a, desc, by_cols, b0, b1, &dst_of);
                if na != a {
                    if i < ni {
                        if let Some(o) = shm.images.get_mut(i) {
                            o.anchor = na;
                        }
                    } else if i < ni + nch {
                        if let Some(o) = shm.charts.get_mut(i - ni) {
                            o.anchor = na;
                        }
                    } else if let Some(o) = shm.shapes.get_mut(i - ni - nch) {
                        o.anchor = na;
                    }
                }
            }
        }
        SortProfile::mark(&mut profile, "write_metadata");
        // Every cell of the body was rewritten, so every one of them changed. When no cell in the
        // workbook holds a formula there is nothing for that list to recalculate, and its only
        // other reader is row fitting, which a commit only takes up to 200k cells — so a big sort
        // of plain data skips building six million entries nothing reads.
        // The seed hint the recalculation gets: the list the write-back filled, exactly, when
        // this path described the block's formulas. A block that held no formula names none of
        // them; one whose formulas this path could not describe (a column sort, a text that does not
        // parse, more patterns than the table holds) names no list at all, and the recalculation
        // probes every changed cell as it always did.
        let formula_seeds = if body_had_formula { (!by_cols && !shapes.gave_up).then_some(moved_formulas) } else { Some(Vec::new()) };
        cx.formulas_unchanged = !body_had_formula;
        // A block that holds formulas moves the graph only where the permutation traded one shape
        // for another (see `LineShapes`); everything a values-only block does above still applies.
        cx.relabelled = relabelled;
        // The changed cells that hold a formula: the recalculation's shortcut past the graph probe
        // for every value the sort moved (see `Ctx::formula_seeds`).
        cx.formula_seeds = formula_seeds;
        if body.count() <= 200_000 || any_formulas {
            cx.changed.extend(body.iter().map(|c| (sheet, c)));
        }
        // A sort is a permutation of the body, not a structural edit: the changed cells above are
        // what the commit's recalculation walks, so only what depends on them is recomputed
        // instead of the whole workbook. Arrays and spills are the exception (see above).
        cx.structural = arrays || spilled;
        SortProfile::mark(&mut profile, "collect_changes");
        SortProfile::report(profile, n, nk, by_cols, false);
        Ok(Json::Null)
    })?;
    Ok(json!({"sorted": body.a1()}))
}

/// Re-anchor one floating object for a sort. `bottom` is the object's bottom-right line and the
/// offset of that corner inside it, measured before the sort. `map` (via `dst_of`) translates a
/// line index on the moving axis and is the identity outside `b0..=b1`. `sh` is the post-sort
/// grid (row heights already reordered), so re-fitting uses the heights the object lands on.
/// Objects pinned absolutely ("Don't move or size with cells") never move; "move but don't size"
/// keeps its size; "move and size" is re-fitted when its whole extent stays inside the body.
fn sorted_anchor(sh: &Sheet, a: Anchor, bottom: (u32, u32, f32, f32), by_cols: bool, b0: u32, b1: u32, dst_of: &[u32]) -> Anchor {
    if a.mode == AnchorMode::Absolute {
        return a;
    }
    let (tc, tr, tdx, tdy) = bottom;
    let map = |v: u32| -> u32 { if v >= b0 && v <= b1 { dst_of.get((v - b0) as usize).map_or(v, |&d| b0 + d) } else { v } };
    let (axis_start, axis_end) = if by_cols { (a.cell.col, tc) } else { (a.cell.row, tr) };
    if axis_start < b0 || axis_start > b1 {
        return a;
    }
    let (nr, nc) = if by_cols { (a.cell.row, map(a.cell.col)) } else { (map(a.cell.row), a.cell.col) };
    if a.mode == AnchorMode::MoveAndSize && axis_end >= b0 && axis_end <= b1 {
        let (nbr, nbc) = if by_cols { (tr, map(tc)) } else { (map(tr), tc) };
        let x1 = sh.col_left(nc) + a.dx as f64;
        let y1 = sh.row_top(nr) + a.dy as f64;
        let x2 = sh.col_left(nbc) + tdx as f64;
        let y2 = sh.row_top(nbr) + tdy as f64;
        Anchor { cell: CellRef::new(nr, nc), dx: a.dx, dy: a.dy, width: (x2 - x1).max(0.0) as f32, height: (y2 - y1).max(0.0) as f32, mode: a.mode }
    } else {
        Anchor { cell: CellRef::new(nr, nc), ..a }
    }
}

// ---------------------------------------------------------------- filter

/// Drops the sheet AutoFilter when it is the one over `range`, giving its hidden rows back.
/// Used when a table stops carrying a filter (its filter buttons go): the criteria were the
/// table's, and a table without them has nowhere to keep them — the file represents a filter only
/// in the sheet or the table part. Left on the sheet they were dropped on save while the rows they
/// hid were written as hand-hidden ones, so the reopened sheet hid rows nothing could clear
/// (found by the command-sequence fuzzer: `data.filterBy` then `table.headerRow` off).
pub(crate) fn drop_filter_over(sh: &mut Sheet, range: RangeRef) {
    let Some(af) = sh.autofilter.as_ref() else { return };
    if !range.contains_range(&af.range) {
        return;
    }
    let body = af.range;
    sh.autofilter = None;
    // The line info each hidden row gave up comes back with it (a height, a style, a hand-hidden
    // flag); what the filter hides elsewhere stays parked.
    let saved = sh.filter_hidden.take_saved();
    sh.filter_hidden.retain(|row| row < body.start.row || row > body.end.row);
    for (row, info) in saved {
        if row >= body.start.row && row <= body.end.row {
            // Merge, never overwrite: a height or style set on the row while the filter
            // hid it lives in the line map and survives the give-back (filled_from).
            let cur = sh.rows.entry(row).or_default();
            *cur = (*cur).filled_from(info);
        } else {
            sh.filter_hidden.save(row, info);
        }
    }
}

fn toggle_filter(s: &mut Session, p: &Json) -> Result<Json> {
    let (sheet, r) = data_target(s, p, "data.filter")?;
    super::refuse_unless_allowed(s, sheet, "Filtering", |p| p.autofilter)?;
    // Which table the command is about: the one at the range it was given, else the one the
    // active cell is in (a menu click has no range and means "the table I am in"). The selection
    // must not decide it when a range was named — a filter command over B20:F22 was toggling the
    // dropdown of whatever table the cursor happened to sit in, which silently turned that table's
    // filter off and left the sheet's filter nowhere to be written.
    let at = if p.get("range").is_some() || sheet != s.doc()?.wb.active_sheet { r.start } else { s.doc()?.selection.active };
    let has = s.doc()?.wb.sheet(sheet).is_some_and(|sh| sh.autofilter.is_some());
    let in_table = s.doc()?.wb.sheet(sheet).and_then(|sh| sh.table_at(at).map(|t| t.name.clone()));
    if let Some(name) = in_table {
        return edit(s, |cx| {
            let sh = cx.sheet_mut(sheet)?;
            let mut dropped = None;
            if let Some(t) = sh.tables.iter_mut().find(|t| t.name == name) {
                t.filter_button = !t.filter_button;
                if !t.filter_button {
                    t.filter.clear();
                    dropped = Some(t.range);
                }
            }
            if let Some(range) = dropped {
                drop_filter_over(sh, range);
                cx.visibility = true; // the rows the filter hid come back: SUBTOTAL(10x) reads that
            }
            Ok(Json::Null)
        });
    }
    if has {
        return edit(s, |cx| {
            let sh = cx.sheet_mut(sheet)?;
            // The filter's own rows come back with it; rows hidden by hand or by a collapsed group
            // stay hidden, and so do a table's (its filter is still on).
            let mut gone = std::mem::take(&mut sh.filter_hidden);
            for (r, info) in gone.take_saved() {
                let cur = sh.rows.entry(r).or_default();
                *cur = (*cur).filled_from(info);
            }
            let filtered: Vec<u32> = sh.rows.keys().filter(|r| sh.is_row_filtered(*r)).collect();
            sh.autofilter = None;
            for r in filtered {
                if let Some(info) = sh.rows.get_mut(&r) {
                    info.hidden = false;
                }
            }
            cx.visibility = true;
            Ok(json!({"filter": false}))
        });
    }
    install_filter(s, p)
}

/// The sheet, AutoFilter range and table a filter install would use: `p.range`, or the selection's
/// data when no range is named. A range over a table becomes the table's own filter range (header
/// row through the last data row, without the totals row): the file has nowhere to put a sheet
/// AutoFilter over a table, and the table part carries the criteria.
fn filter_plan(s: &Session, p: &Json, cmd: &str) -> Result<(usize, RangeRef, Option<String>)> {
    let (sheet, mut r) = data_target(s, p, cmd)?;
    // A selected header row filters the data below it (#201).
    if p.get("range").is_none() && r.height() == 1 {
        let d = s.doc()?;
        let sh = d.wb.active().ok_or(EngineError::NoDocument)?;
        let below = current_region(sh, r.start).end.row;
        if below > r.end.row {
            r = RangeRef::new(r.start, CellRef::new(below, r.end.col));
        }
    }
    let table = {
        let d = s.doc()?;
        d.wb.sheet(sheet).and_then(|sh| sh.tables.iter().find(|t| t.header_row && t.range.intersects(&r)).map(|t| (t.name.clone(), t.filter_range())))
    };
    if let Some((_, tr)) = &table {
        r = *tr;
    }
    Ok((sheet, r, table.map(|(name, _)| name)))
}

/// Turn a sheet AutoFilter on over `p.range`, or over the data range of the selection.
fn install_filter(s: &mut Session, p: &Json) -> Result<Json> {
    let (sheet, r, table) = filter_plan(s, p, "data.filter")?;
    edit(s, |cx| {
        let sh = cx.sheet_mut(sheet)?;
        if let Some(name) = &table
            && let Some(t) = sh.tables.iter_mut().find(|t| t.name == *name)
        {
            t.filter_button = true;
        }
        sh.autofilter = Some(AutoFilter { range: r, criteria: vec![] });
        Ok(json!({"filter": true, "range": r.a1()}))
    })
}

/// `data.filterBy`'s optional range on the active sheet: an A1 range, optionally prefixed with
/// that same sheet's name.
fn filter_by_range(s: &Session, sheet: usize, p: &Json) -> Result<RangeRef> {
    let text = str_param(p, "range").ok_or_else(|| bad("data.filterBy", "`range` must be an A1 range"))?;
    let (name, body) = split_sheet(text);
    if let Some(name) = name
        && s.doc()?.wb.sheet_index(&name) != Some(sheet)
    {
        return Err(bad("data.filterBy", format!("`{text}` names a sheet other than the active one")));
    }
    RangeRef::parse(body).ok_or_else(|| bad("data.filterBy", format!("not a range: `{text}`")))
}

fn filter_by(s: &mut Session, p: &Json) -> Result<Json> {
    let sheet = s.doc()?.wb.active_sheet;
    super::refuse_unless_allowed(s, sheet, "Filtering", |p| p.autofilter)?;
    let explicit = if p.get("range").is_some() { Some(filter_by_range(s, sheet, p)?) } else { None };
    let existing = s.doc()?.wb.sheet(sheet).and_then(|sh| sh.autofilter.clone());
    let (af, install, table) = if let Some(af) = existing {
        if let Some(range) = explicit
            && range != af.range
        {
            return Err(bad("data.filterBy", "`range` does not match the sheet's AutoFilter"));
        }
        (af, false, None)
    } else if let Some(range) = explicit {
        let table = {
            let d = s.doc()?;
            let sh = d.wb.sheet(sheet).ok_or(EngineError::NoDocument)?;
            sh.tables.iter().find(|t| t.filter_button && t.header_row && t.filter_range() == range).map(|t| (t.name.clone(), t.filter.is_empty()))
        };
        let Some((name, local_empty)) = table else {
            return Err(bad("data.filterBy", "`range` does not match a table's filter range"));
        };
        if !local_empty {
            return Err(bad("data.filterBy", format!("the table `{name}` already carries a filter")));
        }
        (AutoFilter { range, criteria: Vec::new() }, true, Some(name))
    } else {
        let (_, range, table) = filter_plan(s, &json!({}), "data.filter")?;
        (AutoFilter { range, criteria: Vec::new() }, true, table)
    };
    let col = match col_param(p.get("column"), af.range.start.col) {
        Some(c) => c,
        // A number too large to be a column is outside the filter range, not a missing parameter.
        None if p.get("column").is_some_and(|v| v.as_u64().is_some()) => return Err(bad("data.filterBy", "column outside the filter range")),
        None => return Err(bad("data.filterBy", "missing `column`")),
    };
    if col < af.range.start.col || col > af.range.end.col {
        return Err(bad("data.filterBy", "column outside the filter range"));
    }
    let off = col - af.range.start.col;
    let crit = if bool_param(p, "clear").unwrap_or(false) {
        None
    } else if let Some(vals) = p.get("values").and_then(Json::as_array) {
        Some(FilterCriterion::Values {
            values: vals.iter().map(super::edit::json_to_input).collect(),
            blanks: bool_param(p, "blanks").unwrap_or(false),
        })
    } else if let Some(c) = p.get("custom") {
        let a = (c.get("op").and_then(Json::as_str).unwrap_or("=").to_string(), c.get("value").map(super::edit::json_to_input).unwrap_or_default());
        let b = c.get("op2").and_then(Json::as_str).map(|o| (o.to_string(), c.get("value2").map(super::edit::json_to_input).unwrap_or_default()));
        Some(FilterCriterion::Custom { a, b, and: c.get("and").and_then(Json::as_bool).unwrap_or(true) })
    } else if let Some(c) = p.get("fillColor").and_then(Json::as_str).and_then(cella_model::style::Color::from_hex) {
        Some(FilterCriterion::FillColor(c))
    } else if let Some(c) = p.get("fontColor").and_then(Json::as_str).and_then(cella_model::style::Color::from_hex) {
        Some(FilterCriterion::FontColor(c))
    } else if let Some(t) = p.get("top") {
        Some(FilterCriterion::Top10 {
            bottom: t.get("bottom").and_then(Json::as_bool).unwrap_or(false),
            percent: t.get("percent").and_then(Json::as_bool).unwrap_or(false),
            count: t.get("count").and_then(Json::as_u64).unwrap_or(10) as u32,
        })
    } else {
        bool_param(p, "aboveAverage").map(FilterCriterion::AboveAverage)
    };
    edit(s, |cx| {
        let sh = cx.sheet_mut(sheet)?;
        if install {
            if let Some(name) = &table
                && let Some(t) = sh.tables.iter_mut().find(|t| t.name == *name)
            {
                t.filter_button = true;
            }
            sh.autofilter = Some(af.clone());
        }
        if let Some(a) = sh.autofilter.as_mut() {
            a.criteria.retain(|(o, _)| *o != off);
            if let Some(c) = crit.clone() {
                a.criteria.push((off, c));
            }
        }
        apply_filter(&mut cx.wb, sheet);
        cx.visibility = true; // only which rows are shown changed, not any cell's value
        Ok(Json::Null)
    })?;
    let hidden = s.doc()?.wb.sheet(sheet).map(|sh| sh.rows.values().filter(|r| r.hidden).count() + sh.filter_hidden.count() as usize).unwrap_or(0);
    Ok(json!({"hiddenRows": hidden}))
}

/// Does a value pass a custom comparison (`>`, `=*abc*`, `<>x`…)?
/// Hides rows of the autofilter range that fail any criterion.
pub(crate) fn apply_filter(wb: &mut Workbook, sheet: usize) {
    let Some(sh) = wb.sheet(sheet) else { return };
    let Some(af) = sh.autofilter.clone() else { return };
    let _r = af.range;
    // The criteria live in the model: the reader asks the same question of a file whose rows
    // it cannot tell apart (see `cella_model::filter`).
    let mut hide = cella_model::filter::hidden_rows(wb, sh, &af);
    // A row no filter covers is never filtered: a table's totals row is out of every range, so a
    // filter whose range runs over it (the sheet's does, when it is the table's) must leave it
    // alone. Hiding one wrote it as a hand-hidden row — the file can only hold a filtered row as
    // hidden, and the reader has no range to put it back in — so the sheet reopened with a row
    // the running one showed. Found by the command-sequence fuzz: a top-2 filter, delete the
    // table's totals row, then a value filter, and the save/reload invariant saw rows differ.
    let ranges = sh.filter_row_ranges();
    hide.retain(|(row, hidden)| !*hidden || ranges.iter().any(|(a, b)| row >= a && row <= b));
    let Some(shm) = wb.sheet_mut(sheet) else { return };
    // The previous filter gives back what it took off the rows it hid.
    let mut previous = std::mem::take(&mut shm.filter_hidden);
    for (row, info) in previous.take_saved() {
        let cur = shm.rows.entry(row).or_default();
        *cur = (*cur).filled_from(info);
    }
    // The answer is a bitmap, not a line-info entry per row: a filtered id column hides a
    // million rows, and an entry each made every scroll walk all of them (see FilterHidden).
    let mut hidden = FilterHidden::build(hide.iter().filter(|(_, h)| *h).map(|(row, _)| *row), BTreeMap::new());
    for (row, h) in hide {
        if !h {
            continue;
        }
        if let Some(info) = shm.rows.remove(&row) {
            // A height, a whole-row style or a hand-hidden flag: kept for when the row returns.
            hidden.save(row, info);
        }
    }
    shm.filter_hidden = hidden;
}

/// Work hoisted out of the filter row loop: the value sets. The display text is formatted inside
/// the criteria that read it, so a Top 10, an average or a colour filter formats nothing at all —
/// formatting a million cells for nothing was most of a filter change.
fn clear_filter(s: &mut Session, _: &Json) -> Result<Json> {
    let sheet = s.doc()?.wb.active_sheet;
    edit(s, |cx| {
        let sh = cx.sheet_mut(sheet)?;
        if let Some(a) = sh.autofilter.as_mut() {
            a.criteria.clear();
        }
        apply_filter(&mut cx.wb, sheet);
        cx.visibility = true;
        Ok(Json::Null)
    })
}

fn reapply(s: &mut Session, _: &Json) -> Result<Json> {
    let sheet = s.doc()?.wb.active_sheet;
    edit(s, |cx| {
        apply_filter(&mut cx.wb, sheet);
        cx.visibility = true;
        Ok(Json::Null)
    })
}

/// Most distinct values the filter dropdown lists, as Excel's own list stops at 1,000. An id
/// column has one value per row, so an uncapped list meant a million strings — built by walking
/// and formatting a million cells, on every frame the menu was open.
pub const FILTER_VALUES_MAX: usize = 1_000;

/// Distinct display values of a filter column (for the dropdown list), and whether the column has
/// more than [`FILTER_VALUES_MAX`] of them.
pub fn filter_values(wb: &Workbook, sheet: usize, col: u32) -> (Vec<(String, bool, u32)>, bool) {
    let Some(sh) = wb.sheet(sheet) else { return (vec![], false) };
    let Some(af) = &sh.autofilter else { return (vec![], false) };
    let off = col.saturating_sub(af.range.start.col);
    let selected: Option<&FilterCriterion> = af.criteria.iter().find(|(o, _)| *o == off).map(|(_, c)| c);
    let mut seen = std::collections::BTreeMap::new();
    let mut truncated = false;
    for row in af.range.start.row + 1..=af.range.end.row.min(af.range.start.row + 1_000_000) {
        let c = CellRef::new(row, col);
        let v = sh.value(c);
        let blank = cella_model::filter::filter_blank(&v);
        let t = if blank { "(Blanks)".to_string() } else { crate::display::cell_text(wb, sh, c) };
        let on = match selected {
            Some(FilterCriterion::Values { values, blanks }) => {
                if blank {
                    *blanks
                } else {
                    values.iter().any(|x| x.eq_ignore_ascii_case(&t))
                }
            }
            _ => true,
        };
        let key = if blank { sort_key(&Value::Empty) } else { sort_key(&v) };
        // The count is what WPS prints after each value, and what "duplicates" / "unique" are
        // decided on: a value that appears once is unique, one that appears more is a duplicate.
        let entry = seen.entry((key, t)).or_insert((on, 0u32));
        entry.1 = entry.1.saturating_add(1);
        if seen.len() > FILTER_VALUES_MAX {
            // One past the cap tells us the column has more; the extra value is not listed.
            truncated = true;
            break;
        }
    }
    let mut out: Vec<(String, bool, u32)> = seen.into_iter().map(|((_, t), (on, n))| (t, on, n)).collect();
    if truncated {
        out.truncate(FILTER_VALUES_MAX);
    }
    (out, truncated)
}

/// Case-sensitive tie-break for text that is equal ignoring case: as in Excel, lowercase sorts
/// before uppercase at the first letter that differs in case.
fn case_order(a: &str, b: &str) -> Ordering {
    a.chars().zip(b.chars()).find(|(x, y)| x != y).map_or(Ordering::Equal, |(x, y)| y.is_lowercase().cmp(&x.is_lowercase()))
}

fn sort_key(v: &Value) -> (u8, i64, String) {
    match v {
        Value::Number(n) => (0, (n * 1e6) as i64, String::new()),
        Value::Text(t) => (1, 0, t.to_lowercase()),
        Value::Bool(b) => (2, *b as i64, String::new()),
        Value::Empty => (9, 0, String::new()),
        _ => (3, 0, v.display()),
    }
}

// ---------------------------------------------------------------- tools

/// What a duplicate scan of one area finds, without touching it: the first row of each key
/// (`keep`) and every later row repeating one (`duplicate_rows`), over the data rows of the
/// trimmed range starting at `start`.
struct DuplicateScan {
    sheet: usize,
    range: RangeRef,
    start: u32,
    header: bool,
    keep: Vec<u32>,
    duplicate_rows: Vec<u32>,
}

/// The scan checking and removing share — same range trimming, header guess, column validation
/// and shown-text comparison — so "there are N duplicates" and removing them can never disagree.
/// Read-only: it edits nothing, so it pushes no undo step and changes no value or format.
fn scan_duplicates(s: &Session, p: &Json, cmd: &str) -> Result<DuplicateScan> {
    let (sheet, r) = data_target(s, p, cmd)?;
    let d = s.doc()?;
    let sh = d.wb.sheet(sheet).ok_or(EngineError::NoDocument)?;
    // Rows and columns past the data are blank: only the part with data is compared (whole
    // columns compared a million blank rows and reported them as removed duplicates).
    let r = sh.used_range().and_then(|u| r.intersection(&u)).unwrap_or(RangeRef::cell(r.start));
    super::check_bulk(r.count())?;
    let header = bool_param(p, "header").unwrap_or_else(|| guess_header(&d.wb, sh, r));
    let cols: Vec<u32> = p
        .get("columns")
        .and_then(Json::as_array)
        .map(|a| a.iter().filter_map(|c| col_param(Some(c), r.start.col)).collect())
        .unwrap_or_else(|| (r.start.col..=r.end.col).collect());
    // With no column to compare, every row key is empty: the first row would survive and every
    // other row would be deleted as a duplicate. A column outside the range compares data the
    // user didn't select. Excel refuses both.
    if cols.is_empty() || cols.iter().any(|c| !(r.start.col..=r.end.col).contains(c)) {
        return Err(bad(cmd, "`columns` must name at least one column of the range"));
    }
    let start = r.start.row + header as u32;
    let mut seen = std::collections::HashSet::new();
    let mut keep: Vec<u32> = Vec::new();
    let mut duplicate_rows: Vec<u32> = Vec::new();
    // Cells are compared by the text they show, as in Excel: the same date in two formats
    // isn't a duplicate, while 1.01 and 1.02 shown as 1.0 are. A selection usually holds a
    // handful of styles, so the number format is parsed once a style instead of once a cell
    // (the global format cache still took a lock and cloned it for every one of 10M cells).
    let date_system = d.wb.date_system;
    let mut formats: std::collections::HashMap<StyleId, cella_numfmt::NumberFormat> = std::collections::HashMap::new();
    let mut shown = |c: CellRef| {
        let style = sh.style_id(c);
        let fmt = formats.entry(style).or_insert_with(|| crate::display::number_format(d.wb.styles.get(style).num_fmt.as_str()));
        cella_numfmt::format_value(&sh.value(c), fmt, date_system).text
    };
    for row in start..=r.end.row {
        let key: Vec<String> = cols.iter().map(|c| shown(CellRef::new(row, *c)).to_lowercase()).collect();
        if seen.insert(key) {
            keep.push(row);
        } else {
            duplicate_rows.push(row);
        }
    }
    Ok(DuplicateScan { sheet, range: r, start, header, keep, duplicate_rows })
}

/// How many duplicate rows an area holds and where they are, changing nothing. This is the safe
/// main operation the Remove Duplicates dialog offers first; removal stays a separate command
/// the dialog reaches only through its explicit confirm.
fn check_duplicates(s: &mut Session, p: &Json) -> Result<Json> {
    let scan = scan_duplicates(s, p, "data.checkDuplicates")?;
    // The count is exact; the row list is capped so a whole-column check cannot build a
    // million-entry answer. `truncated` says the list stops at the cap.
    const MAX_LISTED_ROWS: usize = 100;
    let listed: Vec<String> = scan.duplicate_rows.iter().take(MAX_LISTED_ROWS).map(|row| CellRef::new(*row, scan.range.start.col).a1()).collect();
    Ok(json!({
        "duplicates": scan.duplicate_rows.len(),
        "remaining": scan.keep.len(),
        "rows": listed,
        "truncated": scan.duplicate_rows.len() > MAX_LISTED_ROWS,
        "header": scan.header,
        "range": scan.range.a1(),
    }))
}

fn remove_duplicates(s: &mut Session, p: &Json) -> Result<Json> {
    let scan = scan_duplicates(s, p, "data.removeDuplicates")?;
    let removed = scan.duplicate_rows.len();
    let remaining = scan.keep.len();
    let DuplicateScan { sheet, range: r, start, keep, .. } = scan;
    edit(s, |cx| {
        cx.materialise_bands(sheet);
        let Some(sh) = cx.wb.sheet(sheet) else { return Ok(()) };
        let pictures: Vec<_> = keep
            .iter()
            .enumerate()
            .flat_map(|(i, row)| {
                (r.start.col..=r.end.col)
                    .filter_map(move |col| sh.cell_pictures.get(&CellRef::new(*row, col)).map(|p| (CellRef::new(start + i as u32, col), p.clone())))
            })
            .collect();
        let richs: Vec<_> = keep
            .iter()
            .enumerate()
            .flat_map(|(i, row)| {
                (r.start.col..=r.end.col).filter_map(move |col| {
                    sh.rich_texts.get(&CellRef::new(*row, col)).map(|rich| (CellRef::new(start + i as u32, col), rich.clone()))
                })
            })
            .collect();
        // Rows a filter keeps are compacted to `start + i`, so the notes and hyperlinks that
        // describe them move with them; the ones on removed rows are dropped with the row.
        let notes: Vec<_> = keep
            .iter()
            .enumerate()
            .flat_map(|(i, row)| {
                (r.start.col..=r.end.col)
                    .filter_map(move |col| sh.comments.get(&CellRef::new(*row, col)).map(|cm| (CellRef::new(start + i as u32, col), cm.clone())))
            })
            .collect();
        let links: Vec<_> = keep
            .iter()
            .enumerate()
            .flat_map(|(i, row)| {
                (r.start.col..=r.end.col)
                    .filter_map(move |col| sh.hyperlinks.get(&CellRef::new(*row, col)).map(|h| (CellRef::new(start + i as u32, col), h.clone())))
            })
            .collect();
        // Legacy arrays are stored whole in their anchor cell, so a compaction that moves the
        // anchor must move the range it covers with it, and one that would cut an array apart is
        // refused. Without this the anchor moved up and the formula kept covering the cells it was
        // at, which the fuzzer saw as `F11: array formula covers F14`.
        let area = RangeRef::new(CellRef::new(start, r.start.col), CellRef::new(r.end.row, r.end.col));
        let moved_arrays = arrays_moved_by_row_compaction(sh, area, start, &keep)?;
        let mut rows: Vec<Vec<Option<Cell>>> =
            keep.iter().map(|row| (r.start.col..=r.end.col).map(|c| sh.cell(CellRef::new(*row, c))).collect()).collect();
        let mut shapes = cella_formula::ShapeTable::default();
        for (i, cells) in rows.iter_mut().enumerate() {
            let to_row = start + i as u32;
            for (j, cell) in cells.iter_mut().enumerate() {
                let Some(cell) = cell else { continue };
                let Some(f) = cell.formula.as_mut() else { continue };
                let old = CellRef::new(keep[i], r.start.col + j as u32);
                let at = CellRef::new(to_row, r.start.col + j as u32);
                if let Some(new) = moved_arrays.get(&old) {
                    Arc::make_mut(f).array = Some(Box::new(*new));
                }
                // A formula's shape holds its relative references as offsets from the cell the
                // formula was written at, so a compaction that moves the cell must give it a shape
                // of its own: left as it was, the cell resolved at its new row and read a
                // different reference than the text it saves (the fuzzer found an XLOOKUP showing
                // #REF! in memory and 0 after a reload, the same file both times).
                if old != at {
                    let rewrite = f.shape.as_ref().is_some_and(|s| s.file_rewrite);
                    let (array, dynamic) = (f.array.clone(), f.dynamic);
                    *f = Arc::new(match f.expr_at(old) {
                        Some(e) => {
                            let mut g = Formula::from_expr_at(e, at, &mut shapes, rewrite);
                            g.array = array;
                            g.dynamic = dynamic;
                            g
                        }
                        None => Formula::from_text(&f.text_at(at).unwrap_or_default()),
                    });
                }
            }
        }
        let shm = cx.sheet_mut(sheet)?;
        for row in start..=r.end.row {
            for c in r.start.col..=r.end.col {
                shm.remove_cell(CellRef::new(row, c));
            }
        }
        for row in start..=r.end.row {
            for c in r.start.col..=r.end.col {
                let at = CellRef::new(row, c);
                shm.comments.remove(&at);
                shm.hyperlinks.remove(&at);
            }
        }
        for (i, cells) in rows.into_iter().enumerate() {
            for (j, cell) in cells.into_iter().enumerate() {
                if let Some(cell) = cell {
                    shm.set_cell(CellRef::new(start + i as u32, r.start.col + j as u32), cell);
                }
            }
        }
        shm.cell_pictures.extend(pictures);
        shm.rich_texts.extend(richs);
        for (at, cm) in notes {
            shm.comments.insert(at, cm);
        }
        for (at, h) in links {
            shm.hyperlinks.insert(at, h);
        }
        for c in RangeRef::new(CellRef::new(start, r.start.col), r.end).iter() {
            cx.changed.push((sheet, c));
        }
        // A moved array re-spills from its new anchor, which a full recalculation rebuilds.
        cx.structural |= !moved_arrays.is_empty();
        Ok(())
    })?;
    Ok(json!({"removed": removed, "remaining": remaining}))
}

/// Where a row compaction that writes the kept rows at `start` sends each legacy array inside
/// `area`: old anchor → the range the formula must cover at its new place.
///
/// An array moves as a whole or not at all. Every one of its rows must survive, in order and
/// adjacent, and the array must sit entirely inside the compacted area; otherwise the compaction
/// would leave a formula whose range covers cells it no longer owns, so it is refused the way
/// Excel refuses an edit of part of an array.
fn arrays_moved_by_row_compaction(sh: &Sheet, area: RangeRef, start: u32, keep: &[u32]) -> Result<std::collections::HashMap<CellRef, RangeRef>> {
    let dest: std::collections::HashMap<u32, u32> = keep.iter().enumerate().map(|(i, row)| (*row, start.saturating_add(i as u32))).collect();
    let refuse = || EngineError::Other("You can't change part of an array.".into());
    let mut out = std::collections::HashMap::new();
    for (c, f, _) in sh.cells.formulas() {
        let Some(a) = f.array.as_deref().filter(|a| a.start == c && a.intersects(&area)) else { continue };
        if !area.contains_range(a) {
            return Err(refuse());
        }
        let first = dest.get(&a.start.row).copied().ok_or_else(refuse)?;
        for row in a.start.row..=a.end.row {
            let want = first.checked_add(row - a.start.row).ok_or_else(refuse)?;
            if dest.get(&row) != Some(&want) {
                return Err(refuse());
            }
        }
        let height = a.end.row - a.start.row;
        let moved = RangeRef::new(CellRef::new(first, a.start.col), CellRef::new(first.checked_add(height).ok_or_else(refuse)?, a.end.col));
        out.insert(c, moved);
    }
    Ok(out)
}

fn text_to_columns(s: &mut Session, p: &Json) -> Result<Json> {
    let r = target_range(s, p)?;
    let sheet = target_sheet(s, p)?;
    let mut delims: Vec<char> = p
        .get("delimiters")
        .and_then(Json::as_array)
        .map(|a| a.iter().filter_map(|d| d.as_str().and_then(|x| x.chars().next())).collect())
        .unwrap_or_else(|| vec!['\t']);
    if let Some(o) = str_param(p, "other").and_then(|o| o.chars().next()) {
        delims.push(o);
    }
    let fixed: Option<Vec<usize>> =
        p.get("fixedWidths").and_then(Json::as_array).map(|a| a.iter().filter_map(|x| x.as_u64().map(|v| v as usize)).collect());
    let consecutive = bool_param(p, "treatConsecutive").unwrap_or(false);
    let quote = str_param(p, "textQualifier").and_then(|q| q.chars().next()).unwrap_or('"');
    let dest = cell_param_on(s, p, "destination", sheet)?.unwrap_or(r.start);
    edit(s, |cx| {
        let Some(sh) = cx.wb.sheet(sheet) else { return Ok(()) };
        let mut out: Vec<(CellRef, String)> = Vec::new();
        for (i, row) in (r.start.row..=r.end.row).enumerate() {
            let text = sh.value(CellRef::new(row, r.start.col)).display();
            let parts: Vec<String> = match &fixed {
                Some(w) => {
                    let chars: Vec<char> = text.chars().collect();
                    let mut cuts = vec![0];
                    let mut breaks: Vec<usize> = w.iter().copied().filter(|x| *x > 0 && *x < chars.len()).collect();
                    breaks.sort_unstable();
                    breaks.dedup();
                    cuts.extend(breaks);
                    cuts.push(chars.len());
                    cuts.windows(2)
                        .map(|p| chars.get(p[0]..p[1]).map(|s| s.iter().collect::<String>().trim().to_string()).unwrap_or_default())
                        .collect()
                }
                None => split_delimited(&text, &delims, consecutive, quote),
            };
            for (j, part) in parts.into_iter().enumerate() {
                out.push((CellRef::new(dest.row + i as u32, dest.col + j as u32), part));
            }
        }
        let mut shapes = cella_formula::ShapeTable::default();
        for (c, t) in out {
            let cell = super::edit::input_to_cell(&t, sheet, c, &mut cx.wb, &mut shapes).unwrap_or(None);
            let shm = cx.sheet_mut(sheet)?;
            match cell {
                Some(x) => shm.set_cell(c, x),
                None => {
                    shm.remove_cell(c);
                }
            }
            cx.changed.push((sheet, c));
        }
        Ok(())
    })?;
    ok()
}

fn split_delimited(text: &str, delims: &[char], consecutive: bool, quote: char) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_q = false;
    let mut last_delim = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == quote {
            if in_q && chars.peek() == Some(&quote) {
                cur.push(quote);
                chars.next();
            } else {
                in_q = !in_q;
            }
            continue;
        }
        if !in_q && delims.contains(&c) {
            if consecutive && last_delim {
                continue;
            }
            out.push(std::mem::take(&mut cur));
            last_delim = true;
            continue;
        }
        last_delim = false;
        cur.push(c);
    }
    out.push(cur);
    out
}

// ---------------------------------------------------------------- validation

fn op_param(s: Option<&str>) -> CfOperator {
    match s.unwrap_or("between") {
        "notBetween" => CfOperator::NotBetween,
        "equal" => CfOperator::Equal,
        "notEqual" => CfOperator::NotEqual,
        "greater" | "greaterThan" => CfOperator::Greater,
        "less" | "lessThan" => CfOperator::Less,
        "greaterOrEqual" | "greaterThanOrEqual" => CfOperator::GreaterOrEqual,
        "lessOrEqual" | "lessThanOrEqual" => CfOperator::LessOrEqual,
        _ => CfOperator::Between,
    }
}

/// `r` minus `cut`, as up to four non-overlapping rectangles.
fn subtract_range(r: RangeRef, cut: &RangeRef) -> Vec<RangeRef> {
    let Some(i) = r.intersection(cut) else { return vec![r] };
    let mut out = Vec::new();
    if i.start.row > r.start.row {
        out.push(RangeRef::new(r.start, CellRef::new(i.start.row - 1, r.end.col)));
    }
    if i.end.row < r.end.row {
        out.push(RangeRef::new(CellRef::new(i.end.row + 1, r.start.col), r.end));
    }
    if i.start.col > r.start.col {
        out.push(RangeRef::new(CellRef::new(i.start.row, r.start.col), CellRef::new(i.end.row, i.start.col - 1)));
    }
    if i.end.col < r.end.col {
        out.push(RangeRef::new(CellRef::new(i.start.row, i.end.col + 1), CellRef::new(i.end.row, r.end.col)));
    }
    out
}

/// Removes the cells of `cuts` from every validation, keeping the rest of each rule's ranges.
pub(super) fn remove_validation_cells(validations: &mut Vec<Validation>, cuts: &[RangeRef]) {
    for dv in validations.iter_mut() {
        for cut in cuts {
            dv.ranges = dv.ranges.iter().flat_map(|r| subtract_range(*r, cut)).collect();
        }
    }
    validations.retain(|d| !d.ranges.is_empty());
}

/// The one-click list: with a `source` the selection becomes a list of those values, without one the
/// validation dialog opens already set to the list type. WPS calls this 下拉列表.
fn dropdown_list(s: &mut Session, p: &Json) -> Result<Json> {
    let Some(source) = str_param(p, "source").map(|t| t.trim().to_string()).filter(|t| !t.is_empty()) else {
        s.ui_requests.push(crate::UiRequest::Dialog("dataValidation".into(), json!({"type": "list"})));
        return ok();
    };
    let mut params = p.clone();
    if let Some(obj) = params.as_object_mut() {
        obj.insert("type".into(), json!("list"));
        obj.insert("formula1".into(), json!(source));
    }
    validation(s, &params)
}

#[cfg(test)]
mod dropdown_tests {
    use super::*;

    fn fruits() -> Session {
        let mut s = Session::new();
        s.new_workbook();
        s.execute("range.setValues", json!({"range": "D1:D3", "values": [["Red"], ["Green"], ["Blue"]]})).unwrap();
        s.execute("selection.set", json!({"range": "A1:A3"})).unwrap();
        s
    }

    #[test]
    fn a_source_makes_the_selection_a_list() {
        let mut s = fruits();
        s.execute("data.dropdownList", json!({"range": "A1:A3", "source": "D1:D3"})).unwrap();
        // The list is in force: a value on it passes, one that is not fails.
        assert_eq!(s.execute("data.validate", json!({"cell": "A1", "input": "Green"})).unwrap()["ok"], json!(true));
        assert_eq!(s.execute("data.validate", json!({"cell": "A1", "input": "Purple"})).unwrap()["ok"], json!(false));
    }

    #[test]
    fn without_a_source_the_dialog_opens_on_the_list_type() {
        let mut s = fruits();
        s.execute("data.dropdownList", json!({})).unwrap();
        let asked = s.ui_requests.iter().any(|r| match r {
            crate::UiRequest::Dialog(name, params) => name == "dataValidation" && params["type"] == "list",
            _ => false,
        });
        assert!(asked, "the validation dialog is asked for, already set to a list");
    }
}

fn validation(s: &mut Session, p: &Json) -> Result<Json> {
    let ranges = target_ranges(s, p)?;
    let sheet = target_sheet(s, p)?;
    if bool_param(p, "clear").unwrap_or(false) {
        return edit(s, |cx| {
            let sh = cx.sheet_mut(sheet)?;
            remove_validation_cells(&mut sh.validations, &ranges);
            Ok(Json::Null)
        });
    }
    let Some(kind) = str_param(p, "type") else {
        s.ui_requests.push(crate::UiRequest::Dialog("dataValidation".into(), json!({})));
        return ok();
    };
    let kind = match kind {
        "whole" => ValidationKind::Whole,
        "decimal" => ValidationKind::Decimal,
        "list" => ValidationKind::List,
        "date" => ValidationKind::Date,
        "time" => ValidationKind::Time,
        "textLength" => ValidationKind::TextLength,
        "custom" => ValidationKind::Custom,
        "any" => ValidationKind::Any,
        // An unknown type used to give an "any value" rule, saved as `type="none"`: no validation.
        other => return Err(bad("data.validation", format!("unknown type `{other}` (any, whole, decimal, list, date, time, textLength, custom)"))),
    };
    if kind == ValidationKind::List && str_param(p, "formula1").is_none_or(|f| f.trim().trim_start_matches('=').is_empty()) {
        return Err(bad("data.validation", "a list validation needs `formula1`"));
    }
    const OPERATORS: [&str; 12] = [
        "between",
        "notBetween",
        "equal",
        "notEqual",
        "greater",
        "greaterThan",
        "less",
        "lessThan",
        "greaterOrEqual",
        "greaterThanOrEqual",
        "lessOrEqual",
        "lessThanOrEqual",
    ];
    if let Some(op) = str_param(p, "operator").filter(|op| !OPERATORS.contains(op)) {
        return Err(bad("data.validation", format!("unknown operator `{op}` ({})", OPERATORS.join(", "))));
    }
    let error_style = match str_param(p, "errorStyle") {
        None | Some("stop") => ErrorStyle::Stop,
        Some("warning") => ErrorStyle::Warning,
        Some("information") => ErrorStyle::Information,
        Some(other) => return Err(bad("data.validation", format!("unknown errorStyle `{other}` (stop, warning, information)"))),
    };
    let f1 = str_param(p, "formula1").unwrap_or("");
    let f1 = if kind == ValidationKind::List { list_source(f1) } else { f1.trim_start_matches('=').to_string() };
    let dv = Validation {
        ranges: ranges.clone(),
        kind,
        op: op_param(str_param(p, "operator")),
        f1,
        f2: str_param(p, "formula2").map(|f| f.trim_start_matches('=').to_string()),
        allow_blank: bool_param(p, "ignoreBlank").unwrap_or(true),
        in_cell_dropdown: bool_param(p, "dropdown").unwrap_or(true),
        input_title: str_param(p, "inputTitle").unwrap_or("").into(),
        input_message: str_param(p, "inputMessage").unwrap_or("").into(),
        show_input: if kind == ValidationKind::List { bool_param(p, "showInput").unwrap_or(true) } else { true },
        error_title: str_param(p, "errorTitle").unwrap_or("").into(),
        error_message: str_param(p, "errorMessage").unwrap_or("").into(),
        error_style,
        show_error: if kind == ValidationKind::List { bool_param(p, "showError").unwrap_or(true) } else { true },
    };
    edit(s, |cx| {
        let sh = cx.sheet_mut(sheet)?;
        remove_validation_cells(&mut sh.validations, &ranges);
        sh.validations.push(dv.clone());
        Ok(Json::Null)
    })
}

/// Whether a list rule's source is a literal list (`"a,b"`, or `a,b` typed without quotes) rather
/// than a reference or a name to evaluate.
fn is_literal_list(f: &str) -> bool {
    f.starts_with('"')
        || (!f.contains('!')
            && cella_formula::parse(f).map(|e| !matches!(e, cella_formula::Expr::Ref(_) | cella_formula::Expr::Name(_))).unwrap_or(true))
}

/// A list rule's source as a file stores it. A literal list typed without quotes, as in Excel's
/// Source box (`Open,In progress,Closed`), becomes the quoted string Excel saves
/// (`"Open,In progress,Closed"`, inner quotes doubled); unquoted, the file would read it as a
/// formula. A formula (`=…`), a reference, a name or an already quoted list is kept as before.
fn list_source(f: &str) -> String {
    let t = f.trim();
    if t.is_empty() || t.starts_with('=') || t.starts_with('"') || !is_literal_list(t) {
        return f.trim_start_matches('=').to_string();
    }
    format!("\"{}\"", t.replace('"', "\"\""))
}

/// List entries of a list validation (literal or from a range).
pub fn list_items(wb: &Workbook, sheet: usize, dv: &Validation) -> Vec<String> {
    let f = dv.f1.trim();
    if is_literal_list(f) {
        // A quoted list is a string literal: `""` inside stands for one `"`.
        let items = match f.strip_prefix('"').and_then(|x| x.strip_suffix('"')) {
            Some(body) => body.replace("\"\"", "\""),
            None => f.trim_matches('"').to_string(),
        };
        return items.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
    }
    let at = dv.ranges.first().map(|r| r.start).unwrap_or_default();
    match cella_calc::evaluate(wb, sheet, at, f) {
        Value::Array(a) => a.data.iter().filter(|v| !v.is_empty()).map(Value::display).collect(),
        v if !v.is_empty() && !v.is_error() => vec![v.display()],
        _ => vec![],
    }
}

/// Checks typed input against the validation of a cell. `Ok(None)` = valid.
pub fn check_validation(wb: &Workbook, sheet: usize, at: CellRef, input: &str) -> Option<(Validation, String)> {
    let sh = wb.sheet(sheet)?;
    let dv = sh.validations.iter().find(|d| d.ranges.iter().any(|r| r.contains(at)))?;
    if dv.kind == ValidationKind::Any || !dv.show_error {
        return None;
    }
    if input.is_empty() && dv.allow_blank {
        return None;
    }
    let v = cella_core::parse::parse_input(input, wb.date_system).value;
    // The formulas are written for the first cell of the range and see the value being entered,
    // as in Excel (a custom `=A1>10` on A1:A9 checks A5's new value at A5).
    let first = dv.ranges.first().map(|r| r.start).unwrap_or(at);
    let entered;
    let wb = if sh.value(at) == v {
        wb
    } else {
        let mut w = wb.clone();
        if let Some(sh) = w.sheet_mut(sheet) {
            let style = sh.style_id(at);
            sh.cells.set(at, Cell { value: v.clone(), style, ..Default::default() });
        }
        entered = w;
        &entered
    };
    let eval = |f: &str| cella_calc::evaluate(wb, sheet, at, &formula_at(f, first, at));
    let num = |f: &str| eval(f).to_number().ok();
    let ok = match dv.kind {
        ValidationKind::List => list_items(wb, sheet, dv).iter().any(|x| x.eq_ignore_ascii_case(input)),
        ValidationKind::Custom => eval(&dv.f1).to_bool().unwrap_or(false),
        ValidationKind::TextLength => {
            let n = input.chars().count() as f64;
            compare_op(dv.op, n, num(&dv.f1), dv.f2.as_deref().and_then(num))
        }
        _ => match v.as_f64() {
            Some(n) => {
                if dv.kind == ValidationKind::Whole && n.fract() != 0.0 {
                    false
                } else {
                    compare_op(dv.op, n, num(&dv.f1), dv.f2.as_deref().and_then(num))
                }
            }
            None => false,
        },
    };
    if ok {
        return None;
    }
    let msg = if dv.error_message.is_empty() {
        "This value doesn't match the data validation restrictions defined for this cell.".to_string()
    } else {
        dv.error_message.clone()
    };
    Some((dv.clone(), msg))
}

/// A formula written for `first`, as seen from `at` (relative references shifted).
fn formula_at(f: &str, first: CellRef, at: CellRef) -> String {
    if first == at {
        return f.to_string();
    }
    match cella_formula::parse(f.trim_start_matches('=')) {
        Ok(e) => cella_formula::print(&cella_formula::adjust::shift_relative(e, at.row as i64 - first.row as i64, at.col as i64 - first.col as i64)),
        Err(_) => f.to_string(),
    }
}

/// Moves the relative references of a rule formula written for `first` so it reads the same cells from `to`
/// (pasting a rule); text without relative references (constants, literal lists) stays as typed.
pub(super) fn move_rule_formula(f: &str, first: CellRef, to: CellRef) -> String {
    if first == to {
        return f.to_string();
    }
    let moved = formula_at(f, first, to);
    let has_relative = cella_formula::parse(f.trim_start_matches('=')).is_ok_and(|e| cella_formula::print(&e) != moved);
    let eq = if f.starts_with('=') { "=" } else { "" };
    if has_relative { format!("{eq}{moved}") } else { f.to_string() }
}

fn compare_op(op: CfOperator, n: f64, a: Option<f64>, b: Option<f64>) -> bool {
    let Some(a) = a else { return false };
    match op {
        CfOperator::Between => b.is_some_and(|b| n >= a.min(b) && n <= a.max(b)),
        CfOperator::NotBetween => b.is_some_and(|b| n < a.min(b) || n > a.max(b)),
        CfOperator::Equal => n == a,
        CfOperator::NotEqual => n != a,
        CfOperator::Greater => n > a,
        CfOperator::Less => n < a,
        CfOperator::GreaterOrEqual => n >= a,
        CfOperator::LessOrEqual => n <= a,
    }
}

fn validate_cmd(s: &mut Session, p: &Json) -> Result<Json> {
    let d = s.doc()?;
    let at = cell_param(s, p, "cell")?.unwrap_or(d.selection.active);
    let input = str_param(p, "input").unwrap_or("");
    match check_validation(&d.wb, d.wb.active_sheet, at, input) {
        None => Ok(json!({"ok": true})),
        Some((dv, msg)) => Ok(json!({"ok": false, "message": msg, "title": dv.error_title, "style": format!("{:?}", dv.error_style)})),
    }
}

fn circle_invalid(s: &mut Session, _: &Json) -> Result<Json> {
    let d = s.doc()?;
    let sheet = d.wb.active_sheet;
    let Some(sh) = d.wb.sheet(sheet) else { return Err(EngineError::NoDocument) };
    let mut bad_cells = Vec::new();
    for dv in &sh.validations {
        for r in &dv.ranges {
            let r = sh.used_range().and_then(|u| r.intersection(&u));
            let Some(r) = r else { continue };
            for c in r.iter().take(100_000) {
                let text = sh.input_text(c);
                if !text.is_empty() && check_validation(&d.wb, sheet, c, &text).is_some() {
                    bad_cells.push(c.a1());
                }
            }
        }
    }
    Ok(json!({"invalid": bad_cells}))
}

// ---------------------------------------------------------------- outline

fn outline_lines(s: &Session, p: &Json) -> Result<(bool, u32, u32)> {
    if let Some(r) = str_param(p, "rows").and_then(parse_lines) {
        return Ok((true, r.start.row, r.end.row));
    }
    if let Some(r) = str_param(p, "cols").and_then(parse_lines) {
        return Ok((false, r.start.col, r.end.col));
    }
    let r = s.doc()?.selection.current();
    match str_param(p, "by") {
        Some("rows") => Ok((true, r.start.row, r.end.row)),
        Some("cols" | "columns") => Ok((false, r.start.col, r.end.col)),
        _ if r.is_full_cols() && !r.is_full_rows() => Ok((false, r.start.col, r.end.col)),
        _ => Ok((true, r.start.row, r.end.row)),
    }
}

fn group(s: &mut Session, p: &Json, on: bool) -> Result<Json> {
    let si = target_sheet(s, p)?;
    // The selection belongs to the active sheet, so another sheet needs its lines.
    if si != s.doc()?.wb.active_sheet && p.get("rows").is_none() && p.get("cols").is_none() {
        return Err(bad(if on { "data.group" } else { "data.ungroup" }, "missing `rows` or `cols`: the selection is on the active sheet"));
    }
    let (rows, a, b) = outline_lines(s, p)?;
    edit(s, |cx| {
        let sh = cx.sheet_mut(si)?;
        let map = if rows { &mut sh.rows } else { &mut sh.cols };
        let b = b.min(a.saturating_add(1_048_575));
        // Grouping only raises a level; ungrouping a collapsed group shows its lines again. Both
        // leave every cell's content alone, so nothing is evaluated unless a line came back.
        let mut revealed = false;
        for i in a..=b {
            let e = map.entry(i).or_default();
            e.outline = if on { (e.outline + 1).min(outline::MAX_LEVEL) } else { e.outline.saturating_sub(1) };
            if !on && e.outline == 0 && e.hidden {
                e.hidden = false;
                revealed = true;
            }
        }
        // A summary line whose group is gone has nothing left to collapse.
        if !on
            && !outline::groups(map).iter().any(|g| g.end == b)
            && let Some(e) = map.get_mut(&b.saturating_add(1))
        {
            e.collapsed = false;
        }
        // SUBTOTAL(10x) reads which rows are hidden; ungrouping a collapsed group changes that.
        cx.visibility = revealed;
        Ok(Json::Null)
    })
}

/// Hide Detail / Show Detail: the innermost group (or the one at `level`) that holds the lines, or
/// failing that the one they are the summary of. Hiding marks the summary line collapsed (the
/// + button, saved to XLSX); showing keeps inner groups that were collapsed on their own collapsed.
fn detail(s: &mut Session, p: &Json, hide: bool) -> Result<Json> {
    let (rows, a, b) = outline_lines(s, p)?;
    let want = p.get("level").and_then(Json::as_u64).map(|l| l.min(outline::MAX_LEVEL as u64) as u8);
    edit(s, |cx| {
        let si = cx.sheet_index();
        let sh = cx.sheet_mut(si)?;
        let map = if rows { &mut sh.rows } else { &mut sh.cols };
        let all = outline::groups(map);
        let level_ok = |g: &outline::OutlineGroup| want.is_none_or(|l| g.level == l);
        let pick = |hit: &dyn Fn(&outline::OutlineGroup) -> bool| -> Vec<outline::OutlineGroup> {
            let hits: Vec<_> = all.iter().filter(|g| level_ok(g) && hit(g)).copied().collect();
            let deepest = hits.iter().map(|g| g.level).max().unwrap_or(0);
            hits.into_iter().filter(|g| g.level == deepest).collect()
        };
        let mut chosen = pick(&|g| g.start <= b && g.end >= a);
        if chosen.is_empty() {
            chosen = pick(&|g| g.summary() >= a && g.summary() <= b);
        }
        for g in chosen {
            // Inner groups collapsed on their own (their summary marked), before this one changes.
            let inner: Vec<outline::OutlineGroup> = all
                .iter()
                .filter(|o| o.level > g.level && o.start >= g.start && o.end <= g.end && o.summary() != g.summary())
                .filter(|o| map.get(&o.summary()).is_some_and(|e| e.collapsed))
                .copied()
                .collect();
            for i in g.start..=g.end {
                if let Some(e) = map.get_mut(&i) {
                    set_hidden(e, hide || inner.iter().any(|o| o.contains(i)));
                }
            }
            if hide {
                map.entry(g.summary()).or_default().collapsed = true;
            } else if let Some(e) = map.get_mut(&g.summary()) {
                e.collapsed = false;
            }
        }
        cx.visibility = true;
        Ok(Json::Null)
    })
}

/// Hides or shows an outline line. A line shown with a zero size (files that hide columns as
/// `width="0" hidden="1"`) gets the default size back, as Unhide does; otherwise + would mark the
/// group expanded and leave it invisible (#1714).
fn set_hidden(e: &mut LineInfo, hidden: bool) {
    e.hidden = hidden;
    if !hidden && e.size == Some(0.0) {
        e.size = None;
    }
}

/// The outline's level buttons: show rows / columns down to outline level `n` (1 = only the
/// top-level summaries); deeper detail is hidden and its summary lines marked collapsed.
fn show_levels(s: &mut Session, p: &Json) -> Result<Json> {
    let level = |k: &str| p.get(k).and_then(Json::as_u64).map(|n| n.clamp(1, outline::MAX_LEVEL as u64 + 1) as u8);
    let (rows, cols) = (level("rows"), level("cols"));
    if rows.is_none() && cols.is_none() {
        return Err(EngineError::BadParams {
            cmd: "data.showLevels".into(),
            msg: "give `rows` or `cols`: the outline level to show (1 = top-level summaries only)".into(),
        });
    }
    edit(s, |cx| {
        let si = cx.sheet_index();
        let sh = cx.sheet_mut(si)?;
        for (map, n) in [(&mut sh.rows, rows), (&mut sh.cols, cols)] {
            let Some(n) = n else { continue };
            let groups = outline::groups(map);
            for e in map.values_mut().filter(|e| e.outline > 0) {
                set_hidden(e, e.outline >= n);
            }
            // Inner groups come first, so a summary line shared with the group around it ends up
            // as that outer group says.
            for g in groups {
                map.entry(g.summary()).or_default().collapsed = g.level >= n;
            }
        }
        cx.visibility = true;
        Ok(Json::Null)
    })
}

/// Data › Outline › Settings: where the summary line of a group sits. The setting is kept on the
/// sheet and travels with the file; without a param the command reports it.
fn outline_settings(s: &mut Session, p: &Json) -> Result<Json> {
    let si = target_sheet(s, p)?;
    edit(s, |cx| {
        let sh = cx.sheet_mut(si)?;
        if let Some(on) = bool_param(p, "summaryBelow") {
            sh.summary_below = on;
        }
        if let Some(on) = bool_param(p, "summaryRight") {
            sh.summary_right = on;
        }
        Ok(json!({"summaryBelow": sh.summary_below, "summaryRight": sh.summary_right}))
    })
}

fn subtotal(s: &mut Session, p: &Json) -> Result<Json> {
    let (sheet, r) = data_target(s, p, "data.subtotal")?;
    let header = bool_param(p, "header").unwrap_or(true);
    let group_col = col_param(p.get("groupBy"), r.start.col).unwrap_or(r.start.col);
    let func = str_param(p, "function").unwrap_or("sum");
    let code = match func {
        "count" => 3,
        "average" => 1,
        "max" => 4,
        "min" => 5,
        "product" => 6,
        _ => 9,
    };
    let cols: Vec<u32> = p
        .get("columns")
        .and_then(Json::as_array)
        .map(|a| a.iter().filter_map(|c| col_param(Some(c), r.start.col)).collect())
        .unwrap_or_else(|| vec![r.end.col]);
    let label = match func {
        "count" => "Count",
        "average" => "Average",
        "max" => "Max",
        "min" => "Min",
        "product" => "Product",
        _ => "Total",
    };
    // Group boundaries (header in the first row), read before the sheet moves.
    let d = s.doc()?;
    let sh = d.wb.sheet(sheet).ok_or(EngineError::NoDocument)?;
    let mut groups: Vec<(u32, u32, String)> = Vec::new();
    let first = r.start.row + u32::from(header);
    let mut start = first;
    let mut prev = sh.value(CellRef::new(first, group_col));
    for row in first..=r.end.row + 1 {
        if row > r.end.row {
            groups.push((start, r.end.row, prev.display()));
            break;
        }
        let cur = sh.value(CellRef::new(row, group_col));
        // A group is a run of one displayed value. Compare the values first — free for a run that
        // repeats exactly, which is every row of a sorted report — and format only the pair that
        // differs but may still print the same (1e20 against 1e20 + 1): the scan used to format
        // two cells a row, a million allocations for a column of ten-digit integers.
        if cur != prev && cur.display() != prev.display() {
            groups.push((start, row - 1, prev.display()));
            start = row;
            prev = cur;
        }
    }
    let n = groups.len() as u32;
    // One line opens before each group's total row, in the coordinates the sheet has now; the
    // grand total opens one past the last of them — on the same line, when the last group ends at
    // the range's own last row.
    let mut at: Vec<u32> = groups.iter().map(|(_, g1, _)| g1 + 1).collect();
    at.push(r.end.row + 1);
    // The batch pushes everything from its first insert down: refuse to shift data off the sheet.
    if let Some(u) = sh.used_range()
        && u.end.row >= first
        && u64::from(u.end.row) + u64::from(n) + 1 >= u64::from(cella_core::MAX_ROWS)
    {
        return Err(EngineError::Other("To prevent possible loss of data, Excel cannot shift nonblank cells off of the worksheet.".into()));
    }
    super::sheet::check_lines_protection(s, p, cella_formula::adjust::Axis::Rows, first, 1, true)?;
    // One commit for the whole report: the batch is expensive because it *was* one insert a
    // group — every insert copied the workbook, rewrote every formula and recalculated everything
    // (Θ(groups × rows) instead of Θ(rows)).
    let drawn = edit(s, |cx| {
        let name = cx.wb.sheet(sheet).map(|s| s.name.clone()).unwrap_or_default();
        cx.protection_checked = true;
        super::sheet::insert_rows_at(cx, sheet, &at)?;
        super::sheet::rewrite_inserts(&mut cx.wb, &name, &at);
        let mut shapes = cella_formula::ShapeTable::default();
        for (i, (g0, g1, group)) in groups.iter().enumerate() {
            let i = i as u32;
            // The group's rows as the batch left them, and the total row it opened after them.
            let (top, bottom, row) = (g0 + i, g1 + i, g1 + 1 + i);
            let lbl = CellRef::new(row, group_col);
            let cell = super::edit::input_to_cell(&format!("{group} {label}"), sheet, lbl, &mut cx.wb, &mut shapes)?.unwrap_or_default();
            cx.sheet_mut(sheet)?.set_cell(lbl, cell);
            cx.touch(sheet, lbl);
            for c in &cols {
                let range = RangeRef::new(CellRef::new(top, *c), CellRef::new(bottom, *c)).a1();
                let at_cell = CellRef::new(row, *c);
                let input = format!("=SUBTOTAL({code},{range})");
                let cell = super::edit::input_to_cell(&input, sheet, at_cell, &mut cx.wb, &mut shapes)?.unwrap_or_default();
                cx.sheet_mut(sheet)?.set_cell(at_cell, cell);
                cx.touch(sheet, at_cell);
            }
            // Bold across the range (Home › Bold), then the group goes one level in (Data › Group).
            let mut cache: std::collections::HashMap<StyleId, StyleId> = std::collections::HashMap::new();
            for c in r.start.col..=r.end.col {
                let at = CellRef::new(row, c);
                let st = cx.wb.sheet(sheet).map(|sh| sh.style_id(at)).unwrap_or_default();
                let bold = *cache.entry(st).or_insert_with(|| cx.wb.styles.derive(st, |s| s.font.bold = true));
                cx.sheet_mut(sheet)?.set_style(at, bold);
            }
            let sh = cx.sheet_mut(sheet)?;
            for line in top..=bottom {
                let e = sh.rows.entry(line).or_default();
                e.outline = (e.outline + 1).min(outline::MAX_LEVEL);
            }
        }
        // The grand total: one line past the last group's, over every total row above it.
        let last = r.end.row + 1 + n;
        let lbl = CellRef::new(last, group_col);
        let cell = super::edit::input_to_cell(&format!("Grand {label}"), sheet, lbl, &mut cx.wb, &mut shapes)?.unwrap_or_default();
        cx.sheet_mut(sheet)?.set_cell(lbl, cell);
        cx.touch(sheet, lbl);
        for c in &cols {
            let range = RangeRef::new(CellRef::new(first, *c), CellRef::new(last - 1, *c)).a1();
            let at_cell = CellRef::new(last, *c);
            let input = format!("=SUBTOTAL({code},{range})");
            let cell = super::edit::input_to_cell(&input, sheet, at_cell, &mut cx.wb, &mut shapes)?.unwrap_or_default();
            cx.sheet_mut(sheet)?.set_cell(at_cell, cell);
            cx.touch(sheet, at_cell);
        }
        cx.structural = true;
        Ok(n)
    })?;
    super::sheet::cancel_copy_mode(s);
    Ok(json!({"groups": drawn}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bulk_commands_refuse_ranges_above_the_memory_limit() {
        assert!(crate::cmd::check_bulk(crate::cmd::MAX_BULK_CELLS).is_ok());
        let err = crate::cmd::check_bulk(crate::cmd::MAX_BULK_CELLS + 1).expect_err("one cell over the limit");
        assert!(err.to_string().contains("too large"), "{err}");
    }

    /// A header plus three rows, with only the middle two rows selected: sorting that
    /// selection alone would split the surrounding list. Pairs stay (name, score) so a
    /// row that travelled whole is visible in every assertion below.
    fn partial_sort_session() -> Session {
        let mut s = Session::new();
        s.new_workbook();
        s.execute("range.setValues", json!({"range": "A1", "values": [["Name", "Score"], ["c", 3], ["a", 1], ["b", 2]]})).unwrap();
        s.execute("selection.set", json!({"range": "A2:B3"})).unwrap();
        s
    }

    fn sort_pairs(s: &Session) -> Vec<(Value, Value)> {
        let sh = s.doc().unwrap().wb.sheet(0).unwrap();
        (0..4).map(|r| (sh.value(CellRef::new(r, 0)), sh.value(CellRef::new(r, 1)))).collect()
    }

    fn sort_warning_params(s: &Session) -> Option<Json> {
        s.ui_requests.iter().find_map(|r| match r {
            crate::UiRequest::Dialog(name, p) if name == "sortWarning" => Some(p.clone()),
            _ => None,
        })
    }

    fn original_pairs() -> Vec<(Value, Value)> {
        vec![
            (Value::from("Name"), Value::from("Score")),
            (Value::from("c"), Value::Number(3.0)),
            (Value::from("a"), Value::Number(1.0)),
            (Value::from("b"), Value::Number(2.0)),
        ]
    }

    #[test]
    fn sort_partial_selection_warns_before_quick_sort() {
        let mut s = partial_sort_session();
        let r = s.execute("data.sortAscending", json!({"warnPartial": true, "column": "A"})).unwrap();
        assert_eq!(r["needsConfirmation"], json!(true), "the caller is told a question is pending: {r}");
        let p = sort_warning_params(&s).expect("a sortWarning is queued instead of sorting");
        assert_eq!(p["command"], json!("data.sortAscending"));
        assert_eq!(p["selectionRange"], json!("A2:B3"));
        assert_eq!(p["expandedRange"], json!("A1:B4"), "expansion is the surrounding region");
        assert_eq!(p["pending"]["column"], json!("A"), "the key column survives the question");
        assert_eq!(p["expand"], json!(true), "expanding is the default choice");
        assert_eq!(sort_pairs(&s), original_pairs(), "nothing is sorted before the answer");
    }

    #[test]
    fn sort_partial_selection_programmatic_sorts_selection_only() {
        // No `warnPartial` (every programmatic caller): sort exactly the selection, queue nothing.
        let mut s = partial_sort_session();
        s.execute("data.sortAscending", json!({"column": "A"})).unwrap();
        assert!(sort_warning_params(&s).is_none(), "programmatic calls never open the warning");
        let mut want = original_pairs();
        want[1] = (Value::from("a"), Value::Number(1.0));
        want[2] = (Value::from("c"), Value::Number(3.0));
        assert_eq!(sort_pairs(&s), want, "only A2:B3 sorted; row 4 and the header stayed put");
    }

    #[test]
    fn sort_partial_expanded_range_sorts_whole_region_with_header() {
        // The shape the warning's confirm re-runs: an explicit range never re-warns.
        let mut s = partial_sort_session();
        s.execute("data.sortAscending", json!({"range": "A1:B4", "warnPartial": true, "column": "A"})).unwrap();
        assert!(sort_warning_params(&s).is_none(), "an explicit range is the caller's answer already");
        assert_eq!(
            sort_pairs(&s),
            vec![
                (Value::from("Name"), Value::from("Score")),
                (Value::from("a"), Value::Number(1.0)),
                (Value::from("b"), Value::Number(2.0)),
                (Value::from("c"), Value::Number(3.0)),
            ],
            "the header row stayed first and each score travelled with its name"
        );
    }

    #[test]
    fn sort_partial_custom_sort_warns_and_preserves_keys() {
        let mut s = partial_sort_session();
        s.execute("data.sort", json!({"warnPartial": true, "keys": [{"column": "B", "order": "asc"}]})).unwrap();
        let p = sort_warning_params(&s).expect("custom sort asks too");
        assert_eq!(p["command"], json!("data.sort"));
        assert_eq!(p["pending"]["keys"], json!([{"column": "B", "order": "asc"}]), "levels are preserved");
        assert!(p["pending"].get("warnPartial").is_none(), "the re-run must not ask twice");
        assert_eq!(sort_pairs(&s), original_pairs(), "nothing sorted before the answer");
        // Continue with the current selection: the preserved keys sort A2:B3 by Score.
        s.execute("data.sort", json!({"range": "A2:B3", "keys": [{"column": "B", "order": "asc"}]})).unwrap();
        assert_eq!(sort_pairs(&s)[1], (Value::from("a"), Value::Number(1.0)));
        assert_eq!(sort_pairs(&s)[2], (Value::from("c"), Value::Number(3.0)));
        assert_eq!(sort_pairs(&s)[3], (Value::from("b"), Value::Number(2.0)), "row 4 untouched");
    }

    #[test]
    fn sort_partial_single_cell_and_full_selection_do_not_warn() {
        let mut s = partial_sort_session();
        s.execute("selection.set", json!({"range": "A2"})).unwrap();
        s.execute("data.sortAscending", json!({"warnPartial": true, "column": "A"})).unwrap();
        assert!(sort_warning_params(&s).is_none(), "a single cell already means the whole region");
        assert_eq!(sort_pairs(&s)[0], (Value::from("Name"), Value::from("Score")));
        assert_eq!(sort_pairs(&s)[1], (Value::from("a"), Value::Number(1.0)), "the region sorted at once");

        let mut s = partial_sort_session();
        s.execute("selection.set", json!({"range": "A1:B4"})).unwrap();
        s.execute("data.sortAscending", json!({"warnPartial": true, "column": "A"})).unwrap();
        assert!(sort_warning_params(&s).is_none(), "the full region needs no question");
        assert_eq!(sort_pairs(&s)[3], (Value::from("c"), Value::Number(3.0)));
    }

    #[test]
    fn sort_partial_filter_range_does_not_warn() {
        let mut s = partial_sort_session();
        s.execute("data.filter", json!({"range": "A1:B4"})).unwrap();
        // The filter menu's own shape: the AutoFilter range named explicitly.
        s.execute("data.sort", json!({"range": "A1:B4", "warnPartial": true, "header": true, "keys": [{"column": "A", "order": "asc"}]})).unwrap();
        assert!(sort_warning_params(&s).is_none(), "filter-menu sorting is already scoped");
        // Selecting exactly the filter range is the full area for this purpose.
        s.execute("selection.set", json!({"range": "A1:B4"})).unwrap();
        s.execute("data.sortAscending", json!({"warnPartial": true, "column": "A"})).unwrap();
        assert!(sort_warning_params(&s).is_none(), "the whole filter range needs no question");
        // A proper subset of the filter range still asks, and expands to the filter range.
        let mut s = partial_sort_session();
        s.execute("data.filter", json!({"range": "A1:B4"})).unwrap();
        s.execute("data.sortAscending", json!({"warnPartial": true, "column": "A"})).unwrap();
        let p = sort_warning_params(&s).expect("a subset of the filter range still asks");
        assert_eq!(p["expandedRange"], json!("A1:B4"), "expansion stops at the filter range");
        assert_eq!(sort_pairs(&s), original_pairs(), "nothing sorted before the answer");
    }

    /// Two blocks separated by a blank row (row 5): A1:B4 and A6:B8. The selection
    /// A2:B6 starts inside the first block and reaches one row into the second.
    fn multi_block_session() -> Session {
        let mut s = Session::new();
        s.new_workbook();
        s.execute(
            "range.setValues",
            json!({"range": "A1", "values": [["Name", "Score"], ["c", 3], ["a", 1], ["b", 2], [null, null], ["e", 5], ["d", 4], ["f", 6]]}),
        )
        .unwrap();
        s.execute("selection.set", json!({"range": "A2:B6"})).unwrap();
        s
    }

    fn multi_block_pairs(s: &Session) -> Vec<(Value, Value)> {
        let sh = s.doc().unwrap().wb.sheet(0).unwrap();
        (0..8).map(|r| (sh.value(CellRef::new(r, 0)), sh.value(CellRef::new(r, 1)))).collect()
    }

    #[test]
    fn sort_partial_multi_block_warns_with_bounding_expansion() {
        let mut s = multi_block_session();
        let before = multi_block_pairs(&s);
        let r = s.execute("data.sortAscending", json!({"warnPartial": true, "column": "A"})).unwrap();
        assert_eq!(r["needsConfirmation"], json!(true), "cross-block sorting must ask first: {r}");
        let p = sort_warning_params(&s).expect("a sortWarning is queued instead of sorting across blocks");
        assert_eq!(p["selectionRange"], json!("A2:B6"));
        assert_eq!(p["expandedRange"], json!("A1:B8"), "expansion spans both blocks and the blank line");
        assert_eq!(p["multiBlock"], json!(true), "the dialog is told the blocks are separate");
        assert_eq!(p["pending"]["column"], json!("A"));
        assert_eq!(multi_block_pairs(&s), before, "nothing sorted before the answer");
    }

    #[test]
    fn sort_partial_multi_block_programmatic_sorts_selection_only() {
        // The direct-call contract is unchanged: no ask, exactly the named selection sorts
        // (row 6 leaves its block-mates behind — the caller named that range explicitly).
        let mut s = multi_block_session();
        s.execute("data.sortAscending", json!({"column": "A"})).unwrap();
        assert!(sort_warning_params(&s).is_none(), "programmatic calls never open the warning");
        let pairs = multi_block_pairs(&s);
        let names: Vec<Value> = pairs.iter().map(|(a, _)| a.clone()).collect();
        assert_eq!(
            names,
            vec![
                Value::from("Name"),
                Value::from("a"),
                Value::from("b"),
                Value::from("c"),
                Value::from("e"),
                Value::Empty,
                Value::from("d"),
                Value::from("f"),
            ],
            "A2:B6 sorted alone (blank line last); A7:B8 untouched"
        );
    }

    #[test]
    fn row_sort_keeps_holes_styled_blanks_and_formulas_after_paging() {
        let mut s = Session::new();
        s.new_workbook();
        s.execute("range.setValues", json!({"range": "A1:D3", "values": [[2, 20, null, "=B1*2"], [1, 11], [1, 12, "text", "=B3*2"]]})).unwrap();
        s.execute("home.bold", json!({"range": "C1", "on": true})).unwrap();
        let d = s.doc_mut().unwrap();
        let sh = Arc::make_mut(&mut d.wb).sheet_mut(0).unwrap();
        let styled = sh.cell(CellRef::new(0, 2)).expect("the styled blank is a stored cell");
        assert!(styled.value.is_empty());
        assert!(sh.cells.enable_paging());
        let before = d.wb.clone();

        s.execute("data.sort", json!({"range": "A1:D3", "header": false, "keys": [{"column": "A"}]})).unwrap();
        let sh = s.doc().unwrap().wb.sheet(0).unwrap();
        assert_eq!(sh.value(CellRef::new(0, 1)), Value::Number(11.0), "the two 1s keep their order");
        assert!(sh.cell(CellRef::new(0, 2)).is_none(), "the source hole cleared the old styled blank");
        assert!(sh.cell(CellRef::new(0, 3)).is_none(), "the source hole cleared the old formula");
        assert_eq!(sh.value(CellRef::new(1, 2)), Value::from("text"));
        assert_eq!(sh.value(CellRef::new(1, 3)), Value::Number(24.0));
        assert_eq!(sh.cell(CellRef::new(2, 2)), Some(styled));
        assert_eq!(sh.value(CellRef::new(2, 3)), Value::Number(40.0));

        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(*s.doc().unwrap().wb, *before);
    }

    /// A sort's recalculation is told which of the changed cells hold a formula (see
    /// `Ctx::formula_seeds`), so it does not probe the graph for the values it moved. The values
    /// are still seeds: a formula outside the block that reads one still recalculates, and every
    /// formula the sort moved is still evaluated — the hint shortens the probe, never the work.
    #[test]
    fn a_sort_of_a_formula_block_recalculates_what_moved_and_what_reads_it() {
        let mut s = Session::new();
        s.new_workbook();
        s.execute(
            "range.setValues",
            json!({"range": "A1", "values": [
                [1, "=A1*10", null],
                [2, "=A2*10", null],
                [3, "=A3*10", null],
            ]}),
        )
        .unwrap();
        // E1 reads a value the sort moves; E2 a formula it moves.
        s.execute("cell.set", json!({"cell": "E1", "input": "=A3+100"})).unwrap();
        s.execute("cell.set", json!({"cell": "E2", "input": "=B3+200"})).unwrap();
        s.execute("data.sortDescending", json!({"range": "A1:C3", "column": "A"})).unwrap();
        let d = s.doc().unwrap();
        let sh = d.wb.sheet(0).unwrap();
        let at = |a: &str| CellRef::parse(a).unwrap();
        assert_eq!(sh.value(at("A1")), Value::Number(3.0), "the block is sorted descending");
        assert_eq!(sh.value(at("A3")), Value::Number(1.0));
        assert_eq!(sh.value(at("B1")), Value::Number(30.0), "the formulas moved with their rows");
        assert_eq!(sh.value(at("B3")), Value::Number(10.0));
        assert_eq!(sh.value(at("E1")), Value::Number(101.0), "a formula reading a moved value recalculated");
        assert_eq!(sh.value(at("E2")), Value::Number(210.0), "a formula reading a moved formula recalculated");
        // Every formula of the block was queued, the values beside them were not.
        assert!(d.calc.last_recalc_cells >= 5, "{} cells recalculated", d.calc.last_recalc_cells);
    }

    /// A formula the sort moved is queued even when no changed cell feeds it — a hint that named
    /// only the reachable formulas would silently stop evaluating these. `=$Z$1` reads a cell the
    /// sort did not touch, so its value is right either way; only the recalculation count says
    /// whether it was evaluated at all.
    #[test]
    fn a_sort_still_evaluates_a_moved_formula_that_no_changed_cell_feeds() {
        let mut s = Session::new();
        s.new_workbook();
        s.execute("cell.set", json!({"cell": "Z1", "input": "7"})).unwrap();
        s.execute(
            "range.setValues",
            json!({"range": "A1", "values": [
                [1, "=$Z$1", null],
                [2, "=$Z$1", null],
                [3, "=$Z$1", null],
            ]}),
        )
        .unwrap();
        s.execute("data.sortDescending", json!({"range": "A1:C3", "column": "A"})).unwrap();
        let d = s.doc().unwrap();
        assert_eq!(d.wb.sheet(0).unwrap().value(CellRef::parse("A1").unwrap()), Value::Number(3.0));
        for row in 1..=3u32 {
            assert_eq!(d.wb.sheet(0).unwrap().value(CellRef::new(row - 1, 1)), Value::Number(7.0), "B{row} is right from the move alone");
        }
        assert_eq!(d.calc.last_recalc_cells, 3, "the three formulas the sort moved were evaluated");
    }

    /// The same for a block of values: the hint names no formula at all, and the formulas outside
    /// the block that read what it moved are still found through the values' dependents.
    #[test]
    fn a_sort_of_a_values_block_recalculates_the_formulas_that_read_it() {
        let mut s = Session::new();
        s.new_workbook();
        s.execute("range.setValues", json!({"range": "A1", "values": [[1, 10], [2, 20], [3, 30]]})).unwrap();
        s.execute("cell.set", json!({"cell": "D1", "input": "=A3+100"})).unwrap();
        s.execute("cell.set", json!({"cell": "D2", "input": "=B3*2"})).unwrap();
        s.execute("data.sortDescending", json!({"range": "A1:B3", "column": "A"})).unwrap();
        let d = s.doc().unwrap();
        let sh = d.wb.sheet(0).unwrap();
        let at = |a: &str| CellRef::parse(a).unwrap();
        assert_eq!(sh.value(at("A3")), Value::Number(1.0), "the block is sorted descending");
        assert_eq!(sh.value(at("D1")), Value::Number(101.0), "a formula reading a moved value recalculated");
        assert_eq!(sh.value(at("D2")), Value::Number(20.0), "a formula reading a moved value recalculated");
    }

    #[test]
    fn column_sort_still_uses_column_lanes() {
        let mut s = Session::new();
        s.new_workbook();
        s.execute("range.setValues", json!({"range": "A1:C2", "values": [[2, 3, 1], ["two", null, "one"]]})).unwrap();
        s.execute("data.sort", json!({"range": "A1:C2", "header": false, "orientation": "columns", "keys": [{"row": 1}]})).unwrap();
        let sh = s.doc().unwrap().wb.sheet(0).unwrap();
        assert_eq!(sh.value(CellRef::new(1, 0)), Value::from("one"));
        assert_eq!(sh.value(CellRef::new(1, 1)), Value::from("two"));
        assert!(sh.cell(CellRef::new(1, 2)).is_none());
    }

    #[test]
    fn filter_blanks_include_empty_text_and_formula_results() {
        let mut s = Session::new();
        s.new_workbook();
        s.execute("range.setValues", json!({"range": "A1", "values": [["id", "f"], ["e", null], ["ef", "=\"\""], ["sp", " "], ["z", 0]]})).unwrap();
        s.execute("data.filter", json!({"range": "A1:B5"})).unwrap();
        let r = s.execute("data.filterBy", json!({"column": "B", "values": [], "blanks": true})).unwrap();
        assert_eq!(r["hiddenRows"], json!(2));
        let (vals, _more) = filter_values(&s.doc().unwrap().wb, 0, 1);
        // The `=""` result joins (Blanks) instead of showing as its own empty entry.
        assert!(!vals.iter().any(|(t, _, _)| t.is_empty()), "{vals:?}");
        let blanks: Vec<_> = vals.into_iter().filter(|(t, _, _)| t == "(Blanks)").collect();
        assert_eq!(blanks, vec![("(Blanks)".to_string(), true, 2)], "two rows are blank: the empty cell and the =\"\" one");
    }

    #[test]
    fn subtotal_is_one_undo_step_however_many_groups() {
        let mut s = Session::new();
        s.new_workbook();
        let values = json!([["Group", "Value"], ["East", 1], ["East", 2], ["West", 3], ["West", 4], ["North", 5], ["North", 6]]);
        s.execute("range.setValues", json!({"range": "A1", "values": values})).unwrap();
        let before = s.doc().unwrap().wb.clone();
        let undo_len = s.doc().unwrap().undo.len();
        // Three groups mean twelve inner commands (rows, labels, formulas, bold, group); the user
        // pressed Subtotal once, so one Ctrl+Z must take it all back.
        s.execute("data.subtotal", json!({"range": "A1:B7", "groupBy": "A", "function": "sum", "columns": ["B"]})).unwrap();
        assert_eq!(s.doc().unwrap().undo.len(), undo_len + 1);
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(*s.doc().unwrap().wb, *before);
    }

    #[test]
    fn subtotal_honours_header_false() {
        // #131: with header:false the first data row was treated as a header and left out of its
        // group's subtotal and the grand total.
        let mut s = Session::new();
        s.new_workbook();
        s.execute("range.setValues", json!({"range": "A1", "values": [["East", 10], ["East", 20], ["West", 30], ["West", 40]]})).unwrap();
        s.execute("data.subtotal", json!({"range": "A1:B4", "groupBy": "A", "function": "sum", "columns": ["B"], "header": false})).unwrap();
        let get = |s: &mut Session, a: &str| s.execute("cell.get", json!({"cell": a})).unwrap();
        assert_eq!(get(&mut s, "A1")["value"], json!("East"));
        assert_eq!(get(&mut s, "A3")["text"], json!("East Total"));
        assert_eq!(get(&mut s, "B3")["value"], json!(30.0), "East's subtotal counts both East rows");
        assert_eq!(get(&mut s, "A7")["text"], json!("Grand Total"));
        assert_eq!(get(&mut s, "B7")["value"], json!(100.0), "the grand total counts every data row");
    }

    /// The batch of rows `data.subtotal` opens moves the formulas below it by one step map, and a
    /// formula that does not move still has its references rewritten: this is `adjust_inserts`
    /// over the whole batch (three rows in, at two different depths), not an answer per group.
    #[test]
    fn subtotal_rewrites_the_formulas_below_the_block_once() {
        let mut s = Session::new();
        s.new_workbook();
        s.execute("range.setValues", json!({"range": "A1", "values": [["G", "V"], ["East", 1], ["East", 2], ["West", 3], ["West", 4]]})).unwrap();
        s.execute("cell.set", json!({"cell": "B6", "input": "7"})).unwrap();
        // D1 reads a row above both inserts, the row the first one opens at, and the row past them.
        s.execute("cell.set", json!({"cell": "D1", "input": "=B2+B4+B6"})).unwrap();
        s.execute("data.subtotal", json!({"range": "A1:B5", "groupBy": "A", "columns": ["B"]})).unwrap();
        let get = |s: &mut Session, a: &str| s.execute("cell.get", json!({"cell": a})).unwrap();
        assert_eq!(get(&mut s, "A4")["text"], json!("East Total"));
        assert_eq!(get(&mut s, "A7")["text"], json!("West Total"));
        assert_eq!(get(&mut s, "A8")["text"], json!("Grand Total"));
        assert_eq!(get(&mut s, "D1")["formula"], json!("=B2+B5+B9"), "row 1 stays, row 3 moves one, row 5 moves three");
        assert_eq!(get(&mut s, "D1")["value"], json!(11.0), "1 + 3 + 7");
    }

    /// The total row is bold across the range and the group's own rows go one outline level in,
    /// exactly what the twelve inner commands did before: Home › Bold, Data › Group.
    #[test]
    fn subtotal_bolds_the_total_rows_and_groups_the_rows_they_total() {
        let mut s = Session::new();
        s.new_workbook();
        let values = json!([["Group", "Value"], ["East", 1], ["East", 2], ["West", 3], ["West", 4]]);
        s.execute("range.setValues", json!({"range": "A1", "values": values})).unwrap();
        s.execute("data.subtotal", json!({"range": "A1:B5", "groupBy": "A", "columns": ["B"]})).unwrap();
        let d = s.doc().unwrap();
        let sh = d.wb.sheet(0).unwrap();
        let bold = |row: u32| d.wb.styles.get(sh.style_id(CellRef::new(row, 1))).font.bold;
        assert!(bold(3) && bold(6), "both total rows are bold");
        assert!(!bold(0) && !bold(7), "the header and the grand total keep their style");
        let level = |row: u32| sh.rows.get(&row).map(|i| i.outline).unwrap_or(0);
        assert_eq!((level(1), level(2)), (1, 1), "East's rows are one level in");
        assert_eq!((level(3), level(4), level(5)), (0, 1, 1), "the total row stays out, West's rows go in");
        assert_eq!((level(6), level(7)), (0, 0), "the grand total is not grouped");
    }

    /// Subtotal totals *adjacent* equal values, so a column of distinct ones is a group a row —
    /// the case that never finished while every group cost a row insert of every row below it.
    #[test]
    fn subtotal_bounds_the_one_row_a_group_case() {
        let mut s = Session::new();
        s.new_workbook();
        let values: Vec<Json> = (0..2_000).map(|i| json!([i, i])).collect();
        s.execute("range.setValues", json!({"range": "A1", "values": values})).unwrap();
        let out = s.execute("data.subtotal", json!({"range": "A1:B2000", "groupBy": "A", "columns": ["B"], "header": false})).unwrap();
        assert_eq!(out["groups"], json!(2_000));
        let get = |s: &mut Session, a: &str| s.execute("cell.get", json!({"cell": a})).unwrap();
        assert_eq!(get(&mut s, "A2")["text"], json!("0 Total"));
        assert_eq!(get(&mut s, "B2")["value"], json!(0.0));
        assert_eq!(get(&mut s, "A4")["text"], json!("1 Total"), "a total row opens after each data row");
        assert_eq!(get(&mut s, "A4001")["text"], json!("Grand Total"), "the last of 2,000 total rows plus the grand total");
    }

    /// A filter hides rows as a bitmap, not as a line info each. Five thousand hidden rows used
    /// to leave five thousand map entries behind — a million of them made every frame seven times
    /// slower (200 ms against 27) and stayed after the filter was cleared.
    #[test]
    fn a_filter_hides_rows_without_a_line_info_each() {
        let mut s = Session::new();
        s.new_workbook();
        let values: Vec<Json> = (0..5_000).map(|i| json!([i % 50])).collect();
        s.execute("range.setValues", json!({"range": "A1", "values": values})).unwrap();
        s.execute("data.filter", json!({"range": "A1:A5000"})).unwrap();
        let r = s.execute("data.filterBy", json!({"column": "A", "values": ["7"]})).unwrap();
        let visible = (1..5_000).filter(|i| i % 50 == 7).count() as u64;
        assert_eq!(r["hiddenRows"], 4_999 - visible);
        let sh = s.doc().unwrap().wb.sheet(0).unwrap();
        assert_eq!(sh.filter_hidden.count() as u64, r["hiddenRows"].as_u64().unwrap());
        assert!(sh.rows.is_empty(), "no line info per hidden row");
        assert!(sh.is_row_hidden(1));
        assert!(!sh.is_row_hidden(7), "row 7 is the value the filter keeps");
        assert!(sh.is_row_filtered(1));
        // row_top counts the visible rows only, without walking the hidden ones.
        let hidden_below = (1..9).filter(|r| sh.is_row_hidden(*r)).count() as f64;
        let want = (9.0 - hidden_below) * sh.default_row_height as f64;
        assert!((sh.row_top(9) - want).abs() < 0.01, "row_top(9) = {}", sh.row_top(9));
        // Clearing gives the rows back and leaves nothing behind.
        s.execute("data.clearFilter", json!({})).unwrap();
        let sh = s.doc().unwrap().wb.sheet(0).unwrap();
        assert!(sh.filter_hidden.is_empty());
        assert!(sh.rows.is_empty());
        assert!((sh.row_top(9) - 9.0 * sh.default_row_height as f64).abs() < 0.01);
    }

    #[test]
    fn a_filter_keeps_the_line_info_it_hides() {
        // A row with its own height that the filter hides gives the height back when revealed.
        let mut s = Session::new();
        s.new_workbook();
        s.execute("range.setValues", json!({"range": "A1", "values": [["N"], [1], [2]]})).unwrap();
        s.execute("data.filter", json!({"range": "A1:A3"})).unwrap();
        s.execute("home.rowHeight", json!({"rows": "3:3", "height": 44})).unwrap();
        s.execute("data.filterBy", json!({"column": "A", "values": ["1"]})).unwrap();
        {
            let sh = s.doc().unwrap().wb.sheet(0).unwrap();
            assert!(sh.is_row_hidden(2));
            assert_eq!(sh.row_height(2), 0.0);
            assert_eq!(sh.filter_hidden.count(), 1);
        }
        s.execute("data.clearFilter", json!({})).unwrap();
        let sh = s.doc().unwrap().wb.sheet(0).unwrap();
        assert!(!sh.is_row_hidden(2));
        assert_eq!(sh.row_height(2), 44.0, "the height came back with the row");
    }
    /// Saves and reloads, then asserts the two agree on the hidden rows and the line map: the
    /// fuzz invariant that catches a filtered row written where the model does not have one.
    fn round_trips(s: &Session) {
        let wb = s.doc().unwrap().wb.clone();
        let bytes = crate::io::save_bytes(&wb, "filter.xlsx").unwrap();
        let (back, _) = crate::io::open_bytes("filter.xlsx", &bytes).unwrap();
        for (x, y) in wb.sheets.iter().zip(&back.sheets) {
            let hidden = |sh: &cella_model::Sheet| sh.filter_hidden.rows().collect::<Vec<u32>>();
            assert_eq!(hidden(x), hidden(y), "{}: filter-hidden rows differ after reload", x.name);
            let lines = |sh: &cella_model::Sheet| sh.rows.iter().map(|(r, i)| (r, *i)).collect::<Vec<_>>();
            assert_eq!(lines(x), lines(y), "{}: rows differ after reload", x.name);
        }
    }

    /// The filter's hidden rows are a bitmap over logical rows, not entries of the line map, so a
    /// row insert or delete has to move them with the data. Left behind, the rows below an insert
    /// stay hidden one row early and the file saves them at indices the model disagrees with.
    #[test]
    fn a_row_delete_moves_the_filters_hidden_rows() {
        let mut s = Session::new();
        s.new_workbook();
        let values: Vec<Json> = (0..9).map(|i| json!([i])).collect();
        s.execute("range.setValues", json!({"range": "A1", "values": values})).unwrap();
        s.execute("data.filter", json!({"range": "A1:A9"})).unwrap();
        s.execute("data.filterBy", json!({"column": "A", "values": ["7"]})).unwrap();
        let hidden = |s: &Session| s.doc().unwrap().wb.sheet(0).unwrap().filter_hidden.rows().collect::<Vec<u32>>();
        assert_eq!(hidden(&s), vec![1, 2, 3, 4, 5, 6, 8], "row 7 is the value the filter keeps");
        // Delete row 3 (index 2), above every hidden row but the first two.
        s.execute("home.deleteRows", json!({"rows": "3:3"})).unwrap();
        assert_eq!(hidden(&s), vec![1, 2, 3, 4, 5, 7], "every hidden row above the delete moved up one");
        round_trips(&s);
    }

    /// AutoFit leaves a row the filter is hiding alone: an entry for it would put the row in the
    /// line map and the bitmap at once, and the save then writes `hidden` with a height that the
    /// reader cannot turn back into a filtered row.
    #[test]
    fn autofit_leaves_a_filtered_row_alone() {
        let mut s = Session::new();
        s.new_workbook();
        s.execute("range.setValues", json!({"range": "A1", "values": [["N"], [1], [2], [3]]})).unwrap();
        s.execute("data.filter", json!({"range": "A1:A4"})).unwrap();
        s.execute("data.filterBy", json!({"column": "A", "values": ["1"]})).unwrap();
        // A font big enough to autofit row 3 taller, if autofit looked at a row nobody can see.
        s.execute("home.fontSize", json!({"range": "A3", "size": 28})).unwrap();
        {
            let sh = s.doc().unwrap().wb.sheet(0).unwrap();
            assert!(sh.is_row_filtered(2));
            assert!(sh.rows.get(&2).is_none(), "a filtered row keeps no line info of its own");
        }
        round_trips(&s);
    }

    /// A filter stops at a table's totals row: the sheet AutoFilter a table's filter installs spans
    /// the whole table, and deleting rows can land a filtered row on the totals row. Keeping it
    /// writes a row as filtered that no filter covers.
    #[test]
    fn a_filter_never_covers_a_tables_totals_row() {
        let mut s = Session::new();
        s.new_workbook();
        let values: Vec<Json> = (0..12).map(|i| json!([[i, i + 1]])).collect();
        s.execute("range.setValues", json!({"range": "A1", "values": values})).unwrap();
        s.execute("insert.table", json!({"range": "A1:B10", "header": true})).unwrap();
        s.execute("table.totalRow", json!({"table": "Table1", "on": true})).unwrap();
        s.execute("data.filterBy", json!({"column": "A", "values": ["1"]})).unwrap();
        s.execute("home.deleteRows", json!({"rows": "8:9"})).unwrap();
        if let Some(sh) = s.doc().unwrap().wb.sheet(0) {
            let totals = sh.tables.first().map(|t| t.range.end.row).unwrap_or(u32::MAX);
            assert!(!sh.filter_hidden.contains(totals), "the totals row is never filter-hidden");
        }
        round_trips(&s);
    }

    /// An id column has a value per row. The dropdown lists the first 1,000 (as Excel does) and
    /// says there are more, instead of formatting a million values on every frame the menu opens.
    #[test]
    fn a_filter_list_of_distinct_ids_stops_at_the_cap() {
        let mut s = Session::new();
        s.new_workbook();
        let n = FILTER_VALUES_MAX as u32 + 5;
        let values: Vec<Json> = (0..n).map(|i| json!([i])).collect();
        s.execute("range.setValues", json!({"range": "A1", "values": values})).unwrap();
        s.execute("data.filter", json!({"range": format!("A1:A{n}")})).unwrap();
        let (list, more) = filter_values(&s.doc().unwrap().wb, 0, 0);
        assert!(more, "{} distinct ids must report more than the cap", n);
        assert_eq!(list.len(), FILTER_VALUES_MAX);
        assert_eq!(list[0].0, "1", "row 1 is the header");
        // A column under the cap lists every value and reports no more.
        let mut small = Session::new();
        small.new_workbook();
        let nine: Vec<Json> = (0..10).map(|i| json!([i])).collect();
        small.execute("range.setValues", json!({"range": "A1", "values": nine})).unwrap();
        small.execute("data.filter", json!({"range": "A1:A10"})).unwrap();
        let (list, more) = filter_values(&small.doc().unwrap().wb, 0, 0);
        assert!(!more);
        assert_eq!(list.len(), 9, "row 1 is the header");
    }

    #[test]
    fn filter_by_huge_numeric_column_is_rejected_not_overflowed() {
        let mut s = Session::new();
        s.new_workbook();
        s.execute("range.setValues", json!({"range": "B1", "values": [["Name", "Qty"], ["a", 1], ["b", 2]]})).unwrap();
        s.execute("data.filter", json!({"range": "B1:C3"})).unwrap();
        for col in [json!(2), json!(u64::from(u32::MAX)), json!(u64::MAX)] {
            let err = s.execute("data.filterBy", json!({"column": col, "values": ["a"]})).unwrap_err();
            assert!(err.to_string().contains("column outside the filter range"), "{col}: {err}");
        }
        let ok = s.execute("data.filterBy", json!({"column": 0, "values": ["a"]})).unwrap();
        assert_eq!(ok["hiddenRows"], json!(1));
    }

    #[test]
    fn filter_by_inside_a_table_installs_the_autofilter_and_keeps_the_button() {
        for sel in [json!({"cell": "A1"}), json!({"cell": "A2"}), json!({"range": "A1:A3"})] {
            let mut s = Session::new();
            s.new_workbook();
            s.execute("range.setValues", json!({"range": "A1", "values": [["H"], ["a"], ["b"]]})).unwrap();
            s.execute("insert.table", json!({"range": "A1:A3", "header": true})).unwrap();
            s.execute("selection.set", sel.clone()).unwrap();
            s.execute("data.filterBy", json!({"column": "A", "values": ["a"]})).unwrap();
            let sh = s.doc().unwrap().wb.active().unwrap();
            assert_eq!(sh.autofilter.as_ref().map(|a| a.range.a1()), Some("A1:A3".to_string()), "{sel}");
            assert!(sh.tables[0].filter_button, "{sel}");
            assert!(!sh.is_row_hidden(1), "{sel}");
            assert!(sh.is_row_hidden(2), "{sel}");
            assert_eq!(sh.value(CellRef::new(2, 0)).display(), "b", "{sel}");
        }
    }

    #[test]
    fn list_validation_without_formula1_is_an_error() {
        let mut s = Session::new();
        s.new_workbook();
        assert!(s.execute("data.validation", json!({"range": "A1:A3", "type": "list", "source": "\"a,b,c\""})).is_err());
        assert!(s.execute("data.validation", json!({"range": "A1:A3", "type": "list"})).is_err());
        assert!(s.doc().unwrap().wb.active().unwrap().validations.is_empty());
        s.execute("data.validation", json!({"range": "A1:A3", "type": "list", "formula1": "\"a,b,c\""})).unwrap();
        assert_eq!(s.execute("data.validate", json!({"cell": "A1", "input": "a"})).unwrap()["ok"], json!(true));
    }

    #[test]
    fn partial_validation_edits_keep_the_rest_of_the_old_rule() {
        let mut s = Session::new();
        s.new_workbook();
        let rule = |range: &str, lo: &str, hi: &str| json!({"range": range, "type": "whole", "operator": "between", "formula1": lo, "formula2": hi});
        let ok = |s: &mut Session, cell: &str, input: &str| {
            s.execute("data.validate", json!({"cell": cell, "input": input})).unwrap()["ok"] == json!(true)
        };
        s.execute("data.validation", rule("B1:B3", "1", "10")).unwrap();
        s.execute("data.validation", json!({"range": "B2", "clear": true})).unwrap();
        assert!(ok(&mut s, "B2", "999"));
        assert!(!ok(&mut s, "B1", "999"));
        assert!(!ok(&mut s, "B3", "999"));
        s.execute("data.validation", rule("B2:B4", "100", "200")).unwrap();
        for cell in ["B2", "B3", "B4"] {
            assert!(ok(&mut s, cell, "150"), "{cell}");
            assert!(!ok(&mut s, cell, "5"), "{cell}");
        }
        assert!(ok(&mut s, "B1", "5"));
        assert!(!ok(&mut s, "B1", "150"));
    }

    #[test]
    fn showing_detail_gives_zero_width_columns_their_width_back() {
        // #1714: templates hide grouped columns as `width="0" hidden="1"`; + must show them.
        let mut s = Session::new();
        s.new_workbook();
        let hidden = LineInfo { size: Some(0.0), hidden: true, outline: 1, ..LineInfo::default() };
        let sh = Arc::make_mut(&mut s.doc_mut().unwrap().wb).sheet_mut(0).unwrap();
        for c in 2..=4 {
            sh.cols.insert(c, hidden);
        }
        sh.cols.insert(5, LineInfo { collapsed: true, ..LineInfo::default() });
        s.execute("data.showDetail", json!({"cols": "C:E", "level": 1})).unwrap();
        let sh = s.doc().unwrap().wb.active().unwrap();
        for c in 2..=4 {
            assert_eq!(sh.col_width(c), sh.default_col_width, "column {c}");
        }
        // Hiding again hides them; the level buttons show zero-width columns too.
        s.execute("data.hideDetail", json!({"cols": "C:E", "level": 1})).unwrap();
        assert_eq!(s.doc().unwrap().wb.active().unwrap().col_width(2), 0.0);
        Arc::make_mut(&mut s.doc_mut().unwrap().wb).sheet_mut(0).unwrap().cols.insert(3, hidden);
        s.execute("data.showLevels", json!({"cols": 2})).unwrap();
        let sh = s.doc().unwrap().wb.active().unwrap();
        assert_eq!((sh.col_width(2), sh.col_width(3)), (sh.default_col_width, sh.default_col_width));
    }

    #[test]
    fn removing_an_autofilter_keeps_manually_hidden_and_collapsed_rows() {
        let mut s = Session::new();
        s.new_workbook();
        s.execute("range.setValues", json!({"range": "A1", "values": [["H"], ["a"], ["b"], ["c"]]})).unwrap();
        s.execute("range.setValues", json!({"range": "A10", "values": [["z"]]})).unwrap();
        s.execute("data.group", json!({"rows": "2:4"})).unwrap();
        s.execute("data.hideDetail", json!({"rows": "2:4"})).unwrap();
        s.execute("home.hideRows", json!({"rows": "10:10"})).unwrap();
        let hidden = |s: &Session| -> Vec<u32> {
            let sh = s.doc().unwrap().wb.active().unwrap();
            sh.rows.iter().filter(|(_, l)| l.hidden).map(|(r, _)| r).collect()
        };
        let before = hidden(&s);
        assert_eq!(before, [1, 2, 3, 9]);
        s.execute("data.filter", json!({"range": "A1:A4"})).unwrap();
        s.execute("data.filter", json!({"range": "A1:A4"})).unwrap();
        assert!(s.doc().unwrap().wb.active().unwrap().autofilter.is_none());
        assert_eq!(hidden(&s), before);
        assert_eq!(row_state(&s, 4..=4), [(false, true)]);
    }

    #[test]
    fn table_dropdown_setup_outside_the_table_keeps_manually_hidden_rows() {
        let mut s = Session::new();
        s.new_workbook();
        s.execute("range.setValues", json!({"range": "A1", "values": [["H"], ["a"], ["b"], ["c"]]})).unwrap();
        s.execute("range.setValues", json!({"range": "A10", "values": [["z"]]})).unwrap();
        s.execute("insert.table", json!({"range": "A1:A4", "header": true})).unwrap();
        s.execute("home.hideRows", json!({"rows": "3:3"})).unwrap();
        s.execute("home.hideRows", json!({"rows": "10:10"})).unwrap();
        s.execute("selection.set", json!({"range": "E1"})).unwrap();
        // The table filter dropdown installs an AutoFilter on demand by toggling `data.filter` twice.
        s.execute("data.filter", json!({"range": "A1:A4"})).unwrap();
        s.execute("data.filter", json!({"range": "A1:A4"})).unwrap();
        let sh = s.doc().unwrap().wb.active().unwrap();
        assert_eq!(sh.rows.iter().filter(|(_, l)| l.hidden).map(|(r, _)| r).collect::<Vec<_>>(), [2, 9]);
    }

    /// Rows 5:8 grouped, with 6:7 grouped again inside (0-based 4..=7 and 5..=6).
    fn nested_rows() -> Session {
        let mut s = Session::new();
        s.new_workbook();
        s.execute("data.group", json!({"rows": "5:8"})).unwrap();
        s.execute("data.group", json!({"rows": "6:7"})).unwrap();
        s
    }

    /// (hidden, collapsed) of 0-based rows.
    fn row_state(s: &Session, rows: std::ops::RangeInclusive<u32>) -> Vec<(bool, bool)> {
        let sh = s.doc().unwrap().wb.active().unwrap();
        rows.map(|r| sh.rows.get(&r).map(|l| (l.hidden, l.collapsed)).unwrap_or_default()).collect()
    }

    #[test]
    fn hide_detail_marks_the_summary_collapsed_and_show_detail_keeps_inner_groups_collapsed() {
        let mut s = nested_rows();
        s.execute("data.hideDetail", json!({"rows": "6:7", "level": 2})).unwrap();
        assert_eq!(row_state(&s, 4..=8), [(false, false), (true, false), (true, false), (false, true), (false, false)]);
        s.execute("data.hideDetail", json!({"rows": "5:8", "level": 1})).unwrap();
        assert_eq!(row_state(&s, 4..=8), [(true, false), (true, false), (true, false), (true, true), (false, true)]);
        s.execute("data.showDetail", json!({"rows": "5:8", "level": 1})).unwrap();
        assert_eq!(row_state(&s, 4..=8), [(false, false), (true, false), (true, false), (false, true), (false, false)]);
        s.execute("data.showDetail", json!({"rows": "6:7", "level": 2})).unwrap();
        assert_eq!(row_state(&s, 4..=8), [(false, false); 5]);
        // Each step is one undoable command.
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(row_state(&s, 5..=7), [(true, false), (true, false), (false, true)]);
    }

    #[test]
    fn hide_detail_on_the_summary_row_collapses_the_group_above_it() {
        let mut s = nested_rows();
        s.execute("data.hideDetail", json!({"rows": "9:9"})).unwrap();
        assert_eq!(row_state(&s, 4..=8), [(true, false), (true, false), (true, false), (true, false), (false, true)]);
    }

    #[test]
    fn show_levels_collapses_and_expands_to_a_level() {
        let mut s = nested_rows();
        s.execute("data.showLevels", json!({"rows": 1})).unwrap();
        assert_eq!(row_state(&s, 4..=8), [(true, false), (true, false), (true, false), (true, true), (false, true)]);
        s.execute("data.showLevels", json!({"rows": 2})).unwrap();
        assert_eq!(row_state(&s, 4..=8), [(false, false), (true, false), (true, false), (false, true), (false, false)]);
        s.execute("data.showLevels", json!({"rows": 3})).unwrap();
        assert_eq!(row_state(&s, 4..=8), [(false, false); 5]);
        // Columns are separate; no level at all is an error rather than a guess.
        s.execute("data.group", json!({"cols": "C:E"})).unwrap();
        s.execute("data.showLevels", json!({"cols": 1})).unwrap();
        let sh = s.doc().unwrap().wb.active().unwrap();
        assert!((2..=4).all(|c| sh.cols.get(&c).is_some_and(|l| l.hidden)));
        assert!(sh.cols.get(&5).is_some_and(|l| l.collapsed));
        assert_eq!(row_state(&s, 4..=4), [(false, false)]);
        assert!(s.execute("data.showLevels", json!({})).is_err());
    }

    #[test]
    fn group_by_columns_for_a_block_of_cells() {
        let mut s = Session::new();
        s.new_workbook();
        s.execute("selection.set", json!({"range": "B2:C5"})).unwrap();
        s.execute("data.group", json!({"by": "cols"})).unwrap();
        let sh = s.doc().unwrap().wb.active().unwrap();
        assert!((1..=2).all(|c| sh.cols.get(&c).is_some_and(|l| l.outline == 1)));
        assert!(sh.rows.values().all(|l| l.outline == 0));
    }

    #[test]
    fn group_shortcuts_are_the_windows_ones() {
        let sc = |id: &str| specs().into_iter().find(|c| c.id == id).and_then(|c| c.shortcut);
        assert_eq!(sc("data.group"), Some("Alt+Shift+Right"));
        assert_eq!(sc("data.ungroup"), Some("Alt+Shift+Left"));
    }

    #[test]
    fn column_sort_rejects_row_key_zero_without_panicking() {
        let mut s = Session::new();
        s.new_workbook();
        s.execute("cell.set", json!({"cell": "A1", "input": "2"})).unwrap();
        for row in [0u64, 1 << 32] {
            let params = json!({"range": "A1:B2", "header": false, "orientation": "columns", "keys": [{"row": row}]});
            let err = s.execute("data.sort", params).unwrap_err();
            assert!(matches!(err, EngineError::BadParams { .. }), "row {row}: {err:?}");
        }
    }

    #[test]
    fn single_row_and_column_parameters() {
        let mut s = Session::new();
        s.new_workbook();
        s.execute("range.setValues", json!({"range": "A1", "values": [[1, 2], [3, 4]]})).unwrap();
        s.execute("home.insertRows", json!({"rows": "2"})).unwrap();
        s.execute("home.insertColumns", json!({"cols": "B"})).unwrap();
        let v = |s: &mut Session, a: &str| s.execute("cell.get", json!({"cell": a})).unwrap()["value"].clone();
        assert_eq!(v(&mut s, "C3"), json!(4.0));
        s.execute("home.hideRows", json!({"rows": "1"})).unwrap();
        s.execute("data.group", json!({"cols": "C"})).unwrap();
        assert!(s.execute("home.deleteRows", json!({"rows": "0"})).is_err());
        s.execute("home.deleteRows", json!({"rows": "2"})).unwrap();
        s.execute("home.deleteColumns", json!({"cols": "B"})).unwrap();
        assert_eq!(v(&mut s, "B2"), json!(4.0));
    }

    #[test]
    fn t2c_fixed_widths_are_positions_in_any_order_without_duplicates() {
        let cases: [(Json, [&str; 4]); 5] = [
            (json!([6, 3]), ["abc", "def", "ghij", ""]),
            (json!([3, 3]), ["abc", "defghij", "", ""]),
            (json!([0]), ["abcdefghij", "", "", ""]),
            (json!([20]), ["abcdefghij", "", "", ""]),
            (json!([7, 0, 3, 7, 10]), ["abc", "defg", "hij", ""]),
        ];
        for (widths, want) in cases {
            let mut s = Session::new();
            s.new_workbook();
            s.execute("cell.set", json!({"cell": "A1", "input": "abcdefghij"})).unwrap();
            s.execute("data.textToColumns", json!({"range": "A1:A1", "fixedWidths": widths})).unwrap();
            let sh = s.doc().unwrap().wb.active().unwrap();
            let got: Vec<String> = (0..4).map(|c| sh.value(CellRef::new(0, c)).display()).collect();
            assert_eq!(got, want, "{widths}");
        }
    }

    #[test]
    fn split() {
        assert_eq!(split_delimited("a,b,,c", &[','], false, '"'), ["a", "b", "", "c"]);
        assert_eq!(split_delimited("a,b,,c", &[','], true, '"'), ["a", "b", "c"]);
        assert_eq!(split_delimited("\"x,y\",z", &[','], false, '"'), ["x,y", "z"]);
    }

    #[test]
    fn remove_duplicates_without_a_valid_column_is_refused() {
        // `columns: []` (or only unusable names) used to compare nothing and delete every row
        // but the first.
        let mut s = Session::new();
        s.new_workbook();
        s.execute("range.setValues", json!({"range": "A1", "values": [["a"], ["b"], ["c"]]})).unwrap();
        for columns in [json!([]), json!(["ZZZ"])] {
            let err = s.execute("data.removeDuplicates", json!({"range": "A1:A3", "columns": columns})).unwrap_err();
            assert!(err.to_string().contains("columns"), "{err}");
        }
        let sh = s.doc().unwrap().wb.active().unwrap();
        assert_eq!(sh.value(CellRef::new(0, 0)), Value::text("a"));
        assert_eq!(sh.value(CellRef::new(2, 0)), Value::text("c"));
    }

    #[test]
    fn check_duplicates_reports_count_and_rows_without_changing_anything_dupes7291() {
        // Checking is the safe main operation: it counts and locates duplicate rows over the
        // chosen columns, but changes no value, no format and no cell outside the range, and
        // pushes no undo step. Only the explicit removal afterwards compacts the range, and
        // that stays undoable.
        let mut s = Session::new();
        s.new_workbook();
        s.execute("range.setValues", json!({"range": "A1", "values": [["k", "v"], ["a", 1], ["b", 2], ["a", 9], ["c", 4]]})).unwrap();
        s.execute("home.bold", json!({"range": "A4:B4"})).unwrap();

        // Over both columns every row is its own key; over column A alone row 4 repeats row 2.
        let all = s.execute("data.checkDuplicates", json!({"range": "A1:B5", "header": true})).unwrap();
        assert_eq!(all["duplicates"], 0);
        assert_eq!(all["rows"], json!([]));
        let by_a = s.execute("data.checkDuplicates", json!({"range": "A1:B5", "header": true, "columns": ["A"]})).unwrap();
        assert_eq!(by_a["duplicates"], 1);
        assert_eq!(by_a["remaining"], 3);
        assert_eq!(by_a["rows"], json!(["A4"]));
        assert_eq!(by_a["truncated"], false);
        // The same refusals as removal: no column, or a column outside the range, compares
        // data the user did not select.
        for columns in [json!([]), json!(["ZZZ"])] {
            let err = s.execute("data.checkDuplicates", json!({"range": "A1:B5", "header": true, "columns": columns})).unwrap_err();
            assert!(err.to_string().contains("columns"), "{err}");
        }

        // Nothing moved: the duplicate row keeps its value and its bold format.
        let sh = s.doc().unwrap().wb.active().unwrap();
        assert_eq!(sh.value(CellRef::new(3, 0)), Value::text("a"));
        assert_eq!(sh.value(CellRef::new(3, 1)), Value::Number(9.0));
        assert!(s.doc().unwrap().wb.styles.get(sh.style_id(CellRef::new(3, 0))).font.bold);
        // And checking recorded no undo step: one undo still takes back the bold, not a check.
        s.execute("edit.undo", json!({})).unwrap();
        let sh = s.doc().unwrap().wb.active().unwrap();
        assert!(!s.doc().unwrap().wb.styles.get(sh.style_id(CellRef::new(3, 0))).font.bold);
        assert_eq!(sh.value(CellRef::new(3, 0)), Value::text("a"));

        // The explicit removal the dialog confirms separately still compacts and undoes.
        let removed = s.execute("data.removeDuplicates", json!({"range": "A1:B5", "header": true, "columns": ["A"]})).unwrap();
        assert_eq!(removed["removed"], 1);
        let sh = s.doc().unwrap().wb.active().unwrap();
        assert_eq!(sh.value(CellRef::new(3, 0)), Value::text("c"));
        assert!(sh.value(CellRef::new(4, 0)).is_empty());
        s.execute("edit.undo", json!({})).unwrap();
        let sh = s.doc().unwrap().wb.active().unwrap();
        assert_eq!(sh.value(CellRef::new(3, 0)), Value::text("a"));
        assert_eq!(sh.value(CellRef::new(4, 0)), Value::text("c"));
    }

    #[test]
    fn a_list_typed_without_quotes_is_saved_as_a_quoted_list() {
        // In a file an inline list is a string literal (`"a,b"`); unquoted it reads as a formula.
        // References, names and formulas stay unquoted, and every rule survives a save and reopen.
        let mut s = Session::new();
        s.new_workbook();
        s.execute("range.setValues", json!({"range": "K1:K3", "values": [["Red"], ["Green"], ["Blue"]]})).unwrap();
        s.execute("formulas.defineName", json!({"name": "Colors", "refersTo": "=Sheet1!$K$1:$K$3"})).unwrap();
        let rules = [
            ("A1", "Open,In progress,Closed", r#""Open,In progress,Closed""#),
            ("B1", r#""Open,In progress,Closed""#, r#""Open,In progress,Closed""#),
            ("C1", " 1,2,3 ", r#""1,2,3""#),
            ("D1", r#"Say "hi",Bye"#, r#""Say ""hi"",Bye""#),
            ("E1", "=$K$1:$K$3", "$K$1:$K$3"),
            ("F1", "$K$1:$K$3", "$K$1:$K$3"),
            ("G1", "=Colors", "Colors"),
            ("H1", "Sheet1!$K$1:$K$3", "Sheet1!$K$1:$K$3"),
            ("I1", "=OFFSET($K$1,0,0,3,1)", "OFFSET($K$1,0,0,3,1)"),
        ];
        for (cell, source, _) in rules {
            s.execute("data.validation", json!({"range": cell, "type": "list", "formula1": source})).unwrap();
        }
        let accepted = [
            ("A1", "In progress"),
            ("B1", "Closed"),
            ("C1", "2"),
            ("D1", r#"Say "hi""#),
            ("E1", "Green"),
            ("F1", "Blue"),
            ("G1", "Red"),
            ("H1", "Green"),
        ];
        let check = |wb: &Workbook| {
            for (cell, input) in accepted {
                let at = CellRef::parse(cell).unwrap();
                assert!(check_validation(wb, 0, at, input).is_none(), "{cell} refuses {input}");
                assert!(check_validation(wb, 0, at, "Pending").is_some(), "{cell} accepts Pending");
            }
        };
        let wb = s.doc().unwrap().wb.clone();
        check(&wb);

        let sheet_xml = |wb: &Workbook| {
            let bytes = cella_xlsx::write_xlsx(wb).unwrap();
            let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
            let mut xml = String::new();
            std::io::Read::read_to_string(&mut zip.by_name("xl/worksheets/sheet1.xml").unwrap(), &mut xml).unwrap();
            xml
        };
        let xml = sheet_xml(&wb);
        for (cell, _, saved) in rules {
            assert!(xml.contains(&format!(r#"sqref="{cell}"><formula1>{saved}</formula1>"#)), "{cell}: {saved} missing from {xml}");
        }
        let (reopened, _) = cella_xlsx::read_xlsx(&cella_xlsx::write_xlsx(&wb).unwrap()).unwrap();
        check(&reopened);
        assert_eq!(sheet_xml(&reopened), xml, "a second save writes the same rules");
    }

    #[test]
    fn a_rule_with_an_unknown_type_operator_or_error_style_is_refused() {
        // A typo used to give a rule that validates nothing (`type="none"`) or the wrong check,
        // with no error.
        let mut s = Session::new();
        s.new_workbook();
        for params in [
            json!({"range": "A1", "type": "lst", "formula1": "\"a,b\""}),
            json!({"range": "A1", "type": "whole", "operator": "greaterthan", "formula1": "1"}),
            json!({"range": "A1", "type": "whole", "operator": ">", "formula1": "1"}),
            json!({"range": "A1", "type": "list", "formula1": "\"a,b\"", "errorStyle": "warn"}),
        ] {
            let e = s.execute("data.validation", params.clone()).unwrap_err().to_string();
            assert!(e.contains("unknown"), "{params}: {e}");
        }
        assert!(s.doc().unwrap().wb.active().unwrap().validations.is_empty());
        for params in [
            json!({"range": "A1", "type": "any"}),
            json!({"range": "A2", "type": "whole", "operator": "greaterThan", "formula1": "1"}),
            json!({"range": "A3", "type": "list", "formula1": "\"a,b\"", "errorStyle": "warning"}),
        ] {
            s.execute("data.validation", params).unwrap();
        }
        let sh = s.doc().unwrap().wb.active().unwrap().clone();
        assert_eq!(sh.validations.len(), 3);
        assert!(check_validation(&s.doc().unwrap().wb, 0, CellRef::parse("A2").unwrap(), "0").is_some());
    }
}

#[cfg(test)]
mod colour_filter_tests {
    use super::*;

    fn s_with_colours() -> Session {
        let mut s = Session::new();
        s.new_workbook();
        s.execute("range.setValues", json!({"range": "A1:B5", "values": [["name", "n"], ["red", 1], ["green", 2], ["red", 3], ["blue", 4]]}))
            .unwrap();
        s.execute("data.filter", json!({"range": "A1:B5"})).unwrap();
        s.execute("home.fillColor", json!({"range": "A2:A3", "color": "#FF0000"})).unwrap();
        s.execute("home.fillColor", json!({"range": "A4", "color": "#00FF00"})).unwrap();
        s.execute("home.fillColor", json!({"range": "A5", "color": "#FF0000"})).unwrap();
        s
    }

    #[test]
    fn the_colour_list_counts_each_fill_in_first_appearance_order() {
        let s = s_with_colours();
        let wb = s.doc().unwrap().wb.clone();
        let list = filter_fill_colours(&wb, 0, 0);
        let red = cella_model::style::Color::rgb(0xFF, 0, 0);
        let green = cella_model::style::Color::rgb(0, 0xFF, 0);
        // The header is not part of the body, so its "no fill" is not a swatch.
        assert_eq!(list, vec![(red, 3), (green, 1)]);
    }

    /// `CellRef` rows are 0-based: row 0 is the header, the body is rows 1..=4. The fills were put
    /// on Excel rows 2–5, so in 0-based terms the green fill sits on row 3 and the rest are red.
    #[test]
    fn sorting_by_colour_stacks_the_colours_in_the_order_given() {
        let mut s = s_with_colours();
        s.execute("data.sortByColor", json!({"column": "A", "by": "cellColor", "order": ["#00FF00", "#FF0000"]})).unwrap();
        let sh = s.doc().unwrap().wb.sheet(0).unwrap();
        let text = |r: u32| sh.value(CellRef::new(r, 0)).as_text().map(str::to_string).unwrap_or_default();
        // The green-filled row ("red", row 3) goes first, then the red ones in their own order.
        assert_eq!((text(1), text(2), text(3), text(4)), ("red".into(), "red".into(), "green".into(), "blue".into()));
        assert_eq!(sh.value(CellRef::new(0, 0)), Value::from("name"), "the header row stays put");
    }

    #[test]
    fn a_fill_colour_filter_hides_the_rows_of_other_colours() {
        let mut s = s_with_colours();
        let r = s.execute("data.filterBy", json!({"column": "A", "fillColor": "#FF0000"})).unwrap();
        assert_eq!(r["hiddenRows"], json!(1), "only the green-filled body row hides");
        s.execute("data.filterBy", json!({"column": "A", "clear": true})).unwrap();
        assert_eq!(s.doc().unwrap().wb.sheet(0).unwrap().filter_hidden.count(), 0);
    }
}
