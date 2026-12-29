//! Keyboard reachability of the context menus: Shift+F10 opens the cell menu at the selection,
//! arrows/Home/End move the highlight, Enter and Space activate, Escape closes, and the grid keeps
//! its selection and its keyboard while the menu is open. The row/column header menus navigate the
//! same way.
//!
//! The dedicated Menu key (VK_APPS) cannot be tested here: egui-winit drops `KeyCode::ContextMenu`
//! before egui sees it (there is no `egui::Key` variant), so Shift+F10 is the reachable pair. See
//! `docs/ui-parity.md` (keyboard audit).

use cella_engine::Session;
use cella_engine::core::{CellRef, Value};
use cella_ui_egui::{SheetApp, grid};
use egui::{Event, Key, Modifiers, PointerButton, Pos2, pos2};
use serde_json::json;

type Harness = egui_kittest::Harness<'static, SheetApp>;

fn harness() -> Harness {
    let mut session = Session::new();
    session.new_workbook();
    session.execute("range.setValues", json!({"range": "A1", "values": [[1, 2], [3, 4], [5, 6]]})).unwrap();
    session.execute("selection.set", json!({"range": "B3"})).unwrap();
    let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1200.0, 800.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            app.logic(ui.ctx());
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

fn key_with_text(h: &mut Harness, k: Key, m: Modifiers, text: &str) {
    h.input_mut().events.push(Event::Key { key: k, physical_key: Some(k), pressed: true, repeat: false, modifiers: m });
    h.input_mut().events.push(Event::Text(text.to_string()));
    h.input_mut().events.push(Event::Key { key: k, physical_key: Some(k), pressed: false, repeat: false, modifiers: m });
    h.run_steps(2);
}

fn cell_center(h: &Harness, cell: &str) -> Pos2 {
    let app = h.state();
    let sh = app.session.active().unwrap().wb.active().unwrap();
    grid::Geo::new(sh, app.grid.rect.unwrap(), app.view().scroll).cell_rect(sh, CellRef::parse(cell).unwrap()).center()
}

fn active(h: &Harness) -> String {
    h.state().session.active().unwrap().selection.current().a1()
}

fn value(h: &Harness, cell: &str) -> Value {
    h.state().session.active().unwrap().wb.active().unwrap().value(CellRef::parse(cell).unwrap())
}

fn bold(h: &Harness, cell: &str) -> bool {
    let d = h.state().session.active().unwrap();
    let sh = d.wb.active().unwrap();
    d.wb.styles.get(sh.style_id(CellRef::parse(cell).unwrap())).font.bold
}

fn has_comment(h: &Harness, cell: &str) -> bool {
    h.state().session.active().unwrap().wb.active().unwrap().comments.contains_key(&CellRef::parse(cell).unwrap())
}

/// B3 (the harness's selected cell, value 6) gets a bold format and a comment, so a clear row
/// can be judged on exactly which of the three it removed.
fn dress_b3(h: &mut Harness) {
    h.state_mut().session.execute("home.bold", json!({"range": "B3"})).unwrap();
    h.state_mut().session.execute("review.newComment", json!({"cell": "B3", "text": "a note", "author": "Ann"})).unwrap();
    assert!(bold(h, "B3") && has_comment(h, "B3"), "the cell is dressed before the menu opens");
}

fn right_click_row_header(h: &mut Harness, cell: &str) {
    let app = h.state();
    let sh = app.session.active().unwrap().wb.active().unwrap();
    let geo = grid::Geo::new(sh, app.grid.rect.unwrap(), app.view().scroll);
    let y = geo.cell_rect(sh, CellRef::parse(cell).unwrap()).center().y;
    let pos = pos2((geo.rect.left() + geo.cells.left()) / 2.0, y);
    h.input_mut().events.push(Event::PointerMoved(pos));
    h.input_mut().events.push(Event::PointerButton { pos, button: PointerButton::Secondary, pressed: true, modifiers: Modifiers::NONE });
    h.input_mut().events.push(Event::PointerButton { pos, button: PointerButton::Secondary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(2);
}

fn right_click_col_header(h: &mut Harness, cell: &str) {
    let app = h.state();
    let sh = app.session.active().unwrap().wb.active().unwrap();
    let geo = grid::Geo::new(sh, app.grid.rect.unwrap(), app.view().scroll);
    let x = geo.cell_rect(sh, CellRef::parse(cell).unwrap()).center().x;
    let pos = pos2(x, (geo.rect.top() + geo.cells.top()) / 2.0);
    h.input_mut().events.push(Event::PointerMoved(pos));
    h.input_mut().events.push(Event::PointerButton { pos, button: PointerButton::Secondary, pressed: true, modifiers: Modifiers::NONE });
    h.input_mut().events.push(Event::PointerButton { pos, button: PointerButton::Secondary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(2);
}

#[test]
fn shift_f10_opens_the_cell_menu_at_the_selection() {
    let mut h = harness();
    key(&mut h, Key::F10, Modifiers::SHIFT);
    assert_eq!(h.state().grid.context_menu, Some(cell_center(&h, "B3")), "the menu opens at the active cell");
    assert_eq!(active(&h), "B3", "Shift+F10 does not move the selection");
    assert!(h.state().editor.is_none());
}

#[test]
fn arrows_move_the_highlight_not_the_selection() {
    let mut h = harness();
    key(&mut h, Key::F10, Modifiers::SHIFT);
    assert!(h.state().grid.menu_nav.is_none(), "a fresh menu starts unhighlighted, as a mouse-opened one");
    key(&mut h, Key::ArrowDown, Modifiers::NONE);
    assert_eq!(h.state().grid.menu_nav.map(|n| n.selected), Some(0), "the first ArrowDown highlights the first item");
    key(&mut h, Key::ArrowDown, Modifiers::NONE);
    assert_eq!(h.state().grid.menu_nav.map(|n| n.selected), Some(1));
    key(&mut h, Key::ArrowUp, Modifiers::NONE);
    assert_eq!(h.state().grid.menu_nav.map(|n| n.selected), Some(0));
    // Up from the first item wraps to the last, as in Excel.
    key(&mut h, Key::ArrowUp, Modifiers::NONE);
    assert_eq!(h.state().grid.menu_nav.map(|n| n.selected), Some(23), "the last item (Link…) is item 23");
    key(&mut h, Key::Home, Modifiers::NONE);
    assert_eq!(h.state().grid.menu_nav.map(|n| n.selected), Some(0));
    key(&mut h, Key::End, Modifiers::NONE);
    assert_eq!(h.state().grid.menu_nav.map(|n| n.selected), Some(23));
    assert_eq!(active(&h), "B3", "the arrows never reach the grid while a menu is open");
    assert!(h.state().editor.is_none());
}

#[test]
fn enter_runs_the_highlighted_item() {
    let mut h = harness();
    key(&mut h, Key::F10, Modifiers::SHIFT);
    // Actionable rows: Cut, Copy, Paste, Paste Special…, Insert…, Delete…, Clear Contents.
    for _ in 0..7 {
        key(&mut h, Key::ArrowDown, Modifiers::NONE);
    }
    key(&mut h, Key::Enter, Modifiers::NONE);
    assert_eq!(value(&h, "B3"), Value::Empty, "Enter ran Clear Contents");
    assert!(h.state().grid.context_menu.is_none(), "the menu closes after the command");
    assert!(h.state().grid.menu_nav.is_none(), "and forgets the highlight");
}

#[test]
fn space_activates_and_does_not_start_editing() {
    let mut h = harness();
    key(&mut h, Key::F10, Modifiers::SHIFT);
    for _ in 0..7 {
        key(&mut h, Key::ArrowDown, Modifiers::NONE);
    }
    // The OS sends the space as text as well as the key: neither may reach the grid.
    key_with_text(&mut h, Key::Space, Modifiers::NONE, " ");
    assert_eq!(value(&h, "B3"), Value::Empty, "Space ran Clear Contents");
    assert!(h.state().editor.is_none(), "Space did not start an edit behind the menu");
    assert!(h.state().grid.context_menu.is_none());
}

#[test]
fn enter_takes_the_first_item_when_nothing_is_highlighted() {
    let mut h = harness();
    key(&mut h, Key::F10, Modifiers::SHIFT);
    key(&mut h, Key::Enter, Modifiers::NONE);
    assert!(h.state().grid.context_menu.is_none(), "Enter chose the first item (Cut)");
    assert!(h.state().editor.is_none());
}

#[test]
fn escape_closes_the_menu_and_leaves_the_cell_alone() {
    let mut h = harness();
    key(&mut h, Key::F10, Modifiers::SHIFT);
    key(&mut h, Key::ArrowDown, Modifiers::NONE);
    key(&mut h, Key::Escape, Modifiers::NONE);
    assert!(h.state().grid.context_menu.is_none(), "Escape closes the menu");
    assert_eq!(value(&h, "B3"), Value::Number(6.0), "and runs nothing");
    assert_eq!(active(&h), "B3");
}

#[test]
fn row_header_menu_answers_to_the_keyboard() {
    let mut h = harness();
    right_click_row_header(&mut h, "A3");
    assert!(h.state().grid.header_menu.is_some());
    // Rows: Cut, Copy, Paste, Insert, Delete, Clear Contents, Clear All, Clear Formats,
    // Clear Comments and Notes, Clear Hyperlinks, Format Cells…, Row Height…,
    // AutoFit Row Height, Hide — the fourteenth actionable row.
    for _ in 0..14 {
        key(&mut h, Key::ArrowDown, Modifiers::NONE);
    }
    key(&mut h, Key::Enter, Modifiers::NONE);
    assert!(h.state().grid.header_menu.is_none(), "the menu closes after the command");
    let d = h.state().session.active().unwrap();
    assert!(d.wb.active().unwrap().is_row_hidden(2), "Enter ran Hide on the clicked row");
}

#[test]
fn column_header_menu_answers_to_the_keyboard() {
    let mut h = harness();
    right_click_col_header(&mut h, "B3");
    assert!(h.state().grid.header_menu.is_some());
    // Columns: Cut, Copy, Paste, Insert Left, Insert Right, Delete, Clear Contents, Clear All, Clear Formats,
    // Clear Comments and Notes, Clear Hyperlinks, Format Cells…, Column Width…,
    // AutoFit Column Width, Hide — the fifteenth actionable row (Unhide and Sort follow it).
    for _ in 0..15 {
        key(&mut h, Key::ArrowDown, Modifiers::NONE);
    }
    key(&mut h, Key::Enter, Modifiers::NONE);
    assert!(h.state().grid.header_menu.is_none());
    let d = h.state().session.active().unwrap();
    assert!(d.wb.active().unwrap().is_col_hidden(1), "Enter ran Hide on the clicked column");
}

#[test]
fn a_keyboard_activated_menu_item_runs_once() {
    // The item runs after the frame's menu was drawn: no double execution, no leftover highlight.
    let mut h = harness();
    key(&mut h, Key::F10, Modifiers::SHIFT);
    for _ in 0..7 {
        key(&mut h, Key::ArrowDown, Modifiers::NONE);
    }
    key(&mut h, Key::Enter, Modifiers::NONE);
    h.run_steps(2);
    assert_eq!(value(&h, "B3"), Value::Empty);
    let clears = h.state().session.journal.iter().filter(|(id, _)| id == "edit.clearContents").count();
    assert_eq!(clears, 1, "exactly one journal entry");
}

/// WPS and Excel take a Latin letter for a menu item even with Chinese labels: the menu is drawn
/// with each letter, and typing it runs that row. The grid must not see the letter (it would start
/// editing the cell), and the grid keeps focus while the menu is open, so "any focused widget"
/// must not block the menu from reading the key.
#[test]
fn a_letter_runs_its_menu_item() {
    let mut h = harness();
    key(&mut h, Key::F10, Modifiers::SHIFT);
    h.input_mut().events.push(Event::Text("d".into()));
    h.run_steps(2);
    assert!(h.state().grid.context_menu.is_none(), "the letter ran an item and closed the menu");
    assert!(h.state().editor.is_none(), "the grid never started editing with the letter");
    assert!(h.state().dialog.is_some(), "D is Delete…, which asks how to shift the cells");
}

#[test]
fn a_letter_in_the_column_header_menu_deletes_the_column() {
    let mut h = harness();
    right_click_col_header(&mut h, "A1");
    assert!(h.state().grid.header_menu.is_some(), "the header menu is open");
    h.input_mut().events.push(Event::Text("d".into()));
    h.run_steps(2);
    assert!(h.state().grid.header_menu.is_none(), "the letter closed the menu");
    assert_eq!(value(&h, "A1"), Value::from(2.0), "the column to the right moved left");
}

/// WPS/Excel: with whole columns selected, the cell menu's Delete (D) removes the columns
/// straight away. Cella used to open the Delete Cells dialog here even though the same
/// selection deletes directly from the column-header menu and from Ctrl+-.
#[test]
fn d_in_the_cell_menu_deletes_selected_whole_columns_without_a_dialog() {
    let mut h = harness();
    h.state_mut().session.execute("selection.set", json!({"range": "A:B"})).unwrap();
    key(&mut h, Key::F10, Modifiers::SHIFT);
    h.input_mut().events.push(Event::Text("d".into()));
    h.run_steps(2);
    assert!(h.state().dialog.is_none(), "whole columns delete straight from the cell menu, no dialog");
    assert_eq!(value(&h, "A1"), Value::Empty, "both selected columns are gone");
}

#[test]
fn d_in_the_cell_menu_deletes_selected_whole_rows_without_a_dialog() {
    let mut h = harness();
    h.state_mut().session.execute("selection.set", json!({"range": "1:2"})).unwrap();
    key(&mut h, Key::F10, Modifiers::SHIFT);
    h.input_mut().events.push(Event::Text("d".into()));
    h.run_steps(2);
    assert!(h.state().dialog.is_none(), "whole rows delete straight from the cell menu, no dialog");
    assert_eq!(value(&h, "A1"), Value::from(5.0), "the row below the selection moved up");
}

/// The multi-area form: several whole columns selected at once (Ctrl-clicked in the
/// header) delete together from the cell menu, not just the active area.
#[test]
fn d_in_the_cell_menu_deletes_several_selected_whole_columns_without_a_dialog() {
    let mut h = harness();
    let s = &mut h.state_mut().session;
    s.execute("range.setValues", json!({"range": "A1", "values": [[1, 2, 3]]})).unwrap();
    s.execute("selection.set", json!({"range": "A:A,C:C"})).unwrap();
    key(&mut h, Key::F10, Modifiers::SHIFT);
    h.input_mut().events.push(Event::Text("d".into()));
    h.run_steps(2);
    assert!(h.state().dialog.is_none(), "several whole columns delete straight from the cell menu, no dialog");
    assert_eq!(value(&h, "A1"), Value::from(2.0), "the unselected column B moved left");
    assert_eq!(value(&h, "B1"), Value::Empty, "both selected columns are gone");
}

/// The Insert counterpart: a single whole-column selection inserts straight from the cell
/// menu, mirroring Ctrl+Shift+=. Several whole-line areas insert at every area, as the
/// shortcut does.
#[test]
fn i_in_the_cell_menu_inserts_selected_whole_columns_without_a_dialog() {
    let mut h = harness();
    h.state_mut().session.execute("selection.set", json!({"range": "A:B"})).unwrap();
    key(&mut h, Key::F10, Modifiers::SHIFT);
    h.input_mut().events.push(Event::Text("i".into()));
    h.run_steps(2);
    assert!(h.state().dialog.is_none(), "whole columns insert straight from the cell menu, no dialog");
    assert_eq!(value(&h, "A1"), Value::Empty, "two blank columns were inserted at A");
    assert_eq!(value(&h, "C1"), Value::from(1.0), "the old column A moved right");
}

/// The right-hand counterpart (WPS: 在右侧插入列， R): with B:C selected, R inserts two columns
/// immediately to the right of the selection — B and C stay put, the count matches the selection,
/// no dialog opens, and a formula pointing at the shifted column follows it to its new home.
#[test]
fn r_in_the_cell_menu_inserts_columns_to_the_right_of_the_selection() {
    let mut h = harness();
    let s = &mut h.state_mut().session;
    s.execute("range.setValues", json!({"range": "A1", "values": [[1, 2, 3, 4]]})).unwrap();
    s.execute("cell.set", json!({"cell": "A2", "input": "=D1+100"})).unwrap();
    s.execute("selection.set", json!({"range": "B:C"})).unwrap();
    key(&mut h, Key::F10, Modifiers::SHIFT);
    h.input_mut().events.push(Event::Text("r".into()));
    h.run_steps(2);
    assert!(h.state().grid.context_menu.is_none(), "R ran an item and closed the menu");
    assert!(h.state().dialog.is_none(), "inserting right from the cell menu opens no dialog");
    assert_eq!(value(&h, "B1"), Value::from(2.0), "the selected columns stay put");
    assert_eq!(value(&h, "C1"), Value::from(3.0), "the selected columns stay put");
    assert_eq!(value(&h, "D1"), Value::Empty, "a blank column was inserted at D");
    assert_eq!(value(&h, "E1"), Value::Empty, "as many columns as the selection holds");
    assert_eq!(value(&h, "F1"), Value::from(4.0), "the old column D moved right past the new ones");
    assert_eq!(value(&h, "A2"), Value::from(104.0), "the formula followed D1 to F1 instead of reading the blank D1");
}

/// The multi-area right insert: several whole columns each get their own blank run to the
/// right, built in the selection's own coordinates and applied right-to-left as one command.
#[test]
fn r_in_the_cell_menu_inserts_columns_to_the_right_of_several_areas() {
    let mut h = harness();
    let s = &mut h.state_mut().session;
    s.execute("range.setValues", json!({"range": "A1", "values": [[1, 2, 3, 4, 5]]})).unwrap();
    s.execute("selection.set", json!({"range": "A:A,C:C"})).unwrap();
    key(&mut h, Key::F10, Modifiers::SHIFT);
    h.input_mut().events.push(Event::Text("r".into()));
    h.run_steps(2);
    assert!(h.state().grid.context_menu.is_none(), "R ran an item and closed the menu");
    assert!(h.state().dialog.is_none(), "multi-area right insert opens no dialog");
    assert_eq!(value(&h, "A1"), Value::from(1.0), "the selected column A stays put");
    assert_eq!(value(&h, "B1"), Value::Empty, "a blank column was inserted right of A");
    assert_eq!(value(&h, "C1"), Value::from(2.0), "old B moved right past the new column");
    assert_eq!(value(&h, "D1"), Value::from(3.0), "the selected column C stays put");
    assert_eq!(value(&h, "E1"), Value::Empty, "a blank column was inserted right of C");
    assert_eq!(value(&h, "F1"), Value::from(4.0), "old D moved right past the second new column");
    assert_eq!(value(&h, "G1"), Value::from(5.0));
}

/// The column-header menu splits Insert the same way: Left keeps the plain insert at the
/// selection, Right inserts after it. R answers in the header menu too.
#[test]
fn r_in_the_column_header_menu_inserts_a_column_to_the_right() {
    let mut probe = harness();
    let cols = grid::header_menu_items(probe.state_mut(), false);
    assert!(cols.contains(&("Insert Columns to the Left", "home.insertColumns")), "the left insert is offered: {cols:?}");
    assert!(cols.contains(&("Insert Columns to the Right", "ui:insertColumnsRight")), "the right insert is offered: {cols:?}");
    let mut h = harness();
    h.state_mut().session.execute("range.setValues", json!({"range": "A1", "values": [[1, 2, 3]]})).unwrap();
    right_click_col_header(&mut h, "B1");
    assert!(h.state().grid.header_menu.is_some(), "the header menu is open");
    h.input_mut().events.push(Event::Text("r".into()));
    h.run_steps(2);
    assert!(h.state().grid.header_menu.is_none(), "R ran an item and closed the menu");
    assert!(h.state().dialog.is_none(), "inserting right from the header menu opens no dialog");
    assert_eq!(value(&h, "B1"), Value::from(2.0), "the clicked column stays put");
    assert_eq!(value(&h, "C1"), Value::Empty, "one blank column was inserted at C");
    assert_eq!(value(&h, "D1"), Value::from(3.0), "the old column C moved right");
}

/// The engine's data, not a hand-written list: every row of every grid menu is opened and its
/// own letter is typed. One test covers N items, and a row added tomorrow is covered the moment
/// it joins the list — there is nothing to enumerate by hand.
#[test]
fn every_menu_row_answers_to_its_own_letter() {
    for (name, rows) in [("cell", None), ("row header", Some(true)), ("column header", Some(false))] {
        let items = {
            let mut probe = harness();
            match rows {
                None => cella_ui_egui::grid::cell_menu_items(probe.state_mut()),
                Some(r) => cella_ui_egui::grid::header_menu_items(probe.state_mut(), r),
            }
        };
        // The letters the menus themselves assign (which force R for Insert Right, as WPS does),
        // not the plain label pool: the sweep must type what the menu actually answers to.
        let letters = match rows {
            None => grid::cell_menu_letters(&items),
            Some(_) => grid::header_menu_letters(&items),
        };
        // One letter per item, and no two items share one: a duplicate would make a key ambiguous.
        let mut seen = std::collections::HashMap::new();
        for (i, letter) in letters.iter().enumerate() {
            if items[i].0 == "-" {
                continue;
            }
            let Some(c) = letter else { continue };
            if let Some(prev) = seen.insert(*c, i) {
                panic!("{name} menu: '{}' and '{}' both answer to {c}", items[prev].0, items[i].0);
            }
        }
        // Every letter that exists runs an item: the menu closes and the grid keeps its cursor.
        for (i, letter) in letters.iter().enumerate() {
            let Some(c) = letter else { continue };
            let mut h = harness();
            match rows {
                None => key(&mut h, Key::F10, Modifiers::SHIFT),
                Some(true) => right_click_row_header(&mut h, "A1"),
                Some(false) => right_click_col_header(&mut h, "A1"),
            }
            h.input_mut().events.push(Event::Text(c.to_string()));
            h.run_steps(2);
            let still_open = match rows {
                None => h.state().grid.context_menu.is_some(),
                Some(_) => h.state().grid.header_menu.is_some(),
            };
            assert!(!still_open, "{name} menu: '{}' ({c}) did not run", items[i].0);
        }
    }
}

/// The clearing group, in menu order: the quick Clear Contents first (the Delete-key action,
/// where it always sat), then the ribbon Clearing group's other commands under the engine's
/// own names, in the cell menu and both header menus alike.
#[test]
fn clear_rows_name_the_engine_clear_commands_in_every_menu() {
    let expected: Vec<(&str, &str)> = vec![
        ("Clear Contents", "edit.clearContents"),
        ("Clear All", "edit.clearAll"),
        ("Clear Formats", "edit.clearFormats"),
        ("Clear Comments and Notes", "edit.clearComments"),
        ("Clear Hyperlinks", "edit.clearHyperlinks"),
    ];
    let mut probe = harness();
    let cell: Vec<(&str, &str)> = grid::cell_menu_items(probe.state_mut()).into_iter().filter(|(_, id)| id.starts_with("edit.clear")).collect();
    assert_eq!(cell, expected, "the cell menu's clearing group");
    for rows in [true, false] {
        let head: Vec<(&str, &str)> =
            grid::header_menu_items(probe.state_mut(), rows).into_iter().filter(|(_, id)| id.starts_with("edit.clear")).collect();
        assert_eq!(head, expected, "the {} header menu's clearing group", if rows { "row" } else { "column" });
    }
}

/// Each clearing row removes exactly what its label says. Actionable rows: Cut, Copy, Paste,
/// Paste Special…, Insert…, Delete…, then the clearing group (Contents, All, Formats,
/// Comments, Hyperlinks) — so the group starts at the seventh ArrowDown.
fn run_clear_row(h: &mut Harness, downs: u32) {
    key(h, Key::F10, Modifiers::SHIFT);
    for _ in 0..downs {
        key(h, Key::ArrowDown, Modifiers::NONE);
    }
    key(h, Key::Enter, Modifiers::NONE);
    assert!(h.state().grid.context_menu.is_none(), "the menu closes after the clear");
}

#[test]
fn clear_contents_row_removes_only_the_value() {
    let mut h = harness();
    dress_b3(&mut h);
    run_clear_row(&mut h, 7);
    assert_eq!(value(&h, "B3"), Value::Empty, "the value went");
    assert!(bold(&h, "B3"), "the format stayed: Clear Contents is not Clear All");
    assert!(has_comment(&h, "B3"), "the comment stayed");
}

#[test]
fn clear_formats_row_removes_only_the_format() {
    let mut h = harness();
    dress_b3(&mut h);
    run_clear_row(&mut h, 9);
    assert_eq!(value(&h, "B3"), Value::Number(6.0), "the value stayed");
    assert!(!bold(&h, "B3"), "the format went");
    assert!(has_comment(&h, "B3"), "the comment stayed");
}

#[test]
fn clear_comments_row_removes_only_the_comment() {
    let mut h = harness();
    dress_b3(&mut h);
    run_clear_row(&mut h, 10);
    assert_eq!(value(&h, "B3"), Value::Number(6.0), "the value stayed");
    assert!(bold(&h, "B3"), "the format stayed");
    assert!(!has_comment(&h, "B3"), "the comment went");
}

/// The review finding: a comment on a blank cell sits outside the used range, and clearing
/// by the value-clipped range used to miss it. Selecting past the data must still reach it,
/// while a comment beyond the selection and every value stay.
#[test]
fn clear_comments_row_reaches_a_comment_on_a_blank_cell_outside_the_used_range() {
    let mut h = harness();
    h.state_mut().session.execute("review.newComment", json!({"cell": "E5", "text": "a note", "author": "Ann"})).unwrap();
    h.state_mut().session.execute("review.newComment", json!({"cell": "E6", "text": "outside", "author": "Ann"})).unwrap();
    h.state_mut().session.execute("selection.set", json!({"range": "A1:E5"})).unwrap();
    run_clear_row(&mut h, 10);
    assert!(!has_comment(&h, "E5"), "the blank cell's comment went");
    assert!(has_comment(&h, "E6"), "the comment outside the selection stayed");
    assert_eq!(value(&h, "B3"), Value::Number(6.0), "the value stayed");
}

#[test]
fn clear_all_row_removes_value_format_and_comment() {
    let mut h = harness();
    dress_b3(&mut h);
    run_clear_row(&mut h, 8);
    assert_eq!(value(&h, "B3"), Value::Empty, "the value went");
    assert!(!bold(&h, "B3"), "the format went");
    assert!(!has_comment(&h, "B3"), "the comment went");
}

/// F is Format Cells…, as WPS/Excel spell it — not Filter by Selected Cell's Value, which took
/// F in list order before the letter was reserved, and not the Find dialog the grid's own F
/// opens. The letter at the data level and the dialog it opens both say so.
#[test]
fn f_in_the_cell_menu_opens_format_cells() {
    let mut probe = harness();
    let items = grid::cell_menu_items(probe.state_mut());
    let letters = grid::cell_menu_letters(&items);
    let letter_of = |id: &str| items.iter().zip(letters.iter()).find(|((_, i), _)| *i == id).map(|(_, l)| *l);
    assert_eq!(letter_of("ui:formatCells"), Some(Some('f')), "Format Cells… holds F: {items:?}");
    assert_eq!(letter_of("ui:insertLink"), Some(Some('l')), "Link… holds L: {items:?}");

    let mut h = harness();
    key(&mut h, Key::F10, Modifiers::SHIFT);
    h.input_mut().events.push(Event::Text("f".into()));
    h.run_steps(2);
    assert!(h.state().grid.context_menu.is_none(), "F ran an item and closed the menu");
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name().to_string()).as_deref(), Some("formatCells"), "F opened Format Cells…, not the filter");
    assert_eq!(value(&h, "B3"), Value::Number(6.0), "nothing was filtered or cleared");
}

/// L is Link…, not Clear Contents, which took L in list order before the letter was reserved
/// (and cleared the cell when L was typed).
#[test]
fn l_in_the_cell_menu_opens_link_not_clear_contents() {
    let mut h = harness();
    key(&mut h, Key::F10, Modifiers::SHIFT);
    h.input_mut().events.push(Event::Text("l".into()));
    h.run_steps(2);
    assert!(h.state().grid.context_menu.is_none(), "L ran an item and closed the menu");
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name().to_string()).as_deref(), Some("insertLink"), "L opened Link…");
    assert_eq!(value(&h, "B3"), Value::Number(6.0), "Clear Contents did not run");
}

/// H is Hide in the column-header menu, not Clear Hyperlinks, which took H in list order
/// before the letter was reserved (Hide itself had no letter at all there).
#[test]
fn h_in_the_column_header_menu_hides_the_column() {
    let mut probe = harness();
    let items = grid::header_menu_items(probe.state_mut(), false);
    let letters = grid::header_menu_letters(&items);
    let hide = items.iter().zip(letters.iter()).find(|((_, id), _)| *id == "home.hideColumns").map(|(_, l)| *l);
    assert_eq!(hide, Some(Some('h')), "Hide holds H: {items:?}");

    let mut h = harness();
    right_click_col_header(&mut h, "B3");
    assert!(h.state().grid.header_menu.is_some(), "the header menu is open");
    h.input_mut().events.push(Event::Text("h".into()));
    h.run_steps(2);
    assert!(h.state().grid.header_menu.is_none(), "H ran an item and closed the menu");
    assert!(h.state().dialog.is_none(), "hiding opens no dialog");
    let d = h.state().session.active().unwrap();
    assert!(d.wb.active().unwrap().is_col_hidden(1), "H hid the clicked column B");
    assert_eq!(value(&h, "A1"), Value::from(1.0), "no column was deleted");
}

/// The conditional rows (Paste Values, Insert Copied Cells…, Refresh Query) stay outside the
/// letter pool: adding them must not move any other row's letter — in the pool Insert Copied
/// Cells… took N from New Comment and Refresh Query took R from Insert Right.
#[test]
fn conditional_rows_do_not_move_the_other_rows_letters() {
    let mut probe = harness();
    let base = grid::cell_menu_items(probe.state_mut());
    let base_letters = grid::cell_menu_letters(&base);
    let letter_in =
        |items: &[(&str, &str)], letters: &[Option<char>], id: &str| items.iter().zip(letters.iter()).find(|((_, i), _)| *i == id).map(|(_, l)| *l);
    let mut with_conditional = base.clone();
    // Refresh Query goes first (before Cut), Paste Values after Paste, Insert Copied Cells…
    // after Insert…, exactly where the menu itself puts them.
    with_conditional.insert(0, ("Refresh Query", "ui:refreshQuery"));
    with_conditional.insert(1, ("-", ""));
    let paste_at = with_conditional.iter().position(|(_, id)| *id == "edit.paste").unwrap();
    with_conditional.insert(paste_at + 1, ("Paste Values", "ui:pasteValues"));
    let insert_at = with_conditional.iter().position(|(_, id)| *id == "ui:insertCells").unwrap();
    with_conditional.insert(insert_at + 1, ("Insert Copied Cells…", "ui:insertPaste"));
    let letters = grid::cell_menu_letters(&with_conditional);
    for (label, id) in &base {
        if *label == "-" {
            continue;
        }
        assert_eq!(
            letter_in(&with_conditional, &letters, id),
            letter_in(&base, &base_letters, id),
            "{label} ({id}) keeps its letter with the clipboard rows present"
        );
    }
    assert_eq!(letter_in(&with_conditional, &letters, "ui:pasteValues"), Some(Some('v')), "Paste Values still holds V");
}

/// Ctrl+A twice: the used region first, then the whole sheet (edit.selectAll in the engine).
fn select_whole_sheet(h: &mut Harness) {
    key(h, Key::A, Modifiers::COMMAND);
    key(h, Key::A, Modifiers::COMMAND);
    let d = h.state().session.active().unwrap();
    assert!(
        d.selection.ranges.len() == 1 && d.selection.ranges[0].is_full_rows() && d.selection.ranges[0].is_full_cols(),
        "the whole sheet is selected: {:?}",
        d.selection.ranges
    );
}

/// On the whole sheet Ctrl+- and Ctrl+Shift+= have nowhere to delete from or insert into:
/// no shift dialog opens, no data moves, and a toast says so. A partial selection still asks
/// (tests/whole_line_shortcuts.rs keeps that side).
#[test]
fn ctrl_minus_and_ctrl_shift_equals_do_nothing_on_the_whole_sheet() {
    let mut h = harness();
    select_whole_sheet(&mut h);
    key(&mut h, Key::Minus, Modifiers::COMMAND);
    assert!(h.state().dialog.is_none(), "Ctrl+- on the whole sheet opens no dialog");
    assert_eq!(
        h.state().toast.as_ref().map(|(m, _)| m.as_str()),
        Some("Whole sheet selected: nothing to insert or delete here."),
        "a toast explains the no-op"
    );
    assert_eq!(value(&h, "A1"), Value::from(1.0), "nothing was deleted");
    assert_eq!(value(&h, "B3"), Value::Number(6.0), "nothing was deleted");

    key(&mut h, Key::Equals, Modifiers::COMMAND | Modifiers::SHIFT);
    assert!(h.state().dialog.is_none(), "Ctrl+Shift+= on the whole sheet opens no dialog");
    assert_eq!(value(&h, "B3"), Value::Number(6.0), "nothing was inserted either");
}

/// The cell menu's Delete and Insert rows take the same whole-sheet exit: D and I toast
/// instead of opening the shift dialogs, and the data stays put.
#[test]
fn d_and_i_in_the_cell_menu_do_nothing_on_the_whole_sheet() {
    for letter in ["d", "i"] {
        let mut h = harness();
        select_whole_sheet(&mut h);
        key(&mut h, Key::F10, Modifiers::SHIFT);
        h.input_mut().events.push(Event::Text(letter.into()));
        h.run_steps(2);
        assert!(h.state().grid.context_menu.is_none(), "{letter} ran an item and closed the menu");
        assert!(h.state().dialog.is_none(), "{letter} on the whole sheet opens no dialog");
        assert!(h.state().toast.is_some(), "{letter} explains itself with a toast");
        assert_eq!(value(&h, "B3"), Value::Number(6.0), "{letter} changed no data");
    }
}

/// Selection-matrix sweep (data-driven): for every kind of selection, take the cell menu and
/// both header menus and check the mnemonic contract:
/// 1. no two rows in a menu share a letter (`None` is allowed);
/// 2. the reserved letters hold — Delete D, insert-left I, insert-right R, Format Cells F,
///    Link L, Hide H, Paste Values V — wherever the row is present;
/// 3. whole-line selections go direct: Delete for one or several whole rows/columns, Insert
///    rows and Insert for one or several whole rows/columns alike — never the
///    `ui:insertCells`/`ui:deleteCells` shift-dialog rows, and no ellipsis on those labels.
///    The engine inserts at every selected area at once, so multi-area Insert is direct in
///    the cell menu too, like Delete. An ordinary rectangle (and a mixed selection, which
///    is neither all-whole-line) may keep the dialog rows;
/// 4. on the whole sheet the Insert/Delete rows are `ui:wholeSheetNoop` (or absent);
/// 5. conditional rows (Paste Values, Insert Copied Cells…, Refresh Query) appearing must not
///    move any other row's letter: the same selection is taken with and without a clipboard
///    copy, and the common rows are compared letter by letter.
///
/// Failures are collected across the whole matrix and reported together, keyed by
/// selection + menu version + row id, so one run shows every red cell at once.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SweepSelection {
    Ordinary,
    WholeRow,
    WholeCol,
    WholeRows,
    WholeCols,
    WholeSheet,
    Mixed,
}

impl SweepSelection {
    fn label(self) -> &'static str {
        match self {
            Self::Ordinary => "ordinary rectangle",
            Self::WholeRow => "single whole row",
            Self::WholeCol => "single whole column",
            Self::WholeRows => "multi whole rows",
            Self::WholeCols => "multi whole columns",
            Self::WholeSheet => "whole sheet",
            Self::Mixed => "mixed whole row + rectangle",
        }
    }

    fn range(self) -> Option<&'static str> {
        match self {
            Self::Ordinary => Some("B2:C3"),
            Self::WholeRow => Some("2:2"),
            Self::WholeCol => Some("B:B"),
            Self::WholeRows => Some("1:1,3:3"),
            Self::WholeCols => Some("A:A,C:C"),
            Self::WholeSheet => None,
            Self::Mixed => Some("2:2,B3:C4"),
        }
    }

    fn areas(self) -> usize {
        match self {
            Self::WholeRows | Self::WholeCols | Self::Mixed => 2,
            _ => 1,
        }
    }

    fn is_whole_lines(self) -> bool {
        matches!(self, Self::WholeRow | Self::WholeCol | Self::WholeRows | Self::WholeCols)
    }
}

struct SweepMenu {
    version: &'static str,
    items: Vec<(&'static str, &'static str)>,
    letters: Vec<Option<char>>,
}

impl SweepMenu {
    /// Row identity for the conditional-row comparison. Keyed by (label, id), not id alone:
    /// the whole-sheet cell menu carries two `ui:wholeSheetNoop` rows (Insert and Delete)
    /// whose letters differ.
    fn letter_map(&self) -> std::collections::HashMap<(&'static str, &'static str), Option<char>> {
        let mut map = std::collections::HashMap::new();
        for (item, letter) in self.items.iter().zip(&self.letters) {
            if item.0 != "-" {
                map.insert(*item, *letter);
            }
        }
        map
    }
}

fn sweep_apply(h: &mut Harness, sel: SweepSelection) {
    match sel.range() {
        Some(range) => {
            h.state_mut().session.execute("selection.set", json!({"range": range})).unwrap();
            h.run_steps(2);
        }
        None => select_whole_sheet(h),
    }
    let areas = h.state().session.active().unwrap().selection.ranges.len();
    assert_eq!(areas, sel.areas(), "{} selection {:?} did not land as set", sel.label(), sel.range());
}

/// A saved query under the menu cell, so the cell menu grows the Refresh Query row — the same
/// planting `tests/query_menu.rs` uses to draw that row.
fn sweep_plant_query(h: &mut Harness) {
    h.state_mut().grid.menu_cell = Some(CellRef { row: 2, col: 2 });
    let session = &mut h.state_mut().session;
    let wb = std::sync::Arc::make_mut(&mut session.doc_mut().expect("a document").wb);
    let sheet = wb.sheets[0].name.clone();
    wb.sql_queries.push(cella_engine::model::sql::SqlQuery {
        name: "Rows".into(),
        sql: "SELECT 1".into(),
        tables: Vec::new(),
        sheet,
        at: "C1".into(),
        rows: 3,
        cols: 1,
    });
}

/// One probe harness per (selection, conditional?) pair; the three menus are taken from it as
/// data. With `with_conditional`, a block copy is on the clipboard (Paste Values plus Insert
/// Copied Cells… in the cell menu, Insert Copied Cells… in the header menus) and a saved
/// query sits under the menu cell (Refresh Query, cell menu only).
fn sweep_probe(sel: SweepSelection, with_conditional: bool) -> Vec<SweepMenu> {
    let mut h = harness();
    if with_conditional {
        h.state_mut().run("edit.copy", json!({"range": "A1"})).unwrap();
        h.run_steps(2);
    }
    sweep_apply(&mut h, sel);
    if with_conditional {
        sweep_plant_query(&mut h);
        h.run_steps(2);
    }
    let cell_items = grid::cell_menu_items(h.state_mut());
    let cell_letters = grid::cell_menu_letters(&cell_items);
    let row_items = grid::header_menu_items(h.state_mut(), true);
    let row_letters = grid::header_menu_letters(&row_items);
    let col_items = grid::header_menu_items(h.state_mut(), false);
    let col_letters = grid::header_menu_letters(&col_items);
    vec![
        SweepMenu { version: "cell", items: cell_items, letters: cell_letters },
        SweepMenu { version: "row header", items: row_items, letters: row_letters },
        SweepMenu { version: "column header", items: col_items, letters: col_letters },
    ]
}

/// Assertions 1 (no shared letter) and 2 (the reserved-letter table).
fn sweep_check_letters(sel: SweepSelection, menu: &SweepMenu, failures: &mut Vec<String>) {
    let mut seen: std::collections::HashMap<char, (&str, &str)> = std::collections::HashMap::new();
    for ((label, id), letter) in menu.items.iter().zip(&menu.letters) {
        if *label == "-" {
            continue;
        }
        let Some(c) = letter else { continue };
        if let Some(prev) = seen.insert(*c, (*label, *id)) {
            failures.push(format!("[{} | {} | {label} ({id})] letter '{c}' is shared with '{}' ({})", sel.label(), menu.version, prev.0, prev.1));
        }
    }
    const FORCED: [(&str, char); 10] = [
        ("Delete", 'd'),
        ("Delete…", 'd'),
        ("Insert", 'i'),
        ("Insert…", 'i'),
        ("Insert Columns to the Left", 'i'),
        ("Insert Columns to the Right", 'r'),
        ("Format Cells…", 'f'),
        ("Link…", 'l'),
        ("Hide", 'h'),
        ("Paste Values", 'v'),
    ];
    for (label, want) in FORCED {
        if let Some(((row_label, row_id), letter)) = menu.items.iter().zip(&menu.letters).find(|((l, _), _)| *l == label)
            && *letter != Some(want)
        {
            failures.push(format!("[{} | {} | {row_label} ({row_id})] reserved letter '{want}' expected, got {letter:?}", sel.label(), menu.version));
        }
    }
}

/// Assertions 3 (whole-line selections go direct for Insert and Delete, one area or
/// several; ordinary/mixed may keep the dialog) and 4 (whole-sheet Insert/Delete are the
/// no-op row). Base menus only: the conditional probe's Insert Copied Cells… row is not
/// part of the Insert/Delete group under test.
fn sweep_check_insert_delete(sel: SweepSelection, menu: &SweepMenu, failures: &mut Vec<String>) {
    for (label, id) in &menu.items {
        if *label == "-" || !(*label).starts_with("Delete") && !(*label).starts_with("Insert") {
            continue;
        }
        if sel == SweepSelection::WholeSheet {
            if *id != "ui:wholeSheetNoop" {
                failures.push(format!(
                    "[{} | {} | {label} ({id})] whole-sheet Insert/Delete must be ui:wholeSheetNoop (or absent)",
                    sel.label(),
                    menu.version
                ));
            }
        } else if sel.is_whole_lines() && (matches!(*id, "ui:insertCells" | "ui:deleteCells") || (*label).ends_with('…')) {
            failures.push(format!(
                "[{} | {} | {label} ({id})] whole-line selection must offer the direct command, not the shift-dialog row",
                sel.label(),
                menu.version
            ));
        }
    }
}

/// Assertion 5: rows present in both probes keep their letter when the conditional rows appear.
fn sweep_check_conditional(sel: SweepSelection, base: &SweepMenu, with: &SweepMenu, failures: &mut Vec<String>) {
    let base_map = base.letter_map();
    let with_map = with.letter_map();
    for ((label, id), letter) in &base_map {
        if let Some(other) = with_map.get(&(*label, *id))
            && other != letter
        {
            failures.push(format!(
                "[{} | {} | {label} ({id})] conditional rows moved its letter: {letter:?} without, {other:?} with",
                sel.label(),
                base.version
            ));
        }
    }
}

#[test]
fn selection_matrix_menus_keep_their_letters() {
    let selections = [
        SweepSelection::Ordinary,
        SweepSelection::WholeRow,
        SweepSelection::WholeCol,
        SweepSelection::WholeRows,
        SweepSelection::WholeCols,
        SweepSelection::WholeSheet,
        SweepSelection::Mixed,
    ];
    let mut failures: Vec<String> = Vec::new();
    let mut snapshots = 0usize;
    for sel in selections {
        let base = sweep_probe(sel, false);
        for menu in &base {
            snapshots += 1;
            sweep_check_letters(sel, menu, &mut failures);
            sweep_check_insert_delete(sel, menu, &mut failures);
        }
        let with = sweep_probe(sel, true);
        for menu in &with {
            snapshots += 1;
            sweep_check_letters(sel, menu, &mut failures);
        }
        // The conditional probe only proves anything if the conditional rows actually appear.
        for needed in ["Paste Values", "Insert Copied Cells…", "Refresh Query"] {
            if !with[0].items.iter().any(|(label, _)| *label == needed) {
                failures.push(format!(
                    "[{} | cell | {needed} (setup)] conditional probe did not produce the row; stability check would be vacuous for it",
                    sel.label()
                ));
            }
        }
        for menu in &with[1..] {
            if !menu.items.iter().any(|(label, _)| *label == "Insert Copied Cells…") {
                failures.push(format!(
                    "[{} | {} | Insert Copied Cells… (setup)] conditional probe did not produce the row; stability check would be vacuous for it",
                    sel.label(),
                    menu.version
                ));
            }
        }
        for (b, w) in base.iter().zip(&with) {
            sweep_check_conditional(sel, b, w, &mut failures);
        }
    }
    assert!(
        failures.is_empty(),
        "selection-matrix menu sweep: {snapshots} menu snapshots ({} selections x 3 menus x with/without conditional rows), {} failure(s):\n{}",
        selections.len(),
        failures.len(),
        failures.join("\n")
    );
}
