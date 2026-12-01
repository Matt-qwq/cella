//! Renders the motion round's two effects as a strip of frames: the copy border marching, and the
//! status bar's save progress. `cargo run --release -p cella-ui-egui --example motion_shot -- outdir [frames]`
use cella_engine::Session;
use cella_ui_egui::{Busy, SheetApp};
use serde_json::json;

const SAMPLES: &[&str] = &["Revenue", "Cost", "Margin", "Q1", "Q2", "Q3", "Q4", "Total"];

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dir = args.first().cloned().unwrap_or_else(|| "target".into());
    let frames: usize = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(16);
    std::fs::create_dir_all(&dir).ok();
    let mut s = Session::new();
    s.new_workbook();
    let rows: Vec<Vec<serde_json::Value>> = (0..10).map(|r| SAMPLES.iter().map(|h| json!(format!("{h} {r}"))).collect()).collect();
    s.execute("range.setValues", json!({"range": "A1:H10", "values": rows})).expect("values");
    s.execute("cell.set", json!({"cell": "A1", "input": "Region"})).ok();
    // The copy border: B2:C5 is on the clipboard, in this document, on this sheet.
    s.execute("selection.set", json!({"range": "B2:C5"})).expect("selection");
    s.execute("edit.copy", json!({})).expect("copy");
    let mut app = SheetApp::new(s, Default::default());
    // The save progress: the status bar draws this for as long as it is set. `--fill` walks the
    // track across the frames, which is what a real save does as its stages complete.
    let fill = args.get(2).is_some_and(|m| m == "fill");
    app.busy = Some(Busy { label: "Saving".into(), fraction: Some(0.35), started: cella_ui_egui::now_ms() });
    let mut harness = egui_kittest::Harness::builder().with_size(egui::vec2(1500.0, 860.0)).with_max_steps(8).wgpu().build_ui_state(
        move |ui, app: &mut SheetApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        app,
    );
    SheetApp::setup_context_for_language(&harness.ctx, false, cella_ui_egui::i18n::Language::En);
    harness.run_steps(6);
    for i in 0..frames {
        if fill
            && let Some(app) = Some(harness.state_mut())
            && let Some(busy) = app.busy.as_mut()
        {
            busy.fraction = Some((i + 1) as f32 / frames as f32);
        }
        let img = harness.render().expect("render");
        img.save(format!("{dir}/frame_{i:02}.png")).expect("save");
        // 60 ms between frames: the ants move 1 point, the sweep 8 % of its track.
        std::thread::sleep(std::time::Duration::from_millis(60));
    }
    eprintln!("wrote {frames} frames to {dir}");
}
