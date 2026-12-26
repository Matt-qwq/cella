//! Interactive sort of only part of the surrounding data asks first (default: expand to
//! the surrounding region; the other choice sorts the selection alone; cancelling never
//! modifies). A single cell, the whole region and every programmatic call sort at once
//! with no question.

use cella_engine::Session;
use cella_ui_egui::SheetApp;
use cella_ui_egui::control::{Outcome, handle};
use egui::{Key, Modifiers};
use egui_kittest::kittest::Queryable as _;
use serde_json::json;

type Harness = egui_kittest::Harness<'static, SheetApp>;

fn harness(session: Session) -> Harness {
    let mut h = Harness::builder().with_size(egui::vec2(1200.0, 800.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        SheetApp::new(session, Default::default()),
    );
    h.run_steps(4);
    h
}

/// Header plus three rows; only the middle two rows (A2:B3) are selected.
fn partial() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Name", "Score"], ["c", 3], ["a", 1], ["b", 2]]})).unwrap();
    s.execute("selection.set", json!({"range": "A2:B3"})).unwrap();
    s
}

fn pairs(h: &Harness) -> Vec<(String, Option<f64>)> {
    let d = h.state().session.active().unwrap();
    let sh = d.wb.active().unwrap();
    (0..4).map(|r| (sh.value(cella_engine::core::CellRef::new(r, 0)).display(), sh.value(cella_engine::core::CellRef::new(r, 1)).as_f64())).collect()
}

fn original() -> Vec<(String, Option<f64>)> {
    vec![("Name".into(), None), ("c".into(), Some(3.0)), ("a".into(), Some(1.0)), ("b".into(), Some(2.0))]
}

fn expanded_sorted() -> Vec<(String, Option<f64>)> {
    vec![("Name".into(), None), ("a".into(), Some(1.0)), ("b".into(), Some(2.0)), ("c".into(), Some(3.0))]
}

fn selection_sorted() -> Vec<(String, Option<f64>)> {
    vec![("Name".into(), None), ("a".into(), Some(1.0)), ("c".into(), Some(3.0)), ("b".into(), Some(2.0))]
}

fn key(h: &mut Harness, key: Key) {
    h.input_mut().events.push(egui::Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers: Modifiers::NONE });
}

fn dialog_name(h: &Harness) -> Option<String> {
    h.state().dialog.as_ref().map(|d| d.name.clone())
}

#[test]
fn partial_quick_sort_warns_and_cancel_never_modifies() {
    let mut h = harness(partial());
    h.state_mut().run_or_alert("data.sortAscending", json!({}));
    h.run_steps(2);
    assert_eq!(dialog_name(&h).as_deref(), Some("sortWarning"), "the warning opens instead of sorting");
    let d = h.state().dialog.as_ref().unwrap();
    assert_eq!(d.values["expand"], json!(true), "expanding is the default choice");
    assert_eq!(d.values["selectionRange"], json!("A2:B3"));
    assert_eq!(d.values["expandedRange"], json!("A1:B4"));
    key(&mut h, Key::Escape);
    h.run_steps(2);
    assert!(h.state().dialog.is_none(), "Escape cancels the warning");
    assert_eq!(pairs(&h), original(), "cancelled: not one cell moved");
}

#[test]
fn partial_quick_sort_confirm_expands_by_default() {
    let mut h = harness(partial());
    h.state_mut().run_or_alert("data.sortAscending", json!({}));
    h.run_steps(2);
    assert_eq!(dialog_name(&h).as_deref(), Some("sortWarning"));
    key(&mut h, Key::Enter);
    h.run_steps(3);
    assert!(h.state().dialog.is_none(), "the warning closes after confirming");
    assert_eq!(pairs(&h), expanded_sorted(), "the whole region sorted, header first, scores paired");
}

#[test]
fn partial_quick_sort_selection_only_choice_sorts_selection() {
    let mut h = harness(partial());
    h.state_mut().run_or_alert("data.sortAscending", json!({}));
    h.run_steps(2);
    assert_eq!(dialog_name(&h).as_deref(), Some("sortWarning"));
    h.state_mut().dialog.as_mut().unwrap().values.insert("expand".into(), json!(false));
    key(&mut h, Key::Enter);
    h.run_steps(3);
    assert!(h.state().dialog.is_none());
    assert_eq!(pairs(&h), selection_sorted(), "only the selected rows sorted; row 4 stayed put");
}

#[test]
fn partial_custom_sort_warns_before_the_sort_dialog() {
    let mut h = harness(partial());
    h.state_mut().open_dialog("sort", json!({}));
    h.run_steps(2);
    assert_eq!(dialog_name(&h).as_deref(), Some("sortWarning"), "Custom Sort asks before its dialog when the selection is partial");
    key(&mut h, Key::Enter);
    h.run_steps(3);
    assert_eq!(dialog_name(&h).as_deref(), Some("sort"), "confirming opens the Sort dialog");
    let d = h.state().dialog.as_ref().unwrap();
    assert_eq!(d.values["range"], json!("A1:B4"), "the dialog is scoped to the expanded region");
    assert_eq!(d.values["levels"][0]["column"], json!("A"), "the key column is the active cell's");
    key(&mut h, Key::Escape);
    h.run_steps(2);
    assert_eq!(pairs(&h), original(), "cancelling the Sort dialog still modifies nothing");
}

#[test]
fn single_cell_quick_sort_skips_the_warning() {
    let mut s = partial();
    s.execute("selection.set", json!({"range": "B2"})).unwrap();
    let mut h = harness(s);
    h.state_mut().run_or_alert("data.sortAscending", json!({}));
    h.run_steps(2);
    assert!(h.state().dialog.is_none(), "a single cell means the whole region, no question");
    assert_eq!(pairs(&h), expanded_sorted(), "the region sorted by the active column at once");
}

#[test]
fn programmatic_control_sort_never_opens_the_warning() {
    let mut h = harness(partial());
    let ctx = h.ctx.clone();
    // Even an explicit ask is forced off on the programmatic path; the sort runs on the
    // selection the caller left, exactly as a headless call would.
    let out = handle(h.state_mut(), &ctx, "engine.execute", json!({"command": "data.sortAscending", "params": {"warnPartial": true}}));
    h.run_steps(2);
    let ran = matches!(&out, Outcome::Done(v) if v["ok"] == json!(true));
    assert!(ran, "the sort ran");
    assert!(h.state().dialog.is_none(), "no dialog on the programmatic path");
    assert_eq!(pairs(&h), selection_sorted(), "the named selection sorted, nothing expanded");
}

fn pairs_on(h: &Harness, sheet: usize) -> Vec<(String, Option<f64>)> {
    let d = h.state().session.active().unwrap();
    let sh = d.wb.sheet(sheet).unwrap();
    (0..4).map(|r| (sh.value(cella_engine::core::CellRef::new(r, 0)).display(), sh.value(cella_engine::core::CellRef::new(r, 1)).as_f64())).collect()
}

/// Sheet1 holds the partial-selection data; Sheet2 holds unrelated rows a stale confirm
/// must never touch. Ends back on Sheet1 with A2:B3 selected.
fn two_sheets() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Name", "Score"], ["c", 3], ["a", 1], ["b", 2]]})).unwrap();
    s.execute("home.insertSheet", json!({"name": "Second"})).unwrap();
    s.execute("sheet.activate", json!({"sheet": 1})).unwrap();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Name", "Score"], ["z", 26], ["y", 25], ["x", 24]]})).unwrap();
    s.execute("sheet.activate", json!({"sheet": 0})).unwrap();
    s.execute("selection.set", json!({"range": "A2:B3"})).unwrap();
    s
}

fn second_sheet() -> Vec<(String, Option<f64>)> {
    vec![("Name".into(), None), ("z".into(), Some(26.0)), ("y".into(), Some(25.0)), ("x".into(), Some(24.0))]
}

#[test]
fn sort_warning_refuses_after_sheet_switch() {
    let mut h = harness(two_sheets());
    h.state_mut().run_or_alert("data.sortAscending", json!({}));
    h.run_steps(2);
    assert_eq!(dialog_name(&h).as_deref(), Some("sortWarning"));
    // The dialog is not modal: switching sheets behind it is reachable.
    h.state_mut().session.execute("sheet.activate", json!({"sheet": 1})).unwrap();
    key(&mut h, Key::Enter);
    h.run_steps(3);
    assert!(h.state().dialog.is_none(), "the stale warning closes instead of confirming");
    assert!(h.state().message.is_some(), "the refusal is explained");
    assert_eq!(pairs_on(&h, 0), original(), "Sheet1 was not sorted from behind Sheet2");
    assert_eq!(pairs_on(&h, 1), second_sheet(), "Sheet2 was not sorted either");
}

#[test]
fn sort_warning_refuses_after_data_change() {
    let mut h = harness(partial());
    h.state_mut().run_or_alert("data.sortAscending", json!({}));
    h.run_steps(2);
    assert_eq!(dialog_name(&h).as_deref(), Some("sortWarning"));
    h.state_mut().session.execute("cell.set", json!({"cell": "D1", "input": "99"})).unwrap();
    key(&mut h, Key::Enter);
    h.run_steps(3);
    assert!(h.state().dialog.is_none());
    assert!(h.state().message.is_some(), "a changed worksheet refuses the stale confirm");
    assert_eq!(pairs(&h), original(), "nothing sorted after the data moved");
}

#[test]
fn sort_warning_cancel_still_works_after_sheet_switch() {
    let mut h = harness(two_sheets());
    h.state_mut().run_or_alert("data.sortAscending", json!({}));
    h.run_steps(2);
    assert_eq!(dialog_name(&h).as_deref(), Some("sortWarning"));
    h.state_mut().session.execute("sheet.activate", json!({"sheet": 1})).unwrap();
    key(&mut h, Key::Escape);
    h.run_steps(2);
    assert!(h.state().dialog.is_none(), "cancelling always works, stale or not");
    assert_eq!(pairs_on(&h, 0), original());
    assert_eq!(pairs_on(&h, 1), second_sheet());
}

#[test]
fn sort_dialog_refuses_after_selection_change() {
    let mut s = partial();
    s.execute("selection.set", json!({"range": "A1:B4"})).unwrap();
    let mut h = harness(s);
    h.state_mut().open_dialog("sort", json!({}));
    h.run_steps(2);
    assert_eq!(dialog_name(&h).as_deref(), Some("sort"));
    h.state_mut().session.execute("selection.set", json!({"range": "A1"})).unwrap();
    key(&mut h, Key::Enter);
    h.run_steps(3);
    assert!(h.state().dialog.is_none());
    assert!(h.state().message.is_some(), "a moved selection refuses the stale Sort dialog");
    assert_eq!(pairs(&h), original(), "nothing sorted after the selection moved");
}

/// Two data blocks separated by blank row 5 (A1:B4 and A6:B8); A2:B6 starts in the first
/// and reaches one row into the second.
fn multi_block() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s.execute(
        "range.setValues",
        json!({"range": "A1", "values": [["Name", "Score"], ["c", 3], ["a", 1], ["b", 2], [null, null], ["e", 5], ["d", 4], ["f", 6]]}),
    )
    .unwrap();
    s.execute("selection.set", json!({"range": "A2:B6"})).unwrap();
    s
}

#[test]
fn multi_block_quick_sort_warns_and_expands_to_bounding_range() {
    let mut h = harness(multi_block());
    h.state_mut().run_or_alert("data.sortAscending", json!({}));
    h.run_steps(2);
    assert_eq!(dialog_name(&h).as_deref(), Some("sortWarning"), "crossing a blank row into another block must ask");
    let d = h.state().dialog.as_ref().unwrap();
    assert_eq!(d.values["multiBlock"], json!(true), "the dialog names the multi-block case");
    assert_eq!(d.values["selectionRange"], json!("A2:B6"));
    assert_eq!(d.values["expandedRange"], json!("A1:B8"), "expansion is the bounding range over both blocks");
    key(&mut h, Key::Enter);
    h.run_steps(3);
    assert!(h.state().dialog.is_none());
    let d = h.state().session.active().unwrap();
    let sh = d.wb.active().unwrap();
    let got: Vec<(String, Option<f64>)> = (0..8)
        .map(|r| (sh.value(cella_engine::core::CellRef::new(r, 0)).display(), sh.value(cella_engine::core::CellRef::new(r, 1)).as_f64()))
        .collect();
    assert_eq!(
        got,
        vec![
            ("Name".into(), None),
            ("a".into(), Some(1.0)),
            ("b".into(), Some(2.0)),
            ("c".into(), Some(3.0)),
            ("d".into(), Some(4.0)),
            ("e".into(), Some(5.0)),
            ("f".into(), Some(6.0)),
            ("".into(), None),
        ],
        "confirmed expansion sorts both blocks together, blank line last, header first"
    );
}

/// The real-widget version of the sheet-switch refusal: switch sheets by clicking the
/// sheet tab itself (a pointer press/release on the tab widget, as a user does), not by
/// running `sheet.activate` on the session. The warning is a modeless window: clicking
/// outside it does not close it, so it must still be standing on the other sheet — and
/// confirming it there is refused with an explanation, both sheets untouched.
#[test]
fn sort_warning_stays_open_after_real_tab_click_then_refuses() {
    let mut h = harness(two_sheets());
    h.state_mut().run_or_alert("data.sortAscending", json!({}));
    h.run_steps(2);
    assert_eq!(dialog_name(&h).as_deref(), Some("sortWarning"));
    h.get_by_label("Second").click();
    h.run_steps(3);
    assert_eq!(h.state().session.active().unwrap().wb.active_sheet, 1, "the tab click really switched sheets");
    assert_eq!(dialog_name(&h).as_deref(), Some("sortWarning"), "clicking outside the warning (the sheet tab) does not close it");
    assert_eq!(pairs_on(&h, 0), original(), "nothing sorted on the first sheet yet");
    assert_eq!(pairs_on(&h, 1), second_sheet(), "nothing sorted on the second sheet yet");
    key(&mut h, Key::Enter);
    h.run_steps(3);
    assert!(h.state().dialog.is_none(), "the stale confirm closes the warning");
    assert!(h.state().message.is_some(), "the refusal is explained");
    assert_eq!(pairs_on(&h, 0), original(), "the first sheet stayed untouched");
    assert_eq!(pairs_on(&h, 1), second_sheet(), "the second sheet stayed untouched");
}
