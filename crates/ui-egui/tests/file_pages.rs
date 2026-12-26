//! File-view pages at the smallest window: the Info property fields, Save As, Print, Export,
//! Options and Account stay inside the page instead of running under the window edge, and an Info
//! property is written only by a normal blur — Escape and the left navigation drop the draft.

use cella_engine::Session;
use cella_ui_egui::backstage::Page;
use cella_ui_egui::{Services, SheetApp};
use egui::accesskit::Role;
use egui::{Event, Key, Rect, Shape, vec2};
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use serde_json::json;

type Harness = egui_kittest::Harness<'static, SheetApp>;

const NARROW: egui::Vec2 = egui::Vec2::new(640.0, 420.0);
/// The right edge of the page's content: a 640 px window, its 196 px navigation column and the
/// page's 44 + 32 px margins.
const PAGE_RIGHT: f32 = 608.0;

fn harness_at(size: egui::Vec2) -> Harness {
    let mut session = Session::new();
    session.new_workbook();
    let mut h = egui_kittest::Harness::builder().with_size(size).build_ui_state(
        |ui, app: &mut SheetApp| {
            app.logic(ui.ctx());
            app.ui(ui);
        },
        SheetApp::new(session, Services::default()),
    );
    h.run_steps(4);
    h
}

fn open(h: &mut Harness, page: Page) {
    h.state_mut().open_backstage(page);
    h.run_steps(4);
}

/// Every text the frame paints, as plain strings.
fn drawn(h: &Harness) -> Vec<String> {
    fn walk(shape: &Shape, out: &mut Vec<String>) {
        match shape {
            Shape::Text(t) => out.push(t.galley.job.text.clone()),
            Shape::Vec(v) => {
                for s in v {
                    walk(s, out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    for s in &h.output().shapes {
        walk(&s.shape, &mut out);
    }
    out
}

/// Text painted past the page's right edge in a place that is not its own inner clip: a label that
/// runs off the page instead of wrapping, or a control whose text the window would cut. Text
/// clipped inside a field or the print preview is left out: those scroll their content on purpose.
fn past_right(h: &Harness, right: f32) -> Vec<(String, Rect)> {
    fn walk(shape: &Shape, out: &mut Vec<(String, Rect)>) {
        match shape {
            Shape::Text(t) => out.push((t.galley.job.text.clone(), t.visual_bounding_rect())),
            Shape::Vec(v) => {
                for s in v {
                    walk(s, out);
                }
            }
            _ => {}
        }
    }
    let mut over = Vec::new();
    for clipped in &h.output().shapes {
        // A shape clipped inside a field or the preview never reaches the page edge.
        if clipped.clip_rect.right() <= right + 2.0 {
            continue;
        }
        let mut found = Vec::new();
        walk(&clipped.shape, &mut found);
        for (text, rect) in found {
            // The page's text starts right of the navigation column.
            if rect.left() >= 200.0 && rect.right() > right + 1.5 {
                over.push((text, rect));
            }
        }
    }
    over
}

fn page(h: &Harness) -> Option<&'static str> {
    h.state().backstage.as_ref().map(|b| b.page.id())
}

fn focus_field(h: &mut Harness, label: &str) {
    h.get_by_role_and_label(Role::TextInput, label).click();
    h.run_steps(2);
}

/// One keystroke per frame, as a person types.
fn type_text(h: &mut Harness, text: &str) {
    for c in text.chars() {
        h.input_mut().events.push(Event::Text(c.to_string()));
        h.run_steps(2);
    }
}

/// A pointer press and release in separate frames, as a person's click arrives: the shared
/// navigation row sets its "leaving" flag on the press frame, before the page body releases focus.
fn pointer(h: &mut Harness, pos: egui::Pos2, pressed: bool) {
    h.input_mut().events.push(Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
    h.run_steps(1);
}

/// Clicks the top-left navigation entry: the page's own "Back to worksheet" arrow.
fn click_back(h: &mut Harness) {
    let pos = h.get_by_label("Back to worksheet").rect().center();
    pointer(h, pos, true);
    pointer(h, pos, false);
    h.run_steps(2);
}

/// Clicks a navigation entry in the left column, press and release on their own frames. The row
/// is the one in the column: Save also names a button in the title bar further to the right.
fn click_nav(h: &mut Harness, label: &str) {
    let pos = h
        .get_all_by_label(label)
        .map(|n| n.rect())
        .find(|r| r.left() < 60.0)
        .unwrap_or_else(|| panic!("the navigation column has a {label} entry"))
        .center();
    pointer(h, pos, true);
    pointer(h, pos, false);
    h.run_steps(2);
}

fn title_of(h: &Harness) -> String {
    h.state().session.active().map(|d| d.wb.props.title.clone()).unwrap_or_default()
}

#[test]
fn info_fields_and_long_values_wrap_inside_a_narrow_page() {
    let dir = std::env::temp_dir().join(format!("cella-file-pages-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let long_name =
        "Quarterly sales by region, representative and product line, with a long name that has to wrap inside the information column.xlsx";
    let path = dir.join(long_name).to_string_lossy().into_owned();
    // 640 px wide, tall enough that all six fields are drawn at once for the naming check.
    let mut h = harness_at(vec2(640.0, 1000.0));
    h.state_mut().run("file.save", json!({"path": &path})).unwrap();
    open(&mut h, Page::Info);

    // The document's name and its full folder wrap in their column instead of running off the page.
    let headings: Vec<Rect> = h.get_all_by_label(long_name).map(|n| n.rect()).collect();
    let heading =
        headings.iter().copied().find(|r| r.left() >= 200.0).unwrap_or_else(|| panic!("the Info page shows the workbook name: {headings:?}"));
    assert!(heading.right() <= PAGE_RIGHT + 0.5, "the long workbook name is cut off: {heading:?}");
    assert!(heading.height() > 22.0, "the long workbook name stays one clipped line: {heading:?}");
    let places: Vec<Rect> = h.get_all_by_label(&path).map(|n| n.rect()).collect();
    // The path is also the header's subtitle; the property row is the lower of the two.
    let location = places
        .iter()
        .copied()
        .filter(|r| r.left() >= 200.0)
        .max_by(|a, b| a.top().total_cmp(&b.top()))
        .unwrap_or_else(|| panic!("the Info page shows the file path: {places:?}"));
    assert!(location.right() <= PAGE_RIGHT + 0.5, "the file path runs off the page: {location:?}");
    assert!(location.height() > 18.0, "the file path stays one clipped line: {location:?}");

    // Every property field shrinks to the page and carries its own accessible name.
    let fields: Vec<(String, Rect)> =
        h.get_all_by_role(Role::TextInput).map(|n| (n.accesskit_node().label().unwrap_or_default(), n.rect())).collect();
    for (label, rect) in &fields {
        assert!(rect.left() >= 200.0 && rect.right() <= PAGE_RIGHT + 0.5, "the {label} field is off the page: {rect:?}");
        assert!(rect.width() >= 80.0, "the {label} field has no room to type: {rect:?}");
    }
    for name in ["Title", "Subject", "Author", "Company", "Keywords", "Description"] {
        assert!(fields.iter().any(|(label, _)| label == name), "no {name} field: {fields:?}");
    }
    // One value column: every property's box starts at the same x, and the read-only location
    // value sits in the same column (its text starts at the box's inner inset).
    let lefts: Vec<f32> = fields.iter().map(|(_, rect)| rect.left()).collect();
    let first = lefts.iter().copied().fold(f32::INFINITY, f32::min);
    for left in &lefts {
        assert!((*left - first).abs() < 0.5, "the property values do not share one column: {lefts:?}");
    }
    assert!(
        location.left() <= first && first - location.left() <= 8.0,
        "the location value does not share the property column: {location:?} vs {lefts:?}"
    );

    let over = past_right(&h, PAGE_RIGHT);
    assert!(over.is_empty(), "text runs past the page: {over:?}");

    // At 640x420 the lower fields are one scroll below, still inside the page and still named.
    let mut small = harness_at(NARROW);
    open(&mut small, Page::Info);
    small.input_mut().events.push(Event::PointerMoved(egui::pos2(420.0, 250.0)));
    small.run_steps(2);
    for _ in 0..12 {
        small.input_mut().events.push(Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -80.0),
            phase: egui::TouchPhase::Move,
            modifiers: egui::Modifiers::NONE,
            source: egui::MouseWheelSource::Wheel,
        });
        small.run_steps(2);
    }
    let last = small.get_by_role_and_label(Role::TextInput, "Description").rect();
    assert!(last.left() >= 200.0 && last.right() <= PAGE_RIGHT + 0.5, "the last field is off the page after scrolling: {last:?}");
    let over = past_right(&small, PAGE_RIGHT);
    assert!(over.is_empty(), "text runs past the scrolled page at 640x420: {over:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn typing_a_property_commits_on_blur_but_escape_and_back_drop_the_draft() {
    // A normal blur (clicking another field) commits through the existing command.
    let mut h = harness_at(vec2(900.0, 700.0));
    open(&mut h, Page::Info);
    focus_field(&mut h, "Title");
    type_text(&mut h, "Q4 plan");
    h.get_by_role_and_label(Role::TextInput, "Subject").click();
    h.run_steps(3);
    assert_eq!(title_of(&h), "Q4 plan", "a normal blur writes the typed title");
    assert!(h.state().session.active().is_some_and(|d| d.is_dirty()), "the commit is a real workbook change");
    // Tab is a keyboard blur too: the field it leaves is written.
    type_text(&mut h, "Keyed");
    h.key_press(Key::Tab);
    h.run_steps(3);
    assert_eq!(h.state().session.active().map(|d| d.wb.props.subject.clone()).unwrap_or_default(), "Keyed", "Tab leaves the field and writes it");

    // Escape gives up the field and drops the draft; the next Escape leaves the view.
    let mut h = harness_at(vec2(900.0, 700.0));
    open(&mut h, Page::Info);
    focus_field(&mut h, "Title");
    type_text(&mut h, "Draft");
    h.key_press(Key::Escape);
    h.run_steps(4);
    assert_eq!(page(&h), Some("info"), "the first Escape only leaves the field");
    assert!(!h.ctx.text_edit_focused(), "the field gave up the keyboard");
    assert_eq!(title_of(&h), "", "Escape drops the draft instead of writing it");
    h.key_press(Key::Escape);
    h.run_steps(4);
    assert!(h.state().backstage.is_none(), "the second Escape returns to the sheet");

    // The left navigation's Back entry drops the draft too, instead of submitting it as a blur.
    let mut h = harness_at(vec2(900.0, 700.0));
    open(&mut h, Page::Info);
    focus_field(&mut h, "Title");
    type_text(&mut h, "Draft");
    click_back(&mut h);
    assert!(h.state().backstage.is_none(), "Back returns to the sheet");
    assert_eq!(title_of(&h), "", "Back does not write the draft");

    // An ordinary page entry in the same column behaves like Back: the draft is dropped.
    let mut h = harness_at(vec2(900.0, 700.0));
    open(&mut h, Page::Info);
    focus_field(&mut h, "Title");
    type_text(&mut h, "Draft");
    click_nav(&mut h, "Print");
    h.run_steps(2);
    assert_eq!(page(&h), Some("print"), "the page switch happened");
    assert_eq!(title_of(&h), "", "an ordinary page switch does not write the draft");

    // Save As is not ordinary navigation: the draft is written, then the page opens.
    let mut h = harness_at(vec2(900.0, 700.0));
    open(&mut h, Page::Info);
    focus_field(&mut h, "Title");
    type_text(&mut h, "Draft");
    click_nav(&mut h, "Save As");
    h.run_steps(2);
    assert_eq!(page(&h), Some("saveAs"), "Save As opens after the write");
    assert_eq!(title_of(&h), "Draft", "Save As writes the property draft first");
}

/// Save is a navigation action that keeps the page's work: the property being typed is written to
/// the document before the file is written, so the saved workbook carries it.
#[test]
fn saving_from_info_writes_the_property_draft_first() {
    let dir = std::env::temp_dir().join(format!("cella-file-pages-save-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("Book.xlsx");
    let path_text = path.to_string_lossy().into_owned();
    let mut h = harness_at(vec2(900.0, 700.0));
    h.state_mut().run("file.save", json!({"path": &path_text})).unwrap();
    h.run_steps(2);
    open(&mut h, Page::Info);
    focus_field(&mut h, "Title");
    type_text(&mut h, "Saved title");
    click_nav(&mut h, "Save");
    h.run_steps(4);
    assert_eq!(title_of(&h), "Saved title", "Save writes the property draft into the document");
    assert!(h.state().session.active().is_some_and(|d| !d.is_dirty()), "the workbook is saved, not left dirty");
    let bytes = std::fs::read(&path).unwrap();
    let (wb, _) = cella_engine::io::open_bytes("Book.xlsx", &bytes).unwrap();
    assert_eq!(wb.props.title, "Saved title", "the saved file carries the typed title");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn save_as_stays_inside_a_narrow_page() {
    let mut h = harness_at(NARROW);
    open(&mut h, Page::SaveAs);
    let combo = h.get_by_role_and_label(Role::ComboBox, "Save as type").rect();
    assert!(combo.right() <= PAGE_RIGHT + 0.5, "the file-type chooser runs off the page: {combo:?}");
    let browse = h.get_by_label("Browse…").rect();
    assert!(browse.right() <= PAGE_RIGHT + 0.5, "the Browse button runs off the page: {browse:?}");
    let over = past_right(&h, PAGE_RIGHT);
    assert!(over.is_empty(), "text runs past the Save As page: {over:?}");
}

/// 300 one-cell rows: seven Letter pages of 45 rows each.
fn many_rows(h: &mut Harness) {
    let rows: Vec<Vec<serde_json::Value>> = (1..=300).map(|i| vec![json!(i)]).collect();
    h.state_mut().run("range.setValues", json!({"range": "A1", "values": rows})).unwrap();
}

#[test]
fn print_stacks_controls_above_the_preview_when_narrow_and_sits_beside_it_when_wide() {
    // 640 px wide, tall enough to see the stacked page: the width is what decides the layout.
    let mut narrow = harness_at(vec2(640.0, 1000.0));
    many_rows(&mut narrow);
    open(&mut narrow, Page::Print);
    narrow.run_steps(8);
    let page_label = narrow.query_all_by_label_contains("Sheet1 · A1:A45").next().expect("the first preview page names its sheet and rows").rect();
    let setup = narrow.get_by_label("Page Setup…").rect();
    assert!(setup.bottom() < page_label.top(), "a narrow page stacks the controls above the preview: {setup:?} vs {page_label:?}");
    assert!(page_label.right() <= PAGE_RIGHT + 0.5, "the preview page's caption runs off the page: {page_label:?}");
    assert!(narrow.get_by_label("Previous page").accesskit_node().is_disabled(), "the first page has nothing before it");
    assert!(!narrow.get_by_label("Next page").accesskit_node().is_disabled(), "the first page can move on");
    assert!(!drawn(&narrow).iter().any(|t| t == "◀" || t == "▶"), "pagination uses the icon set, not text glyphs");
    narrow.get_by_label("Next page").click();
    narrow.run_steps(4);
    assert!(narrow.query_by_label_contains("Sheet1 · A46:A90").is_some(), "Next page turns the preview");
    assert!(!narrow.get_by_label("Previous page").accesskit_node().is_disabled(), "the second page can go back");
    let over = past_right(&narrow, PAGE_RIGHT);
    assert!(over.is_empty(), "text runs past the Print page: {over:?}");

    // At the smallest window the controls are on screen and the paper and pager are one scroll below.
    let mut small = harness_at(NARROW);
    many_rows(&mut small);
    open(&mut small, Page::Print);
    small.run_steps(8);
    assert!(small.get_by_label("Page Setup…").rect().bottom() <= 420.0, "the controls stay on the 640x420 screen");
    let caption = small.query_all_by_label_contains("Sheet1 · A1:A45").next().expect("the preview is named").rect();
    assert!(caption.top() > 420.0, "the preview starts below the 640x420 screen and scrolls into view: {caption:?}");
    let over = past_right(&small, PAGE_RIGHT);
    assert!(over.is_empty(), "text runs past the Print page at 640x420: {over:?}");
    small.input_mut().events.push(Event::PointerMoved(egui::pos2(320.0, 250.0)));
    small.run_steps(2);
    for _ in 0..12 {
        small.input_mut().events.push(Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -80.0),
            phase: egui::TouchPhase::Move,
            modifiers: egui::Modifiers::NONE,
            source: egui::MouseWheelSource::Wheel,
        });
        small.run_steps(2);
    }
    let caption = small.query_all_by_label_contains("Sheet1 · A1:A45").next().expect("the preview is still named").rect();
    assert!(caption.bottom() <= 421.0, "the preview scrolls into the 640x420 window: {caption:?}");
    assert!(small.get_by_label("Next page").rect().bottom() <= 420.0, "the pager is on screen after scrolling");

    // A wide window keeps the controls and the preview side by side.
    let mut wide = harness_at(vec2(1200.0, 800.0));
    many_rows(&mut wide);
    open(&mut wide, Page::Print);
    wide.run_steps(8);
    let page_label = wide.query_all_by_label_contains("Sheet1 · A1:A45").next().expect("the preview is named").rect();
    let setup = wide.get_by_label("Page Setup…").rect();
    assert!(setup.right() < page_label.left(), "a wide window keeps the controls beside the preview: {setup:?} vs {page_label:?}");
}

#[test]
fn export_rows_wrap_inside_a_narrow_page() {
    let mut h = harness_at(NARROW);
    open(&mut h, Page::Export);
    for title in ["Create PDF", "CSV (Comma delimited)", "Web Page (.html)", "Parquet (.parquet)"] {
        let row = h.get_by_role_and_label(Role::Button, title).rect();
        assert!(row.right() <= PAGE_RIGHT + 0.5, "the {title} row runs off the page: {row:?}");
    }
    let over = past_right(&h, PAGE_RIGHT);
    assert!(over.is_empty(), "text runs past the Export page: {over:?}");
}

#[test]
fn options_and_account_stay_inside_a_narrow_page() {
    let mut h = harness_at(NARROW);
    open(&mut h, Page::Options);
    for label in ["Display theme", "Interface language"] {
        let combo = h.get_by_role_and_label(Role::ComboBox, label).rect();
        assert!(combo.right() <= PAGE_RIGHT + 0.5, "the {label} chooser runs off the page: {combo:?}");
    }
    let over = past_right(&h, PAGE_RIGHT);
    assert!(over.is_empty(), "text runs past the Options page: {over:?}");

    open(&mut h, Page::Account);
    let about = h.get_by_role_and_label(Role::Button, "About Cella").rect();
    assert!(about.right() <= PAGE_RIGHT + 0.5, "the About button runs off the page: {about:?}");
    let over = past_right(&h, PAGE_RIGHT);
    assert!(over.is_empty(), "text runs past the Account page: {over:?}");
}
