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
            "{sql, tables?: {name: range}, header?: bool = true, to?: sheet (created if missing), at?: \"A1\"} -> {sheet, at, rows, columns}",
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

/// A source from a range: the first row names the columns unless `header` is false, and names that
/// are blank or repeated get a suffix so every column stays addressable.
fn source(s: &Session, name: &str, text: &str, header: bool) -> Result<Source> {
    let cmd = "data.sqlQuery";
    let (named, body) = split_sheet(text);
    let wb = &s.doc()?.wb;
    let sheet = match named {
        Some(n) => wb.sheet_index(&n).ok_or_else(|| bad(cmd, format!("no sheet named {n}")))?,
        None => wb.active_sheet,
    };
    let range = RangeRef::parse(body).ok_or_else(|| bad(cmd, format!("not a range: {text}")))?;
    let mut rows = grid(s, sheet, range)?;
    let mut columns: Vec<String> = Vec::new();
    if header && !rows.is_empty() {
        let first = rows.remove(0);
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
    } else {
        for i in 0..range.width() {
            columns.push(format!("col{}", cella_core::col_to_letters(i)));
        }
    }
    Ok(Source { name: name.to_string(), columns, rows })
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
    // The tables: every sheet's used range first, then any the caller named (which win).
    let mut sources: Vec<Source> = Vec::new();
    let sheets: Vec<(usize, String)> = s.doc()?.wb.sheets.iter().enumerate().map(|(i, sh)| (i, sh.name.clone())).collect();
    for (i, name) in &sheets {
        let Some(used) = s.doc()?.wb.sheet(*i).and_then(|sh| sh.used_range()) else { continue };
        if used.count() > cella_sql::MAX_CELLS as u64 {
            continue;
        }
        let text = format!("{}!{}:{}", name, used.start.a1(), used.end.a1());
        if let Ok(src) = source(s, name, &text, header) {
            sources.push(src);
        }
    }
    if let Some(map) = p.get("tables").and_then(Json::as_object) {
        for (name, range) in map {
            let Some(text) = range.as_str() else { continue };
            let src = source(s, name, text, header)?;
            sources.retain(|s| !s.name.eq_ignore_ascii_case(name));
            sources.push(src);
        }
    }
    let mut engine = cella_sql::Engine::in_memory().map_err(|e| bad(cmd, e.to_string()))?;
    for src in &sources {
        if src.rows.is_empty() {
            continue;
        }
        engine.load_rows(&src.name, &src.columns, &src.rows).map_err(|e| bad(cmd, format!("{}: {e}", src.name)))?;
    }
    let result = engine.query(&sql).map_err(|e| bad(cmd, e.to_string()))?;
    let (sheet, name) = result_sheet(s, &to)?;
    let columns = result.columns.clone();
    let rows = result.rows.clone();
    let width = columns.len();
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
    let mut out = json!({"sheet": name, "at": anchor.a1(), "rows": rows.len(), "columns": columns, "width": width});
    if let Some(name) = saved {
        out["saved"] = json!(name);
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
}
