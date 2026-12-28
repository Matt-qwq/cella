//! Round 3 command search: Chinese lookup, safe Enter/Esc, IME confirmation, entry points and the
//! 640x420 search window. The assertions use only the public SheetApp/Dialog state and the widgets
//! the real harness draws; they do not assume any new public API.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use cella_engine::Session;
use cella_engine::cmd::CommandInfo;
use cella_engine::model::Workbook;
use cella_ui_egui::SheetApp;
use cella_ui_egui::i18n::Language;
use egui::accesskit::{Role, Toggled};
use egui::os::OperatingSystem;
use egui::{Event, ImeEvent, Key, Modifiers, MouseWheelUnit, PointerButton, Pos2, Rect, TouchPhase, Vec2, vec2};
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use serde_json::{Value as Json, json};

type Harness = egui_kittest::Harness<'static, SheetApp>;

const NO_MATCH_ZH: &str = "没有匹配的命令，试试其他关键词";

fn new_session() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s
}

fn comment_at(h: &Harness, cell: cella_engine::core::CellRef) -> Option<cella_engine::model::Comment> {
    let d = h.state().session.active()?;
    let sh = d.wb.active()?;
    sh.comments.get(&cell).cloned()
}

fn data_session() -> Session {
    let mut s = new_session();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Dept", "City"], ["East", "X"], ["West", "Y"]]})).unwrap();
    s.execute("selection.set", json!({"range": "A1:B3"})).unwrap();
    s
}

fn filtered_session() -> Session {
    let mut s = new_session();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Dept"], ["East"], ["West"], ["East"]]})).unwrap();
    s.execute("data.filter", json!({"range": "A1:A4"})).unwrap();
    s.execute("data.filterBy", json!({"column": "A", "values": ["East"]})).unwrap();
    s.execute("selection.set", json!({"cell": "A1"})).unwrap();
    s
}

fn sum_session() -> Session {
    let mut s = new_session();
    s.execute("range.setValues", json!({"range": "A1", "values": [[1], [2], [3]]})).unwrap();
    s.execute("selection.set", json!({"range": "A1:A3"})).unwrap();
    s
}

fn paste_session() -> Session {
    let mut s = new_session();
    s.execute("range.setValues", json!({"range": "A1", "values": [[2], [3]]})).unwrap();
    s.execute("range.setValues", json!({"range": "C1", "values": [[10], [10]]})).unwrap();
    s.execute("edit.copy", json!({"range": "A1:A2"})).unwrap();
    s.execute("selection.set", json!({"cell": "C1"})).unwrap();
    s
}

fn harness_with(session: Session, language: Language, size: Vec2) -> Harness {
    let mut app = SheetApp::new(session, Default::default());
    app.ui.language = language;
    app.ui.interface_scale = 100;
    let mut h = egui_kittest::Harness::builder().with_os(OperatingSystem::Nix).with_size(size).build_ui_state(
        |ui, app: &mut SheetApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        app,
    );
    h.run_steps(6);
    h
}

fn harness(session: Session, language: Language) -> Harness {
    harness_with(session, language, vec2(1200.0, 800.0))
}

/// A harness that also reports the real width available to the app Ui each frame (title bar
/// included). egui_kittest wraps the app Ui in a central panel with its own margins, so the screen
/// width is not the width the title bar's 1200 px threshold is compared with.
fn harness_with_app_width(session: Session, language: Language, size: Vec2) -> (Harness, f32) {
    let mut app = SheetApp::new(session, Default::default());
    app.ui.language = language;
    app.ui.interface_scale = 100;
    let measured = Arc::new(Mutex::new(0.0f32));
    let measured_in = Arc::clone(&measured);
    let mut h = egui_kittest::Harness::builder().with_os(OperatingSystem::Nix).with_size(size).build_ui_state(
        move |ui, app: &mut SheetApp| {
            let ctx = ui.ctx().clone();
            *measured_in.lock().expect("measure app width") = ui.max_rect().width();
            app.logic(&ctx);
            app.ui(ui);
        },
        app,
    );
    h.run_steps(6);
    let width = *measured.lock().expect("measure app width");
    (h, width)
}

fn search_entry_text(language: Language) -> String {
    let name = language.tr("Search commands");
    if cfg!(target_os = "macos") { language.tr("{name} ({keys})").replace("{name}", name).replace("{keys}", "⌘⇧P") } else { name.to_string() }
}

fn open_search(h: &mut Harness) {
    h.state_mut().open_dialog("commandSearch", json!({}));
    h.run_steps(6);
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name.as_str()), Some("commandSearch"), "the command search opened");
}

fn dialog_rect(h: &Harness, name: &str) -> Rect {
    h.ctx.memory(|m| m.area_rect(egui::Id::unique("dialog").with(name))).expect("the dialog has drawn a window")
}

#[derive(Clone, Debug)]
struct DialogNode {
    role: Role,
    label: Option<String>,
    value: Option<String>,
    description: Option<String>,
    rect: Rect,
    disabled: bool,
    selected: bool,
    toggled: bool,
}

/// Only the widgets inside the command-search window, not the ribbon or grid behind it. The egui
/// Window is an accessibility Role::Window node named with its title, and the result rows are its
/// descendants.
fn dialog_nodes(h: &Harness) -> Vec<DialogNode> {
    let title = h.state().dialog.as_ref().map(|d| h.state().ui.language.tr(&d.title).to_string()).unwrap_or_default();
    let window = h
        .query_all_by(|n| n.role() == Role::Window && n.label().as_deref() == Some(title.as_str()))
        .next()
        .unwrap_or_else(|| panic!("the dialog window {title:?} is in the accessibility tree"));
    window
        .children_recursive()
        // egui puts text-field internals and other containers in the tree without a bounding box;
        // kittest's Node::rect panics for those, so only nodes with a rect take part in matching.
        .filter(|n| n.accesskit_node().bounding_box().is_some())
        .map(|n| {
            let node = n.accesskit_node();
            DialogNode {
                role: node.role(),
                label: node.label(),
                value: node.value(),
                description: node.description(),
                rect: n.rect(),
                disabled: node.is_disabled(),
                selected: node.is_selected() == Some(true),
                toggled: node.toggled() == Some(Toggled::True),
            }
        })
        .collect()
}

fn search_field_rect(h: &Harness, dialog: Rect) -> Rect {
    dialog_nodes(h)
        .into_iter()
        .find(|n| n.role == Role::TextInput && dialog.contains(n.rect.center()))
        .expect("the search window has a text field")
        .rect
}

#[derive(Clone, Debug)]
struct Row {
    rect: Rect,
    label: String,
    description: Option<String>,
    disabled: bool,
    selected: bool,
    toggled: bool,
}

impl Row {
    /// The accessible name plus the accessible description. Implementations put the action name in
    /// the name and the menu path, shortcut and disabled reason in the description; either field
    /// can carry the path, so matching checks both.
    fn text(&self) -> String {
        match self.description.as_deref() {
            Some(d) if !d.is_empty() => format!("{} {d}", self.label),
            _ => self.label.clone(),
        }
    }
}

/// The part of a row's accessible text that is not its action name, menu path or shortcut. This is
/// where a disabled command's specific reason must be, whether it is the English engine string or a
/// localized equivalent; the bare generic fallback must not pass as a specific reason.
fn disabled_reason_fragment(row: &Row, command: &CommandInfo, language: Language) -> Option<String> {
    let mut text = row.text();
    let mut tokens = vec![language.tr(command.label).to_string(), command.label.to_string()];
    tokens.extend(command.menu.iter().map(|m| language.tr(m).to_string()));
    if let Some(shortcut) = command.shortcut {
        tokens.extend([shortcut.to_string(), shortcut.replace("Cmd", "Ctrl"), shortcut.replace("Cmd", "⌘")]);
    }
    for token in tokens {
        if !token.is_empty() {
            text = text.replace(&token, " ");
        }
    }
    let cleaned: String = text.chars().filter(|c| !c.is_whitespace() && !"—–-·•›|:：,，.。()（）[]【】".contains(*c)).collect();
    (!cleaned.is_empty()).then(|| cleaned.to_lowercase())
}

fn all_result_rows(h: &Harness, dialog: Rect) -> Vec<Row> {
    let close = h.state().ui.language.tr("Close").to_string();
    let mut rows: Vec<Row> = dialog_nodes(h)
        .into_iter()
        .filter(|n| n.role == Role::Button && dialog.intersects(n.rect))
        .filter_map(|n| {
            let label = n.label?;
            if label.trim().is_empty() || label == close {
                return None;
            }
            Some(Row { rect: n.rect, label, description: n.description, disabled: n.disabled, selected: n.selected, toggled: n.toggled })
        })
        .collect();
    rows.sort_by(|a, b| a.rect.top().total_cmp(&b.rect.top()).then_with(|| a.rect.left().total_cmp(&b.rect.left())));
    rows
}

fn visible_rows(h: &Harness, dialog: Rect) -> Vec<Row> {
    let input = search_field_rect(h, dialog);
    all_result_rows(h, dialog).into_iter().filter(|r| dialog.contains(r.rect.center()) && r.rect.center().y > input.bottom()).collect()
}

fn selected_rows(h: &Harness, dialog: Rect) -> Vec<Row> {
    let selected: Vec<Row> = all_result_rows(h, dialog).into_iter().filter(|r| r.selected).collect();
    for row in &selected {
        assert!(!row.toggled, "a highlighted result must report AccessKit selected, not toggled: {:?}", row.label);
    }
    selected
}

fn command_by_id(h: &Harness, id: &str) -> CommandInfo {
    h.state().session.commands().into_iter().find(|c| c.id == id).unwrap_or_else(|| panic!("no command {id}"))
}

fn matching_commands(h: &Harness, query: &str) -> Vec<CommandInfo> {
    let language = h.state().ui.language;
    let q = query.to_ascii_lowercase();
    let mut seen = HashSet::new();
    h.state()
        .session
        .commands()
        .into_iter()
        .filter(|c| {
            let label = language.tr(c.label).to_ascii_lowercase();
            label.contains(&q) || c.label.to_ascii_lowercase().contains(&q) || c.id.to_ascii_lowercase().contains(&q)
        })
        .filter(|c| seen.insert(c.id))
        .collect()
}

fn row_command(h: &Harness, row: &Row) -> Option<CommandInfo> {
    let language = h.state().ui.language;
    let text = row.text();
    h.state()
        .session
        .commands()
        .into_iter()
        .filter(|c| {
            let label = language.tr(c.label);
            row.label.trim_start().starts_with(label) && c.menu.iter().all(|m| text.contains(language.tr(m)))
        })
        .max_by_key(|c| language.tr(c.label).chars().count())
}

fn row_matches_id(h: &Harness, row: &Row, id: &str) -> bool {
    row_command(h, row).is_some_and(|c| c.id == id)
}

fn row_matches_command(h: &Harness, row: &Row, command: &CommandInfo) -> bool {
    let language = h.state().ui.language;
    let text = row.text();
    row.label.trim_start().starts_with(language.tr(command.label)) && command.menu.iter().all(|m| text.contains(language.tr(m)))
}

/// Every command whose visible action name and menu path the row shows. Equal display names are
/// possible (for example the two Clear Slicer Filter commands), so callers compare a whole set.
fn row_matching_commands(h: &Harness, row: &Row) -> Vec<CommandInfo> {
    h.state().session.commands().into_iter().filter(|c| row_matches_command(h, row, c)).collect()
}

fn assert_first_row(h: &Harness, dialog: Rect, id: &str, alias_label: Option<&str>) {
    let rows = all_result_rows(h, dialog);
    assert!(!rows.is_empty(), "the query must show at least the exact command {id}");
    let first = &rows[0];
    let language = h.state().ui.language;
    let command = command_by_id(h, id);
    let shown = alias_label.map(str::to_string).unwrap_or_else(|| language.tr(command.label).to_string());
    assert!(first.label.trim_start().starts_with(&shown), "the first result must show {shown:?}, got {:?}", first.label);
    assert!(row_matches_id(h, first, id), "the first result must be {id}, got {:?} ({})", row_command(h, first).map(|c| c.id), first.label);
    for segment in &command.menu {
        let segment = language.tr(segment);
        assert!(first.text().contains(segment), "the first row shows the menu path segment {segment:?}: {:?}", first.text());
    }
}

fn dialog_has_text(h: &Harness, dialog: Rect, text: &str) -> bool {
    let needle = text.to_lowercase();
    dialog_nodes(h).into_iter().any(|n| {
        let shown = format!("{} {} {}", n.label.unwrap_or_default(), n.value.unwrap_or_default(), n.description.unwrap_or_default()).to_lowercase();
        shown.contains(&needle) && dialog.contains(n.rect.center())
    })
}

struct Guard {
    uid: Option<u64>,
    wb: Option<Arc<Workbook>>,
    journal: Vec<(String, Json)>,
    undo: usize,
    redo: usize,
    revision: u64,
    selection: String,
    message: Option<(String, String)>,
}

fn guard(h: &Harness) -> Guard {
    let s = &h.state().session;
    let d = s.active();
    Guard {
        uid: d.map(|d| d.uid),
        wb: d.map(|d| d.wb.clone()),
        journal: s.journal.clone(),
        undo: d.map(|d| d.undo.len()).unwrap_or(0),
        redo: d.map(|d| d.redo.len()).unwrap_or(0),
        revision: d.map(|d| d.revision).unwrap_or(0),
        selection: d.map(|d| d.selection.current().a1()).unwrap_or_default(),
        message: h.state().message.clone(),
    }
}

fn assert_unchanged(h: &Harness, before: &Guard, what: &str) {
    let after = guard(h);
    assert_eq!(after.uid, before.uid, "{what}: the active document changed");
    match (&before.wb, &after.wb) {
        (Some(a), Some(b)) => assert!(Arc::ptr_eq(a, b), "{what}: the workbook changed"),
        (None, None) => {}
        _ => panic!("{what}: the active workbook disappeared or appeared"),
    }
    assert_eq!(after.journal, before.journal, "{what}: the command journal changed");
    assert_eq!(after.undo, before.undo, "{what}: the undo stack changed");
    assert_eq!(after.redo, before.redo, "{what}: the redo stack changed");
    assert_eq!(after.revision, before.revision, "{what}: the document revision changed");
    assert_eq!(after.selection, before.selection, "{what}: the selection changed");
    assert_eq!(after.message, before.message, "{what}: an alert/message appeared");
}

fn assert_ran(h: &Harness, before: &Guard, id: &str, what: &str) {
    let after = guard(h);
    assert_eq!(h.state().session.journal.last().map(|(id, _)| id.as_str()), Some(id), "{what}: the journal's last command");
    assert_eq!(after.undo, before.undo + 1, "{what}: one undo step");
    assert_eq!(after.redo, 0, "{what}: redo history is cleared by the new edit");
    match (&before.wb, &after.wb) {
        (Some(a), Some(b)) => assert!(!Arc::ptr_eq(a, b), "{what}: the workbook changed"),
        _ => panic!("{what}: no workbook"),
    }
}

fn key_event(key: Key, pressed: bool, modifiers: Modifiers) -> Event {
    Event::Key { key, physical_key: None, pressed, repeat: false, modifiers }
}

fn press(h: &mut Harness, key: Key) {
    h.key_press(key);
    h.run_steps(2);
}

fn press_modifiers(h: &mut Harness, modifiers: Modifiers, key: Key) {
    h.key_press_modifiers(modifiers, key);
    h.run_steps(2);
}

fn type_text(h: &mut Harness, text: &str) {
    for ch in text.chars() {
        h.input_mut().events.push(Event::Text(ch.to_string()));
        h.run_steps(1);
    }
    h.run_steps(1);
}

fn clear_query(h: &mut Harness) {
    let chars = h.state().dialog.as_ref().map(|d| d.search.chars().count()).unwrap_or(0);
    for _ in 0..chars {
        h.key_press(Key::Backspace);
        h.run_steps(1);
    }
    assert_eq!(h.state().dialog.as_ref().map(|d| d.search.as_str()), Some(""), "Backspace clears the query");
}

fn ime_preedit(h: &mut Harness, text: &str) {
    h.input_mut().events.push(Event::Ime(ImeEvent::Preedit { text: text.into(), active_range_chars: None }));
    h.run_steps(3);
}

fn assert_search_focused(h: &Harness) {
    assert!(h.ctx.text_edit_focused(), "the search field keeps the keyboard");
}

fn click_at(h: &mut Harness, pos: Pos2) {
    h.input_mut().events.push(Event::PointerMoved(pos));
    for pressed in [true, false] {
        h.input_mut().events.push(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    }
    h.run_steps(4);
}

fn wheel_at(h: &mut Harness, pos: Pos2, delta_y: f32) {
    h.input_mut().events.push(Event::PointerMoved(pos));
    h.run_steps(2);
    h.input_mut().events.push(Event::MouseWheel {
        unit: MouseWheelUnit::Line,
        delta: vec2(0.0, delta_y),
        phase: TouchPhase::Move,
        modifiers: Modifiers::NONE,
        source: egui::MouseWheelSource::Wheel,
    });
    h.run_steps(20);
}

fn keytip_sequence(h: &mut Harness, sequence: &str) {
    let key = |k: Key, pressed: bool| key_event(k, pressed, Modifiers::NONE);
    h.input_mut().events.extend([key(Key::F10, true), key(Key::F10, false)]);
    h.run_steps(2);
    assert_eq!(h.state().keytips.prefix(), Some(""), "F10 reaches the keytip layer");
    for ch in sequence.chars() {
        let k = Key::from_name(&ch.to_string()).expect("keytip letters map to keys");
        h.input_mut().events.extend([key(k, true), Event::Text(k.name().to_ascii_lowercase()), key(k, false)]);
        h.run_steps(2);
        if ch == 'U' {
            assert_eq!(h.state().ui.ribbon_tab, "Automate", "the U keytip switches to its tab");
        }
    }
}

#[derive(Clone, Copy)]
enum Entry {
    TitleBar,
    Automation,
    Keytips,
}

fn open_entry(h: &mut Harness, entry: Entry, language: Language) {
    match entry {
        Entry::TitleBar => {
            let label = search_entry_text(language);
            h.get_by_role_and_label(Role::Button, &label).click();
        }
        Entry::Automation => {
            h.state_mut().ui.ribbon_tab = "Automate".into();
            h.run_steps(4);
            // The band names a cell by its tooltip when it has one; the Command Palette cell's
            // visible label is 命令面板 and its accessible hint is "Search and run any command".
            let label = language.tr("Search and run any command");
            h.get_by_role_and_label(Role::Button, label).click();
        }
        Entry::Keytips => keytip_sequence(h, "UC"),
    }
    h.run_steps(5);
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name.as_str()), Some("commandSearch"), "the entry opens the command search");
}

fn title_bar_height(h: &mut Harness, ribbon_label: &str) -> f32 {
    let on = h.get_by_label(ribbon_label).rect().top();
    h.state_mut().chrome.title_bar = false;
    h.run_steps(4);
    let off = h.get_by_label(ribbon_label).rect().top();
    h.state_mut().chrome.title_bar = true;
    h.run_steps(4);
    on - off
}

#[test]
fn empty_query_enter_does_not_open_file_new_or_run_anything() {
    let mut h = harness(data_session(), Language::Zh);
    open_search(&mut h);
    let before = guard(&h);
    press(&mut h, Key::Enter);
    h.run_steps(6);
    assert_eq!(
        h.state().dialog.as_ref().map(|d| d.name.as_str()),
        Some("commandSearch"),
        "Enter on an empty query leaves the search open instead of running its first row"
    );
    assert_unchanged(&h, &before, "Enter on an empty query");
    assert!(
        !h.state().session.journal.iter().skip(before.journal.len()).any(|(id, _)| id == "file.new"),
        "the empty query must not run New Workbook (file.new)"
    );
}

#[test]
fn chinese_filter_exact_result_is_first_and_enter_installs_the_filter() {
    let mut h = harness(data_session(), Language::Zh);
    open_search(&mut h);
    type_text(&mut h, "筛选");
    let dialog = dialog_rect(&h, "commandSearch");
    assert_first_row(&h, dialog, "data.filter", None);
    let before = guard(&h);
    press(&mut h, Key::Enter);
    h.run_steps(4);
    assert!(h.state().dialog.is_none(), "running the unique exact search result closes the search");
    assert_ran(&h, &before, "data.filter", "筛选 + Enter");
    let doc = h.state().session.active().unwrap();
    let sheet = doc.wb.active().unwrap();
    assert!(sheet.autofilter.is_some(), "the filter the command installs is on the sheet");
}

#[test]
fn chinese_freeze_and_autosum_exact_commands_run_once() {
    let mut s = new_session();
    s.execute("selection.set", json!({"cell": "C3"})).unwrap();
    let mut h = harness(s, Language::Zh);
    open_search(&mut h);
    type_text(&mut h, "冻结窗格");
    let dialog = dialog_rect(&h, "commandSearch");
    assert_first_row(&h, dialog, "view.freezePanes", None);
    let before = guard(&h);
    press(&mut h, Key::Enter);
    h.run_steps(4);
    assert!(h.state().dialog.is_none(), "which freeze pane runs closes the search");
    assert_ran(&h, &before, "view.freezePanes", "冻结窗格 + Enter");
    assert!(h.state().session.active().unwrap().wb.active().unwrap().freeze.is_some(), "the freeze was applied");

    let mut h = harness(sum_session(), Language::Zh);
    open_search(&mut h);
    type_text(&mut h, "自动求和");
    let dialog = dialog_rect(&h, "commandSearch");
    assert_first_row(&h, dialog, "formulas.autoSum", None);
    let before = guard(&h);
    press(&mut h, Key::Enter);
    h.run_steps(4);
    assert!(h.state().dialog.is_none(), "AutoSum from search closes the search");
    assert_ran(&h, &before, "formulas.autoSum", "自动求和 + Enter");
}

#[test]
fn command_id_query_shows_the_localized_name_and_runs_the_command() {
    let mut h = harness(data_session(), Language::Zh);
    open_search(&mut h);
    type_text(&mut h, "data.filter");
    let dialog = dialog_rect(&h, "commandSearch");
    assert_first_row(&h, dialog, "data.filter", None);
    let before = guard(&h);
    press(&mut h, Key::Enter);
    h.run_steps(4);
    assert!(h.state().dialog.is_none(), "an ID query closes on Enter");
    assert_ran(&h, &before, "data.filter", "data.filter + Enter");
}

#[test]
fn english_filter_results_keep_the_original_enabled_catalog_and_ignore_menu_paths() {
    let mut h = harness(data_session(), Language::En);
    open_search(&mut h);
    type_text(&mut h, "filter");
    let dialog = dialog_rect(&h, "commandSearch");
    let rows = all_result_rows(&h, dialog);
    let expected = matching_commands(&h, "filter");
    assert!(!expected.is_empty(), "filter matches commands in the catalog");
    let mut unused = expected.clone();
    for row in &rows {
        let at = unused.iter().position(|command| row_matches_command(&h, row, command)).unwrap_or_else(|| {
            panic!("English search returned an unrelated row {:?}; expected one of {:?}", row.label, unused.iter().map(|c| c.id).collect::<Vec<_>>())
        });
        unused.remove(at);
    }
    assert!(
        unused.is_empty(),
        "English search lost original enabled commands {:?}; shown: {:?}",
        unused.iter().map(|c| c.id).collect::<Vec<_>>(),
        rows.iter().map(|r| r.label.clone()).collect::<Vec<_>>()
    );
    assert_eq!(rows.len(), expected.len(), "English results match the catalog set without duplicates");
    assert!(rows.iter().any(|r| r.text().contains("Sort & Filter")), "results show the real menu path");
    assert!(
        !rows.iter().any(|r| row_command(&h, r).is_some_and(|c| c.id == "data.sort")),
        "a menu path word alone must not bring Sort (data.sort) into the filter results"
    );
    assert_first_row(&h, dialog, "data.filter", None);
    let before = guard(&h);
    press(&mut h, Key::Enter);
    h.run_steps(4);
    assert!(h.state().dialog.is_none(), "the unique exact English hit runs on Enter");
    assert_ran(&h, &before, "data.filter", "filter + Enter");
}

#[test]
fn chinese_menu_path_text_is_not_a_search_term_and_no_match_explains_itself() {
    let mut h = harness(data_session(), Language::Zh);
    open_search(&mut h);
    type_text(&mut h, "排序和筛选");
    let dialog = dialog_rect(&h, "commandSearch");
    assert!(all_result_rows(&h, dialog).is_empty(), "the menu path text matches no command");
    assert!(dialog_has_text(&h, dialog, NO_MATCH_ZH), "no match says how to try another keyword");
    assert!(selected_rows(&h, dialog).is_empty(), "no result is highlighted");
    let before = guard(&h);
    press(&mut h, Key::Enter);
    h.run_steps(4);
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name.as_str()), Some("commandSearch"), "Enter on no match keeps the search open");
    assert_unchanged(&h, &before, "Enter on a path-only no-match query");

    clear_query(&mut h);
    type_text(&mut h, "Sort & Filter");
    let dialog = dialog_rect(&h, "commandSearch");
    assert!(all_result_rows(&h, dialog).is_empty(), "the English menu path matches no command either");
    assert!(dialog_has_text(&h, dialog, NO_MATCH_ZH), "no match keeps explaining in Chinese");
}

#[test]
fn changing_to_empty_or_no_match_drops_the_old_highlight_and_enter_runs_nothing() {
    let mut h = harness(filtered_session(), Language::Zh);
    open_search(&mut h);
    type_text(&mut h, "清除");
    let dialog = dialog_rect(&h, "commandSearch");
    assert!(all_result_rows(&h, dialog).len() >= 2, "清除 matches several commands");
    press(&mut h, Key::ArrowDown);
    let selected = selected_rows(&h, dialog);
    assert!(!selected.is_empty(), "ArrowDown highlights one row");
    let old_id = row_command(&h, &selected[0]).map(|c| c.id.to_string()).expect("the highlighted row is a command");

    clear_query(&mut h);
    let old_still_highlighted = selected_rows(&h, dialog).into_iter().any(|r| row_matches_id(&h, &r, &old_id));
    assert!(!old_still_highlighted, "emptying the query drops the old highlighted command");
    let before = guard(&h);
    press(&mut h, Key::Enter);
    h.run_steps(4);
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name.as_str()), Some("commandSearch"), "Enter on an empty query keeps the search open");
    assert_unchanged(&h, &before, "Enter on an empty query");
    assert!(!h.state().session.journal.iter().skip(before.journal.len()).any(|(id, _)| id == &old_id), "the old highlighted command did not run");

    type_text(&mut h, "zzzz");
    let dialog = dialog_rect(&h, "commandSearch");
    assert!(all_result_rows(&h, dialog).is_empty(), "the no-match query shows no old rows");
    assert!(dialog_has_text(&h, dialog, NO_MATCH_ZH), "the no-match hint appears");
    assert!(selected_rows(&h, dialog).is_empty(), "no old row stays highlighted after changing to no match");
    let before = guard(&h);
    press(&mut h, Key::Enter);
    h.run_steps(4);
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name.as_str()), Some("commandSearch"), "Enter on no match keeps the search open");
    assert_unchanged(&h, &before, "Enter after changing to a no-match query");
}

#[test]
fn ambiguous_clear_does_not_run_on_enter_but_explicit_arrow_and_click_do() {
    let mut h = harness(filtered_session(), Language::Zh);
    open_search(&mut h);
    type_text(&mut h, "清除");
    let dialog = dialog_rect(&h, "commandSearch");
    assert!(all_result_rows(&h, dialog).len() >= 2, "清除 is ambiguous");
    let before = guard(&h);
    press(&mut h, Key::Enter);
    h.run_steps(4);
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name.as_str()), Some("commandSearch"), "an ambiguous clear does not execute by default");
    assert_unchanged(&h, &before, "Enter on ambiguous 清除");

    press(&mut h, Key::ArrowDown);
    let selected = selected_rows(&h, dialog);
    assert_eq!(selected.len(), 1, "ArrowDown highlights one of the clear commands");
    let candidates: HashSet<String> = row_matching_commands(&h, &selected[0]).into_iter().map(|c| c.id.to_string()).collect();
    assert!(!candidates.is_empty(), "the highlighted row is a command: {:?}", selected[0].label);
    press(&mut h, Key::Enter);
    h.run_steps(4);
    assert!(h.state().dialog.is_none(), "confirming the explicitly highlighted clear row closes the search");
    let ran = h.state().session.journal.last().map(|(id, _)| id.clone()).unwrap_or_default();
    assert!(candidates.contains(&ran), "the highlighted clear command ran: journal {ran:?}, candidates {candidates:?}");

    open_search(&mut h);
    type_text(&mut h, "清除");
    let dialog = dialog_rect(&h, "commandSearch");
    let rows = all_result_rows(&h, dialog);
    let target = rows
        .iter()
        .find(|r| row_matches_id(&h, r, "data.clearFilter"))
        .unwrap_or_else(|| panic!("清除 shows Clear Filter: {:?}", rows.iter().map(|r| r.label.clone()).collect::<Vec<_>>()));
    let center = target.rect.center();
    click_at(&mut h, center);
    h.run_steps(4);
    assert!(h.state().dialog.is_none(), "clicking the Clear Filter row closes the search");
    assert_eq!(h.state().session.journal.last().map(|(id, _)| id.as_str()), Some("data.clearFilter"), "the clicked clear-filter command ran");
}

#[test]
fn clear_filter_alias_is_shown_and_needs_an_explicit_choice() {
    let mut h = harness(filtered_session(), Language::Zh);
    let before = guard(&h);
    open_search(&mut h);
    type_text(&mut h, "清除筛选");
    let dialog = dialog_rect(&h, "commandSearch");
    assert_first_row(&h, dialog, "data.clearFilter", Some("清除筛选"));
    press(&mut h, Key::Enter);
    h.run_steps(4);
    assert_eq!(
        h.state().dialog.as_ref().map(|d| d.name.as_str()),
        Some("commandSearch"),
        "a clear-class hit is not run by Enter even when its alias is the unique exact match"
    );
    assert_unchanged(&h, &before, "Enter on the clear-filter alias");
    let dialog = dialog_rect(&h, "commandSearch");
    let rows = all_result_rows(&h, dialog);
    let target = rows
        .iter()
        .find(|r| row_matches_id(&h, r, "data.clearFilter"))
        .unwrap_or_else(|| panic!("清除筛选 shows Clear Filter: {:?}", rows.iter().map(|r| r.text()).collect::<Vec<_>>()));
    let center = target.rect.center();
    click_at(&mut h, center);
    h.run_steps(4);
    assert!(h.state().dialog.is_none(), "clicking the alias row closes the search");
    assert_ran(&h, &before, "data.clearFilter", "清除筛选 + click");
    let doc = h.state().session.active().unwrap();
    let sheet = doc.wb.active().unwrap();
    let hidden: Vec<bool> = (1..=3).map(|row| sheet.is_row_hidden(row)).collect();
    assert_eq!(hidden, [false, false, false], "Clear Filter brings every filtered row back");
    assert!(sheet.autofilter.as_ref().is_some_and(|a| a.criteria.is_empty()), "the filter's criteria are cleared");
}

#[test]
fn disabled_undo_is_kept_with_its_reason_and_enter_runs_nothing() {
    let mut h = harness(new_session(), Language::Zh);
    open_search(&mut h);
    type_text(&mut h, "撤销");
    let dialog = dialog_rect(&h, "commandSearch");
    let rows = all_result_rows(&h, dialog);
    let row = rows
        .iter()
        .find(|r| row_matches_id(&h, r, "edit.undo"))
        .unwrap_or_else(|| panic!("the disabled Undo command is still listed: {:?}", rows.iter().map(|r| r.label.clone()).collect::<Vec<_>>()));
    assert!(row.disabled, "Undo is announced as disabled while the undo stack is empty");
    let command = command_by_id(&h, "edit.undo");
    let raw = command.disabled_reason.clone().expect("Undo has a real disabled reason");
    let language = h.state().ui.language;
    let translated = language.tr(&raw).to_string();
    let shown = row.text();
    let shows_raw = shown.to_lowercase().contains(&raw.to_lowercase());
    let shows_translated = translated != raw && shown.contains(&translated);
    let fallback = language.tr("当前不可用").to_string();
    let reason = disabled_reason_fragment(row, &command, language);
    let shows_specific_other = reason
        .as_deref()
        .is_some_and(|reason| reason != fallback.to_lowercase().as_str() && reason != "currently unavailable" && reason != "currentlyunavailable");
    assert!(
        shows_raw || shows_translated || shows_specific_other,
        "the disabled row shows a real reason, not just the generic fallback: {shown:?} (raw {raw:?}, translated {translated:?})"
    );
    let before = guard(&h);
    press(&mut h, Key::Enter);
    h.run_steps(4);
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name.as_str()), Some("commandSearch"), "Enter on the disabled hit does not close the search");
    assert_unchanged(&h, &before, "Enter on a disabled search hit");
}

fn assert_menu_command_is_safe(query: &str, id: &str, session: Session, dialogs: &[&str]) {
    let mut h = harness(session, Language::Zh);
    open_search(&mut h);
    type_text(&mut h, query);
    let dialog = dialog_rect(&h, "commandSearch");
    assert_first_row(&h, dialog, id, None);
    let mut expected = guard(&h);
    if id == "data.sort" {
        // Custom Sort from search deliberately journals exactly one intent --
        // ("data.sort", {"warnPartial": true}) -- which opens the Sort dialog
        // and sorts nothing yet. Fold just that entry into the expected guard
        // and let assert_unchanged verify every field (document, undo,
        // revision, ...). Every other command keeps the strict expectation.
        expected.journal.push(("data.sort".to_string(), json!({"warnPartial": true})));
    }
    press(&mut h, Key::Enter);
    h.run_steps(6);
    assert_unchanged(&h, &expected, &format!("{query} + Enter must not run {id} with empty params"));
    if id == "data.sort" {
        assert_eq!(
            h.state().dialog.as_ref().map(|d| d.name.as_str()),
            Some("sort"),
            "{query} + Enter opens the sort dialog, sorts nothing, and journals only the warnPartial intent"
        );
        return;
    }
    match h.state().dialog.as_ref().map(|d| d.name.as_str()) {
        Some("commandSearch") => {
            let dialog = dialog_rect(&h, "commandSearch");
            let rows = all_result_rows(&h, dialog);
            let row = rows.iter().find(|r| row_matches_id(&h, r, id)).unwrap_or_else(|| {
                panic!("{id} stays listed when it has no safe entry: {:?}", rows.iter().map(|r| r.label.clone()).collect::<Vec<_>>())
            });
            assert!(
                row.disabled || dialog_has_text(&h, dialog, "当前不可用") || dialog_has_text(&h, dialog, "Currently unavailable"),
                "{id} is marked unavailable when no safe menu entry exists: {:?}",
                row.label
            );
        }
        Some(name) if dialogs.contains(&name) => {
            assert_eq!(
                h.state().session.journal.last().map(|(id, _)| id.as_str()),
                expected.journal.last().map(|(id, _)| id.as_str()),
                "opening the dialog runs no command"
            );
        }
        other => panic!("{query} + Enter neither opened a safe dialog {dialogs:?} nor kept the unavailable search: {other:?}"),
    }
}

#[test]
fn sort_and_paste_special_never_run_empty_params_from_search() {
    assert_menu_command_is_safe("排序…", "data.sort", data_session(), &["sort"]);
    assert_menu_command_is_safe("选择性粘贴…", "edit.pasteSpecial", paste_session(), &["pasteSpecial"]);
}

#[test]
fn paste_values_has_no_executable_result_and_never_runs_plain_paste() {
    let mut h = harness(paste_session(), Language::Zh);
    open_search(&mut h);
    type_text(&mut h, "粘贴值");
    let dialog = dialog_rect(&h, "commandSearch");
    let rows = all_result_rows(&h, dialog);
    assert!(
        rows.iter().all(|r| r.disabled),
        "粘贴值 must not offer an executable row: {:?}",
        rows.iter().map(|r| r.label.clone()).collect::<Vec<_>>()
    );
    if rows.is_empty() {
        assert!(dialog_has_text(&h, dialog, NO_MATCH_ZH), "no result explains that no command matches 粘贴值");
    }
    let before = guard(&h);
    press(&mut h, Key::Enter);
    h.run_steps(4);
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name.as_str()), Some("commandSearch"), "Enter on 粘贴值 does not run anything");
    assert_unchanged(&h, &before, "Enter on 粘贴值");
    let c1 = h.state().session.active().unwrap().wb.active().unwrap().cell(cella_engine::core::CellRef::parse("C1").unwrap()).expect("C1 exists");
    assert_eq!(format!("{:?}", c1.value), "Number(10.0)", "plain paste did not touch C1");
}

#[test]
fn ime_enter_confirms_text_without_running_and_a_fresh_enter_runs_once() {
    let mut s = new_session();
    s.execute("selection.set", json!({"cell": "C3"})).unwrap();
    let mut h = harness(s, Language::Zh);
    open_search(&mut h);
    ime_preedit(&mut h, "dongjie");
    assert!(h.state().dialog.as_ref().is_some_and(|d| d.search.contains("dongjie")), "the preedit is in the search field");
    let before = guard(&h);
    h.input_mut().events.push(Event::Ime(ImeEvent::Commit("冻结窗格".into())));
    h.input_mut().events.extend([key_event(Key::Enter, true, Modifiers::NONE), key_event(Key::Enter, false, Modifiers::NONE)]);
    h.run_steps(5);
    let dialog = h.state().dialog.as_ref().expect("the search stays open after the IME confirms its text");
    assert_eq!(dialog.search, "冻结窗格", "the IME commit replaced the preedit");
    assert_unchanged(&h, &before, "the Enter that confirms IME composition");
    let rect = dialog_rect(&h, "commandSearch");
    assert_first_row(&h, rect, "view.freezePanes", None);
    let before = guard(&h);
    press(&mut h, Key::Enter);
    h.run_steps(4);
    assert!(h.state().dialog.is_none(), "a fresh Enter after the IME commit closes the search");
    assert_ran(&h, &before, "view.freezePanes", "Enter after IME commit");
}

#[test]
fn ime_escape_cancels_composition_before_closing_search_and_focus_returns_to_grid() {
    let mut s = new_session();
    s.execute("selection.set", json!({"cell": "C3"})).unwrap();
    let mut h = harness(s, Language::Zh);
    open_search(&mut h);
    ime_preedit(&mut h, "shai");
    let before = guard(&h);
    press(&mut h, Key::Escape);
    h.run_steps(3);
    assert_eq!(
        h.state().dialog.as_ref().map(|d| d.name.as_str()),
        Some("commandSearch"),
        "the first Escape leaves the IME composition, not the search"
    );
    assert_unchanged(&h, &before, "Escape while composing");
    ime_preedit(&mut h, "");
    press(&mut h, Key::Escape);
    h.run_steps(4);
    assert!(h.state().dialog.is_none(), "the next Escape closes the search");
    assert_eq!(h.state().session.active().unwrap().selection.active.a1(), "C3", "closing the search leaves the selection where it was");
    let grid = h.state().grid.rect.expect("the grid has drawn");
    let focused = h.ctx.memory(|m| m.focused()).expect("the grid takes the keyboard back after the search closes");
    let response = h.ctx.read_response(focused).expect("the focused widget has a rect");
    assert!((response.rect.center() - grid.center()).length() < 2.0, "focus returned to the grid: {:?} vs {:?}", response.rect, grid);
}

#[test]
fn arrow_page_home_end_move_the_highlight_and_keep_search_focused() {
    let mut h = harness(data_session(), Language::Zh);
    open_search(&mut h);
    type_text(&mut h, "a");
    let dialog = dialog_rect(&h, "commandSearch");
    let rows = all_result_rows(&h, dialog);
    assert!(rows.len() >= 5, "query 'a' has a navigable list, got {}", rows.len());
    assert_search_focused(&h);
    let before_navigation = guard(&h);

    press(&mut h, Key::ArrowDown);
    let first_selected = selected_rows(&h, dialog);
    assert_eq!(first_selected.len(), 1, "ArrowDown highlights one row");
    let first_label = first_selected[0].label.clone();
    assert_search_focused(&h);

    press(&mut h, Key::PageDown);
    let paged = selected_rows(&h, dialog);
    assert_eq!(paged.len(), 1, "PageDown keeps one row highlighted");
    assert_ne!(paged[0].label, first_label, "PageDown moved the highlight");
    assert_search_focused(&h);

    press_modifiers(&mut h, Modifiers::CTRL, Key::End);
    let rows = all_result_rows(&h, dialog);
    let last_label = rows.last().expect("results remain").label.clone();
    let end_selected = selected_rows(&h, dialog);
    assert_eq!(end_selected.first().map(|r| r.label.as_str()), Some(last_label.as_str()), "Ctrl+End highlights the last result");
    assert!(dialog.contains(end_selected[0].rect.center()), "Ctrl+End scrolls the highlighted result into view");
    assert_search_focused(&h);

    press_modifiers(&mut h, Modifiers::CTRL, Key::Home);
    let rows = all_result_rows(&h, dialog);
    let first_label = rows.first().expect("results remain").label.clone();
    let home_selected = selected_rows(&h, dialog);
    assert_eq!(home_selected.first().map(|r| r.label.as_str()), Some(first_label.as_str()), "Ctrl+Home highlights the first result");
    assert!(dialog.contains(home_selected[0].rect.center()), "Ctrl+Home scrolls the first result into view");
    assert_search_focused(&h);

    press(&mut h, Key::ArrowUp);
    assert_search_focused(&h);
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name.as_str()), Some("commandSearch"), "navigation never closes the search");
    assert_unchanged(&h, &before_navigation, "search navigation keys are consumed and never reach the grid");
}

fn run_entry(entry: Entry, language: Language) -> Vec<String> {
    let mut h = harness(data_session(), language);
    open_entry(&mut h, entry, language);
    type_text(&mut h, "筛选");
    let dialog = dialog_rect(&h, "commandSearch");
    let rows = all_result_rows(&h, dialog);
    let labels: Vec<String> = rows.iter().map(|r| r.text()).collect();
    assert_first_row(&h, dialog, "data.filter", None);
    let before = guard(&h);
    press(&mut h, Key::Enter);
    h.run_steps(4);
    assert!(h.state().dialog.is_none(), "the entry follows the same execution rule");
    assert_ran(&h, &before, "data.filter", "entry + 筛选 + Enter");
    labels
}

#[test]
fn title_bar_automation_and_keytips_open_the_same_catalog_and_execution() {
    let title_bar = run_entry(Entry::TitleBar, Language::Zh);
    let automation = run_entry(Entry::Automation, Language::Zh);
    let keytips = run_entry(Entry::Keytips, Language::Zh);
    assert_eq!(title_bar, automation, "the Automation palette shows the same results as the title bar");
    assert_eq!(title_bar, keytips, "keytips UC shows the same results as the title bar");
}

#[test]
fn title_bar_search_entry_is_text_when_wide_and_a_magnifier_when_narrow() {
    let label = search_entry_text(Language::Zh);
    if cfg!(target_os = "macos") {
        assert!(label.contains("⌘⇧P"), "the macOS entry carries its real shortcut: {label}");
    } else {
        assert!(!label.contains('⌘') && !label.contains("⇧P"), "a macOS-only shortcut is not faked on this platform: {label}");
    }
    // egui_kittest wraps the app Ui in a central panel with its own outer margins. Measure that
    // wrapper's cost instead of assuming a number: at 1440 screen the app gets its real title-bar
    // width, and the same measured difference is used to hit exactly 1200 and 1199 available px.
    let (wide, wide_app_width) = harness_with_app_width(new_session(), Language::Zh, vec2(1440.0, 900.0));
    let wide_rect = wide.get_by_role_and_label(Role::Button, &label).rect();
    let wrapper_width = wide.ctx.content_rect().width() - wide_app_width;
    assert!(wrapper_width >= 0.0, "measured wrapper width: {wrapper_width}");
    assert!(wide_app_width >= 1200.0, "the 1440 sample must give the title bar at least 1200 px: {wide_app_width}");
    let (narrow, narrow_app_width) = harness_with_app_width(new_session(), Language::Zh, vec2(640.0, 420.0));
    assert!(narrow_app_width < 1200.0, "the 640 sample must give the title bar under 1200 px: {narrow_app_width}");
    let narrow_rect = narrow.get_by_role_and_label(Role::Button, &label).rect();
    assert!(
        wide_rect.width() > narrow_rect.width() + 20.0,
        "the wide title bar shows the labelled entry ({:?}) and the narrow one its magnifier ({:?})",
        wide_rect,
        narrow_rect
    );
    assert!(narrow_rect.width() <= 40.0, "the narrow entry is the compact magnifier: {:?}", narrow_rect);

    let (at_1200, at_1200_width) = harness_with_app_width(new_session(), Language::Zh, vec2(1200.0 + wrapper_width, 800.0));
    assert!((at_1200_width - 1200.0).abs() < 0.01, "the 1200 boundary sample's measured app width must be 1200: {at_1200_width}");
    let at_1200_rect = at_1200.get_by_role_and_label(Role::Button, &label).rect();
    assert!(
        at_1200_rect.width() > narrow_rect.width() + 20.0,
        "at exactly 1200 available px the title bar shows the labelled entry: {:?}",
        at_1200_rect
    );

    let (at_1199, at_1199_width) = harness_with_app_width(new_session(), Language::Zh, vec2(1199.0 + wrapper_width, 800.0));
    assert!((at_1199_width - 1199.0).abs() < 0.01, "the 1199 boundary sample's measured app width must be 1199: {at_1199_width}");
    let at_1199_rect = at_1199.get_by_role_and_label(Role::Button, &label).rect();
    assert!(at_1199_rect.width() <= 40.0, "at 1199 available px the title bar shows the magnifier: {:?}", at_1199_rect);
}

#[test]
fn search_window_fits_below_the_title_bar_at_640x420_and_scrolls_at_100_percent() {
    for language in [Language::Zh, Language::En] {
        let mut h = harness_with(new_session(), language, vec2(640.0, 420.0));
        let ribbon_label = language.tr("Paste").to_string();
        let height = title_bar_height(&mut h, &ribbon_label);
        assert!(height > 0.0, "{language:?}: the title bar sits above the ribbon");
        let screen = h.ctx.content_rect();
        let title_bar_bottom = screen.top() + height;
        open_entry(&mut h, Entry::TitleBar, language);
        let dialog = dialog_rect(&h, "commandSearch");
        assert!(
            dialog.top() >= title_bar_bottom + 8.0 - 0.75,
            "{language:?}: search top {:?} must clear title bar bottom {title_bar_bottom}+8",
            dialog
        );
        assert!(dialog.left() >= screen.left() + 8.0 - 0.75, "{language:?}: search left {:?} inside the 8px margin", dialog);
        assert!(dialog.right() <= screen.right() - 8.0 + 0.75, "{language:?}: search right {:?} inside the 8px margin", dialog);
        assert!(dialog.bottom() <= screen.bottom() - 8.0 + 0.75, "{language:?}: search bottom {:?} inside the 8px margin", dialog);
        assert!(screen.contains_rect(dialog), "{language:?}: the search window fits the screen: {dialog:?} in {screen:?}");

        type_text(&mut h, "a");
        let after_typing = dialog_rect(&h, "commandSearch");
        assert!(after_typing.top() >= title_bar_bottom + 8.0 - 0.75, "{language:?}: typing keeps the window below the title bar");
        assert!(after_typing.bottom() <= screen.bottom() - 8.0 + 0.75, "{language:?}: typing keeps the window inside the screen");

        let before_scroll = visible_rows(&h, after_typing);
        assert!(!before_scroll.is_empty(), "{language:?}: query 'a' lists results");
        let before_first = before_scroll[0].label.clone();
        let before_top = before_scroll[0].rect.top();
        wheel_at(&mut h, before_scroll[0].rect.center(), -3.0);
        let after_scroll = visible_rows(&h, after_typing);
        assert!(!after_scroll.is_empty(), "{language:?}: the list still shows results after scrolling");
        assert!(
            after_scroll[0].label != before_first || after_scroll[0].rect.top() < before_top - 5.0,
            "{language:?}: the result list scrolls inside the window (before {before_first:?}@{before_top}, after {:?}@{})",
            after_scroll[0].label,
            after_scroll[0].rect.top()
        );
        let after = dialog_rect(&h, "commandSearch");
        assert!(after.top() >= title_bar_bottom + 8.0 - 0.75, "{language:?}: scrolling does not lift the search over the title bar");
        assert!(after.bottom() <= screen.bottom() - 8.0 + 0.75, "{language:?}: scrolling does not push the search off screen");
        let input = search_field_rect(&h, after);
        assert!(after.contains(input.center()), "{language:?}: the search field stays in the window after scrolling");
        assert!(after.left() >= screen.left() + 8.0 - 0.75, "{language:?}: scrolling keeps the left margin");
        assert!(after.right() <= screen.right() - 8.0 + 0.75, "{language:?}: scrolling keeps the right margin");
    }
}

#[test]
fn chinese_ui_still_finds_english_labels_with_spaces_and_deduplicates() {
    let mut h = harness(data_session(), Language::Zh);
    open_search(&mut h);

    // The registry label is "Format Cells…": this query has a space and is a substring of neither
    // the ID (home.formatCells) nor any Chinese name.
    type_text(&mut h, "Format Cells");
    let dialog = dialog_rect(&h, "commandSearch");
    assert_first_row(&h, dialog, "home.formatCells", None);
    let rows = all_result_rows(&h, dialog);
    assert_eq!(
        rows.iter().filter(|r| row_matches_id(&h, r, "home.formatCells")).count(),
        1,
        "the English label with a space finds the command once: {:?}",
        rows.iter().map(|r| r.text()).collect::<Vec<_>>()
    );
    assert!(
        rows.iter().any(|r| row_matches_id(&h, r, "home.formatCells") && r.label.trim_start().starts_with("设置单元格格式")),
        "the Chinese UI shows the translated action name: {:?}",
        rows.iter().map(|r| r.text()).collect::<Vec<_>>()
    );

    // "cells" is a substring of both the English label and the command ID; it still yields one row.
    clear_query(&mut h);
    type_text(&mut h, "cells");
    let dialog = dialog_rect(&h, "commandSearch");
    let rows = all_result_rows(&h, dialog);
    assert_eq!(
        rows.iter().filter(|r| row_matches_id(&h, r, "home.formatCells")).count(),
        1,
        "a query matching both the label and the ID deduplicates the command: {:?}",
        rows.iter().map(|r| r.text()).collect::<Vec<_>>()
    );

    // The translated name remains searchable in the Chinese UI as well.
    clear_query(&mut h);
    type_text(&mut h, "设置单元格格式");
    let dialog = dialog_rect(&h, "commandSearch");
    assert_first_row(&h, dialog, "home.formatCells", None);
    let rows = all_result_rows(&h, dialog);
    assert_eq!(
        rows.iter().filter(|r| row_matches_id(&h, r, "home.formatCells")).count(),
        1,
        "the translated name finds the command once: {:?}",
        rows.iter().map(|r| r.text()).collect::<Vec<_>>()
    );
}

#[test]
fn reply_search_result_is_found_but_cannot_append_an_empty_reply() {
    let cell = cella_engine::core::CellRef::parse("A1").expect("A1");
    for query in ["回复", "Reply"] {
        for click in [false, true] {
            let mut s = new_session();
            s.execute("review.newComment", json!({"cell": "A1", "text": "Existing synthetic comment", "author": "Ann"})).unwrap();
            s.execute("selection.set", json!({"cell": "A1"})).unwrap();
            let mut h = harness(s, Language::Zh);
            open_search(&mut h);
            type_text(&mut h, query);
            let dialog = dialog_rect(&h, "commandSearch");
            let rows = all_result_rows(&h, dialog);
            let target = rows
                .iter()
                .find(|r| row_matches_id(&h, r, "review.replyComment"))
                .unwrap_or_else(|| panic!("query {query:?} must find Reply: {:?}", rows.iter().map(|r| r.text()).collect::<Vec<_>>()));
            let before = guard(&h);
            let comment_before = comment_at(&h, cell);
            assert!(comment_before.is_some(), "the synthetic comment on A1 exists");
            if click {
                let center = target.rect.center();
                click_at(&mut h, center);
            } else {
                press(&mut h, Key::Enter);
            }
            h.run_steps(6);
            assert_eq!(comment_at(&h, cell), comment_before, "{query:?} + {} must not append an empty reply", if click { "click" } else { "Enter" });
            assert_unchanged(&h, &before, if click { "click on the Reply search hit" } else { "Enter on the Reply search hit" });
        }
    }
}

#[test]
fn clear_contents_and_clear_all_need_an_explicit_choice_even_for_ids() {
    let cells = [
        cella_engine::core::CellRef::parse("B2").expect("B2"),
        cella_engine::core::CellRef::parse("C2").expect("C2"),
        cella_engine::core::CellRef::parse("B3").expect("B3"),
        cella_engine::core::CellRef::parse("C3").expect("C3"),
    ];
    let values = json!([[7, "keep"], [8, "hold"]]);
    let snapshot = |h: &Harness| -> Vec<(String, cella_engine::core::Value)> {
        let sheet = h.state().session.active().expect("workbook").wb.active().expect("sheet");
        cells.iter().map(|&cell| (cell.a1(), sheet.value(cell))).collect()
    };
    let observed = |h: &Harness| -> String {
        let session = &h.state().session;
        let doc = session.active().expect("workbook");
        let sheet = doc.wb.active().expect("sheet");
        let values: Vec<String> = cells.iter().map(|&cell| format!("{}={:?}", cell.a1(), sheet.value(cell))).collect();
        let journal: Vec<&str> = session.journal.iter().map(|(id, _)| id.as_str()).collect();
        format!("values [{}], journal {journal:?}, undo {}, redo {}", values.join(", "), doc.undo.len(), doc.redo.len())
    };
    let clear_contents_zh = Language::Zh.tr("Clear Contents");
    let clear_all_zh = Language::Zh.tr("Clear All");
    let cases = [
        ("edit.clearContents", clear_contents_zh, true),
        ("edit.clearContents", "Clear Contents", false),
        ("edit.clearContents", "edit.clearContents", false),
        ("edit.clearAll", clear_all_zh, false),
        ("edit.clearAll", "Clear All", true),
        ("edit.clearAll", "edit.clearAll", true),
    ];
    for (id, query, click) in cases {
        let mut session = new_session();
        session.execute("range.setValues", json!({"range": "B2", "values": values.clone()})).unwrap();
        session.execute("selection.set", json!({"range": "B2:C3"})).unwrap();
        let mut h = harness(session, Language::Zh);
        let initial = snapshot(&h);
        assert_eq!(initial.len(), 4, "{query:?}: setup covers four selected cells: {}", observed(&h));
        assert!(initial.iter().all(|(_, value)| !value.is_empty()), "{query:?}: setup has non-empty selected values: {}", observed(&h));
        open_search(&mut h);
        type_text(&mut h, query);
        let dialog = dialog_rect(&h, "commandSearch");
        let rows = all_result_rows(&h, dialog);
        assert!(rows.iter().any(|r| row_matches_id(&h, r, id)), "{query:?} must list {id}: {:?}", rows.iter().map(|r| r.text()).collect::<Vec<_>>());
        let before = guard(&h);
        let before_undo = h.state().session.active().unwrap().undo.len();
        let before_redo = h.state().session.active().unwrap().redo.len();

        press(&mut h, Key::Enter);
        h.run_steps(6);
        let after_bare_enter = snapshot(&h);
        for ((cell, value), (_, want)) in after_bare_enter.iter().zip(initial.iter()) {
            assert_eq!(value, want, "bare Enter on {query:?} ({id}) must leave {cell} exactly unchanged, got {value:?}; {}", observed(&h));
        }
        assert_eq!(after_bare_enter.len(), initial.len(), "bare Enter on {query:?} ({id}) changed the selected-cell set: {}", observed(&h));
        assert_unchanged(&h, &before, &format!("bare Enter on {query:?} ({id}); observed {}", observed(&h)));
        assert_eq!(
            h.state().dialog.as_ref().map(|d| d.name.as_str()),
            Some("commandSearch"),
            "bare Enter on {query:?} ({id}) must not close the search; observed {}",
            observed(&h)
        );

        let dialog = dialog_rect(&h, "commandSearch");
        if click {
            let rows = all_result_rows(&h, dialog);
            let target = rows.iter().find(|r| row_matches_id(&h, r, id)).unwrap_or_else(|| {
                panic!("{query:?} lost its {id} row: {:?}; observed {}", rows.iter().map(|r| r.text()).collect::<Vec<_>>(), observed(&h))
            });
            let center = target.rect.center();
            click_at(&mut h, center);
        } else {
            press(&mut h, Key::ArrowDown);
            let selected = selected_rows(&h, dialog);
            assert_eq!(selected.len(), 1, "{query:?}: ArrowDown highlights one row; observed {}", observed(&h));
            assert!(
                row_matches_id(&h, &selected[0], id),
                "{query:?}: ArrowDown highlights {id}: {:?}; observed {}",
                selected[0].text(),
                observed(&h)
            );
            press(&mut h, Key::Enter);
        }
        h.run_steps(6);
        let after_clear = snapshot(&h);
        for (cell, value) in &after_clear {
            assert!(value.is_empty(), "{query:?}: explicit choice must clear {cell} completely, got {value:?}; {}", observed(&h));
        }
        assert_ran(&h, &before, id, &format!("explicit choice on {query:?} ({id}); observed {}", observed(&h)));
        assert!(h.state().dialog.is_none(), "{query:?}: explicit choice closes the search; observed {}", observed(&h));
        assert_eq!(
            h.state().session.active().unwrap().undo.len(),
            before_undo + 1,
            "{query:?}: the clear records one undo step; observed {}",
            observed(&h)
        );
        assert_eq!(h.state().session.active().unwrap().redo.len(), 0, "{query:?}: the new clear clears redo history; observed {}", observed(&h));

        h.state_mut().session.execute("edit.undo", json!({})).expect("one undo reverts the clear");
        let after_undo_values = snapshot(&h);
        for ((cell, value), (_, want)) in after_undo_values.iter().zip(initial.iter()) {
            assert_eq!(value, want, "{query:?}: one undo must restore {cell} exactly to {want:?}, got {value:?}; {}", observed(&h));
        }
        assert_eq!(after_undo_values.len(), initial.len(), "{query:?}: one undo changed the selected-cell set; {}", observed(&h));
        let after_undo = h.state().session.active().unwrap();
        assert_eq!(after_undo.undo.len(), before_undo, "{query:?}: one undo consumes the clear step; observed {}", observed(&h));
        assert_eq!(after_undo.redo.len(), before_redo + 1, "{query:?}: the undone clear is one redo step; observed {}", observed(&h));
    }
}
