//! G focus crosshair in the pane/edge scenarios not covered by focus_crosshair_grid.rs:
//! RTL plus frozen panes, both sides of a split, scroll plus zoom, a row hidden by a filter,
//! and a chart sheet. Assertions are on painted shapes at probes, not only on state.

use cella_engine::Session;
use cella_engine::core::CellRef;
use cella_ui_egui::SheetApp;
use cella_ui_egui::grid::Geo;
use cella_ui_egui::theme::Tokens;
use egui::os::OperatingSystem;
use egui::{Pos2, vec2};
use serde_json::json;

type Harness = egui_kittest::Harness<'static, SheetApp>;

fn harness(session: Session) -> Harness {
    let mut app = SheetApp::new(session, Default::default());
    app.ui.language = cella_ui_egui::i18n::Language::En;
    app.ui.interface_scale = 100;
    let mut h = egui_kittest::Harness::builder().with_os(OperatingSystem::Nix).with_size(vec2(1000.0, 700.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        app,
    );
    h.run_steps(6);
    h
}

fn plain_session() -> Session {
    let mut session = Session::new();
    session.new_workbook();
    let rows: Vec<serde_json::Value> = (1..=20).map(|i| json!([i, i * 10, i * 100, i * 1000])).collect();
    session.execute("range.setValues", json!({"range": "A1", "values": rows})).unwrap();
    session
}

fn painted(h: &Harness, colour: egui::Color32, probe: Pos2) -> bool {
    fn walk(shape: &egui::epaint::Shape, colour: egui::Color32, probe: Pos2) -> bool {
        match shape {
            egui::epaint::Shape::Rect(r) => r.fill == colour && r.rect.contains(probe),
            egui::epaint::Shape::Vec(shapes) => shapes.iter().any(|s| walk(s, colour, probe)),
            _ => false,
        }
    }
    h.output().shapes.iter().any(|s| s.clip_rect.contains(probe) && walk(&s.shape, colour, probe))
}

fn geo(h: &Harness) -> Geo {
    let app = h.state();
    let sh = app.session.active().unwrap().wb.active().unwrap();
    Geo::new(sh, app.grid.rect.expect("grid rect"), app.view().scroll)
}

fn screen_centre(h: &Harness, cell: CellRef) -> Pos2 {
    let app = h.state();
    let sh = app.session.active().unwrap().wb.active().unwrap();
    geo(h).screen_cell_rect(sh, cell).center()
}

/// RTL sheet with frozen panes: the band on both sides of the split follows the mirrored
/// screen positions. Freeze 2 columns (A,B) and 2 rows (1,2), active E5 (row 4, col 4).
#[test]
fn rtl_with_frozen_panes_bands_both_panes_at_mirrored_positions() {
    let mut h = harness(plain_session());
    let band = Tokens::get(&h.ctx).crosshair_band;
    h.state_mut().run("view.rightToLeft", json!({"on": true})).unwrap();
    h.state_mut().run("view.freezePanes", json!({"cell": "C3"})).unwrap();
    h.state_mut().run("selection.set", json!({"range": "E5", "active": "E5"})).unwrap();
    h.state_mut().focus_crosshair = true;
    h.run_steps(3);
    // E5 is in the scrolling pane (row 4, col 4; frozen cols are 0..2, frozen rows 0..2).
    let active = screen_centre(&h, CellRef::new(4, 4)); // E5: selected active cell
    let scroll = screen_centre(&h, CellRef::new(4, 6)); // G5: active row, scrolled pane, not selected
    let frozen_cols = screen_centre(&h, CellRef::new(4, 0)); // A5: frozen column, active row
    let frozen_rows = screen_centre(&h, CellRef::new(0, 4)); // E1: frozen row, active column
    let corner = screen_centre(&h, CellRef::new(0, 0)); // A1: frozen corner, neither lane
    let far = screen_centre(&h, CellRef::new(6, 6)); // G7: scrolling, not on a lane
    assert!(painted(&h, band, scroll), "G5 (active row, scrolling pane, not selected) is banded");
    assert!(painted(&h, band, frozen_cols), "the active row's band reaches the frozen columns (A5)");
    assert!(painted(&h, band, frozen_rows), "the active column's band reaches the frozen rows (E1)");
    assert!(!painted(&h, band, corner), "A1 (frozen corner) is on neither active lane: plain");
    assert!(!painted(&h, band, far), "G7 (scrolling pane, off the lanes) is plain");
    assert!(!painted(&h, band, active), "the selected active cell E5 keeps the selection fill, not the band");
    // RTL ordering: on the mirrored sheet column A is to the right of column E.
    assert!(screen_centre(&h, CellRef::new(0, 0)).x > screen_centre(&h, CellRef::new(0, 4)).x, "RTL: A is right of E");
}

/// The engine's `view.split` is a freeze toggle ("shown as frozen panes in this version":
/// `crates/engine/src/cmd/extra.rs` split() toggles freezePanes/unfreezePanes), so this covers
/// the split path as both sides of the freeze line banding the active row/column; a point
/// beyond the quadrant clip is not banded.
#[test]
fn the_split_command_freezes_and_bands_both_sides_of_the_freeze_line() {
    let mut h = harness(plain_session());
    let band = Tokens::get(&h.ctx).crosshair_band;
    // view.split toggles a split at the active cell, shown as frozen panes: C3 first, then E5.
    h.state_mut().run("selection.set", json!({"range": "C3", "active": "C3"})).unwrap();
    h.state_mut().run("view.split", json!({})).unwrap();
    assert_eq!(h.state().session.active().unwrap().wb.active().unwrap().freeze, Some((2, 2)), "view.split froze at the active cell C3");
    h.state_mut().run("selection.set", json!({"range": "E5", "active": "E5"})).unwrap();
    h.state_mut().focus_crosshair = true;
    h.run_steps(3);
    // Rows 0..2 and cols 0..2 are frozen; active E5 (4,4).
    let left_of_split = screen_centre(&h, CellRef::new(0, 0)); // A1: frozen corner
    let above_split = screen_centre(&h, CellRef::new(0, 4)); // E1: frozen row, active col
    let right_of_split = screen_centre(&h, CellRef::new(4, 6)); // G5: scrolling pane, active row
    let below_split = screen_centre(&h, CellRef::new(4, 0)); // A5: frozen col, active row
    assert!(!painted(&h, band, left_of_split), "the frozen corner cell A1 is on neither lane");
    assert!(painted(&h, band, above_split), "above the split, E1 is banded (active column)");
    assert!(painted(&h, band, right_of_split), "the scrolling pane's G5 is banded (active row)");
    assert!(painted(&h, band, below_split), "below the split, A5 is banded (active row)");
    // A frozen corner probe at the split point itself is on the frozen-column/row boundary; the
    // band from the scrolling pane's clip must not paint past the cells rect.
    let g = geo(&h);
    let past = Pos2::new(g.cells.right() + 30.0, right_of_split.y);
    assert!(!painted(&h, band, past), "no band painted past the grid's right edge (clip)");
}

/// Scrolled and zoomed: the band follows the cell's on-screen rect after scroll and zoom.
#[test]
fn a_scrolled_and_zoomed_sheet_bands_the_visible_active_row_and_column() {
    let mut h = harness(plain_session());
    let band = Tokens::get(&h.ctx).crosshair_band;
    h.state_mut().run("view.zoom", json!({"percent": 150})).unwrap();
    h.run_steps(2);
    {
        let app = h.state_mut();
        let sh = app.session.active().unwrap().wb.active().unwrap().clone();
        app.view_mut().unwrap().scroll.y = sh.row_top(6) as f32;
    }
    // Active cell F8 (row 7, col 5): visible after the scroll, and its band shows at its zoomed
    // screen position.
    h.state_mut().run("selection.set", json!({"range": "F8", "active": "F8"})).unwrap();
    h.state_mut().focus_crosshair = true;
    h.run_steps(3);
    let active = screen_centre(&h, CellRef::new(7, 5));
    let same_row = screen_centre(&h, CellRef::new(7, 8));
    let same_col = screen_centre(&h, CellRef::new(10, 5));
    let far = screen_centre(&h, CellRef::new(10, 8));
    let g = geo(&h);
    assert!((g.z - 1.5).abs() < 0.01, "zoom is 150% in the geometry (z={})", g.z);
    assert!(g.cells.contains(active), "the active cell F8 is visible after the scroll: {active:?} in {:?}", g.cells);
    assert!(!painted(&h, band, active), "the selected active cell F8 keeps the selection fill, not the band");
    assert!(painted(&h, band, same_row), "H8 (same active row, not selected) is banded");
    assert!(painted(&h, band, same_col), "F11 (same active column, not selected) is banded");
    assert!(!painted(&h, band, far), "H11 (neither lane) is plain");
}

/// A filter hides the active row: the crosshair stops entirely (hidden active cell); a visible
/// row/column on the active lane is no longer banded either.
#[test]
fn a_filter_hidden_active_row_stops_the_crosshair() {
    let mut session = Session::new();
    session.new_workbook();
    session
        .execute("range.setValues", json!({"range": "A1", "values": [["Region", "Q1"], ["East", 10], ["West", 20], ["North", 30], ["South", 40]]}))
        .unwrap();
    session.execute("data.filter", json!({"range": "A1:B5"})).unwrap();
    session.execute("data.filterBy", json!({"column": "A", "values": ["East"]})).unwrap();
    // Only "East" (row 2, 0-based 1) stays visible; row 3 (0-based 2) is hidden.
    session.execute("selection.set", json!({"range": "A3", "active": "A3"})).unwrap();
    let mut h = harness(session);
    let band = Tokens::get(&h.ctx).crosshair_band;
    h.state_mut().focus_crosshair = true;
    h.run_steps(3);
    {
        let sh = h.state().session.active().unwrap().wb.active().unwrap();
        assert!(sh.is_row_hidden(2), "row 3 (0-based 2) is hidden by the filter");
    }
    // A row that is visible now (row 0, A1) is on neither the hidden active row nor the active
    // column? Active column A is the active cell's column, so choose a cell on neither: D1.
    let d1 = screen_centre(&h, CellRef::new(0, 3));
    let a1 = screen_centre(&h, CellRef::new(0, 0));
    assert!(!painted(&h, band, d1), "D1 (visible, not on the hidden active row) is plain");
    assert!(!painted(&h, band, a1), "A1 (visible, active column of a hidden active cell) is not banded — the crosshair is off");
}

/// A chart sheet never paints the crosshair even with the switch on.
#[test]
fn a_chart_sheet_has_no_crosshair_band() {
    let mut session = plain_session();
    let chart = session.execute("insert.chart", json!({"type": "column", "at": "F1", "width": 360, "height": 220})).unwrap();
    let id = u32::try_from(chart["chart"].as_u64().unwrap()).unwrap();
    let mut h = harness(session);
    let band = Tokens::get(&h.ctx).crosshair_band;
    h.state_mut().focus_crosshair = true;
    h.state_mut().run("chart.moveToSheet", json!({"chart": id, "name": "Chart1"})).unwrap();
    h.state_mut().run("sheet.activate", json!({"sheet": 1})).unwrap();
    h.run_steps(4);
    let sh = h.state().session.active().unwrap().wb.active().unwrap();
    assert!(sh.is_chart_sheet(), "the active sheet is the chart sheet");
    // No crosshair band anywhere in the frame: no rect of band colour is painted.
    fn any_band(shape: &egui::epaint::Shape, band: egui::Color32) -> bool {
        match shape {
            egui::epaint::Shape::Rect(r) => r.fill == band,
            egui::epaint::Shape::Vec(shapes) => shapes.iter().any(|s| any_band(s, band)),
            _ => false,
        }
    }
    assert!(!h.output().shapes.iter().any(|s| any_band(&s.shape, band)), "no crosshair band rect is painted on a chart sheet");
}
