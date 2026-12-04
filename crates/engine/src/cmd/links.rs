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
}
