//! Opening a big workbook reads it on a worker thread, so the card over the sheet moves.
//!
//! The read and the parse used to run where the frames do: the window stopped answering for as
//! long as the file took and nothing on screen said why.

use cella_engine::Session;
use cella_ui_egui::SheetApp;
use serde_json::json;

type Harness = egui_kittest::Harness<'static, SheetApp>;

fn harness() -> Harness {
    let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1400.0, 900.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        SheetApp::new(Session::new(), Default::default()),
    );
    h.run_steps(3);
    h
}

#[test]
fn a_big_open_reads_in_the_background_and_says_when_it_is_done() {
    // Big enough to announce (the threshold is 2 MB): 800 x 800 cells of text.
    let path = std::env::temp_dir().join("cella-open-progress.xlsx");
    let mut source = Session::new();
    source.new_workbook();
    let rows: Vec<Vec<String>> = (0..800).map(|r| (0..800).map(|c| format!("row{r}col{c}")).collect()).collect();
    source.execute("range.setValues", json!({"range": "A1", "values": rows})).unwrap();
    source.execute("file.save", json!({"path": path.to_string_lossy()})).unwrap();
    let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    assert!(size > 2 * 1024 * 1024, "the fixture is {size} bytes, too small to announce");

    let mut h = harness();
    h.state_mut().open_path(path.to_str().unwrap());
    // The call ends with the card up and the read queued on a worker.
    let busy = h.state().busy.clone().expect("a big open announces itself");
    assert!(busy.modal, "the open card covers the window");
    assert_eq!(busy.label, "Opening");
    assert!(busy.detail.contains("MB"), "the card names the file and its size: {:?}", busy.detail);

    let mut frames = 0;
    let mut saw_fraction = false;
    while h.state().toast.is_none() && frames < 800 {
        h.run_steps(1);
        frames += 1;
        saw_fraction |= h.state().busy.as_ref().is_some_and(|b| b.fraction.is_some());
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(saw_fraction, "the reader reported no progress at all");
    assert!(frames < 800, "the open never finished ({frames} frames)");
    assert!(h.state().busy.is_none(), "the card goes once the workbook is on screen");
    let (text, _) = h.state().toast.clone().expect("an open says what it opened");
    assert!(text.starts_with("Opened "), "unexpected toast {text:?}");
    let _ = std::fs::remove_file(&path);
}
