//! Regression: rich-text runs (inline strings and shared strings) and the hyperlink
//! `display` attribute survive an open + save, without bleeding between cells that
//! share a plain text, and without resurrecting runs on an edited cell.
//!
//! Fixture layout (sheet "Data"):
//! - A1: shared string 0 — rich runs: bold "sa" + plain "me" (plain text "same")
//! - A2: shared string 1 — plain "same" (same plain text, no runs: must not inherit A1's runs)
//! - A3: inline string runs: italic " in" + plain "line " (leading/trailing spaces)
//! - A4: shared string 2 — rich runs: italic "a & <b>" + plain " tail " (escaping + spaces)
//! - A2:B2/C2/D2 (row 2): hyperlinks — internal with/without display, external with/without.

use cella_core::{CellRef, Value};
use cella_model::Cell;

use super::minimal;
use crate::{read_xlsx, write_xlsx};

fn at(a: &str) -> CellRef {
    CellRef::parse(a).unwrap()
}

fn fixture() -> Vec<u8> {
    let sst = r#"<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="3" uniqueCount="3"><si><r><rPr><b/></rPr><t>sa</t></r><r><t>me</t></r></si><si><t>same</t></si><si><r><rPr><i/></rPr><t>a &amp; &lt;b&gt;</t></r><r><t xml:space="preserve"> tail </t></r></si></sst>"#;
    let body = r#"<sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c><c r="C1" t="inlineStr"><is><r><rPr><i/></rPr><t xml:space="preserve"> in</t></r><r><t xml:space="preserve">line </t></r></is></c><c r="D1" t="s"><v>2</v></c></row><row r="2"><c r="A2" t="inlineStr"><is><t>JumpLabel</t></is></c><c r="B2" t="inlineStr"><is><t>NoDisp</t></is></c><c r="C2" t="inlineStr"><is><t>ExtLabel</t></is></c><c r="D2" t="inlineStr"><is><t>ExtNoDisp</t></is></c></row></sheetData><hyperlinks><hyperlink ref="A2" location="'Data'!B2" display="JumpLabel" tooltip="tip1"/><hyperlink ref="B2" location="Data!B2"/><hyperlink ref="C2" r:id="rId1" display="ExtLabel" tooltip="tipE"/><hyperlink ref="D2" r:id="rId2"/></hyperlinks>"#;
    let sheet_rels = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="https://example.com/?a=1&amp;b=2" TargetMode="External"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="https://example.org/" TargetMode="External"/></Relationships>"#;
    let wb_rel = r#"<Relationship Id="rId9" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings" Target="sharedStrings.xml"/>"#;
    minimal(body, &[("xl/worksheets/_rels/sheet1.xml.rels", sheet_rels), ("xl/sharedStrings.xml", sst)], wb_rel, "")
}

/// (text, bold, italic) per run of a string item element (`<si>` or `<is>`).
fn runs_of(item: &crate::xml::El) -> Vec<(String, bool, bool)> {
    let runs: Vec<(String, bool, bool)> = item
        .kids("r")
        .map(|r| {
            let text: String = r.kids("t").map(|t| t.text.as_str()).collect();
            let flag = |name: &str| r.child("rPr").and_then(|p| p.child(name)).map(|e| e.flag("val", true)).unwrap_or(false);
            (text, flag("b"), flag("i"))
        })
        .collect();
    if runs.is_empty() {
        let text: String = item.kids("t").map(|t| t.text.as_str()).collect();
        vec![(text, false, false)]
    } else {
        runs
    }
}

/// The runs a written cell carries, following its shared-string reference when it has one.
fn cell_runs(bytes: &[u8], cell_ref: &str) -> Vec<(String, bool, bool)> {
    let mut pkg = crate::package::Package::open(bytes).unwrap();
    let sheet = pkg.read_xml("xl/worksheets/sheet1.xml").unwrap().unwrap();
    let cell = sheet
        .child("sheetData")
        .and_then(|sd| sd.kids("row").flat_map(|r| r.kids("c")).find(|c| c.attr("r") == Some(cell_ref)))
        .unwrap_or_else(|| panic!("cell {cell_ref} in written sheet"));
    match cell.attr("t") {
        Some("s") => {
            let idx: usize = cell.child("v").unwrap().text.trim().parse().unwrap();
            let sst = pkg.read_xml("xl/sharedStrings.xml").unwrap().unwrap();
            runs_of(sst.kids("si").nth(idx).unwrap())
        }
        _ => runs_of(cell.child("is").unwrap()),
    }
}

/// (location, display, tooltip) of one written hyperlink.
fn link_attrs(bytes: &[u8], cell_ref: &str) -> (Option<String>, Option<String>, Option<String>) {
    let mut pkg = crate::package::Package::open(bytes).unwrap();
    let sheet = pkg.read_xml("xl/worksheets/sheet1.xml").unwrap().unwrap();
    let h = sheet
        .child("hyperlinks")
        .and_then(|hs| hs.kids("hyperlink").find(|h| h.attr("ref") == Some(cell_ref)).cloned())
        .unwrap_or_else(|| panic!("hyperlink {cell_ref} in written sheet"));
    (h.attr("location").map(str::to_string), h.attr("display").map(str::to_string), h.attr("tooltip").map(str::to_string))
}

fn text_of(bytes: &[u8], cell_ref: &str) -> String {
    match read_xlsx(bytes).unwrap().0.sheet(0).unwrap().value(at(cell_ref)) {
        Value::Text(t) => t.to_string(),
        other => panic!("{cell_ref} is {other:?}, not text"),
    }
}

/// The model's rich runs for a cell as (text, bold, italic) triples.
fn model_runs(wb: &cella_model::Workbook, cell_ref: &str) -> Vec<(String, bool, bool)> {
    wb.sheet(0)
        .unwrap()
        .rich_texts
        .get(&at(cell_ref))
        .map(|runs| runs.iter().map(|r| (r.text.clone(), r.bold, r.italic)).collect())
        .unwrap_or_default()
}

#[test]
fn rich_runs_survive_open_and_save() {
    let (wb, _) = read_xlsx(&fixture()).unwrap();
    let s = wb.sheet(0).unwrap();
    // The plain texts are right before saving (same text in A1 and B1).
    assert_eq!(s.value(at("A1")), Value::text("same"));
    assert_eq!(s.value(at("B1")), Value::text("same"));
    assert_eq!(s.value(at("C1")), Value::text(" inline "));
    assert_eq!(s.value(at("D1")), Value::text("a & <b> tail "));
    // The model keeps the runs per cell: A1/D1 rich, the plain twin B1 not, inline C1 rich.
    assert_eq!(model_runs(&wb, "A1"), vec![("sa".to_string(), true, false), ("me".to_string(), false, false)]);
    assert!(model_runs(&wb, "B1").is_empty(), "plain twin carries no runs");
    assert_eq!(model_runs(&wb, "C1"), vec![(" in".to_string(), false, true), ("line ".to_string(), false, false)]);
    assert_eq!(model_runs(&wb, "D1")[0].0, "a & <b>");

    let out = write_xlsx(&wb).unwrap();
    // Shared-string rich runs keep their segments and formatting.
    assert_eq!(cell_runs(&out, "A1"), vec![("sa".to_string(), true, false), ("me".to_string(), false, false)], "shared-string rich runs");
    // The plain twin with the same text does not inherit the runs.
    assert_eq!(cell_runs(&out, "B1"), vec![("same".to_string(), false, false)], "plain twin stays plain");
    // Inline-string runs keep theirs, spaces included.
    assert_eq!(cell_runs(&out, "C1"), vec![(" in".to_string(), false, true), ("line ".to_string(), false, false)], "inline-string rich runs");
    // Escaped characters and trailing/leading spaces inside runs survive.
    assert_eq!(cell_runs(&out, "D1"), vec![("a & <b>".to_string(), false, true), (" tail ".to_string(), false, false)], "escaped rich runs");

    // A second open + save is stable.
    let (wb2, _) = read_xlsx(&out).unwrap();
    let out2 = write_xlsx(&wb2).unwrap();
    assert_eq!(cell_runs(&out2, "A1"), cell_runs(&out, "A1"));
    assert_eq!(cell_runs(&out2, "C1"), cell_runs(&out, "C1"));
    assert_eq!(cell_runs(&out2, "D1"), cell_runs(&out, "D1"));
}

#[test]
fn hyperlink_display_survives_open_and_save() {
    let (wb, _) = read_xlsx(&fixture()).unwrap();
    let s = wb.sheet(0).unwrap();
    assert_eq!(s.hyperlinks[&at("A2")].display.as_deref(), Some("JumpLabel"));
    assert_eq!(s.hyperlinks[&at("B2")].display, None);
    assert_eq!(s.hyperlinks[&at("C2")].display.as_deref(), Some("ExtLabel"));
    assert_eq!(s.hyperlinks[&at("D2")].display, None);
    let out = write_xlsx(&wb).unwrap();
    // Internal link with an explicit display: display, location and tooltip are independent.
    assert_eq!(link_attrs(&out, "A2"), (Some("'Data'!B2".to_string()), Some("JumpLabel".to_string()), Some("tip1".to_string())),);
    // Internal link without a display: none is invented (the cell text shows).
    assert_eq!(link_attrs(&out, "B2"), (Some("Data!B2".to_string()), None, None));
    // External links keep a display too, and stay without one when the file had none.
    assert_eq!(link_attrs(&out, "C2").1, Some("ExtLabel".to_string()));
    assert_eq!(link_attrs(&out, "C2").2, Some("tipE".to_string()));
    assert_eq!(link_attrs(&out, "D2").1, None);

    // Reopening our own output and saving again changes nothing.
    let (wb2, _) = read_xlsx(&out).unwrap();
    let out2 = write_xlsx(&wb2).unwrap();
    assert_eq!(link_attrs(&out2, "A2"), link_attrs(&out, "A2"));
    assert_eq!(link_attrs(&out2, "B2"), link_attrs(&out, "B2"));
    assert_eq!(link_attrs(&out2, "C2"), link_attrs(&out, "C2"));
    assert_eq!(link_attrs(&out2, "D2"), link_attrs(&out, "D2"));
}

#[test]
fn repeated_shared_rich_refs_share_one_allocation() {
    // Three cells referencing the SAME rich shared string, plus a plain twin with the same text:
    // the three rich cells must hold the one allocation (Arc), not a deep copy per cell.
    let sst = r#"<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="4" uniqueCount="2"><si><r><rPr><b/></rPr><t>sa</t></r><r><t>me</t></r></si><si><t>same</t></si></sst>"#;
    let body = r#"<sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="A2" t="s"><v>0</v></c><c r="A3" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c></row></sheetData>"#;
    let wb_rel = r#"<Relationship Id="rId9" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings" Target="sharedStrings.xml"/>"#;
    let (wb, _) = read_xlsx(&minimal(body, &[("xl/sharedStrings.xml", sst)], wb_rel, "")).unwrap();
    let s = wb.sheet(0).unwrap();
    for r in ["A1", "A2", "A3"] {
        assert_eq!(s.value(at(r)), Value::text("same"));
    }
    let a1 = &s.rich_texts[&at("A1")];
    assert!(std::sync::Arc::ptr_eq(a1, &s.rich_texts[&at("A2")]), "A2 shares A1's allocation");
    assert!(std::sync::Arc::ptr_eq(a1, &s.rich_texts[&at("A3")]), "A3 shares A1's allocation");
    assert!(!s.rich_texts.contains_key(&at("B1")), "plain twin has no runs");
    // And the shared runs still write out per cell.
    let out = write_xlsx(&wb).unwrap();
    assert_eq!(cell_runs(&out, "A2"), vec![("sa".to_string(), true, false), ("me".to_string(), false, false)]);
}

#[test]
fn edited_rich_cells_do_not_resurrect_runs() {
    let (mut wb, _) = read_xlsx(&fixture()).unwrap();
    let s = std::sync::Arc::make_mut(&mut wb.sheets[0]);
    // Replace a rich cell with different plain text.
    s.set_cell(at("A1"), Cell::value(Value::text("changed")));
    // Retype exactly the rich cell's plain text: the old runs must not come back.
    s.set_cell(at("C1"), Cell::value(Value::text(" inline ")));
    assert!(!s.rich_texts.contains_key(&at("A1")), "replaced cell drops its runs");
    assert!(!s.rich_texts.contains_key(&at("C1")), "retyped same text drops its runs");
    let out = write_xlsx(&wb).unwrap();
    assert_eq!(text_of(&out, "A1"), "changed");
    assert_eq!(cell_runs(&out, "A1"), vec![("changed".to_string(), false, false)]);
    assert_eq!(cell_runs(&out, "C1"), vec![(" inline ".to_string(), false, false)]);
}
