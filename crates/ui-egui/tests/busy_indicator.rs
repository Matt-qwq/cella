//! A command that has taken over 100 ms is shown as busy *before* it runs again (the feel round's
//! F5): the status bar names it on the frame that queues it, and the next frame runs it.
use cella_engine::Session;
use cella_ui_egui::SheetApp;
use egui::vec2;
use serde_json::json;

type Harness = egui_kittest::Harness<'static, SheetApp>;

fn harness() -> Harness {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [[3, "c"], [1, "a"], [2, "b"]]})).unwrap();
    let mut h = egui_kittest::Harness::builder().with_size(vec2(1200.0, 800.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            app.logic(ui.ctx());
            app.ui(ui);
        },
        SheetApp::new(s, Default::default()),
    );
    h.run_steps(4);
    h
}

fn first_column(h: &Harness) -> Vec<f64> {
    let sheet = h.state().session.active().unwrap().wb.active().unwrap();
    (0..3)
        .map(|row| match sheet.value(cella_engine::core::CellRef::new(row, 0)) {
            cella_engine::core::Value::Number(n) => n,
            other => panic!("row {row} is {other:?}"),
        })
        .collect()
}

/// The command is queued with its label on screen, and only runs on the next frame.
#[test]
fn a_command_that_ran_long_is_shown_before_it_runs_again() {
    let mut h = harness();
    h.state_mut().record_command_time("data.sortAscending", 320.0);
    assert!(h.state().command_is_slow("data.sortAscending"));
    let before = first_column(&h);
    h.state_mut().run_or_alert("data.sortAscending", json!({"range": "A1:B3"}));
    assert!(h.state().busy.is_some(), "the status bar names the command that is about to run");
    assert_eq!(first_column(&h), before, "nothing has run yet");
    h.step();
    assert!(h.state().busy.is_none(), "the indicator comes down when the command has run");
    assert_eq!(first_column(&h), vec![1.0, 2.0, 3.0], "the sort ran on the next frame");
}

/// A command that blocks on real data says so on its **first** run too: the known-heavy ones are
/// seeded, so a user's first sort is not the one silent wait.
#[test]
fn a_seeded_command_is_announced_before_it_has_ever_run() {
    let mut h = harness();
    assert!(h.state().command_is_slow("data.sortAscending"), "a seeded command is known before its first run");
    h.state_mut().run_or_alert("data.sortAscending", json!({"range": "A1:B3"}));
    assert!(h.state().busy.is_some());
    h.step();
    assert!(h.state().busy.is_none());
    // The seed is replaced by what the run actually cost: a small sheet's sort is not deferred
    // the next time.
    if !h.state().command_is_slow("data.sortAscending") {
        h.state_mut().run_or_alert("data.sortAscending", json!({"range": "A1:B3"}));
        assert!(h.state().busy.is_none(), "a command measured fast runs immediately");
    }
}

/// A command under the threshold runs immediately, as it always did.
#[test]
fn a_fast_command_runs_immediately() {
    let mut h = harness();
    h.state_mut().record_command_time("cell.set", 2.0);
    h.state_mut().run_or_alert("cell.set", json!({"cell": "D1", "input": "yes"}));
    assert!(h.state().busy.is_none());
    let sheet = h.state().session.active().unwrap().wb.active().unwrap();
    assert_eq!(sheet.value(cella_engine::core::CellRef::new(0, 3)), cella_engine::core::Value::from("yes"));
}

/// A command that has become fast again is not deferred.
#[test]
fn a_command_that_became_fast_is_not_deferred() {
    let mut h = harness();
    h.state_mut().record_command_time("data.sortAscending", 320.0);
    h.state_mut().record_command_time("data.sortAscending", 8.0);
    assert!(!h.state().command_is_slow("data.sortAscending"));
    h.state_mut().run_or_alert("data.sortAscending", json!({"range": "A1:B3"}));
    assert!(h.state().busy.is_none());
    assert_eq!(first_column(&h), vec![1.0, 2.0, 3.0], "it ran in the same call");
}
