//! The ribbon at the window sizes people actually run: a band wider than the window scrolls
//! sideways with a chevron on the side that has more content, the way WPS's does, instead of
//! re-laying the controls out in a `»` menu. A cell that would run into the chevron's rail is not
//! painted — though it keeps its layout, its id and its accessible name — so a page shows whole
//! controls, never half a word or a column with one of its two rows missing.
//!
//! A UI change that widens the band (another label, another group) has to fail here rather than in
//! a screenshot taken on one machine at one size. The Chinese catalogue is the shipped interface
//! (the owner's), so the numbers below are its; English labels run longer and are checked at the
//! sizes where they do fit.

use cella_engine::Session;
use cella_engine::core::CellRef;
use cella_engine::model::DEFAULT_ROW_HEIGHT;
use cella_ui_egui::SheetApp;
use cella_ui_egui::UiState;
use cella_ui_egui::grid::COL_HEADER_H;
use cella_ui_egui::i18n::Language;
use egui::accesskit::Role;
use egui_kittest::kittest::Queryable;
use serde_json::json;

type Harness = egui_kittest::Harness<'static, SheetApp>;

/// The accessible names the band's scroll chevrons give themselves (ribbon.rs).
const RIGHT: &str = "Scroll the ribbon right";
const LEFT: &str = "Scroll the ribbon left";

/// Ctrl on Windows and Linux sets both `ctrl` and `command`.
const CTRL: egui::Modifiers = egui::Modifiers { alt: false, ctrl: true, shift: false, mac_cmd: false, command: true };

/// The rail `band.rs` keeps clear for the right chevron: its 18 px button, the 2 px inset and 2 px
/// of air. A page's painted cells must all end before the window's edge minus this.
const RAIL: f32 = 22.0;

/// The right edge the band refused to paint past (window coordinates), for diagnostics.
fn painted_limit(h: &Harness) -> f32 {
    h.ctx.data(|d| d.get_temp::<f32>(egui::Id::unique(("ribbon_band_limit", "Home")))).unwrap_or(f32::NAN)
}

/// The font size of `cell`'s style.
fn size(h: &Harness, cell: &str) -> f32 {
    let d = h.state().session.active().unwrap();
    let sh = d.wb.active().unwrap();
    d.wb.styles.get(sh.style_id(CellRef::parse(cell).unwrap())).font.size
}

/// The right edge the band actually painted to, in window coordinates (`band.rs` publishes it).
fn painted_right(h: &Harness) -> f32 {
    h.ctx.data(|d| d.get_temp::<f32>(egui::Id::unique(("ribbon_band_end", "Home")))).unwrap_or(f32::NAN)
}

fn harness(w: f32, h: f32, language: Language) -> Harness {
    harness_with(w, h, language, UiState::default())
}

fn harness_with(w: f32, h: f32, language: Language, ui: UiState) -> Harness {
    let mut session = Session::new();
    session.new_workbook();
    let mut harness = egui_kittest::Harness::builder().with_size(egui::vec2(w, h)).build_ui_state(
        |ui, app: &mut SheetApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        {
            let mut app = SheetApp::new(session, Default::default());
            app.ui = ui;
            app.ui.language = language;
            app
        },
    );
    // The app's own faces, so the band is measured with the metrics it has on a real machine.
    harness.ctx.set_fonts(cella_ui_egui::theme::font_definitions());
    // Whether the band fits is answered from the previous frame's measurement, so settle it first.
    harness.run_steps(4);
    harness
}

#[test]
fn a_band_that_does_not_fit_scrolls_sideways() {
    for (w, h) in [(640.0, 480.0), (800.0, 600.0), (1024.0, 640.0), (1280.0, 720.0)] {
        let harness = harness(w, h, Language::En);
        assert!(harness.query_by_label(RIGHT).is_some(), "{w}x{h}: the band is wider than the window, so it scrolls right");
        assert!(harness.query_by_label(LEFT).is_none(), "{w}x{h}: nothing is scrolled away yet, so there is no left chevron");
    }
}

#[test]
fn the_chevron_scrolls_the_band() {
    let mut harness = harness(640.0, 480.0, Language::En);
    harness.get_by_label(RIGHT).click();
    harness.run_steps(2);
    assert!(harness.query_by_label(LEFT).is_some(), "after scrolling right there is content to the left, so the left chevron appears");
    harness.get_by_label(LEFT).click();
    harness.run_steps(2);
    assert!(harness.query_by_label(LEFT).is_none(), "scrolling back to the start takes the left chevron away");
}

#[test]
fn a_wide_window_keeps_the_whole_band() {
    // 1470 is where the English band fits (measured 1465) after the band's rows were levelled:
    // the alignment group no longer ends 189 px into one row, split cells stopped reserving an
    // unused inline caret, and the Home number field matches the five buttons under it. That
    // took 210 px off the Home band, from 1680 to 1470 here; English labels still run longer
    // than the Chinese ones, so below this the band scrolls the way the reference does.
    for (w, h) in [(1470.0, 900.0), (1920.0, 1080.0), (2560.0, 1440.0), (3440.0, 1440.0)] {
        let harness = harness(w, h, Language::En);
        assert!(harness.query_by_label(RIGHT).is_none(), "{w}x{h}: the band fits, so there is nothing to scroll");
        assert!(harness.query_by_label(LEFT).is_none(), "{w}x{h}: and nothing is scrolled away");
    }
}

#[test]
fn the_chinese_band_fits_a_desktop_window() {
    // After the band's rows were levelled the shipped Chinese interface needs 1330 px: the
    // default 1440 desktop window now shows the whole Home band, where 1560 was the fit width
    // before. The narrowest fit is what this pins, so a wider band fails here first.
    let harness = harness(1330.0, 900.0, Language::Zh);
    assert!(harness.query_by_label("向右滚动功能区").is_none(), "1330 px: the Chinese band fits, so it does not scroll");
    assert!(harness.query_by_label("向左滚动功能区").is_none(), "1330 px: and nothing is scrolled away");
}

#[test]
fn a_narrow_window_never_paints_half_a_cell() {
    // The reported bug: at 1000 px the Styles group ran past the right edge and its last column
    // came out half a word wide, with the glyph under the scroll chevron. Every painted cell now
    // ends before the rail, so a page shows whole controls and only whole controls.
    for (w, h, language) in [(640.0, 480.0, Language::En), (800.0, 600.0, Language::En), (1000.0, 700.0, Language::Zh), (1024.0, 640.0, Language::Zh)]
    {
        let harness = harness(w, h, language);
        let end = painted_right(&harness);
        let limit = painted_limit(&harness);
        assert!(end.is_finite() && limit.is_finite(), "{w}x{h}: the frame ran, so the band reported (end {end}, limit {limit})");
        assert!(end <= limit + 0.5, "{w}x{h}: a cell is painted past the band's limit (end {end}, limit {limit})");
        assert!(end <= w - RAIL + 0.5, "{w}x{h}: a cell reaches into the chevron's rail (painted to {end})");
    }
}

#[test]
fn the_last_page_fills_the_rail_and_loses_nothing() {
    // 1000 px Chinese needs 1330 px of band, so the Data group is past the edge. A command past the
    // rail is not in the tree at all (nothing invisible may take a click or a focus); one chevron
    // press — a page, clamped to the end — scrolls to it, whole, up to the rail.
    let mut harness = harness(1000.0, 700.0, Language::Zh);
    assert!(harness.query_by_label("冻结窗格").is_none(), "a command past the rail is not clickable while it is hidden");
    let first = painted_right(&harness);
    assert!(first <= 1000.0 - RAIL + 0.5, "the first page paints whole cells only ({first})");
    harness.get_by_label("向右滚动功能区").click();
    harness.run_steps(2);
    let last = painted_right(&harness);
    assert!(last > first, "the chevron brings more of the band in: {last} vs {first}");
    assert!(last <= 1000.0 - RAIL + 0.5, "and the last page still paints whole cells only ({last})");
    assert!(last >= 1000.0 - RAIL - 24.0, "the last page reaches the band's end, so nothing is left unreachable ({last})");
}

#[test]
fn a_hidden_command_takes_no_click() {
    // The sum button is live where the band fits. Its face and its arrow carry the same name (a
    // split button), so take the wide one — the face runs the command, the arrow only opens a menu.
    let mut wide = harness(1600.0, 800.0, Language::Zh);
    let face = widest(wide.query_all_by_label("自动求和").map(|n| n.rect()));
    let before = wide.state().session.journal.len();
    click_at(&mut wide, face.center());
    assert!(wide.state().session.journal.len() > before, "the face runs the sum command at a wide window");

    // In the narrow window the command is not on screen at all, and the stretch it left behind is
    // blank. The point is measured on the narrow window's own band: past the last painted cell and
    // left of the chevron's rail, so it cannot land on another control.
    let mut narrow = harness(1000.0, 700.0, Language::Zh);
    assert!(narrow.query_by_label("自动求和").is_none(), "at 1000 px the command is not on screen");
    let end = painted_right(&narrow);
    let rail = (1000.0 - RAIL).min(painted_limit(&narrow) + RAIL);
    let blank_x = (end + (rail - end) * 0.5).max(end + 2.0).min(rail - 3.0);
    assert!(
        blank_x > end + 1.0 && blank_x < rail - 1.0,
        "the probe sits in the blank stretch inside the band (end {end}, rail {rail}, probe {blank_x})"
    );
    assert!(blank_x < 980.0, "and left of the chevron's button: {blank_x}");
    let blank = egui::pos2(blank_x, face.center().y);
    let before = narrow.state().session.journal.len();
    click_at(&mut narrow, blank);
    assert_eq!(narrow.state().session.journal.len(), before, "a click on the blank stretch runs nothing");
    assert!(narrow.query_by_label("自动求和").is_none(), "and it did not put the hidden command back on screen");
}

/// The widest rect of a control's parts: a split button names its face and its arrow the same way,
/// and the face is the wide one.
fn widest(mut rects: impl Iterator<Item = egui::Rect>) -> egui::Rect {
    let mut best = rects.next().expect("the control is on the wide band");
    for r in rects {
        if r.width() > best.width() {
            best = r;
        }
    }
    best
}

/// A plain press-and-release at `at`, spread over frames the way a real pointer arrives.
fn click_at(h: &mut Harness, at: egui::Pos2) {
    h.input_mut().events.push(egui::Event::PointerMoved(at));
    h.run_steps(1);
    for pressed in [true, false] {
        h.input_mut().events.push(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::default(),
        });
        h.run_steps(1);
    }
}

#[test]
fn hfs_pages_back_to_the_font_size_box_and_types_into_it() {
    // Page the band to its right end first, so the font-size box is off the visible page. The HFS
    // keytip (F10, H, F, S) must page back to it, focus it, and take a typed size: the same command
    // path a person uses, not a badge that merely appears.
    let mut harness = harness(1000.0, 700.0, Language::Zh);
    harness.get_by_label("向右滚动功能区").click();
    harness.run_steps(2);

    let before = size(&harness, "A1");
    // The keytip path tests/font_size_box.rs uses: F10 arms the prefixes, then each letter is a Key
    // press paired with its Text.
    harness.input_mut().events.extend([key(egui::Key::F10, true, egui::Modifiers::NONE), key(egui::Key::F10, false, egui::Modifiers::NONE)]);
    harness.run_steps(2);
    for letter in [egui::Key::H, egui::Key::F, egui::Key::S] {
        harness.input_mut().events.extend([key(letter, true, egui::Modifiers::NONE), egui::Event::Text(letter.name().to_ascii_lowercase())]);
        harness.run_steps(2);
    }
    harness.run_steps(3);

    // The size box is focused and on screen again; a typed size commits on Enter.
    for text in ["2", "0"] {
        harness.input_mut().events.push(egui::Event::Text(text.to_string()));
        harness.run_steps(1);
    }
    harness.input_mut().events.extend([key(egui::Key::Enter, true, egui::Modifiers::NONE), key(egui::Key::Enter, false, egui::Modifiers::NONE)]);
    harness.run_steps(3);
    assert_eq!(size(&harness, "A1"), 20.0, "HFS brings the size box back, focuses it, and Enter commits 20 (was {before})");
}

fn key(key: egui::Key, pressed: bool, modifiers: egui::Modifiers) -> egui::Event {
    egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers }
}

fn press_key(h: &mut Harness, pressed: egui::Key) {
    h.input_mut().events.extend([key(pressed, true, egui::Modifiers::NONE), key(pressed, false, egui::Modifiers::NONE)]);
    h.run_steps(2);
}

#[test]
fn a_window_that_fits_paints_its_whole_band() {
    // The narrowest fitting window of each catalogue: the band fits, so the rail never applies and
    // the paint runs to the band's own end instead of stopping short of a chevron.
    for (w, h, language) in [(1330.0, 900.0, Language::Zh), (1470.0, 900.0, Language::En)] {
        let harness = harness(w, h, language);
        let end = painted_right(&harness);
        assert!(end > w - RAIL, "{w}x{h}: the band fits, so it paints to its end ({end})");
    }
}

/// The status bar's customization button: the bottom row the short-window layout must keep on
/// screen.
const STATUS_END: &str = "Customize Status Bar";
/// The first row of that button's menu, used to prove the real control still opens it.
const STATUS_MENU: &str = "View Shortcuts";

fn band_visible(h: &Harness) -> bool {
    h.query_by_label(RIGHT).is_some()
}

fn status_end_button_rect(h: &Harness) -> egui::Rect {
    h.get_by_role_and_label(Role::Button, STATUS_END).rect()
}

fn within(bounds: egui::Rect, rect: egui::Rect) -> bool {
    rect.left() >= bounds.left() - 0.5
        && rect.right() <= bounds.right() + 0.5
        && rect.top() >= bounds.top() - 0.5
        && rect.bottom() <= bounds.bottom() + 0.5
}

#[test]
fn a_short_window_temporarily_collapses_the_band_and_keeps_the_bottom_rows() {
    // 640x420 physical at 200% is 320x210 logical: the full band plus the formula bar, status bar
    // and sheet tabs cannot share that height. The band yields to its tab strip for the frame.
    let mut h = harness_with(640.0, 420.0, Language::En, UiState { interface_scale: 200, ..Default::default() });
    let content = h.ctx.content_rect();
    assert!(
        (content.width() - 320.0).abs() <= 1.0 && (content.height() - 210.0).abs() <= 1.0,
        "the 200% harness reproduces the 640x420 physical window as 320x210 logical, got {content:?}"
    );
    assert!(!h.state().ui.ribbon_collapsed, "the height fallback does not write the ribbon preference");
    assert!(!band_visible(&h), "at 320x210 logical the full band would push the status bar and sheet tabs out of the window");
    assert!(h.query_by_role_and_label(Role::Tab, "Home").is_some(), "the tab strip stays available while the band is withheld");
    let sheet = h.state().session.active().unwrap().wb.active().unwrap().name.clone();
    let sheet_tab = h.get_by_role_and_label(Role::Button, &sheet).rect();
    assert!(within(content, sheet_tab), "the sheet tab stays inside the window: {sheet_tab:?} in {content:?}");
    let end = status_end_button_rect(&h);
    assert!(within(content, end), "the status bar's end button stays inside the window: {end:?} in {content:?}");
    h.get_by_role_and_label(Role::Button, STATUS_END).click();
    h.run_steps(3);
    assert!(h.query_all_by_role_and_label(Role::Button, STATUS_MENU).next().is_some(), "the status bar's own button opens its menu");
    assert!(!h.state().ui.ribbon_collapsed);
}

#[test]
fn the_band_returns_when_the_window_grows_and_yields_again_when_it_shrinks() {
    let mut h = harness_with(640.0, 420.0, Language::En, UiState { interface_scale: 200, ..Default::default() });
    assert!(!band_visible(&h), "the short window starts with only the tab strip");
    // kittest applies the app's zoom factor to the initial size; once that has been applied,
    // set_size is in the same logical points the app lays out in. 320x420 is the 640x840
    // physical window at 200%, and 320x210 is the original 640x420.
    h.set_size(egui::vec2(320.0, 420.0));
    h.run_steps(4);
    assert!(band_visible(&h), "the band returns once the window can hold it");
    assert!(!h.state().ui.ribbon_collapsed, "recovery leaves the preference alone");
    h.set_size(egui::vec2(320.0, 210.0));
    h.run_steps(4);
    assert!(!band_visible(&h), "the band is withheld again at the short height");
    let end = status_end_button_rect(&h);
    assert!(within(h.ctx.content_rect(), end), "the bottom entry is reachable again at the short height: {end:?}");
    assert!(!h.state().ui.ribbon_collapsed);
}

#[test]
fn a_150_percent_window_short_of_one_row_uses_the_temporary_collapse() {
    // 640x420 at 150% is 280 logical points high. In the product window 242 points remain below
    // the title bar; the expanded band needs 115 there, plus the formula bar (30), status bar
    // (26), sheet tabs (32), and one column heading + default data row (21 + 20) = 244. It cannot
    // keep both the band and a row, so the band is withheld temporarily (kittest's outer margin
    // only makes this tighter).
    let h = harness_with(640.0, 420.0, Language::En, UiState { interface_scale: 150, ..Default::default() });
    let content = h.ctx.content_rect();
    assert!((content.height() - 280.0).abs() <= 1.0, "the 150% harness is 280 logical points high: {content:?}");
    assert!(!h.state().ui.ribbon_collapsed, "the height fallback does not write the ribbon preference");
    assert!(!band_visible(&h), "the band yields its height rather than covering the last row");
    let grid = h.state().grid.rect.expect("the sheet area is laid out");
    let cells = h.state().grid.cells_rect.expect("the cells are laid out");
    assert!(grid.height() + 0.5 >= COL_HEADER_H + DEFAULT_ROW_HEIGHT, "the temporary collapse leaves the column heading and one row: grid {grid:?}");
    assert!(cells.height() + 0.5 >= DEFAULT_ROW_HEIGHT, "the first data row is visible: cells {cells:?}");
    let end = status_end_button_rect(&h);
    assert!(within(content, end), "the status bar's end button stays inside the window: {end:?} in {content:?}");
}

#[test]
fn the_height_budget_keeps_a_heading_and_one_default_row_at_the_critical_edge() {
    // The product budget is 283 logical points: title 38 + expanded band 115 + formula bar 30 +
    // status bar 26 + sheet tabs 32 + column heading 21 + default row 20 + the 1 pt rounding
    // allowance. egui_kittest adds an 8 pt outer margin, so the harness budget moves to 299; this
    // pair straddles it at 300 and 298. The taller one still draws the band and one row, the
    // shorter one yields to the temporary collapse.
    let expanded = harness_with(640.0, 600.0, Language::En, UiState { interface_scale: 200, ..Default::default() });
    let content = expanded.ctx.content_rect();
    assert!((content.height() - 300.0).abs() <= 1.0, "the upper boundary harness is 300 logical points high: {content:?}");
    assert!(band_visible(&expanded), "at the exact budget the expanded band is still drawn");
    assert!(!expanded.state().ui.ribbon_collapsed);
    let grid = expanded.state().grid.rect.expect("the expanded sheet area is laid out");
    let cells = expanded.state().grid.cells_rect.expect("the expanded cells are laid out");
    assert!(grid.height() + 0.5 >= COL_HEADER_H + DEFAULT_ROW_HEIGHT, "the expanded band leaves the column heading and one row: grid {grid:?}");
    assert!(cells.height() + 0.5 >= DEFAULT_ROW_HEIGHT, "the expanded band leaves one default row: cells {cells:?}");

    let collapsed = harness_with(640.0, 596.0, Language::En, UiState { interface_scale: 200, ..Default::default() });
    let content = collapsed.ctx.content_rect();
    assert!((content.height() - 298.0).abs() <= 1.0, "the lower boundary harness is 298 logical points high: {content:?}");
    assert!(!band_visible(&collapsed), "the height below the budget uses the temporary collapse");
    assert!(!collapsed.state().ui.ribbon_collapsed, "the boundary fallback does not write the ribbon preference");
    let cells = collapsed.state().grid.cells_rect.expect("the collapsed cells are laid out");
    assert!(cells.height() + 0.5 >= DEFAULT_ROW_HEIGHT, "the temporary collapse gives the row back: cells {cells:?}");
}

#[test]
fn clicking_a_tab_while_temporarily_collapsed_floats_the_band_above_the_bottom_rows() {
    let mut h = harness_with(640.0, 420.0, Language::En, UiState { interface_scale: 200, ..Default::default() });
    let content = h.ctx.content_rect();
    let grid_before = h.state().grid.cells_rect.expect("the grid is laid out").height();
    assert!(!band_visible(&h), "the short window starts with only the tab strip");
    assert!(!h.state().ui.ribbon_collapsed);
    h.get_by_role_and_label(Role::Tab, "Home").click();
    h.run_steps(3);
    assert!(band_visible(&h), "clicking the active tab opens the temporary floating band");
    let end = status_end_button_rect(&h);
    assert!(within(content, end), "the floating band leaves the status bar's end button in the window: {end:?}");
    let grid_open = h.state().grid.cells_rect.expect("the grid is laid out").height();
    assert!(
        (grid_open - grid_before).abs() < 0.5,
        "the floating band takes no layout height: the sheet keeps {grid_before} before and {grid_open} after"
    );
    assert!(!h.state().ui.ribbon_collapsed, "the floating band leaves the saved preference alone");
    // The same tab toggles the floating band closed again.
    h.get_by_role_and_label(Role::Tab, "Home").click();
    h.run_steps(3);
    assert!(!band_visible(&h), "clicking the same tab closes the floating band");
    let end = status_end_button_rect(&h);
    assert!(within(content, end), "the status bar's end button is still in the window after closing: {end:?}");
    let grid_closed = h.state().grid.cells_rect.expect("the grid is laid out").height();
    assert!((grid_closed - grid_before).abs() < 0.5, "closing the temporary band restores the sheet layout: {grid_before} -> {grid_closed}");
    assert!(!h.state().ui.ribbon_collapsed);
    // Recover the height with the temporary band open, then shrink again. The recovery drops the
    // request instead of letting a stale overlay reappear after the next shrink.
    h.get_by_role_and_label(Role::Tab, "Home").click();
    h.run_steps(3);
    assert!(band_visible(&h));
    h.set_size(egui::vec2(320.0, 420.0));
    h.run_steps(4);
    assert!(band_visible(&h), "the taller window shows the real expanded band");
    h.set_size(egui::vec2(320.0, 210.0));
    h.run_steps(4);
    assert!(!band_visible(&h), "the temporary band does not reopen after a height recovery and a later shrink");
    assert!(!h.state().ui.ribbon_collapsed);
}

#[test]
fn clicking_a_tab_in_a_short_manually_collapsed_window_keeps_the_collapse_preference() {
    // In a height-limited window a tab click opens the same temporary floating band whether the
    // saved preference is collapsed or expanded; it must never rewrite that preference. This is
    // the case that used to clear the flag with no visible effect.
    let mut h = harness_with(640.0, 420.0, Language::En, UiState { interface_scale: 200, ribbon_collapsed: true, ..Default::default() });
    let content = h.ctx.content_rect();
    assert!(!band_visible(&h), "the window starts with the band folded");
    h.get_by_role_and_label(Role::Tab, "Home").click();
    h.run_steps(3);
    assert!(band_visible(&h), "the click shows the floating band in a short window");
    assert!(h.state().ui.ribbon_collapsed, "the temporary opening leaves the manual collapse in place");
    let end = status_end_button_rect(&h);
    assert!(within(content, end), "the status bar's end button is unaffected: {end:?}");
    h.get_by_role_and_label(Role::Tab, "Home").click();
    h.run_steps(3);
    assert!(!band_visible(&h), "clicking the same tab closes the floating band");
    assert!(h.state().ui.ribbon_collapsed);
}

#[test]
fn a_click_outside_the_floating_band_closes_it_and_still_reaches_the_status_bar() {
    let mut h = harness_with(640.0, 420.0, Language::En, UiState { interface_scale: 200, ..Default::default() });
    h.get_by_role_and_label(Role::Tab, "Home").click();
    h.run_steps(3);
    assert!(band_visible(&h));
    let end = status_end_button_rect(&h);
    assert!(within(h.ctx.content_rect(), end));
    h.get_by_role_and_label(Role::Button, STATUS_END).click();
    h.run_steps(3);
    assert!(!band_visible(&h), "a click outside the floating band closes it");
    assert!(h.query_all_by_role_and_label(Role::Button, STATUS_MENU).next().is_some(), "the status bar's own button still opens its menu");
    assert!(!h.state().ui.ribbon_collapsed);
}

#[test]
fn escape_closes_the_floating_band_unless_a_menu_is_open() {
    let mut h = harness_with(640.0, 420.0, Language::En, UiState { interface_scale: 200, ..Default::default() });
    h.get_by_role_and_label(Role::Tab, "Home").click();
    h.run_steps(3);
    assert!(band_visible(&h));
    press_key(&mut h, egui::Key::Escape);
    assert!(!band_visible(&h), "Esc closes the floating band when no menu is open");
    assert!(!h.state().ui.ribbon_collapsed, "closing the temporary band leaves the preference alone");
    // Open it again and a real ribbon menu. The first Esc closes the menu, the second closes the
    // floating band.
    h.get_by_role_and_label(Role::Tab, "Home").click();
    h.run_steps(3);
    assert!(band_visible(&h));
    h.get_by_label("More tabs").click();
    h.run_steps(3);
    press_key(&mut h, egui::Key::Escape);
    assert!(band_visible(&h), "an open menu takes the first Esc and leaves the floating band");
    press_key(&mut h, egui::Key::Escape);
    assert!(!band_visible(&h), "with no menu left, the next Esc closes the floating band");
    assert!(!h.state().ui.ribbon_collapsed);
}

#[test]
fn collapsing_the_ribbon_dismisses_the_floating_band() {
    // In a short window the click-opened band is temporary. Asking the ribbon to collapse through
    // the command or Ctrl+F1 must dismiss it instead of leaving it hanging; afterwards, a click
    // still opens it temporarily even though the saved preference is collapsed.
    for by_shortcut in [false, true] {
        let label = if by_shortcut { "Ctrl+F1" } else { "view.collapseRibbon" };
        let mut h = harness_with(640.0, 420.0, Language::En, UiState { interface_scale: 200, ..Default::default() });
        h.get_by_role_and_label(Role::Tab, "Home").click();
        h.run_steps(3);
        assert!(band_visible(&h), "{label}: the click opens the floating band");
        if by_shortcut {
            h.input_mut().events.extend([
                egui::Event::Key { key: egui::Key::F1, physical_key: Some(egui::Key::F1), pressed: true, repeat: false, modifiers: CTRL },
                egui::Event::Key { key: egui::Key::F1, physical_key: Some(egui::Key::F1), pressed: false, repeat: false, modifiers: CTRL },
            ]);
            h.run_steps(2);
        } else {
            h.state_mut().run("view.collapseRibbon", json!({})).unwrap();
            h.run_steps(3);
        }
        assert!(!band_visible(&h), "{label}: changing the ribbon preference dismisses the floating band");
        assert!(h.state().ui.ribbon_collapsed, "{label}: the collapse is the saved preference");
        h.get_by_role_and_label(Role::Tab, "Home").click();
        h.run_steps(3);
        assert!(band_visible(&h), "{label}: a manual collapse still allows a temporary click open");
        assert!(h.state().ui.ribbon_collapsed, "{label}: that click leaves the preference alone");
    }
}

#[test]
fn a_keytip_opened_floating_band_does_not_stick_after_its_menu_closes() {
    // F10 W B reaches the View tab's Status Bar control through the keytip path. The band that
    // stands in for the band in a short window is only there for the keytip interaction: once its
    // menu closes it must not have become a remembered click-opened band.
    let mut h = harness_with(640.0, 420.0, Language::En, UiState { interface_scale: 200, ribbon_collapsed: true, ..Default::default() });
    h.input_mut().events.extend([key(egui::Key::F10, true, egui::Modifiers::NONE), key(egui::Key::F10, false, egui::Modifiers::NONE)]);
    h.run_steps(2);
    for letter in [egui::Key::W, egui::Key::B] {
        h.input_mut().events.extend([
            key(letter, true, egui::Modifiers::NONE),
            egui::Event::Text(letter.name().to_ascii_lowercase()),
            key(letter, false, egui::Modifiers::NONE),
        ]);
        h.run_steps(2);
    }
    assert!(h.query_all_by_role_and_label(Role::Button, STATUS_MENU).next().is_some(), "F10 W B opens the status menu");
    press_key(&mut h, egui::Key::Escape);
    h.run_steps(3);
    assert!(h.query_all_by_role_and_label(Role::Button, STATUS_MENU).next().is_none(), "the menu closes");
    assert!(!band_visible(&h), "the keytip-opened band is not remembered as a click-opened band");
    h.get_by_role_and_label(Role::Tab, "Home").click();
    h.run_steps(3);
    assert!(band_visible(&h), "the click path still opens the temporary band");
}

#[test]
fn a_manual_collapse_stays_collapsed_when_the_window_grows() {
    let mut h = harness_with(640.0, 420.0, Language::En, UiState { ribbon_collapsed: true, ..Default::default() });
    assert!(!band_visible(&h), "a manual collapse hides the band");
    h.set_size(egui::vec2(640.0, 840.0));
    h.run_steps(4);
    assert!(!band_visible(&h), "a manual collapse is a preference, not the height fallback; growing the window keeps it");
    assert!(h.state().ui.ribbon_collapsed, "the manual preference is kept");
}

#[test]
fn a_window_that_can_hold_the_band_keeps_it_expanded() {
    // 640x420 at 150% is covered by the 150% test above: it cannot hold the band and one row at
    // once. These sizes can, and keep the expanded band.
    for (scale, size) in
        [(100u16, egui::vec2(640.0, 420.0)), (125, egui::vec2(640.0, 420.0)), (150, egui::vec2(1000.0, 700.0)), (200, egui::vec2(1366.0, 768.0))]
    {
        let h = harness_with(size.x, size.y, Language::En, UiState { interface_scale: scale, ..Default::default() });
        assert!(band_visible(&h), "{scale}% at {size:?}: the band is rendered when the window has the height");
        assert!(!h.state().ui.ribbon_collapsed);
        let end = status_end_button_rect(&h);
        assert!(within(h.ctx.content_rect(), end), "{scale}% at {size:?}: the status end button stays inside the window");
    }
}
