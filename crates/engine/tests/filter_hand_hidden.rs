//! A visible row hidden by hand inside an applied filter's range stays hidden when this column's
//! condition is cleared.
//!
//! The UI path: filter A over a header and three values, choose Ana and Cid (Bob disappears), hide
//! the still-visible Ana row with `home.hideRows`, then Clear Column (`data.filterBy` clear).
//! Bob must come back, Ana must stay hidden. Before the fix `home.hideRows` parked Ana's LineInfo
//! with `hidden=false`, so applying the cleared filter restored her as visible.

use cella_engine::Session;
use serde_json::json;

fn session() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Name"], ["Ana"], ["Bob"], ["Cid"]]})).expect("values");
    s.execute("data.filter", json!({"range": "A1:A4"})).expect("filter buttons");
    // 0-based rows: 0 header, 1 Ana, 2 Bob, 3 Cid.
    s.execute("data.filterBy", json!({"column": "A", "values": ["Ana", "Cid"]})).expect("filter values");
    s
}

fn hidden_rows(s: &Session) -> Vec<u32> {
    let d = s.doc().expect("document");
    let sh = d.wb.sheet(0).expect("sheet");
    (0..=3).filter(|r| sh.is_row_hidden(*r)).collect()
}

fn saved(s: &Session) -> Vec<u8> {
    cella_engine::io::save_bytes(&s.doc().expect("document").wb, "filter-hand-hidden.xlsx").expect("it saves")
}

fn reopened(bytes: &[u8]) -> Session {
    let mut s = Session::new();
    s.execute("file.open", json!({"name": "filter-hand-hidden.xlsx", "base64": cella_engine::io::base64_encode(bytes)})).expect("it opens");
    s
}

#[test]
fn clearing_a_column_keeps_a_visible_row_hidden_by_hand() {
    let mut s = session();
    assert_eq!(hidden_rows(&s), vec![2], "the filter itself hides Bob");

    // Row 2 on screen is Ana (0-based row 1): visible under the filter, so the command hides her
    // by hand inside the filter's range.
    s.execute("home.hideRows", json!({"rows": "2"})).expect("hide Ana");
    assert_eq!(hidden_rows(&s), vec![1, 2], "Ana by hand, Bob by the filter");
    {
        let d = s.doc().expect("document");
        let sh = d.wb.sheet(0).expect("sheet");
        assert!(sh.rows.get(&1).is_some_and(|i| i.hidden), "Ana stays in the ordinary hand-hidden line map");
        assert!(!sh.filter_hidden.contains(1), "the filter does not own the row it was still showing");
    }

    // The command stays one undo step, and redo puts the hand-hidden row back inside the filter.
    s.execute("edit.undo", json!({})).expect("undo the hide");
    assert_eq!(hidden_rows(&s), vec![2], "undo leaves only the filter's row hidden");
    s.execute("edit.redo", json!({})).expect("redo the hide");
    assert_eq!(hidden_rows(&s), vec![1, 2], "redo hides Ana again");

    // Clear Column, as the filter dropdown does.
    s.execute("data.filterBy", json!({"column": "A", "clear": true})).expect("clear column A");
    assert_eq!(hidden_rows(&s), vec![1], "Bob comes back; Ana stays hidden by hand");
    {
        let d = s.doc().expect("document");
        let sh = d.wb.sheet(0).expect("sheet");
        assert!(sh.rows.get(&1).is_some_and(|i| i.hidden), "Ana is parked in the line map as hand-hidden");
        assert!(!sh.filter_hidden.contains(1), "she is not left in the filter's bitmap after its condition is cleared");
        assert!(!sh.is_row_hidden(2), "Bob is visible again");
    }

    // A save/reload keeps the hand-hidden row hidden with the filter criteria now empty.
    let r = reopened(&saved(&s));
    assert_eq!(hidden_rows(&r), vec![1], "Ana stays hand-hidden after a reload");

    // Unhide Rows gives her back.
    s.execute("home.unhideRows", json!({"rows": "2"})).expect("unhide Ana");
    assert!(hidden_rows(&s).is_empty(), "unhide shows every row");
}

#[test]
fn unhiding_a_hand_hidden_row_while_the_filter_still_runs_shows_it() {
    let mut s = session();
    s.execute("home.hideRows", json!({"rows": "2"})).expect("hide Ana by hand");
    assert_eq!(hidden_rows(&s), vec![1, 2], "Ana by hand, Bob by the filter");
    s.execute("home.unhideRows", json!({"rows": "2"})).expect("unhide Ana");
    let d = s.doc().expect("document");
    let sh = d.wb.sheet(0).expect("sheet");
    assert!(!sh.is_row_hidden(1), "Ana shows again although the filter's condition still runs");
}

#[test]
fn unhiding_releases_a_manual_hide_the_filter_later_covered() {
    let mut s = session();
    s.execute("home.hideRows", json!({"rows": "2"})).expect("hide Ana by hand");
    s.execute("data.filterBy", json!({"column": "A", "values": ["Cid"]})).expect("the filter now hides Ana and Bob");
    assert_eq!(hidden_rows(&s), vec![1, 2], "the filter covers Ana's manual hide too");
    {
        let d = s.doc().expect("document");
        let sh = d.wb.sheet(0).expect("sheet");
        assert!(sh.filter_hidden.contains(1), "the filter now owns Ana's hidden row");
        assert_eq!(sh.filter_hidden.saved().get(&1).map(|i| i.hidden), Some(true), "her manual hide intent is parked with it");
    }
    s.execute("home.unhideRows", json!({"rows": "2"})).expect("unhide Ana");
    let d = s.doc().expect("document");
    let sh = d.wb.sheet(0).expect("sheet");
    assert!(!sh.is_row_hidden(1), "Unhide Rows clears the parked manual hide too");
}
