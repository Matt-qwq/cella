//! H: control-channel calls (engine.execute / command / direct command alias, and NOT
//! ui.menu.invoke) must never queue a dialog for data.dropdownList / data.validation when the
//! required dialog-producing parameter is missing, and must leave journal, dirty, undo and UI
//! requests untouched. Valid params and `clear` still run normally.

use cella_engine::Session;
use cella_ui_egui::SheetApp;
use cella_ui_egui::control::{Outcome, handle};
use egui::vec2;
use egui_kittest::kittest::Queryable as _;
use serde_json::{Value as Json, json};

type Harness = egui_kittest::Harness<'static, SheetApp>;

fn harness() -> Harness {
    harness_at(vec2(1000.0, 700.0))
}

fn harness_at(size: egui::Vec2) -> Harness {
    let mut s = Session::new();
    s.new_workbook();
    let mut h = Harness::builder().with_size(size).build_ui_state(
        |ui, app: &mut SheetApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        SheetApp::new(s, Default::default()),
    );
    h.run_steps(4);
    h
}

fn control(h: &mut Harness, method: &str, params: Json) -> Json {
    let ctx = h.ctx.clone();
    let out = match handle(h.state_mut(), &ctx, method, params) {
        Outcome::Done(v) => v,
        Outcome::Screenshot { .. } => json!(null),
    };
    h.run_steps(2);
    out
}

fn clean(h: &Harness) -> (usize, bool, usize) {
    (h.state().session.journal.len(), h.state().session.active().unwrap().is_dirty(), h.state().session.active().unwrap().undo.len())
}

/// Missing source through engine.execute/command/direct alias: refused before app.run, so no
/// dialog request is queued and journal/dirty/undo stay untouched.
#[test]
fn missing_source_from_dropdown_list_is_refused_without_side_effects() {
    for (method, params) in [
        ("engine.execute", json!({"command": "data.dropdownList", "params": {}})),
        ("command", json!({"command": "data.dropdownList", "params": {}})),
        ("data.dropdownList", json!({})),
    ] {
        let mut h = harness();
        let before = clean(&h);
        let r = control(&mut h, method, params);
        assert_eq!(r["ok"], json!(false), "{method}: missing source must be refused: {r}");
        h.run_steps(2);
        assert_eq!(clean(&h), before, "{method}: no journal/dirty/undo side effect");
        assert!(h.state().session.ui_requests.is_empty(), "{method}: no dialog request was queued");
        assert!(h.state().dialog.is_none(), "{method}: no dialog opened");
    }
}

/// Missing type on data.validation (and not clear) through engine.execute/command/direct alias.
#[test]
fn missing_type_from_validation_is_refused_without_side_effects() {
    for (method, params) in [
        ("engine.execute", json!({"command": "data.validation", "params": {}})),
        ("command", json!({"command": "data.validation", "params": {"range": "A1"}})),
        ("data.validation", json!({})),
    ] {
        let mut h = harness();
        let before = clean(&h);
        let r = control(&mut h, method, params);
        assert_eq!(r["ok"], json!(false), "{method}: missing type must be refused: {r}");
        h.run_steps(2);
        assert_eq!(clean(&h), before, "{method}: no journal/dirty/undo side effect");
        assert!(h.state().session.ui_requests.is_empty(), "{method}: no dialog request was queued");
        assert!(h.state().dialog.is_none(), "{method}: no dialog opened");
    }
}

/// ui.menu.invoke is the menu path and keeps opening the dialog for the same missing params.
#[test]
fn menu_invoke_still_opens_the_dialog() {
    let mut h = harness();
    control(&mut h, "ui.menu.invoke", json!({"command": "data.dropdownList", "params": {}}));
    h.run_steps(2);
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name.as_str()), Some("dataValidation"), "the menu path opens the data validation dialog");
    let mut h2 = harness();
    control(&mut h2, "ui.menu.invoke", json!({"command": "data.validation", "params": {}}));
    h2.run_steps(2);
    assert_eq!(h2.state().dialog.as_ref().map(|d| d.name.as_str()), Some("dataValidation"), "menu validation opens the dialog");
}

/// Explicit valid parameters still write the validation; clear still clears it.
#[test]
fn valid_params_and_clear_still_work() {
    let mut h = harness();
    let r = control(&mut h, "engine.execute", json!({"command": "data.dropdownList", "params": {"range": "A1:A3", "source": "D1:D3"}}));
    assert_eq!(r["ok"], json!(true), "{r}");
    let r =
        control(&mut h, "engine.execute", json!({"command": "data.validation", "params": {"range": "B1", "type": "list", "formula1": "\"a,b\""}}));
    assert_eq!(r["ok"], json!(true), "{r}");
    let r = control(&mut h, "engine.execute", json!({"command": "data.validation", "params": {"range": "B1", "clear": true}}));
    assert_eq!(r["ok"], json!(true), "clear must not require a type: {r}");
    assert!(h.state().dialog.is_none(), "valid/clear params never open a dialog");
}

fn open_validation(h: &mut Harness) {
    control(h, "ui.menu.invoke", json!({"command": "data.validation", "params": {}}));
    h.run_steps(2);
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name.as_str()), Some("dataValidation"), "the dialog opened");
}

fn set_field(h: &mut Harness, field: &str, value: Json) -> Json {
    control(h, "ui.dialog.set", json!({"field": field, "value": value}))
}

/// Whether `cell` on `sheet` carries a rule that rejects `zzz` (a list without it, a bound it
/// breaks). A cell with no rule accepts anything.
fn rejects(h: &Harness, sheet: usize, cell: &str) -> bool {
    let doc = h.state().session.active().unwrap();
    let at = cella_engine::core::CellRef::parse(cell).unwrap();
    cella_engine::cmd::data::check_validation(&doc.wb, sheet, at, "zzz").is_some()
}

/// A second sheet named "Second" at index 1, back on the first sheet (index 0) afterwards.
fn two_sheets(h: &mut Harness) {
    let r = control(h, "engine.execute", json!({"command": "home.insertSheet", "params": {"name": "Second"}}));
    assert_eq!(r["ok"], json!(true), "{r}");
    let r = control(h, "engine.execute", json!({"command": "sheet.activate", "params": {"sheet": 0}}));
    assert_eq!(r["ok"], json!(true), "{r}");
}

/// Every area of a multi-range selection is validated, not just the last one the dialog
/// happened to be opened on.
#[test]
fn multi_range_selection_reaches_the_validation_command() {
    let mut h = harness();
    let r = control(&mut h, "engine.execute", json!({"command": "selection.set", "params": {"range": "A1:B1,D1:E1"}}));
    assert_eq!(r["ok"], json!(true), "{r}");
    open_validation(&mut h);
    set_field(&mut h, "type", json!("list"));
    set_field(&mut h, "formula1", json!("a,b"));
    let r = control(&mut h, "ui.dialog.confirm", json!({}));
    assert_eq!(r["ok"], json!(true), "{r}");
    assert!(rejects(&h, 0, "A1"), "the first area keeps the rule");
    assert!(rejects(&h, 0, "D1"), "the second area keeps the rule");
    assert!(!rejects(&h, 0, "A2"), "outside the selection nothing was written");
}

/// Switching sheets while the dialog is open refuses the confirm (the locked range named no
/// sheet, so writing would land on the wrong one); coming back lets the same draft through.
#[test]
fn confirm_after_switching_sheet_is_refused_and_writes_nothing() {
    let mut h = harness();
    two_sheets(&mut h);
    open_validation(&mut h);
    set_field(&mut h, "type", json!("list"));
    set_field(&mut h, "formula1", json!("a,b"));
    let r = control(&mut h, "engine.execute", json!({"command": "sheet.activate", "params": {"sheet": 1}}));
    assert_eq!(r["ok"], json!(true), "{r}");
    let before = clean(&h);
    let r = control(&mut h, "ui.dialog.confirm", json!({}));
    assert_eq!(r["ok"], json!(false), "a switched sheet must refuse the confirm: {r}");
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name.as_str()), Some("dataValidation"), "the dialog stays open");
    assert_eq!(clean(&h), before, "the refused confirm wrote nothing");
    assert!(!rejects(&h, 1, "A1"), "nothing landed on the other sheet");
    assert!(!rejects(&h, 0, "A1"), "nothing landed on the original sheet either");
    let r = control(&mut h, "engine.execute", json!({"command": "sheet.activate", "params": {"sheet": 0}}));
    assert_eq!(r["ok"], json!(true), "{r}");
    let r = control(&mut h, "ui.dialog.confirm", json!({}));
    assert_eq!(r["ok"], json!(true), "back on the original sheet the same draft confirms: {r}");
    assert!(rejects(&h, 0, "A1"), "the rule landed where the dialog was opened");
}

/// A confirm the engine refuses leaves the raw Source untouched, so fixing the other field
/// and confirming again encodes the list exactly once (no validate-then-encode double pass).
#[test]
fn a_failed_confirm_keeps_the_raw_source_so_a_retry_encodes_once() {
    let mut h = harness();
    open_validation(&mut h);
    set_field(&mut h, "type", json!("list"));
    set_field(&mut h, "formula1", json!("a,b"));
    set_field(&mut h, "errorStyle", json!("bogus"));
    let r = control(&mut h, "ui.dialog.confirm", json!({}));
    assert_eq!(r["ok"], json!(false), "the engine refuses the bogus style: {r}");
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name.as_str()), Some("dataValidation"), "the dialog stays open");
    let draft = h.state().dialog.as_ref().unwrap().values.get("formula1").cloned();
    assert_eq!(draft, Some(json!("a,b")), "the draft Source is byte-for-byte what was typed");
    set_field(&mut h, "errorStyle", json!("stop"));
    let r = control(&mut h, "ui.dialog.confirm", json!({}));
    assert_eq!(r["ok"], json!(true), "the retry confirms: {r}");
    assert!(rejects(&h, 0, "A1"), "the list rule was written once, readable back");
}

/// While the range picker owns the dialog, a programmatic confirm writes nothing and the
/// picker stays open.
#[test]
fn confirm_while_picking_a_range_is_refused() {
    let mut h = harness();
    open_validation(&mut h);
    set_field(&mut h, "type", json!("list"));
    set_field(&mut h, "formula1", json!("D1:D3"));
    h.run_steps(3);
    h.get_by_label("Pick range").click();
    h.run_steps(3);
    assert!(h.query_by_label("Use range").is_some(), "the picker bar is open");
    let before = clean(&h);
    let r = control(&mut h, "ui.dialog.confirm", json!({}));
    assert_eq!(r["ok"], json!(false), "confirm during a pick must be refused: {r}");
    assert_eq!(clean(&h), before, "the refused confirm wrote nothing");
    assert!(h.query_by_label("Use range").is_some(), "still picking after the refused confirm");
    assert!(!rejects(&h, 0, "A1"), "no rule was written");
}

/// Allow switched from a number rule to List starts from an empty Source: the old bound
/// (`greater than 5`) must not become a list item or a reference.
#[test]
fn switching_to_list_does_not_inherit_a_number_bound() {
    let mut h = harness();
    let r = control(
        &mut h,
        "engine.execute",
        json!({"command": "data.validation", "params": {"range": "A1", "type": "whole", "operator": "greater", "formula1": "5"}}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    open_validation(&mut h);
    assert_eq!(h.state().dialog.as_ref().unwrap().values.get("formula1").cloned(), Some(json!("5")));
    set_field(&mut h, "type", json!("list"));
    assert_eq!(h.state().dialog.as_ref().unwrap().values.get("formula1").cloned(), None, "the old bound does not intrude into Source");
    set_field(&mut h, "formula1", json!("a,b"));
    let r = control(&mut h, "ui.dialog.confirm", json!({}));
    assert_eq!(r["ok"], json!(true), "{r}");
    assert!(rejects(&h, 0, "A1"), "the list rule replaced the number rule");
}

/// At 640x420@200% (320x210 logical points) the dialog's OK/Cancel stay inside the window:
/// the 380-wide default window and 320-wide fields must shrink to what is available.
#[test]
fn narrow_window_keeps_ok_and_cancel_on_screen() {
    let mut h = harness_at(vec2(320.0, 210.0));
    open_validation(&mut h);
    h.run_steps(4);
    let screen = h.ctx.content_rect();
    for label in ["OK", "Cancel"] {
        let node = h.query_by_label(label).unwrap_or_else(|| panic!("the {label} button is drawn"));
        let r = node.rect();
        assert!(
            r.min.x >= screen.min.x && r.min.y >= screen.min.y && r.max.x <= screen.max.x && r.max.y <= screen.max.y,
            "the {label} button at {r:?} is outside the window {screen:?}"
        );
    }
}

/// Deleting the opened sheet drops the next sheet into its index. The index (and document)
/// still match, so only the sheet name tells them apart: the confirm must refuse and write
/// nothing to the different sheet now sitting at that index.
#[test]
fn confirm_after_the_opened_sheet_is_deleted_is_refused_at_the_same_index() {
    let mut h = harness();
    two_sheets(&mut h);
    open_validation(&mut h);
    set_field(&mut h, "type", json!("list"));
    set_field(&mut h, "formula1", json!("a,b"));
    let r = control(&mut h, "engine.execute", json!({"command": "home.deleteSheet", "params": {"sheet": 0}}));
    assert_eq!(r["ok"], json!(true), "{r}");
    let before = clean(&h);
    let r = control(&mut h, "ui.dialog.confirm", json!({}));
    assert_eq!(r["ok"], json!(false), "the sheet at this index is a different sheet: {r}");
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name.as_str()), Some("dataValidation"), "the dialog stays open");
    assert_eq!(clean(&h), before, "the refused confirm wrote nothing");
    assert!(!rejects(&h, 0, "A1"), "nothing landed on the sheet now at index 0");
}

/// Reordering the opened sheet is a workbook change behind the dialog: the revision
/// moves, so the confirm refuses (cancel and reopen is the way through) and writes
/// nothing — even though the user is standing on the same-named sheet.
#[test]
fn confirm_after_reordering_the_opened_sheet_is_refused_until_reopened() {
    let mut h = harness();
    two_sheets(&mut h);
    open_validation(&mut h);
    set_field(&mut h, "type", json!("list"));
    set_field(&mut h, "formula1", json!("a,b"));
    let r = control(&mut h, "engine.execute", json!({"command": "sheet.move", "params": {"sheet": 0, "to": 1}}));
    assert_eq!(r["ok"], json!(true), "{r}");
    let before = clean(&h);
    let r = control(&mut h, "ui.dialog.confirm", json!({}));
    assert_eq!(r["ok"], json!(false), "a moved revision must refuse the stale draft: {r}");
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name.as_str()), Some("dataValidation"), "the dialog stays open");
    assert_eq!(clean(&h), before, "the refused confirm wrote nothing");
    assert!(!rejects(&h, 1, "A1"), "nothing landed on the moved sheet");
    assert!(!rejects(&h, 0, "A1"), "nothing landed on the other sheet");
    // Reopening re-reads the sheet as it now stands, and that dialog confirms.
    let r = control(&mut h, "ui.dialog.cancel", json!({}));
    assert_eq!(r["ok"], json!(true), "{r}");
    let r = control(&mut h, "engine.execute", json!({"command": "selection.set", "params": {"range": "A1"}}));
    assert_eq!(r["ok"], json!(true), "{r}");
    open_validation(&mut h);
    set_field(&mut h, "type", json!("list"));
    set_field(&mut h, "formula1", json!("a,b"));
    let r = control(&mut h, "ui.dialog.confirm", json!({}));
    assert_eq!(r["ok"], json!(true), "the reopened dialog confirms: {r}");
    assert!(rejects(&h, 1, "A1"), "the rule landed on the sheet as reopened");
}

/// Pick range pressed while another sheet is active must not begin picking there: the
/// picked reference would name this dialog's sheet but come from the other one's cells.
/// Back on the dialog's sheet the same button begins the pick normally.
#[test]
fn pick_range_does_not_begin_on_another_sheet() {
    let mut h = harness();
    two_sheets(&mut h);
    open_validation(&mut h);
    set_field(&mut h, "type", json!("list"));
    set_field(&mut h, "formula1", json!("D1:D3"));
    h.run_steps(3);
    let r = control(&mut h, "engine.execute", json!({"command": "sheet.activate", "params": {"sheet": 1}}));
    assert_eq!(r["ok"], json!(true), "{r}");
    h.get_by_label("Pick range").click();
    h.run_steps(3);
    assert!(h.query_by_label("Use range").is_none(), "the picker must not begin on the other sheet");
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name.as_str()), Some("dataValidation"), "the dialog is still open");
    let r = control(&mut h, "engine.execute", json!({"command": "sheet.activate", "params": {"sheet": 0}}));
    assert_eq!(r["ok"], json!(true), "{r}");
    h.get_by_label("Pick range").click();
    h.run_steps(3);
    assert!(h.query_by_label("Use range").is_some(), "the picker begins on the dialog's sheet");
}

/// Switching sheets mid-pick cancels the pick on the next frame (before it can write a
/// reference), keeps the typed draft, and switching back lets that draft confirm.
#[test]
fn switching_sheet_mid_pick_cancels_the_pick_and_keeps_the_draft() {
    let mut h = harness();
    two_sheets(&mut h);
    open_validation(&mut h);
    set_field(&mut h, "type", json!("list"));
    set_field(&mut h, "formula1", json!("D1:D3"));
    h.run_steps(3);
    h.get_by_label("Pick range").click();
    h.run_steps(3);
    assert!(h.query_by_label("Use range").is_some(), "the picker is open");
    let r = control(&mut h, "engine.execute", json!({"command": "sheet.activate", "params": {"sheet": 1}}));
    assert_eq!(r["ok"], json!(true), "{r}");
    h.run_steps(3);
    assert!(h.query_by_label("Use range").is_none(), "the switch cancelled the pick");
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name.as_str()), Some("dataValidation"), "the dialog is still open");
    let r = control(&mut h, "engine.execute", json!({"command": "sheet.activate", "params": {"sheet": 0}}));
    assert_eq!(r["ok"], json!(true), "{r}");
    let r = control(&mut h, "ui.dialog.confirm", json!({}));
    assert_eq!(r["ok"], json!(true), "the untouched draft confirms back on the sheet: {r}");
    assert!(rejects(&h, 0, "A1"), "the typed source was written to the dialog's sheet");
}

/// Deleting the opened sheet and creating a new one under the same name at the same
/// logical spot: uid and name still match, so only the revision tells the stale draft
/// from the sheet it was opened on. The confirm must refuse and write nothing.
#[test]
fn confirm_after_delete_and_recreate_under_the_same_name_is_refused() {
    let mut h = harness();
    two_sheets(&mut h);
    open_validation(&mut h);
    set_field(&mut h, "type", json!("list"));
    set_field(&mut h, "formula1", json!("a,b"));
    let r = control(&mut h, "engine.execute", json!({"command": "home.deleteSheet", "params": {"sheet": 0}}));
    assert_eq!(r["ok"], json!(true), "{r}");
    let r = control(&mut h, "engine.execute", json!({"command": "home.insertSheet", "params": {"name": "Sheet1"}}));
    assert_eq!(r["ok"], json!(true), "{r}");
    let before = clean(&h);
    let r = control(&mut h, "ui.dialog.confirm", json!({}));
    assert_eq!(r["ok"], json!(false), "a same-name replacement is a different sheet: {r}");
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name.as_str()), Some("dataValidation"), "the dialog stays open");
    assert_eq!(clean(&h), before, "the refused confirm wrote nothing");
    assert!(!rejects(&h, 0, "A1"), "nothing landed on Second");
    assert!(!rejects(&h, 1, "A1"), "nothing landed on the recreated sheet");
}

/// At 320x210, pressing the real OK with an empty list source refuses — and the reason
/// is right above the buttons on screen, not hundreds of pixels down the scroll body.
#[test]
fn narrow_window_ok_shows_the_empty_source_error_above_the_buttons() {
    let mut h = harness_at(vec2(320.0, 210.0));
    open_validation(&mut h);
    set_field(&mut h, "type", json!("list"));
    h.run_steps(3);
    h.get_by_label("OK").click();
    h.run_steps(3);
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name.as_str()), Some("dataValidation"), "the dialog stays open");
    let screen = h.ctx.content_rect();
    let err = h.query_by_label("Enter a list of values separated by commas.").expect("the refusal reason is shown");
    let err_rect = err.rect();
    assert!(
        err_rect.min.x >= screen.min.x && err_rect.min.y >= screen.min.y && err_rect.max.x <= screen.max.x && err_rect.max.y <= screen.max.y,
        "the error at {err_rect:?} is outside the window {screen:?}"
    );
    let ok_rect = h.get_by_label("OK").rect();
    assert!(err_rect.max.y <= ok_rect.min.y, "the error sits above OK: {err_rect:?} vs {ok_rect:?}");
    for (label, r) in [("OK", ok_rect), ("Cancel", h.get_by_label("Cancel").rect())] {
        assert!(
            r.min.x >= screen.min.x && r.min.y >= screen.min.y && r.max.x <= screen.max.x && r.max.y <= screen.max.y,
            "the {label} button at {r:?} is outside the window {screen:?}"
        );
    }
}

/// A shown refusal goes stale as soon as the user changes what it was about: typing in
/// the Source field clears it, and so does switching Manual/Cell range mode.
#[test]
fn editing_the_source_and_switching_mode_clear_the_stale_error() {
    let mut h = harness();
    open_validation(&mut h);
    set_field(&mut h, "type", json!("list"));
    let r = control(&mut h, "ui.dialog.confirm", json!({}));
    assert_eq!(r["ok"], json!(false), "{r}");
    h.run_steps(2);
    assert!(h.query_by_label("Enter a list of values separated by commas.").is_some(), "the refusal is shown");
    let field = h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Source");
    field.click();
    field.type_text("a,b");
    h.run_steps(3);
    assert!(h.query_by_label("Enter a list of values separated by commas.").is_none(), "editing the source cleared the stale error");
    assert_eq!(h.state().dialog.as_ref().unwrap().values.get("formula1").cloned(), Some(json!("a,b")));
    set_field(&mut h, "formula1", json!(""));
    let r = control(&mut h, "ui.dialog.confirm", json!({}));
    assert_eq!(r["ok"], json!(false), "{r}");
    h.run_steps(2);
    assert!(h.query_by_label("Enter a list of values separated by commas.").is_some(), "the refusal is shown again");
    h.get_by_label("Cell range").click();
    h.run_steps(3);
    assert!(h.query_by_label("Enter a list of values separated by commas.").is_none(), "switching mode cleared the stale error");
}

/// At 320x210 the list dialog's Source field sits directly under the mode buttons and
/// Pick range shares their row: both stay fully on screen (English labels included)
/// instead of the Source showing only its top edge above the fold.
#[test]
fn narrow_list_dialog_shows_source_and_pick_range() {
    let mut h = harness_at(vec2(320.0, 210.0));
    open_validation(&mut h);
    set_field(&mut h, "type", json!("list"));
    h.run_steps(3);
    let screen = h.ctx.content_rect();
    let within = |r: egui::Rect| r.min.x >= screen.min.x && r.min.y >= screen.min.y && r.max.x <= screen.max.x && r.max.y <= screen.max.y;
    let source = h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Source").rect();
    assert!(within(source), "the Source field at {source:?} is off screen in manual mode");
    set_field(&mut h, "formula1", json!("D1:D3"));
    h.run_steps(3);
    let source = h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Source").rect();
    assert!(within(source), "the Source field at {source:?} is off screen in cell-range mode");
    let pick = h.get_by_label("Pick range").rect();
    assert!(within(pick), "Pick range at {pick:?} is off screen (the English labels must fit the row)");
    for label in ["Manual entry", "Cell range"] {
        let r = h.get_by_label(label).rect();
        assert!(within(r), "the {label} button at {r:?} is off screen");
    }
}

/// A stock list whose input prompt and error alert are off: editing its source through
/// the dialog backfills showInput/showError into the submit and keeps both off, as
/// exactly one undo step (the engine defaults left unmentioned would turn them on).
#[test]
fn editing_a_silenced_list_keeps_show_input_and_show_error_off() {
    let mut h = harness();
    let r = control(
        &mut h,
        "engine.execute",
        json!({"command": "data.validation", "params": {"range": "A1", "type": "list", "formula1": "\"a,b\"", "showInput": false, "showError": false}}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    open_validation(&mut h);
    let d = h.state().dialog.as_ref().unwrap();
    assert_eq!(d.values.get("showInput").cloned(), Some(json!(false)), "the stored showInput is backfilled");
    assert_eq!(d.values.get("showError").cloned(), Some(json!(false)), "the stored showError is backfilled");
    set_field(&mut h, "formula1", json!("a,c"));
    let before = clean(&h);
    let r = control(&mut h, "ui.dialog.confirm", json!({}));
    assert_eq!(r["ok"], json!(true), "{r}");
    let after = clean(&h);
    assert_eq!(after.2, before.2 + 1, "the edit is exactly one undo step");
    assert_eq!(after.0, before.0 + 1, "the confirm journals exactly one data.validation");
    let doc = h.state().session.active().unwrap();
    let at = cella_engine::core::CellRef::parse("A1").unwrap();
    let dv = doc.wb.active().unwrap().validations.iter().find(|d| d.ranges.iter().any(|r| r.contains(at))).expect("the rule is still on A1");
    assert_eq!(dv.f1, "\"a,c\"");
    assert!(!dv.show_input, "the silenced input prompt stays off");
    assert!(!dv.show_error, "the silenced error alert stays off");
}
