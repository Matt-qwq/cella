//! Hostile and broken input: must return an error or warnings, never panic.

use super::{declaring, make_zip, minimal};
use crate::{IoError, read_xlsx, write_xlsx};

#[test]
fn garbage_and_truncation() {
    assert!(read_xlsx(b"").is_err());
    assert!(read_xlsx(b"hello world").is_err());
    assert!(read_xlsx(b"PK\x03\x04garbage").is_err());
    let good = write_xlsx(&cella_model::Workbook::new()).unwrap();
    for n in [10, 100, good.len() / 2, good.len() - 10] {
        let _ = read_xlsx(&good[..n]);
    }
    // Flip bytes throughout a valid file.
    for i in (0..good.len()).step_by(97) {
        let mut b = good.clone();
        b[i] ^= 0xFF;
        let _ = read_xlsx(&b);
    }
}

#[test]
fn missing_parts() {
    // No workbook at all.
    let z = make_zip(&[("[Content_Types].xml", super::CT.as_bytes())]);
    assert!(matches!(read_xlsx(&z), Err(IoError::Format(_))));
    // Workbook pointing at a missing sheet part.
    let wb = r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="r"><sheets><sheet name="S" sheetId="1" r:id="rId1"/></sheets></workbook>"#;
    let rels = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/nope.xml"/></Relationships>"#;
    let z = make_zip(&[
        ("_rels/.rels", super::ROOT_RELS.as_bytes()),
        ("xl/workbook.xml", wb.as_bytes()),
        ("xl/_rels/workbook.xml.rels", rels.as_bytes()),
    ]);
    let (wb, rep) = read_xlsx(&z).unwrap();
    assert_eq!(wb.sheets.len(), 1);
    assert!(!rep.warnings.is_empty());
    // No root rels: falls back to xl/workbook.xml; no sheets → one empty sheet.
    let wb2 = r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"/>"#;
    let z = make_zip(&[("xl/workbook.xml", wb2.as_bytes())]);
    let (wb, rep) = read_xlsx(&z).unwrap();
    assert_eq!(wb.sheets.len(), 1);
    assert!(rep.warnings.iter().any(|w| w.contains("no worksheets")));
}

#[test]
fn huge_coordinates_and_dimensions() {
    let body = r#"<dimension ref="A1:XFD1048576"/><cols><col min="1" max="4000000000" width="1e308"/><col min="0" max="0"/></cols>
      <sheetData><row r="4294967295"><c r="A1"><v>1</v></c></row><row r="2000000"><c r="A2000000"><v>1</v></c></row>
      <row r="3"><c r="ZZZZ3"><v>1</v></c><c r="XFE3"><v>1</v></c><c r="XFD3"><v>7</v></c><c r="B3" s="99999"><v>nan</v></c><c r="C3" t="s"><v>-1</v></c><c r="D3" t="d"><v>9999-99-99</v></c></row>
      <row r="0"/></sheetData>
      <mergeCells><mergeCell ref="A1:XFD1048576"/><mergeCell ref="bogus"/></mergeCells>
      <hyperlinks><hyperlink ref="A1:XFD1048576" location="x"/></hyperlinks>
      <sheetViews><sheetView zoomScale="99999"><pane xSplit="1e9" ySplit="-5" state="frozen"/></sheetView></sheetViews>"#;
    let (wb, rep) = read_xlsx(&minimal(body, &[], "", "")).unwrap();
    let s = wb.sheet(0).unwrap();
    assert_eq!(s.value(cella_core::CellRef::parse("XFD3").unwrap()), cella_core::Value::Number(7.0));
    assert!(s.cells.len() <= 4);
    assert!(s.hyperlinks.len() <= 10_000);
    assert_eq!(s.zoom, 400);
    assert!(rep.warnings.iter().any(|w| w.contains("dropped")));
    // Still writable.
    let out = write_xlsx(&wb).unwrap();
    read_xlsx(&out).unwrap();
}

#[test]
fn deeply_nested_and_broken_xml() {
    let mut deep = String::from("<sheetData/><extLst>");
    for _ in 0..5000 {
        deep.push_str("<x>");
    }
    let (wb, rep) = read_xlsx(&minimal(&deep, &[], "", "")).unwrap();
    assert_eq!(wb.sheets.len(), 1);
    assert!(rep.warnings.iter().any(|w| w.contains("could not be read") || w.contains("damaged")));
    // Truncated sheet XML keeps earlier rows.
    let (wb, _) = read_xlsx(&minimal(r#"<sheetData><row r="1"><c r="A1"><v>5</v></c></row><row r="2"><c r="A2"><v"#, &[], "", "")).unwrap();
    assert_eq!(wb.sheet(0).unwrap().value(cella_core::CellRef::new(0, 0)), cella_core::Value::Number(5.0));
    // Broken optional parts are warnings.
    let rels = r#"<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/><Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="theme/theme1.xml"/><Relationship Id="rId4" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings" Target="sharedStrings.xml"/>"#;
    let (_, rep) = read_xlsx(&minimal(
        "<sheetData/>",
        &[("xl/styles.xml", "<styleSheet><<<"), ("xl/theme/theme1.xml", "\u{0}\u{1}"), ("xl/sharedStrings.xml", "<sst><si><t>a</t></si><si><t>")],
        rels,
        "",
    ))
    .unwrap();
    assert!(!rep.warnings.is_empty());
    // Hostile drawing / table / comment references.
    let srels = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/drawing" Target="../../../../etc/passwd"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/table" Target="../tables/t.xml"/><Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments" Target="../c.xml"/></Relationships>"#;
    let (_, rep) = read_xlsx(&minimal(
        r#"<sheetData/><drawing r:id="rId1"/><tableParts><tablePart r:id="rId2"/><tablePart r:id="rId9"/></tableParts>"#,
        &[
            ("xl/worksheets/_rels/sheet1.xml.rels", srels),
            ("xl/tables/t.xml", "<table ref='garbage'/>"),
            ("xl/c.xml", "<comments><commentList><comment ref='ZZZZZ99999999'/></commentList></comments>"),
        ],
        "",
        "",
    ))
    .unwrap();
    assert!(!rep.warnings.is_empty());
}

/// The other half of the guard: a part that declares a size the cap allows is read. The archival
/// workbook of 2026-11-25 declares 619 MB in its shared strings, which the 512 MB cap this reader
/// used to keep refused as a whole — a real workbook, not a bomb. The declared size is what the
/// guard checks, so a forged one just under the cap proves the read without 700 real megabytes.
#[test]
fn a_part_declaring_a_large_size_reads_when_the_cap_allows_it() {
    let Ok(size) = u32::try_from(700 * 1024 * 1024) else { return };
    assert!(u64::from(size) < crate::max_part(), "the cap still refuses a real report's part");
    let body = r#"<sheetData><row r="1"><c r="A1"><v>7</v></c></row></sheetData>"#;
    let bytes = declaring(minimal(body, &[], "", ""), "xl/worksheets/sheet1.xml", size);
    let (wb, _) = read_xlsx(&bytes).expect("a part under the cap is read");
    assert_eq!(wb.sheet(0).map(|s| s.value(cella_core::CellRef::new(0, 0))), Some(cella_core::Value::Number(7.0)));
}

#[test]
fn zip_bomb_is_rejected() {
    // A part that declares more unpacked bytes than the per-part cap is refused on the declared
    // size, before any of it is decompressed. The cap belongs to the process (CELLA_MAX_PART_MB
    // raises it for a trusted file), so the forged size follows it instead of hard-coding 512 MB.
    let cap = crate::max_part();
    let Ok(over) = u32::try_from(cap + 1) else { return };
    let bytes = declaring(minimal("<sheetData/>", &[], "", ""), "xl/worksheets/sheet1.xml", over);
    assert!(bytes.len() < 10 << 20);
    assert!(matches!(read_xlsx(&bytes), Err(IoError::TooLarge(_))));
}

/// Threaded comments, persons and note VML from a hostile file: odd links and values are dropped,
/// broken parts are skipped, nothing panics.
#[test]
fn hostile_threaded_comments_persons_and_note_vml() {
    use cella_core::CellRef;
    use cella_model::{Comment, Workbook};
    let mut wb = Workbook::new();
    let s = std::sync::Arc::make_mut(&mut wb.sheets[0]);
    let c = |threaded| Comment {
        author: "A".into(),
        text: "t".into(),
        replies: vec![],
        threaded,
        resolved: false,
        visible: false,
        dates: vec![],
        note_box: None,
    };
    s.comments.insert(CellRef::new(0, 0), c(true));
    s.comments.insert(CellRef::new(1, 1), c(false));
    let good = write_xlsx(&wb).unwrap();
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(good)).unwrap();
    let mut parts: Vec<(String, Vec<u8>)> = vec![];
    for i in 0..z.len() {
        let mut f = z.by_index(i).unwrap();
        let mut d = vec![];
        std::io::Read::read_to_end(&mut f, &mut d).unwrap();
        parts.push((f.name().to_string(), d));
    }
    let ns = r#"xmlns="http://schemas.microsoft.com/office/spreadsheetml/2018/threadedcomments""#;
    let deep = "<v:group>".repeat(300) + &"</v:group>".repeat(300);
    let threaded = format!(
        r#"<ThreadedComments {ns}><threadedComment ref="A1" dT="not a date" personId="{{nobody}}" id="{{T}}"><text>root</text></threadedComment><threadedComment ref="A1" personId="x" id="{{R}}" parentId="{{missing}}"><text>orphan</text></threadedComment><threadedComment ref="A1" personId="x" id="{{RR}}" parentId="{{R}}"><text>reply to orphan</text></threadedComment><threadedComment ref="ZZZZZ99999999" personId="x" id="{{B}}"><text>off sheet</text></threadedComment><threadedComment personId="x" id="{{N}}"><text>no ref</text></threadedComment></ThreadedComments>"#
    );
    let vml = format!(
        r#"<xml xmlns:v="urn:schemas-microsoft-com:vml" xmlns:x="urn:schemas-microsoft-com:office:excel"><v:shape><x:ClientData ObjectType="Note"><x:Row>4294967295</x:Row><x:Column>-1</x:Column><x:Visible/></x:ClientData></v:shape><v:shape><x:ClientData ObjectType="Note"><x:Row>1</x:Row><x:Column>1</x:Column><x:Visible/></x:ClientData></v:shape>{deep}</xml>"#
    );
    for (name, bytes) in &mut parts {
        if name.starts_with("xl/threadedComments/") {
            *bytes = threaded.clone().into_bytes();
        } else if name.starts_with("xl/drawings/vmlDrawing") {
            *bytes = vml.clone().into_bytes();
        } else if name == "xl/persons/person.xml" {
            *bytes = b"<personList><person".to_vec();
        }
    }
    let refs: Vec<(&str, &[u8])> = parts.iter().map(|(n, d)| (n.as_str(), d.as_slice())).collect();
    let (back, _) = read_xlsx(&super::make_zip(&refs)).unwrap();
    let sheet = &back.sheets[0];
    let a1 = &sheet.comments[&CellRef::new(0, 0)];
    assert!(a1.threaded && a1.replies.is_empty() && a1.author.is_empty());
    assert_eq!(a1.text, "root");
    assert_eq!(sheet.comments.len(), 2);
    // Too deep for the parser: the VML is skipped, so the note keeps its default.
    assert!(!sheet.comments[&CellRef::new(1, 1)].visible);
    // A VML that parses shows the note.
    for (name, bytes) in &mut parts {
        if name.starts_with("xl/drawings/vmlDrawing") {
            *bytes = vml.replace(&deep, "").into_bytes();
        }
    }
    let refs: Vec<(&str, &[u8])> = parts.iter().map(|(n, d)| (n.as_str(), d.as_slice())).collect();
    let (back, _) = read_xlsx(&super::make_zip(&refs)).unwrap();
    assert!(back.sheets[0].comments[&CellRef::new(1, 1)].visible);
}

/// Allow Edit Ranges from a hostile file: bad references are dropped and a password that can't be
/// read keeps the range locked instead of opening it.
#[test]
fn hostile_protected_ranges_stay_locked() {
    let body = r#"<sheetData/><protectedRanges><protectedRange name="bad ref" sqref="ZZZZZ1 A0"/><protectedRange name="hex" sqref="A1" password="XYZ"/><protectedRange name="spin" sqref="B1" algorithmName="SHA-512" hashValue="AAAA" saltValue="AAAA" spinCount="4294967295"/><protectedRange name="half" sqref="C1" hashValue="AAAA"/><protectedRange name="md5" sqref="D1" algorithmName="MD5" hashValue="AAAA" saltValue="AAAA" spinCount="1"/></protectedRanges>"#;
    let (wb, _) = read_xlsx(&minimal(body, &[], "", "")).unwrap();
    let ranges = &wb.sheets[0].edit_ranges;
    assert_eq!(ranges.iter().map(|r| r.title.as_str()).collect::<Vec<_>>(), ["hex", "spin", "half", "md5"]);
    for r in ranges {
        let h = r.password.as_ref().unwrap();
        assert!(!matches!(h.verify(""), Ok(true)), "{}", r.title);
        assert!(!matches!(h.verify("password"), Ok(true)), "{}", r.title);
    }
}

#[test]
fn an_overlong_number_format_code_does_not_stop_the_open() {
    // A format code far over the 255-character cap: the file still opens, the format code is kept as
    // stored (display falls back to General) and the cell keeps its value.
    let code = format!("# ?/{}", "0".repeat(65_536));
    let styles = format!(
        r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><numFmts count="1"><numFmt numFmtId="164" formatCode="{code}"/></numFmts>
      <cellXfs count="2"><xf numFmtId="0"/><xf numFmtId="164"/></cellXfs></styleSheet>"#
    );
    let rels = r#"<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>"#;
    let body = r#"<sheetData><row r="1"><c r="A1" s="1"><v>0.5</v></c></row></sheetData>"#;
    let (wb, _) = read_xlsx(&minimal(body, &[("xl/styles.xml", &styles)], rels, "")).unwrap();
    let s = wb.sheet(0).unwrap();
    let cell = s.cell(cella_core::CellRef::parse("A1").unwrap()).unwrap();
    assert_eq!(s.value(cella_core::CellRef::parse("A1").unwrap()), cella_core::Value::Number(0.5));
    assert_eq!(wb.styles.get(cell.style).num_fmt.as_str(), code);
}

#[test]
fn hyperlinks_past_the_cell_cap_are_reported() {
    // A styles part, so the only possible warning is the hyperlink one.
    let parts = [("xl/styles.xml", r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"/>"#)];
    let rels = r#"<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>"#;
    let body = r#"<sheetData/><hyperlinks><hyperlink ref="A1:A12000" location="x"/></hyperlinks>"#;
    let (wb, rep) = read_xlsx(&minimal(body, &parts, rels, "")).unwrap();
    assert_eq!(wb.sheet(0).unwrap().hyperlinks.len(), 10_000);
    assert!(rep.warnings.iter().any(|w| w.contains("hyperlinks past the first 10000 cells were dropped")), "{:?}", rep.warnings);
    // A small list reads in full with no warning.
    let body = r#"<sheetData/><hyperlinks><hyperlink ref="A1:A3" location="x"/></hyperlinks>"#;
    let (wb, rep) = read_xlsx(&minimal(body, &parts, rels, "")).unwrap();
    assert_eq!(wb.sheet(0).unwrap().hyperlinks.len(), 3);
    assert!(rep.warnings.is_empty(), "{:?}", rep.warnings);
}

/// Formula text built to overflow a recursive parser or tree walk (a million `%`, a 200,000-term
/// sum): the cells keep their formula text and cached value, nothing overflows the stack.
#[test]
fn hostile_formula_text_does_not_overflow_the_stack() {
    let percents = format!("1{}", "%".repeat(1_000_000));
    let chain = format!("1{}", "+1".repeat(100_000));
    let body = format!(r#"<sheetData><row r="1"><c r="A1"><f>{percents}</f><v>3</v></c><c r="B1"><f>{chain}</f><v>4</v></c></row></sheetData>"#);
    let names = format!(r#"<definedNames><definedName name="Deep">{percents}</definedName></definedNames>"#);
    let bytes = minimal(&body, &[], "", &names);
    let handle = std::thread::Builder::new()
        .stack_size(1024 * 1024)
        .spawn(move || {
            let (wb, _) = read_xlsx(&bytes).expect("readable");
            let s = wb.sheet(0).expect("sheet");
            let a1 = s.cell(cella_core::CellRef::new(0, 0)).and_then(|c| c.formula.clone()).expect("formula kept");
            let b1 = s.cell(cella_core::CellRef::new(0, 1)).and_then(|c| c.formula.clone()).expect("formula kept");
            let kept = (a1.shape.is_none(), b1.shape.is_none(), a1.text.as_ref().map_or(0, |t| t.len()), s.value(cella_core::CellRef::new(0, 0)));
            assert_eq!(wb.names.first().map(|n| n.formula.len()), Some(1_000_001));
            let out = write_xlsx(&wb).expect("writable");
            drop(wb);
            (kept, !out.is_empty())
        })
        .expect("spawn");
    let ((a_unparsed, b_unparsed, a_len, a_value), written) = handle.join().expect("no stack overflow");
    assert!(a_unparsed && b_unparsed && written);
    assert_eq!(a_len, 1_000_001);
    assert_eq!(a_value, cella_core::Value::Number(3.0));
}

#[test]
fn repeated_column_ranges_have_one_worksheet_work_budget() {
    // 62 * 16,384 = 1,015,808 assignments, while the map holds at most 16,384 columns.
    // This stays small even on the unbounded reader, but exceeds the one-million work cap.
    let col = r#"<col min="1" max="16384" width="10" customWidth="1"/>"#;
    for (first, second) in [(62, 0), (31, 31)] {
        let body = format!("<cols>{}</cols><cols>{}</cols><sheetData/>", col.repeat(first), col.repeat(second));
        assert!(matches!(read_xlsx(&minimal(&body, &[], "", "")), Err(IoError::TooLarge(_))), "blocks: {first}, {second}");
    }
}

#[test]
fn column_work_budget_counts_only_clipped_nondefault_assignments() {
    let full = r#"<col min="1" max="16384" width="10" customWidth="1"/>"#;
    // Default-only records and invalid coordinates do not expand into column assignments.
    let noise = format!(
        "{}{}",
        r#"<col min="1" max="16384" hidden="0" style="0"/>"#.repeat(62),
        r#"<col min="0" max="16384" width="20"/>
        <col min="16385" max="4294967295" width="20"/>
        <col min="5" max="4" width="20"/>
        <col min="bad" max="16384" width="20"/>"#
    );
    // The last declaration clips to 576 columns: 61 * 16,384 + 576 = 1,000,000.
    let cols = format!("{noise}{}<col min=\"15809\" max=\"4294967295\" width=\"20\"/>", full.repeat(61));
    let body = format!("<cols>{cols}</cols><sheetData/>");
    let (wb, _) = read_xlsx(&minimal(&body, &[], "", "")).unwrap();
    let sheet = wb.sheet(0).unwrap();
    assert_eq!(sheet.cols.len(), 16_384);
    assert_eq!(sheet.cols.get(&15_807).unwrap().size, Some(crate::tables::col_width_to_px(10.0)));
    assert_eq!(sheet.cols.get(&15_808).unwrap().size, Some(crate::tables::col_width_to_px(20.0)));
    assert_eq!(sheet.cols.get(&16_383).unwrap().size, Some(crate::tables::col_width_to_px(20.0)));

    let body = format!("<cols>{cols}<col min=\"1\" max=\"1\" hidden=\"1\"/></cols><sheetData/>");
    assert!(matches!(read_xlsx(&minimal(&body, &[], "", "")), Err(IoError::TooLarge(_))));
}

#[test]
fn ordinary_overlapping_column_ranges_keep_last_declaration() {
    let styles = r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
      <cellXfs count="2"><xf numFmtId="0"/><xf numFmtId="2"/></cellXfs></styleSheet>"#;
    let rels = r#"<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>"#;
    let body = r#"<cols><col min="1" max="3" width="10" hidden="1" style="1"/></cols>
      <cols><col min="2" max="4" width="20" hidden="0" style="0"/>
      <col min="5" max="5" hidden="1" style="1"/>
      <col min="1" max="5"/></cols><sheetData/>"#;
    let (wb, _) = read_xlsx(&minimal(body, &[("xl/styles.xml", styles)], rels, "")).unwrap();
    let sheet = wb.sheet(0).unwrap();
    assert_eq!(sheet.cols.len(), 5);
    let first = sheet.cols.get(&0).unwrap();
    assert_eq!(first.size, Some(crate::tables::col_width_to_px(10.0)));
    assert!(first.hidden);
    assert_eq!(wb.styles.get(first.style.unwrap()).num_fmt.as_str(), "0.00");
    for col in 1..4 {
        let info = sheet.cols.get(&col).unwrap();
        assert_eq!(info.size, Some(crate::tables::col_width_to_px(20.0)));
        assert!(!info.hidden);
        assert_eq!(info.style, None);
    }
    let last = sheet.cols.get(&4).unwrap();
    assert_eq!(last.size, None);
    assert!(last.hidden);
    assert_eq!(wb.styles.get(last.style.unwrap()).num_fmt.as_str(), "0.00");
}

// ---------------------------------------------------------------------------
// P5-B L3 seeded corruption matrix (FOLLOWUP-PLAN-20261224 §P5-B): truncated
// zip x3, bad XML x3, missing key part x3, over-limit declaration x2, all
// generated from a fixed-seed LCG so the denominator is reproducible. The
// hand-written cases above stay; these add the seeded sweep and the
// "error or warning is reachable" assertion per case.

struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.0 >> 11
    }
}

fn error_or_warning_reachable(bytes: &[u8]) -> bool {
    match read_xlsx(bytes) {
        Err(_) => true,
        Ok((_, report)) => !report.warnings.is_empty(),
    }
}

#[test]
fn seeded_truncations_and_byte_flips_never_panic() {
    let good = write_xlsx(&cella_model::Workbook::new()).unwrap();
    let mut lcg = Lcg(0xC31_1A0);
    // Truncated zip x3 at seeded cut points: the end-of-central-directory is
    // gone, so the failure must reach the caller as an error or a warning.
    for case in 0..3 {
        let cut = 1 + (lcg.next() % (good.len() as u64 - 1)) as usize;
        assert!(error_or_warning_reachable(&good[..cut]), "truncation case {case} at {cut} reported nothing");
    }
    // Seeded single-byte flips x40: whatever survives the reader must still
    // write out and read back (no panic, no half-model that breaks saving).
    for case in 0..40 {
        let pos = (lcg.next() % good.len() as u64) as usize;
        let mut bytes = good.clone();
        bytes[pos] ^= 0xFF;
        if let Ok((wb, _)) = read_xlsx(&bytes) {
            let out = write_xlsx(&wb).unwrap();
            read_xlsx(&out).unwrap();
        }
        let _ = case;
    }
}

#[test]
fn seeded_bad_xml_and_missing_parts_report() {
    // Bad XML x3, each on a component the workbook actually requires: the
    // workbook part itself, styles (a cell carries s="1"), and the workbook
    // relationships. [Content_Types].xml is not parsed by this reader, so a
    // broken one is silently tolerated and is not a case here; truncated
    // worksheet XML is covered by deeply_nested_and_broken_xml, and shared
    // strings stream tolerantly (see the rels case below).
    let broken_wb = make_zip(&[
        ("_rels/.rels", super::ROOT_RELS.as_bytes()),
        ("[Content_Types].xml", super::CT.as_bytes()),
        ("xl/workbook.xml", b"<workbook><sheets><sheet"),
    ]);
    assert!(error_or_warning_reachable(&broken_wb), "broken workbook.xml reported nothing");
    let styles_rel =
        r#"<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>"#;
    let styled = r#"<sheetData><row r="1"><c r="A1" s="1"><v>5</v></c></row></sheetData>"#;
    let broken_styles = minimal(styled, &[("xl/styles.xml", "<styleSheet><<<")], styles_rel, "");
    let styles_reported = match read_xlsx(&broken_styles) {
        Err(_) => true,
        Ok((_, rep)) => rep.warnings.iter().any(|w| w.contains("styles")),
    };
    assert!(styles_reported, "broken styles.xml (used by s=\"1\") reported nothing");
    let shared_rel = r#"<Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings" Target="sharedStrings.xml"/>"#;
    let text_cell = r#"<sheetData><row r="1"><c r="A1" t="s"><v>0</v></c></row></sheetData>"#;
    // Third bad-XML case: the workbook relationships, which the reader
    // parses strictly (pkg.rels propagates the error). Shared strings are
    // deliberately not used here: they stream through a tolerant parser
    // (unmatched ends and truncation keep the strings already read), so a
    // truncated sst is tolerated by design; their absence is covered by the
    // missing-part case below.
    let broken_rels = make_zip(&[
        ("_rels/.rels", super::ROOT_RELS.as_bytes()),
        ("[Content_Types].xml", super::CT.as_bytes()),
        (
            "xl/workbook.xml",
            br#"<?xml version="1.0"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Data" sheetId="1" r:id="rId1"/></sheets></workbook>"#,
        ),
        ("xl/_rels/workbook.xml.rels", b"<<<broken"),
        (
            "xl/worksheets/sheet1.xml",
            br#"<?xml version="1.0"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData/></worksheet>"#,
        ),
    ]);
    assert!(error_or_warning_reachable(&broken_rels), "broken workbook rels reported nothing");

    // Missing key part x3: workbook.xml itself, the styles part the rels
    // declare, the sharedStrings part the rels declare.
    let no_wb = make_zip(&[("_rels/.rels", super::ROOT_RELS.as_bytes()), ("[Content_Types].xml", super::CT.as_bytes())]);
    assert!(matches!(read_xlsx(&no_wb), Err(IoError::Format(_))), "a package without workbook.xml must be a format error");
    // The missing-part cases keep the same materially referencing cells, so
    // the absence is observable: the styled cell needs styles.xml and the
    // t="s" cell needs sharedStrings.xml.
    let no_styles = minimal(styled, &[], styles_rel, "");
    let styles_missing_reported = match read_xlsx(&no_styles) {
        Err(_) => true,
        Ok((_, rep)) => rep.warnings.iter().any(|w| w.contains("missing part") && w.contains("styles")),
    };
    assert!(styles_missing_reported, "missing styles.xml (used by s=\"1\") reported nothing");
    let no_shared = minimal(text_cell, &[], shared_rel, "");
    let shared_missing_reported = match read_xlsx(&no_shared) {
        Err(_) => true,
        Ok((_, rep)) => rep.warnings.iter().any(|w| w.contains("missing part") && w.contains("sharedStrings")),
    };
    assert!(shared_missing_reported, "missing sharedStrings.xml (used by t=\"s\") reported nothing");
}

#[test]
fn seeded_over_limit_declarations_are_refused_on_other_parts() {
    // Over-limit declaration x2 on parts other than the worksheet (the
    // worksheet case is zip_bomb_is_rejected above): refused on the declared
    // size before decompression, with the reader's own cap.
    let Ok(over) = u32::try_from(crate::max_part() + 1) else { return };
    let body = "<sheetData><row r=\"1\"><c r=\"A1\"><v>7</v></c></row></sheetData>";
    let bytes = declaring(minimal(body, &[], "", ""), "xl/workbook.xml", over);
    assert!(matches!(read_xlsx(&bytes), Err(IoError::TooLarge(_))), "workbook.xml over the cap must be refused");
    let styles = r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"/>"#;
    // The styles part is only opened through its relationship, so declare one.
    let styles_rel =
        r#"<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>"#;
    let bytes = declaring(minimal(body, &[("xl/styles.xml", styles)], styles_rel, ""), "xl/styles.xml", over);
    assert!(matches!(read_xlsx(&bytes), Err(IoError::TooLarge(_))), "styles.xml over the cap must be refused");
}

/// P5-B probe (lead review): a shared-strings part truncated mid-text still
/// recovers the referenced string's visible prefix (the streaming parser
/// closes unclosed elements at EOF); truncated mid-tag, the strings already
/// read survive and the damage is signalled — by the "shared strings are
/// damaged" warning, or by the missing-reference warning when a cell points
/// past what was kept. Neither case may fail the whole open.
#[test]
fn truncated_shared_strings_recover_visible_prefix() {
    use cella_core::CellRef;
    let shared_rel = r#"<Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings" Target="sharedStrings.xml"/>"#;
    let body = r#"<sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c></row></sheetData>"#;
    // EOF inside the referenced string's text: the visible prefix recovers.
    let mid_text = minimal(body, &[("xl/sharedStrings.xml", "<sst count=\"1\" uniqueCount=\"1\"><si><t>oops")], shared_rel, "");
    let (wb, _) = read_xlsx(&mid_text).expect("a part truncated mid-text still opens");
    let s = wb.sheet(0).unwrap();
    assert_eq!(s.value(CellRef::new(0, 0)), cella_core::Value::text("oops"), "the visible prefix is recovered");
    // EOF inside the second string's tag: the first string survives whole and
    // the loss is signalled, never silently empty.
    let mid_tag = minimal(body, &[("xl/sharedStrings.xml", "<sst count=\"2\" uniqueCount=\"2\"><si><t>first</t></si><si><t")], shared_rel, "");
    let (wb, rep) = read_xlsx(&mid_tag).expect("a part truncated mid-tag still opens");
    let s = wb.sheet(0).unwrap();
    assert_eq!(s.value(CellRef::new(0, 0)), cella_core::Value::text("first"), "the complete string before the cut survives");
    assert!(
        rep.warnings.iter().any(|w| w.contains("shared strings are damaged") || w.contains("missing shared strings")),
        "the truncated second string is signalled, got no such warning: {:?}",
        rep.warnings
    );
}
