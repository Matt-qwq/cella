//! The SQL query window: a large, movable, resizable editor over the workbook's sheets.
//!
//! This replaces the old small fixed dialog. On a shell with real OS windows it is an
//! independent egui viewport; where separate windows are unavailable (an embedded shell,
//! a test harness) it falls back to an equally large `egui::Window` in the main viewport.
//! Either way it is not modal: the sheet behind stays usable, a failed run shows its error
//! here and keeps the SQL text, and closing and reopening keeps the draft (held in the
//! context's temp data, keyed below).

use super::Dialog;
use egui::Key;
use serde_json::{Map, Value as Json, json};

use crate::SheetApp;

/// The large-window footprint the SQL editor asks for, before it is clamped to the screen.
const SQL_WINDOW_W: f32 = 960.0;
/// The large-window height the SQL editor asks for, before it is clamped to the screen.
const SQL_WINDOW_H: f32 = 640.0;
/// Margin kept around the window on a small screen, so its frame stays reachable.
const SQL_WINDOW_MARGIN: f32 = 16.0;
#[cfg(test)]
/// The most result rows drawn as a preview; the full answer still lands on the result sheet.
const SQL_PREVIEW_ROWS: usize = 20;
#[cfg(test)]
/// The most result columns drawn per preview row.
const SQL_PREVIEW_COLS: usize = 8;
/// The most header names shown on one available-table chip.
const SQL_CHIP_HEADERS: usize = 4;
/// The engine's state value for a table that loads whole, as `data.sqlTables` reports it.
const SQL_TABLE_READY: &str = "ready";

/// The size the SQL window takes on a screen of `available`: the large default, shrunk to
/// fit with a margin on a narrow or short screen, never negative and never NaN-sized.
fn sql_window_size(available: egui::Vec2) -> egui::Vec2 {
    let width = if available.x.is_finite() { (available.x - 2.0 * SQL_WINDOW_MARGIN).clamp(0.0, SQL_WINDOW_W) } else { SQL_WINDOW_W };
    let height = if available.y.is_finite() { (available.y - 2.0 * SQL_WINDOW_MARGIN).clamp(0.0, SQL_WINDOW_H) } else { SQL_WINDOW_H };
    egui::vec2(width, height)
}

/// A SQL table name as the query engine takes it: bare when it is a plain ASCII identifier,
/// double-quoted (with embedded quotes doubled) otherwise — a sheet named `My Data` or
/// with Chinese characters is quoted, which the engine accepts either way.
fn quoted_table(name: &str) -> String {
    let name = name.trim();
    let plain = !name.is_empty()
        && name.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if plain { name.to_string() } else { format!("\"{}\"", name.replace('"', "\"\"")) }
}

/// The starter query for a fresh editor: `SELECT *` over the first available table, or
/// `SELECT 1` when the workbook has no table to name yet.
fn sql_default_query(first_table: Option<&str>) -> String {
    match first_table.map(str::trim).filter(|t| !t.is_empty()) {
        Some(table) => format!("SELECT * FROM {}", quoted_table(table)),
        None => "SELECT 1".to_string(),
    }
}

#[cfg(test)]
/// The `data.sqlQuery` params for one run, built from the fields as they stand now — the
/// SQL being exactly what the editor holds (the old dialog sent no `sql` at all until the
/// user had typed), the target defaulting to `Query` at `A1`, an unnamed save staying a
/// one-off run, and any subrange the user loaded for a too-large table going as `tables`
/// (the only way the engine will load part of one).
fn sql_run_params(sql: &str, to: &str, at: &str, name: &str, subranges: &Json) -> Json {
    let mut params = Map::new();
    params.insert("sql".into(), json!(sql));
    let to = to.trim();
    params.insert("to".into(), json!(if to.is_empty() { "Query" } else { to }));
    let at = at.trim();
    params.insert("at".into(), json!(if at.is_empty() { "A1" } else { at }));
    let name = name.trim();
    if !name.is_empty() {
        params.insert("name".into(), json!(name));
    }
    if let Some(tables) = subranges.as_object().filter(|t| !t.is_empty()) {
        params.insert("tables".into(), json!(tables.clone()));
    }
    Json::Object(params)
}

/// Binds the window to the document it opened on, recorded in the dialog values the first
/// frame it is drawn: the uid every later frame must still match (see
/// [`sql_doc_switched`]).
fn bind_sql_doc(values: &mut Map<String, Json>, current: Option<u64>) -> Option<u64> {
    match (values.get("__sqlDocUid").and_then(Json::as_u64), current) {
        (Some(bound), _) => Some(bound),
        (None, Some(uid)) => {
            values.insert("__sqlDocUid".into(), json!(uid));
            Some(uid)
        }
        (None, None) => None,
    }
}

/// Whether the workbook moved away from the one this window opened on. The window saves
/// its draft under the bound document and closes then: its SQL, target and results all
/// belong to that workbook, and running them in another would query and write the wrong
/// book (the engine runs against the active document).
fn sql_doc_switched(bound: Option<u64>, current: Option<u64>) -> bool {
    bound.is_some() && bound != current
}

/// The engine's whole-table cell limit, mirrored so an over-limit subrange is refused
/// here, inline, instead of by a failed run.
const SQL_TABLE_LIMIT: u64 = 4_194_304;

/// A usable subrange for one too-large table, as the engine's `tables` entry takes it:
/// `Sheet!A1:B2` with the sheet name quoted the way a reference quotes it. The user types
/// just the range (`A1:B2`, or a single cell); a sheet prefix is accepted when it names
/// this table (bare, single- or double-quoted). Anything else is refused with the reason.
fn sql_subrange_reference(table: &str, input: &str, limit: u64) -> Result<String, String> {
    let input = input.trim();
    if input.is_empty() {
        return Err(format!("enter a range like A1:B2 for {table}"));
    }
    let body = match input.rsplit_once('!') {
        Some((sheet, body)) => {
            let mut sheet = cella_engine::core::unquote_sheet(sheet);
            if let Some(inner) = sheet.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
                sheet = inner.replace("\"\"", "\"");
            }
            if sheet != table && !sheet.eq_ignore_ascii_case(table) {
                return Err(format!("{input} is a range on {sheet}, not on {table}"));
            }
            body
        }
        None => input,
    };
    let range = cella_engine::core::RangeRef::parse(body).ok_or_else(|| format!("not a range like A1:B2: {input}"))?;
    let cells = range.count();
    if cells > limit {
        return Err(format!("{} range {} is {cells} cells, over the {limit} limit - pick a smaller range", table, range.a1()));
    }
    Ok(format!("{}!{}", cella_engine::core::quote_sheet(table), range.a1()))
}

/// Applies one too-large table's range field: a typed range is validated and stored under
/// its table name for the next run's `tables`; clearing the field unloads it again. A
/// refusal lands in the same inline error the run errors use, and the SQL is untouched.
fn apply_sql_subrange(values: &mut Map<String, Json>, table: &SqlTable, input: &str) {
    if input.trim().is_empty() {
        if let Some(map) = values.get_mut("__subranges").and_then(Json::as_object_mut) {
            map.remove(&table.name);
        }
        values.remove("error");
        return;
    }
    match sql_subrange_reference(&table.name, input, table.limit.unwrap_or(SQL_TABLE_LIMIT)) {
        Ok(reference) => {
            if !values.get("__subranges").is_some_and(Json::is_object) {
                values.insert("__subranges".into(), json!({}));
            }
            if let Some(map) = values.get_mut("__subranges").and_then(Json::as_object_mut) {
                map.insert(table.name.clone(), json!(reference));
            }
            values.remove("error");
        }
        Err(e) => {
            values.insert("error".into(), json!(e));
        }
    }
}

/// The default result sheet name: `Query` when no sheet has it, else the first `QueryN`
/// free — a first run must not land on and overwrite a sheet that already holds data.
fn sql_fresh_target(existing: &[String]) -> String {
    let taken = |candidate: &str| existing.iter().any(|n| n.eq_ignore_ascii_case(candidate));
    if !taken("Query") {
        return "Query".to_string();
    }
    for i in 1..1000 {
        let candidate = format!("Query{i}");
        if !taken(&candidate) {
            return candidate;
        }
    }
    "Query".to_string()
}

#[cfg(test)]
/// The existing sheet a typed target names (the engine matches ASCII case-insensitively
/// and writes into it), so the window can warn before a run overwrites its top-left.
fn sql_existing_target<'a>(existing: &'a [String], to: &str) -> Option<&'a str> {
    let to = to.trim();
    if to.is_empty() {
        return None;
    }
    existing.iter().find(|n| n.eq_ignore_ascii_case(to)).map(|n| n.as_str())
}

#[cfg(test)]
/// Records one run's outcome in the dialog values: a readable success line and the result
/// columns on `Ok`, the engine's error on `Err`. The SQL draft and the target fields are
/// never touched, so a failure keeps what the user typed and the window stays open.
fn record_sql_run(values: &mut Map<String, Json>, rows_word: &str, outcome: Result<Json, String>) {
    match outcome {
        Ok(r) => {
            values.remove("error");
            let rows = r.get("rows").and_then(Json::as_u64).unwrap_or(0);
            let sheet = r.get("sheet").and_then(Json::as_str).unwrap_or_default();
            values.insert("done".into(), json!(format!("{rows} {rows_word} × {sheet}")));
            let columns: Vec<String> = r
                .get("columns")
                .and_then(Json::as_array)
                .map(|a| a.iter().filter_map(|c| c.as_str().map(str::to_string)).take(64).collect())
                .unwrap_or_default();
            let lines = r.get("preview").filter(|p| p.is_array()).map(|p| preview_lines(&columns, p));
            values.insert("resultColumns".into(), json!(columns));
            match lines {
                Some(lines) => {
                    values.insert("previewLines".into(), json!(lines));
                }
                _ => {
                    values.remove("previewLines");
                }
            }
            let skipped = r.get("skipped").map(skipped_lines).unwrap_or_default();
            if skipped.is_empty() {
                values.remove("skippedLines");
            } else {
                values.insert("skippedLines".into(), json!(skipped));
            }
        }
        Err(e) => {
            values.insert("error".into(), json!(e));
            values.remove("done");
            values.remove("resultColumns");
            values.remove("previewLines");
            values.remove("skippedLines");
        }
    }
}

/// One available table as its chip reads: a ready table shows its name, the range it
/// loads as and its first few columns (`+N` past the cap); an empty or too-large table
/// says so in the words the caller translated.
fn table_chip(table: &SqlTable, empty_word: &str, large_word: &str) -> String {
    match table.state.as_str() {
        "empty" => format!("{} ({empty_word})", table.name),
        "tooLarge" => format!("{} ({large_word})", table.name),
        _ => {
            let mut chip = table.name.clone();
            if let Some(range) = table.range.as_deref().filter(|r| !r.is_empty()) {
                chip.push_str("  ");
                chip.push_str(range);
            }
            if !table.columns.is_empty() {
                let shown = &table.columns[..table.columns.len().min(SQL_CHIP_HEADERS)];
                chip.push_str(" · ");
                chip.push_str(&shown.join(", "));
                if table.columns.len() > SQL_CHIP_HEADERS {
                    chip.push_str(&format!(" +{}", table.columns.len() - SQL_CHIP_HEADERS));
                }
            }
            chip
        }
    }
}

#[cfg(test)]
/// The readable lines for the tables a run skipped for size: each names the table and
/// carries the engine's own hint (its limit and a smaller range to load through the
/// query's `tables`), or the bare cell counts when no hint came back.
fn skipped_lines(skipped: &Json) -> Vec<String> {
    let Some(items) = skipped.as_array() else { return Vec::new() };
    items
        .iter()
        .take(8)
        .filter_map(|item| {
            if let Some(text) = item.as_str() {
                return Some(text.to_string());
            }
            let object = item.as_object()?;
            let name = object.get("name").and_then(Json::as_str).unwrap_or_default();
            if let Some(hint) = object.get("hint").and_then(Json::as_str).filter(|h| !h.is_empty()) {
                return Some(format!("{name}: {hint}"));
            }
            match (object.get("cells").and_then(Json::as_u64), object.get("limit").and_then(Json::as_u64)) {
                (Some(cells), Some(limit)) => Some(format!("{name}: {cells} / {limit}")),
                _ => Some(name.to_string()),
            }
        })
        .collect()
}

/// The second line under a non-ready table: the engine's hint when it gave one (its limit
/// and a smaller range to load), else its bare cell count against the limit.
fn table_detail(table: &SqlTable) -> Option<String> {
    if let Some(hint) = table.hint.as_deref().filter(|h| !h.is_empty()) {
        return Some(hint.to_string());
    }
    match (table.cells, table.limit) {
        (Some(cells), Some(limit)) => Some(format!("{cells} / {limit}")),
        _ => None,
    }
}

#[cfg(test)]
/// One preview cell as plain text, truncated so one wide value cannot stretch the window.
fn cell_text(value: &Json) -> String {
    const CELL_MAX: usize = 40;
    let text = match value {
        Json::Null => String::new(),
        Json::Bool(b) => (if *b { "TRUE" } else { "FALSE" }).to_string(),
        Json::Number(n) => n.to_string(),
        Json::String(s) => s.clone(),
        _ => String::new(),
    };
    if text.chars().count() > CELL_MAX {
        let mut cut: String = text.chars().take(CELL_MAX).collect();
        cut.push('…');
        cut
    } else {
        text
    }
}

#[cfg(test)]
/// The capped preview lines for a run result: at most [`SQL_PREVIEW_ROWS`] rows and
/// [`SQL_PREVIEW_COLS`] columns, from an array of rows (each row an array of cells, or an
/// object read in `columns` order). Anything else previews as nothing.
fn preview_lines(columns: &[String], preview: &Json) -> Vec<String> {
    let Some(rows) = preview.as_array() else { return Vec::new() };
    rows.iter()
        .take(SQL_PREVIEW_ROWS)
        .map(|row| {
            let mut cells: Vec<String> = match row {
                Json::Array(cells) => cells.iter().map(cell_text).collect(),
                Json::Object(cells) => columns.iter().map(|c| cells.get(c).map(cell_text).unwrap_or_default()).collect(),
                _ => Vec::new(),
            };
            if cells.len() > SQL_PREVIEW_COLS {
                cells.truncate(SQL_PREVIEW_COLS);
                cells.push("…".into());
            }
            cells.join(" | ")
        })
        .collect()
}

/// One sheet as `data.sqlTables` reports it: `ready` with the range and columns it loads
/// as, `empty` with neither, or `tooLarge` with the limit and a usable smaller-range hint.
struct SqlTable {
    name: String,
    state: String,
    range: Option<String>,
    cells: Option<u64>,
    row_count: Option<u64>,
    columns: Vec<String>,
    types: Vec<String>,
    limit: Option<u64>,
    hint: Option<String>,
}

/// The `data.sqlTables` answer as table rows; entries without a name are dropped.
fn parse_sql_tables(r: &Json) -> Vec<SqlTable> {
    let Some(tables) = r.get("tables").and_then(Json::as_array) else { return Vec::new() };
    tables
        .iter()
        .filter_map(|t| {
            let name = t.get("name").and_then(Json::as_str)?.to_string();
            Some(SqlTable {
                name,
                state: t.get("state").and_then(Json::as_str).unwrap_or_default().to_string(),
                range: t.get("range").and_then(Json::as_str).map(str::to_string),
                cells: t.get("cells").and_then(Json::as_u64),
                row_count: t.get("rowCount").and_then(Json::as_u64),
                columns: t
                    .get("columns")
                    .and_then(Json::as_array)
                    .map(|a| a.iter().filter_map(|c| c.as_str().map(str::to_string)).collect())
                    .unwrap_or_default(),
                types: t
                    .get("types")
                    .and_then(Json::as_array)
                    .map(|a| a.iter().filter_map(|c| c.as_str().map(str::to_string)).collect())
                    .unwrap_or_default(),
                limit: t.get("limit").and_then(Json::as_u64),
                hint: t.get("hint").and_then(Json::as_str).map(str::to_string),
            })
        })
        .collect()
}

/// The first table a query can run over as it stands: ready to load whole.
fn first_ready_name(tables: &[SqlTable]) -> Option<&str> {
    tables.iter().find(|t| t.state == "ready").map(|t| t.name.as_str())
}

/// The workbook's tables, as the engine will load them, read fresh each frame from the
/// active document, so the list and the next run always belong to the document on screen.
fn sql_tables(app: &mut SheetApp) -> Vec<SqlTable> {
    if let Ok(r) = app.session.run("data.sqlTables", json!({})) {
        return parse_sql_tables(&r);
    }
    // An engine without the listing command: fall back to each sheet's used range as a
    // ready table over its first row's headers, as the list read before the command came.
    let Some(doc) = app.session.active() else { return Vec::new() };
    doc.wb
        .sheets
        .iter()
        .filter_map(|sh| {
            let used = sh.used_range()?;
            let columns = (used.start.col..=used.end.col)
                .filter_map(|col| {
                    let title = sh.value(cella_engine::core::CellRef::new(used.start.row, col)).display();
                    let title = title.trim().to_string();
                    (!title.is_empty()).then_some(title)
                })
                .take(8)
                .collect();
            Some(SqlTable {
                name: sh.name.clone(),
                state: "ready".to_string(),
                range: Some(used.a1()),
                cells: Some(used.count()),
                row_count: Some(u64::from(used.height().saturating_sub(1))),
                columns,
                types: Vec::new(),
                limit: None,
                hint: None,
            })
        })
        .collect()
}

/// The cached `data.sqlTables` answer as JSON, for the revision-keyed cache below.
fn tables_to_json(tables: &[SqlTable]) -> Json {
    let rows: Vec<Json> = tables
        .iter()
        .map(|t| {
            let mut entry = Map::new();
            entry.insert("name".into(), json!(t.name.clone()));
            entry.insert("state".into(), json!(t.state.clone()));
            if let Some(range) = &t.range {
                entry.insert("range".into(), json!(range.clone()));
            }
            if let Some(cells) = t.cells {
                entry.insert("cells".into(), json!(cells));
            }
            if let Some(row_count) = t.row_count {
                entry.insert("rowCount".into(), json!(row_count));
            }
            entry.insert("columns".into(), json!(t.columns.clone()));
            if !t.types.is_empty() {
                entry.insert("types".into(), json!(t.types.clone()));
                entry.insert("typesSampled".into(), json!(true));
            }
            if let Some(limit) = t.limit {
                entry.insert("limit".into(), json!(limit));
            }
            if let Some(hint) = &t.hint {
                entry.insert("hint".into(), json!(hint.clone()));
            }
            Json::Object(entry)
        })
        .collect();
    json!({"tables": rows})
}

/// The workbook's tables for this frame, rescanned only when the document moves: the
/// listing command walks every sheet's values, so asking it every frame would rescan the
/// workbook at refresh rate. An edit behind the (non-modal) window bumps the revision and
/// the next frame rescans. The cache lives in the dialog values, keyed by document uid
/// and revision, so another workbook never sees this one's tables.
fn sql_tables_cached(app: &mut SheetApp, d: &mut Dialog) -> Vec<SqlTable> {
    let identity = app.session.active().map(|doc| (doc.uid, doc.revision));
    if let Some((uid, revision)) = identity
        && d.values.get("__sqlTablesUid").and_then(Json::as_u64) == Some(uid)
        && d.values.get("__sqlTablesRev").and_then(Json::as_u64) == Some(revision)
        && let Some(cached) = d.values.get("__sqlTables")
    {
        return parse_sql_tables(cached);
    }
    let tables = sql_tables(app);
    if let Some((uid, revision)) = identity {
        d.values.insert("__sqlTablesUid".into(), json!(uid));
        d.values.insert("__sqlTablesRev".into(), json!(revision));
        d.values.insert("__sqlTables".into(), tables_to_json(&tables));
    }
    tables
}

/// The stable temp-data key holding one workbook's SQL draft, so closing and reopening
/// the window restores what was typed there — and only there.
fn sql_draft_id(doc_uid: u64) -> egui::Id {
    egui::Id::unique("cella.sql_query.draft").with(doc_uid)
}

/// The temp-data key holding one workbook's SQL tabs (texts, carets and the active tab).
fn sql_tabs_id(doc_uid: u64) -> egui::Id {
    egui::Id::unique("cella.sql_query.tabs").with(doc_uid)
}

/// The starter query for a fresh editor or tab: the active sheet when it is a ready table, else
/// the first ready table, else `SELECT 1`.
fn sql_starter_query(app: &SheetApp, tables: &[SqlTable]) -> String {
    let active = app.session.active().and_then(|doc| doc.wb.active().map(|sh| sh.name.clone()));
    let active_ready = active.as_deref().and_then(|n| tables.iter().find(|t| t.state == SQL_TABLE_READY && t.name == n).map(|t| t.name.as_str()));
    sql_default_query(active_ready.or_else(|| first_ready_name(tables)))
}

/// Saves the current tab's text and caret, then loads `target` as the active tab.
fn sql_switch_tab(values: &mut Map<String, Json>, sql: &mut String, target: u64) {
    let current = values.get("__sqlActiveTab").and_then(Json::as_u64).unwrap_or(0);
    let cursor = values.get("__sqlCursor").and_then(Json::as_u64).unwrap_or(sql.chars().count() as u64);
    let mut target_sql: Option<String> = None;
    let mut target_cursor: Option<u64> = None;
    if let Some(tabs) = values.get_mut("__sqlTabs").and_then(Json::as_array_mut) {
        if let Some(tab) = tabs.iter_mut().find(|t| t["id"].as_u64() == Some(current)) {
            tab["sql"] = json!(sql.as_str());
            tab["cursor"] = json!(cursor);
        }
        if let Some(tab) = tabs.iter().find(|t| t["id"].as_u64() == Some(target)) {
            target_sql = tab["sql"].as_str().map(str::to_string);
            target_cursor = tab["cursor"].as_u64();
        }
    }
    if let Some(s) = target_sql {
        *sql = s;
        values.insert("sql".into(), json!(sql.as_str()));
    }
    if let Some(c) = target_cursor {
        values.insert("__sqlCursorSet".into(), json!(c));
    }
    values.insert("__sqlActiveTab".into(), json!(target));
    values.remove("__completions");
    values.insert("__compSuppress".into(), json!(true));
}

/// Adds a tab with `text`, makes it active and returns the new id.
fn sql_add_tab(values: &mut Map<String, Json>, sql: &mut String, text: &str, cursor: usize) -> u64 {
    let current = values.get("__sqlActiveTab").and_then(Json::as_u64).unwrap_or(0);
    let existing_cursor = values.get("__sqlCursor").and_then(Json::as_u64).unwrap_or(sql.chars().count() as u64);
    let next = values.get("__sqlNextTab").and_then(Json::as_u64).unwrap_or(1).max(1);
    values.insert("__sqlNextTab".into(), json!(next + 1));
    if let Some(tabs) = values.get_mut("__sqlTabs").and_then(Json::as_array_mut) {
        if let Some(tab) = tabs.iter_mut().find(|t| t["id"].as_u64() == Some(current)) {
            tab["sql"] = json!(sql.as_str());
            tab["cursor"] = json!(existing_cursor);
        }
        tabs.push(json!({"id": next, "sql": text, "cursor": cursor}));
    }
    *sql = text.to_string();
    values.insert("sql".into(), json!(sql.as_str()));
    values.insert("__sqlActiveTab".into(), json!(next));
    values.insert("__sqlCursorSet".into(), json!(cursor));
    values.remove("__completions");
    values.insert("__compSuppress".into(), json!(true));
    next
}

/// Closes the active tab and activates its neighbour (or leaves one fresh tab).
fn sql_close_tab(app: &SheetApp, tables: &[SqlTable], values: &mut Map<String, Json>, sql: &mut String, lang: crate::i18n::Language) {
    let active = values.get("__sqlActiveTab").and_then(Json::as_u64).unwrap_or(0);
    let starter = sql_starter_query(app, tables);
    let mut next_target: Option<u64> = None;
    let mut fresh: Option<u64> = None;
    let mut removed = 0usize;
    let next_id = values.get("__sqlNextTab").and_then(Json::as_u64).unwrap_or(1).max(1);
    if let Some(tabs) = values.get_mut("__sqlTabs").and_then(Json::as_array_mut) {
        if let Some(pos) = tabs.iter().position(|t| t["id"].as_u64() == Some(active)) {
            tabs.remove(pos);
            removed = pos;
        }
        if tabs.is_empty() {
            let id = next_id;
            tabs.push(json!({"id": id, "sql": starter, "cursor": starter.chars().count()}));
            fresh = Some(id);
        } else {
            let idx = removed.min(tabs.len().saturating_sub(1));
            next_target = tabs.get(idx).and_then(|t| t["id"].as_u64());
        }
    }
    if fresh.is_some() {
        values.insert("__sqlNextTab".into(), json!(next_id + 1));
    }
    if let Some(id) = fresh {
        *sql = starter.clone();
        values.insert("sql".into(), json!(sql.as_str()));
        values.insert("__sqlActiveTab".into(), json!(id));
        values.insert("__sqlCursorSet".into(), json!(starter.chars().count()));
    } else if let Some(id) = next_target {
        sql_switch_tab(values, sql, id);
    }
    values.remove("__completions");
    values.insert("__compSuppress".into(), json!(true));
    let _ = (app, lang);
}

/// The run history panel: recent runs for this workbook with status, elapsed time and row count.
/// Clicking Fill puts the statement in the editor; it is not executed until Run.
fn sql_history_panel(app: &mut SheetApp, ui: &mut egui::Ui, d: &mut Dialog, lang: crate::i18n::Language, sql: &mut String) {
    let history = app.session.run("data.sqlHistory", json!({})).unwrap_or(Json::Null);
    let items: Vec<Json> = history.get("history").and_then(Json::as_array).cloned().unwrap_or_default();
    let mut load_sql: Option<String> = None;
    let mut clear = false;
    let mut close = false;
    egui::ScrollArea::vertical().id_salt("sql_history_list").max_height(120.0).auto_shrink([false, true]).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new(lang.tr("History (this session)")).strong());
            if crate::widgets::text_button_compact(ui, lang.tr("Clear history"), false, !items.is_empty()).clicked() {
                clear = true;
            }
            if crate::widgets::text_button_compact(ui, lang.tr("Close"), false, true).clicked() {
                close = true;
            }
        });
        if items.is_empty() {
            ui.label(egui::RichText::new(lang.tr("No runs yet.")).small().weak());
        }
        for item in items.iter().take(50) {
            let sql_text = item.get("sql").and_then(Json::as_str).unwrap_or_default();
            let status = item.get("status").and_then(Json::as_str).unwrap_or_default();
            let rows = item.get("rows").and_then(Json::as_u64).map(|n| format!("{n} {}", lang.tr("rows"))).unwrap_or_default();
            let elapsed = item.get("elapsedMs").and_then(Json::as_f64).unwrap_or(0.0);
            let one_line = sql_text.replace(['\n', '\r'], " ");
            let label = format!(
                "{} · {} · {:.0} ms{}",
                lang.tr(status),
                crate::sql_result::clip_text(&one_line, 70.0),
                elapsed,
                if rows.is_empty() { String::new() } else { format!(" · {rows}") }
            );
            if crate::widgets::text_button_compact(ui, &label, false, true).clicked() {
                load_sql = Some(sql_text.to_string());
            }
        }
    });
    if clear {
        let _ = app.session.run("data.sqlHistory", json!({"clear": true}));
    }
    if close {
        d.values.remove("__historyPanel");
    }
    if let Some(text) = load_sql {
        *sql = text.clone();
        d.values.insert("sql".into(), json!(text));
        d.values.insert("__sqlCursorSet".into(), json!(sql.chars().count()));
        d.values.remove("__completions");
        d.values.insert("__compSuppress".into(), json!(true));
        ui.ctx().data_mut(|data| data.insert_temp(sql_draft_id(d.values.get("__sqlDocUid").and_then(Json::as_u64).unwrap_or(0)), sql.clone()));
    }
}

/// The SQL window's own viewport id (a separate OS window, stable while it is open).
pub(crate) fn sql_viewport_id() -> egui::ViewportId {
    egui::ViewportId::from_hash_of("cella.sql_query.window")
}

/// Runs a saved-query refresh from the SQL window and records its outcome in the dialog:
/// a readable success line, or the shared failure report as the inline error. The previous
/// preview is cleared so it cannot be mistaken for the refreshed answer.
fn record_sql_refresh(app: &mut SheetApp, values: &mut Map<String, Json>, lang: crate::i18n::Language, name: Option<&str>, authorize: bool) {
    let mut params = Map::new();
    if let Some(name) = name {
        params.insert("name".into(), json!(name));
    }
    if authorize {
        params.insert("authorize".into(), json!(true));
    }
    let outcome = app.run("data.sqlRefresh", Json::Object(params));
    for key in ["done", "error", "resultColumns", "previewLines", "skippedLines"] {
        values.remove(key);
    }
    match outcome {
        Ok(r) => {
            let feedback = crate::sql_feedback::refresh_feedback(lang, &r, false);
            if let Some(message) = feedback.message {
                if feedback.problem {
                    values.insert("error".into(), json!(message));
                } else {
                    values.insert("done".into(), json!(message));
                }
            } else if let Some(toast) = feedback.toast {
                values.insert("done".into(), json!(toast));
            }
        }
        Err(e) => {
            values.insert("error".into(), json!(e));
        }
    }
}

/// A saved query's target and source summary for the trust check: where it writes, what it reads.
fn query_target_text(q: &Json, lang: crate::i18n::Language) -> String {
    let sheet = q.get("sheet").and_then(Json::as_str).unwrap_or_default();
    let at = q.get("at").and_then(Json::as_str).unwrap_or("A1");
    let rows = q.get("rows").and_then(Json::as_u64).unwrap_or(0);
    let cols = q.get("cols").and_then(Json::as_u64).unwrap_or(0);
    if rows == 0 || cols == 0 { format!("{sheet}!{at} ({})", lang.tr("no saved result yet")) } else { format!("{sheet}!{at} {}×{}", rows, cols) }
}

fn range_text(target: &str, start: cella_engine::core::CellRef, rows: usize, cols: usize) -> String {
    let end_row = start.row.saturating_add(rows as u32);
    let end_col = start.col.saturating_add(cols.saturating_sub(1) as u32);
    let end = cella_engine::core::CellRef::new(end_row, end_col);
    let r = cella_engine::core::RangeRef::new(start, end);
    format!("{target}!{}", r.a1())
}

/// Inserts `text` at the editor's stored selection (or caret), updating the dialog, the draft
/// and the caret position for the next frame.
fn sql_insert_at_cursor(values: &mut Map<String, Json>, ctx: &egui::Context, draft_id: egui::Id, insert: &str) {
    let sql = values.get("sql").and_then(Json::as_str).unwrap_or_default().to_string();
    let chars: Vec<char> = sql.chars().collect();
    let a = values.get("__sqlSelStart").and_then(Json::as_u64).unwrap_or(0) as usize;
    let b = values.get("__sqlSelEnd").and_then(Json::as_u64).unwrap_or(a as u64) as usize;
    let (start, end) = if a != b {
        (a.min(b).min(chars.len()), a.max(b).min(chars.len()))
    } else {
        let c = values.get("__sqlCursor").and_then(Json::as_u64).unwrap_or(0) as usize;
        (c.min(chars.len()), c.min(chars.len()))
    };
    let mut out = String::new();
    out.extend(chars[..start].iter());
    out.push_str(insert);
    out.extend(chars[end..].iter());
    let cursor = start + insert.chars().count();
    values.insert("sql".into(), json!(out));
    ctx.data_mut(|data| data.insert_temp(draft_id, out));
    values.insert("__sqlCursorSet".into(), json!(cursor));
    values.insert("__compSuppress".into(), json!(true));
    values.remove("__completions");
}

/// The write panel: target sheet/cell, optional saved name, the exact range it will occupy, the
/// number of occupied cells it overwrites (or that a new sheet is created), and the write button.
/// Nothing is written until the user clicks Write here.
fn sql_write_panel(app: &mut SheetApp, ui: &mut egui::Ui, d: &mut Dialog, lang: crate::i18n::Language, doc_uid: u64) {
    let danger = crate::theme::Tokens::get(ui.ctx()).danger;
    let mut to = d.values.get("to").and_then(Json::as_str).unwrap_or("Query").to_string();
    let mut at = d.values.get("at").and_then(Json::as_str).unwrap_or("A1").to_string();
    let mut name = d.values.get("name").and_then(Json::as_str).unwrap_or_default().to_string();
    ui.add_space(4.0);
    ui.separator();
    let writable = app.sql_view.as_ref().is_some_and(|v| v.doc_uid == doc_uid && !v.stale);
    if !writable {
        ui.label(egui::RichText::new(lang.tr("The preview is stale or missing; run the query again before writing.")).small().color(danger));
        ui.horizontal_wrapped(|ui| {
            if crate::widgets::text_button(ui, lang.tr("Cancel"), false, true).clicked() {
                d.values.remove("__writePanel");
                d.values.remove("writeError");
            }
        });
        return;
    }
    ui.label(egui::RichText::new(lang.tr("Write to sheet")).strong());
    ui.horizontal_wrapped(|ui| {
        ui.label(lang.tr("Result sheet:"));
        if crate::widgets::text_field(ui, egui::Id::unique("cella.sql_query.to"), "Result sheet:", &mut to, 150.0, false).changed() {
            d.values.insert("to".into(), json!(to.clone()));
        }
        ui.label(lang.tr("at"));
        if crate::widgets::text_field(ui, egui::Id::unique("cella.sql_query.at"), "at", &mut at, 60.0, false).changed() {
            d.values.insert("at".into(), json!(at.clone()));
        }
        ui.label(lang.tr("Save as:"));
        if crate::widgets::text_field(ui, egui::Id::unique("cella.sql_query.name"), "Save as:", &mut name, 150.0, false).changed() {
            d.values.insert("name".into(), json!(name.clone()));
        }
    });
    let target = if to.trim().is_empty() { "Query".to_string() } else { to.trim().to_string() };
    if let (Some(view), Some(anchor)) = (app.sql_view.as_ref(), cella_engine::core::CellRef::parse(at.trim())) {
        let cols = view.columns.len();
        let rows = view.total_rows;
        let ref_text = range_text(&target, anchor, rows + 1, cols);
        let data_word =
            if rows == 1 { lang.tr("1 data row + header").to_string() } else { lang.tr("{n} data rows + header").replace("{n}", &rows.to_string()) };
        ui.label(egui::RichText::new(format!("{ref_text} ({data_word})")).small().monospace());
        if let Some(doc) = app.session.active()
            && let Some(idx) = doc.wb.sheet_index(&target)
            && let Some(sh) = doc.wb.sheet(idx)
        {
            let start = anchor;
            let end =
                cella_engine::core::CellRef::new(anchor.row.saturating_add(rows as u32), anchor.col.saturating_add(cols.saturating_sub(1) as u32));
            let rect = cella_engine::core::RangeRef::new(start, end);
            let mut occupied = 0usize;
            for r in rect.start.row..=rect.end.row.min(cella_engine::core::MAX_ROWS.saturating_sub(1)) {
                for c in rect.start.col..=rect.end.col.min(cella_engine::core::MAX_COLS.saturating_sub(1)) {
                    let cell = sh.cell(cella_engine::core::CellRef::new(r, c));
                    if cell.is_some_and(|x| !x.value.is_empty() || x.formula.is_some()) {
                        occupied += 1;
                    }
                }
            }
            if occupied > 0 {
                let warning =
                    lang.tr("This will overwrite {n} occupied cells in {ref}.").replace("{n}", &occupied.to_string()).replace("{ref}", &ref_text);
                ui.colored_label(danger, warning);
            }
        } else {
            ui.label(egui::RichText::new(lang.tr("A new sheet “{sheet}” will be created.").replace("{sheet}", &target)).small().weak());
        }
    } else {
        ui.colored_label(danger, lang.tr("at is not a cell"));
    }
    let write_error = d.values.get("writeError").and_then(Json::as_str).filter(|e| !e.is_empty()).map(str::to_string);
    if let Some(err) = &write_error {
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(danger, err);
            if crate::widgets::text_button_compact(ui, lang.tr("Copy"), false, true).clicked() {
                ui.ctx().copy_text(err.clone());
            }
        });
    }
    ui.horizontal_wrapped(|ui| {
        if crate::widgets::text_button(ui, lang.tr("Write"), true, true).clicked()
            && let Some(view_id) = app.sql_view.as_ref().map(|v| v.id)
        {
            let mut params = Map::new();
            params.insert("id".into(), json!(view_id));
            params.insert("to".into(), json!(if to.trim().is_empty() { "Query" } else { to.trim() }));
            params.insert("at".into(), json!(at.trim()));
            if !name.trim().is_empty() {
                params.insert("name".into(), json!(name.trim()));
            }
            match app.run("data.sqlWriteResult", Json::Object(params)) {
                Ok(r) => {
                    let sheet = r["sheet"].as_str().unwrap_or_default().to_string();
                    let range = r["range"].as_str().unwrap_or_default().to_string();
                    let rows = r["rows"].as_u64().unwrap_or(0);
                    let msg = lang
                        .tr("Wrote {ref} ({rows} data rows + header).")
                        .replace("{ref}", &format!("{sheet}!{range}"))
                        .replace("{rows}", &rows.to_string());
                    d.values.insert("done".into(), json!(msg));
                    d.values.remove("error");
                    d.values.remove("writeError");
                    d.values.remove("__writePanel");
                    for key in ["resultId", "resultRows", "resultWidth", "resultElapsedMs", "resultColumns", "resultStale", "cancelled"] {
                        d.values.remove(key);
                    }
                    app.sql_view = None;
                    // Go to what was written; selection moves are not undo steps.
                    let _ = app.session.run("sheet.activate", json!({"sheet": sheet}));
                    let _ = app.session.run("selection.set", json!({"range": range}));
                }
                Err(e) => {
                    d.values.insert("writeError".into(), json!(e));
                }
            }
        }
        if crate::widgets::text_button(ui, lang.tr("Cancel"), false, true).clicked() {
            d.values.remove("__writePanel");
            d.values.remove("writeError");
        }
    });
}

/// A layout job for the SQL editor with syntax colours from the active theme and a soft red
/// background on the error line, when the backend gave a reliable line.
fn sql_layout_job(text: &str, t: &crate::theme::Tokens, error_line: Option<usize>, wrap_width: f32, font: &egui::FontId) -> egui::text::LayoutJob {
    use egui::text::{LayoutJob, TextFormat};
    let mut job = LayoutJob::default();
    let mut line_no = 1usize;
    for line in text.split_inclusive('\n') {
        let chars: Vec<char> = line.chars().collect();
        let spans = crate::sql_editor::highlight_spans(line);
        let bg = if Some(line_no) == error_line { Some(egui::Color32::from_rgba_unmultiplied(0xB3, 0x26, 0x1E, 0x30)) } else { None };
        let append = |job: &mut LayoutJob, s: String, color: egui::Color32| {
            if s.is_empty() {
                return;
            }
            let mut fmt = TextFormat { font_id: font.clone(), color, ..Default::default() };
            if let Some(bg) = bg {
                fmt.background = bg;
            }
            job.append(&s, 0.0, fmt);
        };
        let mut pos = 0usize;
        for (s, e, kind) in spans {
            let s = s.min(chars.len());
            let e = e.min(chars.len());
            if s < pos {
                continue;
            }
            if s > pos {
                append(&mut job, chars[pos..s].iter().collect(), t.text);
            }
            if e > s {
                let color = match kind {
                    crate::sql_editor::HighlightKind::Keyword => t.accent,
                    crate::sql_editor::HighlightKind::Literal => t.accent_dark,
                    crate::sql_editor::HighlightKind::Comment => t.text_disabled,
                    crate::sql_editor::HighlightKind::Quoted => t.text,
                    crate::sql_editor::HighlightKind::Number => t.accent_dark,
                };
                append(&mut job, chars[s..e].iter().collect(), color);
            }
            pos = e;
        }
        if pos < chars.len() {
            append(&mut job, chars[pos..].iter().collect(), t.text);
        }
        line_no += 1;
    }
    job.wrap.max_width = wrap_width;
    job
}

/// Paints logical line numbers in the editor's left margin, aligned with its laid-out rows.
fn paint_sql_line_numbers(ui: &egui::Ui, output: &egui::text_edit::TextEditOutput, error_line: Option<usize>, t: &crate::theme::Tokens) {
    let rect = output.response.response.rect;
    let painter = ui.painter().with_clip_rect(rect);
    let mut line_no = 1usize;
    let mut at_line_start = true;
    for row in &output.galley.rows {
        if at_line_start {
            let y = output.galley_pos.y + row.pos.y + row.size.y * 0.5;
            let color = if Some(line_no) == error_line { t.danger } else { t.text_disabled };
            let font = egui::FontId::new(11.0, egui::TextStyle::Monospace.resolve(ui.style()).family);
            painter.text(egui::pos2(rect.left() + 4.0, y), egui::Align2::LEFT_CENTER, line_no.to_string(), font, color);
        }
        at_line_start = row.ends_with_newline;
        if at_line_start {
            line_no += 1;
        }
    }
}

/// Applies the selected completion candidate (index in `__completions`) to `sql`, updates the
/// dialog values and draft, clears the list and asks for the caret to sit after the insertion.
fn sql_accept_completion(sql: &mut String, values: &mut Map<String, Json>, draft_id: egui::Id, ctx: &egui::Context, index: usize) -> bool {
    let Some(items) = values.get("__completions").and_then(Json::as_array).cloned() else { return false };
    let Some(item) = items.get(index) else { return false };
    let insert = item.get("insert").and_then(Json::as_str).unwrap_or_default().to_string();
    let start = values.get("__compStart").and_then(Json::as_u64).unwrap_or(0) as usize;
    let cursor = values.get("__compCursor").and_then(Json::as_u64).unwrap_or(start as u64) as usize;
    let new_sql = crate::sql_editor::apply_completion(sql, start, cursor, &insert);
    let new_cursor = start + insert.chars().count();
    *sql = new_sql.clone();
    values.insert("sql".into(), json!(sql.clone()));
    values.insert("__sqlCursorSet".into(), json!(new_cursor));
    values.insert("__compSuppress".into(), json!(true));
    values.remove("__completions");
    values.remove("__compSel");
    values.remove("__compStart");
    values.remove("__compCursor");
    ctx.data_mut(|data| data.insert_temp(draft_id, sql.clone()));
    true
}

/// Saves the current SQL as a query definition (no execution, no cells written, no file saved)
/// and reports the result in the dialog. Returns whether it succeeded.
fn sql_save_definition(app: &mut SheetApp, values: &mut Map<String, Json>, lang: crate::i18n::Language, sql: &str) -> bool {
    let name = values.get("name").and_then(Json::as_str).unwrap_or_default().trim().to_string();
    if name.is_empty() {
        values.insert("saveError".into(), json!(lang.tr("Enter a name for the query.")));
        return false;
    }
    let header = values.get("header").and_then(Json::as_bool).unwrap_or(true);
    let mut params = Map::new();
    params.insert("name".into(), json!(name));
    params.insert("sql".into(), json!(sql));
    params.insert("header".into(), json!(header));
    if let Some(map) = values.get("__subranges").and_then(Json::as_object).filter(|m| !m.is_empty()) {
        params.insert("tables".into(), json!(map));
    }
    match app.run("data.sqlSave", Json::Object(params)) {
        Ok(_) => {
            values.remove("saveError");
            values.remove("__savePrompt");
            values.remove("error");
            let msg = lang.tr("Saved the query “{name}”. Save the workbook to keep it.").replace("{name}", &name);
            values.insert("done".into(), json!(msg));
            true
        }
        Err(e) => {
            values.insert("saveError".into(), json!(e));
            false
        }
    }
}

/// The inline "Save query" prompt: name the definition or cancel. Nothing is run or written.
fn sql_save_panel(app: &mut SheetApp, ui: &mut egui::Ui, d: &mut Dialog, lang: crate::i18n::Language, sql: &str) {
    let mut name = d.values.get("name").and_then(Json::as_str).unwrap_or_default().to_string();
    ui.add_space(4.0);
    ui.separator();
    ui.label(egui::RichText::new(lang.tr("Save query definition")).strong());
    ui.label(
        egui::RichText::new(lang.tr("The query is saved with the workbook and can be refreshed later. Saving it does not run it or write any cell."))
            .small()
            .weak(),
    );
    ui.horizontal_wrapped(|ui| {
        ui.label(lang.tr("Save as:"));
        if crate::widgets::text_field(ui, egui::Id::unique("cella.sql_query.save_name"), "Save as:", &mut name, 180.0, false).changed() {
            d.values.insert("name".into(), json!(name.clone()));
            d.values.remove("saveError");
        }
        if crate::widgets::text_button(ui, lang.tr("Save"), true, true).clicked() {
            sql_save_definition(app, &mut d.values, lang, sql);
        }
        if crate::widgets::text_button(ui, lang.tr("Cancel"), false, true).clicked() {
            d.values.remove("__savePrompt");
            d.values.remove("saveError");
        }
    });
    if let Some(err) = d.values.get("saveError").and_then(Json::as_str).filter(|e| !e.is_empty()).map(str::to_string) {
        ui.colored_label(crate::theme::Tokens::get(ui.ctx()).danger, err);
    }
}

/// The editor, tables, target and result, drawn identically in the native viewport and
/// in the embedded fallback window. `open` goes false on Close, Escape or the OS close.
fn sql_content(app: &mut SheetApp, ui: &mut egui::Ui, d: &mut Dialog, open: &mut bool) {
    let lang = crate::i18n::current(ui.ctx());
    let danger = crate::theme::Tokens::get(ui.ctx()).danger;
    // Bound to the workbook this window opened on: switching documents cancels its work, saves
    // the draft under that workbook and closes, before anything is drawn or run.
    let current_uid = app.session.active().map(|doc| doc.uid);
    let bound_uid = bind_sql_doc(&mut d.values, current_uid);
    if sql_doc_switched(bound_uid, current_uid) {
        if let (Some(bound), Some(text)) = (bound_uid, d.values.get("sql").and_then(Json::as_str).filter(|t| !t.trim().is_empty())) {
            let text = text.to_string();
            ui.ctx().data_mut(|data| data.insert_temp(sql_draft_id(bound), text));
        }
        app.cancel_sql_tasks();
        *open = false;
        return;
    }
    let doc_uid = bound_uid.unwrap_or_else(|| current_uid.unwrap_or(0));
    // A pane's Review button (or a control call) opens this window naming the query to review:
    // show its trust panel once the saved list is drawn.
    if let Some(name) = d.values.get("reviewQuery").and_then(Json::as_str).map(str::to_string) {
        d.values.insert("__authorizeReview".into(), json!(name));
        d.values.remove("reviewQuery");
    }
    // Poll the background preview task before drawing: a finished answer registers in the document
    // and becomes the visible result; a cancelled or failed one reports here.
    app.poll_sql_task(&mut d.values, lang);
    crate::sql_result::refresh_staleness(app, &d.values);
    // Refresh list for tables is cached by document revision, as before.
    let tables = sql_tables_cached(app, d);
    // Seed the draft once, from the reopened draft or a starter query over the first table, and
    // write it back at once: Run must send the SQL on screen even untouched.
    let mut sql = d.values.get("sql").and_then(Json::as_str).unwrap_or_default().to_string();
    if sql.is_empty() {
        sql = ui
            .ctx()
            .data(|data| data.get_temp::<String>(sql_draft_id(doc_uid)))
            .filter(|draft| !draft.trim().is_empty())
            .unwrap_or_else(|| sql_starter_query(app, &tables));
        d.values.insert("sql".into(), json!(sql.clone()));
    }
    // Restore this workbook's tabs (texts, carets, active tab) or start with one tab holding the
    // seeded draft. Tabs and drafts stay in session temp data; they are never written to the file.
    if d.values.get("__sqlTabs").and_then(Json::as_array).is_none() {
        let restored = ui.ctx().data(|data| data.get_temp::<Json>(sql_tabs_id(doc_uid)));
        let (tabs, active) = match restored {
            Some(v) if v.get("tabs").and_then(Json::as_array).is_some_and(|a| !a.is_empty()) => {
                let tabs = v["tabs"].clone();
                let active = v["active"].as_u64().or_else(|| tabs.as_array().and_then(|a| a.first()).and_then(|t| t["id"].as_u64())).unwrap_or(1);
                (tabs, active)
            }
            _ => (json!([{"id": 1, "sql": sql, "cursor": sql.chars().count()}]), 1),
        };
        if let Some(tab) = tabs.as_array().and_then(|a| a.iter().find(|t| t["id"].as_u64() == Some(active))).cloned() {
            if let Some(s) = tab["sql"].as_str()
                && s != sql
            {
                sql = s.to_string();
                d.values.insert("sql".into(), json!(sql));
            }
            if let Some(c) = tab["cursor"].as_u64() {
                d.values.insert("__sqlCursorSet".into(), json!(c));
            }
        }
        let max_id = tabs.as_array().and_then(|a| a.iter().filter_map(|t| t["id"].as_u64()).max()).unwrap_or(1);
        d.values.insert("__sqlTabs".into(), tabs);
        d.values.insert("__sqlActiveTab".into(), json!(active));
        d.values.insert("__sqlNextTab".into(), json!(max_id.saturating_add(1)));
    }
    let sheet_names: Vec<String> = app.session.active().map(|doc| doc.wb.sheets.iter().map(|s| s.name.clone()).collect()).unwrap_or_default();
    if d.values.get("__sqlTargetSeeded") != Some(&json!(true)) {
        let current_to = d.values.get("to").and_then(Json::as_str).unwrap_or("Query").to_string();
        if current_to.trim() == "Query" {
            let fresh = sql_fresh_target(&sheet_names);
            if fresh != "Query" {
                d.values.insert("to".into(), json!(fresh));
            }
        }
        d.values.insert("__sqlTargetSeeded".into(), json!(true));
    }
    let task_running = app.sql_task.is_some();
    let editor_was_focused = d.values.get("__sqlEditorFocused") == Some(&json!(true));
    let ime_busy = super::show::dialog_ime_owns_enter(ui);
    let mut run_requested = false;
    let mut save_requested = false;
    let mut format_requested = false;
    let mut completion_requested = false;
    let mut accepted_completion = false;
    let comps_now: Vec<Json> = d.values.get("__completions").and_then(Json::as_array).cloned().unwrap_or_default();
    if editor_was_focused {
        if !ime_busy && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Enter) || i.consume_key(egui::Modifiers::CTRL, Key::Enter)) {
            run_requested = true;
        }
        if !ime_busy && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::S)) {
            save_requested = true;
        }
        if !ime_busy && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, Key::F)) {
            format_requested = true;
        }
        if !ime_busy && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Space)) {
            completion_requested = true;
        }
        if !comps_now.is_empty() {
            let sel = d.values.get("__compSel").and_then(Json::as_u64).unwrap_or(0) as usize;
            if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::ArrowDown)) {
                d.values.insert("__compSel".into(), json!((sel + 1) % comps_now.len()));
            }
            if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::ArrowUp)) {
                d.values.insert("__compSel".into(), json!(if sel == 0 { comps_now.len() - 1 } else { sel - 1 }));
            }
            if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
                d.values.remove("__completions");
                d.values.remove("__compSel");
            } else if !ime_busy
                && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter) || i.consume_key(egui::Modifiers::NONE, Key::Tab))
            {
                accepted_completion = sql_accept_completion(&mut sql, &mut d.values, sql_draft_id(doc_uid), ui.ctx(), sel);
            }
        }
    }
    let stored_sel = match (d.values.get("__sqlSelStart").and_then(Json::as_u64), d.values.get("__sqlSelEnd").and_then(Json::as_u64)) {
        (Some(a), Some(b)) if a != b => Some((a as usize, b as usize)),
        _ => None,
    };
    let stored_cursor = d.values.get("__sqlCursor").and_then(Json::as_u64).unwrap_or(sql.chars().count() as u64) as usize;
    let can_write = app.sql_view.as_ref().is_some_and(|v| v.doc_uid == doc_uid && !v.stale);
    // The action row sits fixed at the top: status and results come and go below it.
    ui.horizontal_wrapped(|ui| {
        let run = crate::widgets::text_button(ui, lang.tr("Run"), true, !sql.trim().is_empty() && !task_running);
        if run.clicked() {
            run_requested = true;
        }
        ui.label(egui::RichText::new(lang.tr("Ctrl+Enter")).small().weak());
        if task_running {
            if crate::widgets::text_button(ui, lang.tr("Cancel"), false, true).clicked()
                && let Some(task) = &app.sql_task
            {
                task.handle.cancel();
            }
            let (stage, elapsed, cancelling) = match &app.sql_task {
                Some(task) => (
                    task.last_status.as_ref().map(|s| s.stage.clone()).unwrap_or(cella_engine::cmd::sql::PreviewStage::Preparing),
                    task.last_status.as_ref().map(|s| s.elapsed_ms).unwrap_or(0.0),
                    task.handle.is_cancelled(),
                ),
                None => (cella_engine::cmd::sql::PreviewStage::Preparing, 0.0, false),
            };
            let text = if cancelling {
                lang.tr("Cancelling…").to_string()
            } else {
                format!("{} {:.0} ms", crate::sql_result::stage_text(lang, &stage), elapsed)
            };
            ui.label(egui::RichText::new(text).small().monospace().color(crate::theme::Tokens::get(ui.ctx()).text_dim));
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
        }
        if crate::widgets::text_button(ui, lang.tr("Write to sheet…"), false, can_write).clicked() {
            d.values.insert("__writePanel".into(), json!(true));
        }
        if crate::widgets::text_button(ui, lang.tr("Format"), false, true).clicked() {
            format_requested = true;
        }
        if crate::widgets::text_button(ui, lang.tr("Save query…"), false, true).clicked() {
            save_requested = true;
        }
        if crate::widgets::text_button(ui, lang.tr("Refresh saved"), false, true).clicked() {
            record_sql_refresh(app, &mut d.values, lang, None, false);
        }
        if crate::widgets::text_button(ui, lang.tr("History"), false, true).clicked() {
            if d.values.get("__historyPanel") == Some(&json!(true)) {
                d.values.remove("__historyPanel");
            } else {
                d.values.insert("__historyPanel".into(), json!(true));
            }
        }
        if crate::widgets::text_button(ui, lang.tr("Close"), false, true).clicked() {
            *open = false;
        }
    });
    // Tabs: each holds its own text and caret; the active tab is what Run and Save use.
    let tabs_list: Vec<Json> = d.values.get("__sqlTabs").and_then(Json::as_array).cloned().unwrap_or_default();
    let active_tab_id = d.values.get("__sqlActiveTab").and_then(Json::as_u64).unwrap_or(1);
    let mut switch_to: Option<u64> = None;
    let mut new_tab = false;
    let mut dup_tab = false;
    let mut close_tab = false;
    ui.horizontal_wrapped(|ui| {
        ui.label(egui::RichText::new(format!("{}:", lang.tr("Tabs"))).small().weak());
        for tab in &tabs_list {
            let id = tab["id"].as_u64().unwrap_or(1);
            let label = format!("{} {id}", lang.tr("Query"));
            if crate::widgets::text_button_compact(ui, &label, id == active_tab_id, true).clicked() && id != active_tab_id {
                switch_to = Some(id);
            }
        }
        if tabs_list.len() < 16 && crate::widgets::text_button_compact(ui, &format!("+ {}", lang.tr("New tab")), false, true).clicked() {
            new_tab = true;
        }
        if tabs_list.len() < 16 && crate::widgets::text_button_compact(ui, lang.tr("Duplicate tab"), false, true).clicked() {
            dup_tab = true;
        }
        if tabs_list.len() > 1 && crate::widgets::text_button_compact(ui, lang.tr("Close tab"), false, true).clicked() {
            close_tab = true;
        }
    });
    if let Some(id) = switch_to {
        sql_switch_tab(&mut d.values, &mut sql, id);
    }
    if new_tab {
        let starter = sql_starter_query(app, &tables);
        let n = starter.chars().count();
        sql_add_tab(&mut d.values, &mut sql, &starter, n);
    }
    if dup_tab {
        let cur = d.values.get("__sqlCursor").and_then(Json::as_u64).unwrap_or(sql.chars().count() as u64) as usize;
        let text = sql.clone();
        sql_add_tab(&mut d.values, &mut sql, &text, cur);
    }
    if close_tab {
        sql_close_tab(app, &tables, &mut d.values, &mut sql, lang);
    }
    // Format the selected text or the statement at the caret; formatting twice is the same text
    // and one editor undo restores the original.
    if format_requested {
        match crate::sql_editor::choose_statement(&sql, stored_sel, stored_cursor) {
            Ok(span) => {
                let target = crate::sql_editor::text_of(&sql, span);
                match crate::sql_editor::format_sql(&target) {
                    Some(formatted) if formatted != target.trim() => {
                        let chars: Vec<char> = sql.chars().collect();
                        let mut out = String::new();
                        out.extend(chars[..span.start].iter());
                        out.push_str(&formatted);
                        out.extend(chars[span.end.min(chars.len())..].iter());
                        sql = out;
                        d.values.insert("sql".into(), json!(sql.clone()));
                        ui.ctx().data_mut(|data| data.insert_temp(sql_draft_id(doc_uid), sql.clone()));
                        d.values.insert("__sqlCursorSet".into(), json!(span.start));
                        d.values.insert("__compSuppress".into(), json!(true));
                        d.values.remove("error");
                        d.values.remove("__completions");
                    }
                    Some(_) => {}
                    None => {
                        d.values.insert("error".into(), json!(lang.tr("This SQL cannot be formatted safely.")));
                    }
                }
            }
            Err(e) => {
                d.values.insert("error".into(), json!(e.message(lang)));
            }
        }
    }
    if save_requested {
        let name = d.values.get("name").and_then(Json::as_str).unwrap_or_default().trim().to_string();
        if name.is_empty() {
            d.values.insert("__savePrompt".into(), json!(true));
        } else {
            sql_save_definition(app, &mut d.values, lang, &sql);
        }
    }
    if run_requested && !sql.trim().is_empty() && !task_running {
        match crate::sql_editor::choose_statement(&sql, stored_sel, stored_cursor) {
            Ok(choice) => {
                let executed = crate::sql_editor::text_of(&sql, choice);
                let start_line = crate::sql_editor::line_of(&sql, choice.start).saturating_sub(1);
                let editor_text = sql.clone();
                if let Err(e) = crate::sql_result::start_task(app, &mut d.values, &executed, &editor_text, start_line) {
                    d.values.insert("error".into(), json!(e));
                }
            }
            Err(e) => {
                app.sql_view = None;
                for key in ["resultId", "resultRows", "resultWidth", "resultElapsedMs", "resultColumns", "resultStale", "done", "cancelled"] {
                    d.values.remove(key);
                }
                d.values.insert("error".into(), json!(e.message(lang)));
            }
        }
    }
    if d.values.get("__writePanel") == Some(&json!(true)) {
        sql_write_panel(app, ui, d, lang, doc_uid);
    }
    if d.values.get("__savePrompt") == Some(&json!(true)) {
        sql_save_panel(app, ui, d, lang, &sql);
    }
    // Everything below the action row and write panel scrolls: at the default window size the
    // editor, table list, saved queries and result table do not have to fit all at once.
    egui::ScrollArea::vertical().id_salt("sql_body").auto_shrink([false, false]).show(ui, |ui| {
        if d.values.get("__historyPanel") == Some(&json!(true)) {
            sql_history_panel(app, ui, d, lang, &mut sql);
            ui.separator();
        }
        ui.add_space(6.0);
        let header_on = d.values.get("header").and_then(Json::as_bool).unwrap_or(true);
        ui.horizontal_wrapped(|ui| {
            ui.label(lang.tr("Query (each sheet's used range is a table named after the sheet):"));
            let label = if header_on { lang.tr("First row is header") } else { lang.tr("No header row") };
            if crate::widgets::text_button_compact(ui, label, header_on, true).clicked() {
                d.values.insert("header".into(), json!(!header_on));
                d.values.insert("__compSuppress".into(), json!(true));
                d.values.remove("__completions");
            }
            ui.label(egui::RichText::new(lang.tr("Ctrl+S · Ctrl+Shift+F · Ctrl+Space")).small().weak());
        });
        let tokens = crate::theme::Tokens::get(ui.ctx());
        let error_line = d.values.get("__errorLine").and_then(Json::as_u64).map(|n| n as usize);
        let editor_font = egui::FontId::new(12.0, egui::TextStyle::Monospace.resolve(ui.style()).family);
        let mut layouter = move |ui: &egui::Ui, buf: &dyn egui::TextBuffer, wrap_width: f32| {
            let job = sql_layout_job(buf.as_str(), &tokens, error_line, wrap_width, &editor_font);
            ui.fonts_mut(|f| f.layout_job(job))
        };
        let output = egui::TextEdit::multiline(&mut sql)
            .desired_rows(8)
            .desired_width(f32::INFINITY)
            .code_editor()
            .font(egui::TextStyle::Monospace)
            .margin(egui::Margin { left: 34, right: 8, top: 6, bottom: 6 })
            .layouter(&mut layouter)
            .show(ui);
        let editor = output.response.response.clone();
        let theme = crate::theme::Tokens::get(ui.ctx());
        paint_sql_line_numbers(ui, &output, error_line, &theme);
        let cursor_range = output.cursor_range;
        let (cursor_idx, sel_now) = match cursor_range {
            Some(range) => {
                let p = range.primary.index.0;
                let s = range.secondary.index.0;
                (p, if p != s { Some((p.min(s), p.max(s))) } else { None })
            }
            None => (stored_cursor, stored_sel),
        };
        d.values.insert("__sqlCursor".into(), json!(cursor_idx));
        if let Some((a, b)) = sel_now {
            d.values.insert("__sqlSelStart".into(), json!(a));
            d.values.insert("__sqlSelEnd".into(), json!(b));
        } else {
            d.values.insert("__sqlSelStart".into(), json!(cursor_idx));
            d.values.insert("__sqlSelEnd".into(), json!(cursor_idx));
        }
        let active_tab_id = d.values.get("__sqlActiveTab").and_then(Json::as_u64).unwrap_or(1);
        if let Some(tabs) = d.values.get_mut("__sqlTabs").and_then(Json::as_array_mut)
            && let Some(tab) = tabs.iter_mut().find(|t| t["id"].as_u64() == Some(active_tab_id))
        {
            tab["sql"] = json!(sql.as_str());
            tab["cursor"] = json!(cursor_idx);
        }
        if editor.changed() && !accepted_completion {
            d.values.insert("sql".into(), json!(sql.clone()));
            ui.ctx().data_mut(|data| data.insert_temp(sql_draft_id(doc_uid), sql.clone()));
            if let Some(view) = app.sql_view.as_mut() {
                view.table_focused = false;
            }
        }
        if editor.has_focus()
            && let Some(view) = app.sql_view.as_mut()
        {
            view.table_focused = false;
        }
        d.values.insert("__sqlEditorFocused".into(), json!(editor.has_focus()));
        if editor.has_focus() {
            d.values.insert("__sqlFocusedOnce".into(), json!(true));
        }
        let focus_rounds = d.values.get("__sqlFocusRounds").and_then(Json::as_u64).unwrap_or(0);
        if d.values.get("__sqlFocusedOnce") != Some(&json!(true)) && focus_rounds < 10 {
            ui.ctx().memory_mut(|memory| memory.request_focus(editor.id));
            ui.ctx().send_viewport_cmd_to(sql_viewport_id(), egui::ViewportCommand::Focus);
            d.values.insert("__sqlFocusRounds".into(), json!(focus_rounds + 1));
        }
        // A programmatic caret move (after a completion, formatting or "Go to error").
        if let Some(pos) = d.values.remove("__sqlCursorSet").and_then(|v| v.as_u64()) {
            let mut state = output.state.clone();
            state.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(pos as usize))));
            state.store(ui.ctx(), editor.id);
            ui.ctx().memory_mut(|memory| memory.request_focus(editor.id));
            ui.ctx().send_viewport_cmd_to(sql_viewport_id(), egui::ViewportCommand::Focus);
        }
        // Completions: after typing or Ctrl+Space, from the real tables of this workbook.
        let suppress = d.values.remove("__compSuppress").and_then(|v| v.as_bool()).unwrap_or(false);
        let want_completions = editor.has_focus() && !accepted_completion && ((editor.changed() && !suppress) || completion_requested);
        if want_completions && sel_now.is_none() {
            let briefs = crate::sql_editor::tables_from_json(&tables_to_json(&tables));
            let (start, list) = crate::sql_editor::completions(&sql, cursor_idx, &briefs);
            if list.is_empty() {
                d.values.remove("__completions");
            } else {
                let items: Vec<Json> = list.iter().map(|c| json!({"label": c.label, "insert": c.insert, "detail": c.detail})).collect();
                d.values.insert("__completions".into(), Json::Array(items));
                d.values.insert("__compStart".into(), json!(start));
                d.values.insert("__compCursor".into(), json!(cursor_idx));
                d.values.insert("__compSel".into(), json!(0));
            }
        }
        if !editor.has_focus() {
            d.values.remove("__completions");
        }
        // Completion list: clickable candidates with their source/type; keyboard selection is handled
        // above (Up/Down, Enter/Tab to accept, Esc to dismiss).
        let comps: Vec<Json> = d.values.get("__completions").and_then(Json::as_array).cloned().unwrap_or_default();
        if !comps.is_empty() && editor.has_focus() {
            let sel = d.values.get("__compSel").and_then(Json::as_u64).unwrap_or(0) as usize;
            let mut clicked: Option<usize> = None;
            egui::Frame::new().fill(theme.menu_bg).stroke(egui::Stroke::new(1.0, theme.input_border)).inner_margin(4).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(egui::RichText::new(lang.tr("{} (↑↓ Enter/Tab, Esc)").replace("{}", lang.tr("Completions"))).small().weak());
                for (i, c) in comps.iter().enumerate().take(8) {
                    let label = format!(
                        "{}  {}",
                        c.get("label").and_then(Json::as_str).unwrap_or_default(),
                        c.get("detail").and_then(Json::as_str).unwrap_or_default()
                    );
                    if crate::widgets::text_button_compact(ui, &label, i == sel, true).clicked() {
                        clicked = Some(i);
                    }
                }
            });
            if let Some(i) = clicked {
                let _ = sql_accept_completion(&mut sql, &mut d.values, sql_draft_id(doc_uid), ui.ctx(), i);
            }
        }
        ui.add_space(6.0);
        let active_sheet = app.session.active().and_then(|doc| doc.wb.active().map(|sh| sh.name.clone()));
        let selection_multi = app.session.active().is_some_and(|doc| !doc.selection.current().is_single());
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new(lang.tr("Tables:")).small().weak());
            let mut search_edit = d.values.get("__tableSearch").and_then(Json::as_str).unwrap_or_default().to_string();
            if crate::widgets::text_field(ui, egui::Id::unique("cella.sql_table_search"), "Search tables and columns", &mut search_edit, 140.0, false)
                .changed()
            {
                d.values.insert("__tableSearch".into(), json!(search_edit.clone()));
            }
            if crate::widgets::text_button_compact(ui, lang.tr("Use current selection"), false, selection_multi).clicked()
                && let Some(doc) = app.session.active()
                && let Some(sh) = doc.wb.sheet(doc.wb.active_sheet)
            {
                let range = doc.selection.current();
                if range.count() > SQL_TABLE_LIMIT {
                    d.values.insert(
                        "error".into(),
                        json!(format!("the selection is {} cells, over the {SQL_TABLE_LIMIT} limit for one table", range.count())),
                    );
                } else {
                    if !d.values.get("__subranges").is_some_and(Json::is_object) {
                        d.values.insert("__subranges".into(), json!({}));
                    }
                    let reference = format!("{}!{}", cella_engine::core::quote_sheet(&sh.name), range.a1());
                    if let Some(map) = d.values.get_mut("__subranges").and_then(Json::as_object_mut) {
                        map.insert(sh.name.clone(), json!(reference));
                    }
                    d.values.insert("__expandedTable".into(), json!(sh.name.clone()));
                    d.values.remove("error");
                }
            }
            ui.label(egui::RichText::new(lang.tr("Names with spaces need double quotes, e.g. \"My Data\".")).small().weak());
        });
        let search = d.values.get("__tableSearch").and_then(Json::as_str).unwrap_or_default().to_string();
        let search_l = search.to_lowercase();
        let expanded = d.values.get("__expandedTable").and_then(Json::as_str).unwrap_or_default().to_string();
        if tables.is_empty() {
            ui.label(egui::RichText::new(lang.tr("No tables yet: type or paste data into a sheet first.")).small().weak());
        }
        egui::ScrollArea::vertical().id_salt("sql_tables").max_height(130.0).auto_shrink([false, true]).show(ui, |ui| {
            for table in &tables {
                let name_match = search_l.is_empty() || table.name.to_lowercase().contains(&search_l);
                let matching_cols: Vec<usize> = table
                    .columns
                    .iter()
                    .enumerate()
                    .filter(|(_, c)| search_l.is_empty() || c.to_lowercase().contains(&search_l))
                    .map(|(i, _)| i)
                    .collect();
                if !name_match && matching_cols.is_empty() {
                    continue;
                }
                let is_active = active_sheet.as_deref() == Some(table.name.as_str());
                let chip = if is_active {
                    format!("● {}", table_chip(table, lang.tr("empty"), lang.tr("too large")))
                } else {
                    table_chip(table, lang.tr("empty"), lang.tr("too large"))
                };
                let open = expanded == table.name;
                let ready = table.state == SQL_TABLE_READY;
                let resp = crate::widgets::text_button_compact(ui, &chip, open, true);
                if ready && resp.double_clicked() {
                    sql_insert_at_cursor(&mut d.values, ui.ctx(), sql_draft_id(doc_uid), &crate::sql_editor::quoted_identifier(&table.name));
                } else if resp.clicked() {
                    if open {
                        d.values.remove("__expandedTable");
                    } else {
                        d.values.insert("__expandedTable".into(), json!(table.name.clone()));
                    }
                }
                let mut info = String::new();
                if let Some(range) = table.range.as_deref().filter(|r| !r.is_empty()) {
                    info.push_str(range);
                }
                if let Some(rows) = table.row_count {
                    if !info.is_empty() {
                        info.push_str(" · ");
                    }
                    info.push_str(&format!("{rows} {}", lang.tr("rows")));
                }
                if let Some(cells) = table.cells {
                    if !info.is_empty() {
                        info.push_str(" · ");
                    }
                    info.push_str(&lang.tr("{cells} cells").replace("{cells}", &cells.to_string()));
                }
                if !info.is_empty() {
                    ui.label(egui::RichText::new(info).small().weak());
                }
                if let Some(detail) = table_detail(table) {
                    ui.label(egui::RichText::new(detail).small().weak());
                }
                let reference_now = d
                    .values
                    .get("__subranges")
                    .and_then(Json::as_object)
                    .and_then(|m| m.get(table.name.as_str()))
                    .and_then(Json::as_str)
                    .map(str::to_string);
                if let Some(reference) = &reference_now {
                    ui.label(egui::RichText::new(lang.tr("tables: {reference}").replace("{reference}", reference)).small().weak());
                }
                let show_columns = open || !search_l.is_empty();
                if ready && show_columns {
                    let cols: Vec<usize> = if name_match { (0..table.columns.len()).collect() } else { matching_cols.clone() };
                    ui.horizontal_wrapped(|ui| {
                        let shown = cols.len().min(120);
                        for i in cols.iter().take(shown) {
                            let col = &table.columns[*i];
                            let ty = table.types.get(*i).map(|s| s.as_str()).unwrap_or("");
                            let label = if ty.is_empty() || ty == "empty" { col.clone() } else { format!("{col} · {ty}") };
                            if crate::widgets::text_button_compact(ui, &label, false, true).clicked() {
                                sql_insert_at_cursor(&mut d.values, ui.ctx(), sql_draft_id(doc_uid), &crate::sql_editor::quoted_identifier(col));
                            }
                        }
                        if cols.len() > shown {
                            ui.label(egui::RichText::new(format!("+{}", cols.len() - shown)).small().weak());
                        }
                    });
                }
                if ready && (open || table.state == "tooLarge") {
                    let input_key = format!("__subInput_{}", table.name);
                    let mut range_text_input = d.values.get(&input_key).and_then(Json::as_str).unwrap_or_default().to_string();
                    ui.horizontal_wrapped(|ui| {
                        ui.label(lang.tr("Range:"));
                        let field = crate::widgets::text_field(
                            ui,
                            egui::Id::unique("cella.sql_query.subrange").with(table.name.as_str()),
                            "Range:",
                            &mut range_text_input,
                            110.0,
                            false,
                        );
                        if field.changed() {
                            d.values.insert(input_key.clone(), json!(range_text_input.clone()));
                        }
                        if crate::widgets::text_button_compact(ui, lang.tr("Use this range"), false, true).clicked() {
                            apply_sql_subrange(&mut d.values, table, &range_text_input);
                        }
                        if reference_now.is_some() && crate::widgets::text_button_compact(ui, lang.tr("Use whole table"), false, true).clicked() {
                            if let Some(map) = d.values.get_mut("__subranges").and_then(Json::as_object_mut) {
                                map.remove(&table.name);
                            }
                            d.values.remove(&input_key);
                        }
                    });
                }
                if !ready && table.state == "tooLarge" {
                    let input_key = format!("__subInput_{}", table.name);
                    let mut range_text_input = d.values.get(&input_key).and_then(Json::as_str).unwrap_or_default().to_string();
                    ui.horizontal_wrapped(|ui| {
                        ui.label(lang.tr("Range:"));
                        let field = crate::widgets::text_field(
                            ui,
                            egui::Id::unique("cella.sql_query.subrange").with(table.name.as_str()),
                            "Range:",
                            &mut range_text_input,
                            110.0,
                            false,
                        );
                        if field.changed() {
                            d.values.insert(input_key.clone(), json!(range_text_input.clone()));
                        }
                        if crate::widgets::text_button_compact(ui, lang.tr("Use this range"), false, true).clicked() {
                            apply_sql_subrange(&mut d.values, table, &range_text_input);
                        }
                        if reference_now.is_some() && crate::widgets::text_button_compact(ui, lang.tr("Use whole table"), false, true).clicked() {
                            if let Some(map) = d.values.get_mut("__subranges").and_then(Json::as_object_mut) {
                                map.remove(&table.name);
                            }
                            d.values.remove(&input_key);
                        }
                    });
                }
            }
        });
        // Saved queries: list, favorites, management, refresh and opt-in automatic refresh. The
        // same `data.sqlList` answer drives the Queries & Connections pane.
        let saved_json = app.session.run("data.sqlList", json!({})).unwrap_or(Json::Null);
        let saved_queries: Vec<Json> = saved_json.get("queries").and_then(Json::as_array).cloned().unwrap_or_default();
        if !saved_queries.is_empty() {
            ui.add_space(4.0);
            let mut saved_search_edit = d.values.get("__savedSearch").and_then(Json::as_str).unwrap_or_default().to_string();
            ui.horizontal_wrapped(|ui| {
                ui.label(egui::RichText::new(lang.tr("Saved queries:")).small().weak());
                if crate::widgets::text_field(
                    ui,
                    egui::Id::unique("cella.sql_saved_search"),
                    "Search saved queries",
                    &mut saved_search_edit,
                    130.0,
                    false,
                )
                .changed()
                {
                    d.values.insert("__savedSearch".into(), json!(saved_search_edit.clone()));
                }
                ui.label(egui::RichText::new(lang.tr("Click Refresh to replace the result; Review checks a file query first.")).small().weak());
            });
            let saved_search_l = saved_search_edit.to_lowercase();
            egui::ScrollArea::vertical().id_salt("sql_saved").max_height(130.0).auto_shrink([false, true]).show(ui, |ui| {
                for q in &saved_queries {
                    let qname = q.get("name").and_then(Json::as_str).unwrap_or_default().to_string();
                    if !saved_search_l.is_empty()
                        && !qname.to_lowercase().contains(&saved_search_l)
                        && !q.get("sql").and_then(Json::as_str).unwrap_or_default().to_lowercase().contains(&saved_search_l)
                    {
                        continue;
                    }
                    let authorized = q.get("authorized").and_then(Json::as_bool).unwrap_or(false);
                    let starred = q.get("starred").and_then(Json::as_bool).unwrap_or(false);
                    let bound = q.get("bound").and_then(Json::as_bool).unwrap_or(true);
                    ui.horizontal_wrapped(|ui| {
                        let star_label = if starred { "★" } else { "☆" };
                        if crate::widgets::text_button_compact(ui, star_label, starred, true).clicked() {
                            match app.session.run("data.sqlStar", json!({"name": qname})) {
                                Ok(_) => {}
                                Err(e) => {
                                    d.values.insert("error".into(), json!(e));
                                }
                            }
                        }
                        ui.label(egui::RichText::new(format!("{qname} → {}", query_target_text(q, lang))).small().monospace());
                        if !bound {
                            ui.label(egui::RichText::new(lang.tr("definition only")).small().weak());
                        }
                        if authorized {
                            if crate::widgets::text_button_compact(ui, lang.tr("Refresh"), false, true).clicked() {
                                record_sql_refresh(app, &mut d.values, lang, Some(&qname), false);
                            }
                        } else {
                            ui.label(egui::RichText::new(lang.tr("needs authorization")).small().weak());
                            if crate::widgets::text_button_compact(ui, lang.tr("Review…"), false, true).clicked() {
                                d.values.insert("__authorizeReview".into(), json!(qname));
                            }
                        }
                        if crate::widgets::text_button_compact(ui, lang.tr("Duplicate"), false, true).clicked() {
                            match app.session.run("data.sqlDuplicate", json!({"name": qname})) {
                                Ok(v) => {
                                    let created = v["name"].as_str().unwrap_or_default().to_string();
                                    d.values.insert(
                                        "done".into(),
                                        json!(lang.tr("Copied the query as “{name}” (definition only).").replace("{name}", &created)),
                                    );
                                }
                                Err(e) => {
                                    d.values.insert("error".into(), json!(e));
                                }
                            }
                        }
                        if crate::widgets::text_button_compact(ui, lang.tr("Rename"), false, true).clicked() {
                            d.values.insert("__renameTarget".into(), json!(qname));
                            d.values.insert("__renameInput".into(), json!(qname));
                        }
                        if crate::widgets::text_button_compact(ui, lang.tr("Delete"), false, true).clicked() {
                            match app.session.run("data.sqlDelete", json!({"name": qname})) {
                                Ok(_) => {
                                    let msg = lang.tr("Deleted the query definition “{name}”; its result cells were kept.").replace("{name}", &qname);
                                    d.values.insert("done".into(), json!(msg));
                                    if d.values.get("__renameTarget").and_then(Json::as_str) == Some(qname.as_str()) {
                                        d.values.remove("__renameTarget");
                                        d.values.remove("__renameInput");
                                    }
                                    if d.values.get("__authorizeReview").and_then(Json::as_str) == Some(qname.as_str()) {
                                        d.values.remove("__authorizeReview");
                                    }
                                }
                                Err(e) => {
                                    d.values.insert("error".into(), json!(e));
                                }
                            }
                        }
                        if bound && authorized {
                            let now = crate::now_ms();
                            if app.sql_auto.as_ref().is_some_and(|a| a.doc_uid == doc_uid && a.name == qname) {
                                let mut auto = app.sql_auto.clone().unwrap_or_else(|| {
                                    crate::sql_auto::SqlAutoRefresh::new(doc_uid, qname.clone(), crate::sql_auto::AUTO_INTERVALS[0], now)
                                });
                                let state_label = if let Some(reason) = &auto.paused_reason {
                                    format!("{}: {}", lang.tr("paused"), crate::sql_result::clip_text(reason, 48.0))
                                } else if auto.enabled {
                                    format!(
                                        "{} {}s · {} {}s",
                                        lang.tr("Auto refresh every"),
                                        auto.interval_secs as u64,
                                        lang.tr("next in"),
                                        auto.seconds_left(now)
                                    )
                                } else {
                                    lang.tr("paused").to_string()
                                };
                                ui.label(egui::RichText::new(state_label).small().weak());
                                if crate::widgets::text_button_compact(
                                    ui,
                                    &format!("{} min", (auto.interval_secs / 60.0).max(1.0) as u64),
                                    false,
                                    true,
                                )
                                .clicked()
                                {
                                    auto.cycle_interval(now);
                                    app.sql_auto = Some(auto.clone());
                                }
                                let pause_label = if auto.enabled { lang.tr("Pause") } else { lang.tr("Resume") };
                                if crate::widgets::text_button_compact(ui, pause_label, false, true).clicked() {
                                    auto.toggle_enabled(now);
                                    app.sql_auto = Some(auto.clone());
                                }
                                if crate::widgets::text_button_compact(ui, lang.tr("Stop"), false, true).clicked() {
                                    app.sql_auto = None;
                                }
                            } else if crate::widgets::text_button_compact(ui, lang.tr("Auto refresh"), false, true).clicked() {
                                app.sql_auto =
                                    Some(crate::sql_auto::SqlAutoRefresh::new(doc_uid, qname.clone(), crate::sql_auto::AUTO_INTERVALS[0], now));
                            }
                        }
                    });
                    if d.values.get("__renameTarget").and_then(Json::as_str) == Some(qname.as_str()) {
                        let mut input = d.values.get("__renameInput").and_then(Json::as_str).unwrap_or_default().to_string();
                        ui.horizontal_wrapped(|ui| {
                            if crate::widgets::text_field(
                                ui,
                                egui::Id::unique("cella.sql_rename_input").with(qname.as_str()),
                                "New name:",
                                &mut input,
                                150.0,
                                false,
                            )
                            .changed()
                            {
                                d.values.insert("__renameInput".into(), json!(input.clone()));
                            }
                            if crate::widgets::text_button_compact(ui, lang.tr("Save"), true, true).clicked() {
                                match app.session.run("data.sqlRename", json!({"name": qname, "newName": input.trim()})) {
                                    Ok(_) => {
                                        d.values.remove("__renameTarget");
                                        d.values.remove("__renameInput");
                                        let msg = lang.tr("Renamed the query to “{name}”.").replace("{name}", input.trim());
                                        d.values.insert("done".into(), json!(msg));
                                    }
                                    Err(e) => {
                                        d.values.insert("error".into(), json!(e));
                                    }
                                }
                            }
                            if crate::widgets::text_button_compact(ui, lang.tr("Cancel"), false, true).clicked() {
                                d.values.remove("__renameTarget");
                                d.values.remove("__renameInput");
                            }
                        });
                    }
                }
            });
        }
        if let Some(review) = d.values.get("__authorizeReview").and_then(Json::as_str).map(str::to_string) {
            match saved_queries.iter().find(|q| q.get("name").and_then(Json::as_str) == Some(review.as_str())).cloned() {
                Some(q) => {
                    ui.add_space(4.0);
                    let title = lang.tr("Trust this query and refresh?").replace("{name}", &review);
                    ui.label(egui::RichText::new(title).strong());
                    let sql_text = q.get("sql").and_then(Json::as_str).unwrap_or_default().to_string();
                    let header_word =
                        if q.get("header").and_then(Json::as_bool).unwrap_or(true) { lang.tr("header row") } else { lang.tr("no header row") };
                    ui.label(egui::RichText::new(format!("{} {}", lang.tr("Target:"), query_target_text(&q, lang))).small().monospace());
                    let tables_text = q
                        .get("tables")
                        .and_then(Json::as_object)
                        .map(|m| m.iter().map(|(k, v)| format!("{k} → {}", v.as_str().unwrap_or_default())).collect::<Vec<_>>().join(", "))
                        .unwrap_or_default();
                    if !tables_text.is_empty() {
                        ui.label(egui::RichText::new(format!("{} {tables_text}", lang.tr("Sources:"))).small().monospace());
                    }
                    ui.label(egui::RichText::new(format!("{sql_text}\n({header_word})")).small().monospace());
                    ui.label(
                        egui::RichText::new(
                            lang.tr("Refreshing replaces the cells in the target area with the query result. Nothing is written until you confirm."),
                        )
                        .small()
                        .weak(),
                    );
                    ui.horizontal_wrapped(|ui| {
                        if crate::widgets::text_button(ui, lang.tr("Refresh now"), true, true).clicked() {
                            record_sql_refresh(app, &mut d.values, lang, Some(&review), true);
                            d.values.remove("__authorizeReview");
                        }
                        if crate::widgets::text_button(ui, lang.tr("Cancel"), false, true).clicked() {
                            d.values.remove("__authorizeReview");
                        }
                    });
                }
                None => {
                    d.values.remove("__authorizeReview");
                }
            }
        }
        // Result: error / cancelled / done status lines, then the paged result table when present.
        let error = d.values.get("error").and_then(Json::as_str).filter(|e| !e.is_empty()).map(str::to_string);
        let cancelled = d.values.get("cancelled").and_then(Json::as_str).filter(|e| !e.is_empty()).map(str::to_string);
        let done = d.values.get("done").and_then(Json::as_str).filter(|e| !e.is_empty()).map(str::to_string);
        if let Some(err) = &error {
            ui.add_space(4.0);
            ui.label(egui::RichText::new(lang.tr("This run failed:")).small().strong().color(danger));
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(danger, err);
                if crate::widgets::text_button_compact(ui, lang.tr("Copy"), false, true).clicked() {
                    ui.ctx().copy_text(err.clone());
                }
            });
            if let Some(pos) = d.values.get("__errorPos").and_then(Json::as_u64)
                && crate::widgets::text_button_compact(ui, lang.tr("Go to error"), false, true).clicked()
            {
                d.values.insert("__sqlCursorSet".into(), json!(pos));
            }
            ui.label(egui::RichText::new(lang.tr("Fix the SQL and run again.")).small().weak());
        }
        if let Some(text) = &cancelled {
            ui.add_space(4.0);
            ui.label(egui::RichText::new(text).small().color(crate::theme::Tokens::get(ui.ctx()).text_dim));
        }
        if let Some(text) = &done {
            ui.add_space(4.0);
            ui.label(egui::RichText::new(text).small().strong());
        }
        if app.sql_view.is_some() {
            // A drag handle above the result sets how much height the table uses.
            let mut height = d.values.get("__sqlHeight").and_then(Json::as_f64).unwrap_or(170.0).clamp(90.0, 360.0) as f32;
            let (bar, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 6.0), egui::Sense::drag());
            if resp.dragged() {
                height = (height + resp.drag_delta().y).clamp(90.0, 360.0);
                d.values.insert("__sqlHeight".into(), json!(height));
            }
            let c = crate::theme::Tokens::get(ui.ctx()).separator;
            ui.painter().line_segment([bar.left_center(), bar.right_center()], egui::Stroke::new(1.0, c));
            crate::sql_result::show(app, ui, lang, height);
        }
    });
    // Escape: a completion popup was already consumed above; otherwise first cancel a running
    // query, then close a local panel, and only then the window. Composing IME text keeps the key.
    let escaped = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
    if escaped {
        if app.sql_task.is_some() {
            if let Some(task) = &app.sql_task {
                task.handle.cancel();
            }
        } else if d.values.get("__writePanel") == Some(&json!(true)) {
            d.values.remove("__writePanel");
            d.values.remove("writeError");
        } else if d.values.get("__savePrompt") == Some(&json!(true)) {
            d.values.remove("__savePrompt");
            d.values.remove("saveError");
        } else {
            *open = false;
        }
    }
}

/// Shows the SQL window for this frame and returns whether it stays open. A shell with
/// separate OS windows gets its own viewport (movable and resizable by the OS, with its
/// own close button and focus); an embedded shell gets the same large editor as a
/// resizable window in the main viewport.
pub(super) fn show(app: &mut SheetApp, ctx: &egui::Context, d: &mut Dialog) -> bool {
    let mut open = true;
    let size = sql_window_size(ctx.content_rect().size());
    let title = crate::i18n::current(ctx).tr(&d.title).to_string();
    // Bring the OS window to the front once per open; the editor focus happens in the
    // content, where the pass that owns the keyboard is running.
    if d.values.get("__sql_focus_sent") != Some(&json!(true)) {
        ctx.send_viewport_cmd_to(sql_viewport_id(), egui::ViewportCommand::Focus);
        d.values.insert("__sql_focus_sent".into(), json!(true));
    }
    let builder = egui::ViewportBuilder::default()
        .with_title(title.clone())
        .with_inner_size([size.x, size.y])
        .with_min_inner_size([size.x.min(560.0), size.y.min(360.0)])
        .with_app_id("io.github.matt-qwq.cella");
    let mut drew_native = false;
    ctx.show_viewport_immediate(sql_viewport_id(), builder, |ui, class| {
        if class != egui::ViewportClass::Immediate {
            return;
        }
        drew_native = true;
        let fill = crate::theme::Tokens::get(ui.ctx()).menu_bg;
        egui::Frame::new().fill(fill).inner_margin(egui::Margin::same(12)).show(ui, |ui| {
            sql_content(app, ui, d, &mut open);
        });
        if ui.ctx().input(|i| i.viewport().close_requested()) {
            open = false;
        }
    });
    if !drew_native {
        // The content signals its own close through a flag of its own: the fallback
        // window holds `open` for its X button, and the two must not borrow at once.
        let mut content_open = true;
        super::show::sql_fallback_window(ctx, title, size, ctx.content_rect(), &mut open, |ui| {
            sql_content(app, ui, d, &mut content_open);
        });
        open = open && content_open;
    }
    if !open {
        // Keep this workbook's tabs and draft in session temp data so reopening the window or the
        // workbook in this session restores them; tabs never enter the XLSX file.
        if let Some(uid) = d.values.get("__sqlDocUid").and_then(Json::as_u64)
            && let Some(tabs) = d.values.get("__sqlTabs").cloned()
            && tabs.is_array()
        {
            let active = d.values.get("__sqlActiveTab").cloned().unwrap_or(json!(0));
            ctx.data_mut(|data| data.insert_temp(sql_tabs_id(uid), json!({"tabs": tabs, "active": active})));
        }
        app.cancel_sql_tasks();
    }
    open
}

#[cfg(test)]
mod sqlui_regression {
    use super::*;
    use crate::i18n::Language;

    #[test]
    fn sqlui_window_size_is_large_and_fits_a_narrow_screen() {
        // A normal screen gets the large default, not the old 380-wide dialog.
        assert_eq!(sql_window_size(egui::vec2(1920.0, 1080.0)), egui::vec2(960.0, 640.0));
        // A narrow screen shrinks to fit with its margin, and stays usable. The margin is
        // 16 px a side (2 * SQL_WINDOW_MARGIN), so the products are 288x208 at 320x240 and
        // 768x468 at 800x500; pin fitting inside the available rect, not those numbers.
        let narrow = sql_window_size(egui::vec2(320.0, 240.0));
        assert!(narrow.x > 0.0 && narrow.y > 0.0 && narrow.x <= 320.0 && narrow.y <= 240.0, "narrow: {narrow:?}");
        let small = sql_window_size(egui::vec2(800.0, 500.0));
        assert!(small.x > 0.0 && small.y > 0.0 && small.x <= 800.0 && small.y <= 500.0, "small: {small:?}");
        // A degenerate size never yields a negative or NaN window.
        let tiny = sql_window_size(egui::vec2(0.0, 0.0));
        assert!(tiny.x >= 0.0 && tiny.y >= 0.0 && tiny.x.is_finite() && tiny.y.is_finite());
        let huge = sql_window_size(egui::vec2(f32::INFINITY, f32::INFINITY));
        assert_eq!(huge, egui::vec2(960.0, 640.0));
    }

    #[test]
    fn sqlui_default_query_names_the_first_available_table() {
        assert_eq!(sql_default_query(Some("Sales")), "SELECT * FROM Sales");
        assert_eq!(sql_default_query(Some("My Data")), "SELECT * FROM \"My Data\"");
        assert_eq!(sql_default_query(Some("A\"B")), "SELECT * FROM \"A\"\"B\"");
        assert_eq!(sql_default_query(None), "SELECT 1");
        assert_eq!(sql_default_query(Some("  ")), "SELECT 1");
    }

    #[test]
    fn sqlui_run_params_carry_the_current_sql_and_target() {
        // The regression: run without editing first must still send the shown SQL.
        let p = sql_run_params("SELECT *\nFROM Sales", "", "", "", &json!({}));
        assert_eq!(p["sql"], json!("SELECT *\nFROM Sales"));
        assert_eq!(p["to"], json!("Query"));
        assert_eq!(p["at"], json!("A1"));
        assert!(p.get("name").is_none(), "an unnamed run saves nothing: {p}");
        assert!(p.get("tables").is_none(), "no subrange loaded means no tables param: {p}");
        let p = sql_run_params("SELECT 1", " Summary ", " B2 ", " Rows ", &json!({}));
        assert_eq!(p["to"], json!("Summary"));
        assert_eq!(p["at"], json!("B2"));
        assert_eq!(p["name"], json!("Rows"));
        // A loaded subrange for a too-large table goes as `tables`, keyed by that table.
        let subs = json!({"巨表": "巨表!A1:B2"});
        let p = sql_run_params("SELECT 1", "", "", "", &subs);
        assert_eq!(p["tables"], subs);
    }

    #[test]
    fn sqlui_failed_run_keeps_the_sql_and_records_the_error() {
        let mut values = Map::new();
        values.insert("sql".into(), json!("SELECT * FROM Nope"));
        values.insert("done".into(), json!("stale"));
        values.insert("resultColumns".into(), json!(["Amount"]));
        values.insert("previewLines".into(), json!(["3"]));
        values.insert("skippedLines".into(), json!(["Big: 9 / 4"]));
        record_sql_run(&mut values, "rows", Err("no such table: Nope".into()));
        assert_eq!(values["sql"], json!("SELECT * FROM Nope"), "a failure must keep the SQL");
        assert_eq!(values["error"], json!("no such table: Nope"));
        assert!(values.get("done").is_none(), "a stale success line must not survive a failure");
        assert!(values.get("previewLines").is_none(), "a stale preview must not survive a failure either");
        assert!(values.get("resultColumns").is_none() && values.get("skippedLines").is_none(), "no stale result state at all");
        // And a later success clears the error without touching the SQL either.
        record_sql_run(&mut values, "rows", Ok(json!({"rows": 3, "sheet": "Query", "at": "A1", "columns": ["Amount", "Name"]})));
        assert_eq!(values["sql"], json!("SELECT * FROM Nope"));
        assert!(values.get("error").is_none());
        let done = values["done"].as_str().unwrap_or_default();
        assert!(done.contains('3') && done.contains("Query"), "success line reads: {done}");
        assert_eq!(values["resultColumns"], json!(["Amount", "Name"]));
    }

    #[test]
    fn sqlui_preview_is_capped_in_rows_and_columns() {
        let row: Vec<Json> = (0..12).map(|c| json!(c)).collect();
        let rows: Vec<Json> = (0..25).map(|_| Json::Array(row.clone())).collect();
        let lines = preview_lines(&[], &Json::Array(rows));
        assert_eq!(lines.len(), 20);
        // 8 shown cells plus the overflow marker.
        assert_eq!(lines[0].split(" | ").count(), 9, "line: {}", lines[0]);
        // Objects read in column order; a missing column reads blank.
        let obj = json!([{"b": 2, "a": 1}]);
        assert_eq!(preview_lines(&["a".into(), "b".into(), "c".into()], &obj), vec!["1 | 2 | ".to_string()]);
        assert!(preview_lines(&[], &json!({"not": "rows"})).is_empty());
    }

    fn sample_table(name: &str, state: &str) -> SqlTable {
        SqlTable {
            name: name.to_string(),
            state: state.to_string(),
            range: Some("A1:E9".to_string()),
            cells: Some(45),
            row_count: Some(8),
            columns: vec!["Name".to_string(), "Amount".to_string(), "Tax".to_string(), "Note".to_string(), "Extra".to_string()],
            types: Vec::new(),
            limit: None,
            hint: None,
        }
    }

    #[test]
    fn sqlui_table_chip_shows_name_range_and_capped_headers() {
        assert_eq!(table_chip(&sample_table("Sales", "ready"), "empty", "too large"), "Sales  A1:E9 · Name, Amount, Tax, Note +1");
        assert_eq!(table_chip(&sample_table("Empty", "empty"), "empty", "too large"), "Empty (empty)");
        assert_eq!(table_chip(&sample_table("巨表", "tooLarge"), "empty", "too large"), "巨表 (too large)");
    }

    #[test]
    fn sqlui_sql_tables_parse_states_and_first_ready() {
        let listed = json!({"tables": [
            {"name": "巨表", "state": "tooLarge", "range": "A1:B9999999", "cells": 19999998, "limit": 4194304, "hint": "load a smaller range"},
            {"name": "Sales", "state": "ready", "range": "A1:B4", "cells": 8, "columns": ["Name", "Amount"]},
            {"name": "Blank", "state": "empty"},
            {"state": "ready"},
        ]});
        let tables = parse_sql_tables(&listed);
        assert_eq!(tables.len(), 3, "a nameless entry is dropped");
        assert_eq!(tables[0].state, "tooLarge");
        assert_eq!(tables[0].limit, Some(4194304));
        assert_eq!(tables[1].columns, vec!["Name".to_string(), "Amount".to_string()]);
        assert_eq!(first_ready_name(&tables), Some("Sales"), "the starter query names a ready table, not the too-large one");
        assert!(parse_sql_tables(&json!({})).is_empty());
    }

    #[test]
    fn sqlui_skipped_lines_name_the_table_limit_and_hint() {
        let skipped = json!([{"name": "巨表", "state": "tooLarge", "cells": 19999998, "limit": 4194304, "hint": "load a smaller range, e.g. A1:P100"}, {"name": "Big", "cells": 9, "limit": 4}]);
        let lines = skipped_lines(&skipped);
        assert_eq!(lines.len(), 2);
        assert!(lines[0].contains("巨表") && lines[0].contains("A1:P100"), "line: {}", lines[0]);
        assert_eq!(lines[1], "Big: 9 / 4");
        assert!(skipped_lines(&json!([])).is_empty());
        // A run records the skipped lines, and a later failure clears them with the rest.
        let mut values = Map::new();
        record_sql_run(&mut values, "rows", Ok(json!({"rows": 1, "sheet": "Query", "columns": ["A", "B"], "preview": [[1, 2]], "skipped": skipped})));
        assert_eq!(values["skippedLines"].as_array().map(Vec::len), Some(2));
        assert_eq!(values["previewLines"], json!(["1 | 2"]), "the preview is rendered once, when the run lands");
        record_sql_run(&mut values, "rows", Err("boom".into()));
        assert!(values.get("skippedLines").is_none());
    }

    #[test]
    fn sqlui_doc_switch_binds_once_then_closes_on_another_workbook() {
        let mut values = Map::new();
        assert_eq!(bind_sql_doc(&mut values, None), None);
        assert_eq!(bind_sql_doc(&mut values, Some(7)), Some(7));
        assert!(!sql_doc_switched(Some(7), Some(7)));
        assert!(sql_doc_switched(Some(7), Some(9)), "another workbook must close the window, never run its query");
        assert!(sql_doc_switched(Some(7), None), "the bound workbook closing must close it too");
        assert_eq!(bind_sql_doc(&mut values, Some(9)), Some(7), "the binding stays the opening workbook");
        assert_ne!(sql_draft_id(7), sql_draft_id(9), "drafts are per-workbook");
    }

    #[test]
    fn sqlui_subrange_reference_validates_quotes_and_limits() {
        assert_eq!(sql_subrange_reference("巨表", "A1:B2", SQL_TABLE_LIMIT).unwrap_or_default(), "巨表!A1:B2");
        assert_eq!(sql_subrange_reference("My Data", "A1:B2", SQL_TABLE_LIMIT).unwrap_or_default(), "'My Data'!A1:B2");
        assert_eq!(sql_subrange_reference("My Data", "'My Data'!A1:B2", SQL_TABLE_LIMIT).unwrap_or_default(), "'My Data'!A1:B2");
        assert_eq!(sql_subrange_reference("巨表", "B2", SQL_TABLE_LIMIT).unwrap_or_default(), "巨表!B2");
        let wrong = sql_subrange_reference("巨表", "Other!A1:B2", SQL_TABLE_LIMIT).unwrap_err();
        assert!(wrong.contains("not on 巨表"), "refusal reads: {wrong}");
        let garbage = sql_subrange_reference("巨表", "hello", SQL_TABLE_LIMIT).unwrap_err();
        assert!(garbage.contains("not a range"), "refusal reads: {garbage}");
        let over = sql_subrange_reference("巨表", "A1:B6", 10).unwrap_err();
        assert!(over.contains("over the 10 limit"), "refusal reads: {over}");
    }

    #[test]
    fn sqlui_subrange_apply_stores_validates_and_clears() {
        let table = sample_table("巨表", "tooLarge");
        let mut values = Map::new();
        apply_sql_subrange(&mut values, &table, "A1:B2");
        assert_eq!(values["__subranges"]["巨表"], json!("巨表!A1:B2"));
        assert!(values.get("error").is_none());
        apply_sql_subrange(&mut values, &table, "whenever");
        let err = values["error"].as_str().unwrap_or_default();
        assert!(err.contains("not a range"), "inline refusal: {err}");
        assert_eq!(values["__subranges"]["巨表"], json!("巨表!A1:B2"), "a refusal keeps the loaded range");
        apply_sql_subrange(&mut values, &table, "  ");
        assert!(values["__subranges"].as_object().is_some_and(|m| m.is_empty()), "clearing the field unloads it");
        assert!(values.get("error").is_none());
    }

    #[test]
    fn sqlui_fresh_target_avoids_existing_sheets_and_warns_on_them() {
        assert_eq!(sql_fresh_target(&[]), "Query");
        assert_eq!(sql_fresh_target(&["Query".into()]), "Query1");
        assert_eq!(sql_fresh_target(&["Query".into(), "Query1".into(), "query2".into()]), "Query3");
        assert_eq!(sql_existing_target(&["Data".into(), "Query".into()], " query "), Some("Query"));
        assert_eq!(sql_existing_target(&["Data".into()], "Query"), None);
        assert_eq!(sql_existing_target(&["Data".into()], "  "), None);
    }

    #[test]
    fn sqlui_new_labels_have_chinese_translations() {
        assert_eq!(Language::En.tr("Columns:"), "Columns:");
        assert_ne!(Language::Zh.tr("Columns:"), "Columns:");
        assert_ne!(Language::Zh.tr("{n} refreshed"), "{n} refreshed");
        assert_ne!(Language::Zh.tr("Fix the SQL and run again."), "Fix the SQL and run again.");
        assert_ne!(Language::Zh.tr("No tables yet: type or paste data into a sheet first."), "No tables yet: type or paste data into a sheet first.");
        assert_eq!(Language::Zh.tr("empty"), "空");
        assert_eq!(Language::Zh.tr("too large"), "过大");
        assert_ne!(
            Language::Zh.tr("Names with spaces need double quotes, e.g. \"My Data\"."),
            "Names with spaces need double quotes, e.g. \"My Data\"."
        );
        assert_ne!(Language::Zh.tr("Use this range"), "Use this range");
        assert_eq!(Language::Zh.tr("This run failed:"), "本次运行失败：");
        assert_ne!(
            Language::Zh.tr("This writes over “{name}” from {at}; its cells from there on are replaced."),
            "This writes over “{name}” from {at}; its cells from there on are replaced."
        );
    }
}
