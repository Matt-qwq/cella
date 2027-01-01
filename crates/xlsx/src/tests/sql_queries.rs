//! The saved SQL query part (`xl/cella/sql-queries.json`): versioned, independent of the ordinary
//! queries and model pivots, never able to break an open, and absent when the workbook has none.

use std::io::Read;

use cella_model::sql::SqlQuery;
use cella_model::{PivotSourceKind, PivotTable, Query, QueryLoad, QuerySource, Sheet, Workbook};

use crate::tests::{declaring, minimal};
use crate::{read_xlsx, write_xlsx};

/// The part this test is about, spelled out so renaming the module cannot make the test vacuous.
const PART: &str = "xl/cella/sql-queries.json";

fn part_names(bytes: &[u8]) -> Vec<String> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes.to_vec())).unwrap();
    (0..zip.len()).filter_map(|i| zip.by_index(i).ok().map(|f| f.name().to_string())).collect()
}

fn part_text(bytes: &[u8], name: &str) -> String {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes.to_vec())).unwrap();
    let mut s = String::new();
    zip.by_name(name).unwrap().read_to_string(&mut s).unwrap();
    s
}

fn saved() -> Vec<SqlQuery> {
    vec![
        SqlQuery {
            name: "本月合计".into(),
            sql: "SELECT SUM(\"金额\") AS \"合计\" FROM \"本月\"".into(),
            tables: vec![("本月".into(), "'订单'!A1:B3".into())],
            header: true,
            starred: true,
            sheet: "月报".into(),
            at: "C4".into(),
            rows: 2,
            cols: 1,
        },
        SqlQuery {
            name: "NoHeader".into(),
            sql: "SELECT * FROM Data".into(),
            tables: Vec::new(),
            header: false,
            starred: false,
            sheet: "Out".into(),
            at: "A1".into(),
            rows: 4,
            cols: 3,
        },
    ]
}

fn book_with_sql() -> Workbook {
    let mut wb = Workbook::new();
    wb.sheets[0] = std::sync::Arc::new(Sheet::new("订单"));
    wb.sql_queries = saved();
    wb
}

fn with_part(json: &[u8]) -> Vec<u8> {
    let sheet = r#"<sheetData><row r="1"><c r="A1"><v>7</v></c></row></sheetData>"#;
    minimal(sheet, &[(PART, std::str::from_utf8(json).unwrap())], "", "")
}

#[test]
fn sql_queries_roundtrip_in_their_own_versioned_part() {
    let wb = book_with_sql();
    let bytes = write_xlsx(&wb).unwrap();
    let names = part_names(&bytes);
    assert!(names.contains(&PART.to_string()), "the part is written: {names:?}");
    let raw = part_text(&bytes, PART);
    assert!(raw.contains("\"version\":1"), "the part carries its version: {raw}");
    assert!(!raw.contains("\"snapshot\""), "no preview or session data in the file: {raw}");
    let (back, report) = read_xlsx(&bytes).unwrap();
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    assert_eq!(back.sql_queries, saved());
}

#[test]
fn a_workbook_without_sql_queries_writes_no_part() {
    let bytes = write_xlsx(&Workbook::new()).unwrap();
    assert!(!part_names(&bytes).iter().any(|n| n == PART), "no SQL query, no part");
}

#[test]
fn removing_the_last_query_removes_the_part() {
    let bytes = write_xlsx(&book_with_sql()).unwrap();
    let (mut back, _) = read_xlsx(&bytes).unwrap();
    assert_eq!(back.sql_queries.len(), 2);
    back.sql_queries.clear();
    let again = write_xlsx(&back).unwrap();
    assert!(!part_names(&again).iter().any(|n| n == PART), "an empty model writes no part");
    let (reopened, report) = read_xlsx(&again).unwrap();
    assert!(reopened.sql_queries.is_empty(), "the deleted queries do not come back");
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
}

#[test]
fn content_types_declares_json_once_with_queries_and_model_pivots() {
    let mut wb = book_with_sql();
    wb.queries.push(Query {
        id: 1,
        name: "Sales".into(),
        source: QuerySource::Csv { path: Some("sales.csv".into()), text: None, delimiter: ',' },
        steps: Vec::new(),
        load: QueryLoad::Model,
        columns: Vec::new(),
    });
    let mut pt = PivotTable { name: "ModelOne".into(), source: "Sales".into(), ..PivotTable::default() };
    pt.source_kind = PivotSourceKind::DataModel;
    std::sync::Arc::make_mut(&mut wb.sheets[0]).pivots.push(pt);
    let bytes = write_xlsx(&wb).unwrap();
    let types = part_text(&bytes, "[Content_Types].xml");
    assert_eq!(types.matches(r#"Extension="json""#).count(), 1, "{types}");
    assert!(types.contains(r#"ContentType="application/json""#), "{types}");
    let (back, report) = read_xlsx(&bytes).unwrap();
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    assert_eq!(back.sql_queries, saved());
    assert_eq!(back.queries.len(), 1, "the ordinary query is untouched");
    assert_eq!(back.sheet(0).map(|sh| sh.pivots.len()), Some(1), "the model pivot is untouched");
}

#[test]
fn an_old_query_without_a_header_flag_defaults_to_true() {
    let json = r#"{"version":1,"queries":[{"name":"Q","sql":"SELECT 1","sheet":"Data","at":"A1","rows":2,"cols":1}]}"#;
    let (wb, report) = read_xlsx(&with_part(json.as_bytes())).unwrap();
    assert!(!report.warnings.iter().any(|w| w.contains(PART)), "no SQL part warning: {:?}", report.warnings);
    assert_eq!(wb.sql_queries.len(), 1);
    assert!(wb.sql_queries[0].header, "an old record had a header row");
    assert!(wb.sql_queries[0].tables.is_empty());
}

#[test]
fn a_broken_part_is_a_warning_and_the_workbook_opens() {
    let (wb, report) = read_xlsx(&with_part(b"{not json")).unwrap();
    assert!(wb.sql_queries.is_empty());
    assert!(report.warnings.iter().any(|w| w.contains(PART)), "{:?}", report.warnings);
    assert_eq!(wb.sheets[0].name, "Data");
    assert_eq!(wb.sheets[0].value(cella_core::CellRef::new(0, 0)), cella_core::Value::Number(7.0));
}

#[test]
fn an_unknown_version_is_a_warning_and_is_not_loaded() {
    let json = r#"{"version":2,"queries":[{"name":"Q","sql":"SELECT 1","sheet":"Data","at":"A1","rows":2,"cols":1}]}"#;
    let (wb, report) = read_xlsx(&with_part(json.as_bytes())).unwrap();
    assert!(wb.sql_queries.is_empty(), "an unknown version is not guessed at");
    let warning = report.warnings.iter().find(|w| w.contains(PART)).expect("warning names the part");
    assert!(warning.contains("version 2"), "{warning}");
}

#[test]
fn an_oversized_part_is_refused_before_decompression_with_a_warning() {
    let file = declaring(with_part(b"{}"), PART, (crate::sql_queries::MAX_PART_BYTES + 1) as u32);
    let (wb, report) = read_xlsx(&file).unwrap();
    assert!(wb.sql_queries.is_empty());
    let warning = report.warnings.iter().find(|w| w.contains(PART)).expect("warning names the part");
    assert!(warning.contains("larger than"), "{warning}");
    assert_eq!(wb.sheets[0].value(cella_core::CellRef::new(0, 0)), cella_core::Value::Number(7.0));
}

#[test]
fn invalid_and_duplicate_entries_are_skipped_with_warnings() {
    let json = r#"{"version":1,"queries":[
        {"name":"Good","sql":"SELECT 1","sheet":"Data","at":"A1","rows":2,"cols":1},
        {"name":"","sql":"SELECT 1","sheet":"Data","at":"A1","rows":2,"cols":1},
        {"name":"BadSql","sql":"   ","sheet":"Data","at":"A1","rows":2,"cols":1},
        {"name":"BadTarget","sql":"SELECT 1","sheet":"Data","at":"nowhere","rows":2,"cols":1},
        {"name":"BadSize","sql":"SELECT 1","sheet":"Data","at":"A1","rows":1048577,"cols":1},
        {"name":"good","sql":"SELECT 2","sheet":"Data","at":"A1","rows":2,"cols":1}
    ]}"#;
    let (wb, report) = read_xlsx(&with_part(json.as_bytes())).unwrap();
    assert_eq!(wb.sql_queries.len(), 1, "only the valid first entry: {:?}", wb.sql_queries);
    assert_eq!(wb.sql_queries[0].name, "Good");
    assert!(wb.sql_queries[0].header);
    let warnings: Vec<&String> = report.warnings.iter().filter(|w| w.contains(PART)).collect();
    assert!(warnings.len() >= 3, "each skipped entry is explained: {warnings:?}");
    assert!(warnings.iter().any(|w| w.contains("duplicate")), "{warnings:?}");
    assert!(warnings.iter().any(|w| w.contains("blank")), "{warnings:?}");
}

#[test]
fn opening_a_workbook_with_a_query_does_not_run_it() {
    // The stored SQL names a table that does not exist; opening must still succeed with the
    // recipe listed and the saved cells intact.
    let json = r#"{"version":1,"queries":[{"name":"Q","sql":"SELECT * FROM MissingTable","sheet":"Data","at":"A2","rows":3,"cols":2}]}"#;
    let sheet = r#"<sheetData><row r="1"><c r="A1"><v>7</v></c></row></sheetData>"#;
    let bytes = minimal(sheet, &[(PART, json)], "", "");
    let (wb, report) = read_xlsx(&bytes).unwrap();
    assert!(!report.warnings.iter().any(|w| w.contains(PART)), "no SQL part warning: {:?}", report.warnings);
    assert_eq!(wb.sql_queries.len(), 1);
    assert_eq!(wb.sql_queries[0].name, "Q");
    assert_eq!(wb.sql_queries[0].rows, 3);
    assert_eq!(wb.sheets[0].value(cella_core::CellRef::new(0, 0)), cella_core::Value::Number(7.0));
}
