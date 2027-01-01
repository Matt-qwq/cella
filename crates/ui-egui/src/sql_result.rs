//! The SQL window's preview result table and background query tasks.
//!
//! A preview runs on a worker thread over an immutable snapshot of the workbook (`PreviewHandle`);
//! the window polls it each frame, shows the stage, elapsed time and a Cancel button, and stores
//! the completed answer in the document as a temporary paged result. The table below draws only
//! the visible rows and columns from 200-row × 64-column pages, with a fixed header, horizontal
//! and vertical scrolling, resizable columns, cell/rectangle selection, full-value copy, and
//! full-result column sorting (a preview view only; writing keeps the SQL order).

use std::collections::HashMap;

use cella_engine::cmd::sql::{PreviewHandle, PreviewPoll, PreviewStage, PreviewStatus};
use egui::{Align2, Color32, FontId, Key, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use serde_json::{Map, Value as Json, json};

use crate::SheetApp;
use crate::i18n::Language;

/// Row height of the result grid, in points.
const ROW_H: f32 = 20.0;
/// Header strip height, in points.
const HEADER_H: f32 = 24.0;
/// Default column width, in points.
const COL_W: f32 = 120.0;
/// The narrowest a column may be dragged.
const MIN_COL_W: f32 = 40.0;
/// The widest a column may be dragged.
const MAX_COL_W: f32 = 600.0;
/// The most selected cells one copy may materialise.
const MAX_COPY_CELLS: usize = 1_000_000;

/// A preview task the window is running or retiring (cancelled but not yet finished).
pub(crate) struct SqlUiTask {
    pub doc_uid: u64,
    pub revision: u64,
    pub request_seq: u64,
    /// The statement actually executed (possibly a selected/current statement of the editor).
    pub sql: String,
    /// The full editor text when the run started, so any edit marks the result stale.
    pub editor_sql: String,
    /// 0-based line of `editor_sql` where the executed statement starts, for error locations.
    pub start_line: usize,
    pub tables: Vec<(String, String)>,
    pub header: bool,
    pub handle: PreviewHandle,
    pub last_status: Option<PreviewStatus>,
}

/// The preview result the window is showing: how to page and sort it, the visible page cache,
/// selection and view state. The authoritative copy lives in the document's preview store.
pub(crate) struct SqlPreviewView {
    pub id: u64,
    pub doc_uid: u64,
    pub columns: Vec<String>,
    pub total_rows: usize,
    pub elapsed_ms: f64,
    pub skipped: Vec<Json>,
    /// The SQL text, source mappings and document revision this result was computed from.
    pub sql: String,
    pub editor_sql: String,
    pub header: bool,
    pub tables: Vec<(String, String)>,
    pub revision: u64,
    pub stale: bool,
    pub sort_column: Option<usize>,
    pub descending: bool,
    pub selection: Option<(usize, usize, usize, usize)>,
    pub anchor: Option<(usize, usize)>,
    pub detail: Option<String>,
    pub col_widths: HashMap<usize, f32>,
    pub resizing: Option<usize>,
    pub table_focused: bool,
    // Page cache: the loaded slice of rows/columns at the current sort.
    pub loaded: Option<LoadedPage>,
    pub page_error: Option<String>,
    pub scroll: egui::Vec2,
    pub viewport: egui::Vec2,
    pub loaded_for_sort: Option<(Option<usize>, bool)>,
}

pub(crate) struct LoadedPage {
    pub row_offset: usize,
    pub col_offset: usize,
    pub columns: Vec<String>,
    pub values: Vec<Vec<Json>>,
    pub sort: (Option<usize>, bool),
}

impl SqlPreviewView {
    /// A fresh view over a stored result; nothing has been paged yet.
    pub fn new(summary: &Json, doc_uid: u64, stale: bool) -> Option<SqlPreviewView> {
        let id = summary.get("id")?.as_u64()?;
        let columns: Vec<String> = summary
            .get("columns")
            .and_then(Json::as_array)
            .map(|a| a.iter().filter_map(|c| c.as_str().map(str::to_string)).collect())
            .unwrap_or_default();
        Some(SqlPreviewView {
            id,
            doc_uid,
            total_rows: summary.get("rows").and_then(Json::as_u64).unwrap_or(0) as usize,
            columns,
            elapsed_ms: summary.get("elapsedMs").and_then(Json::as_f64).unwrap_or(0.0),
            skipped: summary.get("skipped").and_then(Json::as_array).cloned().unwrap_or_default(),
            sql: String::new(),
            editor_sql: String::new(),
            header: true,
            tables: Vec::new(),
            revision: 0,
            stale,
            sort_column: None,
            descending: false,
            selection: None,
            anchor: None,
            detail: None,
            col_widths: HashMap::new(),
            resizing: None,
            table_focused: false,
            loaded: None,
            page_error: None,
            scroll: egui::Vec2::ZERO,
            viewport: vec2(640.0, 200.0),
            loaded_for_sort: None,
        })
    }

    fn width_of(&self, col: usize) -> f32 {
        self.col_widths.get(&col).copied().unwrap_or(COL_W).clamp(MIN_COL_W, MAX_COL_W)
    }

    fn col_left(&self, col: usize) -> f32 {
        col as f32 * COL_W + self.col_widths.iter().filter(|(c, _)| **c < col).map(|(_, w)| *w - COL_W).sum::<f32>()
    }

    fn total_width(&self) -> f32 {
        self.columns.len() as f32 * COL_W + self.col_widths.values().map(|w| *w - COL_W).sum::<f32>()
    }

    fn column_at(&self, x: f32) -> Option<usize> {
        if x < 0.0 || self.columns.is_empty() {
            return None;
        }
        // Most columns keep the default width, so walk from a default-width estimate and correct.
        let guess = ((x / COL_W).floor() as usize).min(self.columns.len().saturating_sub(1));
        let mut col = guess;
        while col > 0 && self.col_left(col) > x {
            col -= 1;
        }
        while col + 1 < self.columns.len() && self.col_left(col) + self.width_of(col) <= x {
            col += 1;
        }
        if x >= self.col_left(col) && x < self.col_left(col) + self.width_of(col) { Some(col) } else { None }
    }
}

/// A refreshed preview is stale when the SQL text, header switch, source mappings or workbook
/// revision changed since the snapshot was taken. Returns whether the result must not be written.
pub(crate) fn preview_is_stale(app: &SheetApp, task: &SqlUiTask, values: &Map<String, Json>) -> bool {
    let current_sql = values.get("sql").and_then(Json::as_str).unwrap_or_default().trim().to_string();
    let current_tables = tables_from_values(values);
    let current_header = values.get("header").and_then(Json::as_bool).unwrap_or(true);
    let doc_revision = app.session.active().map(|d| d.revision).unwrap_or(0);
    current_sql != task.editor_sql.trim() || current_tables != task.tables || current_header != task.header || doc_revision != task.revision
}

fn tables_from_values(values: &Map<String, Json>) -> Vec<(String, String)> {
    values
        .get("__subranges")
        .and_then(Json::as_object)
        .map(|m| m.iter().filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string()))).collect())
        .unwrap_or_default()
}

/// Starts a background preview for `sql` over the active document's workbook snapshot. The previous
/// request is cancelled and retired; bounded by at most four still-stopping threads.
pub(crate) fn start_task(app: &mut SheetApp, values: &mut Map<String, Json>, sql: &str, editor_sql: &str, start_line: usize) -> Result<(), String> {
    let Some((doc_uid, revision, wb)) = app.session.active().map(|d| (d.uid, d.revision, d.wb.clone())) else {
        return Err("no workbook open".into());
    };
    app.poll_sql_retired();
    if let Some(old) = app.sql_task.take() {
        old.handle.cancel();
        app.sql_retired.push(old);
    }
    if app.sql_retired.len() >= 4 {
        // Drop the oldest retiring task's handle (cancelled; its thread unwinds on its own).
        app.sql_retired.remove(0);
    }
    let tables = tables_from_values(values);
    let tables_json = if tables.is_empty() {
        None
    } else {
        let mut m = Map::new();
        for (k, v) in &tables {
            m.insert(k.clone(), json!(v));
        }
        Some(Json::Object(m))
    };
    app.sql_request_seq = app.sql_request_seq.saturating_add(1);
    let seq = app.sql_request_seq;
    let header = values.get("header").and_then(Json::as_bool).unwrap_or(true);
    let handle = PreviewHandle::start(wb, sql.to_string(), tables_json, header);
    app.sql_task = Some(SqlUiTask {
        doc_uid,
        revision,
        request_seq: seq,
        sql: sql.to_string(),
        editor_sql: editor_sql.to_string(),
        start_line,
        tables,
        header,
        handle,
        last_status: Some(PreviewStatus { stage: PreviewStage::Preparing, elapsed_ms: 0.0 }),
    });
    app.sql_view = None;
    for key in [
        "error",
        "done",
        "cancelled",
        "resultColumns",
        "previewLines",
        "skippedLines",
        "__sqlWriting",
        "resultId",
        "resultRows",
        "resultWidth",
        "resultElapsedMs",
        "resultStale",
        "resultIdShown",
        "__errorLine",
        "__errorPos",
    ] {
        values.remove(key);
    }
    values.remove("__writePanel");
    Ok(())
}

impl SheetApp {
    /// Cancels every SQL preview task (window closed, document switched). The active view is
    /// discarded with them: its result belongs to the closed window.
    pub(crate) fn cancel_sql_tasks(&mut self) {
        if let Some(task) = self.sql_task.take() {
            task.handle.cancel();
            self.sql_retired.push(task);
        }
        for task in &mut self.sql_retired {
            task.handle.cancel();
        }
        self.sql_view = None;
    }

    /// Polls retiring tasks and drops the ones whose thread has finished.
    pub(crate) fn poll_sql_retired(&mut self) {
        let mut still = Vec::new();
        for mut task in std::mem::take(&mut self.sql_retired) {
            if let PreviewPoll::Running(_) = task.handle.poll() {
                still.push(task);
            }
        }
        self.sql_retired = still;
    }

    /// Records a failed or cancelled run in the document's session history (successful runs are
    /// recorded by the engine when their preview is stored). Only the executed statement, its
    /// status and elapsed time are kept, never raw error text.
    fn record_failed_history(&mut self, task: &SqlUiTask, status: &str) {
        let mut params = Map::new();
        params.insert("sql".into(), json!(task.sql));
        params.insert("header".into(), json!(task.header));
        params.insert("status".into(), json!(status));
        params.insert("elapsedMs".into(), json!(task.last_status.as_ref().map(|s| s.elapsed_ms).unwrap_or(0.0)));
        if !task.tables.is_empty() {
            let mut m = Map::new();
            for (k, v) in &task.tables {
                m.insert(k.clone(), json!(v));
            }
            params.insert("tables".into(), Json::Object(m));
        }
        let _ = self.run("data.sqlHistoryRecord", Json::Object(params));
    }

    /// Polls the active preview task, stores a completed result in its document, and updates the
    /// dialog's status fields. A result that arrives for another document or an older request is
    /// dropped; a result whose inputs changed since the snapshot is kept but marked stale.
    pub(crate) fn poll_sql_task(&mut self, values: &mut Map<String, Json>, lang: Language) {
        self.poll_sql_retired();
        let Some(task) = self.sql_task.as_mut() else { return };
        let poll = task.handle.poll();
        match poll {
            PreviewPoll::Running(status) => {
                task.last_status = Some(status);
            }
            PreviewPoll::Ready(outcome) => {
                let task = match self.sql_task.take() {
                    Some(t) => t,
                    None => return,
                };
                let active_uid = self.session.active().map(|d| d.uid);
                let seq_ok = task.request_seq == self.sql_request_seq;
                if active_uid != Some(task.doc_uid) || !seq_ok {
                    return;
                }
                let stale = preview_is_stale(self, &task, values);
                let summary =
                    match self.session.sql_store_preview(task.doc_uid, task.revision, outcome, task.sql.clone(), task.tables.clone(), task.header) {
                        Ok(s) => s,
                        Err(e) => {
                            values.insert("error".into(), json!(e.to_string()));
                            return;
                        }
                    };
                let mut view = SqlPreviewView::new(&summary, task.doc_uid, stale);
                if let Some(v) = view.as_mut() {
                    v.sql = task.sql.clone();
                    v.editor_sql = task.editor_sql.clone();
                    v.header = task.header;
                    v.tables = task.tables.clone();
                    v.revision = task.revision;
                }
                if let Some(view) = &view {
                    values.insert("resultId".into(), json!(view.id));
                    values.insert("resultColumns".into(), json!(view.columns));
                    values.insert("resultRows".into(), json!(view.total_rows));
                    values.insert("resultWidth".into(), json!(view.columns.len()));
                    values.insert("resultElapsedMs".into(), json!(view.elapsed_ms));
                    values.insert("resultStale".into(), json!(stale));
                }
                self.sql_view = view;
            }
            PreviewPoll::Cancelled => {
                let task = match self.sql_task.take() {
                    Some(t) => t,
                    None => return,
                };
                if task.request_seq == self.sql_request_seq {
                    self.record_failed_history(&task, "cancelled");
                    for key in ["resultId", "resultRows", "resultWidth", "resultElapsedMs", "resultColumns", "resultStale"] {
                        values.remove(key);
                    }
                    values.insert("cancelled".into(), json!(lang.tr("The query was cancelled.")));
                }
            }
            PreviewPoll::Failed(message) => {
                let task = match self.sql_task.take() {
                    Some(t) => t,
                    None => return,
                };
                if task.request_seq == self.sql_request_seq {
                    self.record_failed_history(&task, "failed");
                    for key in ["resultId", "resultRows", "resultWidth", "resultElapsedMs", "resultColumns", "resultStale"] {
                        values.remove(key);
                    }
                    // Add back the line offset when a selected statement was run: the error
                    // points at the original editor text, with a jump position when reliable.
                    let (adjusted, location) = crate::sql_editor::locate_error(&message, &task.editor_sql, task.start_line);
                    values.insert("error".into(), json!(adjusted));
                    if let Some((line, pos)) = location {
                        values.insert("__errorLine".into(), json!(line));
                        values.insert("__errorPos".into(), json!(pos));
                    } else {
                        values.remove("__errorLine");
                        values.remove("__errorPos");
                    }
                }
            }
        }
    }
}

/// The stage a running task is in, as a translated phrase.
pub(crate) fn stage_text(lang: Language, stage: &PreviewStage) -> String {
    match stage {
        PreviewStage::Preparing => lang.tr("Preparing…").to_string(),
        PreviewStage::Loading { done, total } => {
            lang.tr("Loading sources ({done}/{total})…").replace("{done}", &done.to_string()).replace("{total}", &total.to_string())
        }
        PreviewStage::Running => lang.tr("Running query…").to_string(),
        PreviewStage::Done => lang.tr("Finishing…").to_string(),
    }
}

/// A cell as compact display text: blanks read `NULL`, empty strings read `""`, errors read their
/// code, numbers drop a trailing `.0`, booleans read TRUE/FALSE. Long text is cut by the caller.
pub(crate) fn display_text(v: &Json) -> String {
    match v {
        Json::Null => "NULL".into(),
        Json::Bool(b) => if *b { "TRUE" } else { "FALSE" }.into(),
        Json::Number(n) => n.as_f64().map(format_number).unwrap_or_else(|| n.to_string()),
        Json::String(s) if s.is_empty() => "\"\"".into(),
        Json::String(s) => s.clone(),
        Json::Object(o) if o.get("error").and_then(Json::as_str).is_some() => o.get("error").and_then(Json::as_str).unwrap_or_default().to_string(),
        Json::Array(_) => "[array]".into(),
        other => other.to_string(),
    }
}

/// The full plain-text value of a cell for copying: blanks copy as empty, numbers without a forced
/// trailing `.0`, errors as their code. Never truncated.
pub(crate) fn copy_text(v: &Json) -> String {
    match v {
        Json::Null => String::new(),
        Json::Bool(b) => if *b { "TRUE" } else { "FALSE" }.into(),
        Json::Number(n) => n.as_f64().map(format_number).unwrap_or_else(|| n.to_string()),
        Json::String(s) => s.clone(),
        Json::Object(o) if o.get("error").and_then(Json::as_str).is_some() => o.get("error").and_then(Json::as_str).unwrap_or_default().to_string(),
        Json::Array(_) => "[array]".into(),
        other => other.to_string(),
    }
}

fn format_number(n: f64) -> String {
    if !n.is_finite() {
        return n.to_string();
    }
    if n.fract() == 0.0 && n.abs() < 1e15 {
        format!("{n:.0}")
    } else {
        let s = format!("{n}");
        s
    }
}

fn cell_color(t: &crate::theme::Tokens, v: &Json) -> Color32 {
    match v {
        Json::Null => t.text_disabled,
        Json::String(s) if s.is_empty() => t.text_disabled,
        Json::Object(o) if o.get("error").is_some() => t.danger,
        _ => t.cell_text,
    }
}

pub(crate) fn clip_text(text: &str, width: f32) -> String {
    let max_chars = ((width - 8.0) / 7.0).max(1.0) as usize;
    if text.chars().count() > max_chars {
        let mut s: String = text.chars().take(max_chars.saturating_sub(1)).collect();
        s.push('…');
        s
    } else {
        text.to_string()
    }
}

/// Fetches the page that covers the visible rows and columns, if the cache does not already hold
/// them. Pages are 200 rows × 64 columns; the current sort is passed so the view stays sorted.
fn ensure_page(session: &mut cella_engine::Session, view: &mut SqlPreviewView) -> Result<(), String> {
    if view.columns.is_empty() || view.total_rows == 0 {
        return Ok(());
    }
    let total_cols = view.columns.len();
    let row0 = (view.scroll.y.max(0.0) / ROW_H).floor() as usize;
    let row1 = (((view.scroll.y + view.viewport.y).max(0.0)) / ROW_H).ceil() as usize;
    let col0 = view.column_at(view.scroll.x.max(0.0)).unwrap_or(0);
    let col1 = view.column_at(view.scroll.x + view.viewport.x.max(1.0)).unwrap_or(total_cols.saturating_sub(1));
    let row_page = (row0 / 200) * 200;
    let rows = (row1.saturating_sub(row0) + 20).clamp(1, 200);
    let col_page = (col0 / 64) * 64;
    let col_count = (col1.saturating_sub(col0) + 2).clamp(1, 64).min(total_cols.saturating_sub(col_page).max(1));
    let sort = (view.sort_column, view.descending);
    let loaded_ok = view.loaded.as_ref().is_some_and(|p| {
        p.sort == sort
            && p.row_offset <= row0
            && p.row_offset + p.values.len() >= row1.min(view.total_rows)
            && p.col_offset <= col0
            && p.col_offset + p.columns.len() > col1.min(total_cols.saturating_sub(1))
    });
    if loaded_ok {
        return Ok(());
    }
    let mut params = Map::new();
    params.insert("id".into(), json!(view.id));
    params.insert("offset".into(), json!(row_page));
    params.insert("rows".into(), json!(rows));
    params.insert("colOffset".into(), json!(col_page));
    params.insert("colCount".into(), json!(col_count));
    if let Some(col) = view.sort_column {
        params.insert("sortColumn".into(), json!(col));
        params.insert("descending".into(), json!(view.descending));
    }
    match session.sql_preview_page_query(&Json::Object(params)) {
        Ok(page) => {
            let row_offset = page.get("offset").and_then(Json::as_u64).unwrap_or(0) as usize;
            let col_offset = page.get("colOffset").and_then(Json::as_u64).unwrap_or(0) as usize;
            let columns: Vec<String> = page
                .get("columns")
                .and_then(Json::as_array)
                .map(|a| a.iter().filter_map(|c| c.as_str().map(str::to_string)).collect())
                .unwrap_or_default();
            let values: Vec<Vec<Json>> = page
                .get("values")
                .and_then(Json::as_array)
                .map(|rows| rows.iter().map(|r| r.as_array().cloned().unwrap_or_default()).collect())
                .unwrap_or_default();
            if let Some(stale) = page.get("stale").and_then(Json::as_bool) {
                view.stale = stale;
            }
            view.loaded = Some(LoadedPage { row_offset, col_offset, columns, values, sort });
            view.loaded_for_sort = Some(sort);
            view.page_error = None;
            Ok(())
        }
        Err(e) => {
            view.page_error = Some(e.to_string());
            Err(e.to_string())
        }
    }
}

/// Re-evaluates whether the shown preview still matches the editor's SQL, source mappings and
/// the workbook revision; any mismatch marks it stale, which disables writing.
pub(crate) fn refresh_staleness(app: &mut SheetApp, values: &Map<String, Json>) {
    let Some(view) = app.sql_view.as_mut() else { return };
    let current_sql = values.get("sql").and_then(Json::as_str).unwrap_or_default().trim().to_string();
    let current_tables = tables_from_values(values);
    let current_header = values.get("header").and_then(Json::as_bool).unwrap_or(true);
    let current_revision = app.session.active().map(|d| d.revision).unwrap_or(0);
    if current_sql != view.editor_sql.trim() || current_tables != view.tables || current_header != view.header || current_revision != view.revision {
        view.stale = true;
    }
}

fn selected_value(view: &SqlPreviewView, row: usize, col: usize) -> Option<&Json> {
    let page = view.loaded.as_ref()?;
    if row < page.row_offset || col < page.col_offset {
        return None;
    }
    page.values.get(row - page.row_offset)?.get(col - page.col_offset)
}

fn copy_selection(session: &mut cella_engine::Session, view: &SqlPreviewView, with_headers: bool) -> Result<String, String> {
    let Some((r0, r1, c0, c1)) = view.selection else {
        return Err("select cells in the result first".into());
    };
    let rows = r1.saturating_sub(r0) + 1;
    let cols = c1.saturating_sub(c0) + 1;
    if rows.saturating_mul(cols) > MAX_COPY_CELLS {
        return Err("the selection is too large to copy".into());
    }
    let total_cols = view.columns.len();
    let mut grid: Vec<Vec<String>> = vec![Vec::with_capacity(cols); rows];
    let mut col_start = c0;
    while col_start <= c1 && col_start < total_cols {
        let cols_req = (c1 - col_start + 1).min(64);
        let mut row_start = r0;
        while row_start <= r1 {
            let rows_req = (r1 - row_start + 1).min(200);
            let mut params = Map::new();
            params.insert("id".into(), json!(view.id));
            params.insert("offset".into(), json!(row_start));
            params.insert("rows".into(), json!(rows_req));
            params.insert("colOffset".into(), json!(col_start));
            params.insert("colCount".into(), json!(cols_req));
            if let Some(col) = view.sort_column {
                params.insert("sortColumn".into(), json!(col));
                params.insert("descending".into(), json!(view.descending));
            }
            let page = session.sql_preview_page_query(&Json::Object(params)).map_err(|e| e.to_string())?;
            let values = page.get("values").and_then(Json::as_array).cloned().unwrap_or_default();
            for (i, row) in values.iter().enumerate() {
                if row_start + i > r1 {
                    break;
                }
                if let Some(cells) = row.as_array() {
                    for (j, v) in cells.iter().enumerate() {
                        let c = col_start + j;
                        if c > c1 {
                            break;
                        }
                        grid[row_start - r0 + i][c - c0] = copy_text(v);
                    }
                }
            }
            row_start += rows_req;
        }
        col_start += cols_req;
    }
    let mut lines = Vec::with_capacity(rows + usize::from(with_headers));
    if with_headers {
        let mut header = Vec::with_capacity(cols);
        for c in c0..=c1.min(total_cols.saturating_sub(1)) {
            header.push(view.columns.get(c).cloned().unwrap_or_default());
        }
        lines.push(header.join("\t"));
    }
    for row in &grid {
        lines.push(row.join("\t"));
    }
    Ok(lines.join("\n"))
}

/// Shows the preview result area: status, summary, copy actions, the virtualised table and the
/// selected cell's full value. Returns nothing; state lives on `app.sql_view`.
pub(crate) fn show(app: &mut SheetApp, ui: &mut Ui, lang: Language, height: f32) {
    if app.sql_view.is_none() {
        return;
    }
    // The visible page is fetched before drawing, from the cached scroll position.
    if let Some(view) = app.sql_view.as_mut() {
        let _ = ensure_page(&mut app.session, view);
    }
    let t = crate::theme::Tokens::get(ui.ctx());
    let Some(view) = app.sql_view.as_mut() else { return };
    if let Some(err) = &view.page_error {
        ui.colored_label(t.danger, err);
    }
    // Summary line: rows, time, shown range, sort state, stale marker.
    let shown_end = view.scroll.y.max(0.0).min(view.total_rows as f32 * ROW_H) / ROW_H;
    let shown_start = (shown_end as usize).min(view.total_rows) + 1;
    let shown_last = (((view.scroll.y + view.viewport.y) / ROW_H).ceil() as usize).min(view.total_rows);
    let mut summary = format!(
        "{} · {} {} · {} {:.0}–{} / {}",
        lang.tr("Result"),
        view.total_rows,
        lang.tr("rows"),
        lang.tr("showing"),
        shown_start,
        shown_last.max(shown_start.saturating_sub(1)),
        view.total_rows
    );
    summary.push_str(&format!(" · {:.0} ms", view.elapsed_ms));
    if let Some(col) = view.sort_column {
        let name = view.columns.get(col).cloned().unwrap_or_default();
        summary.push_str(&format!(" · {} {}", lang.tr("preview sorted by"), if view.descending { format!("{name} ↓") } else { format!("{name} ↑") }));
    }
    ui.horizontal_wrapped(|ui| {
        ui.label(egui::RichText::new(summary).small().monospace());
        if view.stale {
            ui.label(egui::RichText::new(lang.tr("stale — run again")).small().strong().color(t.danger));
        }
    });
    if view.sort_column.is_some() && !view.stale {
        ui.label(egui::RichText::new(lang.tr("Sorting is a preview view only; writing keeps the SQL order.")).small().weak());
    }
    for line in &view.skipped {
        let text = line.as_str().map(str::to_string).unwrap_or_else(|| line.get("name").and_then(Json::as_str).unwrap_or_default().to_string());
        ui.label(egui::RichText::new(text).small().weak());
    }
    if !view.columns.is_empty() {
        // Copy actions: the selected rectangle, with or without column names; full values.
        let selection = view.selection;
        let mut copy_req: Option<bool> = None;
        ui.horizontal_wrapped(|ui| {
            let can = selection.is_some();
            if crate::widgets::text_button_compact(ui, lang.tr("Copy"), false, can).clicked() {
                copy_req = Some(false);
            }
            if crate::widgets::text_button_compact(ui, lang.tr("Copy with headers"), false, can).clicked() {
                copy_req = Some(true);
            }
            if let Some((r0, _, c0, _)) = selection {
                let cell = selected_value(view, r0, c0).map(copy_text).unwrap_or_default();
                ui.label(egui::RichText::new(format!("{}: {}", lang.tr("Selected"), clip_text(&cell, 160.0))).small().weak());
            }
        });
        if let Some(with_header) = copy_req {
            match copy_selection(&mut app.session, view, with_header) {
                Ok(text) => ui.ctx().copy_text(text),
                Err(e) => app.message = Some(("SQL".into(), e)),
            }
        }
        // The table: fixed header strip, then the body scrolls both ways; only visible cells are
        // painted. The ScrollArea follows the header in the layout so it occupies the body area.
        let avail_w = ui.available_width().max(120.0);
        let (header_rect, _) = ui.allocate_exact_size(vec2(avail_w, HEADER_H), Sense::hover());
        let mono_family = egui::TextStyle::Monospace.resolve(ui.style()).family;
        let cell_font = FontId::new(11.0, mono_family.clone());
        let head_font = FontId::new(11.5, mono_family);
        let total_size = vec2(view.total_width().max(1.0), (view.total_rows as f32 * ROW_H).max(1.0));
        let scroll_id = egui::Id::unique(("cella.sql_result.scroll", view.id));
        let mut clicked_cell: Option<(usize, usize, bool)> = None;
        let mut scroll_delta = egui::Vec2::ZERO;
        let mut body_viewport = vec2(avail_w, height);
        egui::ScrollArea::both().id_salt(scroll_id).max_width(avail_w).max_height(height).auto_shrink([false, false]).show_viewport(
            ui,
            |ui, viewport| {
                ui.set_min_size(total_size);
                let (rect, response) = ui.allocate_exact_size(total_size, Sense::click());
                scroll_delta = egui::vec2(viewport.min.x, viewport.min.y);
                body_viewport = viewport.size();
                let clip = ui.clip_rect();
                let painter = ui.painter().with_clip_rect(clip);
                // Body cells: only the visible rows and columns.
                let first_col = view.column_at(viewport.min.x.max(0.0)).unwrap_or(0);
                let last_col = view.column_at(viewport.max.x.max(0.0)).unwrap_or(view.columns.len().saturating_sub(1));
                let first_row = (viewport.min.y.max(0.0) / ROW_H).floor() as usize;
                let last_row = ((viewport.max.y.max(0.0)) / ROW_H).ceil().min(view.total_rows as f32) as usize;
                for row in first_row..last_row.min(view.total_rows) {
                    let y = rect.top() + row as f32 * ROW_H;
                    if row % 2 == 1 {
                        painter.rect_filled(Rect::from_min_size(pos2(rect.left(), y), vec2(total_size.x, ROW_H)), 0.0, t.hover);
                    }
                    for col in first_col..=last_col.min(view.columns.len().saturating_sub(1)) {
                        let x = rect.left() + view.col_left(col);
                        let w = view.width_of(col);
                        let cell_rect = Rect::from_min_size(pos2(x, y), vec2(w, ROW_H));
                        if view.selection.is_some_and(|(r0, r1, c0, c1)| row >= r0 && row <= r1 && col >= c0 && col <= c1) {
                            painter.rect_filled(cell_rect, 0.0, t.sel_fill);
                            painter.rect_stroke(cell_rect, 0.0, Stroke::new(1.0, t.sel_border), StrokeKind::Inside);
                        }
                        painter.line_segment([pos2(x + w, y), pos2(x + w, y + ROW_H)], Stroke::new(1.0, t.gridline));
                        let text = selected_value(view, row, col).map(display_text).unwrap_or_default();
                        let text = clip_text(&text, w);
                        let ink = selected_value(view, row, col).map(|v| cell_color(&t, v)).unwrap_or(t.text);
                        painter.text(pos2(x + 4.0, y + ROW_H * 0.5), Align2::LEFT_CENTER, text, cell_font.clone(), ink);
                    }
                    painter.line_segment([pos2(rect.left(), y + ROW_H), pos2(rect.right(), y + ROW_H)], Stroke::new(1.0, t.gridline));
                }
                if response.clicked()
                    && let Some(pos) = response.interact_pointer_pos()
                {
                    let local = pos - rect.min;
                    if local.x >= 0.0 && local.y >= 0.0 && local.y < (view.total_rows as f32 * ROW_H) {
                        let row = (local.y / ROW_H).floor() as usize;
                        if let Some(col) = view.column_at(local.x) {
                            let shift = ui.input(|i| i.modifiers.shift);
                            clicked_cell = Some((row, col, shift));
                        }
                    }
                }
            },
        );
        view.scroll = scroll_delta;
        view.viewport = body_viewport;
        // Header strip, drawn after the body at the current horizontal offset so it stays fixed
        // while the body scrolls vertically.
        let h_offset = view.scroll.x;
        let painter = ui.painter().with_clip_rect(header_rect);
        painter.rect_filled(header_rect, 0.0, t.header_bg);
        let first_col = view.column_at(h_offset.max(0.0)).unwrap_or(0);
        let last_col = view.column_at(h_offset + header_rect.width()).unwrap_or(view.columns.len().saturating_sub(1));
        for col in first_col..=last_col.min(view.columns.len().saturating_sub(1)) {
            let x = header_rect.left() + view.col_left(col) - h_offset;
            let w = view.width_of(col);
            let r = Rect::from_min_size(pos2(x, header_rect.top()), vec2(w, HEADER_H));
            painter.rect_stroke(r, 0.0, Stroke::new(1.0, t.header_line), StrokeKind::Inside);
            let name = view.columns.get(col).cloned().unwrap_or_default();
            let arrow = match view.sort_column {
                Some(sc) if sc == col => {
                    if view.descending {
                        " ↓"
                    } else {
                        " ↑"
                    }
                }
                _ => "",
            };
            let text = clip_text(&format!("{name}{arrow}"), w);
            painter.text(pos2(x + 6.0, header_rect.center().y), Align2::LEFT_CENTER, text, head_font.clone(), t.header_text);
        }
        // Header clicks: near an edge starts a column resize; elsewhere toggles sorting over the
        // full result. Sorting is a preview view; the selection is cleared.
        let pointer = ui.ctx().pointer_interact_pos();
        let primary_down = ui.input(|i| i.pointer.primary_down());
        let primary_pressed = ui.input(|i| i.pointer.primary_pressed());
        if let Some(pos) = pointer {
            if !primary_down {
                view.resizing = None;
            }
            if primary_pressed && header_rect.contains(pos) {
                let content_x = pos.x - header_rect.left() + h_offset;
                if let Some(col) = view.column_at(content_x) {
                    let right = view.col_left(col) + view.width_of(col);
                    if (right - content_x).abs() <= 5.0 {
                        view.resizing = Some(col);
                    } else {
                        // A plain header click cycles: ascending, descending, off.
                        if view.sort_column == Some(col) {
                            if !view.descending {
                                view.descending = true;
                            } else {
                                view.sort_column = None;
                                view.descending = false;
                            }
                        } else {
                            view.sort_column = Some(col);
                            view.descending = false;
                        }
                        view.selection = None;
                        view.anchor = None;
                        view.detail = None;
                        view.loaded = None;
                    }
                }
            }
            if primary_down && let Some(col) = view.resizing {
                let content_x = pos.x - header_rect.left() + h_offset;
                let left = view.col_left(col);
                let w = (content_x - left).clamp(MIN_COL_W, MAX_COL_W);
                view.col_widths.insert(col, w);
            }
        }
        if let Some((row, col, shift)) = clicked_cell {
            view.table_focused = true;
            if shift && let Some((ar, ac)) = view.anchor {
                view.selection = Some((ar.min(row), ar.max(row), ac.min(col), ac.max(col)));
            } else {
                view.anchor = Some((row, col));
                view.selection = Some((row, row, col, col));
            }
            view.detail = selected_value(view, row, col).map(copy_text);
        }
        // Ctrl+C copies the selected rectangle while the table holds the keyboard.
        if view.table_focused && ui.input(|i| i.key_pressed(Key::C) && i.modifiers.command) && view.selection.is_some() {
            match copy_selection(&mut app.session, view, false) {
                Ok(text) => ui.ctx().copy_text(text),
                Err(e) => app.message = Some(("SQL".into(), e)),
            }
        }
        // The selected cell's full value, untruncated.
        if let Some(detail) = &view.detail {
            ui.horizontal_wrapped(|ui| {
                ui.label(egui::RichText::new(format!("{}:", lang.tr("Value"))).small().weak());
                ui.label(egui::RichText::new(clip_text(detail, 600.0)).small().monospace());
            });
        }
    }
}
