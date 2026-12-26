//! External-link cached data (`sheetDataSet`) reads into the model: the book tables, each
//! pure external cell's saved-result registration, and the per-book warning summaries.

use cella_core::{CellError, CellRef, Value};

use super::make_zip;
use crate::read_xlsx;

const NS_REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// Sheet `Data` rows as given; `books[i]` is external book i+1's sheetDataSet rows
/// (`None` = the part is missing although the relationship names it; `Some("<<")` = damaged).
fn ext_zip(sheet_rows: &str, books: &[Option<&str>]) -> Vec<u8> {
    let ext_types: String = books
        .iter()
        .enumerate()
        .map(|(i, _)| {
            format!(
                r#"<Override PartName="/xl/externalLinks/externalLink{}.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.externalLink+xml"/>"#,
                i + 1
            )
        })
        .collect();
    let types = format!(
        r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>{ext_types}</Types>"#
    );
    let rels = format!(
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{NS_REL}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
    );
    let ext_refs: String = books.iter().enumerate().map(|(i, _)| format!(r#"<externalReference r:id="rIdExt{i}"/>"#)).collect();
    let book = format!(
        r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="{NS_REL}"><sheets><sheet name="Data" sheetId="1" r:id="rId1"/></sheets><externalReferences>{ext_refs}</externalReferences><calcPr fullCalcOnLoad="1"/></workbook>"#
    );
    let mut book_rels = format!(
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{NS_REL}/worksheet" Target="worksheets/sheet1.xml"/>"#
    );
    for i in 0..books.len() {
        book_rels
            .push_str(&format!(r#"<Relationship Id="rIdExt{i}" Type="{NS_REL}/externalLink" Target="externalLinks/externalLink{}.xml"/>"#, i + 1));
    }
    book_rels.push_str("</Relationships>");
    let sheet =
        format!(r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>{sheet_rows}</sheetData></worksheet>"#);
    let mut parts: Vec<(String, Vec<u8>)> = vec![
        ("[Content_Types].xml".into(), types.into_bytes()),
        ("_rels/.rels".into(), rels.into_bytes()),
        ("xl/workbook.xml".into(), book.into_bytes()),
        ("xl/_rels/workbook.xml.rels".into(), book_rels.into_bytes()),
        ("xl/worksheets/sheet1.xml".into(), sheet.into_bytes()),
    ];
    for (i, rows) in books.iter().enumerate() {
        if let Some(rows) = rows {
            let part = format!(
                r#"<externalLink xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="{NS_REL}"><externalBook r:id="rId1"><sheetNames><sheetName val="SrcSheet"/></sheetNames><sheetDataSet><sheetData sheetId="0">{rows}</sheetData></sheetDataSet></externalBook></externalLink>"#
            );
            let lrels = format!(
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{NS_REL}/externalLinkPath" Target="file:///C:/never/opened/Book{}.xlsx" TargetMode="External"/></Relationships>"#,
                i + 1
            );
            parts.push((format!("xl/externalLinks/externalLink{}.xml", i + 1), part.into_bytes()));
            parts.push((format!("xl/externalLinks/_rels/externalLink{}.xml.rels", i + 1), lrels.into_bytes()));
        }
    }
    let refs: Vec<(&str, &[u8])> = parts.iter().map(|(n, d)| (n.as_str(), d.as_slice())).collect();
    make_zip(&refs)
}

fn ext_rows(cell_cache: bool) -> String {
    let a1v = if cell_cache { "<v>42</v>" } else { "" };
    let (a2t, a2v) = if cell_cache { (" t=\"str\"", "<v>ext-text</v>") } else { ("", "") };
    let a3v = if cell_cache { "<v>0</v>" } else { "" };
    format!(
        r#"<row r="1"><c r="A1"><f>'[1]SrcSheet'!$B$2</f>{a1v}</c><c r="A2"{a2t}><f>'[1]SrcSheet'!$B$3</f>{a2v}</c><c r="A3"><f>'[1]SrcSheet'!$B$4</f>{a3v}</c><c r="A4"><f>A1+8</f><v>50</v></c></row>"#
    )
}

const PART_ROWS: &str = r#"<row r="2"><cell r="B2"><v>42</v></cell></row><row r="3"><cell r="B3" t="str"><v>ext-text</v></cell></row><row r="4"><cell r="B4"><v>0</v></cell></row>"#;

#[test]
fn external_book_table_and_saved_results_are_read() {
    let (wb, _) = read_xlsx(&ext_zip(&ext_rows(true), &[Some(PART_ROWS)])).unwrap();
    assert_eq!(wb.external_books.len(), 1);
    let book = &wb.external_books[0];
    assert_eq!(book.sheets.len(), 1);
    assert_eq!(book.sheets[0].name, "SrcSheet");
    assert_eq!(
        book.sheets[0].cells,
        vec![(CellRef::new(1, 1), Value::Number(42.0)), (CellRef::new(2, 1), Value::text("ext-text")), (CellRef::new(3, 1), Value::Number(0.0)),]
    );
    let caches = &wb.sheets[0].external_caches;
    assert_eq!(caches.get(&CellRef::new(0, 0)).map(|c| &c.value), Some(&Value::Number(42.0)));
    assert_eq!(caches.get(&CellRef::new(1, 0)).map(|c| &c.value), Some(&Value::text("ext-text")));
    assert_eq!(caches.get(&CellRef::new(2, 0)).map(|c| &c.value), Some(&Value::Number(0.0)));
    assert!(!caches.contains_key(&CellRef::new(3, 0)), "the local dependent registers nothing");
}

#[test]
fn external_part_value_kinds_round_trip() {
    let rows = r#"<row r="1"><c r="A1"><f>'[1]SrcSheet'!$B$2</f></c></row>"#;
    let part = r#"<row r="2"><cell r="B2" t="e"><v>#DIV/0!</v></cell></row><row r="3"><cell r="B3" t="str"><v></v></cell></row><row r="4"><cell r="B4" t="b"><v>0</v></cell></row>"#;
    let (wb, _) = read_xlsx(&ext_zip(rows, &[Some(part)])).unwrap();
    assert_eq!(
        wb.external_books[0].sheets[0].cells,
        vec![(CellRef::new(1, 1), Value::Error(CellError::Div0)), (CellRef::new(2, 1), Value::text("")), (CellRef::new(3, 1), Value::Bool(false)),]
    );
}

#[test]
fn external_warning_summaries_count_by_kind() {
    let (_, report) = read_xlsx(&ext_zip(&ext_rows(true), &[Some("")])).unwrap();
    assert!(report.warnings.iter().any(|w| w.contains("external link [1]: 3 references kept from saved cell caches")), "{:?}", report.warnings);
    let (_, report) = read_xlsx(&ext_zip(&ext_rows(false), &[Some("")])).unwrap();
    assert!(report.warnings.iter().any(|w| w.contains("external link [1]: 3 references have no cached data")), "{:?}", report.warnings);
    let part43 = r#"<row r="2"><cell r="B2"><v>43</v></cell></row>"#;
    let (_, report) = read_xlsx(&ext_zip(&ext_rows(true), &[Some(part43)])).unwrap();
    assert!(report.warnings.iter().any(|w| w.contains("external link [1]: 1 reference(s) differ")), "{:?}", report.warnings);
    // No warning text may carry the target path.
    assert!(report.warnings.iter().all(|w| !w.contains("never/opened")), "{:?}", report.warnings);
}

/// Hand-built package with a caller-supplied workbook part (for malformed
/// externalReferences / sheetNames shapes the shared builder cannot express).
fn zip_custom(book: &str, book_rels: &str, sheet_rows: &str, extra: &[(&str, &str)]) -> Vec<u8> {
    let types = r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/externalLinks/externalLink1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.externalLink+xml"/><Override PartName="/xl/externalLinks/externalLink2.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.externalLink+xml"/></Types>"#.to_string();
    let rels = format!(
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{NS_REL}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
    );
    let sheet =
        format!(r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>{sheet_rows}</sheetData></worksheet>"#);
    let mut parts: Vec<(String, Vec<u8>)> = vec![
        ("[Content_Types].xml".into(), types.into_bytes()),
        ("_rels/.rels".into(), rels.into_bytes()),
        ("xl/workbook.xml".into(), book.as_bytes().to_vec()),
        ("xl/_rels/workbook.xml.rels".into(), book_rels.as_bytes().to_vec()),
        ("xl/worksheets/sheet1.xml".into(), sheet.into_bytes()),
    ];
    for (n, d) in extra {
        parts.push((n.to_string(), d.as_bytes().to_vec()));
    }
    let refs: Vec<(&str, &[u8])> = parts.iter().map(|(n, d)| (n.as_str(), d.as_slice())).collect();
    make_zip(&refs)
}

#[test]
fn external_missing_reference_id_keeps_book_positions() {
    // The first <externalReference> has no r:id: book 2 must stay book 2.
    let book = format!(
        r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="{NS_REL}"><sheets><sheet name="Data" sheetId="1" r:id="rId1"/></sheets><externalReferences><externalReference/><externalReference r:id="rIdExt1"/></externalReferences><calcPr fullCalcOnLoad="1"/></workbook>"#
    );
    let book_rels = format!(
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{NS_REL}/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rIdExt1" Type="{NS_REL}/externalLink" Target="externalLinks/externalLink2.xml"/></Relationships>"#
    );
    let part2 = format!(
        r#"<externalLink xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="{NS_REL}"><externalBook r:id="rId1"><sheetNames><sheetName val="SrcSheet"/></sheetNames><sheetDataSet><sheetData sheetId="0"><row r="2"><cell r="B2"><v>43</v></cell></row></sheetData></sheetDataSet></externalBook></externalLink>"#
    );
    let lrels2 = format!(
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{NS_REL}/externalLinkPath" Target="file:///C:/never/opened/Book2.xlsx" TargetMode="External"/></Relationships>"#
    );
    let rows = r#"<row r="1"><c r="A1"><f>'[1]SrcSheet'!$B$2</f></c><c r="A2"><f>'[2]SrcSheet'!$B$2</f></c></row>"#;
    let (wb, _) = read_xlsx(&zip_custom(
        &book,
        &book_rels,
        rows,
        &[("xl/externalLinks/externalLink2.xml", part2.as_str()), ("xl/externalLinks/_rels/externalLink2.xml.rels", lrels2.as_str())],
    ))
    .unwrap();
    assert_eq!(wb.external_books.len(), 2, "both positions survive");
    assert!(wb.external_books[0].sheets.is_empty(), "book 1 is the id-less placeholder");
    assert_eq!(wb.external_books[1].sheets[0].cells, vec![(CellRef::new(1, 1), Value::Number(43.0))]);
    assert_eq!(wb.external_value(2, "SrcSheet", CellRef::new(1, 1)), Some(Value::Number(43.0)));
    assert_eq!(wb.external_value(1, "SrcSheet", CellRef::new(1, 1)), None);
}

#[test]
fn external_missing_first_id_keeps_second_book_part_at_its_position_on_save() {
    // B-fidelity B1: the first <externalReference> has no r:id, the second book is
    // intact. Saving must keep book 2's part byte-for-byte at its own position —
    // dropping the whole group silently destroys a valid book that other formulas
    // (`[2]…`) still name, and mixed expressions lose their only structured source.
    let book = format!(
        r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="{NS_REL}"><sheets><sheet name="Data" sheetId="1" r:id="rId1"/></sheets><externalReferences><externalReference/><externalReference r:id="rIdExt1"/></externalReferences><calcPr fullCalcOnLoad="1"/></workbook>"#
    );
    let book_rels = format!(
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{NS_REL}/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rIdExt1" Type="{NS_REL}/externalLink" Target="externalLinks/externalLink2.xml"/></Relationships>"#
    );
    let part2 = format!(
        r#"<externalLink xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="{NS_REL}"><externalBook r:id="rId1"><sheetNames><sheetName val="SrcSheet"/></sheetNames><sheetDataSet><sheetData sheetId="0"><row r="2"><cell r="B2"><v>99</v></cell></row></sheetData></sheetDataSet></externalBook></externalLink>"#
    );
    let lrels2 = format!(
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{NS_REL}/externalLinkPath" Target="file:///C:/never/opened/Book2.xlsx" TargetMode="External"/></Relationships>"#
    );
    let rows = r#"<row r="1"><c r="A1"><f>'[2]SrcSheet'!$B$2</f></c><c r="D1"><v>1</v></c></row><row r="2"><c r="A2"><f>'[2]SrcSheet'!$B$2+D1</f></c></row>"#;
    let (wb, _) = read_xlsx(&zip_custom(
        &book,
        &book_rels,
        rows,
        &[("xl/externalLinks/externalLink2.xml", part2.as_str()), ("xl/externalLinks/_rels/externalLink2.xml.rels", lrels2.as_str())],
    ))
    .unwrap();
    let saved = crate::write_xlsx(&wb).unwrap();
    let mut parts: Vec<(String, Vec<u8>)> = vec![];
    {
        use std::io::Read as _;
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(saved.clone())).unwrap();
        for i in 0..z.len() {
            let mut f = z.by_index(i).unwrap();
            let mut d = vec![];
            f.read_to_end(&mut d).unwrap();
            parts.push((f.name().to_string(), d));
        }
    }
    let find = |name: &str| parts.iter().find(|(n, _)| n == name).map(|(_, d)| d.clone());
    assert_eq!(
        find("xl/externalLinks/externalLink2.xml").as_deref(),
        Some(part2.as_bytes()),
        "the intact second book's part must survive saving byte-for-byte"
    );
    assert_eq!(find("xl/externalLinks/externalLink1.xml"), None, "no part is fabricated for the id-less first book");
    let wbx = String::from_utf8_lossy(&find("xl/workbook.xml").unwrap()).into_owned();
    let seg = wbx[wbx.find("<externalReferences").unwrap()..].to_string();
    let bare = seg.find("<externalReference/>").expect("the id-less book keeps an id-less placeholder at its position");
    let linked = seg.find("<externalReference r:id=").expect("the second book keeps its reference");
    assert!(bare < linked, "positions are not renumbered: {seg}");
    let (wb2, _) = read_xlsx(&saved).unwrap();
    assert_eq!(wb2.external_books.len(), 2, "both positions survive the round trip");
    assert!(wb2.external_books[0].sheets.is_empty(), "book 1 stays the id-less placeholder");
    assert_eq!(wb2.external_value(2, "SrcSheet", CellRef::new(1, 1)), Some(Value::Number(99.0)));
    assert_eq!(wb2.external_value(1, "SrcSheet", CellRef::new(1, 1)), None);
}

#[test]
fn external_missing_sheetname_val_keeps_sheet_positions() {
    let book = format!(
        r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="{NS_REL}"><sheets><sheet name="Data" sheetId="1" r:id="rId1"/></sheets><externalReferences><externalReference r:id="rIdExt1"/></externalReferences><calcPr fullCalcOnLoad="1"/></workbook>"#
    );
    let book_rels = format!(
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{NS_REL}/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rIdExt1" Type="{NS_REL}/externalLink" Target="externalLinks/externalLink1.xml"/></Relationships>"#
    );
    // sheetId 0's name is missing; its B2=99 must not bind to SrcSheet (sheetId 1).
    let part1 = format!(
        r#"<externalLink xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="{NS_REL}"><externalBook r:id="rId1"><sheetNames><sheetName/><sheetName val="SrcSheet"/></sheetNames><sheetDataSet><sheetData sheetId="0"><row r="2"><cell r="B2"><v>99</v></cell></row></sheetData><sheetData sheetId="1"><row r="2"><cell r="B2"><v>43</v></cell></row></sheetData></sheetDataSet></externalBook></externalLink>"#
    );
    let lrels1 = format!(
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{NS_REL}/externalLinkPath" Target="file:///C:/never/opened/Book.xlsx" TargetMode="External"/></Relationships>"#
    );
    let rows = r#"<row r="1"><c r="A1"><f>'[1]SrcSheet'!$B$2</f></c></row>"#;
    let (wb, _) = read_xlsx(&zip_custom(
        &book,
        &book_rels,
        rows,
        &[("xl/externalLinks/externalLink1.xml", part1.as_str()), ("xl/externalLinks/_rels/externalLink1.xml.rels", lrels1.as_str())],
    ))
    .unwrap();
    assert_eq!(wb.external_value(1, "SrcSheet", CellRef::new(1, 1)), Some(Value::Number(43.0)));
}

#[test]
fn external_illegal_bool_is_not_a_value() {
    let rows = r#"<row r="1"><c r="A1"><f>'[1]SrcSheet'!$B$2</f></c></row>"#;
    let part = r#"<row r="2"><cell r="B2" t="b"><v>yes</v></cell></row><row r="3"><cell r="B3" t="b"><v>1</v></cell></row>"#;
    let (wb, _) = read_xlsx(&ext_zip(rows, &[Some(part)])).unwrap();
    assert_eq!(wb.external_books[0].sheets[0].cells, vec![(CellRef::new(2, 1), Value::Bool(true))]);
}

#[test]
fn external_saved_results_survive_a_missing_link_part() {
    // The part is missing: the pass-through cannot keep the book on save and writes
    // only an id-less placeholder at its position (no relationship or part fabricated).
    // The saved cell results must still register on reopen (no silent loss).
    let (wb, _) = read_xlsx(&ext_zip(&ext_rows(true), &[None])).unwrap();
    assert!(wb.sheets[0].external_caches.contains_key(&CellRef::new(0, 0)));
    let saved = crate::write_xlsx(&wb).unwrap();
    let (wb2, _) = read_xlsx(&saved).unwrap();
    assert!(wb2.sheets[0].external_caches.contains_key(&CellRef::new(0, 0)), "the saved result must register again after the part was dropped");
    assert_eq!(wb2.sheets[0].external_caches[&CellRef::new(0, 0)].value, Value::Number(42.0));
    assert_eq!(wb2.external_books.len(), 1, "the book's position survives as a placeholder");
    assert!(wb2.external_books[0].sheets.is_empty() && wb2.external_books[0].target.is_empty(), "no link is fabricated on the way back");
}

#[test]
fn external_missing_and_damaged_books_keep_their_positions() {
    let rows = r#"<row r="1"><c r="A1"><f>'[1]SrcSheet'!$B$2</f></c><c r="A2"><f>'[2]SrcSheet'!$B$2</f></c></row>"#;
    let part2 = r#"<row r="2"><cell r="B2"><v>43</v></cell></row>"#;
    let (wb, _) = read_xlsx(&ext_zip(rows, &[None, Some(part2)])).unwrap();
    assert_eq!(wb.external_books.len(), 2);
    assert!(wb.external_books[0].sheets.is_empty(), "the missing first book is a placeholder");
    assert_eq!(wb.external_books[1].sheets[0].cells, vec![(CellRef::new(1, 1), Value::Number(43.0))]);
    let part1 = r#"<row r="2"><cell r="B2"><v>42</v></cell></row>"#;
    let (wb, _) = read_xlsx(&ext_zip(rows, &[Some(part1), Some("<<not xml")])).unwrap();
    assert_eq!(wb.external_books[0].sheets[0].cells, vec![(CellRef::new(1, 1), Value::Number(42.0))]);
    assert!(wb.external_books[1].sheets.iter().all(|s| s.cells.is_empty()), "the damaged second book holds no cached values");
}

#[test]
fn file_named_reference_registers_like_numbered() {
    // `'[Book1.xlsx]SrcSheet'!…` binds to the one book whose archived target ends in
    // Book1.xlsx (the shared builder's first target); its saved-result registration and
    // adjudication run exactly as for `'[1]…`.
    let rows = r#"<row r="1"><c r="A1"><f>'[Book1.xlsx]SrcSheet'!$B$2</f><v>42</v></c></row>"#;
    let (wb, report) = read_xlsx(&ext_zip(rows, &[Some(PART_ROWS)])).unwrap();
    assert_eq!(wb.external_books[0].target, "file:///C:/never/opened/Book1.xlsx");
    assert_eq!(wb.external_book_for_file("Book1.xlsx"), Some(1));
    assert_eq!(wb.sheets[0].external_caches.get(&CellRef::new(0, 0)).map(|c| &c.value), Some(&Value::Number(42.0)));
    assert!(!report.warnings.iter().any(|w| w.contains("external link by name")), "{:?}", report.warnings);
}

#[test]
fn second_hop_mismatch_leaves_target_empty_and_warns_without_path() {
    // The part's externalBook names rIdZZ, its .rels declares rId1 external: the ids do
    // not meet, so no target is archived (file-named references stay unresolved), while
    // the part's cached data still serves numbered references.
    let book = format!(
        r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="{NS_REL}"><sheets><sheet name="Data" sheetId="1" r:id="rId1"/></sheets><externalReferences><externalReference r:id="rIdExt0"/></externalReferences><calcPr fullCalcOnLoad="1"/></workbook>"#
    );
    let book_rels = format!(
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{NS_REL}/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rIdExt0" Type="{NS_REL}/externalLink" Target="externalLinks/externalLink1.xml"/></Relationships>"#
    );
    let part = format!(
        r#"<externalLink xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="{NS_REL}"><externalBook r:id="rIdZZ"><sheetNames><sheetName val="SrcSheet"/></sheetNames><sheetDataSet><sheetData sheetId="0"><row r="2"><cell r="B2"><v>42</v></cell></row></sheetData></sheetDataSet></externalBook></externalLink>"#
    );
    let lrels = format!(
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{NS_REL}/externalLinkPath" Target="file:///C:/never/opened/Book1.xlsx" TargetMode="External"/></Relationships>"#
    );
    let rows = r#"<row r="1"><c r="A1"><f>'[1]SrcSheet'!$B$2</f></c><c r="A2"><f>'[Book1.xlsx]SrcSheet'!$B$2</f></c></row>"#;
    let (wb, report) = read_xlsx(&zip_custom(
        &book,
        &book_rels,
        rows,
        &[("xl/externalLinks/externalLink1.xml", part.as_str()), ("xl/externalLinks/_rels/externalLink1.xml.rels", lrels.as_str())],
    ))
    .unwrap();
    assert_eq!(wb.external_books[0].target, "", "a mismatched second hop archives no target");
    assert_eq!(wb.external_value(1, "SrcSheet", CellRef::new(1, 1)), Some(Value::Number(42.0)), "numbered data is unaffected");
    assert!(
        report.warnings.iter().any(|w| w.contains("external link [1]: the cached data's file target could not be verified")),
        "{:?}",
        report.warnings
    );
    assert!(report.warnings.iter().any(|w| w.contains("external link by name: 1 reference(s)")), "{:?}", report.warnings);
    assert!(report.warnings.iter().all(|w| !w.contains("never/opened")), "no target path in warnings: {:?}", report.warnings);
}

#[test]
fn same_basename_books_stay_ambiguous_for_file_named_references() {
    // Two books whose targets share the basename Book.xlsx (42 vs 99): numbered
    // references keep their own parts, the file-named one registers nothing and is
    // counted once under the by-name warning — never guessed.
    let book = format!(
        r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="{NS_REL}"><sheets><sheet name="Data" sheetId="1" r:id="rId1"/></sheets><externalReferences><externalReference r:id="rIdExt0"/><externalReference r:id="rIdExt1"/></externalReferences><calcPr fullCalcOnLoad="1"/></workbook>"#
    );
    let book_rels = format!(
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{NS_REL}/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rIdExt0" Type="{NS_REL}/externalLink" Target="externalLinks/externalLink1.xml"/><Relationship Id="rIdExt1" Type="{NS_REL}/externalLink" Target="externalLinks/externalLink2.xml"/></Relationships>"#
    );
    let part = |v: u32| {
        format!(
            r#"<externalLink xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="{NS_REL}"><externalBook r:id="rId1"><sheetNames><sheetName val="SrcSheet"/></sheetNames><sheetDataSet><sheetData sheetId="0"><row r="2"><cell r="B2"><v>{v}</v></cell></row></sheetData></sheetDataSet></externalBook></externalLink>"#
        )
    };
    let lrels = |dir: &str| {
        format!(
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{NS_REL}/externalLinkPath" Target="file:///C:/{dir}/Book.xlsx" TargetMode="External"/></Relationships>"#
        )
    };
    let rows = r#"<row r="1"><c r="A1"><f>'[1]SrcSheet'!$B$2</f></c><c r="A2"><f>'[2]SrcSheet'!$B$2</f></c><c r="A3"><f>'[Book.xlsx]SrcSheet'!$B$2</f></c></row>"#;
    let (wb, report) = read_xlsx(&zip_custom(
        &book,
        &book_rels,
        rows,
        &[
            ("xl/externalLinks/externalLink1.xml", part(42).as_str()),
            ("xl/externalLinks/_rels/externalLink1.xml.rels", lrels("dirA").as_str()),
            ("xl/externalLinks/externalLink2.xml", part(99).as_str()),
            ("xl/externalLinks/_rels/externalLink2.xml.rels", lrels("dirB").as_str()),
        ],
    ))
    .unwrap();
    assert_eq!(wb.external_value(1, "SrcSheet", CellRef::new(1, 1)), Some(Value::Number(42.0)));
    assert_eq!(wb.external_value(2, "SrcSheet", CellRef::new(1, 1)), Some(Value::Number(99.0)));
    assert_eq!(wb.external_book_for_file("Book.xlsx"), None, "same basename twice is ambiguous");
    assert!(!wb.sheets[0].external_caches.contains_key(&CellRef::new(2, 0)), "the ambiguous cell registers nothing");
    assert!(report.warnings.iter().any(|w| w.contains("external link by name: 1 reference(s)")), "{:?}", report.warnings);
    assert!(report.warnings.iter().all(|w| !w.contains("dirA") && !w.contains("dirB")), "{:?}", report.warnings);
}
