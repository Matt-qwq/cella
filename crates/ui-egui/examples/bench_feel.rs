//! Typing latency: how long a keystroke takes to become a tessellated frame.
//!
//! ```text
//! cargo run --release -p cella-ui-egui --example bench_feel -- --rows=1000000
//! ```
#![allow(clippy::disallowed_methods)]

use std::process::ExitCode;
use std::time::Instant;

use cella_engine::Session;
use cella_ui_egui::{SheetApp, i18n::Language};
use egui::{Context, Event, Key, RawInput, Rect, pos2, vec2};
use serde_json::{Value, json};

const CHUNK: usize = 10_000;

fn frame(ctx: &Context, app: &mut SheetApp, events: Vec<Event>) -> f64 {
    let t = Instant::now();
    let output =
        ctx.run_ui(RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1400.0, 900.0))), events, ..Default::default() }, |ui| {
            let c = ui.ctx().clone();
            app.logic(&c);
            app.ui(ui);
        });
    let ppp = output.pixels_per_point;
    let _ = ctx.tessellate(output.shapes, ppp);
    t.elapsed().as_secs_f64() * 1000.0
}

fn pct(v: &[f64], p: f64) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    s[((s.len() - 1) as f64 * p).round() as usize]
}

fn run() -> Result<(), String> {
    let mut rows = 1_000_000usize;
    let mut formula = false;
    for a in std::env::args().skip(1) {
        match a.split_once('=') {
            Some(("--rows", v)) => rows = v.parse().map_err(|_| "bad --rows")?,
            Some(("--formula", v)) => formula = v == "1",
            _ => return Err(format!("unknown {a}")),
        }
    }
    let mut s = Session::new();
    s.new_workbook();
    let t = Instant::now();
    let mut row = 0;
    while row < rows {
        let end = (row + CHUNK).min(rows);
        let values: Vec<Value> = (row..end).map(|n| json!([format!("Item {n}"), n as f64, (n % 97) as f64, "North", (n % 1000) as f64])).collect();
        s.execute("range.setValues", json!({"range": format!("A{}", row + 1), "values": values})).map_err(|e| e.to_string())?;
        row = end;
    }
    if formula {
        s.execute("range.setValues", json!({"range": format!("F1:F{rows}"), "values": vec![json!(["=B1*2"])]})).map_err(|e| e.to_string())?;
        s.execute("edit.fillDown", json!({"range": format!("F1:F{rows}")})).map_err(|e| e.to_string())?;
    }
    eprintln!("setup {rows} rows{}: {:.0} ms", if formula { " with a formula column" } else { "" }, t.elapsed().as_secs_f64() * 1000.0);

    let ctx = Context::default();
    SheetApp::setup_context_for_language(&ctx, false, Language::En);
    let mut app = SheetApp::new(s, Default::default());
    for _ in 0..8 {
        frame(&ctx, &mut app, vec![]);
    }

    let first = frame(&ctx, &mut app, vec![Event::Text("L".into())]);
    for _ in 0..2 {
        frame(&ctx, &mut app, vec![]);
    }
    let mut keys = Vec::new();
    for ch in "orem ipsum dolor si".chars() {
        keys.push(frame(&ctx, &mut app, vec![Event::Text(ch.to_string())]));
    }
    let commit =
        frame(&ctx, &mut app, vec![Event::Key { key: Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() }]);
    let after = frame(&ctx, &mut app, vec![]);
    eprintln!("first key (starts the edit): {first:.2} ms");
    eprintln!(
        "typed {} keys: p50 {:.2} ms, p95 {:.2} ms, max {:.2} ms",
        keys.len(),
        pct(&keys, 0.50),
        pct(&keys, 0.95),
        keys.iter().cloned().fold(0.0, f64::max)
    );
    eprintln!("commit (Enter): {commit:.2} ms, the frame after it: {after:.2} ms");

    // A formula edit: the autocomplete list and the argument hint are on screen.
    app.run("selection.set", json!({"range": "H1"})).map_err(|e| e.to_string())?;
    frame(&ctx, &mut app, vec![]);
    let mut fkeys = Vec::new();
    for ch in "=SUM(B1:B9)".chars() {
        fkeys.push(frame(&ctx, &mut app, vec![Event::Text(ch.to_string())]));
    }
    eprintln!(
        "formula edit, {} keys: p50 {:.2} ms, p95 {:.2} ms, max {:.2} ms",
        fkeys.len(),
        pct(&fkeys, 0.50),
        pct(&fkeys, 0.95),
        fkeys.iter().cloned().fold(0.0, f64::max)
    );
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("bench_feel: {e}");
            ExitCode::FAILURE
        }
    }
}
