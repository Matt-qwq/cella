//! A strip of cell text at 100 % and 200 %, offscreen, for comparing subpixel text with the
//! grayscale path (and with a native spreadsheet's own rendering).
//!
//! `cargo run -q -p cella-ui-egui --example lcd_strip -- --scale 1 --fonts out.png`
//! `cargo run -q -p cella-ui-egui --example lcd_strip -- --scale 1 --no-subpixel out-grey.png`
//!
//! Every row keeps its text inside its own cell (no overflow, no wrap), which is the case the
//! subpixel path draws; a row that overflows falls back to epaint's text shape, so a strip made of
//! overflowing cells would show no difference at all.

use cella_engine::Session;
use cella_ui_egui::SheetApp;
use serde_json::json;

/// (text, family, size, bold) -- one row each, nothing wider than the column.
const ROWS: &[(&str, &str, f64, bool)] = &[
    ("North", "Calibri", 11.0, false),
    ("The quick brown fox", "Calibri", 11.0, false),
    ("$48,200", "Calibri", 11.0, false),
    ("Quarterly Sales", "Calibri", 11.0, true),
    ("简体中文 输入法与字体", "宋体", 11.0, false),
    ("简体中文", "宋体", 11.0, true),
    ("Lighter than WPS", "Calibri", 11.0, false),
    ("0123456789", "Consolas", 11.0, false),
];

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut scale = 1.0f32;
    let mut subpixel = true;
    let mut dark = false;
    let mut strength: Option<f32> = None;
    let mut out = "lcd_strip.png".to_string();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--scale" => {
                i += 1;
                scale = args.get(i).and_then(|s| s.parse().ok()).unwrap_or(1.0);
            }
            "--no-subpixel" => subpixel = false,
            "--dark" => dark = true,
            "--lcd-strength" => {
                i += 1;
                strength = args.get(i).and_then(|s| s.parse().ok());
            }
            a => out = a.to_string(),
        }
        i += 1;
    }
    if let Some(v) = strength {
        cella_ui_egui::lcd::set_strength(v);
    }
    let mut s = Session::new();
    s.new_workbook();
    let values: Vec<serde_json::Value> = ROWS.iter().map(|(text, ..)| json!([text])).collect();
    s.execute("range.setValues", json!({"range": format!("A1:A{}", ROWS.len()), "values": values})).expect("values");
    for (r, (_, family, size, bold)) in ROWS.iter().enumerate() {
        s.execute("home.formatCells", json!({"range": format!("A{}", r + 1), "style": {"font": {"name": family, "size": size, "bold": bold}}}))
            .expect("format");
    }
    s.execute("home.columnWidth", json!({"cols": "A", "width": 210.0})).expect("width");
    s.execute("home.rowHeight", json!({"rows": format!("1:{}", ROWS.len()), "height": 20.0})).expect("height");
    cella_ui_egui::fonts::catalog();
    let rows = ROWS.len();
    let mut harness = egui_kittest::Harness::builder()
        .with_size(egui::vec2(900.0, 285.0 + 20.0 * rows as f32))
        .with_pixels_per_point(scale)
        .with_max_steps(12)
        .wgpu()
        .build_ui_state(
            |ui, app: &mut SheetApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            {
                let mut app = SheetApp::new(s, Default::default());
                app.ui.subpixel_text = subpixel;
                app.ui.dark = dark;
                app
            },
        );
    SheetApp::setup_context_for_language(&harness.ctx, dark, cella_ui_egui::i18n::Language::En);
    harness.state_mut().ui.subpixel_text = subpixel;
    harness.run_steps(10);
    let img = harness.render().expect("render");
    img.save(&out).expect("save png");
    let stats = harness.state().lcd.stats();
    eprintln!(
        "wrote {out} ({}x{}) -- subpixel text: {}, atlas {} KiB, {} patches, {} glyphs rasterized, {} quads this frame, {} fallbacks",
        img.width(),
        img.height(),
        if subpixel { "on" } else { "off" },
        stats.bytes / 1024,
        stats.patches,
        stats.rasterized,
        stats.drawn,
        stats.fallbacks
    );
}
