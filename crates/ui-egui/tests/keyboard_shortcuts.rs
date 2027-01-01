//! Excel keyboard shortcuts (crate::keymap) dispatched through real egui key events.

use cella_engine::Session;
use cella_engine::core::CellRef;
use cella_engine::model::BorderStyle;
use cella_ui_egui::SheetApp;
use cella_ui_egui::keymap::{Shortcut, lookup};
use egui::{Event, Key, Modifiers};
use serde_json::json;

type Harness = egui_kittest::Harness<'static, SheetApp>;

fn harness(session: Session) -> Harness {
    let mut h = Harness::builder().with_size(egui::vec2(1200.0, 800.0)).build_ui_state(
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

fn book(selected: &str) -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [[1.5, 2], [3, 4], [5, 6]]})).unwrap();
    s.execute("cell.set", json!({"cell": "C1", "input": "=A1*2"})).unwrap();
    s.execute("selection.set", json!({"range": selected})).unwrap();
    s
}

/// A key press as a US keyboard reports it (the physical key is the unshifted one).
fn key(h: &mut Harness, k: Key, m: Modifiers) {
    h.input_mut().events.push(Event::Key { key: k, physical_key: Some(k), pressed: true, repeat: false, modifiers: m });
    h.input_mut().events.push(Event::Key { key: k, physical_key: Some(k), pressed: false, repeat: false, modifiers: m });
    h.run_steps(2);
}

fn style(h: &Harness, a1: &str) -> cella_engine::model::Style {
    let d = h.state().session.active().unwrap();
    let sh = d.wb.active().unwrap();
    d.wb.styles.get(sh.style_id(CellRef::parse(a1).unwrap())).clone()
}

/// Ctrl on Windows and Linux sets both `ctrl` and `command`.
const CTRL: Modifiers = Modifiers { alt: false, ctrl: true, shift: false, mac_cmd: false, command: true };
const CTRL_SHIFT: Modifiers = Modifiers { shift: true, ..CTRL };
const CTRL_ALT: Modifiers = Modifiers { alt: true, ..CTRL };

fn capture(h: &mut Harness, name: &str) {
    if let Some(dir) = std::env::var_os("CELLA_SHORTCUT_SCREENSHOTS") {
        h.render().unwrap().save(std::path::PathBuf::from(dir).join(name)).unwrap();
    }
}

#[test]
fn ctrl_shift_p_opens_font_without_submitting_a_print_job() {
    use cella_ui_egui::printing::Printer;
    use egui::os::OperatingSystem;
    use std::{cell::Cell, rc::Rc};

    let mut h = harness(book("A1"));
    let jobs = Rc::new(Cell::new(0));
    let submitted = jobs.clone();
    let app = h.state_mut();
    app.services.print_native = Some(Box::new(move |_, _| {
        submitted.set(submitted.get() + 1);
        let (sender, receiver) = std::sync::mpsc::channel();
        sender.send(Err("mock queue only".into())).unwrap();
        receiver
    }));
    app.printing.printers.push(Printer { name: "Mock queue".into(), default: false });
    let configured = app.run("ui.printSettings", json!({"printer":"Mock queue"})).unwrap();
    assert_eq!(configured["ready"], true);

    h.ctx.set_os(OperatingSystem::Windows);
    key(&mut h, Key::P, CTRL_SHIFT);
    assert_eq!(jobs.get(), 0);
    let dialog = h.state().dialog.as_ref().unwrap();
    assert_eq!((dialog.name(), dialog.tab.as_str()), ("formatCells", "Font"));
    assert_eq!(lookup(Key::P, None, CTRL_SHIFT, false), lookup(Key::F, None, CTRL_SHIFT, false));
    h.run_steps(3);
    capture(&mut h, "font.png");
    key(&mut h, Key::Escape, Modifiers::NONE);

    // The native Mac menu owns Cmd+Shift+P. Unhandled P chords must never spool.
    h.ctx.set_os(OperatingSystem::Mac);
    key(&mut h, Key::P, Modifiers { mac_cmd: true, ctrl: false, ..CTRL_SHIFT });
    assert!(h.state().dialog.is_none() && h.state().backstage.is_none());
    assert_eq!(jobs.get(), 0);
    h.ctx.set_os(OperatingSystem::Nix);
    key(&mut h, Key::P, CTRL);
    assert!(h.state().backstage.is_some());
    assert_eq!(jobs.get(), 0);
}

fn filtered_book() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Region", "Units"], ["East", 12], ["West", 25], ["East", 38]]})).unwrap();
    s.execute("data.filter", json!({"range": "A1:B4"})).unwrap();
    s.execute("data.filterBy", json!({"column": "A", "values": ["East"]})).unwrap();
    s.execute("selection.set", json!({"cell": "A2"})).unwrap();
    s
}

#[test]
fn chart_menu_owns_shortcuts_until_escape() {
    let mut h = harness(filtered_book());
    h.ctx.set_os(egui::os::OperatingSystem::Windows);
    let chart = h.state_mut().run("insert.chart", json!({"type": "column", "at": "D2", "width": 300, "height": 200})).unwrap();
    let id = chart["chart"].as_u64().unwrap() as u32;
    h.state_mut().selected_chart = Some(id);
    h.run_steps(2);
    key(&mut h, Key::F10, Modifiers::SHIFT);
    assert!(matches!(h.state().grid.object_menu, Some((_, "chart", i)) if i == id));
    key(&mut h, Key::L, CTRL_ALT);
    key(&mut h, Key::P, CTRL_SHIFT);
    let reapplied = h.state().session.journal.iter().any(|(id, _)| id == "data.reapply");
    assert_eq!((reapplied, h.state().dialog.is_some()), (false, false));
    assert!(h.state().grid.object_menu.is_some());
    capture(&mut h, "chart-menu.png");
    key(&mut h, Key::Escape, Modifiers::NONE);
    assert!(h.state().grid.object_menu.is_none());
    key(&mut h, Key::L, CTRL_ALT);
    assert!(h.state().session.journal.iter().any(|(id, _)| id == "data.reapply"));
}

#[test]
fn ctrl_alt_l_reapplies_existing_criteria_after_edit() {
    let mut h = harness(filtered_book());
    h.ctx.set_os(egui::os::OperatingSystem::Windows);
    let hidden = |h: &Harness| {
        let sheet = h.state().session.active().unwrap().wb.active().unwrap();
        (1..=3).filter(|&row| sheet.is_row_hidden(row)).collect::<Vec<_>>()
    };
    h.input_mut().events.push(Event::Text("West".into()));
    h.run_steps(2);
    key(&mut h, Key::Enter, Modifiers::NONE);
    assert!(h.state().editor.is_none());
    assert_eq!(hidden(&h), [2]);
    capture(&mut h, "before.png");
    key(&mut h, Key::L, CTRL_ALT);
    assert_eq!(hidden(&h), [1, 2]);
    assert_eq!(h.state().session.journal.last().unwrap().0, "data.reapply");
    capture(&mut h, "after.png");

    // Edits to hidden rows must also be picked up, even if all records now match.
    h.state_mut().run("range.setValues", json!({"range": "A2", "values": [["East"], ["East"]]})).unwrap();
    assert_eq!(hidden(&h), [1, 2]);
    key(&mut h, Key::L, CTRL_ALT);
    assert!(hidden(&h).is_empty());
    capture(&mut h, "restored.png");
}

#[test]
fn ctrl_alt_l_without_criteria_is_a_noop_and_ctrl_shift_l_still_toggles() {
    let mut h = harness(book("A1"));
    h.ctx.set_os(egui::os::OperatingSystem::Nix);
    let history = |h: &Harness| {
        let s = &h.state().session;
        (s.active().unwrap().undo.len(), s.journal.len())
    };
    for enabled in [false, true] {
        let before = history(&h);
        key(&mut h, Key::L, CTRL_ALT);
        assert_eq!(history(&h), before);
        assert!(h.state().dialog.is_none());
        key(&mut h, Key::L, CTRL_SHIFT);
        assert_eq!(h.state().session.active().unwrap().wb.active().unwrap().autofilter.is_some(), !enabled);
    }
}

#[test]
fn ctrl_alt_l_respects_platform_text_and_keyboard_focus() {
    assert_eq!(lookup(Key::L, Some(Key::L), CTRL_ALT, true), None);
    assert_eq!(lookup(Key::L, Some(Key::L), Modifiers { shift: true, ..CTRL_ALT }, false), None);
    let mut h = harness(filtered_book());
    h.ctx.set_os(egui::os::OperatingSystem::Windows);
    h.input_mut().events.push(Event::Key { key: Key::L, physical_key: Some(Key::L), pressed: true, repeat: false, modifiers: CTRL_ALT });
    h.input_mut().events.push(Event::Text("ł".into()));
    h.run_steps(2);
    assert_eq!(h.state().editor.as_ref().unwrap().text, "ł");
    key(&mut h, Key::L, CTRL_ALT);
    assert!(h.state().editor.is_some());
    key(&mut h, Key::Escape, Modifiers::NONE);
    h.state_mut().open_dialog("sort", json!({}));
    h.run_steps(2);
    key(&mut h, Key::L, CTRL_ALT);
    assert!(h.state().dialog.is_some());
    assert!(!h.state().session.journal.iter().any(|(id, _)| id == "data.reapply"));
}

#[test]
fn ctrl_shift_symbols_apply_number_formats_and_borders() {
    let mut h = harness(book("A1:B2"));
    key(&mut h, Key::Num4, CTRL_SHIFT);
    assert_eq!(style(&h, "B2").num_fmt.as_str(), "$#,##0.00_);($#,##0.00)");
    key(&mut h, Key::Num5, CTRL_SHIFT);
    assert_eq!(style(&h, "A1").num_fmt.as_str(), "0%");
    key(&mut h, Key::Backtick, CTRL_SHIFT);
    assert_eq!(style(&h, "A1").num_fmt.as_str(), "General");
    key(&mut h, Key::Num7, CTRL_SHIFT);
    assert!(style(&h, "A1").borders.top.style != BorderStyle::None && style(&h, "B2").borders.right.style != BorderStyle::None);
    key(&mut h, Key::Minus, CTRL_SHIFT);
    assert!(style(&h, "A1").borders.top.style == BorderStyle::None);
    // Ctrl+Shift+End extends from the anchor to the last used cell.
    key(&mut h, Key::End, CTRL_SHIFT);
    assert_eq!(h.state().session.active().unwrap().selection.current().a1(), "A1:C3");
}

#[test]
fn copy_formula_from_above_and_function_keys() {
    let mut h = harness(book("C2"));
    key(&mut h, Key::Quote, CTRL);
    assert_eq!(h.state().editor.as_ref().map(|e| e.text.clone()).as_deref(), Some("=A1*2"));
    key(&mut h, Key::Escape, Modifiers::NONE);
    assert!(h.state().editor.is_none());
    let sheets = h.state().session.active().unwrap().wb.sheets.len();
    key(&mut h, Key::F11, Modifiers::SHIFT);
    assert_eq!(h.state().session.active().unwrap().wb.sheets.len(), sheets + 1);
    // Back on the data: Alt+F1 charts the current region, Ctrl+Alt+= zooms in.
    h.state_mut().session.run("sheet.previous", json!({})).unwrap();
    h.state_mut().session.run("selection.set", json!({"range": "A1:B3"})).unwrap();
    key(&mut h, Key::F1, Modifiers::ALT);
    assert_eq!(h.state().session.active().unwrap().wb.sheets[0].charts.len(), 1);
    key(&mut h, Key::Equals, Modifiers { alt: true, ..CTRL });
    assert_eq!(h.state().session.active().unwrap().wb.sheets[0].zoom, 110);
}

#[test]
fn windows_and_mac_variants() {
    let cmd = CTRL;
    let mac_cmd = Modifiers { mac_cmd: true, command: true, ..Modifiers::NONE };
    let ctrl = Modifiers::CTRL;
    let run = |id: &'static str| Some(Shortcut::Run(id, json!({})));
    assert_eq!(lookup(Key::L, Some(Key::L), cmd, false), run("insert.table"));
    assert_eq!(lookup(Key::L, Some(Key::L), mac_cmd, true), run("home.alignLeft"));
    assert_eq!(lookup(Key::E, Some(Key::E), mac_cmd, true), run("home.alignCenter"));
    assert_eq!(lookup(Key::E, Some(Key::E), ctrl, true), run("edit.flashFill"));
    assert_eq!(lookup(Key::Equals, Some(Key::Equals), Modifiers::ALT, false), run("formulas.autoSum"));
    // The shifted character doesn't matter: Ctrl+Shift+1 is the Number format wherever `!` is.
    assert_eq!(
        lookup(Key::Exclamationmark, Some(Key::Num1), CTRL_SHIFT, false),
        Some(Shortcut::Run("home.numberFormat", json!({"code": "#,##0.00"})))
    );
    // Navigation keys go by what they are, not where: the numpad's arrows and Page Down (Num
    // Lock off) report Num6 / Num3 as their physical keys.
    let alt_shift = Modifiers { alt: true, shift: true, ..Modifiers::NONE };
    assert_eq!(lookup(Key::ArrowRight, Some(Key::Num6), alt_shift, false), run("data.group"));
    assert_eq!(lookup(Key::ArrowLeft, Some(Key::Num4), alt_shift, false), run("data.ungroup"));
    assert_eq!(lookup(Key::PageDown, Some(Key::Num3), Modifiers::ALT, false), Some(Shortcut::ScreenRight));
    assert_eq!(lookup(Key::PageDown, Some(Key::Num3), CTRL_SHIFT, false), None);
    // Plain keys stay with the grid (typing, navigation).
    assert_eq!(lookup(Key::A, Some(Key::A), Modifiers::NONE, false), None);
    assert_eq!(lookup(Key::F2, Some(Key::F2), Modifiers::NONE, false), None);
}

#[test]
fn space_selection_shortcuts_do_not_start_an_edit() {
    let mut h = harness(book("B2"));
    // Shift+Space: the key press, then the space the OS types with it.
    let shift = Modifiers::SHIFT;
    h.input_mut().events.push(Event::Key { key: Key::Space, physical_key: Some(Key::Space), pressed: true, repeat: false, modifiers: shift });
    h.input_mut().events.push(Event::Text(" ".into()));
    h.run_steps(2);
    assert!(h.state().editor.is_none(), "Shift+Space started an edit");
    assert_eq!(h.state().session.active().unwrap().selection.ranges[0].a1(), "2:2");
    h.state_mut().session.run("selection.set", json!({"range": "B2"})).unwrap();
    // Ctrl+Space selects the column, also without starting an edit.
    h.input_mut().events.push(Event::Key { key: Key::Space, physical_key: Some(Key::Space), pressed: true, repeat: false, modifiers: CTRL });
    h.input_mut().events.push(Event::Text(" ".into()));
    h.run_steps(2);
    assert!(h.state().editor.is_none());
    assert_eq!(h.state().session.active().unwrap().selection.ranges[0].a1(), "B:B");
    // Plain typing still edits.
    h.input_mut().events.push(Event::Text("x".into()));
    h.run_steps(2);
    assert!(h.state().editor.is_some());
}

#[test]
fn space_shortcuts_per_platform() {
    let run = |id: &'static str| Some(Shortcut::Run(id, json!({})));
    let mac_cmd = Modifiers { mac_cmd: true, command: true, ..Modifiers::NONE };
    let space = |m, mac| lookup(Key::Space, Some(Key::Space), m, mac);
    assert_eq!(space(Modifiers::SHIFT, false), run("selection.row"));
    assert_eq!(space(Modifiers::SHIFT, true), run("selection.row"));
    assert_eq!(space(CTRL, false), run("selection.column"));
    assert_eq!(space(Modifiers::CTRL, true), run("selection.column"));
    // Cmd+Space is Spotlight on macOS.
    assert_eq!(space(mac_cmd, true), None);
}

#[test]
fn alt_down_opens_autofilter_headers_without_changing_the_workbook() {
    for rtl in [false, true] {
        for cell in ["A1", "B1"] {
            let mut session = book(cell);
            session.execute("data.filter", json!({"range": "A1:B3"})).unwrap();
            session.execute("view.rightToLeft", json!({"on": rtl})).unwrap();
            let mut h = harness(session);
            let before = h.state().session.active().unwrap().wb.clone();
            key(&mut h, Key::ArrowDown, Modifiers::ALT);
            let (column, _row, at) = h.state().grid.filter_menu.expect("Alt+Down must open the filter header menu");
            let d = h.state().session.active().unwrap();
            let active = CellRef::parse(cell).unwrap();
            assert_eq!(column, active.col);
            assert_eq!(d.selection.active, active);
            assert_eq!(d.wb, before);
            let sh = d.wb.active().unwrap();
            let geo = cella_ui_egui::grid::Geo::new(sh, h.state().grid.rect.unwrap(), h.state().view().scroll);
            assert_eq!(at, geo.mirror_pos(cella_ui_egui::grid::filter_button_rect(&geo, sh, active).center()));
            // Opening focuses the existing search box; typing must not edit the header.
            h.input_mut().events.push(Event::Text("1".into()));
            h.run_steps(2);
            assert_eq!(h.ctx.data(|data| data.get_temp::<String>(egui::Id::unique(("filter_search", column)))).as_deref(), Some("1"));
            assert!(h.state().editor.is_none());
            assert_eq!(h.state().session.active().unwrap().wb, before);
            key(&mut h, Key::Escape, Modifiers::NONE);
            assert!(h.state().grid.filter_menu.is_none());
        }
    }
}

#[test]
fn alt_down_keeps_validation_priority_and_plain_down_navigation() {
    let mut session = book("A1");
    session.execute("data.filter", json!({"range": "A1:B3"})).unwrap();
    session.execute("data.validation", json!({"range": "A1", "type": "list", "formula1": "\"First,Second\""})).unwrap();
    let mut h = harness(session);
    key(&mut h, Key::ArrowDown, Modifiers::ALT);
    assert_eq!(h.state().grid.list_picker, Some(CellRef::parse("A1").unwrap()));
    assert!(h.state().grid.filter_menu.is_none());
    key(&mut h, Key::Escape, Modifiers::NONE);
    key(&mut h, Key::ArrowDown, Modifiers::NONE);
    assert_eq!(h.state().session.active().unwrap().selection.active.a1(), "A2");
    assert!(h.state().grid.filter_menu.is_none());
    key(&mut h, Key::ArrowDown, Modifiers::ALT);
    assert!(h.state().grid.filter_menu.is_none(), "a data cell has no filter button");
    assert_eq!(h.state().session.active().unwrap().selection.active.a1(), "A2");
}

#[test]
fn alt_down_only_opens_enabled_table_filter_buttons() {
    for enabled in [false, true] {
        let mut session = book("B1");
        session.execute("insert.table", json!({"range": "A1:B3"})).unwrap();
        if !enabled {
            session.execute("table.headerRow", json!({"on": false})).unwrap();
        }
        session.execute("selection.set", json!({"cell": "B1"})).unwrap();
        let mut h = harness(session);
        key(&mut h, Key::ArrowDown, Modifiers::ALT);
        assert_eq!(h.state().grid.filter_menu.map(|(column, _, _)| column), enabled.then_some(1));
        assert_eq!(h.state().session.active().unwrap().selection.active.a1(), "B1");
    }
}

/// #1443: Ctrl+Q (also with Shift or Alt, which is what AltGr+Q reports on Windows) must not
/// close the window and lose unsaved input; macOS keeps Cmd+Q as the app's Quit.
#[test]
fn ctrl_q_does_not_close_the_window_outside_macos() {
    let closes = |h: &mut Harness, k: Key, m: Modifiers| -> bool {
        h.input_mut().events.push(Event::Key { key: k, physical_key: Some(k), pressed: true, repeat: false, modifiers: m });
        h.input_mut().events.push(Event::Key { key: k, physical_key: Some(k), pressed: false, repeat: false, modifiers: m });
        let mut closed = false;
        for _ in 0..3 {
            h.step();
            closed |= h.output().viewport_output.values().any(|v| v.commands.iter().any(|c| matches!(c, egui::ViewportCommand::Close)));
        }
        closed
    };
    let ctrl_alt = Modifiers { alt: true, ..CTRL };
    for os in [egui::os::OperatingSystem::Windows, egui::os::OperatingSystem::Nix] {
        let mut h = harness(book("A1"));
        h.ctx.set_os(os);
        h.run_steps(2);
        for (name, m) in [("Ctrl+Q", CTRL), ("Ctrl+Shift+Q", CTRL_SHIFT), ("Ctrl+Alt+Q", ctrl_alt)] {
            assert!(!closes(&mut h, Key::Q, m), "{os:?}: {name} closed the window");
        }
        assert!(h.ctx.options(|o| o.quit_shortcuts.is_empty()), "{os:?}: no quit shortcut left");
    }
    // macOS: Cmd+Q stays the app's Quit.
    let mut h = harness(book("A1"));
    // The harness's first frame already ran as the host OS; restore egui's default, as a real
    // macOS launch would have it.
    h.ctx.options_mut(|o| o.quit_shortcuts = vec![egui::KeyboardShortcut::new(Modifiers::COMMAND, Key::Q)]);
    h.ctx.set_os(egui::os::OperatingSystem::Mac);
    h.run_steps(2);
    assert!(h.ctx.options(|o| !o.quit_shortcuts.is_empty()), "Cmd+Q is still egui's quit shortcut on macOS");
}

#[test]
fn ctrl_6_is_show_objects_and_nothing_else() {
    let show = Some(Shortcut::Run("view.showObjects", json!({})));
    let mac_control = Modifiers::CTRL;
    assert_eq!(lookup(Key::Num6, Some(Key::Num6), CTRL, false), show);
    assert_eq!(lookup(Key::Num6, Some(Key::Num6), mac_control, true), show);
    // Its neighbours keep theirs: Ctrl+Shift+6 (Ctrl+^) is Scientific, Cmd+6 on a Mac is free.
    assert_eq!(lookup(Key::Num6, Some(Key::Num6), CTRL_SHIFT, false), Some(Shortcut::Run("home.numberFormat", json!({"code": "0.00E+00"}))));
    assert_eq!(lookup(Key::Num6, Some(Key::Num6), Modifiers::MAC_CMD, true), None);
    // No other command claims Ctrl+6.
    let claims: Vec<&str> = Session::new().commands().iter().filter(|c| c.shortcut == Some("Ctrl+6")).map(|c| c.id).collect();
    assert_eq!(claims, ["view.showObjects"]);
}

/// Alt+= as Windows and Linux report it: the key press, then the `=` the OS types with it.
fn alt_equals(h: &mut Harness) {
    h.input_mut().events.push(Event::Key {
        key: Key::Equals,
        physical_key: Some(Key::Equals),
        pressed: true,
        repeat: false,
        modifiers: Modifiers::ALT,
    });
    h.input_mut().events.push(Event::Text("=".into()));
    h.run_steps(2);
}

#[test]
fn alt_equals_autosum_does_not_also_type_the_equals_sign() {
    let input = |h: &Harness, a1: &str| h.state().session.active().unwrap().wb.active().unwrap().input_text(CellRef::parse(a1).unwrap());
    // Column above, row to the left, and a block (totals below each column).
    for (selected, cell, formula) in [("A4", "A4", "=SUM(A1:A3)"), ("C3", "C3", "=SUM(A3:B3)"), ("A1:B3", "B4", "=SUM(B1:B3)")] {
        let mut h = harness(book(selected));
        alt_equals(&mut h);
        assert_eq!(input(&h, cell), formula, "Alt+= on {selected}");
        assert!(h.state().editor.is_none(), "Alt+= on {selected} started an edit");
        // Enter moves on: there is no stray `=` edit to commit.
        key(&mut h, Key::Enter, Modifiers::NONE);
        assert!(h.state().message.is_none(), "Alt+= on {selected}: {:?}", h.state().message);
        assert_eq!(input(&h, cell), formula);
    }
    // Nothing to sum: AutoSum's own edit, `=SUM()`, not `=`.
    let mut h = harness(book("E10"));
    alt_equals(&mut h);
    assert_eq!(h.state().editor.as_ref().map(|e| e.text.clone()).as_deref(), Some("=SUM()"));
}

#[test]
fn ctrl_alt_letter_that_typed_text_is_not_select_all() {
    let mut h = harness(book("B2"));
    let ctrl_alt = Modifiers { alt: true, ..CTRL };
    h.input_mut().events.push(Event::Key { key: Key::A, physical_key: Some(Key::A), pressed: true, repeat: false, modifiers: ctrl_alt });
    h.input_mut().events.push(Event::Text("\u{e4}".into()));
    h.run_steps(2);
    assert_eq!(h.state().session.active().unwrap().selection.current().a1(), "B2");
    assert_eq!(h.state().editor.as_ref().unwrap().text, "\u{e4}");
}

/// The Excel shortcuts added by the M14 keyboard audit (#110): Alt+; visible cells,
/// Ctrl+Shift+O cells with notes, Ctrl+F1 ribbon, Ctrl+F2 / Ctrl+Shift+F12 print, Alt+F5 /
/// Ctrl+Alt+F5 pivot and query refreshes. The lookup table is the contract; the two selection
/// commands also run end to end.
#[test]
fn excel_shortcuts_added_by_the_audit() {
    let run = |id: &'static str| Some(Shortcut::Run(id, json!({})));
    // Alt+; selects the visible cells only (Excel's "Select Visible Cells").
    assert_eq!(
        lookup(Key::Semicolon, Some(Key::Semicolon), Modifiers::ALT, false),
        Some(Shortcut::Run("edit.goToSpecial", json!({"kind": "visible"})))
    );
    // Ctrl+Shift+O selects the cells that carry a comment or note.
    assert_eq!(lookup(Key::O, Some(Key::O), CTRL_SHIFT, false), Some(Shortcut::Run("edit.goToSpecial", json!({"kind": "comments"}))));
    // Ctrl+F1 collapses the ribbon (the Mac variant, Cmd+F1, already did).
    assert_eq!(lookup(Key::F1, Some(Key::F1), CTRL, false), run("view.collapseRibbon"));
    // Ctrl+F2 and Ctrl+Shift+F12 open the print window; Ctrl+P stays as it was.
    assert_eq!(lookup(Key::F2, Some(Key::F2), CTRL, false), Some(Shortcut::Print));
    assert_eq!(lookup(Key::F12, Some(Key::F12), CTRL_SHIFT, false), Some(Shortcut::Print));
    assert_eq!(lookup(Key::F2, Some(Key::F2), CTRL, true), None, "Cmd+F2 is not Excel's print on a Mac");
    // Alt+F5 refreshes the selected PivotTable; Ctrl+Alt+F5 refreshes everything.
    assert_eq!(lookup(Key::F5, Some(Key::F5), Modifiers::ALT, false), run("pivot.refresh"));
    let ctrl_alt = Modifiers { alt: true, ..CTRL };
    assert_eq!(lookup(Key::F5, Some(Key::F5), ctrl_alt, false), run("data.refreshAll"));
    // The plain keys keep their meanings.
    assert_eq!(lookup(Key::F2, Some(Key::F2), Modifiers::NONE, false), None);
    assert_eq!(lookup(Key::F5, Some(Key::F5), Modifiers::NONE, false), Some(Shortcut::Dialog("goTo", json!({}))));
}

#[test]
fn alt_semicolon_selects_only_visible_cells() {
    let mut h = harness(book("A1:A3"));
    h.state_mut().session.execute("selection.set", json!({"range": "2:2"})).unwrap();
    h.state_mut().session.execute("home.hideRows", json!({})).unwrap();
    h.state_mut().session.execute("selection.set", json!({"range": "A1:A3"})).unwrap();
    key(&mut h, Key::Semicolon, Modifiers::ALT);
    let sel = h.state().session.active().unwrap().selection.clone();
    assert!(!sel.contains(CellRef::new(1, 0)), "the hidden row is left out");
    assert!(sel.contains(CellRef::new(0, 0)) && sel.contains(CellRef::new(2, 0)), "the visible rows stay");
    assert_ne!(h.state().session.active().unwrap().selection.current().start.row, 1, "the active cell is a visible one");
}

#[test]
fn ctrl_shift_o_selects_the_cells_with_notes() {
    let mut h = harness(book("A1:C3"));
    h.state_mut().session.execute("review.newNote", json!({"cell": "B2", "text": "look here"})).unwrap();
    key(&mut h, Key::O, CTRL_SHIFT);
    let d = h.state().session.active().unwrap();
    assert_eq!(d.selection.current().a1(), "B2", "the note's cell is selected");
    assert!(!d.selection.contains(CellRef::new(0, 0)), "cells without notes are not");
}

#[test]
fn ctrl_f1_collapses_and_expands_the_ribbon() {
    let mut h = harness(book("A1"));
    assert!(!h.state().ui.ribbon_collapsed);
    key(&mut h, Key::F1, CTRL);
    assert!(h.state().ui.ribbon_collapsed);
    key(&mut h, Key::F1, CTRL);
    assert!(!h.state().ui.ribbon_collapsed);
}
