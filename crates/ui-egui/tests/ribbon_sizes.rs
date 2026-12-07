//! The ribbon at the window sizes people actually run: the band fits, or the » button appears and
//! lists the controls the band had to drop.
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

/// The accessible name the overflow button gives itself (ribbon.rs).
const MORE: &str = "More commands on this tab";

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

/// The last group's first control, in the language's own words: it is on a wide band and in the »
/// menu on a narrow one. The accessible name is the tooltip, which is `Freeze Panes`.
fn tail(language: Language) -> &'static str {
    match language {
        Language::Zh => "冻结窗格",
        Language::En => "Freeze Panes",
    }
}

#[test]
fn a_band_that_does_not_fit_offers_the_overflow_button() {
    for (w, h) in [(640.0, 480.0), (800.0, 600.0), (1024.0, 640.0), (1280.0, 720.0)] {
        let harness = harness(w, h, Language::En);
        assert!(harness.query_by_label(MORE).is_some(), "{w}x{h}: the band is wider than the window, so » must be shown");
        assert!(harness.query_by_label(tail(Language::En)).is_none(), "{w}x{h}: the last group is dropped from the band");
    }
}

#[test]
fn the_overflow_button_lists_what_the_band_dropped() {
    let mut harness = harness(640.0, 480.0, Language::En);
    assert!(harness.query_by_label(tail(Language::En)).is_none(), "the last group does not fit at 640 px");
    harness.get_by_label(MORE).click();
    harness.run_steps(4);
    assert!(harness.query_by_label(tail(Language::En)).is_some(), "the » menu holds the controls that did not fit");
}

#[test]
fn a_wide_window_keeps_the_whole_band() {
    for (w, h) in [(1440.0, 900.0), (1920.0, 1080.0), (2560.0, 1440.0), (3440.0, 1440.0)] {
        let harness = harness(w, h, Language::En);
        assert!(harness.query_by_label(MORE).is_none(), "{w}x{h}: the band fits, so there is no » button");
        assert!(harness.query_by_label(tail(Language::En)).is_some(), "{w}x{h}: the last group is on the band");
    }
}

#[test]
fn the_chinese_band_fits_the_default_window() {
    // The shipped Chinese interface is narrower than the English one: it still fits 1440 px, which
    // is the window the app opens at.
    let harness = harness(1440.0, 900.0, Language::Zh);
    assert!(harness.query_by_label("本标签页的更多命令").is_none(), "1440 px: the Chinese band fits, so there is no » button");
    assert!(harness.query_by_label(tail(Language::Zh)).is_some(), "1440 px: the last group is on the band");
}
