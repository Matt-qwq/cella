//! G focus crosshair: the active cell's visible row and column paint the `Tokens::crosshair_band`
//! background only while `SheetApp.focus_crosshair` is on (default off). A plain workbook, the
//! real `SheetApp` kittest harness and the painted `ClippedShape` rectangles of the frame.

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
    session.execute("range.setValues", json!({"range": "A1", "values": [["Region", "Sales"], ["East", 10], ["West", 20]]})).unwrap();
    session
}

/// Whether the frame paints `colour` as a rect fill covering `probe`, clipped by the shape's
/// own clip rect.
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

/// Screen centre of a cell in the current frame's grid geometry.
fn centre(h: &Harness, cell: CellRef) -> Pos2 {
    let app = h.state();
    let sh = app.session.active().unwrap().wb.active().unwrap();
    let geo = Geo::new(sh, app.grid.rect.expect("grid rect"), app.view().scroll);
    geo.screen_cell_rect(sh, cell).center()
}

/// The active cell's row and column paint the crosshair band only when the switch is on; cells
/// elsewhere keep the plain grid background.
#[test]
fn crosshair_band_paints_only_on_the_active_row_and_column_when_on() {
    let mut h = harness(plain_session());
    let band = Tokens::get(&h.ctx).crosshair_band;
    let row_probe = centre(&h, CellRef::new(0, 2));
    let col_probe = centre(&h, CellRef::new(3, 0));
    let far_probe = centre(&h, CellRef::new(3, 2));
    assert!(!h.state().focus_crosshair, "the focus crosshair starts off");
    assert!(!painted(&h, band, row_probe), "off: the active row paints no band");
    assert!(!painted(&h, band, col_probe), "off: the active column paints no band");
    assert!(!painted(&h, band, far_probe), "off: a cell elsewhere paints no band");

    h.state_mut().focus_crosshair = true;
    h.run_steps(2);
    assert!(painted(&h, band, row_probe), "on: the active row paints the band");
    assert!(painted(&h, band, col_probe), "on: the active column paints the band");
    assert!(!painted(&h, band, far_probe), "on: a cell outside the active row and column stays plain");

    h.state_mut().focus_crosshair = false;
    h.run_steps(2);
    assert!(!painted(&h, band, row_probe), "off again: the row band is gone");
    assert!(!painted(&h, band, col_probe), "off again: the column band is gone");
}

/// Frozen panes: the active cell D5 bands its whole visible row and column, including the frozen
/// columns/rows parts of the bands; a probe past the grid's right edge is clipped away.
#[test]
fn frozen_panes_still_band_the_visible_row_and_column_and_clip_the_band() {
    let mut h = harness(plain_session());
    let band = Tokens::get(&h.ctx).crosshair_band;
    h.state_mut().run("view.freezePanes", json!({"cell": "C3"})).unwrap();
    h.state_mut().run("selection.set", json!({"range": "D5", "active": "D5"})).unwrap();
    h.state_mut().focus_crosshair = true;
    h.run_steps(3);
    let row_in_scroll = centre(&h, CellRef::new(4, 4));
    let row_in_frozen_cols = centre(&h, CellRef::new(4, 0));
    let col_in_scroll = centre(&h, CellRef::new(6, 3));
    let col_in_frozen_rows = centre(&h, CellRef::new(0, 3));
    assert!(painted(&h, band, row_in_scroll), "the band covers the active row in the scrolling pane");
    assert!(painted(&h, band, row_in_frozen_cols), "the band covers the active row's frozen columns");
    assert!(painted(&h, band, col_in_scroll), "the band covers the active column in the scrolling pane");
    assert!(painted(&h, band, col_in_frozen_rows), "the band covers the active column's frozen rows");
    let grid = h.state().grid.rect.expect("grid rect");
    let probe = Pos2::new(grid.right() + 40.0, row_in_scroll.y);
    assert!(!painted(&h, band, probe), "the band is clipped to the grid: nothing painted past its right edge");
}

/// A protected sheet draws no crosshair at all; unprotecting brings it back.
#[test]
fn a_protected_sheet_has_no_crosshair() {
    let mut h = harness(plain_session());
    let band = Tokens::get(&h.ctx).crosshair_band;
    h.state_mut().focus_crosshair = true;
    h.run_steps(2);
    let row_probe = centre(&h, CellRef::new(0, 2));
    assert!(painted(&h, band, row_probe), "control: the band paints before protection");
    h.state_mut().run("review.protectSheet", json!({})).unwrap();
    h.run_steps(3);
    assert!(!painted(&h, band, row_probe), "a protected sheet paints no crosshair band");
    h.state_mut().run("review.unprotectSheet", json!({})).unwrap();
    h.run_steps(3);
    assert!(painted(&h, band, row_probe), "unprotecting the sheet paints the crosshair again");
}

/// Hidden rows and columns: the band only paints visible lanes; a hidden active cell disables the
/// whole crosshair.
#[test]
fn hidden_rows_and_columns_keep_their_own_lanes() {
    let mut h = harness(plain_session());
    let band = Tokens::get(&h.ctx).crosshair_band;
    h.state_mut().run("home.hideColumns", json!({"cols": "B:B"})).unwrap();
    h.state_mut().run("home.hideRows", json!({"rows": "2:2"})).unwrap();
    h.state_mut().run("selection.set", json!({"range": "D5", "active": "D5"})).unwrap();
    h.state_mut().focus_crosshair = true;
    h.run_steps(3);
    // The hide commands really hid column B and row 2; the active cell D5 (row 4, column 3) is
    // still visible, so the whole crosshair paints.
    {
        let app = h.state();
        let sh = app.session.active().unwrap().wb.active().unwrap();
        assert!(sh.is_col_hidden(1), "column B is hidden by home.hideColumns");
        assert!(sh.is_row_hidden(1), "row 2 is hidden by home.hideRows");
        assert_eq!(app.session.active().unwrap().selection.active, CellRef::new(4, 3), "the active cell is D5");
    }
    let row_visible_a = centre(&h, CellRef::new(4, 0)); // A5, the active row, visible column
    let col_visible_d = centre(&h, CellRef::new(6, 3)); // D7, the active column (D), visible row
    let col_visible_e = centre(&h, CellRef::new(6, 4)); // E7, visible but neither lane
    let far = centre(&h, CellRef::new(6, 0)); // A7, visible but neither lane
    assert!(painted(&h, band, row_visible_a), "the active row bands the visible column A");
    assert!(painted(&h, band, col_visible_d), "the active column D bands the visible row 7");
    assert!(!painted(&h, band, col_visible_e), "E7 is outside the active row and column: stays plain");
    assert!(!painted(&h, band, far), "a visible cell outside the active row and column stays plain");
    // Select the hidden row 2 (A2 runs through hidden column B): the active cell was not
    // visible, so the crosshair stops entirely; A7, which would be on the active row, is plain.
    h.state_mut().run("selection.set", json!({"range": "A2", "active": "A2"})).unwrap();
    h.run_steps(3);
    let a7 = centre(&h, CellRef::new(6, 0));
    let a5 = centre(&h, CellRef::new(4, 0));
    assert!(!painted(&h, band, a5), "hidden active cell: A5 on the active row at the old place is no longer banded");
    assert!(!painted(&h, band, a7), "hidden active cell: A7 on the active row is no longer banded");
    assert!(!painted(&h, band, col_visible_d), "hidden active cell: no column band");
}

/// The selection keeps its own wash: a selected cell on the active lane paints the selection
/// fill, not the crosshair band; the unselected rest of the lane still bands.
#[test]
fn the_selection_keeps_priority_over_the_band() {
    let mut h = harness(plain_session());
    let band = Tokens::get(&h.ctx).crosshair_band;
    let sel_fill = Tokens::get(&h.ctx).sel_fill;
    h.state_mut().run("selection.set", json!({"range": "B2:C3", "active": "B2"})).unwrap();
    h.state_mut().focus_crosshair = true;
    h.run_steps(3);
    let selected_on_lane = centre(&h, CellRef::new(1, 2)); // C2: inside the selection and on row 2
    let active_col_below = centre(&h, CellRef::new(6, 1)); // B7: column B below the selection
    assert!(!painted(&h, band, selected_on_lane), "a selected cell keeps the selection fill, not the band");
    assert!(painted(&h, sel_fill, selected_on_lane), "the selection wash stays painted on the selected cell");
    assert!(painted(&h, band, active_col_below), "the band shows below the selection on the same column");
}

/// A cell with its own fill keeps it: the band skips that cell and paints the rest of the lane.
#[test]
fn a_cell_with_its_own_fill_keeps_it() {
    let mut h = harness(plain_session());
    let band = Tokens::get(&h.ctx).crosshair_band;
    h.state_mut().run("selection.set", json!({"range": "A1", "active": "A1"})).unwrap();
    h.state_mut().run("home.fillColor", json!({"range": "B1", "color": "#FFFF00"})).unwrap();
    h.state_mut().run("selection.set", json!({"range": "A1", "active": "A1"})).unwrap();
    h.state_mut().focus_crosshair = true;
    h.run_steps(3);
    let filled = centre(&h, CellRef::new(0, 1)); // B1: own yellow fill, on the active row
    let plain = centre(&h, CellRef::new(0, 2)); // C1: no fill, on the active row
    assert!(!painted(&h, band, filled), "a user-filled cell keeps its own background");
    assert!(painted(&h, band, plain), "the rest of the active row still bands");
}

/// RTL sheet: the active column mirrors to its painted cells and the band follows it.
#[test]
fn rtl_mirrors_the_band_to_the_painted_cells() {
    let mut h = harness(plain_session());
    let band = Tokens::get(&h.ctx).crosshair_band;
    h.state_mut().run("view.rightToLeft", json!({"on": true})).unwrap();
    h.state_mut().run("selection.set", json!({"range": "A1", "active": "A1"})).unwrap();
    h.state_mut().focus_crosshair = true;
    h.run_steps(3);
    let geo_rtl = {
        let app = h.state();
        let sh = app.session.active().unwrap().wb.active().unwrap();
        Geo::new(sh, app.grid.rect.expect("grid rect"), app.view().scroll)
    };
    assert!(geo_rtl.rtl, "the sheet is mirrored right-to-left");
    // The band follows the painted cells at their mirrored screen positions: on a right-to-left
    // sheet column A sits at the right edge, so A4.x is greater than the active-row probe C1.x.
    // Only cells inside the visible cells rect are used: Z4 would be scrolled off-screen and a
    // plain probe there would be a false negative.
    let rtl_cells = {
        let app = h.state();
        let sh = app.session.active().unwrap().wb.active().unwrap();
        let g = Geo::new(sh, app.grid.rect.expect("grid rect"), app.view().scroll);
        let a4 = g.screen_cell_rect(sh, CellRef::new(3, 0)).center();
        let c1 = g.screen_cell_rect(sh, CellRef::new(0, 2)).center();
        let c4 = g.screen_cell_rect(sh, CellRef::new(3, 2)).center();
        let d4 = g.screen_cell_rect(sh, CellRef::new(3, 3)).center();
        (g.cells, a4, c1, c4, d4)
    };
    let (cells_rect, a4, c1, c4, d4) = rtl_cells;
    assert!(
        cells_rect.contains(a4) && cells_rect.contains(c1) && cells_rect.contains(d4),
        "RTL probes lie inside the visible cells rect: cells={cells_rect:?} a4={a4:?} c1={c1:?} d4={d4:?}"
    );
    assert!(a4.x > c1.x, "RTL: column A is right of C on the mirrored sheet (A4 {a4:?} vs C1 {c1:?})");
    assert!(a4.x > c4.x, "RTL: column A is right of C in the same row (A4 {a4:?} vs C4 {c4:?})");
    assert!(painted(&h, band, a4), "RTL: the active column A bands at its mirrored (right-hand) screen position (A4)");
    assert!(painted(&h, band, c1), "RTL: the active row bands across C1");
    assert!(!painted(&h, band, c4), "RTL: C4 is outside the active lanes and stays plain");
    assert!(!painted(&h, band, d4), "RTL: D4 is outside the active lanes and stays plain (visible probe)");
}

/// Gridlines THROUGH the band stay visible: the vertical gridlines between cells of the banded
/// row and the horizontal gridlines between cells of the banded column are painted after the
/// band rects, so the band cannot cover them. The banded cells themselves remain painted.
#[test]
fn gridlines_paint_over_the_crosshair_band() {
    let mut h = harness(plain_session());
    let band = Tokens::get(&h.ctx).crosshair_band;
    let gridline = Tokens::get(&h.ctx).gridline;
    h.state_mut().run("selection.set", json!({"range": "A1", "active": "A1"})).unwrap();
    h.state_mut().focus_crosshair = true;
    h.run_steps(3);
    // Active cell A1: banded row 0 (C1 probe) and banded column 0 (A4 probe).
    let (row_cell, col_cell) = {
        let app = h.state();
        let sh = app.session.active().unwrap().wb.active().unwrap();
        let geo = Geo::new(sh, app.grid.rect.expect("grid rect"), app.view().scroll);
        (geo.cell_rect(sh, CellRef::new(0, 2)), geo.cell_rect(sh, CellRef::new(3, 0)))
    };
    let row_probe = row_cell.center();
    let col_probe = col_cell.center();
    assert!(painted(&h, band, row_probe), "band paints the active row cell C1");
    assert!(painted(&h, band, col_probe), "band paints the active column cell A4");
    // Cross lines: the vertical gridline on C1's left edge (between B1 and C1, both in the
    // banded row) and the horizontal gridline on A4's bottom edge (between A4 and A5, both in
    // the banded column). Each direction's LAST band rect index is compared with the line
    // index after the loop, so a rect painted after the line cannot pass; the line's own
    // clip rect must contain the sample point too.
    let vx = row_cell.left();
    let vy = row_cell.center().y;
    let hx = col_cell.center().x;
    let hy = col_cell.bottom();
    let v_sample = Pos2::new(vx, vy);
    let h_sample = Pos2::new(hx, hy);
    let mut row_band_last: Option<usize> = None;
    let mut col_band_last: Option<usize> = None;
    let mut v_line: Option<usize> = None;
    let mut h_line: Option<usize> = None;
    for (i, clipped) in h.output().shapes.iter().enumerate() {
        match &clipped.shape {
            egui::epaint::Shape::Rect(r) if r.fill == band && r.rect.contains(row_probe) => {
                row_band_last = Some(i);
            }
            egui::epaint::Shape::Rect(r) if r.fill == band && r.rect.contains(col_probe) => {
                col_band_last = Some(i);
            }
            egui::epaint::Shape::LineSegment { points, stroke } if stroke.color == gridline => {
                let px0 = points[0].x.min(points[1].x);
                let px1 = points[0].x.max(points[1].x);
                let py0 = points[0].y.min(points[1].y);
                let py1 = points[0].y.max(points[1].y);
                if (px0 - px1).abs() < 0.01 && (px0 - vx).abs() <= 1.0 && py0 <= vy && py1 >= vy && clipped.clip_rect.contains(v_sample) {
                    v_line = Some(i);
                }
                if (py0 - py1).abs() < 0.01 && (py0 - hy).abs() <= 1.0 && px0 <= hx && px1 >= hx && clipped.clip_rect.contains(h_sample) {
                    h_line = Some(i);
                }
            }
            _ => {}
        }
    }
    let row_band = row_band_last.expect("a band rect is painted for the active row cell C1");
    let col_band = col_band_last.expect("a band rect is painted for the active column cell A4");
    let v_line = v_line.unwrap_or_else(|| panic!("no clipped vertical gridline through the banded row at {v_sample:?}"));
    let h_line = h_line.unwrap_or_else(|| panic!("no clipped horizontal gridline through the banded column at {h_sample:?}"));
    assert!(
        v_line > row_band,
        "the vertical gridline THROUGH the banded row (left edge of C1 at x={vx}) is painted after the row's last band rect: line={v_line} band={row_band}"
    );
    assert!(
        h_line > col_band,
        "the horizontal gridline THROUGH the banded column (bottom edge of A4 at y={hy}) is painted after the column's last band rect: line={h_line} band={col_band}"
    );
}
