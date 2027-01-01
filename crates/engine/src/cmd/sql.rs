//! SQL over the sheets: a query written against the workbook, answered by the data model's engine.
//!
//! The point is the operations a formula makes awkward — a join, a group-and-rank, a pivot by hand —
//! written the way people already write them, and short enough for an agent to edit. Every sheet's
//! used range is a table named after the sheet; named ranges and explicit ranges can be added with
//! `tables`, and the first row of a range is its header unless `header` is false.

use cella_core::{RangeRef, Value, split_sheet};
use serde_json::{Map, Value as Json, json};

const SQL_CMD: &str = "data.sqlQuery";

use super::*;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(
            "data.sqlQuery",
            "SQL",
            ["Data", "Data Tools"],
            None,
            "{sql, tables?: {name: range}, header?: bool = true, to?: sheet (created if missing), at?: \"A1\"} -> {sheet, at, rows, columns, width, preview (first 20 rows), skipped?, saved?}",
            has_doc,
            sql_query
        ),
        cmd!(
            "data.sqlSave",
            "Save SQL Query",
            ["Data", "Queries & Connections"],
            None,
            "{name, sql, tables?: {name: range}, header?: bool = true, to?, at?} -> {name, saved: true, updated, bound, sheet, at, rows, cols} — saves or updates the query definition without running it, writing cells, creating a sheet or saving the workbook file; a new query is a definition only (rows=0) until written",
            has_doc,
            sql_save
        ),
        cmd!(
            "data.sqlStar",
            "Star SQL Query",
            ["Data", "Queries & Connections"],
            None,
            "{name, starred?: bool} -> {name, starred} — marks or unmarks a saved query as a favorite (toggles when starred is omitted); does not copy the definition or create a second task",
            has_doc,
            sql_star
        ),
        cmd!(
            "data.sqlRename",
            "Rename SQL Query",
            ["Data", "Queries & Connections"],
            None,
            "{name, newName} -> {name, previous} — renames the definition; its target, result and favorite mark stay",
            has_doc,
            sql_rename
        ),
        cmd!(
            "data.sqlDelete",
            "Delete SQL Query",
            ["Data", "Queries & Connections"],
            None,
            "{name} -> {deleted, keptResult: true} — removes the definition only; result cells stay on the sheet and undo restores the definition",
            has_doc,
            sql_delete
        ),
        cmd!(
            "data.sqlDuplicate",
            "Duplicate SQL Query",
            ["Data", "Queries & Connections"],
            None,
            "{name, newName?} -> {name, source} — copies the definition as a new query without a result area (unbound), so two queries never write the same region",
            has_doc,
            sql_duplicate
        ),
        cmd!(
            query "data.sqlHistory",
            "SQL History",
            ["Data", "Queries & Connections"],
            None,
            "{clear?: bool} -> {history: [{sql, tables, header, status, elapsedMs, rows, atMs}], count, bytes} — this session's recent runs for this workbook, newest first (max 50); clear: true empties it",
            has_doc,
            sql_history
        ),
        cmd!(
            query "data.sqlHistoryRecord",
            "Record SQL Run",
            ["Data", "Queries & Connections"],
            None,
            "{sql, tables?, header?, status: ok|failed|cancelled, elapsedMs?, rows?} -> {recorded, omitted, count, bytes} — records a run in the session history; oversized statements are reported as omitted, never truncated",
            has_doc,
            sql_history_record
        ),
        cmd!(
            "data.sqlRefresh",
            "Refresh SQL",
            ["Data", "Queries & Connections"],
            None,
            "{name?: a saved query; empty refreshes every one} -> {refreshed, errors, queries}",
            has_doc,
            sql_refresh
        ),
        cmd!(
            query "data.sqlList",
            "SQL Queries",
            ["Data", "Queries & Connections"],
            None,
            "{} -> {queries: [{name, sql, sheet, at}]}",
            has_doc,
            sql_list
        ),
        cmd!(
            query "data.sqlPreview",
            "Preview SQL",
            ["Data", "Queries & Connections"],
            None,
            "{sql, tables?: {name: range}, header?: bool = true} -> {id, columns, rows, width, values (first 200 rows), hasMore, elapsedMs, skipped?} — read-only: writes no cell, creates no recipe, no undo step",
            has_doc,
            sql_preview
        ),
        cmd!(
            query "data.sqlPreviewPage",
            "SQL Preview Page",
            ["Data", "Queries & Connections"],
            None,
            "{id, offset? = 0, rows? = 200 (max 200), colOffset? = 0, colCount? = 64 (max 64), sortColumn?, descending? = false} -> {values, columns, offset, rowCount, totalRows, hasMore, stale, sorted} — one page of a stored preview; sorting is a stable full-result preview view with blanks last",
            has_doc,
            sql_preview_page
        ),
        cmd!(
            "data.sqlWriteResult",
            "Write SQL Result",
            ["Data", "Queries & Connections"],
            None,
            "{id, to? = \"Query\", at? = \"A1\", name?} -> {sheet, at, rows, width, columns, range, saved?} — writes the whole stored preview as one undo step; refuses a stale preview, protected cells, merges, arrays and overlaps",
            has_doc,
            sql_write_result
        ),
        cmd!(
            query "data.sqlTables",
            "SQL Tables",
            ["Data", "Queries & Connections"],
            None,
            "{header?: bool = true} -> {tables: [{name, state: ready|empty|tooLarge, range?, cells?, columns?, limit?, hint?}]}",
            has_doc,
            sql_tables
        ),
    ]
}

/// One table to load: its name, its column names, its rows and where they came from.
struct Source {
    name: String,
    columns: Vec<String>,
    rows: Vec<Vec<Value>>,
    sheet: usize,
    range: RangeRef,
}

/// The most rows one preview page request may return.
pub const SQL_PREVIEW_PAGE_ROWS: usize = 200;
/// The most columns one preview page request may return.
pub const SQL_PREVIEW_PAGE_COLS: usize = 64;
/// The most cells one preview result may hold in memory (1M: a 100,000 × 8 answer fits). A larger
/// answer is refused with a hint to add LIMIT; nothing is silently truncated. The old explicit
/// write commands keep the backend's own 4M-cell limit.
pub const SQL_PREVIEW_MAX_CELLS: u64 = 1_000_000;
/// The most preview results kept per workbook, newest last; the oldest is evicted first.
pub const SQL_PREVIEW_KEEP: usize = 8;

/// The most SQL run history entries kept per workbook.
pub const SQL_HISTORY_MAX: usize = 50;
/// The most total bytes of SQL text and source mappings the history keeps.
pub const SQL_HISTORY_MAX_BYTES: usize = 256 * 1024;
/// The longest statement recorded: a larger statement is reported as not recorded, never
/// silently truncated and then presented as the executed query.
pub const SQL_HISTORY_MAX_SQL_CHARS: usize = 8_000;

/// One SQL run in this session's per-workbook history. No result data and no raw exception text.
#[derive(Clone, Debug, PartialEq)]
pub struct SqlHistoryEntry {
    pub sql: String,
    pub tables: Vec<(String, String)>,
    pub header: bool,
    pub status: String,
    pub elapsed_ms: f64,
    pub rows: Option<u64>,
    pub at_ms: u64,
}

fn now_epoch_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis().min(u64::MAX as u128) as u64).unwrap_or(0)
}

fn history_bytes(history: &[SqlHistoryEntry]) -> usize {
    history.iter().map(|e| e.sql.len() + e.tables.iter().map(|(k, v)| k.len() + v.len() + 4).sum::<usize>()).sum()
}

/// Trims the history to its count and byte limits, oldest first (the newest is always kept).
fn trim_history(history: &mut Vec<SqlHistoryEntry>) {
    while history.len() > SQL_HISTORY_MAX || (history.len() > 1 && history_bytes(history) > SQL_HISTORY_MAX_BYTES) {
        history.remove(0);
    }
}

/// Records one run in the document's history: consecutive identical SQL+source+header entries
/// collapse into the newest one. An oversized statement is reported as omitted, never truncated.
/// Returns (recorded, omitted).
fn record_history(
    doc: &mut DocState,
    sql: &str,
    tables: &[(String, String)],
    header: bool,
    status: &str,
    elapsed_ms: f64,
    rows: Option<u64>,
) -> (bool, bool) {
    if sql.chars().count() > SQL_HISTORY_MAX_SQL_CHARS {
        return (false, true);
    }
    let entry = SqlHistoryEntry {
        sql: sql.to_string(),
        tables: tables.to_vec(),
        header,
        status: status.to_string(),
        elapsed_ms,
        rows,
        at_ms: now_epoch_ms(),
    };
    if let Some(last) = doc.sql_history.last_mut()
        && last.sql == entry.sql
        && last.tables == entry.tables
        && last.header == entry.header
    {
        *last = entry;
    } else {
        doc.sql_history.push(entry);
    }
    trim_history(&mut doc.sql_history);
    (true, false)
}

/// One preview result held in memory for a document: the full answer, pageable and sortable by
/// view, and the recipe/metrics needed to write it or mark it stale.
#[derive(Clone, Debug)]
pub struct SqlPreviewResult {
    pub id: u64,
    /// The document revision when the query ran. A later edit makes the result stale for writing.
    pub revision: u64,
    pub sql: String,
    pub tables: Vec<(String, String)>,
    pub header: bool,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Value>>,
    pub skipped: Vec<Json>,
    pub elapsed_ms: f64,
    /// Where each loaded source came from, for the write-time source-overlap check.
    pub source_meta: Vec<(String, usize, RangeRef)>,
    /// The identifiers the SQL names, so only sources it actually reads block a write.
    pub referenced: Vec<String>,
    /// A cached full-result sort order: (column, descending, row indices).
    pub order: Option<(usize, bool, Vec<usize>)>,
}

/// What a background preview task produced.
#[derive(Clone, Debug)]
pub struct PreviewOutcome {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Value>>,
    pub skipped: Vec<Json>,
    pub elapsed_ms: f64,
    pub source_meta: Vec<(String, usize, RangeRef)>,
    pub referenced: Vec<String>,
}

/// The stage a running preview task is in.
#[derive(Clone, Debug, PartialEq)]
pub enum PreviewStage {
    Preparing,
    /// Reading a source's cells: (sources done, sources total).
    Loading {
        done: usize,
        total: usize,
    },
    /// Loading the engine tables and/or running the query.
    Running,
    Done,
}

/// The live state of a preview task, polled by the interface each frame.
#[derive(Clone, Debug)]
pub struct PreviewStatus {
    pub stage: PreviewStage,
    pub elapsed_ms: f64,
}

/// The answer of one poll of a preview task.
#[derive(Clone, Debug)]
pub enum PreviewPoll {
    Running(PreviewStatus),
    Ready(PreviewOutcome),
    Cancelled,
    Failed(String),
}

enum TaskOutcome {
    Ready(PreviewOutcome),
    Cancelled,
    Failed(String),
}

struct PreviewShared {
    stage: PreviewStage,
    started: std::time::Instant,
    outcome: Option<TaskOutcome>,
}

/// A background SQL preview task. It owns an immutable workbook snapshot and a sandboxed engine;
/// the mutable session and the UI are never touched off the main thread. Poll [`PreviewHandle::poll`]
/// each frame; cancelling interrupts the engine and stops source loading at the next row.
pub struct PreviewHandle {
    cancel: cella_sql::Cancellation,
    shared: std::sync::Arc<std::sync::Mutex<PreviewShared>>,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl PreviewHandle {
    /// Starts a preview task over an immutable snapshot of the workbook.
    pub fn start(wb: std::sync::Arc<cella_model::Workbook>, sql: String, tables: Option<Json>, header: bool) -> PreviewHandle {
        PreviewHandle::start_cancellable(wb, sql, tables, header, cella_sql::Cancellation::new())
    }

    /// Starts a preview task with a caller-held cancellation shared with another watcher; the
    /// caller may cancel it before the worker starts, in which case it finishes as cancelled
    /// without loading or running anything.
    pub fn start_cancellable(
        wb: std::sync::Arc<cella_model::Workbook>,
        sql: String,
        tables: Option<Json>,
        header: bool,
        cancel: cella_sql::Cancellation,
    ) -> PreviewHandle {
        let shared = std::sync::Arc::new(std::sync::Mutex::new(PreviewShared {
            stage: PreviewStage::Preparing,
            started: std::time::Instant::now(),
            outcome: None,
        }));
        let worker_cancel = cancel.clone();
        let worker_shared = shared.clone();
        let worker = std::thread::Builder::new().name("cella-sql-preview".into()).spawn(move || {
            let result = run_preview_task(wb.as_ref(), &sql, tables.as_ref(), header, &worker_cancel, &worker_shared);
            let outcome = match result {
                Ok(outcome) => TaskOutcome::Ready(outcome),
                Err(f) => {
                    if f.code == "cancelled" || worker_cancel.is_cancelled() {
                        TaskOutcome::Cancelled
                    } else {
                        TaskOutcome::Failed(f.msg)
                    }
                }
            };
            let mut state = match worker_shared.lock() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            state.stage = PreviewStage::Done;
            state.outcome = Some(outcome);
        });
        let handle = PreviewHandle { cancel, shared, worker: worker.ok() };
        if handle.worker.is_none() {
            let mut state = match handle.shared.lock() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            state.stage = PreviewStage::Done;
            state.outcome = Some(TaskOutcome::Failed("could not start a background preview task".into()));
        }
        handle
    }

    /// Requests cancellation; the engine query is interrupted.
    pub fn cancel(&self) {
        self.cancel.cancel();
    }

    /// Whether cancellation was requested.
    pub fn is_cancelled(&self) -> bool {
        self.cancel.is_cancelled()
    }

    /// Polls the task. A terminal answer takes the outcome and joins the worker thread, so once
    /// this returns `Ready`, `Cancelled` or `Failed` no background work remains for it.
    pub fn poll(&mut self) -> PreviewPoll {
        let mut state = match self.shared.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        if let Some(outcome) = state.outcome.take() {
            drop(state);
            if let Some(worker) = self.worker.take() {
                let _ = worker.join();
            }
            return match outcome {
                TaskOutcome::Ready(o) => PreviewPoll::Ready(o),
                TaskOutcome::Cancelled => PreviewPoll::Cancelled,
                TaskOutcome::Failed(m) => PreviewPoll::Failed(m),
            };
        }
        PreviewPoll::Running(PreviewStatus { stage: state.stage.clone(), elapsed_ms: state.started.elapsed().as_secs_f64() * 1000.0 })
    }
}

impl Drop for PreviewHandle {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

fn set_task_stage(shared: &std::sync::Arc<std::sync::Mutex<PreviewShared>>, stage: PreviewStage) {
    let mut state = match shared.lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    };
    state.stage = stage;
}

/// The worker half of a preview: resolves sources from the snapshot with cancellation, loads them
/// into a sandboxed engine, runs the one read-only statement and returns the answer. It uses the
/// same source resolution and query rules as every other SQL command and writes nothing; sources
/// the statement names are loaded first, with a full-load retry if the reduced set is not enough.
fn run_preview_task(
    wb: &cella_model::Workbook,
    sql: &str,
    tables: Option<&Json>,
    header: bool,
    cancel: &cella_sql::Cancellation,
    shared: &std::sync::Arc<std::sync::Mutex<PreviewShared>>,
) -> std::result::Result<PreviewOutcome, Fail> {
    let started = std::time::Instant::now();
    let referenced = sql_identifiers(sql);
    let safe = on_demand_loading_safe(sql, &referenced);
    let attempt = |only: Option<&[String]>| -> std::result::Result<PreviewOutcome, Fail> {
        let mut progress = |done: usize, total: usize| set_task_stage(shared, PreviewStage::Loading { done, total });
        set_task_stage(shared, PreviewStage::Preparing);
        let (sources, skipped) = load_sources(wb, tables, header, Some(cancel), Some(&mut progress), only)?;
        if cancel.is_cancelled() {
            return Err(Fail::new("cancelled", "the query was cancelled"));
        }
        let mut stage = |stage: PreviewStage| set_task_stage(shared, stage);
        let (result, source_meta) = run_sql_sources(&sources, sql, Some(cancel), Some(&mut stage))?;
        if cancel.is_cancelled() {
            return Err(Fail::new("cancelled", "the query was cancelled"));
        }
        let cells = (result.rows.len() as u64).saturating_mul(result.columns.len() as u64);
        if cells > SQL_PREVIEW_MAX_CELLS {
            return Err(Fail::new(
                "tooBig",
                format!("the answer has {cells} cells, over the {SQL_PREVIEW_MAX_CELLS}-cell preview limit: add LIMIT or narrow the query"),
            ));
        }
        Ok(PreviewOutcome {
            columns: result.columns,
            rows: result.rows,
            skipped,
            elapsed_ms: started.elapsed().as_secs_f64() * 1000.0,
            source_meta,
            referenced: referenced.clone(),
        })
    };
    if safe {
        match attempt(Some(&referenced)) {
            Ok(outcome) => Ok(outcome),
            Err(f) if f.code == "cancelled" || cancel.is_cancelled() => Err(f),
            Err(_) => attempt(None),
        }
    } else {
        attempt(None)
    }
}

/// How values in one column sort: numbers numerically, text by Unicode scalar, booleans false
/// before true, errors and arrays after those; blanks (NULL) always last, in both directions.
/// Equal values keep their original relative order (the sort is stable).
fn compare_for_sort(a: &Value, b: &Value, descending: bool) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    match (a.is_empty(), b.is_empty()) {
        (true, true) => return Ordering::Equal,
        (true, false) => return Ordering::Greater,
        (false, true) => return Ordering::Less,
        (false, false) => {}
    }
    let base = match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.partial_cmp(y).unwrap_or(Ordering::Equal),
        (Value::Text(x), Value::Text(y)) => x.as_ref().cmp(y.as_ref()),
        (Value::Bool(x), Value::Bool(y)) => x.cmp(y),
        (Value::Error(x), Value::Error(y)) => x.as_str().cmp(y.as_str()),
        _ => sort_rank(a).cmp(&sort_rank(b)),
    };
    if descending { base.reverse() } else { base }
}

fn sort_rank(v: &Value) -> u8 {
    match v {
        Value::Number(_) => 0,
        Value::Text(_) => 1,
        Value::Bool(_) => 2,
        Value::Error(_) => 3,
        Value::Array(_) => 4,
        Value::Empty => 5,
    }
}

impl Session {
    /// Pages a stored preview result, as the `data.sqlPreviewPage` command does. The desktop
    /// window calls this directly with a page description while drawing its result table.
    pub fn sql_preview_page_query(&mut self, params: &Json) -> Result<Json> {
        sql_preview_page(self, params)
    }

    /// Stores a completed preview outcome in the document it was computed for and returns its
    /// summary. Older previews are evicted when the per-document cell or count budget is reached.
    pub fn sql_store_preview(
        &mut self,
        doc_uid: u64,
        revision: u64,
        outcome: PreviewOutcome,
        sql: String,
        tables: Vec<(String, String)>,
        header: bool,
    ) -> Result<Json> {
        let Some(doc) = self.docs.iter_mut().find(|d| d.uid == doc_uid) else {
            return Err(EngineError::NoDocument);
        };
        let new_cells = (outcome.rows.len() as u64).saturating_mul(outcome.columns.len() as u64);
        let cells_of =
            |list: &Vec<SqlPreviewResult>| -> u64 { list.iter().map(|r| (r.rows.len() as u64).saturating_mul(r.columns.len() as u64)).sum() };
        while !doc.sql_previews.is_empty()
            && (cells_of(&doc.sql_previews).saturating_add(new_cells) > SQL_PREVIEW_MAX_CELLS || doc.sql_previews.len() >= SQL_PREVIEW_KEEP)
        {
            doc.sql_previews.remove(0);
        }
        let id = doc.next_sql_preview_id;
        doc.next_sql_preview_id = doc.next_sql_preview_id.saturating_add(1);
        let rows = outcome.rows.len();
        let width = outcome.columns.len();
        let summary = json!({
            "id": id, "columns": outcome.columns, "rows": rows, "width": width, "totalRows": rows,
            "elapsedMs": outcome.elapsed_ms, "skipped": outcome.skipped,
            "stale": false,
        });
        let elapsed_ms = outcome.elapsed_ms;
        doc.sql_previews.push(SqlPreviewResult {
            id,
            revision,
            sql: sql.clone(),
            tables: tables.clone(),
            header,
            columns: outcome.columns,
            rows: outcome.rows,
            skipped: outcome.skipped,
            elapsed_ms,
            source_meta: outcome.source_meta,
            referenced: outcome.referenced,
            order: None,
        });
        let _ = record_history(doc, &sql, &tables, header, "ok", elapsed_ms, Some(rows as u64));
        Ok(summary)
    }
}

/// Runs a read-only query synchronously and stores its result as a temporary pageable result:
/// the programmatic/CLI path. The desktop window runs the same task on a worker thread and stores
/// its outcome with [`Session::sql_store_preview`].
fn sql_preview(s: &mut Session, p: &Json) -> Result<Json> {
    let cmd = "data.sqlPreview";
    let sql = str_param(p, "sql").map(str::trim).filter(|t| !t.is_empty()).ok_or_else(|| bad(cmd, "sql holds the query"))?.to_string();
    if !cella_sql::available() {
        return Err(bad(cmd, "this build has no SQL engine: build it with the sql-engine feature"));
    }
    let header = bool_param(p, "header").unwrap_or(true);
    let tables = tables_from(p);
    let snapshot = s.doc()?.wb.clone();
    let started = std::time::Instant::now();
    let core = match run_core(&snapshot, &sql, p.get("tables"), header) {
        Ok(core) => core,
        Err(f) => {
            if let Ok(d) = s.doc_mut() {
                let _ = record_history(d, &sql, &tables, header, "failed", started.elapsed().as_secs_f64() * 1000.0, None);
            }
            return Err(f.into_error(cmd));
        }
    };
    if core.columns.is_empty() {
        if let Ok(d) = s.doc_mut() {
            let _ = record_history(d, &sql, &tables, header, "failed", started.elapsed().as_secs_f64() * 1000.0, None);
        }
        return Err(bad(cmd, "the query returned no columns"));
    }
    let cells = (core.rows.len() as u64).saturating_mul(core.columns.len() as u64);
    if cells > SQL_PREVIEW_MAX_CELLS {
        if let Ok(d) = s.doc_mut() {
            let _ = record_history(d, &sql, &tables, header, "failed", started.elapsed().as_secs_f64() * 1000.0, None);
        }
        return Err(bad(
            cmd,
            format!("the answer has {cells} cells, over the {SQL_PREVIEW_MAX_CELLS}-cell preview limit: add LIMIT or narrow the query"),
        ));
    }
    let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
    let outcome = PreviewOutcome {
        columns: core.columns,
        rows: core.rows,
        skipped: core.skipped,
        elapsed_ms,
        source_meta: core.sources,
        referenced: core.referenced,
    };
    let (uid, rev) = {
        let d = s.doc()?;
        (d.uid, d.revision)
    };
    let mut stored = s.sql_store_preview(uid, rev, outcome, sql, tables, header)?;
    let id = stored["id"].as_u64().unwrap_or(0);
    let page = sql_preview_page(s, &json!({"id": id}))?;
    stored["values"] = page["values"].clone();
    stored["offset"] = page["offset"].clone();
    stored["hasMore"] = page["hasMore"].clone();
    stored["stale"] = page["stale"].clone();
    Ok(stored)
}

/// One page of a temporary preview result. Paging and sorting never re-run the SQL: the full
/// result is held in memory and slices are returned. Request limits: 1–200 rows, 1–64 columns.
/// Sorting is over the whole result, is stable, keeps blanks last and is a preview-only view
/// (writing keeps the SQL result order).
fn sql_preview_page(s: &mut Session, p: &Json) -> Result<Json> {
    let cmd = "data.sqlPreviewPage";
    let id = p.get("id").and_then(Json::as_u64).ok_or_else(|| bad(cmd, "id names a preview result"))?;
    let offset = p.get("offset").and_then(Json::as_u64).unwrap_or(0).min(usize::MAX as u64) as usize;
    let rows_req = p.get("rows").and_then(Json::as_u64).unwrap_or(SQL_PREVIEW_PAGE_ROWS as u64) as usize;
    let col_offset = p.get("colOffset").and_then(Json::as_u64).unwrap_or(0).min(usize::MAX as u64) as usize;
    let col_count = p.get("colCount").and_then(Json::as_u64).unwrap_or(SQL_PREVIEW_PAGE_COLS as u64) as usize;
    if rows_req == 0 || rows_req > SQL_PREVIEW_PAGE_ROWS {
        return Err(bad(cmd, format!("rows must be between 1 and {SQL_PREVIEW_PAGE_ROWS}")));
    }
    if col_count == 0 || col_count > SQL_PREVIEW_PAGE_COLS {
        return Err(bad(cmd, format!("colCount must be between 1 and {SQL_PREVIEW_PAGE_COLS}")));
    }
    let sort_column = match p.get("sortColumn") {
        None | Some(Json::Null) => None,
        Some(v) => Some(v.as_u64().ok_or_else(|| bad(cmd, "sortColumn is a column index"))? as usize),
    };
    let descending = bool_param(p, "descending").unwrap_or(false);
    let doc = s.doc_mut()?;
    let doc_revision = doc.revision;
    let Some(record) = doc.sql_previews.iter_mut().find(|r| r.id == id) else {
        return Err(bad(cmd, format!("preview result {id} is no longer in this workbook; run the query again")));
    };
    if let Some(col) = sort_column
        && col >= record.columns.len()
    {
        return Err(bad(cmd, format!("sortColumn {col} is past the {}-column result", record.columns.len())));
    }
    if let Some(col) = sort_column {
        let cached = record.order.as_ref().is_some_and(|(c, d, _)| *c == col && *d == descending);
        if !cached {
            let mut order: Vec<usize> = (0..record.rows.len()).collect();
            order.sort_by(|&a, &b| {
                let va = record.rows.get(a).and_then(|r| r.get(col)).unwrap_or(&Value::Empty);
                let vb = record.rows.get(b).and_then(|r| r.get(col)).unwrap_or(&Value::Empty);
                compare_for_sort(va, vb, descending)
            });
            record.order = Some((col, descending, order));
        }
    }
    let total = record.rows.len();
    let total_columns = record.columns.len();
    let col_start = col_offset.min(total_columns.saturating_sub(1));
    let col_end = col_start.saturating_add(col_count).min(total_columns);
    let start = offset.min(total);
    let end = start.saturating_add(rows_req).min(total);
    let order_ref = record.order.as_ref().map(|(_, _, o)| o);
    let mut values: Vec<Json> = Vec::with_capacity(end.saturating_sub(start));
    for r in start..end {
        let row = match (sort_column, order_ref) {
            (Some(_), Some(order)) => order.get(r).and_then(|&i| record.rows.get(i)),
            _ => record.rows.get(r),
        };
        let Some(row) = row else { continue };
        let mut out_row = Vec::with_capacity(col_end.saturating_sub(col_start));
        for c in col_start..col_end {
            out_row.push(super::inspect::value_json(row.get(c).unwrap_or(&Value::Empty)));
        }
        values.push(Json::Array(out_row));
    }
    let columns = record.columns.get(col_start..col_end).map(|c| c.to_vec()).unwrap_or_default();
    let row_count = values.len();
    let stale = doc_revision != record.revision;
    let mut out = json!({
        "id": id, "offset": start, "rowCount": row_count, "totalRows": total,
        "colOffset": col_start, "columns": columns, "totalColumns": total_columns,
        "values": values, "hasMore": end < total, "stale": stale,
        "sorted": sort_column.is_some(), "descending": descending,
    });
    if let Some(col) = sort_column {
        out["sortColumn"] = json!(col);
    }
    Ok(out)
}

/// Writes a stored preview result into a sheet, as one transactional edit. The preview must still
/// belong to the active document and its source data must not have changed since it was computed.
fn sql_write_result(s: &mut Session, p: &Json) -> Result<Json> {
    let cmd = "data.sqlWriteResult";
    let id = p.get("id").and_then(Json::as_u64).ok_or_else(|| bad(cmd, "id names a preview result"))?;
    let to = str_param(p, "to").unwrap_or("Query").to_string();
    let at = str_param(p, "at").unwrap_or("A1").to_string();
    if cella_core::CellRef::parse(&at).is_none() {
        return Err(bad(cmd, format!("at is not a cell: {at}")));
    }
    let saved = str_param(p, "name").map(str::trim).filter(|n| !n.is_empty()).map(str::to_string);
    let record = {
        let doc = s.doc()?;
        let Some(record) = doc.sql_previews.iter().find(|r| r.id == id) else {
            return Err(bad(cmd, format!("preview result {id} is no longer in this workbook; run the query again")));
        };
        if doc.revision != record.revision {
            return Err(bad(cmd, "the workbook changed after this preview was taken; run the query again before writing"));
        }
        record.clone()
    };
    write_answer(
        s,
        &record.sql,
        record.tables,
        record.header,
        to,
        at,
        saved,
        record.columns,
        record.rows,
        record.skipped,
        record.source_meta,
        record.referenced,
    )
    .map_err(|f| f.into_error(cmd))
}

/// One failed part of a SQL command: a machine-readable code, a readable reason and, for a
/// conflict, the sheet and range it is about.
#[derive(Clone, Debug)]
struct Fail {
    code: &'static str,
    msg: String,
    conflict: Option<Json>,
}

impl From<EngineError> for Fail {
    fn from(e: EngineError) -> Fail {
        from_engine(e)
    }
}

impl Fail {
    fn new(code: &'static str, msg: impl Into<String>) -> Fail {
        Fail { code, msg: msg.into(), conflict: None }
    }
    fn at(code: &'static str, msg: impl Into<String>, sheet: &str, range: RangeRef) -> Fail {
        Fail { code, msg: msg.into(), conflict: Some(json!({"sheet": sheet, "range": range.a1()})) }
    }
    fn into_error(self, cmd: &str) -> EngineError {
        bad(cmd, self.msg)
    }
    fn item(&self, name: &str) -> Json {
        let mut item = json!({"query": name, "error": self.msg, "code": self.code});
        if let Some(c) = &self.conflict {
            item["conflict"] = c.clone();
        }
        item
    }
}

fn from_engine(e: EngineError) -> Fail {
    match e {
        EngineError::BadParams { msg, .. } => Fail::new("queryFailed", msg),
        other => Fail::new("queryFailed", other.to_string()),
    }
}

/// The values a range holds, row by row, reading from an immutable snapshot (or the live
/// workbook) and stopping when the optional cancellation is raised.
fn grid(
    wb: &cella_model::Workbook,
    sheet: usize,
    range: RangeRef,
    cancel: Option<&cella_sql::Cancellation>,
) -> std::result::Result<Vec<Vec<Value>>, Fail> {
    let Some(sh) = wb.sheet(sheet) else { return Err(Fail::new("noDocument", "no workbook open")) };
    let mut rows = Vec::with_capacity(range.height() as usize);
    for r in range.start.row..=range.end.row {
        if cancel.is_some_and(|c| c.is_cancelled()) {
            return Err(Fail::new("cancelled", "the query was cancelled"));
        }
        let mut row = Vec::with_capacity(range.width() as usize);
        for c in range.start.col..=range.end.col {
            row.push(sh.value(cella_core::CellRef { row: r, col: c }));
        }
        rows.push(row);
    }
    Ok(rows)
}

/// What a value reads as when it becomes a column name.
fn as_name(v: &Value) -> String {
    match v {
        Value::Text(t) => t.trim().to_string(),
        Value::Number(n) => cella_core::number_to_text(*n),
        Value::Bool(b) => if *b { "TRUE" } else { "FALSE" }.to_string(),
        _ => String::new(),
    }
}

/// Column names from a header row: blank names get a generated one and repeated names a suffix,
/// so every column stays addressable.
fn header_names(first: &[Value]) -> Vec<String> {
    let mut columns: Vec<String> = Vec::with_capacity(first.len());
    for (i, v) in first.iter().enumerate() {
        let mut n = as_name(v);
        if n.is_empty() {
            n = format!("col{}", cella_core::col_to_letters(i as u32));
        }
        let base = n.clone();
        let mut k = 2;
        while columns.iter().any(|c| c.eq_ignore_ascii_case(&n)) {
            n = format!("{base}_{k}");
            k += 1;
        }
        columns.push(n);
    }
    columns
}

/// A source from a sheet index and range the caller already resolved: the first row names the
/// columns unless `header` is false, and names that are blank or repeated get a suffix so every
/// column stays addressable. Building a sheet's own source this way, instead of writing its name
/// into a reference and parsing it back, keeps names the reference syntax trims or re-reads (edge
/// spaces, an apostrophe at either end) from being quietly lost.
fn source_from(
    wb: &cella_model::Workbook,
    name: &str,
    sheet: usize,
    range: RangeRef,
    header: bool,
    cancel: Option<&cella_sql::Cancellation>,
) -> std::result::Result<Source, Fail> {
    // Checked before a single cell is read: a range naming more cells than one table may hold
    // would otherwise allocate the whole rectangle in `grid` before anyone could refuse it. An
    // explicit range in `tables` lands here too, so a giant range is an error, never an allocation.
    if range.count() > cella_sql::MAX_CELLS as u64 {
        return Err(Fail::new(
            "queryFailed",
            format!(
                "{name}!{} is {} cells, over the {}-cell limit for one table: name a smaller range in tables",
                range.a1(),
                range.count(),
                cella_sql::MAX_CELLS
            ),
        ));
    }
    let mut rows = grid(wb, sheet, range, cancel)?;
    let mut columns: Vec<String> = Vec::new();
    if header && !rows.is_empty() {
        let first = rows.remove(0);
        columns = header_names(&first);
    } else {
        for i in 0..range.width() {
            columns.push(format!("col{}", cella_core::col_to_letters(i)));
        }
    }
    Ok(Source { name: name.to_string(), columns, rows, sheet, range })
}

/// A source from reference text a caller wrote (`Sheet!A1:B2`, optionally Excel-quoted): the
/// sheet and range are read out of the text, then built by [`source_from`].
fn source(
    wb: &cella_model::Workbook,
    name: &str,
    text: &str,
    header: bool,
    cancel: Option<&cella_sql::Cancellation>,
) -> std::result::Result<Source, Fail> {
    let (named, body) = split_sheet(text);
    let sheet = match named {
        Some(n) => wb.sheet_index(&n).ok_or_else(|| Fail::new("queryFailed", format!("no sheet named {n}")))?,
        None => wb.active_sheet,
    };
    let range = RangeRef::parse(body).ok_or_else(|| Fail::new("queryFailed", format!("not a range: {text}")))?;
    source_from(wb, name, sheet, range, header, cancel)
}

/// Checks an explicit table mapping's syntax and size without reading its cells (used when the
/// statement does not name that table and its cells are therefore not loaded).
fn validate_source_ref(wb: &cella_model::Workbook, text: &str) -> std::result::Result<(), Fail> {
    let (named, body) = split_sheet(text);
    if let Some(n) = named
        && wb.sheet_index(&n).is_none()
    {
        return Err(Fail::new("queryFailed", format!("no sheet named {n}")));
    }
    let range = RangeRef::parse(body).ok_or_else(|| Fail::new("queryFailed", format!("not a range: {text}")))?;
    if range.count() > cella_sql::MAX_CELLS as u64 {
        return Err(Fail::new(
            "queryFailed",
            format!("{text} is {} cells, over the {}-cell limit for one table", range.count(), cella_sql::MAX_CELLS),
        ));
    }
    Ok(())
}

/// The smallest range holding every cell with a value or formula on a sheet, spill ranges
/// included. A formatted blank carries no value, so a style far from the data does not stretch
/// this range: that is what lets a small table under a far-away formatted corner load at all.
/// The walk stops as soon as the range is over the cell limit — past that point the answer is
/// already "too large", however much more of the sheet there is.
fn value_range(sh: &cella_model::Sheet) -> Option<RangeRef> {
    let mut bounds: Option<(u32, u32, u32, u32)> = None;
    for range in sh.spill_ranges.values() {
        grow_bounds(&mut bounds, range.start.row, range.start.col);
        grow_bounds(&mut bounds, range.end.row, range.end.col);
        if bounds_cells(bounds) > cella_sql::MAX_CELLS as u64 {
            return bounds.map(|(r0, c0, r1, c1)| RangeRef::new(cella_core::CellRef::new(r0, c0), cella_core::CellRef::new(r1, c1)));
        }
    }
    for (at, cell) in sh.cells.iter() {
        if cell.value.is_empty() && cell.formula.is_none() {
            continue;
        }
        grow_bounds(&mut bounds, at.row, at.col);
        if bounds_cells(bounds) > cella_sql::MAX_CELLS as u64 {
            break;
        }
    }
    bounds.map(|(r0, c0, r1, c1)| RangeRef::new(cella_core::CellRef::new(r0, c0), cella_core::CellRef::new(r1, c1)))
}

fn grow_bounds(bounds: &mut Option<(u32, u32, u32, u32)>, row: u32, col: u32) {
    *bounds = Some(match *bounds {
        Some((r0, c0, r1, c1)) => (r0.min(row), c0.min(col), r1.max(row), c1.max(col)),
        None => (row, col, row, col),
    });
}

fn bounds_cells(bounds: Option<(u32, u32, u32, u32)>) -> u64 {
    match bounds {
        Some((r0, c0, r1, c1)) => (r1 - r0 + 1) as u64 * (c1 - c0 + 1) as u64,
        None => 0,
    }
}

/// How a sheet loads as a table, in one classification both `data.sqlTables` and `data.sqlQuery`
/// share, so the two can never disagree about a sheet: the range it loads as, empty (no values,
/// however much formatting stretches its used range), or too large even trimmed to its values.
enum LoadRange {
    Ready(RangeRef),
    Empty,
    TooLarge,
}

fn load_range(sh: &cella_model::Sheet, used: RangeRef) -> LoadRange {
    if used.count() <= cella_sql::MAX_CELLS as u64 {
        return LoadRange::Ready(used);
    }
    match value_range(sh) {
        None => LoadRange::Empty,
        Some(range) if range.count() <= cella_sql::MAX_CELLS as u64 => LoadRange::Ready(range),
        Some(_) => LoadRange::TooLarge,
    }
}

/// What a sheet too large to load whole is reported as: its used range, the limit, and a
/// concrete smaller range the caller can name through `tables` instead.
fn too_large_entry(name: &str, used: RangeRef) -> Json {
    let cells = used.count();
    let limit = cella_sql::MAX_CELLS as u64;
    let end = cella_core::CellRef::new(used.end.row.min(used.start.row.saturating_add(99)), used.end.col.min(used.start.col.saturating_add(15)));
    let sample = RangeRef::new(used.start, end).a1();
    let reference = format!("{}!{sample}", cella_core::quote_sheet(name));
    json!({
        "name": name, "state": "tooLarge", "range": used.a1(), "cells": cells, "limit": limit,
        "hint": format!("too large to load whole ({cells} cells over the {limit} limit); load a smaller range through data.sqlQuery tables, e.g. \"{name}\": \"{reference}\"")
    })
}

/// One sheet as `data.sqlTables` reports it: ready with the range and columns it loads as,
/// empty with neither, or too large with the limit and a usable entry point.
fn table_entry(wb: &cella_model::Workbook, index: usize, name: &str, header: bool) -> Result<Json> {
    let sh = wb.sheet(index).ok_or(EngineError::NoDocument)?;
    let Some(used) = sh.used_range() else {
        return Ok(json!({"name": name, "state": "empty"}));
    };
    let range = match load_range(sh, used) {
        LoadRange::Ready(range) => range,
        LoadRange::Empty => return Ok(json!({"name": name, "state": "empty"})),
        LoadRange::TooLarge => return Ok(too_large_entry(name, used)),
    };
    let columns: Vec<String> = if header {
        let mut first = Vec::with_capacity(range.width() as usize);
        for c in range.start.col..=range.end.col {
            first.push(sh.value(cella_core::CellRef { row: range.start.row, col: c }));
        }
        header_names(&first)
    } else {
        (0..range.width()).map(|i| format!("col{}", cella_core::col_to_letters(i))).collect()
    };
    let data_start = range.start.row.saturating_add(if header { 1 } else { 0 });
    let row_count = if range.end.row >= data_start { range.end.row - data_start + 1 } else { 0 };
    // Sampled column types: the first 200 data rows, clearly a guess. A column with numbers and
    // text is reported as mixed rather than pretending to be one of them.
    let sample_end = range.end.row.min(data_start.saturating_add(199));
    let mut types: Vec<String> = Vec::with_capacity(range.width() as usize);
    for c in range.start.col..=range.end.col {
        let mut seen = false;
        let mut nums = true;
        let mut texts = true;
        let mut bools = true;
        if row_count > 0 {
            for r in data_start..=sample_end {
                match sh.value(cella_core::CellRef { row: r, col: c }) {
                    Value::Empty => {}
                    Value::Number(_) => {
                        seen = true;
                        texts = false;
                        bools = false;
                    }
                    Value::Text(_) => {
                        seen = true;
                        nums = false;
                        bools = false;
                    }
                    Value::Bool(_) => {
                        seen = true;
                        nums = false;
                        texts = false;
                    }
                    _ => {
                        seen = true;
                        nums = false;
                        texts = false;
                        bools = false;
                    }
                }
            }
        }
        types.push(
            match (seen, nums, texts, bools) {
                (false, _, _, _) => "empty",
                (true, true, _, _) => "number",
                (true, _, true, _) => "text",
                (true, _, _, true) => "boolean",
                _ => "mixed",
            }
            .to_string(),
        );
    }
    Ok(json!({
        "name": name, "state": "ready", "range": range.a1(), "cells": range.count(),
        "rowCount": row_count, "columns": columns, "types": types, "typesSampled": true,
    }))
}

/// Every sheet as a table plus the caller's explicit `tables` overrides, and the sheets skipped
/// for size. This is the single source-loading path every SQL command and the preview task goes
/// through. The optional cancellation is checked between sheets and between rows, and the
/// optional progress callback reports (done, total) before each source is read.
fn load_sources(
    wb: &cella_model::Workbook,
    tables: Option<&Json>,
    header: bool,
    cancel: Option<&cella_sql::Cancellation>,
    mut progress: Option<&mut dyn FnMut(usize, usize)>,
    only: Option<&[String]>,
) -> std::result::Result<(Vec<Source>, Vec<Json>), Fail> {
    let mut sources: Vec<Source> = Vec::new();
    let mut skipped: Vec<Json> = Vec::new();
    let sheets: Vec<(usize, String)> = wb.sheets.iter().enumerate().map(|(i, sh)| (i, sh.name.clone())).collect();
    let explicit: Vec<(String, String)> = tables
        .and_then(Json::as_object)
        .map(|m| m.iter().filter_map(|(k, v)| v.as_str().map(|t| (k.clone(), t.to_string()))).collect())
        .unwrap_or_default();
    let total = sheets.len() + explicit.len();
    let mut step = 0usize;
    for (i, name) in &sheets {
        if cancel.is_some_and(|c| c.is_cancelled()) {
            return Err(Fail::new("cancelled", "the query was cancelled"));
        }
        if let Some(p) = progress.as_mut() {
            p(step, total);
        }
        step += 1;
        let Some(sh) = wb.sheet(*i) else { continue };
        let Some(used) = sh.used_range() else { continue };
        match load_range(sh, used) {
            LoadRange::Ready(range) => {
                // On-demand loading: a source the statement never names is not read at all; the
                // caller falls back to loading everything if the statement turns out to need it.
                if only.is_some_and(|names| !sql_names(names, name)) {
                    continue;
                }
                sources.push(source_from(wb, name, *i, range, header, cancel)?);
            }
            LoadRange::Empty => {}
            LoadRange::TooLarge => skipped.push(too_large_entry(name, used)),
        }
    }
    for (name, text) in &explicit {
        if cancel.is_some_and(|c| c.is_cancelled()) {
            return Err(Fail::new("cancelled", "the query was cancelled"));
        }
        if let Some(p) = progress.as_mut() {
            p(step, total);
        }
        step += 1;
        if only.is_some_and(|names| !sql_names(names, name)) {
            validate_source_ref(wb, text)?;
            skipped.retain(|e| e.get("name").and_then(|v| v.as_str()).is_none_or(|n| !n.eq_ignore_ascii_case(name)));
            continue;
        }
        let src = source(wb, name, text, header, cancel)?;
        sources.retain(|s| !s.name.eq_ignore_ascii_case(name));
        // Loaded by the caller's own range now: whatever the automatic pass skipped this
        // sheet for no longer applies to it, so it must not be reported as skipped either.
        skipped.retain(|e| e.get("name").and_then(|v| v.as_str()).is_none_or(|n| !n.eq_ignore_ascii_case(name)));
        sources.push(src);
    }
    Ok((sources, skipped))
}

/// What one read-only query produced, with the provenance needed to check where it may be
/// written: the source tables (name, sheet, range) and which of them the SQL names.
struct QueryCore {
    columns: Vec<String>,
    rows: Vec<Vec<Value>>,
    skipped: Vec<Json>,
    sources: Vec<(String, usize, RangeRef)>,
    referenced: Vec<String>,
}

/// Whether loading only the named sources is safe for this statement. Statements that inspect
/// the engine's catalogue (`duckdb_tables()` and friends) or read external data need every source
/// loaded: for them, and for anything that fails on the reduced set, the full load is used.
fn on_demand_loading_safe(_sql: &str, identifiers: &[String]) -> bool {
    let first = identifiers.first().map(|s| s.to_ascii_uppercase()).unwrap_or_default();
    if matches!(first.as_str(), "SHOW" | "PRAGMA" | "CALL" | "DESCRIBE" | "SUMMARIZE") {
        return false;
    }
    !identifiers.iter().any(|w| {
        let l = w.to_ascii_lowercase();
        l.starts_with("duckdb_")
            || l.starts_with("pragma_")
            || l.starts_with("read_")
            || l.starts_with("sqlite_")
            || l == "glob"
            || l == "information_schema"
            || l == "query"
            || l == "query_table"
    })
}

/// Loads `sources` into a sandboxed engine and runs the statement, optionally cancellable and
/// reporting load/run stages. The one path shared by synchronous and background SQL commands.
fn run_sql_sources(
    sources: &[Source],
    sql: &str,
    cancel: Option<&cella_sql::Cancellation>,
    mut on_stage: Option<&mut dyn FnMut(PreviewStage)>,
) -> std::result::Result<(cella_sql::Table, Vec<(String, usize, RangeRef)>), Fail> {
    let mut engine = cella_sql::Engine::in_memory_sandboxed().map_err(|e| Fail::new("queryFailed", e.to_string()))?;
    let n = sources.len();
    for (i, src) in sources.iter().enumerate() {
        if cancel.is_some_and(|c| c.is_cancelled()) {
            return Err(Fail::new("cancelled", "the query was cancelled"));
        }
        if let Some(stage) = on_stage.as_mut() {
            stage(PreviewStage::Loading { done: i, total: n });
        }
        // A header-only sheet has columns and no rows: it still becomes a (empty) table, so a
        // query over it answers with its columns and zero rows instead of "does not exist".
        if src.columns.is_empty() {
            continue;
        }
        engine.load_rows_cancellable(&src.name, &src.columns, &src.rows, cancel).map_err(|e| {
            if matches!(e, cella_sql::SqlError::Cancelled) {
                Fail::new("cancelled", "the query was cancelled")
            } else {
                Fail::new("queryFailed", format!("{}: {e}", src.name))
            }
        })?;
    }
    if let Some(stage) = on_stage.as_mut() {
        stage(PreviewStage::Running);
    }
    let result = engine.query_cancellable(sql, cancel).map_err(|e| {
        if matches!(e, cella_sql::SqlError::Cancelled) {
            Fail::new("cancelled", "the query was cancelled")
        } else {
            Fail::new("queryFailed", e.to_string())
        }
    })?;
    let meta = sources.iter().map(|src| (src.name.clone(), src.sheet, src.range)).collect();
    Ok((result, meta))
}

/// Resolves sources, loads them into a sandboxed in-memory engine, runs one read-only statement
/// and returns its answer. Nothing here writes a workbook: `data.sqlQuery`, `data.sqlRefresh`
/// and the preview all share this core. Sources named by the statement are loaded first; a
/// failure falls back to the full load, so a query that needs an unloaded table still works.
fn run_core(wb: &cella_model::Workbook, sql: &str, tables: Option<&Json>, header: bool) -> std::result::Result<QueryCore, Fail> {
    let referenced = sql_identifiers(sql);
    let safe = on_demand_loading_safe(sql, &referenced);
    let attempt = |only: Option<&[String]>| -> std::result::Result<QueryCore, Fail> {
        let (sources, skipped) = load_sources(wb, tables, header, None, None, only)?;
        let (result, meta) = run_sql_sources(&sources, sql, None, None)?;
        Ok(QueryCore { columns: result.columns, rows: result.rows, skipped, sources: meta, referenced: referenced.clone() })
    };
    if safe {
        match attempt(Some(&referenced)) {
            Ok(core) => Ok(core),
            Err(_) => attempt(None),
        }
    } else {
        attempt(None)
    }
}

/// The words and quoted identifiers a SQL text contains, outside comments and string literals.
/// Used only to answer "does this query name table X"; a false positive costs a refused write
/// to that table's own cells, never a wrong write.
fn sql_identifiers(sql: &str) -> Vec<String> {
    let bytes = sql.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'-' && bytes.get(i + 1) == Some(&b'-') {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' && bytes[i] != b'\r' {
                i += 1;
            }
        } else if b == b'/' && bytes.get(i + 1) == Some(&b'*') {
            let mut level = 1usize;
            i += 2;
            while i < bytes.len() && level > 0 {
                if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
                    level += 1;
                    i += 2;
                } else if bytes[i] == b'*' && bytes.get(i + 1) == Some(&b'/') {
                    level -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
        } else if b == b'\'' {
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\'' {
                    if bytes.get(i + 1) == Some(&b'\'') {
                        i += 2;
                    } else {
                        i += 1;
                        break;
                    }
                } else {
                    i += 1;
                }
            }
        } else if b == b'"' {
            i += 1;
            let mut name = String::new();
            while i < bytes.len() {
                if bytes[i] == b'"' {
                    if bytes.get(i + 1) == Some(&b'"') {
                        name.push('"');
                        i += 2;
                    } else {
                        i += 1;
                        break;
                    }
                } else if let Some(ch) = sql.get(i..).and_then(|rest| rest.chars().next()) {
                    name.push(ch);
                    i += ch.len_utf8();
                } else {
                    i += 1;
                }
            }
            out.push(name);
        } else if b.is_ascii_alphabetic() || b == b'_' || b >= 0x80 {
            let start = i;
            if b >= 0x80 {
                while i < bytes.len() && (bytes[i] >= 0x80 || bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
            } else {
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
            }
            if let Some(word) = sql.get(start..i) {
                out.push(word.to_string());
            }
        } else {
            i += 1;
        }
    }
    out
}

/// Whether `name` appears among the SQL's identifiers (ASCII case-insensitive, as DuckDB folds
/// unquoted names).
fn sql_names(identifiers: &[String], name: &str) -> bool {
    identifiers.iter().any(|w| w.eq_ignore_ascii_case(name))
}

/// The range a result occupies: its header at the anchor and the data rows below it.
fn result_rect(anchor: CellRef, data_rows: usize, width: usize) -> RangeRef {
    let end = CellRef::new(anchor.row.saturating_add(data_rows as u32), anchor.col.saturating_add(width.saturating_sub(1) as u32));
    RangeRef::new(anchor, end)
}

/// The range a saved recipe's last write covered, when its geometry is usable.
fn recipe_rect(q: &cella_model::sql::SqlQuery) -> Option<RangeRef> {
    if q.rows == 0 || q.cols == 0 {
        return None;
    }
    let anchor = CellRef::parse(&q.at)?;
    let end = CellRef::new(anchor.row.checked_add(q.rows - 1)?, anchor.col.checked_add(q.cols - 1)?);
    Some(RangeRef::new(anchor, end))
}

fn same_name(a: &str, b: &str) -> bool {
    a == b || a.eq_ignore_ascii_case(b)
}

/// A merged area the rectangle touches (a merge larger than one cell).
fn merge_conflict(sh: &cella_model::Sheet, rect: RangeRef) -> Option<RangeRef> {
    sh.merges.iter().copied().find(|m| !m.is_single() && m.intersects(&rect))
}

/// A dynamic-array spill area the rectangle touches.
fn spill_conflict(sh: &cella_model::Sheet, rect: RangeRef) -> Option<RangeRef> {
    sh.spill_ranges.values().copied().find(|r| r.intersects(&rect))
}

/// A legacy (Ctrl+Shift+Enter) array the rectangle touches without replacing it whole.
fn array_conflict(sh: &cella_model::Sheet, rect: RangeRef) -> Option<RangeRef> {
    if !sh.cells.has_array_anchors() {
        return None;
    }
    sh.cells
        .formulas()
        .filter_map(|(c, f, _)| f.array.as_deref().filter(|r| !r.is_single() && r.start == c).copied())
        .find(|r| r.intersects(&rect) && !(rect.contains(r.start) && rect.contains(r.end)))
}

/// The first locked cell in the rectangle on a protected sheet, with the message an edit there
/// would be refused with.
fn protection_conflict(d: &DocState, wb: &cella_model::Workbook, sheet: usize, rect: RangeRef) -> Option<(CellRef, String)> {
    let sh = wb.sheet(sheet)?;
    if !sh.is_protected() {
        return None;
    }
    for row in rect.start.row..=rect.end.row {
        for col in rect.start.col..=rect.end.col {
            let c = CellRef::new(row, col);
            if wb.styles.get(sh.style_id(c)).protection.locked
                && let Some(msg) = super::locked_cell_error(sh, c, &d.unlocked_ranges)
            {
                return Some((c, msg));
            }
        }
    }
    None
}

/// A range the query actually reads on the sheet it would write to: writing there would destroy
/// the data the query was computed from. Only sources the SQL names count, so an unrelated sheet
/// that happens to be loaded (the result sheet itself) does not block a refresh.
fn source_conflict(sources: &[(String, usize, RangeRef)], referenced: &[String], target_sheet: usize, rect: RangeRef) -> Option<(String, RangeRef)> {
    for (name, sheet, range) in sources {
        if *sheet != target_sheet || !sql_names(referenced, name) {
            continue;
        }
        if range.intersects(&rect) {
            return Some((name.clone(), *range));
        }
    }
    None
}

/// Another saved query whose answer would be overlapped by `rect` on the same sheet.
fn other_query_overlap(wb: &cella_model::Workbook, own_name: Option<&str>, sheet: &str, rect: RangeRef) -> Option<String> {
    for q in &wb.sql_queries {
        if own_name.is_some_and(|n| same_name(n, &q.name)) || !same_name(&q.sheet, sheet) {
            continue;
        }
        let Some(qr) = recipe_rect(q) else { continue };
        if qr.intersects(&rect) {
            return Some(q.name.clone());
        }
    }
    None
}

/// The cells an answer holds, written or not, for provenance: value and formula text per cell.
type OutputSnapshot = Vec<(u32, u32, Value, Option<String>)>;

/// What a saved SQL query wrote in this session, and the cells it left there. A refresh only
/// clears or replaces a previous answer this record proves is still exactly as written.
#[derive(Clone, Debug)]
pub struct SqlOutputRecord {
    pub name: String,
    pub sheet: String,
    pub sheet_epoch: u64,
    pub at: String,
    pub rows: u32,
    pub cols: u32,
    pub header: bool,
    pub sql: String,
    pub tables: Vec<(String, String)>,
    pub snapshot: OutputSnapshot,
}

/// Reads the non-empty cells of a rectangle as provenance.
fn read_snapshot(sh: &cella_model::Sheet, rect: RangeRef) -> OutputSnapshot {
    let mut out = Vec::new();
    for row in rect.start.row..=rect.end.row {
        for col in rect.start.col..=rect.end.col {
            let at = CellRef::new(row, col);
            let value = sh.value(at);
            let formula = sh.cell(at).and_then(|c| c.formula).map(|f| format!("={}", f.text_at(at).unwrap_or_default()));
            if !value.is_empty() || formula.is_some() {
                out.push((row - rect.start.row, col - rect.start.col, value, formula));
            }
        }
    }
    out
}

/// The provenance of cells about to be written from query columns and rows.
fn written_snapshot(columns: &[String], rows: &[Vec<Value>]) -> OutputSnapshot {
    let mut out = Vec::new();
    for (col, name) in columns.iter().enumerate() {
        out.push((0, col as u32, Value::Text(name.as_str().into()), None));
    }
    for (r, row) in rows.iter().enumerate() {
        for (col, value) in row.iter().enumerate() {
            if !value.is_empty() {
                out.push((r as u32 + 1, col as u32, value.clone(), None));
            }
        }
    }
    out
}

/// Writes the header row and the data rows at `anchor`, keeping each cell's existing style.
fn write_table(sh: &mut cella_model::Sheet, anchor: CellRef, columns: &[String], rows: &[Vec<Value>], touched: &mut Vec<CellRef>) {
    for (c, column) in columns.iter().enumerate() {
        let at = CellRef::new(anchor.row, anchor.col + c as u32);
        let style = sh.cell(at).map(|cell| cell.style).unwrap_or_default();
        sh.set_cell(at, cella_model::Cell { value: Value::Text(column.as_str().into()), formula: None, style });
        touched.push(at);
    }
    for (r, row) in rows.iter().enumerate() {
        for (c, value) in row.iter().enumerate() {
            let at = CellRef::new(anchor.row + 1 + r as u32, anchor.col + c as u32);
            let style = sh.cell(at).map(|cell| cell.style).unwrap_or_default();
            sh.set_cell(at, cella_model::Cell { value: value.clone(), formula: None, style });
            touched.push(at);
        }
    }
}

/// Clears cells of `rect` that lie outside `keep` (the new answer), keeping their style and
/// leaving already-empty cells alone. Returns the cleared cells.
fn clear_outside(sh: &mut cella_model::Sheet, rect: RangeRef, keep: Option<RangeRef>) -> Vec<CellRef> {
    let mut cleared = Vec::new();
    for row in rect.start.row..=rect.end.row {
        for col in rect.start.col..=rect.end.col {
            let at = CellRef::new(row, col);
            if keep.is_some_and(|k| k.contains(at)) {
                continue;
            }
            if let Some(cell) = sh.cell(at)
                && (!cell.value.is_empty() || cell.formula.is_some())
            {
                sh.set_cell(at, cella_model::Cell { value: Value::Empty, formula: None, style: cell.style });
                cleared.push(at);
            }
        }
    }
    cleared
}

fn tables_from(p: &Json) -> Vec<(String, String)> {
    p.get("tables")
        .and_then(Json::as_object)
        .map(|m| m.iter().filter_map(|(k, v)| v.as_str().map(|t| (k.clone(), t.to_string()))).collect())
        .unwrap_or_default()
}

fn tables_json(tables: &[(String, String)]) -> Json {
    let mut map = Map::new();
    for (name, range) in tables {
        map.insert(name.clone(), json!(range));
    }
    Json::Object(map)
}

/// Finds the saved query with this name (case-insensitively, like every command here does).
fn saved_index(wb: &cella_model::Workbook, name: &str) -> Option<usize> {
    wb.sql_queries.iter().position(|q| same_name(&q.name, name))
}

/// The provenance record for a query name, if this session wrote one.
fn output_record<'a>(d: &'a DocState, name: &str) -> Option<&'a SqlOutputRecord> {
    d.sql_outputs.iter().rev().find(|r| same_name(&r.name, name))
}

/// Whether a saved query has a provenance record that still matches both its recipe and the
/// sheet it lives on: the cheap trust check a list can make every frame.
fn record_matches_recipe(d: &DocState, q: &cella_model::sql::SqlQuery, sheet_epoch: Option<u64>) -> bool {
    let Some(r) = output_record(d, &q.name) else { return false };
    same_name(&r.sheet, &q.sheet)
        && Some(r.sheet_epoch) == sheet_epoch
        && r.sheet_epoch != 0
        && r.at == q.at
        && r.rows == q.rows
        && r.cols == q.cols
        && r.header == q.header
        && r.sql == q.sql
        && r.tables == q.tables
}

fn sql_query(s: &mut Session, p: &Json) -> Result<Json> {
    let cmd = SQL_CMD;
    let sql = str_param(p, "sql").map(str::trim).filter(|t| !t.is_empty()).ok_or_else(|| bad(cmd, "sql holds the query"))?.to_string();
    if !cella_sql::available() {
        return Err(bad(cmd, "this build has no SQL engine: build it with the sql-engine feature"));
    }
    let header = bool_param(p, "header").unwrap_or(true);
    let to = str_param(p, "to").unwrap_or("Query").to_string();
    let at = str_param(p, "at").unwrap_or("A1").to_string();
    if cella_core::CellRef::parse(&at).is_none() {
        return Err(bad(cmd, format!("at is not a cell: {at}")));
    }
    let saved = str_param(p, "name").map(str::trim).filter(|n| !n.is_empty()).map(str::to_string);
    let tables = tables_from(p);
    let tables_param = p.get("tables").cloned();
    let snapshot = s.doc()?.wb.clone();
    let core = run_core(&snapshot, &sql, tables_param.as_ref(), header).map_err(|f| f.into_error(cmd))?;
    write_answer(s, &sql, tables, header, to, at, saved, core.columns, core.rows, core.skipped, core.sources, core.referenced)
        .map_err(|f| f.into_error(cmd))
}

/// Writes a computed answer into the workbook as one edit: validates the target, applies the
/// conflict checks, writes header and rows, saves the recipe when named, and records provenance
/// when the answer overwrote a named result. Nothing is changed if any check fails.
#[allow(clippy::too_many_arguments)]
fn write_answer(
    s: &mut Session,
    sql: &str,
    tables: Vec<(String, String)>,
    header: bool,
    to: String,
    at: String,
    saved: Option<String>,
    columns: Vec<String>,
    rows: Vec<Vec<Value>>,
    skipped: Vec<Json>,
    source_meta: Vec<(String, usize, RangeRef)>,
    referenced: Vec<String>,
) -> std::result::Result<Json, Fail> {
    let anchor = CellRef::parse(&at).ok_or_else(|| Fail::new("badTarget", format!("at is not a cell: {at}")))?;
    if columns.is_empty() {
        return Err(Fail::new("queryFailed", "the query returned no columns"));
    }
    let width = columns.len();
    let data_rows = rows.len();
    if anchor.col as u64 + width as u64 > cella_core::MAX_COLS as u64 || anchor.row as u64 + 1 + data_rows as u64 > cella_core::MAX_ROWS as u64 {
        return Err(Fail::new(
            "doesNotFit",
            format!(
                "the answer ({} rows × {} columns at {}) does not fit on a sheet ({}×{}): move `at` or shrink the query",
                data_rows,
                width,
                anchor.a1(),
                cella_core::MAX_COLS,
                cella_core::MAX_ROWS
            ),
        ));
    }
    let new_rect = result_rect(anchor, data_rows, width);
    let doc = s.doc().map_err(from_engine)?;
    let wb = doc.wb.clone();
    let existing = wb.sheet_index(&to);
    let target_name = match existing {
        Some(i) => wb.sheet(i).map(|sh| sh.name.clone()).unwrap_or_else(|| to.clone()),
        None => {
            let trimmed = to.trim();
            if trimmed.is_empty() { wb.next_sheet_name() } else { trimmed.to_string() }
        }
    };
    if let Some(i) = existing {
        let sh = wb.sheet(i).ok_or_else(|| Fail::new("noDocument", "no workbook open"))?;
        if sh.is_chart_sheet() {
            return Err(Fail::new("targetMissing", format!("result sheet \"{target_name}\" is a chart sheet and cannot hold a SQL result")));
        }
        if let Some(m) = merge_conflict(sh, new_rect) {
            return Err(Fail::new("mergedCells", format!("cannot write into merged cells {} on {target_name}", m.a1())));
        }
        if let Some(r) = spill_conflict(sh, new_rect) {
            return Err(Fail::new("arrayOverlap", format!("cannot write over the spilled array at {} on {target_name}", r.a1())));
        }
        if let Some(r) = array_conflict(sh, new_rect) {
            return Err(Fail::new("arrayOverlap", format!("cannot change part of the array at {} on {target_name}", r.a1())));
        }
        if let Some((source_name, r)) = source_conflict(&source_meta, &referenced, i, new_rect) {
            return Err(Fail::new(
                "overwritesSource",
                format!(
                    "the answer at {} would overwrite the source range {source_name}!{} of this query; move `at` or write to another sheet",
                    new_rect.a1(),
                    r.a1()
                ),
            ));
        }
        if let Some(other) = other_query_overlap(&wb, saved.as_deref(), &target_name, new_rect) {
            return Err(Fail::new(
                "overlapsOtherQuery",
                format!(
                    "the answer at {} on {target_name} would overlap the result of query `{other}`; move `at` or remove that query",
                    new_rect.a1()
                ),
            ));
        }
    }
    let epoch_before = doc.sql_sheet_epochs.get(&target_name).copied().unwrap_or(0);
    {
        let header_row = columns.clone();
        let data = rows.clone();
        let actual = target_name.clone();
        let saved_entry = saved.as_ref().map(|name| cella_model::sql::SqlQuery {
            name: name.clone(),
            sql: sql.to_string(),
            tables: tables.clone(),
            header,
            starred: false,
            sheet: actual.clone(),
            at: anchor.a1(),
            rows: (data_rows + 1) as u32,
            cols: width as u32,
        });
        edit(s, move |cx| {
            let sheet = match cx.wb.sheet_index(&actual) {
                Some(i) => i,
                None => {
                    let at = cx.wb.sheets.len();
                    cx.wb.sheets.push(std::sync::Arc::new(cella_model::Sheet::new(actual.clone())));
                    cx.structural = true;
                    at
                }
            };
            let mut touched = Vec::new();
            {
                let sh = cx.sheet_mut(sheet)?;
                write_table(sh, anchor, &header_row, &data, &mut touched);
            }
            for c in touched {
                cx.touch(sheet, c);
            }
            if let Some(mut entry) = saved_entry {
                match saved_index(&cx.wb, &entry.name) {
                    Some(i) => {
                        entry.starred = cx.wb.sql_queries[i].starred;
                        cx.wb.sql_queries[i] = entry;
                    }
                    None => cx.wb.sql_queries.push(entry),
                }
            }
            Ok(sheet)
        })?;
    }
    if let Some(name) = &saved {
        let record = SqlOutputRecord {
            name: name.clone(),
            sheet: target_name.clone(),
            sheet_epoch: if existing.is_some() { epoch_before } else { 0 },
            at: anchor.a1(),
            rows: (data_rows + 1) as u32,
            cols: width as u32,
            header,
            sql: sql.to_string(),
            tables: tables.clone(),
            snapshot: written_snapshot(&columns, &rows),
        };
        let d = s.doc_mut()?;
        d.sql_outputs.retain(|r| !same_name(&r.name, name));
        d.sql_outputs.push(record);
    }
    let preview: Vec<Json> = rows.iter().take(20).map(|row| Json::Array(row.iter().map(super::model::value_json).collect())).collect();
    let mut out = json!({
        "sheet": target_name, "at": anchor.a1(), "rows": data_rows, "columns": columns, "width": width,
        "range": new_rect.a1(), "preview": preview,
    });
    if let Some(name) = saved {
        out["saved"] = json!(name);
    }
    if !skipped.is_empty() {
        out["skipped"] = json!(skipped);
    }
    Ok(out)
}

/// Saves a SQL query definition without running it or writing any cell. A new query is
/// definition-only (`rows`/`cols` 0) and never takes part in writing refreshes until a result is
/// explicitly written; updating an existing query keeps its bound target and size so the old
/// result can be compared before anything is replaced.
fn sql_save(s: &mut Session, p: &Json) -> Result<Json> {
    let cmd = "data.sqlSave";
    let name = str_param(p, "name").map(str::trim).filter(|n| !n.is_empty()).ok_or_else(|| bad(cmd, "name names the query"))?.to_string();
    if name.chars().count() > 255 {
        return Err(bad(cmd, "name cannot be longer than 255 characters"));
    }
    let sql = str_param(p, "sql").map(str::trim).filter(|t| !t.is_empty()).ok_or_else(|| bad(cmd, "sql holds the query"))?.to_string();
    if sql.chars().count() > 1_000_000 {
        return Err(bad(cmd, "sql cannot be longer than 1,000,000 characters"));
    }
    let header = bool_param(p, "header").unwrap_or(true);
    let tables = tables_from(p);
    if tables.len() > 512 {
        return Err(bad(cmd, "tables can name at most 512 tables"));
    }
    for (k, v) in &tables {
        if k.trim().is_empty() || k.chars().count() > 255 || v.trim().is_empty() || v.chars().count() > 512 {
            return Err(bad(cmd, "a table mapping needs a short name and a range"));
        }
    }
    let to = str_param(p, "to").map(str::trim).filter(|t| !t.is_empty()).map(str::to_string);
    let at = str_param(p, "at").map(str::trim).filter(|t| !t.is_empty()).map(str::to_string);
    if let Some(at) = &at
        && CellRef::parse(at).is_none()
    {
        return Err(bad(cmd, format!("at is not a cell: {at}")));
    }
    let display_name = name.clone();
    edit(s, move |cx| {
        if let Some(q) = cx.wb.sql_queries.iter_mut().find(|q| same_name(&q.name, &name)) {
            q.sql = sql;
            q.tables = tables;
            q.header = header;
            return Ok(json!({
                "name": q.name, "saved": true, "updated": true, "bound": q.rows > 0 && q.cols > 0,
                "sheet": q.sheet, "at": q.at, "rows": q.rows, "cols": q.cols,
            }));
        }
        let sheet = to.unwrap_or_else(|| "Query".to_string());
        let atv = at.unwrap_or_else(|| "A1".to_string());
        cx.wb.sql_queries.push(cella_model::sql::SqlQuery {
            name: display_name.clone(),
            sql,
            tables,
            header,
            starred: false,
            sheet: sheet.clone(),
            at: atv.clone(),
            rows: 0,
            cols: 0,
        });
        Ok(json!({"name": display_name, "saved": true, "updated": false, "bound": false, "sheet": sheet, "at": atv, "rows": 0, "cols": 0}))
    })
}

/// The run history of the active workbook, newest first; `clear: true` empties it.
fn sql_history(s: &mut Session, p: &Json) -> Result<Json> {
    let clear = bool_param(p, "clear").unwrap_or(false);
    let d = s.doc_mut()?;
    if clear {
        d.sql_history.clear();
    }
    let history: Vec<Json> = d
        .sql_history
        .iter()
        .rev()
        .map(|e| {
            json!({
                "sql": e.sql, "tables": tables_json(&e.tables), "header": e.header,
                "status": e.status, "elapsedMs": e.elapsed_ms, "rows": e.rows, "atMs": e.at_ms,
            })
        })
        .collect();
    Ok(json!({"history": history, "count": d.sql_history.len(), "bytes": history_bytes(&d.sql_history)}))
}

/// Records a failed or cancelled run in the workbook's history (a successful preview records
/// itself). Raw exception text is never stored, only the status and metrics.
fn sql_history_record(s: &mut Session, p: &Json) -> Result<Json> {
    let cmd = "data.sqlHistoryRecord";
    let sql = str_param(p, "sql").map(str::trim).filter(|s| !s.is_empty()).ok_or_else(|| bad(cmd, "sql holds the executed statement"))?.to_string();
    let status = str_param(p, "status").unwrap_or("failed");
    if !matches!(status, "ok" | "failed" | "cancelled") {
        return Err(bad(cmd, "status is ok, failed or cancelled"));
    }
    let header = bool_param(p, "header").unwrap_or(true);
    let tables = tables_from(p);
    let elapsed_ms = f64_param(p, "elapsedMs").unwrap_or(0.0).max(0.0);
    let rows = p.get("rows").and_then(Json::as_u64);
    let d = s.doc_mut()?;
    let (recorded, omitted) = record_history(d, &sql, &tables, header, status, elapsed_ms, rows);
    Ok(json!({"recorded": recorded, "omitted": omitted, "count": d.sql_history.len(), "bytes": history_bytes(&d.sql_history)}))
}

/// Marks or unmarks a saved query as a favorite without copying it or creating another task.
fn sql_star(s: &mut Session, p: &Json) -> Result<Json> {
    let cmd = "data.sqlStar";
    let name = str_param(p, "name").map(str::trim).filter(|n| !n.is_empty()).ok_or_else(|| bad(cmd, "name names the query"))?.to_string();
    let requested = bool_param(p, "starred");
    let mut out_starred = false;
    let mut out_name = name.clone();
    edit(s, |cx| {
        let Some(q) = cx.wb.sql_queries.iter_mut().find(|q| same_name(&q.name, &name)) else {
            return Err(bad(cmd, format!("no saved SQL query named `{name}`")));
        };
        q.starred = requested.unwrap_or(!q.starred);
        out_starred = q.starred;
        out_name = q.name.clone();
        Ok(())
    })?;
    Ok(json!({"name": out_name, "starred": out_starred}))
}

/// Renames a saved query, keeping its target, size, favorite mark and result region. The
/// provenance record follows the new name so a later refresh still recognizes its own output.
fn sql_rename(s: &mut Session, p: &Json) -> Result<Json> {
    let cmd = "data.sqlRename";
    let name = str_param(p, "name").map(str::trim).filter(|n| !n.is_empty()).ok_or_else(|| bad(cmd, "name names the query"))?.to_string();
    let new_name =
        str_param(p, "newName").map(str::trim).filter(|n| !n.is_empty()).ok_or_else(|| bad(cmd, "newName names the query's new name"))?.to_string();
    if new_name.chars().count() > 255 {
        return Err(bad(cmd, "newName cannot be longer than 255 characters"));
    }
    let mut previous = String::new();
    edit(s, |cx| {
        let Some(idx) = cx.wb.sql_queries.iter().position(|q| same_name(&q.name, &name)) else {
            return Err(bad(cmd, format!("no saved SQL query named `{name}`")));
        };
        if cx.wb.sql_queries.iter().enumerate().any(|(i, q)| i != idx && same_name(&q.name, &new_name)) {
            return Err(bad(cmd, format!("a saved SQL query named `{new_name}` already exists")));
        }
        previous = cx.wb.sql_queries[idx].name.clone();
        cx.wb.sql_queries[idx].name = new_name.clone();
        Ok(())
    })?;
    if let Ok(d) = s.doc_mut() {
        for rec in &mut d.sql_outputs {
            if same_name(&rec.name, &previous) {
                rec.name = new_name.clone();
            }
        }
    }
    Ok(json!({"name": new_name, "previous": previous}))
}

/// Deletes a saved query definition. Its result cells stay where they are; only the definition
/// and refresh mark go. Undo brings the definition back with the same target.
fn sql_delete(s: &mut Session, p: &Json) -> Result<Json> {
    let cmd = "data.sqlDelete";
    let name = str_param(p, "name").map(str::trim).filter(|n| !n.is_empty()).ok_or_else(|| bad(cmd, "name names the query"))?.to_string();
    let mut deleted = String::new();
    edit(s, |cx| {
        let Some(idx) = cx.wb.sql_queries.iter().position(|q| same_name(&q.name, &name)) else {
            return Err(bad(cmd, format!("no saved SQL query named `{name}`")));
        };
        deleted = cx.wb.sql_queries.remove(idx).name;
        Ok(())
    })?;
    Ok(json!({"deleted": deleted, "keptResult": true}))
}

/// Copies a saved query as a new, unbound definition (no result area), with a unique name.
fn sql_duplicate(s: &mut Session, p: &Json) -> Result<Json> {
    let cmd = "data.sqlDuplicate";
    let name = str_param(p, "name").map(str::trim).filter(|n| !n.is_empty()).ok_or_else(|| bad(cmd, "name names the query"))?.to_string();
    let requested = str_param(p, "newName").map(str::trim).filter(|n| !n.is_empty()).map(str::to_string);
    let (source_name, new_name) = sql_duplicate_plan(s, &name, requested.as_deref()).map_err(|e| bad(cmd, e))?;
    edit(s, |cx| {
        let Some(src) = cx.wb.sql_queries.iter().find(|q| same_name(&q.name, &source_name)).cloned() else {
            return Err(bad(cmd, format!("no saved SQL query named `{source_name}`")));
        };
        let mut copy = src;
        copy.name = new_name.clone();
        copy.rows = 0;
        copy.cols = 0;
        copy.starred = false;
        cx.wb.sql_queries.push(copy);
        Ok(())
    })?;
    Ok(json!({"name": new_name, "source": source_name}))
}

fn sql_duplicate_plan(s: &Session, name: &str, requested: Option<&str>) -> std::result::Result<(String, String), String> {
    let d = s.doc().map_err(|e| e.to_string())?;
    let Some(src) = d.wb.sql_queries.iter().find(|q| same_name(&q.name, name)) else {
        return Err(format!("no saved SQL query named `{name}`"));
    };
    if let Some(new_name) = requested {
        if new_name.chars().count() > 255 {
            return Err("newName cannot be longer than 255 characters".into());
        }
        if d.wb.sql_queries.iter().any(|q| same_name(&q.name, new_name)) {
            return Err(format!("a saved SQL query named `{new_name}` already exists"));
        }
        return Ok((src.name.clone(), new_name.to_string()));
    }
    let base = format!("{} copy", src.name);
    if !d.wb.sql_queries.iter().any(|q| same_name(&q.name, &base)) {
        return Ok((src.name.clone(), base));
    }
    for i in 2..=9999 {
        let candidate = format!("{base} {i}");
        if !d.wb.sql_queries.iter().any(|q| same_name(&q.name, &candidate)) {
            return Ok((src.name.clone(), candidate));
        }
    }
    Err("too many copies of this query already exist".into())
}

/// The SQL queries saved with the workbook, in the order they are refreshed.
fn sql_list(s: &mut Session, _: &Json) -> Result<Json> {
    let d = s.doc()?;
    let queries: Vec<Json> =
        d.wb.sql_queries
            .iter()
            .map(|q| {
                let epoch = d.sql_sheet_epochs.get(&q.sheet).copied();
                json!({
                    "name": q.name, "sql": q.sql, "sheet": q.sheet, "at": q.at, "rows": q.rows, "cols": q.cols,
                    "header": q.header, "tables": tables_json(&q.tables),
                    "starred": q.starred, "bound": q.rows > 0 && q.cols > 0,
                    "authorized": record_matches_recipe(d, q, epoch),
                })
            })
            .collect();
    Ok(json!({"queries": queries}))
}

/// Every sheet as a table the SQL can name: ready (with the range and columns it loads as),
/// empty, or too large (with the limit and a smaller range to name through `tables` instead).
/// A dialog listing tables from this answer never offers a sheet the query cannot read.
fn sql_tables(s: &mut Session, p: &Json) -> Result<Json> {
    let header = bool_param(p, "header").unwrap_or(true);
    let wb = s.doc()?.wb.clone();
    let sheets: Vec<(usize, String)> = wb.sheets.iter().enumerate().map(|(i, sh)| (i, sh.name.clone())).collect();
    let mut tables = Vec::with_capacity(sheets.len());
    for (i, name) in &sheets {
        tables.push(table_entry(&wb, *i, name, header)?);
    }
    Ok(json!({"tables": tables}))
}

/// Refreshes one saved query: verifies where its previous answer is, computes the new answer and
/// writes it and the recipe in one edit. Any failure returns before a single cell is changed.
fn refresh_one(s: &mut Session, q: &cella_model::sql::SqlQuery, authorize: bool) -> std::result::Result<Json, Fail> {
    let cmd = "data.sqlRefresh";
    let doc = s.doc().map_err(from_engine)?;
    let wb = doc.wb.clone();
    if q.rows == 0 || q.cols == 0 {
        return Err(Fail::new(
            "definitionOnly",
            format!(
                "query `{}` is saved as a definition only and has no result area to refresh; write it with data.sqlQuery to bind it to a sheet",
                q.name
            ),
        ));
    }
    let Some(sheet_idx) = wb.sheet_index(&q.sheet) else {
        return Err(Fail::new("targetMissing", format!("result sheet \"{}\" no longer exists; choose a new target with data.sqlQuery", q.sheet)));
    };
    let sheet = wb.sheet(sheet_idx).ok_or_else(|| Fail::new("noDocument", "no workbook open"))?;
    let sheet_name = sheet.name.clone();
    if sheet.is_chart_sheet() {
        return Err(Fail::new("targetMissing", format!("result sheet \"{sheet_name}\" is a chart sheet and cannot hold a SQL result")));
    }
    let anchor = CellRef::parse(&q.at).ok_or_else(|| Fail::new("badTarget", format!("the saved target `{}` is not a cell", q.at)))?;
    if q.cols > cella_core::MAX_COLS || q.rows > cella_core::MAX_ROWS || (q.rows as u64) * (q.cols as u64) > cella_sql::MAX_CELLS as u64 {
        return Err(Fail::new("badTarget", format!("query `{}` names a result area larger than a sheet or the result limit", q.name)));
    }
    let current_epoch = doc.sql_sheet_epochs.get(&sheet_name).copied().unwrap_or(0);
    let record = output_record(doc, &q.name).cloned();
    let old_rect = recipe_rect(q);
    let mut old_verified = false;
    match &record {
        Some(r) => {
            if !same_name(&r.sheet, &sheet_name) {
                return Err(Fail::new(
                    "definitionChanged",
                    format!("query `{}` was moved since its result was written; write it again with data.sqlQuery", q.name),
                ));
            }
            if r.sheet_epoch != current_epoch {
                return Err(Fail::new(
                    "sheetRecreated",
                    format!("result sheet \"{sheet_name}\" was recreated after query `{}` last wrote it; nothing was overwritten", q.name),
                ));
            }
            if r.at != anchor.a1() || r.rows != q.rows || r.cols != q.cols || r.header != q.header || r.sql != q.sql || r.tables != q.tables {
                return Err(Fail::new(
                    "definitionChanged",
                    format!("query `{}` changed since its result was written; write it again with data.sqlQuery", q.name),
                ));
            }
            let rect = RangeRef::new(anchor, CellRef::new(anchor.row + q.rows - 1, anchor.col + q.cols - 1));
            let now = read_snapshot(sheet, rect);
            if now != r.snapshot {
                let first = first_snapshot_difference(&r.snapshot, &now, rect);
                return Err(Fail::at(
                    "outputModified",
                    format!("the previous result of `{}` was changed on sheet \"{sheet_name}\"; nothing was overwritten", q.name),
                    &sheet_name,
                    first,
                ));
            }
            old_verified = true;
        }
        None => {
            if !authorize {
                return Err(Fail::new(
                    "needsAuthorization",
                    format!(
                        "query `{}` came with the file and has not been trusted in this session; review its source and target and refresh with authorize",
                        q.name
                    ),
                ));
            }
        }
    }
    let tables = if q.tables.is_empty() { None } else { Some(tables_json(&q.tables)) };
    let core = run_core(&wb, &q.sql, tables.as_ref(), q.header).map_err(|f| Fail::new("queryFailed", f.msg))?;
    if core.columns.is_empty() {
        return Err(Fail::new("queryFailed", "the query returned no columns"));
    }
    let width = core.columns.len();
    let data_rows = core.rows.len();
    if anchor.col as u64 + width as u64 > cella_core::MAX_COLS as u64 || anchor.row as u64 + 1 + data_rows as u64 > cella_core::MAX_ROWS as u64 {
        return Err(Fail::new(
            "doesNotFit",
            format!(
                "the answer ({} rows × {} columns at {}) does not fit on a sheet ({}×{}): move the target or shrink the query",
                data_rows,
                width,
                anchor.a1(),
                cella_core::MAX_COLS,
                cella_core::MAX_ROWS
            ),
        ));
    }
    let new_rect = result_rect(anchor, data_rows, width);
    let old_rect = old_rect.unwrap_or(new_rect);
    // Cells the new answer reaches outside the old area must be empty: expanding over someone's
    // values is never done automatically.
    for row in new_rect.start.row..=new_rect.end.row {
        for col in new_rect.start.col..=new_rect.end.col {
            let at = CellRef::new(row, col);
            if old_rect.contains(at) {
                continue;
            }
            if let Some(cell) = sheet.cell(at)
                && (!cell.value.is_empty() || cell.formula.is_some())
            {
                return Err(Fail::at(
                    "targetNotEmpty",
                    format!("the new result of `{}` would overwrite {} on sheet \"{sheet_name}\"", q.name, at.a1()),
                    &sheet_name,
                    RangeRef::cell(at),
                ));
            }
        }
    }
    // The old answer's cells being cleared must not be formulas when the old answer came from a
    // file and was never verified against a snapshot: refusing is safer than clearing a formula.
    if !old_verified {
        for row in old_rect.start.row..=old_rect.end.row {
            for col in old_rect.start.col..=old_rect.end.col {
                let at = CellRef::new(row, col);
                if new_rect.contains(at) {
                    continue;
                }
                if let Some(cell) = sheet.cell(at)
                    && cell.formula.is_some()
                {
                    return Err(Fail::at(
                        "outputModified",
                        format!("the previous result of `{}` holds a formula at {} on sheet \"{sheet_name}\"; nothing was cleared", q.name, at.a1()),
                        &sheet_name,
                        RangeRef::cell(at),
                    ));
                }
            }
        }
    }
    if let Some((source_name, r)) = source_conflict(&core.sources, &core.referenced, sheet_idx, new_rect) {
        return Err(Fail::at(
            "overwritesSource",
            format!("the new result of `{}` would overwrite the source range {source_name}!{} of this query", q.name, r.a1()),
            &sheet_name,
            r,
        ));
    }
    if let Some((source_name, r)) = source_conflict(&core.sources, &core.referenced, sheet_idx, old_rect) {
        return Err(Fail::at(
            "overwritesSource",
            format!("refreshing `{}` would clear the source range {source_name}!{} of this query", q.name, r.a1()),
            &sheet_name,
            r,
        ));
    }
    if let Some(other) = other_query_overlap(&wb, Some(&q.name), &sheet_name, new_rect) {
        return Err(Fail::at(
            "overlapsOtherQuery",
            format!("the new result of `{}` would overlap the result of query `{other}`", q.name),
            &sheet_name,
            new_rect,
        ));
    }
    for rect in [new_rect, old_rect] {
        if let Some(m) = merge_conflict(sheet, rect) {
            return Err(Fail::at(
                "mergedCells",
                format!("refreshing `{}` would touch merged cells {} on sheet \"{sheet_name}\"", q.name, m.a1()),
                &sheet_name,
                m,
            ));
        }
        if let Some(r) = spill_conflict(sheet, rect) {
            return Err(Fail::at(
                "arrayOverlap",
                format!("refreshing `{}` would touch the spilled array at {} on sheet \"{sheet_name}\"", q.name, r.a1()),
                &sheet_name,
                r,
            ));
        }
        if let Some(r) = array_conflict(sheet, rect) {
            return Err(Fail::at(
                "arrayOverlap",
                format!("refreshing `{}` would change part of the array at {} on sheet \"{sheet_name}\"", q.name, r.a1()),
                &sheet_name,
                r,
            ));
        }
        if let Some((c, msg)) = protection_conflict(doc, &wb, sheet_idx, rect) {
            return Err(Fail::at(
                "protected",
                format!("refreshing `{}` cannot change {} on protected sheet \"{sheet_name}\": {msg}", q.name, c.a1()),
                &sheet_name,
                RangeRef::cell(c),
            ));
        }
    }
    let new_rows = core.rows.clone();
    let new_columns = core.columns.clone();
    let recipe = {
        let mut r = q.clone();
        r.sheet = sheet_name.clone();
        r.at = anchor.a1();
        r.rows = (data_rows + 1) as u32;
        r.cols = width as u32;
        r
    };
    let write_name = q.name.clone();
    let target_name = sheet_name.clone();
    let touched = {
        let clear_old = Some(old_rect);
        let columns = new_columns.clone();
        let rows = new_rows.clone();
        edit(s, move |cx| {
            let idx = cx.wb.sheet_index(&target_name).ok_or_else(|| EngineError::Other("result sheet disappeared".into()))?;
            let mut touched: Vec<CellRef> = Vec::new();
            {
                let sh = cx.sheet_mut(idx)?;
                if let Some(old) = clear_old {
                    touched.extend(clear_outside(sh, old, Some(new_rect)));
                }
                write_table(sh, anchor, &columns, &rows, &mut touched);
            }
            for c in &touched {
                cx.touch(idx, *c);
            }
            match saved_index(&cx.wb, &write_name) {
                Some(i) => cx.wb.sql_queries[i] = recipe,
                None => cx.wb.sql_queries.push(recipe),
            }
            Ok(touched.len())
        })?
    };
    let _ = touched;
    let new_record = SqlOutputRecord {
        name: q.name.clone(),
        sheet: sheet_name.clone(),
        sheet_epoch: current_epoch,
        at: anchor.a1(),
        rows: (data_rows + 1) as u32,
        cols: width as u32,
        header: q.header,
        sql: q.sql.clone(),
        tables: q.tables.clone(),
        snapshot: written_snapshot(&new_columns, &new_rows),
    };
    if let Ok(d) = s.doc_mut() {
        d.sql_outputs.retain(|r| !same_name(&r.name, &q.name));
        d.sql_outputs.push(new_record);
    }
    let _ = cmd;
    Ok(json!({
        "name": q.name, "status": "refreshed", "sheet": sheet_name, "at": anchor.a1(),
        "rows": data_rows, "cols": width, "range": new_rect.a1(),
    }))
}

fn first_snapshot_difference(a: &OutputSnapshot, b: &OutputSnapshot, rect: RangeRef) -> RangeRef {
    let cell = |(r, c): (u32, u32)| CellRef::new(rect.start.row + r, rect.start.col + c);
    let mut i = 0usize;
    let mut j = 0usize;
    while i < a.len() || j < b.len() {
        match (a.get(i), b.get(j)) {
            (Some(x), Some(y)) if x == y => {
                i += 1;
                j += 1;
            }
            (Some(x), Some(y)) => {
                let (xr, xc) = (x.0, x.1);
                let (yr, yc) = (y.0, y.1);
                return RangeRef::cell(cell(if (xr, xc) <= (yr, yc) { (xr, xc) } else { (yr, yc) }));
            }
            (Some(x), None) => return RangeRef::cell(cell((x.0, x.1))),
            (None, Some(y)) => return RangeRef::cell(cell((y.0, y.1))),
            (None, None) => break,
        }
    }
    rect
}

/// Refreshes the SQL queries saved with the workbook: each one re-reads its sheets and rewrites its
/// answer. Names one query, or every query when the name is empty.
fn sql_refresh(s: &mut Session, p: &Json) -> Result<Json> {
    let cmd = "data.sqlRefresh";
    let only = str_param(p, "name").map(str::to_string).filter(|n| !n.trim().is_empty());
    let authorize = bool_param(p, "authorize").unwrap_or(false);
    let saved: Vec<cella_model::sql::SqlQuery> = s.doc()?.wb.sql_queries.clone();
    if let Some(only_name) = &only {
        let Some(q) = saved.iter().find(|q| same_name(&q.name, only_name)).cloned() else {
            return Err(bad(cmd, format!("no saved SQL query named `{only_name}`")));
        };
        let result = match refresh_one(s, &q, authorize) {
            Ok(item) => json!({
                "refreshed": 1, "errors": [], "queries": 1, "attempted": 1,
                "results": [item], "skipped": [],
            }),
            Err(f) => {
                let mut item = f.item(&q.name);
                let sheet = f.conflict.as_ref().and_then(|c| c.get("sheet")).and_then(Json::as_str).unwrap_or(&q.sheet).to_string();
                item["sheet"] = json!(sheet);
                json!({
                    "refreshed": 0, "errors": [item], "queries": 1, "attempted": 1,
                    "results": [{"name": q.name, "status": "failed", "code": f.code, "error": f.msg, "sheet": sheet}], "skipped": [],
                })
            }
        };
        return Ok(result);
    }
    if saved.is_empty() {
        return Ok(json!({"refreshed": 0, "errors": [], "queries": 0, "attempted": 0, "results": [], "skipped": []}));
    }
    let doc = s.doc()?;
    let untrusted: Vec<bool> = saved
        .iter()
        .map(|q| {
            let epoch = doc.sql_sheet_epochs.get(&q.sheet).copied();
            !record_matches_recipe(doc, q, epoch)
        })
        .collect();
    // Order a batch so a query that reads another query's result sheet runs after it. A cycle of
    // such dependencies is skipped with a reason instead of refreshing on stale or partial data.
    let n = saved.len();
    let idents: Vec<Vec<String>> = saved.iter().map(|q| sql_identifiers(&q.sql)).collect();
    let mut deps: Vec<Vec<usize>> = vec![Vec::new(); n];
    for i in 0..n {
        for j in 0..n {
            if i == j || saved[j].rows == 0 || saved[j].cols == 0 || saved[j].sheet.trim().is_empty() {
                continue;
            }
            if !same_name(&saved[i].sheet, &saved[j].sheet) && sql_names(&idents[i], &saved[j].sheet) {
                deps[i].push(j);
            }
        }
    }
    let mut ordered: Vec<usize> = Vec::with_capacity(n);
    let mut done = vec![false; n];
    loop {
        let mut progressed = false;
        for i in 0..n {
            if !done[i] && deps[i].iter().all(|j| done[*j]) {
                done[i] = true;
                ordered.push(i);
                progressed = true;
            }
        }
        if !progressed {
            break;
        }
    }
    let cyclic: Vec<usize> = (0..n).filter(|i| !done[*i]).collect();
    let mut refreshed = 0usize;
    let mut errors: Vec<Json> = Vec::new();
    let mut results: Vec<Json> = Vec::new();
    let mut skipped: Vec<Json> = Vec::new();
    let mut attempted = 0usize;
    for i in ordered.into_iter().chain(cyclic.iter().copied()) {
        if cyclic.contains(&i) {
            let q = &saved[i];
            skipped.push(json!({
                "name": q.name, "sheet": q.sheet, "code": "dependencyCycle",
                "reason": "this query and at least one other query read each other's result sheet, so their refresh order is unclear",
            }));
            results.push(json!({"name": q.name, "sheet": q.sheet, "status": "skipped", "code": "dependencyCycle"}));
            continue;
        }
        let (q, untrusted) = (&saved[i], untrusted[i]);
        if q.rows == 0 || q.cols == 0 {
            skipped.push(json!({"name": q.name, "sheet": q.sheet, "code": "definitionOnly", "reason": "the query is saved as a definition only and does not refresh a sheet"}));
            results.push(json!({"name": q.name, "sheet": q.sheet, "status": "skipped", "code": "definitionOnly"}));
            continue;
        }
        if untrusted {
            let has_any = s.doc().ok().is_some_and(|d| output_record(d, &q.name).is_some());
            if !has_any {
                skipped.push(json!({"name": q.name, "sheet": q.sheet, "code": "needsAuthorization", "reason": "the query came with the file and needs authorization before a refresh"}));
                results.push(json!({"name": q.name, "sheet": q.sheet, "status": "skipped", "code": "needsAuthorization"}));
                continue;
            }
        }
        attempted += 1;
        match refresh_one(s, q, false) {
            Ok(item) => {
                refreshed += 1;
                results.push(item);
            }
            Err(f) => {
                let mut item = f.item(&q.name);
                let sheet = f.conflict.as_ref().and_then(|c| c.get("sheet")).and_then(Json::as_str).unwrap_or(&q.sheet).to_string();
                item["sheet"] = json!(sheet);
                errors.push(item);
                results.push(json!({"name": q.name, "sheet": sheet, "status": "failed", "code": f.code, "error": f.msg}));
            }
        }
    }
    Ok(json!({
        "refreshed": refreshed, "errors": errors, "queries": saved.len(),
        "attempted": attempted, "results": results, "skipped": skipped,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filled() -> Session {
        let mut s = Session::new();
        s.new_workbook();
        s.execute("sheet.rename", json!({"sheet": 0, "name": "Sales"})).unwrap();
        s.execute(
            "range.setValues",
            json!({"range": "A1:B5", "values": [
                ["Region", "Amount"], ["West", "10"], ["East", "5"], ["West", "7"], ["East", "3"]
            ]}),
        )
        .unwrap();
        s
    }

    /// The engine is a bundled C++ library behind a feature the gate leaves off: without it the
    /// command says so, which is the half of this that every build can be held to.
    #[test]
    fn without_an_engine_the_command_says_so() {
        if cella_sql::available() {
            return;
        }
        let mut s = filled();
        let e = s.execute("data.sqlQuery", json!({"sql": "SELECT 1"})).unwrap_err();
        assert!(e.to_string().contains("no SQL engine"), "{e}");
    }

    #[test]
    fn the_arguments_are_checked() {
        let mut s = filled();
        assert!(s.execute("data.sqlQuery", json!({})).is_err(), "sql is required");
        if !cella_sql::available() {
            return;
        }
        let e = s.execute("data.sqlQuery", json!({"sql": "SELECT 1", "at": "nowhere"})).unwrap_err();
        assert!(e.to_string().contains("not a cell"), "{e}");
    }

    /// A group-and-rank over the sheet's own table, written as SQL and written back to a sheet.
    #[test]
    fn a_query_groups_the_sheet_and_writes_the_answer_down() {
        if !cella_sql::available() {
            return;
        }
        let mut s = filled();
        let r = s
            .execute(
                "data.sqlQuery",
                json!({
                    "sql": "SELECT Region, SUM(Amount) AS Total FROM Sales GROUP BY Region ORDER BY Total DESC",
                    "to": "Summary",
                }),
            )
            .unwrap();
        assert_eq!(r["sheet"], json!("Summary"));
        assert_eq!(r["rows"], json!(2));
        assert_eq!(r["columns"], json!(["Region", "Total"]));
        let first = s.execute("cell.get", json!({"sheet": "Summary", "cell": "A2"})).unwrap();
        assert_eq!(first["value"], json!("West"), "West is 17 against East's 8: {r}");
        let total = s.execute("cell.get", json!({"sheet": "Summary", "cell": "B2"})).unwrap();
        assert_eq!(total["value"], json!(17.0));
    }

    /// A join across two sheets, which is the reason to reach for SQL at all.
    #[test]
    fn a_query_joins_two_sheets() {
        if !cella_sql::available() {
            return;
        }
        let mut s = filled();
        s.execute("home.insertSheet", json!({"name": "Codes"})).unwrap();
        s.execute("range.setValues", json!({"sheet": "Codes", "range": "A1:B3", "values": [["Region", "Code"], ["West", "W"], ["East", "E"]]}))
            .unwrap();
        let r = s
            .execute(
                "data.sqlQuery",
                json!({
                    "sql": "SELECT Sales.Region, Codes.Code, SUM(Sales.Amount) AS Total FROM Sales JOIN Codes ON Sales.Region = Codes.Region GROUP BY 1, 2 ORDER BY 3 DESC",
                    "to": "Joined",
                }),
            )
            .unwrap();
        assert_eq!(r["rows"], json!(2), "{r}");
        let west = s.execute("cell.get", json!({"sheet": "Joined", "cell": "B2"})).unwrap();
        assert_eq!(west["value"], json!("W"));
    }

    /// A saved query is a recipe: change the sheet it reads, refresh it, and its answer follows.
    #[test]
    fn a_saved_query_refreshes_against_the_sheet_it_reads() {
        if !cella_sql::available() {
            return;
        }
        let mut s = filled();
        s.execute(
            "data.sqlQuery",
            json!({
                "sql": "SELECT SUM(Amount) AS Total FROM Sales",
                "name": "Total sales",
                "to": "Summary",
            }),
        )
        .unwrap();
        let before = s.execute("cell.get", json!({"sheet": "Summary", "cell": "A2"})).unwrap();
        assert_eq!(before["value"], json!(25.0), "10 + 5 + 7 + 3");
        // The data moves; a refresh brings the total with it.
        s.execute("cell.set", json!({"cell": "B2", "input": "100"})).unwrap();
        let r = s.execute("data.sqlRefresh", json!({})).unwrap();
        assert_eq!(r["refreshed"], json!(1), "{r}");
        let after = s.execute("cell.get", json!({"sheet": "Summary", "cell": "A2"})).unwrap();
        assert_eq!(after["value"], json!(115.0), "{after}");
    }

    #[test]
    fn refresh_all_reaches_the_saved_queries_too() {
        if !cella_sql::available() {
            return;
        }
        let mut s = filled();
        s.execute("data.sqlQuery", json!({"sql": "SELECT COUNT(*) AS n FROM Sales", "name": "Rows", "to": "Summary"})).unwrap();
        s.execute("range.setValues", json!({"range": "A6:B6", "values": [["North", "1"]]})).unwrap();
        let r = s.execute("data.refreshAll", json!({})).unwrap();
        assert_eq!(r["sql"]["refreshed"], json!(1), "{r}");
        let count = s.execute("cell.get", json!({"sheet": "Summary", "cell": "A2"})).unwrap();
        assert_eq!(count["value"], json!(5.0), "the fifth row is in: {count}");
    }

    #[test]
    fn a_named_query_is_saved_once_and_replaces_itself() {
        let mut s = filled();
        if !cella_sql::available() {
            return;
        }
        s.execute("data.sqlQuery", json!({"sql": "SELECT 1", "name": "One", "to": "Summary"})).unwrap();
        s.execute("data.sqlQuery", json!({"sql": "SELECT 2", "name": "One", "to": "Summary"})).unwrap();
        let saved = s.doc().unwrap().wb.sql_queries.len();
        assert_eq!(saved, 1, "the same name is one query");
        assert_eq!(s.doc().unwrap().wb.sql_queries[0].sql, "SELECT 2");
    }

    /// A refresh that cannot run names the failed query and its reason, and changes nothing at all:
    /// the previous answer stays on the sheet (no `#ERROR` cell is written). The error is shown to
    /// the user by every UI entry point (covered by the SQL window and pane tests).
    #[test]
    fn a_failed_refresh_records_the_error_and_changes_nothing() {
        if !cella_sql::available() {
            return;
        }
        let mut s = filled();
        s.execute("data.sqlQuery", json!({"sql": "SELECT SUM(Amount) AS Total FROM Sales", "name": "One", "to": "Summary"})).unwrap();
        s.execute("cell.set", json!({"cell": "B1", "input": "Amt"})).unwrap();
        let before = s.doc().unwrap().wb.clone();
        let before_undo = s.doc().unwrap().undo.len();
        let before_selection = s.doc().unwrap().selection.clone();
        let r = s.execute("data.sqlRefresh", json!({})).unwrap();
        assert_eq!(r["refreshed"], json!(0), "{r}");
        assert_eq!(r["errors"].as_array().map(Vec::len), Some(1), "{r}");
        assert_eq!(r["errors"][0]["query"], json!("One"), "{r}");
        assert!(r["errors"][0]["error"].as_str().unwrap_or_default().contains("Amount"), "{r}");
        assert!(std::sync::Arc::ptr_eq(&s.doc().unwrap().wb, &before), "nothing in the workbook changed");
        assert_eq!(s.doc().unwrap().undo.len(), before_undo);
        assert_eq!(s.doc().unwrap().selection, before_selection);
        let cell = s.execute("cell.get", json!({"sheet": "Summary", "cell": "A1"})).unwrap();
        assert_eq!(cell["value"], json!("Total"), "the old answer stays readable: {cell}");
        let total = s.execute("cell.get", json!({"sheet": "Summary", "cell": "A2"})).unwrap();
        assert_eq!(total["value"], json!(25.0), "{total}");
    }

    #[test]
    fn the_list_names_what_a_refresh_would_run() {
        if !cella_sql::available() {
            return;
        }
        let mut s = filled();
        s.execute("data.sqlQuery", json!({"sql": "SELECT 1", "name": "One", "to": "Summary"})).unwrap();
        let listed = s.execute("data.sqlList", json!({})).unwrap();
        let rows = listed["queries"].as_array().cloned().unwrap_or_default();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["name"], json!("One"));
        assert_eq!(rows[0]["sheet"], json!("Summary"));
        assert_eq!(rows[0]["at"], json!("A1"));
    }

    /// A workbook whose queryable sheets are not the English first sheet: a Chinese first sheet,
    /// a second sheet whose name holds a space, and a last sheet with only its header row.
    fn chinese_book() -> Session {
        let mut s = Session::new();
        s.new_workbook();
        s.execute("sheet.rename", json!({"sheet": 0, "name": "销售表"})).unwrap();
        s.execute(
            "range.setValues",
            json!({"sheet": "销售表", "range": "A1:B4", "values": [
                ["地区", "金额"], ["华东", "10"], ["华北", "5"], ["华东", "7"]
            ]}),
        )
        .unwrap();
        s.execute("home.insertSheet", json!({"name": "库存 数据"})).unwrap();
        s.execute(
            "range.setValues",
            json!({"sheet": "库存 数据", "range": "A1:B3", "values": [
                ["地区", "数量"], ["华东", "100"], ["华北", "50"]
            ]}),
        )
        .unwrap();
        s.execute("home.insertSheet", json!({"name": "价格表"})).unwrap();
        s.execute("range.setValues", json!({"sheet": "价格表", "range": "A1:B1", "values": [["地区", "单价"]]})).unwrap();
        s
    }

    /// Sheets past the first are tables too: bare Chinese names as typed (the engine reads them),
    /// a name with a space in standard double quotes, a join across them, and the header-only
    /// last sheet as an empty table rather than a missing one.
    #[test]
    fn sqlcore_sheets_beyond_the_first_are_queryable() {
        if !cella_sql::available() {
            return;
        }
        let mut s = chinese_book();
        let r = s.execute("data.sqlQuery", json!({"sql": "SELECT SUM(金额) AS total FROM 销售表", "to": "汇总"})).unwrap();
        assert_eq!(r["rows"], json!(1), "{r}");
        assert_eq!(r["preview"][0][0], json!(22.0), "10 + 5 + 7: {r}");
        let r = s.execute("data.sqlQuery", json!({"sql": "SELECT SUM(\"数量\") AS total FROM \"库存 数据\"", "to": "汇总"})).unwrap();
        assert_eq!(r["preview"][0][0], json!(150.0), "100 + 50, quoted: {r}");
        let r = s
            .execute(
                "data.sqlQuery",
                json!({"sql": "SELECT COUNT(*) AS n FROM 销售表 JOIN \"库存 数据\" ON 销售表.地区 = \"库存 数据\".地区", "to": "汇总"}),
            )
            .unwrap();
        // 华东在销售表有 2 行（10、7）、库存表有 1 行，华北两表各 1 行：2×1 + 1×1 = 3。
        assert_eq!(r["preview"][0][0], json!(3.0), "both regions join: {r}");
        // The last sheet holds only a header: it is an empty table, not a missing one.
        let r = s.execute("data.sqlQuery", json!({"sql": "SELECT * FROM 价格表", "to": "汇总"})).unwrap();
        assert_eq!(r["rows"], json!(0), "{r}");
        assert_eq!(r["columns"], json!(["地区", "单价"]), "{r}");
        assert_eq!(r["preview"], json!([]), "{r}");
        let r = s.execute("data.sqlQuery", json!({"sql": "SELECT COUNT(*) AS n FROM 价格表", "to": "汇总"})).unwrap();
        assert_eq!(r["preview"][0][0], json!(0.0), "{r}");
    }

    /// An answer with no rows still writes its header, and a result aimed at a sheet the query
    /// reads leaves that sheet's own cells alone outside the anchor.
    #[test]
    fn sqlcore_empty_result_and_self_target_keep_the_source() {
        if !cella_sql::available() {
            return;
        }
        let mut s = chinese_book();
        let r = s.execute("data.sqlQuery", json!({"sql": "SELECT 地区, 金额 FROM 销售表 WHERE 金额 > 1000", "to": "结果"})).unwrap();
        assert_eq!(r["rows"], json!(0), "{r}");
        assert_eq!(r["columns"], json!(["地区", "金额"]), "{r}");
        assert_eq!(r["preview"], json!([]), "{r}");
        let header = s.execute("cell.get", json!({"sheet": "结果", "cell": "A1"})).unwrap();
        assert_eq!(header["value"], json!("地区"), "{header}");
        let r = s.execute("data.sqlQuery", json!({"sql": "SELECT SUM(金额) AS total FROM 销售表", "to": "销售表", "at": "D1"})).unwrap();
        assert_eq!(r["sheet"], json!("销售表"), "{r}");
        assert_eq!(r["preview"][0][0], json!(22.0), "{r}");
        let head = s.execute("cell.get", json!({"sheet": "销售表", "cell": "D1"})).unwrap();
        assert_eq!(head["value"], json!("total"), "{head}");
        let total = s.execute("cell.get", json!({"sheet": "销售表", "cell": "D2"})).unwrap();
        assert_eq!(total["value"], json!(22.0), "{total}");
        let own = s.execute("cell.get", json!({"sheet": "销售表", "cell": "B2"})).unwrap();
        assert_eq!(own["value"], json!(10.0), "the source cell is untouched: {own}");
    }

    /// A sheet whose used range is over the cell limit only because a formatted blank sits far
    /// away still loads, trimmed to where its values are.
    #[test]
    fn sqlcore_sparse_sheet_over_the_limit_trims_to_its_values() {
        if !cella_sql::available() {
            return;
        }
        let mut s = chinese_book();
        {
            let wb = std::sync::Arc::make_mut(&mut s.doc_mut().unwrap().wb);
            let sh = std::sync::Arc::make_mut(&mut wb.sheets[0]);
            sh.style_bands.push(cella_model::StyleBand {
                range: cella_core::RangeRef::cell(cella_core::CellRef::new(999, 16383)),
                style: cella_model::StyleId(1),
            });
        }
        let listed = s.execute("data.sqlTables", json!({})).unwrap();
        let tables = listed["tables"].as_array().cloned().unwrap_or_default();
        let first = tables.iter().find(|t| t["name"] == json!("销售表")).cloned().unwrap_or(Json::Null);
        assert_eq!(first["state"], json!("ready"), "{listed}");
        assert_eq!(first["range"], json!("A1:B4"), "{listed}");
        let r = s.execute("data.sqlQuery", json!({"sql": "SELECT SUM(金额) AS total FROM 销售表", "to": "汇总"})).unwrap();
        assert_eq!(r["preview"][0][0], json!(22.0), "{r}");
        assert!(r.get("skipped").is_none(), "trimmed, not skipped: {r}");
    }

    /// A sheet over the limit even where its values are is reported with the limit and a usable
    /// entry point, never silently missing, and it does not block a small sheet's query. Naming
    /// a smaller range through `tables` loads just that part; naming a giant range is refused
    /// before any cell is read.
    #[test]
    fn sqlcore_over_limit_sheet_is_reported_and_subrange_entry_works() {
        if !cella_sql::available() {
            return;
        }
        let mut s = chinese_book();
        s.execute("home.insertSheet", json!({"name": "巨表"})).unwrap();
        s.execute("range.setValues", json!({"sheet": "巨表", "range": "A1:B2", "values": [["地区", "金额"], ["华东", "3"]]})).unwrap();
        s.execute("range.setValues", json!({"sheet": "巨表", "range": "XFD1000", "values": [["999"]]})).unwrap();
        let listed = s.execute("data.sqlTables", json!({})).unwrap();
        let tables = listed["tables"].as_array().cloned().unwrap_or_default();
        let giant = tables.iter().find(|t| t["name"] == json!("巨表")).cloned().unwrap_or(Json::Null);
        assert_eq!(giant["state"], json!("tooLarge"), "{listed}");
        assert_eq!(giant["cells"], json!(16_384_000), "{listed}");
        assert_eq!(giant["limit"], json!(4_194_304), "{listed}");
        assert!(giant["hint"].as_str().unwrap_or_default().contains("tables"), "{giant}");
        // The small sheet next to it queries fine, and the skipped one is named in the answer.
        let r = s.execute("data.sqlQuery", json!({"sql": "SELECT SUM(金额) AS total FROM 销售表", "to": "汇总"})).unwrap();
        assert_eq!(r["preview"][0][0], json!(22.0), "{r}");
        assert_eq!(r["skipped"][0]["name"], json!("巨表"), "{r}");
        assert_eq!(r["skipped"][0]["state"], json!("tooLarge"), "{r}");
        // The entry point the hint names: a smaller range through `tables`.
        let r = s
            .execute("data.sqlQuery", json!({"sql": "SELECT SUM(金额) AS total FROM 巨表", "tables": {"巨表": "巨表!A1:B2"}, "to": "汇总"}))
            .unwrap();
        assert_eq!(r["preview"][0][0], json!(3.0), "{r}");
        assert!(r.get("skipped").is_none(), "loaded by its subrange, not skipped: {r}");
        // A giant explicit range is refused, with the limit named, before cells are read.
        let e = s.execute("data.sqlQuery", json!({"sql": "SELECT 1 AS n", "tables": {"销售表": "销售表!A1:XFD1048576"}})).unwrap_err();
        assert!(e.to_string().contains("limit"), "{e}");
    }

    /// A sheet stretched over the limit by formatting alone, holding no values at all, is empty
    /// in both commands: `data.sqlTables` says empty and a query does not report it as skipped.
    #[test]
    fn sqlcore_format_only_over_limit_sheet_is_empty_in_both_commands() {
        if !cella_sql::available() {
            return;
        }
        let mut s = chinese_book();
        s.execute("home.insertSheet", json!({"name": "空壳表"})).unwrap();
        {
            let wb = std::sync::Arc::make_mut(&mut s.doc_mut().unwrap().wb);
            let last = wb.sheets.len() - 1;
            let sh = std::sync::Arc::make_mut(&mut wb.sheets[last]);
            sh.style_bands.push(cella_model::StyleBand {
                range: cella_core::RangeRef::new(cella_core::CellRef::new(0, 0), cella_core::CellRef::new(999, 16383)),
                style: cella_model::StyleId(1),
            });
        }
        let listed = s.execute("data.sqlTables", json!({})).unwrap();
        let tables = listed["tables"].as_array().cloned().unwrap_or_default();
        let shell = tables.iter().find(|t| t["name"] == json!("空壳表")).cloned().unwrap_or(Json::Null);
        assert_eq!(shell["state"], json!("empty"), "{listed}");
        let r = s.execute("data.sqlQuery", json!({"sql": "SELECT SUM(金额) AS total FROM 销售表", "to": "汇总"})).unwrap();
        assert_eq!(r["preview"][0][0], json!(22.0), "{r}");
        assert!(r.get("skipped").is_none(), "empty is not tooLarge: {r}");
    }

    /// An answer that would run off the sheet is refused before its sheet is created or any
    /// cell is written.
    #[test]
    fn sqlcore_result_past_the_edge_is_refused_before_writing() {
        if !cella_sql::available() {
            return;
        }
        let mut s = chinese_book();
        let before = s.doc().unwrap().wb.sheets.len();
        let e = s.execute("data.sqlQuery", json!({"sql": "SELECT 1 AS n, 2 AS m", "to": "越界", "at": "XFD1"})).unwrap_err();
        assert!(e.to_string().contains("does not fit"), "{e}");
        let e = s.execute("data.sqlQuery", json!({"sql": "SELECT 1 AS n", "to": "越界", "at": "A1048576"})).unwrap_err();
        assert!(e.to_string().contains("does not fit"), "{e}");
        assert_eq!(s.doc().unwrap().wb.sheets.len(), before, "no result sheet was created");
    }

    /// The feature build really has the engine: a test that returns early without it must not
    /// be the only thing a `sql-engine` run shows.
    #[cfg(feature = "sql-engine")]
    #[test]
    fn sqlengine_feature_build_has_a_live_engine() {
        assert!(cella_sql::available(), "the sql-engine feature must compile the real engine in");
    }

    fn row(s: &mut Session, sheet: &str, range: &str) -> Vec<Vec<Json>> {
        let read = s.execute("sheet.read", json!({"sheet": sheet, "range": range})).unwrap();
        read["values"].as_array().map(|rows| rows.iter().map(|r| r.as_array().cloned().unwrap_or_default()).collect()).unwrap_or_default()
    }

    fn cells(s: &mut Session, sheet: &str, range: &str) -> Vec<Json> {
        row(s, sheet, range).into_iter().flatten().collect()
    }

    fn cell_json(s: &mut Session, sheet: &str, cell: &str) -> Json {
        s.execute("cell.get", json!({"sheet": sheet, "cell": cell})).unwrap()["value"].clone()
    }

    fn sql_queries(s: &mut Session) -> Vec<Json> {
        let listed = s.execute("data.sqlList", json!({})).unwrap();
        listed["queries"].as_array().cloned().unwrap_or_default()
    }

    fn skip_without_engine() -> bool {
        if cfg!(feature = "sql-engine") {
            assert!(cella_sql::available(), "sql-engine feature must make the engine available");
        }
        !cella_sql::available()
    }

    /// Case A: a refresh that shrinks from five paid orders to one clears every cell the old
    /// answer owned, keeps the sheet outside it, recalculates formulas reading the answer, and
    /// reaches zero rows with the header still in place.
    #[test]
    fn p0_a_shrinking_refresh_clears_the_old_answer_and_recalculates() {
        if skip_without_engine() {
            return;
        }
        let mut s = Session::new();
        s.new_workbook();
        s.execute("sheet.rename", json!({"sheet": 0, "name": "订单"})).unwrap();
        s.execute(
            "range.setValues",
            json!({"range": "A1:C6", "values": [
                ["城市", "金额", "状态"],
                ["上海", 150, "已付"],
                ["南京", 120, "已付"],
                ["苏州", 90, "已付"],
                ["杭州", 60, "已付"],
                ["北京", 30, "已付"],
            ]}),
        )
        .unwrap();
        let r = s
            .execute(
                "data.sqlQuery",
                json!({
                    "sql": "SELECT \"城市\", \"金额\" FROM \"订单\" WHERE \"状态\" = '已付' ORDER BY \"金额\" DESC",
                    "name": "已付明细", "to": "已付订单", "at": "A1",
                }),
            )
            .unwrap();
        assert_eq!(r["rows"], json!(5), "{r}");
        assert_eq!(r["width"], json!(2), "{r}");
        assert_eq!(r["sheet"], json!("已付订单"), "{r}");
        assert_eq!(r["at"], json!("A1"), "{r}");
        assert_eq!(row(&mut s, "已付订单", "A1:B6")[1], vec![json!("上海"), json!(150.0)]);

        s.execute("sheet.activate", json!({"sheet": "已付订单"})).unwrap();
        s.execute("cell.set", json!({"cell": "D1", "input": "保留"})).unwrap();
        s.execute("cell.set", json!({"cell": "D2", "input": "=SUM(B2:B6)"})).unwrap();
        s.execute("sheet.activate", json!({"sheet": "订单"})).unwrap();
        s.execute("range.setValues", json!({"range": "C3:C6", "values": [["待付"], ["待付"], ["待付"], ["待付"]]})).unwrap();

        let refreshed = s.execute("data.sqlRefresh", json!({"name": "已付明细"})).unwrap();
        assert_eq!(refreshed["refreshed"], json!(1), "{refreshed}");
        assert_eq!(refreshed["errors"], json!([]), "{refreshed}");

        let values = row(&mut s, "已付订单", "A1:D6");
        assert_eq!(values[0], vec![json!("城市"), json!("金额"), Json::Null, json!("保留")], "header kept, D1 untouched");
        assert_eq!(values[1], vec![json!("上海"), json!(150.0), Json::Null, json!(150.0)], "only Shanghai is paid; D2 sums it");
        for r in 2..6 {
            assert_eq!(values[r], vec![Json::Null, Json::Null, Json::Null, Json::Null], "stale row {} cleared: {values:?}", r + 1);
        }
        assert_eq!(cell_json(&mut s, "已付订单", "D1"), json!("保留"), "D1 outside the answer is untouched");
        let d2 = s.execute("cell.get", json!({"sheet": "已付订单", "cell": "D2"})).unwrap();
        assert_eq!(d2["value"], json!(150.0), "the formula on the sheet recalculates: {d2}");
        assert_eq!(d2["formula"], json!("=SUM(B2:B6)"), "{d2}");
        let listed = sql_queries(&mut s);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0]["rows"], json!(2), "the recipe counts the header: {listed:?}");
        assert_eq!(listed[0]["cols"], json!(2), "{listed:?}");

        s.execute("sheet.activate", json!({"sheet": "订单"})).unwrap();
        s.execute("cell.set", json!({"cell": "C2", "input": "待付"})).unwrap();
        let refreshed = s.execute("data.sqlRefresh", json!({"name": "已付明细"})).unwrap();
        assert_eq!(refreshed["refreshed"], json!(1), "{refreshed}");
        assert_eq!(refreshed["errors"], json!([]), "{refreshed}");
        let values = row(&mut s, "已付订单", "A1:D6");
        assert_eq!(values[0], vec![json!("城市"), json!("金额"), Json::Null, json!("保留")]);
        assert_eq!(values[1], vec![Json::Null, Json::Null, Json::Null, json!(0.0)], "the sum goes to zero: {values:?}");
        for (i, r) in values.iter().enumerate().skip(2) {
            assert_eq!(r, &vec![Json::Null, Json::Null, Json::Null, Json::Null], "row {}: {values:?}", i + 1);
        }
        assert_eq!(cell_json(&mut s, "已付订单", "D1"), json!("保留"));
        assert_eq!(cell_json(&mut s, "已付订单", "D2"), json!(0.0), "nothing matches now, so the sum is zero");
        let listed = sql_queries(&mut s);
        assert_eq!(listed[0]["rows"], json!(1), "header only: {listed:?}");
        assert_eq!(listed[0]["cols"], json!(2), "{listed:?}");
    }

    /// Case B: a refresh whose target sheet was deleted and whose source column was renamed
    /// fails without writing anything anywhere — not #ERROR into the cell, not a recreated
    /// sheet, not the active sheet's A1.
    #[test]
    fn p0_b_failed_refresh_leaves_both_sheets_and_history_alone() {
        if skip_without_engine() {
            return;
        }
        let mut s = Session::new();
        s.new_workbook();
        s.execute("sheet.rename", json!({"sheet": 0, "name": "订单"})).unwrap();
        s.execute("range.setValues", json!({"range": "A1:C3", "values": [["城市", "金额", "状态"], ["上海", 150, "已付"], ["南京", 120, "待付"]]}))
            .unwrap();
        s.execute(
            "data.sqlQuery",
            json!({
                "sql": "SELECT \"城市\", \"金额\" FROM \"订单\" WHERE \"状态\" = '已付' ORDER BY \"金额\" DESC",
                "name": "已付明细", "to": "已付订单", "at": "A1",
            }),
        )
        .unwrap();
        s.execute("home.insertSheet", json!({"name": "核对说明"})).unwrap();
        s.execute("sheet.activate", json!({"sheet": "核对说明"})).unwrap();
        s.execute("range.setValues", json!({"range": "A1:A3", "values": [["月度核对说明"], ["金额按实付统计"], ["退款另列"]]})).unwrap();
        s.execute("home.deleteSheet", json!({"sheet": "已付订单"})).unwrap();
        s.execute("sheet.activate", json!({"sheet": "订单"})).unwrap();
        s.execute("cell.set", json!({"cell": "C1", "input": "付款状态"})).unwrap();
        s.execute("sheet.activate", json!({"sheet": "核对说明"})).unwrap();

        let notes_before = cells(&mut s, "核对说明", "A1:A3");
        assert_eq!(notes_before[0], json!("月度核对说明"));
        let wb_before = s.doc().unwrap().wb.clone();
        let undo_before = s.doc().unwrap().undo.len();
        let redo_before = s.doc().unwrap().redo.len();
        let revision_before = s.doc().unwrap().revision;
        let active_before = s.doc().unwrap().wb.active_sheet;
        let selection_before = s.doc().unwrap().selection.clone();

        let refreshed = s.execute("data.sqlRefresh", json!({"name": "已付明细"})).unwrap();
        assert_eq!(refreshed["refreshed"], json!(0), "{refreshed}");
        let errors = refreshed["errors"].as_array().cloned().unwrap_or_default();
        assert_eq!(errors.len(), 1, "one failed query is named: {refreshed}");
        assert_eq!(errors[0]["query"], json!("已付明细"), "{refreshed}");
        let message = errors[0]["error"].as_str().unwrap_or_default();
        assert!(!message.is_empty(), "the reason is stated: {refreshed}");
        let code = errors[0]["code"].as_str().unwrap_or_default();
        assert!(code == "targetMissing" || code == "queryFailed", "a structured failure code is carried: {refreshed}");
        assert_eq!(errors[0]["sheet"], json!("已付订单"), "the failing target is named: {refreshed}");

        assert_eq!(cells(&mut s, "核对说明", "A1:A3"), notes_before, "the active sheet is not written");
        assert_eq!(cell_json(&mut s, "核对说明", "A1"), json!("月度核对说明"));
        assert!(s.doc().unwrap().wb.sheet_index("已付订单").is_none(), "the deleted target is not recreated");
        let d = s.doc().unwrap();
        assert!(std::sync::Arc::ptr_eq(&d.wb, &wb_before), "a failed refresh leaves the workbook untouched");
        assert_eq!(d.undo.len(), undo_before, "no undo step for a failed refresh");
        assert_eq!(d.redo.len(), redo_before);
        assert_eq!(d.revision, revision_before, "no revision bump for a failed refresh");
        assert_eq!(d.wb.active_sheet, active_before);
        assert_eq!(d.selection, selection_before);
        let listed = sql_queries(&mut s);
        assert_eq!(listed.len(), 1, "the recipe survives the failed refresh");
        assert_eq!(listed[0]["sheet"], json!("已付订单"));
    }

    /// With the target still there, a broken source column is the failure reported, and neither
    /// the source sheet nor the previous answer is touched.
    #[test]
    fn p0_b_source_failure_names_the_column_and_keeps_the_target() {
        if skip_without_engine() {
            return;
        }
        let mut s = Session::new();
        s.new_workbook();
        s.execute("sheet.rename", json!({"sheet": 0, "name": "订单"})).unwrap();
        s.execute("range.setValues", json!({"range": "A1:C3", "values": [["城市", "金额", "状态"], ["上海", 150, "已付"], ["南京", 120, "待付"]]}))
            .unwrap();
        s.execute(
            "data.sqlQuery",
            json!({
                "sql": "SELECT \"城市\", \"金额\" FROM \"订单\" WHERE \"状态\" = '已付'",
                "name": "已付明细", "to": "已付订单", "at": "A1",
            }),
        )
        .unwrap();
        s.execute("cell.set", json!({"cell": "C1", "input": "付款状态"})).unwrap();
        let before = cells(&mut s, "已付订单", "A1:B2");
        let refreshed = s.execute("data.sqlRefresh", json!({"name": "已付明细"})).unwrap();
        assert_eq!(refreshed["refreshed"], json!(0), "{refreshed}");
        let errors = refreshed["errors"].as_array().cloned().unwrap_or_default();
        assert_eq!(errors.len(), 1, "{refreshed}");
        assert_eq!(errors[0]["code"], json!("queryFailed"), "{refreshed}");
        let message = errors[0]["error"].as_str().unwrap_or_default();
        assert!(message.contains("状态") || message.contains("付款状态"), "the missing column is named: {message}");
        assert_eq!(cells(&mut s, "已付订单", "A1:B2"), before, "the previous answer stays");
        assert_eq!(cells(&mut s, "订单", "A1:C1"), vec![json!("城市"), json!("金额"), json!("付款状态")]);
    }

    /// Case C: a saved SQL query is part of the workbook file. Saving, byte-copying, reopening
    /// in a fresh session lists the recipe; opening does not run it; the first refresh after
    /// opening needs explicit authorization; after that it updates the result.
    #[test]
    fn p0_c_sql_query_roundtrips_through_xlsx_without_running_on_open() {
        if skip_without_engine() {
            return;
        }
        let unique = format!(
            "cella-sql-p0c-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0)
        );
        let dir = std::env::temp_dir().join(unique);
        std::fs::create_dir_all(&dir).unwrap();
        let save_path = dir.join("book.xlsx");
        let copy_path = dir.join("copy.xlsx");
        let again_path = dir.join("again.xlsx");

        let mut s = Session::new();
        s.new_workbook();
        s.execute("sheet.rename", json!({"sheet": 0, "name": "订单"})).unwrap();
        s.execute("range.setValues", json!({"range": "A1:B3", "values": [["城市", "金额"], ["上海", 150], ["南京", 120]]})).unwrap();
        s.execute(
            "data.sqlQuery",
            json!({
                "sql": "SELECT SUM(\"金额\") AS \"合计\" FROM \"本月\"",
                "tables": {"本月": "'订单'!A1:B3"},
                "header": true,
                "to": "月报", "at": "C4", "name": "本月合计",
            }),
        )
        .unwrap();
        let listed = sql_queries(&mut s);
        assert_eq!(listed.len(), 1, "{listed:?}");
        assert_eq!(listed[0]["name"], json!("本月合计"));
        assert_eq!(listed[0]["rows"], json!(2));
        assert_eq!(listed[0]["cols"], json!(1));
        s.execute("file.save", json!({"path": save_path.to_string_lossy()})).unwrap();
        std::fs::copy(&save_path, &copy_path).unwrap();

        let mut opened = Session::new();
        opened.execute("file.open", json!({"path": copy_path.to_string_lossy()})).unwrap();
        let listed = sql_queries(&mut opened);
        assert_eq!(listed.len(), 1, "the reopened workbook lists its SQL query: {listed:?}");
        assert_eq!(listed[0]["name"], json!("本月合计"));
        assert_eq!(listed[0]["sql"], json!("SELECT SUM(\"金额\") AS \"合计\" FROM \"本月\""));
        assert_eq!(listed[0]["sheet"], json!("月报"));
        assert_eq!(listed[0]["at"], json!("C4"));
        assert_eq!(listed[0]["rows"], json!(2), "header row plus one data row");
        assert_eq!(listed[0]["cols"], json!(1));
        assert_eq!(listed[0]["header"], json!(true));
        assert_eq!(listed[0]["tables"], json!({"本月": "'订单'!A1:B3"}));
        assert_eq!(cell_json(&mut opened, "月报", "C4"), json!("合计"));
        assert_eq!(cell_json(&mut opened, "月报", "C5"), json!(270.0));

        // Opening does not execute SQL: changing the source leaves the stored answer alone.
        opened.execute("cell.set", json!({"sheet": "订单", "cell": "B2", "input": "180"})).unwrap();
        assert_eq!(cell_json(&mut opened, "月报", "C5"), json!(270.0), "open never re-runs a query");

        // Untrusted file query: a plain refresh refuses and touches nothing.
        let refused = opened.execute("data.sqlRefresh", json!({"name": "本月合计"})).unwrap();
        assert_eq!(refused["refreshed"], json!(0), "{refused}");
        let errors = refused["errors"].as_array().cloned().unwrap_or_default();
        assert_eq!(errors.len(), 1, "{refused}");
        assert_eq!(errors[0]["code"], json!("needsAuthorization"), "{refused}");
        assert_eq!(cell_json(&mut opened, "月报", "C5"), json!(270.0), "a refused refresh writes nothing");

        // The explicit trust-and-range check: refresh with authorize, answer follows the source.
        let ok = opened.execute("data.sqlRefresh", json!({"name": "本月合计", "authorize": true})).unwrap();
        assert_eq!(ok["refreshed"], json!(1), "{ok}");
        assert_eq!(ok["errors"], json!([]), "{ok}");
        assert_eq!(cell_json(&mut opened, "月报", "C5"), json!(300.0));
        let listed = sql_queries(&mut opened);
        assert_eq!(listed[0]["rows"], json!(2));
        assert_eq!(listed[0]["cols"], json!(1));

        // Saving and reopening again still carries the recipe and the value.
        opened.execute("file.save", json!({"path": again_path.to_string_lossy()})).unwrap();
        let mut again = Session::new();
        again.execute("file.open", json!({"path": again_path.to_string_lossy()})).unwrap();
        assert_eq!(sql_queries(&mut again).len(), 1, "the query survives a second round trip");
        assert_eq!(cell_json(&mut again, "月报", "C5"), json!(300.0));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A mixed batch reports each query by name: the good one updates, the bad one keeps its
    /// previous answer and says why it failed; the counts are not one blended "refreshed".
    #[test]
    fn p0_mixed_batch_refresh_reports_each_outcome() {
        if skip_without_engine() {
            return;
        }
        let mut s = filled();
        s.execute("data.sqlQuery", json!({"sql": "SELECT SUM(Amount) AS Total FROM Sales", "name": "Good", "to": "GoodOut"})).unwrap();
        s.execute("data.sqlQuery", json!({"sql": "SELECT COUNT(*) AS n FROM Sales", "name": "Bad", "to": "BadOut"})).unwrap();
        {
            let wb = std::sync::Arc::make_mut(&mut s.doc_mut().unwrap().wb);
            let bad = wb.sql_queries.iter_mut().find(|q| q.name == "Bad").unwrap();
            bad.sql = "SELECT COUNT(*) AS n FROM MissingTable".into();
        }
        s.execute("range.setValues", json!({"range": "A6:B6", "values": [["North", "1"]]})).unwrap();
        let before_bad = cells(&mut s, "BadOut", "A1:B2");
        let r = s.execute("data.sqlRefresh", json!({})).unwrap();
        assert_eq!(r["refreshed"], json!(1), "{r}");
        assert_eq!(r["queries"], json!(2), "{r}");
        let errors = r["errors"].as_array().cloned().unwrap_or_default();
        assert_eq!(errors.len(), 1, "{r}");
        assert_eq!(errors[0]["query"], json!("Bad"), "{r}");
        assert_eq!(r["results"].as_array().map(Vec::len), Some(2), "per-item results: {r}");
        let status = |name: &str| {
            r["results"]
                .as_array()
                .and_then(|a| a.iter().find(|x| x["name"] == json!(name)))
                .and_then(|x| x["status"].as_str())
                .unwrap_or_default()
                .to_string()
        };
        assert_eq!(status("Good"), "refreshed");
        assert_eq!(status("Bad"), "failed");
        assert_eq!(r["attempted"], json!(2), "{r}");
        assert_eq!(cells(&mut s, "BadOut", "A1:B2"), before_bad, "the failed query's answer is untouched");
        assert_eq!(cell_json(&mut s, "GoodOut", "A2"), json!(26.0), "the good query sees the new row");
        assert_eq!(cell_json(&mut s, "BadOut", "A1").as_str(), Some("n"), "not #ERROR");
        // One undo reverts only the successful item of the batch; redo restores it.
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(cell_json(&mut s, "GoodOut", "A2"), json!(25.0), "one undo restores the earlier good answer");
        assert_eq!(cells(&mut s, "BadOut", "A1:B2"), before_bad, "the failed item's answer was never changed");
        s.execute("edit.redo", json!({})).unwrap();
        assert_eq!(cell_json(&mut s, "GoodOut", "A2"), json!(26.0));
    }

    fn numbers_book() -> Session {
        let mut s = Session::new();
        s.new_workbook();
        s.execute("sheet.rename", json!({"sheet": 0, "name": "Data"})).unwrap();
        s.execute("range.setValues", json!({"range": "A1:B4", "values": [["b", 2], ["a", 10], ["c", null], ["a", 10]]})).unwrap();
        s
    }

    /// Preview is read-only: it changes no cell, no recipe, no selection and no undo history, and
    /// its result is paged and sorted in memory without re-running the SQL.
    #[test]
    fn p1_preview_is_read_only_and_pages_and_sorts_the_stored_result() {
        if skip_without_engine() {
            return;
        }
        let mut s = numbers_book();
        let before = s.doc().unwrap().wb.clone();
        let undo_before = s.doc().unwrap().undo.len();
        let redo_before = s.doc().unwrap().redo.len();
        let selection_before = s.doc().unwrap().selection.clone();
        let revision_before = s.doc().unwrap().revision;
        let r = s
            .execute(
                "data.sqlPreview",
                json!({"sql": "SELECT \"colA\" AS \"t\", \"colB\" AS \"n\" FROM Data WHERE \"colB\" IS NOT NULL OR \"colA\" = 'c'", "header": false}),
            )
            .unwrap();
        let id = r["id"].as_u64().expect("preview id");
        assert_eq!(r["columns"], json!(["t", "n"]), "{r}");
        assert_eq!(r["rows"], json!(4), "{r}");
        assert_eq!(r["values"].as_array().map(Vec::len), Some(4), "{r}");
        assert_eq!(r["hasMore"], json!(false), "{r}");
        assert!(r["elapsedMs"].as_f64().is_some(), "{r}");
        let d = s.doc().unwrap();
        assert!(std::sync::Arc::ptr_eq(&d.wb, &before), "preview writes nothing");
        assert_eq!(d.undo.len(), undo_before);
        assert_eq!(d.redo.len(), redo_before);
        assert_eq!(d.selection, selection_before);
        assert_eq!(d.revision, revision_before, "preview does not bump the revision");
        assert!(d.wb.sql_queries.is_empty(), "preview saves no recipe");
        assert!(d.wb.sheets.iter().all(|sh| sh.name != "Query"), "preview creates no result sheet");
        assert_eq!(list_sql(&mut s)["queries"], json!([]));

        // Paging: two rows from offset 1, one column from colOffset 1.
        let page = s.execute("data.sqlPreviewPage", json!({"id": id, "offset": 1, "rows": 2, "colOffset": 1, "colCount": 1})).unwrap();
        assert_eq!(page["columns"], json!(["n"]), "{page}");
        assert_eq!(page["rowCount"], json!(2), "{page}");
        assert_eq!(page["totalRows"], json!(4), "{page}");
        assert_eq!(page["colOffset"], json!(1), "{page}");
        assert_eq!(page["hasMore"], json!(true), "{page}");
        assert_eq!(page["values"], json!([[10.0], [null]]), "{page}");

        // Sorting is over the whole result and stable: null always last, equal values keep order.
        let asc = s.execute("data.sqlPreviewPage", json!({"id": id, "sortColumn": 1, "descending": false})).unwrap();
        assert_eq!(asc["values"], json!([["b", 2.0], ["a", 10.0], ["a", 10.0], ["c", null]]), "{asc}");
        assert_eq!(asc["sorted"], json!(true), "{asc}");
        let desc = s.execute("data.sqlPreviewPage", json!({"id": id, "sortColumn": 1, "descending": true})).unwrap();
        assert_eq!(desc["values"], json!([["a", 10.0], ["a", 10.0], ["b", 2.0], ["c", null]]), "{desc}");
        let by_text = s.execute("data.sqlPreviewPage", json!({"id": id, "sortColumn": 0})).unwrap();
        assert_eq!(by_text["values"], json!([["a", 10.0], ["a", 10.0], ["b", 2.0], ["c", null]]), "{by_text}");
        // A later page keeps the sort view; unsorted is still the original SQL order.
        let plain = s.execute("data.sqlPreviewPage", json!({"id": id, "offset": 0, "rows": 4})).unwrap();
        assert_eq!(plain["values"], json!([["b", 2.0], ["a", 10.0], ["c", null], ["a", 10.0]]), "sorting was a view only: {plain}");

        // Request limits are enforced, not clamped into a false total.
        assert!(s.execute("data.sqlPreviewPage", json!({"id": id, "rows": 201})).is_err());
        assert!(s.execute("data.sqlPreviewPage", json!({"id": id, "colCount": 65})).is_err());
        assert!(s.execute("data.sqlPreviewPage", json!({"id": id, "rows": 0})).is_err());
        assert!(s.execute("data.sqlPreviewPage", json!({"id": id, "sortColumn": 9})).is_err());
        assert!(s.execute("data.sqlPreviewPage", json!({"id": 99999})).is_err());
    }

    fn list_sql(s: &mut Session) -> Json {
        s.execute("data.sqlList", json!({})).unwrap()
    }

    /// Writing a stored preview uses the whole original result in SQL order (not a sorted view),
    /// creates the result and recipe in one step, and one undo puts everything back.
    #[test]
    fn p1_write_result_writes_original_order_as_one_undo_step() {
        if skip_without_engine() {
            return;
        }
        let mut s = numbers_book();
        let r = s
            .execute("data.sqlPreview", json!({"sql": "SELECT \"colA\" AS \"t\", \"colB\" AS \"n\" FROM Data ORDER BY \"colA\"", "header": false}))
            .unwrap();
        let id = r["id"].as_u64().expect("preview id");
        // View sorted by n descending, then write: writing must keep the SQL order (t ascending).
        let _ = s.execute("data.sqlPreviewPage", json!({"id": id, "sortColumn": 1, "descending": true})).unwrap();
        let w = s.execute("data.sqlWriteResult", json!({"id": id, "to": "Out", "at": "A1", "name": "Saved"})).unwrap();
        assert_eq!(w["sheet"], json!("Out"), "{w}");
        assert_eq!(w["rows"], json!(4), "{w}");
        assert_eq!(w["width"], json!(2), "{w}");
        assert_eq!(w["range"], json!("A1:B5"), "{w}");
        assert_eq!(w["saved"], json!("Saved"), "{w}");
        let values = row(&mut s, "Out", "A1:B5");
        assert_eq!(values[0], vec![json!("t"), json!("n")], "header written with header:false gives generated names");
        assert_eq!(values[1], vec![json!("a"), json!(10.0)]);
        assert_eq!(values[2], vec![json!("a"), json!(10.0)]);
        assert_eq!(values[3], vec![json!("b"), json!(2.0)]);
        assert_eq!(values[4], vec![json!("c"), Json::Null]);
        let listed = sql_queries(&mut s);
        assert_eq!(listed.len(), 1, "{listed:?}");
        assert_eq!(listed[0]["name"], json!("Saved"));
        assert_eq!(listed[0]["header"], json!(false));
        assert_eq!(listed[0]["rows"], json!(5));
        assert_eq!(listed[0]["cols"], json!(2));

        // One undo removes the sheet and the recipe; one redo puts both back.
        s.execute("edit.undo", json!({})).unwrap();
        assert!(s.doc().unwrap().wb.sheet_index("Out").is_none(), "undo removes the new sheet");
        assert!(sql_queries(&mut s).is_empty(), "undo removes the recipe");
        s.execute("edit.redo", json!({})).unwrap();
        assert_eq!(row(&mut s, "Out", "A1:B5"), values, "redo restores the result");
        assert_eq!(sql_queries(&mut s).len(), 1, "redo restores the recipe");
    }

    /// A preview taken before the source changed is stale: writing is refused and nothing changes.
    #[test]
    fn p1_stale_preview_is_refused_for_writing() {
        if skip_without_engine() {
            return;
        }
        let mut s = numbers_book();
        let r = s.execute("data.sqlPreview", json!({"sql": "SELECT \"colA\" AS \"t\", \"colB\" AS \"n\" FROM Data", "header": false})).unwrap();
        let id = r["id"].as_u64().expect("preview id");
        s.execute("cell.set", json!({"sheet": "Data", "cell": "B2", "input": "99"})).unwrap();
        let before = s.doc().unwrap().wb.clone();
        let stale = s.execute("data.sqlPreviewPage", json!({"id": id})).unwrap();
        assert_eq!(stale["stale"], json!(true), "{stale}");
        let e = s.execute("data.sqlWriteResult", json!({"id": id, "to": "Out"})).unwrap_err();
        assert!(e.to_string().contains("changed"), "{e}");
        assert!(std::sync::Arc::ptr_eq(&s.doc().unwrap().wb, &before), "a stale write changes nothing");
        assert!(s.doc().unwrap().wb.sheet_index("Out").is_none());
    }

    /// A conflicting target (merged cells, protected cells) leaves the preview usable at another
    /// location; nothing is written by the refused attempt.
    #[test]
    fn p1_write_result_conflict_keeps_the_preview_for_another_target() {
        if skip_without_engine() {
            return;
        }
        let mut s = numbers_book();
        s.execute("home.insertSheet", json!({"name": "Out"})).unwrap();
        s.execute("home.mergeCells", json!({"sheet": "Out", "range": "A1:B2"})).unwrap();
        let r = s.execute("data.sqlPreview", json!({"sql": "SELECT \"colA\" AS \"t\", \"colB\" AS \"n\" FROM Data", "header": false})).unwrap();
        let id = r["id"].as_u64().expect("preview id");
        let e = s.execute("data.sqlWriteResult", json!({"id": id, "to": "Out", "at": "A1"})).unwrap_err();
        assert!(e.to_string().contains("merged"), "{e}");
        assert_eq!(cells(&mut s, "Out", "A1:B2"), vec![Json::Null; 4]);
        // Same preview, empty location: rewrites safely.
        let w = s.execute("data.sqlWriteResult", json!({"id": id, "to": "Out", "at": "D1"})).unwrap();
        assert_eq!(w["range"], json!("D1:E5"), "{w}");
        assert_eq!(cell_json(&mut s, "Out", "D2"), json!("b"));

        // Protected sheet: locked cells refuse, unlocked locations or unprotecting work. The
        // successful write above changed the workbook, so this needs a fresh preview.
        s.execute("home.insertSheet", json!({"name": "Shield"})).unwrap();
        s.execute("review.protectSheet", json!({"sheet": "Shield"})).unwrap();
        let r2 = s.execute("data.sqlPreview", json!({"sql": "SELECT \"colA\" AS \"t\", \"colB\" AS \"n\" FROM Data", "header": false})).unwrap();
        let id2 = r2["id"].as_u64().expect("second preview id");
        let before = s.doc().unwrap().wb.clone();
        let e = s.execute("data.sqlWriteResult", json!({"id": id2, "to": "Shield", "at": "A1"})).unwrap_err();
        assert!(e.to_string().contains("protected") || e.to_string().contains("locked"), "{e}");
        assert!(std::sync::Arc::ptr_eq(&s.doc().unwrap().wb, &before), "protected write changes nothing");
        assert!(s.execute("data.sqlWriteResult", json!({"id": id2, "to": "Out2", "at": "A1"})).is_ok());
    }

    /// On-demand loading reads only the sheets the statement names; the answer matches a full
    /// load, the unreferenced sheets are not read, and a catalogue query still sees every table.
    #[test]
    fn p3_4_on_demand_loading_skips_unreferenced_sheets_and_matches_full() {
        if skip_without_engine() {
            return;
        }
        let mut s = Session::new();
        s.new_workbook();
        let names = ["Main", "Other1", "Other2", "Other3", "Other4"];
        for (k, name) in names.iter().enumerate() {
            if k == 0 {
                s.execute("sheet.rename", json!({"sheet": 0, "name": name})).unwrap();
            } else {
                s.execute("home.insertSheet", json!({"name": name})).unwrap();
            }
            let mut rows = vec![json!(["a", "b", "c", "d", "e", "f", "g", "amount"])];
            for i in 1..=300u32 {
                rows.push(json!([format!("{name}-{i}"), i, i % 100, i % 2, "x", "y", "z", i * 2]));
            }
            s.execute("range.setValues", json!({"sheet": name, "range": format!("A1:H{}", rows.len()), "values": rows})).unwrap();
        }
        let sql = "SELECT COUNT(*) AS n, SUM(\"amount\") AS total FROM \"Main\" WHERE \"c\" = 0";
        let wb = s.doc().unwrap().wb.clone();
        let t0 = std::time::Instant::now();
        let (all, _) = load_sources(&wb, None, true, None, None, None).unwrap();
        let full_ms = t0.elapsed().as_secs_f64() * 1000.0;
        let idents = sql_identifiers(sql);
        let t1 = std::time::Instant::now();
        let (only, _) = load_sources(&wb, None, true, None, None, Some(&idents)).unwrap();
        let only_ms = t1.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(all.len(), 5, "full load reads every sheet");
        assert_eq!(only.len(), 1, "on-demand load reads only the named sheet: {:?}", only.iter().map(|x| &x.name).collect::<Vec<_>>());
        assert_eq!(only[0].name, "Main");
        println!("p3_4 load: full={} tables {:.1} ms, referenced-only={} tables {:.1} ms", all.len(), full_ms, only.len(), only_ms);

        // The actual query over the reduced load returns the same answer as the full database.
        let r = s.execute("data.sqlPreview", json!({"sql": sql})).unwrap();
        assert_eq!(r["columns"], json!(["n", "total"]), "{r}");
        assert_eq!(r["values"], json!([[3.0, 200.0 + 400.0 + 600.0]]), "i=100,200,300: {r}");
        let r = s.execute("data.sqlPreview", json!({"sql": "SELECT COUNT(*) AS n FROM duckdb_tables()"})).unwrap();
        let n = r["values"][0][0].as_f64().unwrap_or(0.0);
        assert!(n >= 5.0, "a catalogue query keeps every loaded table: {r}");
        // Comments and string literals do not make a table "referenced"; quoted names do.
        let r = s.execute("data.sqlPreview", json!({"sql": "SELECT 'Other1' AS note, COUNT(*) AS n FROM Main -- Other2"})).unwrap();
        assert_eq!(r["values"], json!([["Other1", 300.0]]), "{r}");
    }

    /// Batch refresh orders an upstream query before a query that reads its result sheet, and
    /// skips queries whose result sheets depend on each other in a cycle.
    #[test]
    fn p4_batch_refresh_orders_dependencies_and_skips_cycles() {
        if skip_without_engine() {
            return;
        }
        let mut s = filled();
        s.execute("data.sqlQuery", json!({"sql": "SELECT SUM(Amount) AS total FROM Sales", "name": "A", "to": "OutA"})).unwrap();
        s.execute("data.sqlQuery", json!({"sql": "SELECT total FROM OutA", "name": "B", "to": "OutB"})).unwrap();
        // Move A after B in the saved list: the batch must still run A first.
        s.execute("data.sqlDelete", json!({"name": "A"})).unwrap();
        s.execute("data.sqlQuery", json!({"sql": "SELECT SUM(Amount) AS total FROM Sales", "name": "A", "to": "OutA"})).unwrap();
        s.execute("cell.set", json!({"cell": "B2", "input": "100"})).unwrap();
        let r = s.execute("data.sqlRefresh", json!({})).unwrap();
        assert_eq!(r["refreshed"], json!(2), "{r}");
        assert_eq!(cell_json(&mut s, "OutA", "A2"), json!(115.0));
        assert_eq!(cell_json(&mut s, "OutB", "A2"), json!(115.0), "B read A's refreshed result, not last round's");

        // A cycle: C reads OutD, D reads OutC. Both are skipped with a named reason.
        s.execute("home.insertSheet", json!({"name": "OutC"})).unwrap();
        s.execute("home.insertSheet", json!({"name": "OutD"})).unwrap();
        s.execute("range.setValues", json!({"sheet": "OutC", "range": "A1:A2", "values": [["v"], [1]]})).unwrap();
        s.execute("range.setValues", json!({"sheet": "OutD", "range": "A1:A2", "values": [["v"], [2]]})).unwrap();
        s.execute("data.sqlQuery", json!({"sql": "SELECT v FROM OutD", "name": "C", "to": "OutC"})).unwrap();
        s.execute("data.sqlQuery", json!({"sql": "SELECT v FROM OutC", "name": "D", "to": "OutD"})).unwrap();
        {
            let wb = std::sync::Arc::make_mut(&mut s.doc_mut().unwrap().wb);
            let c = wb.sql_queries.iter_mut().find(|q| q.name == "C").unwrap();
            c.sql = "SELECT v FROM OutD".into();
            let d = wb.sql_queries.iter_mut().find(|q| q.name == "D").unwrap();
            d.sql = "SELECT v FROM OutC".into();
        }
        let r = s.execute("data.sqlRefresh", json!({})).unwrap();
        let skipped = r["skipped"].as_array().cloned().unwrap_or_default();
        let cycle: Vec<&str> = skipped.iter().filter(|x| x["code"] == json!("dependencyCycle")).filter_map(|x| x["name"].as_str()).collect();
        assert!(cycle.contains(&"C") && cycle.contains(&"D"), "both cycle members skipped: {r}");
    }

    /// History keeps the newest 50 runs per workbook, collapses consecutive identical runs,
    /// never truncates an oversized statement into the history, and is cleared on request.
    #[test]
    fn p4_history_limits_dedupe_and_clear() {
        if skip_without_engine() {
            return;
        }
        let mut s = numbers_book();
        for i in 0..51 {
            s.execute("data.sqlPreview", json!({"sql": format!("SELECT {i} AS n"), "header": false})).unwrap();
        }
        let h = s.execute("data.sqlHistory", json!({})).unwrap();
        assert_eq!(h["count"], json!(SQL_HISTORY_MAX), "{h}");
        assert_eq!(h["history"].as_array().map(Vec::len), Some(SQL_HISTORY_MAX));
        assert_eq!(h["history"][0]["sql"], json!("SELECT 50 AS n"), "newest first");
        assert_eq!(h["history"][49]["sql"], json!("SELECT 1 AS n"), "oldest kept is #1");
        // Consecutive identical runs collapse into one entry.
        s.execute("data.sqlPreview", json!({"sql": "SELECT 50 AS n", "header": false})).unwrap();
        let h = s.execute("data.sqlHistory", json!({})).unwrap();
        assert_eq!(h["count"], json!(SQL_HISTORY_MAX), "no duplicate added: {h}");
        assert_eq!(h["history"][0]["sql"], json!("SELECT 50 AS n"));
        // An oversized statement is reported as omitted, never truncated and recorded.
        let big = format!("SELECT {} AS n", "1 + ".repeat(SQL_HISTORY_MAX_SQL_CHARS / 4));
        let r = s.execute("data.sqlHistoryRecord", json!({"sql": big, "status": "failed"})).unwrap();
        assert_eq!(r["recorded"], json!(false), "{r}");
        assert_eq!(r["omitted"], json!(true), "{r}");
        assert_eq!(r["count"], json!(SQL_HISTORY_MAX), "{r}");
        // Failures store status and metrics only, no raw exception text.
        s.execute("data.sqlHistoryRecord", json!({"sql": "SELECT * FROM Nope", "status": "failed", "elapsedMs": 3.0})).unwrap();
        let h = s.execute("data.sqlHistory", json!({})).unwrap();
        assert_eq!(h["history"][0]["status"], json!("failed"));
        assert_eq!(h["history"][0]["elapsedMs"], json!(3.0));
        assert!(h["history"][0].get("error").is_none(), "raw errors are not kept: {h}");
        // Clearing empties this workbook's history; another workbook has its own.
        let cleared = s.execute("data.sqlHistory", json!({"clear": true})).unwrap();
        assert_eq!(cleared["count"], json!(0));
        assert_eq!(cleared["history"], json!([]));
        s.execute("data.sqlPreview", json!({"sql": "SELECT 1 AS n"})).unwrap();
        s.execute("file.new", json!({})).unwrap();
        assert_eq!(s.execute("data.sqlHistory", json!({})).unwrap()["count"], json!(0), "history is per workbook");
    }

    /// Favorites, rename, delete and duplicate: definitions are managed without copying result
    /// values; rename keeps the recipe refreshable; delete keeps the result cells.
    #[test]
    fn p4_management_commands_keep_results_and_undo() {
        if skip_without_engine() {
            return;
        }
        let mut s = numbers_book();
        s.execute(
            "data.sqlQuery",
            json!({"sql": "SELECT \"colA\" AS t, \"colB\" AS n FROM Data ORDER BY \"colA\"", "header": false, "name": "Q", "to": "Out"}),
        )
        .unwrap();
        let r = s.execute("data.sqlStar", json!({"name": "Q"})).unwrap();
        assert_eq!(r["starred"], json!(true), "{r}");
        assert_eq!(sql_queries(&mut s)[0]["starred"], json!(true));
        let r = s.execute("data.sqlStar", json!({"name": "Q", "starred": false})).unwrap();
        assert_eq!(r["starred"], json!(false), "{r}");
        assert_eq!(sql_queries(&mut s)[0]["starred"], json!(false));
        s.execute("data.sqlStar", json!({"name": "Q"})).unwrap();

        // Duplicate: a new unbound definition, no result area, not starred.
        let r = s.execute("data.sqlDuplicate", json!({"name": "Q"})).unwrap();
        assert_eq!(r["name"], json!("Q copy"), "{r}");
        let listed = sql_queries(&mut s);
        let copy = listed.iter().find(|q| q["name"] == json!("Q copy")).cloned().unwrap_or(Json::Null);
        assert_eq!(copy["rows"], json!(0), "{copy}");
        assert_eq!(copy["cols"], json!(0), "{copy}");
        assert_eq!(copy["starred"], json!(false), "{copy}");
        assert_eq!(copy["bound"], json!(false), "{copy}");
        assert_eq!(copy["sql"], json!("SELECT \"colA\" AS t, \"colB\" AS n FROM Data ORDER BY \"colA\""));
        // Batch refresh skips the definition-only copy with a reason; nothing is written for it.
        let before = row(&mut s, "Out", "A1:B5");
        let refreshed = s.execute("data.sqlRefresh", json!({})).unwrap();
        assert_eq!(refreshed["refreshed"], json!(1), "{refreshed}");
        assert_eq!(refreshed["skipped"][0]["name"], json!("Q copy"), "{refreshed}");
        assert_eq!(refreshed["skipped"][0]["code"], json!("definitionOnly"), "{refreshed}");
        assert_eq!(row(&mut s, "Out", "A1:B5"), before);
        // Explicit duplicate name collision is refused; rename to a taken name too.
        assert!(s.execute("data.sqlDuplicate", json!({"name": "Q", "newName": "Q copy"})).is_err());
        assert!(s.execute("data.sqlRename", json!({"name": "Q copy", "newName": "Q"})).is_err());
        let r = s.execute("data.sqlRename", json!({"name": "Q copy", "newName": "Q2"})).unwrap();
        assert_eq!(r["name"], json!("Q2"), "{r}");

        // Rename the bound query: provenance follows, so refresh still works.
        s.execute("data.sqlRename", json!({"name": "Q", "newName": "QPlus"})).unwrap();
        let listed = sql_queries(&mut s);
        let plus = listed.iter().find(|q| q["name"] == json!("QPlus")).cloned().unwrap_or(Json::Null);
        assert_eq!(plus["rows"], json!(5), "the target and size stay: {plus}");
        assert_eq!(plus["starred"], json!(true), "the favorite mark follows: {plus}");
        s.execute("cell.set", json!({"sheet": "Data", "cell": "B2", "input": "99"})).unwrap();
        let r = s.execute("data.sqlRefresh", json!({"name": "QPlus"})).unwrap();
        assert_eq!(r["refreshed"], json!(1), "{r}");

        // Delete removes only the definition; the written cells stay; undo restores it.
        let out_before = row(&mut s, "Out", "A1:B5");
        s.execute("data.sqlDelete", json!({"name": "QPlus"})).unwrap();
        assert!(sql_queries(&mut s).iter().all(|q| q["name"] != json!("QPlus")));
        assert_eq!(row(&mut s, "Out", "A1:B5"), out_before, "deleting a query keeps the result cells");
        s.execute("edit.undo", json!({})).unwrap();
        assert!(sql_queries(&mut s).iter().any(|q| q["name"] == json!("QPlus")), "undo restores the definition");
    }

    /// Renaming a result sheet or a mapped source sheet updates the SQL bindings; SQL text is
    /// never globally rewritten, and refreshed results follow.
    #[test]
    fn p4_sheet_rename_updates_sql_bindings_only_as_references() {
        if skip_without_engine() {
            return;
        }
        let mut s = numbers_book();
        s.execute(
            "data.sqlQuery",
            json!({"sql": "SELECT \"colA\" AS t, \"colB\" AS n FROM \"Data\" ORDER BY \"colA\"", "header": false, "name": "Q", "to": "Out"}),
        )
        .unwrap();
        s.execute("sheet.rename", json!({"sheet": "Out", "name": "Report"})).unwrap();
        let listed = sql_queries(&mut s);
        assert_eq!(listed[0]["sheet"], json!("Report"), "the result binding follows its sheet: {listed:?}");
        s.execute("cell.set", json!({"sheet": "Data", "cell": "B2", "input": "20"})).unwrap();
        let r = s.execute("data.sqlRefresh", json!({"name": "Q"})).unwrap();
        assert_eq!(r["refreshed"], json!(1), "refresh still recognizes the renamed result sheet: {r}");
        assert_eq!(cell_json(&mut s, "Report", "A2"), json!("a"), "the result followed to the new sheet name");

        // Explicit tables mapping naming the source sheet is rewritten as a reference; strings in
        // the SQL that merely look like the sheet name are left alone.
        let mut s = numbers_book();
        s.execute(
            "data.sqlQuery",
            json!({"sql": "SELECT T.\"colA\" AS t, 'Data' AS \"note\" FROM T ORDER BY T.\"colA\"", "tables": {"T": "'Data'!A1:B4"}, "header": false, "name": "Mapped", "to": "Out"}),
        )
        .unwrap();
        s.execute("sheet.rename", json!({"sheet": "Data", "name": "Orders"})).unwrap();
        let listed = sql_queries(&mut s);
        let mapped = listed.iter().find(|q| q["name"] == json!("Mapped")).cloned().unwrap_or(Json::Null);
        assert_eq!(mapped["tables"], json!({"T": "Orders!A1:B4"}), "{mapped}");
        assert!(mapped["sql"].as_str().unwrap_or_default().contains("'Data' AS \"note\""), "SQL text is not rewritten: {mapped}");
        let r = s.execute("data.sqlRefresh", json!({"name": "Mapped"})).unwrap();
        assert_eq!(r["refreshed"], json!(1), "{r}");
        let values = row(&mut s, "Out", "A1:B5");
        assert_eq!(values[1], vec![json!("a"), json!("Data")], "{values:?}");
    }

    /// A result sheet deleted and recreated under the same name is a different sheet: a refresh
    /// refuses to overwrite what is now there, and hand edits to the old output are detected too.
    #[test]
    fn p0_recreated_result_sheet_and_hand_edits_are_refused_without_writing() {
        if skip_without_engine() {
            return;
        }
        let mut s = filled();
        s.execute("data.sqlQuery", json!({"sql": "SELECT Region, Amount FROM Sales ORDER BY Region", "name": "Q", "to": "Out"})).unwrap();
        let before = row(&mut s, "Out", "A1:B6");
        s.execute("home.deleteSheet", json!({"sheet": "Out"})).unwrap();
        s.execute("home.insertSheet", json!({"name": "Out"})).unwrap();
        s.execute("range.setValues", json!({"sheet": "Out", "range": "A1", "values": [["手工内容"]]})).unwrap();
        let r = s.execute("data.sqlRefresh", json!({"name": "Q"})).unwrap();
        assert_eq!(r["refreshed"], json!(0), "{r}");
        assert_eq!(r["errors"][0]["code"], json!("sheetRecreated"), "{r}");
        assert_eq!(row(&mut s, "Out", "A1:B2")[0][0], json!("手工内容"), "the recreated sheet is untouched");
        assert_ne!(before[0][0], json!("手工内容"));

        // Hand-edit one cell of the old output: the refresh refuses and changes nothing.
        let mut s = filled();
        s.execute("data.sqlQuery", json!({"sql": "SELECT Region, Amount FROM Sales ORDER BY Region", "name": "Q", "to": "Out"})).unwrap();
        s.execute("cell.set", json!({"sheet": "Out", "cell": "B2", "input": "999"})).unwrap();
        let before = row(&mut s, "Out", "A1:B6");
        let rev = s.doc().unwrap().revision;
        let r = s.execute("data.sqlRefresh", json!({"name": "Q"})).unwrap();
        assert_eq!(r["refreshed"], json!(0), "{r}");
        assert_eq!(r["errors"][0]["code"], json!("outputModified"), "{r}");
        assert_eq!(row(&mut s, "Out", "A1:B6"), before, "the hand edit and every other cell stay");
        assert_eq!(s.doc().unwrap().revision, rev, "a refused refresh does not change the workbook");
    }

    /// Extending the result area into occupied cells is refused; undo restores the old answer and
    /// recipe, redo restores the new one.
    #[test]
    fn p0_expanding_into_occupied_cells_refuses_and_refresh_undo_redo() {
        if skip_without_engine() {
            return;
        }
        let mut s = Session::new();
        s.new_workbook();
        s.execute("sheet.rename", json!({"sheet": 0, "name": "Sales"})).unwrap();
        s.execute(
            "range.setValues",
            json!({"range": "A1:C5", "values": [
                ["Region", "Amount", "Paid"], ["West", 10, "yes"], ["East", 5, "yes"], ["West", 7, "no"], ["East", 3, "yes"]
            ]}),
        )
        .unwrap();
        s.execute("data.sqlQuery", json!({"sql": "SELECT Region, Amount FROM Sales WHERE Paid = 'yes' ORDER BY Region", "name": "Q", "to": "Out"}))
            .unwrap();
        assert_eq!(row(&mut s, "Out", "A1:B4").len(), 4, "header + 3 paid rows");
        assert_eq!(sql_queries(&mut s)[0]["rows"], json!(4));
        // A sentinel just below the old answer sits inside the rectangle the next refresh needs.
        s.execute("cell.set", json!({"sheet": "Out", "cell": "A5", "input": "哨兵"})).unwrap();
        s.execute("cell.set", json!({"sheet": "Sales", "cell": "C4", "input": "yes"})).unwrap();
        let before = row(&mut s, "Out", "A1:B5");
        let r = s.execute("data.sqlRefresh", json!({"name": "Q"})).unwrap();
        assert_eq!(r["refreshed"], json!(0), "{r}");
        assert_eq!(r["errors"][0]["code"], json!("targetNotEmpty"), "{r}");
        assert_eq!(row(&mut s, "Out", "A1:B5"), before, "a refused extension changes nothing");
        assert_eq!(cell_json(&mut s, "Out", "A5"), json!("哨兵"));
        // Clear the sentinel: the same refresh now expands cleanly to four paid rows.
        s.execute("cell.set", json!({"sheet": "Out", "cell": "A5", "input": ""})).unwrap();
        let r = s.execute("data.sqlRefresh", json!({"name": "Q"})).unwrap();
        assert_eq!(r["refreshed"], json!(1), "{r}");
        assert_eq!(row(&mut s, "Out", "A1:B4").len(), 4);
        assert_eq!(cell_json(&mut s, "Out", "A2"), json!("East"));
        assert_eq!(cell_json(&mut s, "Out", "A5"), json!("West"), "the expanded row is the newly paid order");
        assert_eq!(sql_queries(&mut s)[0]["rows"], json!(5));
        // One undo restores the previous answer's area and recipe size; redo brings the new one back.
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(cell_json(&mut s, "Out", "A5"), Json::Null, "undo clears the row the refresh added");
        assert_eq!(sql_queries(&mut s)[0]["rows"], json!(4), "undo restores the old recipe size");
        s.execute("edit.redo", json!({})).unwrap();
        assert_eq!(cell_json(&mut s, "Out", "A5"), json!("West"));
        assert_eq!(sql_queries(&mut s)[0]["rows"], json!(5));
        let _ = before;
    }

    /// Header rules: blank/repeated names get deterministic names, header=false keeps the first
    /// row as data, and explicit subranges take their header from the subrange's first row.
    #[test]
    fn p3_header_rules_and_subrange_headers() {
        if skip_without_engine() {
            return;
        }
        let mut s = Session::new();
        s.new_workbook();
        s.execute("sheet.rename", json!({"sheet": 0, "name": "T"})).unwrap();
        s.execute(
            "range.setValues",
            json!({"range": "A1:D3", "values": [
                ["金额", "金额", null, "备注"],
                [1, 2, 3, "x"],
                [4, 5, 6, "y"],
            ]}),
        )
        .unwrap();
        let r = s.execute("data.sqlQuery", json!({"sql": "SELECT * FROM T", "to": "Out"})).unwrap();
        assert_eq!(r["columns"], json!(["金额", "金额_2", "colC", "备注"]), "{r}");
        let r = s.execute("data.sqlQuery", json!({"sql": "SELECT * FROM T", "header": false, "to": "Out"})).unwrap();
        assert_eq!(r["columns"], json!(["colA", "colB", "colC", "colD"]), "{r}");
        assert_eq!(r["rows"], json!(3), "header=false keeps the first row as data: {r}");
        assert_eq!(cell_json(&mut s, "Out", "A2"), json!("金额"));
        // Explicit subrange on a different sheet: its own first row names columns.
        s.execute("home.insertSheet", json!({"name": "Other"})).unwrap();
        s.execute("range.setValues", json!({"sheet": "Other", "range": "B2:C4", "values": [["城市", "值"], ["上海", 1], ["南京", 2]]})).unwrap();
        let r = s.execute("data.sqlQuery", json!({"sql": "SELECT * FROM \"Other\"", "tables": {"Other": "Other!B2:C4"}, "to": "Out2"})).unwrap();
        assert_eq!(r["columns"], json!(["城市", "值"]), "columns follow the subrange's first row: {r}");
        assert_eq!(r["rows"], json!(2), "{r}");
        assert_eq!(cell_json(&mut s, "Out2", "A2"), json!("上海"));
    }

    /// A preview wider than one page (70 columns) pages across column chunks without re-running
    /// the SQL, and paging returns exactly the requested columns.
    #[test]
    fn p1_preview_pages_across_more_than_64_columns() {
        if skip_without_engine() {
            return;
        }
        let mut s = Session::new();
        s.new_workbook();
        let cols: Vec<String> = (1..=70).map(|i| format!("{i} AS \"c{i}\"")).collect();
        let sql = format!("SELECT {}", cols.join(", "));
        let r = s.execute("data.sqlPreview", json!({"sql": sql})).unwrap();
        let id = r["id"].as_u64().expect("id");
        assert_eq!(r["width"], json!(70), "{r}");
        assert_eq!(r["columns"][64], json!("c65"), "{r}");
        assert_eq!(r["values"][0].as_array().map(Vec::len), Some(64), "the default first page carries at most 64 columns: {r}");
        let page = s.execute("data.sqlPreviewPage", json!({"id": id, "colOffset": 64, "colCount": 64})).unwrap();
        assert_eq!(page["columns"].as_array().map(Vec::len), Some(6), "{page}");
        assert_eq!(page["columns"][0], json!("c65"), "{page}");
        assert_eq!(page["totalColumns"], json!(70), "{page}");
        assert_eq!(page["values"][0].as_array().map(Vec::len), Some(6), "{page}");
        assert_eq!(page["values"][0][5], json!(70.0), "{page}");
    }

    /// `data.sqlTables` reports real row counts and sampled column types: numbers, text,
    /// booleans, empty columns and mixed columns are told apart and the guess is labelled.
    #[test]
    fn p3_tables_report_rows_and_sampled_types() {
        let mut s = Session::new();
        s.new_workbook();
        s.execute("sheet.rename", json!({"sheet": 0, "name": "T"})).unwrap();
        s.execute(
            "range.setValues",
            json!({"range": "A1:E3", "values": [
                ["num", "txt", "bool", "empty", "mixed"],
                [1, "a", true, null, 2],
                [3, "b", false, null, "x"],
            ]}),
        )
        .unwrap();
        let listed = s.execute("data.sqlTables", json!({})).unwrap();
        let t = listed["tables"].as_array().and_then(|a| a.iter().find(|x| x["name"] == json!("T"))).cloned().unwrap_or(Json::Null);
        assert_eq!(t["state"], json!("ready"), "{listed}");
        assert_eq!(t["rowCount"], json!(2), "{t}");
        assert_eq!(t["columns"], json!(["num", "txt", "bool", "empty", "mixed"]), "{t}");
        assert_eq!(t["types"], json!(["number", "text", "boolean", "empty", "mixed"]), "{t}");
        assert_eq!(t["typesSampled"], json!(true), "{t}");
        // Without a header the first row is data and types include it.
        let listed = s.execute("data.sqlTables", json!({"header": false})).unwrap();
        let t = listed["tables"].as_array().and_then(|a| a.iter().find(|x| x["name"] == json!("T"))).cloned().unwrap_or(Json::Null);
        assert_eq!(t["rowCount"], json!(3), "{t}");
        assert_eq!(t["columns"], json!(["colA", "colB", "colC", "colD", "colE"]), "{t}");
    }

    /// Saving a definition never runs it, writes no cell and creates no sheet; a new query is
    /// definition-only and refresh skips it with a reason; updating a bound query keeps its
    /// target and size, and the old output is not replaced until it is written again.
    #[test]
    fn p2_save_definition_does_not_write_and_keeps_a_bound_target() {
        if skip_without_engine() {
            return;
        }
        let mut s = filled();
        let before = s.doc().unwrap().wb.clone();
        let sheets = s.doc().unwrap().wb.sheets.len();
        let r = s.execute("data.sqlSave", json!({"name": "Only", "sql": "SELECT 1 AS n", "tables": {"x": "'Sales'!A1:B5"}})).unwrap();
        assert_eq!(r["saved"], json!(true), "{r}");
        assert_eq!(r["updated"], json!(false), "{r}");
        assert_eq!(r["bound"], json!(false), "{r}");
        assert_eq!(r["rows"], json!(0), "{r}");
        assert_eq!(s.doc().unwrap().wb.sheets.len(), sheets, "saving creates no sheet");
        assert_eq!(
            row(&mut s, "Sales", "A1:B5"),
            vec![
                vec![json!("Region"), json!("Amount")],
                vec![json!("West"), json!(10.0)],
                vec![json!("East"), json!(5.0)],
                vec![json!("West"), json!(7.0)],
                vec![json!("East"), json!(3.0)]
            ],
            "saving writes no cell"
        );
        let _ = before;
        let listed = sql_queries(&mut s);
        assert_eq!(listed.len(), 1, "{listed:?}");
        assert_eq!(listed[0]["name"], json!("Only"));
        assert_eq!(listed[0]["tables"], json!({"x": "'Sales'!A1:B5"}));
        assert_eq!(listed[0]["rows"], json!(0));
        // Batch refresh skips a definition-only query with a reason and refreshes nothing.
        let refreshed = s.execute("data.sqlRefresh", json!({})).unwrap();
        assert_eq!(refreshed["refreshed"], json!(0), "{refreshed}");
        assert_eq!(refreshed["skipped"][0]["name"], json!("Only"), "{refreshed}");
        assert_eq!(refreshed["skipped"][0]["code"], json!("definitionOnly"), "{refreshed}");
        assert_eq!(refreshed["errors"], json!([]), "{refreshed}");
        // Undo removes the saved definition; redo restores it.
        s.execute("edit.undo", json!({})).unwrap();
        assert!(sql_queries(&mut s).is_empty(), "undo removes the definition");
        s.execute("edit.redo", json!({})).unwrap();
        assert_eq!(sql_queries(&mut s).len(), 1, "redo restores the definition");

        // Now save over a bound, written query: its SQL changes, its target and size stay, and
        // the previous answer is kept (a refresh notices the definition changed).
        s.execute("data.sqlQuery", json!({"sql": "SELECT SUM(Amount) AS Total FROM Sales", "name": "Total", "to": "Summary"})).unwrap();
        let out_before = row(&mut s, "Summary", "A1:B2");
        let r = s.execute("data.sqlSave", json!({"name": "Total", "sql": "SELECT COUNT(*) AS n FROM Sales"})).unwrap();
        assert_eq!(r["updated"], json!(true), "{r}");
        assert_eq!(r["bound"], json!(true), "{r}");
        assert_eq!(r["sheet"], json!("Summary"), "{r}");
        assert_eq!(row(&mut s, "Summary", "A1:B2"), out_before, "saving a definition does not replace the old answer");
        let listed = sql_queries(&mut s);
        let total = listed.iter().find(|q| q["name"] == json!("Total")).cloned().unwrap_or(Json::Null);
        assert_eq!(total["sql"], json!("SELECT COUNT(*) AS n FROM Sales"), "{total}");
        assert_eq!(total["rows"], json!(2), "the bound size stays until written again: {total}");
        let refreshed = s.execute("data.sqlRefresh", json!({"name": "Total"})).unwrap();
        assert_eq!(refreshed["refreshed"], json!(0), "{refreshed}");
        assert_eq!(refreshed["errors"][0]["code"], json!("definitionChanged"), "{refreshed}");
        assert_eq!(row(&mut s, "Summary", "A1:B2"), out_before, "a refused refresh leaves the old answer");
    }

    /// A pre-cancelled task finishes as Cancelled without loading sources or running SQL; a fresh
    /// task over the same snapshot then runs normally (cancel and run again are independent).
    #[test]
    fn p1_preview_task_cancels_before_work_and_can_be_restarted() {
        if skip_without_engine() {
            return;
        }
        let s = numbers_book();
        let wb = s.doc().unwrap().wb.clone();
        let cancel = cella_sql::Cancellation::new();
        cancel.cancel();
        let mut handle = PreviewHandle::start_cancellable(wb.clone(), "SELECT * FROM Data".into(), None, false, cancel);
        let mut terminal = None;
        for _ in 0..2000 {
            match handle.poll() {
                PreviewPoll::Running(_) => std::thread::sleep(std::time::Duration::from_millis(1)),
                other => {
                    terminal = Some(other);
                    break;
                }
            }
        }
        assert!(matches!(terminal, Some(PreviewPoll::Cancelled)), "a pre-cancelled task ends cancelled: {:?}", terminal.is_some());
        let mut fresh = PreviewHandle::start(wb, "SELECT COUNT(*) AS n FROM Data".into(), None, false);
        let mut ready = false;
        for _ in 0..2000 {
            match fresh.poll() {
                PreviewPoll::Running(_) => std::thread::sleep(std::time::Duration::from_millis(1)),
                PreviewPoll::Ready(outcome) => {
                    assert_eq!(outcome.columns, vec!["n".to_string()]);
                    assert_eq!(outcome.rows, vec![vec![Value::number(4.0)]]);
                    ready = true;
                    break;
                }
                other => panic!("a fresh task must finish ready, got {other:?}"),
            }
        }
        assert!(ready, "the fresh task completed");
    }

    /// The newest previews are kept and the oldest evicted once the count budget is reached; a
    /// stored result can still be paged by its id, and evicted ids say so.
    #[test]
    fn p1_preview_store_keeps_the_newest_and_evicts_oldest() {
        if skip_without_engine() {
            return;
        }
        let mut s = numbers_book();
        let mut ids = Vec::new();
        for i in 0..(SQL_PREVIEW_KEEP + 2) {
            let r = s.execute("data.sqlPreview", json!({"sql": format!("SELECT {i} AS n"), "header": false})).unwrap();
            ids.push(r["id"].as_u64().expect("id"));
        }
        assert_eq!(s.doc().unwrap().sql_previews.len(), SQL_PREVIEW_KEEP);
        assert!(s.execute("data.sqlPreviewPage", json!({"id": ids[0]})).is_err(), "the oldest result was evicted");
        assert!(s.execute("data.sqlPreviewPage", json!({"id": *ids.last().unwrap()})).is_ok(), "the newest result is stored");
    }

    /// With no SQL engine the preview commands say so; the old write command keeps its answer.
    #[test]
    fn p1_preview_without_engine_says_so() {
        if cella_sql::available() {
            return;
        }
        let mut s = numbers_book();
        let e = s.execute("data.sqlPreview", json!({"sql": "SELECT 1"})).unwrap_err();
        assert!(e.to_string().contains("no SQL engine"), "{e}");
        let e = s.execute("data.sqlWriteResult", json!({"id": 1})).unwrap_err();
        assert!(e.to_string().contains("no longer in this workbook"), "{e}");
    }
}
