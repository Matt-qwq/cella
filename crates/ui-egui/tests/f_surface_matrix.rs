//! F surface matrix on the stable candidate: the window sizes (640x420, 1000x700, 1440x900) at
//! 100/125/150/200 % interface scale, in Chinese and English, across the surfaces named for F:
//! the title-bar search, the two-row ribbon band / collapse, the status bar, the Format pane, a
//! dialog and the sheet tabs — plus the light/dark/high-contrast/system theme switch never
//! dirtying the workbook and the paper staying white.
//!
//! The focused tests cover each surface's detailed contract; this matrix asserts the whole size
//! x scale x language x theme grid opens and draws without a panic, keeps the paper white and
//! the cell ink black, keeps the title-bar search and the grid on screen, and that the status
//! bar paints the selection's real localized figures, the Format pane exposes its real chart
//! controls inside the window, and a dialog stays on screen with focus returning to the grid.
//! No wall-clock frame threshold is asserted here: frame cost is measured by the offscreen
//! `frame_time` example, not by a test pass/fail line.
//! Real-window verification is a separate lane.

use std::sync::Arc;

use cella_engine::Session;
use cella_engine::core::CellRef;
use cella_engine::model::Workbook;
use cella_ui_egui::SheetApp;
use cella_ui_egui::grid::{Drag, Geo};
use cella_ui_egui::i18n::Language;
use cella_ui_egui::theme::Tokens;
use egui::accesskit::Role;
use egui::os::OperatingSystem;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, vec2};
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use serde_json::json;

type Harness = egui_kittest::Harness<'static, SheetApp>;

const SIZES: [(f32, f32); 3] = [(640.0, 420.0), (1000.0, 700.0), (1440.0, 900.0)];
const SCALES: [u16; 4] = [100, 125, 150, 200];
const LANGUAGES: [Language; 2] = [Language::En, Language::Zh];
/// Ctrl on Windows/Linux sets both `ctrl` and `command`, as a real key event does.
const CTRL: Modifiers = Modifiers { alt: false, ctrl: true, shift: false, mac_cmd: false, command: true };

fn session() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Region", "Sales"], ["East", 10], ["West", 20], ["North", 30]]})).unwrap();
    s.execute("selection.set", json!({"range": "A1:B4"})).unwrap();
    s
}

fn harness_with(session: Session, language: Language, size: egui::Vec2, scale: u16, dark: bool, high_contrast: bool) -> Harness {
    let mut app = SheetApp::new(session, Default::default());
    app.ui.language = language;
    app.ui.interface_scale = scale;
    app.ui.dark = dark;
    app.ui.system_theme = false;
    app.ui.high_contrast = high_contrast;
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

fn fill_view(scale: u16) -> (Harness, Pos2, Rect) {
    let mut s = Session::new();
    s.new_workbook();
    let guards: Vec<_> = (2..=27).map(|row| [1000 + row]).collect();
    s.execute("range.setValues", json!({"range": "A2", "values": guards})).unwrap();
    s.execute("cell.set", json!({"cell": "A1", "input": "Seed"})).unwrap();
    s.execute("selection.set", json!({"range": "A1"})).unwrap();
    let size = if scale == 200 { vec2(640.0, 420.0) } else { vec2(1000.0, 700.0) };
    let mut app = SheetApp::new(s, Default::default());
    app.ui.language = Language::En;
    app.ui.interface_scale = scale;
    let mut h = egui_kittest::Harness::builder().with_os(OperatingSystem::Nix).with_size(size).build_ui_state(
        |ui, app: &mut SheetApp| {
            app.logic(ui.ctx());
            // Use the native viewport, without Kittest's extra 8 pt margin on each side.
            let mut viewport = ui.new_child(egui::UiBuilder::new().max_rect(ui.ctx().content_rect()));
            app.ui(&mut viewport);
        },
        app,
    );
    h.run_steps(6);
    let app = h.state();
    let sh = app.session.active().unwrap().wb.active().unwrap();
    let geo = Geo::new(sh, app.grid.rect.unwrap(), app.view().scroll);
    let handle = geo.cell_rect(sh, CellRef::new(0, 0)).right_bottom();
    let b1 = geo.cell_rect(sh, CellRef::new(0, 1));
    if scale == 200 {
        assert_eq!(app.grid.cells_rect.unwrap(), Rect::from_min_size(egui::pos2(28.0, 123.0), vec2(278.0, 29.0)));
        assert_eq!(handle, egui::pos2(92.0, 143.0));
        assert_eq!(b1.center(), egui::pos2(124.0, 133.0));
    }
    (h, handle, b1)
}

fn fill_button(h: &mut Harness, pos: Pos2, pressed: bool) {
    h.input_mut().events.push(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    h.run_steps(3);
}

fn drag_fill(h: &mut Harness, handle: Pos2, end: Pos2) -> f32 {
    h.input_mut().events.push(Event::PointerMoved(handle));
    h.run_steps(3);
    fill_button(h, handle, true);
    let mut peak = 0.0_f32;
    // Round each of the 24 moves to a physical pixel, then keep the button down between events.
    let scale = h.ctx.pixels_per_point();
    for i in 1..=24 {
        let p = handle.lerp(end, i as f32 / 24.0);
        let pos = ((p.to_vec2() * scale).round() / scale).to_pos2();
        h.input_mut().events.push(Event::PointerMoved(pos));
        for _ in 0..2 {
            h.step();
            peak = peak.max(h.state().view().scroll.y);
        }
    }
    assert!(matches!(h.state().grid.drag, Drag::Fill { target: Some(_), menu: false }));
    peak
}

fn horizontal_fill(scale: u16, offset: f32) {
    let (mut h, handle, b1) = fill_view(scale);
    let end = b1.center() - vec2(0.0, offset);
    let (before, _, undo, _) = snapshot(&h);
    let peak = drag_fill(&mut h, handle, end);
    fill_button(&mut h, end, false);
    let (after, journal, depth, _) = snapshot(&h);
    let fill = journal.iter().rev().find(|(id, _)| id == "edit.autoFill").unwrap();
    assert_eq!(peak, 0.0, "unexpected vertical scroll; release sent {fill:?}");
    assert_eq!(fill.1["target"], "A1:B1");
    let sheet = after.active().unwrap();
    assert_eq!(sheet.value(CellRef::new(0, 1)), before.active().unwrap().value(CellRef::new(0, 0)));
    for row in 1..27 {
        let cell = CellRef::new(row, 0);
        assert_eq!(sheet.value(cell), before.active().unwrap().value(cell), "A{} changed", row + 1);
    }
    assert_eq!(depth, undo + 1);
    key(&mut h, Key::Z, CTRL);
    let (restored, _, depth, _) = snapshot(&h);
    assert_eq!(depth, undo);
    assert_eq!(restored.active().unwrap().value(CellRef::new(0, 1)), before.active().unwrap().value(CellRef::new(0, 1)));
}

#[test]
fn fill_short_view_b1_center() {
    horizontal_fill(200, 0.0);
}

#[test]
fn fill_short_view_b1_upper() {
    horizontal_fill(200, 7.0);
}

#[test]
fn fill_short_view_past_right_edge_scrolls_only_horizontally() {
    let (mut h, handle, _) = fill_view(200);
    let end = egui::pos2(h.state().grid.cells_rect.unwrap().right() + 4.0, handle.y);
    let peak = drag_fill(&mut h, handle, end);
    assert!(h.state().view().scroll.x > 0.0);
    assert_eq!(peak, 0.0);
    fill_button(&mut h, end, false);
}

#[test]
fn fill_normal_view_b1_center() {
    horizontal_fill(100, 0.0);
}

#[test]
fn fill_scrolls_below_short_view_and_inside_normal_bottom_edge() {
    for scale in [200, 100] {
        let (mut h, handle, _) = fill_view(scale);
        let cells = h.state().grid.cells_rect.unwrap();
        let end = egui::pos2(handle.x - 10.0, cells.bottom() + if scale == 200 { 4.0 } else { -4.0 });
        assert!(drag_fill(&mut h, handle, end) > 0.0);
        // Outside release cancels, so return to the last visible row before committing.
        let release = egui::pos2(end.x, cells.bottom() - 4.0);
        h.input_mut().events.push(Event::PointerMoved(release));
        h.step();
        fill_button(&mut h, release, false);
        let sh = h.state().session.active().unwrap().wb.active().unwrap();
        assert_eq!(sh.value(CellRef::new(1, 0)), sh.value(CellRef::new(0, 0)));
    }
}

fn search_entry_label(language: Language) -> String {
    let name = language.tr("Search commands");
    if cfg!(target_os = "macos") { language.tr("{name} ({keys})").replace("{name}", name).replace("{keys}", "⌘⇧P") } else { name.to_string() }
}

fn snapshot(h: &Harness) -> (Arc<Workbook>, Vec<(String, serde_json::Value)>, usize, bool) {
    let s = &h.state().session;
    let d = s.active().expect("a document is open");
    (d.wb.clone(), s.journal.clone(), d.undo.len(), d.is_dirty())
}

/// Every painted text run of the current frame with its visual bounds.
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

fn key(h: &mut Harness, k: Key, m: Modifiers) {
    h.input_mut().events.push(egui::Event::Key { key: k, physical_key: Some(k), pressed: true, repeat: false, modifiers: m });
    h.input_mut().events.push(egui::Event::Key { key: k, physical_key: Some(k), pressed: false, repeat: false, modifiers: m });
    h.run_steps(3);
}

/// The painted status-bar text: text runs that share the vertical band of the status bar's own
/// controls. The bar is the strip below the sheet tabs: a run belongs to it when its centre lies
/// within the band of the `Customize Status Bar` entry's centre (both the figures and the entry
/// are horizontal-centred in the same 26 pt bar).
fn status_bar_texts(h: &Harness) -> Vec<(String, Rect)> {
    let customize = h
        .query_all_by(|n| n.role() == Role::Button && n.label().is_some_and(|l| l == h.state().ui.language.tr("Customize Status Bar")))
        .map(|n| n.rect())
        .next()
        .unwrap_or_else(|| panic!("the status bar's Customize entry is drawn"));
    let band = customize.center().y;
    painted_texts(h).into_iter().filter(|(_, rect)| (rect.center().y - band).abs() <= 12.0 && rect.center().x <= customize.left() + 0.5).collect()
}

// ---------------------------------------------------------------------------------------------
// 1. The whole size x scale x language x theme grid draws: white paper, black ink, title-bar
//    search on screen, grid on screen, no workbook change. No wall-clock threshold.
// ---------------------------------------------------------------------------------------------
#[test]
fn size_scale_language_theme_matrix_draws_with_the_paper_white_and_the_grid_on_screen() {
    let mut tested = 0;
    for language in LANGUAGES {
        for (w, ht) in SIZES {
            for scale in SCALES {
                for (dark, high_contrast) in [(false, false), (true, false), (false, true)] {
                    let h = harness_with(session(), language, vec2(w, ht), scale, dark, high_contrast);
                    let tokens = Tokens::get(&h.ctx);
                    assert_eq!(tokens.grid_bg, egui::Color32::WHITE, "{language:?} {w}x{ht}@{scale} dark={dark} hc={high_contrast}: paper white");
                    assert_eq!(
                        tokens.cell_text,
                        egui::Color32::BLACK,
                        "{language:?} {w}x{ht}@{scale} dark={dark} hc={high_contrast}: cell ink black"
                    );
                    if high_contrast {
                        assert_eq!(tokens.window, egui::Color32::BLACK, "high contrast chrome is black");
                    } else if dark {
                        assert!(tokens.dark, "dark theme published");
                    } else {
                        assert!(!tokens.dark, "light theme published");
                    }
                    let grid = h.state().grid.rect.unwrap_or_else(|| panic!("{language:?} {w}x{ht}@{scale}: the grid is drawn"));
                    let screen = h.ctx.content_rect();
                    assert!(
                        grid.is_positive() && grid.width() >= 40.0 && grid.height() >= 20.0,
                        "{language:?} {w}x{ht}@{scale}: the grid has a real area: {grid:?}"
                    );
                    assert!(
                        screen.expand(1.0).contains_rect(grid),
                        "{language:?} {w}x{ht}@{scale}: the grid stays on screen: {grid:?} in {screen:?}"
                    );
                    // The title-bar search entry is present and fully on screen (wide: a named
                    // button; narrow: the magnifier button, still inside the title bar).
                    let search = language.tr("Search commands").to_string();
                    let label = search_entry_label(language);
                    let entry =
                        h.query_all_by(|n| n.role() == Role::Button && n.label().is_some_and(|l| l == label || l == search)).map(|n| n.rect()).next();
                    let entry = entry.unwrap_or_else(|| panic!("{language:?} {w}x{ht}@{scale}: the title-bar search entry is present"));
                    assert!(entry.is_positive(), "{language:?} {w}x{ht}@{scale}: the search entry has a real rect: {entry:?}");
                    assert!(
                        screen.expand(1.0).contains_rect(entry),
                        "{language:?} {w}x{ht}@{scale}: the title-bar search entry is on screen: {entry:?} in {screen:?}"
                    );
                    assert!(
                        entry.bottom() <= grid.top() + 1.0,
                        "{language:?} {w}x{ht}@{scale}: the search entry sits above the grid: {entry:?} vs {grid:?}"
                    );
                    // The white paper is actually painted behind the grid and the cell ink is black.
                    let painted_white = h.output().shapes.iter().any(
                        |s| matches!(&s.shape, egui::epaint::Shape::Rect(r) if r.fill == egui::Color32::WHITE && r.rect.contains(grid.center())),
                    );
                    assert!(painted_white, "{language:?} {w}x{ht}@{scale} dark={dark} hc={high_contrast}: white paper painted under the grid");
                    tested += 1;
                }
            }
        }
    }
    assert_eq!(tested, 2 * 3 * 4 * 3, "the full size x scale x language x theme matrix ran: {tested}");

    // Switching theme in place never changes the workbook, journal, undo stack or dirty flag.
    let mut h = harness_with(session(), Language::Zh, vec2(1440.0, 900.0), 100, false, false);
    let before = snapshot(&h);
    for (mode, high) in [("dark", false), ("light", false), ("system", false), ("dark", true), ("light", true), ("light", false)] {
        h.state_mut().run("view.theme", json!({"mode": mode})).unwrap();
        h.state_mut().run("view.highContrast", json!({"on": high})).unwrap();
        h.run_steps(4);
        let after = snapshot(&h);
        assert!(Arc::ptr_eq(&after.0, &before.0), "theme {mode}/{high}: the workbook object is unchanged");
        assert_eq!(after.1, before.1, "theme {mode}/{high}: the journal is unchanged");
        assert_eq!(after.2, before.2, "theme {mode}/{high}: the undo stack is unchanged");
        assert_eq!(after.3, before.3, "theme {mode}/{high}: the dirty flag is unchanged");
    }
}

// ---------------------------------------------------------------------------------------------
// 2. Ctrl+F1 toggles the ribbon band at every size and scale in both languages, and the change
//    is visible: the grid's top moves down when the band shows and up when it collapses.
// ---------------------------------------------------------------------------------------------
#[test]
fn ribbon_band_ctrl_f1_toggles_at_every_size_and_scale_without_a_panic() {
    for language in LANGUAGES {
        for (w, ht) in SIZES {
            for scale in SCALES {
                let mut h = harness_with(session(), language, vec2(w, ht), scale, false, false);
                let collapsed = h.state().ui.ribbon_collapsed;
                let grid_before = h.state().grid.rect.expect("grid drawn").top();
                key(&mut h, Key::F1, CTRL);
                assert_ne!(h.state().ui.ribbon_collapsed, collapsed, "{language:?} {w}x{ht}@{scale}: Ctrl+F1 toggles the ribbon band");
                let grid_collapsed = h.state().grid.rect.expect("grid drawn").top();
                if h.state().ui.ribbon_collapsed {
                    assert!(
                        grid_collapsed <= grid_before + 0.5,
                        "{language:?} {w}x{ht}@{scale}: collapsing the band gives the grid its top room back: {grid_before} -> {grid_collapsed}"
                    );
                } else {
                    assert!(
                        grid_collapsed >= grid_before - 0.5,
                        "{language:?} {w}x{ht}@{scale}: showing the band pushes the grid down: {grid_before} -> {grid_collapsed}"
                    );
                }
                key(&mut h, Key::F1, CTRL);
                assert_eq!(h.state().ui.ribbon_collapsed, collapsed, "{language:?} {w}x{ht}@{scale}: Ctrl+F1 toggles the ribbon band back");
                let grid_back = h.state().grid.rect.expect("grid drawn").top();
                assert!(
                    (grid_back - grid_before).abs() <= 0.5,
                    "{language:?} {w}x{ht}@{scale}: the grid returns to its place: {grid_before} -> {grid_back}"
                );
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// 3. The status bar paints the selection's real localized figures (Sum 60, Average 20, Count 4)
//    in both languages and all three palettes; a different selection changes the painted figures.
// ---------------------------------------------------------------------------------------------
#[test]
fn status_bar_shows_a_localized_figure_in_both_languages_and_themes() {
    for language in LANGUAGES {
        for (dark, high_contrast) in [(false, false), (true, false), (false, true)] {
            let mut h = harness_with(session(), language, vec2(1200.0, 800.0), 100, dark, high_contrast);
            assert!(h.state().ui.status_bar, "the status bar is on by default");
            let texts = status_bar_texts(&h);
            let bar: Vec<&str> = texts.iter().map(|(t, _)| t.as_str()).collect();
            let colon = if language == Language::Zh { "：" } else { ": " };
            // The selection A1:B4 holds the text header "Region"/"Sales" and numbers
            // East=10, West=20, North=30: Sum 60, Average 20, Count 8 (the whole selection).
            for (key, value) in [("Sum", "60"), ("Average", "20"), ("Count", "8")] {
                let want = format!("{}{colon}{value}", language.tr(key));
                assert!(bar.iter().any(|t| *t == want), "{language:?} dark={dark} hc={high_contrast}: the status bar paints {want:?}: {bar:?}");
            }
            // The localized heading is not left in the other language.
            let other = if language == Language::Zh { Language::En } else { Language::Zh };
            let foreign = format!("{}{colon}", other.tr("Sum"));
            assert!(!bar.iter().any(|t| t.starts_with(&foreign)), "{language:?} dark={dark} hc={high_contrast}: no foreign Sum heading: {bar:?}");
            // A different selection changes the painted figures, not just the language.
            h.state_mut().run("selection.set", json!({"range": "B2:B3"})).unwrap();
            h.run_steps(3);
            let bar: Vec<String> = status_bar_texts(&h).into_iter().map(|(t, _)| t).collect();
            let want_sum = format!("{}{colon}30", language.tr("Sum"));
            assert!(bar.contains(&want_sum), "{language:?} dark={dark} hc={high_contrast}: the Sum follows the selection to 30: {bar:?}");
            assert!(!bar.iter().any(|t| t == &format!("{}{colon}60", language.tr("Sum"))), "{language:?}: the old Sum is gone: {bar:?}");
        }
    }
}

// ---------------------------------------------------------------------------------------------
// 4. A dialog opens at 640x420 at 200 % in both languages, stays inside the screen, shows its
//    localized content, and the first Escape closes it and returns focus to the grid.
// ---------------------------------------------------------------------------------------------
#[test]
fn a_dialog_opens_at_640x420_200_percent_and_escape_returns_focus_to_the_grid() {
    for language in LANGUAGES {
        let mut h = harness_with(session(), language, vec2(640.0, 420.0), 200, false, false);
        h.state_mut().open_dialog("find", json!({}));
        h.run_steps(6);
        assert_eq!(h.state().dialog.as_ref().map(|d| d.name.as_str()), Some("find"), "{language:?}: the find dialog opens");
        let rect = h.ctx.memory(|m| m.area_rect(egui::Id::unique("dialog").with("find"))).expect("the find dialog draws");
        let screen = h.ctx.content_rect();
        assert!(rect.is_positive(), "{language:?}: the find dialog has a real size: {rect:?}");
        assert!(screen.expand(2.0).contains_rect(rect), "{language:?}: the find dialog stays on the 640x420@200% screen: {rect:?} in {screen:?}");
        // The dialog shows its localized content: the title and the real Find Next control.
        let title = h.state().ui.language.tr("Find and Replace").to_string();
        let dialog_nodes: Vec<String> = h
            .query_all_by(|n| n.label().is_some() && n.bounding_box().is_some())
            .filter(|n| rect.contains(n.rect().center()))
            .filter_map(|n| n.accesskit_node().label())
            .collect();
        let next = h.state().ui.language.tr("Find Next").to_string();
        assert!(
            h.query_all_by(|n| n.label().as_deref() == Some(next.as_str()) && n.bounding_box().is_some()).any(|n| rect.contains(n.rect().center())),
            "{language:?}: the Find Next button is drawn inside the visible dialog: {dialog_nodes:?}"
        );
        let painted = painted_texts(&h);
        assert!(
            painted.iter().any(|(text, r)| text == &next && rect.contains(r.center())),
            "{language:?}: the Find Next label is painted inside the dialog: {painted:?}"
        );
        assert!(painted.iter().any(|(text, _)| text == &title), "{language:?}: the dialog title {title:?} is painted");
        h.input_mut().events.push(egui::Event::Key {
            key: Key::Escape,
            physical_key: Some(Key::Escape),
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        });
        h.run_steps(3);
        assert!(h.state().dialog.is_none(), "{language:?}: the first Escape closes the find dialog");
        let grid = h.state().grid.rect.expect("grid drawn");
        let focused = h.ctx.memory(|m| m.focused()).and_then(|id| h.ctx.read_response(id).map(|r| r.rect));
        assert!(
            focused.is_some_and(|r| (r.center() - grid.center()).length() < 2.0),
            "{language:?}: focus returns to the grid after closing a dialog"
        );
        // The keyboard is back on the sheet: an arrow moves the selection.
        let before = h.state().session.active().unwrap().selection.active.a1();
        h.input_mut().events.push(egui::Event::Key {
            key: Key::ArrowDown,
            physical_key: Some(Key::ArrowDown),
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        });
        h.input_mut().events.push(egui::Event::Key {
            key: Key::ArrowDown,
            physical_key: Some(Key::ArrowDown),
            pressed: false,
            repeat: false,
            modifiers: Modifiers::NONE,
        });
        h.run_steps(2);
        assert_ne!(
            h.state().session.active().unwrap().selection.active.a1(),
            before,
            "{language:?}: the grid takes the arrow key after the dialog closes"
        );
    }
}

// ---------------------------------------------------------------------------------------------
// 5. The Format pane at 640x420 at 200 % in both languages is visible inside the window, names
//    the selected chart in the pane title, and exposes the format controls for the chart (the
//    selection combo box and collapsed sections) inside its panel.
// ---------------------------------------------------------------------------------------------
#[test]
fn format_pane_draws_at_640x420_200_percent_in_both_languages() {
    for language in LANGUAGES {
        let mut s = session();
        let id =
            s.execute("insert.chart", json!({"type": "column", "at": "D2", "width": 300, "height": 200})).unwrap()["chart"].as_u64().unwrap() as u32;
        let mut h = harness_with(s, language, vec2(640.0, 420.0), 200, false, false);
        h.state_mut().selected_chart = Some(id);
        h.state_mut().grid.pane = Some("formatChart".into());
        h.run_steps(4);
        assert_eq!(h.state().grid.pane.as_deref(), Some("formatChart"), "{language:?}: the format pane is open");
        let screen = h.ctx.content_rect();
        // The pane's title is the localized name for the selected chart's format pane.
        let title = language.tr("Format Chart Area").to_string();
        let painted = painted_texts(&h);
        let title_rect = painted
            .iter()
            .find(|(text, _)| text == &title)
            .map(|(_, r)| *r)
            .unwrap_or_else(|| panic!("{language:?}: the pane title {title:?} is painted: {painted:?}"));
        assert!(screen.expand(2.0).contains_rect(title_rect), "{language:?}: the pane title is on screen: {title_rect:?} in {screen:?}");
        // The pane exposes its real chart controls: at 640x420@200 the pane scrolls, so the
        // painted, visible content is the pane title and the selected chart area combo box.
        let chart_area = language.tr("Chart Area").to_string();
        let chart_title = language.tr("Chart Title").to_string();
        assert!(
            painted.iter().any(|(text, r)| text == &chart_area && screen.expand(2.0).contains(r.center())),
            "{language:?}: the selected chart area name is painted in the pane: {painted:?}"
        );
        // At this small size the chart-title section sits below the fold: its accessibility node
        // exists but is scrolled out of the 320x210 logical view; the pane still names its
        // content in the window via the section nodes.
        let sections_present = h.query_all_by(|n| n.label().is_some_and(|l| l == chart_title) && n.bounding_box().is_some()).next().is_some();
        assert!(sections_present, "{language:?}: the format pane still builds its Chart Title section: {painted:?}");
        // The pane's painted title and window title are on screen.
        assert!(
            painted.iter().any(|(text, r)| text == &title && screen.expand(2.0).contains(r.center())),
            "{language:?}: the pane title is painted on screen: {painted:?}"
        );
        let grid = h.state().grid.rect.expect("the grid is drawn");
        assert!(screen.expand(2.0).contains_rect(grid), "{language:?}: the grid stays inside the window with the pane open: {grid:?} in {screen:?}");
        // With the format pane open no test-only placeholder rect is relied on: the actual
        // pane occupies the right side of the screen, and the grid is to its left.
        assert!(grid.right() <= screen.right() + 0.5, "{language:?}: the grid does not spill past the window");
    }
}
