//! The File view's navigation column: the back entry stays fixed above one scrolling list of the
//! eleven entries, and keyboard focus brings the list into view in a short window.

use std::sync::{Arc, Mutex};

use cella_engine::Session;
use cella_ui_egui::{Services, SheetApp, backstage::Page};
use egui::accesskit::Role;
use egui_kittest::kittest::Queryable as _;

fn harness(width: f32, height: f32) -> egui_kittest::Harness<'static, SheetApp> {
    harness_with(width, height, Services::default())
}

fn harness_with(width: f32, height: f32, services: Services) -> egui_kittest::Harness<'static, SheetApp> {
    let mut session = Session::new();
    session.new_workbook();
    let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(width, height)).build_ui_state(
        |ui, app: &mut SheetApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        SheetApp::new(session, services),
    );
    h.run_steps(4);
    h
}

fn open(h: &mut egui_kittest::Harness<'static, SheetApp>, page: Page) {
    h.state_mut().open_backstage(page);
    h.run_steps(3);
}

fn page(h: &egui_kittest::Harness<'static, SheetApp>) -> Option<&'static str> {
    h.state().backstage.as_ref().map(|b| b.page.id())
}

fn click(h: &mut egui_kittest::Harness<'static, SheetApp>, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(3);
}

/// The left column's own row, not a title-bar control with the same name: a navigation row sits
/// at the column's left edge, and the lowest match is the page/action row rather than the caption.
fn rect(h: &egui_kittest::Harness<'static, SheetApp>, label: &str) -> egui::Rect {
    h.query_all_by_role_and_label(Role::Button, label)
        .filter(|n| n.rect().left() < 196.0)
        .max_by(|a, b| a.rect().center().y.total_cmp(&b.rect().center().y))
        .unwrap_or_else(|| panic!("the navigation column has a {label} row"))
        .rect()
}

/// Clicks the left column's entry, not a title-bar control with the same name (Save, Close), in a
/// single frame: press and release are both queued before the next pass.
fn nav_click(h: &mut egui_kittest::Harness<'static, SheetApp>, label: &str) {
    let pos = h
        .query_all_by_role_and_label(Role::Button, label)
        .filter(|n| n.rect().left() < 196.0)
        .max_by(|a, b| a.rect().center().y.total_cmp(&b.rect().center().y))
        .expect("the left column has the entry")
        .rect()
        .center();
    h.input_mut().events.push(egui::Event::PointerMoved(pos));
    for pressed in [true, false] {
        h.input_mut().events.push(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    h.run_steps(3);
}

/// Types into Info's Title field one character per frame, the way a person does.
fn type_title(h: &mut egui_kittest::Harness<'static, SheetApp>, text: &str) {
    h.get_by_role_and_label(Role::TextInput, "Title").click();
    h.run_steps(2);
    for c in text.chars() {
        h.input_mut().events.push(egui::Event::Text(c.to_string()));
        h.run_steps(2);
    }
}

fn wheel(h: &mut egui_kittest::Harness<'static, SheetApp>, dy: f32) {
    h.input_mut().events.push(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, dy),
        phase: egui::TouchPhase::Move,
        modifiers: egui::Modifiers::NONE,
        source: egui::MouseWheelSource::Wheel,
    });
}

/// Back names where it goes; it is fixed above the list, and keyboard focus walks the list into
/// view without moving it.
#[test]
fn back_names_the_sheet_and_stays_above_the_scrolling_pages() {
    let mut h = harness(640.0, 420.0);
    open(&mut h, Page::Home);
    let back = rect(&h, "Back to worksheet");
    assert!(back.top() < 90.0, "the back entry sits at the top of the column: {back:?}");
    // A 420 px window is shorter than the list: Options flows after Account, below the window,
    // rather than being anchored to its bottom.
    let options_before = rect(&h, "Options");
    assert!(options_before.top() > 421.0, "a short window lets Options follow the list off screen: {options_before:?}");

    // From Open, Tab walks the rest of the list: Info, Save, Save As, Print, Export, Close,
    // Account and Options. The last one starts below a 420 px window, so reaching it is the scroll.
    h.get_by_label("Open").focus();
    h.run_steps(2);
    for _ in 0..12 {
        if h.get_by_label("Options").is_focused() {
            break;
        }
        h.key_press(egui::Key::Tab);
        h.run_steps(2);
    }
    assert!(h.get_by_label("Options").is_focused(), "Tab reaches every entry in the list");
    // The focus frame queues the scroll; the next frames draw the list at its new offset.
    h.run_steps(3);
    let options = rect(&h, "Options");
    assert!(options.bottom() <= 421.0, "keyboard focus scrolls Options into view: {options:?}");
    assert!(options.top() >= back.bottom(), "the pages stay under the fixed back entry: {options:?}");
    let after = rect(&h, "Back to worksheet");
    assert!((after.center().y - back.center().y).abs() < 0.5, "back does not scroll: {back:?} -> {after:?}");

    click(&mut h, "Back to worksheet");
    assert!(h.state().backstage.is_none(), "the back entry returns to the sheet");
}

/// A tall window has room to spare: Account above Options sit at the bottom of the same scroll
/// area, not directly under Close.
#[test]
fn a_tall_window_keeps_account_above_options_at_the_bottom() {
    let mut h = harness(1200.0, 800.0);
    open(&mut h, Page::Home);
    let export = rect(&h, "Export");
    let options = rect(&h, "Options");
    let account = rect(&h, "Account");
    assert!(options.bottom() > 760.0, "Options sits near the window's bottom: {options:?}");
    assert!(account.top() > export.bottom() + 100.0, "Account is not glued under the list: {account:?} vs {export:?}");
    assert!(account.bottom() <= options.top() + 0.5, "Account is the row above Options: {account:?} {options:?}");
}

/// A page opened by command (or by another window's state) scrolls its selected row into view on
/// the first frame only; afterwards the wheel owns the list, so idle frames cannot steal it back.
#[test]
fn a_commanded_page_reveals_its_row_once_and_the_wheel_keeps_the_offset() {
    let mut h = harness(640.0, 420.0);
    open(&mut h, Page::Options);
    let options = rect(&h, "Options");
    assert!(options.bottom() <= 421.0, "the commanded page's row is revealed: {options:?}");
    let account = rect(&h, "Account");
    assert!(account.bottom() <= options.top() + 0.5, "Account sits above Options: {account:?} {options:?}");

    // The wheel owns the list after that one reveal.
    h.input_mut().events.push(egui::Event::PointerMoved(egui::pos2(90.0, 250.0)));
    h.run_steps(1);
    for _ in 0..4 {
        wheel(&mut h, 80.0);
        h.run_steps(2);
    }
    let home = rect(&h, "Home");
    assert!(home.top() >= 80.0 && home.bottom() <= 421.0, "the wheel scrolled Home into view: {home:?}");
    h.run_steps(5);
    let home_after = rect(&h, "Home");
    assert!((home_after.center().y - home.center().y).abs() < 0.5, "idle frames keep the wheel's offset: {home:?} -> {home_after:?}");
    let options_after = rect(&h, "Options");
    assert!(options_after.top() > 421.0, "the selected row does not snap back into view: {options_after:?}");
}

/// Closing at the bottom and opening Home again starts at the selected row, not at the old offset.
#[test]
fn reopening_home_after_scrolling_to_the_bottom_reveals_home() {
    let mut h = harness(640.0, 420.0);
    open(&mut h, Page::Home);
    h.input_mut().events.push(egui::Event::PointerMoved(egui::pos2(90.0, 250.0)));
    h.run_steps(1);
    for _ in 0..4 {
        wheel(&mut h, -80.0);
        h.run_steps(2);
    }
    let options = rect(&h, "Options");
    assert!(options.bottom() <= 421.0, "the list reached its bottom before closing: {options:?}");

    click(&mut h, "Back to worksheet");
    assert!(h.state().backstage.is_none());
    open(&mut h, Page::Home);
    let home = rect(&h, "Home");
    assert!(home.top() >= 80.0 && home.bottom() <= 421.0, "reopening Home reveals the Home row: {home:?}");
    let options = rect(&h, "Options");
    assert!(options.top() > 421.0, "Home does not keep the old bottom offset: {options:?}");
}

/// An entry is keyboard-operable: focus, Enter opens the page, Tab keeps moving inside the File
/// view, and Esc returns to the sheet.
#[test]
fn a_focused_entry_activates_and_tab_stays_in_the_file_view() {
    let mut h = harness(1200.0, 800.0);
    open(&mut h, Page::Home);
    h.get_by_label("Info").focus();
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    assert_eq!(page(&h), Some("info"), "Enter on a focused entry opens it");

    // Info -> Save -> Save As. Save As is unambiguous (Save also names the title bar's button).
    h.key_press(egui::Key::Tab);
    h.run_steps(2);
    h.key_press(egui::Key::Tab);
    h.run_steps(2);
    assert!(h.get_by_label("Save As").is_focused(), "Tab moves to the next entry, inside the File view");

    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(h.state().backstage.is_none(), "Esc returns to the sheet");
}

/// The back entry's new name is translated with the rest of the view.
#[test]
fn the_back_entry_is_named_in_the_interface_language() {
    let mut h = harness(1200.0, 800.0);
    h.state_mut().run("app.language.set", serde_json::json!({"language": "zh"})).unwrap();
    h.run_steps(3);
    open(&mut h, Page::Home);
    assert!(h.query_by_label("返回工作表").is_some(), "the back entry reads 返回工作表 in Chinese");
    assert!(h.query_by_label("Back to worksheet").is_none(), "the English name is replaced by the translation");
}

/// Esc peels one layer at a time inside a page: the first press closes a combo's list (the popup
/// clears itself while the page draws), the second closes the File view and the sheet is back on
/// its old selection. Both pages that own a real dropdown are checked.
fn escape_from_a_page_dropdown(page: Page, combo: &str) {
    let mut h = harness(1200.0, 800.0);
    h.state_mut().run("selection.set", serde_json::json!({"range": "C5"})).unwrap();
    h.run_steps(2);
    let before = h.state().session.active().unwrap().selection.current().a1();
    open(&mut h, page);
    h.run_steps(2);

    h.get_by_role_and_label(Role::ComboBox, combo).click();
    h.run_steps(3);
    assert!(egui::Popup::is_any_open(&h.ctx), "the {combo} list is open");

    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(!egui::Popup::is_any_open(&h.ctx), "the first Esc closes only the list: {combo}");
    assert!(h.state().backstage.is_some(), "the File view stays open on the first Esc: {combo}");

    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(h.state().backstage.is_none(), "the second Esc closes the File view: {combo}");
    assert_eq!(h.state().session.active().unwrap().selection.current().a1(), before, "returning keeps the selection: {combo}");
}

#[test]
fn escape_closes_a_page_dropdown_before_the_file_view() {
    escape_from_a_page_dropdown(Page::SaveAs, "Save as type");
    escape_from_a_page_dropdown(Page::Print, "Print");
}

/// Save, Save As and Close are not "leaving the page": a Title typed on Info commits on that
/// blur, and the file action runs after it. A single-frame click is the hard case: the local
/// navigation event and the field's blur land in the same pass.
#[test]
fn save_from_info_commits_the_title_before_writing() {
    let dir = std::env::temp_dir().join(format!("cella-nav-save-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("Book.xlsx").to_string_lossy().into_owned();
    let mut h = harness(1200.0, 800.0);
    h.state_mut().run("file.save", serde_json::json!({"path": &path})).unwrap();
    h.run_steps(3);
    open(&mut h, Page::Info);
    type_title(&mut h, "Q4 plan");

    nav_click(&mut h, "Save");
    assert!(h.state().backstage.is_none(), "Save returns to the sheet");
    let (wb, _) = cella_engine::io::open_bytes("Book.xlsx", &std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(wb.props.title, "Q4 plan", "the title typed in Info reached the saved file");
    assert!(!h.state().session.active().unwrap().is_dirty(), "a successful Save leaves the workbook clean");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn save_as_from_info_commits_the_title_before_switching_pages() {
    let downloads = Arc::new(Mutex::new(Vec::<(String, Vec<u8>)>::new()));
    let capture = downloads.clone();
    let mut h = harness_with(
        1200.0,
        800.0,
        Services {
            download: Some(Box::new(move |name, bytes| capture.lock().unwrap().push((name.to_string(), bytes.to_vec())))),
            ..Default::default()
        },
    );
    open(&mut h, Page::Info);
    type_title(&mut h, "Q4 plan");

    nav_click(&mut h, "Save As");
    assert_eq!(page(&h), Some("saveAs"), "Save As moves to its page");
    assert_eq!(h.state().session.active().unwrap().wb.props.title, "Q4 plan", "the draft was committed before the page switched");
    h.get_by_label("Download (.xlsx)").click();
    h.run_steps(3);
    let saved = downloads.lock().unwrap();
    assert!(!saved.is_empty(), "the Save As page wrote a workbook");
    let (wb, _) = cella_engine::io::open_bytes("saved.xlsx", &saved[0].1).unwrap();
    assert_eq!(wb.props.title, "Q4 plan", "the copy carries the committed title");
}

#[test]
fn close_from_info_commits_the_title_and_keeps_the_unsaved_prompt() {
    let mut h = harness(1200.0, 800.0);
    open(&mut h, Page::Info);
    type_title(&mut h, "Q4 plan");

    nav_click(&mut h, "Close");
    assert!(h.state().backstage.is_none(), "Close returns to the sheet");
    assert_eq!(h.state().session.active().unwrap().wb.props.title, "Q4 plan", "Close commits the title first");
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name()), Some("saveChanges"), "the unsaved prompt is kept");
}

/// Returning from the File view leaves the cell selection untouched.
#[test]
fn returning_keeps_the_cell_selection() {
    let mut h = harness(1200.0, 800.0);
    h.state_mut().run("selection.set", serde_json::json!({"range": "C5"})).unwrap();
    h.run_steps(2);
    let before = h.state().session.active().unwrap().selection.current().a1();
    open(&mut h, Page::Info);
    click(&mut h, "Back to worksheet");
    assert!(h.state().backstage.is_none());
    assert_eq!(h.state().session.active().unwrap().selection.current().a1(), before);
    // The sheet has the keyboard again: no focus is left on the closed view.
    h.key_press(egui::Key::ArrowDown);
    h.run_steps(2);
    assert_eq!(h.state().session.active().unwrap().selection.current().a1(), "C6", "the grid takes the keys after Back");
}
