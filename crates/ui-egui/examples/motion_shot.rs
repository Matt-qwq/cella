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
    // `--toast`: a confirmation toast at t=0, so the frames show its entrance.
    let mode = args.get(2).map(String::as_str).unwrap_or("fill");
    if mode == "toast" {
        app.toast = Some(("Saved".to_string(), cella_ui_egui::now_ms()));
    }
    // `--flash`: an undo's marker on a range that fits; `--flashbig`: the same on a million rows.
    if mode == "flash" {
        app.grid.flash = Some(cella_ui_egui::grid::Flash {
            range: cella_engine::core::RangeRef::new(cella_engine::core::CellRef::new(1, 1), cella_engine::core::CellRef::new(4, 2)),
            at: cella_ui_egui::now_ms(),
        });
        app.flash_note = Some(("Undo B2:C5".to_string(), cella_ui_egui::now_ms()));
    }
    if mode == "flashbig" {
        app.grid.flash = Some(cella_ui_egui::grid::Flash {
            range: cella_engine::core::RangeRef::new(cella_engine::core::CellRef::new(0, 0), cella_engine::core::CellRef::new(1_048_575, 0)),
            at: cella_ui_egui::now_ms(),
        });
        app.flash_note = Some(("Undo A1:A1048576".to_string(), cella_ui_egui::now_ms()));
    }

    // The save progress: the status bar draws this for as long as it is set. `--fill` walks the
    // track across the frames, which is what a real save does as its stages complete.

    app.busy = Some(Busy {
        label: "Saving".into(),
        fraction: Some(0.35),
        started: cella_ui_egui::now_ms(),
        detail: "book.xlsx · 120,000 cells".into(),
        modal: false,
    });
    let mut harness = egui_kittest::Harness::builder().with_size(egui::vec2(1500.0, 860.0)).with_max_steps(8).wgpu().build_ui_state(
        move |ui, app: &mut SheetApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        app,
    );
    SheetApp::setup_context_for_language(&harness.ctx, false, cella_ui_egui::i18n::Language::En);

    // `--drag`: a real move drag, held down: press on the copied range's right border, then move.
    // The target outline fades in over the first 90 ms (the frames catch it).
    if mode == "drag" {
        let press = egui::pos2(230.0, 300.0);
        harness.event(egui::Event::PointerMoved(press));
        harness.event(egui::Event::PointerButton { pos: press, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() });
        harness.run_steps(2);
        harness.event(egui::Event::PointerMoved(egui::pos2(330.0, 430.0)));
        harness.run_steps(1);
    }
    harness.run_steps(6);
    for i in 0..frames {
        if mode == "fill"
            && let Some(busy) = harness.state_mut().busy.as_mut()
        {
            busy.fraction = Some((i + 1) as f32 / frames as f32);
        }
        // A fresh flash for each frame at i*14 ms of age, so the strip shows the fade.
        if mode == "flash" || mode == "flashbig" {
            let s = harness.state_mut();
            if let Some(f) = s.grid.flash.as_mut() {
                f.at = cella_ui_egui::now_ms() - (i as f64) * 14.0;
            }
            if let Some((_, at)) = s.flash_note.as_mut() {
                *at = cella_ui_egui::now_ms();
            }
        }
        // Render is a rasterization of the last frame, so the state change has to be drawn first.
        harness.run_steps(1);
        let img = harness.render().expect("render");
        img.save(format!("{dir}/frame_{i:02}.png")).expect("save");
        // 60 ms between frames: the ants move 1 point, the sweep 8 % of its track; a toast's
        // 120 ms entrance is sampled twice as finely.
        let pause = if mode == "toast" {
            12
        } else if mode == "drag" {
            15
        } else if mode == "flash" || mode == "flashbig" {
            14
        } else {
            60
        };
        std::thread::sleep(std::time::Duration::from_millis(pause));
    }
    eprintln!("wrote {frames} frames to {dir}");
}
