//! E2 quick analysis: the read-only plan behind the Quick Analysis panel.
//!
//! `Plan.rows` is the stable logic API: four rows, always ordered SUM, Conditional
//! Formatting, Table, Chart. The panel DISPLAY order is different: Sum, Average,
//! Conditional Formatting, Table, Chart, with the optional Sparkline last when it
//! applies. Average and Sparkline are therefore separate `Plan` fields, not extra
//! `rows` entries, and the panel maps display indices back to logic rows
//! explicitly. Nothing here runs a command: opening the panel, moving the
//! highlight and redrawing must leave the workbook, selection, journal, undo
//! and dirty state untouched.
//!
//! Targets are command-ready A1 text without a sheet prefix:
//! - SUM: the cells the block AutoSum would write, or empty when the selection is a single
//!   cell (AutoSum would guess a direction instead of using the block rule).
//! - Average: exactly the SUM target cells (it reuses that target row), shown directly
//!   after SUM; it is always listed and carries a concrete reason when it cannot run.
//! - Conditional Formatting and Table: the current selection.
//! - Chart: the anchor of the default column chart (`insert.chart`) for the gate-valid block:
//!   its first selected row and two columns past its last selected column. An anchor outside the
//!   worksheet is empty; the row says why.
//! - Sparkline: the free cell immediately to the right of a single-row run of plain
//!   numbers; it is listed only when that cell is free, last in the panel.
//!
//! The cheap E1 gate (shape, budget, sheet kind, protection, hidden/merged/array) runs before any
//! target read. A row disabled after that gate still carries its target when it is known (for
//! example the totals row AutoSum would overwrite). A gate rejection leaves SUM, Average, Chart
//! and Sparkline targets empty; Conditional Formatting and Table still name the selection for
//! the panel to show.
//!
//! The cache holds the active sheet strongly only while the command-search surface is open. It
//! is keyed with the same `FitKey` as the E1 markers, and the public [`clear`] releases it when the
//! surface closes. A plan carries a one-time generation token; every cache miss makes a new token,
//! so two evaluations with identical text are still different plans and a confirmation cannot run
//! against a stale preview.
//!
//! Table is deliberately narrower than the engine: it only offers `insert.table` when the
//! selection already has a unique, non-empty, plain-text header row (at least two rows) and no
//! header cell carries a formula, so the command will not insert a header row, shift rows, or
//! rewrite a cell. Chart targets use the engine's default column chart and require numeric data.
//!
//! Reason strings (English, complete short sentences, translated by the panel):
//! - "No workbook is open."
//! - "No worksheet is active."
//! - "Select a range first."
//! - "Select a single range."
//! - "Select more than one cell."
//! - "Whole rows or columns are not supported."
//! - "The selection is empty."
//! - "The selection is larger than 50,000 cells."
//! - "Chart sheets are not supported."
//! - "The workbook structure is protected."
//! - "The worksheet is protected."
//! - "The selection contains hidden rows or columns."
//! - "The selection contains merged cells."
//! - "The selection contains an array or spill range."
//! - "The command is not available."
//! - "The selection contains no numbers."
//! - "The selection has no content."
//! - "There is no room below the selection for totals."
//! - "The output location cannot be determined."
//! - "The output row is hidden."
//! - "The output would land on merged cells."
//! - "The output would land in an array or spill range."
//! - "The output would land inside a table."
//! - "The output would overwrite existing values or formulas."
//! - "The selection conflicts with an existing table or filter."
//! - "There is no room for the table."
//! - "The selection needs a plain text header row."
//! - "Table headers cannot contain formulas."
//! - "Table headers cannot be blank."
//! - "Table headers must be unique."
//! - "The chart would be anchored outside the worksheet."
//! - "A chart cannot be created from this selection."

use std::collections::HashSet;
use std::sync::Arc;

use cella_engine::core::{CellRef, MAX_COLS, MAX_ROWS, RangeRef, Value};
use cella_engine::model::Sheet;
use cella_engine::selection::current_region;
use cella_engine::{DocState, Selection, Session, find_command};

const R_NO_WORKBOOK: &str = "No workbook is open.";
const R_NO_WORKSHEET: &str = "No worksheet is active.";
const R_SELECT_RANGE: &str = "Select a range first.";
const R_SELECT_ONE_RANGE: &str = "Select a single range.";
const R_SELECT_MORE_CELLS: &str = "Select more than one cell.";
const R_WHOLE_ROWS_OR_COLUMNS: &str = "Whole rows or columns are not supported.";
const R_SELECTION_EMPTY: &str = "The selection is empty.";
const R_SELECTION_TOO_LARGE: &str = "The selection is larger than 50,000 cells.";
const R_CHART_SHEET: &str = "Chart sheets are not supported.";
const R_WORKBOOK_PROTECTED: &str = "The workbook structure is protected.";
const R_WORKSHEET_PROTECTED: &str = "The worksheet is protected.";
const R_HIDDEN: &str = "The selection contains hidden rows or columns.";
const R_MERGED: &str = "The selection contains merged cells.";
const R_ARRAY: &str = "The selection contains an array or spill range.";
const R_COMMAND_MISSING: &str = "The command is not available.";
const R_NO_NUMBERS: &str = "The selection contains no numbers.";
const R_NO_CONTENT: &str = "The selection has no content.";
const R_TOTAL_NO_ROOM: &str = "There is no room below the selection for totals.";
const R_TOTAL_UNKNOWN: &str = "The output location cannot be determined.";
const R_TOTAL_ROW_HIDDEN: &str = "The output row is hidden.";
const R_TOTAL_MERGED: &str = "The output would land on merged cells.";
const R_TOTAL_ARRAY: &str = "The output would land in an array or spill range.";
const R_TOTAL_TABLE: &str = "The output would land inside a table.";
const R_TOTAL_OVERWRITE: &str = "The output would overwrite existing values or formulas.";
const R_TABLE_CONFLICT: &str = "The selection conflicts with an existing table or filter.";
const R_TABLE_NO_ROOM: &str = "There is no room for the table.";
const R_TABLE_HEADER: &str = "The selection needs a plain text header row.";
const R_TABLE_HEADER_FORMULA: &str = "Table headers cannot contain formulas.";
const R_TABLE_HEADER_BLANK: &str = "Table headers cannot be blank.";
const R_TABLE_HEADER_UNIQUE: &str = "Table headers must be unique.";
const R_CHART_ANCHOR: &str = "The chart would be anchored outside the worksheet.";
const R_CHART_BUILD: &str = "A chart cannot be created from this selection.";
const R_AVG_COLUMN: &str = "A column in the selection has no numbers.";
const R_AVG_FORMULA: &str = "The selection used for the average cannot contain formulas.";
const R_AVG_ERROR: &str = "Average source cells must not contain errors.";
const R_AVG_VALUE: &str = "The selection used for the average cannot contain non-finite numbers.";
const R_AVG_TARGET_SPARKLINE: &str = "The average target already has a sparkline.";
const R_AVG_TARGET_PICTURE: &str = "The average target is under a picture anchor.";
const R_AVG_TARGET_CHART: &str = "The average target is under a chart anchor.";
const R_RANGE_INVALID: &str = "The selection is not a valid range.";
const R_SPARK_FORMULA: &str = "Sparkline source cells must be numbers, not formulas.";
const R_SPARK_VALUE: &str = "Sparkline source cells must contain numbers only.";
const R_SPARK_SHAPE: &str = "A sparkline needs a single row of at least two cells.";
const R_SPARK_NO_ROOM: &str = "There is no room to the right of the selection for a sparkline.";
const R_SPARK_TARGET_VALUE: &str = "A sparkline cannot overwrite the cell immediately to the right.";
const R_SPARK_TARGET_SPARKLINE: &str = "The cell immediately to the right already has a sparkline.";
const R_SPARK_TARGET_TABLE: &str = "The cell immediately to the right is in a table; a sparkline needs a free cell.";
const R_SPARK_TARGET_OBJECT: &str = "The cell immediately to the right is covered by an object; a sparkline needs a free cell.";
const R_SPARK_TARGET_MERGED: &str = "The cell immediately to the right is merged; a sparkline needs a free cell.";
const R_SPARK_TARGET_HIDDEN: &str = "The cell immediately to the right is hidden; a sparkline needs a visible free cell.";
const R_SPARK_TARGET_SPILL: &str = "The cell immediately to the right is in an array or spill range; a sparkline needs a free cell.";
const R_PIVOT_SHAPE: &str = "A pivot table here needs exactly two columns: a category column and a numeric column.";
const R_PIVOT_SUM: &str = "The pivot sum column must contain numbers only.";
const R_PIVOT_HEADER: &str = "The pivot source needs unique, non-blank text headers.";
pub(crate) const R_PIVOT_UNAVAILABLE: &str = "The pivot table cannot be prepared from this selection.";

/// One quick-analysis row: the target it would touch and, when disabled, why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// Command-ready A1 text without a sheet prefix; empty when the target cannot be known.
    pub target: String,
    /// An English sentence when the row is disabled; `None` when it can run.
    pub reason: Option<&'static str>,
}

/// The read-only plan for the four quick-analysis rows, in fixed order:
/// SUM, Conditional Formatting, Table, Chart.
#[derive(Clone, Debug)]
pub struct Plan {
    /// The four rows, in the fixed order.
    pub rows: [Row; 4],
    /// The optional fifth action: a sparkline for a single row of numeric constant cells
    /// whose immediate right neighbour is free. When disabled the panel lists no fifth
    /// choice and shows this reason as plain (non-interactive) text instead.
    pub sparkline: Row,
    /// The optional last action: an unambiguous two-column pivot (first column
    /// groups, second column sums) created on a new worksheet. When disabled the
    /// panel lists no pivot choice and shows this reason as plain text instead.
    pub pivot: Row,
    /// The fixed Average action the panel shows directly after SUM. Unlike the
    /// sparkline it is always listed; when it cannot run, `reason` says why and
    /// the target (when known) is the SUM target row.
    pub average: Row,
    /// The document the plan was evaluated for.
    pub doc_uid: u64,
    /// The document revision the plan was evaluated at.
    pub revision: u64,
    /// The active sheet index the plan was evaluated for.
    pub active_sheet: usize,
    /// The complete selection the plan was evaluated for.
    pub selection: Selection,
    /// One evaluation lifetime: a fresh token is made on every cache miss. Two plans that were
    /// evaluated separately are not the same generation even when their text is identical.
    generation: Arc<()>,
}

impl Plan {
    /// Whether both plans came from the same cached evaluation. A confirmation must check this
    /// (or `==`) against a fresh [`cached`] call before running the row's command.
    pub fn same_generation(&self, other: &Plan) -> bool {
        Arc::ptr_eq(&self.generation, &other.generation)
    }
}

impl PartialEq for Plan {
    fn eq(&self, other: &Self) -> bool {
        self.doc_uid == other.doc_uid
            && self.revision == other.revision
            && self.active_sheet == other.active_sheet
            && self.selection == other.selection
            && self.rows == other.rows
            && self.sparkline == other.sparkline
            && self.pivot == other.pivot
            && self.average == other.average
            && self.same_generation(other)
    }
}

impl Eq for Plan {}

#[derive(Clone)]
struct CacheEntry {
    key: super::FitKey,
    plan: Plan,
}

fn cache_id() -> egui::Id {
    egui::Id::unique("cella.command_fit.quick_plan")
}

/// Drops the quick-analysis cache (and its strong reference to the active sheet). The
/// command-search surface calls this through [`super::forget`] when it closes.
pub fn clear(ctx: &egui::Context) {
    ctx.data_mut(|data| data.remove::<CacheEntry>(cache_id()));
}

/// Returns the cached read-only plan for the active document, active sheet and complete
/// selection. Repeated frames with the same key reuse the same plan and generation; a changed
/// document, revision, sheet or selection makes a new generation.
///
/// This never runs a command and never changes the session. The cache holds the sheet key only
/// until [`clear`] (via [`super::forget`]) or until a changed key replaces it.
pub fn cached(ctx: &egui::Context, app: &crate::SheetApp) -> Plan {
    let Some(document) = app.session.active() else {
        clear(ctx);
        return plan_with_generation(
            None,
            disabled_rows([String::new(), String::new(), String::new(), String::new()], R_NO_WORKBOOK),
            disabled_row(R_NO_WORKBOOK),
            disabled_row(R_NO_WORKBOOK),
            disabled_row(R_NO_WORKBOOK),
        );
    };
    let Some(key) = super::FitKey::new(document) else {
        clear(ctx);
        let (rows, average, sparkline, pivot) = evaluate(document, &app.session);
        return plan_with_generation(Some(document), rows, average, sparkline, pivot);
    };
    if let Some(hit) = ctx.data(|data| data.get_temp::<CacheEntry>(cache_id()))
        && hit.key == key
    {
        return hit.plan;
    }
    // Drop the old entry before doing any work so a switched-away sheet is released early; the
    // new key itself keeps the current sheet alive while this evaluation reads it.
    clear(ctx);
    let (rows, average, sparkline, pivot) = evaluate(document, &app.session);
    let plan = plan_with_generation(Some(document), rows, average, sparkline, pivot);
    ctx.data_mut(|data| {
        data.insert_temp(cache_id(), CacheEntry { key, plan: plan.clone() });
    });
    plan
}

fn plan_with_generation(document: Option<&DocState>, rows: [Row; 4], average: Row, sparkline: Row, pivot: Row) -> Plan {
    let (doc_uid, revision, active_sheet, selection) = match document {
        Some(document) => (document.uid, document.revision, document.wb.active_sheet, document.selection.clone()),
        None => (0, 0, 0, Selection::default()),
    };
    Plan { rows, average, sparkline, pivot, doc_uid, revision, active_sheet, selection, generation: Arc::new(()) }
}

fn disabled_rows(targets: [String; 4], reason: &'static str) -> [Row; 4] {
    targets.map(|target| Row { target, reason: Some(reason) })
}

fn disabled_row(reason: &'static str) -> Row {
    Row { target: String::new(), reason: Some(reason) }
}

pub(super) enum Gate {
    Ready(RangeRef),
    Disabled(&'static str),
}

pub(super) fn gate(document: &DocState, sheet: &Sheet, selection: &Selection) -> Gate {
    let ranges = &selection.ranges;
    if ranges.is_empty() {
        return Gate::Disabled(R_SELECT_RANGE);
    }
    if ranges.len() != 1 {
        return Gate::Disabled(R_SELECT_ONE_RANGE);
    }
    let Some(range) = ranges.first().copied() else {
        return Gate::Disabled(R_SELECT_RANGE);
    };
    // RangeRef::new normalizes, but the pub fields can still be built reversed
    // or out of bounds (e.g. by deserialization), and count() subtracts without
    // checking. Refuse those shapes before any count/height arithmetic.
    if range.start.row > range.end.row || range.start.col > range.end.col || range.end.row >= MAX_ROWS || range.end.col >= MAX_COLS {
        return Gate::Disabled(R_RANGE_INVALID);
    }
    if range.is_single() {
        return Gate::Disabled(R_SELECT_MORE_CELLS);
    }
    if range.is_full_rows() || range.is_full_cols() {
        return Gate::Disabled(R_WHOLE_ROWS_OR_COLUMNS);
    }
    let cells = range.count();
    if cells == 0 {
        return Gate::Disabled(R_SELECTION_EMPTY);
    }
    if cells > super::BUDGET_CELLS {
        return Gate::Disabled(R_SELECTION_TOO_LARGE);
    }
    if sheet.is_chart_sheet() {
        return Gate::Disabled(R_CHART_SHEET);
    }
    if document.wb.protected_structure {
        return Gate::Disabled(R_WORKBOOK_PROTECTED);
    }
    if sheet.is_protected() {
        return Gate::Disabled(R_WORKSHEET_PROTECTED);
    }
    if super::selection_has_hidden(sheet, range) {
        return Gate::Disabled(R_HIDDEN);
    }
    if super::selection_has_merge(sheet, range) {
        return Gate::Disabled(R_MERGED);
    }
    if super::selection_has_array_or_spill(sheet, range) {
        return Gate::Disabled(R_ARRAY);
    }
    Gate::Ready(range)
}

fn evaluate(document: &DocState, session: &Session) -> ([Row; 4], Row, Row, Row) {
    let selection = &document.selection;
    let selection_target = selection_label(selection);
    let Some(sheet) = document.wb.active() else {
        return (
            disabled_rows([String::new(), selection_target.clone(), selection_target, String::new()], R_NO_WORKSHEET),
            disabled_row(R_NO_WORKSHEET),
            disabled_row(R_NO_WORKSHEET),
            disabled_row(R_NO_WORKSHEET),
        );
    };

    // The cheap gate runs before reading let alone walking the selection: an over-budget,
    // protected or chart-sheet selection must not pay for targets it cannot use. Conditional
    // Formatting and Table can still show the selection address; SUM and Chart cannot name a
    // safe placement, so their targets stay empty while the gate rejects the selection.
    let range = match gate(document, sheet, selection) {
        Gate::Ready(range) => range,
        Gate::Disabled(reason) => {
            return (
                disabled_rows([String::new(), selection_target.clone(), selection_target, String::new()], reason),
                disabled_row(reason),
                disabled_row(reason),
                disabled_row(reason),
            );
        }
    };

    let sum_target = sum_target(sheet, selection);
    let sum_target_text = sum_target.as_ref().map(RangeRef::a1).unwrap_or_default();
    let chart_anchor = chart_anchor(sheet, selection);
    let chart_target = match chart_anchor {
        ChartAnchor::Cell(cell) => cell.a1(),
        ChartAnchor::Outside | ChartAnchor::Unknown => String::new(),
    };

    let facts = super::scan(sheet, range);
    let sum_command = command_ready("formulas.autoSum", session);
    let cf_command = command_ready("home.conditionalFormat", session);
    let table_command = command_ready("insert.table", session);
    let chart_command = command_ready("insert.chart", session);

    let sum_reason = if !sum_command {
        Some(R_COMMAND_MISSING)
    } else if !facts.numeric {
        Some(R_NO_NUMBERS)
    } else if !super::auto_sum_has_room(sheet, range) {
        Some(R_TOTAL_NO_ROOM)
    } else if let Some(target) = sum_target {
        sum_target_problem(sheet, target)
    } else {
        Some(R_TOTAL_UNKNOWN)
    };

    let cf_reason = if !cf_command {
        Some(R_COMMAND_MISSING)
    } else if !facts.nonempty {
        Some(R_NO_CONTENT)
    } else {
        None
    };

    let table_reason = if !table_command {
        Some(R_COMMAND_MISSING)
    } else if !facts.nonempty {
        Some(R_NO_CONTENT)
    } else if super::table_structure_conflict(sheet, range) {
        Some(R_TABLE_CONFLICT)
    } else if !super::insert_table_has_room(sheet, range) {
        Some(R_TABLE_NO_ROOM)
    } else {
        table_header_problem(sheet, range)
    };

    let chart_reason = if !chart_command {
        Some(R_COMMAND_MISSING)
    } else if !facts.numeric {
        Some(R_NO_NUMBERS)
    } else if !matches!(chart_anchor, ChartAnchor::Cell(_)) {
        Some(R_CHART_ANCHOR)
    } else if cella_engine::cmd::insert::build_chart(session, &serde_json::json!({ "type": "column" })).is_err() {
        Some(R_CHART_BUILD)
    } else {
        None
    };

    let average =
        if !sum_command { Row { target: sum_target_text.clone(), reason: Some(R_COMMAND_MISSING) } } else { average_row(sheet, range, sum_target) };
    let sparkline = if !command_ready("insert.sparkline", session) { disabled_row(R_COMMAND_MISSING) } else { sparkline_row(sheet, range) };
    let pivot = if !command_ready("insert.pivotTable", session) { disabled_row(R_COMMAND_MISSING) } else { pivot_row(sheet, range) };

    (
        [
            Row { target: sum_target_text, reason: sum_reason },
            Row { target: selection_target.clone(), reason: cf_reason },
            Row { target: selection_target, reason: table_reason },
            Row { target: chart_target, reason: chart_reason },
        ],
        average,
        sparkline,
        pivot,
    )
}

/// The sparkline row for a gate-ready selection. Cheap first: shape, then the bounded
/// source walk (the gate already capped the whole selection at the budget), then
/// read-only occupancy of the single target cell immediately to the right. Any
/// formula in the source refuses even when it computes a number, matching the
/// design rule that a sparkline suggestion is for plain constants; the engine
/// command itself would accept formulas, text and blanks verbatim.
fn sparkline_row(sheet: &Sheet, range: RangeRef) -> Row {
    let disabled = |reason| Row { target: String::new(), reason: Some(reason) };
    // A malformed or out-of-bounds range is refused before any count or iteration,
    // so a reversed or oversized range can never walk the cell store.
    if range.start.row > range.end.row || range.start.col > range.end.col || range.end.row >= MAX_ROWS || range.end.col >= MAX_COLS {
        return disabled(R_SPARK_SHAPE);
    }
    if range.start.row != range.end.row || range.count() < 2 {
        return disabled(R_SPARK_SHAPE);
    }
    let mut has_formula = false;
    let mut has_bad_value = false;
    for cell in range.iter() {
        if sheet.cell(cell).is_some_and(|stored| stored.formula.is_some()) {
            has_formula = true;
        }
        if !matches!(sheet.value(cell), Value::Number(value) if value.is_finite()) {
            has_bad_value = true;
        }
    }
    if has_formula {
        return disabled(R_SPARK_FORMULA);
    }
    if has_bad_value {
        return disabled(R_SPARK_VALUE);
    }
    let Some(col) = range.end.col.checked_add(1) else {
        return disabled(R_SPARK_NO_ROOM);
    };
    if col >= MAX_COLS {
        return disabled(R_SPARK_NO_ROOM);
    }
    let target = CellRef::new(range.start.row, col);
    if sheet.sparklines.iter().any(|existing| existing.cell == target) {
        return disabled(R_SPARK_TARGET_SPARKLINE);
    }
    if sheet.merge_at(target).is_some() {
        return disabled(R_SPARK_TARGET_MERGED);
    }
    if sheet.table_at(target).is_some() {
        return disabled(R_SPARK_TARGET_TABLE);
    }
    if super::selection_has_array_or_spill(sheet, RangeRef::cell(target)) {
        return disabled(R_SPARK_TARGET_SPILL);
    }
    if sheet.is_col_hidden(target.col) || sheet.is_row_hidden(target.row) {
        return disabled(R_SPARK_TARGET_HIDDEN);
    }
    // A formula in the target refuses even when its cached value is still empty:
    // the landing cell is already programmed, sparkline or not.
    let target_has_formula = sheet.cell(target).is_some_and(|stored| stored.formula.is_some());
    if target_has_formula || !matches!(sheet.value(target), Value::Empty) {
        return disabled(R_SPARK_TARGET_VALUE);
    }
    if sheet.charts.iter().any(|chart| chart.anchor.cell == target) || sheet.cell_pictures.contains_key(&target) {
        return disabled(R_SPARK_TARGET_OBJECT);
    }
    Row { target: target.a1(), reason: None }
}

/// Independent live revalidation of the sparkline action, bypassing the plan cache:
/// the cheap gate, the command presence check and the sparkline row itself are
/// recomputed from the current document, so a confirmation issues parameters from
/// the state it actually checked, never from the cached preview alone.
/// Returns command-ready (source, location) A1 text for the checked state.
pub(crate) fn sparkline_recheck(session: &Session) -> Option<(String, String)> {
    let document = session.active()?;
    let sheet = document.wb.active()?;
    let Gate::Ready(range) = gate(document, sheet, &document.selection) else {
        return None;
    };
    if !command_ready("insert.sparkline", session) {
        return None;
    }
    let row = sparkline_row(sheet, range);
    if row.reason.is_some() {
        return None;
    }
    Some((range.a1(), row.target))
}

/// The unambiguous pivot fields for a gate-ready selection: exactly two
/// columns whose header cells are unique, non-blank plain text (no formulas),
/// where the second column's data cells are finite numbers or blanks with at
/// least one number. Anything else refuses with its reason instead of
/// guessing which columns to group or sum. The walk stays inside the
/// gate-bounded selection; nothing scans beyond it.
fn pivot_fields(sheet: &Sheet, range: RangeRef) -> Result<(String, String), &'static str> {
    if range.start.row > range.end.row || range.start.col > range.end.col || range.end.row >= MAX_ROWS || range.end.col >= MAX_COLS {
        return Err(R_PIVOT_SHAPE);
    }
    if range.width() != 2 || range.height() < 2 {
        return Err(R_PIVOT_SHAPE);
    }
    let mut headers: Vec<String> = Vec::new();
    for col in range.start.col..=range.end.col {
        let cell = CellRef::new(range.start.row, col);
        if sheet.cell(cell).is_some_and(|stored| stored.formula.is_some()) {
            return Err(R_PIVOT_HEADER);
        }
        match sheet.value(cell) {
            Value::Text(text) => {
                let header = text.trim().to_string();
                if header.is_empty() || header.chars().count() > 128 {
                    return Err(R_PIVOT_HEADER);
                }
                headers.push(header);
            }
            _ => return Err(R_PIVOT_HEADER),
        }
    }
    if headers.len() != 2 || headers[0].to_lowercase() == headers[1].to_lowercase() {
        return Err(R_PIVOT_HEADER);
    }
    let sum_col = range.end.col;
    let mut numbers = 0usize;
    for row in (range.start.row + 1)..=range.end.row {
        let cell = CellRef::new(row, sum_col);
        if sheet.cell(cell).is_some_and(|stored| stored.formula.is_some()) {
            return Err(R_PIVOT_SUM);
        }
        match sheet.value(cell) {
            Value::Number(value) if value.is_finite() => numbers += 1,
            Value::Empty => {}
            _ => return Err(R_PIVOT_SUM),
        }
    }
    if numbers == 0 {
        return Err(R_PIVOT_SUM);
    }
    Ok((headers[0].clone(), headers[1].clone()))
}

/// The pivot row for a gate-ready selection. Its target names the exact
/// source range, the group column and the sum column the one-shot pivot
/// confirmation will use, so the preview never promises different fields
/// than the confirmation dispatches.
fn pivot_row(sheet: &Sheet, range: RangeRef) -> Row {
    match pivot_fields(sheet, range) {
        Ok((group, sum)) => Row { target: format!("{} · {} / SUM({})", range.a1(), group, sum), reason: None },
        Err(reason) => Row { target: String::new(), reason: Some(reason) },
    }
}

/// Live derivation of the pivot fields for the panel's one-shot plan,
/// recomputed from the current document: the cheap gate, the command
/// presence check and the pivot row itself must all pass right now.
pub(crate) fn pivot_derivation(session: &Session) -> Option<(String, String)> {
    let document = session.active()?;
    let sheet = document.wb.active()?;
    let Gate::Ready(range) = gate(document, sheet, &document.selection) else {
        return None;
    };
    if !command_ready("insert.pivotTable", session) {
        return None;
    }
    pivot_fields(sheet, range).ok()
}

/// The average row for a gate-ready selection. It writes exactly where SUM would
/// (the shared `sum_target` row), so the target text and every occupancy refusal
/// are SUM's; on top of that, each output column needs at least one finite number
/// among the data rows. Text headers, blanks and booleans are allowed in the
/// source (AVERAGE ignores them inside a reference), but any formula, any stored
/// error and any non-finite number refuses: the row must never depend on a
/// calculation cycle or write a #DIV/0! into a column without numbers. The walk
/// is the single bounded pass over data rows x output columns under the gate
/// budget; nothing scans beyond the selection.
fn average_row(sheet: &Sheet, range: RangeRef, sum_target: Option<RangeRef>) -> Row {
    let Some(target) = sum_target else {
        return Row { target: String::new(), reason: Some(R_TOTAL_UNKNOWN) };
    };
    let target_text = target.a1();
    let disabled = |reason| Row { target: target_text.clone(), reason: Some(reason) };
    // A cell picture occupies the cell content itself, so it is checked before
    // the shared SUM occupancy problems (which would otherwise mask it behind
    // the generic overwrite wording). Floating pictures anchored on the target
    // are checked with the other object anchors below.
    if sheet.cell_pictures.keys().any(|cell| target.contains(*cell)) {
        return disabled(R_AVG_TARGET_PICTURE);
    }
    if let Some(problem) = sum_target_problem(sheet, target) {
        return disabled(problem);
    }
    if sheet.sparklines.iter().any(|existing| target.contains(existing.cell)) {
        return disabled(R_AVG_TARGET_SPARKLINE);
    }
    if sheet.images.iter().any(|image| target.contains(image.anchor.cell)) {
        return disabled(R_AVG_TARGET_PICTURE);
    }
    if sheet.charts.iter().any(|chart| target.contains(chart.anchor.cell)) {
        return disabled(R_AVG_TARGET_CHART);
    }
    // Data rows are the half-open interval up to the output row: sum_target
    // already chose whether the output row is the (blank) last selected row or
    // the row below it, so no second last-row read or minus-one is needed here.
    // An empty interval (single blank row) simply leaves every column missing.
    let mut has_formula = false;
    let mut has_error = false;
    let mut has_nonfinite = false;
    let mut column_missing = false;
    for col in range.start.col..=target.end.col {
        let mut has_number = false;
        for row in range.start.row..target.start.row {
            let cell = CellRef::new(row, col);
            if sheet.cell(cell).is_some_and(|stored| stored.formula.is_some()) {
                has_formula = true;
            }
            match sheet.value(cell) {
                Value::Number(value) if value.is_finite() => has_number = true,
                Value::Number(_) => has_nonfinite = true,
                Value::Error(_) => has_error = true,
                _ => {}
            }
        }
        if !has_number {
            column_missing = true;
        }
    }
    if has_formula {
        return disabled(R_AVG_FORMULA);
    }
    if has_error {
        return disabled(R_AVG_ERROR);
    }
    if has_nonfinite {
        return disabled(R_AVG_VALUE);
    }
    if column_missing {
        return disabled(R_AVG_COLUMN);
    }
    Row { target: target_text, reason: None }
}

/// Independent live revalidation of the average action, bypassing the plan cache:
/// the cheap gate, the command presence check and the average row itself are
/// recomputed from the current document, so a confirmation issues parameters
/// from the state it actually checked, never from the cached preview alone.
/// Returns the checked target A1 text.
pub(crate) fn average_recheck(session: &Session) -> Option<String> {
    let document = session.active()?;
    let sheet = document.wb.active()?;
    let Gate::Ready(range) = gate(document, sheet, &document.selection) else {
        return None;
    };
    if !command_ready("formulas.autoSum", session) {
        return None;
    }
    let row = average_row(sheet, range, sum_target(sheet, &document.selection));
    if row.reason.is_some() {
        return None;
    }
    Some(row.target)
}

fn selection_label(selection: &Selection) -> String {
    let ranges: Vec<RangeRef> = if selection.ranges.is_empty() { vec![RangeRef::cell(selection.active)] } else { selection.ranges.clone() };
    ranges
        .into_iter()
        .map(|range| if range.is_single() { range.start.a1() } else { format!("{}:{}", range.start.a1(), range.end.a1()) })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Whether `id` is registered and its own `enabled` predicate accepts the current session.
fn command_ready(id: &str, session: &Session) -> bool {
    find_command(id).is_some_and(|spec| (spec.enabled)(session).is_ok())
}

/// The cells the block AutoSum writes: below each selected column when the selection's last row
/// has data, or into that last row when it is entirely blank. Columns past the sheet's data get no
/// total. A single-cell selection is not a block: AutoSum guesses a direction, so no fixed target
/// is shown here.
fn sum_target(sheet: &Sheet, selection: &Selection) -> Option<RangeRef> {
    let selected = selection.current();
    if selected.is_single() {
        return None;
    }
    let used = sheet.cells.used_range()?;
    let last_col = used.end.col.min(selected.end.col);
    if last_col < selected.start.col {
        return None;
    }
    let last_row_blank = (selected.start.col..=last_col).all(|col| sheet.value(CellRef::new(selected.end.row, col)).is_empty());
    let out_row = if last_row_blank { selected.end.row } else { selected.end.row.checked_add(1)? };
    if out_row >= MAX_ROWS {
        return None;
    }
    Some(RangeRef::new(CellRef::new(out_row, selected.start.col), CellRef::new(out_row, last_col)))
}

fn sum_target_problem(sheet: &Sheet, target: RangeRef) -> Option<&'static str> {
    if sheet.is_row_hidden(target.start.row) {
        return Some(R_TOTAL_ROW_HIDDEN);
    }
    if sheet.merges.iter().any(|merged| merged.intersects(&target)) {
        return Some(R_TOTAL_MERGED);
    }
    if sheet.any_spilled_in(target) || (sheet.cells.has_array_anchors() && super::legacy_array_intersects(sheet, target)) {
        return Some(R_TOTAL_ARRAY);
    }
    if sheet.tables.iter().any(|table| table.range.intersects(&target)) {
        return Some(R_TOTAL_TABLE);
    }
    for col in target.start.col..=target.end.col {
        let cell = CellRef::new(target.start.row, col);
        if !sheet.value(cell).is_empty() || sheet.cell(cell).is_some_and(|stored| stored.formula.is_some()) {
            return Some(R_TOTAL_OVERWRITE);
        }
    }
    None
}

/// Why `insert.table` must stay unavailable. The engine would write generic header names, rename
/// duplicate headers, or insert and shift a header row; the first E2 round only offers a table
/// over an existing unique, non-empty, plain-text header row.
fn table_header_problem(sheet: &Sheet, range: RangeRef) -> Option<&'static str> {
    if range.height() <= 1 {
        return Some(R_TABLE_HEADER);
    }
    for col in range.start.col..=range.end.col {
        let cell = CellRef::new(range.start.row, col);
        if sheet.cell(cell).is_some_and(|stored| stored.formula.is_some()) {
            return Some(R_TABLE_HEADER_FORMULA);
        }
    }
    let mut seen = HashSet::new();
    for col in range.start.col..=range.end.col {
        let cell = CellRef::new(range.start.row, col);
        match sheet.value(cell) {
            Value::Text(text) => {
                if text.trim().is_empty() {
                    return Some(R_TABLE_HEADER_BLANK);
                }
                if !seen.insert(text.to_lowercase()) {
                    return Some(R_TABLE_HEADER_UNIQUE);
                }
            }
            _ => return Some(R_TABLE_HEADER),
        }
    }
    None
}

#[derive(Clone, Copy)]
enum ChartAnchor {
    Cell(CellRef),
    Outside,
    Unknown,
}

/// The anchor of the default column chart. This follows `chart_areas`: one range is a block,
/// except a single cell becomes its current region; several areas use their union bounds.
fn chart_anchor(sheet: &Sheet, selection: &Selection) -> ChartAnchor {
    if sheet.is_chart_sheet() {
        return ChartAnchor::Unknown;
    }
    let bounds = if selection.ranges.len() > 1 {
        let mut ranges = selection.ranges.iter().copied();
        let Some(first) = ranges.next() else {
            return ChartAnchor::Unknown;
        };
        ranges.fold(first, |left, right| left.union(&right))
    } else {
        let current = selection.current();
        if current.is_single() { current_region(sheet, selection.active) } else { current }
    };
    let Some(col) = bounds.end.col.checked_add(2) else {
        return ChartAnchor::Outside;
    };
    if col >= MAX_COLS {
        return ChartAnchor::Outside;
    }
    ChartAnchor::Cell(CellRef::new(bounds.start.row, col))
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::SheetApp;
    use cella_engine::model::Workbook;
    use serde_json::{Value as Json, json};

    const SUM: usize = 0;
    const CF: usize = 1;
    const TABLE: usize = 2;
    const CHART: usize = 3;

    fn blank() -> Session {
        let mut session = Session::new();
        session.new_workbook();
        session
    }

    fn set_values(session: &mut Session, range: &str, values: Json) {
        assert!(session.execute("range.setValues", json!({ "range": range, "values": values })).is_ok());
    }

    fn select(session: &mut Session, range: &str) {
        assert!(session.execute("selection.set", json!({ "range": range })).is_ok());
    }

    fn build_plan(session: Session) -> Plan {
        let app = SheetApp::new(session, Default::default());
        let ctx = egui::Context::default();
        cached(&ctx, &app)
    }

    fn mixed() -> Session {
        let mut session = blank();
        set_values(&mut session, "A1", json!([["Region", "Sales"], ["East", 10], ["West", 20], ["North", 30]]));
        select(&mut session, "A1:B4");
        session
    }

    fn text_only() -> Session {
        let mut session = blank();
        set_values(&mut session, "A1", json!([["Name", "City"], ["East", "West"], ["North", "South"]]));
        select(&mut session, "A1:B3");
        session
    }

    fn sheet_strong_count(app: &SheetApp) -> Option<usize> {
        app.session.active().and_then(|document| document.wb.sheets.get(document.wb.active_sheet)).map(Arc::strong_count)
    }

    fn document_stamp(app: &SheetApp) -> Option<(u64, u64, usize)> {
        app.session.active().map(|document| (document.uid, document.revision, app.session.journal.len()))
    }

    fn workbook_arc(app: &SheetApp) -> Option<Arc<Workbook>> {
        app.session.active().map(|document| Arc::clone(&document.wb))
    }

    #[test]
    fn rows_are_ordered_and_report_their_targets() {
        let plan = build_plan(mixed());
        assert_eq!(plan.rows[SUM].target, "A5:B5");
        assert_eq!(plan.rows[SUM].reason, None);
        assert_eq!(plan.rows[CF].target, "A1:B4");
        assert_eq!(plan.rows[CF].reason, None);
        assert_eq!(plan.rows[TABLE].target, "A1:B4");
        assert_eq!(plan.rows[TABLE].reason, None);
        assert_eq!(plan.rows[CHART].target, "D1");
        assert_eq!(plan.rows[CHART].reason, None);
    }

    #[test]
    fn a_blank_last_row_is_used_for_the_totals() {
        let mut session = blank();
        set_values(&mut session, "A1", json!([["Region", "Sales"], ["East", 10], ["West", 20]]));
        select(&mut session, "A1:B4");
        let plan = build_plan(session);
        assert_eq!(plan.rows[SUM].target, "A4:B4");
        assert_eq!(plan.rows[SUM].reason, None);
    }

    #[test]
    fn sum_refuses_an_occupied_target_including_a_formula_and_still_shows_it() {
        let mut session = blank();
        set_values(&mut session, "A1", json!([["Region", "Sales"], ["East", 10], ["West", 20]]));
        set_values(&mut session, "A4", json!([["existing", "value"]]));
        select(&mut session, "A1:B3");
        let plan = build_plan(session);
        assert_eq!(plan.rows[SUM].target, "A4:B4");
        assert_eq!(plan.rows[SUM].reason, Some(R_TOTAL_OVERWRITE));

        let mut session = blank();
        set_values(&mut session, "A1", json!([["Region", "Sales"], ["East", 10], ["West", 20]]));
        assert!(session.execute("cell.set", json!({ "cell": "A4", "input": "=1" })).is_ok());
        select(&mut session, "A1:B3");
        let plan = build_plan(session);
        assert_eq!(plan.rows[SUM].target, "A4:B4");
        assert_eq!(plan.rows[SUM].reason, Some(R_TOTAL_OVERWRITE));
    }

    #[test]
    fn sum_refuses_unsafe_targets() {
        let mut merged = blank();
        set_values(&mut merged, "A1", json!([["Region", "Sales"], ["East", 10], ["West", 20]]));
        assert!(merged.execute("home.mergeCells", json!({ "range": "A4:B4" })).is_ok());
        select(&mut merged, "A1:B3");
        let plan = build_plan(merged);
        assert_eq!(plan.rows[SUM].target, "A4:B4");
        assert_eq!(plan.rows[SUM].reason, Some(R_TOTAL_MERGED));

        let mut table = blank();
        set_values(&mut table, "A1", json!([["Region", "Sales"], ["East", 10], ["West", 20]]));
        set_values(&mut table, "A4", json!([["Label", "Total"], ["x", 1]]));
        assert!(table.execute("insert.table", json!({ "range": "A4:B5", "header": true })).is_ok());
        select(&mut table, "A1:B3");
        let plan = build_plan(table);
        assert_eq!(plan.rows[SUM].target, "A4:B4");
        assert_eq!(plan.rows[SUM].reason, Some(R_TOTAL_TABLE));
    }

    #[test]
    fn sum_has_no_room_at_the_bottom_and_no_target_for_a_single_cell() {
        let mut session = blank();
        set_values(&mut session, "A1048576", json!([[1, 2]]));
        select(&mut session, "A1048576:B1048576");
        let plan = build_plan(session);
        assert_eq!(plan.rows[SUM].target, "");
        assert_eq!(plan.rows[SUM].reason, Some(R_TOTAL_NO_ROOM));

        let mut single = blank();
        set_values(&mut single, "A1", json!([["Region", "Sales"], ["East", 10], ["West", 20]]));
        select(&mut single, "B2");
        let plan = build_plan(single);
        assert_eq!(plan.rows[SUM].target, "");
        assert_eq!(plan.rows[SUM].reason, Some(R_SELECT_MORE_CELLS));
        assert_eq!(plan.rows[CF].target, "B2");
        assert_eq!(plan.rows[TABLE].target, "B2");
        assert_eq!(plan.rows[CHART].target, "");
    }

    #[test]
    fn sum_target_starts_at_the_first_selected_column_and_stops_at_used_data() {
        let mut session = blank();
        set_values(&mut session, "C1", json!([["Region", "Sales"], ["East", 10], ["West", 20]]));
        select(&mut session, "C1:E3");
        let plan = build_plan(session);
        assert_eq!(plan.rows[SUM].target, "C4:D4");
        assert_eq!(plan.rows[SUM].reason, None);

        let mut wider = blank();
        set_values(&mut wider, "C1", json!([["Region", "Sales", "Extra"], ["East", 10, 1], ["West", 20, 2]]));
        select(&mut wider, "C1:D3");
        let plan = build_plan(wider);
        assert_eq!(plan.rows[SUM].target, "C4:D4");
    }

    #[test]
    fn table_requires_an_existing_unique_plain_text_header() {
        let mut duplicate = blank();
        set_values(&mut duplicate, "A1", json!([["Region", "Region"], [10, 20], [15, 25]]));
        select(&mut duplicate, "A1:B3");
        let plan = build_plan(duplicate);
        assert_eq!(plan.rows[TABLE].target, "A1:B3");
        assert_eq!(plan.rows[TABLE].reason, Some(R_TABLE_HEADER_UNIQUE));

        let mut numeric = blank();
        set_values(&mut numeric, "A1", json!([[10, 20], [15, 25], [30, 40]]));
        select(&mut numeric, "A1:B3");
        let plan = build_plan(numeric);
        assert_eq!(plan.rows[TABLE].reason, Some(R_TABLE_HEADER));

        let mut single_row = blank();
        set_values(&mut single_row, "A1", json!([["Region", "Sales"]]));
        select(&mut single_row, "A1:B1");
        let plan = build_plan(single_row);
        assert_eq!(plan.rows[TABLE].reason, Some(R_TABLE_HEADER));

        let mut blank_header = blank();
        set_values(&mut blank_header, "A1", json!([[" ", "Sales"], [10, 20], [15, 25]]));
        select(&mut blank_header, "A1:B3");
        let plan = build_plan(blank_header);
        assert_eq!(plan.rows[TABLE].reason, Some(R_TABLE_HEADER_BLANK));
    }

    #[test]
    fn table_refuses_formula_headers() {
        let mut session = blank();
        set_values(&mut session, "A1", json!([["Region", "Sales"], [10, 20], [15, 25]]));
        assert!(session.execute("cell.set", json!({ "cell": "A1", "input": "=\"Region\"" })).is_ok());
        select(&mut session, "A1:B3");
        let plan = build_plan(session);
        assert_eq!(plan.rows[TABLE].target, "A1:B3");
        assert_eq!(plan.rows[TABLE].reason, Some(R_TABLE_HEADER_FORMULA));
    }

    #[test]
    fn conditional_formatting_needs_content_and_keeps_the_selection_as_target() {
        let mut session = blank();
        select(&mut session, "A1:B2");
        let plan = build_plan(session);
        assert_eq!(plan.rows[CF].target, "A1:B2");
        assert_eq!(plan.rows[CF].reason, Some(R_NO_CONTENT));
        assert_eq!(plan.rows[TABLE].target, "A1:B2");
        assert_eq!(plan.rows[TABLE].reason, Some(R_NO_CONTENT));
        assert_eq!(plan.rows[SUM].target, "");
        assert_eq!(plan.rows[SUM].reason, Some(R_NO_NUMBERS));
        assert_eq!(plan.rows[CHART].target, "D1");
        assert_eq!(plan.rows[CHART].reason, Some(R_NO_NUMBERS));
    }

    #[test]
    fn sum_target_matches_the_real_autosum_cells() {
        let mut app = SheetApp::new(
            {
                let mut session = blank();
                set_values(&mut session, "C1", json!([["Region", "Sales"], ["East", 10], ["West", 20]]));
                select(&mut session, "C1:E3");
                session
            },
            Default::default(),
        );
        let ctx = egui::Context::default();
        let plan = cached(&ctx, &app);
        assert_eq!(plan.rows[SUM].target, "C4:D4");
        assert_eq!(plan.rows[SUM].reason, None);
        assert!(app.session.execute("formulas.autoSum", json!({})).is_ok());
        let sheet = app.session.active().and_then(|document| document.wb.active());
        assert!(sheet.is_some());
        if let Some(sheet) = sheet {
            assert!(sheet.cell(CellRef::new(3, 2)).is_some_and(|cell| cell.formula.is_some()));
            assert!(sheet.cell(CellRef::new(3, 3)).is_some_and(|cell| cell.formula.is_some()));
            assert!(sheet.cell(CellRef::new(3, 4)).is_none_or(|cell| cell.formula.is_none()));
        }
    }

    #[test]
    fn average_target_matches_the_real_autosum_average_cells() {
        // Trailing selected column past the used data gets no average, exactly like SUM.
        let plan = build_plan({
            let mut session = blank();
            set_values(&mut session, "C1", json!([["Region", "Sales"], ["East", 10], ["West", 20]]));
            select(&mut session, "C1:E3");
            session
        });
        assert_eq!(plan.average.target, "C4:D4");
        assert_eq!(plan.average.reason, Some(R_AVG_COLUMN), "the Region column has no number to average");

        let mut app = SheetApp::new(
            {
                let mut session = blank();
                set_values(&mut session, "A1", json!([[10, 100], [20, 200], [30, 300]]));
                select(&mut session, "A1:B3");
                session
            },
            Default::default(),
        );
        let ctx = egui::Context::default();
        let plan = cached(&ctx, &app);
        assert_eq!(plan.average.target, "A4:B4");
        assert_eq!(plan.average.reason, None);
        assert_eq!(plan.average.target, plan.rows[SUM].target, "Average writes to the SUM target row");
        assert!(app.session.execute("formulas.autoSum", json!({ "function": "AVERAGE" })).is_ok());
        let sheet = app.session.active().and_then(|document| document.wb.active()).expect("an active worksheet");
        for (row, col, expect) in [(3, 0, "AVERAGE(A1:A3)"), (3, 1, "AVERAGE(B1:B3)")] {
            let cell = CellRef::new(row, col);
            assert!(
                sheet.cell(cell).and_then(|c| c.formula).is_some_and(|f| f.text_at(cell).is_some_and(|t| t.contains(expect))),
                "cell {cell:?} carries ={expect}"
            );
        }
    }

    #[test]
    fn average_ignores_text_header_and_blank_when_each_column_has_a_number() {
        let mut session = blank();
        // Blank in the middle of the input (not the last row, which would be the
        // output row): it is ignored, the trailing number keeps B5 as the target.
        // Bool ignoring is pinned by the UI-level average tests.
        set_values(&mut session, "B1", json!([["Sales"], [10], [null], [30]]));
        select(&mut session, "B1:B4");
        let plan = build_plan(session);
        assert_eq!(plan.average.target, "B5");
        assert_eq!(plan.average.reason, None);
    }

    #[test]
    fn average_blank_last_row_is_the_output_row_not_input() {
        let mut app = SheetApp::new(
            {
                let mut session = blank();
                set_values(&mut session, "B1", json!([["Sales"], [10], [20], [30], [null]]));
                select(&mut session, "B1:B5");
                session
            },
            Default::default(),
        );
        let ctx = egui::Context::default();
        let plan = cached(&ctx, &app);
        assert_eq!(plan.average.target, "B5", "the blank last row receives the average, like SUM");
        assert_eq!(plan.average.reason, None);
        assert!(app.session.execute("formulas.autoSum", json!({ "function": "AVERAGE" })).is_ok());
        let sheet = app.session.active().and_then(|document| document.wb.active()).expect("an active worksheet");
        let b5 = CellRef::new(4, 1);
        assert!(
            sheet.cell(b5).and_then(|c| c.formula).is_some_and(|f| f.text_at(b5).is_some_and(|t| t.contains("AVERAGE(B1:B4)"))),
            "B5 averages only the data rows above the blank last row"
        );
    }

    #[test]
    fn average_refuses_a_column_without_numbers_and_still_shows_its_target() {
        let plan = build_plan(mixed());
        assert_eq!(plan.average.target, "A5:B5");
        assert_eq!(plan.average.reason, Some(R_AVG_COLUMN));
        assert_eq!(plan.rows[SUM].reason, None, "SUM keeps its own behaviour on the same selection");

        let plan = build_plan(text_only());
        assert_eq!(plan.average.target, "A4:B4");
        assert_eq!(plan.average.reason, Some(R_AVG_COLUMN));
    }

    #[test]
    fn average_refuses_formula_source_even_when_it_computes_a_number() {
        let mut session = blank();
        set_values(&mut session, "B1", json!([["Sales"], [10], ["=1+1"], [30]]));
        select(&mut session, "B1:B4");
        let plan = build_plan(session);
        assert_eq!(plan.average.target, "B5");
        assert_eq!(plan.average.reason, Some(R_AVG_FORMULA));
    }

    #[test]
    fn average_refuses_stored_error_and_nonfinite_without_any_formula() {
        let store = |session: &mut Session, value: Value| {
            let document = session.doc_mut().unwrap();
            Arc::make_mut(&mut Arc::make_mut(&mut document.wb).sheets[0]).cells.set_value(CellRef::new(2, 1), &value);
        };
        let mut session = blank();
        set_values(&mut session, "B1", json!([["Sales"], [10], [20], [30]]));
        select(&mut session, "B1:B4");
        store(&mut session, Value::Error(cella_engine::core::CellError::NA));
        let plan = build_plan(session);
        assert_eq!(plan.average.target, "B5");
        assert_eq!(plan.average.reason, Some(R_AVG_ERROR));

        let mut session = blank();
        set_values(&mut session, "B1", json!([["Sales"], [10], [20], [30]]));
        select(&mut session, "B1:B4");
        store(&mut session, Value::Number(f64::INFINITY));
        let plan = build_plan(session);
        assert_eq!(plan.average.target, "B5");
        assert_eq!(plan.average.reason, Some(R_AVG_VALUE));
    }

    #[test]
    fn average_refuses_occupied_targets_and_still_shows_them() {
        let numeric = || {
            let mut session = blank();
            set_values(&mut session, "B1", json!([["Sales"], [10], [20], [30]]));
            session
        };
        let cases: Vec<(&str, Session, &'static str)> = vec![
            {
                let mut s = numeric();
                set_values(&mut s, "B5", json!([[99]]));
                select(&mut s, "B1:B4");
                ("target value", s, R_TOTAL_OVERWRITE)
            },
            {
                let mut s = numeric();
                set_values(&mut s, "B5", json!([["=1+1"]]));
                select(&mut s, "B1:B4");
                ("target formula", s, R_TOTAL_OVERWRITE)
            },
            {
                let mut s = numeric();
                assert!(s.execute("insert.sparkline", json!({ "range": "B1:B4", "location": "B5" })).is_ok());
                select(&mut s, "B1:B4");
                ("target sparkline", s, R_AVG_TARGET_SPARKLINE)
            },
            {
                let mut s = numeric();
                assert!(s.execute("insert.chart", json!({ "type": "column", "at": "B5", "width": 300, "height": 200 })).is_ok());
                select(&mut s, "B1:B4");
                ("target chart anchor", s, R_AVG_TARGET_CHART)
            },
            {
                let mut s = numeric();
                set_values(&mut s, "A5", json!([["H1", "H2"], [1, 2]]));
                assert!(s.execute("insert.table", json!({ "range": "A5:B6", "header": true, "name": "AvgTargetT" })).is_ok());
                select(&mut s, "B1:B4");
                ("target table", s, R_TOTAL_TABLE)
            },
        ];
        for (what, session, reason) in cases {
            let plan = build_plan(session);
            assert_eq!(plan.average.target, "B5", "{what}: the refused target stays visible");
            assert_eq!(plan.average.reason, Some(reason), "{what}");
        }
    }

    #[test]
    fn average_refuses_a_cell_picture_on_the_target() {
        let mut session = blank();
        set_values(&mut session, "B1", json!([["Sales"], [10], [20], [30]]));
        // Same synthetic-PNG precedent as cell_pictures.rs: generate the bytes
        // in code, insert as a cell picture on the selected target cell, and
        // assert the picture really landed there before planning.
        use std::io::Cursor;
        let image = image::RgbaImage::from_fn(4, 4, |_, _| image::Rgba([24, 150, 110, 255]));
        let mut png_bytes = Cursor::new(Vec::new());
        image.write_to(&mut png_bytes, image::ImageFormat::Png).unwrap();
        select(&mut session, "B5");
        assert!(
            session
                .execute(
                    "insert.picture",
                    json!({ "base64": cella_engine::io::base64_encode(&png_bytes.into_inner()), "placement": "cell", "alt": "target" })
                )
                .is_ok()
        );
        let sheet = session.active().unwrap().wb.active().unwrap();
        assert!(sheet.cell_pictures.contains_key(&CellRef::new(4, 1)), "the synthetic cell picture landed on B5");
        select(&mut session, "B1:B4");
        let plan = build_plan(session);
        assert_eq!(plan.average.target, "B5");
        assert_eq!(plan.average.reason, Some(R_AVG_TARGET_PICTURE));
    }

    #[test]
    fn gate_refuses_reversed_and_out_of_bounds_ranges_before_counting() {
        for range in [
            RangeRef { start: CellRef::new(5, 1), end: CellRef::new(1, 2) },
            RangeRef { start: CellRef::new(1, 3), end: CellRef::new(2, 1) },
            RangeRef { start: CellRef::new(1, 1), end: CellRef::new(MAX_ROWS, 2) },
            RangeRef { start: CellRef::new(1, 1), end: CellRef::new(2, MAX_COLS) },
            // u32 extremes: selection_label formats these through a1() before the
            // gate runs, so this also proves the label path cannot panic on them.
            RangeRef { start: CellRef::new(u32::MAX, u32::MAX), end: CellRef::new(0, 0) },
            RangeRef { start: CellRef::new(0, 0), end: CellRef::new(u32::MAX, u32::MAX) },
        ] {
            let mut session = blank();
            set_values(&mut session, "A1", json!([[10, 20], [30, 40]]));
            // Struct-literal ranges bypass RangeRef::new's normalization, as a
            // deserialized hand-edited file could; the gate must refuse them
            // before count() subtracts unchecked.
            session.doc_mut().unwrap().selection.ranges = vec![range];
            let plan = build_plan(session);
            assert_eq!(plan.average.target, "", "{range:?} names no average target");
            assert_eq!(plan.average.reason, Some(R_RANGE_INVALID), "{range:?}");
            assert_eq!(plan.rows[SUM].reason, Some(R_RANGE_INVALID), "{range:?}");
            assert_eq!(plan.sparkline.reason, Some(R_RANGE_INVALID), "{range:?}");
        }

        // Empty ranges take the label from the active cell instead; an extreme
        // active cell must format safely and still reach the gate's refusal.
        let mut session = blank();
        set_values(&mut session, "A1", json!([[10, 20], [30, 40]]));
        {
            let document = session.doc_mut().unwrap();
            document.selection.ranges.clear();
            document.selection.active = CellRef::new(u32::MAX, u32::MAX);
        }
        let plan = build_plan(session);
        assert_eq!(plan.average.target, "");
        assert_eq!(plan.average.reason, Some(R_SELECT_RANGE));
    }

    #[test]
    fn average_gate_rejections_name_no_target() {
        let mut session = blank();
        select(&mut session, "A1:C16667");
        let plan = build_plan(session);
        assert_eq!(plan.average.target, "");
        assert_eq!(plan.average.reason, Some(R_SELECTION_TOO_LARGE));

        let mut session = blank();
        set_values(&mut session, "B1", json!([["Sales"], [10], [20], [30]]));
        select(&mut session, "B2");
        let plan = build_plan(session);
        assert_eq!(plan.average.target, "");
        assert_eq!(plan.average.reason, Some(R_SELECT_MORE_CELLS));
    }

    #[test]
    fn gate_rejections_do_not_name_sum_or_chart_targets() {
        let mut session = blank();
        select(&mut session, "A1:C16667");
        let plan = build_plan(session);
        for row in &plan.rows {
            assert_eq!(row.reason, Some(R_SELECTION_TOO_LARGE));
        }
        assert_eq!(plan.rows[SUM].target, "");
        assert_eq!(plan.rows[CHART].target, "");
        assert_eq!(plan.rows[CF].target, "A1:C16667");
        assert_eq!(plan.rows[TABLE].target, "A1:C16667");

        let mut protected = blank();
        set_values(&mut protected, "A1", json!([["Region", "Sales"], ["East", 10], ["West", 20]]));
        select(&mut protected, "A1:B3");
        assert!(protected.execute("review.protectSheet", json!({})).is_ok());
        let plan = build_plan(protected);
        for row in &plan.rows {
            assert_eq!(row.reason, Some(R_WORKSHEET_PROTECTED));
        }
        assert_eq!(plan.rows[SUM].target, "");
        assert_eq!(plan.rows[CHART].target, "");
        assert_eq!(plan.rows[CF].target, "A1:B3");
        assert_eq!(plan.rows[TABLE].target, "A1:B3");
    }

    #[test]
    fn chart_needs_numbers_and_a_valid_anchor() {
        let plan = build_plan(text_only());
        assert_eq!(plan.rows[CHART].target, "D1");
        assert_eq!(plan.rows[CHART].reason, Some(R_NO_NUMBERS));
        assert_eq!(plan.rows[CF].target, "A1:B3");
        assert_eq!(plan.rows[CF].reason, None);
        assert_eq!(plan.rows[TABLE].target, "A1:B3");
        assert_eq!(plan.rows[TABLE].reason, None);
        assert_eq!(plan.rows[SUM].target, "A4:B4");
        assert_eq!(plan.rows[SUM].reason, Some(R_NO_NUMBERS));

        let mut edge = blank();
        set_values(&mut edge, "XFC1", json!([[1, 2]]));
        select(&mut edge, "XFC1:XFD1");
        let plan = build_plan(edge);
        assert_eq!(plan.rows[CHART].target, "");
        assert_eq!(plan.rows[CHART].reason, Some(R_CHART_ANCHOR));
    }

    #[test]
    fn the_gate_reasons_cover_shapes_and_merges() {
        let mut single = blank();
        set_values(&mut single, "A1", json!([["A", "B"], [1, 2]]));
        select(&mut single, "A1");
        let plan = build_plan(single);
        for row in &plan.rows {
            assert_eq!(row.reason, Some(R_SELECT_MORE_CELLS));
        }
        assert_eq!(plan.rows[SUM].target, "");
        assert_eq!(plan.rows[CHART].target, "");
        assert_eq!(plan.rows[CF].target, "A1");
        assert_eq!(plan.rows[TABLE].target, "A1");

        let mut merged = blank();
        set_values(&mut merged, "A1", json!([["A", "B"], [1, 2], [3, 4]]));
        assert!(merged.execute("home.mergeCells", json!({ "range": "A1:B1" })).is_ok());
        select(&mut merged, "A1:B3");
        let plan = build_plan(merged);
        for row in &plan.rows {
            assert_eq!(row.reason, Some(R_MERGED));
        }
        assert_eq!(plan.rows[SUM].target, "");
        assert_eq!(plan.rows[CHART].target, "");
        assert_eq!(plan.rows[CF].target, "A1:B3");
        assert_eq!(plan.rows[TABLE].target, "A1:B3");

        let mut many = blank();
        set_values(&mut many, "A1", json!([["A", "B"], [1, 2]]));
        set_values(&mut many, "D1", json!([["C", "D"], [3, 4]]));
        select(&mut many, "A1:B2,D1:E2");
        let plan = build_plan(many);
        for row in &plan.rows {
            assert_eq!(row.reason, Some(R_SELECT_ONE_RANGE));
        }
        assert_eq!(plan.rows[SUM].target, "");
        assert_eq!(plan.rows[CHART].target, "");
        assert_eq!(plan.rows[CF].target, "A1:B2, D1:E2");
        assert_eq!(plan.rows[TABLE].target, "A1:B2, D1:E2");
    }

    #[test]
    fn budget_boundary_accepts_fifty_thousand_cells() {
        let mut session = blank();
        select(&mut session, "A1:D12500");
        let plan = build_plan(session);
        assert_eq!(plan.rows[CF].target, "A1:D12500");
        assert_eq!(plan.rows[CF].reason, Some(R_NO_CONTENT));
        assert_eq!(plan.rows[TABLE].reason, Some(R_NO_CONTENT));
        assert_eq!(plan.rows[SUM].reason, Some(R_NO_NUMBERS));
        assert_eq!(plan.rows[CHART].reason, Some(R_NO_NUMBERS));
    }

    #[test]
    fn sparse_million_row_selection_is_rejected_by_the_budget() {
        let mut session = blank();
        set_values(&mut session, "A2", json!([[1]]));
        select(&mut session, "A2:B1048576");
        let plan = build_plan(session);
        for row in &plan.rows {
            assert_eq!(row.reason, Some(R_SELECTION_TOO_LARGE));
        }
        assert_eq!(plan.rows[SUM].target, "");
        assert_eq!(plan.rows[CHART].target, "");
        assert_eq!(plan.rows[CF].target, "A2:B1048576");
        assert_eq!(plan.rows[TABLE].target, "A2:B1048576");
    }

    #[test]
    fn gate_rejects_whole_rows_and_columns() {
        let mut rows = blank();
        select(&mut rows, "1:2");
        let plan = build_plan(rows);
        for row in &plan.rows {
            assert_eq!(row.reason, Some(R_WHOLE_ROWS_OR_COLUMNS));
        }
        assert_eq!(plan.rows[SUM].target, "");
        assert_eq!(plan.rows[CHART].target, "");

        let mut cols = blank();
        select(&mut cols, "A:C");
        let plan = build_plan(cols);
        for row in &plan.rows {
            assert_eq!(row.reason, Some(R_WHOLE_ROWS_OR_COLUMNS));
        }
        assert_eq!(plan.rows[SUM].target, "");
        assert_eq!(plan.rows[CHART].target, "");
    }

    #[test]
    fn gate_rejects_hidden_rows_and_columns() {
        let mut hidden_row = blank();
        set_values(&mut hidden_row, "A1", json!([["Region", "Sales"], ["East", 10], ["West", 20]]));
        assert!(hidden_row.execute("home.hideRows", json!({ "rows": "2:2" })).is_ok());
        select(&mut hidden_row, "A1:B3");
        let plan = build_plan(hidden_row);
        for row in &plan.rows {
            assert_eq!(row.reason, Some(R_HIDDEN));
        }
        assert_eq!(plan.rows[SUM].target, "");
        assert_eq!(plan.rows[CHART].target, "");
        assert_eq!(plan.rows[CF].target, "A1:B3");
        assert_eq!(plan.rows[TABLE].target, "A1:B3");

        let mut hidden_col = blank();
        set_values(&mut hidden_col, "A1", json!([["Region", "Sales"], ["East", 10], ["West", 20]]));
        assert!(hidden_col.execute("home.hideColumns", json!({ "cols": "B:B" })).is_ok());
        select(&mut hidden_col, "A1:B3");
        let plan = build_plan(hidden_col);
        for row in &plan.rows {
            assert_eq!(row.reason, Some(R_HIDDEN));
        }
        assert_eq!(plan.rows[SUM].target, "");
        assert_eq!(plan.rows[CHART].target, "");
        assert_eq!(plan.rows[CF].target, "A1:B3");
        assert_eq!(plan.rows[TABLE].target, "A1:B3");
    }

    #[test]
    fn gate_rejects_filtered_rows() {
        let mut session = blank();
        set_values(&mut session, "A1", json!([["Key", "Value"], ["keep", 1], ["drop", 2], ["keep", 3]]));
        assert!(session.execute("data.filter", json!({ "range": "A1:B4" })).is_ok());
        assert!(session.execute("data.filterBy", json!({ "column": "A", "values": ["keep"] })).is_ok());
        select(&mut session, "A1:B4");
        let plan = build_plan(session);
        for row in &plan.rows {
            assert_eq!(row.reason, Some(R_HIDDEN));
        }
        assert_eq!(plan.rows[SUM].target, "");
        assert_eq!(plan.rows[CHART].target, "");
        assert_eq!(plan.rows[CF].target, "A1:B4");
        assert_eq!(plan.rows[TABLE].target, "A1:B4");
    }

    #[test]
    fn gate_rejects_legacy_arrays_and_spills() {
        let mut array = blank();
        set_values(&mut array, "A1", json!([[1, 2], [3, 4]]));
        select(&mut array, "A1:B2");
        assert!(array.execute("cell.set", json!({ "cell": "A1", "input": "=1", "array": true })).is_ok());
        select(&mut array, "B2:C3");
        let plan = build_plan(array);
        for row in &plan.rows {
            assert_eq!(row.reason, Some(R_ARRAY));
        }
        assert_eq!(plan.rows[SUM].target, "");
        assert_eq!(plan.rows[CHART].target, "");
        assert_eq!(plan.rows[CF].target, "B2:C3");
        assert_eq!(plan.rows[TABLE].target, "B2:C3");

        let mut spill = blank();
        assert!(spill.execute("cell.set", json!({ "cell": "D1", "input": "=SEQUENCE(2)" })).is_ok());
        select(&mut spill, "D1:D2");
        let plan = build_plan(spill);
        for row in &plan.rows {
            assert_eq!(row.reason, Some(R_ARRAY));
        }
        assert_eq!(plan.rows[SUM].target, "");
        assert_eq!(plan.rows[CHART].target, "");
        assert_eq!(plan.rows[CF].target, "D1:D2");
        assert_eq!(plan.rows[TABLE].target, "D1:D2");
    }

    #[test]
    fn a_selection_inside_a_table_blocks_only_the_table_row() {
        let mut session = blank();
        set_values(&mut session, "A1", json!([["Region", "Sales"], [10, 20], [15, 25]]));
        select(&mut session, "A1:B3");
        assert!(session.execute("insert.table", json!({ "range": "A1:B3", "header": true })).is_ok());
        select(&mut session, "A1:B3");
        let plan = build_plan(session);
        assert_eq!(plan.rows[TABLE].target, "A1:B3");
        assert_eq!(plan.rows[TABLE].reason, Some(R_TABLE_CONFLICT));
        assert_eq!(plan.rows[SUM].target, "A4:B4");
        assert_eq!(plan.rows[SUM].reason, None);
        assert_eq!(plan.rows[CF].target, "A1:B3");
        assert_eq!(plan.rows[CF].reason, None);
    }

    #[test]
    fn revision_change_invalidates_the_generation() {
        let mut app = SheetApp::new(mixed(), Default::default());
        let ctx = egui::Context::default();
        let first = cached(&ctx, &app);
        assert!(app.session.execute("cell.set", json!({ "cell": "A1", "input": "Asia" })).is_ok());
        let second = cached(&ctx, &app);
        assert_ne!(first.revision, second.revision);
        assert!(!first.same_generation(&second));
        assert_ne!(first, second);
    }

    #[test]
    fn switching_the_active_sheet_invalidates_the_generation() {
        let mut app = SheetApp::new(mixed(), Default::default());
        let ctx = egui::Context::default();
        assert!(app.session.execute("home.insertSheet", json!({})).is_ok());
        assert!(app.session.execute("sheet.activate", json!({ "sheet": 0 })).is_ok());
        let first = cached(&ctx, &app);
        let revision = app.session.active().map(|document| document.revision);
        assert!(app.session.execute("sheet.activate", json!({ "sheet": 1 })).is_ok());
        let second = cached(&ctx, &app);
        assert_eq!(app.session.active().map(|document| document.revision), revision);
        assert_ne!(first.active_sheet, second.active_sheet);
        assert!(!first.same_generation(&second));
    }

    #[test]
    fn cache_reuses_one_generation_and_survives_unrelated_reads() {
        let mut app = SheetApp::new(mixed(), Default::default());
        let ctx = egui::Context::default();
        let before_stamp = document_stamp(&app);
        let before_selection = app.session.active().map(|document| document.selection.clone());
        let before_wb = workbook_arc(&app);
        let before_count = sheet_strong_count(&app);

        let first = cached(&ctx, &app);
        let again = cached(&ctx, &app);
        assert_eq!(first, again);
        assert!(first.same_generation(&again));
        let clone = first.clone();
        assert_eq!(clone, first);
        assert_eq!(document_stamp(&app), before_stamp);
        assert_eq!(app.session.active().map(|document| document.selection.clone()), before_selection);
        let after_wb = workbook_arc(&app);
        assert!(matches!((before_wb.as_ref(), after_wb.as_ref()), (Some(left), Some(right)) if Arc::ptr_eq(left, right)));
        assert!(matches!((before_count, sheet_strong_count(&app)), (Some(before), Some(now)) if now == before + 1));

        assert!(app.session.execute("selection.set", json!({ "range": "A1:B3" })).is_ok());
        let moved = cached(&ctx, &app);
        assert!(!first.same_generation(&moved));
        assert_ne!(first, moved);
        assert_eq!(moved.rows[SUM].target, "A4:B4");
        assert_eq!(document_stamp(&app).map(|stamp| stamp.0), before_stamp.map(|stamp| stamp.0));
    }

    #[test]
    fn clear_releases_the_sheet_and_forces_a_new_generation() {
        let app = SheetApp::new(mixed(), Default::default());
        let ctx = egui::Context::default();
        let before = sheet_strong_count(&app);
        let first = cached(&ctx, &app);
        let cached_count = sheet_strong_count(&app);
        assert!(matches!((before, cached_count), (Some(before), Some(now)) if now == before + 1));
        clear(&ctx);
        assert_eq!(sheet_strong_count(&app), before);
        let second = cached(&ctx, &app);
        assert!(!first.same_generation(&second));
        assert_ne!(first, second);
        clear(&ctx);
        assert_eq!(sheet_strong_count(&app), before);
    }

    #[test]
    fn closing_forget_clears_quick_but_an_e1_cache_miss_does_not() {
        let app = SheetApp::new(mixed(), Default::default());
        let ctx = egui::Context::default();
        let first = cached(&ctx, &app);
        let _fit = crate::command_fit::cached(&app.session, &ctx);
        let after_e1_miss = cached(&ctx, &app);
        assert!(first.same_generation(&after_e1_miss));

        crate::command_fit::forget(&ctx);
        let after_close = cached(&ctx, &app);
        assert!(!first.same_generation(&after_close));
        assert_ne!(first, after_close);
    }

    #[test]
    fn no_document_is_all_unavailable_with_empty_targets() {
        let app = SheetApp::new(Session::new(), Default::default());
        let ctx = egui::Context::default();
        let plan = cached(&ctx, &app);
        for row in &plan.rows {
            assert_eq!(row.target, "");
            assert_eq!(row.reason, Some(R_NO_WORKBOOK));
        }
    }

    #[test]
    fn e1_gate_agrees_for_the_supported_families() {
        let session = mixed();
        let fit = crate::command_fit::evaluate(&session);
        assert!(fit.is_applicable("formulas.autoSum"));
        assert!(fit.is_applicable("home.conditionalFormat"));
        assert!(fit.is_applicable("insert.table"));
        let evaluated = build_plan(session);
        assert_eq!(evaluated.rows[SUM].reason, None);
        assert_eq!(evaluated.rows[CF].reason, None);
        assert_eq!(evaluated.rows[TABLE].reason, None);
    }

    #[test]
    #[ignore = "manual timing: run with --ignored --nocapture; numbers belong in the e2b-work evidence"]
    fn timing_quick_cached_cold_and_hot_50k_and_long_row() {
        fn timed(label: &str, session: Session, cold_runs: usize, hot_runs: usize) {
            let app = SheetApp::new(session, Default::default());
            let ctx = egui::Context::default();
            let mut cold_ms: Vec<f64> = Vec::new();
            let mut warm = None;
            for _ in 0..cold_runs {
                clear(&ctx);
                let start = std::time::Instant::now();
                let plan = cached(&ctx, &app);
                cold_ms.push(start.elapsed().as_secs_f64() * 1000.0);
                warm = Some(plan);
            }
            let warm = warm.expect("at least one cold run");
            let start = std::time::Instant::now();
            for _ in 0..hot_runs {
                let plan = cached(&ctx, &app);
                assert!(plan.same_generation(&warm), "hot runs reuse the cached generation");
            }
            let hot_ms = start.elapsed().as_secs_f64() * 1000.0 / hot_runs as f64;
            let cold_avg = cold_ms.iter().sum::<f64>() / cold_ms.len() as f64;
            let cold_min = cold_ms.iter().cloned().fold(f64::INFINITY, f64::min);
            let cold_max = cold_ms.iter().cloned().fold(0.0f64, f64::max);
            println!(
                "E2B_TIMING {label} cold_runs={cold_runs} cold_avg_ms={cold_avg:.3} cold_min_ms={cold_min:.3} cold_max_ms={cold_max:.3} hot_runs={hot_runs} hot_avg_ms={hot_ms:.3}"
            );
        }
        let mut big = blank();
        let row: Vec<Json> = (0..250).map(|_| json!(1)).collect();
        let values: Vec<Json> = (0..200).map(|_| Json::Array(row.clone())).collect();
        set_values(&mut big, "A1", Json::Array(values));
        select(&mut big, "A1:IP200");
        timed("cells_50000_200x250", big, 3, 20);
        let mut long_row = blank();
        let values: Vec<Json> = (0..16_383).map(|_| json!(1)).collect();
        set_values(&mut long_row, "A1", json!([values]));
        select(&mut long_row, "A1:XFC1");
        timed("long_row_16383", long_row, 3, 20);
    }

    #[test]
    fn sparkline_row_applies_to_a_single_row_of_constants_with_a_free_right_neighbour() {
        let mut session = blank();
        set_values(&mut session, "B2", json!([[1, 2, 3, 4]]));
        select(&mut session, "B2:E2");
        let plan = build_plan(session);
        assert_eq!(plan.sparkline.target, "F2");
        assert_eq!(plan.sparkline.reason, None);
    }

    #[test]
    fn sparkline_row_refuses_formula_sources_even_when_they_compute_numbers() {
        let mut session = blank();
        set_values(&mut session, "B2", json!([["=1+1", 2, 3, 4]]));
        select(&mut session, "B2:E2");
        let plan = build_plan(session);
        assert_eq!(plan.sparkline.reason, Some(R_SPARK_FORMULA));
    }

    #[test]
    fn sparkline_row_refuses_an_occupied_target() {
        let mut session = blank();
        set_values(&mut session, "B2", json!([[1, 2, 3, 4]]));
        set_values(&mut session, "F2", json!([[99]]));
        select(&mut session, "B2:E2");
        let plan = build_plan(session);
        assert_eq!(plan.sparkline.reason, Some(R_SPARK_TARGET_VALUE));
    }

    #[test]
    fn sparkline_row_refuses_a_target_formula_whose_cached_value_is_empty() {
        let mut session = blank();
        set_values(&mut session, "B2", json!([[1, 2, 3, 4]]));
        select(&mut session, "B2:E2");
        {
            let doc = session.doc_mut().expect("document");
            let idx = doc.wb.active_sheet;
            let wb = Arc::make_mut(&mut doc.wb);
            let sheet = Arc::make_mut(&mut wb.sheets[idx]);
            sheet.set_cell(
                CellRef::new(1, 5),
                cella_engine::model::Cell { formula: Some(Arc::new(cella_engine::model::Formula::new("\"\""))), ..Default::default() },
            );
            assert_eq!(sheet.value(CellRef::new(1, 5)), Value::Empty, "the fixture formula has no cached value yet");
        }
        let plan = build_plan(session);
        assert_eq!(plan.sparkline.reason, Some(R_SPARK_TARGET_VALUE));
    }

    #[test]
    fn sparkline_row_refuses_malformed_ranges_without_walking_them() {
        let mut session = blank();
        set_values(&mut session, "B2", json!([[1, 2, 3, 4]]));
        let doc = session.active().expect("document");
        let sheet = doc.wb.active().expect("sheet");
        let reversed_cols = RangeRef { start: CellRef::new(1, 3), end: CellRef::new(1, 1) };
        assert_eq!(sparkline_row(sheet, reversed_cols).reason, Some(R_SPARK_SHAPE));
        let reversed_rows = RangeRef { start: CellRef::new(3, 1), end: CellRef::new(1, 4) };
        assert_eq!(sparkline_row(sheet, reversed_rows).reason, Some(R_SPARK_SHAPE));
        let past_last_row = RangeRef { start: CellRef::new(MAX_ROWS, 0), end: CellRef::new(MAX_ROWS, 3) };
        assert_eq!(sparkline_row(sheet, past_last_row).reason, Some(R_SPARK_SHAPE));
    }

    #[test]
    fn sparkline_recheck_recomputes_from_live_state() {
        let mut session = blank();
        set_values(&mut session, "B2", json!([[1, 2, 3, 4]]));
        select(&mut session, "B2:E2");
        assert_eq!(sparkline_recheck(&session), Some(("B2:E2".to_string(), "F2".to_string())));
        set_values(&mut session, "F2", json!([[99]]));
        assert_eq!(sparkline_recheck(&session), None);
        let mut session = blank();
        set_values(&mut session, "B2", json!([["=1+1", 2, 3, 4]]));
        select(&mut session, "B2:E2");
        assert_eq!(sparkline_recheck(&session), None);
    }
}
