//! A font contact sheet: the scripts a workbook carries, in the faces and sizes it uses, rendered
//! offscreen to one PNG. `cargo run --release -p cella-ui-egui --example font_sheet -- [--scale 1]
//! [--out font_sheet.png]`.
use cella_engine::Session;
use cella_ui_egui::SheetApp;
use serde_json::json;

/// (family, size, bold, italic) — the faces a workbook actually uses, plus the UI's own default.
const FACES: &[(&str, f64, bool, bool)] = &[
    ("Calibri", 11.0, false, false),
    ("Calibri", 11.0, true, false),
    ("Calibri", 11.0, false, true),
    ("等线", 11.0, false, false),
    ("宋体", 12.0, false, false),
    ("Times New Roman", 11.0, false, false),
    ("Arial", 11.0, false, false),
    ("Consolas", 11.0, false, false),
];

/// Text sizes, one row each, below the face rows: what a workbook sets in practice.
const SIZES: &[f64] = &[8.0, 9.0, 10.0, 11.0, 12.0, 14.0, 20.0];

/// Columns: what each row shows.
const SAMPLES: &[&str] = &[
    "The quick brown fox 0123456789",
    "€5 — “Q1” 1,234.50 (12.5%)",
    "简体中文 输入法与字体",
    "繁體中文 字型與輸入法",
    "日本語のテキストとフォント",
    "한국어 텍스트와 글꼴",
    "العربية: نص عربي طويل",
    "हिन्दी: देवनागरी पाठ",
    "ไทย: ข้อความภาษาไทย",
    // A cell that mixes scripts no single face covers: shaped per run since 12-01, and drawn
    // unshaped (right glyphs, no joining) before that.
    "中文 العربية English 123",
    "مرحبا 中文 123",
];

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut scale = 1.0f32;
    let mut soft = false;
    // The Options ▸ Editing weight, 0–100; `--bold` is the 90 that used to be the heavier switch.
    let mut weight = cella_ui_egui::theme::TEXT_WEIGHT_DEFAULT;
    let mut subpixel = true;
    // An explicit coverage gamma, for A/B-ing one against the other without a rebuild per value.
    let mut gamma: Option<f32> = None;
    // The row height the sheet uses: 32 for the contact sheet, the sheet's default (20) to see what
    // a CJK line does in a row that is only as tall as the grid's own.
    let mut row_height = 32.0f32;
    let mut out = "font_sheet.png".to_string();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--scale" => {
                i += 1;
                scale = args.get(i).and_then(|s| s.parse().ok()).unwrap_or(1.0);
            }
            "--soft" => soft = true,
            "--no-subpixel" => subpixel = false,
            "--bold" => weight = 90.0,
            "--weight" => {
                i += 1;
                weight = args.get(i).and_then(|s| s.parse().ok()).unwrap_or(weight);
            }
            "--gamma" => {
                i += 1;
                gamma = args.get(i).and_then(|s| s.parse().ok());
            }
            "--row-height" => {
                i += 1;
                row_height = args.get(i).and_then(|s| s.parse().ok()).unwrap_or(32.0);
            }
            a => out = a.to_string(),
        }
        i += 1;
    }
    let mut s = Session::new();
    s.new_workbook();
    // A row per face, a column per sample, with the face's name in column A.
    let mut rows: Vec<serde_json::Value> = Vec::new();
    for (family, ..) in FACES {
        let mut row: Vec<serde_json::Value> = vec![json!(family)];
        for sample in SAMPLES {
            row.push(json!(sample));
        }
        rows.push(json!(row));
    }
    let last = FACES.len();
    // A size ladder below the faces: the same words at the sizes a spreadsheet actually uses.
    for size in SIZES {
        let mut cells: Vec<serde_json::Value> = vec![json!(format!("{size} pt"))];
        for sample in SAMPLES.iter().take(6) {
            cells.push(json!(sample));
        }
        rows.push(json!(cells));
    }
    s.execute("range.setValues", json!({"range": format!("A1:K{last}"), "values": rows})).expect("values");
    for (r, (family, size, bold, italic)) in FACES.iter().enumerate() {
        let row = r + 1;
        s.execute(
            "home.formatCells",
            json!({"range": format!("A{row}:K{row}"), "style": {"font": {"name": family, "size": size, "bold": bold, "italic": italic}}}),
        )
        .expect("format");
    }
    for (i, size) in SIZES.iter().enumerate() {
        let row = last + i + 1;
        s.execute("home.formatCells", json!({"range": format!("A{row}:K{row}"), "style": {"font": {"size": size}}})).expect("size");
    }
    let rows_total = last + SIZES.len();
    s.execute("home.columnWidth", json!({"cols": "A:M", "width": 150.0})).ok();
    s.execute("home.rowHeight", json!({"rows": format!("1:{rows_total}"), "height": row_height})).ok();
    cella_ui_egui::fonts::catalog();
    let mut harness =
        egui_kittest::Harness::builder().with_size(egui::vec2(1760.0, 960.0)).with_pixels_per_point(scale).with_max_steps(12).wgpu().build_ui_state(
            move |ui, app: &mut SheetApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            SheetApp::new(s, Default::default()),
        );
    // The desktop shell sets the context up before the first frame; an offscreen harness has to,
    // or the cells are painted with egui's built-in fonts (no CJK face in that chain).
    SheetApp::setup_context_for_language(&harness.ctx, false, cella_ui_egui::i18n::Language::En);
    // The app applies the preference from `ui.soft_text` on its first logic pass; setting the flag
    // and the context option together keeps the very first frame consistent.
    harness.state_mut().ui.soft_text = soft;
    harness.state_mut().ui.text_weight = weight;
    harness.state_mut().ui.subpixel_text = subpixel;
    cella_ui_egui::theme::apply_text_transfer(&harness.ctx, scale, soft, weight);
    if let Some(gamma) = gamma {
        use egui::epaint::image::FontColorTransferFunction as Transfer;
        harness.ctx.all_styles_mut(|st| {
            st.visuals.text_options.color_transfer_function = if st.visuals.dark_mode { Transfer::DARK_MODE_DEFAULT } else { Transfer::Gamma(gamma) };
        });
    }
    harness.run_steps(12);
    let img = harness.render().expect("render");
    img.save(&out).expect("save png");
    eprintln!("wrote {out} ({}x{})", img.width(), img.height());
}
