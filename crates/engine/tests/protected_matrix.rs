//! Operation × sheet-protection patrol matrix.
//!
//! The same synthetic board — a locked value column, a locked formula column, and one
//! unlocked column as the control — is protected (`review.protectSheet`, the default tick
//! boxes all off), and every editing command in the coverage list is run once against it.
//! After the command, every cell that was locked *before* it is compared coordinate by
//! coordinate (value + formula text + style id) against a snapshot taken just before.
//!
//! The invariant under patrol, per the declared specs, has exactly two legal shapes:
//! 1. **Whole refusal**: the command returns `Err` and every cell (locked or not) is unchanged.
//! 2. **Partial execution**: the command returns `Ok`, writes only unlocked cells, and every
//!    locked cell is byte-identical to its snapshot.
//!
//! Anything else is a finding, and the failure messages name it:
//! - `Ok` + a locked cell changed        -> prohibited silent/partial write of a protected cell;
//! - `Err` + any cell changed            -> partial write before the refusal;
//! - `Err` on an unlocked-only operation -> mis-refusal (误拒) of a control case.
//!
//! Declared-spec notes the assertions follow (not guesses):
//! - The generic guard in `cmd::commit` (`check_protection`) refuses a commit that changed the
//!   *content* (value/formula) of a cell whose pre-edit style was locked — and, while the
//!   sheet's `formatCells` tick box is off, a *style-only* change to such a cell as well. It is
//!   all-or-nothing: a mixed locked+unlocked range therefore refuses whole, which is legal
//!   shape 1, not a mis-refusal.
//! - `refuse_unless_allowed` tick boxes (`SheetProtection.sort`, `.delete_rows`, ...) gate whole
//!   actions regardless of the target cells' locks: with the tick off the action refuses even
//!   on unlocked-only targets, by declaration. The tick-on variants below pin the other half:
//!   tick on + locked cells still refuses (the generic guard / the locked-line scan), tick on
//!   + unlocked-only targets executes.
//! - Row inserts/deletes the tick allows shift locked cells whole (`protection_checked`);
//!   coordinate snapshots would flag that displacement, so the one tick-allowed row-delete
//!   control asserts the moved rows' contents explicitly instead (the `filter_matrix.rs`
//!   structural exemption, same reasoning).
//! - Style-only writes are guarded by the same seam: with the `formatCells` tick off, a
//!   command that changes nothing but a locked cell's style (clear formats, format painter,
//!   paste-special formats) refuses whole; with the tick on it executes (the tick-on
//!   controls below). Ribbon formatting (`apply_style`) additionally refuses whole-sheet
//!   whenever the tick is off, whatever the target cells' locks.

use cella_engine::Session;
use cella_engine::core::{CellRef, Value};
use serde_json::{Value as Json, json};

// ------------------------------------------------------------------ fixture

/// The board (Excel coords): row 1 headers; A = 值 (locked, bold), B = 公式 (locked,
/// `=A<row>*10`), C = 解锁 (control column, unlocked via `home.lockCell` before protecting,
/// the造法 of `tests::protected`). A values are unsorted (30/10/20) so a sort has something
/// to move; C2 is bold so style-wiping / style-painting commands have something to lose.
/// `unlock_row5` adds a locked sentinel at A6/B6 below a fully-unlocked blank row 5, for
/// the tick-allowed row-delete control.
fn board_inner(unlock_c: bool, unlock_row5: bool, extra: Json) -> Session {
    let mut s = Session::new();
    s.new_workbook();
    let rows = vec![json!(["值", "公式", "解锁"]), json!([30, "=A2*10", 4]), json!([10, "=A3*10", 2]), json!([20, "=A4*10", 3])];
    s.execute("range.setValues", json!({"range": "A1", "values": rows})).expect("board");
    s.execute("home.bold", json!({"range": "A2:A4"})).expect("bold locked column");
    s.execute("home.bold", json!({"range": "C2"})).expect("bold painter source");
    if unlock_row5 {
        s.execute("cell.set", json!({"cell": "A6", "input": "60"})).expect("sentinel A6");
        s.execute("cell.set", json!({"cell": "B6", "input": "=A6*10"})).expect("sentinel B6");
        s.execute("home.lockCell", json!({"range": "5:5", "on": false})).expect("unlock row 5");
    }
    if unlock_c {
        // Past the data rows too: a shift down lands the column's tail on the blank cells
        // below it, and those must be unlocked for the operation to be unlocked-only.
        s.execute("home.lockCell", json!({"range": "C1:C10", "on": false})).expect("unlock column C");
    }
    s.execute("review.protectSheet", extra).expect("protect sheet");
    s
}

/// The standard board: column C unlocked, default protection (every tick box off).
fn board(extra: Json) -> Session {
    board_inner(true, false, extra)
}

/// A board with no unlocked column at all (整表全保护).
fn all_locked_board(extra: Json) -> Session {
    board_inner(false, false, extra)
}

// ------------------------------------------------------------------ snapshot

#[derive(Clone, Debug)]
struct CellSnap {
    a1: String,
    value: Value,
    formula: Option<String>,
    style: String,
    locked: bool,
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
    }
}

/// Rows 1..7 × columns A..E: the board plus one row/column of blank margin, so a shift that
/// lands a locked cell on a previously blank locked coordinate is still in frame.
fn snapshot(s: &Session) -> Snapshot {
    let mut coords = Vec::new();
    for r in 0..7u32 {
        for c in 0..5u32 {
            coords.push((r, c));
        }
    }
    let cells = coords.iter().map(|&(r, c)| snap_cell(s, CellRef::new(r, c))).collect();
    Snapshot { coords, cells }
}

fn diffs(s: &Session, before: &Snapshot, locked_only: bool) -> Vec<String> {
    let mut out = Vec::new();
    for ((r, c), old) in before.coords.iter().zip(&before.cells) {
        if locked_only && !old.locked {
            continue;
        }
        let now = snap_cell(s, CellRef::new(*r, *c));
        if now.value != old.value {
            out.push(format!("{} value {:?} -> {:?}", old.a1, old.value, now.value));
        }
        if now.formula != old.formula {
            out.push(format!("{} formula {:?} -> {:?}", old.a1, old.formula, now.formula));
        }
        if now.style != old.style {
            out.push(format!("{} style {} -> {}", old.a1, old.style, now.style));
        }
    }
    out
}

fn val(s: &Session, a1: &str) -> Value {
    let sh = s.doc().expect("document").wb.active().expect("sheet");
    sh.value(CellRef::parse(a1).expect("cell ref"))
}

fn style_of(s: &Session, a1: &str) -> String {
    let sh = s.doc().expect("document").wb.active().expect("sheet");
    sh.style_id(CellRef::parse(a1).expect("cell ref")).0.to_string()
}

// ------------------------------------------------------------------ outcome assertions

fn run(s: &mut Session, id: &str, params: Json) -> Result<Json, String> {
    s.execute(id, params).map_err(|e| e.to_string())
}

/// The two legal shapes, for an operation whose target range holds locked cells.
fn assert_legal(s: &Session, before: &Snapshot, result: &Result<Json, String>, label: &str) {
    match result {
        Ok(_) => {
            let d = diffs(s, before, true);
            assert!(d.is_empty(), "{label}: command reported success but protected cells changed (静默/部分写入):\n{}", d.join("\n"));
        }
        Err(e) => {
            let d = diffs(s, before, false);
            assert!(d.is_empty(), "{label}: command refused ({e}) but cells changed (部分写入后报错):\n{}", d.join("\n"));
        }
    }
}

/// The operation must refuse whole: `Err` and every snapshotted cell unchanged.
fn assert_refused_whole(s: &Session, before: &Snapshot, result: &Result<Json, String>, label: &str) {
    match result {
        Err(_) => {
            let d = diffs(s, before, false);
            assert!(d.is_empty(), "{label}: command refused but cells changed (部分写入后报错):\n{}", d.join("\n"));
        }
        Ok(v) => {
            let d = diffs(s, before, true);
            panic!("{label}: expected whole refusal, command reported success ({v}) and protected cells changed:\n{}", d.join("\n"));
        }
    }
}

/// An unlocked-only operation must execute: `Ok`, protected cells unchanged.
fn assert_ok_unlocked_only(s: &Session, before: &Snapshot, result: &Result<Json, String>, label: &str) {
    match result {
        Ok(_) => {
            let d = diffs(s, before, true);
            assert!(d.is_empty(), "{label}: unlocked-only command succeeded but protected cells changed:\n{}", d.join("\n"));
        }
        Err(e) => panic!("{label}: unlocked-only command refused (误拒): {e}"),
    }
}

// ------------------------------------------------------------------ clear family

#[test]
fn clear_contents_locked_refused_whole() {
    let mut s = board(json!({}));
    let before = snapshot(&s);
    let r = run(&mut s, "edit.clearContents", json!({"range": "A2:B4"}));
    assert_refused_whole(&s, &before, &r, "edit.clearContents A2:B4 (locked)");
}

#[test]
fn clear_contents_mixed_legal() {
    let mut s = board(json!({}));
    let before = snapshot(&s);
    let r = run(&mut s, "edit.clearContents", json!({"range": "A2:C2"}));
    assert_legal(&s, &before, &r, "edit.clearContents A2:C2 (locked A/B + unlocked C)");
}

#[test]
fn clear_contents_unlocked_ok() {
    let mut s = board(json!({}));
    let before = snapshot(&s);
    let r = run(&mut s, "edit.clearContents", json!({"range": "C2:C4"}));
    assert_ok_unlocked_only(&s, &before, &r, "edit.clearContents C2:C4 (unlocked)");
    assert_eq!(val(&s, "C3"), Value::Empty);
}

#[test]
fn clear_formats_locked_legal() {
    let mut s = board(json!({}));
    let before = snapshot(&s);
    let r = run(&mut s, "edit.clearFormats", json!({"range": "A2:A4"}));
    assert_refused_whole(&s, &before, &r, "edit.clearFormats A2:A4 (locked, bold, formatCells tick off)");
}

#[test]
fn clear_formats_locked_tick_on_ok() {
    let mut s = board(json!({"formatCells": true}));
    let before_style = style_of(&s, "A2");
    let r = run(&mut s, "edit.clearFormats", json!({"range": "A2:A4"}));
    assert!(r.is_ok(), "edit.clearFormats A2:A4 (locked, formatCells tick on) refused (误拒): {:?}", r.err());
    assert_ne!(style_of(&s, "A2"), before_style, "the locked format was cleared under the tick");
    assert_eq!(val(&s, "A2"), Value::Number(30.0), "contents survive a formats clear");
}

#[test]
fn clear_formats_unlocked_ok() {
    let mut s = board(json!({}));
    let before_style = style_of(&s, "C2");
    let before = snapshot(&s);
    let r = run(&mut s, "edit.clearFormats", json!({"range": "C2"}));
    assert_ok_unlocked_only(&s, &before, &r, "edit.clearFormats C2 (unlocked, bold)");
    assert_ne!(style_of(&s, "C2"), before_style, "the control cell's format was actually cleared");
    assert_eq!(val(&s, "C2"), Value::Number(4.0), "contents survive a formats clear");
}

#[test]
fn clear_all_locked_refused_whole() {
    let mut s = board(json!({}));
    let before = snapshot(&s);
    let r = run(&mut s, "edit.clearAll", json!({"range": "A2:B4"}));
    assert_refused_whole(&s, &before, &r, "edit.clearAll A2:B4 (locked)");
}

#[test]
fn clear_all_mixed_legal() {
    let mut s = board(json!({}));
    let before = snapshot(&s);
    let r = run(&mut s, "edit.clearAll", json!({"range": "A2:C4"}));
    assert_legal(&s, &before, &r, "edit.clearAll A2:C4 (locked A/B + unlocked C)");
}

#[test]
fn clear_all_unlocked_ok() {
    let mut s = board(json!({}));
    let before = snapshot(&s);
    let r = run(&mut s, "edit.clearAll", json!({"range": "C3"}));
    assert_ok_unlocked_only(&s, &before, &r, "edit.clearAll C3 (unlocked)");
    assert_eq!(val(&s, "C3"), Value::Empty);
}

// ------------------------------------------------------------------ cell.set

#[test]
fn cell_set_locked_value_refused() {
    let mut s = board(json!({}));
    let before = snapshot(&s);
    let r = run(&mut s, "cell.set", json!({"cell": "A3", "input": "999"}));
    assert_refused_whole(&s, &before, &r, "cell.set A3=999 (locked value cell)");
}

#[test]
fn cell_set_locked_formula_refused() {
    let mut s = board(json!({}));
    let before = snapshot(&s);
    let r = run(&mut s, "cell.set", json!({"cell": "B3", "input": "=A3*99"}));
    assert_refused_whole(&s, &before, &r, "cell.set B3==A3*99 (locked formula cell)");
}

#[test]
fn cell_set_unlocked_ok() {
    let mut s = board(json!({}));
    let before = snapshot(&s);
    let r = run(&mut s, "cell.set", json!({"cell": "C3", "input": "99"}));
    assert_ok_unlocked_only(&s, &before, &r, "cell.set C3=99 (unlocked)");
    assert_eq!(val(&s, "C3"), Value::Number(99.0));
}

// ------------------------------------------------------------------ delete / insert cells

#[test]
fn delete_cells_up_locked_legal() {
    let mut s = board(json!({}));
    let before = snapshot(&s);
    let r = run(&mut s, "home.deleteCells", json!({"range": "A2", "shift": "up"}));
    assert_legal(&s, &before, &r, "home.deleteCells A2 shift=up (locked)");
}

#[test]
fn delete_cells_left_locked_legal() {
    let mut s = board(json!({}));
    let before = snapshot(&s);
    let r = run(&mut s, "home.deleteCells", json!({"range": "A2", "shift": "left"}));
    assert_legal(&s, &before, &r, "home.deleteCells A2 shift=left (locked)");
}

#[test]
fn delete_cells_up_unlocked_ok() {
    let mut s = board(json!({}));
    let before = snapshot(&s);
    let r = run(&mut s, "home.deleteCells", json!({"range": "C2", "shift": "up"}));
    assert_ok_unlocked_only(&s, &before, &r, "home.deleteCells C2 shift=up (unlocked)");
    assert_eq!(val(&s, "C2"), Value::Number(2.0), "C3 shifted up into C2");
    assert_eq!(val(&s, "C4"), Value::Empty, "the column's tail emptied");
}

#[test]
fn insert_cells_down_locked_legal() {
    let mut s = board(json!({}));
    let before = snapshot(&s);
    let r = run(&mut s, "home.insertCells", json!({"range": "A2", "shift": "down"}));
    assert_legal(&s, &before, &r, "home.insertCells A2 shift=down (locked)");
}

#[test]
fn insert_cells_right_locked_legal() {
    let mut s = board(json!({}));
    let before = snapshot(&s);
    let r = run(&mut s, "home.insertCells", json!({"range": "A2", "shift": "right"}));
    assert_legal(&s, &before, &r, "home.insertCells A2 shift=right (locked)");
}

#[test]
fn insert_cells_down_unlocked_ok() {
    let mut s = board(json!({}));
    let before = snapshot(&s);
    let r = run(&mut s, "home.insertCells", json!({"range": "C2", "shift": "down"}));
    assert_ok_unlocked_only(&s, &before, &r, "home.insertCells C2 shift=down (unlocked)");
    assert_eq!(val(&s, "C2"), Value::Empty, "the inserted cell is blank");
    assert_eq!(val(&s, "C3"), Value::Number(4.0), "old C2 shifted down");
}

// ------------------------------------------------------------------ delete rows (selection form)

#[test]
fn delete_rows_selection_default_tick_refused() {
    let mut s = all_locked_board(json!({}));
    s.execute("selection.set", json!({"range": "2:2"})).expect("select row 2");
    let before = snapshot(&s);
    let r = run(&mut s, "home.deleteRows", json!({}));
    assert_refused_whole(&s, &before, &r, "home.deleteRows (selection row 2, all-locked board, deleteRows tick off)");
}

#[test]
fn delete_rows_selection_locked_with_unlocked_col_refused() {
    // Tick on, so the locked-line scan is what decides: row 2 holds locked A2/B2 next to the
    // unlocked C2, and the unlocked column does not save the row.
    let mut s = board(json!({"deleteRows": true}));
    s.execute("selection.set", json!({"range": "2:2"})).expect("select row 2");
    let before = snapshot(&s);
    let r = run(&mut s, "home.deleteRows", json!({}));
    assert_refused_whole(&s, &before, &r, "home.deleteRows (selection row 2, unlocked C2 present, locked A2/B2)");
}

#[test]
fn delete_rows_selection_unlocked_row_tick_ok() {
    // Tick on + a fully unlocked row: the delete executes and shifts the locked sentinel row
    // up whole (declared spec for tick-allowed line deletes), so rows 1..4 are checked by
    // coordinate and the sentinel by its travelled contents.
    let mut s = board_inner(true, true, json!({"deleteRows": true}));
    s.execute("selection.set", json!({"range": "5:5"})).expect("select row 5");
    let head: Vec<Value> = ["A1", "B1", "A2", "B2", "A3", "B3", "A4", "B4"].iter().map(|a| val(&s, a)).collect();
    let r = run(&mut s, "home.deleteRows", json!({}));
    assert!(r.is_ok(), "home.deleteRows (unlocked row 5, tick on) refused (误拒): {:?}", r.err());
    let after: Vec<Value> = ["A1", "B1", "A2", "B2", "A3", "B3", "A4", "B4"].iter().map(|a| val(&s, a)).collect();
    assert_eq!(head, after, "rows above the deleted row kept their coordinates");
    assert_eq!(val(&s, "A5"), Value::Number(60.0), "locked sentinel travelled whole into row 5");
    assert_eq!(val(&s, "B5"), Value::Number(600.0), "sentinel formula travelled and rebased");
}

// ------------------------------------------------------------------ copy / paste / paste-special

#[test]
fn copy_paste_locked_source_to_unlocked_ok() {
    let mut s = board(json!({}));
    s.execute("edit.copy", json!({"range": "A2"})).expect("copy locked source");
    let before = snapshot(&s);
    let r = run(&mut s, "edit.paste", json!({"at": "C4"}));
    assert_ok_unlocked_only(&s, &before, &r, "edit.paste at C4 (source A2 locked, dest unlocked)");
    assert_eq!(val(&s, "C4"), Value::Number(30.0), "the protected value was readable and pasted");
}

#[test]
fn copy_paste_unlocked_source_to_locked_legal() {
    let mut s = board(json!({}));
    s.execute("edit.copy", json!({"range": "C2"})).expect("copy unlocked source");
    let before = snapshot(&s);
    let r = run(&mut s, "edit.paste", json!({"at": "A4"}));
    assert_legal(&s, &before, &r, "edit.paste at A4 (source C2 unlocked, dest locked)");
}

#[test]
fn paste_special_values_to_locked_legal() {
    let mut s = board(json!({}));
    s.execute("edit.copy", json!({"range": "C3"})).expect("copy unlocked source");
    let before = snapshot(&s);
    let r = run(&mut s, "edit.pasteSpecial", json!({"what": "values", "at": "A2"}));
    assert_legal(&s, &before, &r, "edit.pasteSpecial values at A2 (locked)");
}

#[test]
fn paste_special_values_to_unlocked_ok() {
    let mut s = board(json!({}));
    s.execute("edit.copy", json!({"range": "A2"})).expect("copy locked source");
    let before = snapshot(&s);
    let before_style = style_of(&s, "C4");
    let r = run(&mut s, "edit.pasteSpecial", json!({"what": "values", "at": "C4"}));
    assert_ok_unlocked_only(&s, &before, &r, "edit.pasteSpecial values at C4 (unlocked)");
    assert_eq!(val(&s, "C4"), Value::Number(30.0));
    assert_eq!(style_of(&s, "C4"), before_style, "a values paste leaves the destination format alone");
}

#[test]
fn paste_special_formats_to_locked_legal() {
    let mut s = board(json!({}));
    s.execute("edit.copy", json!({"range": "C2"})).expect("copy bold unlocked source");
    let before = snapshot(&s);
    let r = run(&mut s, "edit.pasteSpecial", json!({"what": "formats", "at": "B3"}));
    assert_refused_whole(&s, &before, &r, "edit.pasteSpecial formats at B3 (locked, style-only write, formatCells tick off)");
}

#[test]
fn paste_special_formats_tick_on_ok() {
    let mut s = board(json!({"formatCells": true}));
    s.execute("edit.copy", json!({"range": "C2"})).expect("copy bold unlocked source");
    let before_style = style_of(&s, "B3");
    let r = run(&mut s, "edit.pasteSpecial", json!({"what": "formats", "at": "B3"}));
    assert!(r.is_ok(), "edit.pasteSpecial formats at B3 (locked, formatCells tick on) refused (误拒): {:?}", r.err());
    assert_ne!(style_of(&s, "B3"), before_style, "the formats actually pasted onto the locked cell");
    assert_eq!(val(&s, "B3"), Value::Number(100.0), "a formats paste leaves the formula result alone");
}

#[test]
fn paste_special_formats_to_unstored_locked_blank_refused() {
    // A6 was never stored (the board stops at row 4): the commit guard only sees pre-stored
    // cells, so a formats-only paste there needs its own pre-check to refuse whole.
    let mut s = board(json!({}));
    s.execute("edit.copy", json!({"range": "C2"})).expect("copy bold unlocked source");
    let before = snapshot(&s);
    let r = run(&mut s, "edit.pasteSpecial", json!({"what": "formats", "at": "A6"}));
    assert_refused_whole(&s, &before, &r, "edit.pasteSpecial formats at A6 (never-stored locked blank, formatCells tick off)");
    let sh = s.doc().expect("document").wb.active().expect("sheet");
    assert!(sh.cell(CellRef::parse("A6").expect("cell ref")).is_none(), "the blank stayed unstored");
}

#[test]
fn paste_special_formats_to_unlocked_blank_ok() {
    let mut s = board(json!({}));
    s.execute("edit.copy", json!({"range": "C2"})).expect("copy bold unlocked source");
    let before = snapshot(&s);
    let dest_before = style_of(&s, "C6");
    let r = run(&mut s, "edit.pasteSpecial", json!({"what": "formats", "at": "C6"}));
    assert_ok_unlocked_only(&s, &before, &r, "edit.pasteSpecial formats at C6 (unlocked blank)");
    assert_ne!(style_of(&s, "C6"), dest_before, "the format actually pasted onto the blank");
}

/// A protected board whose copy source is a stored blank carrying only a style (bold E2,
/// content cleared): a `what=all` paste of it changes no content anywhere, only styles —
/// the shape that slips past the commit guard's content comparison on a blank destination.
fn board_with_styled_blank_source(extra: Json) -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [[30, "=A2*10", 4], [10, "=A3*10", 2]]})).expect("grid");
    s.execute("cell.set", json!({"cell": "E2", "input": "7"})).expect("source value");
    s.execute("home.bold", json!({"range": "E2"})).expect("bold source");
    s.execute("edit.clearContents", json!({"range": "E2"})).expect("clear source content, keep its style");
    let sh = s.doc().expect("document").wb.active().expect("sheet");
    let src = sh.cell(CellRef::parse("E2").expect("cell ref")).expect("styled blank source is stored");
    assert!(src.value.is_empty() && src.formula.is_none(), "source holds style only");
    s.execute("review.protectSheet", extra).expect("protect sheet");
    s
}

#[test]
fn paste_all_styled_blank_to_unstored_locked_blank_refused() {
    let mut s = board_with_styled_blank_source(json!({}));
    s.execute("edit.copy", json!({"range": "E2"})).expect("copy styled blank source");
    let before = snapshot(&s);
    let r = run(&mut s, "edit.pasteSpecial", json!({"what": "all", "at": "A6"}));
    assert_refused_whole(&s, &before, &r, "edit.pasteSpecial all at A6 (styled blank onto never-stored locked blank, formatCells tick off)");
    let sh = s.doc().expect("document").wb.active().expect("sheet");
    assert!(sh.cell(CellRef::parse("A6").expect("cell ref")).is_none(), "the blank stayed unstored");
}

#[test]
fn paste_all_styled_blank_to_unstored_locked_blank_tick_on_ok() {
    let mut s = board_with_styled_blank_source(json!({"formatCells": true}));
    s.execute("edit.copy", json!({"range": "E2"})).expect("copy styled blank source");
    let src_style = style_of(&s, "E2");
    let r = run(&mut s, "edit.pasteSpecial", json!({"what": "all", "at": "A6"}));
    assert!(r.is_ok(), "edit.pasteSpecial all at A6 (locked, formatCells tick on) refused (误拒): {:?}", r.err());
    assert_eq!(style_of(&s, "A6"), src_style, "the pasted style landed under the tick");
    assert_eq!(val(&s, "A6"), Value::Empty, "no content pasted onto the blank");
}

// ------------------------------------------------------------------ sort

#[test]
fn sort_ascending_default_tick_refused() {
    let mut s = board(json!({}));
    let before = snapshot(&s);
    let r = run(&mut s, "data.sortAscending", json!({"range": "A1:C4", "column": "A"}));
    assert_refused_whole(&s, &before, &r, "data.sortAscending A1:C4 (sort tick off, locked range)");
}

#[test]
fn sort_ascending_tick_locked_refused() {
    // Tick on decides only for unlocked ranges: sorting locked cells stays refused.
    let mut s = board(json!({"sort": true}));
    let before = snapshot(&s);
    let r = run(&mut s, "data.sortAscending", json!({"range": "A1:C4", "column": "A"}));
    assert_refused_whole(&s, &before, &r, "data.sortAscending A1:C4 (sort tick on, locked range)");
}

#[test]
fn sort_ascending_tick_unlocked_ok() {
    let mut s = board(json!({"sort": true}));
    let before = snapshot(&s);
    let r = run(&mut s, "data.sortAscending", json!({"range": "C1:C4", "column": "C"}));
    assert_ok_unlocked_only(&s, &before, &r, "data.sortAscending C1:C4 (sort tick on, unlocked column)");
    assert_eq!(val(&s, "C2"), Value::Number(2.0), "unlocked column actually sorted");
    assert_eq!(val(&s, "C3"), Value::Number(3.0));
    assert_eq!(val(&s, "C4"), Value::Number(4.0));
}

// ------------------------------------------------------------------ fill family

#[test]
fn fill_down_locked_refused() {
    let mut s = board(json!({}));
    let before = snapshot(&s);
    let r = run(&mut s, "edit.fillDown", json!({"range": "A2:A4"}));
    assert_refused_whole(&s, &before, &r, "edit.fillDown A2:A4 (locked)");
}

#[test]
fn fill_down_unlocked_ok() {
    let mut s = board(json!({}));
    let before = snapshot(&s);
    let r = run(&mut s, "edit.fillDown", json!({"range": "C2:C4"}));
    assert_ok_unlocked_only(&s, &before, &r, "edit.fillDown C2:C4 (unlocked)");
    assert_eq!(val(&s, "C4"), Value::Number(4.0), "C2 filled down");
}

#[test]
fn fill_right_locked_refused() {
    let mut s = board(json!({}));
    let before = snapshot(&s);
    let r = run(&mut s, "edit.fillRight", json!({"range": "A2:B2"}));
    assert_refused_whole(&s, &before, &r, "edit.fillRight A2:B2 (locked dest B2)");
}

#[test]
fn fill_right_to_unlocked_ok() {
    // Source B2 is locked but only read; the sole write lands on unlocked C2.
    let mut s = board(json!({}));
    let before = snapshot(&s);
    let r = run(&mut s, "edit.fillRight", json!({"range": "B2:C2"}));
    assert_ok_unlocked_only(&s, &before, &r, "edit.fillRight B2:C2 (locked source read, unlocked dest)");
    assert_eq!(val(&s, "C2"), Value::Number(3000.0), "B2 formula filled right and rebased (=B2*10 over B2=300)");
}

#[test]
fn fill_series_locked_refused() {
    let mut s = board(json!({}));
    let before = snapshot(&s);
    let r = run(&mut s, "edit.fillSeries", json!({"range": "A2:A4", "step": 1}));
    assert_refused_whole(&s, &before, &r, "edit.fillSeries A2:A4 (locked)");
}

#[test]
fn fill_series_unlocked_ok() {
    let mut s = board(json!({}));
    let before = snapshot(&s);
    let r = run(&mut s, "edit.fillSeries", json!({"range": "C2:C4", "step": 1}));
    assert_ok_unlocked_only(&s, &before, &r, "edit.fillSeries C2:C4 (unlocked)");
    assert_eq!(val(&s, "C3"), Value::Number(5.0), "series stepped the unlocked column");
    assert_eq!(val(&s, "C4"), Value::Number(6.0));
}

// ------------------------------------------------------------------ format painter

#[test]
fn format_painter_to_locked_legal() {
    let mut s = board(json!({}));
    s.execute("selection.set", json!({"range": "C2"})).expect("select bold source");
    s.execute("edit.formatPainter", json!({})).expect("pick up format");
    let before = snapshot(&s);
    let r = run(&mut s, "edit.formatPainter", json!({"apply": "B3"}));
    assert_refused_whole(&s, &before, &r, "edit.formatPainter apply B3 (locked, style-only write, formatCells tick off)");
}

#[test]
fn format_painter_to_unlocked_ok() {
    let mut s = board(json!({}));
    s.execute("selection.set", json!({"range": "C2"})).expect("select bold source");
    s.execute("edit.formatPainter", json!({})).expect("pick up format");
    let src_style = style_of(&s, "C2");
    let before = snapshot(&s);
    let r = run(&mut s, "edit.formatPainter", json!({"apply": "C4"}));
    assert_ok_unlocked_only(&s, &before, &r, "edit.formatPainter apply C4 (unlocked)");
    assert_eq!(style_of(&s, "C4"), src_style, "the format actually painted");
}

#[test]
fn format_painter_to_unstored_locked_blank_refused() {
    // A6 was never stored (the board stops at row 4): the commit guard only sees pre-stored
    // cells, so painting there needs the painter's own pre-check to refuse whole.
    let mut s = board(json!({}));
    s.execute("selection.set", json!({"range": "C2"})).expect("select bold source");
    s.execute("edit.formatPainter", json!({})).expect("pick up format");
    let before = snapshot(&s);
    let r = run(&mut s, "edit.formatPainter", json!({"apply": "A6"}));
    assert_refused_whole(&s, &before, &r, "edit.formatPainter apply A6 (never-stored locked blank, formatCells tick off)");
    let sh = s.doc().expect("document").wb.active().expect("sheet");
    assert!(sh.cell(CellRef::parse("A6").expect("cell ref")).is_none(), "the blank stayed unstored");
}

#[test]
fn format_painter_to_unlocked_blank_ok() {
    let mut s = board(json!({}));
    s.execute("selection.set", json!({"range": "C2"})).expect("select bold source");
    s.execute("edit.formatPainter", json!({})).expect("pick up format");
    let src_style = style_of(&s, "C2");
    let before = snapshot(&s);
    let r = run(&mut s, "edit.formatPainter", json!({"apply": "C6"}));
    assert_ok_unlocked_only(&s, &before, &r, "edit.formatPainter apply C6 (unlocked blank)");
    assert_eq!(style_of(&s, "C6"), src_style, "the format actually painted");
}
