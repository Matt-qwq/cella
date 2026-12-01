//! The motion round's first slice: a save that says what it is doing, and a copied range whose
//! dashes march (unless reduced motion is on).
use cella_engine::Session;
use cella_ui_egui::SheetApp;
use egui::vec2;
use serde_json::json;

fn harness(setup: impl FnOnce(&mut Session)) -> egui_kittest::Harness<'static, SheetApp> {
    let mut session = Session::new();
    session.new_workbook();
    setup(&mut session);
    let mut h = egui_kittest::Harness::builder().with_size(vec2(1200.0, 800.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            app.logic(ui.ctx());
            app.ui(ui);
        },
        SheetApp::new(session, Default::default()),
    );
    h.run_steps(3);
    h
}

/// A workbook whose save really does block: 200,000 stored cells (A1:CV2000, over the 150,000
/// threshold). Set in one call, so the test spends its time in the save, not in filling.
fn big(s: &mut Session) {
    let values: Vec<Vec<serde_json::Value>> = (0..2000u32).map(|r| (0..100u32).map(|c| json!(r * 100 + c)).collect()).collect();
    s.execute("range.setValues", json!({"range": "A1:CV2000", "values": values})).expect("a big block");
}

#[test]
fn a_big_save_is_announced_then_confirmed() {
    let mut h = harness(big);
    let dir = std::env::temp_dir().join(format!("cella-motion-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join("big.xlsx");
    let _ = std::fs::remove_file(&path);
    assert!(h.state().save_is_likely_slow(), "the cell count says the workbook is big");
    h.state_mut().run_or_alert("file.save", json!({"path": path.display().to_string()}));
    let busy = h.state().busy.clone().expect("the save is announced before it blocks");
    assert_eq!(busy.label, "Saving", "{}", busy.label);
    assert!(busy.fraction.is_some(), "a save knows it has stages");
    assert!(!path.exists(), "nothing is written in the frame that announces it");
    h.step();
    assert!(h.state().busy.is_none(), "the bar comes down when the file is written");
    assert!(path.exists(), "and the file is there");
    assert_eq!(h.state().toast.as_ref().map(|t| t.0.as_str()), Some("Saved"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_small_save_stays_immediate() {
    let mut h = harness(|s| {
        s.execute("cell.set", json!({"cell": "A1", "input": "1"})).expect("a value");
    });
    let dir = std::env::temp_dir().join(format!("cella-motion-small-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join("small.xlsx");
    let _ = std::fs::remove_file(&path);
    assert!(!h.state().save_is_likely_slow());
    h.state_mut().run_or_alert("file.save", json!({"path": path.display().to_string()}));
    assert!(h.state().busy.is_none(), "no bar for a file that saves in one frame");
    assert!(path.exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_copy_border_marches_unless_motion_is_reduced() {
    // The offset walks one 8-point period every half second at 16 points a second.
    let a = cella_ui_egui::grid::ants_offset(0.0, false);
    let b = cella_ui_egui::grid::ants_offset(250.0, false);
    let c = cella_ui_egui::grid::ants_offset(500.0, false);
    assert_eq!(a, 0.0);
    assert!((b - 4.0).abs() < 0.01, "250 ms is half a period: {b}");
    assert!(c < 0.01, "500 ms wraps to the start: {c}");
    assert_eq!(cella_ui_egui::grid::ants_offset(1234.0, true), 0.0, "reduced motion parks the dashes");
}

/// The toast's entrance and exit are a function of age, so a dropped frame cannot skip the motion.
#[test]
fn the_toast_fades_in_and_out() {
    use cella_ui_egui::widgets::{TOAST_IN_MS, TOAST_MS, TOAST_OUT_MS, toast_alpha, toast_rise};
    assert!(toast_alpha(0.0, false) < 0.01, "born transparent");
    assert!((toast_alpha(TOAST_IN_MS, false) - 1.0).abs() < 0.01, "opaque after the entrance");
    assert!((toast_alpha(1000.0, false) - 1.0).abs() < 0.01, "and stays there");
    assert!(toast_alpha(TOAST_MS - 1.0, false) < 0.05, "gone by the end of its life");
    assert!(toast_alpha(30.0, false) < toast_alpha(60.0, false), "the entrance is monotone");
    assert_eq!(toast_alpha(0.0, false), 0.0);
    // Reduced motion: the toast appears and disappears, it just does not fade or rise.
    assert_eq!(toast_alpha(0.0, true), 1.0);
    assert_eq!(toast_alpha(TOAST_MS - 1.0, true), 1.0);
    assert_eq!(toast_rise(0.0, true), 0.0);
    assert!((toast_rise(0.0, false) - 6.0).abs() < 0.01, "starts six pixels low");
    assert!(toast_rise(TOAST_IN_MS, false) < 0.01, "and rises into place");
    assert_eq!(TOAST_OUT_MS, 180.0, "the exit is slower than the entrance");
    assert!(TOAST_OUT_MS > TOAST_IN_MS);
}

#[test]
fn reduced_motion_is_a_saved_preference() {
    let mut ui = cella_ui_egui::UiState::default();
    assert!(!ui.reduce_motion);
    ui.reduce_motion = true;
    let text = serde_json::to_string(&ui).expect("serialize");
    let back: cella_ui_egui::UiState = serde_json::from_str(&text).expect("deserialize");
    assert!(back.reduce_motion);
    let old: cella_ui_egui::UiState = serde_json::from_str(r#"{"dark": true}"#).expect("old prefs");
    assert!(!old.reduce_motion);
    let mut h = harness(|_| {});
    assert_eq!(h.state_mut().run("options.reduceMotion", json!({"on": true})), Ok(json!({"on": true})));
    assert!(h.state().ui.reduce_motion);
}
