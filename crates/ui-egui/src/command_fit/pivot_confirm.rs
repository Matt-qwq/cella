//! One-shot pivot confirmation credential for the Quick Analysis pivot row.
//! Prepared once at preview time and consumed exactly once on confirmation,
//! which revalidates against the live session before dispatching
//! `insert.pivotTable` a single time. A successful confirm clears the F4
//! slot unconditionally (see `confirm`), so the typed confirmation can
//! never be repeated with F4 or fall back to an older action.
//!
//! Changes from v1 per static review: the consumable plan/preview no longer
//! derive `Clone`; confirmation dispatches through `SheetApp::app.run`
//! (synchronous `Result<Json, String>`, checked) instead of `session.execute`
//! or `run_or_alert` (whose slow-command queue would lose the result);
//! the sum field is pinned with the engine's explicit `{"field", "func":
//! "sum"}` object; header validation refuses case-insensitive conflicts,
//! over-long headers and over-wide sources, and field names must match the
//! trimmed header exactly (the engine would otherwise normalise case).
//!
//! Adapter patch still required in `quick.rs`: `Gate` and `gate` become
//! `pub(super)`. Apply order in the E2h copy (quick visibility already
//! applied there): F4 behaviour-red on the E2g version, then this file,
//! then green plus neighbour regressions.

use std::sync::Arc;

use cella_engine::core::{CellRef, RangeRef, Value};
use cella_engine::model::Sheet;
use cella_engine::{Selection, Session};
use serde_json::{Value as Json, json};

use super::quick::{Gate, gate};
use crate::SheetApp;

const MAX_COLUMNS: u32 = 512;
const MAX_HEADER_CHARS: usize = 128;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Deny {
    Gate(&'static str),
    TooSmall,
    TooLarge,
    EmptyField,
    DuplicateField,
    BlankHeader,
    HeaderTooLong,
    DuplicateHeader,
    UnknownField(String),
    NonNumericSum,
    NoData,
    NoDocument,
    StaleDocument,
    StaleSheet,
    StaleRevision,
    StaleSelection,
    AlreadyConsumed,
    Engine(String),
}

// No Clone: a preview is a one-shot credential, never copied.
#[derive(Debug)]
pub struct PivotPreview {
    doc_uid: u64,
    revision: u64,
    sheet_index: usize,
    sheet_name: String,
    sheet: Arc<Sheet>,
    selection: Selection,
    source: RangeRef,
    row_field: String,
    sum_field: String,
}

impl PivotPreview {
    pub fn doc_uid(&self) -> u64 {
        self.doc_uid
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn source_a1(&self) -> String {
        self.source.a1()
    }
    pub fn row_field(&self) -> &str {
        &self.row_field
    }
    pub fn sum_field(&self) -> &str {
        &self.sum_field
    }
}

// No Clone: `confirm` consumes the credential held inside.
#[derive(Debug)]
pub struct PivotConfirmPlan {
    preview: Option<PivotPreview>,
}

impl PivotConfirmPlan {
    pub fn preview(&self) -> Option<&PivotPreview> {
        self.preview.as_ref()
    }

    /// Consumes the credential, revalidates against the live app session,
    /// then dispatches exactly once through `SheetApp::run` and checks its
    /// result. The source is the bare range text of the previewed selection:
    /// revalidation has just proved the active sheet is the previewed one,
    /// so no table name (ambiguous) and no sheet quoting is involved. The
    /// engine stores it sheet-qualified. Never passes `replace`.
    pub fn confirm(&mut self, app: &mut SheetApp) -> Result<Json, Deny> {
        let preview = self.preview.take().ok_or(Deny::AlreadyConsumed)?;
        revalidate(&app.session, &preview)?;
        let result = app
            .run(
                "insert.pivotTable",
                json!({"source": preview.source.a1(), "rows": [preview.row_field], "values": [{"field": preview.sum_field, "func": "sum"}]}),
            )
            .map_err(Deny::Engine)?;
        // A successful typed confirmation is one-shot: clear the F4 slot
        // unconditionally. Today app.run has just stored this dispatch
        // there; if the command ever stops being F4-repeatable, clearing
        // still prevents falling back to an older action. On failure the
        // `?` above returns first, so the previous repeat stays intact.
        // Nothing can store a newer action in between: this dispatch is
        // synchronous and the engine command runs no nested app dispatch.
        // Ordinary direct app.run dispatches keep their F4 behaviour.
        app.last_action = None;
        Ok(result)
    }
}

pub fn prepare_pivot_confirm(session: &Session, row_field: &str, sum_field: &str) -> Result<PivotConfirmPlan, Deny> {
    let document = session.active().ok_or(Deny::NoDocument)?;
    let sheet_arc = document.wb.sheets.get(document.wb.active_sheet).ok_or(Deny::NoDocument)?;
    let sheet: &Sheet = sheet_arc;
    let source = gate_range(document, sheet)?;
    if source.height() < 2 || source.width() < 2 {
        return Err(Deny::TooSmall);
    }
    if source.width() > MAX_COLUMNS {
        return Err(Deny::TooLarge);
    }
    let (row_field, sum_field) = validate_fields(sheet, source, row_field, sum_field)?;
    Ok(PivotConfirmPlan {
        preview: Some(PivotPreview {
            doc_uid: document.uid,
            revision: document.revision,
            sheet_index: document.wb.active_sheet,
            sheet_name: sheet.name.clone(),
            sheet: Arc::clone(sheet_arc),
            selection: document.selection.clone(),
            source,
            row_field,
            sum_field,
        }),
    })
}

fn gate_range(document: &cella_engine::DocState, sheet: &Sheet) -> Result<RangeRef, Deny> {
    match gate(document, sheet, &document.selection) {
        Gate::Ready(range) => Ok(range),
        Gate::Disabled(reason) => Err(Deny::Gate(reason)),
    }
}

fn revalidate(session: &Session, preview: &PivotPreview) -> Result<(), Deny> {
    // Order matters (proof review): uid, then sheet index, then the live
    // gate, then revision, then the full selection, and only last the sheet
    // Arc identity — an ordinary data edit replaces the sheet Arc, so
    // checking it early would misreport a data change as a sheet switch,
    // and a protection toggle bumps revision, so the gate must run first.
    let document = session.active().ok_or(Deny::NoDocument)?;
    if document.uid != preview.doc_uid {
        return Err(Deny::StaleDocument);
    }
    if document.wb.active_sheet != preview.sheet_index {
        return Err(Deny::StaleSheet);
    }
    let sheet_arc = document.wb.sheets.get(document.wb.active_sheet).ok_or(Deny::StaleSheet)?;
    let sheet: &Sheet = sheet_arc;
    let source = gate_range(document, sheet)?;
    if document.revision != preview.revision {
        return Err(Deny::StaleRevision);
    }
    if document.selection != preview.selection {
        return Err(Deny::StaleSelection);
    }
    if source != preview.source {
        return Err(Deny::StaleSelection);
    }
    if sheet_arc.name != preview.sheet_name || !Arc::ptr_eq(sheet_arc, &preview.sheet) {
        return Err(Deny::StaleSheet);
    }
    validate_fields(sheet, source, &preview.row_field, &preview.sum_field)?;
    Ok(())
}

fn validate_fields(sheet: &Sheet, range: RangeRef, row_field: &str, sum_field: &str) -> Result<(String, String), Deny> {
    let row = row_field.trim();
    let sum = sum_field.trim();
    if row.is_empty() || sum.is_empty() {
        return Err(Deny::EmptyField);
    }
    if row == sum {
        return Err(Deny::DuplicateField);
    }
    // Bounded by the gate's 50k-cell budget and MAX_COLUMNS above.
    let headers: Vec<String> =
        (range.start.col..=range.end.col).map(|c| sheet.value(CellRef::new(range.start.row, c)).display().trim().to_string()).collect();
    if headers.iter().any(|h| h.is_empty()) {
        return Err(Deny::BlankHeader);
    }
    if headers.iter().any(|h| h.chars().count() > MAX_HEADER_CHARS) {
        return Err(Deny::HeaderTooLong);
    }
    // Case-insensitive conflicts: the engine matches and normalises field
    // names case-insensitively, so two headers differing only by case (or a
    // field whose case differs from the header) are ambiguous here.
    let mut seen = std::collections::HashSet::new();
    if headers.iter().any(|h| !seen.insert(h.to_lowercase())) {
        return Err(Deny::DuplicateHeader);
    }
    let col_of = |name: &str| -> Result<u32, Deny> {
        let hits: Vec<u32> = headers.iter().enumerate().filter(|(_, h)| h.as_str() == name).map(|(i, _)| range.start.col + i as u32).collect();
        match hits.as_slice() {
            [only] => Ok(*only),
            _ => Err(Deny::UnknownField(name.to_string())),
        }
    };
    let row_col = col_of(row)?;
    let sum_col = col_of(sum)?;
    if row_col == sum_col {
        return Err(Deny::DuplicateField);
    }
    let mut numbers = 0usize;
    for r in (range.start.row + 1)..=range.end.row {
        match sheet.value(CellRef::new(r, sum_col)) {
            Value::Empty => {}
            Value::Number(n) if n.is_finite() => numbers += 1,
            _ => return Err(Deny::NonNumericSum),
        }
    }
    if numbers == 0 {
        return Err(Deny::NoData);
    }
    Ok((row.to_string(), sum.to_string()))
}
