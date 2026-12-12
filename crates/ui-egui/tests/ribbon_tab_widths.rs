//! How wide each ribbon tab's band is, in the two shipped languages.
//!
//! The Home tab's budget is the reference (tests/ribbon_sizes.rs): a band that needs more than
//! 1330 px in Chinese or 1470 px in English scrolls sideways. Every other tab is held to the same
//! budget here, so adding a label to a tab fails in this file rather than in a screenshot taken
//! on one machine at one size. Insert is held to 1280 px, the narrowest window the tab is
//! designed to fit whole.

use cella_engine::Session;
use cella_ui_egui::SheetApp;
use cella_ui_egui::i18n::Language;
use egui_kittest::kittest::Queryable;
use serde_json::json;

type Harness = egui_kittest::Harness<'static, SheetApp>;

/// The accessible names the band's scroll chevrons give themselves (ribbon.rs), per language.
fn chevrons(language: Language) -> (&'static str, &'static str) {
    match language {
        Language::Zh => ("向右滚动功能区", "向左滚动功能区"),
        _ => ("Scroll the ribbon right", "Scroll the ribbon left"),
    }
}

fn harness(w: f32, tab: &str, language: Language) -> Harness {
    let mut session = Session::new();
    session.new_workbook();
    if tab == "Table Design" {
        // The contextual tab is on the band only while the active cell is in a table.
        session.execute("insert.table", json!({"range": "A1:B3", "header": true})).unwrap();
        session.execute("selection.set", json!({"range": "A1"})).unwrap();
    }
    let mut harness = egui_kittest::Harness::builder().with_size(egui::vec2(w, 900.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            app.logic(ui.ctx());
            app.ui(ui);
        },
        {
            let mut app = SheetApp::new(session, Default::default());
            app.ui.language = language;
            app.ui.ribbon_tab = tab.to_string();
            app
        },
    );
    harness.ctx.set_fonts(cella_ui_egui::theme::font_definitions());
    // Whether the band fits is answered from the previous frame's measurement, so settle it first.
    harness.run_steps(4);
    harness
}

fn fits(w: f32, tab: &str, language: Language) -> bool {
    let harness = harness(w, tab, language);
    let (right, left) = chevrons(language);
    // A contextual tab whose context is missing draws no band at all, which would read as
    // "fits" at any width: the table's own cells have to be on the band for the answer to count.
    let drawn = match tab {
        "Table Design" => harness.query_by_label(if language == Language::Zh { "调整表格大小" } else { "Resize Table" }).is_some(),
        _ => true,
    };
    drawn && harness.query_by_label(right).is_none() && harness.query_by_label(left).is_none()
}

/// The narrowest window that shows the whole band, to within 5 px.
fn fit_width(tab: &str, language: Language) -> f32 {
    let (mut lo, mut hi) = (400.0_f32, 2400.0_f32);
    while hi - lo > 5.0 {
        let mid = (lo + hi) / 2.0;
        if fits(mid, tab, language) {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    hi
}

#[test]
fn every_tab_fits_the_home_budget() {
    for tab in ["Insert", "Formulas", "Page Layout", "Data", "View", "Draw", "Review", "Table Design"] {
        for (language, budget) in [(Language::Zh, 1330.0), (Language::En, 1470.0)] {
            let w = fit_width(tab, language);
            eprintln!("{tab} {language:?}: {w} px (budget {budget})");
            assert!(w <= budget, "{tab} {language:?}: the band needs {w} px, the budget is {budget}");
        }
    }
}

#[test]
fn insert_fits_a_1280_px_window() {
    for language in [Language::Zh, Language::En] {
        let w = fit_width("Insert", language);
        eprintln!("Insert {language:?}: {w} px");
        assert!(w <= 1280.0, "Insert {language:?}: the band needs {w} px, more than a 1280 px window");
    }
}
