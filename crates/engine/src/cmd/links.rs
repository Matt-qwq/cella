//! External links: the workbooks a file's formulas point at.
//!
//! Cella keeps an external link as an unmodelled package part (`xl/externalLinks/externalLinkN.xml`
//! plus its relationships, carried through unchanged so a save never drops it). This module reads
//! the list back out — the same order the formulas' `[1]`, `[2]` prefixes index — and is the one
//! place that knows how a link is spelled inside the package.

use serde_json::{Value as Json, json};

use super::*;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(
            noundo "links.list",
            "Edit Links",
            ["Data", "Queries & Connections"],
            None,
            "{} → {links: [{index, file, path, sheets: [..]}]}",
            has_doc,
            list
        ),
        cmd!(
            "links.setSource",
            "Change Source",
            ["Data", "Queries & Connections"],
            None,
            "{index: 1-based, path: the workbook to point the link at} → the link now names it; the formulas and the linked sheets are untouched",
            has_doc,
            set_source
        ),
        cmd!(
            "links.breakLink",
            "Break Link",
            ["Data", "Queries & Connections"],
            None,
            "{index: 1-based} → {index, cells}: every reference to it becomes its cached value, the link leaves the file, and the links after it move down one number",
            has_doc,
            break_link
        ),
    ]
}

/// One external link as the dialog shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExternalLink {
    /// What `[n]` in a formula means (1-based, file order).
    pub index: usize,
    /// The source workbook's file name, as the path ends.
    pub file: String,
    /// The whole target: a path on disk (absolute or relative to the workbook's folder).
    pub path: String,
    /// The sheet names the link defines, which are what a formula's `[n]Sheet` part names.
    pub sheets: Vec<String>,
}

/// Whether a kept part is an external link, by its part name.
fn is_link_part(name: &str) -> bool {
    let lower = name.replace('\\', "/").to_ascii_lowercase();
    lower.starts_with("xl/externallinks/") && lower.ends_with(".xml")
}

/// Every external link the workbook carries, in file order.
pub fn links(wb: &cella_model::Workbook) -> Vec<ExternalLink> {
    let Some(preserved) = wb.preserved.as_ref() else { return Vec::new() };
    let mut out: Vec<ExternalLink> = Vec::new();
    for part in preserved.parts.iter().filter(|p| is_link_part(&p.name)) {
        // The target lives in the part's own relationships (`externalLinkPath`).
        let path = part.rels.iter().find(|r| r.external && r.rel_type.ends_with("/externalLinkPath")).map(|r| r.target.clone()).unwrap_or_default();
        let xml = String::from_utf8_lossy(&part.data);
        let sheets = sheet_names(&xml);
        let file = path.rsplit(['/', '\\']).next().unwrap_or(path.as_str()).to_string();
        out.push(ExternalLink { index: out.len() + 1, file, path, sheets });
    }
    out
}

/// The `<sheetName val="…"/>` entries of an externalLink part, in order.
fn sheet_names(xml: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(at) = rest.find("<sheetName ") {
        rest = &rest[at + "<sheetName ".len()..];
        let Some(quote) = rest.find("val=\"") else { continue };
        let tail = &rest[quote + 5..];
        let Some(end) = tail.find('"') else { break };
        out.push(tail[..end].to_string());
        rest = &tail[end..];
    }
    out
}

fn list(s: &mut Session, _: &Json) -> Result<Json> {
    let wb = &s.doc()?.wb;
    let links: Vec<Json> = links(wb).into_iter().map(|l| json!({"index": l.index, "file": l.file, "path": l.path, "sheets": l.sheets})).collect();
    Ok(json!({"links": links}))
}

/// Point a link at a different workbook. The part, its cached sheet names and the link order are
/// untouched: only the target in the part's own relationship changes, which is what a formula's
/// `[n]` prefix resolves through.
fn set_source(s: &mut Session, p: &Json) -> Result<Json> {
    let index = match p.get("index").and_then(Json::as_u64) {
        Some(n) if n >= 1 => n as usize,
        _ => return Err(bad("links.setSource", "index names the link to change (1 is the first, as links.list numbers them)")),
    };
    let path = str_param(p, "path")
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .ok_or_else(|| bad("links.setSource", "path names the workbook to point the link at"))?
        .to_string();
    if path.chars().any(char::is_control) {
        return Err(bad("links.setSource", "a path cannot hold control characters"));
    }
    if path.len() > 4096 {
        return Err(bad("links.setSource", "a path that long is not a path"));
    }
    let mut carried = 0usize;
    edit(s, |cx| {
        let Some(preserved) = cx.wb.preserved.as_mut() else { return Err(bad("links.setSource", "this workbook carries no links")) };
        let preserved = std::sync::Arc::make_mut(preserved);
        let mut seen = 0usize;
        let mut at = None;
        for (i, part) in preserved.parts.iter().enumerate() {
            if !is_link_part(&part.name) {
                continue;
            }
            seen += 1;
            if seen == index {
                at = Some(i);
                break;
            }
        }
        carried = seen;
        let Some(at) = at else { return Err(bad("links.setSource", format!("there is no link [{index}]: this workbook carries {seen}"))) };
        let Some(part) = preserved.parts.get_mut(at) else { return Err(bad("links.setSource", format!("link [{index}] has no part"))) };
        let Some(rel) = part.rels.iter_mut().find(|r| r.external && r.rel_type.ends_with("/externalLinkPath")) else {
            return Err(bad("links.setSource", format!("link [{index}] has no target to change")));
        };
        rel.target = path.clone();
        Ok(Json::Null)
    })
    .map_err(|e| if carried == 0 { bad("links.setSource", "this workbook carries no links") } else { e })?;
    Ok(json!({"index": index, "path": path}))
}

/// A link's cached values, which is what breaking it substitutes: the <sheetDataSet> of the part.
struct Cache {
    /// The sheet names the link defines, in sheetId order.
    sheets: Vec<String>,
    /// Values by (sheet, "A1"-style reference).
    values: Vec<((usize, String), CachedValue)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum CachedValue {
    Text(String),
    Literal(String),
}

/// Read the link at `index` (1-based) out of the preserved parts a workbook carries.
fn cache_of(preserved: &cella_model::preserved::Preserved, index: usize) -> Option<Cache> {
    let part = preserved.parts.iter().filter(|p| is_link_part(&p.name)).nth(index.checked_sub(1)?)?;
    let xml = String::from_utf8_lossy(&part.data).to_string();
    let sheets = sheet_names(&xml);
    let mut values = Vec::new();
    let mut rest = xml.as_str();
    while let Some(at) = rest.find("<sheetData ") {
        rest = &rest[at + 12..];
        let Some(end) = rest.find('>') else { break };
        let attrs = rest[..end].to_string();
        let sheet_id = attr_u32(&attrs, "sheetId").unwrap_or(0) as usize;
        rest = &rest[end + 1..];
        let close = rest.find("</sheetData>").unwrap_or(rest.len());
        for (cell_ref, kind, v) in cell_values(&rest[..close]) {
            let value = match kind.as_str() {
                "s" | "str" => CachedValue::Text(v),
                _ => CachedValue::Literal(v),
            };
            values.push(((sheet_id, cell_ref), value));
        }
        rest = &rest[close..];
        if rest.starts_with("</sheetData>") {
            rest = &rest[12..];
        }
    }
    Some(Cache { sheets, values })
}

fn attr_u32(attrs: &str, key: &str) -> Option<u32> {
    attr_str(attrs, key)?.parse().ok()
}

/// Every cell of one sheet's cache: (reference, type attribute, value).
fn cell_values(body: &str) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    let mut rest = body;
    while let Some(at) = rest.find("<cell ") {
        rest = &rest[at + 6..];
        let Some(end) = rest.find('>') else { break };
        let attrs = rest[..end].to_string();
        rest = &rest[end + 1..];
        let close = rest.find("</cell>").unwrap_or(rest.len());
        let inner = &rest[..close];
        if let Some(v_at) = inner.find("<v>") {
            let tail = &inner[v_at + 3..];
            if let Some(v_end) = tail.find("</v>") {
                out.push((
                    attr_str(&attrs, "r").unwrap_or_default().to_ascii_uppercase(),
                    attr_str(&attrs, "t").unwrap_or_default(),
                    tail[..v_end].to_string(),
                ));
            }
        }
        rest = &rest[close..];
        if rest.starts_with("</cell>") {
            rest = &rest[7..];
        }
    }
    out
}

fn attr_str(attrs: &str, key: &str) -> Option<String> {
    let at = attrs.find(&format!("{key}=\""))?;
    let tail = &attrs[at + key.len() + 2..];
    let end = tail.find('"')?;
    Some(tail[..end].to_string())
}

/// The literal a cached value becomes in a formula: a number as it stands, text quoted and doubled.
fn literal(value: &CachedValue) -> String {
    match value {
        CachedValue::Literal(v) => v.clone(),
        CachedValue::Text(t) => format!("\"{}\"", t.replace('"', "\"\"")),
    }
}

/// Rewrite one formula's external references: the ones that name `broken` become their cached
/// values (or `#REF!` where the cache has none), and the links numbered after it move down one.
///
/// The formula text is canonical (the printer quoted the sheet name when it had to), so the forms a
/// reference takes are `'[1]Sheet 1'!A1` and `[1]Sheet1!A1`. Returns the new text and, when the whole
/// formula was one reference to the broken link, the value it became.
fn rewrite_refs(text: &str, broken: usize, cache: &Cache) -> (String, Option<String>) {
    let text = text.strip_prefix('=').unwrap_or(text);
    let mut out = String::with_capacity(text.len());
    let mut i = 0usize;
    let mut only = Vec::new();
    while let Some(rel) = text[i..].find('[') {
        let j = i + rel;
        let quoted = j > 0 && text.as_bytes().get(j - 1) == Some(&b'\'');
        let start = if quoted { j - 1 } else { j };
        let digits: String = text[j + 1..].chars().take_while(char::is_ascii_digit).collect();
        if digits.is_empty() || !text[j + 1 + digits.len()..].starts_with(']') {
            out.push_str(&text[i..j + 1]);
            i = j + 1;
            continue;
        }
        let Ok(n) = digits.parse::<usize>() else {
            out.push_str(&text[i..j + 1]);
            i = j + 1;
            continue;
        };
        let name_at = j + 2 + digits.len();
        let (sheet, bang) = if quoted {
            match text[name_at..].find('\'') {
                Some(q) if text[name_at + q + 1..].starts_with('!') => (text[name_at..name_at + q].to_string(), name_at + q + 1),
                _ => {
                    out.push_str(&text[i..j + 1]);
                    i = j + 1;
                    continue;
                }
            }
        } else {
            match text[name_at..].find('!') {
                Some(b) => (text[name_at..name_at + b].to_string(), name_at + b),
                None => {
                    out.push_str(&text[i..j + 1]);
                    i = j + 1;
                    continue;
                }
            }
        };
        let ref_at = bang + 1;
        let ref_len = text[ref_at..].chars().take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '$' | ':')).count();
        if ref_len == 0 {
            out.push_str(&text[i..j + 1]);
            i = j + 1;
            continue;
        }
        let cell_ref = &text[ref_at..ref_at + ref_len];
        let end = ref_at + ref_len;
        out.push_str(&text[i..start]);
        if n == broken {
            let value = cache
                .sheets
                .iter()
                .position(|s| s.eq_ignore_ascii_case(&sheet))
                .and_then(|k| cache.values.iter().find(|((si, c), _)| *si == k && c.eq_ignore_ascii_case(cell_ref)).map(|(_, v)| v));
            let replacement = match value {
                Some(v) if !cell_ref.contains(':') => literal(v),
                _ => "#REF!".to_string(),
            };
            let only_this = text[..start].trim().is_empty() && text[end..].trim().is_empty();
            if only_this {
                only.push(replacement.clone());
            }
            out.push_str(&replacement);
        } else if n > broken {
            out.push('[');
            out.push_str(&(n - 1).to_string());
            out.push(']');
            out.push_str(&text[name_at..end]);
        } else {
            out.push_str(&text[start..end]);
        }
        i = end;
    }
    out.push_str(&text[i..]);
    (out, if only.len() == 1 { only.pop() } else { None })
}

/// Break a link: every formula that names it gets the cached value in place of the reference, the
/// link's part leaves the package, and the links numbered after it move down one so `[n]` still
/// names what it named.
fn break_link(s: &mut Session, p: &Json) -> Result<Json> {
    let index = match p.get("index").and_then(Json::as_u64) {
        Some(n) if n >= 1 => n as usize,
        _ => return Err(bad("links.breakLink", "index names the link to break (1 is the first, as links.list numbers them)")),
    };
    let wb = &s.doc()?.wb;
    let Some(preserved) = wb.preserved.as_ref() else { return Err(bad("links.breakLink", "this workbook carries no links")) };
    let total = preserved.parts.iter().filter(|p| is_link_part(&p.name)).count();
    let Some(cache) = cache_of(preserved, index) else {
        return Err(bad("links.breakLink", format!("there is no link [{index}]: this workbook carries {total}")));
    };
    let part_name = preserved.parts.iter().filter(|p| is_link_part(&p.name)).nth(index - 1).map(|p| p.name.clone()).unwrap_or_default();
    let solved = std::cell::Cell::new(0usize);
    edit(s, |cx| {
        // 1. The cells: every formula that mentions a link prefix.
        let sheets = cx.wb.sheets.len();
        for si in 0..sheets {
            let marked: Vec<cella_core::CellRef> = {
                let sh = cx.wb.sheet(si).ok_or_else(|| bad("links.breakLink", "no such sheet"))?;
                sh.cells
                    .iter()
                    .filter(|(at, cell)| cell.formula.as_ref().is_some_and(|f| f.text_at(*at).is_some_and(|t| t.contains('['))))
                    .map(|(at, _)| at)
                    .collect()
            };
            if marked.is_empty() {
                continue;
            }
            let mut shapes = cella_formula::ShapeTable::default();
            for at in marked {
                let (text, style) = {
                    let sh = cx.wb.sheet(si).ok_or_else(|| bad("links.breakLink", "no such sheet"))?;
                    let Some(cell) = sh.cell(at) else { continue };
                    (cell.formula.as_ref().and_then(|f| f.text_at(at)), cell.style)
                };
                let Some(text) = text else { continue };
                let (rewritten, only) = rewrite_refs(&text, index, &cache);
                if rewritten == text {
                    continue;
                }
                let sh = cx.sheet_mut(si)?;
                let Some(cell) = sh.cell(at) else { continue };
                let mut cell = cell.clone();
                match only {
                    Some(value) => {
                        cell.formula = None;
                        cell.value = parse_literal(&value);
                    }
                    None => {
                        let body = rewritten.strip_prefix('=').unwrap_or(&rewritten);
                        cell.formula = Some(std::sync::Arc::new(cella_model::Formula::new_at(&format!("={body}"), at, &mut shapes, false)));
                        cell.value = cella_core::Value::Empty;
                    }
                }
                cell.style = style;
                sh.set_cell(at, cell);
                cx.touch(si, at);
                solved.set(solved.get() + 1);
            }
        }
        // 2. The package: the part, its relationship and its <externalReferences> entry.
        if let Some(preserved) = cx.wb.preserved.as_mut() {
            let preserved = std::sync::Arc::make_mut(preserved);
            preserved.parts.retain(|part| part.name != part_name);
            let dropped: Vec<String> = preserved.rels.iter().filter(|r| r.target == part_name).map(|r| r.id.clone()).collect();
            preserved.rels.retain(|r| r.target != part_name);
            for id in &dropped {
                let entry = format!("<externalReference r:id=\"{id}\"/>");
                let element = preserved.elements.iter_mut().find(|e| e.slot == "externalReferences");
                if let Some(element) = element {
                    element.xml = element.xml.replace(&entry, "");
                    if !element.xml.contains("<externalReference ") {
                        element.xml.clear();
                    }
                }
            }
            preserved.elements.retain(|e| !(e.slot == "externalReferences" && e.xml.is_empty()));
        }
        Ok(Json::Null)
    })?;
    Ok(json!({"index": index, "cells": solved.get()}))
}

/// A literal the rewriter produced, as a value: a quoted string, TRUE/FALSE, an error, a number.
fn parse_literal(text: &str) -> cella_core::Value {
    use cella_core::Value;
    let t = text.trim();
    if t.len() >= 2 && t.starts_with('"') && t.ends_with('"') {
        return Value::Text(t[1..t.len() - 1].replace("\"\"", "\"").into());
    }
    match t {
        "TRUE" => return Value::Bool(true),
        "FALSE" => return Value::Bool(false),
        _ => {}
    }
    if let Some(err) = cella_core::CellError::ALL.iter().find(|e| e.as_str() == t) {
        return Value::Error(*err);
    }
    t.parse::<f64>().map(Value::Number).unwrap_or_else(|_| Value::Text(t.into()))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use cella_model::preserved::{Preserved, PreservedPart, PreservedRel};

    use super::*;

    fn part(target: &str, sheet: &str) -> PreservedPart {
        let xml = format!("<sheetNames><sheetName val=\"{sheet}\"/></sheetNames>");
        PreservedPart {
            name: "xl/externalLinks/externalLink1.xml".into(),
            content_type: "application/vnd.openxmlformats-officedocument.spreadsheetml.externalLink+xml".into(),
            data: Arc::from(xml.into_bytes()),
            rels: vec![PreservedRel {
                id: "rId1".into(),
                rel_type: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/externalLinkPath".into(),
                target: target.into(),
                external: true,
            }],
        }
    }

    fn with_links(parts: Vec<PreservedPart>) -> cella_model::Workbook {
        cella_model::Workbook { preserved: Some(Arc::new(Preserved { parts, ..Default::default() })), ..Default::default() }
    }

    #[test]
    fn the_list_is_the_order_the_formulas_number() {
        let mut second = part("../2026/prices.xlsx", "Data");
        second.name = "xl/externalLinks/externalLink2.xml".into();
        let wb = with_links(vec![part("budget.xlsx", "Q1"), second]);
        let links = links(&wb);
        assert_eq!(links.len(), 2);
        assert_eq!(links[0].index, 1);
        assert_eq!(links[0].file, "budget.xlsx");
        assert_eq!(links[0].sheets, vec!["Q1".to_string()]);
        assert_eq!(links[1].index, 2);
        assert_eq!(links[1].file, "prices.xlsx");
        assert_eq!(links[1].path, "../2026/prices.xlsx");
        assert_eq!(links[1].sheets, vec!["Data".to_string()], "the second link is [2]");
    }

    #[test]
    fn a_part_that_is_not_a_link_is_ignored() {
        let mut other = part("x.xlsx", "Sheet1");
        other.name = "xl/connections.xml".into();
        let wb = with_links(vec![part("budget.xlsx", "Q1"), other]);
        assert_eq!(links(&wb).len(), 1);
    }

    #[test]
    fn a_workbook_without_links_says_so() {
        let mut s = Session::new();
        s.new_workbook();
        let r = s.execute("links.list", json!({})).unwrap();
        assert_eq!(r["links"], json!([]));
    }

    /// Changing a source rewrites the target in the part's own relationship, and nothing else: the
    /// order the formulas number stays, and the list reads the new path back.
    #[test]
    fn a_source_change_rewrites_the_target_and_keeps_the_order() {
        let mut s = Session::new();
        s.new_workbook();
        // Build the workbook with two links through the model, the way a file arrives.
        let mut second = part("../2026/prices.xlsx", "Data");
        second.name = "xl/externalLinks/externalLink2.xml".into();
        let preserved = Preserved { parts: vec![part("budget.xlsx", "Q1"), second], ..Default::default() };
        let wb = cella_model::Workbook { preserved: Some(Arc::new(preserved)), ..Default::default() };
        *std::sync::Arc::make_mut(&mut s.doc_mut().unwrap().wb) = wb;
        let r = s.execute("links.setSource", json!({"index": 2, "path": "//share/finance/prices.xlsx"})).unwrap();
        assert_eq!(r["index"], json!(2));
        let listed = s.execute("links.list", json!({})).unwrap();
        let links = listed["links"].as_array().cloned().unwrap_or_default();
        assert_eq!(links.len(), 2);
        assert_eq!(links[0]["path"], json!("budget.xlsx"), "the other link is untouched");
        assert_eq!(links[1]["path"], json!("//share/finance/prices.xlsx"));
        assert_eq!(links[1]["file"], json!("prices.xlsx"));
        assert_eq!(links[1]["sheets"], json!(["Data"]), "the linked sheet names survive a source change");
    }

    #[test]
    fn a_source_change_is_undoable_and_checks_its_arguments() {
        let mut s = Session::new();
        s.new_workbook();
        let wb = cella_model::Workbook {
            preserved: Some(Arc::new(Preserved { parts: vec![part("old.xlsx", "S1")], ..Default::default() })),
            ..Default::default()
        };
        *std::sync::Arc::make_mut(&mut s.doc_mut().unwrap().wb) = wb;
        s.execute("links.setSource", json!({"index": 1, "path": "new.xlsx"})).unwrap();
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(s.execute("links.list", json!({})).unwrap()["links"][0]["path"], json!("old.xlsx"));
        assert!(s.execute("links.setSource", json!({"index": 0, "path": "x.xlsx"})).is_err(), "the list is 1-based");
        assert!(s.execute("links.setSource", json!({"index": 9, "path": "x.xlsx"})).is_err(), "there is no ninth link");
        assert!(s.execute("links.setSource", json!({"index": 1, "path": "  "})).is_err(), "an empty path is not a source");
        assert!(s.execute("links.setSource", json!({"index": 1})).is_err(), "the path is required");
    }

    /// A link part whose cache has A1 = 10 and B2 = "hello", plus a sheet name.
    fn link_part_with_cache(name: &str, target: &str, sheet: &str) -> PreservedPart {
        let xml = format!(
            "<externalLink><externalBook r:id=\"rId1\"><sheetNames><sheetName val=\"{sheet}\"/></sheetNames><sheetDataSet><sheetData sheetId=\"0\"><row r=\"1\"><cell r=\"A1\"><v>10</v></cell></row><row r=\"2\"><cell r=\"B2\" t=\"str\"><v>hello</v></cell></row></sheetData></sheetDataSet></externalBook></externalLink>"
        );
        let mut part = part(target, sheet);
        part.name = format!("xl/externalLinks/{name}.xml");
        part.data = Arc::from(xml.into_bytes());
        part
    }

    fn with_two_links() -> Session {
        let mut s = Session::new();
        s.new_workbook();
        let preserved = Preserved {
            parts: vec![
                link_part_with_cache("externalLink1", "budget.xlsx", "Sheet1"),
                link_part_with_cache("externalLink2", "prices.xlsx", "Other"),
            ],
            ..Default::default()
        };
        let wb = cella_model::Workbook { preserved: Some(Arc::new(preserved)), ..Default::default() };
        *std::sync::Arc::make_mut(&mut s.doc_mut().unwrap().wb) = wb;
        s
    }

    /// A formula only a file can hold: the parser refuses an external reference, so a cell that
    /// names another workbook keeps its text without a tree, exactly as a read-in file leaves it.
    fn set_formula_text(s: &mut Session, at: &str, text: &str) {
        let c = cella_core::CellRef::parse(at).unwrap();
        let sh = std::sync::Arc::make_mut(&mut s.doc_mut().unwrap().wb).sheet_mut(0).unwrap();
        let mut cell = sh.cell(c).unwrap_or_default();
        cell.formula = Some(std::sync::Arc::new(cella_model::Formula::from_text(text)));
        cell.value = cella_core::Value::Empty;
        sh.set_cell(c, cell);
    }

    #[test]
    fn breaking_a_link_replaces_its_references_with_the_cached_values() {
        let mut s = with_two_links();
        set_formula_text(&mut s, "A1", "=[1]Sheet1!A1");
        set_formula_text(&mut s, "A2", "=[1]Sheet1!A1+1");
        set_formula_text(&mut s, "A3", "=[1]Sheet1!Z9");
        set_formula_text(&mut s, "B1", "=[1]Sheet1!B2");
        let r = s.execute("links.breakLink", json!({"index": 1})).unwrap();
        assert_eq!(r["index"], json!(1));
        // A whole formula that was one reference becomes its value.
        assert_eq!(s.execute("cell.get", json!({"cell": "A1"})).unwrap()["value"], json!(10.0));
        assert!(s.execute("cell.get", json!({"cell": "A1"})).unwrap()["formula"].is_null(), "no formula is left behind");
        assert_eq!(s.execute("cell.get", json!({"cell": "B1"})).unwrap()["value"], json!("hello"));
        // A mixed formula keeps its shape, with the value in place of the reference.
        assert_eq!(s.execute("cell.get", json!({"cell": "A2"})).unwrap()["value"], json!(11.0));
        // A reference the cache does not hold breaks to the error Excel writes.
        assert_eq!(s.execute("cell.get", json!({"cell": "A3"})).unwrap()["value"]["error"], json!("#REF!"));
    }

    #[test]
    fn the_link_leaves_the_package_and_the_later_links_move_down() {
        let mut s = with_two_links();
        set_formula_text(&mut s, "A1", "=[2]Other!A1");
        s.execute("links.breakLink", json!({"index": 1})).unwrap();
        let listed = s.execute("links.list", json!({})).unwrap();
        let links = listed["links"].as_array().cloned().unwrap_or_default();
        assert_eq!(links.len(), 1, "the broken link is gone from the package");
        assert_eq!(links[0]["path"], json!("prices.xlsx"));
        assert_eq!(links[0]["index"], json!(1), "the survivor is numbered 1 now");
        // The formula that named [2] now names [1]: the survivor took its place in the numbering.
        let text = s.execute("cell.get", json!({"cell": "A1"})).unwrap()["formula"].as_str().unwrap_or_default().to_string();
        assert!(text.contains("[1]Other"), "the formula was renumbered: {text}");
        assert!(!text.contains("[2]"), "nothing names [2] any more: {text}");
    }

    #[test]
    fn breaking_a_link_is_undoable() {
        let mut s = with_two_links();
        set_formula_text(&mut s, "A1", "=[1]Sheet1!A1");
        s.execute("links.breakLink", json!({"index": 1})).unwrap();
        assert_eq!(s.execute("links.list", json!({})).unwrap()["links"].as_array().map(Vec::len), Some(1));
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(s.execute("links.list", json!({})).unwrap()["links"].as_array().map(Vec::len), Some(2));
        assert!(s.execute("cell.get", json!({"cell": "A1"})).unwrap()["formula"].is_string(), "the formula comes back");
        assert!(s.execute("links.breakLink", json!({"index": 9})).is_err(), "there is no ninth link");
    }
}
