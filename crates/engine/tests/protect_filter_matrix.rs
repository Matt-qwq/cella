//! Operation × (sheet protection × AutoFilter) cross patrol matrix.
//!
//! The two predecessor boards stacked on one sheet: `protected_matrix.rs`
//! (whole-sheet protection, every tick box off, one unlocked column) crossed
//! with `filter_matrix.rs` (an AutoFilter hiding part of the rows). The board
//! here is three columns — A 值 (locked, bold), B 公式 (locked, `=A<row>*10`),
//! C 状态 (the unlocked column *and* the filter column) — filtered to the
//! 成功 rows, so Excel rows 3/5/7 are filter-hidden. Every hidden row carries
//! both quadrants at once: locked A/B cells (invariant 1 + 2) and unlocked C
//! cells (invariant 2 alone). The filter is applied before protecting: with
//! the `autofilter` tick off a protected sheet refuses to *change* a filter,
//! but a filter applied beforehand stays in effect under protection, which is
//! the stacked context under patrol. Each case gets its own fixture.
//!
//! Dual invariant, both checked on every case, coordinate by coordinate over
//! rows 1..18 × columns A..E (value + formula text + style id, classified by
//! the cell's pre-command lock and filter-hidden state):
//! 1. a locked cell's contents and style are unchanged;
//! 2. a filter-hidden row's cells are unchanged — locked or not;
//! 3. the only legal shapes are whole refusal (`Err`, every snapshotted cell
//!    unchanged) or a partial execution that wrote unlocked *and* visible
//!    cells only.
//!
//! Where a predecessor already pins a whole refusal (a tick-gated action with
//! its tick off, a shift that would cross hidden rows), the case pins it here
//! too (`assert_refused_whole_dual`); an `Ok` there is a finding, and the
//! failure message lists the locked-side and hidden-side diffs separately so
//! a double bypass (both invariants broken) reads differently from a
//! single-side bypass.

use cella_engine::Session;
use cella_engine::core::{CellRef, Value};
use serde_json::{Value as Json, json};

// ------------------------------------------------------------------ fixture

/// The stacked board (Excel coords): row 1 headers; A = 值 (locked, bold),
/// B = 公式 (locked), C = 状态 (unlocked before protecting, the造法 of
/// `tests::protected`). Rows 2..7 alternate 成功/失败 in C; the filter keeps
/// 成功, hiding rows 3/5/7 (locked A/B cells + unlocked C cells). A values are
/// unsorted so a sort has something to move. `extra` is the protectSheet tick
/// overlay; the default (`{}`) leaves every tick box off.
fn board(extra: Json) -> Session {
    let mut s = Session::new();
    s.new_workbook();
    let rows = vec![
        json!(["值", "公式", "状态"]),
        json!([30, "=A2*10", "成功"]),
        json!([10, "=A3*10", "失败"]),
        json!([60, "=A4*10", "成功"]),
        json!([20, "=A5*10", "失败"]),
        json!([50, "=A6*10", "成功"]),
        json!([40, "=A7*10", "失败"]),
    ];
    s.execute("range.setValues", json!({"range": "A1", "values": rows})).expect("board");
    s.execute("home.bold", json!({"range": "A2:A7"})).expect("bold locked column");
    s.execute("home.bold", json!({"range": "C2"})).expect("bold fill source");
    // Past the data rows too: paste/cut targets below the body must be unlocked
    // for those operations to be unlocked-only.
    s.execute("home.lockCell", json!({"range": "C1:C20", "on": false})).expect("unlock column C");
    s.execute("data.filter", json!({"range": "A1:C7"})).expect("filter on third column");
    s.execute("data.filterBy", json!({"column": "C", "values": ["成功"]})).expect("filter to 成功");
    s.execute("review.protectSheet", extra).expect("protect sheet (all ticks off unless overlaid)");
    // The stacked context actually holds: protected, rows 3/5/7 filter-hidden,
    // A/B locked and C unlocked on both visible and hidden rows.
    let d = s.doc().expect("document");
    let sh = d.wb.active().expect("sheet");
    assert!(sh.protection.is_some(), "fixture sheet is protected");
    for r in [2u32, 4, 6] {
        assert!(sh.is_row_filtered(r), "Excel row {} is hidden by the filter", r + 1);
    }
    for r in [0u32, 1, 3, 5] {
        assert!(!sh.is_row_filtered(r), "Excel row {} stays visible", r + 1);
    }
    let locked = |r: u32, c: u32| d.wb.styles.get(sh.style_id(CellRef::new(r, c))).protection.locked;
    assert!(locked(2, 0) && locked(2, 1), "A3/B3 locked on a hidden row (锁定筛选隐藏行)");
    assert!(!locked(2, 2), "C3 unlocked on a hidden row (解锁筛选隐藏行)");
    assert!(locked(1, 0) && !locked(1, 2), "row 2: A locked, C unlocked, visible");
    s
}

// ------------------------------------------------------------------ snapshot

#[derive(Clone, Debug)]
struct CellSnap {
    a1: String,
    value: Value,
    formula: Option<String>,
    style: String,
    locked: bool,
    filtered: bool,
}

struct Snapshot {
    coords: Vec<(u32, u32)>,
    cells: Vec<CellSnap>,
}

fn snap_cell(s: &Session, at: CellRef) -> CellSnap {
    let d = s.doc().expect("document");
    let sh = d.wb.active().expect("sheet");
    let cell = sh.cell(at);
    CellSnap {
        a1: at.a1(),
        value: sh.value(at),
        formula: cell.as_ref().and_then(|c| c.formula.as_ref()).and_then(|f| f.text_at(at)),
        style: sh.style_id(at).0.to_string(),
        locked: d.wb.styles.get(sh.style_id(at)).protection.locked,
        filtered: sh.is_row_filtered(at.row),
    }
}

/// Rows 1..18 × columns A..E: the board plus margin below/right, so a shift or
/// a paste below the body (cut target at C15) stays in frame.
fn snapshot(s: &Session) -> Snapshot {
    let mut coords = Vec::new();
    for r in 0..18u32 {
        for c in 0..5u32 {
            coords.push((r, c));
        }
    }
    let cells = coords.iter().map(|&(r, c)| snap_cell(s, CellRef::new(r, c))).collect();
    Snapshot { coords, cells }
}

/// Changed cells (value/formula/style) split by the pre-command classification:
/// `locked` = invariant 1 broken, `hidden` = invariant 2 broken, `illegal` =
/// either (a changed cell that is neither locked nor hidden is the only legal
/// write: unlocked + visible), `any` = every change, for the refusal shape.
struct Classified {
    locked: Vec<String>,
    hidden: Vec<String>,
    illegal: Vec<String>,
    any: Vec<String>,
}

fn classify(s: &Session, before: &Snapshot) -> Classified {
    let mut out = Classified { locked: Vec::new(), hidden: Vec::new(), illegal: Vec::new(), any: Vec::new() };
    for ((r, c), old) in before.coords.iter().zip(&before.cells) {
        let now = snap_cell(s, CellRef::new(*r, *c));
        if now.value == old.value && now.formula == old.formula && now.style == old.style {
            continue;
        }
        let desc = format!(
            "{} value {:?} -> {:?}, formula {:?} -> {:?}, style {} -> {} (locked={}, filtered={})",
            old.a1, old.value, now.value, old.formula, now.formula, old.style, now.style, old.locked, old.filtered
        );
        out.any.push(desc.clone());
        if old.locked {
            out.locked.push(desc.clone());
        }
        if old.filtered {
            out.hidden.push(desc.clone());
        }
        if old.locked || old.filtered {
            out.illegal.push(desc);
        }
    }
    out
}

fn val(s: &Session, a1: &str) -> Value {
    s.doc().expect("document").wb.active().expect("sheet").value(CellRef::parse(a1).expect("cell ref"))
}

fn style_of(s: &Session, a1: &str) -> String {
    s.doc().expect("document").wb.active().expect("sheet").style_id(CellRef::parse(a1).expect("cell ref")).0.to_string()
}

// ------------------------------------------------------------------ outcome assertions

fn run(s: &mut Session, id: &str, params: Json) -> Result<Json, String> {
    s.execute(id, params).map_err(|e| e.to_string())
}

/// The two legal shapes for a command whose range holds locked and/or
/// filter-hidden cells: whole refusal (nothing in frame changed), or partial
/// execution that wrote unlocked-and-visible cells only.
fn assert_legal_dual(s: &Session, before: &Snapshot, result: &Result<Json, String>, label: &str) {
    let c = classify(s, before);
    match result {
        Ok(_) => assert!(
            c.illegal.is_empty(),
            "{label}: command reported success but wrote outside unlocked+visible cells \
             (locked_changed=[{}]; hidden_changed=[{}])",
            c.locked.join("; "),
            c.hidden.join("; ")
        ),
        Err(e) => {
            assert!(c.any.is_empty(), "{label}: command refused ({e}) but cells changed (partial write before refusal): [{}]", c.any.join("; "))
        }
    }
}

/// The command must refuse whole: a tick-gated action with its tick off, or a
/// shift that would cross filter-hidden rows. `Ok` is a finding even if the
/// writes happened to land on unlocked cells, because the guard, not luck,
/// is what must stop it.
fn assert_refused_whole_dual(s: &Session, before: &Snapshot, result: &Result<Json, String>, label: &str) {
    let c = classify(s, before);
    match result {
        Err(_) => assert!(c.any.is_empty(), "{label}: command refused but cells changed (partial write before refusal): [{}]", c.any.join("; ")),
        Ok(v) => panic!(
            "{label}: expected whole refusal, command reported success ({v}) \
             (locked_changed=[{}]; hidden_changed=[{}])",
            c.locked.join("; "),
            c.hidden.join("; ")
        ),
    }
}

/// An operation on unlocked-and-visible targets only must execute, writing
/// nothing locked or hidden.
fn assert_ok_dual(s: &Session, before: &Snapshot, result: &Result<Json, String>, label: &str) {
    let c = classify(s, before);
    match result {
        Ok(_) => assert!(
            c.illegal.is_empty(),
            "{label}: command succeeded but wrote outside unlocked+visible cells \
             (locked_changed=[{}]; hidden_changed=[{}])",
            c.locked.join("; "),
            c.hidden.join("; ")
        ),
        Err(e) => panic!("{label}: unlocked+visible-only command refused (误拒): {e}; changed=[{}]", c.any.join("; ")),
    }
}

fn select(s: &mut Session, range: &str) {
    s.execute("selection.set", json!({"range": range})).expect("selection.set");
}

// ------------------------------------------------------------------ clear family

#[test]
fn cross_clear_contents_selection_includes_locked_hidden_legal() {
    let mut s = board(json!({}));
    let before = snapshot(&s);
    // A2:C7 holds locked visible + locked hidden (3/5/7) rows and unlocked
    // visible + unlocked hidden C cells: filter-hidden must survive (inv. 2)
    // and locked must survive (inv. 1), whichever shape the command takes.
    let r = run(&mut s, "edit.clearContents", json!({"range": "A2:C7"}));
    assert_legal_dual(&s, &before, &r, "edit.clearContents A2:C7 (selection incl. locked hidden rows 3/5/7)");
}

#[test]
fn cross_clear_formats_selection_includes_locked_hidden_legal() {
    let mut s = board(json!({}));
    let before = snapshot(&s);
    // Same span: bold A (locked) and bold C2 styles are the format-only writes
    // at stake; formatCells tick is off, so locked styles are guarded too.
    let r = run(&mut s, "edit.clearFormats", json!({"range": "A2:C7"}));
    assert_legal_dual(&s, &before, &r, "edit.clearFormats A2:C7 (selection incl. locked hidden rows 3/5/7, formatCells tick off)");
}

// ------------------------------------------------------------------ delete cells

#[test]
fn cross_delete_cells_shift_up_refused() {
    let mut s = board(json!({}));
    let before = snapshot(&s);
    // Shifting A2:A7 up would pull locked hidden A3 into A2 and hidden rows
    // into visible coordinates: the filter guard refuses crossing hidden
    // rows outright (filter_matrix precedent), protection agrees.
    let r = run(&mut s, "home.deleteCells", json!({"range": "A2:A7", "shift": "up"}));
    assert_refused_whole_dual(&s, &before, &r, "home.deleteCells A2:A7 shift=up (crosses locked hidden rows 3/5/7)");
}

#[test]
fn cross_delete_cells_shift_left_legal() {
    let mut s = board(json!({}));
    let before = snapshot(&s);
    // B2:C7 shift=left writes B (locked) from C (unlocked): legal only as a
    // whole refusal, never as a write into locked or hidden cells.
    let r = run(&mut s, "home.deleteCells", json!({"range": "B2:C7", "shift": "left"}));
    assert_legal_dual(&s, &before, &r, "home.deleteCells B2:C7 shift=left (locked dest B, hidden rows in range)");
}

// ------------------------------------------------------------------ delete rows (selection form)

#[test]
fn cross_delete_rows_selection_including_hidden_refused() {
    let mut s = board(json!({}));
    select(&mut s, "2:7");
    let before = snapshot(&s);
    // Selection-sourced deleteRows (the ribbon gesture) with filter-hidden
    // rows inside the selection; the deleteRows tick is off, so the whole
    // action refuses (protected_matrix precedent) before any row moves.
    let r = run(&mut s, "home.deleteRows", json!({}));
    assert_refused_whole_dual(&s, &before, &r, "home.deleteRows (selection 2:7 incl. filter-hidden rows 3/5/7, deleteRows tick off)");
}

// ------------------------------------------------------------------ copy / cut + paste

#[test]
fn cross_copy_paste_to_locked_hidden_legal() {
    let mut s = board(json!({}));
    s.execute("edit.copy", json!({"range": "C2"})).expect("copy ordinary visible source C2");
    let before = snapshot(&s);
    // Destination A3 is locked *and* filter-hidden: both invariants guard the
    // same cell, so the only legal shapes are refusal or no write to A3.
    let r = run(&mut s, "edit.paste", json!({"at": "A3"}));
    assert_legal_dual(&s, &before, &r, "edit.paste at A3 (dest locked+hidden, source C2 visible unlocked)");
}

#[test]
fn cross_cut_paste_source_includes_unlocked_hidden_ok() {
    let mut s = board(json!({}));
    select(&mut s, "C2:C7");
    s.execute("edit.cut", json!({})).expect("cut unlocked column incl. hidden rows 3/5/7");
    let before = snapshot(&s);
    // Visible source rows pack to C15:C17; hidden C3/C5/C7 (unlocked but
    // filter-hidden) must be neither taken by the cut nor written, and the
    // locked columns must not move (inv. 1 + 2 on the source side).
    let r = run(&mut s, "edit.paste", json!({"at": "C15"}));
    assert_ok_dual(&s, &before, &r, "edit.cut C2:C7 + edit.paste at C15 (source incl. unlocked hidden rows 3/5/7)");
    assert_eq!(val(&s, "C15"), Value::Text("成功".into()), "sanity: first visible source row pasted at C15");
    assert_eq!(val(&s, "C16"), Value::Text("成功".into()), "sanity: packed rows are the visible rows only");
    assert_eq!(val(&s, "C2"), Value::Empty, "sanity: a visible source row was taken by the cut");
    assert_eq!(val(&s, "C3"), Value::Text("失败".into()), "sanity: the unlocked hidden source row was not taken");
    assert_eq!(val(&s, "C5"), Value::Text("失败".into()), "sanity: the second unlocked hidden source row stayed");
}

// ------------------------------------------------------------------ sort

#[test]
fn cross_sort_ascending_double_guard_refused() {
    let mut s = board(json!({}));
    let before = snapshot(&s);
    // Protection alone refuses (sort tick off, locked range); the filter
    // alone refuses (sorting under an AutoFilter). Stacked, sorting A1:C7
    // must still refuse whole — neither guard may be bypassed by the other
    // context being present.
    let r = run(&mut s, "data.sortAscending", json!({"range": "A1:C7", "column": "A"}));
    assert_refused_whole_dual(&s, &before, &r, "data.sortAscending A1:C7 column A (sort tick off + active filter, double guard)");
}

// ------------------------------------------------------------------ fill family

#[test]
fn cross_fill_down_through_locked_hidden_ok() {
    let mut s = board(json!({}));
    let src_style = style_of(&s, "C2");
    let before = snapshot(&s);
    // Fill down the unlocked column C2:C7 passes through hidden rows 3/5/7,
    // whose C cells are unlocked-hidden (inv. 2) and whose A/B cells are
    // locked-hidden (inv. 1 + 2): visible C targets take the fill, hidden
    // rows keep their 失败 values.
    let r = run(&mut s, "edit.fillDown", json!({"range": "C2:C7"}));
    assert_ok_dual(&s, &before, &r, "edit.fillDown C2:C7 (through locked hidden rows 3/5/7)");
    assert_eq!(style_of(&s, "C4"), src_style, "sanity: a visible row below a hidden row took the fill (bold source style)");
    assert_eq!(val(&s, "C3"), Value::Text("失败".into()), "sanity: the hidden row the fill crossed kept its value");
}

#[test]
fn cross_fill_right_target_includes_locked_legal() {
    let mut s = board(json!({}));
    let before = snapshot(&s);
    // Fill right A2:C2 writes B2 (locked) from A2: legal only as a whole
    // refusal, or as a write that lands solely on unlocked+visible C2.
    let r = run(&mut s, "edit.fillRight", json!({"range": "A2:C2"}));
    assert_legal_dual(&s, &before, &r, "edit.fillRight A2:C2 (target includes locked B2)");
}

// ------------------------------------------------------------------ insert rows (formatRows tick states)

#[test]
fn cross_insert_rows_format_rows_off_refused() {
    let mut s = board(json!({}));
    select(&mut s, "2:2");
    let before = snapshot(&s);
    // Selection-sourced insert at row 2 would shift every row below —
    // locked and filter-hidden rows included — down one coordinate. With
    // the insertRows tick off (all ticks off) it must refuse whole.
    let r = run(&mut s, "home.insertRows", json!({}));
    assert_refused_whole_dual(&s, &before, &r, "home.insertRows (selection row 2, formatRows tick off, insertRows tick off)");
}

#[test]
fn cross_insert_rows_format_rows_on_refused() {
    // formatRows on, insertRows still off: the formatRows tick licenses
    // formatting rows, not inserting them (`check_lines_protection` gates
    // insertRows on the insertRows tick). Turning formatRows on alone must
    // therefore not let the insert through — on this board the insert would
    // shift locked+hidden rows, breaking both invariants by coordinate.
    let mut s = board(json!({"formatRows": true}));
    select(&mut s, "2:2");
    let before = snapshot(&s);
    let r = run(&mut s, "home.insertRows", json!({}));
    assert_refused_whole_dual(&s, &before, &r, "home.insertRows (selection row 2, formatRows tick ON, insertRows tick off)");
}
