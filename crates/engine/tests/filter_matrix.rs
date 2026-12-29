//! Operation × filter-context patrol matrix ("操作×上下文"矩阵巡检台).
//!
//! Every editing command is run once against the same filtered board, and after the command
//! the rows an AutoFilter hides are compared, coordinate by coordinate, against a snapshot
//! taken just before it (value + formula text + style id + comment + hyperlink per cell).
//! The invariant under patrol is the one the six one-off fixes established
//! (`fill_filtered.rs`, `clear_filtered.rs`, `copy_paste_filtered.rs`): a command acting on
//! a selection never writes to a row a filter hides — it writes visible rows only, refuses
//! out loud, or (for whole-line structural ops) moves the hidden row whole. A row hidden
//! by hand is *not* protected: the board carries one hand-hidden row (Excel row 4) as the
//! control, and the `control_*` tests assert such rows still take the write.
//!
//! The snapshot is by coordinate, so a structural op that moves hidden rows whole
//! (insert/delete rows) shows up as a displacement diff, not data loss. Those reds are the
//! patrol signal: classify them (confirmed silent overwrite vs. cannot-be-segmented
//! structural move) instead of weakening the check case by case. The classification outcome:
//! the eight whole-line cases (insert/delete whole rows or columns, from the selection or
//! via `shift=row`/`shift=column`) move the hidden rows whole by Excel semantics, so those
//! tests assert the hidden rows' whole-row contents as a multiset instead
//! (`assert_hidden_rows_moved_whole`); everything else keeps the coordinate check.
//!
//! Exempt by design — deliberately *not* in this matrix:
//! - Whole-sheet find & replace (`edit.replace`, `find.replaceAll`): Excel semantics
//!   replace in hidden rows too; the caller asked for the whole sheet.
//! - Physical line deletes named by line (`home.deleteRows {"rows": "3:3"}`,
//!   `home.deleteColumns {"cols": "B:B"}`): the caller named the exact line, hidden or
//!   not. The matrix covers the selection-sourced forms (the ribbon gesture) instead.

use cella_engine::Session;
use cella_engine::core::{CellRef, Value};
use serde_json::json;

// ------------------------------------------------------------------ fixture

/// The unfiltered board: header + 12 data rows (Excel rows 2..13). Row r reads
/// 状态=成功/失败 (even rows 成功), 值=r, 公式==B<r>*10, so any value landing on the
/// wrong row is identifiable from the diff alone. Column B is bold, B2/B3 carry comments
/// and C2/C5 hyperlinks, so style-, comment- and link-wiping commands have something to
/// lose on hidden rows too (B3's note and C5's link sit on filter-hidden rows, B2's note
/// and C2's link are the visible controls).
fn board() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    let mut rows: Vec<serde_json::Value> = vec![json!(["状态", "值", "公式"])];
    for r in 2..=13u32 {
        let status = if r % 2 == 0 { "成功" } else { "失败" };
        rows.push(json!([status, r, format!("=B{r}*10")]));
    }
    s.execute("range.setValues", json!({"range": "A1", "values": rows})).expect("board");
    s.execute("home.bold", json!({"range": "B2:B13"})).expect("bold column B");
    s.execute("review.newComment", json!({"cell": "B2", "text": "visible note"})).expect("visible comment");
    s.execute("review.newComment", json!({"cell": "B3", "text": "hidden note"})).expect("hidden comment");
    s.execute("insert.link", json!({"cell": "C2", "target": "https://example.com/visible"})).expect("visible link");
    s.execute("insert.link", json!({"cell": "C5", "target": "https://example.com/hidden"})).expect("hidden link");
    s
}

/// The board filtered to the 成功 rows, plus Excel row 4 hidden by hand as the control.
/// Filter-hidden (Excel rows 3, 5, 7, 9, 11, 13) is the protected set; row 4 is hidden
/// but hand-hidden, so commands must still write it.
fn filtered_board() -> Session {
    let mut s = board();
    s.execute("data.filter", json!({"range": "A1:C13"})).expect("filter");
    s.execute("data.filterBy", json!({"column": "A", "values": ["成功"]})).expect("filter by");
    let sh = s.doc().expect("document").wb.active().expect("sheet");
    for r in [3u32, 5, 7, 9, 11, 13] {
        assert!(sh.is_row_filtered(r - 1), "Excel row {r} is hidden by the filter");
    }
    assert!(!sh.is_row_filtered(0), "the header stays visible");
    s.execute("selection.set", json!({"range": "4:4"})).expect("row 4 selection");
    s.execute("home.hideRows", json!({})).expect("hide row 4 by hand");
    let sh = s.doc().expect("document").wb.active().expect("sheet");
    assert!(sh.is_row_hidden(3), "Excel row 4 is hidden");
    assert!(!sh.is_row_filtered(3), "but hidden by hand, not by a filter");
    s
}

// ------------------------------------------------------------------ snapshot

#[derive(Clone, Debug, PartialEq)]
struct CellSnap {
    a1: String,
    value: Value,
    formula: Option<String>,
    style: String,
    comment: Option<String>,
    link: Option<String>,
}

struct Snapshot {
    /// (row, col) pairs captured before the command — the coordinates the comparison runs on.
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
        comment: sh.comments.get(&at).map(|c| format!("{}|{}|{}", c.author, c.text, c.resolved)),
        link: sh.hyperlinks.get(&at).map(|h| h.target.clone()),
    }
}

/// Snapshot of every filter-hidden row over columns A..F (F leaves room for the
/// rightward shifts insert/delete-cells-full-column produce inside the board width).
fn snapshot_hidden(s: &Session) -> Snapshot {
    let sh = s.doc().expect("document").wb.active().expect("sheet");
    let mut coords = Vec::new();
    for r in 0..14u32 {
        if sh.is_row_filtered(r) {
            for c in 0..6u32 {
                coords.push((r, c));
            }
        }
    }
    assert!(!coords.is_empty(), "the fixture must hide some rows");
    let cells = coords.iter().map(|&(r, c)| snap_cell(s, CellRef::new(r, c))).collect();
    Snapshot { coords, cells }
}

/// The patrol assertion: same coordinates, every snapshotted field equal. The failure
/// message names the command and lists each changed cell with its before -> after fields.
fn assert_hidden_unchanged(s: &Session, before: &Snapshot, cmd: &str) {
    let mut diffs = Vec::new();
    for ((r, c), old) in before.coords.iter().zip(&before.cells) {
        let now = snap_cell(s, CellRef::new(*r, *c));
        if now.value != old.value {
            diffs.push(format!("{} value {:?} -> {:?}", old.a1, old.value, now.value));
        }
        if now.formula != old.formula {
            diffs.push(format!("{} formula {:?} -> {:?}", old.a1, old.formula, now.formula));
        }
        if now.style != old.style {
            diffs.push(format!("{} style {} -> {}", old.a1, old.style, now.style));
        }
        if now.comment != old.comment {
            diffs.push(format!("{} comment {:?} -> {:?}", old.a1, old.comment, now.comment));
        }
        if now.link != old.link {
            diffs.push(format!("{} hyperlink {:?} -> {:?}", old.a1, old.link, now.link));
        }
    }
    assert!(diffs.is_empty(), "{cmd}: filter-hidden rows changed:\n{}", diffs.join("\n"));
}

/// One row's content as a comparable string over `ncols` columns (skipping `skip_col`):
/// value, style, comment and hyperlink — the snapshotted fields minus the coordinate and
/// the formula text. A formula cell's value is masked to `F`: a structural move rewrites
/// the formula's references (and deleting the referenced column turns its value into an
/// error), while the cell itself still travels whole, which is what this signature checks.
fn row_sig(s: &Session, row: u32, ncols: u32, skip_col: Option<u32>) -> String {
    let mut parts: Vec<String> = Vec::new();
    for c in 0..ncols {
        if Some(c) == skip_col {
            continue;
        }
        let snap = snap_cell(s, CellRef::new(row, c));
        let value = if snap.formula.is_some() { "F".to_string() } else { format!("{:?}", snap.value) };
        parts.push(format!("{value}|{}|{:?}|{:?}", snap.style, snap.comment, snap.link));
    }
    parts.join(";")
}

/// The signatures of every row a filter hides, sorted: a multiset of the protected rows'
/// whole-row contents. The scan covers the rows whole-line ops can move the board's hidden
/// rows to (the fixture ends at Excel row 13; a 12-row insert lands them by row 25).
fn hidden_row_sigs(s: &Session, ncols: u32, skip_col: Option<u32>) -> Vec<String> {
    let sh = s.doc().expect("document").wb.active().expect("sheet");
    let rows: Vec<u32> = (0..128u32).filter(|&r| sh.is_row_filtered(r)).collect();
    let mut sigs: Vec<String> = rows.into_iter().map(|r| row_sig(s, r, ncols, skip_col)).collect();
    sigs.sort();
    sigs
}

/// The whole-line exemption assertion: a structural op that moves whole lines moves the
/// filter-hidden rows whole too — contents, styles, comments and links intact, at new
/// coordinates — so the multiset of hidden-row signatures is unchanged even though no
/// single coordinate is. Excel whole-row/whole-column semantics exempt the coordinates,
/// not the contents.
fn assert_hidden_rows_moved_whole(before: Vec<String>, after: Vec<String>, cmd: &str) {
    assert_eq!(before, after, "{cmd}: filter-hidden rows did not move whole (Excel whole-line semantics exempt the coordinates, not the contents)");
}

// ------------------------------------------------------------------ helpers

fn value(s: &Session, cell: &str) -> Value {
    s.doc().expect("document").wb.active().expect("sheet").value(CellRef::parse(cell).expect("cell ref"))
}

fn style_of(s: &Session, cell: &str) -> String {
    s.doc().expect("document").wb.active().expect("sheet").style_id(CellRef::parse(cell).expect("cell ref")).0.to_string()
}

fn run(s: &mut Session, cmd: &str, params: serde_json::Value) {
    s.execute(cmd, params).unwrap_or_else(|e| panic!("{cmd} should run: {e:?}"));
}

fn select(s: &mut Session, range: &str) {
    s.execute("selection.set", json!({"range": range})).unwrap_or_else(|e| panic!("selection.set {range}: {e:?}"));
}

/// Scratch source blocks below the filter body (rows 15..), so copying them after the
/// filter is applied packs exactly the rows written here (nothing is filter-hidden there).
fn source_col(s: &mut Session, values: [f64; 3]) {
    s.execute("range.setValues", json!({"range": "F15", "values": [[values[0]], [values[1]], [values[2]]]})).expect("source values");
    select(s, "F15:F17");
    run(s, "edit.copy", json!({}));
}

// ------------------------------------------------------------------ clear

#[test]
fn matrix_clear_contents_skips_filter_hidden_rows() {
    let mut s = filtered_board();
    let before = snapshot_hidden(&s);
    select(&mut s, "A2:C13");
    run(&mut s, "edit.clearContents", json!({}));
    assert_eq!(value(&s, "B2"), Value::Empty, "sanity: a visible row was cleared");
    assert_hidden_unchanged(&s, &before, "edit.clearContents");
}

#[test]
fn matrix_clear_formats_skips_filter_hidden_rows() {
    let mut s = filtered_board();
    let before = snapshot_hidden(&s);
    select(&mut s, "B2:B13");
    run(&mut s, "edit.clearFormats", json!({}));
    assert_eq!(style_of(&s, "B2"), "0", "sanity: a visible row lost its bold");
    assert_hidden_unchanged(&s, &before, "edit.clearFormats");
}

#[test]
fn matrix_clear_all_skips_filter_hidden_rows() {
    let mut s = filtered_board();
    let before = snapshot_hidden(&s);
    select(&mut s, "A2:C13");
    run(&mut s, "edit.clearAll", json!({}));
    assert_eq!(value(&s, "B2"), Value::Empty, "sanity: a visible row was cleared");
    assert_eq!(style_of(&s, "B2"), "0", "sanity: a visible row lost its format");
    assert_hidden_unchanged(&s, &before, "edit.clearAll");
}

#[test]
fn matrix_clear_comments_skips_filter_hidden_rows() {
    let mut s = filtered_board();
    let before = snapshot_hidden(&s);
    select(&mut s, "A2:C13");
    run(&mut s, "edit.clearComments", json!({}));
    let sh = s.doc().expect("document").wb.active().expect("sheet");
    assert!(!sh.comments.contains_key(&CellRef::parse("B2").expect("cell ref")), "sanity: the visible note is gone");
    assert_hidden_unchanged(&s, &before, "edit.clearComments");
}

#[test]
fn matrix_clear_hyperlinks_skips_filter_hidden_rows() {
    let mut s = filtered_board();
    let before = snapshot_hidden(&s);
    select(&mut s, "A2:C13");
    run(&mut s, "edit.clearHyperlinks", json!({}));
    let sh = s.doc().expect("document").wb.active().expect("sheet");
    assert!(!sh.hyperlinks.contains_key(&CellRef::parse("C2").expect("cell ref")), "sanity: the visible link is gone");
    assert_hidden_unchanged(&s, &before, "edit.clearHyperlinks");
}

/// Control: the hand-hidden row is *not* protected — only filter-hidden rows are.
#[test]
fn control_clear_contents_still_clears_the_hand_hidden_row() {
    let mut s = filtered_board();
    let before = snapshot_hidden(&s);
    select(&mut s, "A2:C13");
    run(&mut s, "edit.clearContents", json!({}));
    assert_eq!(value(&s, "B4"), Value::Empty, "a hand-hidden row is still cleared");
    assert_hidden_unchanged(&s, &before, "edit.clearContents");
}

// ------------------------------------------------------------------ delete cells / rows / columns

#[test]
fn matrix_delete_cells_shift_up_refuses_to_cross_filter_hidden_rows() {
    let mut s = filtered_board();
    let before = snapshot_hidden(&s);
    let err = s.execute("home.deleteCells", json!({"range": "B2:B13", "shift": "up"})).expect_err("shift up over hidden rows");
    assert!(format!("{err:?}").contains("filter"), "home.deleteCells shift=up: the refusal names the filter: {err:?}");
    assert_hidden_unchanged(&s, &before, "home.deleteCells shift=up");
}

#[test]
fn matrix_delete_cells_shift_left_skips_filter_hidden_rows() {
    let mut s = filtered_board();
    let before = snapshot_hidden(&s);
    run(&mut s, "home.deleteCells", json!({"range": "B2:B13", "shift": "left"}));
    // Sanity is only "B2 changed": column C's formula cell (=B2*10) moves into B2 and its
    // reference to the deleted B2 becomes #REF!, so B2 is an error now, not the old 2.
    assert_ne!(value(&s, "B2"), Value::Number(2.0), "sanity: column C moved into B on a visible row");
    assert_hidden_unchanged(&s, &before, "home.deleteCells shift=left");
}

/// Whole-line exemption (Excel whole-row semantics): `shift=row` deletes whole visible
/// rows, so the filter-hidden rows move up whole — coordinates change, contents do not.
#[test]
fn matrix_delete_cells_shift_row_keeps_filter_hidden_rows() {
    let mut s = filtered_board();
    let before = hidden_row_sigs(&s, 6, None);
    run(&mut s, "home.deleteCells", json!({"range": "B2:B13", "shift": "row"}));
    assert_eq!(value(&s, "B2"), Value::Number(3.0), "sanity: the first hidden row moved up whole into row 2");
    assert_hidden_rows_moved_whole(before, hidden_row_sigs(&s, 6, None), "home.deleteCells shift=row");
}

/// Whole-line exemption (Excel whole-column semantics): `shift=column` deletes the whole
/// column, the hidden rows' B cells included; the rest of each hidden row shifts left whole.
#[test]
fn matrix_delete_cells_shift_column_keeps_filter_hidden_rows() {
    let mut s = filtered_board();
    let before = hidden_row_sigs(&s, 6, Some(1));
    run(&mut s, "home.deleteCells", json!({"range": "B2:B13", "shift": "column"}));
    assert_ne!(value(&s, "B2"), Value::Number(2.0), "sanity: column C moved into B on a visible row");
    assert_hidden_rows_moved_whole(before, hidden_row_sigs(&s, 5, None), "home.deleteCells shift=column");
}

/// Selection-sourced (the ribbon gesture): only visible rows are deleted. Whole-line
/// exemption (Excel whole-row semantics): the filter-hidden rows move up whole.
#[test]
fn matrix_delete_rows_from_selection_keeps_filter_hidden_rows() {
    let mut s = filtered_board();
    let before = hidden_row_sigs(&s, 6, None);
    select(&mut s, "2:13");
    run(&mut s, "home.deleteRows", json!({}));
    assert_eq!(value(&s, "B2"), Value::Number(3.0), "sanity: the first hidden row moved up whole into row 2");
    assert_hidden_rows_moved_whole(before, hidden_row_sigs(&s, 6, None), "home.deleteRows (selection)");
}

/// Selection-sourced (the ribbon gesture). Whole-line exemption: deleting the whole
/// column destroys the hidden rows' B cells too — that is Excel whole-column semantics;
/// the rest of each hidden row shifts left whole.
#[test]
fn matrix_delete_columns_from_selection_keeps_filter_hidden_rows() {
    let mut s = filtered_board();
    let before = hidden_row_sigs(&s, 6, Some(1));
    select(&mut s, "B2:B13");
    run(&mut s, "home.deleteColumns", json!({}));
    assert_ne!(value(&s, "B2"), Value::Number(2.0), "sanity: column C moved into B on a visible row");
    assert_hidden_rows_moved_whole(before, hidden_row_sigs(&s, 5, None), "home.deleteColumns (selection)");
}

// ------------------------------------------------------------------ insert cells / rows / columns

#[test]
fn matrix_insert_cells_shift_down_refuses_to_cross_filter_hidden_rows() {
    let mut s = filtered_board();
    let before = snapshot_hidden(&s);
    let err = s.execute("home.insertCells", json!({"range": "B2:B13", "shift": "down"})).expect_err("shift down over hidden rows");
    assert!(format!("{err:?}").contains("filter"), "home.insertCells shift=down: the refusal names the filter: {err:?}");
    assert_hidden_unchanged(&s, &before, "home.insertCells shift=down");
}

#[test]
fn matrix_insert_cells_shift_right_keeps_filter_hidden_rows() {
    let mut s = filtered_board();
    let before = snapshot_hidden(&s);
    run(&mut s, "home.insertCells", json!({"range": "B2:B13", "shift": "right"}));
    assert_hidden_unchanged(&s, &before, "home.insertCells shift=right");
}

/// Whole-line exemption (Excel whole-row semantics): `shift=row` inserts whole rows, so
/// the filter-hidden rows move down whole — coordinates change, contents do not.
#[test]
fn matrix_insert_cells_shift_row_keeps_filter_hidden_rows() {
    let mut s = filtered_board();
    let before = hidden_row_sigs(&s, 6, None);
    run(&mut s, "home.insertCells", json!({"range": "B2:B13", "shift": "row"}));
    assert_eq!(value(&s, "B14"), Value::Number(2.0), "sanity: the old row 2 moved whole down to row 14");
    assert_hidden_rows_moved_whole(before, hidden_row_sigs(&s, 6, None), "home.insertCells shift=row");
}

/// Whole-line exemption (Excel whole-column semantics): `shift=column` inserts a whole
/// column, so each hidden row gains the blank column and shifts right whole.
#[test]
fn matrix_insert_cells_shift_column_keeps_filter_hidden_rows() {
    let mut s = filtered_board();
    let before = hidden_row_sigs(&s, 6, None);
    run(&mut s, "home.insertCells", json!({"range": "B2:B13", "shift": "column"}));
    assert_eq!(value(&s, "B2"), Value::Empty, "sanity: the inserted column is blank on a visible row");
    assert_eq!(value(&s, "C2"), Value::Number(2.0), "sanity: column B moved right whole");
    assert_hidden_rows_moved_whole(before, hidden_row_sigs(&s, 7, Some(1)), "home.insertCells shift=column");
}

/// Selection-sourced (the ribbon gesture). Whole-line exemption (Excel whole-row
/// semantics): the filter-hidden rows move down whole.
#[test]
fn matrix_insert_rows_from_selection_keeps_filter_hidden_rows() {
    let mut s = filtered_board();
    let before = hidden_row_sigs(&s, 6, None);
    select(&mut s, "2:2");
    run(&mut s, "home.insertRows", json!({}));
    assert_eq!(value(&s, "B3"), Value::Number(2.0), "sanity: the old row 2 moved whole down to row 3");
    assert_hidden_rows_moved_whole(before, hidden_row_sigs(&s, 6, None), "home.insertRows (selection)");
}

/// Selection-sourced (the ribbon gesture). Whole-line exemption (Excel whole-column
/// semantics): each hidden row gains the blank column and shifts right whole.
#[test]
fn matrix_insert_columns_from_selection_keeps_filter_hidden_rows() {
    let mut s = filtered_board();
    let before = hidden_row_sigs(&s, 6, None);
    select(&mut s, "B2:B13");
    run(&mut s, "home.insertColumns", json!({}));
    assert_eq!(value(&s, "B2"), Value::Empty, "sanity: the inserted column is blank on a visible row");
    assert_eq!(value(&s, "C2"), Value::Number(2.0), "sanity: column B moved right whole");
    assert_hidden_rows_moved_whole(before, hidden_row_sigs(&s, 7, Some(1)), "home.insertColumns (selection)");
}

/// Insert Copied Cells runs its insert step first, and that step (`home.insertCells
/// shift=down`) refuses to push cells through filter-hidden rows — the same refusal as
/// `home.deleteCells shift=up` — so the paste step never runs and nothing is inserted.
#[test]
fn matrix_insert_copied_cells_shift_down_keeps_filter_hidden_rows() {
    let mut s = filtered_board();
    source_col(&mut s, [100.0, 200.0, 300.0]);
    let before = snapshot_hidden(&s);
    let err = s.execute("home.insertCopiedCells", json!({"at": "B2", "shift": "down"})).expect_err("insert copied cells down over hidden rows");
    assert!(format!("{err:?}").contains("filter"), "home.insertCopiedCells shift=down: the refusal names the filter: {err:?}");
    assert_eq!(value(&s, "B2"), Value::Number(2.0), "sanity: nothing was inserted");
    assert_hidden_unchanged(&s, &before, "home.insertCopiedCells shift=down");
}

#[test]
fn matrix_insert_copied_cells_shift_right_keeps_filter_hidden_rows() {
    let mut s = filtered_board();
    source_col(&mut s, [100.0, 200.0, 300.0]);
    let before = snapshot_hidden(&s);
    run(&mut s, "home.insertCopiedCells", json!({"at": "B2", "shift": "right"}));
    assert_eq!(value(&s, "B2"), Value::Number(100.0), "sanity: the copied value landed on the first visible row");
    assert_hidden_unchanged(&s, &before, "home.insertCopiedCells shift=right");
}

// ------------------------------------------------------------------ copy / cut / paste

#[test]
fn matrix_copy_paste_below_body_keeps_filter_hidden_rows() {
    let mut s = filtered_board();
    let before = snapshot_hidden(&s);
    select(&mut s, "A2:C13");
    run(&mut s, "edit.copy", json!({}));
    run(&mut s, "edit.paste", json!({"at": "A15"}));
    assert_eq!(value(&s, "B15"), Value::Number(2.0), "sanity: the first visible row pasted below the body");
    assert_eq!(value(&s, "B16"), Value::Number(4.0), "sanity: packed rows are the visible rows only");
    assert_hidden_unchanged(&s, &before, "edit.copy+edit.paste");
}

#[test]
fn matrix_cut_paste_below_body_keeps_filter_hidden_rows() {
    let mut s = filtered_board();
    let before = snapshot_hidden(&s);
    select(&mut s, "A2:C13");
    run(&mut s, "edit.cut", json!({}));
    run(&mut s, "edit.paste", json!({"at": "A15"}));
    assert_eq!(value(&s, "B15"), Value::Number(2.0), "sanity: the first visible row moved below the body");
    assert_eq!(value(&s, "B2"), Value::Empty, "sanity: a visible source row was taken by the cut");
    assert_hidden_unchanged(&s, &before, "edit.cut+edit.paste");
}

#[test]
fn matrix_paste_special_values_into_filtered_area_keeps_hidden_rows() {
    let mut s = filtered_board();
    source_col(&mut s, [100.0, 200.0, 300.0]);
    let before = snapshot_hidden(&s);
    run(&mut s, "edit.pasteSpecial", json!({"what": "values", "at": "B2"}));
    assert_eq!(value(&s, "B6"), Value::Number(300.0), "sanity: the third value landed on the third writable row");
    assert_hidden_unchanged(&s, &before, "edit.pasteSpecial what=values");
}

#[test]
fn matrix_paste_special_formats_into_filtered_area_keeps_hidden_rows() {
    let mut s = filtered_board();
    s.execute("range.setValues", json!({"range": "F15", "values": [[100], [200], [300]]})).expect("source values");
    s.execute("home.italic", json!({"range": "F15:F17"})).expect("italic source");
    select(&mut s, "F15:F17");
    run(&mut s, "edit.copy", json!({}));
    let before = snapshot_hidden(&s);
    let src_style = style_of(&s, "F15");
    run(&mut s, "edit.pasteSpecial", json!({"what": "formats", "at": "B2"}));
    assert_eq!(style_of(&s, "B2"), src_style, "sanity: a visible row took the source format");
    assert_hidden_unchanged(&s, &before, "edit.pasteSpecial what=formats");
}

#[test]
fn matrix_paste_special_formulas_into_filtered_area_keeps_hidden_rows() {
    let mut s = filtered_board();
    s.execute("cell.set", json!({"cell": "F15", "input": "=1000+2"})).expect("source formula 1");
    s.execute("cell.set", json!({"cell": "F16", "input": "=1000+4"})).expect("source formula 2");
    s.execute("cell.set", json!({"cell": "F17", "input": "=1000+6"})).expect("source formula 3");
    select(&mut s, "F15:F17");
    run(&mut s, "edit.copy", json!({}));
    let before = snapshot_hidden(&s);
    run(&mut s, "edit.pasteSpecial", json!({"what": "formulasAndNumberFormats", "at": "B2"}));
    assert_eq!(value(&s, "B2"), Value::Number(1002.0), "sanity: the first formula landed on the first visible row");
    assert_hidden_unchanged(&s, &before, "edit.pasteSpecial what=formulasAndNumberFormats");
}

/// Control: a hand-hidden destination row is written like a visible one (it consumes a
/// source row), while filter-hidden rows are skipped.
#[test]
fn control_paste_into_filtered_area_writes_the_hand_hidden_row() {
    let mut s = filtered_board();
    source_col(&mut s, [100.0, 200.0, 300.0]);
    let before = snapshot_hidden(&s);
    run(&mut s, "edit.pasteSpecial", json!({"what": "values", "at": "B2"}));
    assert_eq!(value(&s, "B4"), Value::Number(200.0), "a hand-hidden destination row is written like a visible row");
    assert_hidden_unchanged(&s, &before, "edit.pasteSpecial what=values (control)");
}

// ------------------------------------------------------------------ sort

#[test]
fn matrix_sort_ascending_is_refused_and_keeps_hidden_rows() {
    let mut s = filtered_board();
    let before = snapshot_hidden(&s);
    let res = s.execute("data.sortAscending", json!({"range": "A1:C13", "column": "A"}));
    assert!(res.is_err(), "data.sortAscending under a filter must be refused, got {res:?}");
    assert_hidden_unchanged(&s, &before, "data.sortAscending");
}

#[test]
fn matrix_sort_descending_is_refused_and_keeps_hidden_rows() {
    let mut s = filtered_board();
    let before = snapshot_hidden(&s);
    let res = s.execute("data.sortDescending", json!({"range": "A1:C13", "column": "A"}));
    assert!(res.is_err(), "data.sortDescending under a filter must be refused, got {res:?}");
    assert_hidden_unchanged(&s, &before, "data.sortDescending");
}

// ------------------------------------------------------------------ fill

#[test]
fn matrix_fill_down_skips_filter_hidden_rows() {
    let mut s = filtered_board();
    s.execute("cell.set", json!({"cell": "B2", "input": "999"})).expect("fill seed");
    let before = snapshot_hidden(&s);
    select(&mut s, "B2:B13");
    run(&mut s, "edit.fillDown", json!({}));
    assert_eq!(value(&s, "B4"), Value::Number(999.0), "sanity: a visible row was filled down");
    assert_hidden_unchanged(&s, &before, "edit.fillDown");
}

#[test]
fn matrix_fill_up_skips_filter_hidden_rows() {
    let mut s = filtered_board();
    s.execute("cell.set", json!({"cell": "B12", "input": "888"})).expect("fill seed");
    let before = snapshot_hidden(&s);
    // The selection ends on the visible row 12: Fill Up copies its bottom row upward. (Ending
    // on a filter-hidden row copies nothing at all — see the donor-row tests below.)
    select(&mut s, "B2:B12");
    run(&mut s, "edit.fillUp", json!({}));
    assert_eq!(value(&s, "B10"), Value::Number(888.0), "sanity: a visible row was filled up");
    assert_hidden_unchanged(&s, &before, "edit.fillUp");
}

/// Donor-row guard: when the row Fill Down copies from is itself filter-hidden, nothing is
/// filled — the hidden donor's cells must not surface on the visible rows below it.
#[test]
fn matrix_fill_down_from_a_filter_hidden_source_row_fills_nothing() {
    let mut s = filtered_board();
    let before = snapshot_hidden(&s);
    select(&mut s, "B3:B13");
    run(&mut s, "edit.fillDown", json!({}));
    assert_eq!(value(&s, "B4"), Value::Number(4.0), "a visible row keeps its own value when the donor row is filter-hidden");
    assert_hidden_unchanged(&s, &before, "edit.fillDown from a filter-hidden source row");
}

/// Donor-row guard, upward twin: Fill Up ending on a filter-hidden row copies nothing.
#[test]
fn matrix_fill_up_from_a_filter_hidden_source_row_fills_nothing() {
    let mut s = filtered_board();
    let before = snapshot_hidden(&s);
    select(&mut s, "B2:B13");
    run(&mut s, "edit.fillUp", json!({}));
    assert_eq!(value(&s, "B12"), Value::Number(12.0), "a visible row keeps its own value when the donor row is filter-hidden");
    assert_hidden_unchanged(&s, &before, "edit.fillUp from a filter-hidden source row");
}

/// Multi-row source pattern: the pattern is made of the source rows no filter hides
/// (the packing paste uses), so the filter-hidden middle row (B3, still holding the
/// board's 3) never donates to the visible targets, while the hand-hidden B4 still
/// does. Targets below B2:B4 cycle the visible pattern [200, 400] only.
#[test]
fn matrix_autofill_multi_row_source_cycles_visible_rows_only() {
    let mut s = filtered_board();
    s.execute("cell.set", json!({"cell": "B2", "input": "200"})).expect("visible seed");
    s.execute("cell.set", json!({"cell": "B4", "input": "400"})).expect("hand-hidden seed");
    let before = snapshot_hidden(&s);
    run(&mut s, "edit.autoFill", json!({"source": "B2:B4", "target": "B2:B12", "mode": "copy"}));
    assert_eq!(value(&s, "B6"), Value::Number(200.0), "first visible target takes the first visible source row");
    assert_eq!(value(&s, "B8"), Value::Number(400.0), "the filter-hidden middle row (3) must not leak into the cycle");
    assert_eq!(value(&s, "B10"), Value::Number(200.0), "the visible pattern repeats");
    assert_eq!(value(&s, "B12"), Value::Number(400.0), "the hand-hidden source row still cycles");
    assert_hidden_unchanged(&s, &before, "edit.autoFill multi-row source");
}

/// A multi-row source whose rows a filter hides whole has an empty visible pattern
/// and fills nothing (three consecutive hidden rows between two visible ones).
#[test]
fn matrix_autofill_all_filter_hidden_multi_row_source_fills_nothing() {
    let mut s = Session::new();
    s.new_workbook();
    s.execute(
        "range.setValues",
        json!({"range": "A1", "values": [
            ["状态", "值"], ["成功", 10], ["失败", 20], ["失败", 30], ["失败", 40], ["成功", 50], ["成功", 60], ["成功", 70],
        ]}),
    )
    .expect("board");
    s.execute("data.filter", json!({"range": "A1:B8"})).expect("filter");
    s.execute("data.filterBy", json!({"column": "A", "values": ["成功"]})).expect("filter by");
    let before = snapshot_hidden(&s);
    run(&mut s, "edit.autoFill", json!({"source": "B3:B5", "target": "B3:B8", "mode": "copy"}));
    assert_eq!(value(&s, "B6"), Value::Number(50.0), "a visible row keeps its own value when the whole source is filter-hidden");
    assert_eq!(value(&s, "B7"), Value::Number(60.0), "a visible row keeps its own value when the whole source is filter-hidden");
    assert_eq!(value(&s, "B8"), Value::Number(70.0), "a visible row keeps its own value when the whole source is filter-hidden");
    assert_hidden_unchanged(&s, &before, "edit.autoFill all-hidden multi-row source");
}

#[test]
fn matrix_fill_right_skips_filter_hidden_rows() {
    let mut s = filtered_board();
    let before = snapshot_hidden(&s);
    select(&mut s, "A2:C13");
    run(&mut s, "edit.fillRight", json!({}));
    assert_eq!(value(&s, "C2"), Value::Text("成功".into()), "sanity: column A filled right over a visible row");
    assert_hidden_unchanged(&s, &before, "edit.fillRight");
}

#[test]
fn matrix_fill_left_skips_filter_hidden_rows() {
    let mut s = filtered_board();
    let before = snapshot_hidden(&s);
    select(&mut s, "A2:C13");
    run(&mut s, "edit.fillLeft", json!({}));
    assert_ne!(value(&s, "B2"), Value::Number(2.0), "sanity: column C filled left over a visible row");
    assert_hidden_unchanged(&s, &before, "edit.fillLeft");
}

#[test]
fn matrix_fill_series_columns_skips_filter_hidden_rows() {
    let mut s = filtered_board();
    s.execute("cell.set", json!({"cell": "B2", "input": "100"})).expect("series seed");
    let before = snapshot_hidden(&s);
    run(&mut s, "edit.fillSeries", json!({"range": "B2:B13", "direction": "columns", "type": "linear", "step": 1}));
    assert_eq!(value(&s, "B4"), Value::Number(101.0), "sanity: steps count written cells only");
    assert_hidden_unchanged(&s, &before, "edit.fillSeries direction=columns");
}

#[test]
fn matrix_fill_series_rows_skips_filter_hidden_rows() {
    let mut s = filtered_board();
    let before = snapshot_hidden(&s);
    run(&mut s, "edit.fillSeries", json!({"range": "B2:D13", "direction": "rows", "type": "linear", "step": 1}));
    assert_eq!(value(&s, "C2"), Value::Number(3.0), "sanity: a visible lane took the next step");
    assert_hidden_unchanged(&s, &before, "edit.fillSeries direction=rows");
}

/// Flash Fill needs name-shaped data, so it gets its own board (the `fill_filtered.rs`
/// shape): a blank spacer row keeps the learned region clear of the header, the example
/// sits on the first visible data row, and the two filter-hidden rows must stay blank.
#[test]
fn matrix_flash_fill_skips_filter_hidden_rows() {
    let mut s = Session::new();
    s.new_workbook();
    s.execute(
        "range.setValues",
        json!({"range": "A1", "values": [
            ["状态", "姓名", "名"],
            [null, null, null],
            ["成功", "John Smith", null],
            ["失败", "Ann Kim", null],
            ["成功", "Bob Lee", null],
            ["失败", "Amy Fox", null],
            ["成功", "Tom Ray", null],
        ]}),
    )
    .expect("names");
    s.execute("data.filter", json!({"range": "A1:C7"})).expect("filter");
    s.execute("data.filterBy", json!({"column": "A", "values": ["成功"]})).expect("filter by");
    s.execute("cell.set", json!({"cell": "C3", "input": "John"})).expect("example");
    let before = snapshot_hidden(&s);
    s.execute("selection.set", json!({"cell": "C3"})).expect("selection");
    run(&mut s, "edit.flashFill", json!({}));
    assert_eq!(value(&s, "C5"), Value::Text("Bob".into()), "sanity: a visible row was flash-filled");
    assert_hidden_unchanged(&s, &before, "edit.flashFill");
}

// ------------------------------------------------------------------ format painter

#[test]
fn matrix_format_painter_skips_filter_hidden_rows() {
    let mut s = filtered_board();
    s.execute("home.italic", json!({"range": "F15"})).expect("italic source cell");
    let before = snapshot_hidden(&s);
    s.execute("selection.set", json!({"cell": "F15"})).expect("source selection");
    run(&mut s, "edit.formatPainter", json!({}));
    run(&mut s, "edit.formatPainter", json!({"apply": "B2:B13"}));
    assert_eq!(style_of(&s, "B2"), style_of(&s, "F15"), "sanity: a visible row took the picked-up format");
    assert_hidden_unchanged(&s, &before, "edit.formatPainter");
}

/// Whole-column format painter, cell level: the column band itself takes the
/// picked-up format — Excel whole-column semantics, since the single column entry
/// covers every row and cannot spare the hidden ones — but the per-cell styles
/// stored on filter-hidden rows must not move (the branch packs visible
/// destination rows and skips the rest cell by cell, the ordinary branch's rule).
/// So this asserts stored cell-level style ids only, and pins the band change
/// separately as the exempt part.
#[test]
fn matrix_format_painter_whole_column_keeps_hidden_cell_styles() {
    let mut s = filtered_board();
    s.execute("home.italic", json!({"range": "F15"})).expect("italic source cell");
    let cell_style = |s: &Session, cell: &str| {
        s.doc().expect("document").wb.active().expect("sheet").cells.style(CellRef::parse(cell).expect("cell ref")).map(|st| st.0)
    };
    let src_style = cell_style(&s, "F15").expect("the source cell carries a stored style");
    let hidden_rows = ["B3", "B5", "B7", "B9", "B11", "B13"];
    let before: Vec<Option<u32>> = hidden_rows.iter().map(|c| cell_style(&s, c)).collect();
    s.execute("selection.set", json!({"cell": "F15"})).expect("source selection");
    run(&mut s, "edit.formatPainter", json!({}));
    run(&mut s, "edit.formatPainter", json!({"apply": "B:B"}));
    assert_eq!(cell_style(&s, "B2"), Some(src_style), "sanity: a visible row took the picked-up format");
    for (cell, old) in hidden_rows.iter().zip(&before) {
        assert_eq!(&cell_style(&s, cell), old, "{cell}: filter-hidden row's stored cell style must not move");
    }
    let sh = s.doc().expect("document").wb.active().expect("sheet");
    assert_eq!(
        sh.cols.get(&1).and_then(|i| i.style).map(|st| st.0),
        Some(src_style),
        "the column band takes the format whole (Excel whole-column semantics; exempt above)"
    );
}
