//! E2h probe: a successful typed pivot confirmation must not become an
//! F4-repeatable action (and must not fall back to the previous action),
//! while ordinary `app.run` dispatches keep their F4 behaviour. Driven
//! through a real `SheetApp` harness with real F4 key events.

use cella_engine::Session;
use cella_engine::core::CellRef;
use cella_ui_egui::SheetApp;
use cella_ui_egui::command_fit::pivot_confirm::prepare_pivot_confirm;
use egui::{Event, Modifiers};
use serde_json::json;

type Harness = egui_kittest::Harness<'static, SheetApp>;

fn mixed_session() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Region", "Sales"], ["East", 10], ["West", 20], ["North", 30]]})).unwrap();
    s.execute("selection.set", json!({"range": "A1:B4"})).unwrap();
    let d = s.doc_mut().unwrap();
    d.saved = d.wb.clone();
    d.undo.clear();
    d.redo.clear();
    s
}

fn harness() -> Harness {
    let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(900.0, 700.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            app.logic(ui.ctx());
            app.ui(ui);
        },
        SheetApp::new(mixed_session(), Default::default()),
    );
    h.run_steps(4);
    h
}

fn key(h: &mut Harness, k: egui::Key) {
    h.input_mut().events.push(Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE });
    h.run_steps(2);
    h.input_mut().events.push(Event::Key { key: k, physical_key: None, pressed: false, repeat: false, modifiers: Modifiers::NONE });
    h.run_steps(2);
}

fn pivot_total(h: &Harness) -> usize {
    h.state().session.active().unwrap().wb.sheets.iter().map(|sh| sh.pivots.len()).sum()
}

fn bold_at(h: &Harness, a1: &str) -> bool {
    let d = h.state().session.active().unwrap();
    let sh = d.wb.active().unwrap();
    let c = CellRef::parse(a1).unwrap();
    d.wb.styles.get(sh.style_id(c)).font.bold
}

/// Bold B2 through the real dispatch path so F4 has a previous action.
fn bold_b2(h: &mut Harness) {
    h.state_mut().session.execute("selection.set", json!({"range": "B2"})).unwrap();
    h.state_mut().run("home.bold", json!({"range": "B2"})).unwrap();
    assert!(bold_at(h, "B2"));
    h.state_mut().session.execute("selection.set", json!({"range": "A1:B4"})).unwrap();
}

#[test]
fn e2h_confirm_success_then_f4_replays_nothing_not_even_previous_action() {
    let mut h = harness();
    bold_b2(&mut h);
    let mut plan = prepare_pivot_confirm(&h.state().session, "Region", "Sales").expect("preview");
    plan.confirm(h.state_mut()).expect("confirm");
    assert_eq!(pivot_total(&h), 1);
    assert_eq!(h.state().session.active().unwrap().wb.sheets.len(), 2);
    let journal_before = h.state().session.journal.len();
    h.run_steps(6);

    // Observable behaviour first: the assertions above the cache check must
    // be the ones a red run fails on (a second pivot / a dispatched journal
    // entry), not an internal slot inspection.
    key(&mut h, egui::Key::F4);
    assert_eq!(pivot_total(&h), 1, "F4 must not build a second pivot");
    assert_eq!(h.state().session.active().unwrap().wb.sheets.len(), 2);
    assert_eq!(h.state().session.journal.len(), journal_before, "F4 dispatched nothing");
    // No fallback dispatch happened: any replay (pivot or the previous
    // bold) would have journaled. (A3 boldness itself is not used here:
    // pivot rendering bolds its own header cells.)
    assert!(h.state().last_action.is_none(), "typed confirm leaves no F4 repeat behind");

    // The confirmed pivot still undoes/redoes in one step.
    h.state_mut().session.execute("edit.undo", json!({})).unwrap();
    assert_eq!(pivot_total(&h), 0);
    h.state_mut().session.execute("edit.redo", json!({})).unwrap();
    assert_eq!(pivot_total(&h), 1);
}

#[test]
fn e2h_failed_confirm_preserves_previous_f4_action() {
    let mut h = harness();
    bold_b2(&mut h);
    let mut plan = prepare_pivot_confirm(&h.state().session, "Region", "Sales").expect("preview");
    h.state_mut().session.execute("cell.set", json!({"cell": "B2", "input": "99"})).unwrap();
    assert!(plan.confirm(h.state_mut()).is_err(), "stale preview must refuse");
    h.state_mut().session.execute("selection.set", json!({"range": "A2"})).unwrap();
    key(&mut h, egui::Key::F4);
    assert!(bold_at(&h, "A2"), "F4 still repeats the pre-preview bold action");
}

#[test]
fn e2h_unconfirmed_prepare_preserves_previous_f4_action() {
    let mut h = harness();
    bold_b2(&mut h);
    let plan = prepare_pivot_confirm(&h.state().session, "Region", "Sales").expect("preview");
    drop(plan);
    h.state_mut().session.execute("selection.set", json!({"range": "A2"})).unwrap();
    key(&mut h, egui::Key::F4);
    assert!(bold_at(&h, "A2"), "F4 still repeats the pre-preview bold action");
}

#[test]
fn e2h_direct_app_run_insert_keeps_f4_compatibility() {
    // Ordinary programmatic dispatch is unchanged: a direct app.run of the
    // same command is still F4-repeatable. Only the typed panel confirm
    // above is one-shot.
    let mut h = harness();
    h.state_mut().run("insert.pivotTable", json!({"source": "Sheet1!A1:B4", "rows": ["Region"], "values": ["Sales"]})).unwrap();
    assert_eq!(pivot_total(&h), 1);
    h.run_steps(6);
    key(&mut h, egui::Key::F4);
    assert_eq!(pivot_total(&h), 2, "direct app.run dispatch remains F4-repeatable");
}
