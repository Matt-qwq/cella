//! The filter menu's sort row fits and shows its two directions as words, not only two arrows:
//! "升序" / "降序" (English "A→Z" / "Z→A") sit beside their icons and the colour sort keeps its
//! label. All three stay inside the popup in both languages.

use cella_engine::Session;
use cella_engine::core::CellRef;
use cella_ui_egui::i18n::Language;
use cella_ui_egui::{SheetApp, grid};
use egui::{Event, Modifiers, PointerButton};
use egui_kittest::kittest::Queryable;
use serde_json::json;

type Harness = egui_kittest::Harness<'static, SheetApp>;

fn open_filter_menu(language: Language) -> Harness {
    let mut session = Session::new();
    session.new_workbook();
    session.execute("range.setValues", json!({"range": "A1", "values": [["Name"], ["Ana"], ["Bia"], ["Caio"]]})).unwrap();
    session.execute("data.filter", json!({"range": "A1:A4"})).unwrap();
    let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1200.0, 800.0)).build_ui_state(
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
    h.run_steps(4);
    let button = {
        let app = h.state();
        let sh = app.session.active().unwrap().wb.active().unwrap();
        let geo = grid::Geo::new(sh, app.grid.rect.unwrap(), app.view().scroll);
        grid::filter_button_rect(&geo, sh, CellRef::parse("A1").unwrap()).center()
    };
    h.input_mut().events.push(Event::PointerMoved(button));
    for pressed in [true, false] {
        h.input_mut().events.push(Event::PointerButton { pos: button, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    }
    h.run_steps(4);
    assert!(h.state().grid.filter_menu.is_some(), "the filter menu opens");
    h
}

#[test]
fn the_sort_row_fits_the_popup_in_both_languages() {
    for (language, ascending, descending, colour, ok) in
        [(Language::Zh, "升序", "降序", "按填充色排序", "确定"), (Language::En, "A→Z", "Z→A", "Sort by Fill Colour", "OK")]
    {
        let h = open_filter_menu(language);
        // OK is the rightmost action, one margin in: nothing may reach past it.
        let body_right = h.get_by_label(ok).rect().right();
        let colour = h.get_by_label(colour).rect();
        assert!(colour.right() <= body_right, "{language:?}: the colour sort ends at {} but the popup ends at {body_right}", colour.right());
        for label in [ascending, descending] {
            let rect = h.get_by_label(label).rect();
            assert!(rect.width() > 24.0, "{label}: the direction is shown as a word, not only an icon ({} px)", rect.width());
            assert!(rect.right() <= body_right, "{label}: the direction ends at {} but the popup ends at {body_right}", rect.right());
        }
    }
}
