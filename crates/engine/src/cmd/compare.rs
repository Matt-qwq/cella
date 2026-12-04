//! Comparing two ranges: the WPS "compare" button, in two shapes.
//!
//! Rows (two tables) matches whole rows and marks what only one side has, counting repeated rows by
//! how many times they occur; Cells walks two same-sized ranges row by row and marks the cells that
//! differ. Both read the values the grid shows and both mark with the red and green the
//! conditional-format presets already use, so a comparison reads like the rest of the product.

use cella_core::{RangeRef, Value, split_sheet};
use cella_model::Color;
use serde_json::{Value as Json, json};

use super::*;

/// The fill a row or cell only the left side has gets; the green is the other side's.
const ONLY_LEFT: (u8, u8, u8) = (0xFF, 0xC7, 0xCE);
const ONLY_RIGHT: (u8, u8, u8) = (0xC6, 0xEF, 0xCE);

pub fn specs() -> Vec<CommandSpec> {
    vec![cmd!(
        "data.compareRanges",
        "Compare Ranges",
        ["Data", "Data Tools"],
        None,
        "{left, right: ranges, mode?: rows|cells, mark?: bool = true, to?: sheet for a report} -> {mode, differing, onlyLeft, onlyRight, sheet?}",
        has_doc,
        compare
    )]
}

/// One area a parameter names: the sheet it lives on and the range on it.
fn area(s: &Session, text: &str, cmd: &str, key: &str) -> Result<(usize, RangeRef)> {
    let (named, body) = split_sheet(text);
    let d = s.doc()?;
    let sheet = match named {
        Some(name) => d.wb.sheet_index(&name).ok_or_else(|| bad(cmd, format!("{key} names no sheet: {name}")))?,
        None => d.wb.active_sheet,
    };
    let range = RangeRef::parse(body).ok_or_else(|| bad(cmd, format!("{key} is not a range: {text}")))?;
    Ok((sheet, range))
}

/// The values a range holds, row by row, as the grid shows them.
fn grid(s: &Session, sheet: usize, range: RangeRef, cmd: &str) -> Result<Vec<Vec<Value>>> {
    let sh = s.doc()?.wb.sheet(sheet).ok_or_else(|| bad(cmd, "no such sheet"))?;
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

/// Whether two values read as the same thing: numbers by value (100 and 100.0 agree), text exactly
/// (case and spaces matter), an error only with the same error, and an empty cell with an empty one.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x == y,
        (Value::Text(x), Value::Text(y)) => x == y,
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::Error(x), Value::Error(y)) => x == y,
        (Value::Empty, Value::Empty) => true,
        _ => false,
    }
}

/// What a value contributes to a row's identity: the same spelling `same` uses.
fn token(v: &Value) -> String {
    match v {
        Value::Number(x) => format!("n{x}"),
        Value::Text(t) => format!("t{t}"),
        Value::Bool(x) => format!("b{x}"),
        Value::Error(e) => format!("e{}", e.as_str()),
        Value::Empty => "e".to_string(),
        other => format!("o{other:?}"),
    }
}

/// The cap on one side: 200 thousand cells reads in a moment and keeps a comparison from becoming a
/// minute-long block.
const LIMIT: u64 = 200_000;

fn compare(s: &mut Session, p: &Json) -> Result<Json> {
    let cmd = "data.compareRanges";
    let left_text = str_param(p, "left").ok_or_else(|| bad(cmd, "left names the first range"))?;
    let right_text = str_param(p, "right").ok_or_else(|| bad(cmd, "right names the second range"))?;
    let (left_sheet, left_range) = area(s, left_text, cmd, "left")?;
    let (right_sheet, right_range) = area(s, right_text, cmd, "right")?;
    let mode = str_param(p, "mode").unwrap_or("rows").to_string();
    let mark = bool_param(p, "mark").unwrap_or(true);
    let report = str_param(p, "to").map(str::to_string);
    if left_range.count() > LIMIT {
        return Err(bad(cmd, format!("the first range is over {LIMIT} cells; compare a smaller one")));
    }
    if right_range.count() > LIMIT {
        return Err(bad(cmd, format!("the second range is over {LIMIT} cells; compare a smaller one")));
    }
    match mode.as_str() {
        "cells" => compare_cells(s, left_sheet, left_range, right_sheet, right_range, mark),
        "rows" => compare_rows(s, left_sheet, left_range, right_sheet, right_range, mark, report),
        other => Err(bad(cmd, format!("mode is rows or cells, not {other}"))),
    }
}

/// Two cells at a time: what differs, marked on the first range.
fn compare_cells(s: &mut Session, left: usize, lr: RangeRef, right: usize, rr: RangeRef, mark: bool) -> Result<Json> {
    let cmd = "data.compareRanges";
    if lr.height() != rr.height() || lr.width() != rr.width() {
        return Err(bad(
            cmd,
            format!("the two ranges must be the same shape: {}x{} against {}x{}", lr.height(), lr.width(), rr.height(), rr.width()),
        ));
    }
    let lhs = grid(s, left, lr, cmd)?;
    let rhs = grid(s, right, rr, cmd)?;
    let mut differing = Vec::new();
    for (dr, (a, b)) in lhs.iter().zip(rhs.iter()).enumerate() {
        for (dc, (x, y)) in a.iter().zip(b.iter()).enumerate() {
            if !same(x, y) {
                differing.push(cella_core::CellRef { row: lr.start.row + dr as u32, col: lr.start.col + dc as u32 });
            }
        }
    }
    if mark && !differing.is_empty() {
        edit(s, |cx| {
            let style = cx.wb.styles.intern(cella_model::Style {
                fill: cella_model::Fill::solid(Color::rgb(ONLY_LEFT.0, ONLY_LEFT.1, ONLY_LEFT.2)),
                ..Default::default()
            });
            for at in &differing {
                let sh = cx.sheet_mut(left)?;
                sh.set_style(*at, style);
                cx.touch(left, *at);
            }
            Ok(Json::Null)
        })?;
    }
    Ok(
        json!({"mode": "cells", "differing": differing.len(), "onlyLeft": 0, "onlyRight": 0, "cells": differing.iter().map(|c| c.a1()).collect::<Vec<_>>()}),
    )
}

/// Two tables: the rows only one side has, counted by how many times they occur.
fn compare_rows(s: &mut Session, left: usize, lr: RangeRef, right: usize, rr: RangeRef, mark: bool, report: Option<String>) -> Result<Json> {
    let cmd = "data.compareRanges";
    let lhs = grid(s, left, lr, cmd)?;
    let rhs = grid(s, right, rr, cmd)?;
    let key = |row: &Vec<Value>| row.iter().map(token).collect::<Vec<_>>().join("\u{1f}");
    let mut have: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for row in &rhs {
        *have.entry(key(row)).or_insert(0) += 1;
    }
    let mut only_left: Vec<usize> = Vec::new();
    for (i, row) in lhs.iter().enumerate() {
        let k = key(row);
        match have.get_mut(&k) {
            Some(n) if *n > 0 => *n -= 1,
            _ => only_left.push(i),
        }
    }
    let mut have: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for row in &lhs {
        *have.entry(key(row)).or_insert(0) += 1;
    }
    let mut only_right: Vec<usize> = Vec::new();
    for (i, row) in rhs.iter().enumerate() {
        let k = key(row);
        match have.get_mut(&k) {
            Some(n) if *n > 0 => *n -= 1,
            _ => only_right.push(i),
        }
    }
    if mark {
        edit(s, |cx| {
            let (r_style, g_style) = {
                let tables = &mut cx.wb.styles;
                (
                    tables.intern(cella_model::Style {
                        fill: cella_model::Fill::solid(Color::rgb(ONLY_LEFT.0, ONLY_LEFT.1, ONLY_LEFT.2)),
                        ..Default::default()
                    }),
                    tables.intern(cella_model::Style {
                        fill: cella_model::Fill::solid(Color::rgb(ONLY_RIGHT.0, ONLY_RIGHT.1, ONLY_RIGHT.2)),
                        ..Default::default()
                    }),
                )
            };
            for (sheet, range, rows, style) in [(left, lr, &only_left, r_style), (right, rr, &only_right, g_style)] {
                for i in rows {
                    let row = range.start.row + *i as u32;
                    for col in range.start.col..=range.end.col {
                        let at = cella_core::CellRef { row, col };
                        let sh = cx.sheet_mut(sheet)?;
                        sh.set_style(at, style);
                        cx.touch(sheet, at);
                    }
                }
            }
            Ok(Json::Null)
        })?;
    }
    let sheet = match report {
        Some(name) => Some(write_report(s, &name, lr, &lhs, &only_left, &rhs, &only_right)?),
        None => None,
    };
    Ok(
        json!({"mode": "rows", "differing": only_left.len() + only_right.len(), "onlyLeft": only_left.len(), "onlyRight": only_right.len(), "sheet": sheet}),
    )
}

/// A sheet listing the rows only one side has, the left's first, each with its side named.
fn write_report(
    s: &mut Session,
    name: &str,
    lr: RangeRef,
    lhs: &[Vec<Value>],
    only_left: &[usize],
    rhs: &[Vec<Value>],
    only_right: &[usize],
) -> Result<String> {
    // The caller's name picks the report sheet; a workbook that already has it gets the next one.
    let name = {
        let wb = &s.doc()?.wb;
        let wanted = name.trim();
        if wanted.is_empty() || wb.sheet_index(wanted).is_some() { wb.next_sheet_name() } else { wanted.to_string() }
    };
    let mut rows: Vec<Vec<Value>> = Vec::new();
    let mut header = vec![Value::Text("Side".into())];
    for c in 0..lr.width() {
        header.push(Value::Text(cella_core::col_to_letters(c).into()));
    }
    rows.push(header);
    for (side, rows_in, src) in [("Left", only_left, lhs), ("Right", only_right, rhs)] {
        for i in rows_in {
            let mut row = vec![Value::Text(side.into())];
            if let Some(values) = src.get(*i) {
                row.extend(values.iter().cloned());
            }
            rows.push(row);
        }
    }
    edit(s, |cx| {
        let at = cx.wb.sheets.len();
        cx.wb.sheets.push(std::sync::Arc::new(cella_model::Sheet::new(name.clone())));
        let sh = cx.sheet_mut(at)?;
        for (r, row) in rows.iter().enumerate() {
            for (c, value) in row.iter().enumerate() {
                sh.set_cell(cella_core::CellRef { row: r as u32, col: c as u32 }, cella_model::Cell { value: value.clone(), ..Default::default() });
            }
        }
        cx.structural = true;
        Ok(())
    })?;
    Ok(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fill(s: &mut Session, range: &str, rows: &[&[&str]]) {
        let values: Vec<serde_json::Value> = rows.iter().map(|r| r.iter().map(|v| json!(v)).collect::<Vec<_>>().into()).collect();
        s.execute("range.setValues", json!({"range": range, "values": values})).unwrap();
    }

    /// Whether the cell at `at` carries a non-default style (the comparison's mark).
    fn filled(s: &Session, sheet: usize, at: &str) -> bool {
        let c = cella_core::CellRef::parse(at).unwrap();
        let wb = &s.doc().unwrap().wb;
        let sh = wb.sheet(sheet).unwrap();
        sh.style_id(c) != cella_model::StyleId::default()
    }

    #[test]
    fn two_tables_report_the_rows_only_one_side_has() {
        let mut s = Session::new();
        s.new_workbook();
        fill(&mut s, "A1:B3", &[&["a", "1"], &["b", "2"], &["c", "3"]]);
        fill(&mut s, "D1:E3", &[&["b", "2"], &["c", "3"], &["d", "4"]]);
        let r = s.execute("data.compareRanges", json!({"left": "A1:B3", "right": "D1:E3"})).unwrap();
        assert_eq!(r["onlyLeft"], json!(1), "only row a is the left's alone: {r}");
        assert_eq!(r["onlyRight"], json!(1), "only row d is the right's alone: {r}");
        assert_eq!(r["differing"], json!(2));
        assert!(filled(&s, 0, "A1"), "the left-only row is marked");
        assert!(!filled(&s, 0, "A2"), "a shared row is not");
        assert!(filled(&s, 0, "D3"), "the right-only row is marked");
    }

    #[test]
    fn repeated_rows_are_counted_not_collapsed() {
        let mut s = Session::new();
        s.new_workbook();
        fill(&mut s, "A1:A3", &[&["a"], &["a"], &["b"]]);
        fill(&mut s, "C1:C2", &[&["a"], &["b"]]);
        let r = s.execute("data.compareRanges", json!({"left": "A1:A3", "right": "C1:C2"})).unwrap();
        assert_eq!(r["onlyLeft"], json!(1), "the second a is one row more than the right has: {r}");
        assert_eq!(r["onlyRight"], json!(0));
    }

    #[test]
    fn a_report_sheet_lists_the_rows_with_their_side() {
        let mut s = Session::new();
        s.new_workbook();
        fill(&mut s, "A1:A2", &[&["a"], &["b"]]);
        fill(&mut s, "C1:C2", &[&["b"], &["c"]]);
        let r = s.execute("data.compareRanges", json!({"left": "A1:A2", "right": "C1:C2", "to": "Differences"})).unwrap();
        let name = r["sheet"].as_str().unwrap_or_default().to_string();
        assert!(!name.is_empty(), "a report sheet is named: {r}");
        let head = s.execute("cell.get", json!({"sheet": name, "cell": "A1"})).unwrap();
        assert_eq!(head["value"], json!("Side"));
        let first = s.execute("cell.get", json!({"sheet": name, "cell": "A2"})).unwrap();
        assert_eq!(first["value"], json!("Left"), "the left-only row comes first");
        let last = s.execute("cell.get", json!({"sheet": name, "cell": "A3"})).unwrap();
        assert_eq!(last["value"], json!("Right"));
    }

    #[test]
    fn two_ranges_of_cells_mark_what_differs() {
        let mut s = Session::new();
        s.new_workbook();
        fill(&mut s, "A1:B2", &[&["100", "x"], &["y", "z"]]);
        fill(&mut s, "D1:E2", &[&["100.0", "x"], &["y", "Z"]]);
        let r = s.execute("data.compareRanges", json!({"left": "A1:B2", "right": "D1:E2", "mode": "cells"})).unwrap();
        assert_eq!(r["differing"], json!(1), "100 and 100.0 agree while z and Z do not: {r}");
        assert_eq!(r["cells"], json!(["B2"]));
        assert!(filled(&s, 0, "B2"));
        assert!(!filled(&s, 0, "A1"));
    }

    #[test]
    fn cells_mode_needs_two_ranges_of_one_shape() {
        let mut s = Session::new();
        s.new_workbook();
        fill(&mut s, "A1:B2", &[&["1", "2"], &["3", "4"]]);
        fill(&mut s, "D1:D4", &[&["1"], &["2"], &["3"], &["4"]]);
        let e = s.execute("data.compareRanges", json!({"left": "A1:B2", "right": "D1:D4", "mode": "cells"})).unwrap_err();
        assert!(e.to_string().contains("same shape"), "{e}");
    }

    #[test]
    fn the_arguments_are_checked() {
        let mut s = Session::new();
        s.new_workbook();
        assert!(s.execute("data.compareRanges", json!({"right": "C1:C2"})).is_err(), "left is required");
        assert!(s.execute("data.compareRanges", json!({"left": "A1:A2"})).is_err(), "right is required");
        assert!(s.execute("data.compareRanges", json!({"left": "nope", "right": "C1:C2"})).is_err(), "a range is required");
        assert!(s.execute("data.compareRanges", json!({"left": "A1:A2", "right": "C1:C2", "mode": "sideways"})).is_err());
        assert!(s.execute("data.compareRanges", json!({"left": "Sheet9!A1:A2", "right": "C1:C2"})).is_err(), "the sheet must exist");
    }
}
