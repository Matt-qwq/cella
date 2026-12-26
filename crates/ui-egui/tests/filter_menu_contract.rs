//! The filter dropdown's frame: it fits a small window, names the column and its filter state,
//! distinguishes clearing this column from clearing every filter, and keeps search/Enter/Escape.

use cella_engine::Session;
use cella_engine::core::CellRef;
use cella_ui_egui::i18n::Language;
use cella_ui_egui::{SheetApp, grid};
use egui::{Event, Key, Modifiers, MouseWheelUnit, PointerButton, TouchPhase, accesskit::Role, vec2};
use egui_kittest::kittest::Queryable;
use serde_json::json;

type Harness = egui_kittest::Harness<'static, SheetApp>;

fn harness(session: Session, size: egui::Vec2) -> Harness {
    let mut h = egui_kittest::Harness::builder().with_size(size).build_ui_state(
        |ui, app: &mut SheetApp| {
            app.logic(ui.ctx());
            app.ui(ui);
        },
        {
            let mut app = SheetApp::new(session, Default::default());
            app.ui.language = Language::En;
            app
        },
    );
    h.run_steps(4);
    h
}

fn open_filter_menu(h: &mut Harness, address: &str) {
    let button = {
        let app = h.state();
        let sh = app.session.active().unwrap().wb.active().unwrap();
        let geo = grid::Geo::new(sh, app.grid.rect.unwrap(), app.view().scroll);
        grid::filter_button_rect(&geo, sh, CellRef::parse(address).unwrap()).center()
    };
    h.input_mut().events.push(Event::PointerMoved(button));
    for pressed in [true, false] {
        h.input_mut().events.push(Event::PointerButton { pos: button, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    }
    h.run_steps(4);
    assert!(h.state().grid.filter_menu.is_some(), "the filter menu opens on {address}");
}

fn hidden(h: &Harness, rows: std::ops::RangeInclusive<u32>) -> Vec<bool> {
    let sh = h.state().session.active().unwrap().wb.active().unwrap();
    rows.map(|r| sh.is_row_hidden(r)).collect()
}

fn key(h: &mut Harness, k: Key, m: Modifiers) {
    h.input_mut().events.push(Event::Key { key: k, physical_key: Some(k), pressed: true, repeat: false, modifiers: m });
    h.input_mut().events.push(Event::Key { key: k, physical_key: Some(k), pressed: false, repeat: false, modifiers: m });
    h.run_steps(2);
}

fn long_list() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    let mut rows = vec![vec![json!("Code")]];
    rows.extend((1..=30).map(|i| vec![json!(format!("ITEM-{i:03}"))]));
    s.execute("range.setValues", json!({"range": "A1", "values": rows})).unwrap();
    s.execute("data.filter", json!({"range": "A1:A31"})).unwrap();
    s.execute("selection.set", json!({"cell": "Z100"})).unwrap();
    s
}

#[test]
fn the_menu_fits_a_640x420_window_and_keeps_its_actions_reachable() {
    let mut h = harness(long_list(), vec2(640.0, 420.0));
    open_filter_menu(&mut h, "A1");
    let screen = h.ctx.content_rect();
    for label in ["A→Z", "Z→A", "OK", "Cancel"] {
        let rect = h.get_by_label(label).rect();
        assert!(screen.contains_rect(rect), "{label} sits outside the 640x420 window: {rect:?} in {screen:?}");
    }
    assert!(h.query_by_role_and_label(Role::Label, "A").is_some(), "the menu shows the column letter");
    assert!(h.query_by_role_and_label(Role::Label, "Code").is_some(), "the menu shows the column name");
    assert!(h.query_by_role_and_label(Role::Label, "Column unfiltered").is_some(), "the menu says this column itself has no filter");

    let first = h.get_by_label("ITEM-001").rect();
    let pointer = first.center();
    h.input_mut().events.push(Event::PointerMoved(pointer));
    h.run_steps(2);
    h.input_mut().events.push(Event::MouseWheel {
        unit: MouseWheelUnit::Line,
        delta: vec2(0.0, -3.0),
        phase: TouchPhase::Move,
        modifiers: Modifiers::NONE,
        source: egui::MouseWheelSource::Wheel,
    });
    h.run_steps(20);
    let now = h.query_by_label("ITEM-001").map(|n| n.rect().top());
    assert!(
        now.is_none_or(|y| y < first.top() - 20.0),
        "the value list still scrolls in the small window: ITEM-001 was at {}, now {now:?}",
        first.top()
    );

    h.get_by_label("Cancel").click();
    h.run_steps(2);
    assert!(h.state().grid.filter_menu.is_none(), "Cancel is reachable and closes the menu");
}

#[test]
fn the_menu_header_names_the_column_and_its_filter_state_and_elides_a_long_name() {
    let long = "A very long department name that must be ellipsized in the filter header";
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [[long], ["East"], ["West"]]})).unwrap();
    s.execute("data.filter", json!({"range": "A1:A3"})).unwrap();
    s.execute("selection.set", json!({"cell": "Z100"})).unwrap();
    let mut h = harness(s, vec2(1200.0, 800.0));
    open_filter_menu(&mut h, "A1");
    assert!(h.query_by_role_and_label(Role::Label, "A").is_some(), "the header keeps the column letter beside a long name");
    let name = h.get_by_role_and_label(Role::Label, long);
    assert!(name.rect().width() <= 220.0, "the long column name is elided, not stretched: {:?}", name.rect());
    assert!(name.rect().height() <= 26.0, "the long column name stays on one line: {:?}", name.rect());
    assert!(h.query_by_role_and_label(Role::Label, "Column unfiltered").is_some(), "the header reports this column has no filter yet");
    h.get_by_label("Cancel").click();
    h.run_steps(2);

    h.state_mut().run("data.filterBy", json!({"column": "A", "values": ["East"]})).unwrap();
    h.run_steps(2);
    open_filter_menu(&mut h, "A1");
    assert!(h.query_by_role_and_label(Role::Label, "Column filtered").is_some(), "the header reports this column has the rule that hides West");
}

#[test]
fn clearing_this_column_is_distinct_from_clearing_every_filter() {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Dept", "City"], ["East", "X"], ["West", "Y"], ["East", "Z"]]})).unwrap();
    s.execute("data.filter", json!({"range": "A1:B4"})).unwrap();
    s.execute("data.filterBy", json!({"column": "A", "values": ["East"]})).unwrap();
    s.execute("data.filterBy", json!({"column": "B", "values": ["X"]})).unwrap();
    let mut h = harness(s, vec2(1200.0, 800.0));
    assert_eq!(hidden(&h, 1..=3), [false, true, true], "the two columns together leave only the first row");

    open_filter_menu(&mut h, "B1");
    h.get_by_label("Clear Column").click();
    h.run_steps(4);
    assert_eq!(hidden(&h, 1..=3), [false, true, false], "clearing B leaves A's rule and brings the second East row back");
    assert_eq!(h.state().session.active().unwrap().wb.active().unwrap().autofilter.as_ref().unwrap().criteria.len(), 1, "only B's rule went");

    h.state_mut().run("data.filterBy", json!({"column": "B", "values": ["X"]})).unwrap();
    h.run_steps(2);
    open_filter_menu(&mut h, "B1");
    h.get_by_label("Clear All").click();
    h.run_steps(4);
    assert_eq!(hidden(&h, 1..=3), [false, false, false], "clearing all filters brings every row back");
    let d = h.state().session.active().unwrap();
    let sh = d.wb.active().unwrap();
    assert!(sh.autofilter.is_some(), "clearing the rules leaves the filter buttons installed");
    assert!(sh.autofilter.as_ref().unwrap().criteria.is_empty(), "every column's rule is gone");
}

#[test]
fn search_enter_and_escape_still_work_in_the_small_window() {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Fruit"], ["Apple"], ["Banana"], ["Cherry"]]})).unwrap();
    s.execute("data.filter", json!({"range": "A1:A4"})).unwrap();
    let mut h = harness(s, vec2(640.0, 420.0));

    open_filter_menu(&mut h, "A1");
    h.input_mut().events.push(Event::Text("an".into()));
    h.run_steps(2);
    key(&mut h, Key::Enter, Modifiers::NONE);
    assert_eq!(hidden(&h, 1..=3), [true, false, true], "searching and pressing Enter applies the searched value");
    assert!(h.state().grid.filter_menu.is_none(), "Enter closes the menu");

    open_filter_menu(&mut h, "A1");
    key(&mut h, Key::Escape, Modifiers::NONE);
    assert!(h.state().grid.filter_menu.is_none(), "Escape closes the menu");
}

#[test]
fn clearing_a_filter_restores_its_rows_but_keeps_manually_hidden_rows() {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Name"], ["Ana"], ["Bob"], ["Cid"]]})).unwrap();
    s.execute("data.filter", json!({"range": "A1:A4"})).unwrap();
    s.execute("data.filterBy", json!({"column": "A", "values": ["Ana", "Cid"]})).unwrap();
    s.execute("home.hideRows", json!({"rows": "2"})).unwrap();
    let mut h = harness(s, vec2(1200.0, 800.0));
    assert_eq!(hidden(&h, 1..=3), [true, true, false], "Ana is hidden by hand and Bob by the filter");

    open_filter_menu(&mut h, "A1");
    h.get_by_label("Clear Column").click();
    h.run_steps(4);
    assert_eq!(hidden(&h, 1..=3), [true, false, false], "clearing gives Bob back and leaves Ana hidden by hand");
}

#[test]
fn the_first_filter_on_a_table_uses_the_tables_range_not_the_far_selection() {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Name", "Qty"], ["a", 1], ["b", 2]]})).unwrap();
    s.execute("insert.table", json!({"range": "A1:B3", "header": true, "name": "Sales"})).unwrap();
    s.execute("table.totalRow", json!({"table": "Sales", "on": true})).unwrap();
    s.execute("selection.set", json!({"cell": "Z100"})).unwrap();
    let mut h = harness(s, vec2(1200.0, 800.0));
    let undo_before = h.state().session.doc().expect("document").undo.len();

    open_filter_menu(&mut h, "A1");
    {
        let d = h.state().session.active().expect("document");
        assert!(d.wb.active().expect("sheet").autofilter.is_none(), "opening must not install a filter");
        assert_eq!(d.selection.active.a1(), "Z100");
    }
    assert_eq!(h.state().session.doc().expect("document").undo.len(), undo_before, "opening makes no undo step");

    h.get_by_label("b").click();
    h.run_steps(2);
    h.get_by_label("OK").click();
    h.run_steps(4);

    let d = h.state().session.active().expect("document");
    let sh = d.wb.active().expect("sheet");
    let af = sh.autofilter.as_ref().expect("the table now has a filter");
    assert_eq!(af.range.a1(), "A1:B3", "the filter covers the table's header-to-data range, not the far selection");
    assert!(sh.is_row_hidden(2), "b/2 is hidden");
    assert!(!sh.is_row_hidden(1) && !sh.is_row_hidden(3), "a/1 and the totals row stay visible");
    assert_eq!(d.selection.active.a1(), "Z100", "the selection did not decide the filter range");
    assert_eq!(h.state().session.doc().expect("document").undo.len(), undo_before + 1, "the first filter is one undo step");
    assert!(h.state().grid.filter_menu.is_none(), "a successful first filter closes the menu");

    h.state_mut().run("edit.undo", json!({})).unwrap();
    h.run_steps(2);
    assert!(
        h.state().session.active().expect("document").wb.active().expect("sheet").autofilter.is_none(),
        "undo removes the filter the command installed"
    );
}
