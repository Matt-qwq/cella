//! File › Home / New / Open: the real open entry, the empty state and the recent list.
//!
//! The design gives the two pages one open entry each (Open's Browse… and Home's Open… when no
//! workbook is listed), draws every recent workbook as a name over its folder, and keeps the
//! modified column only while the content is wide enough. Two workbooks that share a file name
//! must still read differently, and neither the elided prefix nor a narrow window may take the
//! full path away from the pointer or the accessibility tree.

use std::sync::{Arc, Mutex};

use cella_engine::Session;
use cella_ui_egui::theme::Tokens;
use cella_ui_egui::{Services, SheetApp, backstage::Page};
use egui_kittest::kittest::Queryable as _;
use serde_json::json;

type Harness = egui_kittest::Harness<'static, SheetApp>;

fn harness(services: Services, size: egui::Vec2) -> Harness {
    let mut session = Session::new();
    session.new_workbook();
    let mut h = egui_kittest::Harness::builder().with_size(size).build_ui_state(
        |ui, app: &mut SheetApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        SheetApp::new(session, services),
    );
    h.run_steps(4);
    h
}

fn wide() -> Harness {
    harness(Services::default(), egui::vec2(1200.0, 800.0))
}

/// A window at the File view's smallest size: 640 − 196 navigation − 76 page margins = a 368 px
/// content column.
fn narrow() -> Harness {
    harness(Services::default(), egui::vec2(640.0, 420.0))
}

/// A synthetic recent path from folder segments and a file name. Building it with PathBuf keeps
/// the test right on every platform's separator; no real file is read.
fn path(segments: &[&str]) -> String {
    let mut p = std::path::PathBuf::new();
    for segment in segments {
        p.push(segment);
    }
    p.to_string_lossy().into_owned()
}

fn open(h: &mut Harness, page: Page) {
    h.state_mut().open_backstage(page);
    h.run_steps(4);
}

fn page(h: &Harness) -> Option<Page> {
    h.state().backstage.as_ref().map(|b| b.page)
}

/// Every text a frame drew, including text the painter clipped: a shape carries the whole string
/// even when only its start is visible.
fn drawn(h: &Harness) -> Vec<String> {
    fn walk(shape: &egui::Shape, out: &mut Vec<String>) {
        match shape {
            egui::Shape::Text(t) => out.push(t.galley.job.text.clone()),
            egui::Shape::Vec(v) => {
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

fn shows(h: &Harness, text: &str) -> bool {
    drawn(h).iter().any(|t| t.contains(text))
}

/// Every painted text with the rectangle it was drawn in and the clip it was drawn through: a
/// line whose rectangle is inside its clip is visible in full, not merely present in a galley the
/// page cuts off.
fn clipped_texts(h: &Harness) -> Vec<(String, egui::Rect, egui::Rect)> {
    fn walk(shape: &egui::Shape, clip: egui::Rect, out: &mut Vec<(String, egui::Rect, egui::Rect)>) {
        match shape {
            egui::Shape::Text(t) => out.push((t.galley.job.text.clone(), t.visual_bounding_rect(), clip)),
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

/// Whether the frame drew a colour ring of at least 2 px whose rectangle overlaps the target.
fn has_ring(h: &Harness, around: egui::Rect, color: egui::Color32) -> bool {
    fn walk(shape: &egui::Shape, around: egui::Rect, color: egui::Color32) -> bool {
        match shape {
            egui::Shape::Rect(r) => r.stroke.width >= 1.9 && r.stroke.color == color && r.rect.intersects(around),
            egui::Shape::Vec(v) => v.iter().any(|s| walk(s, around, color)),
            _ => false,
        }
    }
    h.output().shapes.iter().any(|s| walk(&s.shape, around, color))
}

fn find_text<'a>(texts: &'a [(String, egui::Rect, egui::Rect)], needle: &str) -> &'a (String, egui::Rect, egui::Rect) {
    texts.iter().find(|line| line.0.contains(needle)).unwrap_or_else(|| panic!("no painted line contains {needle}: {texts:?}"))
}

/// A synthetic workbook on disk, so an open can take the engine's already-open path.
fn saved_workbook(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("cella-ui-recent-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut source = Session::new();
    source.new_workbook();
    source.run("cell.set", json!({"cell": "A1", "input": "42"})).unwrap();
    let bytes = cella_engine::io::save_bytes(&source.active().unwrap().wb, "book.xlsx").unwrap();
    let file = dir.join("Same.xlsx");
    std::fs::write(&file, bytes).unwrap();
    file
}

fn open_calls() -> (Arc<Mutex<usize>>, Services) {
    let calls = Arc::new(Mutex::new(0));
    let capture = calls.clone();
    let services = Services {
        pick_open: Some(Box::new(move || {
            *capture.lock().unwrap() += 1;
            None
        })),
        ..Default::default()
    };
    (calls, services)
}

#[test]
fn home_with_no_recent_workbooks_offers_the_real_open_entry() {
    let (calls, services) = open_calls();
    let mut h = harness(services, egui::vec2(1200.0, 800.0));
    open(&mut h, Page::Home);
    assert!(shows(&h, "No recent workbooks yet."), "the empty state does not say so: {:?}", drawn(&h));
    let rect = {
        let button = h.get_by_role_and_label(egui::accesskit::Role::Button, "Open…");
        let rect = button.rect();
        button.click();
        rect
    };
    h.run_steps(3);
    assert!((rect.height() - 28.0).abs() < 0.6, "the empty state's open entry is a 28 px control, not {:?}", rect);
    assert_eq!(*calls.lock().unwrap(), 1, "Open… does not go through the existing File › Open picker");
    assert_eq!(page(&h), Some(Page::Home), "a cancelled pick leaves the page where it was");
    // Open already carries Browse… above its list; its empty state must not repeat the entry.
    open(&mut h, Page::Open);
    assert!(h.query_by_label("Open…").is_none(), "Open repeats the Home empty state's open entry");
    assert!(h.query_by_role_and_label(egui::accesskit::Role::Button, "Browse…").is_some());
}

#[test]
fn open_page_browse_is_the_horizontal_primary_action() {
    let (calls, services) = open_calls();
    let mut h = harness(services, egui::vec2(1200.0, 800.0));
    open(&mut h, Page::Open);
    // State that only the real page object carries: a cancelled picker must give it back.
    h.state_mut().backstage.as_mut().unwrap().save_format = "pdf";
    h.run_steps(1);
    let rect = { h.get_by_role_and_label(egui::accesskit::Role::Button, "Browse…").rect() };
    {
        h.get_by_role_and_label(egui::accesskit::Role::Button, "Browse…").focus();
    }
    h.run_steps(2);
    assert!(h.get_by_role_and_label(egui::accesskit::Role::Button, "Browse…").is_focused(), "Browse… takes no keyboard focus");
    let t = Tokens::get(&h.ctx);
    let ink = if t.dark { egui::Color32::BLACK } else { egui::Color32::WHITE };
    assert!(has_ring(&h, rect, ink), "Browse… shows no focus indicator");
    {
        h.get_by_role_and_label(egui::accesskit::Role::Button, "Browse…").click();
    }
    h.run_steps(3);
    assert!((rect.height() - 28.0).abs() < 0.6, "Browse… is a 28 px primary row, not {:?}", rect);
    assert!(rect.width() >= 72.0, "Browse… is narrower than the shared button minimum: {:?}", rect);
    assert!(rect.height() < 40.0, "Browse… kept the old 96 × 88 square action: {:?}", rect);
    assert_eq!(*calls.lock().unwrap(), 1, "Browse… no longer reaches the platform picker");
    assert_eq!(page(&h), Some(Page::Open), "a cancelled pick stays on Open");
    assert_eq!(h.state().backstage.as_ref().map(|b| b.save_format), Some("pdf"), "a cancelled pick dropped the page's own state");
}

#[test]
fn browse_on_the_active_file_returns_to_the_sheet() {
    let file = saved_workbook("same-active");
    let picked = file.to_string_lossy().into_owned();
    let calls = Arc::new(Mutex::new(0));
    let capture = calls.clone();
    let mut h = harness(
        Services {
            pick_open: Some(Box::new(move || {
                *capture.lock().unwrap() += 1;
                Some(picked.clone())
            })),
            ..Default::default()
        },
        egui::vec2(1200.0, 800.0),
    );
    h.state_mut().open_path(&file.to_string_lossy());
    h.run_steps(4);
    let uid = h.state().session.active().map(|d| d.uid);
    let documents = h.state().session.documents().len();
    assert_eq!(h.state().session.active().and_then(|d| d.path.clone()), Some(file.to_string_lossy().into_owned()));
    open(&mut h, Page::Open);
    {
        h.get_by_role_and_label(egui::accesskit::Role::Button, "Browse…").click();
    }
    h.run_steps(4);
    assert!(h.state().backstage.is_none(), "picking the active workbook left the File view open");
    assert_eq!(h.state().session.active().map(|d| d.uid), uid, "the active document did not stay active");
    assert_eq!(h.state().session.documents().len(), documents, "the active workbook was opened a second time");
    assert_eq!(*calls.lock().unwrap(), 1);
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn recent_workbooks_are_a_name_over_its_folder_with_the_modified_column_while_wide() {
    let mut h = wide();
    h.state_mut().ui.recent = vec![
        path(&["srv", "team", "2026", "工作", "销售", "季度销售汇总.xlsx"]),
        path(&["srv", "team", "2026", "归档", "销售", "季度销售汇总.xlsx"]),
        path(&["srv", "team", "2026", "财务", "费用明细.xlsx"]),
    ];
    open(&mut h, Page::Home);
    assert!(shows(&h, "季度销售汇总.xlsx"), "the file name is not on its own line: {:?}", drawn(&h));
    assert!(shows(&h, "费用明细.xlsx"));
    // The two same-name rows share a long prefix; only the folder's own end tells them apart.
    assert!(shows(&h, "工作/销售"), "the shared prefix hides the first folder's difference: {:?}", drawn(&h));
    assert!(shows(&h, "归档/销售"), "the shared prefix hides the second folder's difference: {:?}", drawn(&h));
    // A wide content column keeps when the workbook was last changed (the design sketch omits it).
    assert!(shows(&h, "Modified"), "the modified column is missing at 760 px content: {:?}", drawn(&h));
}

#[test]
fn a_colliding_recent_keeps_its_full_path_in_the_accessibility_tree_and_on_hover() {
    let first = path(&["srv", "team", "2026", "工作", "销售", "季度销售汇总.xlsx"]);
    let second = path(&["srv", "team", "2026", "归档", "销售", "季度销售汇总.xlsx"]);
    let mut h = wide();
    h.ctx.all_styles_mut(|s| s.interaction.tooltip_delay = 0.0);
    h.state_mut().ui.recent = vec![first.clone(), second.clone()];
    open(&mut h, Page::Home);
    assert!(h.query_by_label(&first).is_some(), "the accessibility tree lost the first full path");
    assert!(h.query_by_label(&second).is_some(), "the accessibility tree lost the second full path");
    let centre = { h.get_by_label(&first).rect().center() };
    h.hover_at(centre);
    h.run_steps(3);
    assert!(shows(&h, &first), "the row's tooltip does not carry the full path: {:?}", drawn(&h));
}

#[test]
fn at_640_the_modified_column_gives_way_but_both_rows_still_read_apart() {
    let first = path(&["srv", "team", "2026", "工作", "销售", "季度销售汇总.xlsx"]);
    let second = path(&["srv", "team", "2026", "归档", "销售", "季度销售汇总.xlsx"]);
    let mut h = narrow();
    h.state_mut().ui.recent = vec![first.clone(), second.clone()];
    open(&mut h, Page::Home);
    assert!(!shows(&h, "Modified"), "the modified column is still drawn in a narrow content column: {:?}", drawn(&h));
    assert!(shows(&h, "工作/销售"), "the first same-name row lost its difference at 640: {:?}", drawn(&h));
    assert!(shows(&h, "归档/销售"), "the second same-name row lost its difference at 640: {:?}", drawn(&h));
    assert!(h.query_by_label(&first).is_some(), "the first row is not reachable in the accessibility tree");
    assert!(h.query_by_label(&second).is_some(), "the second row is not reachable in the accessibility tree");
}

#[test]
fn at_640_a_long_shared_folder_keeps_the_differing_last_character_visible() {
    let dir = |last: &str| format!("华东区域二〇二六年度销售与回款明细汇总核对表第一版复核确认最终{last}");
    let file = "华东区域二〇二六年度销售与回款明细汇总核对表最终复核确认版.xlsx";
    let (dir_a, dir_b) = (dir("甲"), dir("乙"));
    let first = path(&["srv", "team", dir_a.as_str(), file]);
    let second = path(&["srv", "team", dir_b.as_str(), file]);
    let mut h = narrow();
    h.state_mut().ui.recent = vec![first.clone(), second.clone()];
    open(&mut h, Page::Home);
    let texts = clipped_texts(&h);
    let a = find_text(&texts, "甲");
    let b = find_text(&texts, "乙");
    assert_ne!(a.0, b.0, "the two same-name rows show the same folder line");
    for (line, last) in [(a, '甲'), (b, '乙')] {
        let (text, rect, clip) = line;
        assert!(text.contains('…'), "the folder is not fitted to the width: {text:?}");
        assert!(text.ends_with(last), "the telling last character is not at the visible end: {text:?}");
        assert!(rect.right() <= clip.right() + 0.5, "the line is clipped instead of fitted: {rect:?} vs {clip:?}");
        assert!(rect.right() <= 608.5, "the line runs past the 640 px page: {rect:?}");
    }
    let names: Vec<_> = texts.iter().filter(|line| line.0.contains(".xlsx")).collect();
    assert_eq!(names.len(), 2, "the two file names are not drawn: {texts:?}");
    for (text, rect, clip) in names {
        assert!(text.ends_with(".xlsx"), "the extension was cut off: {text:?}");
        assert!(text.contains('…'), "the long name was clipped instead of elided: {text:?}");
        assert!(rect.right() <= clip.right() + 0.5, "the name is clipped instead of fitted: {rect:?} vs {clip:?}");
    }
    assert!(h.query_by_label(&first).is_some(), "the first full path is gone from the accessibility tree");
    assert!(h.query_by_label(&second).is_some(), "the second full path is gone from the accessibility tree");
}

#[test]
fn at_640_a_difference_in_the_middle_of_a_long_folder_stays_visible() {
    let dir = |last: &str| format!("2026年第三季度重点项目销售与回款情况说明{last}区域汇总表及后续跟进记录");
    let (dir_a, dir_b) = (dir("甲"), dir("乙"));
    let file = "季度销售汇总.xlsx";
    let first = path(&["srv", "team", dir_a.as_str(), file]);
    let second = path(&["srv", "team", dir_b.as_str(), file]);
    let mut h = narrow();
    h.state_mut().ui.recent = vec![first.clone(), second.clone()];
    open(&mut h, Page::Home);
    let texts = clipped_texts(&h);
    let a = find_text(&texts, "甲");
    let b = find_text(&texts, "乙");
    assert_ne!(a.0, b.0, "the two same-name rows show the same folder line");
    for (line, last) in [(a, '甲'), (b, '乙')] {
        let (text, rect, clip) = line;
        let at = text.chars().position(|c| c == last).unwrap_or(0);
        assert!(at > 0 && at < text.chars().count().saturating_sub(1), "the difference is not shown with context on both sides: {text:?}");
        assert!(text.contains("区域汇总表"), "the folder lost the context after its difference: {text:?}");
        assert!(text.contains('…'), "the folder is not fitted to the width: {text:?}");
        assert!(rect.right() <= clip.right() + 0.5, "the line is clipped instead of fitted: {rect:?} vs {clip:?}");
        assert!(rect.right() <= 608.5, "the line runs past the 640 px page: {rect:?}");
    }
    assert!(h.query_by_label(&first).is_some(), "the first full path is gone from the accessibility tree");
    assert!(h.query_by_label(&second).is_some(), "the second full path is gone from the accessibility tree");
}

#[test]
fn a_recent_row_takes_keyboard_focus_rings_it_and_scrolls_into_view() {
    let paths: Vec<String> = (0..14)
        .map(|i| {
            let group = format!("组{i}");
            let name = format!("簿{i}.xlsx");
            path(&["srv", "team", group.as_str(), name.as_str()])
        })
        .collect();
    let last = paths[13].clone();
    let mut h = narrow();
    h.state_mut().ui.recent = paths;
    open(&mut h, Page::Open);
    let before = { h.get_by_label(&last).rect() };
    assert!(before.bottom() > 420.0, "the last row starts on screen, so nothing tests scrolling: {before:?}");
    {
        h.get_by_label(&last).focus();
    }
    h.run_steps(4);
    assert!(h.get_by_label(&last).is_focused(), "the recent row takes no keyboard focus");
    let row = { h.get_by_label(&last).rect() };
    assert!(row.center().y > 0.0 && row.center().y < 420.0, "focus did not scroll the row into view: {row:?}");
    let accent = Tokens::get(&h.ctx).accent;
    assert!(has_ring(&h, row, accent), "the focused row has no focus ring");
}

#[test]
fn more_workbooks_still_opens_the_open_page_after_eight_rows() {
    let paths: Vec<String> = (0..9)
        .map(|i| {
            let group = format!("组{i}");
            let name = format!("簿{i}.xlsx");
            path(&["srv", "team", group.as_str(), name.as_str()])
        })
        .collect();
    let mut h = wide();
    h.state_mut().ui.recent = paths.clone();
    open(&mut h, Page::Home);
    assert!(h.query_by_label(&paths[7]).is_some(), "Home shows fewer than eight rows");
    assert!(h.query_by_label(&paths[8]).is_none(), "Home shows more than its eight rows");
    h.get_by_label("More workbooks").click();
    h.run_steps(3);
    assert_eq!(page(&h), Some(Page::Open), "More workbooks no longer reaches the Open page");
    assert!(h.query_by_label(&paths[8]).is_some(), "the Open page does not show the rest");
}

#[test]
fn the_empty_state_and_its_open_entry_speak_the_interface_language() {
    let mut h = wide();
    h.state_mut().run("app.language.set", json!({"language": "zh"})).unwrap();
    open(&mut h, Page::Home);
    assert!(shows(&h, "还没有最近使用的工作簿。"), "the empty state is not translated: {:?}", drawn(&h));
    assert!(h.query_by_role_and_label(egui::accesskit::Role::Button, "打开…").is_some(), "no translated open entry");
    assert!(h.query_by_label("Open…").is_none(), "the English open entry is still drawn");
    open(&mut h, Page::Open);
    assert!(h.query_by_role_and_label(egui::accesskit::Role::Button, "浏览…").is_some(), "Browse… is not translated");
}
