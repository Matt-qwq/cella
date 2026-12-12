//! A letter shown on a submenu row opens that submenu, as hovering the row does. egui opens a
//! submenu on hover or click only, so the rows that carry a letter used to show a key that did
//! nothing (Conditional Formatting's five groups, the sheet tab menu's Tab Color).

use cella_engine::Session;
use cella_ui_egui::SheetApp;
use egui::{Event, vec2};
use egui_kittest::kittest::Queryable as _;

type Harness = egui_kittest::Harness<'static, SheetApp>;

/// A blank workbook drawn at 1800 × 800: wide enough for the whole Home band.
fn harness() -> Harness {
    let mut session = Session::new();
    session.new_workbook();
    let mut h = Harness::builder().with_size(vec2(1800.0, 800.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            app.logic(ui.ctx());
            app.ui(ui);
        },
        SheetApp::new(session, Default::default()),
    );
    h.run_steps(4);
    h
}

fn has(h: &Harness, label: &str) -> bool {
    h.query_all_by_label(label).next().is_some()
}

fn open_conditional_formatting() -> Harness {
    let mut h = harness();
    h.get_by_label("Conditional Formatting").click();
    h.run_steps(4);
    assert!(has(&h, "Highlight Cells Rules"), "the menu is open");
    assert!(!has(&h, "Duplicate Values…"), "no group is open yet");
    h
}

#[test]
fn a_letter_opens_a_group_and_the_group_then_takes_its_own_letters() {
    let mut h = open_conditional_formatting();
    h.input_mut().events.push(Event::Text("h".into()));
    h.run_steps(6);
    assert!(has(&h, "Duplicate Values…"), "H opened Highlight Cells Rules");
    assert!(has(&h, "Highlight Cells Rules"), "and the menu is still open behind it");

    // D is Duplicate Values… in that group (Data Bars, in the menu behind, answers to D too).
    h.input_mut().events.push(Event::Text("d".into()));
    h.run_steps(4);
    assert!(h.state().session.journal.iter().any(|(id, _)| id == "home.conditionalFormat"), "D ran Duplicate Values…");
    assert!(!has(&h, "Highlight Cells Rules"), "and the menu closed with it");
}

#[test]
fn a_letter_opens_a_group_while_the_pointer_rests_on_another_row() {
    let mut h = open_conditional_formatting();
    let elsewhere = h.get_by_label("Manage Rules…").rect().center();
    h.input_mut().events.push(Event::PointerMoved(elsewhere));
    h.run_steps(2);
    h.input_mut().events.push(Event::Text("t".into()));
    h.run_steps(6);
    assert!(has(&h, "Top 10 Items"), "T opened Top/Bottom Rules although the pointer is on another row");
    // It stays open while the pointer stays where it was.
    h.run_steps(6);
    assert!(has(&h, "Top 10 Items"), "and stays open while the pointer does not move");
}

#[test]
fn the_pointer_on_another_group_takes_the_submenu_back() {
    let mut h = open_conditional_formatting();
    h.input_mut().events.push(Event::Text("h".into()));
    h.run_steps(6);
    assert!(has(&h, "Duplicate Values…"), "H opened Highlight Cells Rules");

    // Hovering another group closes the one the letter opened and opens that one, as it does for
    // a submenu opened by hovering.
    let data_bars = h.get_by_label("Data Bars").rect().center();
    h.input_mut().events.push(Event::PointerMoved(data_bars));
    h.run_steps(6);
    assert!(!has(&h, "Duplicate Values…"), "the letter's group closed");
    assert!(has(&h, "Blue"), "and Data Bars opened");
}
