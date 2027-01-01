//! T (ordinary fill-formula reuse): a normal formula written out in full on every row may
//! reuse the previous row's parsed shape for its column when the file text is exactly what
//! that shape prints at the new cell — and must fall back to the ordinary parse for everything
//! else. These tests are the T01–T07/C01 matrix from `plan/xlsx-open-v2/verification.md` §5.2.
//!
//! Every fixture is also read with reuse disabled through the test-only plan switch, and the
//! two workbooks are compared cell by cell (value, formula text, shape spelling, file text,
//! fits, dynamic/array marks), so a hit that changed any meaning fails here even when the
//! printed text happens to match. The test-only stats prove the branches actually ran.

use std::sync::Arc;

use cella_core::{CellRef, Value};
use cella_model::Workbook;

use super::minimal;
use crate::read::read_xlsx_with;
use crate::sheet_read::{FillReuseStats, ReadPlan};

fn at(s: &str) -> CellRef {
    CellRef::parse(s).expect("address")
}

fn stats() -> Arc<FillReuseStats> {
    Arc::new(FillReuseStats::default())
}

fn whole_plan(stats: Option<Arc<FillReuseStats>>, disabled: bool) -> ReadPlan {
    ReadPlan {
        stream_min: u64::MAX,
        window: usize::MAX,
        chunk_min: usize::MAX,
        fill_stats: stats,
        fill_reuse_disabled: disabled,
        ..ReadPlan::default()
    }
}

fn chunked_plan(stats: Option<Arc<FillReuseStats>>, disabled: bool) -> ReadPlan {
    ReadPlan { stream_min: u64::MAX, window: usize::MAX, chunk_min: 256, fill_stats: stats, fill_reuse_disabled: disabled, ..ReadPlan::default() }
}

fn streamed_plan(stats: Option<Arc<FillReuseStats>>, window: usize) -> ReadPlan {
    ReadPlan { stream_min: 0, window, chunk_min: 256, fill_stats: stats, ..ReadPlan::default() }
}

fn open(body: &str, plan: ReadPlan) -> (Workbook, Vec<String>) {
    let bytes = minimal(body, &[], "", "");
    let (wb, report) = read_xlsx_with(&bytes, plan).expect("read");
    (wb, report.warnings)
}

/// The parcel's second cell format (right-aligned) so `s="1"` cells carry a distinct style.
const STYLES: &str = r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts><fills count="1"><fill><patternFill patternType="none"/></fill></fills><borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="2"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0" applyAlignment="1"><alignment horizontal="right"/></xf></cellXfs><cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles></styleSheet>"#;
const STYLES_RELS: &str =
    r#"<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>"#;

fn open_styled(body: &str, plan: ReadPlan) -> (Workbook, Vec<String>) {
    let bytes = minimal(body, &[("xl/styles.xml", STYLES)], STYLES_RELS, "");
    let (wb, report) = read_xlsx_with(&bytes, plan).expect("read");
    (wb, report.warnings)
}

fn sheet(wb: &Workbook) -> &cella_model::Sheet {
    wb.sheet(0).expect("sheet")
}

fn formula_text(wb: &Workbook, a: &str) -> String {
    let at = at(a);
    sheet(wb).cell(at).and_then(|c| c.formula).map(|f| f.text_at(at).unwrap_or_default()).unwrap_or_default()
}

fn has_formula(wb: &Workbook, a: &str) -> bool {
    sheet(wb).cell(at(a)).and_then(|c| c.formula).is_some()
}

fn cached(wb: &Workbook, a: &str) -> Value {
    sheet(wb).cell(at(a)).map(|c| c.value.clone()).unwrap_or(Value::Empty)
}

fn style_id(wb: &Workbook, a: &str) -> cella_model::StyleId {
    sheet(wb).cell(at(a)).map(|c| c.style).expect("cell")
}

fn shape_of(wb: &Workbook, a: &str) -> Arc<cella_formula::Shape> {
    sheet(wb).cell(at(a)).and_then(|c| c.formula).and_then(|f| f.shape()).expect("a parsed formula has a shape")
}

/// Candidate-vs-reference equality: values, styles, and for every formula its text at the
/// cell, its fallback-text presence, its shape spelling and fit, and its file spelling.
fn assert_same_workbooks(a: &Workbook, b: &Workbook, what: &str) {
    assert_eq!(a.sheets.len(), b.sheets.len(), "{what}: sheet count");
    for (sa, sb) in a.sheets.iter().zip(&b.sheets) {
        assert_eq!(sa.name, sb.name, "{what}: sheet name");
        assert_eq!(sa.cells.len(), sb.cells.len(), "{what}: {} cell count", sa.name);
        assert_eq!(sa.has_external_refs, sb.has_external_refs, "{what}: external flag");
        for (at, cell) in sa.cells.iter() {
            let other = sb.cells.get(at).unwrap_or_else(|| panic!("{what}: {at:?} missing"));
            assert!(cell == other, "{what}: cell {at:?} differs ({cell:?} vs {other:?})");
            match (&cell.formula, &other.formula) {
                (Some(f), Some(g)) => {
                    assert_eq!(f.text_at(at), g.text_at(at), "{what}: formula text at {at:?}");
                    assert_eq!(f.text.is_some(), g.text.is_some(), "{what}: fallback text at {at:?}");
                    assert_eq!(f.shape().map(|s| s.spelling()), g.shape().map(|s| s.spelling()), "{what}: shape spelling at {at:?}");
                    assert_eq!(f.shape().map(|s| s.fits(at)), g.shape().map(|s| s.fits(at)), "{what}: shape fits at {at:?}");
                    assert_eq!(crate::fmla::file_text(f, at).into_owned(), crate::fmla::file_text(g, at).into_owned(), "{what}: file text at {at:?}");
                    assert_eq!(f.dynamic, g.dynamic, "{what}: dynamic at {at:?}");
                    assert_eq!(f.array, g.array, "{what}: array range at {at:?}");
                }
                (None, None) => {}
                _ => panic!("{what}: formula presence differs at {at:?}"),
            }
        }
    }
}

fn col_name(mut n: u32) -> String {
    // 0-based column index -> spreadsheet letters.
    let mut s = Vec::new();
    loop {
        s.push(b'A' + (n % 26) as u8);
        n /= 26;
        if n == 0 {
            break;
        }
        n -= 1;
    }
    s.iter().rev().map(|b| char::from(*b)).collect()
}

/// T01: consecutive hits in two columns over at least five rows, crossing 9/10 and 99/100,
/// with per-row cached values and alternating styles that must stay each cell's own.
#[test]
fn t01_consecutive_hits_keep_each_cells_value_and_style() {
    let mut body = String::from("<sheetData>");
    for r in 8..=12u32 {
        let s = if r % 2 == 0 { 1 } else { 0 };
        body.push_str(&format!(
            "<row r=\"{r}\"><c r=\"A{r}\"><v>{r}</v></c><c r=\"B{r}\"><v>{}</v></c><c r=\"C{r}\"><v>2</v></c><c r=\"D{r}\"><v>3</v></c><c r=\"G{r}\" s=\"{s}\"><f>B{r}*C{r}+D{r}</f><v>{}</v></c></row>",
            r + 100,
            r * 2 + 3
        ));
    }
    for r in 98..=102u32 {
        body.push_str(&format!(
            "<row r=\"{r}\"><c r=\"B{r}\"><v>{}</v></c><c r=\"C{r}\"><v>3</v></c><c r=\"D{r}\"><v>1</v></c><c r=\"I{r}\"><f>B{r}*C{r}+D{r}</f><v>{}</v></c></row>",
            r,
            r * 3 + 1
        ));
    }
    body.push_str("</sheetData>");

    let st = stats();
    let (wb, _) = open_styled(&body, whole_plan(Some(st.clone()), false));
    assert_eq!(st.hits(), 8, "G9-12 and I99-102 hit");
    assert_eq!(st.attempts(), 8);
    assert_eq!(st.fallbacks(), 0);
    assert_eq!(st.seeds(), 2, "one seed per column");

    for r in 8..=12u32 {
        assert_eq!(formula_text(&wb, &format!("G{r}")), format!("B{r}*C{r}+D{r}"), "G{r}");
        assert_eq!(cached(&wb, &format!("G{r}")), Value::Number(f64::from(r * 2 + 3)), "G{r} cache");
    }
    for r in 98..=102u32 {
        assert_eq!(formula_text(&wb, &format!("I{r}")), format!("B{r}*C{r}+D{r}"), "I{r}");
        assert_eq!(cached(&wb, &format!("I{r}")), Value::Number(f64::from(r * 3 + 1)), "I{r} cache");
    }
    // Styles alternated by row in the file; a hit must not copy the previous cell's style.
    assert_ne!(style_id(&wb, "G8"), style_id(&wb, "G9"), "alternating styles read back");
    assert!(Arc::ptr_eq(&shape_of(&wb, "G8"), &shape_of(&wb, "G12")), "hits reuse the seeded shape");
    assert!(Arc::ptr_eq(&shape_of(&wb, "I98"), &shape_of(&wb, "I102")), "hits reuse the seeded shape");

    let (reference, _) = open_styled(&body, whole_plan(None, true));
    assert_same_workbooks(&wb, &reference, "t01 candidate vs reference");
}

/// T02: a broken chain (changed operator, wrong-row reference, a trailing space, a gap by
/// construction of the sequence) falls back per cell and a later run of the same fill hits
/// again; no cell ever inherits the previous cell's value.
#[test]
fn t02_broken_chain_falls_back_then_recovers() {
    let rows: [(u32, &str, &str); 10] = [
        (2, "B2*C2+D2", "102"),
        (3, "B3*C3+D3", "103"),
        (4, "B4*C4-D4", "104"),
        (5, "B5*C5-D5", "105"),
        (6, "B6*C6-D7", "106"),
        (7, "B7*C7-D7", "107"),
        (8, "B8*C8-D8", "108"),
        (9, "B9*C9-D9 ", "109"),
        (10, "B10*C10-D10", "110"),
        (11, "B11*C11-D11", "111"),
    ];
    let mut body = String::from("<sheetData>");
    for (r, f, v) in rows {
        body.push_str(&format!(
            "<row r=\"{r}\"><c r=\"B{r}\"><v>2</v></c><c r=\"C{r}\"><v>3</v></c><c r=\"D{r}\"><v>4</v></c><c r=\"G{r}\"><f>{f}</f><v>{v}</v></c></row>"
        ));
    }
    body.push_str("</sheetData>");

    let st = stats();
    let (wb, _) = open(&body, whole_plan(Some(st.clone()), false));
    // Attempts on rows 3,4,5,6,7,8,11; hits on 3,5,8,11; fallbacks on 4,6,7.
    // Row 9 (trailing space) is ineligible and invalidates; row 10 re-seeds without an attempt.
    assert_eq!(st.attempts(), 7);
    assert_eq!(st.hits(), 4);
    assert_eq!(st.fallbacks(), 3);
    assert_eq!(st.seeds(), 5, "rows 2, 4, 6, 7 and 10 seed");
    for (r, f, v) in rows {
        assert_eq!(formula_text(&wb, &format!("G{r}")), f.trim(), "G{r} text");
        assert_eq!(cached(&wb, &format!("G{r}")), Value::Number(v.parse::<f64>().unwrap()), "G{r} cache");
    }

    let (reference, _) = open(&body, whole_plan(None, true));
    assert_same_workbooks(&wb, &reference, "t02 candidate vs reference");
}

/// T03, slot limit: 40 formula columns over three rows. Only the first 32 columns ever seed;
/// the rest must still read correctly through the old path, every row.
#[test]
fn t03_candidate_slot_limit_never_merges_columns() {
    let mut body = String::from("<sheetData>");
    for r in 1..=3u32 {
        body.push_str(&format!("<row r=\"{r}\">"));
        for c in 0..40u32 {
            let l = col_name(c);
            body.push_str(&format!("<c r=\"{l}{r}\"><f>{l}{r}+{l}{r}</f><v>{}</v></c>", r * 100 + c));
        }
        body.push_str("</row>");
    }
    body.push_str("</sheetData>");

    let st = stats();
    let (wb, _) = open(&body, whole_plan(Some(st.clone()), false));
    assert_eq!(st.seeds(), 32, "the candidate table holds at most 32 columns");
    assert_eq!(st.hits(), 64, "the seeded 32 columns hit on rows 2 and 3");
    assert_eq!(st.attempts(), 64);
    assert_eq!(st.fallbacks(), 0);
    for c in 0..40u32 {
        let l = col_name(c);
        for r in 1..=3u32 {
            assert_eq!(formula_text(&wb, &format!("{l}{r}")), format!("{l}{r}+{l}{r}"), "{l}{r}");
            assert_eq!(cached(&wb, &format!("{l}{r}")), Value::Number(f64::from(r * 100 + c)));
        }
    }

    let (reference, _) = open(&body, whole_plan(None, true));
    assert_same_workbooks(&wb, &reference, "t03 slots candidate vs reference");
}

/// T03, boundaries: Z/AA/XFD columns, the first row, the last row (where a `+1` row offset
/// stops fitting), with no `#REF!` ever manufactured by prediction.
#[test]
fn t03_boundary_columns_and_last_row() {
    let body = "\
<sheetData>\
<row r=\"1\"><c r=\"Y1\"><v>2</v></c><c r=\"Z1\"><f>Y1*Y1</f><v>4</v></c><c r=\"AA1\"><f>Z1*Z1</f><v>16</v></c><c r=\"A1\"><v>3</v></c><c r=\"XFD1\"><f>A1*A1</f><v>9</v></c></row>\
<row r=\"2\"><c r=\"Y2\"><v>5</v></c><c r=\"Z2\"><f>Y2*Y2</f><v>25</v></c><c r=\"AA2\"><f>Z2*Z2</f><v>625</v></c><c r=\"XFD2\"><f>A2*A2</f><v>6</v></c></row>\
<row r=\"1048575\"><c r=\"G1048575\"><f>A1048576+A1048576</f><v>1</v></c></row>\
<row r=\"1048576\"><c r=\"G1048576\"><f>A1048575+A1048575</f><v>2</v></c><c r=\"H1048576\"><f>G1048576</f><v>2</v></c></row>\
</sheetData>";
    let st = stats();
    let (wb, _) = open(body, whole_plan(Some(st.clone()), false));
    assert_eq!(st.attempts(), 4, "Z/AA/XFD row 2 plus the last-row G attempt");
    assert_eq!(st.hits(), 3);
    assert_eq!(st.fallbacks(), 1, "G1048576 falls back: the seeded +1 offset does not fit");
    assert_eq!(formula_text(&wb, "Z2"), "Y2*Y2");
    assert_eq!(formula_text(&wb, "AA2"), "Z2*Z2");
    assert_eq!(formula_text(&wb, "XFD2"), "A2*A2");
    assert_eq!(formula_text(&wb, "G1048575"), "A1048576+A1048576");
    assert_eq!(formula_text(&wb, "G1048576"), "A1048575+A1048575");
    assert_eq!(formula_text(&wb, "H1048576"), "G1048576");
    for a in ["Z1", "Z2", "AA1", "AA2", "XFD1", "XFD2", "G1048575", "G1048576", "H1048576"] {
        assert!(!formula_text(&wb, a).contains("#REF!"), "{a} manufactured a #REF!");
    }

    let (reference, _) = open(body, whole_plan(None, true));
    assert_same_workbooks(&wb, &reference, "t03 boundaries candidate vs reference");
}

/// T03, coordinates: a missing `r` still lands on the real column (and can hit), a cell whose
/// own `r` names another row never attempts or seeds, and duplicate/backward rows re-seed
/// instead of matching against a stale predecessor.
#[test]
fn t03_missing_wrong_and_duplicate_coordinates() {
    // Missing `r`: six plain cells, then the formula cell is column G by position.
    let body = "\
<sheetData>\
<row r=\"2\"><c><v>1</v></c><c><v>2</v></c><c><v>3</v></c><c><v>4</v></c><c><v>5</v></c><c><v>6</v></c><c><f>F2+F2</f><v>12</v></c></row>\
<row r=\"3\"><c><v>1</v></c><c><v>2</v></c><c><v>3</v></c><c><v>4</v></c><c><v>5</v></c><c><v>7</v></c><c><f>F3+F3</f><v>14</v></c></row>\
</sheetData>";
    let st = stats();
    let (wb, _) = open(body, whole_plan(Some(st.clone()), false));
    assert_eq!(st.hits(), 1, "the r-less G3 hit G2's shape");
    assert_eq!(formula_text(&wb, "G2"), "F2+F2");
    assert_eq!(formula_text(&wb, "G3"), "F3+F3");
    assert_eq!(cached(&wb, "G3"), Value::Number(14.0));

    // Wrong-row coordinate: the stray G5 inside row 2's element invalidates column G, so G3
    // seeds afresh and only G4 hits.
    let body = "\
<sheetData>\
<row r=\"2\"><c r=\"G2\"><f>B2*C2</f><v>22</v></c><c r=\"G5\"><f>B5*C5</f><v>55</v></c></row>\
<row r=\"3\"><c r=\"G3\"><f>B3*C3</f><v>33</v></c></row>\
<row r=\"4\"><c r=\"G4\"><f>B4*C4</f><v>44</v></c></row>\
</sheetData>";
    let st = stats();
    let (wb, _) = open(body, whole_plan(Some(st.clone()), false));
    assert_eq!(st.attempts(), 1);
    assert_eq!(st.hits(), 1, "only G4 hits; G3 re-seeded after the stray");
    assert_eq!(formula_text(&wb, "G5"), "B5*C5");
    assert_eq!(cached(&wb, "G5"), Value::Number(55.0));
    assert_eq!(formula_text(&wb, "G4"), "B4*C4");
    let (reference, _) = open(body, whole_plan(None, true));
    assert_same_workbooks(&wb, &reference, "t03 wrong-row candidate vs reference");

    // Duplicate and backward rows: 2, 3, 3, 4, 2, 3 — hits on each genuine next row only,
    // and the last writer wins each duplicated cell, exactly as the reference read does.
    let body = "\
<sheetData>\
<row r=\"2\"><c r=\"G2\"><f>B2*C2</f><v>2</v></c></row>\
<row r=\"3\"><c r=\"G3\"><f>B3*C3</f><v>3</v></c></row>\
<row r=\"3\"><c r=\"G3\"><f>B3*C3</f><v>33</v></c></row>\
<row r=\"4\"><c r=\"G4\"><f>B4*C4</f><v>4</v></c></row>\
<row r=\"2\"><c r=\"G2\"><f>B2*C2</f><v>22</v></c></row>\
<row r=\"3\"><c r=\"G3\"><f>B3*C3</f><v>333</v></c></row>\
</sheetData>";
    let st = stats();
    let (wb, _) = open(body, whole_plan(Some(st.clone()), false));
    assert_eq!(st.hits(), 3, "rows 3(first), 4 and 3(again after the backward row)");
    assert_eq!(st.fallbacks(), 0);
    assert_eq!(cached(&wb, "G2"), Value::Number(22.0));
    assert_eq!(cached(&wb, "G3"), Value::Number(333.0));
    assert_eq!(formula_text(&wb, "G4"), "B4*C4");
    let (reference, _) = open(body, whole_plan(None, true));
    assert_same_workbooks(&wb, &reference, "t03 duplicate rows candidate vs reference");
}

/// T04: position-dependent shapes the old reader already handles must not be disturbed:
/// `$A$1:A1` at B2 needs no `@`, `$A$1:A2` at B3 does (and only B3 saves `_xlfn.SINGLE(...)`),
/// in either document order; absolute-part and whole row/column forms never seed.
#[test]
fn t04_position_dependent_refs_are_untouched() {
    let forward = "\
<sheetData>\
<row r=\"1\"><c r=\"A1\"><v>1</v></c></row>\
<row r=\"2\"><c r=\"A2\"><v>2</v></c><c r=\"B2\"><f>$A$1:A1</f><v>1</v></c></row>\
<row r=\"3\"><c r=\"B3\"><f>$A$1:A2</f><v>1</v></c></row>\
</sheetData>";
    let reverse = "\
<sheetData>\
<row r=\"1\"><c r=\"A1\"><v>1</v></c></row>\
<row r=\"3\"><c r=\"B3\"><f>$A$1:A2</f><v>1</v></c></row>\
<row r=\"2\"><c r=\"A2\"><v>2</v></c><c r=\"B2\"><f>$A$1:A1</f><v>1</v></c></row>\
</sheetData>";
    for (body, what) in [(forward, "forward"), (reverse, "reverse")] {
        let st = stats();
        let (wb, _) = open(body, whole_plan(Some(st.clone()), false));
        assert_eq!(st.hits(), 0, "{what}: a range shape never seeds");
        assert_eq!(st.attempts(), 0, "{what}");
        assert_eq!(formula_text(&wb, "B2"), "$A$1:A1", "{what}: B2");
        assert_eq!(formula_text(&wb, "B3"), "@$A$1:A2", "{what}: B3");
        let saved = crate::write_xlsx(&wb).expect("save");
        let xml = {
            let mut pkg = crate::package::Package::open(&saved).expect("package");
            String::from_utf8(pkg.read("xl/worksheets/sheet1.xml").expect("part").expect("sheet")).expect("utf8")
        };
        assert!(xml.contains("_xlfn.SINGLE($A$1:A2)"), "{what}: {xml}");
        assert!(!xml.contains("_xlfn.SINGLE($A$1:A1)"), "{what}: {xml}");
        let (back, _) = crate::read_xlsx(&saved).expect("reopen");
        assert_eq!(formula_text(&back, "B2"), "$A$1:A1", "{what}: reopened B2");
        assert_eq!(formula_text(&back, "B3"), "@$A$1:A2", "{what}: reopened B3");
    }

    // Absolute parts and whole rows/columns: identical texts, still no reuse.
    let body = "\
<sheetData>\
<row r=\"2\"><c r=\"B2\"><f>$A2</f><v>1</v></c><c r=\"C2\"><f>A$1</f><v>1</v></c><c r=\"D2\"><f>$A$1</f><v>1</v></c><c r=\"E2\"><f>SUM(2:2)</f><v>1</v></c><c r=\"F2\"><f>SUM(A:A)</f><v>1</v></c></row>\
<row r=\"3\"><c r=\"B3\"><f>$A3</f><v>1</v></c><c r=\"C3\"><f>A$1</f><v>1</v></c><c r=\"D3\"><f>$A$1</f><v>1</v></c><c r=\"E3\"><f>SUM(3:3)</f><v>1</v></c><c r=\"F3\"><f>SUM(A:A)</f><v>1</v></c></row>\
</sheetData>";
    let st = stats();
    let (wb, _) = open(body, whole_plan(Some(st.clone()), false));
    assert_eq!((st.attempts(), st.hits(), st.seeds()), (0, 0, 0), "no absolute/range/whole form seeds");
    assert_eq!(formula_text(&wb, "B3"), "$A3");
    assert_eq!(formula_text(&wb, "C3"), "A$1");
    assert_eq!(formula_text(&wb, "D3"), "$A$1");
    assert_eq!(formula_text(&wb, "E3"), "SUM(3:3)");
    assert_eq!(formula_text(&wb, "F3"), "SUM(A:A)");
    let (reference, _) = open(body, whole_plan(None, true));
    assert_same_workbooks(&wb, &reference, "t04 absolute forms candidate vs reference");

    // The same mixed sheet read streamed (rows split across windows) agrees with the whole
    // read, and an allowed fill column in it still hits across window boundaries.
    let mut mixed = String::from("<sheetData>");
    for r in 2..=5u32 {
        mixed.push_str(&format!(
            "<row r=\"{r}\"><c r=\"B{r}\"><f>$A$1:A{r}</f><v>1</v></c><c r=\"G{r}\"><f>A{r}+A{r}</f><v>{}</v></c><c r=\"H{r}\"><f>$A{r}</f><v>1</v></c></row>",
            r * 2
        ));
    }
    mixed.push_str("</sheetData>");
    let (whole, _) = open(&mixed, whole_plan(None, false));
    let st = stats();
    let (streamed, _) = open(&mixed, streamed_plan(Some(st.clone()), 512));
    assert_same_workbooks(&whole, &streamed, "t04 whole vs streamed");
    assert_eq!(st.hits(), 3, "G3-G5 hit across streamed windows");
}

/// T05: the syntax fallback set. Every case is written on two consecutive rows in its own
/// column; none may seed or attempt, and each must read exactly as the reference path reads
/// it (parse success or failure, canonical text, external marking and warnings included).
#[test]
fn t05_syntax_fallback_set_never_attempts() {
    // (column, row-2 formula in XML, row-3 formula in XML)
    let long = format!("{}B2", "B2+C2+".repeat(45));
    let long3 = format!("{}B3", "B3+C3+".repeat(45));
    assert!(long.len() > 128, "the long case really is over the byte bound");
    let cases: [(u32, String, String); 20] = [
        (1, "b2*c2".into(), "b3*c3".into()),
        (2, "B2 * C2".into(), "B3 * C3".into()),
        (3, " B2*C2".into(), " B3*C3".into()),
        (4, "B2*C2 ".into(), "B3*C3 ".into()),
        (5, "=B2*C2".into(), "=B3*C3".into()),
        (6, "B02*C02".into(), "B03*C03".into()),
        (7, "B2+1".into(), "B3+1".into()),
        (8, "B2+1E3".into(), "B3+2E3".into()),
        (9, "\"B2\"&amp;C2".into(), "\"B3\"&amp;C3".into()),
        (10, "B2+#REF!".into(), "B3+#REF!".into()),
        (11, "MyName*2".into(), "MyName*2".into()),
        (12, "'My Sheet'!B2*2".into(), "'My Sheet'!B3*2".into()),
        (13, "Table1[Col1]*2".into(), "Table1[Col1]*2".into()),
        (14, "[1]Src!B2*2".into(), "[1]Src!B3*2".into()),
        (15, "B2+C2+D2+A2+B2+C2+D2+A2+B2".into(), "B3+C3+D3+A3+B3+C3+D3+A3+B3".into()),
        (16, long.clone(), long3.clone()),
        (17, "B2**C2".into(), "B3**C3".into()),
        (18, "(B2+C2)*D2".into(), "(B3+C3)*D3".into()),
        (19, "-B2+C2".into(), "-B3+C3".into()),
        (20, "SUM(B2:C2)".into(), "SUM(B3:C3)".into()),
    ];
    let mut body = String::from("<sheetData>");
    for r in [2u32, 3] {
        body.push_str(&format!("<row r=\"{r}\">"));
        for (col, f2, f3) in &cases {
            let l = col_name(*col);
            let f = if r == 2 { f2 } else { f3 };
            body.push_str(&format!("<c r=\"{l}{r}\"><f>{f}</f><v>7</v></c>"));
        }
        body.push_str("</row>");
    }
    body.push_str("</sheetData>");

    let st = stats();
    let (wb, warnings) = open(&body, whole_plan(Some(st.clone()), false));
    assert_eq!((st.attempts(), st.hits(), st.fallbacks(), st.seeds()), (0, 0, 0, 0), "no fallback-set case may attempt");
    assert!(sheet(&wb).has_external_refs, "the external case still marks the sheet");
    // Spot-check the canonical spellings the old path is known to produce.
    assert_eq!(formula_text(&wb, "B2"), "B2*C2", "lowercase canonicalises");
    assert_eq!(formula_text(&wb, "F2"), "B2*C2", "leading '=' is stripped by the old path");
    assert_eq!(formula_text(&wb, "G2"), "B2*C2", "leading zeros canonicalise");
    assert_eq!(formula_text(&wb, "H2"), "B2+1");
    assert_eq!(formula_text(&wb, "R2"), "B2**C2", "damaged text is kept whole");
    assert!(
        sheet(&wb).cell(at("R2")).and_then(|c| c.formula).is_some_and(|f| f.expr_at(at("R2")).is_none()),
        "damaged text does not parse, as before"
    );

    let (reference, ref_warnings) = open(&body, whole_plan(None, true));
    assert_same_workbooks(&wb, &reference, "t05 candidate vs reference");
    assert_eq!(warnings, ref_warnings, "t05 warnings");
}

/// T06a: file-rewrite spellings (`_xlfn.`, `_xlws.`, `_xlpm.`, LET/LAMBDA, XLOOKUP) never
/// seed; their model text and saved file text are exactly the reference read's.
#[test]
fn t06_file_rewrite_forms_never_seed() {
    let body = "\
<sheetData>\
<row r=\"2\"><c r=\"B2\"><f>_xlfn.XLOOKUP(B2,C2:C3,D2:D3)</f><v>1</v></c><c r=\"C2\"><f>LET(x,B2,x*2)</f><v>2</v></c><c r=\"D2\"><f>LAMBDA(x,x*B2)(C2)</f><v>3</v></c><c r=\"E2\"><f>_xlws.FILTER(B2:B3,B2:B3&gt;0)</f><v>4</v></c><c r=\"F2\"><f>_xlpm.x*2</f><v>5</v></c><c r=\"H2\"><f>\"_xlfn.XLOOKUP\"&amp;B2</f><v>6</v></c></row>\
<row r=\"3\"><c r=\"B3\"><f>_xlfn.XLOOKUP(B3,C3:C4,D3:D4)</f><v>1</v></c><c r=\"C3\"><f>LET(x,B3,x*2)</f><v>2</v></c><c r=\"D3\"><f>LAMBDA(x,x*B3)(C3)</f><v>3</v></c><c r=\"E3\"><f>_xlws.FILTER(B3:B4,B3:B4&gt;0)</f><v>4</v></c><c r=\"F3\"><f>_xlpm.x*2</f><v>5</v></c><c r=\"H3\"><f>\"_xlfn.XLOOKUP\"&amp;B3</f><v>6</v></c></row>\
</sheetData>";
    let st = stats();
    let (wb, _) = open(body, whole_plan(Some(st.clone()), false));
    assert_eq!((st.attempts(), st.hits(), st.seeds()), (0, 0, 0), "rewrite forms never seed");
    let let_at = at("C2");
    let let_formula = sheet(&wb).cell(let_at).and_then(|c| c.formula).expect("LET formula");
    let let_file = crate::fmla::file_text(&let_formula, let_at).into_owned();
    assert!(let_file.contains("_xlpm."), "LET parameters save prefixed: {let_file}");
    assert!(let_file.contains("LET("), "{let_file}");

    let (reference, _) = open(body, whole_plan(None, true));
    assert_same_workbooks(&wb, &reference, "t06a candidate vs reference");

    // Save and reopen: every canonical text survives the round trip.
    let saved = crate::write_xlsx(&wb).expect("save");
    let (back, _) = crate::read_xlsx(&saved).expect("reopen");
    for a in ["B2", "B3", "C2", "C3", "D2", "D3", "E2", "E3", "F2", "F3", "H2", "H3"] {
        assert_eq!(formula_text(&back, a), formula_text(&wb, a), "save/reopen {a}");
    }
}

/// T06b: Google Sheets wrappers. A known wrapper unwraps (and becomes dynamic) exactly as
/// before, an unknown one stays wrapped, and the wrapper's name inside a string means
/// nothing — none of them may seed a candidate from the raw file text.
#[test]
fn t06_google_wrappers_never_seed() {
    let body = "\
<sheetData>\
<row r=\"2\"><c r=\"B2\"><v>2</v></c><c r=\"A2\"><f>IFERROR(__xludf.DUMMYFUNCTION(\"B2*2\"),0)</f><v>4</v></c><c r=\"C2\"><f>IFERROR(__xludf.DUMMYFUNCTION(\"GOOGLETRANSLATE(\"\"hi\"\",\"\"en\"\",\"\"fr\"\")\"),\"x\")</f><v>9</v></c><c r=\"D2\"><f>\"DUMMYFUNCTION\"&amp;B2</f><v>1</v></c></row>\
<row r=\"3\"><c r=\"B3\"><v>3</v></c><c r=\"A3\"><f>IFERROR(__xludf.DUMMYFUNCTION(\"B3*2\"),0)</f><v>6</v></c><c r=\"C3\"><f>IFERROR(__xludf.DUMMYFUNCTION(\"GOOGLETRANSLATE(\"\"hi\"\",\"\"en\"\",\"\"fr\"\")\"),\"x\")</f><v>9</v></c><c r=\"D3\"><f>\"DUMMYFUNCTION\"&amp;B3</f><v>1</v></c></row>\
</sheetData>";
    let known_plan = |stats: Option<Arc<FillReuseStats>>, disabled: bool| ReadPlan {
        known_function: crate::KnownFunctions::new(&crate::fmla::test_known_function),
        fill_stats: stats,
        fill_reuse_disabled: disabled,
        ..whole_plan(None, false)
    };
    let st = stats();
    let (wb, _) = open(body, known_plan(Some(st.clone()), false));
    assert_eq!((st.attempts(), st.hits(), st.seeds()), (0, 0, 0), "wrapper rows never seed from raw text");
    assert_eq!(formula_text(&wb, "A2"), "B2*2", "known wrapper unwraps");
    assert_eq!(formula_text(&wb, "A3"), "B3*2");
    let a2 = sheet(&wb).cell(at("A2")).and_then(|c| c.formula).expect("A2 formula");
    assert!(a2.dynamic, "an unwrapped Google formula is dynamic, as before");
    assert!(formula_text(&wb, "C2").contains("DUMMYFUNCTION"), "unknown wrapper stays: {}", formula_text(&wb, "C2"));
    assert_eq!(formula_text(&wb, "D2"), "\"DUMMYFUNCTION\"&B2", "the name in a string is not a wrapper");

    let (reference, _) = open(body, known_plan(None, true));
    assert_same_workbooks(&wb, &reference, "t06b candidate vs reference");
}

/// T06c: `@`, `#` and trim references (all saved under a call spelling) never seed, and their
/// saved file text keeps the prefixes the reference read produces.
#[test]
fn t06_at_spill_and_trim_never_seed() {
    let body = "\
<sheetData>\
<row r=\"2\"><c r=\"B2\" cm=\"1\"><f>@A2:A3</f><v>1</v></c><c r=\"C2\" cm=\"1\"><f>B2#*2</f><v>2</v></c><c r=\"D2\" cm=\"1\"><f>_xlfn.TRIMRANGE(B2:C3,1,1)</f><v>3</v></c><c r=\"E2\" cm=\"1\"><f>B2.:C3*2</f><v>4</v></c></row>\
<row r=\"3\"><c r=\"B3\" cm=\"1\"><f>@A2:A3</f><v>1</v></c><c r=\"C3\" cm=\"1\"><f>B3#*2</f><v>2</v></c><c r=\"D3\" cm=\"1\"><f>_xlfn.TRIMRANGE(B3:C4,1,1)</f><v>3</v></c><c r=\"E3\" cm=\"1\"><f>B3.:C4*2</f><v>4</v></c></row>\
</sheetData>";
    let st = stats();
    let (wb, _) = open(body, whole_plan(Some(st.clone()), false));
    assert_eq!((st.attempts(), st.hits(), st.seeds()), (0, 0, 0));
    let file = |a: &str| {
        let at = at(a);
        let f = sheet(&wb).cell(at).and_then(|c| c.formula).expect("formula");
        crate::fmla::file_text(&f, at).into_owned()
    };
    assert!(file("B2").contains("_xlfn.SINGLE"), "@ saves as SINGLE: {}", file("B2"));
    assert!(file("C2").contains("_xlfn.ANCHORARRAY"), "# saves as ANCHORARRAY: {}", file("C2"));
    assert!(file("D2").contains("TRIMRANGE"), "{}", file("D2"));

    let (reference, _) = open(body, whole_plan(None, true));
    assert_same_workbooks(&wb, &reference, "t06c candidate vs reference");
}

/// T07a: the same text under different `<f>` metadata. Only absent/`normal` kinds without
/// `si`/`ref` and without `cm` may seed; shared masters/members, arrays, dataTables and
/// unknown kinds keep their own handling and never leak into the fill candidate.
#[test]
fn t07_kind_and_attribute_metadata_gates_reuse() {
    let body = "\
<sheetData>\
<row r=\"2\"><c r=\"G2\"><f>B2*C2+D2</f><v>1</v></c><c r=\"H2\"><f t=\"normal\">B2*C2</f><v>2</v></c><c r=\"I2\"><f t=\"bogus\">B2*C2</f><v>3</v></c><c r=\"J2\"><f si=\"0\">B2*C2</f><v>4</v></c><c r=\"K2\"><f ref=\"K2:K3\">B2*C2</f><v>5</v></c></row>\
<row r=\"3\"><c r=\"G3\"><f>B3*C3+D3</f><v>1</v></c><c r=\"H3\"><f t=\"normal\">B3*C3</f><v>2</v></c><c r=\"I3\"><f t=\"bogus\">B3*C3</f><v>3</v></c><c r=\"J3\"><f si=\"0\">B3*C3</f><v>4</v></c><c r=\"K3\"><f ref=\"K2:K3\">B3*C3</f><v>5</v></c></row>\
</sheetData>";
    let st = stats();
    let (wb, _) = open(body, whole_plan(Some(st.clone()), false));
    assert_eq!((st.attempts(), st.hits(), st.seeds()), (2, 2, 2), "only G and H seed; only their row 3 hits");
    assert_eq!(formula_text(&wb, "G3"), "B3*C3+D3");
    assert_eq!(formula_text(&wb, "H3"), "B3*C3");
    assert_eq!(formula_text(&wb, "I3"), "B3*C3", "an unknown kind is read by the old default branch");
    assert_eq!(formula_text(&wb, "J3"), "B3*C3", "si without t=shared is ignored by the old branch");
    assert_eq!(formula_text(&wb, "K3"), "B3*C3", "ref without t=shared/array is ignored by the old branch");
    assert!(sheet(&wb).cell(at("K2")).and_then(|c| c.formula).is_some_and(|f| f.array.is_none()), "ref alone makes no array formula");

    let (reference, _) = open(body, whole_plan(None, true));
    assert_same_workbooks(&wb, &reference, "t07a candidate vs reference");
}

/// T07b: shared families (including cross-window masters), a missing master, legacy arrays,
/// dynamic spills and `cm` forms.
#[test]
fn t07_shared_array_dynamic_and_missing_master() {
    // Shared family G2:G4 plus a missing-master interruption in column H.
    let body = "\
<sheetData>\
<row r=\"2\"><c r=\"G2\"><f t=\"shared\" ref=\"G2:G4\" si=\"0\">B2*C2</f><v>20</v></c><c r=\"H2\"><f>B2*C2</f><v>2</v></c></row>\
<row r=\"3\"><c r=\"G3\"><f t=\"shared\" si=\"0\"/><v>21</v></c><c r=\"H3\"><f t=\"shared\" si=\"9\"/><v>33</v></c></row>\
<row r=\"4\"><c r=\"G4\"><f t=\"shared\" si=\"0\"/><v>22</v></c><c r=\"H4\"><f>B4*C4</f><v>4</v></c></row>\
<row r=\"5\"><c r=\"H5\"><f>B5*C5</f><v>5</v></c></row>\
</sheetData>";
    let st = stats();
    let (wb, warnings) = open(body, whole_plan(Some(st.clone()), false));
    assert_eq!((st.attempts(), st.hits()), (1, 1), "only H5 hits: the shared family and the missing master never seed");
    assert_eq!(formula_text(&wb, "G3"), "B3*C3");
    assert_eq!(formula_text(&wb, "G4"), "B4*C4");
    assert!(Arc::ptr_eq(&shape_of(&wb, "G2"), &shape_of(&wb, "G4")), "the shared family keeps one shape");
    assert!(!has_formula(&wb, "H3"), "a missing master keeps only the cached value");
    assert_eq!(cached(&wb, "H3"), Value::Number(33.0));
    assert!(warnings.iter().any(|w| w.contains("missing master")), "warnings: {warnings:?}");
    assert_eq!(formula_text(&wb, "H5"), "B5*C5");
    let (reference, ref_warnings) = open(body, whole_plan(None, true));
    assert_same_workbooks(&wb, &reference, "t07b shared candidate vs reference");
    assert_eq!(warnings, ref_warnings);

    // The shared master sits in an earlier streamed window; members still find it.
    let mut body = String::from("<sheetData>");
    for r in 1..=30u32 {
        body.push_str(&format!("<row r=\"{r}\"><c r=\"A{r}\"><v>{r}</v></c>"));
        if r == 3 {
            body.push_str("<c r=\"B3\"><f t=\"shared\" ref=\"B3:B30\" si=\"0\">A3*2</f><v>6</v></c>");
        } else if r > 3 {
            body.push_str(&format!("<c r=\"B{r}\"><f t=\"shared\" si=\"0\"/><v>{}</v></c>", r * 2));
        }
        body.push_str("</row>");
    }
    body.push_str("</sheetData>");
    let (wb, _) = open(&body, streamed_plan(None, 700));
    assert_eq!(formula_text(&wb, "B3"), "A3*2");
    assert_eq!(formula_text(&wb, "B25"), "A25*2");
    assert_eq!(formula_text(&wb, "B30"), "A30*2");

    // Legacy array (no cm), dynamic spill (cm array), and cm plain formulas.
    let body = "\
<sheetData>\
<row r=\"2\"><c r=\"A2\"><v>2</v></c><c r=\"B2\"><f t=\"array\" ref=\"B2:B3\">A2:A3*2</f><v>4</v></c><c r=\"C2\" cm=\"1\"><f t=\"array\" ref=\"C2:C3\">A2:A3*2</f><v>4</v></c><c r=\"D2\" cm=\"1\"><f>A2*A2</f><v>4</v></c></row>\
<row r=\"3\"><c r=\"A3\"><v>3</v></c><c r=\"B3\"><v>6</v></c><c r=\"C3\"><v>99</v></c><c r=\"D3\" cm=\"1\"><f>A3*2</f><v>6</v></c></row>\
</sheetData>";
    let st = stats();
    let (wb, _) = open(body, whole_plan(Some(st.clone()), false));
    assert_eq!((st.attempts(), st.hits(), st.seeds()), (0, 0, 0), "array and cm rows never seed");
    let b2 = sheet(&wb).cell(at("B2")).and_then(|c| c.formula).expect("legacy array anchor");
    assert_eq!(b2.array.as_deref().copied(), cella_core::RangeRef::parse("B2:B3"), "legacy array range kept");
    assert!(!b2.dynamic);
    assert_eq!(cached(&wb, "B3"), Value::Empty, "a derived array cell's cached value is not stored");
    let c2 = sheet(&wb).cell(at("C2")).and_then(|c| c.formula).expect("spill anchor");
    assert!(c2.dynamic && c2.array.is_none(), "a dynamic array anchor carries no legacy range");
    assert_eq!(sheet(&wb).value(at("C3")), Value::Number(99.0), "the spill value survives in the spill map");
    for a in ["D2", "D3"] {
        let f = sheet(&wb).cell(at(a)).and_then(|c| c.formula).expect("cm formula");
        assert!(f.dynamic, "{a} keeps its cm mark");
    }
    assert_eq!(formula_text(&wb, "D3"), "A3*2");

    // dataTable: formula dropped with its warning, value kept, nothing seeded.
    let body = "\
<sheetData>\
<row r=\"2\"><c r=\"B2\"><f t=\"dataTable\" ref=\"B2\">A2*A2</f><v>42</v></c></row>\
<row r=\"3\"><c r=\"B3\"><f t=\"dataTable\" ref=\"B3\">A3*2</f><v>43</v></c></row>\
</sheetData>";
    let st = stats();
    let (wb, warnings) = open(body, whole_plan(Some(st.clone()), false));
    assert_eq!((st.attempts(), st.hits()), (0, 0));
    assert!(!has_formula(&wb, "B2") && !has_formula(&wb, "B3"), "dataTable formulas are dropped as before");
    assert_eq!(cached(&wb, "B2"), Value::Number(42.0));
    assert!(warnings.iter().any(|w| w.contains("data tables")), "warnings: {warnings:?}");
}

/// The representative candidate-vs-reference comparison: one fixture carrying a hitting
/// column, a broken step, an ineligible numeric column and a damaged column. The candidate
/// read must prove hits and fallbacks in its counters while landing on exactly the reference
/// workbook; the disabled read must prove it took the reference path (all counters zero).
#[test]
fn candidate_matches_reference_on_a_mixed_fixture() {
    let mut body = String::from("<sheetData>");
    for r in 2..=7u32 {
        let g = if r == 4 { format!("B{r}*C{r}-D{r}") } else { format!("B{r}*C{r}+D{r}") };
        body.push_str(&format!(
            "<row r=\"{r}\"><c r=\"B{r}\"><v>2</v></c><c r=\"C{r}\"><v>3</v></c><c r=\"D{r}\"><v>4</v></c><c r=\"G{r}\"><f>{g}</f><v>{r}</v></c><c r=\"H{r}\"><f>A{r}+1</f><v>{r}</v></c><c r=\"I{r}\"><f>B{r}**C{r}</f><v>{r}</v></c></row>"
        ));
    }
    body.push_str("</sheetData>");

    let st = stats();
    let (wb, _) = open(&body, whole_plan(Some(st.clone()), false));
    assert!(st.hits() > 0, "the mixed fixture really hits");
    assert!(st.fallbacks() > 0, "the mixed fixture really falls back");
    assert_eq!(st.attempts(), st.hits() + st.fallbacks());

    let ref_stats = stats();
    let (reference, _) = open(&body, whole_plan(Some(ref_stats.clone()), true));
    assert_eq!(
        (ref_stats.attempts(), ref_stats.hits(), ref_stats.fallbacks(), ref_stats.seeds()),
        (0, 0, 0, 0),
        "the disabled read is the reference path"
    );
    assert_same_workbooks(&wb, &reference, "mixed candidate vs reference");
}

/// C01: one legal fixture (a >4 MiB rows region of fill formulas plus padding, so the chunk
/// planner really cuts it) read whole-sequential, whole-chunked and streamed gives the same
/// workbook — and the counters prove chunks actually started and hits happened on each path.
#[test]
fn c01_whole_chunked_and_streamed_reads_match_with_real_chunks() {
    const ROWS: u32 = 7_000;
    let padding = "x".repeat(650);
    let mut body = String::from("<sheetData>");
    for r in 1..=ROWS {
        body.push_str(&format!(
            "<row r=\"{r}\"><c r=\"A{r}\"><v>{r}</v></c><c r=\"B{r}\"><f>A{r}*D{r}</f><v>{}</v></c><c r=\"C{r}\" t=\"inlineStr\"><is><t>{padding}</t></is></c><c r=\"D{r}\"><v>2</v></c></row>",
            r * 2
        ));
    }
    body.push_str("</sheetData>");
    assert!(body.len() > 4 * 1024 * 1024, "fixture rows region is {} bytes, over the chunk piece size", body.len());

    let whole_stats = stats();
    let (whole, _) = open(&body, whole_plan(Some(whole_stats.clone()), false));
    assert_eq!(whole_stats.hits(), u64::from(ROWS - 1), "every row after the first hits when read in one pass");
    assert_eq!(whole_stats.fallbacks(), 0);
    assert_eq!(whole_stats.chunks_started(), 0, "the whole plan runs no chunks");

    let chunk_stats = stats();
    let (chunked, _) = open(&body, chunked_plan(Some(chunk_stats.clone()), false));
    assert!(chunk_stats.chunks_started() >= 2, "chunked plan started {} chunks", chunk_stats.chunks_started());
    assert!(chunk_stats.hits() > 0, "fills hit inside chunks too");
    assert_same_workbooks(&whole, &chunked, "c01 whole vs chunked");

    let stream_stats = stats();
    let (streamed, _) = open(&body, streamed_plan(Some(stream_stats.clone()), 8192));
    assert_same_workbooks(&whole, &streamed, "c01 whole vs streamed");
    assert_eq!(stream_stats.hits(), u64::from(ROWS - 1), "hits survive streamed window boundaries");
    assert_eq!(stream_stats.fallbacks(), 0);
}
