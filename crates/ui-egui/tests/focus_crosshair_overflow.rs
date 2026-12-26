//! G focus crosshair overflow: the overflow text compensation patch (grid_bg) is painted, then
//! the band portions it covered are repainted in band colour. The banded cell's last covering
//! fill is the band (not grid_bg), and the gridline it hid is painted over again? Checks: final
//! colour at a probe inside the banded cell is the band, and a probe in the band cell that the
//! patch covered by a gridline's compensating rect ends up band colour (no white strip).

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

/// The fill colour of the last rect shape covering `probe` whose clip rect contains it.
fn last_fill_at(h: &Harness, probe: Pos2) -> Option<egui::Color32> {
    fn walk(shape: &egui::epaint::Shape, probe: Pos2) -> Option<egui::Color32> {
        match shape {
            egui::epaint::Shape::Rect(r) if r.rect.contains(probe) => Some(r.fill),
            egui::epaint::Shape::Vec(shapes) => shapes.iter().rev().find_map(|s| walk(s, probe)),
            _ => None,
        }
    }
    h.output().shapes.iter().rev().filter(|s| s.clip_rect.contains(probe)).find_map(|s| walk(&s.shape, probe))
}

/// Inside the cell, at the probe point (left edge + a few px, vertical centre).
fn inside_left(h: &Harness, cell: CellRef) -> Pos2 {
    let app = h.state();
    let sh = app.session.active().unwrap().wb.active().unwrap();
    let geo = Geo::new(sh, app.grid.rect.expect("grid rect"), app.view().scroll);
    let r = geo.screen_cell_rect(sh, cell);
    Pos2::new(r.left() + 8.0, r.center().y)
}

/// Long text in B1 (active row, plain cell, not selected) overflows into C1 (empty, banded).
/// The last colour covering C1's patch region is the band, not the white grid_bg patch.
#[test]
fn active_row_overflow_keeps_the_band_as_the_last_fill() {
    let mut session = Session::new();
    session.new_workbook();
    session
        .execute("range.setValues", json!({"range": "B1:B1", "values": [["a very long text that overflows into the next cell for certain"]]}))
        .unwrap();
    session.execute("selection.set", json!({"range": "A1", "active": "A1"})).unwrap();
    let mut h = harness(session);
    let band = Tokens::get(&h.ctx).crosshair_band;
    let grid_bg = Tokens::get(&h.ctx).grid_bg;
    h.state_mut().focus_crosshair = true;
    h.run_steps(3);
    let b1 = inside_left(&h, CellRef::new(0, 1));
    let c1 = inside_left(&h, CellRef::new(0, 2));
    assert_eq!(last_fill_at(&h, b1), Some(band), "B1 on the active row ends the frame banded");
    assert_eq!(last_fill_at(&h, c1), Some(band), "C1 (banded empty cell under the overflow text) ends the frame banded, not white");
    assert_ne!(last_fill_at(&h, c1), Some(grid_bg), "the grid_bg overflow patch does not remain on top of C1");
}

/// Long text in A3 (non-active row) overflows across B3 (plain) into C3 (banded active column).
/// C3 ends banded; B3 (plain) ends grid_bg (the patch covers its gridline area as before).
#[test]
fn other_row_overflow_keeps_the_banded_column_cell_banded() {
    let mut session = Session::new();
    session.new_workbook();
    session
        .execute("range.setValues", json!({"range": "A3", "values": [["a very long text that overflows into the banded column for certain"]]}))
        .unwrap();
    session.execute("selection.set", json!({"range": "C1", "active": "C1"})).unwrap();
    let mut h = harness(session);
    let band = Tokens::get(&h.ctx).crosshair_band;
    let grid_bg = Tokens::get(&h.ctx).grid_bg;
    h.state_mut().focus_crosshair = true;
    h.run_steps(3);
    let b3 = inside_left(&h, CellRef::new(2, 1));
    let c3 = inside_left(&h, CellRef::new(2, 2));
    assert_eq!(last_fill_at(&h, c3), Some(band), "C3 (banded active column under the overflow text) ends banded");
    assert_ne!(last_fill_at(&h, c3), Some(grid_bg), "no grid_bg patch remains on top of C3");
    assert_eq!(last_fill_at(&h, b3), Some(grid_bg), "B3 (plain) ends with the grid_bg patch covering its gridline area");
}
