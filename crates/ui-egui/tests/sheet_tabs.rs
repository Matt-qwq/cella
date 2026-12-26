//! Overflowing worksheet tabs, exercised through their actual painted geometry and input.
use cella_engine::Session;
use cella_ui_egui::SheetApp;
use egui::{Event, Modifiers, PointerButton, Rect, Shape, pos2, vec2};
use serde_json::json;

type Harness = egui_kittest::Harness<'static, SheetApp>;

fn harness(width: f32, active: usize) -> Harness {
    harness_with(width, 30, active)
}

fn harness_with(width: f32, sheets: usize, active: usize) -> Harness {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("sheet.rename", json!({"sheet":0,"name":"Tab00"})).unwrap();
    for i in 1..sheets {
        s.execute("home.insertSheet", json!({"name":format!("Tab{i:02}")})).unwrap();
    }
    s.execute("sheet.activate", json!({"sheet":active})).unwrap();
    let mut fonts_ready = false;
    let mut h = Harness::builder().with_step_dt(1.0 / 60.0).with_size(vec2(width, 120.0)).build_ui_state(
        move |ui, app: &mut SheetApp| {
            if !fonts_ready {
                ui.ctx().set_fonts(cella_ui_egui::theme::font_definitions());
                fonts_ready = true;
                return;
            }
            app.grid.cells_rect = Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(ui.max_rect().width(), 80.0)));
            cella_ui_egui::tabs::sheet_tabs(app, ui);
        },
        SheetApp::new(s, Default::default()),
    );
    h.run_steps(20);
    h
}

fn tab(h: &Harness, name: &str) -> Option<(Rect, Rect)> {
    h.output().shapes.iter().find_map(|s| match &s.shape {
        Shape::Text(t) if t.galley.job.text == name => Some((t.visual_bounding_rect(), s.clip_rect)),
        _ => None,
    })
}

fn assert_visible(h: &Harness, name: &str) {
    let (text, clip) = tab(h, name).unwrap_or_else(|| panic!("{name} was not painted in the tab viewport"));
    assert!(clip.contains_rect(text), "{name} is clipped: text={text:?}, viewport={clip:?}");
}

fn click(h: &mut Harness, at: egui::Pos2) {
    h.input_mut().events.extend([
        Event::PointerMoved(at),
        Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE },
    ]);
    h.step();
    h.input_mut().events.push(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(20);
}

#[test]
fn opening_and_activating_late_sheets_reveals_their_tabs() {
    for width in [500.0, 1000.0] {
        let mut h = harness(width, 29);
        assert_visible(&h, "Tab29");
        h.state_mut().run("sheet.activate", json!({"sheet":0})).unwrap();
        h.run_steps(20);
        assert_visible(&h, "Tab00");
        h.state_mut().run("sheet.activate", json!({"sheet":20})).unwrap();
        h.run_steps(20);
        assert_visible(&h, "Tab20");
    }
}

/// A right-to-left sheet mirrors its tab bar (Excel keeps the sheet's direction for the strip): the
/// first sheet's tab sits to the right of the second's, and turning the flag off puts it back.
#[test]
fn a_right_to_left_sheet_mirrors_its_tabs() {
    let mut h = harness_with(900.0, 3, 0);
    let x = |h: &Harness, name: &str| tab(h, name).expect("painted").0.center().x;
    let (a, b) = (x(&h, "Tab00"), x(&h, "Tab01"));
    assert!(a < b, "left to right: Tab00 is left of Tab01 ({a} vs {b})");
    h.state_mut().run("view.rightToLeft", json!({"on": true})).unwrap();
    h.run_steps(20);
    let (a, b) = (x(&h, "Tab00"), x(&h, "Tab01"));
    assert!(a > b, "mirrored: Tab00 is right of Tab01 ({a} vs {b})");
    h.state_mut().run("view.rightToLeft", json!({"on": false})).unwrap();
    h.run_steps(20);
    let (a, b) = (x(&h, "Tab00"), x(&h, "Tab01"));
    assert!(a < b, "unmirrored again ({a} vs {b})");
}

#[test]
fn navigation_arrows_reveal_the_selected_tab() {
    let mut h = harness(700.0, 0);
    let (_, clip) = tab(&h, "Tab00").unwrap();
    // The Next arrow sits left of the All Sheets button (24 px) and the 8 px gap before the tabs.
    let next = pos2(clip.left() - 44.0, clip.center().y);
    for _ in 0..29 {
        click(&mut h, next);
    }
    assert_eq!(h.state().session.doc().unwrap().wb.active_sheet, 29);
    assert_visible(&h, "Tab29");
}

#[test]
fn manual_wheel_and_trackpad_browsing_does_not_change_selection_or_snap_back() {
    for delta in [vec2(0.0, -350.0), vec2(-350.0, 0.0)] {
        let mut h = harness(700.0, 0);
        let before = h.state().session.doc().unwrap().wb.clone();
        let (_, clip) = tab(&h, "Tab00").unwrap();
        h.input_mut().events.extend([
            Event::PointerMoved(clip.center()),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                phase: egui::TouchPhase::Start,
                delta: vec2(0.0, 0.0),
                modifiers: Modifiers::NONE,
                source: egui::MouseWheelSource::Wheel,
            },
        ]);
        h.step();
        h.input_mut().events.push(Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            phase: egui::TouchPhase::Move,
            delta,
            modifiers: Modifiers::NONE,
            source: egui::MouseWheelSource::Wheel,
        });
        h.step();
        h.input_mut().events.push(Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            phase: egui::TouchPhase::End,
            delta: vec2(0.0, 0.0),
            modifiers: Modifiers::NONE,
            source: egui::MouseWheelSource::Wheel,
        });
        h.run_steps(40);
        assert!(!tab(&h, "Tab00").is_some_and(|(r, c)| c.contains_rect(r)), "gesture should browse away from the selected tab: {delta:?}");
        assert_eq!(h.state().session.doc().unwrap().wb, before, "browsing tabs must not edit the workbook");
        h.run_steps(40);
        assert!(!tab(&h, "Tab00").is_some_and(|(r, c)| c.contains_rect(r)), "idle frames must not snap back");
        h.state_mut().run("sheet.activate", json!({"sheet":29})).unwrap();
        h.run_steps(20);
        assert_visible(&h, "Tab29");
    }
}
#[test]
fn hidden_sheets_long_names_and_window_resize_keep_active_tab_visible() {
    let mut h = harness(1000.0, 0);
    for sheet in 1..10 {
        h.state_mut().run("sheet.hide", json!({"sheet":sheet})).unwrap();
    }
    let name = "Quarterly results and forecasts";
    h.state_mut().run("sheet.rename", json!({"sheet":29,"name":name})).unwrap();
    h.state_mut().run("sheet.activate", json!({"sheet":29})).unwrap();
    h.run_steps(20);
    assert_visible(&h, name);
    // Narrow, but still wide enough for the long tab next to the arrows and the All Sheets button.
    h.set_size(vec2(560.0, 120.0));
    h.run_steps(20);
    assert_visible(&h, name);
    h.set_size(vec2(1000.0, 120.0));
    h.run_steps(20);
    assert_visible(&h, name);
    assert_eq!(h.state().session.doc().unwrap().wb.active_sheet, 29);
}

#[test]
fn new_sheet_button_stays_reachable_and_reveals_the_inserted_tab() {
    let mut h = harness(700.0, 29);
    let (_, clip) = tab(&h, "Tab29").unwrap();
    click(&mut h, pos2(clip.right() + 18.0, clip.center().y));
    let d = h.state().session.doc().unwrap();
    assert_eq!(d.wb.sheets.len(), 31);
    let name = d.wb.active().unwrap().name.clone();
    assert_visible(&h, &name);
}

#[test]
fn overflow_leaves_the_worksheet_scrollbar_reachable() {
    // The tab bar's horizontal scrollbar track keeps its share of the bar however many tabs
    // overflow; dragging its thumb is covered with a rendered grid in `interaction.rs`.
    for width in [500.0, 700.0, 1200.0] {
        let h = harness(width, 0);
        let track = h.state().grid.hscroll.expect("the tab bar has a horizontal scrollbar");
        assert!(track.width() >= 100.0, "{width}: the scrollbar keeps a usable width: {track:?}");
        assert!(track.left() >= 0.0 && track.right() <= width + 0.5, "{width}: the scrollbar is offscreen: {track:?}");
    }
}

/// A user's tab colour is theirs: it stays a band under the name, and the active tab still
/// carries the accent rule above it. The rule is the state; the colour is the sheet's identity.
#[test]
fn a_coloured_active_tab_keeps_its_band_and_the_active_rule() {
    use cella_ui_egui::theme::{Tokens, color32};
    let mut h = harness_with(900.0, 3, 1);
    h.state_mut().run("sheet.tabColor", json!({"sheet": 1, "color": "#FF0000"})).unwrap();
    h.state_mut().run("sheet.tabColor", json!({"sheet": 0, "color": "#00C000"})).unwrap();
    h.run_steps(20);
    let t = Tokens::get(&h.ctx);
    let active = active_tab_rect(&h, "Tab01");
    let rules: Vec<Rect> = h
        .output()
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            Shape::Rect(r) if r.fill == t.accent && (r.rect.height() - 2.5).abs() < 0.01 => Some(r.rect),
            _ => None,
        })
        .collect();
    assert!(rules.iter().any(|r| active.contains_rect(*r)), "the active tab keeps its 2.5 px accent rule");
    let red = color32([0xFF, 0x00, 0x00]);
    assert!(
        h.output().shapes.iter().any(|s| matches!(&s.shape, Shape::Rect(r) if r.fill == red && (r.rect.height() - 3.0).abs() < 0.01)),
        "the user's tab colour is still painted as a 3 px band"
    );
}

/// Browsing with the wheel may leave the active tab out of the viewport; the edge affordance
/// brings it back without activating another sheet.
#[test]
fn browsing_away_offers_a_way_back_to_the_active_tab() {
    use egui_kittest::kittest::Queryable as _;
    let mut h = harness(700.0, 0);
    let (_, clip) = tab(&h, "Tab00").unwrap();
    h.input_mut().events.extend([
        Event::PointerMoved(clip.center()),
        Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            phase: egui::TouchPhase::Start,
            delta: vec2(0.0, 0.0),
            modifiers: Modifiers::NONE,
            source: egui::MouseWheelSource::Wheel,
        },
    ]);
    h.step();
    h.input_mut().events.push(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        phase: egui::TouchPhase::Move,
        delta: vec2(-1200.0, 0.0),
        modifiers: Modifiers::NONE,
        source: egui::MouseWheelSource::Wheel,
    });
    h.step();
    h.input_mut().events.push(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        phase: egui::TouchPhase::End,
        delta: vec2(0.0, 0.0),
        modifiers: Modifiers::NONE,
        source: egui::MouseWheelSource::Wheel,
    });
    h.run_steps(40);
    assert!(!tab(&h, "Tab00").is_some_and(|(r, c)| c.contains_rect(r)), "the wheel browsed away from the active tab");
    let button = h.get_by_label("Go To").rect();
    assert!(button.left() >= clip.right() - 0.5, "the return button sits beside the strip, not over a tab: {button:?} vs {clip:?}");
    h.get_by_label("Go To").click();
    h.run_steps(40);
    assert_visible(&h, "Tab00");
}

/// The status bar's right cluster keeps its zoom controls whole at the minimum window width; the
/// figures are the part that gives way, never the slider.
#[test]
fn a_narrow_status_bar_keeps_the_zoom_controls_whole() {
    use egui_kittest::kittest::Queryable as _;
    let mut session = Session::new();
    session.new_workbook();
    session.execute("range.setValues", json!({"range": "A1:B2", "values": [[1, 2], [3, 4]]})).unwrap();
    session.execute("selection.set", json!({"range": "A1:B2"})).unwrap();
    let mut app = SheetApp::new(session, Default::default());
    app.ui.set_status_stats([true; 6]);
    let mut fonts_ready = false;
    let mut h = egui_kittest::Harness::builder().with_size(vec2(640.0, 120.0)).build_ui_state(
        move |ui, app: &mut SheetApp| {
            if !fonts_ready {
                ui.ctx().set_fonts(cella_ui_egui::theme::font_definitions());
                fonts_ready = true;
                return;
            }
            cella_ui_egui::tabs::status_bar(app, ui);
        },
        app,
    );
    h.run_steps(20);
    let zoom = h.get_by_label("100%").rect();
    assert!(zoom.right() <= 640.5, "the zoom percentage stays inside the window: {zoom:?}");
    let slider = h.get_by_label("Zoom").rect();
    assert!(slider.width() >= 60.0, "the zoom slider keeps a usable track: {slider:?}");
    if let Some(sum) = h.query_by_label_contains("Sum:") {
        assert!(sum.rect().right() <= slider.left(), "the figures stop before the zoom cluster: {sum:?} vs {slider:?}");
    }
}

#[test]
fn right_clicking_a_tab_activates_its_sheet_so_the_menu_acts_on_it() {
    let mut h = harness(1200.0, 0);
    h.state_mut().run("sheet.activate", json!({"sheet":3})).unwrap();
    h.state_mut().run("review.protectSheet", json!({})).unwrap();
    h.state_mut().run("sheet.activate", json!({"sheet":0})).unwrap();
    // Tall enough for the whole tab menu to be painted.
    h.set_size(vec2(1200.0, 600.0));
    h.run_steps(20);
    let (text, _) = tab(&h, "Tab03").unwrap();
    let at = text.center();
    h.input_mut().events.extend([
        Event::PointerMoved(at),
        Event::PointerButton { pos: at, button: PointerButton::Secondary, pressed: true, modifiers: Modifiers::NONE },
    ]);
    h.step();
    h.input_mut().events.push(Event::PointerButton { pos: at, button: PointerButton::Secondary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(20);
    assert_eq!(h.state().session.doc().unwrap().wb.active_sheet, 3, "right-clicking Tab03 should activate it");
    // The menu now offers Unprotect for the protected sheet that was clicked, not Protect for the one that was active.
    let texts: Vec<String> = h
        .output()
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            Shape::Text(t) => Some(t.galley.job.text.clone()),
            _ => None,
        })
        .collect();
    assert!(texts.iter().any(|t| t == "Unprotect Sheet…"), "menu should offer Unprotect Sheet…, painted: {texts:?}");
}

/// The New sheet button's left edge. The scrollbar track starts 8 px after the 26 px button.
fn new_sheet_left(h: &Harness) -> f32 {
    h.state().grid.hscroll.expect("the tab bar has a horizontal scrollbar").left() - 8.0 - 26.0
}

/// The painted background of the active tab: the smallest fill enclosing its name (the bar's own fill encloses it too).
fn active_tab_rect(h: &Harness, name: &str) -> Rect {
    let (text, _) = tab(h, name).unwrap();
    h.output()
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            Shape::Rect(r) if r.rect.contains_rect(text) => Some(r.rect),
            _ => None,
        })
        .min_by(|a, b| a.area().total_cmp(&b.area()))
        .unwrap_or_else(|| panic!("{name} has no painted tab background"))
}

#[test]
fn new_sheet_button_follows_the_last_tab() {
    for width in [700.0, 1200.0] {
        let h = harness_with(width, 2, 1);
        let last = active_tab_rect(&h, "Tab01");
        let plus = new_sheet_left(&h);
        assert!(plus >= last.right() && plus - last.right() <= 12.0, "{width}: + at {plus}, last tab ends at {}", last.right());
    }
}

#[test]
fn overflowing_tabs_keep_their_share_and_the_new_sheet_button_after_it() {
    for width in [700.0, 1200.0] {
        let h = harness(width, 0);
        let (_, viewport) = tab(&h, "Tab00").unwrap();
        assert!(viewport.width() <= width * 0.6, "{width}: the tab strip grew past its share: {viewport:?}");
        let plus = new_sheet_left(&h);
        assert!(plus >= viewport.right() && plus - viewport.right() <= 12.0, "{width}: + at {plus}, strip ends at {}", viewport.right());
    }
}

/// The tab menu is drawn by the shared row renderer, so it takes and shows its letters like the
/// cell and header menus: right-click Tab03, press D, and that sheet is gone.
#[test]
fn the_tab_menu_takes_its_letter_and_shows_it() {
    let mut h = harness_with(1200.0, 4, 0);
    h.set_size(vec2(1200.0, 600.0));
    h.run_steps(20);
    let (text, _) = tab(&h, "Tab03").unwrap();
    let at = text.center();
    h.input_mut().events.extend([
        Event::PointerMoved(at),
        Event::PointerButton { pos: at, button: PointerButton::Secondary, pressed: true, modifiers: Modifiers::NONE },
    ]);
    h.step();
    h.input_mut().events.push(Event::PointerButton { pos: at, button: PointerButton::Secondary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(20);
    // The letters are painted text, so they are in the output: D, R, M, U, T, H, P and S all show.
    let texts: Vec<String> = h
        .output()
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            Shape::Text(t) => Some(t.galley.job.text.clone()),
            _ => None,
        })
        .collect();
    for letter in ["D", "R", "M", "U", "T", "H", "P", "S"] {
        assert!(texts.iter().any(|t| t == letter), "the tab menu shows {letter}: {texts:?}");
    }
    h.input_mut().events.push(Event::Text("d".into()));
    h.run_steps(4);
    assert_eq!(h.state().session.doc().unwrap().wb.sheets.len(), 3, "D deleted the sheet");
}

/// The Tab Color row is the tab menu's one submenu. It is drawn by the same row renderer as its
/// siblings (the arrow sits outside the letter column) and opens the palette; it used to be an
/// egui menu button, a row of another height, hover and letter column.
#[test]
fn the_tab_colour_row_opens_its_palette() {
    use egui_kittest::kittest::Queryable as _;
    let mut h = harness_with(1200.0, 4, 0);
    h.set_size(vec2(1200.0, 600.0));
    h.run_steps(20);
    let (text, _) = tab(&h, "Tab03").unwrap();
    let at = text.center();
    h.input_mut().events.extend([
        Event::PointerMoved(at),
        Event::PointerButton { pos: at, button: PointerButton::Secondary, pressed: true, modifiers: Modifiers::NONE },
    ]);
    h.step();
    h.input_mut().events.push(Event::PointerButton { pos: at, button: PointerButton::Secondary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(20);
    assert!(h.query_by_label("Tab Color").is_some(), "the tab menu offers Tab Color");
    h.get_by_label("Tab Color").click();
    h.run_steps(10);
    assert!(h.query_by_label("No Color").is_some(), "Tab Color opens its palette beside the menu");
}

/// The status bar's figures answer a right-click with the chooser that picks which figures show,
/// and the chooser is drawn by the shared menu renderer. The press target covers the figures
/// (the cluster is laid out right to left, which had left the target empty).
#[test]
fn right_clicking_the_status_figures_opens_the_figure_chooser() {
    use egui_kittest::kittest::Queryable as _;
    let mut session = Session::new();
    session.new_workbook();
    session.execute("range.setValues", json!({"range": "A1:B2", "values": [[1, 2], [3, 4]]})).unwrap();
    session.execute("selection.set", json!({"range": "A1:B2"})).unwrap();
    let mut fonts_ready = false;
    let mut h = egui_kittest::Harness::builder().with_size(vec2(1200.0, 120.0)).build_ui_state(
        move |ui, app: &mut SheetApp| {
            if !fonts_ready {
                ui.ctx().set_fonts(cella_ui_egui::theme::font_definitions());
                fonts_ready = true;
                return;
            }
            cella_ui_egui::tabs::status_bar(app, ui);
        },
        SheetApp::new(session, Default::default()),
    );
    h.run_steps(20);
    let at = h.get_by_label_contains("Sum:").rect().center();
    h.input_mut().events.extend([
        Event::PointerMoved(at),
        Event::PointerButton { pos: at, button: PointerButton::Secondary, pressed: true, modifiers: Modifiers::NONE },
    ]);
    h.step();
    h.input_mut().events.push(Event::PointerButton { pos: at, button: PointerButton::Secondary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(10);
    assert!(h.state().ui.status_stats()[0], "Sum starts on, as Excel's default");
    assert!(h.query_by_label("Sum").is_some(), "the right-click opened the figure chooser");
    h.get_by_label("Sum").click();
    h.run_steps(5);
    assert!(!h.state().ui.status_stats()[0], "the chooser turned Sum off");
}
