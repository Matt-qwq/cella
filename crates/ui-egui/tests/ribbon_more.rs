//! A narrow window: the band keeps every control at its own size and scrolls sideways, the way
//! WPS's does. There is no `»` popup that re-lays the tab out wrapped — one tab, one layout.

use cella_engine::Session;
use cella_ui_egui::SheetApp;
use egui::vec2;
use egui_kittest::kittest::Queryable as _;

type Harness = egui_kittest::Harness<'static, SheetApp>;

fn harness(width: f32) -> Harness {
    let mut session = Session::new();
    session.new_workbook();
    let mut h = egui_kittest::Harness::builder().with_size(vec2(width, 800.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        SheetApp::new(session, Default::default()),
    );
    h.ctx.set_fonts(cella_ui_egui::theme::font_definitions());
    h.run_steps(4);
    h.state_mut().ui.ribbon_tab = "Formulas".into();
    h.run_steps(4);
    h
}

#[test]
fn a_narrow_tab_scrolls_instead_of_re_laying_it_out() {
    let h = harness(640.0);
    assert!(h.query_by_label("Scroll the ribbon right").is_some(), "the Formulas band is wider than 640 px, so it scrolls");
    assert!(h.query_by_label("All commands on this tab").is_none(), "there is no wrapped popup any more");
}

#[test]
fn a_wide_tab_keeps_every_control_on_the_band() {
    let h = harness(1600.0);
    assert!(h.query_by_label("Scroll the ribbon right").is_none(), "nothing overflows at 1600 px");
    assert!(h.query_by_label("Scroll the ribbon left").is_none(), "and nothing is scrolled away");
}
