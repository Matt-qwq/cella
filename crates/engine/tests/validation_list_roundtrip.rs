//! H regression baseline: data.validation / data.dropdownList list rules and their XLSX round trip.
//! Read/execute the public Session commands and cella_xlsx read/write only; no product API added.

use cella_engine::Session;
use cella_engine::cmd::data::{check_validation, list_items};
use cella_engine::core::CellRef;
use cella_engine::model::{ErrorStyle, ValidationKind, Workbook};
use serde_json::json;

fn session() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s
}

fn validate(s: &mut Session, cell: &str, input: &str) -> bool {
    s.execute("data.validate", json!({"cell": cell, "input": input})).unwrap()["ok"] == json!(true)
}

fn roundtrip(wb: &Workbook) -> Workbook {
    let bytes = cella_xlsx::write_xlsx(wb).unwrap();
    let (wb2, _) = cella_xlsx::read_xlsx(&bytes).unwrap();
    wb2
}

#[test]
fn manual_list_survives_xlsx_roundtrip_and_validates() {
    let mut s = session();
    // A list typed without quotes is stored as the quoted inline literal in the file.
    s.execute(
        "data.validation",
        json!({
            "range": "A1:A4", "type": "list", "formula1": "Red,Green,Blue",
            "ignoreBlank": true, "dropdown": true,
            "inputTitle": "Pick a colour", "inputMessage": "Red, Green or Blue",
            "errorTitle": "Bad colour", "errorMessage": "Choose Red, Green or Blue",
            "errorStyle": "stop"
        }),
    )
    .unwrap();
    assert!(validate(&mut s, "A1", "Green"));
    assert!(!validate(&mut s, "A1", "Purple"));
    let wb = s.doc().unwrap().wb.clone();
    let sh = wb.sheet(0).unwrap();
    assert_eq!(sh.validations.len(), 1);
    let dv = &sh.validations[0];
    assert_eq!(dv.kind, ValidationKind::List);
    assert_eq!(dv.f1, "\"Red,Green,Blue\"", "quoted literals are stored as an inline list");
    assert_eq!(list_items(&wb, 0, dv), vec!["Red", "Green", "Blue"]);
    assert!(dv.allow_blank && dv.in_cell_dropdown && dv.show_input && dv.show_error);
    assert_eq!((dv.input_title.as_str(), dv.input_message.as_str()), ("Pick a colour", "Red, Green or Blue"));
    assert_eq!((dv.error_title.as_str(), dv.error_message.as_str()), ("Bad colour", "Choose Red, Green or Blue"));
    assert_eq!(dv.error_style, ErrorStyle::Stop);

    let wb2 = roundtrip(&wb);
    let sh2 = wb2.sheet(0).unwrap();
    assert_eq!(sh2.validations.len(), 1);
    let dv2 = &sh2.validations[0];
    assert_eq!(dv2.kind, ValidationKind::List);
    assert_eq!(dv2.f1, "\"Red,Green,Blue\"");
    assert_eq!(list_items(&wb2, 0, dv2), vec!["Red", "Green", "Blue"]);
    assert!(dv2.allow_blank && dv2.in_cell_dropdown && dv2.show_input && dv2.show_error);
    assert_eq!((dv2.input_title.as_str(), dv2.input_message.as_str()), ("Pick a colour", "Red, Green or Blue"));
    assert_eq!((dv2.error_title.as_str(), dv2.error_message.as_str()), ("Bad colour", "Choose Red, Green or Blue"));
    assert!(check_validation(&wb2, 0, CellRef::parse("A2").unwrap(), "Blue").is_none());
    let bad = check_validation(&wb2, 0, CellRef::parse("A2").unwrap(), "Purple").expect("rejected");
    assert_eq!(bad.1, "Choose Red, Green or Blue");
}

#[test]
fn same_sheet_absolute_range_reference_survives_xlsx_roundtrip() {
    let mut s = session();
    s.execute("range.setValues", json!({"range": "D1", "values": [["Red"], ["Green"], ["Blue"]]})).unwrap();
    s.execute("data.dropdownList", json!({"range": "A1:A3", "source": "$D$1:$D$3"})).unwrap();
    assert!(validate(&mut s, "A2", "Green"));
    assert!(!validate(&mut s, "A2", "Purple"));
    let wb = s.doc().unwrap().wb.clone();
    let sh = wb.sheet(0).unwrap();
    let dv = &sh.validations[0];
    assert_eq!(dv.f1, "$D$1:$D$3", "the reference is kept as a reference, not a literal list");
    assert_eq!(list_items(&wb, 0, dv), vec!["Red", "Green", "Blue"]);

    let wb2 = roundtrip(&wb);
    let sh2 = wb2.sheet(0).unwrap();
    assert_eq!(sh2.validations.len(), 1);
    assert_eq!(sh2.validations[0].kind, ValidationKind::List);
    assert_eq!(sh2.validations[0].f1, "=$D$1:$D$3", "file-read list references carry the leading = the reader adds");
    assert_eq!(list_items(&wb2, 0, &sh2.validations[0]), vec!["Red", "Green", "Blue"]);
    assert!(check_validation(&wb2, 0, CellRef::parse("A1").unwrap(), "Red").is_none());
    assert!(check_validation(&wb2, 0, CellRef::parse("A1").unwrap(), "zzz").is_some());
}

#[test]
fn relative_source_and_sheet_qualified_source_are_kept_and_evaluate() {
    let mut s = session();
    s.execute("range.setValues", json!({"range": "D1", "values": [["Red"], ["Green"], ["Blue"]]})).unwrap();
    // Relative source (no $) written for the first cell of the range: stored as typed.
    s.execute("data.validation", json!({"range": "A1:A3", "type": "list", "formula1": "D1:D3"})).unwrap();
    // Sheet-qualified source naming this same sheet (Sheet1!$D$1:$D$3); a reference to a real
    // second worksheet is covered by second_sheet_list_reference_survives_xlsx_roundtrip below.
    s.execute("data.validation", json!({"range": "B1", "type": "list", "formula1": "Sheet1!$D$1:$D$3"})).unwrap();
    let wb = s.doc().unwrap().wb.clone();
    let sh = wb.sheet(0).unwrap();
    let rel = sh.validations.iter().find(|d| d.ranges[0].a1() == "A1:A3").unwrap();
    let cross = sh.validations.iter().find(|d| d.ranges[0].a1() == "B1").unwrap();
    assert_eq!(rel.f1, "D1:D3");
    assert_eq!(cross.f1, "Sheet1!$D$1:$D$3");
    assert_eq!(list_items(&wb, 0, rel), vec!["Red", "Green", "Blue"]);
    assert_eq!(list_items(&wb, 0, cross), vec!["Red", "Green", "Blue"]);
    assert!(validate(&mut s, "A1", "Green"));
    assert!(validate(&mut s, "B1", "Blue"));

    let wb2 = roundtrip(&wb);
    let sh2 = wb2.sheet(0).unwrap();
    let rel2 = sh2.validations.iter().find(|d| d.ranges[0].a1() == "A1:A3").unwrap();
    let cross2 = sh2.validations.iter().find(|d| d.ranges[0].a1() == "B1").unwrap();
    assert_eq!(rel2.f1, "=D1:D3", "file-read list references carry the leading = the reader adds");
    assert_eq!(cross2.f1, "=Sheet1!$D$1:$D$3", "file-read list references carry the leading = the reader adds");
    assert_eq!(list_items(&wb2, 0, rel2), vec!["Red", "Green", "Blue"]);
    assert_eq!(list_items(&wb2, 0, cross2), vec!["Red", "Green", "Blue"]);
    assert!(check_validation(&wb2, 0, CellRef::parse("A1").unwrap(), "Red").is_none());
    assert!(check_validation(&wb2, 0, CellRef::parse("B1").unwrap(), "Purple").is_some());
}

#[test]
fn second_sheet_list_reference_survives_xlsx_roundtrip() {
    let mut s = session();
    // Sheet1 holds different values at the same cells: a list that read Sheet1 instead of
    // Sheet2 would pass Red/Green/Blue, which this test deliberately rejects.
    s.execute("range.setValues", json!({"range": "D1", "values": [["Red"], ["Green"], ["Blue"]]})).unwrap();
    s.execute("home.insertSheet", json!({"name": "Sheet2"})).unwrap();
    s.execute("sheet.activate", json!({"sheet": "Sheet2"})).unwrap();
    s.execute("range.setValues", json!({"range": "D1", "values": [["North"], ["South"], ["East"]]})).unwrap();
    s.execute("sheet.activate", json!({"sheet": "Sheet1"})).unwrap();
    s.execute("data.validation", json!({"range": "A1:A3", "type": "list", "formula1": "Sheet2!$D$1:$D$3"})).unwrap();
    assert!(validate(&mut s, "A1", "South"));
    assert!(!validate(&mut s, "A1", "Green"), "Sheet1's own D column is not the source");
    let wb = s.doc().unwrap().wb.clone();
    assert_eq!(wb.sheet_index("Sheet2"), Some(1));
    assert_eq!(wb.sheet(0).unwrap().validations.len(), 1);
    let dv = &wb.sheet(0).unwrap().validations[0];
    assert_eq!(dv.kind, ValidationKind::List);
    assert_eq!(dv.f1, "Sheet2!$D$1:$D$3", "the reference names the second worksheet");
    assert_eq!(list_items(&wb, 0, dv), vec!["North", "South", "East"]);

    let wb2 = roundtrip(&wb);
    assert_eq!(wb2.sheet_index("Sheet2"), Some(1), "the second worksheet itself survives the round trip");
    assert_eq!(wb2.sheet(0).unwrap().validations.len(), 1);
    let dv2 = &wb2.sheet(0).unwrap().validations[0];
    assert_eq!(dv2.kind, ValidationKind::List);
    assert_eq!(dv2.f1, "=Sheet2!$D$1:$D$3", "file-read list references carry the leading = the reader adds");
    assert_eq!(list_items(&wb2, 0, dv2), vec!["North", "South", "East"]);
    assert!(check_validation(&wb2, 0, CellRef::parse("A1").unwrap(), "East").is_none());
    assert!(check_validation(&wb2, 0, CellRef::parse("A1").unwrap(), "Green").is_some(), "Sheet1's decoy values stay rejected after the round trip");
    assert!(check_validation(&wb2, 0, CellRef::parse("A1").unwrap(), "Purple").is_some());
}

#[test]
fn dropdown_metadata_and_in_cell_dropdown_flag_roundtrip() {
    let mut s = session();
    s.execute("data.dropdownList", json!({"range": "A1", "source": "Red,Green"})).unwrap();
    // A second rule with the in-cell dropdown turned off and warning style.
    s.execute(
        "data.validation",
        json!({
            "range": "B1", "type": "list", "formula1": "\"x,y\"",
            "dropdown": false, "errorStyle": "warning", "ignoreBlank": false
        }),
    )
    .unwrap();
    let wb = s.doc().unwrap().wb.clone();
    let wb2 = roundtrip(&wb);
    let v = &wb2.sheet(0).unwrap().validations;
    assert_eq!(v.len(), 2);
    let a = v.iter().find(|d| d.ranges[0].a1() == "A1").unwrap();
    let b = v.iter().find(|d| d.ranges[0].a1() == "B1").unwrap();
    assert!(a.in_cell_dropdown, "dropdownList makes an in-cell dropdown");
    assert!(a.allow_blank);
    assert!(!b.in_cell_dropdown, "showDropDown=1 round-trips as no in-cell dropdown");
    assert!(!b.allow_blank);
    assert_eq!(b.error_style, ErrorStyle::Warning);
    assert_eq!(a.error_style, ErrorStyle::Stop);

    // Manual empty params on dropdownList asks the Data Validation dialog for the list type.
    let mut s2 = session();
    s2.execute("data.dropdownList", json!({})).unwrap();
    assert!(s2.ui_requests.iter().any(|r| matches!(r, cella_engine::UiRequest::Dialog(n, p) if n == "dataValidation" && p["type"] == "list")));
}

#[test]
fn partial_update_removes_only_the_covered_cells_and_undo_restores_once() {
    let mut s = session();
    let rule = |range: &str, lo: &str, hi: &str| json!({"range": range, "type": "whole", "operator": "between", "formula1": lo, "formula2": hi});
    s.execute("data.validation", rule("B1:B5", "1", "10")).unwrap();
    let wb0 = s.doc().unwrap().wb.clone();
    let sh0 = wb0.sheet(0).unwrap();
    assert_eq!(sh0.validations.len(), 1);
    assert_eq!(sh0.validations[0].ranges.iter().map(|r| r.a1()).collect::<Vec<_>>(), vec!["B1:B5"]);

    // Update B2:B3 only: cells B1, B4, B5 keep the old rule; B2:B3 take the new one.
    s.execute("data.validation", rule("B2:B3", "100", "200")).unwrap();
    let sh = s.doc().unwrap().wb.clone();
    let sh = sh.sheet(0).unwrap();
    assert_eq!(sh.validations.len(), 2, "the old pieces B1 and B4:B5 plus the new B2:B3");
    let mut ranges: Vec<String> = sh.validations.iter().flat_map(|d| d.ranges.iter().map(|r| r.a1())).collect();
    ranges.sort();
    assert_eq!(ranges, vec!["B1", "B2:B3", "B4:B5"]);
    assert!(validate(&mut s, "B1", "5"));
    assert!(!validate(&mut s, "B1", "150"));
    assert!(validate(&mut s, "B2", "150"));
    assert!(!validate(&mut s, "B2", "5"));
    assert!(validate(&mut s, "B4", "5"));
    assert!(!validate(&mut s, "B4", "150"));
    assert!(validate(&mut s, "B5", "5"));

    // One undo restores the original single rule on B1:B5.
    s.execute("edit.undo", json!({})).unwrap();
    let sh = s.doc().unwrap().wb.clone();
    let sh = sh.sheet(0).unwrap();
    assert_eq!(sh.validations.len(), 1);
    assert_eq!(sh.validations[0].ranges.iter().map(|r| r.a1()).collect::<Vec<_>>(), vec!["B1:B5"]);
    assert!(validate(&mut s, "B1", "5"));
    assert!(validate(&mut s, "B2", "5"));
    assert!(!validate(&mut s, "B1", "150"));
    assert!(!validate(&mut s, "B2", "150"));
}

#[test]
fn list_validation_without_formula1_is_refused() {
    let mut s = session();
    assert!(s.execute("data.validation", json!({"range": "A1:A3", "type": "list"})).is_err());
    assert!(s.execute("data.validation", json!({"range": "A1:A3", "type": "list", "formula1": "   "})).is_err());
    assert!(s.execute("data.validation", json!({"range": "A1:A3", "type": "list", "formula1": "="})).is_err());
    assert!(s.doc().unwrap().wb.sheet(0).unwrap().validations.is_empty());
    // dropdownList with no source routes to the dialog (no rule yet); with an empty source the
    // dialog is also requested and no rule is written.
    let mut s2 = session();
    s2.execute("data.dropdownList", json!({"range": "A1", "source": "  "})).unwrap();
    assert!(s2.doc().unwrap().wb.sheet(0).unwrap().validations.is_empty());
    assert!(s2.ui_requests.iter().any(|r| matches!(r, cella_engine::UiRequest::Dialog(n, p) if n == "dataValidation" && p["type"] == "list")));
}

#[test]
fn closed_list_flags_survive_roundtrip_source_edit_and_undo() {
    let mut s = session();
    // A list with the input prompt and the error alert both turned off.
    s.execute(
        "data.validation",
        json!({
            "range": "A1:A4", "type": "list", "formula1": "\"Red,Green,Blue\"",
            "showInput": false, "showError": false
        }),
    )
    .unwrap();
    // A second list that leaves them unset: new rules keep the defaults (both shown).
    s.execute("data.validation", json!({"range": "B1", "type": "list", "formula1": "\"x,y\""})).unwrap();
    // A non-list rule asking for them off: off-list behaviour is unchanged (still shown).
    s.execute(
        "data.validation",
        json!({
            "range": "C1", "type": "whole", "operator": "between",
            "formula1": "1", "formula2": "10", "showInput": false, "showError": false
        }),
    )
    .unwrap();

    let flag = |wb: &Workbook, cell: &str| {
        let dv = wb.sheet(0).unwrap().validations.iter().find(|d| d.ranges[0].a1() == cell).unwrap();
        (dv.show_input, dv.show_error)
    };
    let wb = s.doc().unwrap().wb.clone();
    assert_eq!(flag(&wb, "A1:A4"), (false, false));
    assert_eq!(flag(&wb, "B1"), (true, true), "unset flags default to shown on a new list");
    assert_eq!(flag(&wb, "C1"), (true, true), "show flags are list-only; other types keep the defaults");

    // Input behaviour: with the error alert off, an off-list value is not rejected.
    assert!(validate(&mut s, "A1", "Purple"), "showError off lets any value in");
    assert!(!validate(&mut s, "B1", "Purple"), "the default list still rejects off-list values");

    // XLSX read-back keeps both flags off (and the defaults on).
    let wb2 = roundtrip(&wb);
    assert_eq!(flag(&wb2, "A1:A4"), (false, false));
    assert_eq!(flag(&wb2, "B1"), (true, true));
    assert!(check_validation(&wb2, 0, CellRef::parse("A1").unwrap(), "Purple").is_none());

    // Reopen the read-back workbook in a fresh session and edit it there: the flags sent with
    // the source change are read from the loaded rule itself, not re-asserted by this test.
    let mut s2 = Session::new();
    s2.add_document(cella_engine::DocState::new(wb2, None, "closed.xlsx".into()));
    let (show_input, show_error) = {
        let doc = s2.doc().unwrap();
        let dv = doc.wb.sheet(0).unwrap().validations.iter().find(|d| d.ranges[0].a1() == "A1:A4").unwrap();
        (dv.show_input, dv.show_error)
    };
    assert_eq!((show_input, show_error), (false, false), "the loaded rule itself is closed");
    s2.execute(
        "data.validation",
        json!({
            "range": "A1:A4", "type": "list", "formula1": "\"Red,Green,Cyan\"",
            "showInput": show_input, "showError": show_error
        }),
    )
    .unwrap();
    let wb3 = roundtrip(&s2.doc().unwrap().wb.clone());
    assert_eq!(flag(&wb3, "A1:A4"), (false, false), "source edit + write-back + read stays closed");
    let dv3 = wb3.sheet(0).unwrap().validations.iter().find(|d| d.ranges[0].a1() == "A1:A4").unwrap();
    assert_eq!(list_items(&wb3, 0, dv3), vec!["Red", "Green", "Cyan"]);

    // One undo on the reopened session restores the loaded source, still with both alerts off.
    s2.execute("edit.undo", json!({})).unwrap();
    let wb4 = s2.doc().unwrap().wb.clone();
    assert_eq!(flag(&wb4, "A1:A4"), (false, false));
    let dv4 = wb4.sheet(0).unwrap().validations.iter().find(|d| d.ranges[0].a1() == "A1:A4").unwrap();
    assert_eq!(list_items(&wb4, 0, dv4), vec!["Red", "Green", "Blue"]);
}
