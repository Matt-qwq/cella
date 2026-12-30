//! Daily UI scenarios: four real control chains driven through the harness's event
//! injection (pointer button clicks on the filter dropdown button and its value
//! rows, dialog button clicks, Shift+F10 plus a menu letter), each asserted on
//! the engine's final state rather than on the absence of a panic.
//!
//! Pixel paths no harness here can drive (real IME composition, mouse-drag fill
//! handles) are not claimed by these tests.

use cella_engine::Session;
use cella_engine::core::{CellRef, Value};
use cella_engine::model::FilterCriterion;
use cella_ui_egui::{SheetApp, grid};
use egui::{Event, Key, Modifiers, PointerButton};
use egui_kittest::kittest::Queryable as _;
use serde_json::json;

type Harness = egui_kittest::Harness<'static, SheetApp>;

fn harness(session: Session) -> Harness {
    let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1400.0, 900.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        SheetApp::new(session, Default::default()),
    );
    h.run_steps(4);
    h
}

fn key(h: &mut Harness, k: Key, m: Modifiers) {
    h.input_mut().events.push(Event::Key { key: k, physical_key: Some(k), pressed: true, repeat: false, modifiers: m });
    h.input_mut().events.push(Event::Key { key: k, physical_key: Some(k), pressed: false, repeat: false, modifiers: m });
    h.run_steps(2);
}

fn value(h: &Harness, cell: &str) -> Value {
    h.state().session.active().unwrap().wb.active().unwrap().value(CellRef::parse(cell).unwrap())
}

fn primary_click(h: &mut Harness, pos: egui::Pos2) {
    h.input_mut().events.push(Event::PointerMoved(pos));
    for pressed in [true, false] {
        h.input_mut().events.push(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    }
    h.run_steps(2);
}

fn open_filter_menu(h: &mut Harness, address: &str) {
    let button = {
        let app = h.state();
        let sh = app.session.active().unwrap().wb.active().unwrap();
        let geo = grid::Geo::new(sh, app.grid.rect.unwrap(), app.view().scroll);
        grid::filter_button_rect(&geo, sh, CellRef::parse(address).unwrap()).center()
    };
    primary_click(h, button);
    h.run_steps(2);
    assert!(h.state().grid.filter_menu.is_some(), "the filter menu opens on {address}");
}

/// Chain 1: open the AutoFilter dropdown by clicking its header button, uncheck
/// one value with a real pointer click, press OK, and check the engine's rule,
/// hidden-row bitmap and visible values.
#[test]
fn filter_dropdown_uncheck_hides_only_that_value() {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Dept"], ["East"], ["West"], ["East"], ["North"]]})).unwrap();
    s.execute("data.filter", json!({"range": "A1:A5"})).unwrap();
    s.execute("selection.set", json!({"cell": "Z100"})).unwrap();
    let mut h = harness(s);

    open_filter_menu(&mut h, "A1");
    let west = h.get_by_label("West").rect().center();
    primary_click(&mut h, west);
    assert!(h.state().grid.filter_menu.is_some(), "unchecking a value keeps the menu open");
    h.get_by_label("OK").click();
    h.run_steps(4);
    assert!(h.state().grid.filter_menu.is_none(), "OK closes the filter menu");

    let sh = h.state().session.active().unwrap().wb.active().unwrap();
    let hidden: Vec<bool> = (1..=4).map(|r| sh.is_row_hidden(r)).collect();
    assert_eq!(hidden, [false, true, false, false], "only the West row is hidden");
    let visible: Vec<String> = (1..=4).filter(|r| !sh.is_row_hidden(*r)).map(|r| sh.value(CellRef::new(r, 0)).display()).collect();
    assert_eq!(visible, ["East", "East", "North"], "the visible Dept values");
    let criteria = sh.autofilter.as_ref().expect("the AutoFilter stays installed").criteria.clone();
    assert_eq!(criteria.len(), 1, "exactly one column rule: {criteria:?}");
    assert_eq!(criteria[0].0, 0, "the rule is on column A");
    match &criteria[0].1 {
        FilterCriterion::Values { values, blanks } => {
            let mut sorted = values.clone();
            sorted.sort();
            assert_eq!(sorted, ["East", "North"], "the rule keeps every value except West");
            assert!(!blanks, "no blank cells are in play");
        }
        other => panic!("expected a Values criterion, got {other:?}"),
    }
}

/// Chain 2: place the cursor in the data, open the Sort dialog, accept its
/// seeded default level with OK, and check the whole rows moved together.
#[test]
fn sort_dialog_default_confirm_orders_the_rows() {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Month", "Revenue"], ["Mar", 30], ["Jan", 10], ["Feb", 20]]})).unwrap();
    s.execute("selection.set", json!({"range": "B2"})).unwrap();
    let mut h = harness(s);

    h.state_mut().open_dialog("sort", json!({}));
    h.run_steps(4);
    let seeded = h.state().dialog.as_ref().expect("the sort dialog is open").values["levels"][0]["column"].as_str().map(str::to_string);
    assert_eq!(seeded.as_deref(), Some("B"), "Sort by defaults to the cursor's column");

    h.get_by_label("OK").click();
    h.run_steps(4);
    assert!(h.state().dialog.is_none(), "OK closes the sort dialog");

    let sh = h.state().session.active().unwrap().wb.active().unwrap();
    let rows: Vec<(String, String)> = (0..4).map(|r| (sh.value(CellRef::new(r, 0)).display(), sh.value(CellRef::new(r, 1)).display())).collect();
    assert_eq!(
        rows,
        [("Month".into(), "Revenue".into()), ("Jan".into(), "10".into()), ("Feb".into(), "20".into()), ("Mar".into(), "30".into()),],
        "header stays, data rows ordered by Revenue with Month attached"
    );
}

/// Chain 3: open Remove Duplicates with the cursor inside the block (the dialog
/// finds the region itself), check, arm the removal, confirm the one duplicate,
/// and check no duplicate data row remains and nothing moved before confirmation.
#[test]
fn remove_duplicates_confirm_leaves_no_duplicate_rows() {
    let mut s = Session::new();
    s.new_workbook();
    let rows = [
        ["Region", "City", "Sale"],
        ["North", "Harbin", "120"],
        ["South", "Guangzhou", "90"],
        ["North", "Harbin", "120"],
        ["East", "Shanghai", "150"],
    ];
    s.execute("range.setValues", json!({"range": "A1", "values": rows})).unwrap();
    s.execute("selection.set", json!({"cell": "B3"})).unwrap();
    let mut h = harness(s);

    let snapshot = |h: &Harness| -> Vec<String> {
        (0..5)
            .flat_map(|r| (0..3).map(move |c| (r, c)))
            .map(|(r, c)| h.state().session.active().unwrap().wb.active().unwrap().value(CellRef::new(r, c)).display())
            .collect()
    };
    let before = snapshot(&h);

    h.state_mut().open_dialog("removeDuplicates", json!({}));
    h.run_steps(4);
    assert_eq!(
        h.state().dialog.as_ref().and_then(|d| d.values.get("range")).and_then(|v| v.as_str()),
        Some("A1:C5"),
        "the dialog found the current region by itself"
    );
    h.get_by_label("Check duplicates").click();
    h.run_steps(4);
    h.get_by_label("Remove duplicates").click();
    h.run_steps(2);
    assert!(h.state().dialog.is_some(), "removal is armed, awaiting confirmation");
    assert_eq!(snapshot(&h), before, "nothing is removed before the confirmation click");

    h.get_by_label("Confirm removal of 1").click();
    h.run_steps(4);
    assert!(h.state().dialog.is_none(), "the confirmation closes the dialog");

    let after = snapshot(&h);
    let kept: Vec<String> = after[..12].to_vec();
    assert_eq!(
        kept,
        ["Region", "City", "Sale", "North", "Harbin", "120", "South", "Guangzhou", "90", "East", "Shanghai", "150"],
        "the duplicate North row is gone and the rest compacted"
    );
    assert!(after[12..].iter().all(String::is_empty), "the vacated last row is cleared: {after:?}");
    let data_rows: std::collections::HashSet<&[String]> = after[3..12].chunks(3).collect();
    assert_eq!(data_rows.len(), 3, "no duplicate data rows remain");
}

fn bold(h: &Harness, cell: &str) -> bool {
    let d = h.state().session.active().unwrap();
    let sh = d.wb.active().unwrap();
    d.wb.styles.get(sh.style_id(CellRef::parse(cell).unwrap())).font.bold
}

fn has_comment(h: &Harness, cell: &str) -> bool {
    h.state().session.active().unwrap().wb.active().unwrap().comments.contains_key(&CellRef::parse(cell).unwrap())
}

/// Chain 4: Shift+F10 opens the cell menu at a dressed cell (value + bold +
/// comment); typing the Clear group's letter and then Clear Contents' own
/// submenu letter runs exactly that clear: the value goes, the format and
/// comment stay, and the grid never edits.
#[test]
fn cell_menu_letter_runs_clear_contents_only() {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [[1, 2], [3, 4], [5, 6]]})).unwrap();
    s.execute("selection.set", json!({"range": "B3"})).unwrap();
    let mut h = harness(s);
    h.state_mut().session.execute("home.bold", json!({"range": "B3"})).unwrap();
    h.state_mut().session.execute("review.newComment", json!({"cell": "B3", "text": "a note", "author": "Ann"})).unwrap();
    assert!(bold(&h, "B3") && has_comment(&h, "B3"), "the cell is dressed before the menu opens");

    let entries = grid::cell_menu_entries(h.state_mut());
    let letters = grid::cell_menu_letters(&entries);
    let (group_letter, letter) = entries
        .iter()
        .zip(letters.iter())
        .find_map(|(entry, letter)| match entry {
            grid::CellMenuEntry::Group(_, "clear", items) => {
                let sub = grid::cell_menu_group_letters(items);
                let own = items
                    .iter()
                    .zip(sub.iter())
                    .find(|((_, id), _)| *id == "edit.clearContents")
                    .and_then(|(_, l)| *l)
                    .expect("Clear Contents holds a submenu letter");
                Some((letter.expect("the Clear group holds a menu letter"), own))
            }
            _ => None,
        })
        .expect("the cell menu carries a Clear group");

    key(&mut h, Key::F10, Modifiers::SHIFT);
    assert!(h.state().grid.context_menu.is_some(), "Shift+F10 opens the cell menu");
    h.input_mut().events.push(Event::Text(group_letter.to_string()));
    h.run_steps(2);
    assert!(h.state().grid.context_menu.is_some(), "the group letter opened the Clear submenu");
    h.input_mut().events.push(Event::Text(letter.to_string()));
    h.run_steps(2);

    assert!(h.state().grid.context_menu.is_none(), "the letter ran the item and closed the menu");
    assert!(h.state().editor.is_none(), "the letter never started cell editing");
    assert!(h.state().dialog.is_none(), "Clear Contents opens no dialog");
    assert_eq!(value(&h, "B3"), Value::Empty, "the value went");
    assert!(bold(&h, "B3"), "the format stayed: Clear Contents is not Clear All");
    assert!(has_comment(&h, "B3"), "the comment stayed");
    let clears = h.state().session.journal.iter().filter(|(id, _)| id == "edit.clearContents").count();
    assert_eq!(clears, 1, "exactly one journal entry");
}
