//! The cell context menu's Paste Values entry: it sits between Paste and Paste
//! Special, appears only while a current internal copy is on Cella's clipboard,
//! pastes the displayed value without the source format, and undoes in one step.

use std::cell::RefCell;
use std::rc::Rc;

use cella_engine::Session;
use cella_engine::core::{CellRef, Value};
use cella_ui_egui::widgets::MENU_ROW_HEIGHT;
use cella_ui_egui::{Services, SheetApp, grid};
use egui::{Event, Id, Key, Modifiers, PointerButton, Rect, vec2};
use egui_kittest::kittest::Queryable as _;
use serde_json::json;

type Harness = egui_kittest::Harness<'static, SheetApp>;

/// A formula result, the formula itself, and a target with its own format: a
/// values-only paste must take the first, drop the source formula and format,
/// and change the target's value and formula while keeping its italic style.
fn session() -> Session {
    let mut session = Session::new();
    session.new_workbook();
    session.execute("cell.set", json!({"cell": "A1", "input": "=1+2"})).unwrap();
    session.execute("home.bold", json!({"range": "A1"})).unwrap();
    session.execute("cell.set", json!({"cell": "D4", "input": "=7+8"})).unwrap();
    session.execute("home.italic", json!({"range": "D4"})).unwrap();
    session.execute("selection.set", json!({"cell": "A1"})).unwrap();
    session
}

fn harness_at(size: egui::Vec2, services: Services) -> Harness {
    let mut h = egui_kittest::Harness::builder().with_size(size).build_ui_state(
        |ui, app: &mut SheetApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        SheetApp::new(session(), services),
    );
    h.run_steps(4);
    h
}

fn harness(services: Services) -> Harness {
    harness_at(vec2(1200.0, 800.0), services)
}

fn cell_rect(h: &Harness, cell: &str) -> Rect {
    let app = h.state();
    let sh = app.session.active().unwrap().wb.active().unwrap();
    let geo = grid::Geo::new(sh, app.grid.rect.unwrap(), app.view().scroll);
    geo.cell_rect(sh, CellRef::parse(cell).unwrap())
}

fn right_click_cell(h: &mut Harness, cell: &str) {
    let pos = cell_rect(h, cell).center();
    h.input_mut().events.push(Event::PointerMoved(pos));
    h.input_mut().events.push(Event::PointerButton { pos, button: PointerButton::Secondary, pressed: true, modifiers: Modifiers::NONE });
    h.input_mut().events.push(Event::PointerButton { pos, button: PointerButton::Secondary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(4);
}

fn menu_rect(h: &Harness) -> Rect {
    h.ctx.memory(|m| m.area_rect(Id::unique("cell_context"))).expect("the cell context menu is drawn")
}

/// The menu's row for `label`, not a ribbon control that happens to share it.
fn menu_row_rect(h: &Harness, label: &str) -> Option<Rect> {
    let menu = menu_rect(h);
    h.query_all_by_label(label)
        .find(|node| menu.contains(node.rect().center()) && (node.rect().height() - MENU_ROW_HEIGHT).abs() < 0.5)
        .map(|node| node.rect())
}

fn click_menu_row(h: &mut Harness, label: &str) {
    let menu = menu_rect(h);
    let node = h
        .query_all_by_label(label)
        .find(|node| menu.contains(node.rect().center()) && (node.rect().height() - MENU_ROW_HEIGHT).abs() < 0.5)
        .unwrap_or_else(|| panic!("the cell menu has a {label} row"));
    node.click();
    h.run_steps(3);
}

fn copy_and_select_target(h: &mut Harness) {
    h.state_mut().run("edit.copy", json!({"range": "A1"})).unwrap();
    h.state_mut().run("selection.set", json!({"cell": "D4"})).unwrap();
    h.run_steps(2);
}

fn key(h: &mut Harness, k: Key, m: Modifiers) {
    h.input_mut().events.push(Event::Key { key: k, physical_key: Some(k), pressed: true, repeat: false, modifiers: m });
    h.input_mut().events.push(Event::Key { key: k, physical_key: Some(k), pressed: false, repeat: false, modifiers: m });
    h.run_steps(3);
}

fn value(h: &Harness, cell: &str) -> Value {
    let app = h.state();
    let sh = app.session.active().unwrap().wb.active().unwrap();
    sh.value(CellRef::parse(cell).unwrap())
}

fn formula_text(h: &Harness, cell: &str) -> Option<String> {
    let app = h.state();
    let d = app.session.active()?;
    let sh = d.wb.active()?;
    let at = CellRef::parse(cell)?;
    sh.cell(at)?.formula.as_ref()?.text_at(at)
}

fn font_flags(h: &Harness, cell: &str) -> (bool, bool) {
    let app = h.state();
    let d = app.session.active().unwrap();
    let sh = d.wb.active().unwrap();
    let style = d.wb.styles.get(sh.style_id(CellRef::parse(cell).unwrap()));
    (style.font.bold, style.font.italic)
}

fn undo_once(h: &mut Harness) {
    h.state_mut().run("edit.undo", json!({})).unwrap();
    h.run_steps(2);
}

fn within(bounds: Rect, rect: Rect) -> bool {
    rect.left() >= bounds.left() - 0.5
        && rect.right() <= bounds.right() + 0.5
        && rect.top() >= bounds.top() - 0.5
        && rect.bottom() <= bounds.bottom() + 0.5
}

#[test]
fn paste_values_by_mouse_keeps_the_target_format_and_undoes_in_one_step() {
    let mut h = harness(Services::default());
    copy_and_select_target(&mut h);
    right_click_cell(&mut h, "D4");

    let paste = menu_row_rect(&h, "Paste").expect("Paste is in the cell menu");
    let values = menu_row_rect(&h, "Paste Values").expect("Paste Values is in the cell menu");
    let special = menu_row_rect(&h, "Paste Special…").expect("Paste Special is in the cell menu");
    assert!(paste.bottom() <= values.top() + 0.5, "Paste Values follows Paste");
    assert!(values.bottom() <= special.top() + 0.5, "Paste Values precedes Paste Special");

    click_menu_row(&mut h, "Paste Values");
    assert!(h.state().grid.context_menu.is_none(), "the click closes the menu");
    assert_eq!(value(&h, "D4"), Value::number(3.0), "the formula's displayed result was pasted");
    assert_eq!(formula_text(&h, "D4"), None, "the pasted cell holds a value, not a formula");
    assert_eq!(font_flags(&h, "D4"), (false, true), "the target keeps its italic and does not gain the source's bold");
    assert_eq!(formula_text(&h, "A1").as_deref(), Some("1+2"), "the source copy is untouched");

    undo_once(&mut h);
    assert_eq!(value(&h, "D4"), Value::number(15.0), "one undo restores the old cached value");
    assert_eq!(formula_text(&h, "D4").as_deref(), Some("7+8"), "one undo restores the old formula");
    assert_eq!(font_flags(&h, "D4"), (false, true), "one undo restores the old format");
}

#[test]
fn paste_values_is_reachable_with_the_keyboard_between_paste_and_paste_special() {
    let mut h = harness(Services::default());
    copy_and_select_target(&mut h);
    key(&mut h, Key::F10, Modifiers::SHIFT);
    assert!(menu_row_rect(&h, "Paste Values").is_some(), "Shift+F10 exposes Paste Values");

    // Cut, Copy, Paste, Paste Values: the new row is the fourth actionable row.
    for _ in 0..4 {
        key(&mut h, Key::ArrowDown, Modifiers::NONE);
    }
    key(&mut h, Key::Enter, Modifiers::NONE);
    assert_eq!(value(&h, "D4"), Value::number(3.0));
    assert_eq!(formula_text(&h, "D4"), None);
    assert_eq!(font_flags(&h, "D4"), (false, true), "the keyboard path has the same values-only behavior");
    assert!(h.state().grid.context_menu.is_none(), "Enter closes the menu");
}

#[test]
fn paste_values_is_not_offered_without_an_internal_copy() {
    let mut h = harness(Services::default());
    h.state_mut().run("selection.set", json!({"cell": "D4"})).unwrap();
    h.run_steps(2);
    right_click_cell(&mut h, "D4");
    assert!(menu_row_rect(&h, "Paste").is_some(), "the ordinary Paste row is there");
    assert!(menu_row_rect(&h, "Paste Special…").is_some(), "the dialog row is there");
    assert!(menu_row_rect(&h, "Paste Values").is_none(), "no Cella copy means no Paste Values row");
}

#[test]
fn paste_values_is_not_offered_for_a_cut() {
    let mut h = harness(Services::default());
    h.state_mut().run("edit.cut", json!({"range": "A1"})).unwrap();
    h.state_mut().run("selection.set", json!({"cell": "D4"})).unwrap();
    h.run_steps(2);
    assert!(h.state().session.clipboard.as_ref().is_some_and(|clip| clip.cut), "the clipboard holds a cut");
    right_click_cell(&mut h, "D4");
    assert!(menu_row_rect(&h, "Paste Values").is_none(), "a cut must not offer the values-only entry");
    assert_eq!(value(&h, "A1"), Value::number(3.0), "opening the menu did not run the cut");
    assert_eq!(formula_text(&h, "A1").as_deref(), Some("1+2"), "the cut source is still intact");
}

#[test]
fn paste_values_is_not_offered_after_the_external_clipboard_replaces_the_copy() {
    let external = Rc::new(RefCell::new(String::from("another application")));
    let read = external.clone();
    let services = Services { paste_text: Some(Box::new(move || Some(read.borrow().clone()))), ..Default::default() };
    let mut h = harness(services);
    copy_and_select_target(&mut h);
    right_click_cell(&mut h, "D4");
    assert!(
        menu_row_rect(&h, "Paste Values").is_some(),
        "the internal copy is newer while the system clipboard still holds the text it held at copy time"
    );
    key(&mut h, Key::Escape, Modifiers::NONE);

    *external.borrow_mut() = String::from("copied elsewhere later");
    h.run_steps(2);
    right_click_cell(&mut h, "D4");
    assert!(menu_row_rect(&h, "Paste Values").is_none(), "the changed external clipboard makes the old snapshot stale");
}

#[test]
fn adding_paste_values_keeps_the_existing_paste_special_letter() {
    let mut h = harness(Services::default());
    copy_and_select_target(&mut h);
    right_click_cell(&mut h, "D4");
    h.input_mut().events.push(Event::Text("a".into()));
    h.run_steps(3);
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name()), Some("pasteSpecial"), "A still opens Paste Special");
    assert_eq!(formula_text(&h, "D4").as_deref(), Some("7+8"), "A did not run Paste Values");
}

#[test]
fn paste_values_stays_reachable_when_the_menu_has_to_scroll() {
    let mut h = harness_at(vec2(640.0, 420.0), Services::default());
    copy_and_select_target(&mut h);
    key(&mut h, Key::F10, Modifiers::SHIFT);
    let bounds = h.ctx.content_rect();
    let menu = menu_rect(&h);
    assert!(within(bounds, menu), "the added row does not push the menu outside the window");
    let values = menu_row_rect(&h, "Paste Values").expect("Paste Values is visible without scrolling");
    assert!(menu.contains(values.center()), "the new row is inside the visible menu area");

    key(&mut h, Key::End, Modifiers::NONE);
    let last = menu_row_rect(&h, "Define Name…").expect("the last row exists");
    assert!(menu_rect(&h).contains(last.center()), "End scrolls the extra row's menu to its last item");
}

#[test]
fn the_open_menu_reads_the_clipboard_once_and_rechecks_at_click() {
    let clipboard = Rc::new(RefCell::new((String::from("another application"), 0usize)));
    let read = clipboard.clone();
    let services = Services {
        paste_text: Some(Box::new(move || {
            let mut clipboard = read.borrow_mut();
            clipboard.1 += 1;
            Some(clipboard.0.clone())
        })),
        ..Default::default()
    };
    let mut h = harness(services);
    copy_and_select_target(&mut h);
    clipboard.borrow_mut().1 = 0;

    right_click_cell(&mut h, "D4");
    assert_eq!(clipboard.borrow().1, 1, "the menu reads the system clipboard once when it opens");
    let values = menu_row_rect(&h, "Paste Values").expect("Paste Values is in the open menu");
    let special = menu_row_rect(&h, "Paste Special…").expect("Paste Special is in the open menu");

    clipboard.borrow_mut().0 = String::from("copied elsewhere while the menu was open");
    h.run_steps(5);
    assert_eq!(clipboard.borrow().1, 1, "five more frames of the open menu do not read the clipboard again");
    assert_eq!(menu_row_rect(&h, "Paste Values"), Some(values), "the row stays where it was opened");
    assert_eq!(menu_row_rect(&h, "Paste Special…"), Some(special), "the rows below it do not move");

    click_menu_row(&mut h, "Paste Values");
    assert_eq!(clipboard.borrow().1, 2, "the click re-reads the clipboard once");
    assert_eq!(value(&h, "D4"), Value::number(15.0), "a stale internal copy did not replace the target");
    assert_eq!(formula_text(&h, "D4").as_deref(), Some("7+8"), "and no other menu row ran");
    assert_eq!(formula_text(&h, "A1").as_deref(), Some("1+2"), "the source is untouched");
    assert!(h.state().dialog.is_none(), "the refused click opened no other command");
    assert!(h.state().grid.context_menu.is_none(), "the menu closed after the refused click");
}
