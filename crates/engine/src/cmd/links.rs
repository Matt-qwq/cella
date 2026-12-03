//! External links: the workbooks a file's formulas point at.
//!
//! Cella keeps an external link as an unmodelled package part (`xl/externalLinks/externalLinkN.xml`
//! plus its relationships, carried through unchanged so a save never drops it). This module reads
//! the list back out — the same order the formulas' `[1]`, `[2]` prefixes index — and is the one
//! place that knows how a link is spelled inside the package.

use serde_json::{Value as Json, json};

use super::*;

pub fn specs() -> Vec<CommandSpec> {
    vec![cmd!(
        noundo "links.list",
        "Edit Links",
        ["Data", "Queries & Connections"],
        None,
        "{} → {links: [{index, file, path, sheets: [..]}]}",
        has_doc,
        list
    )]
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

/// Every external link the workbook carries, in file order.
pub fn links(wb: &cella_model::Workbook) -> Vec<ExternalLink> {
    let Some(preserved) = wb.preserved.as_ref() else { return Vec::new() };
    let mut out: Vec<ExternalLink> = Vec::new();
    for part in &preserved.parts {
        let name = part.name.replace('\\', "/");
        let lower = name.to_ascii_lowercase();
        if !lower.starts_with("xl/externallinks/") || !lower.ends_with(".xml") {
            continue;
        }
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
}
