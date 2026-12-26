//! Round 3: the ribbon tab row and its overflow menu.
//!
//! The row keeps File and the current tab visible. Only when the actual localized labels do not
//! fit does it reserve the right end for a menu whose English accessible name is always
//! `More tabs`; the menu lists every hidden tab, selecting one swaps it into the row in its
//! original relative order, and the selected tab stays marked.

use std::sync::{Arc, Mutex, OnceLock};

use cella_engine::Session;
use cella_ui_egui::i18n::Language;
use cella_ui_egui::ribbon::TABS;
use cella_ui_egui::{Chrome, SheetApp};
use egui::accesskit::Role;
use egui::{Event, Key, Modifiers, MouseWheelUnit, Rect, TouchPhase, Vec2, vec2};
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use serde_json::json;

type Harness = egui_kittest::Harness<'static, SheetApp>;

fn harness_with_session(size: Vec2, language: Language, percent: u16, tab: &str, session: Session, setup: impl FnOnce(&mut SheetApp)) -> Harness {
    let mut h = egui_kittest::Harness::builder().with_size(size).build_ui_state(
        |ui, app: &mut SheetApp| {
            // Record the app Ui's own top edge, independent of any title-bar control: kittest's
            // wrapper adds an outer margin above the app.
            let ctx = ui.ctx().clone();
            let app_top = ui.max_rect().top();
            ctx.data_mut(|d| d.insert_temp(egui::Id::unique("ribbon_round3_app_top"), app_top));
            app.logic(&ctx);
            app.ui(ui);
        },
        {
            let mut app = SheetApp::new(session, Default::default());
            app.ui.language = language;
            app.ui.interface_scale = percent;
            app.ui.ribbon_tab = tab.to_string();
            setup(&mut app);
            app
        },
    );
    h.ctx.set_fonts(cella_ui_egui::theme::font_definitions());
    h.run_steps(6);
    h
}

fn harness(size: Vec2, language: Language, percent: u16, tab: &str) -> Harness {
    let mut session = Session::new();
    session.new_workbook();
    harness_with_session(size, language, percent, tab, session, |_| {})
}

/// The real top edge of the app Ui, measured in the harness frame rather than inferred from a
/// widget under test (the kittest wrapper adds an outer margin above the app).
fn measured_app_top(h: &Harness) -> f32 {
    h.ctx.data(|d| d.get_temp::<f32>(egui::Id::unique("ribbon_round3_app_top"))).expect("the harness frame recorded the app Ui top")
}

fn narrow_titlebar_harness() -> (Harness, Arc<Mutex<usize>>) {
    let mut session = Session::new();
    session.new_workbook();
    let picks = Arc::new(Mutex::new(0usize));
    let counter = Arc::clone(&picks);
    let h = harness_with_session(vec2(640.0, 420.0), Language::En, 200, "Home", session, move |app| {
        // Never let the test open a real native save picker; count any request instead.
        app.services.pick_save = Some(Box::new(move |_suggested: &str| -> Option<String> {
            *counter.lock().unwrap() += 1;
            None
        }));
    });
    assert!(
        (h.ctx.content_rect().width() - 320.0).abs() <= 1.0,
        "the test reproduces the 320 logical px narrow window, got {}",
        h.ctx.content_rect().width()
    );
    (h, picks)
}

fn open_more_commands(h: &mut Harness) {
    {
        let trigger = h.get_by_role_and_label(Role::Button, "More commands");
        trigger.focus();
    }
    h.run_steps(2);
    assert!(h.get_by_role_and_label(Role::Button, "More commands").is_focused(), "More commands takes keyboard focus");
    key(h, Key::Enter, Modifiers::NONE);
    h.run_steps(4);
    assert!(h.query_all_by_label("Share").next().is_some(), "Enter opens the narrow More commands menu");
}

fn focus_menu_row(h: &mut Harness, label: &str) {
    {
        let row = h.get_by_label(label);
        row.focus();
    }
    h.run_steps(2);
    assert!(h.get_by_label(label).is_focused(), "{label:?} takes keyboard focus in the More commands menu");
}

fn accessible_toggle_state(node: &egui_kittest::Node<'_>) -> Option<bool> {
    let ak = node.accesskit_node();
    match ak.toggled() {
        Some(egui::accesskit::Toggled::True) => Some(true),
        Some(egui::accesskit::Toggled::False) => Some(false),
        _ => ak.is_selected(),
    }
}

/// Painted text glyphs in the last frame: (source text, shown glyphs, visual glyph bounds, active clip).
fn painted_text_shapes(h: &Harness) -> Vec<(String, String, Rect, Rect)> {
    fn walk(shape: &egui::Shape, clip: Rect, out: &mut Vec<(String, String, Rect, Rect)>) {
        match shape {
            egui::Shape::Text(t) => {
                let shown: String = t.galley.rows.iter().flat_map(|row| row.glyphs.iter().map(|glyph| glyph.chr)).collect();
                out.push((t.galley.job.text.clone(), shown, t.visual_bounding_rect(), clip));
            }
            egui::Shape::Vec(v) => {
                for s in v {
                    walk(s, clip, out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    for clipped in &h.output().shapes {
        walk(&clipped.shape, clipped.clip_rect, &mut out);
    }
    out
}

/// The top edge of the Home band, directly below the ribbon tab row. The painted tab row itself
/// is the band above this line; a band control is the stable measurement of that line.
fn band_top(h: &Harness, language: Language) -> f32 {
    h.get_by_label(language.tr("Paste")).rect().top()
}

fn tab_rect(h: &Harness, language: Language, tab: &str) -> Option<Rect> {
    h.query_all_by_role_and_label(Role::Tab, language.tr(tab)).next().map(|n| n.rect())
}

fn visible_tabs(h: &Harness, language: Language) -> Vec<&'static str> {
    TABS.iter().copied().filter(|tab| tab_rect(h, language, tab).is_some()).collect()
}

/// A menu row is a Button below the overflow menu's More tabs button; visible tabs are Role::Tab,
/// and hidden tab names are absent from the row itself.
fn menu_item_rect(h: &Harness, language: Language, tab: &str) -> Option<Rect> {
    let more_bottom = h.query_all_by_label(more_tabs_label(language)).next()?.rect().bottom();
    h.query_all_by_role_and_label(Role::Button, language.tr(tab)).map(|n| n.rect()).find(|r| r.top() >= more_bottom - 1.0)
}

fn is_selected(h: &Harness, language: Language, tab: &str) -> bool {
    h.query_all_by_role_and_label(Role::Tab, language.tr(tab)).next().is_some_and(|n| {
        let node = n.accesskit_node();
        node.is_selected() == Some(true) && node.toggled() != Some(egui::accesskit::Toggled::True)
    })
}

/// Every visible standard tab must expose an explicit AccessKit selected true/false, not only a
/// toggled state, and only the active tab reports selected.
fn assert_tab_selection_state(h: &Harness, language: Language, active: &str) {
    let visible = visible_tabs(h, language);
    assert!(visible.contains(&active), "the active tab {active:?} is visible: {visible:?}");
    for tab in visible {
        let node = h.get_by_role_and_label(Role::Tab, language.tr(tab)).accesskit_node();
        assert_eq!(node.is_selected(), Some(tab == active), "{tab:?} ({language:?}): AccessKit exposes selected {} explicitly", tab == active);
        assert_ne!(
            node.toggled(),
            Some(egui::accesskit::Toggled::True),
            "{tab:?} ({language:?}): selected state must not be reported only as toggled"
        );
    }
}

#[test]
fn more_tabs_is_offered_only_when_the_localized_row_does_not_fit() {
    // 1440 px at 100 %: every standard tab fits, so no overflow menu is drawn.
    for language in [Language::En, Language::Zh] {
        let h = harness(vec2(1440.0, 900.0), language, 100, "Home");
        assert!(
            h.query_by_label("More tabs").is_none() && h.query_by_label("更多标签").is_none(),
            "{language:?}: a row that fits must not reserve a More tabs menu"
        );
    }

    // 640 px at 100 % English overflows; 640 px at 125 % Chinese has even fewer logical points
    // (512) and overflows too. This is the interface-size preference, not the sheet zoom.
    for (language, percent, label) in [(Language::En, 100, "More tabs"), (Language::Zh, 125, "更多标签")] {
        let h = harness(vec2(640.0, 900.0), language, percent, "Home");
        assert!(h.query_by_label(label).is_some(), "{language:?} at {percent}%: the overflowing tab row needs the {label} menu");
        assert!(h.query_by_label(language.tr("Paste")).is_some(), "the Home band is still drawn under the tab row");
    }
}

#[test]
fn more_tabs_lists_every_hidden_tab_and_swaps_the_selected_one_in() {
    let language = Language::En;
    let mut h = harness(vec2(640.0, 900.0), language, 100, "Home");
    assert!(h.query_by_label("More tabs").is_some(), "640px English overflows");

    let visible_before = visible_tabs(&h, language);
    let hidden: Vec<&'static str> = TABS.iter().copied().filter(|tab| !visible_before.contains(tab)).collect();
    assert!(!hidden.is_empty(), "the narrow row hides at least one tab: visible {visible_before:?}");
    assert!(visible_before.contains(&"Home"), "the active tab stays in the row");
    assert!(h.query_by_label("File").is_some(), "File stays visible");

    h.get_by_label("More tabs").click();
    h.run_steps(4);
    for tab in &hidden {
        assert!(menu_item_rect(&h, language, tab).is_some(), "the More tabs menu must list the hidden tab {tab:?}");
    }

    // Select a hidden tab from the menu: it moves into the row, marked as selected, and the row
    // keeps its original relative order.
    let chosen = hidden[0];
    let item_rect = menu_item_rect(&h, language, chosen).unwrap_or_else(|| panic!("no menu item for hidden tab {chosen:?}"));
    {
        let item = h
            .query_all_by_label(language.tr(chosen))
            .find(|n| (n.rect().center() - item_rect.center()).length() < 1.0)
            .unwrap_or_else(|| panic!("no menu node for hidden tab {chosen:?}"));
        item.click();
    }
    h.run_steps(5);
    assert_eq!(h.state().ui.ribbon_tab, chosen, "selecting the hidden tab switches to it");
    assert!(tab_rect(&h, language, chosen).is_some(), "{chosen:?} is swapped into the row and stays visible after the menu closes");
    assert!(is_selected(&h, language, chosen), "{chosen:?} is exposed with its selected state");
    assert!(menu_item_rect(&h, language, chosen).is_none(), "the menu closed after choosing a tab");

    let mut visible_after: Vec<(&'static str, f32)> =
        TABS.iter().copied().filter_map(|tab| tab_rect(&h, language, tab).map(|r| (tab, r.left()))).collect();
    visible_after.sort_by(|a, b| a.1.total_cmp(&b.1));
    let shown: Vec<&str> = visible_after.iter().map(|(tab, _)| *tab).collect();
    let original: Vec<&str> = TABS.iter().copied().filter(|tab| shown.contains(tab)).collect();
    assert_eq!(shown, original, "the shown tabs keep their relative order: {shown:?}");
    assert!(h.query_by_label("File").is_some(), "File stays visible after the switch");
}

/// The title bar's height in logical points, measured from the rendered layout: the same ribbon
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

fn accessible_label_counts(h: &Harness) -> Vec<(String, usize)> {
    let mut counts: Vec<(String, usize)> = Vec::new();
    for role in [Role::Button, Role::CheckBox, Role::MenuItem, Role::Label] {
        for node in h.query_all_by_role(role) {
            if let Some(label) = node.accesskit_node().label() {
                if let Some(entry) = counts.iter_mut().find(|(name, _)| *name == label) {
                    entry.1 += 1;
                } else {
                    counts.push((label, 1));
                }
            }
        }
    }
    counts
}

fn accessible_label_count(counts: &[(String, usize)], label: &str) -> usize {
    counts.iter().find(|(name, _)| name == label).map_or(0, |(_, count)| *count)
}

fn more_tabs_label(language: Language) -> &'static str {
    match language {
        Language::En => "More tabs",
        Language::Zh => "更多标签",
    }
}

fn key(h: &mut Harness, key: Key, modifiers: Modifiers) {
    h.input_mut().events.push(Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers });
    h.input_mut().events.push(Event::Key { key, physical_key: Some(key), pressed: false, repeat: false, modifiers });
    h.run_steps(2);
}

/// Press a key on a focused ribbon control and require the control to consume the key press in
/// that frame, so no later handler can run it as a background action.
fn press_focused_key(h: &mut Harness, key: Key) {
    h.input_mut().events.push(Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers: Modifiers::NONE });
    h.input_mut().events.push(Event::Key { key, physical_key: Some(key), pressed: false, repeat: false, modifiers: Modifiers::NONE });
    h.step();
    assert!(!h.ctx.input(|i| i.key_pressed(key)), "{key:?} on the focused ribbon control was not consumed");
    h.run_steps(2);
}

fn scroll_band_to_end(h: &mut Harness, language: Language) {
    let right = language.tr("Scroll the ribbon right");
    for _ in 0..16 {
        let clicked = {
            let Some(node) = h.query_all_by_label(right).next() else { break };
            node.click();
            true
        };
        if clicked {
            h.run_steps(4);
        }
    }
}

fn scroll_until_visible(h: &mut Harness, language: Language, label: &str) {
    let wanted = language.tr(label);
    let right = language.tr("Scroll the ribbon right");
    for _ in 0..16 {
        if h.query_all_by_label(wanted).next().is_some() {
            return;
        }
        let clicked = {
            let Some(node) = h.query_all_by_label(right).next() else { break };
            node.click();
            true
        };
        if clicked {
            h.run_steps(3);
        }
    }
    assert!(h.query_all_by_label(wanted).next().is_some(), "{wanted} is reachable by paging the band");
}

fn click_widest(h: &mut Harness, label: &str) -> Rect {
    let rect = {
        let node =
            h.query_all_by_label(label).max_by(|a, b| a.rect().width().total_cmp(&b.rect().width())).unwrap_or_else(|| panic!("{label} is visible"));
        let rect = node.rect();
        node.click();
        rect
    };
    h.run_steps(5);
    rect
}

fn click_lowest(h: &mut Harness, label: &str) {
    {
        let node = h
            .query_all_by_label(label)
            .max_by(|a, b| a.rect().top().total_cmp(&b.rect().top()))
            .unwrap_or_else(|| panic!("{label} has a visible row"));
        node.click();
    }
    h.run_steps(5);
}

fn click_control(h: &mut Harness, label: &str, rect: Rect) {
    {
        let node = h
            .query_all_by_label(label)
            .find(|n| (n.rect().min - rect.min).length() <= 1.0 && (n.rect().max - rect.max).length() <= 1.0)
            .unwrap_or_else(|| panic!("control {label:?} at {rect:?} is gone"));
        node.click();
    }
    h.run_steps(5);
}

#[derive(Debug, PartialEq)]
struct EffectState {
    journal: usize,
    revision: u64,
    sheets: usize,
    format_painter: bool,
    dialog: bool,
    message: bool,
    toast: bool,
    popup: bool,
}

fn effect_state(h: &Harness) -> EffectState {
    let app = h.state();
    let doc = app.session.active();
    EffectState {
        journal: app.session.journal.len(),
        revision: doc.map_or(0, |d| d.revision),
        sheets: doc.map_or(0, |d| d.wb.sheets.len()),
        format_painter: app.session.format_painter.is_some(),
        dialog: app.dialog.is_some(),
        message: app.message.is_some(),
        toast: app.toast.is_some(),
        popup: egui::Popup::is_any_open(&h.ctx),
    }
}

/// Accessible controls in the active band, left to right. The hidden controls past the rail are not
/// in the tree at all (ribbon_sizes pins that), so this is the set a person can see.
fn band_controls(h: &Harness, language: Language, band_top: f32) -> Vec<(String, Rect)> {
    let screen = h.ctx.content_rect();
    let skip = [language.tr("Scroll the ribbon left"), language.tr("Scroll the ribbon right")];
    let mut out = Vec::new();
    for role in [Role::Button, Role::ComboBox] {
        for node in h.query_all_by_role(role) {
            let rect = node.rect();
            if rect.top() < band_top - 1.0 || rect.bottom() > band_top + 60.0 {
                continue;
            }
            if rect.left() < screen.left() + 2.0 || rect.right() > screen.right() - 24.0 {
                continue;
            }
            let Some(label) = node.accesskit_node().label() else { continue };
            if skip.contains(&label.as_str()) {
                continue;
            }
            out.push((label, rect));
        }
    }
    out
}

fn activate_tab(h: &mut Harness, language: Language, tab: &str) {
    let visible = h.query_all_by_role_and_label(Role::Tab, language.tr(tab)).next().map(|n| n.rect());
    if let Some(rect) = visible {
        let node = h
            .query_all_by_role_and_label(Role::Tab, language.tr(tab))
            .find(|n| (n.rect().center() - rect.center()).length() < 1.0)
            .expect("the visible tab node");
        node.click();
        h.run_steps(4);
    } else {
        let more_label = more_tabs_label(language);
        {
            let more = h.query_all_by_label(more_label).next().unwrap_or_else(|| panic!("no {more_label} button for hidden tab {tab:?}"));
            more.click();
        }
        h.run_steps(4);
        let item_rect = menu_item_rect(h, language, tab).unwrap_or_else(|| panic!("{more_label} does not list hidden tab {tab:?}"));
        {
            let item = h
                .query_all_by_label(language.tr(tab))
                .find(|n| (n.rect().center() - item_rect.center()).length() < 1.0)
                .unwrap_or_else(|| panic!("no menu node for hidden tab {tab:?}"));
            item.click();
        }
        h.run_steps(5);
    }
    assert_eq!(h.state().ui.ribbon_tab, tab, "activating {tab:?} from the row or its menu switches to it");
}

#[test]
fn the_twenty_four_group_matrix_keeps_title_bar_tab_row_and_band_apart() {
    let windows = [vec2(640.0, 420.0), vec2(1000.0, 700.0), vec2(1440.0, 900.0)];
    let percents = [100u16, 125, 150, 200];
    let mut groups = 0;
    for window in windows {
        for language in [Language::En, Language::Zh] {
            for percent in percents {
                groups += 1;
                let mut h = harness(window, language, percent, "Home");
                let expected_zoom = percent as f32 / 100.0;
                assert!(
                    (h.ctx.zoom_factor() - expected_zoom).abs() < 0.02,
                    "group {groups}: interface size {percent}% is a zoom factor, not the sheet zoom (got {})",
                    h.ctx.zoom_factor()
                );
                assert_eq!(h.state().session.active().unwrap().wb.active().unwrap().zoom, 100, "group {groups}: the worksheet zoom stays at 100%");
                let screen = h.ctx.content_rect();
                let title_bottom = screen.top() + title_bar_height();
                if (percent == 150 || percent == 200) && (window.x - 640.0).abs() < 0.5 && (window.y - 420.0).abs() < 0.5 {
                    // 640x420 at 150% (280 logical) and 200% (210) cannot hold the full band plus
                    // the formula bar, status bar, sheet tabs, column heading and one data row.
                    // The band is withheld for this frame, the tab row remains, and the user's
                    // expanded preference is not written.
                    assert!(!h.state().ui.ribbon_collapsed, "group {groups}: the short window keeps the expanded preference");
                    assert!(
                        h.query_by_label(language.tr("Format Painter")).is_none(),
                        "group {groups}: the 320x210 window draws the tab strip without the band"
                    );
                    assert!(h.query_by_label(language.tr("File")).is_some(), "group {groups}: File stays visible on the tab row");
                    assert!(tab_rect(&h, language, "Home").is_some(), "group {groups}: the current tab stays in the row");
                    let status_end = h.get_by_role_and_label(Role::Button, language.tr("Customize Status Bar")).rect();
                    assert!(screen.contains_rect(status_end), "group {groups}: the bottom entry stays inside the window: {status_end:?}");
                    continue;
                }
                let top = band_top(&h, language);
                assert!(top >= title_bottom - 0.5, "group {groups}: the band top {top} covers the title bar ending at {title_bottom}");
                assert!(h.query_by_label(language.tr("File")).is_some(), "group {groups}: File stays visible");
                let current = tab_rect(&h, language, "Home").unwrap_or_else(|| panic!("group {groups}: the current tab stays in the row"));
                assert!(
                    current.top() >= title_bottom - 0.5 && current.bottom() <= top + 0.5,
                    "group {groups}: the current tab {current:?} overlaps the title bar or the band"
                );
                let visible = visible_tabs(&h, language);
                let hidden: Vec<&'static str> = TABS.iter().copied().filter(|tab| !visible.contains(tab)).collect();
                if hidden.is_empty() {
                    assert!(
                        h.query_by_label(more_tabs_label(language)).is_none(),
                        "group {groups}: a row that fits offers no {} menu",
                        more_tabs_label(language)
                    );
                } else {
                    let more_label = more_tabs_label(language);
                    let more_rect = {
                        let more = h.query_by_label(more_label).unwrap_or_else(|| panic!("group {groups}: the overflowing row needs {more_label}"));
                        let rect = more.rect();
                        assert!(
                            rect.top() >= title_bottom - 0.5 && rect.bottom() <= top + 0.5,
                            "group {groups}: {more_label} {rect:?} cuts into the title bar or band"
                        );
                        assert!(screen.contains_rect(rect), "group {groups}: {more_label} is inside the window: {rect:?}");
                        more.click();
                        rect
                    };
                    h.run_steps(4);
                    for tab in &hidden {
                        assert!(menu_item_rect(&h, language, tab).is_some(), "group {groups}: {more_label} lists the hidden tab {tab:?}");
                    }
                    key(&mut h, Key::Escape, Modifiers::NONE);
                    h.run_steps(2);
                    let _ = more_rect;
                }
                let first = h.get_by_label(language.tr("Format Painter")).rect();
                assert!(
                    first.top() >= title_bottom - 0.5 && screen.contains_rect(first),
                    "group {groups}: the band's first control is reachable: {first:?} in {screen:?}"
                );
                assert!(first.height() <= 57.0, "group {groups}: the first control still spans the two-row band: {first:?}");
                let mut third_row = false;
                for role in [Role::Button, Role::ComboBox] {
                    for node in h.query_all_by_role(role) {
                        let rect = node.rect();
                        if rect.top() > first.bottom() + 0.5
                            && rect.top() < first.bottom() + 11.5
                            && rect.left() >= screen.left()
                            && rect.right() <= screen.right()
                        {
                            third_row = true;
                        }
                    }
                }
                assert!(!third_row, "group {groups}: the 80 px ribbon band has no third row of controls");
                scroll_band_to_end(&mut h, language);
                let last = h
                    .query_all_by_label(language.tr("Find & Select"))
                    .next()
                    .unwrap_or_else(|| panic!("group {groups}: the band's last control is reachable after paging"));
                let last_rect = last.rect();
                assert!(
                    last_rect.left() >= screen.left() - 0.5 && last_rect.right() <= screen.right() + 0.5,
                    "group {groups}: the band's last control is fully on screen: {last_rect:?} in {screen:?}"
                );
                assert!(
                    last_rect.bottom() <= top + 57.0,
                    "group {groups}: the band's last control stays in the two-row band: {last_rect:?} with band top {top}"
                );
                eprintln!(
                    "group {groups}: {}x{} {language:?} {percent}% zoom={} title_bottom={title_bottom:.1} band_top={top:.1} visible_tabs={visible:?}",
                    window.x,
                    window.y,
                    h.ctx.zoom_factor()
                );
            }
        }
    }
    assert_eq!(groups, 24, "three windows x two languages x four interface sizes");
}

#[test]
fn the_tab_row_and_more_tabs_work_from_the_keyboard() {
    let language = Language::En;
    let mut h = harness(vec2(640.0, 900.0), language, 100, "Home");
    {
        let node = h.get_by_role_and_label(Role::Tab, language.tr("Data"));
        node.focus();
    }
    h.run_steps(2);
    assert!(h.get_by_role_and_label(Role::Tab, language.tr("Data")).is_focused(), "a ribbon tab takes keyboard focus");
    let before_enter = effect_state(&h);
    let selection_enter = h.state().session.active().unwrap().selection.active;
    press_focused_key(&mut h, Key::Enter);
    h.run_steps(4);
    assert_eq!(h.state().ui.ribbon_tab, "Data", "Enter on the focused tab switches to it");
    assert!(is_selected(&h, language, "Data"), "the keyboard-switched tab exposes selected in AccessKit");
    assert_tab_selection_state(&h, language, "Data");
    assert_eq!(effect_state(&h), before_enter, "Enter consumed by the focused tab must not run a background action");
    assert_eq!(h.state().session.active().unwrap().selection.active, selection_enter, "Enter on the focused tab must not move the sheet selection");
    assert!(h.state().editor.is_none(), "Enter on the focused tab must not start a cell editor");

    {
        let node = h.get_by_role_and_label(Role::Tab, language.tr("Insert"));
        node.focus();
    }
    h.run_steps(2);
    assert!(h.get_by_role_and_label(Role::Tab, language.tr("Insert")).is_focused(), "the Insert tab takes keyboard focus");
    let before_space = effect_state(&h);
    let selection_space = h.state().session.active().unwrap().selection.active;
    press_focused_key(&mut h, Key::Space);
    h.run_steps(4);
    assert_eq!(h.state().ui.ribbon_tab, "Insert", "Space on the focused tab switches to it");
    assert!(is_selected(&h, language, "Insert"), "the Space-switched tab exposes selected in AccessKit");
    assert_tab_selection_state(&h, language, "Insert");
    assert_eq!(effect_state(&h), before_space, "Space consumed by the focused tab must not run a background action");
    assert_eq!(
        h.state().session.active().unwrap().selection.active,
        selection_space,
        "Space on the focused tab must not toggle or move the sheet selection"
    );
    assert!(h.state().editor.is_none(), "Space on the focused tab must not start a cell editor");
    drop(h);

    let mut h = harness(vec2(640.0, 900.0), language, 100, "Home");
    let hidden: Vec<&'static str> = TABS.iter().copied().filter(|tab| tab_rect(&h, language, tab).is_none()).collect();
    assert!(!hidden.is_empty(), "640px English overflows");
    h.get_by_label("More tabs").focus();
    h.run_steps(2);
    assert!(h.get_by_label("More tabs").is_focused(), "More tabs takes keyboard focus");
    key(&mut h, Key::Enter, Modifiers::NONE);
    h.run_steps(4);
    let chosen = hidden[0];
    let item_rect = menu_item_rect(&h, language, chosen).unwrap_or_else(|| panic!("the keyboard-opened menu lists the hidden tab {chosen:?}"));
    {
        let item = h
            .query_all_by_label(language.tr(chosen))
            .find(|n| (n.rect().center() - item_rect.center()).length() < 1.0)
            .expect("the hidden tab's menu item");
        item.focus();
    }
    h.run_steps(2);
    assert!(
        h.query_all_by_label(language.tr(chosen)).any(|n| (n.rect().center() - item_rect.center()).length() < 1.0 && n.is_focused()),
        "a hidden tab in the More tabs menu takes keyboard focus"
    );
    key(&mut h, Key::Enter, Modifiers::NONE);
    h.run_steps(5);
    assert_eq!(h.state().ui.ribbon_tab, chosen, "Enter on the focused menu row switches to the hidden tab");
    assert!(is_selected(&h, language, chosen), "the keyboard-switched hidden tab is selected");

    // A mouse-opened menu whose focus is still on the More tabs trigger must also consume Enter and
    // Space: no background action and no accidental selection of an unfocused menu row.
    for key in [Key::Enter, Key::Space] {
        let mut h = harness(vec2(640.0, 900.0), language, 100, "Home");
        let hidden: Vec<&'static str> = TABS.iter().copied().filter(|tab| tab_rect(&h, language, tab).is_none()).collect();
        assert!(!hidden.is_empty(), "640px English overflows");
        {
            let more = h.get_by_label("More tabs");
            more.click();
        }
        h.run_steps(4);
        assert!(menu_item_rect(&h, language, hidden[0]).is_some(), "a real mouse click opens the More tabs menu");
        h.get_by_label("More tabs").focus();
        h.run_steps(2);
        assert!(h.get_by_label("More tabs").is_focused(), "{key:?}: the More tabs trigger holds focus while its menu is open");
        assert!(menu_item_rect(&h, language, hidden[0]).is_some(), "{key:?}: focusing the trigger leaves the mouse-opened menu open");

        let tab_before = h.state().ui.ribbon_tab.clone();
        let journal_before = h.state().session.journal.len();
        let revision_before = h.state().session.active().unwrap().revision;
        let selection_before = h.state().session.active().unwrap().selection.active;
        press_focused_key(&mut h, key);
        h.run_steps(2);
        assert_eq!(h.state().ui.ribbon_tab, tab_before, "{key:?} with focus on the More tabs trigger must not pick a menu row that is not focused");
        assert_eq!(h.state().session.journal.len(), journal_before, "{key:?} must not run a background command");
        assert_eq!(h.state().session.active().unwrap().revision, revision_before, "{key:?} must not change the document");
        assert_eq!(h.state().session.active().unwrap().selection.active, selection_before, "{key:?} must not reach the sheet selection");
        assert!(h.state().dialog.is_none(), "{key:?} must not leak to a non-modal dialog");
        assert!(h.state().editor.is_none(), "{key:?} must not start a cell editor");
        assert!(h.state().message.is_none(), "{key:?} must not open a message box");
    }
}

#[test]
fn table_chart_and_header_footer_context_tabs_stay_reachable() {
    for language in [Language::En, Language::Zh] {
        for context in ["Table Design", "Chart Design", "Header & Footer"] {
            let mut session = Session::new();
            session.new_workbook();
            match context {
                "Table Design" => {
                    session.execute("insert.table", json!({"range": "A1:B3", "header": true})).unwrap();
                    session.execute("selection.set", json!({"range": "A1"})).unwrap();
                }
                "Chart Design" => {
                    session.execute("insert.chart", json!({"type": "column", "subtype": ""})).unwrap();
                }
                _ => {}
            }
            let mut h = harness_with_session(vec2(640.0, 900.0), language, 100, "Home", session, |app| {
                if context == "Chart Design" {
                    app.selected_chart = app.session.active().and_then(|d| d.wb.active()).and_then(|sh| sh.charts.iter().map(|c| c.id).max());
                }
            });
            if context == "Header & Footer" {
                // Enter the header editor after the harness has opened its workbook and passed its
                // initial accessibility check, on the same path Insert ▸ Header & Footer takes.
                cella_ui_egui::paper_view::start_editing(h.state_mut());
                h.run_steps(6);
                assert_eq!(h.state().ui.ribbon_tab, context, "starting a header edit shows its contextual tab");
            } else {
                activate_tab(&mut h, language, context);
            }
            assert!(tab_rect(&h, language, context).is_some(), "{context} ({language:?}) stays in the row while it is active");
            assert!(is_selected(&h, language, context), "{context} ({language:?}) exposes its selected state");
            assert!(h.query_by_label(language.tr("File")).is_some(), "{context} ({language:?}) keeps File visible");
        }
    }
}

#[test]
fn the_first_and_last_complete_controls_on_home_data_and_view_respond() {
    for language in [Language::En, Language::Zh] {
        for (tab, anchor) in [("Home", "Format Painter"), ("Data", "PivotTable"), ("View", "Normal")] {
            for last in [false, true] {
                let mut session = Session::new();
                session.new_workbook();
                if tab == "Data" {
                    session
                        .execute("range.setValues", json!({"range": "A1:B3", "values": [["Region", "Sales"], ["North", 42], ["South", 7]]}))
                        .unwrap();
                }
                if tab == "View" {
                    session.execute("view.pageLayout", json!({})).unwrap();
                }
                let mut h = harness_with_session(vec2(640.0, 420.0), language, 100, tab, session, |_| {});
                // Measure the band's vertical extent before paging: after a page turn the first
                // control is removed from the accessible tree.
                let band_top = h
                    .query_all_by_role_and_label(Role::Button, language.tr(anchor))
                    .next()
                    .unwrap_or_else(|| panic!("{tab} ({language:?}): the first band control {anchor:?} is a button"))
                    .rect()
                    .top();
                if last {
                    scroll_band_to_end(&mut h, language);
                }
                let controls = band_controls(&h, language, band_top);
                assert!(!controls.is_empty(), "{tab} ({language:?}) {}: no complete control in the band", if last { "last" } else { "first" });
                let chosen = (if last {
                    controls.into_iter().max_by(|a, b| a.1.right().total_cmp(&b.1.right()).then_with(|| b.1.top().total_cmp(&a.1.top())))
                } else {
                    controls.into_iter().min_by(|a, b| a.1.left().total_cmp(&b.1.left()).then_with(|| a.1.top().total_cmp(&b.1.top())))
                })
                .expect("a complete control");
                let before = effect_state(&h);
                click_control(&mut h, &chosen.0, chosen.1);
                let after = effect_state(&h);
                assert_ne!(
                    before,
                    after,
                    "{tab} ({language:?}) {}: clicking the complete control {:?} at {:?} did nothing",
                    if last { "last" } else { "first" },
                    chosen.0,
                    chosen.1
                );
            }
        }
    }
}

#[test]
fn the_priority_commands_still_run_in_the_narrow_window() {
    for language in [Language::En, Language::Zh] {
        // Home: AutoSum runs, and Find & Select opens its menu.
        let mut h = harness(vec2(640.0, 420.0), language, 100, "Home");
        scroll_until_visible(&mut h, language, "AutoSum");
        click_widest(&mut h, language.tr("AutoSum"));
        assert!(
            h.state().session.journal.iter().any(|(id, _)| id == "formulas.autoSum"),
            "{language:?}: clicking AutoSum on the Home band runs formulas.autoSum"
        );
        scroll_until_visible(&mut h, language, "Find & Select");
        click_widest(&mut h, language.tr("Find & Select"));
        assert!(h.query_by_label(language.tr("Find…")).is_some(), "{language:?}: Find & Select opens its menu with Find…");
        drop(h);

        // Data: Filter and Sort on a selected range.
        for (command, label) in [("data.filter", "Filter"), ("data.sortAscending", "Sort")] {
            let mut session = Session::new();
            session.new_workbook();
            session.execute("range.setValues", json!({"range": "A1:B3", "values": [["Region", "Sales"], ["South", 7], ["North", 42]]})).unwrap();
            session.execute("selection.set", json!({"range": "A1:B3"})).unwrap();
            let mut h = harness_with_session(vec2(640.0, 420.0), language, 100, "Data", session, |_| {});
            scroll_until_visible(&mut h, language, label);
            click_widest(&mut h, language.tr(label));
            let autofilter = h.state().session.active().unwrap().wb.active().unwrap().autofilter.is_some();
            assert!(
                h.state().session.journal.iter().any(|(id, _)| id == command) || (command == "data.filter" && autofilter),
                "{language:?}: clicking {label} on the Data band runs {command}"
            );
            drop(h);
        }

        // View: Freeze Panes through the band's own menu.
        let mut session = Session::new();
        session.new_workbook();
        session.execute("selection.set", json!({"cell": "B2"})).unwrap();
        let mut h = harness_with_session(vec2(640.0, 420.0), language, 100, "View", session, |_| {});
        scroll_until_visible(&mut h, language, "Freeze Panes");
        click_widest(&mut h, language.tr("Freeze Panes"));
        click_lowest(&mut h, language.tr("Freeze Panes"));
        assert!(
            h.state().session.active().unwrap().wb.active().unwrap().freeze.is_some(),
            "{language:?}: Freeze Panes from the View band menu freezes at the selection"
        );
    }
}

#[test]
fn the_home_band_still_fits_its_chinese_and_english_budgets() {
    for (language, width) in [(Language::Zh, 1330.0), (Language::En, 1470.0)] {
        let h = harness(vec2(width, 900.0), language, 100, "Home");
        assert!(h.query_by_label(language.tr("Scroll the ribbon right")).is_none(), "{language:?}: the whole Home band fits at {width}px");
        assert!(h.query_by_label(language.tr("Scroll the ribbon left")).is_none(), "{language:?}: nothing is paged away at {width}px");
    }
}

#[test]
fn more_tabs_enter_uses_the_focused_non_first_row_and_escape_returns_to_the_button() {
    let language = Language::En;
    let mut h = harness(vec2(640.0, 900.0), language, 100, "Home");
    let hidden: Vec<&'static str> = TABS.iter().copied().filter(|tab| tab_rect(&h, language, tab).is_none()).collect();
    assert!(hidden.len() >= 2, "need a non-first hidden row: {hidden:?}");
    let chosen = hidden[1];
    assert_ne!(chosen, hidden[0]);

    h.get_by_label("More tabs").focus();
    h.run_steps(2);
    key(&mut h, Key::Enter, Modifiers::NONE);
    h.run_steps(4);
    let row_rect = menu_item_rect(&h, language, chosen).unwrap_or_else(|| panic!("{chosen:?} is in the opened menu"));
    {
        let row =
            h.query_all_by_label(language.tr(chosen)).find(|n| (n.rect().center() - row_rect.center()).length() < 1.0).expect("the focused menu row");
        row.focus();
    }
    h.run_steps(2);
    assert!(
        h.query_all_by_label(language.tr(chosen)).any(|n| (n.rect().center() - row_rect.center()).length() < 1.0 && n.is_focused()),
        "the second hidden row takes keyboard focus"
    );
    key(&mut h, Key::Enter, Modifiers::NONE);
    h.run_steps(5);
    assert_eq!(h.state().ui.ribbon_tab, chosen, "Enter switches to the focused row ({chosen:?}), not the first menu row ({:?})", hidden[0]);
    assert!(is_selected(&h, language, chosen), "the focused row becomes the selected tab");

    // Escape closes a reopened menu and returns the keyboard to the More tabs button.
    let visible_after = visible_tabs(&h, language);
    let hidden_after: Vec<&'static str> = TABS.iter().copied().filter(|tab| !visible_after.contains(tab)).collect();
    assert!(!hidden_after.is_empty(), "640px English still overflows");
    h.get_by_label("More tabs").focus();
    h.run_steps(2);
    key(&mut h, Key::Enter, Modifiers::NONE);
    h.run_steps(4);
    let row_rect = menu_item_rect(&h, language, hidden_after[0])
        .unwrap_or_else(|| panic!("the keyboard opens the More tabs menu again for {:?}", hidden_after[0]));
    {
        let row = h
            .query_all_by_label(language.tr(hidden_after[0]))
            .find(|n| (n.rect().center() - row_rect.center()).length() < 1.0)
            .expect("the focused menu row before Escape");
        row.focus();
    }
    h.run_steps(2);
    assert!(
        h.query_all_by_label(language.tr(hidden_after[0])).any(|n| (n.rect().center() - row_rect.center()).length() < 1.0 && n.is_focused()),
        "the menu row takes focus before Escape"
    );
    key(&mut h, Key::Escape, Modifiers::NONE);
    h.run_steps(3);
    assert!(menu_item_rect(&h, language, hidden_after[0]).is_none(), "Escape closes the More tabs menu");
    assert!(h.get_by_label("More tabs").is_focused(), "Escape returns focus to the More tabs button");
}

#[test]
fn a_contextual_more_tabs_menu_scrolls_to_its_last_row_at_640x420_200_percent() {
    let language = Language::En;
    let mut session = Session::new();
    session.new_workbook();
    session.execute("insert.table", json!({"range": "A1:B3", "header": true})).unwrap();
    session.execute("selection.set", json!({"range": "A1"})).unwrap();
    let mut h = harness_with_session(vec2(640.0, 420.0), language, 200, "Home", session, |_| {});
    assert!(tab_rect(&h, language, "Table Design").is_none(), "the contextual tab is hidden in the narrow 200% tab row");
    {
        let more = h.query_by_label(more_tabs_label(language)).expect("the overflow tab row has More tabs");
        more.click();
    }
    h.run_steps(4);
    assert!(menu_item_rect(&h, language, "Table Design").is_some(), "the contextual tab is listed in More tabs");
    let first_hidden = TABS.iter().copied().find(|tab| tab_rect(&h, language, tab).is_none()).expect("a hidden standard tab");
    let row = menu_item_rect(&h, language, first_hidden).expect("a visible first menu row");
    h.input_mut().events.push(Event::PointerMoved(row.center()));
    h.run_steps(2);
    let screen = h.ctx.content_rect();
    let mut last_rect = menu_item_rect(&h, language, "Table Design").expect("the last menu row");
    for _ in 0..12 {
        if screen.contains_rect(last_rect) && last_rect.bottom() <= screen.bottom() - 8.0 + 0.5 {
            break;
        }
        h.input_mut().events.push(Event::MouseWheel {
            unit: MouseWheelUnit::Line,
            delta: vec2(0.0, -3.0),
            phase: TouchPhase::Move,
            modifiers: Modifiers::NONE,
            source: egui::MouseWheelSource::Wheel,
        });
        h.run_steps(5);
        last_rect = menu_item_rect(&h, language, "Table Design").expect("the last menu row after scrolling");
    }
    assert!(
        screen.contains_rect(last_rect) && last_rect.bottom() <= screen.bottom() - 8.0 + 0.5,
        "the contextual More tabs menu scrolls its last row into the safe window area at 640x420@200%: {last_rect:?} in {screen:?}"
    );
    {
        let target = h
            .query_all_by_label(language.tr("Table Design"))
            .find(|n| (n.rect().center() - last_rect.center()).length() < 1.0)
            .expect("the scrolled-to last row");
        target.click();
    }
    h.run_steps(5);
    assert_eq!(h.state().ui.ribbon_tab, "Table Design", "the scrolled-to contextual tab can be chosen");
}

#[test]
fn the_title_bar_never_overlaps_controls_and_keeps_command_search_clickable() {
    // Effective logical widths, obtained from the real interface-size preference (not sheet zoom):
    // the 320 px worst case plus widths on both sides of the wide-search breakpoint.
    let cases = [
        (vec2(640.0, 420.0), 200u16, 320.0f32),
        (vec2(640.0, 420.0), 125, 512.0),
        (vec2(640.0, 420.0), 100, 640.0),
        (vec2(1000.0, 700.0), 125, 800.0),
        (vec2(1000.0, 700.0), 100, 1000.0),
        (vec2(1440.0, 900.0), 125, 1152.0),
        (vec2(1200.0, 800.0), 100, 1200.0),
    ];
    let paints_app_title = !cella_ui_egui::chrome::host().caption_title;
    for language in [Language::En, Language::Zh] {
        for (size, percent, effective_width) in cases {
            let mut h = harness(size, language, percent, "Home");
            let screen = h.ctx.content_rect();
            assert!(
                (screen.width() - effective_width).abs() <= 1.0,
                "{language:?} {percent}%: the effective width is {effective_width}, got {}",
                screen.width()
            );
            // Make the workbook dirty so the painted unsaved marker is part of the title glyphs.
            h.state_mut().run("cell.set", json!({"cell": "A1", "input": "1"})).unwrap();
            h.run_steps(3);
            let title = h.state().session.active().map(|d| d.display_title()).unwrap_or_default();
            assert!(h.state().session.active().is_some_and(|d| d.is_dirty()), "{language:?} at {effective_width}: the title is dirty");
            assert!(!title.is_empty(), "{language:?} at {effective_width}: the title is not empty");
            // The kittest wrapper adds an outer margin: the app's title bar starts at the app Ui's
            // measured top, not at the screen edge or at a widget under test.
            let title_height = title_bar_height();
            let title_top = measured_app_top(&h);
            let title_bottom = title_top + title_height;
            // Only leaf controls in the title bar: never the Window or container nodes themselves.
            let mut controls: Vec<(String, Rect)> = Vec::new();
            for role in [Role::Button, Role::CheckBox, Role::Label] {
                for node in h.query_all_by_role(role) {
                    let rect = node.rect();
                    if rect.top() < title_top - 0.5 || rect.bottom() > title_bottom + 0.5 {
                        continue;
                    }
                    let label = node.accesskit_node().label().unwrap_or_default();
                    controls.push((label, rect));
                }
            }
            assert!(!controls.is_empty(), "{language:?} at {effective_width} logical px: the title bar has controls");
            for (label, rect) in &controls {
                assert!(
                    rect.left() >= screen.left() - 0.5 && rect.right() <= screen.right() + 0.5,
                    "{language:?} at {effective_width} logical px: title bar control {label:?} leaves the window: {rect:?} in {screen:?}"
                );
            }
            for i in 0..controls.len() {
                for j in i + 1..controls.len() {
                    let overlap = controls[i].1.intersect(controls[j].1);
                    assert!(
                        overlap.width() <= 0.5 || overlap.height() <= 0.5,
                        "{language:?} at {effective_width} logical px: title bar controls {:?} {:?} and {:?} {:?} overlap by {overlap:?}",
                        controls[i].0,
                        controls[i].1,
                        controls[j].0,
                        controls[j].1
                    );
                }
            }

            // Painted title glyphs are not AccessKit controls: inspect the actual Paint TextShapes.
            // Keep source-text identification, but verify the glyph sequence actually drawn: a
            // galley's source text does not prove the shown glyphs were not truncated.
            let title_shapes: Vec<(String, String, Rect, Rect)> = painted_text_shapes(&h)
                .into_iter()
                .filter(|(text, _, rect, _)| {
                    let is_title = text.as_str() == title.as_str();
                    let is_marker = text.trim() == "•";
                    (is_title || is_marker) && rect.center().y >= title_top - 0.5 && rect.center().y <= title_bottom + 0.5
                })
                .collect();
            for (text, shown, rect, clip) in &title_shapes {
                assert!(
                    clip.contains_rect(*rect),
                    "{language:?} at {effective_width} logical px: painted title glyph {text:?} ({shown:?}) escapes its clip: glyph {rect:?}, clip {clip:?}"
                );
                let visible = rect.intersect(*clip);
                assert!(
                    visible.width() > 0.5 && visible.height() > 0.5 && screen.contains_rect(visible),
                    "{language:?} at {effective_width} logical px: painted title glyph {text:?} ({shown:?}) has no visible in-window range: glyph {rect:?}, clip {clip:?}, visible {visible:?}, screen {screen:?}"
                );
                for (label, control) in &controls {
                    let overlap = visible.intersect(*control);
                    assert!(
                        overlap.width() <= 0.5 || overlap.height() <= 0.5,
                        "{language:?} at {effective_width} logical px: painted title glyph {text:?} ({shown:?}) overlaps title bar control {label:?}: glyph {rect:?}, clip {clip:?}, visible {visible:?}, control {control:?}"
                    );
                }
            }
            if paints_app_title && effective_width < 1200.0 {
                for shape in title_shapes.iter().filter(|shape| shape.0.as_str() == title.as_str()) {
                    let (text, shown) = (&shape.0, &shape.1);
                    let painted: String = shown.chars().filter(|ch| !ch.is_whitespace()).collect();
                    assert!(!painted.is_empty(), "{language:?} at {effective_width}: title {text:?} paints some glyphs: {shown:?}");
                    assert!(
                        painted.chars().any(|ch| ch != '…'),
                        "{language:?} at {effective_width}: a narrow title may be omitted, but a painted title may not be only an ellipsis: {shown:?}"
                    );
                }
            }
            if paints_app_title && effective_width >= 1200.0 {
                let title_shape = title_shapes
                    .iter()
                    .find(|shape| shape.0.as_str() == title.as_str())
                    .unwrap_or_else(|| panic!("{language:?} at {effective_width}: the app paints the short title: {title_shapes:?}"));
                assert_eq!(
                    title_shape.1.as_str(),
                    title.as_str(),
                    "{language:?} at {effective_width}: the current short title is painted complete (long titles may still be ellipsized by the product budget): {title_shapes:?}"
                );
                let marker = title_shapes
                    .iter()
                    .find(|shape| shape.0.trim() == "•" && shape.1.contains('•'))
                    .unwrap_or_else(|| panic!("{language:?} at {effective_width}: the unsaved marker is painted: {title_shapes:?}"));
                assert!(
                    marker.2.width() > 0.5 && marker.2.height() > 0.5,
                    "{language:?} at {effective_width}: the unsaved marker has visible glyphs: {marker:?}"
                );
            }

            if effective_width == 320.0 || effective_width == 1200.0 {
                // The narrow bar may move secondary actions into More commands, but none of them
                // may disappear. The wide bar keeps them; both widths keep the trigger itself.
                let actions = ["AutoSave", "Home", "Save", "Undo", "Undo list", "Redo", "Share", "Comments", "Dark Mode"];
                let more_label = language.tr("More commands");
                let more_rect = h
                    .query_all_by_role_and_label(Role::Button, more_label)
                    .next()
                    .unwrap_or_else(|| panic!("{language:?} at {effective_width}: the title bar keeps its More commands trigger"))
                    .rect();
                assert!(
                    screen.contains_rect(more_rect) && more_rect.top() >= title_top - 0.5 && more_rect.bottom() <= title_bottom + 0.5,
                    "{language:?} at {effective_width}: More commands is inside the title bar: {more_rect:?} in {screen:?}"
                );
                let before = accessible_label_counts(&h);
                let missing: Vec<&str> = actions.iter().copied().filter(|name| accessible_label_count(&before, language.tr(name)) == 0).collect();
                let mut more_open = false;
                if !missing.is_empty() {
                    h.query_all_by_role_and_label(Role::Button, more_label).next().expect("the More commands trigger").click();
                    h.run_steps(4);
                    more_open = true;
                    let after = accessible_label_counts(&h);
                    for name in &missing {
                        let label = language.tr(name);
                        assert!(
                            accessible_label_count(&after, label) > accessible_label_count(&before, label),
                            "{language:?} at {effective_width}: title bar action {name:?} must stay reachable inline or through More commands"
                        );
                    }
                }
                if more_open {
                    key(&mut h, Key::Escape, Modifiers::NONE);
                    h.run_steps(3);
                }

                let share_label = language.tr("Share");
                let inline_share = h
                    .query_all_by_role_and_label(Role::Button, share_label)
                    .next()
                    .filter(|node| node.rect().top() >= title_top - 0.5 && node.rect().bottom() <= title_bottom + 0.5);
                if let Some(share) = inline_share {
                    share.click();
                } else {
                    h.query_all_by_role_and_label(Role::Button, more_label).next().expect("the More commands trigger").click();
                    h.run_steps(4);
                    let share_item = h
                        .query_all_by_role_and_label(Role::Button, share_label)
                        .find(|node| node.rect().top() >= title_bottom - 0.5)
                        .unwrap_or_else(|| panic!("{language:?} at {effective_width}: Share is reachable in More commands"));
                    share_item.click();
                }
                h.run_steps(4);
                let shared = accessible_label_counts(&h);
                for item in ["Export as PDF…", "Save a Copy as Excel Workbook (.xlsx)…", "Export as CSV…", "Export as Web Page (.html)…"] {
                    let label = language.tr(item);
                    assert!(accessible_label_count(&shared, label) > 0, "{language:?} at {effective_width}: Share keeps its submenu entry {item:?}");
                }
                key(&mut h, Key::Escape, Modifiers::NONE);
                key(&mut h, Key::Escape, Modifiers::NONE);
                h.run_steps(3);
            }

            let search_label = language.tr("Search commands");
            let search_rect = h
                .query_all_by_role_and_label(Role::Button, search_label)
                .next()
                .unwrap_or_else(|| panic!("{language:?} at {effective_width}: the title bar keeps its command search"))
                .rect();
            assert!(
                screen.contains_rect(search_rect) && search_rect.top() >= title_top - 0.5 && search_rect.bottom() <= title_bottom + 0.5,
                "{language:?} at {effective_width}: command search is inside the title bar: {search_rect:?} in {screen:?} (title bottom {title_bottom})"
            );
            {
                let search = h.query_all_by_role_and_label(Role::Button, search_label).next().expect("the command search control");
                search.click();
            }
            h.run_steps(4);
            assert_eq!(
                h.state().dialog.as_ref().map(|d| d.name()),
                Some("commandSearch"),
                "{language:?} at {effective_width}: a real click on command search opens the search window"
            );
        }
    }
}

#[test]
fn the_640_english_contextual_more_tabs_menu_is_narrow_near_its_button_and_unclipped() {
    let language = Language::En;
    let mut session = Session::new();
    session.new_workbook();
    session.execute("insert.table", json!({"range": "A1:B3", "header": true})).unwrap();
    session.execute("selection.set", json!({"cell": "B2"})).unwrap();
    let mut h = harness_with_session(vec2(640.0, 420.0), language, 100, "Home", session, |_| {});
    let screen = h.ctx.content_rect();
    let more_rect = {
        let more = h.get_by_label("More tabs");
        let rect = more.rect();
        more.click();
        rect
    };
    h.run_steps(4);
    assert!(tab_rect(&h, language, "Table Design").is_none(), "the contextual tab is hidden at 640px");
    let mut hidden: Vec<&'static str> = TABS.iter().copied().filter(|tab| tab_rect(&h, language, tab).is_none()).collect();
    hidden.push("Table Design");
    let rows: Vec<(&'static str, Rect)> = hidden
        .iter()
        .copied()
        .map(|tab| {
            let rect = menu_item_rect(&h, language, tab).unwrap_or_else(|| panic!("{tab:?} is in the opened More tabs menu"));
            (tab, rect)
        })
        .collect();
    assert!(!rows.is_empty(), "the More tabs menu has rows");

    let left = rows.iter().map(|(_, rect)| rect.left()).fold(f32::INFINITY, f32::min);
    let right = rows.iter().map(|(_, rect)| rect.right()).fold(f32::NEG_INFINITY, f32::max);
    let top = rows.iter().map(|(_, rect)| rect.top()).fold(f32::INFINITY, f32::min);
    let width = right - left;
    assert!(
        width <= screen.width() * 0.5,
        "640px English More tabs menu must narrow to its content instead of spanning the window: width {width}, rows {rows:?}"
    );
    let gap = if right < more_rect.left() {
        more_rect.left() - right
    } else if left > more_rect.right() {
        left - more_rect.right()
    } else {
        0.0
    };
    assert!(
        gap <= 24.0,
        "the More tabs menu sits beside or under its trigger button: menu x {left}..{right}, button x {}..{}, gap {gap}",
        more_rect.left(),
        more_rect.right()
    );
    assert!(top >= more_rect.bottom() - 1.0, "the More tabs menu opens below its trigger: menu top {top}, button bottom {}", more_rect.bottom());

    for (tab, rect) in &rows {
        assert!(
            rect.left() >= screen.left() + 8.0 - 0.5 && rect.right() <= screen.right() - 8.0 + 0.5,
            "{tab:?} leaves the 8px side safe area: {rect:?} in {screen:?}"
        );
        assert!(
            rect.top() >= screen.top() - 0.5 && rect.bottom() <= screen.bottom() - 8.0 + 0.5,
            "{tab:?} leaves the vertical safe area: {rect:?} in {screen:?}"
        );
        let expected = language.tr(tab);
        let (text_rect, clip) = h
            .output()
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Text(t) if t.galley.job.text == expected => {
                    let text_rect = Rect::from_min_size(t.pos, t.galley.size());
                    (text_rect.center().x >= rect.left()
                        && text_rect.center().x <= rect.right()
                        && text_rect.center().y >= rect.top()
                        && text_rect.center().y <= rect.bottom())
                    .then_some((text_rect, clipped.clip_rect))
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("{tab:?} is painted inside its menu row"));
        assert!(clip.contains_rect(text_rect), "{tab:?} label is clipped by its menu row: text {text_rect:?}, clip {clip:?}, row {rect:?}");
    }
}

#[test]
fn the_narrow_more_commands_menu_keeps_enter_and_toggle_state_inside_its_popup() {
    // 640x420 at 200% is the 320 logical px narrow window: AutoSave, Share and Dark Mode are all
    // in the title bar's overflow menu, whose height is bounded by the short window.
    let (mut h, picks) = narrow_titlebar_harness();
    assert!(h.query_all_by_label("AutoSave").next().is_none(), "the narrow bar overflows AutoSave into More commands");
    assert!(h.query_all_by_label("Share").next().is_none(), "the narrow bar overflows Share into More commands");
    assert!(h.query_all_by_label("Dark Mode").next().is_none(), "the narrow bar overflows Dark Mode into More commands");
    open_more_commands(&mut h);
    assert!(h.query_all_by_label("AutoSave").next().is_some(), "More commands lists AutoSave");
    assert!(h.query_all_by_label("Share").next().is_some(), "More commands lists Share");

    focus_menu_row(&mut h, "Share");
    key(&mut h, Key::Enter, Modifiers::NONE);
    h.run_steps(4);
    let copy_label = "Save a Copy as Excel Workbook (.xlsx)…";
    assert!(h.query_all_by_label(copy_label).next().is_some(), "Enter on Share opens its submenu, including {copy_label:?}");
    focus_menu_row(&mut h, copy_label);
    key(&mut h, Key::Enter, Modifiers::NONE);
    h.run_steps(3);
    assert_eq!(
        h.state().dialog.as_ref().map(|d| d.name()),
        Some("saveCopy"),
        "the Enter that opens Save a Copy must not confirm that same dialog frame"
    );
    assert_eq!(
        h.state().dialog.as_ref().expect("saveCopy stays open").values.get("path").and_then(|v| v.as_str()),
        Some(""),
        "Save a Copy stays at its empty path input"
    );
    assert_eq!(*picks.lock().unwrap(), 0, "the same Enter must not confirm Save a Copy or request the save picker");
    assert!(h.state().message.is_none(), "the unconfirmed dialog opens no message box");

    let (mut h, _picks) = narrow_titlebar_harness();
    open_more_commands(&mut h);
    focus_menu_row(&mut h, "AutoSave");
    let before_autosave = h.state().ui.autosave;
    let before_state = {
        let row = h.get_by_label("AutoSave");
        accessible_toggle_state(&row)
    };
    assert_eq!(before_state, Some(before_autosave), "AutoSave's menu row exposes its current on/off state");
    key(&mut h, Key::Enter, Modifiers::NONE);
    h.run_steps(4);
    assert_ne!(h.state().ui.autosave, before_autosave, "Enter on AutoSave toggles the preference");
    assert!(h.query_all_by_label("AutoSave").next().is_none(), "activating AutoSave closes the More commands menu");
    assert!(
        h.get_by_role_and_label(Role::Button, "More commands").is_focused(),
        "focus returns to the More commands trigger after AutoSave closes the menu"
    );
    open_more_commands(&mut h);
    {
        let row = h.get_by_label("AutoSave");
        assert_eq!(accessible_toggle_state(&row), Some(!before_autosave), "the reopened AutoSave row exposes its new on/off state");
    }

    let (mut h, _picks) = narrow_titlebar_harness();
    open_more_commands(&mut h);
    focus_menu_row(&mut h, "Dark Mode");
    let before_dark = h.ctx.theme() == egui::Theme::Dark;
    let before_state = {
        let row = h.get_by_label("Dark Mode");
        accessible_toggle_state(&row)
    };
    assert_eq!(before_state, Some(before_dark), "Dark Mode's menu row exposes its current checked state");
    key(&mut h, Key::Enter, Modifiers::NONE);
    h.run_steps(4);
    let after_dark = h.ctx.theme() == egui::Theme::Dark;
    assert_ne!(after_dark, before_dark, "Enter on Dark Mode toggles the theme");
    assert!(h.query_all_by_label("Dark Mode").next().is_none(), "activating Dark Mode closes the More commands menu");
    assert!(
        h.get_by_role_and_label(Role::Button, "More commands").is_focused(),
        "focus returns to the More commands trigger after Dark Mode closes the menu"
    );
    open_more_commands(&mut h);
    {
        let row = h.get_by_label("Dark Mode");
        assert_eq!(accessible_toggle_state(&row), Some(after_dark), "the reopened Dark Mode row exposes its new checked state");
    }

    let (mut h, _picks) = narrow_titlebar_harness();
    open_more_commands(&mut h);
    assert!(h.query_all_by_label("Print…").next().is_some(), "the height-limited More commands menu still lists its last row");
    focus_menu_row(&mut h, "Print…");
    h.run_steps(3);
    let last = h.get_by_label("Print…");
    let rect = last.rect();
    let screen = h.ctx.content_rect();
    let title_bottom = measured_app_top(&h) + title_bar_height();
    assert!(last.is_focused(), "the last More commands row takes keyboard focus");
    assert!(
        rect.top() >= title_bottom - 0.5 && rect.bottom() <= screen.bottom() - 8.0 + 0.5 && rect.height() >= 19.0,
        "focusing the last row scrolls it fully into the safe window area: {rect:?} in {screen:?}, title bottom {title_bottom}"
    );
}
