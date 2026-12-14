//! Saving a workbook that cannot be quick says so before it blocks, and says what it did after.
//!
//! The frame that presses Ctrl+S puts the card up; the save itself runs at the top of the next
//! frame, so the window shows the card for as long as the write takes. Without it a save of a
//! large sheet is a window that stops answering, which is indistinguishable from a crash.

use cella_engine::Session;
use cella_ui_egui::SheetApp;
use serde_json::json;

type Harness = egui_kittest::Harness<'static, SheetApp>;

/// A workbook with enough cells that a save is not a frame, already saved once so it has a path.
fn big_session(path: &std::path::Path) -> Session {
    let mut session = Session::new();
    session.new_workbook();
    let rows: Vec<Vec<String>> = (0..400).map(|r| (0..400).map(|c| format!("r{r}c{c}")).collect()).collect();
    session.execute("range.setValues", json!({"range": "A1", "values": rows})).unwrap();
    session.execute("file.save", json!({"path": path.to_string_lossy()})).unwrap();
    session
}

fn harness(session: Session) -> Harness {
    let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1400.0, 900.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        SheetApp::new(session, Default::default()),
    );
    h.run_steps(3);
    h
}

/// What the ribbon's Save button and Ctrl+S both end up calling: the interface path, which is the
/// one that announces a blocking command before running it.
fn press_save(h: &mut Harness) {
    h.state_mut().run_or_alert("file.save", serde_json::json!({}));
}

#[test]
fn a_slow_save_says_it_is_saving_before_it_blocks() {
    let path = std::env::temp_dir().join("cella-save-progress.xlsx");
    let mut session = big_session(&path);
    session.execute("cell.set", json!({"cell": "A1", "input": "dirty"})).unwrap();
    let mut h = harness(session);
    press_save(&mut h);
    // The click ends with the card up and the save queued: this is the state the frame paints, and
    // the card is what the window shows while the next frame writes the file.

    let busy = h.state().busy.clone().expect("a blocking save announces itself");
    assert!(busy.modal, "the save card covers the window, not the status bar");
    assert_eq!(busy.label, "Saving");
    assert!(busy.detail.contains("cells"), "the card names what it is writing: {:?}", busy.detail);

    // The worker writes; the frames keep coming while it does, and the card carries the count.
    let mut frames = 0;
    let mut saw_fraction = false;
    while h.state().toast.is_none() && frames < 400 {
        h.run_steps(1);
        frames += 1;
        saw_fraction |= h.state().busy.as_ref().is_some_and(|b| b.fraction.is_some());
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(saw_fraction, "the writer reported no progress at all");
    assert!(frames > 0 && frames < 400, "the save never finished ({frames} frames)");
    assert!(h.state().busy.is_none(), "the card goes when the bytes are on disk");
    let (text, _) = h.state().toast.clone().expect("a save says what it did");
    assert!(text.starts_with("Saved "), "unexpected toast {text:?}");
    assert!(text.contains("MB"), "the toast carries the size: {text:?}");
    let _ = std::fs::remove_file(&path);
}
