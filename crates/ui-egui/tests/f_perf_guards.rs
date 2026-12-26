//! F targeted performance guards on the stable candidate: the new entry points (command search's
//! applicability markers and the Quick Analysis plan) must not do a full-sheet scan on every
//! frame. The existing 100k/1M rulers live in `crates/ui-egui/examples/frame_time.rs` and
//! `cargo xtask bench-ui` / `xtask/perf-budgets.txt`; this file does not rerun those and asserts
//! no wall-clock frame threshold. It proves frame-level structural facts that a slow median would
//! otherwise only hide:
//!
//! 1. a paged sheet (a temporary page file, so every band read is counted) pays no page-cache
//!    miss per frame while the search stays open on a same-key cached result;
//! 2. the Quick Analysis plan cache identity is stable across frames and changes with its key;
//! 3. on a 1,000,000-row sheet, opening the search and typing a Quick Analysis query loads at most
//!    the bands the viewport actually reads, never a full-sheet scan, and idle frames on the open
//!    search add no further page-cache misses; the typed query's result row is the real one.
//!
//! A wall-clock threshold is deliberately absent: frame cost is measured by the offscreen
//! `frame_time` example, kept out of this test pass/fail.

use std::sync::Arc;

use cella_engine::Session;
use cella_ui_egui::i18n::Language;
use cella_ui_egui::{SheetApp, command_fit};
use egui::accesskit::Role;
use egui::os::OperatingSystem;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use serde_json::json;

type Harness = egui_kittest::Harness<'static, SheetApp>;

const CHUNK: usize = 10_000;

/// Paged-band capacity of the test sheet: the decoded-band cache stores one band per 64 rows
/// (`cella_model::store::BAND`), so a full-sheet scan of `rows` would touch `rows / 64` bands.
const BAND_ROWS: usize = 64;

fn harness(session: Session) -> Harness {
    let mut app = SheetApp::new(session, Default::default());
    app.ui.language = Language::En;
    app.ui.interface_scale = 100;
    let mut h = egui_kittest::Harness::builder().with_os(OperatingSystem::Nix).with_size(egui::vec2(1440.0, 900.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        app,
    );
    h.run_steps(4);
    h
}

/// The frame_time workbook shape: `rows` x 6 columns of values, selection at A1.
fn workbook(rows: usize) -> Session {
    let mut s = Session::new();
    s.new_workbook();
    let mut r = 0;
    while r < rows {
        let n = CHUNK.min(rows - r);
        let values: Vec<serde_json::Value> = (0..n)
            .map(|i| json!([format!("Item {}", r + i), (r + i) as f64, ((r + i) % 97) as f64, ((r + i) % 13) as f64 * 1.5, 1.0, 2.0]))
            .collect();
        s.execute("range.setValues", json!({"range": format!("A{}", r + 1), "values": values})).unwrap();
        r += n;
    }
    s.execute("selection.set", json!({"range": "A1"})).unwrap();
    s
}

/// Wraps the built workbook in a temporary page file so every band read is counted.
fn paged(mut session: Session) -> Session {
    let doc = session.active_mut().unwrap();
    let wb = Arc::make_mut(&mut doc.wb);
    let sheet = Arc::make_mut(&mut wb.sheets[0]);
    assert!(sheet.cells.enable_paging_with_cache(64 << 20), "a temporary page file is created");
    session
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Pages {
    entries: usize,
    misses: u64,
    evictions: u64,
    corrupt: u64,
}

fn page_stats(h: &Harness) -> Pages {
    let st = h.state().session.active().unwrap().wb.active().unwrap().cells.page_cache_stats().expect("the sheet pages");
    Pages { entries: st.entries, misses: st.misses, evictions: st.evictions, corrupt: st.corrupt }
}

fn open_search(h: &mut Harness) {
    h.state_mut().open_dialog("commandSearch", json!({}));
    h.run_steps(2);
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name.as_str()), Some("commandSearch"));
}

fn type_text(h: &mut Harness, text: &str) {
    for ch in text.chars() {
        h.input_mut().events.push(egui::Event::Text(ch.to_string()));
        h.run_steps(1);
    }
    h.run_steps(2);
}

fn search_plan(h: &Harness) -> command_fit::quick::Plan {
    command_fit::quick::cached(&h.ctx, h.state())
}

/// The bands the viewport can show at the current geometry: the number of row bands on screen
/// plus a small constant for the header bands and the auto-scroll band. A per-frame paint reads
/// these; anything much more is a scan.
fn viewport_band_budget(h: &Harness) -> u64 {
    let app = h.state();
    let sh = app.session.active().unwrap().wb.active().unwrap();
    let geo = cella_ui_egui::grid::Geo::new(sh, app.grid.rect.expect("the grid has drawn"), app.view().scroll);
    let rows_on_screen = (geo.cells.height() / (sh.row_height(0).max(1.0) * geo.z)).ceil() as u64;
    let bands = rows_on_screen.div_ceil(BAND_ROWS as u64);
    // A viewport frame may touch its own bands, the band above/below for edge rows, and the
    // search query's fit evaluation may read the selected cell's band.
    bands + 6
}

#[test]
fn search_frames_reuse_the_same_fit_cache_and_do_not_reload_pages() {
    let mut h = harness(paged(workbook(100_000)));
    h.run_steps(3);
    // The viewport has loaded the bands it paints; a same-key frame must not load more.
    let before_frame = page_stats(&h);
    assert!(before_frame.misses > 0, "the viewport loaded its paged bands: {before_frame:?}");
    // `cached` only evaluates the command_fit applicability once per key.
    let first = command_fit::cached(&h.state().session, &h.ctx);
    let again = command_fit::cached(&h.state().session, &h.ctx);
    assert!(Arc::ptr_eq(&first, &again), "the second call for the same key reuses the first fit allocation");
    let after_first = page_stats(&h);
    // The first evaluation may walk the selection (A1, a single cell): it is bounded by 50k but
    // may touch a band. Repeated frames on the same key must not change the page stats at all.
    h.run_steps(2);
    let after_idle = page_stats(&h);
    h.run_steps(2);
    let after_idle2 = page_stats(&h);
    assert_eq!(after_idle, after_idle2, "idle redraws reuse the cached fit without loading new pages: {after_idle:?} vs {after_idle2:?}");
    assert_eq!(
        after_first.misses, after_idle2.misses,
        "the first cached evaluation decodes no new band beyond the viewport: {after_first:?} vs {after_idle2:?}"
    );
    // A full-sheet scan of 100k rows would decode 1_563 bands through the cache; the first
    // evaluation and the idle frames stay within the viewport's own bands.
    assert!(
        after_idle.misses <= before_frame.misses + viewport_band_budget(&h),
        "no full-sheet scan: the page cache misses stay within the viewport bands: {before_frame:?} -> {after_idle:?}"
    );
    assert_eq!(after_idle.corrupt, before_frame.corrupt, "no corrupt page series appeared");
}

#[test]
fn quick_analysis_plan_cache_identity_is_stable_across_frames_and_keys_on_change() {
    let mut h = harness(workbook(1_000));
    h.state_mut().run("selection.set", json!({"range": "A1:B4"})).unwrap();
    h.state_mut().open_dialog("commandSearch", json!({}));
    h.run_steps(2);
    type_text(&mut h, "quick analysis");
    let first = search_plan(&h);
    h.run_steps(3);
    let second = search_plan(&h);
    assert!(first.same_generation(&second), "repeated frames with the search open reuse the same cached plan generation");
    assert_eq!(first.rows, second.rows, "the plan rows are identical across frames");
    assert_eq!(first.selection, second.selection, "the plan keeps the same selection across frames");
    // The plan rows are the real four rows for the selected data: Sum names its target below the
    // selection, Conditional Formatting and Table name the selected range, and Chart names the
    // anchor cell beside it.
    assert_eq!(first.rows.len(), 4, "four quick-analysis rows in fixed order");
    assert_eq!(first.rows[0].target, "A5:B5", "Sum targets the row below the selection");
    assert_eq!(first.rows[1].target, "A1:B4", "Conditional Formatting targets the selection");
    assert_eq!(first.rows[2].target, "A1:B4", "Table targets the selection");
    assert_eq!(first.rows[3].target, "D1", "Chart anchors beside the selection, clear of the selected block");
    // A selection change while the search stays open makes a new generation (the cache key changes).
    h.state_mut().run("selection.set", json!({"range": "A2:B4"})).unwrap();
    h.run_steps(2);
    let third = search_plan(&h);
    assert!(!first.same_generation(&third), "a changed selection evaluates a new plan generation");
    assert_ne!(third.selection, first.selection, "the new plan records the new selection");
    // Closing the search forgets the cache: the next call (with the search reopened) is fresh.
    h.state_mut().dialog = None;
    h.run_steps(2);
    h.state_mut().open_dialog("commandSearch", json!({}));
    h.run_steps(2);
    let fourth = search_plan(&h);
    assert!(!third.same_generation(&fourth), "closing and reopening the search forces a fresh generation");
    assert_eq!(fourth.rows, third.rows, "the reopened plan plans the same rows for the same selection");
}

#[test]
fn million_row_workbook_opens_the_panel_and_types_without_a_full_scan() {
    let mut h = harness(paged(workbook(1_000_000)));
    h.run_steps(3);
    let before = page_stats(&h);
    assert!(before.misses > 0, "the viewport loaded its paged bands: {before:?}");
    // Opening the search and typing a query that reaches the quick-analysis entry.
    open_search(&mut h);
    type_text(&mut h, "quick analysis");
    let after_typing = page_stats(&h);
    // The viewport loaded some bands while painting; the search itself must not walk all 1M rows.
    // Typing 14 characters reads the selected cell's band and the viewport's bands at most; a
    // full scan of 1M rows would decode ~15_625 bands. The viewport shows a few hundred rows.
    let budget = viewport_band_budget(&h);
    assert!(
        after_typing.misses <= before.misses + budget,
        "typing on 1M rows loads only viewport bands, not a full scan (budget +{budget}): before={before:?} after={after_typing:?}"
    );
    assert!(after_typing.misses < 40, "a full-sheet scan would have touched thousands of bands: {after_typing:?}");
    // The typed query shows the real Quick Analysis entry row inside the search window, not an
    // empty search.
    let window_node = h.get_by_role_and_label(Role::Window, "Search Commands");
    let rows: Vec<String> = window_node
        .children_recursive()
        .filter(|n| n.accesskit_node().bounding_box().is_some())
        .filter_map(|n| {
            let node = n.accesskit_node();
            (node.role() == Role::Button).then(|| node.label()).flatten()
        })
        .filter(|l| l != "Close")
        .collect();
    assert_eq!(rows, vec!["Quick Analysis".to_string()], "the Quick Analysis row is offered in the window: {rows:?}");
    // Idle frames with the search open keep the page cache flat.
    h.run_steps(3);
    let idle = page_stats(&h);
    h.run_steps(3);
    let idle2 = page_stats(&h);
    assert_eq!(idle, idle2, "idle frames with the search open do not load pages: {idle:?} vs {idle2:?}");
}
