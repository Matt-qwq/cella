//! Original BIFF12 records and ZIP packages assembled in Rust from the public format schema.
use cella_core::{CellError, CellRef, DateSystem, RangeRef, Value};
use cella_model::Visibility;

use super::make_zip;
use crate::{Format, read_xlsb, read_xlsx, sniff, write_xlsx};

const ROOT: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="book" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="records/book.bin"/></Relationships>"#;
const RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="one" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="../data/one.bin"/><Relationship Id="two" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="../data/two.bin"/><Relationship Id="strings" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings" Target="../text/strings.bin"/></Relationships>"#;
const TYPES: &str = r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Override PartName="/records/book.bin" ContentType="application/vnd.ms-excel.sheet.binary.macroEnabled.main"/><Override PartName="/data/one.bin" ContentType="application/vnd.ms-excel.worksheet"/><Override PartName="/data/two.bin" ContentType="application/vnd.ms-excel.worksheet"/><Override PartName="/text/strings.bin" ContentType="application/vnd.ms-excel.sharedStrings"/></Types>"#;

fn record(id: u16, bytes: &[u8]) -> Vec<u8> {
    let mut out = vec![];
    if id < 128 {
        out.push(id as u8);
    } else {
        out.extend([(id as u8 & 0x7f) | 0x80, (id >> 7) as u8]);
    }
    let mut len = bytes.len();
    loop {
        let byte = (len & 0x7f) as u8;
        len >>= 7;
        out.push(if len == 0 { byte } else { byte | 0x80 });
        if len == 0 {
            break;
        }
    }
    out.extend(bytes);
    out
}
fn wide(text: &str) -> Vec<u8> {
    let units: Vec<_> = text.encode_utf16().collect();
    let mut out = (units.len() as u32).to_le_bytes().to_vec();
    for unit in units {
        out.extend(unit.to_le_bytes());
    }
    out
}
fn rich(text: &str, extras: bool) -> Vec<u8> {
    let mut out = vec![if extras { 3 } else { 0 }];
    out.extend(wide(text));
    if extras {
        out.extend(1u32.to_le_bytes());
        out.extend([0, 0, 0, 0]); // One original formatting run.
        out.extend(wide("sound"));
        out.extend(1u32.to_le_bytes());
        out.extend([0, 0, 0, 0, 1, 0, 0, 0, 0, 0]); // One ten-byte phonetic run.
    }
    out
}
fn row(r: u32) -> Vec<u8> {
    let mut out = r.to_le_bytes().to_vec();
    out.extend([0; 13]);
    record(0, &out)
}
fn cell(id: u16, col: u32, value: &[u8]) -> Vec<u8> {
    let mut data = col.to_le_bytes().to_vec();
    data.extend([0; 4]);
    data.extend(value);
    if (8..=11).contains(&id) {
        // A legal but unsupported formula (`=A1^1`: PtgRef, PtgInt, PtgPow), so these
        // scalar-cache cells stay data-only however wide the decoded subset grows.
        // ptg_formula writes the GrbitFmla flags, cce, rgce and cb itself.
        let rgce = ptg_formula(&[ptg_ref(0, 0, true, true), ptg_int(1), vec![0x07]].concat());
        data.extend(rgce);
    }
    record(id, &data)
}
fn worksheet(data: &[u8], tail: &[u8]) -> Vec<u8> {
    let mut out = record(129, &[]);
    out.extend(record(148, &[0xff; 16])); // A bogus dimension must never allocate a dense grid.
    out.extend(record(145, &[]));
    out.extend(data);
    out.extend(record(146, &[]));
    out.extend(tail);
    out.extend(record(130, &[]));
    out
}
fn book(date1904: bool) -> Vec<u8> {
    let mut out = record(131, &[]);
    let mut props = u32::from(date1904).to_le_bytes().to_vec();
    props.extend(0u32.to_le_bytes());
    props.extend(wide(""));
    out.extend(record(153, &props));
    out.extend(record(143, &[]));
    for (id, rel, name, state) in [(1u32, "one", "Data", 0u32), (2, "two", "Hidden", 1)] {
        let mut data = state.to_le_bytes().to_vec();
        data.extend(id.to_le_bytes());
        data.extend(wide(rel));
        data.extend(wide(name));
        out.extend(record(156, &data));
    }
    out.extend(record(144, &[]));
    out.extend(record(132, &[]));
    out
}
fn sst() -> Vec<u8> {
    let mut out = record(159, &[1, 0, 0, 0, 1, 0, 0, 0]);
    out.extend(record(19, &rich("shared 🦀 café", true)));
    out.extend(record(160, &[]));
    out
}
fn package(book: &[u8], sheet: &[u8], strings: &[u8], roots: &str, rels: &str, types: &str) -> Vec<u8> {
    make_zip(&[
        ("[Content_Types].xml", types.as_bytes()),
        ("_rels/.rels", roots.as_bytes()),
        ("records/book.bin", book),
        ("records/_rels/book.bin.rels", rels.as_bytes()),
        ("data/one.bin", sheet),
        ("data/two.bin", &worksheet(&[], &[])),
        ("text/strings.bin", strings),
    ])
}
fn file(sheet: &[u8]) -> Vec<u8> {
    package(&book(false), sheet, &sst(), ROOT, RELS, TYPES)
}
fn text(s: &str) -> Value {
    Value::Text(s.into())
}

#[test]
fn xlsb_scalar_caches_rk_unicode_visibility_and_epochs_survive_xlsx_save() {
    let mut data = row(2);
    let real_rk = (3.5f64.to_bits() >> 32) as u32;
    let encoded = [
        cell(1, 0, &[]),
        cell(2, 1, &((-123i32 << 2) | 2).to_le_bytes()),
        cell(2, 2, &((123i32 << 2) | 3).to_le_bytes()),
        cell(2, 3, &real_rk.to_le_bytes()),
        cell(2, 4, &(real_rk | 1).to_le_bytes()),
        cell(3, 5, &[0x17]),
        cell(4, 6, &[1]),
        cell(5, 7, &123.5f64.to_le_bytes()),
        cell(6, 8, &wide("inline λ")),
        cell(7, 9, &0u32.to_le_bytes()),
        cell(8, 10, &wide("cached text")),
        cell(9, 11, &2.0f64.to_le_bytes()),
        cell(10, 12, &[0]),
        cell(11, 13, &[7]),
        cell(62, 14, &rich("rich text", true)),
    ];
    for cell in encoded {
        data.extend(cell);
    }
    let mut merge = vec![];
    for n in [5u32, 6, 0, 1] {
        merge.extend(n.to_le_bytes());
    }
    let sheet = worksheet(&data, &record(176, &merge));
    let expected = [
        Value::Empty,
        Value::Number(-123.0),
        Value::Number(1.23),
        Value::Number(3.5),
        Value::Number(0.035),
        Value::Error(CellError::Ref),
        Value::Bool(true),
        Value::Number(123.5),
        text("inline λ"),
        text("shared 🦀 café"),
        text("cached text"),
        Value::Number(2.0),
        Value::Bool(false),
        Value::Error(CellError::Div0),
        text("rich text"),
    ];
    for epoch in [false, true] {
        let bytes = package(&book(epoch), &sheet, &sst(), ROOT, RELS, TYPES);
        assert_eq!(sniff(&bytes), Format::Xlsb);
        let (wb, report) = read_xlsb(&bytes).unwrap();
        assert_eq!(wb.date_system, if epoch { DateSystem::D1904 } else { DateSystem::D1900 });
        assert_eq!(wb.sheets.len(), 2);
        assert_eq!(wb.sheets[1].visibility, Visibility::Hidden);
        assert_eq!(wb.sheets[0].cells.len(), 14);
        assert_eq!(wb.sheets[0].merges, vec![RangeRef::new(CellRef::new(5, 0), CellRef::new(6, 1))]);
        // The fixture's formula cells use an unsupported token (PtgAdd), so the
        // data-only warning and the unsupported-formula warning both appear.
        assert!(report.warnings.iter().any(|w| w.contains("may display as numbers")));
        assert!(report.warnings.iter().any(|w| w.contains("will not recalculate")));
        for (col, expected) in expected.iter().enumerate() {
            assert_eq!(&wb.sheets[0].value(CellRef::new(2, col as u32)), expected);
        }
        assert!(wb.sheets[0].cells.iter().all(|(_, c)| c.formula.is_none()));
        let (roundtrip, _) = read_xlsx(&write_xlsx(&wb).unwrap()).unwrap();
        assert_eq!(roundtrip.date_system, wb.date_system);
        for (col, expected) in expected.iter().enumerate() {
            assert_eq!(&roundtrip.sheets[0].value(CellRef::new(2, col as u32)), expected);
        }
    }
}

#[test]
fn xlsb_extension_blocks_are_skipped_with_strict_boundaries_and_record_framing() {
    let mut data = row(0);
    data.extend(cell(5, 0, &1.0f64.to_le_bytes()));
    data.extend(record(35, &[0; 4]));
    data.extend(record(37, &[1, 0, 0, 0, 0, 0]));
    data.extend(cell(5, 1, &99.0f64.to_le_bytes()));
    data.extend(record(130, &[])); // Looks like EndSheet, but is inside an ignored extension.
    data.extend(record(38, &[]));
    data.extend(record(36, &[]));
    data.extend([0xe8, 0x87, 0x80, 0x80, 0x80, 0x80]); // ID1000: ignored high second-ID/fourth-length bits.
    data.extend(cell(5, 1, &2.0f64.to_le_bytes()));
    let (wb, report) = read_xlsb(&file(&worksheet(&data, &[]))).unwrap();
    assert_eq!(wb.sheets[0].cells.len(), 2);
    assert_eq!(wb.sheets[0].value(CellRef::new(0, 1)), Value::Number(2.0));
    assert!(report.warnings.iter().any(|w| w.contains("blocks were skipped")));
    for bad in [
        vec![0x81],
        vec![0x81, 0],
        vec![1, 0x80],
        vec![1, 10, 0],
        record(36, &[]),
        [record(35, &[0; 4]), record(38, &[])].concat(),
        record(35, &[0; 4]),
        record(37, &[0, 0]),
    ] {
        assert!(read_xlsb(&file(&worksheet(&bad, &[]))).is_err(), "{bad:?}");
    }
    let nested = record(35, &[0; 4]).repeat(65);
    assert!(read_xlsb(&file(&worksheet(&nested, &[]))).unwrap_err().to_string().contains("nested too deeply"));
    let mut missing_end = worksheet(&[], &[]);
    missing_end.truncate(missing_end.len() - record(130, &[]).len());
    assert!(read_xlsb(&file(&missing_end)).is_err());
}

#[test]
fn xlsb_bad_values_strings_and_coordinates_fail_without_silent_data_loss() {
    let malformed = [
        cell(4, 0, &[2]),
        cell(3, 0, &[0xff]),
        cell(5, 0, &f64::INFINITY.to_le_bytes()),
        cell(2, 0, &0x7ff00000u32.to_le_bytes()),
        cell(7, 0, &1u32.to_le_bytes()),
        cell(6, 0, &[1, 0, 0, 0, 0, 0xd8]),
        cell(6, 0, &u32::MAX.to_le_bytes()),
        cell(5, 16384, &1.0f64.to_le_bytes()),
        cell(5, 0, &[0; 3]),
        cell(62, 0, &[1, 0, 0, 0, 0, 0xff, 0xff, 0xff, 0xff]),
    ];
    for bad in malformed {
        assert!(read_xlsb(&file(&worksheet(&[row(0), bad].concat(), &[]))).is_err());
    }
    assert!(read_xlsb(&file(&worksheet(&cell(5, 0, &1.0f64.to_le_bytes()), &[]))).is_err());
    assert!(read_xlsb(&file(&worksheet(&row(1048576), &[]))).is_err());
    let repeated = [row(0), cell(5, 0, &1.0f64.to_le_bytes()), cell(5, 0, &2.0f64.to_le_bytes())].concat();
    assert!(read_xlsb(&file(&worksheet(&repeated, &[]))).is_err());
    let mut formula_payload = [0u8; 18].to_vec(); // Cell header + f64 cache + flags, but no parsed-formula structure.
    assert!(read_xlsb(&file(&worksheet(&[row(0), record(9, &formula_payload)].concat(), &[]))).is_err());
    formula_payload.extend(0u32.to_le_bytes()); // Invalid zero token count.
    assert!(read_xlsb(&file(&worksheet(&[row(0), record(9, &formula_payload)].concat(), &[]))).is_err());
    let bad_sst = [record(159, &[1, 0, 0, 0, 2, 0, 0, 0]), record(160, &[])].concat();
    assert!(read_xlsb(&package(&book(false), &worksheet(&[], &[]), &bad_sst, ROOT, RELS, TYPES)).is_err());
}

#[test]
fn xlsb_requires_internal_typed_relationships_and_sniffs_only_root_workbook() {
    let sheet = worksheet(&[], &[]);
    for (roots, rels, types) in [
        (ROOT.replace("officeDocument\"", "wrong\""), RELS.to_owned(), TYPES.to_owned()),
        (ROOT.replace("Target=", "TargetMode=\"External\" Target="), RELS.to_owned(), TYPES.to_owned()),
        (ROOT.to_owned(), RELS.replace("Target=\"../data/one.bin\"", "Target=\"missing.bin\""), TYPES.to_owned()),
        (
            ROOT.to_owned(),
            RELS.replace("Target=\"../data/one.bin\"", "TargetMode=\"External\" Target=\"https://example.com/data.bin\""),
            TYPES.to_owned(),
        ),
        (
            ROOT.to_owned(),
            RELS.replace("Target=\"../text/strings.bin\"", "TargetMode=\"External\" Target=\"https://example.com/strings.bin\""),
            TYPES.to_owned(),
        ),
        (ROOT.to_owned(), RELS.to_owned(), TYPES.replace("application/vnd.ms-excel.worksheet", "application/xml")),
        (ROOT.to_owned(), RELS.trim_end_matches("</Relationships>").to_owned(), TYPES.to_owned()),
        (ROOT.to_owned(), RELS.to_owned(), TYPES.replace("http://schemas.openxmlformats.org/package/2006/content-types", "wrong")),
    ] {
        assert!(read_xlsb(&package(&book(false), &sheet, &sst(), &roots, &rels, &types)).is_err());
    }
    let chartsheet = RELS.replace(
        "Id=\"two\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet",
        "Id=\"two\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/chartsheet",
    );
    let (wb, report) = read_xlsb(&package(&book(false), &sheet, &sst(), ROOT, &chartsheet, TYPES)).unwrap();
    assert_eq!(wb.sheets.len(), 1);
    assert!(report.warnings.iter().any(|w| w.contains("non-worksheet")));
    // An unrelated binary part must not change the format of an XML workbook package.
    let xml_book = TYPES.replace(
        "/records/book.bin\" ContentType=\"application/vnd.ms-excel.sheet.binary.macroEnabled.main",
        "/elsewhere.bin\" ContentType=\"application/vnd.ms-excel.sheet.binary.macroEnabled.main",
    );
    assert_eq!(sniff(&package(&book(false), &sheet, &sst(), ROOT, RELS, &xml_book)), Format::Xlsx);
    let spec_type = TYPES.replace("application/vnd.ms-excel.sheet.binary.macroEnabled.main", "application/vnd.ms-excel.main");
    assert_eq!(sniff(&package(&book(false), &sheet, &sst(), ROOT, RELS, &spec_type)), Format::Xlsb);
    assert!(read_xlsb(&package(&book(false), &sheet, &sst(), ROOT, RELS, &spec_type)).is_ok());
}

#[test]
fn xlsb_declared_counts_and_decoded_text_are_bounded() {
    let bad_sst = record(159, &[0xff; 8]);
    assert!(read_xlsb(&package(&book(false), &worksheet(&[], &[]), &bad_sst, ROOT, RELS, TYPES)).is_err());
    let mut count_mismatch = record(159, &[1, 0, 0, 0, 1, 0, 0, 0]);
    count_mismatch.extend(record(160, &[]));
    assert!(read_xlsb(&package(&book(false), &worksheet(&[], &[]), &count_mismatch, ROOT, RELS, TYPES)).is_err());
    let mut data = row(0);
    let text = wide(&"x".repeat(32767));
    for col in 0..2050 {
        data.extend(cell(6, col, &text));
    }
    assert!(read_xlsb(&file(&worksheet(&data, &[]))).unwrap_err().to_string().contains("64 MiB"));
}

#[test]
fn xlsb_phonetic_runs_use_documented_size_and_tolerate_padding() {
    // [MS-XLSB] 2.5.103: a PhRun is 10 bytes. Phonetic data is not imported, so
    // padding after the documented runs (e.g. 12-byte runs) is ignored, while
    // a run shorter than documented is still rejected.
    let phonetic = |runs: u32, bytes: usize| {
        let mut out = vec![2];
        out.extend(wide("ruby"));
        out.extend(wide("ルビ"));
        out.extend(runs.to_le_bytes());
        out.extend(vec![0; bytes]);
        out
    };
    for padded in [phonetic(1, 10), phonetic(1, 12), phonetic(2, 24)] {
        let (wb, _) = read_xlsb(&file(&worksheet(&[row(0), cell(62, 0, &padded)].concat(), &[]))).unwrap();
        assert_eq!(wb.sheets[0].value(CellRef::new(0, 0)), text("ruby"));
    }
    assert!(read_xlsb(&file(&worksheet(&[row(0), cell(62, 0, &phonetic(2, 12))].concat(), &[]))).is_err());
}

// --- XLSB formula tokens ([MS-XLSB] 2.2.2, 2.5.98): PtgRef, PtgInt, PtgNum, the four
// arithmetic operators, unary +- and PtgParen are decoded into the exact RPN tree
// (right-nesting included, with only the necessary Paren nodes for reparse). Tree
// depth is capped at 256 and printed text at the parser's 8192-character limit, so
// decoding stays linear and bounded. Everything
// else legal keeps its cache with a warning; truncated or out-of-bounds token streams
// are rejected. These bytes are not BIFF8: a PtgRef is a full first byte plus a 4-byte
// row and a ColRelShort column (2.5.98.68, 2.5.98.91, 2.5.26), where BIFF8 stores a
// 2-byte row.

/// PtgRef (2.5.98.68): token byte, row (u32), then a ColRelShort (2.5.26) — the column
/// in the low 14 bits, fColRel at bit 14, fRwRel at bit 15. 0x44 is the type-VALUE
/// spelling of the MS-XLSB 3.7.37 example; 0x24/0x64 are the REFERENCE/ARRAY spellings.
fn ptg_ref(row: u32, col: u16, col_rel: bool, rw_rel: bool) -> Vec<u8> {
    ptg_ref_byte(0x44, row, col, col_rel, rw_rel)
}
fn ptg_ref_byte(ptg: u8, row: u32, col: u16, col_rel: bool, rw_rel: bool) -> Vec<u8> {
    let mut out = vec![ptg];
    out.extend(row.to_le_bytes());
    out.extend((col | (u16::from(col_rel) << 14) | (u16::from(rw_rel) << 15)).to_le_bytes());
    out
}
/// PtgInt (2.5.98.49): token byte 0x1E plus a u16.
fn ptg_int(n: u16) -> Vec<u8> {
    let mut out = vec![0x1E];
    out.extend(n.to_le_bytes());
    out
}
/// PtgNum: 0x1F plus an f64 (2.5.98.63 spelling in the 2.5.98.16 table).
fn ptg_num(n: f64) -> Vec<u8> {
    let mut out = vec![0x1F];
    out.extend(n.to_le_bytes());
    out
}
/// A ColRelShort column field: column in the low 14 bits, rel flags above.
fn colp(col: u16, col_rel: bool, rw_rel: bool) -> u16 {
    col | (u16::from(col_rel) << 14) | (u16::from(rw_rel) << 15)
}
/// PtgArea (2.5.98.18) in its VALUE spelling (0x45), then an RgceArea (2.5.98.89):
/// rowFirst, rowLast (u32 each), columnFirst, columnLast (ColRelShort each).
fn ptg_area_fields(row_first: u32, row_last: u32, col_first: u16, col_last: u16) -> Vec<u8> {
    let mut out = vec![0x45];
    out.extend(row_first.to_le_bytes());
    out.extend(row_last.to_le_bytes());
    out.extend(col_first.to_le_bytes());
    out.extend(col_last.to_le_bytes());
    out
}
/// A fully relative area.
fn ptg_area(row_first: u32, row_last: u32, col_first: u16, col_last: u16) -> Vec<u8> {
    ptg_area_fields(row_first, row_last, colp(col_first, true, true), colp(col_last, true, true))
}
/// PtgFunc (2.5.98.45): 0x41 plus an iftab (2.5.98.10).
fn ptg_func(iftab: u16) -> Vec<u8> {
    let mut out = vec![0x41];
    out.extend(iftab.to_le_bytes());
    out
}
/// PtgFuncVar (2.5.98.46): 0x42, an argument count, then the tab word
/// (function id in the low 15 bits, fCeFunc above them).
fn ptg_funcvar(argc: u8, iftab: u16) -> Vec<u8> {
    let mut out = vec![0x42, argc];
    out.extend(iftab.to_le_bytes());
    out
}
/// PtgAttrSum (2.5.98.33): 0x19, the bitSum byte 0x10, two unused bytes.
fn ptg_attrsum() -> Vec<u8> {
    vec![0x19, 0x10, 0, 0]
}
/// Single-byte binary operators from the 2.5.98.16 table.
const PTG_ADD: u8 = 0x03;
const PTG_SUB: u8 = 0x04;
const PTG_MUL: u8 = 0x05;
const PTG_DIV: u8 = 0x06;

/// CellParsedFormula (2.5.98.4) around `rgce`: flags, cce, rgce, then cb = 0 (no rgcb).
fn ptg_formula(rgce: &[u8]) -> Vec<u8> {
    let mut out = vec![0, 0];
    out.extend((rgce.len() as u32).to_le_bytes());
    out.extend(rgce);
    out.extend(0u32.to_le_bytes());
    out
}
/// BrtFmlaNum (id 9) at `col` with a numeric cache and a well-framed formula.
fn fmla_num(col: u32, cache: f64, rgce: &[u8]) -> Vec<u8> {
    let mut data = col.to_le_bytes().to_vec();
    data.extend([0; 4]);
    data.extend(cache.to_le_bytes());
    data.extend(ptg_formula(rgce));
    record(9, &data)
}
/// BrtFmlaNum declaring `cb` bytes of rgcb while sending only `extra`.
fn fmla_num_cb(col: u32, cache: f64, rgce: &[u8], cb: u32, extra: &[u8]) -> Vec<u8> {
    let mut data = col.to_le_bytes().to_vec();
    data.extend([0; 4]);
    data.extend(cache.to_le_bytes());
    data.extend([0; 2]);
    data.extend((rgce.len() as u32).to_le_bytes());
    data.extend(rgce);
    data.extend(cb.to_le_bytes());
    data.extend(extra);
    record(9, &data)
}
/// BrtFmlaNum declaring `cce` rgce bytes while sending only `present`.
fn fmla_num_cce(col: u32, cache: f64, cce: u32, present: &[u8]) -> Vec<u8> {
    let mut data = col.to_le_bytes().to_vec();
    data.extend([0; 4]);
    data.extend(cache.to_le_bytes());
    data.extend([0; 2]);
    data.extend(cce.to_le_bytes());
    data.extend(present);
    record(9, &data)
}
fn mul_rgce(left: Vec<u8>, right: Vec<u8>) -> Vec<u8> {
    [left, right, vec![PTG_MUL]].concat()
}

#[test]
fn xlsb_mul_formula_is_decoded_and_keeps_its_cache() {
    // A1 = 2 (plain number), B1 = =A1*3 with the saved result 6.
    let rgce = mul_rgce(ptg_ref(0, 0, true, true), ptg_int(3));
    let data = [row(0), cell(5, 0, &2.0f64.to_le_bytes()), fmla_num(1, 6.0, &rgce)].concat();
    let (wb, report) = read_xlsb(&file(&worksheet(&data, &[]))).unwrap();
    assert_eq!(wb.sheets[0].value(CellRef::new(0, 0)), Value::Number(2.0));
    assert!(wb.sheets[0].cell(CellRef::new(0, 0)).unwrap().formula.is_none());
    assert_eq!(wb.sheets[0].value(CellRef::new(0, 1)), Value::Number(6.0));
    let b1 = wb.sheets[0].cell(CellRef::new(0, 1)).unwrap();
    assert_eq!(b1.formula.as_ref().and_then(|f| f.text_at(CellRef::new(0, 1))).as_deref(), Some("A1*3"));
    // A fully decoded formula must not be reported as one that will not recalculate.
    assert!(!report.warnings.iter().any(|w| w.contains("will not recalculate")), "{:?}", report.warnings);
    assert!(!report.warnings.iter().any(|w| w.to_lowercase().contains("unsupported")), "{:?}", report.warnings);
    // Saving as XLSX and reopening keeps both the formula and its cached value.
    let (back, _) = read_xlsx(&write_xlsx(&wb).unwrap()).unwrap();
    assert_eq!(back.sheets[0].value(CellRef::new(0, 1)), Value::Number(6.0));
    let b1 = back.sheets[0].cell(CellRef::new(0, 1)).unwrap();
    assert_eq!(b1.formula.as_ref().and_then(|f| f.text_at(CellRef::new(0, 1))).as_deref(), Some("A1*3"));
}

#[test]
fn xlsb_ref_relative_flags_become_dollar_markers() {
    // fColRel/fRwRel clear means absolute: the $ goes on that axis. B5 also pins the
    // 4-byte row and a two-digit row number (the MS-XLSB 3.7.37 example's coordinates).
    let mut data = row(0);
    data.extend(cell(5, 0, &2.0f64.to_le_bytes())); // A1 = 2
    data.extend(fmla_num(1, 6.0, &mul_rgce(ptg_ref(0, 0, false, false), ptg_int(3)))); // $A$1*3
    data.extend(fmla_num(2, 6.0, &mul_rgce(ptg_ref(0, 0, true, false), ptg_int(3)))); // A$1*3
    data.extend(fmla_num(3, 6.0, &mul_rgce(ptg_ref(0, 0, false, true), ptg_int(3)))); // $A1*3
    data.extend(fmla_num(4, 6.0, &mul_rgce(ptg_ref(0, 0, true, true), ptg_int(3)))); // A1*3
    data.extend(fmla_num(5, 14.0, &mul_rgce(ptg_ref(4, 1, true, true), ptg_int(2)))); // B5*2
    data.extend(row(4));
    data.extend(cell(5, 1, &7.0f64.to_le_bytes())); // B5 = 7
    let (wb, _) = read_xlsb(&file(&worksheet(&data, &[]))).unwrap();
    let expected = ["$A$1*3", "A$1*3", "$A1*3", "A1*3", "B5*2"];
    for (i, want) in expected.iter().enumerate() {
        let at = CellRef::new(0, i as u32 + 1);
        let cell = wb.sheets[0].cell(at).unwrap();
        assert_eq!(cell.formula.as_ref().and_then(|f| f.text_at(at)).as_deref(), Some(*want), "{at:?}");
    }
    // The $ markers survive an XLSX save and reopen.
    let (back, _) = read_xlsx(&write_xlsx(&wb).unwrap()).unwrap();
    for (i, want) in expected.iter().enumerate() {
        let at = CellRef::new(0, i as u32 + 1);
        let cell = back.sheets[0].cell(at).unwrap();
        assert_eq!(cell.formula.as_ref().and_then(|f| f.text_at(at)).as_deref(), Some(*want), "{at:?}");
    }
}

#[test]
fn xlsb_single_ref_int_and_mul_chain_keep_operand_order() {
    let mut data = row(0);
    data.extend(cell(5, 0, &2.0f64.to_le_bytes())); // A1 = 2
    data.extend(cell(5, 1, &5.0f64.to_le_bytes())); // B1 = 5
    data.extend(fmla_num(2, 2.0, &ptg_ref(0, 0, true, true))); // =A1
    data.extend(fmla_num(3, 6.0, &mul_rgce(ptg_int(3), ptg_ref(0, 0, true, true)))); // =3*A1
    // =A1*B1*3: two multiplies applied left to right.
    let chain = [ptg_ref(0, 0, true, true), ptg_ref(0, 1, true, true), vec![PTG_MUL], ptg_int(3), vec![PTG_MUL]].concat();
    data.extend(fmla_num(4, 30.0, &chain));
    data.extend(fmla_num(5, 3.0, &ptg_int(3))); // =3
    // 0x24 is the REFERENCE-typed spelling of PtgRef; it decodes to the same coordinates.
    data.extend(fmla_num(6, 6.0, &mul_rgce(ptg_ref_byte(0x24, 0, 0, true, true), ptg_int(3))));
    let (wb, _) = read_xlsb(&file(&worksheet(&data, &[]))).unwrap();
    let expected = ["A1", "3*A1", "A1*B1*3", "3", "A1*3"];
    for (i, want) in expected.iter().enumerate() {
        let at = CellRef::new(0, i as u32 + 2);
        let cell = wb.sheets[0].cell(at).unwrap();
        assert_eq!(cell.formula.as_ref().and_then(|f| f.text_at(at)).as_deref(), Some(*want), "{at:?}");
    }
}

#[test]
fn xlsb_unsupported_but_legal_formulas_keep_cache_with_one_warning() {
    let mut data = row(0);
    data.extend(cell(5, 0, &2.0f64.to_le_bytes())); // A1 = 2
    // =A1^3 (PtgPow): legal XLSB, outside the decoded subset.
    data.extend(fmla_num(1, 8.0, &[ptg_ref(0, 0, true, true), ptg_int(3), vec![0x07]].concat()));
    // The exact token stream of the MS-XLSB 3.7.37 example: =SQRT(B5*2), cached at sqrt(2).
    // PtgFunc is 0x41 (type VALUE) followed by iftab 0x0014 (SQRT).
    let sqrt_rgce = [ptg_ref(4, 1, true, true), ptg_int(2), vec![PTG_MUL, 0x41, 0x14, 0x00]].concat();
    data.extend(fmla_num(2, f64::from_bits(0x3FF6_A09E_667F_3BCD), &sqrt_rgce));
    // =SUM(A1:B1): PtgArea (0x45, then RgceArea rwFirst/rwLast/colpFirst/colpLast,
    // 2.5.98.18) followed by PtgFunc SUM. Supported since the area phase.
    let mut area_rgce = vec![0x45];
    area_rgce.extend(0u32.to_le_bytes());
    area_rgce.extend(0u32.to_le_bytes());
    area_rgce.extend(0xC000u16.to_le_bytes());
    area_rgce.extend(0xC001u16.to_le_bytes());
    area_rgce.extend([0x41, 0x04, 0x00]);
    data.extend(fmla_num(3, 7.0, &area_rgce));
    // A PtgExp-led rgce (array/shared follower cell): 0x01 plus its u32 row (2.5.98.40).
    // Legal XLSB, but it names a shared/array formula defined elsewhere: cache only.
    let mut exp_rgce = vec![0x01];
    exp_rgce.extend(0u32.to_le_bytes());
    data.extend(fmla_num(4, 9.0, &exp_rgce));
    // =A1^3 again, carrying a legal rgcb: unsupported formulas keep theirs.
    data.extend(fmla_num_cb(5, 8.0, &[ptg_ref(0, 0, true, true), ptg_int(3), vec![0x07]].concat(), 4, &[0; 4]));
    // =A1% (PtgPercent): legal postfix operator, outside the decoded subset.
    data.extend(fmla_num(6, 0.02, &[ptg_ref(0, 0, true, true), vec![0x14]].concat()));
    let (wb, report) = read_xlsb(&file(&worksheet(&data, &[]))).unwrap();
    assert_eq!(wb.sheets[0].value(CellRef::new(0, 1)), Value::Number(8.0));
    assert!(wb.sheets[0].cell(CellRef::new(0, 1)).unwrap().formula.is_none());
    assert_eq!(wb.sheets[0].value(CellRef::new(0, 2)), Value::Number(f64::from_bits(0x3FF6_A09E_667F_3BCD)));
    assert!(wb.sheets[0].cell(CellRef::new(0, 2)).unwrap().formula.is_none());
    assert_eq!(wb.sheets[0].value(CellRef::new(0, 3)), Value::Number(7.0));
    let d1 = wb.sheets[0].cell(CellRef::new(0, 3)).unwrap();
    assert_eq!(d1.formula.as_ref().and_then(|f| f.text_at(CellRef::new(0, 3))).as_deref(), Some("SUM(A1:B1)"));
    assert_eq!(wb.sheets[0].value(CellRef::new(0, 4)), Value::Number(9.0));
    assert!(wb.sheets[0].cell(CellRef::new(0, 4)).unwrap().formula.is_none());
    assert_eq!(wb.sheets[0].value(CellRef::new(0, 5)), Value::Number(8.0));
    assert!(wb.sheets[0].cell(CellRef::new(0, 5)).unwrap().formula.is_none());
    assert_eq!(wb.sheets[0].value(CellRef::new(0, 6)), Value::Number(0.02));
    assert!(wb.sheets[0].cell(CellRef::new(0, 6)).unwrap().formula.is_none());
    // One aggregated warning (never a guessed translation, never label spam per cell).
    let unsupported: Vec<&String> = report.warnings.iter().filter(|w| w.to_lowercase().contains("unsupported")).collect();
    assert_eq!(unsupported.len(), 1, "{:?}", report.warnings);
    assert!(unsupported[0].to_lowercase().contains("cached"), "{:?}", report.warnings);
    // The UI notice shows only the first warning (plus a count), and any warning
    // mentioning macros takes the place over entirely, so the cache fallback must
    // be first and no XLSB warning here may say "macro".
    assert!(report.warnings[0].to_lowercase().contains("unsupported"), "{:?}", report.warnings);
    assert!(!report.warnings.iter().any(|w| w.to_lowercase().contains("macro")), "{:?}", report.warnings);
    // Fallbacks stay stable through XLSX as cached values; the supported SUM keeps its formula.
    let (back, _) = read_xlsx(&write_xlsx(&wb).unwrap()).unwrap();
    assert_eq!(back.sheets[0].value(CellRef::new(0, 1)), Value::Number(8.0));
    assert!(back.sheets[0].cell(CellRef::new(0, 1)).unwrap().formula.is_none());
    assert!(back.sheets[0].cell(CellRef::new(0, 2)).unwrap().formula.is_none());
    let d1 = back.sheets[0].cell(CellRef::new(0, 3)).unwrap();
    assert_eq!(d1.formula.as_ref().and_then(|f| f.text_at(CellRef::new(0, 3))).as_deref(), Some("SUM(A1:B1)"));
    assert!(back.sheets[0].cell(CellRef::new(0, 4)).unwrap().formula.is_none());
}

#[test]
fn xlsb_corrupt_formula_tokens_are_rejected() {
    let cases: Vec<Vec<u8>> = vec![
        vec![0x44, 0, 0, 0],                                                   // PtgRef operand truncated (needs 6 loc bytes)
        [ptg_ref(1048576, 0, true, true), ptg_int(3), vec![PTG_MUL]].concat(), // row must be < 1048576 (RgceLoc)
        [ptg_int(3), vec![PTG_MUL]].concat(),                                  // Mul with one operand
        [ptg_ref(0, 0, true, true), ptg_int(3)].concat(),                      // two operands, no operator
        vec![0x02],                                                            // BIFF8 PtgTbl: not an XLSB first byte
        vec![0xFF],                                                            // no XLSB token starts with 0xFF
        vec![0x1F, 0, 0, 0],                                                   // PtgNum truncated (needs 8 bytes)
        ptg_num(f64::INFINITY),                                                // PtgNum nonfinite
        vec![0x13],                                                            // PtgUMinus with no operand
        vec![0x15],                                                            // PtgParen with no operand
        [ptg_int(3), vec![PTG_SUB]].concat(),                                  // Sub with one operand
        vec![0x45, 0, 0],                                                      // PtgArea truncated (needs 12 bytes)
        ptg_area(0, 1048576, 0, 1),                                            // area rowLast out of bounds
        ptg_area(0, 0, 5, 2),                                                  // reversed column range
        [ptg_area(0, 0, 0, 1), vec![0x42, 0x01]].concat(),                     // PtgFuncVar truncated (needs tab)
        [ptg_area(0, 0, 0, 1), vec![0x19, 0x10, 0x00]].concat(),               // PtgAttrSum truncated (needs 2 unused bytes)
    ];
    for rgce in cases {
        let data = [row(0), cell(5, 0, &2.0f64.to_le_bytes()), fmla_num(1, 6.0, &rgce)].concat();
        assert!(read_xlsb(&file(&worksheet(&data, &[]))).is_err(), "{rgce:?}");
    }
    // rgcb length runs past the end of the record.
    let data = [row(0), fmla_num_cb(1, 6.0, &ptg_int(3), 100, &[])].concat();
    assert!(read_xlsb(&file(&worksheet(&data, &[]))).is_err());
    // cce claims more rgce bytes than the record holds.
    let data = [row(0), fmla_num_cce(1, 6.0, 10, &[0x1E, 3, 0])].concat();
    assert!(read_xlsb(&file(&worksheet(&data, &[]))).is_err());
    // A decoded formula needs no rgcb: extra bytes after supported tokens are
    // structurally invalid (an unsupported formula may still carry a legal rgcb).
    let rgce = mul_rgce(ptg_ref(0, 0, true, true), ptg_int(3));
    let data = [row(0), fmla_num_cb(1, 6.0, &rgce, 2, &[0, 0])].concat();
    assert!(read_xlsb(&file(&worksheet(&data, &[]))).is_err());
}

#[test]
fn xlsb_right_nested_mul_keeps_its_association() {
    // A1*(B1*3): rgce A1 B1 3 Mul Mul. The decoded text must keep the right-nested
    // tree (a Paren around the right product), never flatten to "A1*B1*3": floating
    // point multiplication is not associative. D1 is the left-associated spelling.
    let mut data = row(0);
    data.extend(cell(5, 0, &2.0f64.to_le_bytes())); // A1 = 2
    data.extend(cell(5, 1, &5.0f64.to_le_bytes())); // B1 = 5
    let right = [ptg_ref(0, 0, true, true), ptg_ref(0, 1, true, true), ptg_int(3), vec![PTG_MUL, PTG_MUL]].concat();
    data.extend(fmla_num(2, 30.0, &right));
    let left = [ptg_ref(0, 0, true, true), ptg_ref(0, 1, true, true), vec![PTG_MUL], ptg_int(3), vec![PTG_MUL]].concat();
    data.extend(fmla_num(3, 30.0, &left));
    let (wb, report) = read_xlsb(&file(&worksheet(&data, &[]))).unwrap();
    assert_eq!(wb.sheets[0].value(CellRef::new(0, 2)), Value::Number(30.0));
    let c1 = wb.sheets[0].cell(CellRef::new(0, 2)).unwrap();
    assert_eq!(c1.formula.as_ref().and_then(|f| f.text_at(CellRef::new(0, 2))).as_deref(), Some("A1*(B1*3)"));
    let d1 = wb.sheets[0].cell(CellRef::new(0, 3)).unwrap();
    assert_eq!(d1.formula.as_ref().and_then(|f| f.text_at(CellRef::new(0, 3))).as_deref(), Some("A1*B1*3"));
    assert!(!report.warnings.iter().any(|w| w.to_lowercase().contains("unsupported")), "{:?}", report.warnings);
}

#[test]
fn xlsb_mul_chain_length_is_capped_at_256() {
    // A left-associated chain builds a tree as deep as its Mul count. Decoding stops
    // at the tree-depth budget (256 muls): operator chains do not count toward the
    // formula parser's own depth limit, but recursive walks over the decoded tree
    // downstream (shape, printing, drop) are budgeted for shallow trees, so longer
    // chains fall back to their cache instead. 256 muls decode, 257 do not.
    let chain = |muls: usize| {
        let mut rgce = ptg_ref(0, 0, true, true);
        for _ in 0..muls {
            rgce.extend(ptg_ref(0, 0, true, true));
            rgce.push(PTG_MUL);
        }
        rgce
    };
    let mut data = row(0);
    data.extend(cell(5, 0, &2.0f64.to_le_bytes())); // A1 = 2
    data.extend(fmla_num(1, 2.0, &chain(256)));
    data.extend(fmla_num(2, 2.0, &chain(257)));
    // 257 negations of A1: unary tree depth past the same budget, cache kept.
    let negs: Vec<u8> = [ptg_ref(0, 0, true, true), vec![0x13; 257]].concat();
    data.extend(fmla_num(3, 2.0, &negs));
    let (wb, report) = read_xlsb(&file(&worksheet(&data, &[]))).unwrap();
    let want = vec!["A1"; 257].join("*");
    let b1 = wb.sheets[0].cell(CellRef::new(0, 1)).unwrap();
    assert_eq!(b1.formula.as_ref().and_then(|f| f.text_at(CellRef::new(0, 1))).as_deref(), Some(want.as_str()));
    assert_eq!(wb.sheets[0].value(CellRef::new(0, 2)), Value::Number(2.0));
    assert!(wb.sheets[0].cell(CellRef::new(0, 2)).unwrap().formula.is_none());
    assert!(wb.sheets[0].cell(CellRef::new(0, 3)).unwrap().formula.is_none());
    assert!(report.warnings[0].to_lowercase().contains("unsupported"), "{:?}", report.warnings);
}

#[test]
fn xlsb_four_arithmetic_ops_and_decimals() {
    let mut data = row(0);
    data.extend(cell(5, 0, &2.0f64.to_le_bytes())); // A1 = 2
    data.extend(cell(5, 1, &5.0f64.to_le_bytes())); // B1 = 5
    let a = || ptg_ref(0, 0, true, true);
    let b = || ptg_ref(0, 1, true, true);
    data.extend(fmla_num(2, 7.0, &[a(), b(), vec![PTG_ADD]].concat())); // A1+B1
    data.extend(fmla_num(3, -3.0, &[a(), b(), vec![PTG_SUB]].concat())); // A1-B1
    data.extend(fmla_num(4, 0.4, &[a(), b(), vec![PTG_DIV]].concat())); // A1/B1
    data.extend(fmla_num(5, 3.0, &[a(), ptg_num(1.5), vec![PTG_MUL]].concat())); // A1*1.5
    data.extend(fmla_num(6, 4.5, &[b(), ptg_num(0.5), vec![PTG_SUB]].concat())); // B1-0.5
    data.extend(fmla_num(7, 3.0, &[ptg_num(1.5), ptg_int(2), vec![PTG_MUL]].concat())); // 1.5*2
    let (wb, report) = read_xlsb(&file(&worksheet(&data, &[]))).unwrap();
    assert!(!report.warnings.iter().any(|w| w.to_lowercase().contains("unsupported")), "{:?}", report.warnings);
    let expected = ["A1+B1", "A1-B1", "A1/B1", "A1*1.5", "B1-0.5", "1.5*2"];
    let caches = [7.0, -3.0, 0.4, 3.0, 4.5, 3.0];
    for (i, want) in expected.iter().enumerate() {
        let at = CellRef::new(0, i as u32 + 2);
        let cell = wb.sheets[0].cell(at).unwrap();
        assert_eq!(cell.value, Value::Number(caches[i]), "{at:?}");
        assert_eq!(cell.formula.as_ref().and_then(|f| f.text_at(at)).as_deref(), Some(*want), "{at:?}");
    }
}

#[test]
fn xlsb_unary_parens_and_right_nesting_keep_the_rpn_tree() {
    // The printed text must reparse to the same tree the RPN spelled: right-nested
    // Sub/Div keep their parentheses, unary operators keep their place, and a
    // PtgParen token survives as a Paren node. Only necessary parentheses appear.
    let mut data = row(0);
    data.extend(cell(5, 0, &2.0f64.to_le_bytes())); // A1 = 2
    data.extend(cell(5, 1, &5.0f64.to_le_bytes())); // B1 = 5
    let a = || ptg_ref(0, 0, true, true);
    let b = || ptg_ref(0, 1, true, true);
    // A1-(B1-3) = 0: right-nested Sub, no Paren token in the stream.
    data.extend(fmla_num(2, 0.0, &[a(), b(), ptg_int(3), vec![PTG_SUB, PTG_SUB]].concat()));
    // A1/(B1/2) = 0.8: right-nested Div.
    data.extend(fmla_num(3, 0.8, &[a(), b(), ptg_int(2), vec![PTG_DIV, PTG_DIV]].concat()));
    // (A1+B1)*3 = 21: explicit PtgParen around the sum.
    data.extend(fmla_num(4, 21.0, &[a(), b(), vec![PTG_ADD, 0x15], ptg_int(3), vec![PTG_MUL]].concat()));
    data.extend(fmla_num(5, -2.0, &[a(), vec![0x13]].concat())); // -A1
    data.extend(fmla_num(6, 2.0, &[a(), vec![0x13, 0x13]].concat())); // --A1
    data.extend(fmla_num(7, -10.0, &[a(), b(), vec![0x13], vec![PTG_MUL]].concat())); // A1*-B1
    data.extend(fmla_num(8, 2.0, &[a(), vec![0x12]].concat())); // +A1
    // -(A1+B1) = -7: PtgParen, then PtgUMinus.
    data.extend(fmla_num(9, -7.0, &[a(), b(), vec![PTG_ADD, 0x15, 0x13]].concat()));
    data.extend(fmla_num(10, 7.0, &[a(), b(), vec![0x13], vec![PTG_SUB]].concat())); // A1--B1
    let (wb, report) = read_xlsb(&file(&worksheet(&data, &[]))).unwrap();
    assert!(!report.warnings.iter().any(|w| w.to_lowercase().contains("unsupported")), "{:?}", report.warnings);
    let expected = ["A1-(B1-3)", "A1/(B1/2)", "(A1+B1)*3", "-A1", "--A1", "A1*-B1", "+A1", "-(A1+B1)", "A1--B1"];
    for (i, want) in expected.iter().enumerate() {
        let at = CellRef::new(0, i as u32 + 2);
        let cell = wb.sheets[0].cell(at).unwrap();
        assert_eq!(cell.formula.as_ref().and_then(|f| f.text_at(at)).as_deref(), Some(*want), "{at:?}");
    }
    // The same texts survive an XLSX save and reopen (the generated text parses back).
    let (back, _) = read_xlsx(&write_xlsx(&wb).unwrap()).unwrap();
    for (i, want) in expected.iter().enumerate() {
        let at = CellRef::new(0, i as u32 + 2);
        let cell = back.sheets[0].cell(at).unwrap();
        assert_eq!(cell.formula.as_ref().and_then(|f| f.text_at(at)).as_deref(), Some(*want), "{at:?}");
    }
}

#[test]
fn xlsb_same_sheet_area_aggregates_decode() {
    // Ftab ids (2.5.98.10): COUNT 0, SUM 4, AVERAGE 5, MIN 6, MAX 7 -- all
    // variable-parameter, so Excel spells a one-area call as PtgAttrSum (SUM
    // only) or PtgFuncVar with one argument; PtgFunc spellings decode too.
    let mut data = row(0);
    data.extend(cell(5, 0, &2.0f64.to_le_bytes())); // A1 = 2
    data.extend(cell(5, 1, &5.0f64.to_le_bytes())); // B1 = 5
    let area = || ptg_area(0, 0, 0, 1);
    data.extend(fmla_num(2, 7.0, &[area(), ptg_attrsum()].concat())); // SUM(A1:B1)
    data.extend(fmla_num(3, 7.0, &[area(), ptg_funcvar(1, 4)].concat())); // SUM(A1:B1)
    data.extend(fmla_num(4, 3.5, &[area(), ptg_funcvar(1, 5)].concat())); // AVERAGE(A1:B1)
    data.extend(fmla_num(5, 2.0, &[area(), ptg_func(6)].concat())); // MIN(A1:B1)
    data.extend(fmla_num(6, 5.0, &[area(), ptg_funcvar(1, 7)].concat())); // MAX(A1:B1)
    data.extend(fmla_num(7, 2.0, &[area(), ptg_func(0)].concat())); // COUNT(A1:B1)
    // SUM($A$1:$B$1): both corners absolute.
    let abs_area = ptg_area_fields(0, 0, colp(0, false, false), colp(1, false, false));
    data.extend(fmla_num(8, 7.0, &[abs_area, ptg_attrsum()].concat()));
    // SUM(A1:B2) over two rows (its inputs sit in the next row block).
    data.extend(fmla_num(10, 11.0, &[ptg_area(0, 1, 0, 1), ptg_attrsum()].concat()));
    data.extend(row(1));
    data.extend(cell(5, 0, &1.0f64.to_le_bytes())); // A2 = 1
    data.extend(cell(5, 1, &3.0f64.to_le_bytes())); // B2 = 3
    let (wb, report) = read_xlsb(&file(&worksheet(&data, &[]))).unwrap();
    assert!(!report.warnings.iter().any(|w| w.to_lowercase().contains("unsupported")), "{:?}", report.warnings);
    let expected = ["SUM(A1:B1)", "SUM(A1:B1)", "AVERAGE(A1:B1)", "MIN(A1:B1)", "MAX(A1:B1)", "COUNT(A1:B1)", "SUM($A$1:$B$1)", "SUM(A1:B2)"];
    let cols = [2u32, 3, 4, 5, 6, 7, 8, 10];
    for (want, col) in expected.iter().zip(cols) {
        let at = CellRef::new(0, col);
        let cell = wb.sheets[0].cell(at).unwrap();
        assert_eq!(cell.formula.as_ref().and_then(|f| f.text_at(at)).as_deref(), Some(*want), "{at:?}");
    }
    // The aggregate texts (with $ markers) survive an XLSX save and reopen.
    let (back, _) = read_xlsx(&write_xlsx(&wb).unwrap()).unwrap();
    for (want, col) in expected.iter().zip(cols) {
        let at = CellRef::new(0, col);
        let cell = back.sheets[0].cell(at).unwrap();
        assert_eq!(cell.formula.as_ref().and_then(|f| f.text_at(at)).as_deref(), Some(*want), "{at:?}");
    }
}

#[test]
fn xlsb_area_and_function_fallbacks_keep_caches() {
    // Legal XLSB outside the supported shapes: a bare area, an area in arithmetic,
    // a multi-argument SUM, an unknown function id, and SUM over a single cell
    // reference instead of an area. All keep their cache with one warning.
    let mut data = row(0);
    data.extend(cell(5, 0, &2.0f64.to_le_bytes())); // A1 = 2
    data.extend(cell(5, 1, &5.0f64.to_le_bytes())); // B1 = 5
    let area = || ptg_area(0, 0, 0, 1);
    data.extend(fmla_num(2, 2.0, &area()));
    data.extend(fmla_num(3, 6.0, &[area(), ptg_int(3), vec![PTG_MUL]].concat()));
    data.extend(fmla_num(4, 7.0, &[ptg_ref(0, 0, true, true), ptg_ref(0, 1, true, true), ptg_funcvar(2, 4)].concat()));
    data.extend(fmla_num(5, 2.0, &[ptg_ref(0, 0, true, true), ptg_func(0xBEEF)].concat()));
    data.extend(fmla_num(6, 2.0, &[ptg_ref(0, 0, true, true), ptg_funcvar(1, 4)].concat()));
    let (wb, report) = read_xlsb(&file(&worksheet(&data, &[]))).unwrap();
    let caches = [2.0, 6.0, 7.0, 2.0, 2.0];
    for (i, cache) in caches.iter().enumerate() {
        let at = CellRef::new(0, i as u32 + 2);
        assert_eq!(wb.sheets[0].value(at), Value::Number(*cache), "{at:?}");
        assert!(wb.sheets[0].cell(at).unwrap().formula.is_none(), "{at:?}");
    }
    assert!(report.warnings[0].to_lowercase().contains("unsupported"), "{:?}", report.warnings);
}

#[test]
fn xlsb_depth_256_texts_fall_back_when_they_wont_reparse() {
    // 255 negations/parentheses print to text the parser still accepts (its depth
    // counter tops out at 256); 256 of either print past it. Those decoded trees
    // must fall back to their cache at import rather than being stored as formulas
    // a reopen could not parse.
    let negs = |n: usize| [ptg_ref(0, 0, true, true), vec![0x13; n]].concat();
    let parens = |n: usize| [ptg_ref(0, 0, true, true), vec![0x15; n]].concat();
    let mut data = row(0);
    data.extend(cell(5, 0, &2.0f64.to_le_bytes())); // A1 = 2
    data.extend(fmla_num(1, -2.0, &negs(255)));
    data.extend(fmla_num(2, 2.0, &negs(256)));
    data.extend(fmla_num(3, 2.0, &parens(255)));
    data.extend(fmla_num(4, 2.0, &parens(256)));
    let (wb, report) = read_xlsb(&file(&worksheet(&data, &[]))).unwrap();
    let b1 = wb.sheets[0].cell(CellRef::new(0, 1)).unwrap();
    assert_eq!(b1.formula.as_ref().and_then(|f| f.text_at(CellRef::new(0, 1))).as_deref(), Some(format!("{}A1", "-".repeat(255)).as_str()));
    let d1 = wb.sheets[0].cell(CellRef::new(0, 3)).unwrap();
    assert_eq!(
        d1.formula.as_ref().and_then(|f| f.text_at(CellRef::new(0, 3))).as_deref(),
        Some(format!("{}A1{}", "(".repeat(255), ")".repeat(255)).as_str())
    );
    for col in [2u32, 4] {
        let at = CellRef::new(0, col);
        assert_eq!(wb.sheets[0].value(at), Value::Number(2.0), "{at:?} cache kept");
        assert!(wb.sheets[0].cell(at).unwrap().formula.is_none(), "{at:?}");
    }
    assert!(report.warnings[0].to_lowercase().contains("unsupported"), "{:?}", report.warnings);
    // The 255-deep texts also survive an XLSX reopen.
    let (back, _) = read_xlsx(&write_xlsx(&wb).unwrap()).unwrap();
    let b1 = back.sheets[0].cell(CellRef::new(0, 1)).unwrap();
    assert_eq!(b1.formula.as_ref().and_then(|f| f.text_at(CellRef::new(0, 1))).as_deref(), Some(format!("{}A1", "-".repeat(255)).as_str()));
}
