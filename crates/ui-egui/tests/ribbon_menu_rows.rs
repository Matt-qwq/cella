//! The ribbon's dropdowns draw the shared menu rows, the ones a right-click menu uses: 20 px rows,
//! the label 10 px in, the letter column 22 px from the right edge, the hover fill. The combo
//! lists (Font, Number Format, Font Size) use the same row without the letter column: the current
//! row keeps the body ink on the accent-soft fill, and the number formats show their preview in a
//! right-aligned column.

use cella_engine::Session;
use cella_ui_egui::theme::Tokens;
use cella_ui_egui::widgets::{MENU_LETTER_RIGHT, MENU_ROW_HEIGHT, MENU_TEXT_INSET};
use cella_ui_egui::{SheetApp, i18n::Language};
use egui::accesskit::Role;
use egui::{Color32, Event, Key, Modifiers, PointerButton, Pos2, Rect, Shape, pos2, vec2};
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use serde_json::json;
use std::collections::HashSet;

type Harness = egui_kittest::Harness<'static, SheetApp>;

/// A workbook with 1234.5 in A1, A1 selected, drawn at 1800 × 800: wide enough for the whole Home
/// band, so the controls at its right end (Freeze, AutoSum) are on screen to be clicked.
fn harness() -> Harness {
    let mut session = Session::new();
    session.new_workbook();
    session.execute("cell.set", json!({"cell": "A1", "input": "1234.5"})).unwrap();
    session.execute("selection.set", json!({"cell": "A1"})).unwrap();
    let mut h = Harness::builder().with_size(vec2(1800.0, 800.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            app.logic(ui.ctx());
            app.ui(ui);
        },
        SheetApp::new(session, Default::default()),
    );
    h.run_steps(4);
    h
}

/// The same frame in the given theme: "light", "dark" or "high contrast".
fn themed(name: &str) -> Harness {
    let mut h = harness();
    h.state_mut().ui.dark = name == "dark";
    h.state_mut().ui.high_contrast = name == "high contrast";
    h.run_steps(3);
    h
}

/// The same frame in Simplified Chinese.
fn chinese() -> Harness {
    let mut h = harness();
    h.state_mut().ui.language = Language::Zh;
    h.run_steps(3);
    h
}

/// The open menu's row with this label. The ribbon's own controls can share a menu's label (the
/// Copy icon, the Freeze cell), so this takes the lowest one: the menu is under the band. A row
/// whose name is not exactly `label` (the old rows carried their padding and preview inside it)
/// is still found, so that a test fails on what it measures and not on the lookup.
fn menu_row(h: &Harness, label: &str) -> Rect {
    let mut rects: Vec<Rect> = h.query_all_by_role_and_label(Role::Button, label).map(|n| n.rect()).collect();
    if rects.is_empty() {
        rects = h.query_all_by_label_contains(label).filter(|n| n.accesskit_node().role() == Role::Button).map(|n| n.rect()).collect();
    }
    rects.sort_by(|a, b| a.center().y.total_cmp(&b.center().y));
    rects.pop().unwrap_or_else(|| panic!("no menu row labelled {label}"))
}

/// One piece of painted text: its string, its ink, its left and right edge, and its top.
#[derive(Clone, Debug, PartialEq)]
struct Painted {
    text: String,
    ink: Color32,
    left: f32,
    right: f32,
    top: f32,
}

fn painted_texts(h: &Harness) -> Vec<Painted> {
    let mut out: Vec<Painted> = h
        .output()
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            Shape::Text(t) => {
                let ink = t.galley.job.sections.first().map(|s| s.format.color)?;
                Some(Painted { text: t.galley.job.text.clone(), ink, left: t.pos.x, right: t.pos.x + t.galley.size().x, top: t.pos.y })
            }
            _ => None,
        })
        .collect();
    out.sort_by(|a, b| a.text.cmp(&b.text).then(a.left.total_cmp(&b.left)).then(a.top.total_cmp(&b.top)));
    out.dedup();
    out
}

/// The text the open popup paints inside `rect`. The grid keeps painting under the popup, so what
/// the popup adds is what `closed` — the same frame without the popup — did not already paint in
/// the same place.
fn popup_texts(open: &Harness, closed: &Harness, rect: Rect) -> Vec<Painted> {
    let behind: HashSet<(String, u32, u32)> = painted_texts(closed).into_iter().map(|p| (p.text, p.left.to_bits(), p.top.to_bits())).collect();
    painted_texts(open)
        .into_iter()
        .filter(|p| !behind.contains(&(p.text.clone(), p.left.to_bits(), p.top.to_bits())))
        // The text's own line, not the row's: a row's texts start just inside its top edge.
        .filter(|p| rect.contains(pos2((p.left + p.right) / 2.0, p.top + 1.0)))
        .collect()
}

/// The row's keyboard letter: the one-character text at its right edge.
fn letter_of(texts: &[Painted]) -> Option<&Painted> {
    texts.iter().find(|p| p.text.len() == 1 && p.text.chars().all(|c| c.is_ascii_uppercase()))
}

/// Is a rectangle filled with `fill` painted under `at`?
fn fill_under(h: &Harness, at: Pos2, fill: Color32) -> bool {
    h.output().shapes.iter().any(|s| matches!(&s.shape, Shape::Rect(r) if r.fill == fill && r.rect.contains(at)))
}

fn key(h: &mut Harness, key: Key) {
    h.input_mut().events.extend([
        Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE },
        Event::Key { key, physical_key: None, pressed: false, repeat: false, modifiers: Modifiers::NONE },
    ]);
    h.run_steps(3);
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= 1.0
}

/// WCAG contrast of two colours, 1.0 (identical) to 21.0 (black on white).
fn contrast(a: Color32, b: Color32) -> f32 {
    fn luminance(c: Color32) -> f32 {
        let channel = |v: u8| {
            let s = f32::from(v) / 255.0;
            if s <= 0.03928 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * channel(c.r()) + 0.7152 * channel(c.g()) + 0.0722 * channel(c.b())
    }
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// A row is the shared row when its label starts at the inset, its letter ends at the letter
/// column, and it is `MENU_ROW_HEIGHT` tall.
fn assert_shared_row(open: &Harness, closed: &Harness, label: &str, letter: &str) {
    let rect = menu_row(open, label);
    assert!((rect.height() - MENU_ROW_HEIGHT).abs() < 0.01, "{label} is {} px tall, not {MENU_ROW_HEIGHT}", rect.height());
    let texts = popup_texts(open, closed, rect);
    let name = texts.iter().find(|p| p.text == label && close(p.left, rect.left() + MENU_TEXT_INSET));
    assert!(name.is_some(), "{label} starts {MENU_TEXT_INSET} px in: {texts:?}");
    let key = texts.iter().find(|p| p.text == letter).unwrap_or_else(|| panic!("{label} shows its letter {letter}: {texts:?}"));
    assert!(close(key.right, rect.right() - MENU_LETTER_RIGHT), "{label}'s letter ends at {}, not {}", key.right, rect.right() - MENU_LETTER_RIGHT);
}

/// The row renderer is shared, so a ribbon dropdown's rows measure exactly like a right-click
/// menu's: the height, the inset and the letter column. The ribbon's own menus used to be egui
/// buttons (22 px tall, no letters) and the AutoSum list plain buttons.
#[test]
fn ribbon_menus_draw_the_shared_rows_with_their_letter_column() {
    // Home ▸ Freeze: the caret cell opens it.
    let closed = harness();
    let mut h = harness();
    h.get_by_label("Freeze Panes").click();
    h.run_steps(4);
    for (label, letter) in [("Freeze Panes", "F"), ("Freeze Top Row", "R"), ("Freeze First Column", "E"), ("Unfreeze Panes", "U")] {
        assert_shared_row(&h, &closed, label, letter);
    }
    // Rows touch: each starts where the one above it ends.
    let tops: Vec<f32> = ["Freeze Panes", "Freeze Top Row", "Freeze First Column", "Unfreeze Panes"].iter().map(|l| menu_row(&h, l).top()).collect();
    for pair in tops.windows(2) {
        assert!((pair[1] - pair[0] - MENU_ROW_HEIGHT).abs() < 0.01, "rows touch: {tops:?}");
    }

    // Home ▸ AutoSum: the caret half of the split button opens it.
    let mut h = harness();
    let caret = h.get_all_by_label("AutoSum").max_by(|a, b| a.rect().min.x.total_cmp(&b.rect().min.x)).expect("the AutoSum split button");
    caret.click();
    h.run_steps(4);
    for (label, letter) in [("SUM", "S"), ("AVERAGE", "A"), ("COUNT", "C"), ("MAX", "M"), ("MIN", "I"), ("More Functions…", "O")] {
        assert_shared_row(&h, &closed, label, letter);
    }

    // And a right-click menu, the rows these are shared with.
    let mut h = harness();
    let at = pos2(300.0, 400.0);
    h.input_mut().events.push(Event::PointerMoved(at));
    for pressed in [true, false] {
        h.input_mut().events.push(Event::PointerButton { pos: at, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE });
        h.run_steps(2);
    }
    assert!(h.state().grid.context_menu.is_some(), "the right-click opened the cell menu");
    let rect = menu_row(&h, "Copy");
    assert!((rect.height() - MENU_ROW_HEIGHT).abs() < 0.01, "the cell menu's row is {} px tall", rect.height());
    let texts = popup_texts(&h, &closed, rect);
    let letter = letter_of(&texts).unwrap_or_else(|| panic!("the cell menu's Copy shows a letter: {texts:?}"));
    assert!(close(letter.right, rect.right() - MENU_LETTER_RIGHT), "the cell menu's letter ends at {}", letter.right);
}

/// The current row of a combo list is in the body ink — never the accent ink, which reached only
/// 4.49:1 on the accent-soft fill in the light theme. Measured on what the list paints: first as
/// the list opens, with the highlight on the current row, then with the highlight moved one row
/// down, where the current row keeps the accent-soft fill and the highlighted row takes the hover
/// fill.
#[test]
fn the_current_combo_row_keeps_the_body_ink_in_every_theme() {
    for (name, tokens) in [("light", Tokens::light()), ("dark", Tokens::dark()), ("high contrast", Tokens::high_contrast())] {
        let closed = themed(name);
        assert_eq!(Tokens::get(&closed.ctx), tokens, "{name}: the theme is the one under test");
        assert!(
            contrast(tokens.text, tokens.accent_soft) >= 4.5,
            "{name}: the ink on the current fill is {:.2}:1",
            contrast(tokens.text, tokens.accent_soft)
        );
        assert!(contrast(tokens.text, tokens.hover) >= 4.5, "{name}: the ink on the highlight fill is {:.2}:1", contrast(tokens.text, tokens.hover));

        // Number Format: label and preview, both on the current row.
        let mut h = themed(name);
        h.get_by_role_and_label(Role::ComboBox, "General").click();
        h.run_steps(6);
        let rect = menu_row(&h, "General");
        // As the list opens, the highlight is on the current row.
        let texts = popup_texts(&h, &closed, rect);
        let label = texts.iter().find(|p| p.text.starts_with("General")).unwrap_or_else(|| panic!("{name}: the current row's label: {texts:?}"));
        assert_eq!(label.ink, tokens.text, "{name}: the current row's label is in the body ink, not {label:?}");
        assert!(texts.iter().all(|p| p.ink != tokens.accent), "{name}: no row text is in the accent ink: {texts:?}");
        // One row down: the current row keeps its own fill, the highlighted row takes the hover fill.
        key(&mut h, Key::ArrowDown);
        let rect = menu_row(&h, "General");
        assert!((rect.height() - MENU_ROW_HEIGHT).abs() < 0.01, "{name}: the row is {} px tall", rect.height());
        assert!(fill_under(&h, rect.center(), tokens.accent_soft), "{name}: the current row keeps the accent-soft fill");
        let texts = popup_texts(&h, &closed, rect);
        let label = texts.iter().find(|p| p.text == "General" && close(p.left, rect.left() + MENU_TEXT_INSET));
        let label = label.unwrap_or_else(|| panic!("{name}: the current row's label: {texts:?}"));
        assert_eq!(label.ink, tokens.text, "{name}: the current row's label is in the body ink");
        let preview = texts.iter().find(|p| close(p.right, rect.right() - MENU_TEXT_INSET));
        let preview = preview.unwrap_or_else(|| panic!("{name}: the current row's preview ends at the right inset: {texts:?}"));
        assert_eq!(preview.ink, tokens.text_dim, "{name}: the preview is in the dim ink");
        assert!(
            contrast(tokens.text_dim, tokens.accent_soft) >= 4.5,
            "{name}: the preview is {:.2}:1",
            contrast(tokens.text_dim, tokens.accent_soft)
        );
        let next = menu_row(&h, "Number");
        assert!(fill_under(&h, next.center(), tokens.hover), "{name}: the highlighted row has the hover fill");
        assert!(!fill_under(&h, next.center(), tokens.accent_soft), "{name}: and not the current fill");

        // Font: the current font's row.
        let mut h = themed(name);
        h.get_by_role_and_label(Role::ComboBox, "Calibri").click();
        h.run_steps(6);
        let rect = menu_row(&h, "Calibri");
        let texts = popup_texts(&h, &closed, rect);
        let font = texts.iter().find(|p| p.text.starts_with("Calibri")).unwrap_or_else(|| panic!("{name}: the current font row: {texts:?}"));
        assert_eq!(font.ink, tokens.text, "{name}: the current font row is in the body ink, not {font:?}");
        key(&mut h, Key::ArrowDown);
        let rect = menu_row(&h, "Calibri");
        assert!(fill_under(&h, rect.center(), tokens.accent_soft), "{name}: the current font row keeps the accent-soft fill");
        let texts = popup_texts(&h, &closed, rect);
        assert_eq!(texts.len(), 1, "{name}: the font row is its name alone: {texts:?}");
        assert_eq!(texts[0].ink, tokens.text, "{name}: the current font row is in the body ink");

        // Font Size: the list behind the box's arrow.
        let mut h = themed(name);
        // The field and its arrow share the name: pick the arrow.
        h.get_by_role_and_label(Role::Button, "Font Size").click();
        h.run_steps(4);
        let rect = menu_row(&h, "11");
        let texts = popup_texts(&h, &closed, rect);
        let size = texts.iter().find(|p| p.text.starts_with("11")).unwrap_or_else(|| panic!("{name}: the current size row: {texts:?}"));
        assert_eq!(size.ink, tokens.text, "{name}: the current size row is in the body ink, not {size:?}");
        key(&mut h, Key::ArrowDown);
        let rect = menu_row(&h, "11");
        assert!((rect.height() - MENU_ROW_HEIGHT).abs() < 0.01, "{name}: the size row is {} px tall", rect.height());
        assert!(fill_under(&h, rect.center(), tokens.accent_soft), "{name}: the current size row keeps the accent-soft fill");
        let texts = popup_texts(&h, &closed, rect);
        assert_eq!(texts.len(), 1, "{name}: the size row is its number alone: {texts:?}");
        assert_eq!(texts[0].ink, tokens.text, "{name}: the current size row is in the body ink");
    }
}

/// The number formats' previews end on one line, whatever the label's width: the names were padded
/// by characters, so a Chinese label (two characters wide, not twelve) pushed its preview left.
#[test]
fn number_format_previews_line_up_in_a_right_aligned_column() {
    let closed = chinese();
    let mut h = chinese();
    h.get_by_role_and_label(Role::ComboBox, "常规").click();
    h.run_steps(6);
    // The nine rows above the fold.
    for label in ["常规", "数值", "货币", "会计专用", "短日期", "长日期", "时间", "百分比", "分数"] {
        let rect = menu_row(&h, label);
        let texts = popup_texts(&h, &closed, rect);
        let name = texts.iter().find(|p| p.text == label && close(p.left, rect.left() + MENU_TEXT_INSET));
        assert!(name.is_some(), "{label} starts at the left inset: {texts:?}");
        let previews: Vec<_> = texts.iter().filter(|p| !close(p.left, rect.left() + MENU_TEXT_INSET)).collect();
        assert_eq!(previews.len(), 1, "{label} has one preview: {texts:?}");
        let preview = previews[0];
        assert!(
            close(preview.right, rect.right() - MENU_TEXT_INSET),
            "{label}'s preview {} ends at {}, not {}",
            preview.text,
            preview.right,
            rect.right() - MENU_TEXT_INSET
        );
        assert_eq!(preview.ink, Tokens::light().text_dim, "{label}'s preview is in the dim ink");
    }
}

/// The Conditional Formatting dropdown is the shared rows too, its groups are submenu rows, and a
/// typed letter goes to the group that is open, not to the menu behind it.
#[test]
fn conditional_formatting_groups_are_submenu_rows_and_take_the_typed_letter() {
    let closed = harness();
    let mut h = harness();
    h.get_by_label("Conditional Formatting").click();
    h.run_steps(4);
    for (label, letter) in [
        ("Highlight Cells Rules", "H"),
        ("Top/Bottom Rules", "T"),
        ("Data Bars", "D"),
        ("Color Scales", "C"),
        ("Icon Sets", "I"),
        ("New Rule…", "N"),
        ("Clear Rules", "L"),
        ("Manage Rules…", "M"),
    ] {
        assert_shared_row(&h, &closed, label, letter);
    }
    // Hovering a group opens it beside the menu, with rows of its own.
    let group = menu_row(&h, "Highlight Cells Rules");
    h.input_mut().events.push(Event::PointerMoved(group.center()));
    h.run_steps(4);
    let row = menu_row(&h, "Duplicate Values…");
    assert!((row.height() - MENU_ROW_HEIGHT).abs() < 0.01, "the group's row is {} px tall", row.height());
    // D is Duplicate Values… in that group (Data Bars, in the menu behind, answers to D too).
    h.input_mut().events.push(Event::Text("d".into()));
    h.run_steps(4);
    assert!(h.state().session.journal.iter().any(|(id, _)| id == "home.conditionalFormat"), "D ran Duplicate Values…");
    assert!(h.query_all_by_role_and_label(Role::Button, "Highlight Cells Rules").collect::<Vec<_>>().is_empty(), "the menu closed");

    // With no group open, N is New Rule…, which opens its dialog.
    let mut h = harness();
    h.get_by_label("Conditional Formatting").click();
    h.run_steps(4);
    h.input_mut().events.push(Event::Text("n".into()));
    h.run_steps(4);
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name()), Some("cfQuick"), "N opened New Rule…");
    assert!(h.query_all_by_role_and_label(Role::Button, "New Rule…").collect::<Vec<_>>().is_empty(), "the menu closed");
}

/// A typed letter runs its row and closes the menu, as a click does. It used to run the row and
/// leave the menu open over the result.
#[test]
fn a_typed_letter_runs_a_ribbon_row_and_closes_the_menu() {
    let mut h = harness();
    h.get_by_label("Freeze Panes").click();
    h.run_steps(4);
    assert!(!h.query_all_by_role_and_label(Role::Button, "Freeze Top Row").collect::<Vec<_>>().is_empty(), "the menu is open");
    h.input_mut().events.push(Event::Text("r".into()));
    h.run_steps(4);
    assert!(h.state().session.journal.iter().any(|(id, _)| id == "view.freezeTopRow"), "R ran Freeze Top Row");
    assert!(h.state().editor.is_none(), "the letter did not reach the grid");
    assert!(h.query_all_by_role_and_label(Role::Button, "Freeze Top Row").collect::<Vec<_>>().is_empty(), "the menu closed");
}

/// Rows highlight under the pointer and only then: no fill at rest, the hover fill while the
/// pointer is on the row.
#[test]
fn ribbon_menu_rows_highlight_under_the_pointer() {
    let mut h = harness();
    h.get_by_label("Freeze Panes").click();
    h.run_steps(4);
    let rect = menu_row(&h, "Freeze First Column");
    let hover = Tokens::light().hover;
    assert!(!fill_under(&h, rect.center(), hover), "no fill before the pointer is on the row");
    h.input_mut().events.push(Event::PointerMoved(rect.center()));
    h.run_steps(2);
    assert!(fill_under(&h, rect.center(), hover), "the row is highlighted under the pointer");
}
