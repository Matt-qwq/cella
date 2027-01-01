//! R (per-chunk row buffer reuse): the parallel chunk decoder reuses one `Vec<DecodedCell>` per
//! chunk instead of allocating a fresh vector for every row. These tests are the R01/R02/C01
//! matrix from `plan/xlsx-open-v2/verification.md` §5.2.
//!
//! The chunked plan is exercised for real by fixtures whose rows region is over 4 MiB (the
//! planner's piece size); `FillReuseStats::chunks_started` proves that `decode_chunk` ran. Every
//! fixture is read whole-sequential, whole-chunked and streamed, and the workbooks are compared
//! cell by cell (value, formula, style, rich texts, cell pictures, row LineInfo) plus warnings.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use cella_core::{CellRef, Value};
use cella_model::{CellPicture, Sheet, StyleId, Workbook};

use super::{CT, ROOT_RELS, make_zip, minimal};
use crate::progress::Progress;
use crate::read::read_xlsx_with;
use crate::sheet_read::{FillReuseStats, ReadPlan};
use crate::{ReadOptions, read_xlsx_file_with_progress};

fn at(s: &str) -> CellRef {
    CellRef::parse(s).expect("address")
}

fn stats() -> Arc<FillReuseStats> {
    Arc::new(FillReuseStats::default())
}

fn whole_plan(stats: Option<Arc<FillReuseStats>>) -> ReadPlan {
    ReadPlan { stream_min: u64::MAX, window: usize::MAX, chunk_min: usize::MAX, fill_stats: stats, ..ReadPlan::default() }
}

fn chunked_plan(stats: Option<Arc<FillReuseStats>>) -> ReadPlan {
    ReadPlan { stream_min: u64::MAX, window: usize::MAX, chunk_min: 256, fill_stats: stats, ..ReadPlan::default() }
}

fn streamed_plan(stats: Option<Arc<FillReuseStats>>, window: usize) -> ReadPlan {
    ReadPlan { stream_min: 0, window, chunk_min: 256, fill_stats: stats, ..ReadPlan::default() }
}

fn open(bytes: &[u8], plan: ReadPlan) -> (Workbook, Vec<String>) {
    let (wb, report) = read_xlsx_with(bytes, plan).expect("read");
    (wb, report.warnings)
}

fn open_body(body: &str, plan: ReadPlan) -> (Workbook, Vec<String>) {
    open(&minimal(body, &[("xl/styles.xml", STYLES)], STYLES_REL, ""), plan)
}

fn sheet(wb: &Workbook) -> &Sheet {
    wb.sheet(0).expect("sheet")
}

fn value(wb: &Workbook, a: &str) -> Value {
    sheet(wb).value(at(a))
}

fn col_name(mut n: u32) -> String {
    let mut out = Vec::new();
    loop {
        out.push(b'A' + (n % 26) as u8);
        n /= 26;
        if n == 0 {
            break;
        }
        n -= 1;
    }
    out.iter().rev().map(|b| char::from(*b)).collect()
}

fn assert_same_workbook(a: &Workbook, b: &Workbook, what: &str) {
    assert_eq!(a.sheets.len(), b.sheets.len(), "{what}: sheet count");
    for (sa, sb) in a.sheets.iter().zip(&b.sheets) {
        assert_eq!(sa.name, sb.name, "{what}: sheet name");
        assert_eq!(sa.cells.len(), sb.cells.len(), "{what}: {} cell count", sa.name);
        for (at_, cell) in sa.cells.iter() {
            let other = sb.cells.get(at_).unwrap_or_else(|| panic!("{what}: cell {at_:?} missing"));
            assert!(cell == other, "{what}: cell {at_:?} differs ({cell:?} vs {other:?})");
            assert_eq!(cell.value, other.value, "{what}: value at {at_:?}");
            assert_eq!(cell.style, other.style, "{what}: style at {at_:?}");
            match (&cell.formula, &other.formula) {
                (Some(f), Some(g)) => {
                    assert_eq!(f.text_at(at_), g.text_at(at_), "{what}: formula text at {at_:?}");
                    assert_eq!(f.text.is_some(), g.text.is_some(), "{what}: fallback text at {at_:?}");
                    assert_eq!(f.shape().map(|s| s.spelling()), g.shape().map(|s| s.spelling()), "{what}: shape spelling at {at_:?}");
                    assert_eq!(f.shape().map(|s| s.fits(at_)), g.shape().map(|s| s.fits(at_)), "{what}: shape fits at {at_:?}");
                    assert_eq!(
                        crate::fmla::file_text(f, at_).into_owned(),
                        crate::fmla::file_text(g, at_).into_owned(),
                        "{what}: file text at {at_:?}"
                    );
                    assert_eq!(f.dynamic, g.dynamic, "{what}: dynamic at {at_:?}");
                    assert_eq!(f.array, g.array, "{what}: array range at {at_:?}");
                }
                (None, None) => {}
                _ => panic!("{what}: formula presence differs at {at_:?}"),
            }
        }
        assert_eq!(sa.rows, sb.rows, "{what}: row settings");
        assert_eq!(sa.cols, sb.cols, "{what}: column widths");
        assert_eq!(sa.merges, sb.merges, "{what}: merges");
        assert_eq!(sa.freeze, sb.freeze, "{what}: freeze panes");
        assert_eq!(sa.validations, sb.validations, "{what}: validations");
        assert_eq!(sa.autofilter, sb.autofilter, "{what}: autofilter");
        assert_eq!(sa.tab_color, sb.tab_color, "{what}: tab colour");
        assert_eq!(sa.cond_formats, sb.cond_formats, "{what}: conditional formats");
        assert_eq!(sa.print, sb.print, "{what}: page setup");
        assert_eq!(sa.default_col_width, sb.default_col_width, "{what}: default column width");
        assert_eq!(sa.default_row_height, sb.default_row_height, "{what}: default row height");
        assert_eq!(sa.rich_texts, sb.rich_texts, "{what}: rich texts");
        assert_eq!(sa.cell_pictures, sb.cell_pictures, "{what}: cell pictures");
        assert_eq!(sa.spill_ranges, sb.spill_ranges, "{what}: spill ranges");
        assert_eq!(sa.has_external_refs, sb.has_external_refs, "{what}: external flag");
    }
}

fn assert_same(a: &Workbook, aw: &[String], b: &Workbook, bw: &[String], what: &str) {
    assert_eq!(aw, bw, "{what}: warnings");
    assert_same_workbook(a, b, what);
}

/// An original 1x1 green RGB PNG, stored DEFLATE block with Adler-32 and PNG CRC-32.
fn png() -> Vec<u8> {
    fn chunk(out: &mut Vec<u8>, kind: &[u8], body: &[u8]) {
        out.extend_from_slice(&(body.len() as u32).to_be_bytes());
        out.extend_from_slice(kind);
        out.extend_from_slice(body);
        let mut crc = !0u32;
        for &byte in kind.iter().chain(body) {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                crc = (crc >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(crc & 1));
            }
        }
        out.extend_from_slice(&(!crc).to_be_bytes());
    }
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    chunk(&mut png, b"IHDR", &[0, 0, 0, 1, 0, 0, 0, 1, 8, 2, 0, 0, 0]);
    let pixel = [0u8, 28, 170, 72];
    let mut zlib = vec![0x78, 0x01, 1, 4, 0, 0xfb, 0xff];
    zlib.extend_from_slice(&pixel);
    let (mut a, mut b) = (1u32, 0u32);
    for n in pixel {
        a += u32::from(n);
        b += a;
    }
    zlib.extend_from_slice(&((b << 16) | a).to_be_bytes());
    chunk(&mut png, b"IDAT", &zlib);
    chunk(&mut png, b"IEND", &[]);
    png
}

const STYLES: &str = r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts><fills count="1"><fill><patternFill patternType="none"/></fill></fills><borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="2"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0" applyAlignment="1"><alignment horizontal="right"/></xf></cellXfs><cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles></styleSheet>"#;
const STYLES_REL: &str =
    r#"<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>"#;
const SST_REL: &str = r#"<Relationship Id="rId9" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings" Target="sharedStrings.xml"/>"#;
const SHARED_STRINGS: &str = r#"<?xml version="1.0"?><sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="2" uniqueCount="2"><si><r><rPr><b/></rPr><t>rich</t></r><r><t>text</t></r></si><si><t>richtext</t></si></sst>"#;
const METADATA: &str = r#"<?xml version="1.0"?><metadata xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:rv="http://schemas.microsoft.com/office/spreadsheetml/2017/richdata"><metadataTypes count="1"><metadataType name="XLRICHVALUE"/></metadataTypes><futureMetadata name="XLRICHVALUE" count="1"><bk><extLst><ext uri="{3E2802C4-A4D2-4D8B-9148-E3BE6C30E623}"><rv:rvb i="0"/></ext></extLst></bk></futureMetadata><valueMetadata count="1"><bk><rc t="1" v="0"/></bk></valueMetadata></metadata>"#;
const RICH_VALUES: &str = r#"<?xml version="1.0"?><rvData xmlns="http://schemas.microsoft.com/office/spreadsheetml/2017/richdata" count="1"><rv s="0"><v>green &amp; &lt;image&gt;</v><v>0</v><v>5</v></rv></rvData>"#;
const RICH_STRUCTURES: &str = r#"<?xml version="1.0"?><rvStructures xmlns="http://schemas.microsoft.com/office/spreadsheetml/2017/richdata" count="1"><s t="_localImage"><k n="Text" t="s"/><k n="_rvRel:LocalImageIdentifier" t="i"/><k n="CalcOrigin" t="i"/></s></rvStructures>"#;
const RICH_IMAGES: &str = r#"<?xml version="1.0"?><richValueRels xmlns="http://schemas.microsoft.com/office/spreadsheetml/2022/richvaluerel" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><rel r:id="img1"/></richValueRels>"#;
const RICH_IMAGE_RELS: &str = r#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="img1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../media/original.bin"/></Relationships>"#;
const R01_WORKBOOK: &str = r#"<?xml version="1.0"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Data" sheetId="1" r:id="rId1"/></sheets></workbook>"#;
const R01_RELS: &str = r#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/><Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings" Target="sharedStrings.xml"/><Relationship Id="rId4" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/sheetMetadata" Target="metadata.xml"/><Relationship Id="rId5" Type="http://schemas.microsoft.com/office/2017/06/relationships/rdRichValue" Target="rich/values.xml"/><Relationship Id="rId6" Type="http://schemas.microsoft.com/office/2017/06/relationships/rdRichValueStructure" Target="rich/structures.xml"/><Relationship Id="rId7" Type="http://schemas.microsoft.com/office/2022/10/relationships/richValueRel" Target="rich/images.xml"/></Relationships>"#;

const WIDE_COLS: u32 = 12_000;
const PAD_LEN: usize = 800;

fn append_wide_row(body: &mut String, r: u32) {
    body.push_str(&format!("<row r=\"{r}\">"));
    for c in 0..WIDE_COLS {
        let l = col_name(c);
        if c == 10 {
            // Duplicate column: the later cell must win, as it does in the whole read.
            body.push_str(&format!("<c r=\"{l}{r}\"><v>111</v></c><c r=\"{l}{r}\"><v>222</v></c>"));
        } else if c == 100 && r == 3000 {
            body.push_str(&format!("<c r=\"{l}{r}\"><v>333</v></c><c r=\"{l}{r}\"><v>444</v></c>"));
        } else {
            let v = u64::from(r) * 100_000 + u64::from(c);
            body.push_str(&format!("<c r=\"{l}{r}\"><v>{v}</v></c>"));
        }
    }
    if r == 3000 {
        body.push_str("<c r=\"XFD3000\"><v>16384</v></c>");
    }
    body.push_str("</row>");
}

fn append_text_pad_row(body: &mut String, r: u32, pad: &str) {
    body.push_str(&format!("<row r=\"{r}\"><c r=\"A{r}\" t=\"str\"><v>{pad}</v></c></row>"));
}

/// R01 fixture: narrow row, custom-format row, a 12,000-cell row ending at XFD in the second
/// chunk, an empty self-closing row, a wrong-row cell, rich text (inline and shared, with a plain
/// twin), a cell picture, and hidden/height row settings. The rows region is over 4 MiB so the
/// planner really cuts it into chunks.
fn r01_fixture() -> Vec<u8> {
    let pad = "p".repeat(PAD_LEN);
    let mut body = String::from("<sheetData>");
    body.push_str(r#"<row r="1" ht="22.5" customHeight="1" hidden="1"><c r="A1"><v>1</v></c><c r="B1" s="1"><f>A1+1</f><v>2</v></c><c r="C1"/><c r="D1" t="inlineStr"><is><r><rPr><i/></rPr><t>in</t></r><r><t>line</t></r></is></c><c r="E1" t="s"><v>0</v></c><c r="F1" t="s"><v>1</v></c></row>"#);
    body.push_str(r#"<row r="2" ht="30" customHeight="1" customFormat="1" s="1"><c r="A2"><v>2</v></c></row>"#);
    append_wide_row(&mut body, 3);
    body.push_str(r#"<row r="4"><c r="A4"><v>4</v></c><c r="B4"><v>40</v></c><c r="D4" t="inlineStr"><is><r><rPr><b/></rPr><t>after</t></r><r><t>wide</t></r></is></c><c r="E4" t="e" vm="1"><v>#VALUE!</v></c></row>"#);
    body.push_str(r#"<row r="5" ht="18" customHeight="1"/>"#);
    body.push_str(r#"<row r="6"><c r="A6"><v>6</v></c><c r="Z6000"><v>99</v></c></row>"#);
    for r in 7..=2999 {
        append_text_pad_row(&mut body, r, &pad);
    }
    append_wide_row(&mut body, 3000);
    for r in 3001..=4999 {
        append_text_pad_row(&mut body, r, &pad);
    }
    body.push_str(r#"<row r="5000" ht="14" customHeight="1"><c r="A5000"><v>5000</v></c></row>"#);
    body.push_str("</sheetData>");
    let sheet = format!(
        r#"<?xml version="1.0"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">{body}</worksheet>"#
    );
    assert!(body.len() > 4 * 1024 * 1024, "R01 rows region is {} bytes, over the chunk piece size", body.len());
    let image = png();
    let parts: Vec<(&str, &[u8])> = vec![
        ("[Content_Types].xml", CT.as_bytes()),
        ("_rels/.rels", ROOT_RELS.as_bytes()),
        ("xl/workbook.xml", R01_WORKBOOK.as_bytes()),
        ("xl/_rels/workbook.xml.rels", R01_RELS.as_bytes()),
        ("xl/worksheets/sheet1.xml", sheet.as_bytes()),
        ("xl/styles.xml", STYLES.as_bytes()),
        ("xl/sharedStrings.xml", SHARED_STRINGS.as_bytes()),
        ("xl/metadata.xml", METADATA.as_bytes()),
        ("xl/rich/values.xml", RICH_VALUES.as_bytes()),
        ("xl/rich/structures.xml", RICH_STRUCTURES.as_bytes()),
        ("xl/rich/images.xml", RICH_IMAGES.as_bytes()),
        ("xl/rich/_rels/images.xml.rels", RICH_IMAGE_RELS.as_bytes()),
        ("xl/media/original.bin", image.as_slice()),
    ];
    make_zip(&parts)
}

/// R01: rows are isolated across a reused per-row buffer, in real chunks and across stream
/// windows; rich text, pictures, row settings, duplicate columns, strays and warnings match the
/// whole read.
#[test]
fn r01_row_isolation_across_chunks_and_windows() {
    let bytes = r01_fixture();
    let whole_stats = stats();
    let (whole, whole_warn) = open(&bytes, whole_plan(Some(whole_stats.clone())));
    assert_eq!(whole_stats.chunks_started(), 0, "the whole plan runs no chunks");
    assert!(whole_warn.is_empty(), "R01 fixture warnings: {whole_warn:?}");

    let chunk_stats = stats();
    let (chunked, chunked_warn) = open(&bytes, chunked_plan(Some(chunk_stats.clone())));
    assert!(chunk_stats.chunks_started() >= 2, "chunked plan started {} chunks", chunk_stats.chunks_started());
    println!("R01 chunks_started={} cells={}", chunk_stats.chunks_started(), sheet(&chunked).cells.len());

    let stream_stats = stats();
    let (streamed, streamed_warn) = open(&bytes, streamed_plan(Some(stream_stats.clone()), 8192));

    assert_same(&whole, &whole_warn, &chunked, &chunked_warn, "r01 chunked vs whole");
    assert_same(&whole, &whole_warn, &streamed, &streamed_warn, "r01 streamed vs whole");

    let expected_picture = CellPicture { data: png(), mime: "image/png".into(), alt: "green & <image>".into() };
    for (wb, what) in [(&whole, "whole"), (&chunked, "chunked"), (&streamed, "streamed")] {
        let s = sheet(wb);
        assert_eq!(value(wb, "A1"), Value::Number(1.0), "{what}: A1");
        let b1 = s.cell(at("B1")).expect("B1");
        assert_eq!(b1.formula.as_ref().and_then(|f| f.text_at(at("B1"))).as_deref(), Some("A1+1"), "{what}: B1 formula");
        assert_eq!(b1.value, Value::Number(2.0), "{what}: B1 cache");
        assert_ne!(b1.style, StyleId::DEFAULT, "{what}: B1 style");
        assert_eq!(value(wb, "C1"), Value::Empty, "{what}: empty cell");
        assert_eq!(value(wb, "D1"), Value::text("inline"), "{what}: inline rich text value");
        assert_eq!(value(wb, "E1"), Value::text("richtext"), "{what}: shared rich text value");
        assert_eq!(value(wb, "F1"), Value::text("richtext"), "{what}: plain shared text value");

        let r1 = s.rows.get(&0).expect("row 1 settings");
        assert!(r1.hidden && r1.custom && r1.size.is_some(), "{what}: row 1 hidden/height: {r1:?}");
        let r2 = s.rows.get(&1).expect("row 2 settings");
        assert!(r2.size.is_some() && r2.style.is_some(), "{what}: row 2 height/style: {r2:?}");

        let k3 = s.cell(at("K3")).expect("K3");
        assert_eq!(k3.value, Value::Number(222.0), "{what}: later duplicate column K3 wins");
        assert_eq!(value(wb, "XFD3000"), Value::Number(16384.0), "{what}: XFD3000");
        let dup = format!("{}3000", col_name(100));
        assert_eq!(value(wb, &dup), Value::Number(444.0), "{what}: later duplicate column {dup} wins");

        let mut cols: Vec<u32> = s.cells.iter().filter(|(c, _)| c.row == 3).map(|(c, _)| c.col).collect();
        cols.sort_unstable();
        assert_eq!(cols, vec![0, 1, 3, 4], "{what}: row 4 has only its own cells (plus picture)");
        assert_eq!(value(wb, "A4"), Value::Number(4.0), "{what}: A4");
        assert_eq!(value(wb, "B4"), Value::Number(40.0), "{what}: B4");
        assert_eq!(value(wb, "D4"), Value::text("afterwide"), "{what}: D4");

        let r5 = s.rows.get(&4).expect("row 5 settings");
        assert!(r5.custom && r5.size.is_some(), "{what}: row 5 empty row height");
        assert!(s.cells.iter().all(|(c, _)| c.row != 4), "{what}: empty row 5 has no cells");

        let mut r6: Vec<u32> = s.cells.iter().filter(|(c, _)| c.row == 5).map(|(c, _)| c.col).collect();
        r6.sort_unstable();
        assert_eq!(r6, vec![0], "{what}: row 6 keeps only its own cell; stray Z6000 is separate");
        assert_eq!(value(wb, "A6"), Value::Number(6.0), "{what}: A6");
        assert_eq!(value(wb, "Z6000"), Value::Number(99.0), "{what}: wrong-row cell Z6000");
        assert_eq!(value(wb, "A5000"), Value::Number(5000.0), "{what}: last row");

        let d1 = s.rich_texts.get(&at("D1")).expect("D1 rich runs");
        assert_eq!(d1.len(), 2, "{what}: D1 runs");
        assert_eq!((d1[0].text.as_str(), d1[0].italic), ("in", true), "{what}: D1 run 0");
        assert_eq!((d1[1].text.as_str(), d1[1].italic), ("line", false), "{what}: D1 run 1");
        let e1 = s.rich_texts.get(&at("E1")).expect("E1 rich runs");
        assert_eq!((e1[0].text.as_str(), e1[0].bold), ("rich", true), "{what}: E1 run 0");
        assert_eq!(e1[1].text.as_str(), "text", "{what}: E1 run 1");
        assert!(!s.rich_texts.contains_key(&at("F1")), "{what}: plain twin F1 has no runs");
        let d4 = s.rich_texts.get(&at("D4")).expect("D4 rich runs");
        assert_eq!((d4[0].text.as_str(), d4[0].bold), ("after", true), "{what}: D4 run 0");
        assert_eq!(d4[1].text.as_str(), "wide", "{what}: D4 run 1");

        assert_eq!(s.cell_pictures.len(), 1, "{what}: one cell picture");
        assert_eq!(s.cell_pictures.get(&at("E4")).map(Arc::as_ref), Some(&expected_picture), "{what}: picture E4");
    }
}

/// R02 main fixture: repeated/out-of-order/out-of-range row numbers, a missing `</row>` before a
/// valid row, an empty self-closing row with an extra `</row>`, a wrong-row cell and a trailing
/// row without its closing tag. Over 4 MiB so the chunked plan really runs chunks.
fn r02_malformed_fixture() -> String {
    let pad = "q".repeat(PAD_LEN);
    let mut body = String::from("<sheetData>");
    body.push_str(r#"<row r="2"><c r="A2"><v>1</v></c></row>"#);
    body.push_str(r#"<row r="2"><c r="A2"><v>2</v></c><c r="B2"><v>22</v></c></row>"#);
    body.push_str(r#"<row r="15"><c r="A15"><v>15</v></c></row>"#);
    body.push_str(r#"<row r="4"><c r="A4"><v>4</v></c></row>"#);
    body.push_str(r#"<row r="0"><c r="A1"><v>100</v></c></row>"#);
    body.push_str(r#"<row r="2000000"><c r="A2000000"><v>200</v></c></row>"#);
    body.push_str(r#"<row r="10"><c r="A10"><v>10</v></c><row r="11"><c r="A11"><v>11</v></c></row>"#);
    body.push_str(r#"<row r="12"/></row>"#);
    body.push_str(r#"<row r="13"><c r="B13"><v>13</v></c><c r="Z6000"><v>77</v></c></row>"#);
    for r in 20..=5200 {
        append_text_pad_row(&mut body, r, &pad);
    }
    // The final row never closes: the scanner synthesizes its RowEnd at end of input, so it must
    // be packed exactly once.
    body.push_str(r#"<row r="5201"><c r="A5201"><v>5201</v></c>"#);
    body.push_str("</sheetData>");
    assert!(body.len() > 4 * 1024 * 1024, "R02 rows region is {} bytes, over the chunk piece size", body.len());
    body
}

/// R02: malformed row events keep/drop exactly what the whole read does, the last row is packed
/// once, and warnings agree across whole, chunked and streamed reads.
#[test]
fn r02_malformed_rows_match_whole_read() {
    let body = r02_malformed_fixture();
    let whole_stats = stats();
    let (whole, whole_warn) = open_body(&body, whole_plan(Some(whole_stats.clone())));
    assert_eq!(whole_stats.chunks_started(), 0);

    let chunk_stats = stats();
    let (chunked, chunked_warn) = open_body(&body, chunked_plan(Some(chunk_stats.clone())));
    assert!(chunk_stats.chunks_started() >= 2, "chunked plan started {} chunks", chunk_stats.chunks_started());
    println!("R02 malformed chunks_started={}", chunk_stats.chunks_started());

    let (streamed, streamed_warn) = open_body(&body, streamed_plan(None, 8192));

    assert_same(&whole, &whole_warn, &chunked, &chunked_warn, "r02 malformed chunked vs whole");
    assert_same(&whole, &whole_warn, &streamed, &streamed_warn, "r02 malformed streamed vs whole");
    assert!(whole_warn.iter().any(|w| w.contains("2 cells or rows outside")), "dropped warning: {whole_warn:?}");

    for (wb, what) in [(&whole, "whole"), (&chunked, "chunked"), (&streamed, "streamed")] {
        assert_eq!(value(wb, "A2"), Value::Number(2.0), "{what}: repeated row 2 last write wins");
        assert_eq!(value(wb, "B2"), Value::Number(22.0), "{what}: repeated row 2 keeps both cells");
        assert_eq!(value(wb, "A15"), Value::Number(15.0), "{what}: out-of-order row 15");
        assert_eq!(value(wb, "A4"), Value::Number(4.0), "{what}: out-of-order row 4");
        assert_eq!(value(wb, "A1"), Value::Empty, "{what}: invalid row 0 cell dropped");
        assert!(sheet(wb).cells.iter().all(|(c, _)| c.row != 1_999_999), "{what}: out-of-range row cell dropped");
        assert_eq!(value(wb, "A10"), Value::Empty, "{what}: row without RowEnd dropped");
        assert_eq!(value(wb, "A11"), Value::Number(11.0), "{what}: valid row after missing RowEnd");
        assert!(sheet(wb).cells.iter().all(|(c, _)| c.row != 11), "{what}: empty self-closing row 12 has no cells");
        assert_eq!(value(wb, "B13"), Value::Number(13.0), "{what}: B13");
        assert_eq!(value(wb, "Z6000"), Value::Number(77.0), "{what}: wrong-row cell Z6000");
        assert_eq!(value(wb, "A5201"), Value::Number(5201.0), "{what}: trailing row is packed once");
    }
}

/// R02 window cuts: a long inline rich string and a long inline plain string span many 512-byte
/// stream windows; text and runs survive the cuts and match the whole read.
#[test]
fn r02_window_cuts_keep_rich_text() {
    let long = "x".repeat(2400);
    let body = format!(
        "<sheetData><row r=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><r><rPr><b/></rPr><t>{long}</t></r><r><t>tail</t></r></is></c></row><row r=\"2\"><c r=\"A2\" t=\"inlineStr\"><is><t>{long}</t></is></c><c r=\"B2\" t=\"s\"><v>0</v></c></row></sheetData>"
    );
    let sst = r#"<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="1" uniqueCount="1"><si><r><rPr><i/></rPr><t>shared</t></r><r><t> rich</t></r></si></sst>"#;
    let rels = format!("{STYLES_REL}{SST_REL}");
    let bytes = minimal(&body, &[("xl/sharedStrings.xml", sst), ("xl/styles.xml", STYLES)], &rels, "");

    let (whole, whole_warn) = open(&bytes, whole_plan(None));
    let (chunked, chunked_warn) = open(&bytes, chunked_plan(None));
    let (streamed, streamed_warn) = open(&bytes, streamed_plan(None, 512));
    assert_same(&whole, &whole_warn, &chunked, &chunked_warn, "r02 window chunked vs whole");
    assert_same(&whole, &whole_warn, &streamed, &streamed_warn, "r02 window streamed vs whole");
    assert!(whole_warn.is_empty(), "window fixture warnings: {whole_warn:?}");

    for (wb, what) in [(&whole, "whole"), (&chunked, "chunked"), (&streamed, "streamed")] {
        let s = sheet(wb);
        assert_eq!(value(wb, "A1"), Value::text(format!("{long}tail")), "{what}: A1 text");
        let runs = s.rich_texts.get(&at("A1")).expect("A1 rich runs");
        assert_eq!(runs.len(), 2, "{what}: A1 runs");
        assert_eq!(runs[0].text, long, "{what}: A1 long run");
        assert!(runs[0].bold, "{what}: A1 long run bold");
        assert_eq!(runs[1].text, "tail", "{what}: A1 tail");
        assert_eq!(value(wb, "A2"), Value::text(long.clone()), "{what}: A2 text");
        assert!(!s.rich_texts.contains_key(&at("A2")), "{what}: A2 plain inline has no runs");
        assert_eq!(value(wb, "B2"), Value::text("shared rich"), "{what}: B2 shared text");
        let b2 = s.rich_texts.get(&at("B2")).expect("B2 shared rich runs");
        assert_eq!((b2[0].text.as_str(), b2[0].italic), ("shared", true), "{what}: B2 run 0");
        assert_eq!(b2[1].text.as_str(), " rich", "{what}: B2 run 1");
    }
}

/// R02 malformed edge from A0's chunk decoder: an invalid RowStart while a row is still open
/// leaves that pending row and its cells alive, and the next RowEnd packs it. The sequential read
/// drops the pending row when it clears its row buffer on the invalid RowStart, so the chunked
/// candidate is checked against the A0 chunk behaviour instead of against the whole read.
fn r02_invalid_row_start_fixture() -> String {
    let pad = "r".repeat(PAD_LEN);
    let mut body = String::from("<sheetData>");
    // Row 2 opens; two invalid RowStarts arrive before its RowEnd. Their cells are skipped by
    // `skip_row`; row 2 stays pending and is packed by the single RowEnd.
    body.push_str(r#"<row r="2"><c r="A2"><v>2</v></c><row r="0"><c r="A1"><v>99</v></c><row r="2000000"><c r="A1"><v>98</v></c></row>"#);
    body.push_str(r#"<row r="5"><c r="A5"><v>5</v></c></row>"#);
    for r in 10..=5200 {
        append_text_pad_row(&mut body, r, &pad);
    }
    body.push_str("</sheetData>");
    assert!(body.len() > 4 * 1024 * 1024, "invalid-RowStart rows region is {} bytes", body.len());
    body
}

#[test]
fn r02_invalid_row_start_keeps_pending_row_like_a0_chunks() {
    let body = r02_invalid_row_start_fixture();
    let chunk_stats = stats();
    let (chunked, chunked_warn) = open_body(&body, chunked_plan(Some(chunk_stats.clone())));
    assert!(chunk_stats.chunks_started() >= 2, "chunked plan started {} chunks", chunk_stats.chunks_started());
    println!("R02 invalid-row chunks_started={}", chunk_stats.chunks_started());

    let (whole, whole_warn) = open_body(&body, whole_plan(None));
    let (streamed, streamed_warn) = open_body(&body, streamed_plan(None, 8192));

    assert_eq!(chunked_warn, whole_warn, "warnings agree even though the row outcome differs");
    assert_eq!(whole_warn, streamed_warn, "streamed matches whole warnings");
    assert!(whole_warn.iter().any(|w| w.contains("2 cells or rows outside")), "dropped warning: {whole_warn:?}");

    // A0 chunk behaviour: row 2 and its A2 survive the invalid RowStarts; the invalid rows' cells
    // (both named A1) are skipped, and row 5 is unaffected.
    assert_eq!(value(&chunked, "A2"), Value::Number(2.0), "chunked packs the pending row 2");
    assert_eq!(value(&chunked, "A5"), Value::Number(5.0), "chunked row 5");
    assert_eq!(value(&chunked, "A1"), Value::Empty, "invalid-row cells are skipped");

    // Sequential (whole and streamed) drops row 2 when the first invalid RowStart clears its
    // row buffer, so only A2 differs; everything else is identical.
    assert_eq!(value(&whole, "A2"), Value::Empty, "sequential drops the pending row 2");
    assert_eq!(value(&streamed, "A2"), Value::Empty, "streamed sequential drops the pending row 2");
    assert_eq!(value(&whole, "A5"), Value::Number(5.0), "whole row 5");
    assert_eq!(value(&whole, "A1"), Value::Empty, "whole invalid-row cells skipped");

    let (ws, cs) = (sheet(&whole), sheet(&chunked));
    assert_eq!(cs.cells.len(), ws.cells.len() + 1, "only A2 is extra in the chunked read");
    for (at_, cell) in ws.cells.iter() {
        assert_eq!(cs.cells.get(at_), Some(cell), "cell {at_:?} matches the whole read");
    }
    assert_eq!(ws.rows, cs.rows, "row settings match");
}

/// R02 namespace prefix: prefixed `<x:sheetData>/<x:row>/<x:c>/<x:v>` rows (with a shared rich
/// string) across real chunks and stream windows match the whole read.
#[test]
fn r02_namespace_prefix_matches_whole_read() {
    let pad = "s".repeat(PAD_LEN);
    let mut body = String::from("<x:sheetData>");
    body.push_str(r#"<x:row r="1"><x:c r="A1"><x:v>1</x:v></x:c><x:c r="B1" t="s"><x:v>0</x:v></x:c></x:row>"#);
    body.push_str(r#"<x:row r="2"/><x:row r="3"><x:c r="A3"><x:v>3</x:v></x:c></x:row>"#);
    for r in 10..=5100 {
        body.push_str(&format!("<x:row r=\"{r}\"><x:c r=\"A{r}\" t=\"str\"><x:v>{pad}</x:v></x:c></x:row>"));
    }
    body.push_str(r#"<x:row r="5101"><x:c r="A5101"><x:v>5101</x:v></x:c></x:row>"#);
    body.push_str("</x:sheetData>");
    assert!(body.len() > 4 * 1024 * 1024, "prefix rows region is {} bytes, over the chunk piece size", body.len());
    let sst = r#"<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="1" uniqueCount="1"><si><r><rPr><b/></rPr><t>pre</t></r><r><t>fix</t></r></si></sst>"#;
    let rels = format!("{STYLES_REL}{SST_REL}");
    let bytes = minimal(&body, &[("xl/sharedStrings.xml", sst), ("xl/styles.xml", STYLES)], &rels, "");

    let whole_stats = stats();
    let (whole, whole_warn) = open(&bytes, whole_plan(Some(whole_stats.clone())));
    assert_eq!(whole_stats.chunks_started(), 0);
    let chunk_stats = stats();
    let (chunked, chunked_warn) = open(&bytes, chunked_plan(Some(chunk_stats.clone())));
    assert!(chunk_stats.chunks_started() >= 2, "chunked plan started {} chunks", chunk_stats.chunks_started());
    println!("R02 prefix chunks_started={}", chunk_stats.chunks_started());
    let (streamed, streamed_warn) = open(&bytes, streamed_plan(None, 8192));
    assert_same(&whole, &whole_warn, &chunked, &chunked_warn, "r02 prefix chunked vs whole");
    assert_same(&whole, &whole_warn, &streamed, &streamed_warn, "r02 prefix streamed vs whole");
    assert!(whole_warn.is_empty(), "prefix fixture warnings: {whole_warn:?}");

    for (wb, what) in [(&whole, "whole"), (&chunked, "chunked"), (&streamed, "streamed")] {
        let s = sheet(wb);
        assert_eq!(value(wb, "A1"), Value::Number(1.0), "{what}: A1");
        assert_eq!(value(wb, "B1"), Value::text("prefix"), "{what}: B1 shared rich text");
        let b1 = s.rich_texts.get(&at("B1")).expect("B1 rich runs");
        assert_eq!((b1[0].text.as_str(), b1[0].bold), ("pre", true), "{what}: B1 run 0");
        assert_eq!(b1[1].text.as_str(), "fix", "{what}: B1 run 1");
        assert_eq!(value(wb, "A3"), Value::Number(3.0), "{what}: A3");
        assert!(s.cells.iter().all(|(c, _)| c.row != 1), "{what}: empty prefixed row 2 has no cells");
        assert_eq!(value(wb, "A5101"), Value::Number(5101.0), "{what}: A5101");
    }
}

/// R02 progress: reading a file with the progress counter keeps its fraction non-decreasing and
/// finishes at 1. The rows region is over 8 MiB so the default plan takes the chunked path.
#[test]
fn r02_progress_fraction_never_goes_backwards() {
    const ROWS: u32 = 10_000;
    let pad = "z".repeat(850);
    let mut body = format!(r#"<dimension ref="A1:A{ROWS}"/><sheetData>"#);
    for r in 1..=ROWS {
        body.push_str(&format!("<row r=\"{r}\"><c r=\"A{r}\" t=\"str\"><v>{pad}</v></c></row>"));
    }
    body.push_str("</sheetData>");
    assert!(body.len() > 8 * 1024 * 1024, "progress fixture rows region is {} bytes", body.len());
    let bytes = minimal(&body, &[("xl/styles.xml", STYLES)], STYLES_REL, "");

    let dir = std::env::temp_dir().join(format!("cella-row-buffer-reuse-progress-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join("big.xlsx");
    std::fs::write(&path, &bytes).expect("write fixture");

    let progress = Arc::new(Progress::new());
    let stop = Arc::new(AtomicBool::new(false));
    let poll_progress = progress.clone();
    let poll_stop = stop.clone();
    let poller = std::thread::spawn(move || {
        let mut last = 0.0f32;
        while !poll_stop.load(Ordering::Relaxed) {
            if let Some(f) = poll_progress.fraction() {
                assert!(f >= last, "progress fraction went backwards: {f} < {last}");
                last = f;
            }
            std::thread::yield_now();
        }
    });
    let read = read_xlsx_file_with_progress(&path, ReadOptions::default(), &progress);
    stop.store(true, Ordering::Relaxed);
    poller.join().expect("progress poller");
    let _ = std::fs::remove_dir_all(&dir);

    let (wb, report) = read.expect("read");
    assert!(report.warnings.is_empty(), "progress fixture warnings: {:?}", report.warnings);
    assert_eq!(value(&wb, "A1"), Value::text(pad.clone()), "first row");
    assert_eq!(value(&wb, &format!("A{ROWS}")), Value::text(pad), "last row");
    assert_eq!(progress.fraction(), Some(1.0), "finished progress reaches 1");
}

/// C01 with R: one legal fixture with simple fill formulas (T hits) read whole-sequential,
/// whole-chunked and streamed gives the same workbook; the chunked plan proves chunks started and
/// the T counters prove fills still hit inside chunks.
#[test]
fn c01_whole_chunked_and_streamed_with_fill_hits_match() {
    const ROWS: u32 = 4_000;
    let pad = "c".repeat(1000);
    let mut body = String::from("<sheetData>");
    for r in 1..=ROWS {
        body.push_str(&format!(
            "<row r=\"{r}\"><c r=\"A{r}\"><v>{r}</v></c><c r=\"B{r}\"><f>A{r}*D{r}</f><v>{}</v></c><c r=\"C{r}\" t=\"str\"><v>{pad}</v></c><c r=\"D{r}\"><v>2</v></c></row>",
            r * 2
        ));
    }
    body.push_str("</sheetData>");
    assert!(body.len() > 4 * 1024 * 1024, "C01 rows region is {} bytes, over the chunk piece size", body.len());

    let whole_stats = stats();
    let (whole, whole_warn) = open_body(&body, whole_plan(Some(whole_stats.clone())));
    assert_eq!(whole_stats.chunks_started(), 0, "the whole plan runs no chunks");
    assert_eq!(whole_stats.hits(), u64::from(ROWS - 1), "every row after the first hits");
    assert_eq!(whole_stats.fallbacks(), 0);
    assert!(whole_warn.is_empty(), "C01 warnings: {whole_warn:?}");

    let chunk_stats = stats();
    let (chunked, chunked_warn) = open_body(&body, chunked_plan(Some(chunk_stats.clone())));
    assert!(chunk_stats.chunks_started() >= 2, "chunked plan started {} chunks", chunk_stats.chunks_started());
    println!(
        "C01 chunks_started={} seeds={} hits={} whole_hits={}",
        chunk_stats.chunks_started(),
        chunk_stats.seeds(),
        chunk_stats.hits(),
        whole_stats.hits()
    );
    assert!(chunk_stats.hits() > 0, "fills hit inside chunks too");
    assert_eq!(chunk_stats.fallbacks(), 0);
    assert_eq!(chunk_stats.seeds(), chunk_stats.chunks_started(), "each chunk seeds the fill column once");
    assert_eq!(chunk_stats.hits() + chunk_stats.seeds(), u64::from(ROWS), "every formula row is either a seed or a hit");
    assert_same(&whole, &whole_warn, &chunked, &chunked_warn, "c01 whole vs chunked");

    let stream_stats = stats();
    let (streamed, streamed_warn) = open_body(&body, streamed_plan(Some(stream_stats.clone()), 8192));
    assert_eq!(stream_stats.hits(), u64::from(ROWS - 1), "hits survive streamed window boundaries");
    assert_eq!(stream_stats.fallbacks(), 0);
    assert_eq!(stream_stats.chunks_started(), 0, "window slices stay below the chunk piece size");
    assert_same(&whole, &whole_warn, &streamed, &streamed_warn, "c01 whole vs streamed");
}
