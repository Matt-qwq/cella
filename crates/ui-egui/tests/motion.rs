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
    // This is the frame that announces the save: the card is up with this file's count and is
    // modal. The write runs on a worker, so a fast save may go straight to the toast; no later
    // frame is required to exist.
    let busy = h.state().busy.clone().expect("the save is announced before it blocks");
    assert_eq!(busy.label, "Saving", "{}", busy.label);
    assert!(busy.modal, "the save card covers the window");
    assert!(busy.detail.contains("big.xlsx"), "the card names the file: {:?}", busy.detail);
    assert!(busy.detail.contains("cells"), "the card names what it is writing: {:?}", busy.detail);
    // A fraction is checked only when one is observed: whether the writer ever reports one is
    // save_progress.rs's subject, not a requirement on any particular frame here.
    assert!(busy.fraction.is_none_or(|f| (0.0..=1.0).contains(&f)), "a save's fraction stays a fraction: {:?}", busy.fraction);
    // Drive frames until the worker answers, within a bound, as save_progress.rs does.
    let mut frames = 0;
    while h.state().toast.is_none() && frames < 400 {
        h.run_steps(1);
        frames += 1;
        if let Some(busy) = h.state().busy.as_ref()
            && let Some(fraction) = busy.fraction
        {
            assert!((0.0..=1.0).contains(&fraction), "save progress stays a fraction: {fraction}");
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(h.state().toast.is_some(), "the save finishes within 400 frames ({frames} run)");
    assert!(h.state().busy.is_none(), "the bar comes down when the file is written");
    assert!(path.exists(), "and the file is there");
    let toast = h.state().toast.as_ref().map(|t| t.0.as_str()).unwrap_or_default();
    assert!(toast.starts_with("Saved "), "the save is confirmed: {toast:?}");
    assert!(toast.contains("big.xlsx"), "the toast names the file: {toast:?}");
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
    const { assert!(TOAST_OUT_MS > TOAST_IN_MS) };
}

/// Undo marks what it changed: the range the engine restored the selection to, and a status-bar
/// line that names it, so the answer is there even when the range is bigger than the window.
#[test]
fn undo_marks_what_it_changed() {
    let mut h = harness(|s| {
        // The selection is where the edit happens: the undo entry records it and restores it.
        s.execute("selection.set", json!({"range": "C5"})).expect("the cell is selected");
        s.execute("cell.set", json!({"cell": "C5", "input": "42"})).expect("a value");
    });
    assert!(h.state().grid.flash.is_none(), "nothing flashed yet");
    h.state_mut().run_or_alert("edit.undo", json!({}));
    let flash = h.state().grid.flash.clone().expect("the undo marks the cell it restored");
    assert_eq!(flash.range, cella_engine::core::RangeRef::cell(cella_engine::core::CellRef::new(4, 2)));
    let (note, _) = h.state().flash_note.clone().expect("a status-bar line");
    assert!(note.ends_with("C5"), "{note}");
}

/// A change bigger than the window gets a marker, not a border: a million-row range has no visible
/// edge, and the paint is one 18x18 square instead of anything proportional to the range.
#[test]
fn a_change_bigger_than_the_window_is_a_marker() {
    use cella_ui_egui::grid::{FlashKind, flash_kind};
    let viewport = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1200.0, 700.0));
    let small = egui::Rect::from_min_size(egui::pos2(100.0, 100.0), egui::vec2(200.0, 80.0));
    assert_eq!(flash_kind(small, viewport), FlashKind::Range);
    let tall = egui::Rect::from_min_size(egui::pos2(100.0, 20.0), egui::vec2(60.0, 690.0));
    assert_eq!(flash_kind(tall, viewport), FlashKind::Marker, "a million rows is taller than the screen");
}

/// A drag preview arrives over 90 ms instead of popping in: at full weight on the first pixel of
/// movement the target outline reads as if the drop had already happened. Reduced motion is there
/// from the first frame, only still.
#[test]
fn a_drag_preview_arrives_instead_of_popping() {
    use cella_ui_egui::grid::{PREVIEW_MS, preview_weight};
    assert_eq!(preview_weight(0.0, false), 0.0, "born invisible");
    let half = preview_weight(PREVIEW_MS / 2.0, false);
    assert!((0.3..0.7).contains(&half), "half arrived at half the time: {half}");
    assert!((preview_weight(PREVIEW_MS, false) - 1.0).abs() < 0.001, "full weight after 90 ms");
    assert!(preview_weight(10.0, false) < preview_weight(20.0, false), "the entrance is monotone");
    assert_eq!(preview_weight(0.0, true), 1.0, "reduced motion paints it at once");
}

/// A recalculation that was big last time says how big before it blocks again. The bar cannot
/// move while the pass holds the frame, so the count is the only progress there is — and a pass
/// small enough to be a frame keeps the plain command name.
#[test]
fn a_recalculation_says_how_big_it_is() {
    let mut big = harness(|_| {});
    big.state_mut().session.doc_mut().expect("a document").calc.last_recalc_cells = 1_048_576;
    big.state_mut().run_or_alert("formulas.calculateNow", json!({}));
    assert_eq!(big.state().busy.as_ref().expect("the pass is announced").label, "Recalculating 1,048,576 cells…");

    let mut small = harness(|_| {});
    small.state_mut().session.doc_mut().expect("a document").calc.last_recalc_cells = 1_000;
    small.state_mut().run_or_alert("formulas.calculateNow", json!({}));
    assert_eq!(small.state().busy.as_ref().expect("the pass is announced").label, "Calculate Now…");

    // The count belongs to the recalculation, not to whatever runs next.
    let mut other = harness(|_| {});
    other.state_mut().session.doc_mut().expect("a document").calc.last_recalc_cells = 1_048_576;
    other.state_mut().run_or_alert("data.sortAscending", json!({"range": "A1:A2"}));
    assert!(!other.state().busy.as_ref().expect("the sort is announced").label.contains("Recalculating"));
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
