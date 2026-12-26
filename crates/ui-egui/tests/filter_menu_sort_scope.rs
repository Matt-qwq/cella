//! Sorting from a column's filter menu acts on that filter's range, keeps the header row, and
//! reports a refused command instead of closing as if it had worked. A filter that is hiding
//! rows blocks the menu's sort buttons: the engine would sort those hidden rows too.

use cella_engine::Session;
use cella_engine::core::CellRef;
use cella_ui_egui::i18n::Language;
use cella_ui_egui::{SheetApp, grid};
use egui::{Event, Modifiers, PointerButton, vec2};
use egui_kittest::kittest::{NodeT as _, Queryable};
use serde_json::json;

type Harness = egui_kittest::Harness<'static, SheetApp>;

fn harness(session: Session) -> Harness {
    let mut h = egui_kittest::Harness::builder().with_size(vec2(1200.0, 800.0)).build_ui_state(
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

fn text(h: &Harness, address: &str) -> String {
    let d = h.state().session.active().unwrap();
    let sh = d.wb.active().unwrap();
    cella_engine::display::cell_text(&d.wb, sh, CellRef::parse(address).unwrap())
}

fn all_text_book() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s.execute(
        "range.setValues",
        json!({"range": "A1", "values": [
            ["Name", "Role", "City"],
            ["Beta", "User", "Y"],
            ["Alpha", "Admin", "X"],
            ["Gamma", "Guest", "Z"]
        ]}),
    )
    .unwrap();
    s.execute("range.setValues", json!({"range": "F1", "values": [["Other", "N"], [90, "x"], [10, "y"]]})).unwrap();
    s.execute("data.filter", json!({"range": "A1:C4"})).unwrap();
    s
}

#[test]
fn sort_from_the_dropdown_sorts_the_filtered_range_not_the_active_block() {
    let mut s = all_text_book();
    s.execute("selection.set", json!({"cell": "F2"})).unwrap();
    let mut h = harness(s);

    open_filter_menu(&mut h, "A1");
    assert_eq!(h.state().session.active().unwrap().selection.active.a1(), "F2", "the filter button does not move the active cell");
    h.get_by_label("A→Z").click();
    h.run_steps(4);

    assert_eq!(text(&h, "A1"), "Name", "the all-text header row stays a header");
    assert_eq!(
        (text(&h, "A2"), text(&h, "B2"), text(&h, "C2")),
        ("Alpha".into(), "Admin".into(), "X".into()),
        "the filtered column's first row sorts up with its row"
    );
    assert_eq!((text(&h, "A3"), text(&h, "B3")).0, "Beta");
    assert_eq!((text(&h, "A4"), text(&h, "B4")).0, "Gamma");
    assert_eq!((text(&h, "F2"), text(&h, "F3")), ("90".into(), "10".into()), "the active cell's block is untouched");

    h.state_mut().run("edit.undo", json!({})).unwrap();
    h.run_steps(4);
    assert_eq!(text(&h, "A1"), "Name", "the header is still the header after one undo");
    assert_eq!(text(&h, "A2"), "Beta", "one undo brings the sort back");
    assert_eq!(text(&h, "A3"), "Alpha");
    assert_eq!(text(&h, "A4"), "Gamma");
}

#[test]
fn a_sort_the_engine_refuses_is_reported() {
    let mut s = Session::new();
    s.new_workbook();
    s.execute(
        "range.setValues",
        json!({"range": "A1", "values": [
            ["Name", "Qty"],
            ["Beta", 2],
            ["Alpha", 1],
            ["Gamma", 3]
        ]}),
    )
    .unwrap();
    s.execute("data.filter", json!({"range": "A1:B4"})).unwrap();
    s.execute("home.mergeCells", json!({"range": "A2:B2"})).unwrap();
    s.execute("selection.set", json!({"cell": "A1"})).unwrap();
    let mut h = harness(s);
    let before = {
        let d = h.state().session.active().unwrap();
        d.wb.active().unwrap().value(CellRef::parse("A3").unwrap())
    };

    open_filter_menu(&mut h, "A1");
    h.get_by_label("A→Z").click();
    h.run_steps(2);

    assert!(h.state().message.is_some(), "a refused sort must show its error, not close silently");
    let after = {
        let d = h.state().session.active().unwrap();
        d.wb.active().unwrap().value(CellRef::parse("A3").unwrap())
    };
    assert_eq!(after, before, "a refused sort leaves the cells alone");
}

#[test]
fn a_filter_that_is_hiding_rows_blocks_sorting_until_it_is_cleared() {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Name"], ["Beta"], ["Alpha"], ["Gamma"]]})).unwrap();
    s.execute("data.filter", json!({"range": "A1:A4"})).unwrap();
    s.execute("data.filterBy", json!({"column": "A", "values": ["Beta", "Gamma"]})).unwrap();
    let mut h = harness(s);
    assert!(h.state().session.active().unwrap().wb.active().unwrap().is_row_hidden(2), "the filter hides Alpha");

    open_filter_menu(&mut h, "A1");
    for label in ["A→Z", "Z→A", "Sort by Fill Colour"] {
        let sort = h.get_by_label(label);
        assert!(sort.accesskit_node().is_disabled(), "{label} is disabled while a filter hides rows");
    }
    assert!(h.query_by_label("Clear the filter before sorting.").is_some(), "the reason is visible");
    let journal = h.state().session.journal.len();
    let button = h.get_by_label("A→Z").rect().center();
    h.input_mut().events.push(Event::PointerMoved(button));
    for pressed in [true, false] {
        h.input_mut().events.push(Event::PointerButton { pos: button, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    }
    h.run_steps(2);
    assert_eq!(h.state().session.journal.len(), journal, "a disabled sort adds no undo step");
    assert_eq!(text(&h, "A2"), "Beta", "the disabled sort did not move the rows");

    h.get_by_label("Clear Column").click();
    h.run_steps(4);
    open_filter_menu(&mut h, "A1");
    assert!(h.query_by_label("Clear the filter before sorting.").is_none(), "the reason goes once no filter hides rows");
    h.get_by_label("A→Z").click();
    h.run_steps(4);
    assert_eq!(text(&h, "A1"), "Name");
    assert_eq!(
        (text(&h, "A2"), text(&h, "A3"), text(&h, "A4")),
        ("Alpha".into(), "Beta".into(), "Gamma".into()),
        "sorting works again after clearing the filter"
    );
}

#[test]
fn manually_hidden_rows_do_not_block_sorting() {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Name"], ["Beta"], ["Alpha"], ["Gamma"]]})).unwrap();
    s.execute("data.filter", json!({"range": "A1:A4"})).unwrap();
    s.execute("home.hideRows", json!({"rows": "3"})).unwrap();
    let mut h = harness(s);

    open_filter_menu(&mut h, "A1");
    assert!(!h.get_by_label("A→Z").accesskit_node().is_disabled(), "a manual hide is not a filter and does not disable sorting");
    assert!(h.query_by_label("Clear the filter before sorting.").is_none(), "a manual hide needs no warning");
}

#[test]
fn sorting_a_filtered_table_keeps_its_totals_row_out_of_the_data() {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Name", "Qty"], ["Beta", 2], ["Alpha", 1]]})).unwrap();
    s.execute("insert.table", json!({"range": "A1:B3", "header": true, "name": "Sales"})).unwrap();
    s.execute("table.totalRow", json!({"table": "Sales", "on": true})).unwrap();
    let mut h = harness(s);
    let undo_before = h.state().session.doc().expect("document").undo.len();

    open_filter_menu(&mut h, "A1");
    {
        let d = h.state().session.active().expect("document");
        assert!(d.wb.active().expect("sheet").autofilter.is_none(), "opening the menu must not install a table filter");
    }
    assert_eq!(h.state().session.doc().expect("document").undo.len(), undo_before, "opening the menu makes no undo step");
    h.get_by_label("A→Z").click();
    h.run_steps(4);

    assert_eq!(text(&h, "A1"), "Name", "the table header stays the header");
    assert_eq!((text(&h, "A2"), text(&h, "B2")), ("Alpha".into(), "1".into()), "the data rows sort");
    assert_eq!((text(&h, "A3"), text(&h, "B3")).0, "Beta");
    assert_eq!(text(&h, "A4"), "Total", "the totals row stays below the data");
    let range = h.state().session.active().unwrap().wb.active().unwrap().tables[0].range.a1();
    assert_eq!(range, "A1:B4", "the table keeps its range, totals row included");
}

#[test]
fn colour_sort_keeps_a_text_header_and_groups_equal_colours() {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Name"], ["Beta"], ["Alpha"], ["Gamma"]]})).unwrap();
    s.execute("home.fillColor", json!({"range": "A2", "color": "#FF0000"})).unwrap();
    s.execute("home.fillColor", json!({"range": "A3", "color": "#0000FF"})).unwrap();
    s.execute("home.fillColor", json!({"range": "A4", "color": "#FF0000"})).unwrap();
    s.execute("data.filter", json!({"range": "A1:A4"})).unwrap();
    let mut h = harness(s);

    open_filter_menu(&mut h, "A1");
    h.get_by_label("Sort by Fill Colour").click();
    h.run_steps(4);

    assert_eq!(text(&h, "A1"), "Name", "the all-text header row stays a header");
    assert_eq!(text(&h, "A2"), "Alpha", "the blue row comes before red by fill colour value");
    assert_eq!((text(&h, "A3"), text(&h, "A4")), ("Beta".into(), "Gamma".into()), "the equal red rows stay grouped in their original order");
}

#[test]
fn colour_sort_keeps_a_tables_totals_row_out_of_the_data() {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Name", "Qty"], ["Beta", 1], ["Alpha", 2], ["Gamma", 3]]})).unwrap();
    s.execute("insert.table", json!({"range": "A1:B4", "header": true, "name": "Sales"})).unwrap();
    s.execute("table.totalRow", json!({"table": "Sales", "on": true})).unwrap();
    s.execute("home.fillColor", json!({"range": "A2", "color": "#FF0000"})).unwrap();
    s.execute("home.fillColor", json!({"range": "A3", "color": "#0000FF"})).unwrap();
    s.execute("home.fillColor", json!({"range": "A5", "color": "#FF0000"})).unwrap();
    let mut h = harness(s);

    open_filter_menu(&mut h, "A1");
    h.get_by_label("Sort by Fill Colour").click();
    h.run_steps(4);

    assert_eq!(text(&h, "A1"), "Name");
    assert_eq!((text(&h, "A2"), text(&h, "B2")), ("Alpha".into(), "2".into()));
    assert_eq!((text(&h, "A3"), text(&h, "B3")), ("Beta".into(), "1".into()));
    assert_eq!((text(&h, "A4"), text(&h, "B4")).0, "Gamma");
    assert_eq!(text(&h, "A5"), "Total", "the totals row stays below the data");
    let range = h.state().session.active().unwrap().wb.active().unwrap().tables[0].range.a1();
    assert_eq!(range, "A1:B5", "the table keeps its range, totals row included");
}

#[test]
fn sorting_an_autofilter_that_contains_a_table_is_blocked() {
    let mut s = Session::new();
    s.new_workbook();
    let mut rows = vec![vec![json!("Name"), json!("Qty"), json!("Note")]];
    rows.extend((1..=9).map(|i| vec![json!(format!("Row {i}")), json!(i), json!("x")]));
    s.execute("range.setValues", json!({"range": "A1", "values": rows})).unwrap();
    s.execute("data.filter", json!({"range": "A1:C10"})).unwrap();
    let table = s.execute("insert.table", json!({"range": "B2:C5", "header": true})).unwrap();
    let name = table["table"].as_str().expect("the table's name").to_string();
    s.execute("table.totalRow", json!({"table": name, "on": true})).unwrap();
    let mut h = harness(s);

    open_filter_menu(&mut h, "A1");
    assert!(h.get_by_label("A→Z").accesskit_node().is_disabled(), "a filter over a table cannot be sorted from outside the table");
    assert!(h.query_by_label("This filter covers a table; sorting is unavailable here.").is_some(), "the reason is visible");
}
