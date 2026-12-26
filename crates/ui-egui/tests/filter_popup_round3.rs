//! Round 3 overlay geometry: the filter menu sits below the title bar, inside the window edges,
//! and keeps its bottom action row fixed while the body scrolls.
//!
//! The menu is opened from a filter button in a left, centre and right column at 640x420. The
//! test reads the real window area from egui's Area state and measures the title bar from the
//! rendered layout, not from a new product API.

use std::sync::OnceLock;

use cella_engine::Session;
use cella_engine::core::CellRef;
use cella_ui_egui::i18n::Language;
use cella_ui_egui::{Chrome, SheetApp, grid};
use egui::accesskit::Role;
use egui::{Event, Modifiers, MouseWheelUnit, PointerButton, Pos2, Rect, TouchPhase, vec2};
use egui_kittest::kittest::Queryable as _;
use serde_json::json;

type Harness = egui_kittest::Harness<'static, SheetApp>;

fn harness(session: Session, size: egui::Vec2, language: Language, percent: u16) -> Harness {
    let mut h = egui_kittest::Harness::builder().with_size(size).build_ui_state(
        |ui, app: &mut SheetApp| {
            app.logic(ui.ctx());
            app.ui(ui);
        },
        {
            let mut app = SheetApp::new(session, Default::default());
            app.ui.language = language;
            app.ui.interface_scale = percent;
            app
        },
    );
    h.ctx.set_fonts(cella_ui_egui::theme::font_definitions());
    h.run_steps(6);
    h
}

/// The title bar's height in logical points, measured from the actual layout: the same ribbon
/// control moves up by exactly that amount when the host turns the title bar off.
fn title_bar_height() -> f32 {
    static HEIGHT: OnceLock<f32> = OnceLock::new();
    *HEIGHT.get_or_init(|| {
        let paste_top = |chrome: Chrome| {
            let mut session = Session::new();
            session.new_workbook();
            let mut app = SheetApp::new(session, Default::default());
            app.chrome = chrome;
            let mut h = egui_kittest::Harness::builder().with_size(vec2(1200.0, 800.0)).build_ui_state(
                |ui, app: &mut SheetApp| {
                    app.logic(ui.ctx());
                    app.ui(ui);
                },
                app,
            );
            h.run_steps(4);
            h.get_by_label("Paste").rect().top()
        };
        paste_top(Chrome::default()) - paste_top(Chrome { title_bar: false, file_tab: true })
    })
}

fn filter_workbook(logical_width: f32) -> Session {
    let mut s = Session::new();
    s.new_workbook();
    let col_w = ((logical_width - 64.0) / 12.0).max(20.0);
    let letters = ["A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L"];
    let mut rows = Vec::new();
    rows.push(letters.iter().map(|l| json!(format!("Col {l}"))).collect::<Vec<_>>());
    for i in 1..=30 {
        rows.push(letters.iter().map(|l| json!(format!("{l}-{i:02}"))).collect::<Vec<_>>());
    }
    s.execute("range.setValues", json!({"range": "A1", "values": rows})).unwrap();
    s.execute("home.columnWidth", json!({"cols": "A:L", "width": col_w})).unwrap();
    s.execute("data.filter", json!({"range": "A1:L31"})).unwrap();
    s
}

fn filter_button_center(h: &Harness, address: &str) -> Pos2 {
    let app = h.state();
    let sh = app.session.active().unwrap().wb.active().unwrap();
    let rect = app.grid.rect.unwrap_or_else(|| h.ctx.content_rect());
    let geo = grid::Geo::new(sh, rect, app.view().scroll);
    grid::filter_button_rect(&geo, sh, CellRef::parse(address).unwrap()).center()
}

fn click_pointer(h: &mut Harness, at: Pos2) {
    h.input_mut().events.push(Event::PointerMoved(at));
    for pressed in [true, false] {
        h.input_mut().events.push(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    }
    h.run_steps(4);
}

fn open_filter_menu(h: &mut Harness, address: &str) {
    let button = filter_button_center(h, address);
    click_pointer(h, button);
    assert!(h.state().grid.filter_menu.is_some(), "the filter menu opens on {address}");
}

fn filter_trigger_hittable(h: &Harness, address: &str) -> bool {
    let trigger = filter_button_center(h, address);
    let screen = h.ctx.content_rect();
    screen.contains(trigger) && h.state().grid.rect.is_some_and(|r| r.contains(trigger))
}

/// Collapses the ribbon with a real mouse click on the active tab (the existing tab-row
/// behaviour), not by writing the state first.
fn collapse_by_active_tab(h: &mut Harness) -> bool {
    let language = h.state().ui.language;
    let tab = h.state().ui.ribbon_tab.clone();
    let title_bottom = h.ctx.content_rect().top() + title_bar_height();
    let rect = h
        .query_all_by_label(language.tr(&tab))
        .map(|n| n.rect())
        .find(|r| r.top() >= title_bottom - 1.0 && r.top() < title_bottom + 40.0 && r.bottom() <= title_bottom + 41.0);
    if let Some(rect) = rect {
        click_pointer(h, rect.center());
        return h.state().ui.ribbon_collapsed;
    }
    false
}

/// Opens the filter menu the way the matrix records it:
///
/// 1. a real pointer click on the filter button when it is on screen;
/// 2. otherwise a real mouse click on the active tab to collapse the ribbon, settle, and click the
///    now-visible filter button;
/// 3. only if that click path is unavailable, write the existing collapsed preference and click;
///    and only if the button is still off screen, fall back to the existing grid.filter_menu state
///    at the button's position so the overlay geometry is still measured.
///
/// Returns how it was opened so the matrix can record it.
fn open_filter_menu_anywhere(h: &mut Harness, address: &str, col: u32) -> &'static str {
    if filter_trigger_hittable(h, address) {
        open_filter_menu(h, address);
        return "click";
    }
    if collapse_by_active_tab(h) && filter_trigger_hittable(h, address) {
        open_filter_menu(h, address);
        return "tab-collapsed-click";
    }
    if !h.state().ui.ribbon_collapsed {
        h.state_mut().ui.ribbon_collapsed = true;
        h.run_steps(4);
    }
    if filter_trigger_hittable(h, address) {
        open_filter_menu(h, address);
        return "state-collapsed-click";
    }
    let at = filter_button_center(h, address);
    h.state_mut().grid.filter_menu = Some((col, 0, at));
    h.run_steps(4);
    assert!(h.state().grid.filter_menu.is_some(), "the filter menu state opens on {address}");
    "state"
}

fn menu_rect(h: &Harness) -> Rect {
    h.ctx.memory(|m| m.area_rect(egui::Id::unique("filter_menu"))).expect("the filter menu has drawn its Area")
}

fn same_rect(a: Rect, b: Rect) -> bool {
    (a.min - b.min).length() <= 0.5 && (a.max - b.max).length() <= 0.5
}

#[test]
fn the_filter_menu_opens_below_the_title_bar_and_keeps_its_footer_fixed() {
    for (address, side) in [("A1", "left"), ("F1", "centre"), ("L1", "right")] {
        let mut h = harness(filter_workbook(640.0), vec2(640.0, 420.0), Language::En, 100);
        let journal_before = h.state().session.journal.len();
        let undo_before = h.state().session.doc().expect("document").undo.len();
        open_filter_menu(&mut h, address);
        assert!(h.get_all_by_role(Role::TextInput).any(|n| n.is_focused()), "{side} anchor: the filter menu's search field takes focus on open");

        let screen = h.ctx.content_rect();
        let title_bottom = screen.top() + title_bar_height();
        let menu = menu_rect(&h);
        assert!(
            menu.top() >= title_bottom + 8.0 - 0.5,
            "{side} anchor: the menu top {} covers the title bar (bottom {title_bottom}) and its 8 px gap",
            menu.top()
        );
        assert!(
            !menu.intersects(Rect::from_min_max(screen.min, egui::pos2(screen.right(), title_bottom))),
            "{side}: the menu covers the title bar: {menu:?}"
        );
        assert!(menu.left() >= screen.left() + 8.0 - 0.5, "{side}: menu leaves the left edge: {menu:?} in {screen:?}");
        assert!(menu.right() <= screen.right() - 8.0 + 0.5, "{side}: menu leaves the right edge: {menu:?} in {screen:?}");
        assert!(menu.bottom() <= screen.bottom() - 8.0 + 0.5, "{side}: menu leaves the bottom edge: {menu:?} in {screen:?}");

        let cancel_before = h.get_by_label("Cancel").rect();
        let ok_before = h.get_by_label("OK").rect();
        assert!(menu.contains_rect(cancel_before), "{side}: Cancel is inside the menu");
        assert!(menu.contains_rect(ok_before), "{side}: OK is inside the menu");

        let column = &address[..1];
        let value_label = format!("{column}-01");
        let first = h.get_by_label(&value_label).rect();
        h.input_mut().events.push(Event::PointerMoved(first.center()));
        h.run_steps(2);
        h.input_mut().events.push(Event::MouseWheel {
            unit: MouseWheelUnit::Line,
            delta: vec2(0.0, -3.0),
            phase: TouchPhase::Move,
            modifiers: Modifiers::NONE,
            source: egui::MouseWheelSource::Wheel,
        });
        h.run_steps(20);
        let now = h.query_by_label(&value_label).map(|n| n.rect().top());
        assert!(
            now.is_none_or(|y| y < first.top() - 20.0),
            "{side}: the value list still scrolls in the small window: {value_label} was at {}, now {now:?}",
            first.top()
        );

        let cancel_after = h.get_by_label("Cancel").rect();
        let ok_after = h.get_by_label("OK").rect();
        assert!(
            same_rect(cancel_before, cancel_after) && same_rect(ok_before, ok_after),
            "{side}: the footer moved while the body scrolled: Cancel {cancel_before:?} -> {cancel_after:?}, OK {ok_before:?} -> {ok_after:?}"
        );
        let menu_after = menu_rect(&h);
        assert!(menu_after.contains_rect(cancel_after) && menu_after.contains_rect(ok_after), "{side}: the fixed footer stays inside the menu");
        assert!(menu_after.top() >= title_bottom + 8.0 - 0.5, "{side}: scrolling moved the menu over the title bar");

        h.get_by_label("Cancel").click();
        h.run_steps(2);
        assert!(h.state().grid.filter_menu.is_none(), "{side}: Cancel closes the menu");
        assert_eq!(h.state().session.journal.len(), journal_before, "{side}: opening and scrolling the menu adds no command");
        assert_eq!(h.state().session.doc().expect("document").undo.len(), undo_before, "{side}: opening and scrolling the menu adds no undo step");
    }
}

fn assert_overlay(what: &str, rect: Rect, screen: Rect, title_bottom: f32, group: &str) {
    assert!(
        rect.top() >= title_bottom + 8.0 - 0.5,
        "{group} {what}: top {} covers the title bar ending at {title_bottom} and the 8 px gap",
        rect.top()
    );
    assert!(
        !rect.intersects(Rect::from_min_max(screen.min, egui::pos2(screen.right(), title_bottom))),
        "{group} {what}: overlaps the title bar: {rect:?}"
    );
    assert!(rect.left() >= screen.left() + 8.0 - 0.5, "{group} {what}: leaves the left edge: {rect:?} in {screen:?}");
    assert!(rect.right() <= screen.right() - 8.0 + 0.5, "{group} {what}: leaves the right edge: {rect:?} in {screen:?}");
    assert!(rect.bottom() <= screen.bottom() - 8.0 + 0.5, "{group} {what}: leaves the bottom edge: {rect:?} in {screen:?}");
}

fn scroll_wheel(h: &mut Harness, at: Pos2) {
    h.input_mut().events.push(Event::PointerMoved(at));
    h.run_steps(2);
    h.input_mut().events.push(Event::MouseWheel {
        unit: MouseWheelUnit::Line,
        delta: vec2(0.0, -3.0),
        phase: TouchPhase::Move,
        modifiers: Modifiers::NONE,
        source: egui::MouseWheelSource::Wheel,
    });
    h.run_steps(20);
}

#[test]
fn the_search_window_and_filter_menu_keep_the_shared_boundary_in_all_24_groups() {
    let windows = [vec2(640.0, 420.0), vec2(1000.0, 700.0), vec2(1440.0, 900.0)];
    let percents = [100u16, 125, 150, 200];
    let mut groups = 0;
    let mut height_modes: Vec<(f32, bool, String)> = Vec::new();
    for window in windows {
        for language in [Language::En, Language::Zh] {
            for percent in percents {
                groups += 1;
                let scale = percent as f32 / 100.0;
                let group = format!("group {groups} ({}x{} {language:?} {percent}%)", window.x, window.y);
                let mut h = harness(filter_workbook(window.x / scale), window, language, percent);
                assert!(
                    (h.ctx.zoom_factor() - scale).abs() < 0.02,
                    "{group}: interface size is applied as the zoom factor (got {})",
                    h.ctx.zoom_factor()
                );
                assert_eq!(
                    h.state().session.active().unwrap().wb.active().unwrap().zoom,
                    100,
                    "{group}: the worksheet zoom stays at 100%, this is the interface size"
                );
                let screen = h.ctx.content_rect();
                let title_bottom = screen.top() + title_bar_height();

                // Command search opens as a dialog; the input takes focus and the whole window sits
                // inside the same boundary as the filter menu.
                h.state_mut().open_dialog("commandSearch", json!({}));
                h.run_steps(4);
                assert_eq!(h.state().dialog.as_ref().map(|d| d.name()), Some("commandSearch"), "{group}: the command search dialog is open");
                let dialog = h
                    .ctx
                    .memory(|m| m.area_rect(egui::Id::unique("dialog").with("commandSearch")))
                    .unwrap_or_else(|| panic!("{group}: the command search dialog has drawn its Area"));
                assert_overlay("command search", dialog, screen, title_bottom, &group);
                assert!(h.get_all_by_role(Role::TextInput).any(|n| n.is_focused()), "{group}: the command search field takes focus");
                h.state_mut().dialog = None;
                h.run_steps(2);

                let mut opened = Vec::new();
                for (address, col) in [("A1", 0u32), ("F1", 5u32), ("L1", 11u32)] {
                    let mode = open_filter_menu_anywhere(&mut h, address, col);
                    opened.push(format!("{address}:{mode}"));
                    let menu = menu_rect(&h);
                    assert_overlay("filter menu", menu, screen, title_bottom, &format!("{group} {address}"));
                    let ok = h.get_by_label(language.tr("OK")).rect();
                    let cancel = h.get_by_label(language.tr("Cancel")).rect();
                    assert!(
                        menu.contains_rect(ok) && menu.contains_rect(cancel),
                        "{group} {address}: the fixed footer stays inside the menu: OK {ok:?}, Cancel {cancel:?}, menu {menu:?}"
                    );
                    if address == "F1" {
                        // Measure the degradation mode from the rendered menu, not from the
                        // scale percentage: on short effective heights the title/status and sort
                        // rows scroll with the body; on taller ones they stay fixed.
                        let status_before = h.query_by_role_and_label(Role::Label, language.tr("Column unfiltered")).map(|n| n.rect());
                        let sort_before = h.query_by_label(language.tr("A→Z")).map(|n| n.rect());
                        scroll_wheel(&mut h, egui::pos2(menu.left() + 40.0, menu.top() + 20.0));
                        let status_after = h.query_by_role_and_label(Role::Label, language.tr("Column unfiltered")).map(|n| n.rect());
                        let sort_after = h.query_by_label(language.tr("A→Z")).map(|n| n.rect());
                        let degraded = status_before.is_some_and(|before| status_after.is_none_or(|after| after.top() < before.top() - 5.0))
                            || sort_before.is_some_and(|before| sort_after.is_none_or(|after| after.top() < before.top() - 5.0));
                        assert!(
                            same_rect(cancel, h.get_by_label(language.tr("Cancel")).rect())
                                && same_rect(ok, h.get_by_label(language.tr("OK")).rect()),
                            "{group}: the footer stays fixed while the menu body scrolls"
                        );
                        let available = (screen.bottom() - 8.0) - (title_bottom + 8.0);
                        height_modes.push((available, degraded, group.clone()));
                    }
                    h.state_mut().grid.filter_menu = None;
                    h.run_steps(2);
                }
                assert!(
                    opened.iter().all(|entry| !entry.ends_with(":state")),
                    "{group}: every filter menu is opened by a real click, collapsing the ribbon first when the button is off screen: {opened:?}"
                );
                eprintln!(
                    "{group}: title_bottom={title_bottom:.1} search={dialog:?} filter_opened={opened:?} logical={}x{}",
                    window.x / scale,
                    window.y / scale
                );
            }
        }
    }
    assert_eq!(groups, 24, "three windows x two languages x four interface sizes");
    height_modes.sort_by(|a, b| a.0.total_cmp(&b.0));
    for i in 0..height_modes.len() {
        for j in i + 1..height_modes.len() {
            let (hi, di, gi) = (height_modes[i].0, height_modes[i].1, &height_modes[i].2);
            let (hj, dj, gj) = (height_modes[j].0, height_modes[j].1, &height_modes[j].2);
            if (hj - hi).abs() <= 0.5 {
                assert_eq!(di, dj, "the same measured available height ({hi:.1}) must pick the same degradation mode: {gi} -> {di}, {gj} -> {dj}");
            } else {
                assert!(
                    !(!di && dj),
                    "degradation follows measured available height, not a scale percentage: {gi} (available {hi:.1}) keeps fixed chrome but taller {gj} (available {hi:.1}->{hj:.1}) degrades"
                );
            }
        }
    }
}

#[test]
fn the_filter_menu_scrolls_its_body_and_keeps_header_and_footer_at_regular_height() {
    let mut h = harness(filter_workbook(1440.0), vec2(1440.0, 900.0), Language::En, 100);
    open_filter_menu(&mut h, "F1");
    let screen = h.ctx.content_rect();
    let title_bottom = screen.top() + title_bar_height();
    let menu = menu_rect(&h);
    assert_overlay("regular filter menu", menu, screen, title_bottom, "1440x900@100%");

    let status = h.query_by_role_and_label(Role::Label, "Column unfiltered").expect("the regular menu header names the column state").rect();
    let sort = h.get_by_label("A→Z").rect();
    let cancel = h.get_by_label("Cancel").rect();
    let ok = h.get_by_label("OK").rect();
    let first = h.get_by_label("F-01").rect();
    scroll_wheel(&mut h, first.center());
    let now = h.query_by_label("F-01").map(|n| n.rect().top());
    assert!(now.is_none_or(|y| y < first.top() - 20.0), "the value list scrolls at regular height: F-01 was at {}, now {now:?}", first.top());
    assert!(
        same_rect(status, h.query_by_role_and_label(Role::Label, "Column unfiltered").expect("the header stays").rect()),
        "the column name/status area stays fixed at regular height"
    );
    assert!(same_rect(sort, h.get_by_label("A→Z").rect()), "the sort row stays fixed at regular height");
    assert!(
        same_rect(cancel, h.get_by_label("Cancel").rect()) && same_rect(ok, h.get_by_label("OK").rect()),
        "the footer stays fixed at regular height"
    );
}

#[test]
fn the_filter_menu_scrolls_header_and_sort_when_the_effective_height_is_short() {
    // 640x420 at 200% interface size leaves 320x210 logical points. The helper clicks the filter
    // button if it is already on screen; only when it is not does it click the active tab with the
    // real mouse to collapse the ribbon and click the now-visible button. Either test path is
    // accepted; state injection is not. The overlay geometry still has to degrade by height.
    let mut h = harness(filter_workbook(320.0), vec2(640.0, 420.0), Language::En, 200);
    let screen = h.ctx.content_rect();
    let title_bottom = screen.top() + title_bar_height();
    let opened = open_filter_menu_anywhere(&mut h, "F1", 5);
    assert!(
        matches!(opened, "click" | "tab-collapsed-click"),
        "at 640x420@200% the filter button is reachable directly or after a real click on the active tab collapses the ribbon: {opened}"
    );
    if opened == "tab-collapsed-click" {
        assert!(h.state().ui.ribbon_collapsed, "clicking the active tab collapsed the ribbon to reach the sheet");
    }
    let menu = menu_rect(&h);
    assert_overlay("degraded filter menu", menu, screen, title_bottom, "640x420@200%");

    let status = h.query_by_role_and_label(Role::Label, "Column unfiltered").expect("the degraded menu starts at its header").rect();
    let sort = h.get_by_label("A→Z").rect();
    let cancel = h.get_by_label("Cancel").rect();
    let ok = h.get_by_label("OK").rect();
    scroll_wheel(&mut h, egui::pos2(menu.left() + 40.0, menu.top() + 20.0));
    let status_after = h.query_by_role_and_label(Role::Label, "Column unfiltered").map(|n| n.rect());
    assert!(
        status_after.is_none_or(|r| r.top() < status.top() - 10.0),
        "the degraded menu's title/status scrolls with the body: {status:?} -> {status_after:?}"
    );
    let sort_after = h.query_by_label("A→Z").map(|n| n.rect());
    assert!(sort_after.is_none_or(|r| r.top() < sort.top() - 10.0), "the degraded menu's sort row scrolls with the body: {sort:?} -> {sort_after:?}");
    assert!(
        same_rect(cancel, h.get_by_label("Cancel").rect()) && same_rect(ok, h.get_by_label("OK").rect()),
        "only the bottom action row stays fixed in the degraded menu"
    );
    let menu_after = menu_rect(&h);
    assert!(
        menu_after.contains_rect(h.get_by_label("Cancel").rect()) && menu_after.contains_rect(h.get_by_label("OK").rect()),
        "the fixed footer stays inside the degraded menu"
    );
    assert!(menu_after.top() >= title_bottom + 8.0 - 0.5, "scrolling the degraded menu does not move it over the title bar");
}
