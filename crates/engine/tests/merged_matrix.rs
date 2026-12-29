//! Operation × merged-cell patrol matrix ("操作×合并区"矩阵巡检台).
//!
//! Every editing command is run once against the same board that carries three merged
//! areas, and after the command three invariants are checked:
//!
//! 1. The merge structure is legal: merges never overlap, no merge is a single cell, and
//!    every non-anchor (non-top-left) cell of a merge holds no value and no formula —
//!    the value lives at the anchor and nowhere else.
//! 2. Ordinary cells outside the merges are not changed behind the command's back:
//!    compared coordinate by coordinate against a snapshot taken just before it (for
//!    structural commands: as a multiset, the Excel whole-move, minus the lines the
//!    command legitimately deleted).
//! 3. The outcome is one of exactly two legal shapes: the command ran and did the whole
//!    thing consistently (merge moved/expanded/shrunk whole, value following its anchor),
//!    or the command refused out loud and the sheet is byte-for-byte the snapshot.
//!    Partial writes — some cells of a merge cleared or written, a merge quietly lost,
//!    grown or split, a value appearing in a non-anchor cell — are the patrol signal.
//!
//! The fixture: a horizontal merge B2:C2 (anchor B2=202), a vertical merge B4:B5
//! (anchor B4=402), a 2x2 merge D7:E8 (anchor D7=704), over a numbered grid
//! (cell = row*100+col in Excel numbering) so any value landing on the wrong coordinate
//! is identifiable from the diff alone. Column A carries shuffled distinct numbers
//! (50,20,80,...) so a sort that wrongly runs is visible in the multiset/order checks.

use cella_engine::Session;
use cella_engine::core::{CellRef, RangeRef, Value};
use serde_json::json;

// ------------------------------------------------------------------ fixture

fn board() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    let mut rows: Vec<serde_json::Value> = Vec::new();
    for r in 1..=10u32 {
        let mut row: Vec<serde_json::Value> = Vec::new();
        for c in 1..=7u32 {
            row.push(json!(r * 100 + c));
        }
        rows.push(json!(row));
    }
    s.execute("range.setValues", json!({"range": "A1", "values": rows})).expect("grid");
    // Column A: shuffled distinct watchers, so a sort has something to reorder.
    s.execute("range.setValues", json!({"range": "A2", "values": [[50], [20], [80], [10], [90], [30], [70], [40], [60]]}))
        .expect("column A watchers");
    s.execute("home.mergeCells", json!({"range": "B2:C2"})).expect("horizontal merge");
    s.execute("home.mergeCells", json!({"range": "B4:B5"})).expect("vertical merge");
    s.execute("home.mergeCells", json!({"range": "D7:E8"})).expect("2x2 merge");
    s
}

// ------------------------------------------------------------------ snapshot & invariants

#[derive(Clone, Debug, PartialEq)]
struct CellSnap {
    a1: String,
    value: Value,
    formula: Option<String>,
    style: String,
}

struct Snapshot {
    coords: Vec<CellRef>,
    cells: Vec<CellSnap>,
}

fn snap_cell(s: &Session, at: CellRef) -> CellSnap {
    let sh = s.doc().expect("document").wb.active().expect("sheet");
    let cell = sh.cell(at);
    CellSnap {
        a1: at.a1(),
        value: sh.value(at),
        formula: cell.as_ref().and_then(|c| c.formula.as_ref()).and_then(|f| f.text_at(at)),
        style: sh.style_id(at).0.to_string(),
    }
}

/// Snapshot over A1:H12 — the fixture plus one scratch row (paste source at row 12)
/// and headroom for the merges a structural op moves by one row.
fn snapshot(s: &Session) -> Snapshot {
    let mut coords = Vec::new();
    for r in 0..12u32 {
        for c in 0..8u32 {
            coords.push(CellRef::new(r, c));
        }
    }
    let cells = coords.iter().map(|&at| snap_cell(s, at)).collect();
    Snapshot { coords, cells }
}

fn merges_of(s: &Session) -> Vec<RangeRef> {
    let mut ms = s.doc().expect("document").wb.active().expect("sheet").merges.clone();
    ms.sort_by_key(|m| (m.start.row, m.start.col, m.end.row, m.end.col));
    ms
}

fn merges_a1(s: &Session) -> Vec<String> {
    merges_of(s).iter().map(|m| m.a1()).collect()
}

fn value(s: &Session, cell: &str) -> Value {
    s.doc().expect("document").wb.active().expect("sheet").value(CellRef::parse(cell).expect("cell ref"))
}

/// Invariant 1: pairwise disjoint, never single, non-anchor cells empty of value/formula.
fn assert_merge_invariants(s: &Session, ctx: &str) {
    let sh = s.doc().expect("document").wb.active().expect("sheet");
    let merges = &sh.merges;
    for (i, a) in merges.iter().enumerate() {
        assert!(!a.is_single(), "{ctx}: merge {} collapsed to a single cell", a.a1());
        for b in merges.iter().skip(i + 1) {
            assert!(!a.intersects(b), "{ctx}: merges {} and {} overlap", a.a1(), b.a1());
        }
        for c in a.iter() {
            if c == a.start {
                continue;
            }
            let v = sh.value(c);
            assert_eq!(v, Value::Empty, "{ctx}: non-anchor {} of merge {} holds {:?}", c.a1(), a.a1(), v);
            let f = sh.cell(c).and_then(|cell| cell.formula.as_ref().and_then(|f| f.text_at(c).map(|_| ())));
            assert!(f.is_none(), "{ctx}: non-anchor {} of merge {} holds a formula", c.a1(), a.a1());
        }
    }
}

/// Invariant 2 (coordinate form): every snapshotted cell outside `allowed` is unchanged.
fn assert_outside_unchanged(s: &Session, before: &Snapshot, allowed: &[&str], ctx: &str) {
    let mut diffs = Vec::new();
    for (at, old) in before.coords.iter().zip(&before.cells) {
        if allowed.contains(&old.a1.as_str()) {
            continue;
        }
        let now = snap_cell(s, *at);
        if now != *old {
            diffs.push(format!("{} {:?} -> {:?}", old.a1, old.value, now.value));
        }
    }
    assert!(diffs.is_empty(), "{ctx}: cells outside the command's reach changed:\n{}", diffs.join("\n"));
}

fn assert_unchanged_all(s: &Session, before: &Snapshot, before_merges: &[String], ctx: &str) {
    assert_eq!(merges_a1(s), before_merges, "{ctx}: refused command changed the merges");
    assert_outside_unchanged(s, before, &[], ctx);
}

/// The non-empty values over the snapshot box as a sorted multiset of debug strings —
/// the structural-op form of invariant 2 (whole moves preserve it).
fn multiset_of(cells: &[CellSnap]) -> Vec<String> {
    let mut out: Vec<String> = cells.iter().filter(|c| c.value != Value::Empty).map(|c| format!("{:?}", c.value)).collect();
    out.sort();
    out
}

fn now_multiset(s: &Session) -> Vec<String> {
    multiset_of(&snapshot(s).cells)
}

fn multiset_excluding(before: &Snapshot, excluded: &[&str]) -> Vec<String> {
    let kept: Vec<CellSnap> = before.cells.iter().filter(|c| !excluded.contains(&c.a1.as_str())).cloned().collect();
    multiset_of(&kept)
}

/// Invariant 3, refusal branch: on `Err` the sheet must be the snapshot, merges included.
fn assert_refused_unchanged(
    res: &Result<serde_json::Value, cella_engine::EngineError>,
    s: &Session,
    before: &Snapshot,
    before_merges: &[String],
    ctx: &str,
) -> bool {
    match res {
        Err(e) => {
            let _ = e;
            assert_unchanged_all(s, before, before_merges, ctx);
            true
        }
        Ok(_) => false,
    }
}

fn run(s: &mut Session, cmd: &str, params: serde_json::Value) -> Result<serde_json::Value, cella_engine::EngineError> {
    s.execute(cmd, params)
}

fn select(s: &mut Session, range: &str) {
    s.execute("selection.set", json!({"range": range})).expect("selection");
}

// ------------------------------------------------------------------ fixture sanity

#[test]
fn fixture_merges_and_anchors_hold() {
    let s = board();
    assert_eq!(merges_a1(&s), vec!["B2:C2", "B4:B5", "D7:E8"]);
    assert_eq!(value(&s, "B2"), Value::Number(202.0));
    assert_eq!(value(&s, "C2"), Value::Empty);
    assert_eq!(value(&s, "B4"), Value::Number(402.0));
    assert_eq!(value(&s, "B5"), Value::Empty);
    assert_eq!(value(&s, "D7"), Value::Number(704.0));
    assert_eq!(value(&s, "E8"), Value::Empty);
    assert_merge_invariants(&s, "fixture");
}

// ------------------------------------------------------------------ clear contents

#[test]
fn clear_contents_on_nonanchor_half_only() {
    let mut s = board();
    let before = snapshot(&s);
    let bm = merges_a1(&s);
    let res = run(&mut s, "edit.clearContents", json!({"range": "C2"}));
    if assert_refused_unchanged(&res, &s, &before, &bm, "clearContents C2") {
        return;
    }
    assert_merge_invariants(&s, "clearContents C2 (ok)");
    assert_eq!(merges_a1(&s), bm, "clearContents must not change merges");
    // Legal ok forms: nothing changes (C2 was already empty), or the whole merge is
    // taken as the target and its anchor clears. Anything else is a partial write.
    let next = snapshot(&s);
    let b2_now = value(&s, "B2");
    let nothing = next.cells == before.cells;
    let anchor_cleared = b2_now == Value::Empty;
    assert!(nothing || anchor_cleared, "clearContents C2: B2={b2_now:?} — neither untouched nor whole-merge cleared");
    assert_outside_unchanged(&s, &before, &["B2"], "clearContents C2 (ok)");
}

#[test]
fn clear_contents_on_anchor_half_only() {
    let mut s = board();
    let before = snapshot(&s);
    let bm = merges_a1(&s);
    let res = run(&mut s, "edit.clearContents", json!({"range": "B2"}));
    if assert_refused_unchanged(&res, &s, &before, &bm, "clearContents B2") {
        return;
    }
    assert_merge_invariants(&s, "clearContents B2 (ok)");
    assert_eq!(merges_a1(&s), bm, "clearContents keeps the merge");
    assert_eq!(value(&s, "B2"), Value::Empty, "the anchor half was the target: its value clears");
    assert_outside_unchanged(&s, &before, &["B2"], "clearContents B2 (ok)");
}

#[test]
fn clear_contents_whole_horizontal_merge() {
    let mut s = board();
    let before = snapshot(&s);
    let bm = merges_a1(&s);
    let res = run(&mut s, "edit.clearContents", json!({"range": "B2:C2"}));
    if assert_refused_unchanged(&res, &s, &before, &bm, "clearContents B2:C2") {
        return;
    }
    assert_merge_invariants(&s, "clearContents B2:C2 (ok)");
    assert_eq!(merges_a1(&s), bm, "clearContents keeps the merge");
    assert_eq!(value(&s, "B2"), Value::Empty);
    assert_eq!(value(&s, "C2"), Value::Empty);
    assert_outside_unchanged(&s, &before, &["B2", "C2"], "clearContents B2:C2 (ok)");
}

#[test]
fn clear_contents_top_half_of_2x2_merge() {
    let mut s = board();
    let before = snapshot(&s);
    let bm = merges_a1(&s);
    let res = run(&mut s, "edit.clearContents", json!({"range": "D7:E7"}));
    if assert_refused_unchanged(&res, &s, &before, &bm, "clearContents D7:E7") {
        return;
    }
    assert_merge_invariants(&s, "clearContents D7:E7 (ok)");
    assert_eq!(merges_a1(&s), bm, "clearContents keeps the merge");
    assert_eq!(value(&s, "D7"), Value::Empty, "the included anchor clears");
    assert_outside_unchanged(&s, &before, &["D7", "E7"], "clearContents D7:E7 (ok)");
}

// ------------------------------------------------------------------ clear all

#[test]
fn clear_all_whole_horizontal_merge() {
    let mut s = board();
    let before = snapshot(&s);
    let bm = merges_a1(&s);
    let res = run(&mut s, "edit.clearAll", json!({"range": "B2:C2"}));
    if assert_refused_unchanged(&res, &s, &before, &bm, "clearAll B2:C2") {
        return;
    }
    assert_merge_invariants(&s, "clearAll B2:C2 (ok)");
    // Both whole-merge outcomes are legal: merge gone with its anchor, or merge kept
    // with its anchor cleared. A merge kept over a stale value, or gone but value left, is not.
    let after = merges_a1(&s);
    let without: Vec<String> = bm.iter().filter(|m| *m != "B2:C2").cloned().collect();
    assert!(after == bm || after == without, "clearAll B2:C2: merges {after:?} — neither kept whole nor removed whole");
    assert_eq!(value(&s, "B2"), Value::Empty);
    assert_eq!(value(&s, "C2"), Value::Empty);
    assert_outside_unchanged(&s, &before, &["B2", "C2"], "clearAll B2:C2 (ok)");
}

#[test]
fn clear_all_anchor_half_of_vertical_merge() {
    let mut s = board();
    let before = snapshot(&s);
    let bm = merges_a1(&s);
    let res = run(&mut s, "edit.clearAll", json!({"range": "B4"}));
    if assert_refused_unchanged(&res, &s, &before, &bm, "clearAll B4") {
        return;
    }
    assert_merge_invariants(&s, "clearAll B4 (ok)");
    let after = merges_a1(&s);
    let without: Vec<String> = bm.iter().filter(|m| *m != "B4:B5").cloned().collect();
    assert!(after == bm || after == without, "clearAll B4: merges {after:?} — merge kept whole or removed whole");
    assert_eq!(value(&s, "B4"), Value::Empty);
    assert_eq!(value(&s, "B5"), Value::Empty);
    assert_outside_unchanged(&s, &before, &["B4", "B5"], "clearAll B4 (ok)");
}

// ------------------------------------------------------------------ cell.set

#[test]
fn cell_set_anchor_updates_value() {
    let mut s = board();
    let before = snapshot(&s);
    let bm = merges_a1(&s);
    run(&mut s, "cell.set", json!({"cell": "B2", "input": "999"})).expect("cell.set on the anchor");
    assert_merge_invariants(&s, "cell.set B2");
    assert_eq!(merges_a1(&s), bm);
    assert_eq!(value(&s, "B2"), Value::Number(999.0));
    assert_outside_unchanged(&s, &before, &["B2"], "cell.set B2");
}

#[test]
fn cell_set_nonanchor_must_not_write_the_slave() {
    let mut s = board();
    let before = snapshot(&s);
    let bm = merges_a1(&s);
    let res = run(&mut s, "cell.set", json!({"cell": "C2", "input": "999"}));
    if assert_refused_unchanged(&res, &s, &before, &bm, "cell.set C2") {
        return;
    }
    // Ok is legal only as a whole-merge write: the value lands at the anchor, the
    // slave stays empty. A value appearing at C2 itself is the silent-corruption shape.
    assert_merge_invariants(&s, "cell.set C2 (ok)");
    assert_eq!(merges_a1(&s), bm, "cell.set must not change merges");
    assert_eq!(value(&s, "B2"), Value::Number(999.0), "redirected write: value at the anchor");
    assert_eq!(value(&s, "C2"), Value::Empty, "non-anchor must stay empty");
    assert_outside_unchanged(&s, &before, &["B2", "C2"], "cell.set C2 (ok)");
}

// ------------------------------------------------------------------ insert/delete cells

#[test]
fn delete_cells_shift_up_above_horizontal_merge() {
    let mut s = board();
    let before = snapshot(&s);
    let bm = merges_a1(&s);
    // B1 sits directly above the B2:C2 merge: shifting B1 up presses the merge's edge.
    let res = run(&mut s, "home.deleteCells", json!({"range": "B1", "shift": "up"}));
    if assert_refused_unchanged(&res, &s, &before, &bm, "deleteCells B1 up") {
        return;
    }
    assert_merge_invariants(&s, "deleteCells B1 up (ok)");
    // Ok is legal only if the merge moved whole: anchor value now at B1, merge B1:C1.
    assert_eq!(value(&s, "B1"), Value::Number(202.0), "anchor value followed the merge whole");
    assert_eq!(value(&s, "C1"), Value::Empty);
    assert!(merges_a1(&s).contains(&"B1:C1".to_string()), "merges after: {:?}", merges_a1(&s));
    assert_eq!(now_multiset(&s), multiset_excluding(&before, &["B1"]), "only the deleted B1 value may leave");
}

#[test]
fn delete_cells_shift_left_left_of_horizontal_merge() {
    let mut s = board();
    let before = snapshot(&s);
    let bm = merges_a1(&s);
    // A2 sits directly left of the B2:C2 merge: shifting A2 left presses the merge's edge.
    let res = run(&mut s, "home.deleteCells", json!({"range": "A2", "shift": "left"}));
    if assert_refused_unchanged(&res, &s, &before, &bm, "deleteCells A2 left") {
        return;
    }
    assert_merge_invariants(&s, "deleteCells A2 left (ok)");
    assert_eq!(value(&s, "A2"), Value::Number(202.0), "anchor value followed the merge whole");
    assert_eq!(value(&s, "B2"), Value::Empty);
    assert!(merges_a1(&s).contains(&"A2:B2".to_string()), "merges after: {:?}", merges_a1(&s));
    assert_eq!(now_multiset(&s), multiset_excluding(&before, &["A2"]), "only the deleted A2 value may leave");
}

#[test]
fn insert_cells_shift_down_through_vertical_merge() {
    let mut s = board();
    let before = snapshot(&s);
    let bm = merges_a1(&s);
    // B5 is the vertical merge's second row: inserting a cell there cuts the merge in two
    // unless it grows whole (B4:B6).
    let res = run(&mut s, "home.insertCells", json!({"range": "B5", "shift": "down"}));
    if assert_refused_unchanged(&res, &s, &before, &bm, "insertCells B5 down") {
        return;
    }
    assert_merge_invariants(&s, "insertCells B5 down (ok)");
    assert_eq!(value(&s, "B4"), Value::Number(402.0), "anchor stays, merge grows whole");
    assert_eq!(value(&s, "B5"), Value::Empty);
    assert_eq!(value(&s, "B6"), Value::Empty);
    assert!(merges_a1(&s).contains(&"B4:B6".to_string()), "merges after: {:?}", merges_a1(&s));
    assert_eq!(now_multiset(&s), multiset_of(&before.cells), "an insert loses no value");
}

// ------------------------------------------------------------------ insert/delete rows

#[test]
fn insert_row_inside_vertical_merge_grows_it_whole() {
    let mut s = board();
    let before = snapshot(&s);
    let bm = merges_a1(&s);
    // Insert a whole row between the vertical merge's two rows (Excel row 5).
    let res = run(&mut s, "home.insertRows", json!({"rows": "5:5"}));
    if assert_refused_unchanged(&res, &s, &before, &bm, "insertRows 5:5") {
        return;
    }
    assert_merge_invariants(&s, "insertRows 5:5 (ok)");
    assert_eq!(merges_a1(&s), vec!["B2:C2", "B4:B6", "D8:E9"], "merge grows whole; merges below move whole");
    assert_eq!(value(&s, "B4"), Value::Number(402.0));
    assert_eq!(value(&s, "B5"), Value::Empty);
    assert_eq!(value(&s, "B6"), Value::Empty);
    assert_eq!(value(&s, "A5"), Value::Empty, "the inserted row is blank");
    assert_eq!(value(&s, "D8"), Value::Number(704.0), "the 2x2 merge's anchor moved with it");
    assert_eq!(now_multiset(&s), multiset_of(&before.cells), "an insert loses no value");
}

#[test]
fn delete_row_deleting_half_of_vertical_merge() {
    let mut s = board();
    let before = snapshot(&s);
    let bm = merges_a1(&s);
    // Delete Excel row 5: the vertical merge's slave half. The anchor row survives, so
    // its value must survive; the merge may be gone (shrunk to one cell) — nothing else
    // may be lost beyond row 5's own ordinary values.
    let res = run(&mut s, "home.deleteRows", json!({"rows": "5:5"}));
    if assert_refused_unchanged(&res, &s, &before, &bm, "deleteRows 5:5") {
        return;
    }
    assert_merge_invariants(&s, "deleteRows 5:5 (ok)");
    assert_eq!(value(&s, "B4"), Value::Number(402.0), "anchor value survives its slave row's deletion");
    assert!(!merges_a1(&s).iter().any(|m| m.starts_with('B') && m.contains("4")), "no merge may claim B4: {:?}", merges_a1(&s));
    assert_eq!(value(&s, "D6"), Value::Number(704.0), "the 2x2 merge moved up whole");
    assert!(merges_a1(&s).contains(&"D6:E7".to_string()), "merges after: {:?}", merges_a1(&s));
    assert_eq!(value(&s, "B2"), Value::Number(202.0), "merges above the delete are untouched");
    let row5: Vec<String> = ["A5", "B5", "C5", "D5", "E5", "F5", "G5"].iter().map(|x| x.to_string()).collect();
    let excluded: Vec<&str> = row5.iter().map(String::as_str).collect();
    assert_eq!(now_multiset(&s), multiset_excluding(&before, &excluded), "only row 5's own values may leave");
}

// ------------------------------------------------------------------ paste

#[test]
fn paste_over_horizontal_merge_writes_anchor_only() {
    let mut s = board();
    run(&mut s, "cell.set", json!({"cell": "F12", "input": "901"})).expect("scratch 901");
    run(&mut s, "cell.set", json!({"cell": "G12", "input": "902"})).expect("scratch 902");
    let before = snapshot(&s);
    let bm = merges_a1(&s);
    select(&mut s, "F12:G12");
    run(&mut s, "edit.copy", json!({})).expect("copy scratch");
    let res = run(&mut s, "edit.paste", json!({"at": "B2"}));
    if assert_refused_unchanged(&res, &s, &before, &bm, "paste at B2") {
        return;
    }
    assert_merge_invariants(&s, "paste at B2 (ok)");
    assert_eq!(merges_a1(&s), bm, "pasting plain values must not drop or move the merge");
    assert_eq!(value(&s, "B2"), Value::Number(901.0), "first pasted value at the anchor");
    assert_eq!(value(&s, "C2"), Value::Empty, "second pasted value must not land in the slave");
    assert_outside_unchanged(&s, &before, &["B2", "C2"], "paste at B2 (ok)");
}

// ------------------------------------------------------------------ sort

#[test]
fn sort_ascending_over_merged_rows_refuses_or_preserves() {
    let mut s = board();
    let before = snapshot(&s);
    let bm = merges_a1(&s);
    select(&mut s, "A1:G10");
    let res = run(&mut s, "data.sortAscending", json!({"range": "A2:G10", "column": "A"}));
    if assert_refused_unchanged(&res, &s, &before, &bm, "sortAscending A2:G10") {
        return;
    }
    assert_merge_invariants(&s, "sortAscending (ok)");
    assert_eq!(merges_a1(&s), bm, "a sort must not drop, move or split merges");
    assert_eq!(now_multiset(&s), multiset_of(&before.cells), "a sort permutes, never loses");
    let mut allowed: Vec<String> = Vec::new();
    for r in 2..=10u32 {
        for c in 1..=7u32 {
            let mut a1 = String::new();
            let col = (b'A' + (c as u8 - 1)) as char;
            a1.push(col);
            a1.push_str(&r.to_string());
            allowed.push(a1);
        }
    }
    let allowed_refs: Vec<&str> = allowed.iter().map(String::as_str).collect();
    assert_outside_unchanged(&s, &before, &allowed_refs, "sortAscending (ok): outside rows untouched");
}

// ------------------------------------------------------------------ fill down

#[test]
fn fill_down_through_vertical_merge_writes_no_slave() {
    let mut s = board();
    let before = snapshot(&s);
    let bm = merges_a1(&s);
    // Fill B3's value down through B4:B5 — anchor and slave of the vertical merge.
    let res = run(&mut s, "edit.fillDown", json!({"range": "B3:B5"}));
    if assert_refused_unchanged(&res, &s, &before, &bm, "fillDown B3:B5") {
        return;
    }
    assert_merge_invariants(&s, "fillDown B3:B5 (ok)");
    assert_eq!(merges_a1(&s), bm, "fill must not change merges");
    assert_eq!(value(&s, "B3"), Value::Number(303.0), "the fill source is untouched");
    assert_eq!(value(&s, "B5"), Value::Empty, "the slave must not receive the fill");
    assert_outside_unchanged(&s, &before, &["B4", "B5"], "fillDown B3:B5 (ok)");
}

// ------------------------------------------------------------------ unmerge

#[test]
fn unmerge_horizontal_keeps_value_at_anchor() {
    let mut s = board();
    let before = snapshot(&s);
    run(&mut s, "home.unmergeCells", json!({"range": "B2:C2"})).expect("unmerge B2:C2");
    assert_merge_invariants(&s, "unmerge B2:C2");
    assert_eq!(merges_a1(&s), vec!["B4:B5", "D7:E8"]);
    assert_eq!(value(&s, "B2"), Value::Number(202.0), "the value stays at the former anchor");
    assert_eq!(value(&s, "C2"), Value::Empty, "the former slave holds nothing");
    assert_outside_unchanged(&s, &before, &[], "unmerge B2:C2");
    // Control: the freed slave is an ordinary cell now and takes a write.
    run(&mut s, "cell.set", json!({"cell": "C2", "input": "999"})).expect("former slave writable after unmerge");
    assert_eq!(value(&s, "C2"), Value::Number(999.0));
    assert_eq!(value(&s, "B2"), Value::Number(202.0));
}

#[test]
fn unmerge_2x2_keeps_value_at_anchor() {
    let mut s = board();
    let before = snapshot(&s);
    run(&mut s, "home.unmergeCells", json!({"range": "D7:E8"})).expect("unmerge D7:E8");
    assert_merge_invariants(&s, "unmerge D7:E8");
    assert_eq!(merges_a1(&s), vec!["B2:C2", "B4:B5"]);
    assert_eq!(value(&s, "D7"), Value::Number(704.0), "the value stays at the former anchor");
    for slave in ["E7", "D8", "E8"] {
        assert_eq!(value(&s, slave), Value::Empty, "{slave} holds nothing after unmerge");
    }
    assert_outside_unchanged(&s, &before, &[], "unmerge D7:E8");
}

// ------------------------------------------------------------------ range.setValues

#[test]
fn range_set_values_nonanchor_must_not_write_the_slave() {
    let mut s = board();
    let before = snapshot(&s);
    let bm = merges_a1(&s);
    // Bulk write onto the slave half of B2:C2: the same refusal as cell.set, whole block,
    // nothing written (the fixture's own grid load runs before any merge exists).
    let res = run(&mut s, "range.setValues", json!({"range": "C2", "values": [[999]]}));
    assert!(res.is_err(), "range.setValues onto a merged slave must refuse, got {res:?}");
    assert_merge_invariants(&s, "range.setValues C2");
    assert_eq!(merges_a1(&s), bm, "range.setValues must not change merges");
    assert_eq!(value(&s, "C2"), Value::Empty, "non-anchor must stay empty");
    assert_outside_unchanged(&s, &before, &[], "range.setValues C2");
}
