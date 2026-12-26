//! G focus crosshair with a real conditional format on the active row: a conditionally filled
//! cell keeps its own colour (no crosshair band), while a plain neighbour on the same row bands.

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

/// Whether the frame paints `colour` as a rect fill covering `probe`, clipped by the shape's own
/// clip rect.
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

fn centre(h: &Harness, cell: CellRef) -> Pos2 {
    let app = h.state();
    let sh = app.session.active().unwrap().wb.active().unwrap();
    let geo = Geo::new(sh, app.grid.rect.expect("grid rect"), app.view().scroll);
    geo.screen_cell_rect(sh, cell).center()
}

/// A real conditional format fills B1 red and leaves C1 plain; the active row's band must skip
/// B1 (its own conditional fill stays) and cover C1.
#[test]
fn a_conditionally_filled_cell_on_the_active_row_keeps_its_colour_and_the_plain_neighbour_bands() {
    let mut session = Session::new();
    session.new_workbook();
    session.execute("range.setValues", json!({"range": "A1", "values": [["Region", "Sales", "Qty"], ["East", 10, 1], ["West", 20, 2]]})).unwrap();
    // B2 > 5 gets a solid red conditional fill; C1 next to it stays plain.
    session
        .execute(
            "home.conditionalFormat",
            json!({"range": "B1:B2", "rule": {"type": "cellIs", "operator": "greaterThan", "value": "5", "style": {"fill": "#FFC7CE"}}}),
        )
        .unwrap();
    session.execute("selection.set", json!({"range": "A1", "active": "A1"})).unwrap();
    let mut h = harness(session);
    let band = Tokens::get(&h.ctx).crosshair_band;
    let cf_fill = egui::Color32::from_rgb(0xFF, 0xC7, 0xCE);
    h.state_mut().focus_crosshair = true;
    h.run_steps(3);
    let banded_probe = centre(&h, CellRef::new(0, 2)); // C1: plain, same active row
    let plain_below = centre(&h, CellRef::new(3, 2)); // C4: plain, not on a lane
    assert!(painted(&h, band, banded_probe), "a plain cell on the active row paints the crosshair band");
    assert!(!painted(&h, band, plain_below), "a plain cell off the lanes paints no band");
    // Now make the conditional fill land on the active row: B1 > 5 is false, so put 99 in B1 so
    // the CF rule fills B1 (same row as the active A1).
    h.state_mut().run("cell.set", json!({"cell": "B1", "input": 99})).unwrap();
    h.run_steps(3);
    let filled = centre(&h, CellRef::new(0, 1)); // B1: conditional fill, same active row
    assert!(painted(&h, cf_fill, filled), "B1 takes the conditional format's own fill");
    assert!(!painted(&h, band, filled), "the conditionally filled cell keeps its colour: no crosshair band");
    assert!(painted(&h, band, banded_probe), "the plain neighbour C1 on the same row still bands");
    h.state_mut().focus_crosshair = false;
    h.run_steps(2);
    assert!(!painted(&h, band, banded_probe), "off: the band on C1 disappears");
    assert!(painted(&h, cf_fill, filled), "off: the conditional fill stays");
}
