//! C02 (engine level): a workbook whose formula cells carry their full text on every row —
//! `G = B*C+D` down the column, `H1 = G1`, `H(r) = H(r-1)+G(r)` — opened through the real
//! `file.open` path must calculate from those formulas, not from cached values or from a
//! reused shape that ignored a later edit. The hand-computable sample is
//! `plan/xlsx-open-v2/verification.md` §5.2 C02: B/C/D rows are (2,3,1), (4,5,2), (6,2,1),
//! so G is 7, 22, 13 and H is 7, 29, 42; B2 4→5 makes G 7, 27, 13 and H 7, 34, 47.

use std::io::Write;

use cella_core::{CellRef, Value};
use cella_engine::Session;
use serde_json::{Value as Json, json};

fn run(s: &mut Session, command: &str, params: Json) {
    s.execute(command, params).unwrap();
}

fn set(s: &mut Session, cell: &str, input: &str) {
    run(s, "cell.set", json!({"cell": cell, "input": input}));
}

fn value(s: &Session, cell: &str) -> Value {
    s.doc().expect("a document").wb.sheet(0).expect("sheet").value(CellRef::parse(cell).expect("address"))
}

fn formula(s: &Session, cell: &str) -> String {
    let at = CellRef::parse(cell).expect("address");
    s.doc()
        .expect("a document")
        .wb
        .sheet(0)
        .expect("sheet")
        .cell(at)
        .and_then(|c| c.formula)
        .map(|f| f.text_at(at).unwrap_or_default())
        .unwrap_or_default()
}

fn assert_gh(s: &Session, g: [f64; 3], h: [f64; 3]) {
    for (i, (want_g, want_h)) in g.iter().zip(&h).enumerate() {
        let r = i + 1;
        assert_eq!(value(s, &format!("G{r}")), Value::Number(*want_g), "G{r}");
        assert_eq!(value(s, &format!("H{r}")), Value::Number(*want_h), "H{r}");
    }
}

/// What a formula cell in the fixture carries as its cached `<v>`.
#[derive(Clone, Copy)]
enum Cache {
    /// The value the formula computes.
    Correct,
    /// A wrong value: only recalculation from the formula can fix the display.
    Wrong,
    /// No `<v>` at all.
    Missing,
}

fn formula_cell(addr: &str, formula: &str, cached: Option<f64>) -> String {
    match cached {
        Some(v) => format!("<c r=\"{addr}\"><f>{formula}</f><v>{v}</v></c>"),
        None => format!("<c r=\"{addr}\"><f>{formula}</f></c>"),
    }
}

/// The §5.2 C02 sheet as hand-written XML: every G/H cell spells its whole formula (no
/// `t="shared"`), with the chosen cached values beside them.
fn c02_xlsx(cache: Cache) -> Vec<u8> {
    let inputs: [(f64, f64, f64); 3] = [(2.0, 3.0, 1.0), (4.0, 5.0, 2.0), (6.0, 2.0, 1.0)];
    let g_values = [7.0, 22.0, 13.0];
    let h_values = [7.0, 29.0, 42.0];
    let cached = |correct: f64| match cache {
        Cache::Correct => Some(correct),
        Cache::Wrong => Some(999.0),
        Cache::Missing => None,
    };
    let mut sheet = String::from("<sheetData>");
    for (i, (b, c, d)) in inputs.iter().enumerate() {
        let r = i + 1;
        let h_formula = if r == 1 { "G1".to_string() } else { format!("H{}+G{}", r - 1, r) };
        sheet.push_str(&format!(
            "<row r=\"{r}\"><c r=\"B{r}\"><v>{b}</v></c><c r=\"C{r}\"><v>{c}</v></c><c r=\"D{r}\"><v>{d}</v></c>{}{}</row>",
            formula_cell(&format!("G{r}"), &format!("B{r}*C{r}+D{r}"), cached(g_values[i])),
            formula_cell(&format!("H{r}"), &h_formula, cached(h_values[i])),
        ));
    }
    sheet.push_str("</sheetData>");

    let ct = r#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/></Types>"#;
    let root_rels = r#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#;
    let workbook = r#"<?xml version="1.0"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Data" sheetId="1" r:id="rId1"/></sheets></workbook>"#;
    let sheet_rels = r#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#;
    let sheet_xml = format!(
        r#"<?xml version="1.0"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">{sheet}</worksheet>"#
    );
    let parts: [(&str, &[u8]); 5] = [
        ("[Content_Types].xml", ct.as_bytes()),
        ("_rels/.rels", root_rels.as_bytes()),
        ("xl/workbook.xml", workbook.as_bytes()),
        ("xl/_rels/workbook.xml.rels", sheet_rels.as_bytes()),
        ("xl/worksheets/sheet1.xml", sheet_xml.as_bytes()),
    ];
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, data) in parts {
        z.start_file(name, zip::write::SimpleFileOptions::default()).expect("zip entry");
        z.write_all(data).expect("zip data");
    }
    z.finish().expect("zip").into_inner()
}

fn open(bytes: &[u8]) -> Session {
    let mut s = Session::new();
    s.new_workbook();
    run(&mut s, "file.open", json!({"name": "c02.xlsx", "base64": cella_engine::io::base64_encode(bytes)}));
    s
}

#[test]
fn open_edit_undo_redo_and_save_reopen_calculate_from_the_written_formulas() {
    let mut s = open(&c02_xlsx(Cache::Correct));
    assert_eq!(formula(&s, "G1"), "B1*C1+D1");
    assert_eq!(formula(&s, "G2"), "B2*C2+D2");
    assert_eq!(formula(&s, "G3"), "B3*C3+D3");
    assert_eq!(formula(&s, "H1"), "G1");
    assert_eq!(formula(&s, "H2"), "H1+G2");
    assert_eq!(formula(&s, "H3"), "H2+G3");
    assert_gh(&s, [7.0, 22.0, 13.0], [7.0, 29.0, 42.0]);
    run(&mut s, "formulas.calculateNow", json!({}));
    assert_gh(&s, [7.0, 22.0, 13.0], [7.0, 29.0, 42.0]);

    // B2 4 -> 5: G2 = 5*5+2 = 27, H2 = 7+27 = 34, H3 = 34+13 = 47.
    set(&mut s, "B2", "5");
    assert_gh(&s, [7.0, 27.0, 13.0], [7.0, 34.0, 47.0]);

    // A different formula inserted into the regular region is respected, not overwritten
    // by the fill pattern around it: G2 = B2+D2 = 7, so H2 = 14 and H3 = 27.
    set(&mut s, "G2", "=B2+D2");
    assert_eq!(formula(&s, "G2"), "B2+D2");
    assert_gh(&s, [7.0, 7.0, 13.0], [7.0, 14.0, 27.0]);

    run(&mut s, "edit.undo", json!({}));
    assert_eq!(formula(&s, "G2"), "B2*C2+D2", "undo restores the inserted cell's formula");
    assert_gh(&s, [7.0, 27.0, 13.0], [7.0, 34.0, 47.0]);
    run(&mut s, "edit.undo", json!({}));
    assert_gh(&s, [7.0, 22.0, 13.0], [7.0, 29.0, 42.0]);
    run(&mut s, "edit.redo", json!({}));
    assert_gh(&s, [7.0, 27.0, 13.0], [7.0, 34.0, 47.0]);

    let saved = s.execute("file.saveBytes", json!({"format": "xlsx"})).expect("save");
    run(&mut s, "file.open", json!({"name": "c02-saved.xlsx", "base64": saved["base64"]}));
    assert_eq!(formula(&s, "G2"), "B2*C2+D2");
    assert_eq!(formula(&s, "H3"), "H2+G3");
    assert_gh(&s, [7.0, 27.0, 13.0], [7.0, 34.0, 47.0]);
    // And the reopened workbook still tracks its precedents.
    set(&mut s, "B2", "4");
    assert_gh(&s, [7.0, 22.0, 13.0], [7.0, 29.0, 42.0]);
}

#[test]
fn wrong_or_missing_cached_values_still_calculate_from_the_formulas() {
    for cache in [Cache::Wrong, Cache::Missing] {
        let mut s = open(&c02_xlsx(cache));
        assert_eq!(formula(&s, "G2"), "B2*C2+D2");
        run(&mut s, "formulas.calculateNow", json!({}));
        assert_gh(&s, [7.0, 22.0, 13.0], [7.0, 29.0, 42.0]);
        set(&mut s, "B2", "5");
        assert_gh(&s, [7.0, 27.0, 13.0], [7.0, 34.0, 47.0]);
    }
}
