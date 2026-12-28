//! DEV-1 cross-layer regression: an XLSB workbook whose cells hold `=A1*3` and
//! `=$A$1*3` (MS-XLSB BrtFmlaNum records with PtgRef/PtgInt/PtgMul tokens) imports
//! with live formulas, not just cached values. Changing A1 from 2 to 10 must
//! recalculate both cells to 30, both straight after import and after the workbook
//! is saved as XLSX and reopened.
//!
//! The XLSB package is assembled in code from the public MS-XLSB record layout:
//! PtgRef is a token byte (0x44 for VALUE type), a 4-byte row and a ColRelShort
//! column (low 14 bits column, bit 14 fColRel, bit 15 fRwRel) — not BIFF8's
//! 2-byte row. No Excel-authored fixture is involved.

use std::io::Write;

use cella_core::{CellRef, Value};
use cella_engine::io;
use cella_model::{Cell, Workbook};

const ROOT: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="book" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="records/book.bin"/></Relationships>"#;
const RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="one" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="../data/one.bin"/></Relationships>"#;
const TYPES: &str = r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Override PartName="/records/book.bin" ContentType="application/vnd.ms-excel.sheet.binary.macroEnabled.main"/><Override PartName="/data/one.bin" ContentType="application/vnd.ms-excel.worksheet"/></Types>"#;

/// One BIFF12 record: id (1 byte below 128, 2 bytes otherwise), a varint length, payload.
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
    let mut out = (text.encode_utf16().count() as u32).to_le_bytes().to_vec();
    for unit in text.encode_utf16() {
        out.extend(unit.to_le_bytes());
    }
    out
}
fn row(r: u32) -> Vec<u8> {
    let mut out = r.to_le_bytes().to_vec();
    out.extend([0; 13]);
    record(0, &out)
}
/// BrtCellReal (id 5): column, style word, xnum.
fn plain_num(col: u32, value: f64) -> Vec<u8> {
    let mut data = col.to_le_bytes().to_vec();
    data.extend([0; 4]);
    data.extend(value.to_le_bytes());
    record(5, &data)
}
/// PtgRef: 0x44, row (u32), ColRelShort (col | fColRel << 14 | fRwRel << 15).
fn ptg_ref(row: u32, col: u16, col_rel: bool, rw_rel: bool) -> Vec<u8> {
    let mut out = vec![0x44];
    out.extend(row.to_le_bytes());
    out.extend((col | (u16::from(col_rel) << 14) | (u16::from(rw_rel) << 15)).to_le_bytes());
    out
}
/// PtgInt: 0x1E plus a u16.
fn ptg_int(n: u16) -> Vec<u8> {
    let mut out = vec![0x1E];
    out.extend(n.to_le_bytes());
    out
}
/// PtgArea: 0x45, rowFirst/rowLast (u32), columnFirst/columnLast (ColRelShort,
/// fully relative here).
fn ptg_area(row_first: u32, row_last: u32, col_first: u16, col_last: u16) -> Vec<u8> {
    let mut out = vec![0x45];
    out.extend(row_first.to_le_bytes());
    out.extend(row_last.to_le_bytes());
    out.extend((col_first | 0xC000).to_le_bytes());
    out.extend((col_last | 0xC000).to_le_bytes());
    out
}
/// PtgAttrSum: 0x19, the bitSum byte 0x10, two unused bytes.
fn ptg_attrsum() -> Vec<u8> {
    vec![0x19, 0x10, 0, 0]
}
/// PtgFuncVar: 0x42, an argument count, then the function id word.
fn ptg_funcvar(argc: u8, iftab: u16) -> Vec<u8> {
    let mut out = vec![0x42, argc];
    out.extend(iftab.to_le_bytes());
    out
}
/// BrtCellSt (id 6): column, style word, wide text.
fn plain_text(col: u32, text: &str) -> Vec<u8> {
    let mut data = col.to_le_bytes().to_vec();
    data.extend([0; 4]);
    data.extend(wide(text));
    record(6, &data)
}
/// PtgFunc: 0x41 plus an iftab.
fn ptg_func(iftab: u16) -> Vec<u8> {
    let mut out = vec![0x41];
    out.extend(iftab.to_le_bytes());
    out
}
/// BrtFmlaNum (id 9): column, style word, xnum cache, then CellParsedFormula
/// (flags, cce, rgce, cb = 0 with no rgcb).
fn fmla_num(col: u32, cache: f64, rgce: &[u8]) -> Vec<u8> {
    let mut data = col.to_le_bytes().to_vec();
    data.extend([0; 4]);
    data.extend(cache.to_le_bytes());
    data.extend([0; 2]);
    data.extend((rgce.len() as u32).to_le_bytes());
    data.extend(rgce);
    data.extend(0u32.to_le_bytes());
    record(9, &data)
}
fn worksheet(data: &[u8]) -> Vec<u8> {
    let mut out = record(129, &[]);
    out.extend(record(145, &[]));
    out.extend(data);
    out.extend(record(146, &[]));
    out.extend(record(130, &[]));
    out
}
fn book() -> Vec<u8> {
    let mut out = record(131, &[]);
    let mut props = 0u32.to_le_bytes().to_vec();
    props.extend(0u32.to_le_bytes());
    props.extend(wide(""));
    out.extend(record(153, &props));
    out.extend(record(143, &[]));
    let mut sheet = 0u32.to_le_bytes().to_vec();
    sheet.extend(1u32.to_le_bytes());
    sheet.extend(wide("one"));
    sheet.extend(wide("Data"));
    out.extend(record(156, &sheet));
    out.extend(record(144, &[]));
    out.extend(record(132, &[]));
    out
}
fn xlsb_bytes() -> Vec<u8> {
    // A1 = 2, B1 = =A1*3 (cache 6), C1 = =$A$1*3 (cache 6).
    let mut data = row(0);
    data.extend(plain_num(0, 2.0));
    data.extend(fmla_num(1, 6.0, &[ptg_ref(0, 0, true, true), ptg_int(3), vec![0x05]].concat()));
    data.extend(fmla_num(2, 6.0, &[ptg_ref(0, 0, false, false), ptg_int(3), vec![0x05]].concat()));
    // E1 =SUM(A1:A2) via PtgAttrSum (cache 7), F1 =AVERAGE(A1:A2) via PtgFuncVar (3.5).
    data.extend(fmla_num(4, 7.0, &[ptg_area(0, 1, 0, 0), ptg_attrsum()].concat()));
    data.extend(fmla_num(5, 3.5, &[ptg_area(0, 1, 0, 0), ptg_funcvar(1, 5)].concat()));
    // G1 =MIN(A1:A2) via PtgFunc (cache 2), H1 =MAX(A1:A2) via PtgFuncVar (cache 5).
    data.extend(fmla_num(6, 2.0, &[ptg_area(0, 1, 0, 0), ptg_func(6)].concat()));
    data.extend(fmla_num(7, 5.0, &[ptg_area(0, 1, 0, 0), ptg_funcvar(1, 7)].concat()));
    // Row 2: A2 = 5, B2 = =A1+A2*3 (17), C2 = =A1-(A2-3) (0), D2 = =-A1+A2 (3).
    data.extend(row(1));
    data.extend(plain_num(0, 5.0));
    data.extend(fmla_num(1, 17.0, &[ptg_ref(0, 0, true, true), ptg_ref(1, 0, true, true), ptg_int(3), vec![0x05, 0x03]].concat()));
    data.extend(fmla_num(2, 0.0, &[ptg_ref(0, 0, true, true), ptg_ref(1, 0, true, true), ptg_int(3), vec![0x04, 0x04]].concat()));
    data.extend(fmla_num(3, 3.0, &[ptg_ref(0, 0, true, true), vec![0x13], ptg_ref(1, 0, true, true), vec![0x03]].concat()));
    // G2 =COUNT(A3:B3) (cache 0): A3 below is text and B3 has no record, so the
    // area holds no numbers yet. Changing either cell to a number raises the count.
    data.extend(fmla_num(6, 0.0, &[ptg_area(2, 2, 0, 1), ptg_funcvar(1, 0)].concat()));
    data.extend(row(2));
    data.extend(plain_text(0, "x")); // A3: text, not counted. B3: empty, not counted.
    let book = book();
    let sheet = worksheet(&data);
    let parts: [(&str, &[u8]); 5] = [
        ("[Content_Types].xml", TYPES.as_bytes()),
        ("_rels/.rels", ROOT.as_bytes()),
        ("records/book.bin", &book),
        ("records/_rels/book.bin.rels", RELS.as_bytes()),
        ("data/one.bin", &sheet),
    ];
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, bytes) in parts {
        z.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(bytes).unwrap();
    }
    z.finish().unwrap().into_inner()
}

fn formula_text(wb: &Workbook, at: CellRef) -> Option<String> {
    wb.sheet(0).and_then(|s| s.cell(at)).and_then(|c| c.formula.clone()).and_then(|f| f.text_at(at))
}
fn value_at(wb: &Workbook, at: CellRef) -> Value {
    wb.sheet(0).expect("sheet").value(at)
}
fn set_number(wb: &mut Workbook, at: CellRef, n: f64) {
    wb.sheet_mut(0).expect("sheet").cells.set(at, Cell::value(Value::Number(n)));
}
fn recalc(wb: &mut Workbook) {
    let mut calc = cella_calc::recalc::Calc::new();
    calc.recalc_all(wb);
}

#[test]
fn xlsb_mul_formula_recalculates_and_survives_xlsx_roundtrip() {
    let a1 = CellRef::new(0, 0);
    let b1 = CellRef::new(0, 1);
    let c1 = CellRef::new(0, 2);
    let b2 = CellRef::new(1, 1);
    let c2 = CellRef::new(1, 2);
    let d2 = CellRef::new(1, 3);
    let e1 = CellRef::new(0, 4);
    let f1 = CellRef::new(0, 5);
    let g1 = CellRef::new(0, 6);
    let h1 = CellRef::new(0, 7);
    let g2 = CellRef::new(1, 6);
    let a3 = CellRef::new(2, 0);
    let b3 = CellRef::new(2, 1);
    let (wb, _) = io::open_bytes("book.xlsb", &xlsb_bytes()).expect("open xlsb");
    // Imported with live formulas and their caches, $ markers included.
    assert_eq!(formula_text(&wb, b1).as_deref(), Some("A1*3"));
    assert_eq!(formula_text(&wb, c1).as_deref(), Some("$A$1*3"));
    assert_eq!(value_at(&wb, b1), Value::Number(6.0));
    assert_eq!(value_at(&wb, c1), Value::Number(6.0));
    // Phase 1 shapes: mixed precedence and a right-nested subtraction keep their trees.
    assert_eq!(formula_text(&wb, b2).as_deref(), Some("A1+A2*3"));
    assert_eq!(formula_text(&wb, c2).as_deref(), Some("A1-(A2-3)"));
    assert_eq!(formula_text(&wb, d2).as_deref(), Some("-A1+A2"));
    assert_eq!(value_at(&wb, b2), Value::Number(17.0));
    assert_eq!(value_at(&wb, c2), Value::Number(0.0));
    assert_eq!(value_at(&wb, d2), Value::Number(3.0));
    assert_eq!(formula_text(&wb, e1).as_deref(), Some("SUM(A1:A2)"));
    assert_eq!(formula_text(&wb, f1).as_deref(), Some("AVERAGE(A1:A2)"));
    assert_eq!(value_at(&wb, e1), Value::Number(7.0));
    assert_eq!(value_at(&wb, f1), Value::Number(3.5));
    // MIN/MAX/COUNT arrive as live formulas too, with the COUNT premise on the sheet:
    // A3 holds text and B3 is empty, so COUNT(A3:B3) is 0.
    assert_eq!(formula_text(&wb, g1).as_deref(), Some("MIN(A1:A2)"));
    assert_eq!(formula_text(&wb, h1).as_deref(), Some("MAX(A1:A2)"));
    assert_eq!(formula_text(&wb, g2).as_deref(), Some("COUNT(A3:B3)"));
    assert_eq!(value_at(&wb, g1), Value::Number(2.0));
    assert_eq!(value_at(&wb, h1), Value::Number(5.0));
    assert_eq!(value_at(&wb, g2), Value::Number(0.0));
    assert_eq!(value_at(&wb, a3), Value::from("x"));
    assert_eq!(value_at(&wb, b3), Value::Empty);

    let original = wb.clone();
    // A1: 2 -> 10 must recalculate both formulas to 30.
    let mut wb = wb;
    set_number(&mut wb, a1, 10.0);
    set_number(&mut wb, a3, 7.0); // text -> number: now COUNT counts it (B3 still empty)
    recalc(&mut wb);
    assert_eq!(value_at(&wb, b1), Value::Number(30.0), "=A1*3 must recalculate");
    assert_eq!(value_at(&wb, c1), Value::Number(30.0), "=$A$1*3 must recalculate");
    // A1 = 10, A2 = 5: B2 = 10+15, C2 = 10-(5-3), D2 = -10+5.
    assert_eq!(value_at(&wb, b2), Value::Number(25.0));
    assert_eq!(value_at(&wb, c2), Value::Number(8.0), "right-nested subtraction must not flatten");
    assert_eq!(value_at(&wb, d2), Value::Number(-5.0));
    assert_eq!(value_at(&wb, e1), Value::Number(15.0), "SUM over A1:A2 must recalculate");
    assert_eq!(value_at(&wb, f1), Value::Number(7.5));
    // Results move and differ from every cache: MIN 2->5, MAX 5->10, COUNT 0->1.
    assert_eq!(value_at(&wb, g1), Value::Number(5.0), "MIN must recalculate");
    assert_eq!(value_at(&wb, h1), Value::Number(10.0), "MAX must recalculate");
    assert_eq!(value_at(&wb, g2), Value::Number(1.0), "COUNT must count only the numeric cell");

    // Saved as XLSX and reopened, the formulas (and caches) are still there and
    // the same edit recalculates again.
    let bytes = cella_xlsx::write_xlsx(&original).expect("save xlsx");
    let (mut back, _) = cella_xlsx::read_xlsx(&bytes).expect("reopen xlsx");
    assert_eq!(formula_text(&back, b1).as_deref(), Some("A1*3"));
    assert_eq!(formula_text(&back, c1).as_deref(), Some("$A$1*3"));
    assert_eq!(value_at(&back, b1), Value::Number(6.0));
    assert_eq!(formula_text(&back, b2).as_deref(), Some("A1+A2*3"));
    assert_eq!(formula_text(&back, c2).as_deref(), Some("A1-(A2-3)"));
    assert_eq!(formula_text(&back, d2).as_deref(), Some("-A1+A2"));
    assert_eq!(formula_text(&back, e1).as_deref(), Some("SUM(A1:A2)"));
    assert_eq!(formula_text(&back, f1).as_deref(), Some("AVERAGE(A1:A2)"));
    assert_eq!(formula_text(&back, g1).as_deref(), Some("MIN(A1:A2)"));
    assert_eq!(formula_text(&back, h1).as_deref(), Some("MAX(A1:A2)"));
    assert_eq!(formula_text(&back, g2).as_deref(), Some("COUNT(A3:B3)"));
    assert_eq!(value_at(&back, g1), Value::Number(2.0));
    assert_eq!(value_at(&back, h1), Value::Number(5.0));
    assert_eq!(value_at(&back, g2), Value::Number(0.0));
    assert_eq!(value_at(&back, a3), Value::from("x"));
    // A different input than the first recalculation (10 -> 30): the reopened
    // formulas must track the change (4 -> 12), not replay a stale result.
    set_number(&mut back, a1, 4.0);
    set_number(&mut back, a3, 7.0);
    set_number(&mut back, b3, 3.0); // empty -> number: COUNT now sees both cells
    recalc(&mut back);
    assert_eq!(value_at(&back, b1), Value::Number(12.0));
    assert_eq!(value_at(&back, c1), Value::Number(12.0));
    // A1 = 4, A2 = 5: B2 = 4+15, C2 = 4-(5-3), D2 = -4+5.
    assert_eq!(value_at(&back, b2), Value::Number(19.0));
    assert_eq!(value_at(&back, c2), Value::Number(2.0));
    assert_eq!(value_at(&back, d2), Value::Number(1.0));
    assert_eq!(value_at(&back, e1), Value::Number(9.0));
    assert_eq!(value_at(&back, f1), Value::Number(4.5));
    // MIN 2->4 and COUNT 0->2 after reopen; MAX stays 5 (A2 is still the largest).
    assert_eq!(value_at(&back, g1), Value::Number(4.0));
    assert_eq!(value_at(&back, h1), Value::Number(5.0));
    assert_eq!(value_at(&back, g2), Value::Number(2.0));
    // One more change on the reopened book: A1 past A2 flips both extremes.
    set_number(&mut back, a1, 10.0);
    recalc(&mut back);
    assert_eq!(value_at(&back, g1), Value::Number(5.0));
    assert_eq!(value_at(&back, h1), Value::Number(10.0));
    assert_eq!(value_at(&back, g2), Value::Number(2.0));
}
