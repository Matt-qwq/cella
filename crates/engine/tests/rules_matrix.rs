//! Rules x structural-edit matrix: data validations, conditional formats, comments and
//! hyperlinks under insert/delete rows and columns, a sort, a filter, and XLSX round trips.
//!
//! One fixture, one structural operation per test, and every expectation below is
//! hand-computed from Excel's reference-adjustment rules before the run:
//! - Insert at or above a rule's first row/column shifts the whole sqref; an insert
//!   strictly inside (or at its last row/column) expands it; an insert below/right of
//!   it leaves it alone. (Inserting at the first row shifts, it does not expand.)
//! - Delete above a rule shifts it up/left; a delete overlapping an edge or the middle
//!   shrinks it; a delete covering the whole sqref drops the rule outright (asserted
//!   gone below, never left hanging over deleted lines).
//! - A conditional-format formula keeps pointing at the same cells: when its sqref's
//!   top-left moves, the relative reference moves with it ($A2 becomes $A3 after an
//!   insert above, $B2 after an insert at column A).
//! - A comment or hyperlink follows its cell through every move, and through a sort it
//!   follows its data row to the row that row lands on. Rule sqrefs do not move on a
//!   sort: sorting reorders the data inside the range, not the range.
//!
//! Fixture (Excel rows 1..7, columns A..C): header name/category/score, then rows in
//! non-sorted name order delta, alpha, foxtrot, bravo, echo, charlie. A list validation
//! covers B2:B7, a whole-number 0..100 validation covers C2:C7, a CellIs greaterThan 45
//! rule covers C2:C7, and an expression rule covering A2:A7 tests $A2="alpha". The
//! comment "alpha note" hangs on B3 (the alpha row) and the bravo hyperlink on C5
//! (the bravo row), so following either one also proves it stayed on its data row.

use std::collections::BTreeMap;

use cella_engine::Session;
use cella_engine::core::CellRef;
use cella_engine::model::{CfRule, Comment, CondFormat, Hyperlink, Validation, ValidationKind, Workbook};
use serde_json::json;

const LINK: &str = "https://example.com/bravo";
const NOTE: &str = "alpha note";

fn board() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    let rows = vec![
        json!(["name", "category", "score"]),
        json!(["delta", "Red", 20]),
        json!(["alpha", "Green", 30]),
        json!(["foxtrot", "Blue", 60]),
        json!(["bravo", "Red", 10]),
        json!(["echo", "Green", 40]),
        json!(["charlie", "Blue", 50]),
    ];
    s.execute("range.setValues", json!({"range": "A1", "values": rows})).expect("board values");
    s.execute("data.validation", json!({"range": "B2:B7", "type": "list", "formula1": "Red,Green,Blue"})).expect("list validation");
    s.execute("data.validation", json!({"range": "C2:C7", "type": "whole", "operator": "between", "formula1": "0", "formula2": "100"}))
        .expect("whole validation");
    s.execute(
        "home.conditionalFormat",
        json!({"range": "C2:C7", "rule": {"type": "cellIs", "operator": "greaterThan", "value": "45", "preset": "lightRedFill"}}),
    )
    .expect("cellIs rule");
    s.execute(
        "home.conditionalFormat",
        json!({"range": "A2:A7", "rule": {"type": "expression", "formula": "=$A2=\"alpha\"", "preset": "lightRedFill"}}),
    )
    .expect("expression rule");
    s.execute("review.newComment", json!({"cell": "B3", "text": NOTE})).expect("comment");
    s.execute("insert.link", json!({"cell": "C5", "target": LINK})).expect("hyperlink");
    s
}

// ------------------------------------------------------------------ expectations

/// Expected state, spelled out per test: each rule's sqref (None = the rule is gone),
/// the expression rule's formula text, and the single comment/link as (cell, text/target).
#[derive(Clone)]
struct Expect {
    list: Option<&'static str>,
    whole: Option<&'static str>,
    cellis: Option<&'static str>,
    expr_range: Option<&'static str>,
    expr_formula: Option<&'static str>,
    comment: Option<(&'static str, &'static str)>,
    link: Option<(&'static str, &'static str)>,
}

/// The fixture as built: every expectation before any structural operation.
fn fixture_expect() -> Expect {
    Expect {
        list: Some("B2:B7"),
        whole: Some("C2:C7"),
        cellis: Some("C2:C7"),
        expr_range: Some("A2:A7"),
        expr_formula: Some("$A2=\"alpha\""),
        comment: Some(("B3", NOTE)),
        link: Some(("C5", LINK)),
    }
}

fn dv_sqref(dvs: &[Validation], kind: ValidationKind) -> Option<String> {
    dvs.iter().find(|d| d.kind == kind).map(|d| d.ranges.iter().map(|r| r.a1()).collect::<Vec<_>>().join(","))
}

fn cellis_sqref(cfs: &[CondFormat]) -> Option<String> {
    cfs.iter().find_map(|c| match &c.rule {
        CfRule::CellIs { .. } => Some(c.ranges.iter().map(|r| r.a1()).collect::<Vec<_>>().join(",")),
        _ => None,
    })
}

/// (sqref, formula) of the expression rule, if it is still there.
fn expr_parts(cfs: &[CondFormat]) -> Option<(String, String)> {
    cfs.iter().find_map(|c| match &c.rule {
        CfRule::Expression { formula, .. } => Some((c.ranges.iter().map(|r| r.a1()).collect::<Vec<_>>().join(","), formula.clone())),
        _ => None,
    })
}

fn check_sqref(label: &str, what: &str, actual: Option<String>, expected: Option<&str>) {
    assert!(actual.as_deref() == expected, "{label}: {what} sqref expected {expected:?} actual {actual:?}");
}

/// Assert every expected field. The expression formula is checked last so a formula
/// mismatch never masks the sqref/comment/link verdicts of the same case.
fn assert_on_slice(
    label: &str,
    dvs: &[Validation],
    cfs: &[CondFormat],
    comments: &BTreeMap<CellRef, Comment>,
    links: &BTreeMap<CellRef, Hyperlink>,
    e: &Expect,
) {
    check_sqref(label, "list validation", dv_sqref(dvs, ValidationKind::List), e.list);
    check_sqref(label, "whole validation", dv_sqref(dvs, ValidationKind::Whole), e.whole);
    check_sqref(label, "cellIs rule", cellis_sqref(cfs), e.cellis);
    check_sqref(label, "expression rule", expr_parts(cfs).map(|p| p.0), e.expr_range);

    let actual_comments: Vec<(String, String)> = comments.iter().map(|(c, v)| (c.a1(), v.text.clone())).collect();
    let expected_comments: Vec<(String, String)> = match e.comment {
        Some((cell, text)) => vec![(cell.to_string(), text.to_string())],
        None => vec![],
    };
    assert_eq!(actual_comments, expected_comments, "{label}: comments (cell, text)");

    let actual_links: Vec<(String, String)> = links.iter().map(|(c, v)| (c.a1(), v.target.clone())).collect();
    let expected_links: Vec<(String, String)> = match e.link {
        Some((cell, target)) => vec![(cell.to_string(), target.to_string())],
        None => vec![],
    };
    assert_eq!(actual_links, expected_links, "{label}: hyperlinks (cell, target)");

    let actual_formula = expr_parts(cfs).map(|p| p.1);
    assert!(
        actual_formula.as_deref() == e.expr_formula,
        "{label}: expression formula expected {:?} actual {:?} (sqref {:?})",
        e.expr_formula,
        actual_formula,
        expr_parts(cfs).map(|p| p.0),
    );
}

fn assert_state(label: &str, s: &Session, e: &Expect) {
    let sh = s.doc().expect("document").wb.active().expect("sheet");
    assert_on_slice(label, &sh.validations, &sh.cond_formats, &sh.comments, &sh.hyperlinks, e);
}

fn run(label: &str, cmd: &str, params: serde_json::Value, e: &Expect) {
    let mut s = board();
    s.execute(cmd, params).unwrap_or_else(|err| panic!("{label}: {cmd} refused: {err}"));
    assert_state(label, &s, e);
}

fn roundtripped(s: &Session) -> Workbook {
    let wb = s.doc().expect("document").wb.clone();
    let bytes = cella_xlsx::write_xlsx(&wb).expect("write xlsx");
    let (wb2, _) = cella_xlsx::read_xlsx(&bytes).expect("read xlsx");
    wb2
}

// ------------------------------------------------------------------ fixture

#[test]
fn fixture_rules_and_attachments_are_as_expected() {
    let s = board();
    assert_state("fixture", &s, &fixture_expect());
    let sh = s.doc().expect("document").wb.active().expect("sheet");
    let list = sh.validations.iter().find(|d| d.kind == ValidationKind::List).expect("list rule");
    assert_eq!(list.f1, "\"Red,Green,Blue\"", "fixture: list source stored as quoted literal");
    let whole = sh.validations.iter().find(|d| d.kind == ValidationKind::Whole).expect("whole rule");
    assert_eq!((whole.f1.as_str(), whole.f2.as_deref()), ("0", Some("100")), "fixture: whole bounds");
    let cellis = sh.cond_formats.iter().find(|c| matches!(c.rule, CfRule::CellIs { .. })).expect("cellIs rule");
    match &cellis.rule {
        CfRule::CellIs { op, a, .. } => {
            assert_eq!(format!("{op:?}"), "Greater", "fixture: cellIs operator");
            assert_eq!(a, "45", "fixture: cellIs threshold");
        }
        other => panic!("fixture: expected CellIs, got {other:?}"),
    }
}

// ------------------------------------------------------------------ insert rows

#[test]
fn insert_row_above_all_rules_at_row1_shifts_sqrefs_down() {
    // Hand calc: insert at row 1 is above every sqref top (row 2), so each shifts down
    // one row, size unchanged: B3:B8 / C3:C8 / A3:A8. The expression reference follows
    // its cell: $A2 -> $A3. Comment B3->B4, link C5->C6.
    let mut e = fixture_expect();
    e.list = Some("B3:B8");
    e.whole = Some("C3:C8");
    e.cellis = Some("C3:C8");
    e.expr_range = Some("A3:A8");
    e.expr_formula = Some("$A3=\"alpha\"");
    e.comment = Some(("B4", NOTE));
    e.link = Some(("C6", LINK));
    run("insert row 1", "home.insertRows", json!({"rows": "1:1"}), &e);
}

#[test]
fn insert_row_at_top_edge_row2_shifts_sqrefs_not_expands() {
    // Hand calc: inserting at a sqref's first row pushes the range down (the new blank
    // row is not part of it): same outcome as inserting above, B3:B8 / A3:A8, $A3.
    let mut e = fixture_expect();
    e.list = Some("B3:B8");
    e.whole = Some("C3:C8");
    e.cellis = Some("C3:C8");
    e.expr_range = Some("A3:A8");
    e.expr_formula = Some("$A3=\"alpha\"");
    e.comment = Some(("B4", NOTE));
    e.link = Some(("C6", LINK));
    run("insert row 2 (top edge)", "home.insertRows", json!({"rows": "2:2"}), &e);
}

#[test]
fn insert_row_inside_at_row4_expands_sqrefs() {
    // Hand calc: row 4 is strictly inside rows 2..7, so tops stay at row 2 and bottoms
    // drop to row 8: B2:B8 / C2:C8 / A2:A8, formula top-left unchanged ($A2). The
    // comment at row 3 stays; the link at row 5 moves to row 6.
    let mut e = fixture_expect();
    e.list = Some("B2:B8");
    e.whole = Some("C2:C8");
    e.cellis = Some("C2:C8");
    e.expr_range = Some("A2:A8");
    e.link = Some(("C6", LINK));
    run("insert row 4 (inside)", "home.insertRows", json!({"rows": "4:4"}), &e);
}

#[test]
fn insert_row_at_bottom_edge_row7_expands_sqrefs() {
    // Hand calc: inserting at the last row of a sqref expands it to include the new row:
    // B2:B8 / C2:C8 / A2:A8, formula unchanged. Both attachments sit above row 7: stay.
    let mut e = fixture_expect();
    e.list = Some("B2:B8");
    e.whole = Some("C2:C8");
    e.cellis = Some("C2:C8");
    e.expr_range = Some("A2:A8");
    run("insert row 7 (bottom edge)", "home.insertRows", json!({"rows": "7:7"}), &e);
}

#[test]
fn insert_row_below_all_rules_at_row8_leaves_sqrefs() {
    // Hand calc: row 8 is below every sqref (they end at row 7): nothing moves.
    run("insert row 8 (below)", "home.insertRows", json!({"rows": "8:8"}), &fixture_expect());
}

// ------------------------------------------------------------------ delete rows

#[test]
fn delete_row_above_all_rules_at_row1_shifts_sqrefs_up() {
    // Hand calc: deleting row 1 (above every top at row 2) shifts each sqref up one:
    // B1:B6 / C1:C6 / A1:A6, and the expression reference follows: $A2 -> $A1.
    // Comment B3->B2, link C5->C4.
    let mut e = fixture_expect();
    e.list = Some("B1:B6");
    e.whole = Some("C1:C6");
    e.cellis = Some("C1:C6");
    e.expr_range = Some("A1:A6");
    e.expr_formula = Some("$A1=\"alpha\"");
    e.comment = Some(("B2", NOTE));
    e.link = Some(("C4", LINK));
    run("delete row 1", "home.deleteRows", json!({"rows": "1:1"}), &e);
}

#[test]
fn delete_row_inside_at_row4_shrinks_sqrefs() {
    // Hand calc: deleting an interior row shrinks each sqref by one from the bottom:
    // B2:B6 / C2:C6 / A2:A6, formula unchanged. Comment at row 3 stays, link C5->C4.
    let mut e = fixture_expect();
    e.list = Some("B2:B6");
    e.whole = Some("C2:C6");
    e.cellis = Some("C2:C6");
    e.expr_range = Some("A2:A6");
    e.link = Some(("C4", LINK));
    run("delete row 4 (inside)", "home.deleteRows", json!({"rows": "4:4"}), &e);
}

#[test]
fn delete_top_row_at_row2_shrinks_sqrefs_from_top() {
    // Hand calc: deleting the top row shrinks from the top: old rows 3..7 become the
    // sqref at rows 2..6: B2:B6 / C2:C6 / A2:A6. The new top-left is still row 2, so
    // the relative formula stays $A2. Comment B3->B2, link C5->C4.
    let mut e = fixture_expect();
    e.list = Some("B2:B6");
    e.whole = Some("C2:C6");
    e.cellis = Some("C2:C6");
    e.expr_range = Some("A2:A6");
    e.comment = Some(("B2", NOTE));
    e.link = Some(("C4", LINK));
    run("delete row 2 (top)", "home.deleteRows", json!({"rows": "2:2"}), &e);
}

#[test]
fn delete_two_top_rows_shrinks_by_two_and_drops_comment_on_deleted_row() {
    // Hand calc: deleting rows 2..3 shrinks each sqref by two from the top: old rows
    // 4..7 land at rows 2..5: B2:B5 / C2:C5 / A2:A5. The comment sat on deleted row 3:
    // gone. The link on row 5 moves to row 3: C3.
    let mut e = fixture_expect();
    e.list = Some("B2:B5");
    e.whole = Some("C2:C5");
    e.cellis = Some("C2:C5");
    e.expr_range = Some("A2:A5");
    e.comment = None;
    e.link = Some(("C3", LINK));
    run("delete rows 2:3 (top overlap)", "home.deleteRows", json!({"rows": "2:3"}), &e);
}

#[test]
fn delete_bottom_row_at_row7_shrinks_sqrefs_from_bottom() {
    // Hand calc: deleting the last row shrinks from the bottom: B2:B6 / C2:C6 / A2:A6.
    // Both attachments sit above row 7: stay.
    let mut e = fixture_expect();
    e.list = Some("B2:B6");
    e.whole = Some("C2:C6");
    e.cellis = Some("C2:C6");
    e.expr_range = Some("A2:A6");
    run("delete row 7 (bottom)", "home.deleteRows", json!({"rows": "7:7"}), &e);
}

#[test]
fn delete_rows_covering_all_rules_drops_them_not_hanging() {
    // Hand calc: deleting rows 2..7 covers every sqref exactly, so every rule is gone
    // (not left pointing at deleted lines), and both attachments on deleted rows go too.
    let mut e = fixture_expect();
    e.list = None;
    e.whole = None;
    e.cellis = None;
    e.expr_range = None;
    e.expr_formula = None;
    e.comment = None;
    e.link = None;
    let mut s = board();
    s.execute("home.deleteRows", json!({"rows": "2:7"})).expect("delete covering rows");
    assert_state("delete rows 2:7 (covers all)", &s, &e);
    let sh = s.doc().expect("document").wb.active().expect("sheet");
    assert!(sh.validations.is_empty(), "delete rows 2:7: no validation may dangle, got {:?}", sh.validations.len());
    assert!(sh.cond_formats.is_empty(), "delete rows 2:7: no conditional format may dangle, got {:?}", sh.cond_formats.len());
}

// ------------------------------------------------------------------ insert columns

#[test]
fn insert_column_at_a_shifts_all_sqrefs_right_and_formula_follows() {
    // Hand calc: inserting at column A is at/above every sqref's first column, so all
    // shift right: list C2:C7, whole/cellIs D2:D7, expression B2:B7 with its absolute
    // column reference following the moved cell: $A2 -> $B2. Comment B3->C3, link C5->D5.
    let mut e = fixture_expect();
    e.list = Some("C2:C7");
    e.whole = Some("D2:D7");
    e.cellis = Some("D2:D7");
    e.expr_range = Some("B2:B7");
    e.expr_formula = Some("$B2=\"alpha\"");
    e.comment = Some(("C3", NOTE));
    e.link = Some(("D5", LINK));
    run("insert column A", "home.insertColumns", json!({"cols": "A:A"}), &e);
}

#[test]
fn insert_column_at_b_shifts_b_and_c_sqrefs_right() {
    // Hand calc: inserting at B shifts the B and C sqrefs right (list C2:C7, whole/
    // cellIs D2:D7) and leaves the A sqref and its $A2 reference alone. Comment
    // B3->C3, link C5->D5.
    let mut e = fixture_expect();
    e.list = Some("C2:C7");
    e.whole = Some("D2:D7");
    e.cellis = Some("D2:D7");
    e.comment = Some(("C3", NOTE));
    e.link = Some(("D5", LINK));
    run("insert column B", "home.insertColumns", json!({"cols": "B:B"}), &e);
}

#[test]
fn insert_column_at_c_shifts_only_c_sqrefs_right() {
    // Hand calc: inserting at C shifts only the C sqrefs right (whole/cellIs D2:D7);
    // the list (B) and expression (A) sqrefs and both attachments in A/B stay, except
    // the link which sits in C: C5->D5.
    let mut e = fixture_expect();
    e.whole = Some("D2:D7");
    e.cellis = Some("D2:D7");
    e.link = Some(("D5", LINK));
    run("insert column C", "home.insertColumns", json!({"cols": "C:C"}), &e);
}

#[test]
fn insert_column_right_of_all_at_d_leaves_everything() {
    // Hand calc: column D is right of every sqref: nothing moves.
    run("insert column D", "home.insertColumns", json!({"cols": "D:D"}), &fixture_expect());
}

// ------------------------------------------------------------------ delete columns

#[test]
fn delete_column_a_drops_expression_rule_and_shifts_rest_left() {
    // Hand calc: deleting column A deletes the expression sqref outright (rule gone),
    // shifts the list to A2:A7 and whole/cellIs to B2:B7. Comment B3->A3, link C5->B5.
    let mut e = fixture_expect();
    e.list = Some("A2:A7");
    e.whole = Some("B2:B7");
    e.cellis = Some("B2:B7");
    e.expr_range = None;
    e.expr_formula = None;
    e.comment = Some(("A3", NOTE));
    e.link = Some(("B5", LINK));
    run("delete column A", "home.deleteColumns", json!({"cols": "A:A"}), &e);
}

#[test]
fn delete_column_b_drops_list_rule_and_comment() {
    // Hand calc: deleting column B deletes the list sqref outright and the comment on
    // B3; whole/cellIs shift to B2:B7; the A expression rule and its $A2 stay; the
    // link in C moves to B5.
    let mut e = fixture_expect();
    e.list = None;
    e.whole = Some("B2:B7");
    e.cellis = Some("B2:B7");
    e.comment = None;
    e.link = Some(("B5", LINK));
    run("delete column B", "home.deleteColumns", json!({"cols": "B:B"}), &e);
}

#[test]
fn delete_column_c_drops_whole_and_cellis_rules_and_link() {
    // Hand calc: deleting column C deletes the whole-number and cellIs sqrefs outright
    // and the link on C5; the list (B2:B7) and expression (A2:A7, $A2) rules and the
    // comment on B3 stay.
    let mut e = fixture_expect();
    e.whole = None;
    e.cellis = None;
    e.link = None;
    run("delete column C", "home.deleteColumns", json!({"cols": "C:C"}), &e);
}

// ------------------------------------------------------------------ sort

#[test]
fn sort_ascending_keeps_sqrefs_and_moves_attachments_with_their_rows() {
    // Hand calc: sorting A1:C7 by column A ascending orders the data as alpha, bravo,
    // charlie, delta, echo, foxtrot. Rule sqrefs cover the same data block, so they do
    // not move. The comment rides the alpha row 3->2 (B3->B2); the link rides the
    // bravo row 5->3 (C5->C3). The expression still tests $A2="alpha", now true on row 2.
    let mut s = board();
    s.execute("data.sortAscending", json!({"range": "A1:C7", "column": "A"})).expect("sort ascending");
    let mut e = fixture_expect();
    e.comment = Some(("B2", NOTE));
    e.link = Some(("C3", LINK));
    assert_state("sort ascending", &s, &e);
    let sh = s.doc().expect("document").wb.active().expect("sheet");
    let names: Vec<String> = (1..7u32).map(|r| sh.value(CellRef::new(r, 0)).as_text().expect("name cell").to_string()).collect();
    assert_eq!(names, ["alpha", "bravo", "charlie", "delta", "echo", "foxtrot"], "sort ascending: row order");
}

// ------------------------------------------------------------------ filtered insert

#[test]
fn insert_row_under_filter_shifts_sqrefs_filter_and_attachments() {
    // Hand calc: filtering column A to alpha/bravo/charlie hides rows 2 (delta),
    // 4 (foxtrot) and 6 (echo). Inserting at row 2 shifts every sqref down one
    // (B3:B8 / C3:C8 / A3:A8, formula $A3), expands the filter A1:C7 -> A1:C8, and the
    // hidden rows land on 3, 5, 7. Comment B3->B4, link C5->C6.
    let mut s = board();
    s.execute("data.filter", json!({"range": "A1:C7"})).expect("filter on");
    s.execute("data.filterBy", json!({"column": "A", "values": ["alpha", "bravo", "charlie"]})).expect("filter values");
    s.execute("home.insertRows", json!({"rows": "2:2"})).expect("insert row 2 under filter");
    let mut e = fixture_expect();
    e.list = Some("B3:B8");
    e.whole = Some("C3:C8");
    e.cellis = Some("C3:C8");
    e.expr_range = Some("A3:A8");
    e.expr_formula = Some("$A3=\"alpha\"");
    e.comment = Some(("B4", NOTE));
    e.link = Some(("C6", LINK));
    assert_state("insert row 2 under filter", &s, &e);
    let sh = s.doc().expect("document").wb.active().expect("sheet");
    let af = sh.autofilter.as_ref().expect("filter range");
    assert_eq!(af.range.a1(), "A1:C8", "insert row 2 under filter: AutoFilter range");
    for r in [2u32, 4, 6] {
        assert!(sh.is_row_filtered(r), "insert row 2 under filter: Excel row {} stays filter-hidden", r + 1);
    }
    assert!(!sh.is_row_filtered(1), "insert row 2 under filter: the inserted row 2 is not filter-hidden");
}

// ------------------------------------------------------------------ XLSX round trips (two cases)

#[test]
fn xlsx_roundtrip_after_insert_inside_row_preserves_rules_and_attachments() {
    // Same hand calc as insert row 4 (inside): B2:B8 / C2:C8 / A2:A8 with $A2, comment
    // stays B3, link C5->C6. Saving to XLSX and reopening must keep all of it.
    let mut s = board();
    s.execute("home.insertRows", json!({"rows": "4:4"})).expect("insert row 4");
    let mut e = fixture_expect();
    e.list = Some("B2:B8");
    e.whole = Some("C2:C8");
    e.cellis = Some("C2:C8");
    e.expr_range = Some("A2:A8");
    e.link = Some(("C6", LINK));
    let wb2 = roundtripped(&s);
    let sh = wb2.sheet(0).expect("reopened sheet");
    assert_on_slice("xlsx round trip after insert row 4", &sh.validations, &sh.cond_formats, &sh.comments, &sh.hyperlinks, &e);
    let note = sh.comments.values().next().expect("comment after round trip");
    assert_eq!(note.author, "Cella User", "xlsx round trip after insert row 4: comment author");
}

#[test]
fn xlsx_roundtrip_after_sort_preserves_rules_and_attachment_rows() {
    // Same hand calc as the sort case: sqrefs unchanged (B2:B7 / C2:C7 / A2:A7, $A2),
    // comment on B2 (alpha row now first), link on C3 (bravo row now second). The XLSX
    // round trip must keep every one of those positions.
    let mut s = board();
    s.execute("data.sortAscending", json!({"range": "A1:C7", "column": "A"})).expect("sort ascending");
    let mut e = fixture_expect();
    e.comment = Some(("B2", NOTE));
    e.link = Some(("C3", LINK));
    let wb2 = roundtripped(&s);
    let sh = wb2.sheet(0).expect("reopened sheet");
    assert_on_slice("xlsx round trip after sort", &sh.validations, &sh.cond_formats, &sh.comments, &sh.hyperlinks, &e);
}

// ------------------------------------------------------------------ validation formulas

#[test]
fn insert_row_above_shifts_custom_and_list_validation_formulas() {
    // Hand calc: a custom validation formula is written for its sqref's first cell, like a
    // conditional-format formula, and a list source range is a plain reference. Inserting
    // row 1 moves both sqrefs down one (B3:B4 / C3:C4) and both formulas with the cells
    // they name: the custom relative reference B2 -> B3 (it follows its anchor), the list
    // source $E$2:$E$3 -> $E$3:$E$4 (absolute parts follow the structural edit).
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [["h"], [1], [2]]})).expect("values");
    s.execute("data.validation", json!({"range": "B2:B3", "type": "custom", "formula1": "B2>0"})).expect("custom validation");
    s.execute("data.validation", json!({"range": "C2:C3", "type": "list", "formula1": "=$E$2:$E$3"})).expect("list validation");
    s.execute("home.insertRows", json!({"rows": "1:1"})).expect("insert row 1");
    let sh = s.doc().expect("document").wb.active().expect("sheet");
    let custom = sh.validations.iter().find(|d| d.kind == ValidationKind::Custom).expect("custom rule");
    assert_eq!(custom.ranges.iter().map(|r| r.a1()).collect::<Vec<_>>(), ["B3:B4"], "custom sqref after insert");
    assert_eq!(custom.f1, "B3>0", "custom formula after insert");
    let list = sh.validations.iter().find(|d| d.kind == ValidationKind::List).expect("list rule");
    assert_eq!(list.ranges.iter().map(|r| r.a1()).collect::<Vec<_>>(), ["C3:C4"], "list sqref after insert");
    assert_eq!(list.f1, "$E$3:$E$4", "list source after insert");
}

// ------------------------------------------------- insert/delete cells (partial shifts)

/// A board for the partial-shift cases: an expression rule on A2:A5 ($A2="x") and a custom
/// validation on B2:B5 (B2>0), both written for their sqref's first cell.
fn cells_board() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    let rows = vec![json!(["h1", "h2", "h3"]), json!([1, 2, 3]), json!([4, 5, 6]), json!([7, 8, 9]), json!([10, 11, 12])];
    s.execute("range.setValues", json!({"range": "A1", "values": rows})).expect("cells board values");
    s.execute("home.conditionalFormat", json!({"range": "A2:A5", "rule": {"type": "expression", "formula": "=$A2=\"x\"", "preset": "lightRedFill"}}))
        .expect("expression rule");
    s.execute("data.validation", json!({"range": "B2:B5", "type": "custom", "formula1": "B2>0"})).expect("custom validation");
    s
}

#[test]
fn insert_cells_shift_down_moves_cf_and_custom_dv_formulas() {
    // Hand calc: inserting the A2:B2 cells shifted down inserts one line at row 2 inside
    // columns A:B. Both sqrefs lie in the band and move down one (A3:A6 / B3:B6), so each
    // anchor moves by one row and the relative references follow: $A2 -> $A3, B2>0 -> B3>0.
    let mut s = cells_board();
    s.execute("home.insertCells", json!({"range": "A2:B2", "shift": "down"})).expect("insert cells down");
    let sh = s.doc().expect("document").wb.active().expect("sheet");
    assert_eq!(expr_parts(&sh.cond_formats), Some(("A3:A6".to_string(), "$A3=\"x\"".to_string())), "insertCells down: expression rule");
    let custom = sh.validations.iter().find(|d| d.kind == ValidationKind::Custom).expect("custom rule");
    assert_eq!(custom.ranges.iter().map(|r| r.a1()).collect::<Vec<_>>(), ["B3:B6"], "insertCells down: custom sqref");
    assert_eq!(custom.f1, "B3>0", "insertCells down: custom formula");
}

#[test]
fn delete_cells_shift_up_moves_cf_and_custom_dv_formulas() {
    // Hand calc: deleting the A1:B1 cells shifted up deletes row 1 inside columns A:B and
    // pulls everything below it up one. Both sqrefs move up one (A1:A4 / B1:B4), each
    // anchor by one row, and the relative references follow: $A2 -> $A1, B2>0 -> B1>0.
    let mut s = cells_board();
    s.execute("home.deleteCells", json!({"range": "A1:B1", "shift": "up"})).expect("delete cells up");
    let sh = s.doc().expect("document").wb.active().expect("sheet");
    assert_eq!(expr_parts(&sh.cond_formats), Some(("A1:A4".to_string(), "$A1=\"x\"".to_string())), "deleteCells up: expression rule");
    let custom = sh.validations.iter().find(|d| d.kind == ValidationKind::Custom).expect("custom rule");
    assert_eq!(custom.ranges.iter().map(|r| r.a1()).collect::<Vec<_>>(), ["B1:B4"], "deleteCells up: custom sqref");
    assert_eq!(custom.f1, "B1>0", "deleteCells up: custom formula");
}
