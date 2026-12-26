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
/// The most result rows drawn as a preview; the full answer still lands on the result sheet.
const SQL_PREVIEW_ROWS: usize = 20;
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

/// The existing sheet a typed target names (the engine matches ASCII case-insensitively
/// and writes into it), so the window can warn before a run overwrites its top-left.
fn sql_existing_target<'a>(existing: &'a [String], to: &str) -> Option<&'a str> {
    let to = to.trim();
    if to.is_empty() {
        return None;
    }
    existing.iter().find(|n| n.eq_ignore_ascii_case(to)).map(|n| n.as_str())
}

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
    columns: Vec<String>,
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
                columns: t
                    .get("columns")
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
                columns,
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
            entry.insert("columns".into(), json!(t.columns.clone()));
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

/// The SQL window's own viewport id (a separate OS window, stable while it is open).
pub(crate) fn sql_viewport_id() -> egui::ViewportId {
    egui::ViewportId::from_hash_of("cella.sql_query.window")
}

/// The editor, tables, target and result, drawn identically in the native viewport and
/// in the embedded fallback window. `open` goes false on Close, Escape or the OS close.
fn sql_content(app: &mut SheetApp, ui: &mut egui::Ui, d: &mut Dialog, open: &mut bool) {
    let lang = crate::i18n::current(ui.ctx());
    // Bound to the workbook this window opened on: switching documents saves the draft
    // under that workbook and closes, before anything is drawn or run — the SQL, target
    // and results in this dialog belong to it, and the engine runs against the active
    // document, so drawing on here could execute one workbook's query in another.
    let current_uid = app.session.active().map(|doc| doc.uid);
    let bound_uid = bind_sql_doc(&mut d.values, current_uid);
    if sql_doc_switched(bound_uid, current_uid) {
        if let (Some(bound), Some(text)) = (bound_uid, d.values.get("sql").and_then(Json::as_str).filter(|t| !t.trim().is_empty())) {
            let text = text.to_string();
            ui.ctx().data_mut(|data| data.insert_temp(sql_draft_id(bound), text));
        }
        *open = false;
        return;
    }
    let doc_uid = bound_uid.unwrap_or_else(|| current_uid.unwrap_or(0));
    let tables = sql_tables_cached(app, d);
    // Seed the draft once, from the reopened draft or a starter query over the first
    // table, and write it back at once: Run must send the SQL on screen even untouched.
    let mut sql = d.values.get("sql").and_then(Json::as_str).unwrap_or_default().to_string();
    if sql.is_empty() {
        sql = ui
            .ctx()
            .data(|data| data.get_temp::<String>(sql_draft_id(doc_uid)))
            .filter(|draft| !draft.trim().is_empty())
            .unwrap_or_else(|| sql_default_query(first_ready_name(&tables)));
        d.values.insert("sql".into(), json!(sql.clone()));
    }
    // The workbook's sheet names, for the default target and its overwrite warning.
    let sheet_names: Vec<String> = app.session.active().map(|doc| doc.wb.sheets.iter().map(|s| s.name.clone()).collect()).unwrap_or_default();
    // The default target avoids a sheet that already exists (a bare `Query` the user has
    // not touched becomes the first free `QueryN`), so a first run creates its sheet
    // instead of landing on whatever a same-named sheet already holds.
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
    let mut to = d.values.get("to").and_then(Json::as_str).unwrap_or("Query").to_string();
    let mut at = d.values.get("at").and_then(Json::as_str).unwrap_or("A1").to_string();
    let mut name = d.values.get("name").and_then(Json::as_str).unwrap_or_default().to_string();
    // The action row sits fixed at the top: results, the overwrite warning and the tables
    // list all come and go below it, so Run never moves out from under the user (or under
    // a recorded click) once an outcome is on screen.
    ui.horizontal_wrapped(|ui| {
        let run = crate::widgets::text_button(ui, lang.tr("Run"), true, !sql.trim().is_empty());
        if run.clicked() {
            // This run replaces the last outcome: clear its row count, columns and
            // preview first, so a failure cannot leave the previous success on screen
            // looking like this run's result.
            for key in ["done", "resultColumns", "previewLines", "skippedLines", "error"] {
                d.values.remove(key);
            }
            let subranges = d.values.get("__subranges").cloned().unwrap_or_else(|| json!({}));
            let params = sql_run_params(&sql, &to, &at, &name, &subranges);
            let rows_word = lang.tr("rows").to_string();
            record_sql_run(&mut d.values, &rows_word, app.run("data.sqlQuery", params));
        }
        if crate::widgets::text_button(ui, lang.tr("Refresh saved"), false, true).clicked() {
            match app.run("data.sqlRefresh", json!({})) {
                Ok(r) => {
                    d.values.remove("error");
                    d.values.remove("resultColumns");
                    d.values.remove("previewLines");
                    d.values.remove("skippedLines");
                    let n = r.get("refreshed").and_then(Json::as_u64).unwrap_or(0);
                    d.values.insert("done".into(), json!(lang.tr("{n} refreshed").replace("{n}", &n.to_string())));
                }
                Err(e) => {
                    d.values.insert("error".into(), json!(e));
                    d.values.remove("done");
                    d.values.remove("resultColumns");
                    d.values.remove("previewLines");
                    d.values.remove("skippedLines");
                }
            }
        }
        if crate::widgets::text_button(ui, lang.tr("Close"), false, true).clicked() {
            *open = false;
        }
    });
    ui.add_space(6.0);
    ui.label(lang.tr("Query (each sheet's used range is a table named after the sheet):"));
    let editor =
        ui.add(egui::TextEdit::multiline(&mut sql).desired_rows(10).desired_width(f32::INFINITY).code_editor().font(egui::TextStyle::Monospace));
    if editor.changed() {
        d.values.insert("sql".into(), json!(sql.clone()));
        ui.ctx().data_mut(|data| data.insert_temp(sql_draft_id(doc_uid), sql.clone()));
    }
    // The editor takes the keyboard when the window opens, like Excel's query box. The
    // request repeats for the first few frames until the editor actually holds focus:
    // on the opening frame the native window may not have OS focus yet, and a single
    // request made then would be lost while the main window keeps the keyboard (typed
    // SQL would land in the sheet). Once held, never steal it back — the user may click
    // away to the sheet, since the window is not modal.
    if editor.has_focus() {
        d.values.insert("__sqlFocusedOnce".into(), json!(true));
    }
    let focus_rounds = d.values.get("__sqlFocusRounds").and_then(Json::as_u64).unwrap_or(0);
    if d.values.get("__sqlFocusedOnce") != Some(&json!(true)) && focus_rounds < 10 {
        ui.ctx().memory_mut(|memory| memory.request_focus(editor.id));
        ui.ctx().send_viewport_cmd_to(sql_viewport_id(), egui::ViewportCommand::Focus);
        d.values.insert("__sqlFocusRounds".into(), json!(focus_rounds + 1));
    }
    ui.add_space(6.0);
    egui::ScrollArea::vertical().id_salt("sql_tables").max_height(110.0).auto_shrink([false, true]).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new(lang.tr("Tables:")).small().weak());
            ui.label(egui::RichText::new(lang.tr("Names with spaces need double quotes, e.g. \"My Data\".")).small().weak());
        });
        if tables.is_empty() {
            ui.label(egui::RichText::new(lang.tr("No tables yet: type or paste data into a sheet first.")).small().weak());
        }
        for table in &tables {
            let chip = table_chip(table, lang.tr("empty"), lang.tr("too large"));
            let style = egui::RichText::new(chip).small().monospace();
            let ready = table.state == SQL_TABLE_READY;
            ui.label(if ready { style } else { style.weak() });
            if let Some(detail) = table_detail(table) {
                ui.label(egui::RichText::new(detail).small().weak());
            }
            if table.state == "tooLarge" {
                let input_key = format!("__subInput_{}", table.name);
                let mut range_text = d.values.get(&input_key).and_then(Json::as_str).unwrap_or_default().to_string();
                ui.horizontal_wrapped(|ui| {
                    ui.label(lang.tr("Range:"));
                    let field = crate::widgets::text_field(
                        ui,
                        egui::Id::unique("cella.sql_query.subrange").with(table.name.as_str()),
                        "Range:",
                        &mut range_text,
                        110.0,
                        false,
                    );
                    if field.changed() {
                        d.values.insert(input_key.clone(), json!(range_text.clone()));
                    }
                    if crate::widgets::text_button_compact(ui, lang.tr("Use this range"), false, true).clicked() {
                        apply_sql_subrange(&mut d.values, table, &range_text);
                    }
                });
                if let Some(reference) =
                    d.values.get("__subranges").and_then(Json::as_object).and_then(|m| m.get(table.name.as_str())).and_then(Json::as_str)
                {
                    ui.label(egui::RichText::new(lang.tr("tables: {reference}").replace("{reference}", reference)).small().weak());
                }
            }
        }
    });
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        ui.label(lang.tr("Result sheet:"));
        if crate::widgets::text_field(ui, egui::Id::unique("cella.sql_query.to"), "Result sheet:", &mut to, 160.0, false).changed() {
            d.values.insert("to".into(), json!(to.clone()));
        }
        ui.label(lang.tr("at"));
        if crate::widgets::text_field(ui, egui::Id::unique("cella.sql_query.at"), "at", &mut at, 64.0, false).changed() {
            d.values.insert("at".into(), json!(at.clone()));
        }
        ui.label(lang.tr("Save as:"));
        if crate::widgets::text_field(ui, egui::Id::unique("cella.sql_query.name"), "Save as:", &mut name, 160.0, false).changed() {
            d.values.insert("name".into(), json!(name.clone()));
        }
        ui.label(egui::RichText::new(lang.tr("a saved query refreshes with the sheet it reads")).small().weak());
    });
    // A typed target that already exists is written into in place, from the anchor cell
    // on: say so before the run, not after its cells are replaced.
    if let Some(existing) = sql_existing_target(&sheet_names, &to) {
        let at_shown = if at.trim().is_empty() { "A1" } else { at.trim() };
        let warning = lang
            .tr("This writes over “{name}” from {at}; its cells from there on are replaced.")
            .replace("{name}", existing)
            .replace("{at}", at_shown);
        ui.colored_label(crate::theme::Tokens::get(ui.ctx()).danger, warning);
    }
    // The outcome reads here, under the target row: an error in the danger ink (shared by the
    // light and dark tokens), a success with its columns and a capped preview. Neither
    // is a modal alert, and neither takes the SQL away.
    let error = d.values.get("error").and_then(Json::as_str).filter(|e| !e.is_empty()).map(str::to_string);
    let done = d.values.get("done").and_then(Json::as_str).map(str::to_string);
    if error.is_some() || done.is_some() {
        ui.add_space(4.0);
        egui::ScrollArea::vertical().id_salt("sql_result").max_height(150.0).auto_shrink([false, true]).show(ui, |ui| {
            if let Some(err) = &error {
                let failed = egui::RichText::new(lang.tr("This run failed:")).small().strong().color(crate::theme::Tokens::get(ui.ctx()).danger);
                ui.label(failed);
                ui.colored_label(crate::theme::Tokens::get(ui.ctx()).danger, err);
                ui.label(egui::RichText::new(lang.tr("Fix the SQL and run again.")).small().weak());
            } else if let Some(done) = &done {
                ui.label(egui::RichText::new(done).small().strong());
                let columns: Vec<String> = d
                    .values
                    .get("resultColumns")
                    .and_then(Json::as_array)
                    .map(|a| a.iter().filter_map(|c| c.as_str().map(str::to_string)).collect())
                    .unwrap_or_default();
                if !columns.is_empty() {
                    let shown = &columns[..columns.len().min(12)];
                    let mut line = format!("{} {}", lang.tr("Columns:"), shown.join(", "));
                    if columns.len() > shown.len() {
                        line.push_str(&format!(" +{}", columns.len() - shown.len()));
                    }
                    ui.label(egui::RichText::new(line).small().monospace());
                }
                if let Some(lines) = d.values.get("previewLines").and_then(Json::as_array) {
                    for line in lines.iter().filter_map(Json::as_str) {
                        ui.label(egui::RichText::new(line).small().monospace());
                    }
                }
                if let Some(skipped) = d.values.get("skippedLines").and_then(Json::as_array) {
                    for line in skipped.iter().filter_map(Json::as_str) {
                        ui.label(egui::RichText::new(line).small().monospace());
                    }
                }
            }
        });
    }
    if ui.input(|i| i.key_pressed(Key::Escape)) {
        *open = false;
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
            columns: vec!["Name".to_string(), "Amount".to_string(), "Tax".to_string(), "Note".to_string(), "Extra".to_string()],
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
