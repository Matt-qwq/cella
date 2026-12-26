//! The filter dropdown's state follows the engine, and a draft lives only while its menu is open:
//! reopening a column shows the rule that is really applied, OK without an edit changes nothing,
//! and a cancelled draft never reaches another sheet or a later opening.

use cella_engine::Session;
use cella_engine::core::CellRef;
use cella_engine::model::FilterCriterion;
use cella_ui_egui::i18n::Language;
use cella_ui_egui::{SheetApp, grid};
use egui::{Event, Key, Modifiers, PointerButton, accesskit::Role, vec2};
use egui_kittest::kittest::{NodeT as _, Queryable};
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

fn key(h: &mut Harness, k: Key, m: Modifiers) {
    h.input_mut().events.push(Event::Key { key: k, physical_key: Some(k), pressed: true, repeat: false, modifiers: m });
    h.input_mut().events.push(Event::Key { key: k, physical_key: Some(k), pressed: false, repeat: false, modifiers: m });
    h.run_steps(2);
}

fn hidden(h: &Harness, rows: std::ops::RangeInclusive<u32>) -> Vec<bool> {
    let sh = h.state().session.active().unwrap().wb.active().unwrap();
    rows.map(|r| sh.is_row_hidden(r)).collect()
}

fn criterion(h: &Harness) -> Vec<(u32, FilterCriterion)> {
    h.state().session.active().unwrap().wb.active().unwrap().autofilter.as_ref().map(|af| af.criteria.clone()).unwrap_or_default()
}

#[test]
fn an_existing_custom_rule_reopens_as_that_rule_and_unchanged_ok_keeps_it() {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Name"], ["Ana"], ["Bia"], ["Zed"]]})).unwrap();
    s.execute("data.filter", json!({"range": "A1:A4"})).unwrap();
    s.execute("data.filterBy", json!({"column": "A", "custom": {"op": "contains", "value": "a"}})).unwrap();
    s.execute("selection.set", json!({"cell": "Z100"})).unwrap();
    let mut h = harness(s, vec2(1200.0, 800.0));
    let before = hidden(&h, 1..=3);
    assert_eq!(before, [false, false, true], "only Zed lacks an a");

    open_filter_menu(&mut h, "A1");
    assert!(h.query_by_role_and_label(Role::Label, "A").is_some(), "the menu shows the column letter");
    assert!(h.query_by_role_and_label(Role::Label, "Name").is_some(), "the menu shows the column name");
    assert!(h.query_by_role_and_label(Role::Label, "Column filtered").is_some(), "the menu says this column is filtered");
    assert!(h.query_by_label("Contains…").is_some(), "the condition tab is the open one");
    assert!(
        h.get_all_by_role(Role::TextInput).any(|n| n.value().as_deref() == Some("a")),
        "the condition's value is in the field: {:?}",
        h.get_all_by_role(Role::TextInput).map(|n| n.value()).collect::<Vec<_>>()
    );

    h.get_by_label("OK").click();
    h.run_steps(2);
    assert!(h.state().grid.filter_menu.is_none(), "OK closes the menu");
    assert_eq!(hidden(&h, 1..=3), before, "OK without an edit must not change the rows");
    assert!(matches!(criterion(&h).as_slice(), [(0, FilterCriterion::Custom { .. })]), "the column keeps its custom rule: {:?}", criterion(&h));
}

#[test]
fn a_rule_this_menu_cannot_show_is_not_replaced_by_an_unchanged_ok() {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Amount"], [1], [2], [3], [4], [5]]})).unwrap();
    s.execute("data.filter", json!({"range": "A1:A6"})).unwrap();
    s.execute("data.filterBy", json!({"column": "A", "top": {"count": 2}})).unwrap();
    let mut h = harness(s, vec2(1200.0, 800.0));
    let before = hidden(&h, 1..=5);
    assert!(before.iter().any(|h| *h), "a top-2 filter hides the rows below the top two");

    open_filter_menu(&mut h, "A1");
    assert!(h.query_by_role_and_label(Role::Label, "Column filtered").is_some(), "the header still says a rule is set");
    h.get_by_label("OK").click();
    h.run_steps(2);
    assert_eq!(hidden(&h, 1..=5), before, "opening and pressing OK without an edit must not replace the rule");
    assert!(matches!(criterion(&h).as_slice(), [(0, FilterCriterion::Top10 { count: 2, .. })]), "the top-2 rule stays: {:?}", criterion(&h));
}

#[test]
fn a_cancelled_draft_never_reaches_another_sheet_or_a_later_opening() {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Name"], ["Ana"], ["Zed"]]})).unwrap();
    s.execute("data.filter", json!({"range": "A1:A3"})).unwrap();
    s.execute("home.insertSheet", json!({"name": "Second"})).unwrap();
    s.execute("sheet.activate", json!({"sheet": "Second"})).unwrap();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Name"], ["Bee"], ["Zoo"]]})).unwrap();
    s.execute("data.filter", json!({"range": "A1:A3"})).unwrap();
    s.execute("sheet.activate", json!({"sheet": "Sheet1"})).unwrap();
    let mut h = harness(s, vec2(1200.0, 800.0));

    open_filter_menu(&mut h, "A1");
    h.get_by_label("Text Filters").click();
    h.run_steps(4);
    h.get_by_label("Contains…").click();
    h.run_steps(4);
    let field = h.get_by_role_and_label(Role::TextInput, "Type a value to filter by");
    field.click();
    h.run_steps(2);
    h.input_mut().events.push(Event::Text("zed".into()));
    h.run_steps(2);
    assert!(
        h.get_all_by_role(Role::TextInput).any(|n| n.value().as_deref() == Some("zed")),
        "the draft was typed: {:?}",
        h.get_all_by_role(Role::TextInput).map(|n| n.value()).collect::<Vec<_>>()
    );
    key(&mut h, Key::Escape, Modifiers::NONE);
    assert!(h.state().grid.filter_menu.is_none(), "Escape closes the menu");

    h.state_mut().run("sheet.activate", json!({"sheet": "Second"})).unwrap();
    h.run_steps(4);
    open_filter_menu(&mut h, "A1");
    h.get_by_label("Text Filters").click();
    h.run_steps(4);
    assert!(
        !h.get_all_by_role(Role::TextInput).any(|n| n.value().as_deref() == Some("zed")),
        "a draft from another sheet is not shown here: {:?}",
        h.get_all_by_role(Role::TextInput).map(|n| n.value()).collect::<Vec<_>>()
    );
    h.get_by_label("Cancel").click();
    h.run_steps(2);

    open_filter_menu(&mut h, "A1");
    h.get_by_label("Text Filters").click();
    h.run_steps(4);
    assert!(!h.get_all_by_role(Role::TextInput).any(|n| n.value().as_deref() == Some("zed")), "a cancelled draft is not kept for the next opening");
}

#[test]
fn a_fill_colour_rule_reopens_on_the_colour_tab_with_its_colour_selected() {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Name"], ["Red"], ["Red"], ["Green"]]})).unwrap();
    s.execute("home.fillColor", json!({"range": "A2:A3", "color": "#FF0000"})).unwrap();
    s.execute("home.fillColor", json!({"range": "A4", "color": "#00FF00"})).unwrap();
    s.execute("data.filter", json!({"range": "A1:A4"})).unwrap();
    s.execute("data.filterBy", json!({"column": "A", "fillColor": "#FF0000"})).unwrap();
    let mut h = harness(s, vec2(1200.0, 800.0));
    let before = hidden(&h, 1..=3);
    assert_eq!(before, [false, false, true], "the green row is hidden");

    open_filter_menu(&mut h, "A1");
    assert!(h.query_by_label("By Colour").is_some(), "the colour tab exists");
    assert!(
        h.get_by_label("#FF0000").accesskit_node().toggled() == Some(egui::accesskit::Toggled::True),
        "the active fill colour is shown as selected"
    );
    h.get_by_label("OK").click();
    h.run_steps(2);
    assert_eq!(hidden(&h, 1..=3), before, "OK without an edit keeps the colour filter");
    assert!(matches!(criterion(&h).as_slice(), [(0, FilterCriterion::FillColor(_))]), "the fill-colour rule stays: {:?}", criterion(&h));
}

#[test]
fn a_filtered_neighbour_does_not_make_this_column_read_as_unfiltered_or_filtered_wrongly() {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Dept", "City"], ["East", "X"], ["West", "Y"], ["East", "Z"]]})).unwrap();
    s.execute("data.filter", json!({"range": "A1:B4"})).unwrap();
    s.execute("data.filterBy", json!({"column": "A", "values": ["East"]})).unwrap();
    let mut h = harness(s, vec2(1200.0, 800.0));

    open_filter_menu(&mut h, "B1");
    assert!(h.query_by_role_and_label(Role::Label, "Column unfiltered").is_some(), "B itself has no rule");
    assert!(h.query_by_role_and_label(Role::Label, "Column filtered").is_none(), "A's rule must not be blamed on B");
    h.get_by_label("Cancel").click();
    h.run_steps(2);

    open_filter_menu(&mut h, "A1");
    assert!(h.query_by_role_and_label(Role::Label, "Column filtered").is_some(), "A has the rule");
    assert!(h.query_by_role_and_label(Role::Label, "Column unfiltered").is_none(), "A's own rule is not read as unfiltered");
}

#[test]
fn an_empty_search_and_ok_leave_the_rule_and_rows_alone() {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Name"], ["Ana"], ["Bia"], ["Zed"]]})).unwrap();
    s.execute("data.filter", json!({"range": "A1:A4"})).unwrap();
    s.execute("data.filterBy", json!({"column": "A", "values": ["Ana"]})).unwrap();
    let mut h = harness(s, vec2(1200.0, 800.0));
    let before = hidden(&h, 1..=3);
    let rule = criterion(&h);

    open_filter_menu(&mut h, "A1");
    let search = h.get_by_role_and_label(Role::TextInput, "Contains any keyword, separated by spaces");
    search.click();
    h.run_steps(2);
    h.input_mut().events.push(Event::Text("zzz".into()));
    h.run_steps(2);
    assert!(h.query_by_label("No matching values").is_some(), "the list says there are no matches");
    h.get_by_label("OK").click();
    h.run_steps(2);

    assert_eq!(hidden(&h, 1..=3), before, "an empty search must not clear or replace the rule");
    assert_eq!(criterion(&h), rule, "the rule itself is unchanged");
}

#[test]
fn editing_one_tab_and_confirming_on_another_does_not_clear_the_rule() {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Name"], ["Red"], ["Red"], ["Green"]]})).unwrap();
    s.execute("home.fillColor", json!({"range": "A2:A3", "color": "#FF0000"})).unwrap();
    s.execute("home.fillColor", json!({"range": "A4", "color": "#00FF00"})).unwrap();
    s.execute("data.filter", json!({"range": "A1:A4"})).unwrap();
    s.execute("data.filterBy", json!({"column": "A", "fillColor": "#FF0000"})).unwrap();
    let mut h = harness(s, vec2(1200.0, 800.0));
    let before = hidden(&h, 1..=3);
    let rule = criterion(&h);

    open_filter_menu(&mut h, "A1");
    h.get_by_label("#00FF00").click();
    h.run_steps(2);
    h.get_by_label("By Values").click();
    h.run_steps(2);
    h.get_by_label("OK").click();
    h.run_steps(2);

    assert_eq!(hidden(&h, 1..=3), before, "an unedited values tab must not clear the colour rule just chosen");
    assert_eq!(criterion(&h), rule, "the rule itself is unchanged");
}

#[test]
fn between_without_an_upper_bound_is_not_applied() {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Amount"], [1], [2], [3]]})).unwrap();
    s.execute("data.filter", json!({"range": "A1:A4"})).unwrap();
    let mut h = harness(s, vec2(1200.0, 800.0));
    let before = hidden(&h, 1..=3);

    open_filter_menu(&mut h, "A1");
    h.get_by_label("Number Filters").click();
    h.run_steps(4);
    h.get_by_label("Between…").click();
    h.run_steps(4);
    assert!(
        h.query_by_role_and_label(Role::TextInput, "and").is_some(),
        "choosing Between shows both bounds; otherwise the click did not select the operator"
    );
    let lower = h.get_by_role_and_label(Role::TextInput, "Type a value to filter by");
    lower.click();
    h.run_steps(2);
    h.input_mut().events.push(Event::Text("1".into()));
    h.run_steps(2);
    h.get_by_label("OK").click();
    h.run_steps(2);

    assert_eq!(hidden(&h, 1..=3), before, "an unfinished between must not hide rows");
    assert!(criterion(&h).is_empty(), "an unfinished between must not install a rule");
}

#[test]
fn no_fill_and_theme_colours_are_not_offered_as_filters() {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Name"], ["Red"], ["Plain"]]})).unwrap();
    s.execute("home.fillColor", json!({"range": "A2", "color": "#FF0000"})).unwrap();
    s.execute("data.filter", json!({"range": "A1:A3"})).unwrap();
    let mut h = harness(s, vec2(1200.0, 800.0));

    open_filter_menu(&mut h, "A1");
    h.get_by_label("By Colour").click();
    h.run_steps(4);
    assert!(h.query_by_label("No Fill").is_none(), "no fill is not offered as a fill filter");
    assert!(h.query_by_label("No fill and theme colours can't be filtered here.").is_some(), "the menu explains why those colours are absent");
}
