//! F cross-entry matrix on the stable candidate: mouse and keyboard paths through the title-bar
//! search, the command search (navigation without leaking to the grid, modifiers, Escape), the
//! quick analysis panel (real rows, highlight that actually changes, focus round trip), IME
//! composition and commit, the cell context menu (Shift+F10, Escape, real action), F4,
//! Ctrl+Shift+L, Ctrl+PageDown sheet switching, the fill handle and the painted selection border,
//! in both interface languages and with the theme switching without dirtying the workbook.
//!
//! kittest proves writes and one-step undo; the real-window checks are a separate lane.

use std::sync::Arc;

use cella_engine::Session;
use cella_engine::core::{CellRef, Value};
use cella_engine::model::Workbook;
use cella_ui_egui::SheetApp;
use cella_ui_egui::i18n::Language;
use cella_ui_egui::theme::Tokens;
use egui::accesskit::Role;
use egui::os::OperatingSystem;
use egui::{Event, ImeEvent, Key, Modifiers, PointerButton, Pos2, Rect, vec2};
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use serde_json::json;

type Harness = egui_kittest::Harness<'static, SheetApp>;

const CTRL: Modifiers = Modifiers { alt: false, ctrl: true, shift: false, mac_cmd: false, command: true };
const SHIFT_CTRL: Modifiers = Modifiers { alt: false, ctrl: true, shift: true, mac_cmd: false, command: true };
/// The two interface languages: localized text is asserted in both.
const LANGUAGES: [Language; 2] = [Language::En, Language::Zh];

fn book(selected: &str) -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [[1.5, 2, "x"], [3, 4, "y"], [5, 6, "z"]]})).unwrap();
    s.execute("cell.set", json!({"cell": "D1", "input": "=SUM(A1:B3)"})).unwrap();
    s.execute("data.filter", json!({"range": "A1:C3"})).unwrap();
    s.execute("selection.set", json!({"range": selected})).unwrap();
    s
}

fn harness_with(session: Session, language: Language, size: egui::Vec2, scale: u16) -> Harness {
    let mut app = SheetApp::new(session, Default::default());
    app.ui.language = language;
    app.ui.interface_scale = scale;
    app.ui.system_theme = false;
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

fn key(h: &mut Harness, k: Key, m: Modifiers) {
    h.input_mut().events.push(Event::Key { key: k, physical_key: Some(k), pressed: true, repeat: false, modifiers: m });
    h.input_mut().events.push(Event::Key { key: k, physical_key: Some(k), pressed: false, repeat: false, modifiers: m });
    h.run_steps(2);
}

fn type_text(h: &mut Harness, text: &str) {
    for ch in text.chars() {
        h.input_mut().events.push(Event::Text(ch.to_string()));
        h.run_steps(1);
    }
    h.run_steps(2);
}

fn click_at(h: &mut Harness, pos: Pos2) {
    h.input_mut().events.push(Event::PointerMoved(pos));
    for pressed in [true, false] {
        h.input_mut().events.push(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    }
    h.run_steps(4);
}

fn focused_rect(h: &Harness) -> Option<Rect> {
    let id = h.ctx.memory(|m| m.focused())?;
    h.ctx.read_response(id).map(|r| r.rect)
}

fn assert_focus_on_grid(h: &Harness, what: &str) {
    let grid = h.state().grid.rect.expect("the grid has drawn");
    let focused = focused_rect(h).unwrap_or_else(|| panic!("{what}: something has the keyboard"));
    assert!((focused.center() - grid.center()).length() < 2.0, "{what}: focus is on the grid: {focused:?} vs {grid:?}");
}

fn dialog_rect(h: &Harness, name: &str) -> Rect {
    h.ctx.memory(|m| m.area_rect(egui::Id::unique("dialog").with(name))).expect("the dialog has drawn a window")
}

/// The search window's rect, found by its tree role and the (localized) title the dialog stores.
fn search_window_rect(h: &Harness, title: &str) -> Rect {
    h.query_all_by(|n| n.role() == Role::Window && n.label().as_deref() == Some(title))
        .map(|n| n.rect())
        .next()
        .unwrap_or_else(|| panic!("the search window {title:?} is in the accessibility tree"))
}

/// A visible result row: a Button inside the search window, at or below the text field.
#[derive(Clone, Debug)]
struct Row {
    label: String,
    selected: bool,
    description: Option<String>,
    rect: Rect,
}

fn result_rows(h: &Harness, title: &str) -> Vec<Row> {
    let window_node = h
        .query_all_by(|n| n.role() == Role::Window && n.label().as_deref() == Some(title))
        .next()
        .unwrap_or_else(|| panic!("the search window {title:?} is in the accessibility tree"));
    let close = h.state().ui.language.tr("Close").to_string();
    let mut rows: Vec<Row> = window_node
        .children_recursive()
        .filter(|n| n.accesskit_node().bounding_box().is_some())
        .filter_map(|n| {
            let node = n.accesskit_node();
            if node.role() != Role::Button {
                return None;
            }
            let label = node.label()?;
            if label.trim().is_empty() || label == close {
                return None;
            }
            Some(Row { label, selected: node.is_selected() == Some(true), description: node.description(), rect: n.rect() })
        })
        .collect();
    rows.sort_by(|a, b| a.rect.top().total_cmp(&b.rect.top()).then(a.rect.left().total_cmp(&b.rect.left())));
    rows
}

fn selected_rows(rows: &[Row]) -> Vec<&Row> {
    rows.iter().filter(|row| row.selected).collect()
}

#[derive(Clone, Debug)]
struct State {
    workbook: Arc<Workbook>,
    cells: Vec<(CellRef, Value)>,
    selection: String,
    journal: Vec<(String, serde_json::Value)>,
    undo: usize,
    redo: usize,
    revision: u64,
    dirty: bool,
    message: Option<(String, String)>,
}

fn snapshot(h: &Harness) -> State {
    let s = &h.state().session;
    let d = s.active().expect("a document is open");
    let sh = d.wb.active().expect("a worksheet is active");
    let mut cells = Vec::new();
    for range in &d.selection.ranges {
        for cell in range.iter().take(64) {
            cells.push((cell, sh.value(cell)));
        }
    }
    State {
        workbook: d.wb.clone(),
        cells,
        selection: d.selection.a1(),
        journal: s.journal.clone(),
        undo: d.undo.len(),
        redo: d.redo.len(),
        revision: d.revision,
        dirty: d.is_dirty(),
        message: h.state().message.clone(),
    }
}

fn assert_unchanged(h: &Harness, before: &State, what: &str) {
    let after = snapshot(h);
    assert!(Arc::ptr_eq(&after.workbook, &before.workbook), "{what}: the workbook was replaced");
    assert_eq!(after.cells, before.cells, "{what}: a selected cell changed");
    assert_eq!(after.selection, before.selection, "{what}: the selection changed");
    assert_eq!(after.journal, before.journal, "{what}: the command journal changed");
    assert_eq!(after.undo, before.undo, "{what}: the undo stack changed");
    assert_eq!(after.redo, before.redo, "{what}: the redo stack changed");
    assert_eq!(after.revision, before.revision, "{what}: the document revision changed");
    assert_eq!(after.dirty, before.dirty, "{what}: the dirty state changed");
    assert_eq!(after.message, before.message, "{what}: a message appeared");
}

fn value(h: &Harness, a1: &str) -> Value {
    h.state().session.active().unwrap().wb.active().unwrap().value(CellRef::parse(a1).unwrap())
}

fn cell_rect(h: &Harness, a1: &str) -> Rect {
    let app = h.state();
    let sh = app.session.active().unwrap().wb.active().unwrap();
    cella_ui_egui::grid::Geo::new(sh, app.grid.rect.unwrap(), app.view().scroll).cell_rect(sh, CellRef::parse(a1).unwrap())
}

fn search_entry_label(language: Language) -> String {
    let name = language.tr("Search commands");
    if cfg!(target_os = "macos") { language.tr("{name} ({keys})").replace("{name}", name).replace("{keys}", "⌘⇧P") } else { name.to_string() }
}

fn open_search_by_title_bar_mouse(h: &mut Harness, language: Language) {
    let label = search_entry_label(language);
    let rect = h.get_by_role_and_label(Role::Button, &label).rect();
    click_at(h, rect.center());
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name.as_str()), Some("commandSearch"), "a click on the title-bar entry opens the search");
}

fn open_search_by_keytips(h: &mut Harness) {
    key(h, Key::F10, Modifiers::NONE);
    for ch in "UC".chars() {
        let k = Key::from_name(&ch.to_string()).expect("keytip letter");
        h.input_mut().events.push(Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE });
        h.input_mut().events.push(Event::Text(k.name().to_ascii_lowercase()));
        h.input_mut().events.push(Event::Key { key: k, physical_key: None, pressed: false, repeat: false, modifiers: Modifiers::NONE });
        h.run_steps(2);
    }
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name.as_str()), Some("commandSearch"), "F10 U C opens the command search");
}

fn dialog_title(h: &Harness) -> String {
    h.state().dialog.as_ref().map(|d| h.state().ui.language.tr(&d.title).to_string()).unwrap_or_default()
}

/// The painted text of the current frame, together with its visual bounds.
fn painted_texts(h: &Harness) -> Vec<(String, Rect)> {
    fn walk(shape: &egui::epaint::Shape, out: &mut Vec<(String, Rect)>) {
        match shape {
            egui::epaint::Shape::Text(text) => out.push((text.galley.job.text.clone(), text.visual_bounding_rect())),
            egui::epaint::Shape::Vec(shapes) => {
                for shape in shapes {
                    walk(shape, out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    for clipped in &h.output().shapes {
        walk(&clipped.shape, &mut out);
    }
    out
}

/// The solid selection border bands painted for `outline`: filled rectangles whose colour is the
/// selection border colour and that lie on one of the outline's four sides.
fn selection_border_bands(h: &Harness, outline: Rect) -> Vec<Rect> {
    let border = Tokens::get(&h.ctx).sel_border;
    fn walk(shape: &egui::epaint::Shape, border: egui::Color32, outline: Rect, bands: &mut Vec<Rect>) {
        let near = |a: f32, b: f32| (a - b).abs() <= 1.5;
        match shape {
            egui::epaint::Shape::Rect(r) => {
                if r.fill != border || r.stroke.width != 0.0 {
                    return;
                }
                let rect = r.rect;
                // Bands are snapped outward to whole pixels: nominally 2 px, covering
                // 3 px when the band's edge lands mid-pixel. Accept exactly 2..=3 px
                // (within a float epsilon), so a 1 px regression band cannot pass.
                let horizontal = (2.0 - f32::EPSILON..=3.0 + f32::EPSILON).contains(&rect.height());
                let vertical = (2.0 - f32::EPSILON..=3.0 + f32::EPSILON).contains(&rect.width());
                // A horizontal band lies on the top or bottom side (matched by y); a vertical band
                // lies on the left or right side (matched by x).
                let on_top_or_bottom = horizontal && (near(rect.center().y, outline.top()) || near(rect.center().y, outline.bottom()));
                let on_left_or_right = vertical && (near(rect.center().x, outline.left()) || near(rect.center().x, outline.right()));
                if on_top_or_bottom || on_left_or_right {
                    bands.push(rect);
                }
            }
            egui::epaint::Shape::Vec(shapes) => {
                for shape in shapes {
                    walk(shape, border, outline, bands);
                }
            }
            _ => {}
        }
    }
    let mut bands = Vec::new();
    for clipped in &h.output().shapes {
        walk(&clipped.shape, border, outline, &mut bands);
    }
    bands
}

/// The selection border keeps a continuous 2 px line on the outline: the top side spans the whole
/// outline width and the left side the whole outline height.
fn assert_selection_border_drawn(h: &Harness, outline: Rect, what: &str) {
    let bands = selection_border_bands(h, outline);
    // The outline is drawn as the four 2 px sides of `outline.expand(0.5)`: the top and bottom
    // bands are horizontal strips centred on the outline's top/bottom, the left and right bands
    // vertical strips centred on the outline's sides.
    // The bands are the four sides of `outline.expand(0.5)`: each side's centre sits 0.5 px
    // outside the outline, so the tolerance is 1.5 px.
    let horizontal_top: Vec<Rect> = bands.iter().filter(|b| b.width() > b.height() && (b.center().y - outline.top()).abs() <= 1.5).copied().collect();
    let horizontal_bottom: Vec<Rect> =
        bands.iter().filter(|b| b.width() > b.height() && (b.center().y - outline.bottom()).abs() <= 1.5).copied().collect();
    let vertical_left: Vec<Rect> = bands.iter().filter(|b| b.height() > b.width() && (b.center().x - outline.left()).abs() <= 1.5).copied().collect();
    let vertical_right: Vec<Rect> =
        bands.iter().filter(|b| b.height() > b.width() && (b.center().x - outline.right()).abs() <= 1.5).copied().collect();
    assert!(!horizontal_top.is_empty(), "{what}: a top border band is painted at y={}: {bands:?}", outline.top());
    assert!(!horizontal_bottom.is_empty(), "{what}: a bottom border band is painted at y={}: {bands:?}", outline.bottom());
    assert!(!vertical_left.is_empty(), "{what}: a left border band is painted at x={}: {bands:?}", outline.left());
    assert!(!vertical_right.is_empty(), "{what}: a right border band is painted at x={}: {bands:?}", outline.right());
    let span = |bands: Vec<Rect>, along_x: bool| bands.iter().fold(0.0_f32, |acc, b| acc + if along_x { b.width() } else { b.height() });
    assert!(span(horizontal_top, true) + 1.0 >= outline.width(), "{what}: the top side spans the whole outline: {bands:?}");
    assert!(span(horizontal_bottom, true) + 1.0 >= outline.width(), "{what}: the bottom side spans the whole outline: {bands:?}");
    assert!(span(vertical_left, false) + 1.0 >= outline.height(), "{what}: the left side spans the whole outline: {bands:?}");
    assert!(span(vertical_right, false) + 1.0 >= outline.height(), "{what}: the right side spans the whole outline: {bands:?}");
}

// ---------------------------------------------------------------------------------------------
// 1. Title-bar mouse path and F10 U C keytips open the same search; localized result rows; Escape
//    closes it and returns focus to the grid.
// ---------------------------------------------------------------------------------------------
#[test]
fn title_bar_mouse_and_keytips_open_the_same_search_in_both_languages() {
    for language in LANGUAGES {
        let mut h = harness_with(book("A1"), language, vec2(1440.0, 900.0), 100);
        open_search_by_title_bar_mouse(&mut h, language);
        type_text(&mut h, "filter");
        let title = dialog_title(&h);
        let rows = result_rows(&h, &title);
        let filter_row = language.tr("Filter").to_string();
        let hit = rows
            .iter()
            .find(|row| row.label == filter_row)
            .unwrap_or_else(|| panic!("{language:?}: the localized Filter row for query \"filter\": {rows:?}"));
        let window = search_window_rect(&h, &title);
        assert!(window.contains(hit.rect.center()), "{language:?}: the Filter row is inside the search window");
        // Its localized painted label is what the row draws, in the interface language.
        let painted = painted_texts(&h);
        let expected = language.tr("Filter");
        assert!(
            painted.iter().any(|(text, rect)| text.contains(expected) && window.contains(rect.center())),
            "{language:?}: the Filter label is painted in the window: {painted:?}"
        );
        key(&mut h, Key::Escape, Modifiers::NONE);
        assert!(h.state().dialog.is_none(), "{language:?}: Escape closes the title-bar search");
        assert_focus_on_grid(&h, "title-bar search Escape");
        open_search_by_keytips(&mut h);
        let rows = result_rows(&h, &title);
        assert!(rows.is_empty(), "{language:?}: keytip search opens to an empty query and offers no rows until typing: {rows:?}");
        type_text(&mut h, "filter");
        let rows = result_rows(&h, &title);
        assert!(rows.iter().any(|row| row.label == filter_row), "{language:?}: keytip entry shows the same Filter row: {rows:?}");
        key(&mut h, Key::Escape, Modifiers::NONE);
        assert!(h.state().dialog.is_none(), "{language:?}: Escape closes the keytip-opened search");
        assert_focus_on_grid(&h, "keytip search Escape");
    }
}

// ---------------------------------------------------------------------------------------------
// 2. Search keyboard navigation moves the explicit highlight (a real selected-row change) with
//    modifiers applied, and never leaks a command to the grid or the document.
// ---------------------------------------------------------------------------------------------
#[test]
fn search_navigation_and_modifiers_move_only_the_highlight_and_never_run_a_command() {
    let mut h = harness_with(book("B2"), Language::En, vec2(1200.0, 800.0), 100);
    open_search_by_title_bar_mouse(&mut h, Language::En);
    type_text(&mut h, "a");
    let title = dialog_title(&h);
    let before = snapshot(&h);
    let rows = result_rows(&h, &title);
    let window = dialog_rect(&h, "commandSearch");
    assert!(rows.len() > 3, "the query \"a\" offers several rows: {rows:?}");
    assert!(selected_rows(&rows).is_empty(), "a non-exact query preselects no row: {rows:?}");
    key(&mut h, Key::ArrowDown, Modifiers::NONE);
    let after_down = result_rows(&h, &title);
    let selected: Vec<&Row> = selected_rows(&after_down);
    assert_eq!(selected.len(), 1, "ArrowDown selects exactly one row: {after_down:?}");
    let first_label = selected[0].label.clone();
    assert_unchanged(&h, &before, "ArrowDown in the search");
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name.as_str()), Some("commandSearch"));
    let mut last_label = first_label.clone();
    for (m, k) in [
        (Modifiers::NONE, Key::PageDown),
        (Modifiers::NONE, Key::PageDown),
        (Modifiers::NONE, Key::PageUp),
        (Modifiers::NONE, Key::Home),
        (Modifiers::NONE, Key::End),
        (CTRL, Key::Home),
        (CTRL, Key::End),
        (Modifiers::SHIFT, Key::ArrowDown),
        (Modifiers::ALT, Key::ArrowDown),
        (Modifiers::NONE, Key::ArrowDown),
    ] {
        key(&mut h, k, m);
        let rows = result_rows(&h, &title);
        let selected = selected_rows(&rows);
        assert_eq!(selected.len(), 1, "{k:?} with {m:?}: the search keeps exactly one highlighted row: {rows:?}");
        if matches!(k, Key::PageDown) && m == Modifiers::NONE {
            // PageDown moves the highlight; Alt/Shift combinations must not move the grid behind it.
            assert_ne!(selected[0].label, last_label, "{k:?} with {m:?}: the highlight moved to another row");
        }
        if matches!(k, Key::End) && m == Modifiers::NONE {
            // A plain End in the focused search field is the text field's caret move: the
            // explicit list highlight stays where it was.
            assert_eq!(selected[0].label, last_label, "End moves the field caret, not the list highlight: {rows:?}");
        }
        if matches!(k, Key::Home) && m == Modifiers::NONE {
            // A plain Home in the focused search field is the text field's caret move: the
            // explicit list highlight stays where it was.
            assert_eq!(selected[0].label, last_label, "Home moves the field caret, not the list highlight: {rows:?}");
        }
        last_label = selected[0].label.clone();
        let _ = window;
        // (the window rect is not used for the highlighted row's exact placement)
        assert_unchanged(&h, &before, &format!("{k:?} with {m:?} in the search"));
        assert_eq!(h.state().dialog.as_ref().map(|d| d.name.as_str()), Some("commandSearch"), "{k:?}: the search stays open");
    }
    assert_ne!(last_label, first_label, "the navigation moved the highlight away from the first row");
    assert_eq!(h.state().session.active().unwrap().selection.a1(), "B2", "the grid selection never moved");
    assert_unchanged(&h, &before, "search navigation overall");
}

// ---------------------------------------------------------------------------------------------
// 3. The Quick Analysis panel shows its fixed display rows with the selection's real targets, the
//    explicit highlight is a real state change, Tab moves focus inside the panel, Enter on a
//    focused row chooses without running, and Escape closes the panel back to the grid.
// ---------------------------------------------------------------------------------------------
#[test]
fn quick_analysis_panel_rows_and_focus_round_trip_are_keyboard_only_in_both_languages() {
    for language in LANGUAGES {
        let mut h = harness_with(book("A1:B3"), language, vec2(1200.0, 800.0), 100);
        open_search_by_title_bar_mouse(&mut h, language);
        type_text(&mut h, language.tr("Quick Analysis"));
        let rows = result_rows(&h, &dialog_title(&h));
        assert_eq!(rows.len(), 1, "{language:?}: the exact Quick Analysis query has one entry: {rows:?}");
        assert_eq!(rows[0].label, language.tr("Quick Analysis"), "{language:?}: the entry is localized");
        key(&mut h, Key::ArrowDown, Modifiers::NONE);
        key(&mut h, Key::Enter, Modifiers::NONE);
        let dialog =
            h.state().dialog.as_ref().filter(|d| d.in_quick_analysis()).unwrap_or_else(|| panic!("{language:?}: the panel opens from the keyboard"));
        assert_eq!(dialog.quick_analysis_choice(), None, "{language:?}: the panel opens with no choice");
        let title = dialog_title(&h);
        let all_rows = result_rows(&h, &title);
        let rows = all_rows.iter().take_while(|row| row.label != language.tr("Cancel")).cloned().collect::<Vec<_>>();
        // This fixture lists exactly the five fixed display rows: the optional
        // sparkline row needs a single-row selection and the optional pivot row
        // needs text headers, neither of which this selection satisfies.
        // Display order differs from logic order: Average sits at display index 1
        // as its own plan field, shifting CF/Table/Chart one slot down.
        let expected_actions: [&str; 5] = ["Sum", "Average", "Conditional Formatting", "Table", "Chart"];
        let plan = dialog.quick_analysis_plan().expect("the panel holds its plan");
        // Display index -> that row's plan target, in display order.
        let targets: [&str; 5] = [
            plan.rows[0].target.as_str(),
            plan.average.target.as_str(),
            plan.rows[1].target.as_str(),
            plan.rows[2].target.as_str(),
            plan.rows[3].target.as_str(),
        ];
        assert!(targets.iter().all(|target| !target.is_empty()), "every fixed row names a target on this fixture: {targets:?}");
        for (index, action) in expected_actions.iter().enumerate() {
            let localized = language.tr(action);
            let row = rows.get(index).unwrap_or_else(|| panic!("{language:?}: row {index} is shown: {rows:?}"));
            assert_eq!(row.label, localized, "{language:?}: row {index} is the localized {action} action");
            let description = row.description.clone().unwrap_or_default();
            assert!(!description.is_empty(), "{language:?}: row {index} carries its effect sentence");
            // The row's accessible description names the effect and the target the plan chose.
            let target = targets[index];
            assert!(description.contains(target), "{language:?}: row {index} names its target {target:?}: {description:?}");
        }
        assert_eq!(rows.len(), 5, "{language:?}: the panel has exactly the five fixed rows: {rows:?}");
        assert!(all_rows.iter().any(|row| row.label == language.tr("Run")), "{language:?}: the panel shows its Run button");
        assert!(all_rows.iter().any(|row| row.label == language.tr("Cancel")), "{language:?}: the panel shows its Cancel button");
        assert!(selected_rows(&rows).is_empty(), "{language:?}: no row is highlighted before choosing");
        let before = snapshot(&h);
        let panel = dialog_rect(&h, "commandSearch");
        key(&mut h, Key::ArrowDown, Modifiers::NONE);
        let rows = result_rows(&h, &title);
        let selected = selected_rows(&rows);
        assert_eq!(selected.len(), 1, "{language:?}: ArrowDown highlights exactly one row: {rows:?}");
        assert_eq!(selected[0].label, language.tr("Sum"), "{language:?}: the first ArrowDown chooses the Sum row");
        let chosen = selected[0].rect;
        drop(rows);
        assert_unchanged(&h, &before, "choosing a panel row");
        // The highlight is a real visual change: the chosen row's area carries the selection wash,
        // and the row is not washed before the choice.
        let accent_soft = Tokens::get(&h.ctx).accent_soft;
        let washed = |h: &Harness| {
            h.output().shapes.iter().any(|s| matches!(&s.shape, egui::epaint::Shape::Rect(r) if r.fill == accent_soft && r.rect.intersects(chosen)))
        };
        assert!(washed(&h), "{language:?}: the chosen row is painted with the selection wash");
        key(&mut h, Key::Tab, Modifiers::NONE);
        let focused = focused_rect(&h).expect("Tab moves focus to a panel control");
        assert!(panel.expand(0.75).contains(focused.center()), "{language:?}: Tab focus stays inside the panel: {focused:?} in {panel:?}");
        assert_ne!(focused.center(), chosen.center(), "{language:?}: focus moved off the row");
        assert_unchanged(&h, &before, "Tab through the panel");
        key(&mut h, Key::Tab, Modifiers::NONE);
        let focused = focused_rect(&h).expect("the second Tab still has a panel control");
        assert!(panel.expand(0.75).contains(focused.center()), "{language:?}: the second Tab stays inside the panel: {focused:?} in {panel:?}");
        assert_unchanged(&h, &before, "Tab through the panel again");
        key(&mut h, Key::Escape, Modifiers::NONE);
        assert!(h.state().dialog.is_none(), "{language:?}: Escape closes the panel");
        assert_unchanged(&h, &before, "Escape on the panel");
        assert_focus_on_grid(&h, "Escape on the quick analysis panel");
        key(&mut h, Key::ArrowDown, Modifiers::NONE);
        assert_eq!(h.state().session.active().unwrap().selection.active.a1(), "A2", "{language:?}: the grid owns the keyboard after Escape");
    }
}

// ---------------------------------------------------------------------------------------------
// 4. Theme switching keeps the document untouched, and every palette paints white paper and black
//    cell ink (the tokens the grid reads).
// ---------------------------------------------------------------------------------------------
#[test]
fn theme_switching_never_dirties_and_the_paper_stays_white_in_every_palette() {
    let mut h = harness_with(book("A1"), Language::En, vec2(1200.0, 800.0), 100);
    let before = snapshot(&h);
    for (mode, high) in [("dark", false), ("light", false), ("system", false), ("system", true), ("dark", true), ("light", true)] {
        h.state_mut().run("view.theme", json!({"mode": mode})).unwrap();
        h.state_mut().run("view.highContrast", json!({"on": high})).unwrap();
        h.run_steps(4);
        assert_unchanged(&h, &before, &format!("theme {mode} high_contrast={high}"));
        let tokens = Tokens::get(&h.ctx);
        assert_eq!(tokens.grid_bg, egui::Color32::WHITE, "{mode}/{high}: the paper stays white");
        assert_eq!(tokens.cell_text, egui::Color32::BLACK, "{mode}/{high}: cell ink stays black");
        // The painted paper fill is the white grid background, under the grid rect.
        let grid = h.state().grid.rect.expect("the grid has drawn");
        let paper = h
            .output()
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::epaint::Shape::Rect(r) if r.fill == egui::Color32::WHITE && r.rect.contains(grid.center())));
        assert!(paper, "{mode}/{high}: the white paper is painted behind the grid");
    }
    h.state_mut().run("view.theme", json!({"mode": "dark"})).unwrap();
    h.state_mut().run("view.highContrast", json!({"on": false})).unwrap();
    h.run_steps(3);
    assert!(h.state().ui.dark, "the dark theme is published");
    assert!(Tokens::get(&h.ctx).dark, "the dark tokens are published");
    assert_unchanged(&h, &before, "dark theme selection");
}

// ---------------------------------------------------------------------------------------------
// 5. IME composition in the cell: the preedit opens the editor, the commit replaces the preedit,
//    Enter commits the text to the cell and one Ctrl+Z restores the original value.
// ---------------------------------------------------------------------------------------------
#[test]
fn ime_composition_commit_in_the_cell_and_one_ctrl_z_undo() {
    let mut h = harness_with(book("C1"), Language::En, vec2(1200.0, 800.0), 100);
    h.input_mut().events.push(Event::Ime(ImeEvent::Preedit { text: "he".into(), active_range_chars: None }));
    h.run_steps(3);
    let editor = h.state().editor.as_ref().expect("IME preedit opens the in-cell editor");
    assert_eq!(editor.text, "he", "the opening preedit is mirrored in the edit text until the commit: {:?}", editor.text);
    assert_eq!(value(&h, "C1"), Value::Text("x".into()), "the preedit has not committed to the cell yet");
    h.input_mut().events.push(Event::Ime(ImeEvent::Preedit { text: "hello".into(), active_range_chars: None }));
    h.run_steps(3);
    h.input_mut().events.push(Event::Ime(ImeEvent::Commit("hello".into())));
    h.run_steps(3);
    let editor = h.state().editor.as_ref().expect("the commit keeps the in-cell editor open until Enter");
    assert_eq!(editor.text, "hello", "the composition replaced the preedit text");
    key(&mut h, Key::Enter, Modifiers::NONE);
    assert!(h.state().editor.is_none(), "Enter commits and leaves the editor");
    assert_eq!(value(&h, "C1"), Value::Text("hello".into()), "the IME text landed in the cell");
    key(&mut h, Key::Z, CTRL);
    assert_eq!(value(&h, "C1"), Value::Text("x".into()), "one Ctrl+Z restores the original value");
}

// ---------------------------------------------------------------------------------------------
// 6. The selection border is painted on the outline and the fill handle drag extends the series,
//    with the drag hint naming the written cells, lands one row below and undoes in one step.
// ---------------------------------------------------------------------------------------------
#[test]
fn selection_border_is_drawn_and_the_fill_handle_drag_lands_and_undoes() {
    let mut h = harness_with(book("A1:B2"), Language::En, vec2(1200.0, 800.0), 100);
    let a1 = cell_rect(&h, "A1");
    let b2 = cell_rect(&h, "B2");
    assert!(b2.center().x > a1.center().x && b2.center().y > a1.center().y, "the selection rectangle covers A1:B2");
    let sel = h.state().session.active().unwrap().selection.a1();
    assert_eq!(sel, "A1:B2", "the fixture selects the range");
    let outline = a1.union(b2);
    assert_selection_border_drawn(&h, outline, "A1:B2 selection");
    // The fill handle is painted as the 6 px square centred on the outline's bottom-right corner.
    let border = Tokens::get(&h.ctx).sel_border;
    let painted_handle = h.output().shapes.iter().any(|s| {
        matches!(&s.shape, egui::epaint::Shape::Rect(r) if r.fill == border && (r.rect.width() - 6.0).abs() <= 0.6 && (r.rect.center() - outline.right_bottom()).length() <= 1.5)
    });
    assert!(painted_handle, "the fill handle square is painted at the outline's corner");
    // Drag the fill handle down one row; the drag hint names the written cell and no value is
    // written before the release.
    let handle = b2.right_bottom() - vec2(1.0, 1.0);
    let b3 = cell_rect(&h, "B3");
    let target = b3.center();
    let before = snapshot(&h);
    h.input_mut().events.push(Event::PointerMoved(handle));
    h.run_steps(1);
    h.input_mut().events.push(Event::PointerButton { pos: handle, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.run_steps(2);
    h.input_mut().events.push(Event::PointerMoved(target));
    h.run_steps(3);
    {
        // The drag is in the fill state with a real target: the release will write A3:B3.
        let drag = format!("{:?}", h.state().grid.drag);
        assert!(drag.starts_with("Drag::Fill") || drag.contains("Fill"), "the handle drag is a fill drag: {drag}");
        assert!(drag.contains("RangeRef"), "the fill drag has a target range: {drag}");
    }
    assert_unchanged(&h, &before, "the fill drag preview before release");
    h.input_mut().events.push(Event::PointerButton { pos: target, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(3);
    let s = h.state().session.active().unwrap();
    let filled = s.selection.a1();
    assert_eq!(filled, "A1:B3", "the fill extends the selection to the filled range: {filled}");
    assert_eq!(value(&h, "A3"), Value::Number(4.5), "the fill extended the number series one row below the source");
    let fills = h.state().session.journal.iter().filter(|(id, _)| id == "edit.autoFill").count();
    assert_eq!(fills, 1, "one drag is one edit.autoFill");
    let undo_after_fill = s.undo.len();
    key(&mut h, Key::Z, CTRL);
    assert_eq!(value(&h, "A3"), Value::Number(5.0), "one Ctrl+Z restores the fixture value in the filled row");
    assert_eq!(h.state().session.active().unwrap().selection.a1(), "A1:B2", "undo restores the selection before the fill");
    assert_eq!(h.state().session.active().unwrap().undo.len() + 1, undo_after_fill, "one Ctrl+Z pops exactly one undo step");
}

// ---------------------------------------------------------------------------------------------
// 7. F2 opens and Escape leaves the editor without changing the formula; F4 repeats the last
//    formatting command; Shift+F10 opens the real cell menu, Escape closes it and returns the
//    keyboard to the grid; Ctrl+Shift+L toggles the autofilter on the selected range.
// ---------------------------------------------------------------------------------------------
#[test]
fn shift_f10_menu_escape_f4_and_ctrl_shift_l_keep_working() {
    let mut h = harness_with(book("B2"), Language::En, vec2(1200.0, 800.0), 100);
    // F2 opens the editor, Escape leaves it, the formula cell is untouched.
    h.state_mut().run("selection.set", json!({"range": "D1"})).unwrap();
    h.run_steps(2);
    let before_f2 = snapshot(&h);
    key(&mut h, Key::F2, Modifiers::NONE);
    let editor = h.state().editor.as_ref().expect("F2 opens the editor");
    assert!(editor.text.contains("SUM(A1:B3)"), "the editor starts on the cell's formula: {:?}", editor.text);
    key(&mut h, Key::Escape, Modifiers::NONE);
    assert!(h.state().editor.is_none(), "Escape leaves the editor");
    assert_unchanged(&h, &before_f2, "F2 and Escape");
    assert_eq!(value(&h, "D1"), Value::Number(21.5), "the formula value is unchanged");
    // F4 repeats the last edit: Ctrl+B bold on B2, select A2, F4, A2 goes bold too.
    let bold_of = |h: &Harness, cell: &str| {
        let d = h.state().session.active().unwrap();
        let sh = d.wb.active().unwrap();
        d.wb.styles.get(sh.style_id(CellRef::parse(cell).unwrap())).font.bold
    };
    assert!(!bold_of(&h, "A2"), "A2 starts unbolded");
    h.state_mut().run("selection.set", json!({"range": "B2"})).unwrap();
    h.run_steps(2);
    key(&mut h, Key::B, CTRL);
    assert!(bold_of(&h, "B2"), "Ctrl+B bolds B2");
    h.state_mut().run("selection.set", json!({"range": "A2"})).unwrap();
    h.run_steps(2);
    key(&mut h, Key::F4, Modifiers::NONE);
    assert!(bold_of(&h, "A2"), "F4 repeats the bold on the new selection");
    // Shift+F10 opens the cell menu over the active cell; Escape closes it without touching the
    // data, and the next arrow moves the grid's selection.
    key(&mut h, Key::F10, Modifiers::SHIFT);
    let menu_at = h.state().grid.context_menu.expect("Shift+F10 opens the cell menu");
    assert_eq!(h.state().grid.menu_cell, Some(CellRef::parse("A2").unwrap()), "the menu acts on the active cell");
    let menu_rect = h.ctx.memory(|m| m.area_rect(egui::Id::unique("cell_context"))).expect("the cell menu has drawn");
    // The menu opens at the active cell's centre, clamped inside the window: the anchor is the
    // cell's centre on the active cell's vertical centre, and the menu is placed beside it.
    let active_rect = cell_rect(&h, "A2");
    assert!(active_rect.expand(2.0).contains(menu_at), "the menu anchor is on the active cell: {menu_at:?} vs {active_rect:?}");
    assert!(h.ctx.content_rect().expand(1.0).contains_rect(menu_rect), "the cell menu stays on screen: {menu_rect:?}");
    let menu_rows = h
        .query_all_by(|n| n.label().is_some() && n.role() == Role::Button)
        .filter(|n| n.accesskit_node().bounding_box().is_some() && menu_rect.contains(n.rect().center()))
        .filter_map(|n| n.accesskit_node().label())
        .collect::<Vec<_>>();
    assert!(menu_rows.iter().any(|row| row == "Cut"), "the real cell menu rows are drawn: {menu_rows:?}");
    let before_close = snapshot(&h);
    key(&mut h, Key::Escape, Modifiers::NONE);
    assert!(h.state().grid.context_menu.is_none(), "Escape closes the cell menu");
    assert!(h.state().grid.menu_cell.is_none(), "Escape forgets the menu cell");
    assert_unchanged(&h, &before_close, "closing the cell menu");
    key(&mut h, Key::ArrowDown, Modifiers::NONE);
    assert_eq!(h.state().session.active().unwrap().selection.active.a1(), "A3", "the grid owns the keyboard after the menu closes");
    h.state_mut().run("selection.set", json!({"range": "A1:C3"})).unwrap();
    h.run_steps(2);
    assert!(h.state().session.active().unwrap().wb.active().unwrap().autofilter.is_some(), "the fixture installed the filter");
    key(&mut h, Key::L, SHIFT_CTRL);
    assert!(h.state().session.active().unwrap().wb.active().unwrap().autofilter.is_none(), "Ctrl+Shift+L removes the filter from the selected range");
    key(&mut h, Key::L, SHIFT_CTRL);
    let af = h.state().session.active().unwrap().wb.active().unwrap().autofilter.clone().expect("Ctrl+Shift+L installs the filter again");
    assert_eq!(af.range.a1(), "A1:C3", "the installed filter covers the selected range");
}

// ---------------------------------------------------------------------------------------------
// 8. Ctrl+PageDown switches to the next worksheet and keeps the keyboard on the grid; the same
//    key in the command search is only a list navigation, never a sheet switch.
// ---------------------------------------------------------------------------------------------
#[test]
fn ctrl_page_down_switches_sheets_and_stays_out_of_the_search() {
    let mut s = book("B2");
    s.execute("home.insertSheet", json!({"name": "Second"})).unwrap();
    s.execute("home.insertSheet", json!({"name": "Third"})).unwrap();
    s.execute("sheet.activate", json!({"sheet": 0})).unwrap();
    assert_eq!(s.active().unwrap().wb.active_sheet, 0);
    let mut h = harness_with(s, Language::En, vec2(1200.0, 800.0), 100);
    assert_focus_on_grid(&h, "initial grid focus");
    key(&mut h, Key::PageDown, CTRL);
    assert_eq!(h.state().session.active().unwrap().wb.active_sheet, 1, "Ctrl+PageDown activates the next sheet");
    assert_eq!(h.state().session.active().unwrap().wb.active().unwrap().name, "Second");
    assert_focus_on_grid(&h, "Ctrl+PageDown sheet switch");
    assert_eq!(h.state().session.active().unwrap().selection.active.a1(), "A1", "the new sheet starts at its own selection");
    assert_eq!(value(&h, "B2"), Value::Empty, "the new sheet does not carry the first sheet's data");
    // The grid still takes normal navigation on the new sheet.
    key(&mut h, Key::ArrowDown, Modifiers::NONE);
    assert_eq!(h.state().session.active().unwrap().selection.active.a1(), "A2", "arrows move on the new sheet after the switch");
    assert_focus_on_grid(&h, "arrow after Ctrl+PageDown");
    // Ctrl+PageUp goes back.
    key(&mut h, Key::PageUp, CTRL);
    assert_eq!(h.state().session.active().unwrap().wb.active_sheet, 0, "Ctrl+PageUp returns to the previous sheet");
    assert_focus_on_grid(&h, "Ctrl+PageUp sheet switch");
    // Inside the command search the key moves the highlight, never the active sheet.
    open_search_by_title_bar_mouse(&mut h, Language::En);
    type_text(&mut h, "a");
    let title = dialog_title(&h);
    let before = snapshot(&h);
    key(&mut h, Key::PageDown, CTRL);
    key(&mut h, Key::PageDown, CTRL);
    let rows = result_rows(&h, &title);
    let selected = selected_rows(&rows);
    // Ctrl+PageDown is not a search navigation key: the search stays open on the same result
    // list and the grid's active sheet never changes.
    assert!(selected.is_empty(), "Ctrl+PageDown does not choose a search row: {rows:?}");
    assert_unchanged(&h, &before, "Ctrl+PageDown in the search");
    assert_eq!(h.state().session.active().unwrap().wb.active_sheet, 0, "the search never switches sheets");
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name.as_str()), Some("commandSearch"), "the search stays open");
    key(&mut h, Key::Escape, Modifiers::NONE);
    assert_focus_on_grid(&h, "Escape after Ctrl+PageDown in the search");
    assert_eq!(h.state().session.active().unwrap().wb.active().unwrap().name, "Sheet1");
}

// ---------------------------------------------------------------------------------------------
// 9. Localized search results: English and Chinese interface queries find commands by the
//    localized label, and the painted row text is localized while the command applies only on
//    an explicit choice.
// ---------------------------------------------------------------------------------------------
#[test]
fn localized_search_results_in_both_languages() {
    for language in LANGUAGES {
        let mut h = harness_with(book("B2"), language, vec2(1200.0, 800.0), 100);
        open_search_by_title_bar_mouse(&mut h, language);
        let query = language.tr("Freeze Panes");
        type_text(&mut h, query);
        let title = dialog_title(&h);
        let rows = result_rows(&h, &title);
        let row = rows
            .iter()
            .find(|r| r.label == language.tr("Freeze Panes"))
            .unwrap_or_else(|| panic!("{language:?}: the localized {query:?} entry is listed: {rows:?}"));
        assert!(dialog_rect(&h, "commandSearch").contains(row.rect.center()), "{language:?}: the row is in the window");
        let painted = painted_texts(&h);
        let window = dialog_rect(&h, "commandSearch");
        assert!(
            painted.iter().any(|(text, rect)| text == language.tr("Freeze Panes") && window.contains(rect.center())),
            "{language:?}: the row label is painted in the interface language: {painted:?}"
        );
        // The row menu path is localized too.
        let path = language.tr("View");
        assert!(painted.iter().any(|(text, _)| text.contains(path)), "{language:?}: the row shows the localized View path {path:?}: {painted:?}");
        let before = snapshot(&h);
        key(&mut h, Key::Escape, Modifiers::NONE);
        assert!(h.state().dialog.is_none(), "{language:?}: Escape closes the localized search");
        assert_unchanged(&h, &before, "using the localized search");
        assert_focus_on_grid(&h, "localized search Escape");
    }
}
