//! SQL over the sheets: a query written against the workbook, answered by the data model's engine.
//!
//! The point is the operations a formula makes awkward — a join, a group-and-rank, a pivot by hand —
//! written the way people already write them, and short enough for an agent to edit. Every sheet's
//! used range is a table named after the sheet; named ranges and explicit ranges can be added with
//! `tables`, and the first row of a range is its header unless `header` is false.

use cella_core::{RangeRef, Value, split_sheet};
use serde_json::{Value as Json, json};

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

/// One table to load: its name, its column names and its rows.
struct Source {
    name: String,
    columns: Vec<String>,
    rows: Vec<Vec<Value>>,
}

/// The values a range holds, row by row.
fn grid(s: &Session, sheet: usize, range: RangeRef) -> Result<Vec<Vec<Value>>> {
    let sh = s.doc()?.wb.sheet(sheet).ok_or(EngineError::NoDocument)?;
    let mut rows = Vec::with_capacity(range.height() as usize);
    for r in range.start.row..=range.end.row {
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
fn source_from(s: &Session, name: &str, sheet: usize, range: RangeRef, header: bool) -> Result<Source> {
    // Checked before a single cell is read: a range naming more cells than one table may hold
    // would otherwise allocate the whole rectangle in `grid` before anyone could refuse it. An
    // explicit range in `tables` lands here too, so a giant range is an error, never an allocation.
    if range.count() > cella_sql::MAX_CELLS as u64 {
        return Err(bad(
            "data.sqlQuery",
            format!(
                "{name}!{} is {} cells, over the {}-cell limit for one table: name a smaller range in tables",
                range.a1(),
                range.count(),
                cella_sql::MAX_CELLS
            ),
        ));
    }
    let mut rows = grid(s, sheet, range)?;
    let mut columns: Vec<String> = Vec::new();
    if header && !rows.is_empty() {
        let first = rows.remove(0);
        columns = header_names(&first);
    } else {
        for i in 0..range.width() {
            columns.push(format!("col{}", cella_core::col_to_letters(i)));
        }
    }
    Ok(Source { name: name.to_string(), columns, rows })
}

/// A source from reference text a caller wrote (`Sheet!A1:B2`, optionally Excel-quoted): the
/// sheet and range are read out of the text, then built by [`source_from`].
fn source(s: &Session, name: &str, text: &str, header: bool) -> Result<Source> {
    let cmd = "data.sqlQuery";
    let (named, body) = split_sheet(text);
    let wb = &s.doc()?.wb;
    let sheet = match named {
        Some(n) => wb.sheet_index(&n).ok_or_else(|| bad(cmd, format!("no sheet named {n}")))?,
        None => wb.active_sheet,
    };
    let range = RangeRef::parse(body).ok_or_else(|| bad(cmd, format!("not a range: {text}")))?;
    source_from(s, name, sheet, range, header)
}

/// Where a result goes: an existing sheet, a new one, or the one the query names.
fn result_sheet(s: &mut Session, to: &str) -> Result<(usize, String)> {
    let wb = &s.doc()?.wb;
    if let Some(i) = wb.sheet_index(to) {
        return Ok((i, to.to_string()));
    }
    let name = if to.trim().is_empty() { wb.next_sheet_name() } else { to.trim().to_string() };
    let at = s.doc()?.wb.sheets.len();
    let created = name.clone();
    edit(s, move |cx| {
        cx.wb.sheets.push(std::sync::Arc::new(cella_model::Sheet::new(created.clone())));
        cx.structural = true;
        Ok(at)
    })?;
    Ok((at, name))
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
fn table_entry(s: &Session, index: usize, name: &str, header: bool) -> Result<Json> {
    let sh = s.doc()?.wb.sheet(index).ok_or(EngineError::NoDocument)?;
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
    Ok(json!({"name": name, "state": "ready", "range": range.a1(), "cells": range.count(), "columns": columns}))
}

fn sql_query(s: &mut Session, p: &Json) -> Result<Json> {
    let cmd = "data.sqlQuery";
    let sql = str_param(p, "sql").map(str::trim).filter(|t| !t.is_empty()).ok_or_else(|| bad(cmd, "sql holds the query"))?.to_string();
    if !cella_sql::available() {
        return Err(bad(cmd, "this build has no SQL engine: build it with the sql-engine feature"));
    }
    let header = bool_param(p, "header").unwrap_or(true);
    let to = str_param(p, "to").unwrap_or("Query").to_string();
    let at = str_param(p, "at").unwrap_or("A1").to_string();
    let anchor = cella_core::CellRef::parse(&at).ok_or_else(|| bad(cmd, format!("at is not a cell: {at}")))?;
    // The tables: every sheet's used range first, then any the caller named (which win). A sheet
    // too large to load whole — even trimmed to where its values are — is not loaded, but it is
    // reported in the answer (`skipped`, with the limit and a usable smaller range) instead of
    // vanishing silently, and it never blocks the sheets that do load. Built directly from the
    // sheet and range, so a read failure is an error, not a silently missing table.
    let mut sources: Vec<Source> = Vec::new();
    let mut skipped: Vec<Json> = Vec::new();
    let sheets: Vec<(usize, String)> = s.doc()?.wb.sheets.iter().enumerate().map(|(i, sh)| (i, sh.name.clone())).collect();
    for (i, name) in &sheets {
        let Some(sh) = s.doc()?.wb.sheet(*i) else { continue };
        let Some(used) = sh.used_range() else { continue };
        match load_range(sh, used) {
            LoadRange::Ready(range) => sources.push(source_from(s, name, *i, range, header)?),
            LoadRange::Empty => {}
            LoadRange::TooLarge => skipped.push(too_large_entry(name, used)),
        }
    }
    if let Some(map) = p.get("tables").and_then(Json::as_object) {
        for (name, range) in map {
            let Some(text) = range.as_str() else { continue };
            let src = source(s, name, text, header)?;
            sources.retain(|s| !s.name.eq_ignore_ascii_case(name));
            // Loaded by the caller's own range now: whatever the automatic pass skipped this
            // sheet for no longer applies to it, so it must not be reported as skipped either.
            skipped.retain(|e| e.get("name").and_then(|v| v.as_str()).is_none_or(|n| !n.eq_ignore_ascii_case(name)));
            sources.push(src);
        }
    }
    let mut engine = cella_sql::Engine::in_memory().map_err(|e| bad(cmd, e.to_string()))?;
    for src in &sources {
        // A header-only sheet has columns and no rows: it still becomes a (empty) table, so a
        // query over it answers with its columns and zero rows instead of "does not exist".
        if src.columns.is_empty() {
            continue;
        }
        engine.load_rows(&src.name, &src.columns, &src.rows).map_err(|e| bad(cmd, format!("{}: {e}", src.name)))?;
    }
    let result = engine.query(&sql).map_err(|e| bad(cmd, e.to_string()))?;
    let columns = result.columns.clone();
    let rows = result.rows.clone();
    let width = columns.len();
    // An answer that would run off the sheet is refused here, before its sheet is created or a
    // single cell is written: no partially written result, nothing to clean up after.
    if width > 0
        && (anchor.col as u64 + width as u64 > cella_core::MAX_COLS as u64 || anchor.row as u64 + 1 + rows.len() as u64 > cella_core::MAX_ROWS as u64)
    {
        return Err(bad(
            cmd,
            format!(
                "the answer ({} rows × {} columns at {}) does not fit on a sheet ({}×{}): move `at` or shrink the query",
                rows.len(),
                width,
                anchor.a1(),
                cella_core::MAX_COLS,
                cella_core::MAX_ROWS
            ),
        ));
    }
    let (sheet, name) = result_sheet(s, &to)?;
    edit(s, |cx| {
        let sh = cx.sheet_mut(sheet)?;
        for (c, column) in columns.iter().enumerate() {
            sh.set_cell(
                cella_core::CellRef { row: anchor.row, col: anchor.col + c as u32 },
                cella_model::Cell { value: Value::Text(column.as_str().into()), ..Default::default() },
            );
        }
        for (r, row) in rows.iter().enumerate() {
            for (c, value) in row.iter().enumerate() {
                let at = cella_core::CellRef { row: anchor.row + 1 + r as u32, col: anchor.col + c as u32 };
                sh.set_cell(at, cella_model::Cell { value: value.clone(), ..Default::default() });
            }
        }
        Ok(())
    })?;
    // A named query is saved with the workbook: the recipe plus where its answer went, which is
    // what makes it refreshable instead of a one-off paste.
    let saved = str_param(p, "name").map(str::trim).filter(|n| !n.is_empty()).map(str::to_string);
    if let Some(name) = &saved {
        let tables: Vec<(String, String)> = p
            .get("tables")
            .and_then(Json::as_object)
            .map(|m| m.iter().filter_map(|(k, v)| v.as_str().map(|t| (k.clone(), t.to_string()))).collect())
            .unwrap_or_default();
        let entry = cella_model::sql::SqlQuery {
            name: name.clone(),
            sql: sql.clone(),
            tables,
            sheet: to.clone(),
            at: anchor.a1(),
            rows: (rows.len() + 1) as u32,
            cols: width as u32,
        };
        let key = name.clone();
        edit(s, move |cx| {
            match cx.wb.sql_queries.iter_mut().find(|q| q.name.eq_ignore_ascii_case(&key)) {
                Some(slot) => *slot = entry,
                None => cx.wb.sql_queries.push(entry),
            }
            Ok(())
        })?;
    }
    // The first twenty rows ride along so a caller can preview the answer without reading the
    // sheet back; `rows` stays the full count.
    let preview: Vec<Json> = rows.iter().take(20).map(|row| Json::Array(row.iter().map(super::model::value_json).collect())).collect();
    let mut out = json!({"sheet": name, "at": anchor.a1(), "rows": rows.len(), "columns": columns, "width": width, "preview": preview});
    if let Some(name) = saved {
        out["saved"] = json!(name);
    }
    if !skipped.is_empty() {
        out["skipped"] = json!(skipped);
    }
    Ok(out)
}

/// The SQL queries saved with the workbook, in the order they are refreshed.
fn sql_list(s: &mut Session, _: &Json) -> Result<Json> {
    let queries: Vec<Json> = s
        .doc()?
        .wb
        .sql_queries
        .iter()
        .map(|q| json!({"name": q.name, "sql": q.sql, "sheet": q.sheet, "at": q.at, "rows": q.rows, "cols": q.cols}))
        .collect();
    Ok(json!({"queries": queries}))
}

/// Every sheet as a table the SQL can name: ready (with the range and columns it loads as),
/// empty, or too large (with the limit and a smaller range to name through `tables` instead).
/// A dialog listing tables from this answer never offers a sheet the query cannot read.
fn sql_tables(s: &mut Session, p: &Json) -> Result<Json> {
    let header = bool_param(p, "header").unwrap_or(true);
    let sheets: Vec<(usize, String)> = s.doc()?.wb.sheets.iter().enumerate().map(|(i, sh)| (i, sh.name.clone())).collect();
    let mut tables = Vec::with_capacity(sheets.len());
    for (i, name) in &sheets {
        tables.push(table_entry(s, *i, name, header)?);
    }
    Ok(json!({"tables": tables}))
}

/// Refreshes the SQL queries saved with the workbook: each one re-reads its sheets and rewrites its
/// answer. Names one query, or every query when the name is empty.
fn sql_refresh(s: &mut Session, p: &Json) -> Result<Json> {
    let cmd = "data.sqlRefresh";
    let only = str_param(p, "name").map(str::to_string).filter(|n| !n.trim().is_empty());
    let saved: Vec<cella_model::sql::SqlQuery> = s.doc()?.wb.sql_queries.clone();
    if saved.is_empty() {
        return Ok(json!({"refreshed": 0, "errors": [], "queries": 0}));
    }
    let mut refreshed = 0;
    let mut errors = Vec::new();
    for q in &saved {
        if let Some(only) = &only
            && !q.name.eq_ignore_ascii_case(only)
        {
            continue;
        }
        // The name travels with the refresh so the saved recipe records the new answer size.
        let mut params = json!({"sql": q.sql, "to": q.sheet, "at": q.at, "name": q.name});
        if !q.tables.is_empty() {
            let map: serde_json::Map<String, Json> = q.tables.iter().map(|(k, v)| (k.clone(), json!(v))).collect();
            params["tables"] = Json::Object(map);
        }
        match s.execute("data.sqlQuery", params) {
            Ok(_) => refreshed += 1,
            Err(e) => {
                let message = e.to_string();
                let anchor = cella_core::CellRef::parse(&q.at).unwrap_or_default();
                let sheet = q.sheet.clone();
                let text = format!("#ERROR: {message}");
                let _ = edit(s, |cx| {
                    let at = cx.wb.sheet_index(&sheet).unwrap_or(cx.wb.active_sheet);
                    let sh = cx.sheet_mut(at)?;
                    sh.set_cell(anchor, cella_model::Cell { value: Value::Text(text.as_str().into()), ..Default::default() });
                    Ok(())
                });
                errors.push(json!({"query": q.name, "error": message}));
            }
        }
    }
    let _ = cmd;
    Ok(json!({"refreshed": refreshed, "errors": errors, "queries": saved.len()}))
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

    /// A query that cannot run leaves the reason where its answer would have gone, and names it in
    /// the result, so a refresh by accident is visible on the sheet rather than only in a toast.
    #[test]
    fn a_failed_refresh_shows_on_the_result_cell() {
        if !cella_sql::available() {
            return;
        }
        let mut s = filled();
        s.execute("data.sqlQuery", json!({"sql": "SELECT 1", "name": "One", "to": "Summary"})).unwrap();
        {
            let wb = std::sync::Arc::make_mut(&mut s.doc_mut().unwrap().wb);
            wb.sql_queries[0].sql = "SELECT * FROM nope".into();
        }
        let r = s.execute("data.sqlRefresh", json!({})).unwrap();
        assert_eq!(r["refreshed"], json!(0), "{r}");
        assert_eq!(r["errors"].as_array().map(Vec::len), Some(1), "{r}");
        let cell = s.execute("cell.get", json!({"sheet": "Summary", "cell": "A1"})).unwrap();
        let text = cell["value"].as_str().unwrap_or_default();
        assert!(text.starts_with("#ERROR:"), "the cell says what happened: {text}");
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
}
