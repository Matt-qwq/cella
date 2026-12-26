//! H: Data Validation list Source — manual entry vs cell range, and the Pick range
//! sheet picker over the real dialog: drag / Shift-click / arrows / Shift+arrows move
//! only the temporary range, Enter or Use range writes the absolute reference back to
//! the field, the first Esc returns to the dialog and the next Esc cancels it. Picking
//! never touches the real selection, undo, dirty flag or journal; OK submits exactly
//! one `data.validation`, one undo takes it back, and reopening reads the rule back.
//! A two-dimensional pick can be confirmed neither by Use range nor by Enter, Esc
//! keeping the draft it started from; a stored cross-sheet list source (legal for the
//! engine) reopens verbatim but is refused at OK, and cancelling changes nothing.
//!
//! Everything is driven the way a user drives it (label clicks, real pointer drags,
//! real key events through egui_kittest). The only setup shortcuts are the public
//! `SheetApp::open_dialog` (choose the list dialog and its target cell) and seeding a
//! rule through the public `data.validation` command — no private picker state is read.

use cella_engine::Session;
use cella_engine::core::CellRef;
use cella_ui_egui::SheetApp;
use cella_ui_egui::grid::Geo;
use cella_ui_egui::i18n::Language;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, vec2};
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use serde_json::{Value as Json, json};

type Harness = egui_kittest::Harness<'static, SheetApp>;

fn harness() -> Harness {
    harness_with_size(vec2(1200.0, 800.0))
}

fn harness_with_size(size: egui::Vec2) -> Harness {
    let mut s = Session::new();
    s.new_workbook();
    let mut app = SheetApp::new(s, Default::default());
    app.ui.language = Language::En;
    let mut h = Harness::builder().with_size(size).build_ui_state(
        |ui, app: &mut SheetApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        app,
    );
    h.run_steps(4);
    h
}

/// Everything a pick or a cancelled dialog must leave alone, and an OK must move by
/// exactly one step: journal length, `data.validation` runs, dirty, undo/redo, revision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Snapshot {
    journal: usize,
    validation_runs: usize,
    dirty: bool,
    undo: usize,
    redo: usize,
    revision: u64,
}

fn snapshot(h: &Harness) -> Snapshot {
    let doc = h.state().session.active().unwrap();
    Snapshot {
        journal: h.state().session.journal.len(),
        validation_runs: h.state().session.journal.iter().filter(|(id, _)| id == "data.validation").count(),
        dirty: doc.is_dirty(),
        undo: doc.undo.len(),
        redo: doc.redo.len(),
        revision: doc.revision,
    }
}

/// (current range, active cell, anchor cell) as A1 text.
fn selection(h: &Harness) -> (String, String, String) {
    let sel = &h.state().session.active().unwrap().selection;
    (sel.current().a1(), sel.active.a1(), sel.anchor.a1())
}

fn set_selection(h: &mut Harness, cell: &str) {
    h.state_mut().run("selection.set", json!({"cell": cell})).unwrap();
    h.run_steps(2);
}

fn seed_list_rule(h: &mut Harness, range: &str, formula1: &str) {
    h.state_mut().run("data.validation", json!({"range": range, "type": "list", "formula1": formula1})).unwrap();
    h.run_steps(2);
}

/// The stored list rule covering `a1`, if any: its `formula1` exactly as stored.
fn rule_for(h: &Harness, a1: &str) -> Option<String> {
    let cell = CellRef::parse(a1).unwrap();
    h.state()
        .session
        .active()
        .unwrap()
        .wb
        .active()
        .unwrap()
        .validations
        .iter()
        .find(|dv| dv.ranges.iter().any(|r| r.contains(cell)))
        .map(|dv| dv.f1.clone())
}

/// Opens the Data Validation dialog on the List rule through the public entry point.
fn open_list_dialog(h: &mut Harness) {
    h.state_mut().open_dialog("dataValidation", json!({"type": "list"}));
    h.run_steps(4);
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name.as_str()), Some("dataValidation"), "the Data Validation dialog is open");
}

fn source_text(h: &Harness) -> Option<String> {
    h.state().dialog.as_ref().and_then(|d| d.values.get("formula1")).and_then(|v| v.as_str()).map(str::to_string)
}

fn pick_range_visible(h: &Harness) -> bool {
    h.query_by_label("Pick range").is_some()
}

/// The picker floating bar is up (its Use range button is on screen).
fn picker_open(h: &Harness) -> bool {
    h.query_by_label("Use range").is_some()
}

fn bar_shows(h: &Harness, text: &str) -> bool {
    h.query_by_label(text).is_some()
}

/// Puts the Source in Cell range mode (Pick range visible), whichever mode the dialog
/// opened in, by clicking the mode control as a user would.
fn ensure_cell_range(h: &mut Harness) {
    if !pick_range_visible(h) {
        h.get_by_label("Cell range").click();
        h.run_steps(3);
    }
    assert!(pick_range_visible(h), "Cell range mode shows the Pick range button");
}

/// Clicks Pick range and waits until the picker bar is actually up.
fn begin_pick(h: &mut Harness) {
    ensure_cell_range(h);
    h.get_by_label("Pick range").click();
    h.run_steps(3);
    assert!(picker_open(h), "Pick range opens the picker bar");
    assert!(h.state().dialog.is_some(), "the dialog stays behind the picker");
}

fn frame(h: &mut Harness, event: Event) {
    h.input_mut().events.push(event);
    h.run_steps(1);
}

fn point(h: &Harness, a1: &str) -> Pos2 {
    let app = h.state();
    let sheet = app.session.active().unwrap().wb.active().unwrap();
    Geo::new(sheet, app.grid.rect.unwrap(), app.view().scroll).cell_rect(sheet, CellRef::parse(a1).unwrap()).center()
}

fn press_at(h: &mut Harness, cell: &str) {
    let pos = point(h, cell);
    frame(h, Event::PointerMoved(pos));
    frame(h, Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
}

fn drag_to(h: &mut Harness, cell: &str) {
    frame(h, Event::PointerMoved(point(h, cell)));
}

fn release_at(h: &mut Harness, cell: &str) {
    let pos = point(h, cell);
    frame(h, Event::PointerButton { pos, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(2);
}

/// A full press-drag-release from one cell to another, one egui frame per event part.
fn drag(h: &mut Harness, from: &str, to: &str) {
    press_at(h, from);
    drag_to(h, to);
    release_at(h, to);
}

fn click_cell_with_modifiers(h: &mut Harness, cell: &str, modifiers: Modifiers) {
    let pos = point(h, cell);
    frame(h, Event::ModifiersChanged(modifiers));
    frame(h, Event::PointerMoved(pos));
    frame(h, Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, modifiers });
    frame(h, Event::PointerButton { pos, button: PointerButton::Primary, pressed: false, modifiers });
    h.run_steps(2);
}

fn key(h: &mut Harness, k: Key, modifiers: Modifiers) {
    h.input_mut().events.push(Event::Key { key: k, physical_key: Some(k), pressed: true, repeat: false, modifiers });
    h.input_mut().events.push(Event::Key { key: k, physical_key: Some(k), pressed: false, repeat: false, modifiers });
    h.run_steps(2);
}

/// Shift held down, as on a real keyboard: the modifier change is reported first.
fn shift_key(h: &mut Harness, k: Key) {
    frame(h, Event::ModifiersChanged(Modifiers::SHIFT));
    key(h, k, Modifiers::SHIFT);
}

fn release_shift(h: &mut Harness) {
    frame(h, Event::ModifiersChanged(Modifiers::NONE));
}

/// Manual entry <-> Cell range: switching modes keeps the Source text exactly as typed,
/// shows/hides Pick range with the mode, and changes nothing on the sheet.
#[test]
fn manual_and_cell_range_toggle_preserves_the_source_text() {
    let mut h = harness();
    set_selection(&mut h, "B2");
    // A stored manual list reads back unquoted, in Manual entry mode.
    seed_list_rule(&mut h, "B2", "\"Red,Green\"");
    let before = snapshot(&h);
    let sel = selection(&h);

    open_list_dialog(&mut h);
    assert!(!picker_open(&h));
    assert!(!pick_range_visible(&h), "a manual list opens in Manual entry mode, with no Pick range button");
    assert_eq!(source_text(&h), Some("Red,Green".into()), "the stored manual list shows without its quotes");
    assert_eq!(snapshot(&h), before, "opening the dialog writes nothing");
    assert_eq!(selection(&h), sel);

    h.get_by_label("Cell range").click();
    h.run_steps(3);
    assert!(pick_range_visible(&h), "Cell range mode offers Pick range");
    assert_eq!(source_text(&h), Some("Red,Green".into()), "switching to Cell range keeps the typed source as-is");
    assert_eq!(snapshot(&h), before, "switching mode is dialog-only");
    assert_eq!(selection(&h), sel);

    h.get_by_label("Manual entry").click();
    h.run_steps(3);
    assert!(!pick_range_visible(&h), "back in Manual entry, Pick range is gone");
    assert_eq!(source_text(&h), Some("Red,Green".into()), "and the source text is still untouched");
    assert_eq!(snapshot(&h), before);
    assert_eq!(selection(&h), sel);

    // OK in Manual mode stores the quoted literal, as one submitted command.
    h.get_by_label("OK").click();
    h.run_steps(4);
    assert!(h.state().dialog.is_none(), "OK closes the dialog");
    let after = snapshot(&h);
    assert_eq!(after.validation_runs, before.validation_runs + 1, "OK submits data.validation exactly once");
    assert_eq!(after.journal, before.journal + 1);
    assert_eq!(after.undo, before.undo + 1, "the manual submit is one undo step");
    assert_eq!(rule_for(&h, "B2"), Some("\"Red,Green\"".into()), "the manual list is stored as a quoted literal");
}

/// Pick range by mouse: press-drag moves only the temporary range shown in the bar,
/// Shift+click extends it, and Use range writes the final reference into Source —
/// still without touching the sheet, the selection or any history.
#[test]
fn pick_range_drag_and_shift_click_extend_only_the_temp_range_then_use_range_writes_it() {
    let mut h = harness();
    set_selection(&mut h, "B2");
    h.state_mut().run("range.setValues", json!({"range": "D10", "values": [["Red"], ["Green"], ["Blue"]]})).unwrap();
    h.run_steps(2);
    let before = snapshot(&h);
    let sel = selection(&h);

    open_list_dialog(&mut h);
    begin_pick(&mut h);
    assert!(bar_shows(&h, "$B$2"), "the picker starts on the active cell");

    // The picker paints its bar before handling the pointer (it needs the bar's own
    // rect first), so the bar only names the new temp range on the repainted next
    // frame: settle a couple of frames after each pointer stage before asserting.
    press_at(&mut h, "D10");
    h.run_steps(2);
    assert!(bar_shows(&h, "$D$10"), "the first press starts the temp range at D10");
    drag_to(&mut h, "D11");
    h.run_steps(2);
    assert!(bar_shows(&h, "$D$10:$D$11"), "dragging extends the temp range");
    drag_to(&mut h, "D12");
    h.run_steps(2);
    assert!(bar_shows(&h, "$D$10:$D$12"), "the bar names the range actually dragged");
    release_at(&mut h, "D12");

    click_cell_with_modifiers(&mut h, "D14", Modifiers::SHIFT);
    release_shift(&mut h);
    h.run_steps(2);
    assert!(bar_shows(&h, "$D$10:$D$14"), "Shift+click extends the temp range from its anchor");

    assert_eq!(source_text(&h), Some(String::new()), "nothing is written to Source before confirming the pick");
    assert_eq!(snapshot(&h), before, "dragging the pick touches no journal, undo, dirty or revision");
    assert_eq!(selection(&h), sel, "the real selection never moved");

    h.get_by_label("Use range").click();
    h.run_steps(3);
    assert!(!picker_open(&h), "Use range closes the picker");
    assert!(h.state().dialog.is_some(), "and gives the dialog back");
    assert!(pick_range_visible(&h), "back in the dialog, still in Cell range mode");
    assert_eq!(source_text(&h), Some("$D$10:$D$14".into()), "Use range writes the absolute reference into Source");
    assert_eq!(snapshot(&h), before, "confirming the pick is still dialog-only");
    assert_eq!(selection(&h), sel);
}

/// Pick range by keyboard: plain arrows move the single temp cell, Shift+arrows extend
/// it, a plain arrow afterwards moves only the cursor end (anchor stays), and Enter
/// writes the reference and returns to the dialog.
#[test]
fn pick_range_arrows_and_shift_arrows_extend_then_enter_writes_the_source() {
    let mut h = harness();
    set_selection(&mut h, "D10");
    let before = snapshot(&h);
    let sel = selection(&h);

    open_list_dialog(&mut h);
    begin_pick(&mut h);
    assert!(bar_shows(&h, "$D$10"), "the picker starts on the active cell D10");

    key(&mut h, Key::ArrowDown, Modifiers::NONE);
    assert!(bar_shows(&h, "$D$11"), "a plain arrow moves the single temp cell");

    shift_key(&mut h, Key::ArrowDown);
    assert!(bar_shows(&h, "$D$11:$D$12"), "Shift+Down extends the temp range");
    shift_key(&mut h, Key::ArrowDown);
    assert!(bar_shows(&h, "$D$11:$D$13"), "a second Shift+Down extends it further");

    release_shift(&mut h);
    key(&mut h, Key::ArrowUp, Modifiers::NONE);
    assert!(bar_shows(&h, "$D$11:$D$12"), "a plain arrow now moves only the cursor end, the anchor stays");

    assert_eq!(source_text(&h), Some(String::new()), "keys alone write nothing to Source yet");
    assert_eq!(snapshot(&h), before, "keyboard picking touches no history");
    assert_eq!(selection(&h), sel, "the real selection never moved");

    key(&mut h, Key::Enter, Modifiers::NONE);
    h.run_steps(2);
    assert!(!picker_open(&h), "Enter closes the picker");
    assert!(h.state().dialog.is_some(), "Enter returns to the dialog instead of submitting it");
    assert!(pick_range_visible(&h), "the dialog is back in Cell range mode");
    assert_eq!(source_text(&h), Some("$D$11:$D$12".into()), "Enter writes the picked reference into Source");
    assert_eq!(snapshot(&h), before, "Enter in the picker submits nothing");
    assert_eq!(selection(&h), sel);
}

/// Esc is two layers here: the first Esc throws the temp pick away and gives the dialog
/// back (with the Source it already had), the second Esc cancels the dialog. Neither
/// layer writes anything anywhere.
#[test]
fn esc_in_the_picker_returns_to_the_dialog_and_the_next_esc_cancels_without_side_effects() {
    let mut h = harness();
    set_selection(&mut h, "B2");
    let before = snapshot(&h);
    let sel = selection(&h);

    open_list_dialog(&mut h);
    begin_pick(&mut h);
    drag(&mut h, "D10", "D11");
    assert!(bar_shows(&h, "$D$10:$D$11"));
    key(&mut h, Key::Enter, Modifiers::NONE);
    h.run_steps(2);
    assert_eq!(source_text(&h), Some("$D$10:$D$11".into()), "a first confirmed pick lands in Source");
    assert_eq!(snapshot(&h), before);

    // Pick again, somewhere else, then Esc: the new temp range is discarded whole.
    begin_pick(&mut h);
    assert!(bar_shows(&h, "$B$2"), "a fresh pick starts again at the active cell");
    drag(&mut h, "D10", "D13");
    assert!(bar_shows(&h, "$D$10:$D$13"));

    key(&mut h, Key::Escape, Modifiers::NONE);
    h.run_steps(2);
    assert!(!picker_open(&h), "the first Esc closes only the picker");
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name.as_str()), Some("dataValidation"), "the dialog is back");
    assert!(pick_range_visible(&h), "back in the dialog's Cell range mode");
    assert_eq!(source_text(&h), Some("$D$10:$D$11".into()), "Esc keeps the Source the dialog already had");
    assert_eq!(snapshot(&h), before, "the discarded pick wrote nothing");
    assert_eq!(selection(&h), sel);
    assert_eq!(rule_for(&h, "B2"), None, "no rule reached the sheet");

    key(&mut h, Key::Escape, Modifiers::NONE);
    h.run_steps(2);
    assert!(h.state().dialog.is_none(), "the second Esc cancels the dialog itself");
    assert_eq!(snapshot(&h), before, "cancelling writes nothing either");
    assert_eq!(selection(&h), sel);
    assert_eq!(rule_for(&h, "B2"), None);
}

/// The whole flow end to end: pick a range, OK submits it exactly once (one journal
/// entry, one undo step), reopening reads the stored reference back in Cell range
/// mode, and one undo removes the rule — visible on yet another reopen.
#[test]
fn ok_submits_the_picked_list_once_undoes_in_one_step_and_reopens_read_back() {
    let mut h = harness();
    set_selection(&mut h, "B2");
    h.state_mut().run("range.setValues", json!({"range": "D10", "values": [["Red"], ["Green"], ["Blue"]]})).unwrap();
    h.run_steps(2);
    let before = snapshot(&h);
    let sel = selection(&h);

    open_list_dialog(&mut h);
    begin_pick(&mut h);
    drag(&mut h, "D10", "D12");
    assert!(bar_shows(&h, "$D$10:$D$12"));
    h.get_by_label("Use range").click();
    h.run_steps(3);
    assert_eq!(source_text(&h), Some("$D$10:$D$12".into()));
    assert_eq!(snapshot(&h), before, "the pick alone submits nothing");

    h.get_by_label("OK").click();
    h.run_steps(4);
    assert!(h.state().dialog.is_none(), "OK closes the dialog");
    let after_ok = snapshot(&h);
    assert_eq!(after_ok.journal, before.journal + 1, "OK adds exactly one journal entry");
    assert_eq!(after_ok.validation_runs, before.validation_runs + 1, "and it is one data.validation run");
    assert_eq!(after_ok.undo, before.undo + 1, "in one undo step");
    let (id, params) = h.state().session.journal.last().unwrap();
    assert_eq!(id, "data.validation", "the submitted command is data.validation");
    let params: &Json = params;
    assert_eq!(params["type"], json!("list"));
    assert_eq!(params["range"], json!("B2"), "the rule lands on the cell the dialog was opened on");
    assert_eq!(params["formula1"], json!("$D$10:$D$12"), "with the picked reference as submitted");
    assert_eq!(rule_for(&h, "B2"), Some("$D$10:$D$12".into()), "the stored rule holds the picked range");
    assert_eq!(selection(&h), sel, "submitting does not move the selection");

    // Reopen while the rule is stored: it reads back as a Cell range source.
    open_list_dialog(&mut h);
    assert_eq!(
        h.state().dialog.as_ref().and_then(|d| d.values.get("type")).and_then(|v| v.as_str()),
        Some("list"),
        "the reopened dialog is on the stored list rule"
    );
    assert_eq!(source_text(&h), Some("$D$10:$D$12".into()), "the picked reference reads back into Source");
    assert!(pick_range_visible(&h), "a stored reference reopens in Cell range mode");
    h.get_by_label("Cancel").click();
    h.run_steps(3);
    assert!(h.state().dialog.is_none());
    assert_eq!(snapshot(&h), after_ok, "reopening and cancelling writes nothing");

    // One undo takes the whole submit back.
    h.state_mut().run("edit.undo", json!({})).unwrap();
    h.run_steps(3);
    assert_eq!(rule_for(&h, "B2"), None, "one undo removes the picked list rule");
    assert_eq!(snapshot(&h).undo, before.undo, "and consumes exactly the one step OK added");
    assert_eq!(selection(&h), sel);

    // Reopen once more: the undone rule is gone from the dialog too.
    let after_undo = snapshot(&h);
    open_list_dialog(&mut h);
    assert_eq!(source_text(&h), Some(String::new()), "after undo the dialog no longer shows the picked range");
    h.get_by_label("Cancel").click();
    h.run_steps(3);
    assert!(h.state().dialog.is_none());
    assert_eq!(snapshot(&h), after_undo, "that reopen-and-cancel also writes nothing");
}

/// A real two-dimensional drag (more than one row and more than one column) is refused
/// as dragged, never collapsed to one column and never truncated: the hint names the
/// problem, Use range is disabled, Enter does nothing, and Esc throws the whole temp
/// range away, keeping the draft Source the dialog already had.
#[test]
fn a_two_dimensional_pick_confirms_neither_by_use_range_nor_enter_and_esc_keeps_the_draft() {
    let mut h = harness();
    set_selection(&mut h, "B2");
    let before = snapshot(&h);
    let sel = selection(&h);

    // Land a valid draft source first, so Esc has a draft to keep.
    open_list_dialog(&mut h);
    begin_pick(&mut h);
    drag(&mut h, "D10", "D11");
    key(&mut h, Key::Enter, Modifiers::NONE);
    h.run_steps(2);
    assert_eq!(source_text(&h), Some("$D$10:$D$11".into()), "the valid first pick is the draft");
    assert_eq!(snapshot(&h), before);

    // Drag a genuine rectangle this time: D10:E12.
    begin_pick(&mut h);
    press_at(&mut h, "D10");
    h.run_steps(2);
    drag_to(&mut h, "E11");
    h.run_steps(2);
    drag_to(&mut h, "E12");
    h.run_steps(2);
    release_at(&mut h, "E12");
    h.run_steps(2);

    assert!(picker_open(&h), "the picker is still up");
    assert!(bar_shows(&h, "$D$10:$E$12"), "the bar names the two-dimensional range exactly as dragged");
    assert!(bar_shows(&h, "Pick one row or one column"), "the hint says why it cannot be used");
    assert!(h.get_by_label("Use range").accesskit_node().is_disabled(), "Use range is disabled for a two-dimensional pick");
    assert_eq!(snapshot(&h), before);
    assert_eq!(selection(&h), sel);

    // Clicking the disabled Use range confirms nothing and writes nothing.
    h.get_by_label("Use range").click();
    h.run_steps(3);
    assert!(picker_open(&h), "Use range on a two-dimensional pick does not confirm");
    assert!(bar_shows(&h, "$D$10:$E$12"), "the temp range is still the rectangle dragged");
    assert_eq!(source_text(&h), Some("$D$10:$D$11".into()), "the draft source is untouched");
    assert_eq!(snapshot(&h), before);
    assert_eq!(selection(&h), sel);

    // Enter refuses too: no formula1 write, the picker stays on its hint.
    key(&mut h, Key::Enter, Modifiers::NONE);
    h.run_steps(2);
    assert!(picker_open(&h), "Enter on a two-dimensional pick does not confirm either");
    assert!(bar_shows(&h, "$D$10:$E$12"));
    assert_eq!(source_text(&h), Some("$D$10:$D$11".into()), "Enter wrote nothing to the draft");
    assert_eq!(snapshot(&h), before);
    assert_eq!(selection(&h), sel);

    // Esc discards the rectangle whole and gives the dialog back with its draft intact.
    key(&mut h, Key::Escape, Modifiers::NONE);
    h.run_steps(2);
    assert!(!picker_open(&h), "Esc closes the picker");
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name.as_str()), Some("dataValidation"), "the dialog is back");
    assert!(pick_range_visible(&h), "back in the dialog's Cell range mode");
    assert!(!bar_shows(&h, "$D$10:$E$12"), "the discarded rectangle is gone");
    assert_eq!(source_text(&h), Some("$D$10:$D$11".into()), "Esc kept the draft source, not the rectangle");
    assert_eq!(snapshot(&h), before, "the refused pick wrote nothing anywhere");
    assert_eq!(selection(&h), sel);
    assert_eq!(rule_for(&h, "B2"), None, "no rule reached the sheet");
}

/// A list rule the engine happily stores with a cross-sheet source
/// (`Sheet2!$D$1:$D$3`, created through `data.validation`) reopens in the dialog
/// verbatim, but OK refuses it — the dialog's Source must be same-sheet — and the
/// refusal, like cancelling afterwards, leaves the stored rule and every snapshot
/// counter exactly as they were.
#[test]
fn an_existing_cross_sheet_list_rule_reopens_verbatim_ok_is_refused_and_cancel_keeps_it() {
    let mut h = harness();
    h.state_mut().session.execute("home.insertSheet", json!({"name": "Sheet2"})).unwrap();
    h.state_mut().session.execute("sheet.activate", json!({"sheet": "Sheet2"})).unwrap();
    h.state_mut().run("range.setValues", json!({"range": "D1", "values": [["North"], ["South"], ["East"]]})).unwrap();
    h.state_mut().session.execute("sheet.activate", json!({"sheet": "Sheet1"})).unwrap();
    h.run_steps(2);
    set_selection(&mut h, "B2");
    seed_list_rule(&mut h, "B2", "Sheet2!$D$1:$D$3");
    assert_eq!(rule_for(&h, "B2"), Some("Sheet2!$D$1:$D$3".into()), "the engine stored the cross-sheet source");
    let before = snapshot(&h);
    let sel = selection(&h);

    open_list_dialog(&mut h);
    assert_eq!(source_text(&h), Some("Sheet2!$D$1:$D$3".into()), "the stored source reopens verbatim, sheet name and all");
    assert!(pick_range_visible(&h), "it reopens as a cell-range source");
    assert!(
        h.query_by_label("The list source must be on the same sheet: remove the sheet name.").is_none(),
        "no refusal is shown before OK is pressed"
    );
    assert_eq!(snapshot(&h), before, "opening the dialog wrote nothing");

    h.get_by_label("OK").click();
    h.run_steps(4);
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name.as_str()), Some("dataValidation"), "OK is refused: the dialog stays open");
    assert!(
        h.query_by_label("The list source must be on the same sheet: remove the sheet name.").is_some(),
        "the refusal names the cross-sheet source"
    );
    assert_eq!(snapshot(&h), before, "the refused OK submitted nothing");
    assert_eq!(rule_for(&h, "B2"), Some("Sheet2!$D$1:$D$3".into()), "the stored rule is unchanged");
    assert_eq!(selection(&h), sel);

    h.get_by_label("Cancel").click();
    h.run_steps(3);
    assert!(h.state().dialog.is_none(), "Cancel closes the dialog");
    assert_eq!(snapshot(&h), before, "cancelling changed no journal, undo, dirty or revision");
    assert_eq!(rule_for(&h, "B2"), Some("Sheet2!$D$1:$D$3".into()), "the cross-sheet rule survives the cancelled dialog");
    assert_eq!(selection(&h), sel);
}

/// The view scroll the picker follows and restores (view-only state, never sheet data).
fn scroll_of(h: &Harness) -> egui::Vec2 {
    h.state().view().scroll
}

/// Whether the whole cell rectangle sits inside the cells area of the current frame's
/// geometry — the endpoint the picker scrolled after is fully visible, not half-clipped.
/// On failure it prints the geometry it measured (cells vs cell rect, scroll, zoom and
/// the picker bar text) so a short-viewport miss can be diagnosed from the log alone:
/// cells height vs one row height also shows whether this viewport fits a whole row.
fn cell_fully_visible(h: &Harness, a1: &str) -> bool {
    let app = h.state();
    let sheet = app.session.active().unwrap().wb.active().unwrap();
    let geo = app.grid.geo.as_ref().unwrap();
    let rect = geo.cell_rect(sheet, CellRef::parse(a1).unwrap());
    let visible = geo.cells.contains_rect(rect);
    if !visible {
        eprintln!(
            "[cell_fully_visible] {a1} not whole-cell visible: cells={:?} (height {:.1}) cell_rect={:?} (height {:.1}) scroll={:?} z={} bar_text_shown={} picker_open={}",
            geo.cells,
            geo.cells.height(),
            rect,
            rect.height(),
            app.view().scroll,
            geo.z,
            h.query_by_label("$D$1:$D$11").is_some(),
            picker_open(h),
        );
    }
    visible
}

fn shift_down_times(h: &mut Harness, times: usize) {
    for _ in 0..times {
        shift_key(h, Key::ArrowDown);
    }
    // The reveal set by the last key frame is consumed by the grid on the next one.
    h.run_steps(2);
}

/// In a 320x210 window only a row or two is visible, so repeated Shift+Down runs the
/// picker's far endpoint far past the bottom (D1 -> D11): the view must follow it
/// whole-cell into view while picking, and every exit path — Esc, Enter, Use range —
/// must bounce the scroll back to the exact pre-pick value, draft and data untouched.
#[test]
fn pick_range_shift_down_past_the_visible_area_follows_the_endpoint_and_exit_restores_the_scroll() {
    let mut h = harness_with_size(vec2(320.0, 210.0));
    set_selection(&mut h, "D1");
    // A stored cell-range rule: the dialog opens in Cell range mode with this draft.
    seed_list_rule(&mut h, "D1", "$D$5:$D$7");
    h.run_steps(2);
    let original_scroll = scroll_of(&h);
    let before = snapshot(&h);
    let sel = selection(&h);
    assert_eq!(rule_for(&h, "D1"), Some("$D$5:$D$7".into()));

    open_list_dialog(&mut h);
    assert_eq!(source_text(&h), Some("$D$5:$D$7".into()), "the stored draft source");
    begin_pick(&mut h);
    assert!(bar_shows(&h, "$D$1"), "the picker starts on the active cell D1");
    assert_eq!(scroll_of(&h), original_scroll, "entering the picker has not scrolled yet");

    shift_down_times(&mut h, 10);
    assert!(bar_shows(&h, "$D$1:$D$11"), "Shift+Down extended the temp range down to D11");
    assert!(scroll_of(&h).y > original_scroll.y, "the view scrolled down after the endpoint");
    assert!(cell_fully_visible(&h, "D11"), "the endpoint D11 is whole-cell visible");
    assert_eq!(snapshot(&h), before, "following the endpoint wrote no data or log");
    assert_eq!(selection(&h), sel, "the real selection never moved");
    assert_eq!(source_text(&h), Some("$D$5:$D$7".into()), "still only the temp range moved");

    // Esc: the scroll bounces back to the pre-pick value, draft and selection intact.
    release_shift(&mut h);
    key(&mut h, Key::Escape, Modifiers::NONE);
    h.run_steps(2);
    assert!(!picker_open(&h), "Esc closes the picker");
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name.as_str()), Some("dataValidation"), "the dialog is back");
    assert_eq!(scroll_of(&h), original_scroll, "Esc restored the original scroll exactly");
    assert_eq!(source_text(&h), Some("$D$5:$D$7".into()), "Esc kept the draft source");
    assert_eq!(snapshot(&h), before);
    assert_eq!(selection(&h), sel);

    // Re-pick the same way and confirm with Enter: the scroll bounces back too.
    begin_pick(&mut h);
    shift_down_times(&mut h, 10);
    assert!(bar_shows(&h, "$D$1:$D$11"), "the temp range reached D11 again");
    assert!(scroll_of(&h).y > original_scroll.y, "the view followed the endpoint again");
    assert!(cell_fully_visible(&h, "D11"), "the endpoint is whole-cell visible again");
    release_shift(&mut h);
    key(&mut h, Key::Enter, Modifiers::NONE);
    h.run_steps(2);
    assert!(!picker_open(&h), "Enter confirms the pick");
    assert_eq!(scroll_of(&h), original_scroll, "confirming bounced the scroll back exactly");
    assert_eq!(source_text(&h), Some("$D$1:$D$11".into()), "Enter wrote the followed range into the draft");
    assert_eq!(snapshot(&h), before, "confirming the pick submitted nothing");
    assert_eq!(selection(&h), sel);

    // And once more by Use range, the third exit path.
    begin_pick(&mut h);
    shift_down_times(&mut h, 10);
    assert!(scroll_of(&h).y > original_scroll.y, "the view followed the endpoint a third time");
    assert!(cell_fully_visible(&h, "D11"));
    h.get_by_label("Use range").click();
    h.run_steps(3);
    assert!(!picker_open(&h), "Use range confirms the pick");
    assert_eq!(scroll_of(&h), original_scroll, "Use range restored the original scroll exactly");
    assert_eq!(source_text(&h), Some("$D$1:$D$11".into()));
    assert_eq!(snapshot(&h), before);
    assert_eq!(selection(&h), sel);
    assert_eq!(rule_for(&h, "D1"), Some("$D$5:$D$7".into()), "no pick reached the stored rule without OK");
}
