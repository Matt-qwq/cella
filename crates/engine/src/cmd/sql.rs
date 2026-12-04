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
    vec![cmd!(
        "data.sqlQuery",
        "SQL",
        ["Data", "Data Tools"],
        None,
        "{sql, tables?: {name: range}, header?: bool = true, to?: sheet (created if missing), at?: \"A1\"} -> {sheet, at, rows, columns}",
        has_doc,
        sql_query
    )]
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
    Ok(json!({"sheet": name, "at": anchor.a1(), "rows": rows.len(), "columns": columns, "width": width}))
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
}
