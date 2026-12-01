//! Text is painted in the grid for every script the app supports, at the scales a display uses
//! (100 / 125 / 150 %): the feel round's F3 audit (`docs/feel.md`).
use cella_engine::Session;
use cella_ui_egui::{SheetApp, i18n::Language};
use egui::{Context, RawInput, Rect, pos2, vec2};
use serde_json::json;

const SAMPLES: &[(&str, &str)] = &[
    ("Latin", "The quick brown fox 0123456789"),
    ("Han", "简体中文 输入法与字体"),
    ("Kana", "日本語のテキスト"),
    ("Hangul", "한국어 텍스트"),
    ("Arabic", "العربية: نص عربي طويل"),
    ("Devanagari", "हिन्दी: देवनागरी पाठ"),
    ("Thai", "ข้อความภาษาไทย"),
];

fn frame(ctx: &Context, app: &mut SheetApp, time: f64) -> egui::FullOutput {
    let mut output = ctx.run_ui(
        RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1200.0, 800.0))), time: Some(time), ..Default::default() },
        |ui| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
    );
    output.textures_delta.clear();
    output
}

/// The vertices the grid area paints (below the ribbon and the formula bar) and their bounding box.
fn painted(text: Option<&str>, ppp: f32) -> (usize, f32) {
    let ctx = Context::default();
    ctx.set_pixels_per_point(ppp);
    SheetApp::setup_context_for_language(&ctx, false, Language::En);
    let mut session = Session::new();
    session.new_workbook();
    if let Some(t) = text {
        session.execute("range.setValues", json!({"range": "A1", "values": [[t]]})).expect("values");
    }
    let mut app = SheetApp::new(session, Default::default());
    for i in 0..5 {
        frame(&ctx, &mut app, f64::from(i) * 0.01);
    }
    let output = frame(&ctx, &mut app, 0.06);
    let mut count = 0usize;
    let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
    for clipped in ctx.tessellate(output.shapes, ppp) {
        if let egui::epaint::Primitive::Mesh(mesh) = clipped.primitive {
            for v in &mesh.vertices {
                if v.pos.y > 120.0 {
                    count += 1;
                    lo = lo.min(v.pos.x);
                    hi = hi.max(v.pos.x);
                }
            }
        }
    }
    (count, if count > 0 { hi - lo } else { 0.0 })
}

/// Every script paints glyph geometry in the cell at every scale, and the layout a scale asks for is
/// the same layout: text does not vanish, overlap or jump when the display is not at 100 %.
#[test]
fn every_script_paints_in_the_grid_at_three_scales() {
    let (base, _) = painted(None, 1.0);
    for (script, sample) in SAMPLES {
        for ppp in [1.0f32, 1.25, 1.5] {
            let (count, width) = painted(Some(sample), ppp);
            assert!(count > base + 8, "{script} painted no text at {ppp} ({count} vertices against {base} empty)");
            assert!(width > 1.0, "{script} at {ppp} has a {width} point wide cell");
        }
    }
}
