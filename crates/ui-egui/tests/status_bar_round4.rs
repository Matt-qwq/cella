//! Round 4 D: the status bar's customization entry.
//!
//! The end of the status bar carries an icon button named `Customize Status Bar` (Chinese:
//! `自定义状态栏`) that opens a 15-row check-list menu: the six figures, the three number
//! formats, View Shortcuts, Zoom,
//! Accessibility and the three independent resets (status bar, pane widths, dialog positions).
//! Right-clicking the figures and the View tab's real `Status Bar` button open the same menu;
//! the View button never hides the whole bar. F10 W B opens the same menu from the grid, and
//! the menu stays keyboard-driven without stealing Shift+F10 from the grid. Everything here is exercised
//! through egui_kittest and the pre-existing public state, so the file compiles against the old
//! product and fails only on the new behaviour it asks for.

use cella_engine::core::{CellRef, Value};
use cella_engine::{Mode, Session};
use cella_ui_egui::i18n::Language;
use cella_ui_egui::{Busy, SheetApp, UiState};
use egui::accesskit::Role;
use egui::{Event, Key, Modifiers, Rect, Shape, Vec2, pos2, vec2};
use egui_kittest::kittest::Queryable as _;
use serde_json::json;

type Harness = egui_kittest::Harness<'static, SheetApp>;

fn localized(language: Language, english: &'static str, chinese: &'static str) -> &'static str {
    match language {
        Language::Zh => chinese,
        Language::En => english,
    }
}

fn customize_label(language: Language) -> &'static str {
    localized(language, "Customize Status Bar", "自定义状态栏")
}

fn view_shortcuts_label(language: Language) -> &'static str {
    localized(language, "View Shortcuts", "视图切换")
}

fn reset_label(language: Language) -> &'static str {
    localized(language, "Reset Status Bar", "恢复状态栏默认设置")
}

fn reset_pane_label(language: Language) -> &'static str {
    localized(language, "Reset Pane Widths", "重置窗格宽度")
}

fn reset_dialogs_label(language: Language) -> &'static str {
    localized(language, "Reset Dialog Positions", "重置对话框位置")
}

fn stat_labels(language: Language) -> [String; 6] {
    ["Sum", "Average", "Count", "Numerical Count", "Min", "Max"].map(|label| language.tr(label).to_string())
}

fn stat_figure_prefixes(language: Language) -> [String; 6] {
    ["Sum: {}", "Average: {}", "Count: {}", "Numerical Count: {}", "Min: {}", "Max: {}"].map(|template| {
        let translated = language.tr(template);
        translated.split("{}").next().unwrap_or(translated).to_string()
    })
}

fn visible_stats(h: &Harness, language: Language) -> Vec<usize> {
    let texts = status_bar_texts(h, language);
    let prefixes = stat_figure_prefixes(language);
    (0..6).filter(|&index| texts.iter().any(|text| text.starts_with(prefixes[index].as_str()))).collect()
}

fn changed_stats(before: &[usize], after: &[usize]) -> Vec<usize> {
    (0..6).filter(|index| before.contains(index) != after.contains(index)).collect()
}

fn menu_labels(language: Language) -> Vec<String> {
    let mut labels: Vec<String> = stat_labels(language).into();
    labels.extend(["With Chinese Unit Separator", "Use Thousand Separator", "Use Ten Thousand Separator"].iter().map(|label| {
        localized(
            language,
            label,
            match *label {
                "With Chinese Unit Separator" => "带中文单位分隔",
                "Use Thousand Separator" => "使用千位分隔符",
                _ => "按万位分隔",
            },
        )
        .to_string()
    }));
    labels.push(view_shortcuts_label(language).to_string());
    labels.push(localized(language, "Zoom", "缩放").to_string());
    labels.push(localized(language, "Accessibility", "辅助功能").to_string());
    labels.push(reset_label(language).to_string());
    labels.push(reset_pane_label(language).to_string());
    labels.push(reset_dialogs_label(language).to_string());
    labels
}

fn session_with_values() -> Session {
    let mut session = Session::new();
    session.new_workbook();
    session.execute("sheet.rename", json!({"sheet": 0, "name": "Data"})).unwrap();
    session.execute("range.setValues", json!({"range": "A1:B2", "values": [[1, 2], [3, 4]]})).unwrap();
    session.execute("selection.set", json!({"range": "A1:B2"})).unwrap();
    session
}

fn session_with_grid_selection() -> Session {
    let mut session = Session::new();
    session.new_workbook();
    session.execute("sheet.rename", json!({"sheet": 0, "name": "Data"})).unwrap();
    session.execute("range.setValues", json!({"range": "A1:C3", "values": [[1, 2, 3], [4, 5, 6], [7, 8, 9]]})).unwrap();
    session.execute("selection.set", json!({"range": "B3"})).unwrap();
    session
}

fn session_for_undo_invariant() -> Session {
    let mut session = Session::new();
    session.new_workbook();
    session.execute("sheet.rename", json!({"sheet": 0, "name": "Data"})).unwrap();
    session.execute("cell.set", json!({"cell": "A1", "input": "1"})).unwrap();
    session.execute("selection.set", json!({"range": "A1:B2"})).unwrap();
    session
}

fn harness(session: Session, ui: UiState, size: Vec2) -> Harness {
    let mut app = SheetApp::new(session, Default::default());
    app.ui = ui;
    let mut h = egui_kittest::Harness::builder().with_size(size).build_ui_state(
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

fn default_harness(session: Session) -> Harness {
    harness(session, UiState::default(), vec2(1200.0, 800.0))
}

fn key_event(key: Key, pressed: bool, modifiers: Modifiers) -> Event {
    Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers }
}

fn tip_key_event(key: Key, pressed: bool) -> Event {
    Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE }
}

fn press_key(h: &mut Harness, key: Key) {
    h.input_mut().events.extend([key_event(key, true, Modifiers::NONE), key_event(key, false, Modifiers::NONE)]);
    h.run_steps(2);
}

fn press_key_with(h: &mut Harness, key: Key, modifiers: Modifiers) {
    // A real backend reports the held modifier before the key and releases it after; egui only
    // updates `InputState::modifiers` from `ModifiersChanged`, not from `Event::Key` alone.
    if modifiers != Modifiers::NONE {
        h.input_mut().events.push(Event::ModifiersChanged(modifiers));
    }
    h.input_mut().events.extend([key_event(key, true, modifiers), key_event(key, false, modifiers)]);
    h.run_steps(2);
    if modifiers != Modifiers::NONE {
        h.input_mut().events.push(Event::ModifiersChanged(Modifiers::NONE));
        h.run_steps(2);
    }
}

fn press_space(h: &mut Harness) {
    h.input_mut().events.extend([
        key_event(Key::Space, true, Modifiers::NONE),
        Event::Text(" ".to_string()),
        key_event(Key::Space, false, Modifiers::NONE),
    ]);
    h.run_steps(2);
}

fn tip_key(h: &mut Harness, key: Key) {
    h.input_mut().events.extend([tip_key_event(key, true), tip_key_event(key, false)]);
    h.run_steps(2);
}

fn tip_letter(h: &mut Harness, key: Key) {
    let text = Event::Text(key.name().to_ascii_lowercase());
    h.input_mut().events.extend([tip_key_event(key, true), text, tip_key_event(key, false)]);
    h.run_steps(2);
}

fn active_cell(h: &Harness) -> String {
    h.state().session.active().unwrap().selection.current().a1()
}

fn menu_open(h: &Harness, language: Language) -> bool {
    h.query_all_by_role_and_label(Role::Button, view_shortcuts_label(language)).next().is_some()
}

fn bar_center_y(h: &Harness, language: Language) -> f32 {
    h.get_by_role_and_label(Role::Button, customize_label(language)).rect().center().y
}

fn status_node_rect(h: &Harness, label: &str, language: Language) -> Option<Rect> {
    let y = bar_center_y(h, language);
    h.query_all_by_label(label).map(|node| node.rect()).find(|rect| (rect.center().y - y).abs() <= 12.0)
}

fn status_entry_rect(h: &Harness, language: Language) -> Option<Rect> {
    let y = bar_center_y(h, language);
    let needle = localized(language, "Accessibility", "辅助功能");
    h.query_all_by_label_contains(needle).map(|node| node.rect()).find(|rect| (rect.center().y - y).abs() <= 12.0)
}

fn status_entry_present(h: &Harness, language: Language) -> bool {
    status_entry_rect(h, language).is_some()
}

fn menu_row_rect(h: &Harness, label: &str, language: Language) -> Option<Rect> {
    let y = bar_center_y(h, language);
    h.query_all_by_role_and_label(Role::Button, label).map(|node| node.rect()).find(|rect| (rect.center().y - y).abs() > 15.0)
}

fn menu_bounds(h: &Harness, language: Language) -> Rect {
    let mut rows =
        menu_labels(language).into_iter().map(|label| menu_row_rect(h, &label, language).unwrap_or_else(|| panic!("missing menu row {label:?}")));
    let first = rows.next().expect("a menu row");
    rows.fold(first, |bounds, rect| bounds.union(rect))
}

fn open_menu_with_button(h: &mut Harness, language: Language) {
    h.get_by_role_and_label(Role::Button, customize_label(language)).click();
    h.run_steps(3);
    assert!(menu_open(h, language), "the end button opens the customization menu");
}

fn close_menu_if_open(h: &mut Harness, language: Language) {
    if menu_open(h, language) {
        press_key(h, Key::Escape);
        assert!(!menu_open(h, language), "Escape closes the customization menu");
    }
}

fn ui_json(h: &Harness) -> serde_json::Value {
    serde_json::to_value(&h.state().ui).unwrap()
}

fn within(bounds: Rect, rect: Rect) -> bool {
    rect.left() >= bounds.left() - 0.5
        && rect.right() <= bounds.right() + 0.5
        && rect.top() >= bounds.top() - 0.5
        && rect.bottom() <= bounds.bottom() + 0.5
}

fn focus_and_open_menu(h: &mut Harness, language: Language) {
    let label = customize_label(language);
    h.get_by_role_and_label(Role::Button, label).focus();
    h.run_steps(2);
    assert!(h.get_by_role_and_label(Role::Button, label).is_focused(), "the end button takes keyboard focus");
    press_key(h, Key::Enter);
    assert!(menu_open(h, language), "Enter on the focused end button opens the customization menu");
}

fn click_menu_row(h: &mut Harness, label: &str, language: Language) {
    let y = bar_center_y(h, language);
    {
        let node = h
            .query_all_by_role_and_label(Role::Button, label)
            .find(|node| (node.rect().center().y - y).abs() > 15.0)
            .unwrap_or_else(|| panic!("no menu row labelled {label:?}"));
        node.click();
    }
    h.run_steps(3);
}

fn painted_texts(h: &Harness) -> Vec<(String, Rect)> {
    fn walk(shape: &Shape, out: &mut Vec<(String, Rect)>) {
        match shape {
            Shape::Text(text) => out.push((text.galley.job.text.clone(), text.visual_bounding_rect())),
            Shape::Vec(shapes) => {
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

fn painted_contains(h: &Harness, needle: &str) -> bool {
    painted_texts(h).iter().any(|(text, _)| text.contains(needle))
}

fn painted_has_exact(h: &Harness, needle: &str) -> bool {
    painted_texts(h).iter().any(|(text, _)| text == needle)
}

fn status_bar_texts(h: &Harness, language: Language) -> Vec<String> {
    let y = bar_center_y(h, language);
    painted_texts(h).into_iter().filter(|(_, rect)| (rect.center().y - y).abs() <= 12.0).map(|(text, _)| text).collect()
}

fn view_shortcut_shape_count(h: &Harness, language: Language) -> usize {
    fn walk(shape: &Shape, band: Rect, count: &mut usize) {
        match shape {
            Shape::Text(_) => {}
            Shape::Vec(shapes) => {
                for shape in shapes {
                    walk(shape, band, count);
                }
            }
            other => {
                let rect = other.visual_bounding_rect();
                if rect.width() > 0.0 && rect.height() > 0.0 && rect.width() <= 40.0 && rect.height() <= 40.0 && band.contains(rect.center()) {
                    *count += 1;
                }
            }
        }
    }
    let y = bar_center_y(h, language);
    let entry = status_entry_rect(h, language).expect("the accessibility entry is visible while measuring view shortcuts");
    let zoom = status_node_rect(h, "100%", language).expect("the zoom percentage is visible while measuring view shortcuts");
    let band = Rect::from_min_max(pos2(entry.right() + 0.5, y - 12.0), pos2(zoom.left() - 0.5, y + 12.0));
    let mut count = 0;
    for clipped in &h.output().shapes {
        walk(&clipped.shape, band, &mut count);
    }
    count
}

fn assert_menu_has_all_rows(h: &Harness, language: Language) {
    for label in menu_labels(language) {
        assert!(h.query_all_by_role_and_label(Role::Button, &label).next().is_some(), "{language:?}: the customization menu must show {label:?}");
    }
}

fn separator_line_count(h: &Harness, band: Rect, menu_bounds: Rect) -> usize {
    fn walk(shape: &Shape, band: Rect, menu_bounds: Rect, count: &mut usize) {
        match shape {
            Shape::Vec(shapes) => {
                for shape in shapes {
                    walk(shape, band, menu_bounds, count);
                }
            }
            Shape::LineSegment { points, .. } => {
                let (a, b) = (points[0], points[1]);
                if (a.y - b.y).abs() <= 0.5
                    && (a.x - b.x).abs() >= 20.0
                    && a.y >= band.top() - 0.5
                    && a.y <= band.bottom() + 0.5
                    && a.x.min(b.x) >= menu_bounds.left() - 1.0
                    && a.x.max(b.x) <= menu_bounds.right() + 1.0
                {
                    *count += 1;
                }
            }
            _ => {}
        }
    }
    let mut count = 0;
    for clipped in &h.output().shapes {
        walk(&clipped.shape, band, menu_bounds, &mut count);
    }
    count
}

#[test]
fn the_status_bar_end_button_is_named_focusable_and_localized() {
    for language in [Language::En, Language::Zh] {
        let ui = UiState { language, ..Default::default() };
        let mut h = harness(session_with_values(), ui, vec2(1200.0, 800.0));
        let label = customize_label(language);
        let button = h.get_by_role_and_label(Role::Button, label);
        let rect = button.rect();
        assert!(rect.width() > 0.0 && rect.height() > 0.0, "{language:?}: the end button is drawn: {rect:?}");
        assert!(rect.right() <= h.ctx.content_rect().right() + 0.5, "{language:?}: the end button is inside the window: {rect:?}");
        button.focus();
        h.run_steps(2);
        assert!(h.get_by_role_and_label(Role::Button, label).is_focused(), "{language:?}: the end button takes keyboard focus");
        assert!(!menu_open(&h, language), "{language:?}: the menu is closed until opened");
    }
}

#[test]
fn the_status_menu_offers_every_choice_in_the_interface_language() {
    for language in [Language::En, Language::Zh] {
        let ui = UiState { language, ..Default::default() };
        let mut h = harness(session_with_values(), ui, vec2(1200.0, 800.0));
        focus_and_open_menu(&mut h, language);
        assert_menu_has_all_rows(&h, language);
        if language == Language::Zh {
            let sum_prefix = stat_figure_prefixes(language)[0].clone();
            assert!(
                status_bar_texts(&h, language).iter().any(|text| text.starts_with(sum_prefix.as_str())),
                "the figures speak the real Chinese translation prefix {sum_prefix:?}"
            );
            for english in [
                "Sum",
                "Average",
                "Count",
                "Numerical Count",
                "Min",
                "Max",
                "View Shortcuts",
                "Zoom",
                "Accessibility",
                "Reset Status Bar",
                "Reset Pane Widths",
                "Reset Dialog Positions",
                "Customize Status Bar",
            ] {
                assert!(
                    menu_row_rect(&h, english, language).is_none() && h.query_all_by_role_and_label(Role::Button, english).next().is_none(),
                    "no English label is left in the Chinese status menu: {english:?}"
                );
            }
        } else {
            for chinese in [
                "求和",
                "平均值",
                "计数",
                "数值计数",
                "最小值",
                "最大值",
                "视图切换",
                "缩放",
                "辅助功能",
                "恢复状态栏默认设置",
                "重置窗格宽度",
                "重置对话框位置",
                "自定义状态栏",
            ] {
                assert!(h.query_all_by_label(chinese).next().is_none(), "no Chinese label is left in the English status menu: {chinese:?}");
            }
        }
        press_key(&mut h, Key::Escape);
        assert!(!menu_open(&h, language));
    }
}

#[test]
fn the_menu_has_three_native_separators_and_arrows_skip_them() {
    let language = Language::En;
    let mut h = default_harness(session_with_values());
    let full_view = view_shortcut_shape_count(&h, language);
    focus_and_open_menu(&mut h, language);
    let labels = menu_labels(language);
    let rects: Vec<Rect> =
        labels.iter().map(|label| menu_row_rect(&h, label, language).unwrap_or_else(|| panic!("missing menu row {label:?}"))).collect();
    for (label, rect) in labels.iter().zip(&rects) {
        assert!((rect.height() - 20.0).abs() <= 0.5, "menu row {label:?} keeps the 20px row height: {rect:?}");
    }
    let menu_bounds = Rect::from_min_max(
        pos2(rects.iter().map(|r| r.left()).fold(f32::INFINITY, f32::min), rects[0].top()),
        pos2(rects.iter().map(|r| r.right()).fold(f32::NEG_INFINITY, f32::max), rects[14].bottom()),
    );
    let gaps = [
        ("between the six figures and the three formats", 5, 6),
        ("between the three formats and the three groups", 8, 9),
        ("between the three groups and the three resets", 11, 12),
    ];
    for (name, above, below) in gaps {
        let gap = Rect::from_min_max(pos2(menu_bounds.left(), rects[above].bottom()), pos2(menu_bounds.right(), rects[below].top()));
        assert!((gap.height() - 20.0).abs() <= 0.5, "{name}: one native 20px separator row sits there: {gap:?}");
        assert_eq!(separator_line_count(&h, gap, menu_bounds), 1, "{name}: exactly one native separator line");
        assert_eq!(
            h.query_all_by_role(Role::Button).filter(|node| gap.contains(node.rect().center())).count(),
            0,
            "{name}: the separator row is not a button or an accessible node"
        );
    }

    // ArrowDown crosses the separators from Max through the formats to View Shortcuts
    // (the tenth actionable row: six figures, three formats, then View Shortcuts).
    for _ in 0..10 {
        press_key(&mut h, Key::ArrowDown);
    }
    press_space(&mut h);
    assert!(menu_open(&h, language));
    press_key(&mut h, Key::Escape);
    let hidden_view = view_shortcut_shape_count(&h, language);
    assert!(full_view >= hidden_view + 3, "ArrowDown skipped the separator and toggled View Shortcuts");

    // From the last reset (Reset Dialog Positions), three ArrowUps cross Reset Pane Widths,
    // Reset Status Bar and the separator to Accessibility in the 15-row linear order.
    open_menu_with_button(&mut h, language);
    press_key(&mut h, Key::End);
    for _ in 0..3 {
        press_key(&mut h, Key::ArrowUp);
    }
    press_space(&mut h);
    assert!(menu_open(&h, language));
    assert!(!status_entry_present(&h, language), "three ArrowUps skipped the separator to Accessibility");
    press_key(&mut h, Key::Escape);
}

#[test]
fn right_clicking_the_figures_opens_the_same_menu_and_original_stats_still_toggle() {
    let language = Language::En;
    let mut h = default_harness(session_with_values());
    let pointer = h.get_by_label_contains("Sum:").rect().center();
    h.get_by_label_contains("Sum:").click_secondary();
    h.run_steps(4);
    assert!(menu_open(&h, language), "right-clicking the figures opens the customization check list");
    let menu = menu_bounds(&h, language);
    assert!(
        menu.expand2(vec2(80.0, 80.0)).contains(pointer),
        "on a wide window the right-click menu stays next to the pointer, not at the other end: pointer {pointer:?}, menu {menu:?}"
    );
    assert_menu_has_all_rows(&h, language);
    let labels = menu_labels(language);
    let right_click_counts: Vec<usize> = labels.iter().map(|label| h.query_all_by_label(label.as_str()).count()).collect();
    assert!(!visible_stats(&h, language).contains(&4), "Min starts off, as Excel's default");

    click_menu_row(&mut h, "Sum", language);
    assert!(!visible_stats(&h, language).contains(&0), "the menu still toggles the original Sum figure off");
    assert!(!painted_contains(&h, "Sum:"), "the Sum figure disappears immediately");
    assert!(menu_open(&h, language), "the check list stays open for another choice");
    let hidden_menu = menu_bounds(&h, language);
    assert!(
        (hidden_menu.min - menu.min).length() <= 1.0 && (hidden_menu.max - menu.max).length() <= 1.0,
        "toggling a figure off keeps the open menu in the same place: {menu:?} -> {hidden_menu:?}"
    );
    click_menu_row(&mut h, "Sum", language);
    assert!(visible_stats(&h, language).contains(&0), "the menu toggles Sum back on");
    assert!(painted_contains(&h, "Sum:"), "the Sum figure returns immediately");
    press_key(&mut h, Key::Escape);
    assert!(!menu_open(&h, language));

    open_menu_with_button(&mut h, language);
    let button_counts: Vec<usize> = labels.iter().map(|label| h.query_all_by_label(label.as_str()).count()).collect();
    assert_eq!(right_click_counts, button_counts, "right-click and the end button open the same menu");
    press_key(&mut h, Key::Escape);
}

#[test]
fn keyboard_opens_toggles_and_returns_focus_from_the_end_button() {
    let language = Language::En;
    let button = customize_label(language);
    let mut h = default_harness(session_with_values());
    h.get_by_role_and_label(Role::Button, button).focus();
    h.run_steps(2);
    assert!(h.get_by_role_and_label(Role::Button, button).is_focused());

    press_key(&mut h, Key::Enter);
    assert!(menu_open(&h, language), "Enter opens the menu from the focused end button");
    assert!(h.state().grid.context_menu.is_none());
    assert!(h.state().editor.is_none());

    let before = visible_stats(&h, language);
    press_key(&mut h, Key::ArrowDown);
    press_space(&mut h);
    let first_changed = changed_stats(&before, &visible_stats(&h, language));
    assert_eq!(first_changed.len(), 1, "ArrowDown then Space toggles one row: {first_changed:?}");
    assert!(menu_open(&h, language), "Space in the check list leaves the menu open");
    assert_eq!(h.state().grid.context_menu, None, "the arrows never reach the grid while the menu is open");

    press_space(&mut h);
    assert_eq!(visible_stats(&h, language), before, "Space toggles the highlighted row back on");
    assert!(menu_open(&h, language));

    press_key(&mut h, Key::ArrowDown);
    press_key(&mut h, Key::Enter);
    let second_changed = changed_stats(&before, &visible_stats(&h, language));
    assert_eq!(second_changed.len(), 1, "ArrowDown then Enter toggles the next row: {second_changed:?}");
    assert_ne!(second_changed[0], first_changed[0], "the arrow moved to a different row");
    assert!(menu_open(&h, language));

    press_key(&mut h, Key::Escape);
    assert!(!menu_open(&h, language), "Escape closes the status menu");
    assert!(h.get_by_role_and_label(Role::Button, button).is_focused(), "Escape returns focus to the end button");

    press_key_with(&mut h, Key::F10, Modifiers::SHIFT);
    assert!(menu_open(&h, language), "Shift+F10 on the focused end button opens the status menu");
    assert!(h.state().grid.context_menu.is_none(), "Shift+F10 on the status button must not open the cell menu");
    press_key(&mut h, Key::Escape);
    assert!(!menu_open(&h, language));
    assert!(h.get_by_role_and_label(Role::Button, button).is_focused(), "Escape again returns focus to the end button");
}

#[test]
fn grid_shift_f10_still_opens_the_cell_menu() {
    let language = Language::En;
    let mut h = default_harness(session_with_grid_selection());
    press_key_with(&mut h, Key::F10, Modifiers::SHIFT);
    assert!(h.state().grid.context_menu.is_some(), "Shift+F10 from the grid opens the cell menu");
    assert!(!menu_open(&h, language), "Shift+F10 from the grid must not be stolen by the status bar");
    assert_eq!(active_cell(&h), "B3");
    assert!(h.state().editor.is_none());
}

#[test]
fn the_view_tab_status_bar_button_opens_the_same_menu_without_hiding_the_bar() {
    for language in [Language::En, Language::Zh] {
        let ui = UiState { language, ..Default::default() };
        let mut h = harness(session_with_values(), ui, vec2(1200.0, 800.0));
        h.state_mut().run("ui.ribbonTab", json!({"tab": "View"})).unwrap();
        h.run_steps(4);
        let label = localized(language, "Status Bar", "状态栏");
        let button = h.get_by_role_and_label(Role::Button, label);
        let rect = button.rect();
        assert!(rect.width() > 0.0 && rect.height() > 0.0, "{language:?}: View > Show has a real Status Bar button: {rect:?}");
        assert!(h.ctx.content_rect().contains(rect.center()), "{language:?}: the Status Bar button is inside the window: {rect:?}");
        button.focus();
        h.run_steps(2);
        assert!(h.get_by_role_and_label(Role::Button, label).is_focused(), "{language:?}: the Status Bar button takes keyboard focus");

        h.get_by_role_and_label(Role::Button, label).click();
        h.run_steps(4);
        assert!(menu_open(&h, language), "{language:?}: clicking View's Status Bar button opens the customization menu");
        assert!(h.state().ui.status_bar, "{language:?}: clicking the View button never hides the whole status bar");
        assert!(
            h.query_all_by_role_and_label(Role::Button, customize_label(language)).next().is_some(),
            "{language:?}: the status bar stays drawn with its end button"
        );
        assert!(visible_stats(&h, language).contains(&0), "{language:?}: the status bar figures stay painted behind the menu");
        assert_menu_has_all_rows(&h, language);
        press_key(&mut h, Key::Escape);
        assert!(!menu_open(&h, language));
        assert!(h.state().ui.status_bar, "{language:?}: closing the menu leaves the whole bar visible");
        assert!(
            h.get_by_role_and_label(Role::Button, label).is_focused(),
            "{language:?}: Escape returns focus to the View entry that opened the menu"
        );
    }
}

#[test]
fn f10_w_b_opens_the_status_menu_and_grid_arrows_resume_after_escape() {
    let language = Language::En;
    let mut h = default_harness(session_with_grid_selection());
    assert_eq!(active_cell(&h), "B3");

    // F6 is not part of this command and must stay untouched.
    tip_key(&mut h, Key::F6);
    assert!(!menu_open(&h, language), "F6 must not open the status menu");
    assert_eq!(active_cell(&h), "B3", "F6 must not move the cell selection");
    assert!(h.state().grid.context_menu.is_none());

    tip_key(&mut h, Key::F10);
    tip_letter(&mut h, Key::W);
    assert_eq!(h.state().ui.ribbon_tab, "View", "W switches to the View tab");
    tip_letter(&mut h, Key::B);
    assert!(menu_open(&h, language), "F10 W B from the grid opens the status customization menu");
    assert!(h.state().grid.context_menu.is_none(), "F10 W B does not open the cell menu");

    let before = h.state().ui.status_stats();
    press_key(&mut h, Key::ArrowDown);
    press_space(&mut h);
    let after = h.state().ui.status_stats();
    let changed: Vec<usize> = (0..6).filter(|&index| before[index] != after[index]).collect();
    assert_eq!(changed.len(), 1, "the F10 W B menu toggles exactly one check: {before:?} -> {after:?}");
    assert!(menu_open(&h, language), "toggling a check keeps the menu open");
    assert_eq!(active_cell(&h), "B3", "arrow keys in the status menu do not move the grid selection");

    press_key(&mut h, Key::Escape);
    assert!(!menu_open(&h, language), "Escape closes the F10 W B menu");
    assert_eq!(active_cell(&h), "B3", "closing the menu does not move the selection");
    press_key(&mut h, Key::ArrowRight);
    assert_eq!(active_cell(&h), "C3", "grid arrow keys resume after the menu closes");
}

#[test]
fn f10_w_b_opens_the_menu_from_view_active_hidden_and_collapsed_states() {
    let language = Language::En;
    let mut configs: Vec<(&str, UiState)> = Vec::new();
    {
        let ui = UiState { ribbon_tab: "View".into(), ..Default::default() };
        configs.push(("View tab active", ui));
    }
    {
        let ui = UiState { status_bar: false, ..Default::default() };
        configs.push(("legacy hidden status bar", ui));
    }
    {
        let ui = UiState { ribbon_collapsed: true, ..Default::default() };
        configs.push(("collapsed ribbon", ui));
    }
    {
        let ui = UiState { status_bar: false, ribbon_collapsed: true, ..Default::default() };
        configs.push(("legacy hidden bar and collapsed ribbon", ui));
    }
    for (name, ui) in configs {
        let status_bar = ui.status_bar;
        let mut h = harness(session_with_grid_selection(), ui, vec2(1200.0, 800.0));
        tip_key(&mut h, Key::F10);
        tip_letter(&mut h, Key::W);
        tip_letter(&mut h, Key::B);
        assert!(menu_open(&h, language), "{name}: F10 W B opens the status customization menu");
        assert!(h.query_all_by_role_and_label(Role::Button, reset_dialogs_label(language)).next().is_some(), "{name}: the same 15-row menu is shown");
        assert_eq!(h.state().ui.status_bar, status_bar, "{name}: opening the menu does not flip the bar visibility");
        assert!(h.state().grid.context_menu.is_none(), "{name}: F10 W B never opens the cell menu");
        assert_eq!(active_cell(&h), "B3", "{name}: opening the menu leaves the grid selection alone");
        press_key(&mut h, Key::Escape);
        assert!(!menu_open(&h, language), "{name}: Escape closes the menu");
        assert_eq!(h.state().ui.status_bar, status_bar, "{name}: closing the menu does not flip the bar visibility");
    }
}

#[test]
fn legacy_status_bar_false_is_not_flipped_until_reset_restores_the_bar() {
    let language = Language::En;
    let ui: UiState = serde_json::from_str(
        r#"{
            "dark": true,
            "autosave": true,
            "statusBar": false,
            "paneWidths": {"comments": 400},
            "dialogPositions": {"find": {"x": 100, "y": 80}}
        }"#,
    )
    .unwrap();
    assert!(!ui.status_bar, "the old config loads Status Bar off");
    let mut h = harness(session_with_values(), ui, vec2(1200.0, 800.0));
    assert!(!h.state().ui.status_bar, "loading the old config keeps Status Bar off");
    assert!(h.query_all_by_role_and_label(Role::Button, customize_label(language)).next().is_none(), "no bar is drawn");
    assert!(!painted_has_exact(&h, "Ready"), "the hidden bar paints no mode");
    let saved: UiState = serde_json::from_str(&serde_json::to_string(&h.state().ui).unwrap()).unwrap();
    assert!(!saved.status_bar, "the old false value is not silently rewritten to true at startup");
    assert!(saved.dark && saved.autosave, "old unrelated preferences survive");
    assert_eq!(ui_json(&h)["paneWidths"]["comments"].as_f64(), Some(400.0));
    assert_eq!(ui_json(&h)["dialogPositions"]["find"]["x"].as_f64(), Some(100.0));

    tip_key(&mut h, Key::F10);
    tip_letter(&mut h, Key::W);
    tip_letter(&mut h, Key::B);
    assert!(menu_open(&h, language), "F10 W B opens the menu even when the whole bar is hidden");
    press_key(&mut h, Key::Escape);
    assert!(!menu_open(&h, language));
    assert!(!h.state().ui.status_bar, "opening and closing the menu does not flip the old false preference");
    let saved: UiState = serde_json::from_str(&serde_json::to_string(&h.state().ui).unwrap()).unwrap();
    assert!(!saved.status_bar);

    // The geometry resets clear only their own map and do not turn the hidden bar back on.
    tip_key(&mut h, Key::F10);
    tip_letter(&mut h, Key::W);
    tip_letter(&mut h, Key::B);
    assert!(menu_open(&h, language));
    h.get_by_role_and_label(Role::Button, reset_pane_label(language)).click();
    h.run_steps(4);
    close_menu_if_open(&mut h, language);
    assert!(!h.state().ui.status_bar, "Reset Pane Widths does not restore a legacy hidden bar");
    assert_eq!(ui_json(&h)["paneWidths"], json!({}));
    assert_eq!(ui_json(&h)["dialogPositions"]["find"]["x"].as_f64(), Some(100.0));

    tip_key(&mut h, Key::F10);
    tip_letter(&mut h, Key::W);
    tip_letter(&mut h, Key::B);
    assert!(menu_open(&h, language));
    h.get_by_role_and_label(Role::Button, reset_dialogs_label(language)).click();
    h.run_steps(4);
    close_menu_if_open(&mut h, language);
    assert!(!h.state().ui.status_bar, "Reset Dialog Positions does not restore a legacy hidden bar");
    assert_eq!(ui_json(&h)["dialogPositions"], json!({}));
    assert!(ui_json(&h)["dark"].as_bool() == Some(true) && ui_json(&h)["autosave"].as_bool() == Some(true));

    tip_key(&mut h, Key::F10);
    tip_letter(&mut h, Key::W);
    tip_letter(&mut h, Key::B);
    assert!(menu_open(&h, language));
    h.get_by_role_and_label(Role::Button, reset_label(language)).click();
    h.run_steps(5);
    assert!(h.state().ui.status_bar, "Reset Status Bar restores the whole bar from an old false config");
    assert!(h.query_all_by_role_and_label(Role::Button, customize_label(language)).next().is_some(), "the restored bar carries its end button");
    assert_eq!(visible_stats(&h, language), vec![0, 1, 2], "restored figures use Excel's defaults");
    assert!(painted_contains(&h, "Sum:"), "the restored bar shows the default figures");
    assert!(h.state().ui.dark && h.state().ui.autosave, "Reset Status Bar does not touch unrelated preferences");
    let saved: UiState = serde_json::from_str(&serde_json::to_string(&h.state().ui).unwrap()).unwrap();
    assert!(saved.status_bar, "the explicit reset persists the restored bar");
}

#[test]
fn mouse_and_keyboard_toggle_status_groups_immediately() {
    let language = Language::En;

    // Mouse: open the menu from the end button and click each group.
    let mut h = default_harness(session_with_values());
    let full_view = view_shortcut_shape_count(&h, language);
    assert!(full_view >= 3, "the three view shortcut icons are painted: {full_view}");
    open_menu_with_button(&mut h, language);
    click_menu_row(&mut h, view_shortcuts_label(language), language);
    press_key(&mut h, Key::Escape);
    let hidden_view = view_shortcut_shape_count(&h, language);
    assert!(full_view >= hidden_view + 3, "View Shortcuts disappears immediately: {full_view} -> {hidden_view}");

    open_menu_with_button(&mut h, language);
    click_menu_row(&mut h, view_shortcuts_label(language), language);
    press_key(&mut h, Key::Escape);
    assert_eq!(view_shortcut_shape_count(&h, language), full_view, "View Shortcuts returns immediately");

    open_menu_with_button(&mut h, language);
    click_menu_row(&mut h, "Zoom", language);
    assert!(status_node_rect(&h, "100%", language).is_none(), "Zoom disappears immediately while the menu is open");
    assert!(menu_open(&h, language));
    click_menu_row(&mut h, "Zoom", language);
    assert!(status_node_rect(&h, "100%", language).is_some(), "Zoom returns immediately");
    click_menu_row(&mut h, "Accessibility", language);
    assert!(!status_entry_present(&h, language), "Accessibility disappears immediately");
    assert!(h.query_all_by_role_and_label(Role::Button, "Accessibility").next().is_some(), "the Accessibility menu row stays to switch it back on");
    click_menu_row(&mut h, "Accessibility", language);
    assert!(status_entry_present(&h, language), "Accessibility returns immediately");
    press_key(&mut h, Key::Escape);

    // Keyboard: arrows + Space/Enter switch the same groups.
    let mut h = default_harness(session_with_values());
    let full_view = view_shortcut_shape_count(&h, language);
    focus_and_open_menu(&mut h, language);
    for _ in 0..10 {
        press_key(&mut h, Key::ArrowDown);
    }
    press_space(&mut h);
    press_key(&mut h, Key::Escape);
    let hidden_view = view_shortcut_shape_count(&h, language);
    assert!(full_view >= hidden_view + 3, "keyboard Space hides View Shortcuts: {full_view} -> {hidden_view}");

    focus_and_open_menu(&mut h, language);
    for _ in 0..11 {
        press_key(&mut h, Key::ArrowDown);
    }
    press_space(&mut h);
    assert!(status_node_rect(&h, "100%", language).is_none(), "keyboard Space hides Zoom");
    assert!(menu_open(&h, language));
    press_space(&mut h);
    assert!(status_node_rect(&h, "100%", language).is_some(), "keyboard Space shows Zoom again");
    press_key(&mut h, Key::Escape);

    focus_and_open_menu(&mut h, language);
    for _ in 0..12 {
        press_key(&mut h, Key::ArrowDown);
    }
    press_space(&mut h);
    assert!(!status_entry_present(&h, language), "keyboard Space hides Accessibility");
    assert!(menu_open(&h, language));
    press_key(&mut h, Key::Enter);
    assert!(status_entry_present(&h, language), "keyboard Enter shows Accessibility again");
    press_key(&mut h, Key::Escape);
    assert!(!menu_open(&h, language));
}

#[test]
fn blocking_statuses_stay_visible_when_every_optional_group_is_hidden() {
    let language = Language::En;
    let mut session = Session::new();
    session.new_workbook();
    session.execute("sheet.rename", json!({"sheet": 0, "name": "Data"})).unwrap();
    session.execute("cell.set", json!({"cell": "A1", "input": "=A1"})).unwrap();
    assert!(!session.active().unwrap().calc.circular.is_empty(), "the circular reference is recorded");
    let mut h = harness(session, UiState::default(), vec2(1200.0, 800.0));

    open_menu_with_button(&mut h, language);
    for (index, label) in stat_labels(language).into_iter().enumerate() {
        if visible_stats(&h, language).contains(&index) {
            click_menu_row(&mut h, &label, language);
        }
    }
    click_menu_row(&mut h, view_shortcuts_label(language), language);
    click_menu_row(&mut h, "Zoom", language);
    click_menu_row(&mut h, "Accessibility", language);
    press_key(&mut h, Key::Escape);
    assert!(visible_stats(&h, language).is_empty(), "every optional figure is off");
    assert!(!painted_contains(&h, "Sum:"));
    assert!(status_node_rect(&h, "100%", language).is_none());
    assert!(!status_entry_present(&h, language));
    let button = h.get_by_role_and_label(Role::Button, customize_label(language));
    button.focus();
    h.run_steps(2);
    assert!(h.get_by_role_and_label(Role::Button, customize_label(language)).is_focused(), "the end entry stays reachable with everything hidden");

    h.state_mut().busy = Some(Busy { label: "Saving".into(), fraction: Some(0.5), started: 0.0, detail: String::new(), modal: false });
    h.state_mut().session.mode = Mode::Edit;
    h.run_steps(3);
    let texts = status_bar_texts(&h, language);
    assert!(texts.iter().any(|text| text == "Edit"), "the application mode cannot be hidden: {texts:?}");
    assert!(texts.iter().any(|text| text == "Saving"), "the busy status cannot be hidden: {texts:?}");
    assert!(texts.iter().any(|text| text.contains("Circular References:")), "the circular reference warning cannot be hidden: {texts:?}");
}

#[test]
fn status_preferences_survive_serialization_into_a_fresh_harness() {
    let language = Language::En;
    let ui = UiState { dark: true, autosave: true, ribbon_tab: "Data".into(), ..Default::default() };
    let mut h = harness(session_with_values(), ui, vec2(1200.0, 800.0));
    open_menu_with_button(&mut h, language);
    click_menu_row(&mut h, "Sum", language);
    click_menu_row(&mut h, "Average", language);
    click_menu_row(&mut h, "Count", language);
    click_menu_row(&mut h, "Min", language);
    click_menu_row(&mut h, view_shortcuts_label(language), language);
    click_menu_row(&mut h, "Zoom", language);
    click_menu_row(&mut h, "Accessibility", language);
    press_key(&mut h, Key::Escape);
    assert_eq!(visible_stats(&h, language), vec![4], "only Min is left on");
    assert!(painted_contains(&h, "Min:"), "Min shows after being turned on");
    assert!(!painted_contains(&h, "Sum:"));
    assert!(!painted_contains(&h, "Average:"));
    assert!(!painted_contains(&h, "Count:"));
    assert!(status_node_rect(&h, "100%", language).is_none());
    assert!(!status_entry_present(&h, language));

    let serialized = serde_json::to_string(&h.state().ui).unwrap();
    let restored: UiState = serde_json::from_str(&serialized).unwrap();
    let mut h2 = harness(session_with_values(), restored, vec2(1200.0, 800.0));
    assert_eq!(visible_stats(&h2, language), vec![4], "the chosen figures survive serialization");
    assert!(h2.state().ui.dark && h2.state().ui.autosave, "unrelated preferences survive serialization");
    assert_eq!(h2.state().ui.ribbon_tab, "Data");
    assert!(painted_contains(&h2, "Min:"));
    assert!(!painted_contains(&h2, "Sum:"));
    assert!(!painted_contains(&h2, "Average:"));
    assert!(!painted_contains(&h2, "Count:"));
    assert!(status_node_rect(&h2, "100%", language).is_none(), "the closed Zoom group is restored from the saved preference");
    assert!(!status_entry_present(&h2, language), "the closed Accessibility group is restored from the saved preference");

    // Bring the two groups needed as geometry anchors back on; View Shortcuts must still be off.
    open_menu_with_button(&mut h2, language);
    click_menu_row(&mut h2, "Zoom", language);
    click_menu_row(&mut h2, "Accessibility", language);
    press_key(&mut h2, Key::Escape);
    assert!(status_node_rect(&h2, "100%", language).is_some());
    assert!(status_entry_present(&h2, language));
    let hidden_view = view_shortcut_shape_count(&h2, language);
    open_menu_with_button(&mut h2, language);
    click_menu_row(&mut h2, view_shortcuts_label(language), language);
    press_key(&mut h2, Key::Escape);
    let shown_view = view_shortcut_shape_count(&h2, language);
    assert!(
        shown_view >= hidden_view + 3,
        "View Shortcuts was still closed after the reload and appears only when switched back on: {hidden_view} -> {shown_view}"
    );
}

#[test]
fn old_ui_without_status_fields_uses_safe_defaults() {
    let ui: UiState = serde_json::from_str(r#"{"dark": true}"#).unwrap();
    assert!(ui.dark);
    assert!(ui.status_bar, "an old ui.json without statusBar defaults the bar on");
    let h = harness(session_with_values(), ui, vec2(1200.0, 800.0));
    assert_eq!(visible_stats(&h, Language::En), vec![0, 1, 2]);
    assert!(h.query_all_by_role_and_label(Role::Button, customize_label(Language::En)).next().is_some());
    assert!(painted_contains(&h, "Sum:"));
    assert!(painted_contains(&h, "Average:"));
    assert!(painted_contains(&h, "Count:"));
    assert!(!painted_contains(&h, "Min:"));
    assert!(status_node_rect(&h, "100%", Language::En).is_some());
    assert!(status_entry_present(&h, Language::En));
    assert!(view_shortcut_shape_count(&h, Language::En) >= 3);
}

#[test]
fn reset_status_bar_restores_defaults_without_changing_other_preferences() {
    let language = Language::En;
    let ui = UiState { dark: true, autosave: true, ribbon_tab: "Data".into(), interface_scale: 125, ..Default::default() };
    let mut h = harness(session_with_values(), ui, vec2(1200.0, 800.0));
    let before = serde_json::to_value(&h.state().ui).unwrap();

    open_menu_with_button(&mut h, language);
    for label in ["Sum", "Average", "Count"] {
        click_menu_row(&mut h, label, language);
    }
    click_menu_row(&mut h, view_shortcuts_label(language), language);
    click_menu_row(&mut h, "Zoom", language);
    click_menu_row(&mut h, "Accessibility", language);
    press_key(&mut h, Key::Escape);
    assert!(visible_stats(&h, language).is_empty(), "all figures can be hidden");
    assert!(!painted_contains(&h, "Sum:"));
    assert!(!painted_contains(&h, "Average:"));
    assert!(!painted_contains(&h, "Count:"));
    assert!(status_node_rect(&h, "100%", language).is_none());
    assert!(!status_entry_present(&h, language));

    // With the figures gone, the end button is the recovery entry and still opens the menu.
    focus_and_open_menu(&mut h, language);
    click_menu_row(&mut h, reset_label(language), language);
    h.run_steps(3);
    assert!(!menu_open(&h, language), "Reset Status Bar closes the menu");
    assert!(h.get_by_role_and_label(Role::Button, customize_label(language)).is_focused(), "Reset Status Bar returns focus to the end button");
    assert_eq!(visible_stats(&h, language), vec![0, 1, 2], "reset restores Excel's default figures");
    assert!(painted_contains(&h, "Sum:"));
    assert!(painted_contains(&h, "Average:"));
    assert!(painted_contains(&h, "Count:"));
    assert!(!painted_contains(&h, "Min:"));
    assert!(status_node_rect(&h, "100%", language).is_some());
    assert!(status_entry_present(&h, language));
    assert!(view_shortcut_shape_count(&h, language) >= 3);
    assert!(h.state().ui.status_bar);
    assert!(h.state().ui.dark && h.state().ui.autosave);
    assert_eq!(h.state().ui.ribbon_tab, "Data");
    assert_eq!(h.state().ui.interface_scale, 125);
    assert_eq!(serde_json::to_value(&h.state().ui).unwrap(), before, "Reset Status Bar restores only the status bar's own preferences");
}

#[test]
fn three_resets_are_independent_and_home_end_cover_the_fifteen_rows() {
    let language = Language::En;
    let seeded = r#"{
        "dark": true,
        "autosave": true,
        "paneWidths": {"comments": 400, "watch": 350},
        "dialogPositions": {"find": {"x": 100, "y": 80}, "goTo": {"x": 120, "y": 90}},
        "statusBarItems": {
            "sum": false, "average": true, "count": true, "numericalCount": false,
            "min": true, "max": false, "viewSwitch": true, "zoom": true, "accessibility": true
        }
    }"#;
    let ui: UiState = serde_json::from_str(seeded).unwrap();
    let mut h = harness(session_with_values(), ui, vec2(1200.0, 800.0));
    let before = ui_json(&h);
    assert_eq!(before["paneWidths"]["comments"].as_f64(), Some(400.0));
    assert_eq!(before["paneWidths"]["watch"].as_f64(), Some(350.0));
    assert_eq!(before["dialogPositions"]["find"]["x"].as_f64(), Some(100.0));
    assert_eq!(before["dialogPositions"]["find"]["y"].as_f64(), Some(80.0));
    assert_eq!(before["dialogPositions"]["goTo"]["x"].as_f64(), Some(120.0));
    assert_eq!(before["dialogPositions"]["goTo"]["y"].as_f64(), Some(90.0));
    assert_eq!(visible_stats(&h, language), vec![1, 2, 4], "the seeded status items load");

    let default_items = json!({
        "sum": true, "average": true, "count": true, "numericalCount": false,
        "min": false, "max": false, "viewSwitch": true, "zoom": true, "accessibility": true,
        "numberFormat": "thousand"
    });

    // Reset Status Bar restores only the status items and the whole-bar switch.
    open_menu_with_button(&mut h, language);
    click_menu_row(&mut h, reset_label(language), language);
    h.run_steps(3);
    assert!(!menu_open(&h, language), "Reset Status Bar closes the menu");
    let after = ui_json(&h);
    assert_eq!(after["statusBarItems"], default_items, "Reset Status Bar restores the 9 display items and the default number format");
    assert_eq!(after["statusBar"], json!(true));
    assert_eq!(visible_stats(&h, language), vec![0, 1, 2]);
    assert_eq!(after["paneWidths"]["comments"].as_f64(), Some(400.0), "Reset Status Bar leaves pane widths alone");
    assert_eq!(after["paneWidths"]["watch"].as_f64(), Some(350.0));
    assert_eq!(after["dialogPositions"]["find"]["x"].as_f64(), Some(100.0), "Reset Status Bar leaves dialog positions alone");
    assert_eq!(after["dialogPositions"]["goTo"]["y"].as_f64(), Some(90.0));
    assert!(after["dark"].as_bool() == Some(true) && after["autosave"].as_bool() == Some(true));

    // Reset Pane Widths clears the whole map and nothing else.
    open_menu_with_button(&mut h, language);
    click_menu_row(&mut h, reset_pane_label(language), language);
    h.run_steps(3);
    assert!(!menu_open(&h, language), "Reset Pane Widths closes the menu");
    let after = ui_json(&h);
    assert_eq!(after["paneWidths"], json!({}), "Reset Pane Widths clears every remembered pane width");
    assert_eq!(after["dialogPositions"]["find"]["x"].as_f64(), Some(100.0), "Reset Pane Widths leaves dialog positions alone");
    assert_eq!(after["dialogPositions"]["goTo"]["y"].as_f64(), Some(90.0));
    assert_eq!(after["statusBarItems"], default_items, "Reset Pane Widths leaves display items alone");
    assert_eq!(after["statusBar"], json!(true));

    // End selects the last of the 15 rows: Reset Dialog Positions, not Reset Status Bar or Pane Widths.
    open_menu_with_button(&mut h, language);
    press_key(&mut h, Key::End);
    press_key(&mut h, Key::Enter);
    h.run_steps(3);
    assert!(!menu_open(&h, language), "End-Enter on a reset row closes the menu");
    let after = ui_json(&h);
    assert_eq!(after["dialogPositions"], json!({}), "End selected the last row: Reset Dialog Positions");
    assert_eq!(after["paneWidths"], json!({}));
    assert_eq!(after["statusBarItems"], default_items, "Reset Dialog Positions leaves display items alone");
    assert_eq!(after["statusBar"], json!(true));
    assert!(after["dark"].as_bool() == Some(true) && after["autosave"].as_bool() == Some(true));

    // End then Home moves from the last row to the first of the 15 rows: Sum, so Space toggles Sum off.
    open_menu_with_button(&mut h, language);
    press_key(&mut h, Key::End);
    press_key(&mut h, Key::Home);
    press_space(&mut h);
    assert!(menu_open(&h, language), "toggling the first row keeps the menu open");
    assert_eq!(visible_stats(&h, language), vec![1, 2], "Home selected the first row Sum");
    let after = ui_json(&h);
    let mut expected = default_items.clone();
    expected["sum"] = json!(false);
    assert_eq!(after["statusBarItems"], expected, "Space on Home's row toggles only Sum");
    close_menu_if_open(&mut h, language);
}

#[test]
fn narrow_window_and_large_interface_scale_keep_the_menu_reachable() {
    let language = Language::En;
    for scale in [100u16, 200] {
        // Both scales start with the real expanded preference. At 320x210 logical the ribbon
        // gives up its band temporarily so the bottom rows stay on screen; this test checks the
        // status bar is then, and only then, reachable without the preference changing.
        let ui = UiState { interface_scale: scale, ribbon_collapsed: false, ..Default::default() };
        let mut h = harness(session_with_values(), ui, vec2(640.0, 420.0));
        assert!(!h.state().ui.ribbon_collapsed, "{scale}%: the height fallback must not write the ribbon preference");
        let content = h.ctx.content_rect();
        let button = h.get_by_role_and_label(Role::Button, customize_label(language));
        let rect = button.rect();
        assert!(rect.width() > 0.0 && rect.height() > 0.0, "{scale}%: the end button is drawn: {rect:?}");
        assert!(within(content, rect), "{scale}%: the end button stays inside the window: {rect:?} in {content:?}");
        button.focus();
        h.run_steps(2);
        assert!(h.get_by_role_and_label(Role::Button, customize_label(language)).is_focused(), "{scale}%: the end button takes focus");
        press_key(&mut h, Key::Enter);
        assert!(menu_open(&h, language), "{scale}%: the menu opens in a 640x420 window");
        let sum = menu_row_rect(&h, "Sum", language).expect("the first menu row is drawn");
        assert!(within(content, sum), "{scale}%: the menu is on screen: {sum:?} in {content:?}");
        // End walks to the 12th row and scrolls it into the window; Home returns to Sum.
        press_key(&mut h, Key::End);
        h.run_steps(4);
        let last = menu_row_rect(&h, reset_dialogs_label(language), language).expect("the last of the 12 rows is drawn");
        assert!(within(content, last), "{scale}%: End scrolls Reset Dialog Positions on screen: {last:?} in {content:?}");
        press_key(&mut h, Key::Home);
        h.run_steps(4);
        let first = menu_row_rect(&h, "Sum", language).expect("the first row is drawn after Home");
        assert!(within(content, first), "{scale}%: Home scrolls back to Sum: {first:?} in {content:?}");
        assert!(menu_open(&h, language));
        press_space(&mut h);
        assert!(menu_open(&h, language), "{scale}%: the open menu takes a choice");
        press_key(&mut h, Key::Escape);
        assert!(!menu_open(&h, language));
        assert!(h.get_by_role_and_label(Role::Button, customize_label(language)).is_focused());
        // Widen at normal scale: the first row (Sum) stays off, proving the narrow menu acted.
        h.state_mut().run("view.interfaceScale", json!({"percent": 100})).unwrap();
        h.set_size(vec2(1200.0, 800.0));
        h.run_steps(4);
        assert!(!visible_stats(&h, language).contains(&0), "{scale}%: the menu toggle took effect");
    }
}

#[test]
fn f10_w_b_works_at_320x210_with_collapsed_ribbon_and_returns_to_grid() {
    let language = Language::En;
    let ui: UiState = serde_json::from_str(
        r#"{
            "interfaceScale": 200,
            "ribbonCollapsed": true,
            "dialogPositions": {"find": {"x": 100, "y": 80}}
        }"#,
    )
    .unwrap();
    let mut h = harness(session_with_grid_selection(), ui, vec2(640.0, 420.0));
    let content = h.ctx.content_rect();
    let before = ui_json(&h);
    assert_eq!(before["dialogPositions"]["find"]["x"].as_f64(), Some(100.0));
    assert_eq!(active_cell(&h), "B3");

    tip_key(&mut h, Key::F10);
    tip_letter(&mut h, Key::W);
    tip_letter(&mut h, Key::B);
    assert!(menu_open(&h, language), "F10 W B opens the status menu at 320x210 logical");
    let first = menu_row_rect(&h, "Sum", language).expect("the first actionable row is drawn");
    assert!(within(content, first), "the first actionable row is on screen at 320x210: {first:?} in {content:?}");

    press_key(&mut h, Key::End);
    h.run_steps(4);
    let last = menu_row_rect(&h, reset_dialogs_label(language), language).expect("the last actionable row is drawn after End");
    assert!(within(content, last), "End scrolls the last actionable row on screen at 320x210: {last:?} in {content:?}");
    press_key(&mut h, Key::Enter);
    h.run_steps(3);
    assert!(!menu_open(&h, language), "Enter on Reset Dialog Positions closes the menu");
    assert_eq!(ui_json(&h)["dialogPositions"], json!({}), "End + Enter really runs Reset Dialog Positions");
    assert_eq!(active_cell(&h), "B3", "resetting leaves the grid selection alone");
    press_key(&mut h, Key::ArrowRight);
    assert_eq!(active_cell(&h), "C3", "focus returns to the grid after the reset closes the menu");

    // Reopen from the grid and verify a check toggle also acts, then Escape returns to the grid.
    tip_key(&mut h, Key::F10);
    tip_letter(&mut h, Key::W);
    tip_letter(&mut h, Key::B);
    assert!(menu_open(&h, language));
    press_key(&mut h, Key::Home);
    press_space(&mut h);
    assert!(menu_open(&h, language), "toggling a check keeps the menu open at 320x210");
    let stats = h.state().ui.status_stats();
    assert!(!stats[0] && stats[1] && stats[2], "Home + Space really toggles Sum at 320x210: {stats:?}");
    press_key(&mut h, Key::Escape);
    assert!(!menu_open(&h, language));
    assert_eq!(active_cell(&h), "C3", "Escape leaves the grid selection alone");
    press_key(&mut h, Key::ArrowDown);
    assert_eq!(active_cell(&h), "C4", "Escape returns keyboard focus to the grid");
}

#[test]
fn status_menu_interactions_leave_scroll_selection_dirty_state_and_undo_untouched() {
    let language = Language::En;
    let mut h = default_harness(session_for_undo_invariant());
    h.state_mut().view_mut().unwrap().scroll = vec2(50.0, 40.0);
    h.run_steps(3);
    let a1 = CellRef::parse("A1").unwrap();
    let before_selection = h.state().session.active().unwrap().selection.clone();
    let before_scroll = h.state().view().scroll;
    let before_dirty = h.state().session.active().unwrap().is_dirty();
    let before_revision = h.state().session.active().unwrap().revision;
    let before_undo = h.state().session.active().unwrap().undo.len();
    let before_journal = h.state().session.journal.len();
    let before_value = h.state().session.active().unwrap().wb.active().unwrap().value(a1);
    assert!(before_dirty, "the edit leaves the workbook dirty");
    assert!(before_undo >= 1, "the edits leave an undo stack to protect");

    let unchanged = |h: &Harness| {
        let d = h.state().session.active().unwrap();
        assert_eq!(d.selection, before_selection, "selection is unchanged");
        assert_eq!(h.state().view().scroll, before_scroll, "scroll is unchanged");
        assert_eq!(d.is_dirty(), before_dirty, "dirty state is unchanged");
        assert_eq!(d.revision, before_revision, "the workbook revision is unchanged");
        assert_eq!(d.undo.len(), before_undo, "the undo stack is unchanged");
        assert_eq!(h.state().session.journal.len(), before_journal, "no command is journaled");
        assert_eq!(d.wb.active().unwrap().value(a1), before_value, "the cell value is unchanged");
    };

    // Right-click the figures, toggle a figure, close with Escape.
    h.get_by_label_contains("Sum:").click_secondary();
    h.run_steps(4);
    assert!(menu_open(&h, language));
    click_menu_row(&mut h, "Min", language);
    assert!(visible_stats(&h, language).contains(&4), "Min turned on");
    press_key(&mut h, Key::Escape);
    assert!(!menu_open(&h, language));
    unchanged(&h);

    // Keyboard open, toggle, and close.
    focus_and_open_menu(&mut h, language);
    let before_stats = visible_stats(&h, language);
    press_key(&mut h, Key::ArrowDown);
    press_space(&mut h);
    assert_eq!(changed_stats(&before_stats, &visible_stats(&h, language)).len(), 1);
    press_key(&mut h, Key::Escape);
    assert!(h.get_by_role_and_label(Role::Button, customize_label(language)).is_focused());
    unchanged(&h);

    // Mouse reset from the menu.
    open_menu_with_button(&mut h, language);
    click_menu_row(&mut h, reset_label(language), language);
    h.run_steps(3);
    if menu_open(&h, language) {
        press_key(&mut h, Key::Escape);
    }
    assert_eq!(visible_stats(&h, language), vec![0, 1, 2]);
    unchanged(&h);

    // The original edit is still there to undo.
    h.state_mut().run("edit.undo", json!({})).unwrap();
    h.run_steps(2);
    assert_eq!(
        h.state().session.active().unwrap().wb.active().unwrap().value(a1),
        Value::Empty,
        "the edit can still be undone after using the status menu"
    );
}

/// WPS (probed live 2026-12-30): while filter criteria hide rows, the status bar's left
/// end states the count — 「在 5 个记录中筛选出 1 个」. With no criteria it states nothing.
#[test]
fn status_bar_states_how_many_records_the_filter_leaves() {
    let filtered = {
        let mut session = Session::new();
        session.new_workbook();
        session
            .execute(
                "range.setValues",
                json!({"range": "A1", "values": [["Fruit", "Qty"], ["Apple", 2], ["Banana", 3], ["Cherry", 5], ["Apple", 4], ["Banana", 6]]}),
            )
            .unwrap();
        session.execute("data.filter", json!({"range": "A1:B6"})).unwrap();
        session.execute("data.filterBy", json!({"column": "B", "values": ["2"]})).unwrap();
        session
    };
    let h = default_harness(filtered);
    let texts = status_bar_texts(&h, Language::En);
    assert!(texts.iter().any(|t| t == "Filtered 1 of 5 records"), "the status bar states the filtered count: {texts:?}");

    // An installed filter with no criteria states nothing.
    let unfiltered = {
        let mut session = Session::new();
        session.new_workbook();
        session.execute("range.setValues", json!({"range": "A1", "values": [["Fruit", "Qty"], ["Apple", 2]]})).unwrap();
        session.execute("data.filter", json!({"range": "A1:B2"})).unwrap();
        session
    };
    let h = default_harness(unfiltered);
    let texts = status_bar_texts(&h, Language::En);
    assert!(!texts.iter().any(|t| t.contains("records")), "no criteria, no count: {texts:?}");
}

/// WPS (probed live 2026-12-30): the figures take one of three mutually exclusive number
/// formats chosen in the stats menu — Chinese units (888万8888), thousand separators
/// (8,888,888), ten-thousand separators (888 8888) — and no format is the plain digits.
#[test]
fn status_figures_take_the_chosen_number_format() {
    use cella_ui_egui::StatusNumberFormat;
    let cases = [
        (StatusNumberFormat::Thousand, "Sum: 8,888,888"),
        (StatusNumberFormat::ChineseUnits, "Sum: 888万8888"),
        (StatusNumberFormat::TenThousand, "Sum: 888 8888"),
        (StatusNumberFormat::Plain, "Sum: 8888888"),
    ];
    for (mode, want) in cases {
        let mut session = Session::new();
        session.new_workbook();
        session.execute("range.setValues", json!({"range": "A1", "values": [[1234567], [7654321]]})).unwrap();
        session.execute("selection.set", json!({"range": "A1:A2"})).unwrap();
        let mut ui = UiState::default();
        ui.status_bar_items.number_format = mode;
        let h = harness(session, ui, vec2(1200.0, 800.0));
        let texts = status_bar_texts(&h, Language::En);
        assert!(texts.iter().any(|t| t == want), "{mode:?} shows {want:?}: {texts:?}");
    }
}

/// The format rows are radios, as WPS keeps them: choosing Chinese units regroups the
/// figures at once, choosing it again returns to plain digits, and another format
/// replaces — never stacks on — the previous one.
#[test]
fn the_number_format_rows_are_radios_in_the_status_menu() {
    let language = Language::En;
    let mut session = Session::new();
    session.new_workbook();
    session.execute("range.setValues", json!({"range": "A1", "values": [[1234567], [7654321]]})).unwrap();
    session.execute("selection.set", json!({"range": "A1:A2"})).unwrap();
    let mut h = default_harness(session);
    let texts = status_bar_texts(&h, language);
    assert!(texts.iter().any(|t| t == "Sum: 8,888,888"), "the default format is the thousand separator: {texts:?}");

    open_menu_with_button(&mut h, language);
    click_menu_row(&mut h, "With Chinese Unit Separator", language);
    let texts = status_bar_texts(&h, language);
    assert!(texts.iter().any(|t| t == "Sum: 888万8888"), "Chinese units regroup at once: {texts:?}");
    assert!(menu_open(&h, language), "a format toggle keeps the menu open");

    click_menu_row(&mut h, "With Chinese Unit Separator", language);
    let texts = status_bar_texts(&h, language);
    assert!(texts.iter().any(|t| t == "Sum: 8888888"), "choosing it again returns to plain digits: {texts:?}");

    click_menu_row(&mut h, "Use Ten Thousand Separator", language);
    let texts = status_bar_texts(&h, language);
    assert!(texts.iter().any(|t| t == "Sum: 888 8888"), "ten-thousand groups replace, not stack: {texts:?}");
    press_key(&mut h, Key::Escape);
    assert!(!menu_open(&h, language));
}
