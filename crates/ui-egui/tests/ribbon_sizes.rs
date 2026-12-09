//! The ribbon at the window sizes people actually run: a band wider than the window scrolls
//! sideways with a chevron on the side that has more content, the way WPS's does, instead of
//! re-laying the controls out in a `»` menu.
//!
//! A UI change that widens the band (another label, another group) has to fail here rather than in
//! a screenshot taken on one machine at one size. The Chinese catalogue is the shipped interface
//! (the owner's), so the numbers below are its; English labels run longer and are checked at the
//! sizes where they do fit.

use cella_engine::Session;
use cella_ui_egui::SheetApp;
use cella_ui_egui::i18n::Language;
use egui_kittest::kittest::Queryable;

type Harness = egui_kittest::Harness<'static, SheetApp>;

/// The accessible names the band's scroll chevrons give themselves (ribbon.rs).
const RIGHT: &str = "Scroll the ribbon right";
const LEFT: &str = "Scroll the ribbon left";

fn harness(w: f32, h: f32, language: Language) -> Harness {
    let mut session = Session::new();
    session.new_workbook();
    let mut harness = egui_kittest::Harness::builder().with_size(egui::vec2(w, h)).build_ui_state(
        |ui, app: &mut SheetApp| {
            app.logic(ui.ctx());
            app.ui(ui);
        },
        {
            let mut app = SheetApp::new(session, Default::default());
            app.ui.language = language;
            app
        },
    );
    // The app's own faces, so the band is measured with the metrics it has on a real machine.
    harness.ctx.set_fonts(cella_ui_egui::theme::font_definitions());
    // Whether the band fits is answered from the previous frame's measurement, so settle it first.
    harness.run_steps(4);
    harness
}

#[test]
fn a_band_that_does_not_fit_scrolls_sideways() {
    for (w, h) in [(640.0, 480.0), (800.0, 600.0), (1024.0, 640.0), (1280.0, 720.0)] {
        let harness = harness(w, h, Language::En);
        assert!(harness.query_by_label(RIGHT).is_some(), "{w}x{h}: the band is wider than the window, so it scrolls right");
        assert!(harness.query_by_label(LEFT).is_none(), "{w}x{h}: nothing is scrolled away yet, so there is no left chevron");
    }
}

#[test]
fn the_chevron_scrolls_the_band() {
    let mut harness = harness(640.0, 480.0, Language::En);
    harness.get_by_label(RIGHT).click();
    harness.run_steps(2);
    assert!(harness.query_by_label(LEFT).is_some(), "after scrolling right there is content to the left, so the left chevron appears");
    harness.get_by_label(LEFT).click();
    harness.run_steps(2);
    assert!(harness.query_by_label(LEFT).is_none(), "scrolling back to the start takes the left chevron away");
}

#[test]
fn a_wide_window_keeps_the_whole_band() {
    // 1470 is where the English band fits (measured 1465) after the band's rows were levelled:
    // the alignment group no longer ends 189 px into one row, split cells stopped reserving an
    // unused inline caret, and the Home number field matches the five buttons under it. That
    // took 210 px off the Home band, from 1680 to 1470 here; English labels still run longer
    // than the Chinese ones, so below this the band scrolls the way the reference does.
    for (w, h) in [(1470.0, 900.0), (1920.0, 1080.0), (2560.0, 1440.0), (3440.0, 1440.0)] {
        let harness = harness(w, h, Language::En);
        assert!(harness.query_by_label(RIGHT).is_none(), "{w}x{h}: the band fits, so there is nothing to scroll");
        assert!(harness.query_by_label(LEFT).is_none(), "{w}x{h}: and nothing is scrolled away");
    }
}

#[test]
fn the_chinese_band_fits_a_desktop_window() {
    // After the band's rows were levelled the shipped Chinese interface needs 1330 px: the
    // default 1440 desktop window now shows the whole Home band, where 1560 was the fit width
    // before. The narrowest fit is what this pins, so a wider band fails here first.
    let harness = harness(1330.0, 900.0, Language::Zh);
    assert!(harness.query_by_label("向右滚动功能区").is_none(), "1330 px: the Chinese band fits, so it does not scroll");
    assert!(harness.query_by_label("向左滚动功能区").is_none(), "1330 px: and nothing is scrolled away");
}
