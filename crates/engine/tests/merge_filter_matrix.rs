//! Operation × merged-cell × filter-context patrol matrix ("操作×合并×筛选"矩阵巡检台).
//!
//! The cross of the two precedents: `merged_matrix.rs` (merge invariants) and
//! `filter_matrix.rs` (filter-hidden rows are protected). Every test runs one editing
//! command against a board that carries both, and afterwards checks four invariants:
//!
//! 1. Non-anchor (slave) cells of every merge hold no value and no formula — a value
//!    landing on a slave is the silent-corruption shape ("写奴格").
//! 2. A merge anchor's value is not changed by a write path aimed elsewhere (a
//!    slave-only write, a filter-hidden row, the visible half of a split merge) —
//!    the anchor keeps its value or the whole command refuses ("毁锚点").
//! 3. Rows a filter hides are unchanged cell by cell (value + formula + style) at the
//!    same coordinates; the whole-line structural ops are exempt from the coordinates
//!    but not the contents — their hidden rows must move whole ("筛选绕过").
//! 4. The merge structure stays legal: merges never overlap, none collapses to a
//!    single cell, and every anchor survives ("结构破损").
//!
//! The only two legal outcomes for any command are the precedents' shapes: it ran and
//! did the whole thing consistently (merge moved/expanded/shrunk whole, value
//! following its anchor, hidden rows skipped whole), or it refused out loud and the
//! sheet is byte-for-byte the snapshot. Partial writes are the patrol signal.
//!
//! The fixture: column A is 状态 (成功 on even data rows, 失败 on odd), columns B..G are
//! numbered `row*100+col` (Excel numbering) so a value on the wrong coordinate is
//! identifiable from the diff alone. Exactly two merges, one of each shape:
//! (a) horizontal `B4:C4` — anchor B4=402 on visible row 4, flanked by the
//!     filter-hidden rows 3 and 5, so a block written over it crosses hidden rows;
//! (b) vertical `B7:B8` — anchor B7=702 on filter-hidden row 7 (the anchor cannot be
//!     seen), slave B8 on visible row 8.
//! The filter body is A1:G13; scratch source blocks sit at rows 15+, outside it.

use cella_engine::Session;
use cella_engine::core::{CellRef, RangeRef, Value};
use serde_json::json;

// ------------------------------------------------------------------ fixture

/// Unfiltered board: header + data rows 2..13, merges applied before any filter.
fn board() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    let mut rows: Vec<serde_json::Value> = Vec::new();
    for r in 1..=13u32 {
        let status = if r == 1 {
            "状态"
        } else if r % 2 == 0 {
            "成功"
        } else {
            "失败"
        };
        let mut row: Vec<serde_json::Value> = vec![json!(status)];
        for c in 2..=7u32 {
            row.push(json!(r * 100 + c));
        }
        rows.push(json!(row));
    }
    s.execute("range.setValues", json!({"range": "A1", "values": rows})).expect("grid");
    s.execute("home.mergeCells", json!({"range": "B4:C4"})).expect("horizontal merge");
    s.execute("home.mergeCells", json!({"range": "B7:B8"})).expect("vertical merge");
    s
}

/// The board filtered to the 成功 rows: Excel rows 3, 5, 7, 9, 11, 13 are filter-hidden.
fn filtered_board() -> Session {
    let mut s = board();
    s.execute("data.filter", json!({"range": "A1:G13"})).expect("filter");
    s.execute("data.filterBy", json!({"column": "A", "values": ["成功"]})).expect("filter by");
    let sh = s.doc().expect("document").wb.active().expect("sheet");
    for r in [3u32, 5, 7, 9, 11, 13] {
        assert!(sh.is_row_filtered(r - 1), "Excel row {r} is hidden by the filter");
    }
    assert!(!sh.is_row_filtered(0), "the header stays visible");
    assert!(!sh.is_row_filtered(3), "row 4 (horizontal anchor row) stays visible");
    assert!(sh.is_row_filtered(6), "row 7 (vertical anchor row) is hidden by the filter");
    assert!(!sh.is_row_filtered(7), "row 8 (visible slave row) stays visible");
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
    /// (row, col) pairs captured before the command — the coordinates compared after.
    coords: Vec<(u32, u32)>,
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

/// Snapshot over A1:H20 — the fixture body, the scratch rows (15+) a paste copies
/// from, and headroom for the merges a structural op shifts by one row.
fn snapshot_box(s: &Session) -> Snapshot {
    let mut coords = Vec::new();
    for r in 0..20u32 {
        for c in 0..8u32 {
            coords.push((r, c));
        }
    }
    let cells = coords.iter().map(|&(r, c)| snap_cell(s, CellRef::new(r, c))).collect();
    Snapshot { coords, cells }
}

/// Snapshot of every filter-hidden row (at snapshot time) over columns A..H.
fn snapshot_hidden(s: &Session) -> Snapshot {
    let sh = s.doc().expect("document").wb.active().expect("sheet");
    let mut coords = Vec::new();
    for r in 0..20u32 {
        if sh.is_row_filtered(r) {
            for c in 0..8u32 {
                coords.push((r, c));
            }
        }
    }
    assert!(!coords.is_empty(), "the fixture must hide some rows");
    let cells = coords.iter().map(|&(r, c)| snap_cell(s, CellRef::new(r, c))).collect();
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

/// Invariants 1 + 4: pairwise disjoint, never single, every non-anchor cell empty of
/// value and formula, and every anchor alive (still holding its value).
fn assert_merge_invariants(s: &Session, ctx: &str) {
    let sh = s.doc().expect("document").wb.active().expect("sheet");
    let merges = &sh.merges;
    for (i, a) in merges.iter().enumerate() {
        assert!(!a.is_single(), "{ctx}: merge {} collapsed to a single cell 结构破损", a.a1());
        for b in merges.iter().skip(i + 1) {
            assert!(!a.intersects(b), "{ctx}: merges {} and {} overlap 结构破损", a.a1(), b.a1());
        }
        assert_ne!(sh.value(a.start), Value::Empty, "{ctx}: anchor {} of merge {} lost its value 毁锚点", a.start.a1(), a.a1());
        for c in a.iter() {
            if c == a.start {
                continue;
            }
            let snap = snap_cell(s, c);
            assert_eq!(snap.value, Value::Empty, "{ctx}: non-anchor {} of merge {} holds {:?} 写奴格", c.a1(), a.a1(), snap.value);
            assert!(snap.formula.is_none(), "{ctx}: non-anchor {} of merge {} holds a formula 写奴格", c.a1(), a.a1());
        }
    }
}

/// The patrol assertion for hidden rows: same coordinates, every snapshotted field equal.
fn assert_hidden_unchanged(s: &Session, before: &Snapshot, ctx: &str) {
    let mut diffs = Vec::new();
    for ((r, c), old) in before.coords.iter().zip(&before.cells) {
        let now = snap_cell(s, CellRef::new(*r, *c));
        if now != *old {
            diffs.push(format!(
                "{} value {:?} -> {:?}, formula {:?} -> {:?}, style {} -> {}",
                old.a1, old.value, now.value, old.formula, now.formula, old.style, now.style
            ));
        }
    }
    assert!(diffs.is_empty(), "{ctx}: filter-hidden rows changed 筛选绕过:\n{}", diffs.join("\n"));
}

/// Invariant: every snapshotted cell outside `allowed` is unchanged, coordinate by
/// coordinate. `allowed` names only cells a consistent execution may write.
fn assert_outside_unchanged(s: &Session, before: &Snapshot, allowed: &[&str], ctx: &str) {
    let mut diffs = Vec::new();
    for ((r, c), old) in before.coords.iter().zip(&before.cells) {
        if allowed.contains(&old.a1.as_str()) {
            continue;
        }
        let now = snap_cell(s, CellRef::new(*r, *c));
        if now != *old {
            diffs.push(format!(
                "{} value {:?} -> {:?}, formula {:?} -> {:?}, style {} -> {}",
                old.a1, old.value, now.value, old.formula, now.formula, old.style, now.style
            ));
        }
    }
    assert!(diffs.is_empty(), "{ctx}: cells outside the command's reach changed:\n{}", diffs.join("\n"));
}

fn assert_unchanged_all(s: &Session, before: &Snapshot, before_merges: &[String], ctx: &str) {
    assert_eq!(merges_a1(s), before_merges, "{ctx}: refused command changed the merges 结构破损");
    assert_outside_unchanged(s, before, &[], ctx);
}

/// The refusal branch: on `Err` the whole box and the merges must be the snapshot.
/// Returns true when the command refused (callers then stop).
fn assert_refused_unchanged(
    res: &Result<serde_json::Value, cella_engine::EngineError>,
    s: &Session,
    before: &Snapshot,
    before_merges: &[String],
    ctx: &str,
) -> bool {
    match res {
        Err(_) => {
            assert_unchanged_all(s, before, before_merges, ctx);
            true
        }
        Ok(_) => false,
    }
}

/// One row's content as a comparable string over `ncols` columns. A formula cell's
/// value is masked to `F`: a structural move rewrites the formula's references while
/// the cell itself still travels whole, which is what this signature checks.
fn row_sig(s: &Session, row: u32, ncols: u32) -> String {
    let mut parts: Vec<String> = Vec::new();
    for c in 0..ncols {
        let snap = snap_cell(s, CellRef::new(row, c));
        let value = if snap.formula.is_some() { "F".to_string() } else { format!("{:?}", snap.value) };
        parts.push(format!("{value}|{}", snap.style));
    }
    parts.join(";")
}

/// The signatures of every row a filter hides, sorted: a multiset of the protected
/// rows' whole-row contents, for the whole-line structural ops.
fn hidden_row_sigs(s: &Session, ncols: u32) -> Vec<String> {
    let sh = s.doc().expect("document").wb.active().expect("sheet");
    let rows: Vec<u32> = (0..128u32).filter(|&r| sh.is_row_filtered(r)).collect();
    let mut sigs: Vec<String> = rows.into_iter().map(|r| row_sig(s, r, ncols)).collect();
    sigs.sort();
    sigs
}

/// Whole-line exemption: a structural op that moves whole lines moves the
/// filter-hidden rows whole too — contents intact at new coordinates.
fn assert_hidden_rows_moved_whole(before: Vec<String>, after: Vec<String>, ctx: &str) {
    assert_eq!(before, after, "{ctx}: filter-hidden rows did not move whole 筛选绕过 (whole-line ops exempt the coordinates, not the contents)");
}

fn multiset_of(cells: &[CellSnap]) -> Vec<String> {
    let mut out: Vec<String> = cells.iter().filter(|c| c.value != Value::Empty).map(|c| format!("{:?}", c.value)).collect();
    out.sort();
    out
}

fn now_multiset(s: &Session) -> Vec<String> {
    multiset_of(&snapshot_box(s).cells)
}

fn multiset_excluding(before: &Snapshot, excluded: &[&str]) -> Vec<String> {
    let kept: Vec<CellSnap> = before.cells.iter().filter(|c| !excluded.contains(&c.a1.as_str())).cloned().collect();
    multiset_of(&kept)
}

// ------------------------------------------------------------------ helpers

fn run(s: &mut Session, cmd: &str, params: serde_json::Value) -> Result<serde_json::Value, cella_engine::EngineError> {
    s.execute(cmd, params)
}

fn select(s: &mut Session, range: &str) {
    s.execute("selection.set", json!({"range": range})).expect("selection");
}

/// Stage a scratch source block below the filter body and copy it, so the copy packs
/// exactly the rows written here (nothing is filter-hidden at rows 15+).
fn stage_and_copy(s: &mut Session, at: &str, values: serde_json::Value, select_range: &str) {
    s.execute("range.setValues", json!({"range": at, "values": values})).expect("source block");
    select(s, select_range);
    s.execute("edit.copy", json!({})).expect("copy source");
}

// ------------------------------------------------------------------ fixture sanity

#[test]
fn fixture_merges_filter_and_anchors_hold() {
    let s = filtered_board();
    assert_eq!(merges_a1(&s), vec!["B4:C4", "B7:B8"]);
    assert_eq!(value(&s, "B4"), Value::Number(402.0), "horizontal anchor on a visible row");
    assert_eq!(value(&s, "C4"), Value::Empty, "horizontal slave holds nothing");
    assert_eq!(value(&s, "B7"), Value::Number(702.0), "vertical anchor on a filter-hidden row");
    assert_eq!(value(&s, "B8"), Value::Empty, "vertical slave on a visible row holds nothing");
    assert_merge_invariants(&s, "fixture");
}

// ------------------------------------------------------------------ paste over the horizontal merge

/// Whole-block paste over the horizontal merge, crossing the filter-hidden rows:
/// source rows pack onto the visible destination rows (4, then 6 — row 5 is hidden),
/// each cell lands on its corresponding coordinate except the slave, which stays empty.
#[test]
fn paste_whole_block_over_horizontal_merge_packs_visible_rows() {
    let mut s = filtered_board();
    stage_and_copy(&mut s, "F15", json!([[901, 902, 903], [911, 912, 913]]), "F15:H16");
    let before = snapshot_box(&s);
    let bm = merges_a1(&s);
    let hidden = snapshot_hidden(&s);
    let res = run(&mut s, "edit.paste", json!({"at": "B4"}));
    if assert_refused_unchanged(&res, &s, &before, &bm, "paste whole block at B4") {
        return;
    }
    assert_merge_invariants(&s, "paste whole block at B4 (ok)");
    assert_eq!(merges_a1(&s), bm, "pasting plain values must not drop or move the merges 结构破损");
    assert_eq!(value(&s, "B4"), Value::Number(901.0), "first pasted value at the anchor (每格对应)");
    assert_eq!(value(&s, "C4"), Value::Empty, "second pasted value must not land in the slave 写奴格");
    assert_eq!(value(&s, "D4"), Value::Number(903.0), "third pasted value beside the merge (每格对应)");
    assert_eq!(value(&s, "B6"), Value::Number(911.0), "second source row packs past hidden row 5");
    assert_eq!(value(&s, "C6"), Value::Number(912.0));
    assert_eq!(value(&s, "D6"), Value::Number(913.0));
    assert_eq!(value(&s, "B7"), Value::Number(702.0), "the hidden vertical anchor is untouched 毁锚点");
    assert_hidden_unchanged(&s, &hidden, "paste whole block at B4 (ok)");
    assert_outside_unchanged(&s, &before, &["B4", "C4", "D4", "B6", "C6", "D6"], "paste whole block at B4 (ok)");
}

/// Partial paste pressing only the slave column (C) of the horizontal merge: the
/// slave-directed values must go nowhere — the anchor keeps its value, the slave
/// stays empty, and only the ordinary cells below the merge pack on.
#[test]
fn paste_pressing_only_the_slave_column_writes_no_slave_and_keeps_anchor() {
    let mut s = filtered_board();
    stage_and_copy(&mut s, "F15", json!([[901], [902]]), "F15:F16");
    let before = snapshot_box(&s);
    let bm = merges_a1(&s);
    let hidden = snapshot_hidden(&s);
    let res = run(&mut s, "edit.paste", json!({"at": "C4"}));
    if assert_refused_unchanged(&res, &s, &before, &bm, "paste slave column at C4") {
        return;
    }
    assert_merge_invariants(&s, "paste slave column at C4 (ok)");
    assert_eq!(merges_a1(&s), bm, "pasting must not drop or move the merges 结构破损");
    assert_eq!(value(&s, "B4"), Value::Number(402.0), "a slave-only write must not move the anchor 毁锚点");
    assert_eq!(value(&s, "C4"), Value::Empty, "the pressed slave cell itself stays empty 写奴格");
    assert_eq!(value(&s, "C6"), Value::Number(902.0), "the next source row packs onto the next visible row");
    assert_hidden_unchanged(&s, &hidden, "paste slave column at C4 (ok)");
    assert_outside_unchanged(&s, &before, &["C4", "C6"], "paste slave column at C4 (ok)");
}

// ------------------------------------------------------------------ fill down through the hidden-anchor vertical merge

/// Fill Down from visible B6 through the vertical merge whose anchor row (7) a filter
/// hides: the hidden anchor keeps its value, the visible slave stays empty, and the
/// fill packs on to the next visible ordinary row (10, past hidden row 9).
#[test]
fn fill_down_through_vertical_merge_with_hidden_anchor() {
    let mut s = filtered_board();
    s.execute("cell.set", json!({"cell": "B6", "input": "999"})).expect("fill seed");
    let before = snapshot_box(&s);
    let bm = merges_a1(&s);
    let hidden = snapshot_hidden(&s);
    select(&mut s, "B6:B10");
    let res = run(&mut s, "edit.fillDown", json!({}));
    if assert_refused_unchanged(&res, &s, &before, &bm, "fillDown B6:B10") {
        return;
    }
    assert_merge_invariants(&s, "fillDown B6:B10 (ok)");
    assert_eq!(merges_a1(&s), bm, "fill must not change merges 结构破损");
    assert_eq!(value(&s, "B6"), Value::Number(999.0), "the fill source is untouched");
    assert_eq!(value(&s, "B7"), Value::Number(702.0), "the filter-hidden anchor must not be filled over 毁锚点/筛选绕过");
    assert_eq!(value(&s, "B8"), Value::Empty, "the visible slave must not receive the fill 写奴格");
    assert_eq!(value(&s, "B10"), Value::Number(999.0), "the fill packs past the merge onto the next visible row");
    assert_hidden_unchanged(&s, &hidden, "fillDown B6:B10 (ok)");
    assert_outside_unchanged(&s, &before, &["B7", "B8", "B10"], "fillDown B6:B10 (ok)");
}

// ------------------------------------------------------------------ clear contents: anchor row only / slave row only

/// Clear Contents containing only the anchor row of the vertical merge (B7, itself
/// filter-hidden): nothing may clear — the hidden anchor keeps its value.
#[test]
fn clear_contents_anchor_row_only_keeps_the_hidden_anchor() {
    let mut s = filtered_board();
    let before = snapshot_box(&s);
    let bm = merges_a1(&s);
    let hidden = snapshot_hidden(&s);
    let res = run(&mut s, "edit.clearContents", json!({"range": "B7"}));
    if assert_refused_unchanged(&res, &s, &before, &bm, "clearContents B7 (anchor row)") {
        return;
    }
    assert_merge_invariants(&s, "clearContents B7 (ok)");
    assert_eq!(merges_a1(&s), bm, "clearContents must not change merges 结构破损");
    assert_eq!(value(&s, "B7"), Value::Number(702.0), "a filter-hidden anchor row is skipped, not cleared 筛选绕过/毁锚点");
    assert_eq!(value(&s, "B8"), Value::Empty);
    assert_hidden_unchanged(&s, &hidden, "clearContents B7 (ok)");
    assert_outside_unchanged(&s, &before, &["B7"], "clearContents B7 (ok)");
}

/// Clear Contents containing only the slave row of the vertical merge (B8, visible):
/// the slave was already empty, and the hidden anchor above it must survive — the
/// merge is not cleared through its visible half.
#[test]
fn clear_contents_slave_row_only_keeps_the_hidden_anchor() {
    let mut s = filtered_board();
    let before = snapshot_box(&s);
    let bm = merges_a1(&s);
    let hidden = snapshot_hidden(&s);
    let res = run(&mut s, "edit.clearContents", json!({"range": "B8"}));
    if assert_refused_unchanged(&res, &s, &before, &bm, "clearContents B8 (slave row)") {
        return;
    }
    assert_merge_invariants(&s, "clearContents B8 (ok)");
    assert_eq!(merges_a1(&s), bm, "clearContents must not change merges 结构破损");
    assert_eq!(value(&s, "B7"), Value::Number(702.0), "the hidden anchor must not clear through its slave row 毁锚点/筛选绕过");
    assert_eq!(value(&s, "B8"), Value::Empty);
    assert_hidden_unchanged(&s, &hidden, "clearContents B8 (ok)");
    assert_outside_unchanged(&s, &before, &["B8"], "clearContents B8 (ok)");
}

// ------------------------------------------------------------------ delete / insert rows (selection-sourced, whole-line)

/// Selection-sourced deleteRows removes one visible segment (row 2) while a
/// merge-bearing filter-hidden row (7, the vertical anchor) sits below: whole-line
/// semantics move everything below up whole — both merges, anchors included.
#[test]
fn delete_rows_selection_moves_merge_bearing_hidden_rows_whole() {
    let mut s = filtered_board();
    let before = snapshot_box(&s);
    let bm = merges_a1(&s);
    let hidden_sigs = hidden_row_sigs(&s, 7);
    select(&mut s, "2:2");
    let res = run(&mut s, "home.deleteRows", json!({}));
    if assert_refused_unchanged(&res, &s, &before, &bm, "deleteRows rows 2:2 (selection)") {
        return;
    }
    assert_merge_invariants(&s, "deleteRows rows 2:2 (ok)");
    assert_eq!(merges_a1(&s), vec!["B3:C3", "B6:B7"], "both merges move up whole 结构破损");
    assert_eq!(value(&s, "B3"), Value::Number(402.0), "horizontal anchor value followed its merge");
    assert_eq!(value(&s, "C3"), Value::Empty, "horizontal slave stays empty 写奴格");
    assert_eq!(value(&s, "B6"), Value::Number(702.0), "hidden vertical anchor moved up whole with its row");
    assert_eq!(value(&s, "B7"), Value::Empty, "vertical slave stays empty 写奴格");
    assert_eq!(value(&s, "B2"), Value::Number(302.0), "sanity: the old hidden row 3 moved up whole into row 2");
    assert_hidden_rows_moved_whole(hidden_sigs, hidden_row_sigs(&s, 7), "deleteRows rows 2:2 (selection)");
    let row2: Vec<String> = ["A2", "B2", "C2", "D2", "E2", "F2", "G2"].iter().map(|x| x.to_string()).collect();
    let excluded: Vec<&str> = row2.iter().map(String::as_str).collect();
    assert_eq!(now_multiset(&s), multiset_excluding(&before, &excluded), "only the deleted row's own values may leave");
}

/// Selection-sourced insertRows inside the filter body, directly above the vertical
/// merge's hidden anchor row: the inserted row is blank, the merge below moves down
/// whole, and the merges above are untouched.
#[test]
fn insert_rows_above_the_hidden_anchor_moves_the_merge_down_whole() {
    let mut s = filtered_board();
    let before = snapshot_box(&s);
    let bm = merges_a1(&s);
    let hidden_sigs = hidden_row_sigs(&s, 7);
    select(&mut s, "6:6");
    let res = run(&mut s, "home.insertRows", json!({}));
    if assert_refused_unchanged(&res, &s, &before, &bm, "insertRows at row 6 (selection)") {
        return;
    }
    assert_merge_invariants(&s, "insertRows at row 6 (ok)");
    assert_eq!(merges_a1(&s), vec!["B4:C4", "B8:B9"], "the merge below moves down whole; the merge above is untouched 结构破损");
    assert_eq!(value(&s, "B4"), Value::Number(402.0), "horizontal anchor above the insert is untouched");
    assert_eq!(value(&s, "A6"), Value::Empty, "the inserted row is blank");
    assert_eq!(value(&s, "B6"), Value::Empty, "the inserted row is blank");
    assert_eq!(value(&s, "B7"), Value::Number(602.0), "sanity: the old row 6 moved down whole into row 7");
    assert_eq!(value(&s, "B8"), Value::Number(702.0), "the hidden anchor moved down whole with its merge");
    assert_eq!(value(&s, "B9"), Value::Empty, "vertical slave stays empty 写奴格");
    assert_hidden_rows_moved_whole(hidden_sigs, hidden_row_sigs(&s, 7), "insertRows at row 6 (selection)");
    assert_eq!(now_multiset(&s), multiset_of(&before.cells), "an insert loses no value");
}

// ------------------------------------------------------------------ sort (control: the fixed refusal shape)

/// Control pinning the already-fixed refusal: sortAscending over a range that carries
/// merge rows under an active filter must refuse out loud and change nothing — not
/// sort around the merges, not sort the hidden rows, nothing.
#[test]
fn sort_ascending_over_merge_rows_under_filter_refuses_and_changes_nothing() {
    let mut s = filtered_board();
    let before = snapshot_box(&s);
    let bm = merges_a1(&s);
    let hidden = snapshot_hidden(&s);
    let res = run(&mut s, "data.sortAscending", json!({"range": "A1:G13", "column": "A"}));
    assert!(res.is_err(), "data.sortAscending over merge rows under a filter must be refused, got {res:?}");
    assert_unchanged_all(&s, &before, &bm, "sortAscending refusal");
    assert_hidden_unchanged(&s, &hidden, "sortAscending refusal");
    assert_merge_invariants(&s, "sortAscending refusal");
}

// ------------------------------------------------------------------ unmerge, then fill down in the filter area

/// After `home.unmergeCells` (the id `merged_matrix.rs` uses) releases the horizontal
/// merge, a Fill Down in the filter area attributes values to the freed cells as
/// ordinary cells: the former anchor's value fills visible rows only, the former
/// slave stays empty until written directly, and the hidden rows never take the fill.
#[test]
fn unmerge_then_fill_down_attributes_values_to_the_freed_cells() {
    let mut s = filtered_board();
    let hidden_before_unmerge = snapshot_hidden(&s);
    run(&mut s, "home.unmergeCells", json!({"range": "B4:C4"})).expect("unmerge B4:C4");
    assert_eq!(merges_a1(&s), vec!["B7:B8"], "only the horizontal merge is released 结构破损");
    assert_eq!(value(&s, "B4"), Value::Number(402.0), "the value stays at the former anchor");
    assert_eq!(value(&s, "C4"), Value::Empty, "the former slave holds nothing after unmerge");
    assert_merge_invariants(&s, "unmerge B4:C4");
    assert_hidden_unchanged(&s, &hidden_before_unmerge, "unmerge B4:C4");

    let before = snapshot_box(&s);
    let hidden = snapshot_hidden(&s);
    select(&mut s, "B4:B6");
    s.execute("edit.fillDown", json!({})).expect("fillDown over the freed cells");
    assert_eq!(value(&s, "B4"), Value::Number(402.0), "the fill source (former anchor) is untouched");
    assert_eq!(value(&s, "B5"), Value::Number(502.0), "the filter-hidden row keeps its own value 筛选绕过");
    assert_eq!(value(&s, "B6"), Value::Number(402.0), "the former anchor's value fills the visible row below");
    assert_eq!(value(&s, "C4"), Value::Empty, "the fill stays in column B; the former slave is not filled");
    assert_eq!(value(&s, "C6"), Value::Number(603.0), "neighbouring ordinary cells are untouched");
    assert_eq!(value(&s, "B7"), Value::Number(702.0), "the hidden vertical anchor is untouched 毁锚点");
    assert_eq!(merges_a1(&s), vec!["B7:B8"], "fill must not change merges 结构破损");
    assert_merge_invariants(&s, "fillDown B4:B6 after unmerge");
    assert_hidden_unchanged(&s, &hidden, "fillDown B4:B6 after unmerge");
    assert_outside_unchanged(&s, &before, &["B6"], "fillDown B4:B6 after unmerge");

    // Control: the freed slave is an ordinary cell now and takes a write of its own.
    run(&mut s, "cell.set", json!({"cell": "C4", "input": "999"})).expect("former slave writable after unmerge");
    assert_eq!(value(&s, "C4"), Value::Number(999.0));
    assert_eq!(value(&s, "B4"), Value::Number(402.0), "writing the freed slave does not move the former anchor");
}
