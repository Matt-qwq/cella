//! Read-only “applies to the current selection” facts for the five E1 command families.
//!
//! The command registry already says whether a command exists and whether it is enabled in the
//! current document. It has no selection guard and no cheap way to add one: `CommandSpec::enabled`
//! takes only `&Session`, and `Session::commands()` evaluates every entry on every lookup frame.
//! This module therefore keeps a deliberately small, conservative predicate over the active
//! worksheet and the one current rectangular selection. Anything it cannot prove cheaply is false.
//!
//! Evaluation is pure: it never runs a command, edits cells, touches the selection, journals or
//! creates UI. `cached` stores one result per document revision/sheet/selection in egui's temporary
//! UI memory, keyed like the status-bar summary, so the UI may ask on every frame without doing the
//! cell walk again. The cache is released by `forget` when the command search closes, so it never
//! outlives the surface that asked. The caller decides when to ask; this module never starts work by
//! itself.

pub mod pivot_confirm;
pub mod quick;

use std::sync::Arc;

use cella_engine::core::{CellRef, MAX_COLS, MAX_ROWS, RangeRef, Value};
use cella_engine::model::Sheet;
use cella_engine::{DocState, Session, find_command};

/// The selection budget for one synchronous evaluation. Larger selections are not marked.
pub const BUDGET_CELLS: u64 = 50_000;
const PIVOT_TABLE_MAX_CELLS: u64 = 10_000_000;
const TABLE_MAX_CELLS: u64 = 50_000_000;

/// How many stored cells the legacy-array range scan may inspect before it gives up. The store has
/// no range index for legacy arrays, so an unfinished walk is treated as intersecting (fail closed):
/// a large store can lose the marker, but it can never be marked as applicable while an array range
/// touches the selection. This is the documented limit of the bounded scan.
const ARRAY_RANGE_SCAN_BUDGET: usize = BUDGET_CELLS as usize;

/// The only command IDs this round may mark. The order is also the order tests check.
pub const WHITELIST: [&str; 5] = ["formulas.autoSum", "insert.table", "home.formatAsTable", "insert.pivotTable", "home.conditionalFormat"];

/// Whether `id` is one of the five E1 commands. A marker must also require the row to be enabled
/// and to have a real search action; this predicate alone is not enough to draw one.
pub fn is_whitelisted(id: &str) -> bool {
    WHITELIST.contains(&id)
}

/// The predicates for one selection. All fields default to false: unknown is not applicable.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FitResult {
    auto_sum: bool,
    table: bool,
    format_as_table: bool,
    pivot_table: bool,
    conditional_format: bool,
}

impl FitResult {
    pub fn is_applicable(&self, id: &str) -> bool {
        match id {
            "formulas.autoSum" => self.auto_sum,
            "insert.table" => self.table,
            "home.formatAsTable" => self.format_as_table,
            "insert.pivotTable" => self.pivot_table,
            "home.conditionalFormat" => self.conditional_format,
            _ => false,
        }
    }
}

#[derive(Clone)]
struct FitKey {
    doc_uid: u64,
    revision: u64,
    active_sheet: usize,
    /// The active sheet's `Arc`, compared by identity. A strong reference is deliberate: a `Weak`
    /// would let `Arc::make_mut` mutate the sheet in place—so a recalculation can change it without
    /// changing the address or, for a non-undoable command, the revision—and let a replaced sheet
    /// reuse the old address. Keeping the old allocation alive makes identity a change detector;
    /// `forget` releases it as soon as the command search closes.
    sheet: Arc<Sheet>,
    /// The whole selection: active cell, anchor and every range. Nothing is merged or clipped.
    selection: cella_engine::Selection,
}

impl PartialEq for FitKey {
    fn eq(&self, other: &Self) -> bool {
        self.doc_uid == other.doc_uid
            && self.revision == other.revision
            && self.active_sheet == other.active_sheet
            && Arc::ptr_eq(&self.sheet, &other.sheet)
            && self.selection == other.selection
    }
}

impl Eq for FitKey {}

impl FitKey {
    fn new(document: &DocState) -> Option<Self> {
        let sheet = document.wb.sheets.get(document.wb.active_sheet)?;
        Some(Self {
            doc_uid: document.uid,
            revision: document.revision,
            active_sheet: document.wb.active_sheet,
            sheet: Arc::clone(sheet),
            selection: document.selection.clone(),
        })
    }
}

#[derive(Clone)]
struct CacheEntry {
    key: FitKey,
    result: Arc<FitResult>,
}

fn cache_id() -> egui::Id {
    egui::Id::unique("cella.command_fit.selection_result")
}

/// Evaluates the selection against the whitelist from scratch. It is pure and never writes.
pub fn evaluate(session: &Session) -> FitResult {
    match session.active() {
        Some(document) => evaluate_document(document),
        None => FitResult::default(),
    }
}

/// Returns the cached result for the active document, active sheet and complete selection.
///
/// The caller decides when to ask (for example, only for a non-empty query that contains a
/// whitelisted row). A cache miss does the bounded read once; repeated frames, other queries and
/// repaints with the same selection reuse the same `Arc`. With no active document or active sheet the
/// previous entry is removed rather than kept alive; a changed key replaces it before evaluation.
/// Call [`forget`] when the search surface closes; the entry holds the sheet until then.
pub fn cached(session: &Session, ctx: &egui::Context) -> Arc<FitResult> {
    let Some(document) = session.active() else {
        clear_fit(ctx);
        return Arc::new(FitResult::default());
    };
    let Some(key) = FitKey::new(document) else {
        clear_fit(ctx);
        return Arc::new(FitResult::default());
    };
    if let Some(hit) = ctx.data(|data| data.get_temp::<CacheEntry>(cache_id()))
        && hit.key == key
    {
        return hit.result;
    }
    // A miss is either the first evaluation or a document/sheet/selection change. Drop the old
    // entry before evaluating the new key so a switched-away document's sheet Arc is released
    // instead of being held alongside the new one while the bounded walk runs.
    clear_fit(ctx);
    let result = Arc::new(evaluate_document(document));
    ctx.data_mut(|data| {
        data.insert_temp(cache_id(), CacheEntry { key, result: result.clone() });
    });
    result
}

/// Releases the E1 selection result and the E2 quick-analysis plan, and with them the active
/// sheet they key on. Call this when the command-search surface closes (or another surface abandons
/// it) so neither allocation is kept alive after its document closes. Removing the entries by id is
/// O(1), so the caller may call it whenever no command search is open.
///
/// This is the closing cleanup only. A miss inside [`cached`] drops its own E1 entry through
/// `clear_fit`, never through here, so it cannot discard the quick plan's generation.
pub fn forget(ctx: &egui::Context) {
    clear_fit(ctx);
    quick::clear(ctx);
}

fn clear_fit(ctx: &egui::Context) {
    ctx.data_mut(|data| data.remove::<CacheEntry>(cache_id()));
}

/// Whether a range is ordered and inside the worksheet. `RangeRef::new` normalizes, but the
/// public fields can still be built reversed or out of bounds (for example by deserialization),
/// and `count()` then subtracts without checking. This refuses such shapes before any
/// count/height arithmetic; a malformed range is never normalized into a legal one.
fn range_well_formed(range: RangeRef) -> bool {
    range.start.row <= range.end.row && range.start.col <= range.end.col && range.end.row < MAX_ROWS && range.end.col < MAX_COLS
}

fn evaluate_document(document: &DocState) -> FitResult {
    let wb = &document.wb;
    let Some(sheet) = wb.active() else { return FitResult::default() };
    let [range] = document.selection.ranges.as_slice() else { return FitResult::default() };
    let range = *range;

    if !range_well_formed(range) {
        return FitResult::default();
    }

    // The pure shape gate comes first. In particular, never look at a single cell's current
    // region, never merge multiple areas, and never read beyond the stated budget.
    if range.is_full_rows() || range.is_full_cols() {
        return FitResult::default();
    }
    if range.is_single() {
        // The one single-cell exception: a cell inside an existing table is exactly where
        // Format as Table restyles that table (the cursor-in-table case), so that command
        // alone applies. The current region is never expanded; every other family still
        // refuses a single cell, and the structural gates stay fail-closed.
        let format_as_table = find_command("home.formatAsTable").is_some()
            && !sheet.is_chart_sheet()
            && !wb.protected_structure
            && !sheet.is_protected()
            && !selection_has_hidden(sheet, range)
            && !selection_has_merge(sheet, range)
            && !selection_has_array_or_spill(sheet, range)
            && sheet.table_at(document.selection.active).is_some();
        return FitResult { format_as_table, ..FitResult::default() };
    }
    let cells = range.count();
    if cells == 0 || cells > BUDGET_CELLS {
        return FitResult::default();
    }
    if sheet.is_chart_sheet() || wb.protected_structure || sheet.is_protected() {
        return FitResult::default();
    }
    if selection_has_hidden(sheet, range) || selection_has_merge(sheet, range) || selection_has_array_or_spill(sheet, range) {
        return FitResult::default();
    }

    let facts = scan(sheet, range);
    let table_blocked = table_structure_conflict(sheet, range);
    // The two table commands part ways over an existing table. `insert.table` creates:
    // any intersection stays blocked. `home.formatAsTable` is also the restyle action: a
    // selection wholly inside one existing table (a sub-rectangle, or the whole table)
    // only restyles that table, so neither the overlap nor the header-shift room check
    // applies to it. A selection crossing a table edge, or touching several tables, is a
    // genuine overlap for both and keeps the block.
    let restyles_table = sheet.tables.iter().any(|table| contains(table.range, range));

    let auto_sum = find_command("formulas.autoSum").is_some() && facts.numeric && auto_sum_has_room(sheet, range);
    let table =
        find_command("insert.table").is_some() && facts.nonempty && cells <= TABLE_MAX_CELLS && !table_blocked && insert_table_has_room(sheet, range);
    let format_as_table = find_command("home.formatAsTable").is_some()
        && facts.nonempty
        && cells <= TABLE_MAX_CELLS
        && (restyles_table || (!table_blocked && insert_table_has_room(sheet, range)));
    let pivot_table = pivot_applicable(document, sheet);
    let conditional_format = find_command("home.conditionalFormat").is_some() && facts.nonempty;

    FitResult { auto_sum, table, format_as_table, pivot_table, conditional_format }
}

fn selection_has_hidden(sheet: &Sheet, range: RangeRef) -> bool {
    (range.start.row..=range.end.row).any(|row| sheet.is_row_hidden(row)) || (range.start.col..=range.end.col).any(|col| sheet.is_col_hidden(col))
}

fn selection_has_merge(sheet: &Sheet, range: RangeRef) -> bool {
    sheet.merges.iter().any(|merged| merged.intersects(&range))
}

fn selection_has_array_or_spill(sheet: &Sheet, range: RangeRef) -> bool {
    sheet.any_spilled_in(range) || (sheet.cells.has_array_anchors() && legacy_array_intersects(sheet, range))
}

/// Legacy array formulas live only in their top-left anchor cell; the anchor may sit outside the
/// selection while its array range still covers it. The engine's table guard walks the whole store
/// and compares each legacy array range with the target, so do the same here, bounded by
/// [`ARRAY_RANGE_SCAN_BUDGET`]. A store over the budget fails closed in O(1); within it, the scan
/// uses the non-caching walk so a search does not evict the viewport's decoded bands. Exceeding the
/// budget returns `true` (fail closed) rather than pretending no array intersects.
fn legacy_array_intersects(sheet: &Sheet, range: RangeRef) -> bool {
    if sheet.cells.len() > ARRAY_RANGE_SCAN_BUDGET {
        return true;
    }
    sheet.cells.iter_scan(RangeRef::all()).any(|(_, cell)| {
        cell.formula.as_ref().and_then(|formula| formula.array.as_deref()).is_some_and(|array| !array.is_single() && array.intersects(&range))
    })
}

/// The block AutoSum writes its totals row below the selection when the selection's last row is
/// non-empty. Mirror the engine's room check without scanning columns past the sheet's data.
fn auto_sum_has_room(sheet: &Sheet, range: RangeRef) -> bool {
    let Some(used) = sheet.cells.used_range() else { return true };
    let last_col = used.end.col.min(range.end.col);
    if last_col < range.start.col {
        return true;
    }
    let last_row_blank = (range.start.col..=last_col).all(|col| sheet.value(CellRef::new(range.end.row, col)).is_empty());
    last_row_blank || range.end.row < MAX_ROWS - 1
}

/// The engine's default for insert.table / home.formatAsTable: a header is assumed only when the
/// first selected row is text in every column and the selection is taller than one row.
fn auto_table_header(sheet: &Sheet, range: RangeRef) -> bool {
    range.height() > 1 && (range.start.col..=range.end.col).all(|col| sheet.value(CellRef::new(range.start.row, col)).is_text())
}

/// Without an assumed header the table command inserts one and shifts the selected rows down; it
/// refuses when the last worksheet row in those columns already holds data or a formula.
fn insert_table_has_room(sheet: &Sheet, range: RangeRef) -> bool {
    if auto_table_header(sheet, range) {
        return true;
    }
    let last_row = RangeRef::new(CellRef::new(MAX_ROWS - 1, range.start.col), CellRef::new(MAX_ROWS - 1, range.end.col));
    !sheet.cells.iter_range(last_row).any(|(_, cell)| cell.formula.is_some() || !cell.value.is_empty())
}

/// The source insert.pivotTable would pick: the table at the active cell (its whole range), else
/// the current area intersected with the used range, falling back to the unshrunk area when the
/// intersection is empty. The source's cell budget and header/data scan use that effective range.
fn pivot_applicable(document: &DocState, sheet: &Sheet) -> bool {
    if find_command("insert.pivotTable").is_none() {
        return false;
    }
    let source = if let Some(table) = sheet.table_at(document.selection.active) {
        if !table.header_row {
            return false;
        }
        // Check the table's own range before the totals trim or RangeRef::new can
        // normalize it back into bounds: a table range that reaches past the
        // worksheet is not a pivot source, however legal the selection is.
        if !range_well_formed(table.range) {
            return false;
        }
        let end_row = table.range.end.row.saturating_sub(table.totals_row as u32).max(table.range.start.row);
        RangeRef::new(table.range.start, CellRef::new(end_row, table.range.end.col))
    } else {
        let sel = document.selection.current();
        let used = sheet.used_range().unwrap_or(sel);
        sel.intersection(&used).unwrap_or(sel)
    };
    if !range_well_formed(source) {
        return false;
    }
    let cells = source.count();
    if cells == 0 || cells > BUDGET_CELLS || cells > PIVOT_TABLE_MAX_CELLS {
        return false;
    }
    let facts = scan(sheet, source);
    facts.header_ok && facts.has_data_row
}

#[derive(Default)]
struct Facts {
    nonempty: bool,
    numeric: bool,
    /// Every column of the first selected row has a non-blank header value.
    header_ok: bool,
    /// At least one row below the header has a non-empty value.
    has_data_row: bool,
}

fn scan(sheet: &Sheet, range: RangeRef) -> Facts {
    let mut facts = Facts { header_ok: true, ..Facts::default() };
    for row in range.start.row..=range.end.row {
        let mut row_nonempty = false;
        for col in range.start.col..=range.end.col {
            let value = sheet.value(CellRef::new(row, col));
            if !value.is_empty() {
                facts.nonempty = true;
                row_nonempty = true;
            }
            if value.is_number() {
                facts.numeric = true;
            }
            if row == range.start.row && !header_value(&value) {
                facts.header_ok = false;
            }
        }
        if row > range.start.row && row_nonempty {
            facts.has_data_row = true;
        }
    }
    facts
}

/// PivotTable headers are the trimmed display text of the first cell in each column. A blank or
/// whitespace-only value is not a header; numbers, booleans and errors are non-empty.
fn header_value(value: &Value) -> bool {
    match value {
        Value::Empty => false,
        Value::Text(text) => !text.trim().is_empty(),
        _ => true,
    }
}

/// The table commands insert or grow a table. Their conflict rules follow the command's own
/// header premise:
///
/// - an existing table that directly intersects the selection always blocks (the
///   `insert.table` creation case; the caller splits out the format-as-table restyle
///   case, where the selection lies wholly inside one table);
/// - without an inferred header row (`auto_table_header`), a table or merge in the selected
///   columns at or below the selection blocks too: the inserted header row would shift it;
/// - with an inferred header row there is no shift, so a table or merge below the selection no
///   longer blocks; a directly intersecting table (and a directly intersecting merge, already
///   rejected by the selection merge gate) still does;
/// - a sheet AutoFilter that partially overlaps the selection (neither range contains the other)
///   blocks it, matching `insert_table`'s own refusal, independent of the header premise.
fn table_structure_conflict(sheet: &Sheet, range: RangeRef) -> bool {
    let columns_overlap = |other: RangeRef| other.start.col <= range.end.col && other.end.col >= range.start.col;
    let header = auto_table_header(sheet, range);
    if sheet
        .tables
        .iter()
        .any(|table| table.range.intersects(&range) || (!header && columns_overlap(table.range) && table.range.end.row >= range.start.row))
    {
        return true;
    }
    if !header && sheet.merges.iter().any(|merged| columns_overlap(*merged) && merged.end.row >= range.start.row) {
        return true;
    }
    if let Some(autofilter) = &sheet.autofilter
        && autofilter.range.intersects(&range)
        && !contains(autofilter.range, range)
        && !contains(range, autofilter.range)
    {
        return true;
    }
    false
}

fn contains(outer: RangeRef, inner: RangeRef) -> bool {
    outer.start.row <= inner.start.row && outer.end.row >= inner.end.row && outer.start.col <= inner.start.col && outer.end.col >= inner.end.col
}
