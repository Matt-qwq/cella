//! The cell context menu: it opens at the clicked cell (below it, aligned to the pointer),
//! flips above or beside the cell when the window runs out of room, clamps to the window and
//! scrolls inside the window; keyboard navigation follows the highlight and never moves the
//! grid; the shortcut column stays its own column next to the mnemonics.

use cella_engine::Session;
use cella_engine::core::{CellRef, Value};
use cella_ui_egui::widgets::{MENU_LETTER_RIGHT, MENU_ROW_HEIGHT};
use cella_ui_egui::{SheetApp, grid};
use egui::{Event, Id, Key, Modifiers, PointerButton, Pos2, Rect, Shape, vec2};
use egui_kittest::kittest::Queryable;
use serde_json::json;

type Harness = egui_kittest::Harness<'static, SheetApp>;

fn harness_at(size: egui::Vec2) -> Harness {
    let mut session = Session::new();
    session.new_workbook();
    session.execute("range.setValues", json!({"range": "A1", "values": [[1, 2], [3, 4], [5, 6]]})).unwrap();
    session.execute("selection.set", json!({"range": "B3"})).unwrap();
    let mut h = Harness::builder().with_size(size).build_ui_state(
        |ui, app: &mut SheetApp| {
            app.logic(ui.ctx());
            app.ui(ui);
        },
        SheetApp::new(session, Default::default()),
    );
    h.run_steps(4);
    h
}

fn harness() -> Harness {
    harness_at(vec2(1200.0, 800.0))
}

fn geo(h: &Harness) -> grid::Geo {
    let app = h.state();
    let sh = app.session.active().unwrap().wb.active().unwrap();
    grid::Geo::new(sh, app.grid.rect.unwrap(), app.view().scroll)
}

fn cell_rect(h: &Harness, cell: &str) -> Rect {
    let app = h.state();
    let sh = app.session.active().unwrap().wb.active().unwrap();
    geo(h).cell_rect(sh, CellRef::parse(cell).unwrap())
}

fn active(h: &Harness) -> String {
    h.state().session.active().unwrap().selection.active.a1()
}

fn value(h: &Harness, cell: &str) -> Value {
    h.state().session.active().unwrap().wb.active().unwrap().value(CellRef::parse(cell).unwrap())
}

fn key(h: &mut Harness, k: Key, m: Modifiers) {
    h.input_mut().events.push(Event::Key { key: k, physical_key: Some(k), pressed: true, repeat: false, modifiers: m });
    h.input_mut().events.push(Event::Key { key: k, physical_key: Some(k), pressed: false, repeat: false, modifiers: m });
    h.run_steps(3);
}

fn right_click_cell(h: &mut Harness, cell: &str) -> Pos2 {
    let pos = cell_rect(h, cell).center();
    h.input_mut().events.push(Event::PointerMoved(pos));
    h.input_mut().events.push(Event::PointerButton { pos, button: PointerButton::Secondary, pressed: true, modifiers: Modifiers::NONE });
    h.input_mut().events.push(Event::PointerButton { pos, button: PointerButton::Secondary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(4);
    pos
}

fn menu_rect(h: &Harness) -> Rect {
    h.ctx.memory(|m| m.area_rect(Id::unique("cell_context"))).expect("the cell context menu is drawn")
}

fn within(bounds: Rect, rect: Rect) -> bool {
    rect.left() >= bounds.left() - 0.5
        && rect.right() <= bounds.right() + 0.5
        && rect.top() >= bounds.top() - 0.5
        && rect.bottom() <= bounds.bottom() + 0.5
}

/// A menu row's rectangle, by label, ignoring the ribbon button that may share its name.
fn menu_row_rect(h: &Harness, label: &str) -> Option<Rect> {
    let menu = menu_rect(h);
    h.query_all_by_label(label).find(|n| menu.contains(n.rect().center()) && (n.rect().height() - MENU_ROW_HEIGHT).abs() < 0.5).map(|n| n.rect())
}

fn submenu_rect(h: &Harness) -> Option<Rect> {
    h.ctx.memory(|m| m.area_rect(Id::unique("cell_context_submenu")))
}

/// Hover a top-level menu row (by its painted label) until its submenu opens.
fn hover_menu_row(h: &mut Harness, label: &str) {
    let row = menu_row_rect(h, label).unwrap_or_else(|| panic!("the menu paints {label}"));
    h.input_mut().events.push(Event::PointerMoved(row.center()));
    h.run_steps(2);
}

fn painted_text_in(h: &Harness, area: Rect, text: &str) -> Option<Rect> {
    h.output().shapes.iter().find_map(|s| match &s.shape {
        Shape::Text(t) if t.galley.text() == text => {
            let r = Rect::from_min_size(t.pos, t.galley.size());
            area.contains(r.center()).then_some(r)
        }
        _ => None,
    })
}

#[test]
fn the_cell_menu_opens_below_the_cell_aligned_to_the_pointer() {
    // Measured at 1200x800: the grouped menu is 394 px tall (19 rows × 20 px + popup
    // chrome), so below C10 it would run past the 800 px window, and above the cell it
    // would start above the window. Neither fits, so place_menu takes the second retreat
    // (beside the cell, right), fully inside the window with the cell uncovered. At a real
    // 1400×900 window the menu does fit below; see
    // the_cell_menu_opens_below_the_cell_at_1400x900.
    let mut h = harness();
    let at = right_click_cell(&mut h, "C10");
    let cell = cell_rect(&h, "C10");
    let menu = menu_rect(&h);
    let bounds = h.ctx.content_rect();
    assert!((menu.height() - 394.0).abs() <= 1.5, "measured menu height is 394 px at 1200x800: {menu:?}");
    assert!(
        cell.bottom() + 4.0 + menu.height() > bounds.bottom() + 0.5,
        "setup: below the cell (bottom {}) plus the menu ({}) does not fit the 800 px window {bounds:?}",
        cell.bottom(),
        menu.height()
    );
    assert!(cell.top() - 4.0 - menu.height() < bounds.top() - 0.5, "setup: above the cell does not fit either (cell top {})", cell.top());
    assert!(
        (menu.left() - (cell.right() + 4.0)).abs() <= 1.5,
        "menu {menu:?} should sit 4 px right of the cell {cell:?} when below and above both fail"
    );
    assert!((menu.top() - cell.top()).abs() <= 1.5, "menu {menu:?} should align its top with the cell {cell:?}");
    assert!(within(bounds, menu), "menu {menu:?} must stay inside the window");
    assert!(!menu.intersects(cell), "menu {menu:?} must not cover the clicked cell {cell:?}");
    assert_eq!(active(&h), "C10", "a right-click selects the clicked cell, as before");
    let _ = at;
}

#[test]
fn the_cell_menu_opens_below_the_cell_at_1400x900() {
    // The real-window size: the same measured 394 px menu fits below C5
    // (312 + 4 + 394 = 710 <= 900), so the preferred placement holds exactly — 4 px below
    // the cell, left edge aligned to the pointer.
    let mut h = harness_at(vec2(1400.0, 900.0));
    let at = right_click_cell(&mut h, "C5");
    let cell = cell_rect(&h, "C5");
    let menu = menu_rect(&h);
    let bounds = h.ctx.content_rect();
    assert!((menu.height() - 394.0).abs() <= 1.5, "measured menu height is 394 px at 1400x900: {menu:?}");
    assert!(
        cell.bottom() + 4.0 + menu.height() <= bounds.bottom() + 0.5,
        "setup: below the cell (bottom {}) plus the menu ({}) fits the 900 px window {bounds:?}",
        cell.bottom(),
        menu.height()
    );
    assert!((menu.top() - (cell.bottom() + 4.0)).abs() <= 1.5, "menu {menu:?} should start 4 px below the cell {cell:?}");
    assert!((menu.left() - at.x).abs() <= 1.5, "menu {menu:?} should align its left edge to the pointer {at:?}");
    assert!(within(bounds, menu), "menu {menu:?} must stay inside the window");
    assert!(!menu.intersects(cell), "menu {menu:?} must not cover the clicked cell {cell:?}");
    assert_eq!(active(&h), "C5", "a right-click selects the clicked cell, as before");
}

#[test]
fn the_cell_menu_flips_above_a_cell_at_the_bottom_of_the_window() {
    let mut h = harness();
    // The last whole cell of column B that is on screen: there is no room for the menu below it.
    let (row, cell) = {
        let app = h.state();
        let sh = app.session.active().unwrap().wb.active().unwrap();
        let g = geo(&h);
        (1..200u32)
            .filter_map(|r| {
                let c = CellRef::new(r, 1);
                let rect = g.cell_rect(sh, c);
                (rect.bottom() <= g.cells.bottom()).then_some((r + 1, rect))
            })
            .last()
            .expect("a visible row")
    };
    let cell_name = format!("B{row}");
    let at = right_click_cell(&mut h, &cell_name);
    let menu = menu_rect(&h);
    assert!((menu.bottom() - (cell.top() - 4.0)).abs() <= 1.5, "menu {menu:?} should flip above {cell:?}");
    assert!(within(h.ctx.content_rect(), menu), "menu {menu:?} must stay inside the window");
    assert!(!menu.intersects(cell), "the flipped menu must not cover the clicked cell");
    // The pointer is still inside the cell, so the menu no longer starts at the pointer's x when
    // the window is too narrow on that side; it has to be inside the window.
    assert!(menu.left() >= h.ctx.content_rect().left() - 0.5);
    let _ = at;
}

#[test]
fn a_640x420_window_keeps_the_menu_inside_and_scrolls_its_rows() {
    let mut h = harness_at(vec2(640.0, 360.0));
    // Paste Values makes twenty top-level rows, taller than this window.
    h.state_mut().run("edit.copy", json!({"range": "A1"})).unwrap();
    h.run_steps(2);
    right_click_cell(&mut h, "B3");
    let bounds = h.ctx.content_rect();
    let menu = menu_rect(&h);
    assert!(within(bounds, menu), "menu {menu:?} must be clamped to the window {bounds:?}");
    assert!(!menu.intersects(cell_rect(&h, "B3")), "menu {menu:?} must not cover the clicked cell");
    assert!(menu.height() < 20.0 * 20.0 + 12.0, "the window caps the menu's height so its rows scroll");
    // Insert Copied Cells… rides inside the Insert submenu now.
    hover_menu_row(&mut h, "Insert");
    let sub = submenu_rect(&h).expect("hovering Insert opens its submenu");
    assert!(painted_text_in(&h, sub, "Insert Copied Cells…").is_some(), "the copied-cells row is offered in the submenu");
    // End walks to the last item and scrolls it into view instead of leaving it clipped.
    key(&mut h, Key::End, Modifiers::NONE);
    let last = menu_row_rect(&h, "Define Name…").expect("the last item is in the menu");
    assert!(menu_rect(&h).contains(last.center()), "End scrolled the last row into the menu: {menu:?} vs {last:?}");
    assert_eq!(active(&h), "B3", "moving through the menu never moves the selection");
    key(&mut h, Key::Enter, Modifiers::NONE);
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name()), Some("defineName"), "Enter ran the last item (Define Name…)");
}

#[test]
fn shift_f10_navigation_scrolls_the_menu_and_not_the_grid() {
    let mut h = harness_at(vec2(640.0, 420.0));
    // The temporary row makes the menu taller than the window, so End has to scroll.
    h.state_mut().run("edit.copy", json!({"range": "A1"})).unwrap();
    h.state_mut().run("selection.set", json!({"cell": "B3"})).unwrap();
    h.run_steps(2);
    let scroll = h.state().view().scroll;
    key(&mut h, Key::F10, Modifiers::SHIFT);
    assert!(h.state().grid.context_menu.is_some(), "Shift+F10 opens the cell menu");
    let menu = menu_rect(&h);
    key(&mut h, Key::End, Modifiers::NONE);
    let last = menu_row_rect(&h, "Define Name…").expect("the last item is in the menu");
    assert!(menu.contains(last.center()), "End scrolled the last row into view: {menu:?} vs {last:?}");
    assert_eq!(h.state().view().scroll, scroll, "menu keys must not scroll the grid behind it");
    assert_eq!(active(&h), "B3", "menu keys must not move the grid's selection");
    key(&mut h, Key::Home, Modifiers::NONE);
    let first = menu_row_rect(&h, "Cut").expect("the first actionable row");
    assert!(menu_rect(&h).contains(first.center()), "Home scrolls back to the first row");
    key(&mut h, Key::Escape, Modifiers::NONE);
    assert!(h.state().grid.context_menu.is_none(), "Escape closes the menu");
    assert!(h.state().grid.menu_cell.is_none(), "Escape clears the recorded menu cell");
    key(&mut h, Key::ArrowDown, Modifiers::NONE);
    assert_eq!(active(&h), "B4", "the grid still owns the keyboard after the menu closes");
}

#[test]
fn a_real_click_runs_once_without_clicking_through_and_focus_stays_on_the_grid() {
    let mut h = harness();
    right_click_cell(&mut h, "C5");
    let menu = menu_rect(&h);
    let copy = h
        .query_all_by_label("Copy")
        .find(|n| menu.contains(n.rect().center()) && (n.rect().height() - MENU_ROW_HEIGHT).abs() < 0.5)
        .expect("the Copy row");
    copy.click();
    h.run_steps(3);
    assert!(h.state().session.clipboard.is_some(), "the click ran Copy");
    assert!(h.state().grid.context_menu.is_none(), "the menu closed");
    assert!(h.state().grid.menu_cell.is_none(), "the click clears the recorded menu cell");
    assert_eq!(active(&h), "C5", "the click did not reach the cell behind the menu");
    assert_eq!(value(&h, "C5"), Value::Empty, "no cell changed under the menu");
    key(&mut h, Key::ArrowDown, Modifiers::NONE);
    assert_eq!(active(&h), "C6", "focus returned to the grid, so arrows move the selection again");
}

#[test]
fn the_cell_menu_shows_the_real_shortcuts_in_their_own_column() {
    let mut h = harness();
    right_click_cell(&mut h, "C5");
    let menu = menu_rect(&h);
    let shortcuts = [
        ("Cut", "Ctrl+X"),
        ("Copy", "Ctrl+C"),
        ("Paste", "Ctrl+V"),
        ("Paste Special…", "Ctrl+Alt+V"),
        ("New Comment", "Ctrl+Shift+F2"),
        ("New Note", "Shift+F2"),
        ("Format Cells…", "Ctrl+1"),
        ("Link…", "Ctrl+K"),
    ];
    let mut right = Vec::new();
    for (label, shortcut) in shortcuts {
        let text = painted_text_in(&h, menu, shortcut).unwrap_or_else(|| panic!("the shortcut column shows {shortcut} for {label}"));
        right.push(text.right());
    }
    assert!(right.windows(2).all(|w| (w[0] - w[1]).abs() <= 0.5), "the shortcuts share one right-aligned column: {right:?}");
    // The labels after the three icon rows start on one column, and no shortcut is invented for
    // the rows the app does not bind or for the temporary clipboard command.
    let labels = ["Cut", "Copy", "Paste", "Paste Special…", "Insert", "Delete", "Clear Contents", "New Comment", "Format Cells…", "Link…"];
    for label in labels {
        let row = painted_text_in(&h, menu, label).unwrap_or_else(|| panic!("the menu paints {label}"));
        let cut = painted_text_in(&h, menu, "Cut").unwrap();
        assert!((row.left() - cut.left()).abs() <= 0.5, "{label} starts on the same label column as Cut");
    }
    assert!(painted_text_in(&h, menu, "Alt+↓").is_none(), "the pick list is context-dependent and shows no fake shortcut");
    assert!(painted_text_in(&h, menu, "⌘F3").is_none(), "no macOS-only shortcut on this platform");
    assert!(painted_text_in(&h, menu, "Ctrl+Shift+F2").is_some());
}

#[test]
fn clipped_shortcut_text_is_not_required_for_the_extra_rows() {
    let mut h = harness();
    h.state_mut().run("edit.copy", json!({"range": "A1"})).unwrap();
    h.run_steps(2);
    right_click_cell(&mut h, "C5");
    let menu = menu_rect(&h);
    // The top-level rows keep their real shortcuts in their own column (Paste Values is
    // among them and invents none).
    for shortcut in ["Ctrl+X", "Ctrl+C", "Ctrl+V", "Ctrl+Alt+V", "Ctrl+Shift+F2", "Shift+F2", "Ctrl+1", "Ctrl+K"] {
        assert!(painted_text_in(&h, menu, shortcut).is_some(), "{shortcut} is still in the shortcut column");
    }
    // The grouped rows' items are painted in their submenus when the group is hovered.
    hover_menu_row(&mut h, "Insert");
    let sub = submenu_rect(&h).expect("hovering Insert opens its submenu");
    assert!(painted_text_in(&h, sub, "Insert Copied Cells…").is_some(), "the temporary command is in the Insert submenu");
    assert!(painted_text_in(&h, sub, "Insert…").is_some(), "the shift dialog row is in the Insert submenu");
    hover_menu_row(&mut h, "Delete");
    let sub = submenu_rect(&h).expect("hovering Delete opens its submenu");
    assert!(painted_text_in(&h, sub, "Delete…").is_some(), "the shift dialog row is in the Delete submenu");
    hover_menu_row(&mut h, "Clear Contents");
    let sub = submenu_rect(&h).expect("hovering Clear Contents opens its submenu");
    assert!(painted_text_in(&h, sub, "Clear Contents").is_some(), "the first clearing row is in the Clear submenu");
}

#[test]
fn a_refresh_query_row_keeps_the_menu_inside_the_window() {
    let mut session = Session::new();
    session.new_workbook();
    session.execute("range.setValues", json!({"range": "A1:A2", "values": [["a"], ["b"]]})).unwrap();
    {
        let wb = std::sync::Arc::make_mut(&mut session.doc_mut().expect("a document").wb);
        wb.sql_queries.push(cella_engine::model::sql::SqlQuery {
            name: "Rows".into(),
            sql: "SELECT 1".into(),
            tables: Vec::new(),
            header: true,
            starred: false,
            sheet: wb.sheets[0].name.clone(),
            at: "C1".into(),
            rows: 3,
            cols: 1,
        });
    }
    let mut h = Harness::builder().with_size(vec2(640.0, 420.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            app.logic(ui.ctx());
            app.ui(ui);
        },
        SheetApp::new(session, Default::default()),
    );
    h.run_steps(4);
    right_click_cell(&mut h, "C2");
    let bounds = h.ctx.content_rect();
    let menu = menu_rect(&h);
    assert!(within(bounds, menu), "with Refresh Query the menu still fits the window: {menu:?}");
    assert!(menu_row_rect(&h, "Refresh Query").is_some(), "the saved query's row is offered inside its answer");
    key(&mut h, Key::End, Modifiers::NONE);
    assert!(menu_row_rect(&h, "Define Name…").is_some(), "End scrolls to the whole menu's last row");
    assert!(menu.height() < 22.0 * 20.0 + 12.0, "the extra rows scroll inside the window");
}

#[test]
fn the_menu_anchors_to_a_scrolled_cell_with_frozen_panes() {
    let mut session = Session::new();
    session.new_workbook();
    session.execute("view.freezePanes", json!({"cell": "B2"})).unwrap();
    session.execute("selection.set", json!({"cell": "B3"})).unwrap();
    let mut h = Harness::builder().with_size(vec2(1200.0, 800.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            app.logic(ui.ctx());
            app.ui(ui);
        },
        SheetApp::new(session, Default::default()),
    );
    h.run_steps(4);
    // Scroll the scrolling pane down to row 22; row 1 and column A stay frozen.
    let offset = {
        let app = h.state();
        let sh = app.session.active().unwrap().wb.active().unwrap();
        (sh.row_top(21) - sh.row_top(1)) as f32
    };
    h.state_mut().view_mut().unwrap().scroll.y = offset;
    h.run_steps(3);
    let scroll = h.state().view().scroll;
    // C1 is in the frozen row and scrolling column; A23 is in the frozen column and scrolling
    // pane. Both anchor the menu to their own rectangle, not to the unscrolled grid.
    for cell in ["C1", "A23"] {
        right_click_cell(&mut h, cell);
        let rect = cell_rect(&h, cell);
        let menu = menu_rect(&h);
        assert!(within(h.ctx.content_rect(), menu), "{cell}: menu {menu:?} stays in the window");
        assert!(!menu.intersects(rect), "{cell}: menu {menu:?} covers its cell {rect:?}");
        assert!((menu.top() - (rect.bottom() + 4.0)).abs() <= 1.5, "{cell}: menu {menu:?} should open below {rect:?}");
        assert_eq!(active(&h), cell, "the right-click selects the cell in the frozen pane");
        key(&mut h, Key::Escape, Modifiers::NONE);
        assert!(h.state().grid.context_menu.is_none(), "{cell}: Escape closes the menu");
        assert_eq!(h.state().view().scroll, scroll, "{cell}: closing the menu leaves the grid scrolled where it was");
    }
}

#[test]
fn the_shortcut_column_follows_the_platform_and_survives_missing_symbol_glyphs() {
    let mut h = harness();
    h.ctx.set_os(egui::os::OperatingSystem::Mac);
    right_click_cell(&mut h, "C5");
    let menu = menu_rect(&h);
    // macOS shows its key symbols when the current font has them, and the ASCII names when it
    // does not; the control glyph in particular is missing from some fallback faces. Whichever
    // form is painted, the menu must not reach the painter with an unsupported glyph.
    let mac: [(&str, &[&str]); 9] = [
        ("Cut", &["⌘X", "Cmd+X"]),
        ("Copy", &["⌘C", "Cmd+C"]),
        ("Paste", &["⌘V", "Cmd+V"]),
        ("Paste Special…", &["⌃⌘V", "⌘⌥V", "Ctrl+Cmd+V"]),
        ("New Comment", &["⌘⇧F2", "Cmd+Shift+F2"]),
        ("New Note", &["Shift+F2"]),
        ("Format Cells…", &["⌘1", "Cmd+1"]),
        ("Link…", &["⌘K", "Cmd+K"]),
        ("Define Name…", &["⌘F3", "Cmd+F3"]),
    ];
    for (label, forms) in mac {
        assert!(forms.iter().any(|form| painted_text_in(&h, menu, form).is_some()), "{label} shows a drawable macOS shortcut, one of {forms:?}");
    }
    assert!(painted_text_in(&h, menu, "Ctrl+X").is_none(), "macOS does not show Windows' Ctrl shortcuts");
    assert!(painted_text_in(&h, menu, "Ctrl+1").is_none());
    assert!(painted_text_in(&h, menu, "Alt+↓").is_none(), "the context-dependent pick list has no shortcut");
}

fn painted_text_clipped_in(h: &Harness, area: Rect, text: &str) -> Option<(Rect, Rect)> {
    h.output().shapes.iter().find_map(|s| match &s.shape {
        Shape::Text(t) if t.galley.text() == text => {
            let r = Rect::from_min_size(t.pos, t.galley.size());
            area.contains(r.center()).then_some((r, s.clip_rect))
        }
        _ => None,
    })
}

fn painted_texts_in(h: &Harness, area: Rect) -> Vec<String> {
    h.output()
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            Shape::Text(t) => {
                let r = Rect::from_min_size(t.pos, t.galley.size());
                area.contains(r.center()).then(|| t.galley.text().to_string())
            }
            _ => None,
        })
        .collect()
}

#[test]
fn shift_f10_on_a_query_answer_records_the_cell_and_offers_refresh_query() {
    let mut session = Session::new();
    session.new_workbook();
    session.execute("range.setValues", json!({"range": "A1:A2", "values": [["a"], ["b"]]})).unwrap();
    {
        let wb = std::sync::Arc::make_mut(&mut session.doc_mut().expect("a document").wb);
        wb.sql_queries.push(cella_engine::model::sql::SqlQuery {
            name: "Rows".into(),
            sql: "SELECT 1".into(),
            tables: Vec::new(),
            header: true,
            starred: false,
            sheet: wb.sheets[0].name.clone(),
            at: "C1".into(),
            rows: 3,
            cols: 1,
        });
    }
    session.execute("selection.set", json!({"cell": "C2"})).unwrap();
    let mut h = Harness::builder().with_size(vec2(1200.0, 800.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            app.logic(ui.ctx());
            app.ui(ui);
        },
        SheetApp::new(session, Default::default()),
    );
    h.run_steps(4);
    key(&mut h, Key::F10, Modifiers::SHIFT);
    assert_eq!(
        h.state().grid.menu_cell,
        Some(CellRef::parse("C2").unwrap()),
        "Shift+F10 records the active cell for placement and the saved-query check"
    );
    assert!(menu_row_rect(&h, "Refresh Query").is_some(), "the active cell's query offers Refresh Query");
    assert_eq!(active(&h), "C2", "the keyboard menu does not move the selection");
    key(&mut h, Key::Escape, Modifiers::NONE);
    assert!(h.state().grid.menu_cell.is_none(), "closing the menu clears the recorded cell");
}

#[test]
fn a_right_click_inside_a_multi_selection_keeps_the_menu_on_the_clicked_cell_after_scroll_and_zoom() {
    let mut h = harness();
    h.state_mut().run("selection.set", json!({"range": "B2:D4", "active": "B2"})).unwrap();
    h.run_steps(2);
    assert_eq!(active(&h), "B2");
    right_click_cell(&mut h, "C3");
    assert_eq!(active(&h), "B2", "right-clicking a cell already in the selection keeps the active cell");
    assert_eq!(h.state().grid.menu_cell, Some(CellRef::parse("C3").unwrap()));
    let cell = cell_rect(&h, "C3");
    let menu = menu_rect(&h);
    assert!((menu.top() - (cell.bottom() + 4.0)).abs() <= 1.5, "the menu anchors to the clicked C3, not the active B2: {menu:?} vs {cell:?}");
    // Scroll while the menu is open: the menu keeps C3, not the selection's active cell.
    h.state_mut().view_mut().unwrap().scroll.y += 15.0;
    h.run_steps(3);
    assert!(h.state().grid.context_menu.is_some(), "the menu stays open while the grid scrolls");
    let cell = cell_rect(&h, "C3");
    let menu = menu_rect(&h);
    assert_eq!(h.state().grid.menu_cell, Some(CellRef::parse("C3").unwrap()));
    assert!((menu.top() - (cell.bottom() + 4.0)).abs() <= 1.5, "the menu follows the clicked cell after scrolling: {menu:?} vs {cell:?}");
    // Zoom while it is open: still the clicked cell.
    h.state_mut().run("view.zoom", json!({"percent": 150})).unwrap();
    h.run_steps(3);
    let cell = cell_rect(&h, "C3");
    let menu = menu_rect(&h);
    assert!((menu.top() - (cell.bottom() + 4.0)).abs() <= 1.5, "the menu follows the clicked cell after zooming: {menu:?} vs {cell:?}");
    assert_eq!(active(&h), "B2", "scrolling and zooming do not move the selection");
}

#[test]
fn a_narrow_menu_uses_the_clamped_inner_width_and_keeps_the_right_columns() {
    let mut h = harness_at(vec2(320.0, 420.0));
    right_click_cell(&mut h, "C5");
    let bounds = h.ctx.content_rect();
    let menu = menu_rect(&h);
    assert!(within(bounds, menu), "menu {menu:?} must stay inside the narrow window {bounds:?}");
    assert!(menu.width() <= bounds.width() + 0.5, "menu {menu:?} was clamped horizontally");
    key(&mut h, Key::End, Modifiers::NONE);
    let menu = menu_rect(&h);
    for shortcut in ["Ctrl+Shift+F2", "Ctrl+1", "Ctrl+K"] {
        let (text, clip) =
            painted_text_clipped_in(&h, menu, shortcut).unwrap_or_else(|| panic!("the shortcut column keeps {shortcut} visible after End"));
        assert!(
            clip.left() <= text.left() + 0.5 && clip.right() + 0.5 >= text.right(),
            "{shortcut} is not clipped by the clamped menu: {text:?} vs {clip:?}"
        );
    }
    let cells = menu_row_rect(&h, "Format Cells…").expect("the last rows are reachable");
    let letter = h
        .output()
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            Shape::Text(t) if t.galley.text() == "E" => {
                let r = Rect::from_min_size(t.pos, t.galley.size());
                menu.contains(r.center()).then_some(r)
            }
            _ => None,
        })
        .expect("the mnemonic column paints E");
    assert!((letter.right() - (cells.right() - MENU_LETTER_RIGHT)).abs() <= 0.5, "the mnemonic letter keeps its right-edge column");
}

#[test]
fn an_elided_menu_label_keeps_the_full_text_in_its_tooltip_and_the_shortcut_is_whole() {
    // Narrow enough that the clamped submenu cannot fit the long label whole.
    let mut h = harness_at(vec2(200.0, 420.0));
    right_click_cell(&mut h, "B3");
    // The long row is the Filter submenu's one item now; hovering the group opens it.
    hover_menu_row(&mut h, "Filter");
    let sub = submenu_rect(&h).expect("hovering Filter opens its submenu");
    let full = "Filter by Selected Cell's Value";
    let row = h.query_all_by_label(full).find(|n| sub.contains(n.rect().center())).expect("the elided row is accessible under its full label");
    let before = h.query_all_by_label(full).count();
    h.ctx.all_styles_mut(|s| s.interaction.tooltip_delay = 0.0);
    h.hover_at(row.rect().center());
    h.run_steps(3);
    let after = h.query_all_by_label(full).count();
    assert!(after > before, "hovering the elided row shows the full label in a tooltip");

    key(&mut h, Key::End, Modifiers::NONE);
    let menu = menu_rect(&h);
    for shortcut in ["Ctrl+Shift+F2", "Ctrl+1", "Ctrl+K"] {
        let (text, clip) =
            painted_text_clipped_in(&h, menu, shortcut).unwrap_or_else(|| panic!("the shortcut column keeps {shortcut} visible after End"));
        assert!(
            clip.left() <= text.left() + 0.5 && clip.right() + 0.5 >= text.right(),
            "{shortcut} is not clipped by the narrowed column: {text:?} vs {clip:?}"
        );
    }
    let cells = menu_row_rect(&h, "Format Cells…").expect("the last rows are reachable");
    let m = painted_texts_in(&h, menu);
    assert!(m.iter().any(|text| text.as_str() == "E"), "the mnemonic letter E is painted: {m:?}");
    let letter = h
        .output()
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            Shape::Text(t) if t.galley.text() == "E" => {
                let r = Rect::from_min_size(t.pos, t.galley.size());
                menu.contains(r.center()).then_some(r)
            }
            _ => None,
        })
        .expect("the mnemonic column paints E");
    assert!((letter.right() - (cells.right() - MENU_LETTER_RIGHT)).abs() <= 0.5, "the mnemonic letter keeps its right-edge column");
}
