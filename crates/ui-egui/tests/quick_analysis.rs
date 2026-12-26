//! E2 quick analysis: the read-only selection panel opened from command search.
//!
//! The panel is a keyboard-first, read-only view over five fixed real actions: AutoSum (default SUM),
//! AutoSum with AVERAGE directly after it, Conditional Formatting (`cfQuick`), Table (`insert.table`,
//! only when the selection already has a plain-text header so no header row is shifted in), and the
//! default column chart (`insert.chart`) — plus the optional sparkline row listed last when it applies.
//! Opening, hovering and selecting rows must never touch the workbook, selection, journal, undo or
//! dirty state; only an explicit confirmation runs one existing command once.
//!
//! These tests drive the real SheetApp through `egui_kittest` and assert observable UI (the command
//! search window and its accessibility tree) plus engine state. They do not build or launch any
//! desktop instance.

use std::sync::Arc;

use cella_engine::core::{CellRef, Value};
use cella_engine::model::{ChartKind, Workbook};
use cella_engine::{Selection, Session};
use cella_ui_egui::SheetApp;
use cella_ui_egui::i18n::Language;
use cella_ui_egui::theme::Tokens;
use egui::accesskit::Role;
use egui::os::OperatingSystem;
use egui::{Event, ImeEvent, Key, Modifiers, PointerButton, Pos2, Rect, Shape, Vec2, vec2};
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use serde_json::{Value as Json, json};

type Harness = egui_kittest::Harness<'static, SheetApp>;

/// Display order in the quick analysis panel, from top to bottom. These are
/// DISPLAY indices (the panel choice), not Plan.rows logic indices: Plan.rows
/// stays [SUM, CF, Table, Chart] while Average (display 1) is a separate plan
/// field shown directly after Sum, and the optional Sparkline is listed last.
const SUM_ROW: usize = 0;
const AVERAGE_ROW: usize = 1;
const CF_ROW: usize = 2;
const TABLE_ROW: usize = 3;
const CHART_ROW: usize = 4;

const STALE_PLAN_NOTICE: &str = "Selection or worksheet changed. Close and reopen Quick Analysis.";
const SUM_EFFECT_NEW: &str = "Writes SUM formulas to the cells shown.";
const SUM_EFFECT_NEW_ZH: &str = "在目标单元格写入 SUM 公式。";
const SUM_EFFECT_OLD: &str = "Writes SUM formulas below the selection.";
const SUM_EFFECT_OLD_ZH: &str = "在选区下方写入 SUM 公式。";
/// Exactly 31 characters: a long but legal worksheet name.
const LONG_SHEET: &str = "季度销售预测与预算分析明细表一二三四五六七八九十甲乙丙丁戊己庚";

/// Mark the fixture as saved with a clean history, so a command's effect on dirty/undo is real.
fn settle_fixture(s: &mut Session) {
    let d = s.doc_mut().unwrap();
    d.saved = d.wb.clone();
    d.undo.clear();
    d.redo.clear();
}

/// A populated rectangle whose first row is a unique plain-text header and whose second column is
/// numeric: all four first-round actions are usable.
fn mixed_session() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Region", "Sales"], ["East", 10], ["West", 20], ["North", 30]]})).unwrap();
    s.execute("selection.set", json!({"range": "A1:B4"})).unwrap();
    settle_fixture(&mut s);
    s
}

/// A non-empty text block: Conditional Formatting and Table apply, while AutoSum and Chart need a
/// number and are disabled with a readable reason.
fn text_only_session() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Name", "City"], ["East", "West"], ["North", "South"]]})).unwrap();
    s.execute("selection.set", json!({"range": "A1:B3"})).unwrap();
    settle_fixture(&mut s);
    s
}

/// The same populated rectangle on a worksheet with a 31-character name.
fn long_sheet_session() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("sheet.rename", json!({"sheet": 0, "name": LONG_SHEET})).unwrap();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Region", "Sales"], ["East", 10], ["West", 20], ["North", 30]]})).unwrap();
    s.execute("selection.set", json!({"range": "A1:B4"})).unwrap();
    settle_fixture(&mut s);
    s
}

/// A repeated plain-text header: the engine would rename it, so Table is disabled.
fn duplicate_header_session() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Region", "Region"], [10, 20], [15, 25]]})).unwrap();
    s.execute("selection.set", json!({"range": "A1:B3"})).unwrap();
    settle_fixture(&mut s);
    s
}

/// Numbers in the first row: no plain-text header, so Table would insert a header and shift rows.
fn numeric_header_session() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [[10, 20], [15, 25], [30, 40]]})).unwrap();
    s.execute("selection.set", json!({"range": "A1:B3"})).unwrap();
    settle_fixture(&mut s);
    s
}

fn quick_text(language: Language) -> &'static str {
    language.tr("Quick Analysis")
}

fn search_title(language: Language) -> &'static str {
    language.tr("Search Commands")
}

fn row_name(language: Language, index: usize) -> String {
    let key = match index {
        SUM_ROW => "Sum",
        AVERAGE_ROW => "Average",
        CF_ROW => "Conditional Formatting",
        TABLE_ROW => "Table",
        CHART_ROW => "Chart",
        _ => panic!("there are exactly five fixed quick analysis rows"),
    };
    language.tr(key).to_string()
}

fn harness_with(session: Session, language: Language, size: Vec2, scale: u16) -> Harness {
    harness_full(session, language, size, scale, false, false)
}

fn harness_full(session: Session, language: Language, size: Vec2, scale: u16, dark: bool, high_contrast: bool) -> Harness {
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

fn open_search(h: &mut Harness) {
    h.state_mut().open_dialog("commandSearch", json!({}));
    h.run_steps(6);
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name.as_str()), Some("commandSearch"), "the command search opened");
}

fn type_text(h: &mut Harness, text: &str) {
    for ch in text.chars() {
        h.input_mut().events.push(Event::Text(ch.to_string()));
        h.run_steps(1);
    }
    h.run_steps(2);
}

fn press(h: &mut Harness, key: Key) {
    h.key_press(key);
    h.run_steps(2);
}

fn press_modifiers(h: &mut Harness, modifiers: Modifiers, key: Key) {
    h.key_press_modifiers(modifiers, key);
    h.run_steps(2);
}

fn key_event(key: Key, pressed: bool, modifiers: Modifiers) -> Event {
    Event::Key { key, physical_key: None, pressed, repeat: false, modifiers }
}

fn click_at(h: &mut Harness, pos: Pos2) {
    h.input_mut().events.push(Event::PointerMoved(pos));
    for pressed in [true, false] {
        h.input_mut().events.push(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    }
    h.run_steps(4);
}

fn hover_at(h: &mut Harness, pos: Pos2) {
    h.input_mut().events.push(Event::PointerMoved(pos));
    h.run_steps(3);
}

fn ime_preedit(h: &mut Harness, text: &str) {
    h.input_mut().events.push(Event::Ime(ImeEvent::Preedit { text: text.into(), active_range_chars: None }));
    h.run_steps(3);
}

fn dialog_rect(h: &Harness, name: &str) -> Rect {
    h.ctx.memory(|m| m.area_rect(egui::Id::unique("dialog").with(name))).expect("the dialog has drawn a window")
}

fn selection_address(h: &Harness) -> String {
    let s = &h.state().session;
    let d = s.active().expect("a document is open");
    let sh = d.wb.active().expect("a worksheet is active");
    format!("{}!{}", sh.name, d.selection.current().a1())
}

fn quick_title_text(h: &Harness, language: Language) -> String {
    format!("{} · {}", quick_text(language), selection_address(h))
}

/// The plan the open panel is showing, copied out so mutating navigation can run afterwards.
/// Indices are Plan.rows LOGIC order (SUM, CF, Table, Chart), which differs from
/// the panel DISPLAY order once Average (display 1) is inserted after Sum.
fn current_plan(h: &Harness) -> [(String, Option<&'static str>); 4] {
    let dialog = h.state().dialog.as_ref().expect("the quick analysis panel is open");
    let plan = dialog.quick_analysis_plan().expect("the panel has a read-only plan");
    assert_eq!(plan.rows.len(), 4, "the plan covers four actions");
    std::array::from_fn(|index| (plan.rows[index].target.clone(), plan.rows[index].reason))
}

fn assert_focus_on_grid(h: &Harness, what: &str) {
    let grid = h.state().grid.rect.expect("the grid has drawn");
    let focused = h.ctx.memory(|m| m.focused()).unwrap_or_else(|| panic!("{what}: the grid regains the keyboard"));
    let response = h.ctx.read_response(focused).expect("the focused widget has a rect");
    assert!((response.rect.center() - grid.center()).length() < 2.0, "{what}: focus returned to the grid: {:?} vs {:?}", response.rect, grid);
}

fn focused_rect(h: &Harness) -> Option<Rect> {
    let id = h.ctx.memory(|m| m.focused())?;
    h.ctx.read_response(id).map(|response| response.rect)
}

fn focus_cancel_with_tabs(h: &mut Harness, language: Language) {
    let cancel = button_by_label(h, language, language.tr("Cancel")).rect;
    let dialog = dialog_rect(h, "commandSearch");
    for _ in 0..16 {
        press(h, Key::Tab);
        let focused = focused_rect(h).unwrap_or_else(|| panic!("{language:?}: Tab gives focus to a panel control"));
        assert!(dialog.expand(0.75).contains(focused.center()), "{language:?}: Tab focus stays inside the panel: {focused:?} in {dialog:?}");
        if cancel.expand(1.0).contains(focused.center()) {
            return;
        }
    }
    panic!("{language:?}: Tab did not focus the Cancel button at {cancel:?}");
}

fn focus_other_row_with_tabs(h: &mut Harness, language: Language, selected: usize) -> usize {
    let dialog = dialog_rect(h, "commandSearch");
    for _ in 0..16 {
        press(h, Key::Tab);
        let focused = focused_rect(h).unwrap_or_else(|| panic!("{language:?}: Tab gives focus to a panel control"));
        assert!(dialog.expand(0.75).contains(focused.center()), "{language:?}: Tab focus stays inside the panel: {focused:?} in {dialog:?}");
        let rows = quick_rows(h, language);
        if let Some(index) = rows.iter().position(|row| row.rect.expand(1.0).contains(focused.center()))
            && index != selected
        {
            return index;
        }
    }
    panic!("{language:?}: Tab did not focus another row after row {selected}");
}

#[derive(Clone, Debug)]
struct Row {
    rect: Rect,
    label: String,
    description: Option<String>,
    disabled: bool,
    selected: bool,
}

/// Buttons inside the window whose label satisfies `matches`, top-to-bottom. The window's Close
/// button and empty labels are not rows.
fn buttons_in_window(h: &Harness, language: Language, title_matches: impl Fn(&str) -> bool) -> Vec<Row> {
    let close = language.tr("Close");
    let window = h
        .query_all_by(|n| n.role() == Role::Window && n.label().is_some_and(|label| title_matches(&label)))
        .next()
        .unwrap_or_else(|| panic!("the expected window is in the accessibility tree"));
    let mut rows: Vec<(Rect, Row)> = window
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
            Some((
                n.rect(),
                Row {
                    rect: n.rect(),
                    label,
                    description: node.description(),
                    disabled: node.is_disabled(),
                    selected: node.is_selected() == Some(true),
                },
            ))
        })
        .collect();
    rows.sort_by(|a, b| a.0.top().total_cmp(&b.0.top()).then_with(|| a.0.left().total_cmp(&b.0.left())));
    rows.into_iter().map(|(_, row)| row).collect()
}

fn search_buttons(h: &Harness, language: Language) -> Vec<Row> {
    buttons_in_window(h, language, |label| label == search_title(language))
}

fn quick_buttons(h: &Harness, language: Language) -> Vec<Row> {
    // The visible window label is the dialog's own title, which may shorten a long sheet name.
    let title = h
        .state()
        .dialog
        .as_ref()
        .filter(|dialog| dialog.in_quick_analysis())
        .map(|dialog| dialog.title.clone())
        .unwrap_or_else(|| quick_title_text(h, language));
    buttons_in_window(h, language, |label| label == title)
}

/// The action rows currently exposed in the accessibility tree, paired with their fixed index.
/// In a narrow window the list scrolls, so only the visible rows are expected at once.
fn quick_actions(h: &Harness, language: Language) -> Vec<(usize, Row)> {
    let labels: Vec<String> = (0..5).map(|index| row_name(language, index)).collect();
    quick_buttons(h, language).into_iter().filter_map(|row| labels.iter().position(|label| label == &row.label).map(|index| (index, row))).collect()
}

/// The five fixed action rows of a full-size panel, in fixed order.
fn quick_rows(h: &Harness, language: Language) -> Vec<Row> {
    let actions = quick_actions(h, language);
    assert_eq!(
        actions.iter().map(|(index, _)| *index).collect::<Vec<_>>(),
        vec![0, 1, 2, 3, 4],
        "a full-size quick analysis panel lists the five fixed actions in order: {:?}",
        quick_buttons(h, language).iter().map(|r| r.label.as_str()).collect::<Vec<_>>()
    );
    actions.into_iter().map(|(_, row)| row).collect()
}

fn button_by_label(h: &Harness, language: Language, label: &str) -> Row {
    quick_buttons(h, language).into_iter().find(|row| row.label == label).unwrap_or_else(|| {
        panic!("the panel has a {label:?} button; buttons: {:?}", quick_buttons(h, language).iter().map(|r| r.label.as_str()).collect::<Vec<_>>())
    })
}

fn selected_count(rows: &[Row]) -> usize {
    rows.iter().filter(|row| row.selected).count()
}

fn type_quick_query(h: &mut Harness, language: Language) {
    open_search(h);
    type_text(h, quick_text(language));
}

/// Opens the quick analysis panel through the real keyboard path: search, explicit ↓ selection of
/// the Quick Analysis entry, Enter. The search window is reused and retitled. This basic check
/// makes no assumption about how many rows a narrow scrolling list exposes at once.
fn open_quick_analysis_basic(h: &mut Harness, language: Language) {
    type_quick_query(h, language);
    let rows = search_buttons(h, language);
    assert_eq!(rows.len(), 1, "the localized Quick Analysis query has one entry: {:?}", rows.iter().map(|r| r.label.as_str()).collect::<Vec<_>>());
    assert_eq!(rows[0].label, quick_text(language), "the entry is named Quick Analysis in the interface language");
    press(h, Key::ArrowDown);
    let rows = search_buttons(h, language);
    assert_eq!(selected_count(&rows), 1, "ArrowDown selects the Quick Analysis entry");
    press(h, Key::Enter);
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name.as_str()), Some("commandSearch"), "the panel reuses the command search window");
    assert!(h.state().dialog.as_ref().is_some_and(|d| d.in_quick_analysis()), "the search window shows Quick Analysis");
    let dialog = h.state().dialog.as_ref().unwrap();
    assert!(
        dialog.title.starts_with(&format!("{} · ", quick_text(language))),
        "the window title starts with the localized Quick Analysis name and separator: {:?}",
        dialog.title
    );
    assert!(dialog.quick_analysis_plan().is_some(), "the panel has a read-only plan");
    assert_eq!(h.state().dialog.as_ref().and_then(|d| d.quick_analysis_choice()), None, "the panel starts with no choice");
    let visible = quick_actions(h, language);
    assert_eq!(visible.iter().filter(|(_, row)| row.selected).count(), 0, "the panel does not preselect a visible row");
}

/// Opens the panel and checks all five fixed rows are visible in a full-size window.
fn open_quick_analysis(h: &mut Harness, language: Language) {
    open_quick_analysis_basic(h, language);
    assert_eq!(
        h.state().dialog.as_ref().map(|d| d.title.as_str()),
        Some(quick_title_text(h, language).as_str()),
        "a normal sheet keeps the full title and selection address"
    );
    let rows = quick_rows(h, language);
    for (index, row) in rows.iter().enumerate() {
        assert_eq!(row.label, row_name(language, index), "row {index} has its operation name");
    }
    assert_eq!(selected_count(&rows), 0, "the panel does not preselect a row");
}

/// Selects a row with the arrow keys only. The first Down chooses row 0 from the empty choice.
fn choose_with_keys(h: &mut Harness, language: Language, index: usize) {
    for _ in 0..=index {
        press(h, Key::ArrowDown);
    }
    let rows = quick_rows(h, language);
    assert_eq!(h.state().dialog.as_ref().and_then(|d| d.quick_analysis_choice()), Some(index), "the arrow keys choose row {index}");
    for (i, row) in rows.iter().enumerate() {
        assert_eq!(row.selected, i == index, "only row {index} is highlighted");
    }
}

fn undo_once(h: &mut Harness) {
    h.state_mut().run("edit.undo", json!({})).unwrap();
    h.run_steps(3);
}

fn active_sheet_values(h: &Harness, cells: &[&str]) -> Vec<(String, Value)> {
    let doc = h.state().session.active().expect("a document is open");
    let sheet = doc.wb.active().expect("a worksheet is active");
    cells.iter().map(|a1| ((*a1).to_string(), sheet.value(CellRef::parse(a1).expect("a valid cell address")))).collect()
}

#[derive(Clone, Debug)]
struct State {
    uid: u64,
    workbook: Arc<Workbook>,
    cells: Vec<(CellRef, Value)>,
    tables: usize,
    charts: usize,
    rules: usize,
    sparklines: Vec<cella_engine::model::Sparkline>,
    selection: Selection,
    journal: Vec<(String, Json)>,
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
        for cell in range.iter() {
            cells.push((cell, sh.value(cell)));
        }
    }
    State {
        uid: d.uid,
        workbook: d.wb.clone(),
        cells,
        tables: sh.tables.len(),
        charts: sh.charts.len(),
        rules: sh.cond_formats.len(),
        sparklines: sh.sparklines.clone(),
        selection: d.selection.clone(),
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
    assert_eq!(after.uid, before.uid, "{what}: the document changed");
    assert!(Arc::ptr_eq(&after.workbook, &before.workbook), "{what}: the workbook was replaced");
    assert_eq!(after.cells, before.cells, "{what}: a selected cell changed");
    assert_eq!(after.tables, before.tables, "{what}: the table count changed");
    assert_eq!(after.charts, before.charts, "{what}: the chart count changed");
    assert_eq!(after.rules, before.rules, "{what}: the conditional formatting rules changed");
    assert_eq!(after.sparklines, before.sparklines, "{what}: the sparklines changed");
    assert_eq!(after.selection, before.selection, "{what}: the selection changed");
    assert_eq!(after.journal, before.journal, "{what}: the command journal changed");
    assert_eq!(after.undo, before.undo, "{what}: the undo stack changed");
    assert_eq!(after.redo, before.redo, "{what}: the redo stack changed");
    assert_eq!(after.revision, before.revision, "{what}: the document revision changed");
    assert_eq!(after.dirty, before.dirty, "{what}: the dirty state changed");
    assert_eq!(after.message, before.message, "{what}: a message appeared");
}

fn assert_ran_once(h: &Harness, before: &State, id: &str, what: &str) -> State {
    let after = snapshot(h);
    assert_eq!(
        after.journal.len(),
        before.journal.len() + 1,
        "{what}: exactly one command runs: {:?}",
        after.journal.iter().skip(before.journal.len()).map(|(id, _)| id).collect::<Vec<_>>()
    );
    assert_eq!(after.journal.last().map(|(id, _)| id.as_str()), Some(id), "{what}: the journal's last command");
    assert_eq!(after.undo, before.undo + 1, "{what}: one undo step");
    assert_eq!(after.redo, 0, "{what}: redo history is cleared");
    assert!(!Arc::ptr_eq(&after.workbook, &before.workbook), "{what}: the workbook changed");
    assert!(after.revision > before.revision, "{what}: the document revision advanced");
    assert!(after.dirty, "{what}: the workbook is dirty after the edit");
    assert_eq!(after.selection, before.selection, "{what}: the selection is left as it was");
    after
}

#[derive(Clone, Debug)]
struct PaintedText {
    text: String,
    rect: Rect,
    clip: Rect,
}

fn painted_texts(h: &Harness) -> Vec<PaintedText> {
    fn walk(shape: &Shape, clip: Rect, out: &mut Vec<PaintedText>) {
        match shape {
            Shape::Text(text) => out.push(PaintedText { text: text.galley.job.text.clone(), rect: text.visual_bounding_rect(), clip }),
            Shape::Vec(shapes) => {
                for shape in shapes {
                    walk(shape, clip, out);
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

fn painted_containing(h: &Harness, needle: &str) -> Option<PaintedText> {
    painted_texts(h).into_iter().find(|text| text.text.contains(needle))
}

fn assert_text_unclipped(h: &Harness, needle: &str, what: &str) -> PaintedText {
    let text = painted_containing(h, needle).unwrap_or_else(|| panic!("{what}: {needle:?} is painted"));
    assert!(
        text.clip.expand(0.75).contains_rect(text.rect),
        "{what}: {needle:?} is not cut off by its clip rect: {:?} in {:?}",
        text.rect,
        text.clip
    );
    text
}

/// Finds painted text inside `area` (by its centre), using exact or substring matching. Rows can
/// repeat the same address as the window title, so row assertions stay inside the row's bounds.
fn assert_area_text(h: &Harness, needle: &str, exact: bool, area: Rect, what: &str) -> PaintedText {
    let text = painted_texts(h)
        .into_iter()
        .find(|text| {
            let matches = if exact { text.text == needle } else { text.text.contains(needle) };
            matches && area.expand(1.0).contains(text.rect.center())
        })
        .unwrap_or_else(|| panic!("{what}: {needle:?} is painted inside {area:?}"));
    assert!(
        text.clip.expand(0.75).contains_rect(text.rect),
        "{what}: {needle:?} is not cut off by its clip rect: {:?} in {:?}",
        text.rect,
        text.clip
    );
    text
}

/// Bounds of every painted rectangle with a fill, including rectangles nested in a shape list.
fn filled_rects(h: &Harness) -> Vec<Rect> {
    fn walk(shape: &Shape, out: &mut Vec<Rect>) {
        match shape {
            Shape::Rect(rect) if rect.fill != egui::Color32::TRANSPARENT => out.push(rect.rect),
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

/// Bounds of untextured mesh shapes: egui paints a scroll area's fade gradients as these.
fn gradient_mesh_rects(h: &Harness) -> Vec<Rect> {
    fn walk(shape: &Shape, out: &mut Vec<Rect>) {
        match shape {
            Shape::Mesh(mesh) if mesh.texture_id == egui::TextureId::default() => {
                if let Some(first) = mesh.vertices.first() {
                    let mut bounds = Rect::from_min_max(first.pos, first.pos);
                    for vertex in mesh.vertices.iter().skip(1) {
                        bounds = bounds.union(Rect::from_min_max(vertex.pos, vertex.pos));
                    }
                    out.push(bounds);
                }
            }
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

/// The fixed, solid vertical scroll-bar rectangles inside `window`: 5 px wide, right of centre.
fn solid_scroll_bars(h: &Harness, window: Rect) -> Vec<Rect> {
    filled_rects(h)
        .into_iter()
        .filter(|rect| {
            window.contains_rect(*rect) && (rect.width() - 5.0).abs() <= 0.75 && rect.height() > 12.0 && rect.center().x > window.center().x
        })
        .collect()
}

fn close_button_rect(h: &Harness, title: &str, language: Language) -> Rect {
    h.query_all_by(|n| n.role() == Role::Window && n.label().as_deref() == Some(title))
        .next()
        .unwrap_or_else(|| panic!("window {title:?} is in the accessibility tree"))
        .children_recursive()
        .find(|n| {
            let node = n.accesskit_node();
            node.role() == Role::Button && node.label().as_deref() == Some(language.tr("Close"))
        })
        .expect("the title-bar close button")
        .rect()
}

#[test]
fn the_search_entry_is_appended_after_existing_hits_and_non_exact_search_needs_an_explicit_choice() {
    for (language, query) in [(Language::En, "analysis"), (Language::Zh, "分析")] {
        let mut h = harness_with(mixed_session(), language, vec2(1200.0, 800.0), 100);
        open_search(&mut h);
        type_text(&mut h, query);
        let rows = search_buttons(&h, language);
        assert!(
            rows.len() >= 2,
            "{language:?}: {query:?} also matches the ordinary catalogue: {:?}",
            rows.iter().map(|r| r.label.as_str()).collect::<Vec<_>>()
        );
        assert_eq!(
            rows.last().map(|r| r.label.as_str()),
            Some(quick_text(language)),
            "{language:?}: the Quick Analysis entry is appended at the end"
        );
        assert_eq!(selected_count(&rows), 0, "{language:?}: the appended entry is not preselected");
        let before = snapshot(&h);
        press(&mut h, Key::Enter);
        assert_eq!(
            h.state().dialog.as_ref().map(|d| h.state().ui.language.tr(&d.title)),
            Some(search_title(language)),
            "{language:?}: Enter on a non-exact query does not run a result"
        );
        assert!(
            !h.state().dialog.as_ref().is_some_and(|d| d.in_quick_analysis()),
            "{language:?}: Enter on a non-exact query does not open Quick Analysis"
        );
        assert_unchanged(&h, &before, "Enter on a non-exact search");

        let entry = rows.last().expect("the appended entry").rect;
        click_at(&mut h, entry.center());
        assert!(h.state().dialog.as_ref().is_some_and(|d| d.in_quick_analysis()), "{language:?}: clicking the appended entry opens Quick Analysis");
        assert_eq!(h.state().dialog.as_ref().map(|d| d.name.as_str()), Some("commandSearch"), "{language:?}: the panel reuses the search window");
        assert_eq!(
            h.state().dialog.as_ref().and_then(|d| d.quick_analysis_choice()),
            None,
            "{language:?}: opening through the entry selects no action"
        );
        assert_unchanged(&h, &before, "opening Quick Analysis from the search entry");
    }
}

#[test]
fn the_panel_has_no_default_choice_navigation_only_selects_and_enter_requires_a_usable_choice() {
    for language in [Language::En, Language::Zh] {
        let mut h = harness_with(mixed_session(), language, vec2(1200.0, 800.0), 100);
        open_quick_analysis(&mut h, language);
        let before = snapshot(&h);
        let run = language.tr("Run");
        let cancel = language.tr("Cancel");
        assert!(button_by_label(&h, language, run).disabled, "{language:?}: Run is disabled while no row is chosen");
        assert!(!button_by_label(&h, language, cancel).disabled, "{language:?}: Cancel is always available");

        press(&mut h, Key::Enter);
        assert!(h.state().dialog.as_ref().is_some_and(|d| d.in_quick_analysis()), "{language:?}: Enter with no choice keeps the panel open");
        assert_eq!(
            h.state().dialog.as_ref().and_then(|d| d.quick_analysis_choice()),
            None,
            "{language:?}: Enter with no choice does not choose a row"
        );
        assert_eq!(selected_count(&quick_rows(&h, language)), 0, "{language:?}: no row is highlighted by default");
        assert_unchanged(&h, &before, "Enter with no choice");
        assert!(button_by_label(&h, language, run).disabled, "{language:?}: Run stays disabled until a row is chosen");

        press(&mut h, Key::ArrowDown);
        assert_eq!(h.state().dialog.as_ref().and_then(|d| d.quick_analysis_choice()), Some(SUM_ROW), "{language:?}: Down chooses the first row");
        assert!(quick_rows(&h, language)[SUM_ROW].selected, "{language:?}: the first row is highlighted");
        assert!(!button_by_label(&h, language, run).disabled, "{language:?}: Run is enabled for the usable Sum row");
        assert_unchanged(&h, &before, "ArrowDown highlights");

        press(&mut h, Key::End);
        // The mixed two-column fixture lists the pivot row last (the
        // sparkline row is absent there), so End lands on display index 5.
        assert_eq!(h.state().dialog.as_ref().and_then(|d| d.quick_analysis_choice()), Some(5), "{language:?}: End chooses the last row");
        assert!(pivot_rows(&h, language)[0].selected, "{language:?}: End highlights the pivot row");
        press(&mut h, Key::Home);
        assert_eq!(h.state().dialog.as_ref().and_then(|d| d.quick_analysis_choice()), Some(SUM_ROW), "{language:?}: Home chooses the first row");
        press(&mut h, Key::ArrowDown);
        assert_eq!(
            h.state().dialog.as_ref().and_then(|d| d.quick_analysis_choice()),
            Some(AVERAGE_ROW),
            "{language:?}: Down moves to Average, directly after Sum"
        );
        press(&mut h, Key::ArrowDown);
        assert_eq!(h.state().dialog.as_ref().and_then(|d| d.quick_analysis_choice()), Some(CF_ROW), "{language:?}: Down moves one more row");
        press(&mut h, Key::ArrowUp);
        assert_eq!(h.state().dialog.as_ref().and_then(|d| d.quick_analysis_choice()), Some(AVERAGE_ROW), "{language:?}: Up moves back to Average");
        press(&mut h, Key::ArrowUp);
        assert_eq!(h.state().dialog.as_ref().and_then(|d| d.quick_analysis_choice()), Some(SUM_ROW), "{language:?}: Up moves back to Sum");

        let rows = quick_rows(&h, language);
        for row in &rows {
            hover_at(&mut h, row.rect.center());
            assert_unchanged(&h, &before, "hovering a row");
        }
        click_at(&mut h, rows[TABLE_ROW].rect.center());
        assert_eq!(h.state().dialog.as_ref().and_then(|d| d.quick_analysis_choice()), Some(TABLE_ROW), "{language:?}: clicking a row selects it");
        assert!(quick_rows(&h, language)[TABLE_ROW].selected, "{language:?}: the clicked row is highlighted");
        assert_unchanged(&h, &before, "clicking a row only selects");
    }
}

#[test]
fn the_public_plan_targets_and_reasons_match_what_the_rows_show() {
    for language in [Language::En, Language::Zh] {
        // All four usable.
        let mut h = harness_with(mixed_session(), language, vec2(1200.0, 800.0), 100);
        open_quick_analysis(&mut h, language);
        let plan = current_plan(&h);
        let rows = quick_rows(&h, language);
        // (display, logic) pairs: plan[] is logic order, rows[] is display order.
        for (display, logic) in [(SUM_ROW, 0), (CF_ROW, 1), (TABLE_ROW, 2), (CHART_ROW, 3)] {
            let (target, reason) = &plan[logic];
            assert!(!target.is_empty(), "{language:?}: row {display} states its target range");
            assert_eq!(*reason, None, "{language:?}: usable row {display} has no disabled reason");
            let description =
                rows[display].description.as_deref().unwrap_or_else(|| panic!("{language:?}: row {display} has an accessible description"));
            assert!(description.contains(target.as_str()), "{language:?}: row {display}'s description names its target {target:?}: {description:?}");
        }
        // The Average row (display 1) is disabled on this fixture: its text column has no numbers.
        let average_description = rows[AVERAGE_ROW].description.as_deref().expect("the Average row has an accessible description");
        assert!(average_description.contains("A5:B5"), "{language:?}: the Average row names its SUMMARY target: {average_description:?}");
        assert!(
            average_description.contains(language.tr("A column in the selection has no numbers.")),
            "{language:?}: the Average row shows its reason: {average_description:?}"
        );
        let sum_copy = match language {
            Language::En => SUM_EFFECT_NEW,
            Language::Zh => SUM_EFFECT_NEW_ZH,
        };
        let sum_description = rows[SUM_ROW].description.as_deref().expect("the Sum row has a description");
        assert!(sum_description.contains(sum_copy), "{language:?}: the Sum row uses the new effect copy: {sum_description:?}");
        for row in &rows {
            let description = row.description.as_deref().unwrap_or_default();
            assert!(!description.contains(SUM_EFFECT_OLD), "{language:?}: the old Sum effect copy is gone: {description:?}");
            assert!(!description.contains(SUM_EFFECT_OLD_ZH), "{language:?}: the old Chinese Sum effect copy is gone: {description:?}");
        }
        let painted = painted_texts(&h);
        assert!(painted.iter().any(|text| text.text.contains(sum_copy)), "{language:?}: the Sum row paints the new effect copy {sum_copy:?}");
        assert!(
            painted.iter().all(|text| !text.text.contains(SUM_EFFECT_OLD) && !text.text.contains(SUM_EFFECT_OLD_ZH)),
            "{language:?}: no painted text keeps the old Sum effect copy"
        );

        // No numbers: Sum and Chart are disabled, with their reason on the row.
        let mut h = harness_with(text_only_session(), language, vec2(1200.0, 800.0), 100);
        open_quick_analysis(&mut h, language);
        let plan = current_plan(&h);
        let rows = quick_rows(&h, language);
        for (display, logic) in [(SUM_ROW, 0), (CHART_ROW, 3)] {
            let (target, reason) = &plan[logic];
            let reason = reason.unwrap_or_else(|| panic!("{language:?}: row {display} has a disabled reason without numbers"));
            assert!(!reason.trim().is_empty(), "{language:?}: row {display}'s reason is readable");
            let shown = language.tr(reason);
            let description =
                rows[display].description.as_deref().unwrap_or_else(|| panic!("{language:?}: disabled row {display} has an accessible description"));
            assert!(description.contains(shown), "{language:?}: row {display} shows its translated reason {shown:?}: {description:?}");
            assert!(description.contains(target.as_str()), "{language:?}: disabled row {display} still names its target");
        }
        for (display, logic) in [(CF_ROW, 1), (TABLE_ROW, 2)] {
            assert_eq!(plan[logic].1, None, "{language:?}: row {display} still applies to text");
            assert!(
                rows[display].description.as_deref().is_some_and(|description| !description.contains(language.tr("no numbers"))),
                "{language:?}: row {display} is not blocked by the numeric reasons"
            );
        }

        // Numbers without a plain-text header: Table would shift rows down, so it is disabled.
        let mut h = harness_with(numeric_header_session(), language, vec2(1200.0, 800.0), 100);
        open_quick_analysis(&mut h, language);
        let plan = current_plan(&h);
        let rows = quick_rows(&h, language);
        let reason = plan[2].1.unwrap_or_else(|| panic!("{language:?}: Table is disabled without a plain-text header"));
        let shown = language.tr(reason);
        assert!(
            rows[TABLE_ROW].description.as_deref().is_some_and(|description| description.contains(shown)),
            "{language:?}: Table shows its disabled reason {shown:?}: {:?}",
            rows[TABLE_ROW].description
        );
        assert_eq!(plan[0].1, None, "{language:?}: Sum applies to the numeric block");
        assert_eq!(plan[3].1, None, "{language:?}: Chart applies to the numeric block");

        // A repeated header would be renamed by the table command, so Table is disabled.
        let mut h = harness_with(duplicate_header_session(), language, vec2(1200.0, 800.0), 100);
        open_quick_analysis(&mut h, language);
        let before = snapshot(&h);
        let plan = current_plan(&h);
        assert_eq!(plan[2].1, Some("Table headers must be unique."), "{language:?}: Table explains the repeated header");
        let rows = quick_rows(&h, language);
        assert!(
            rows[TABLE_ROW].description.as_deref().is_some_and(|description| description.contains(language.tr("Table headers must be unique."))),
            "{language:?}: Table shows its unique-header reason: {:?}",
            rows[TABLE_ROW].description
        );
        choose_with_keys(&mut h, language, TABLE_ROW);
        press(&mut h, Key::Enter);
        assert!(
            h.state().dialog.as_ref().is_some_and(|d| d.in_quick_analysis()),
            "{language:?}: Enter on the disabled Table row keeps the panel open"
        );
        assert_unchanged(&h, &before, "Table disabled for repeated headers");
    }
}

#[test]
fn a_disabled_row_can_be_selected_shows_its_reason_and_never_runs() {
    for language in [Language::En, Language::Zh] {
        let mut h = harness_with(text_only_session(), language, vec2(1200.0, 800.0), 100);
        open_quick_analysis(&mut h, language);
        let before = snapshot(&h);
        let run = language.tr("Run");
        assert!(button_by_label(&h, language, run).disabled, "{language:?}: Run is disabled before a row is chosen");
        press(&mut h, Key::ArrowDown);
        assert_eq!(
            h.state().dialog.as_ref().and_then(|d| d.quick_analysis_choice()),
            Some(SUM_ROW),
            "{language:?}: a disabled row can still be highlighted"
        );
        assert!(quick_rows(&h, language)[SUM_ROW].selected, "{language:?}: the disabled row is highlighted");
        press(&mut h, Key::Enter);
        assert!(h.state().dialog.as_ref().is_some_and(|d| d.in_quick_analysis()), "{language:?}: Enter on a disabled row keeps the panel open");
        assert_unchanged(&h, &before, "Enter on a disabled row");

        // Run must not execute a disabled row either (whether it is disabled or refuses the click).
        if !button_by_label(&h, language, run).disabled {
            let run_rect = button_by_label(&h, language, run).rect;
            click_at(&mut h, run_rect.center());
            assert_unchanged(&h, &before, "Run on a disabled row");
            assert!(h.state().dialog.as_ref().is_some_and(|d| d.in_quick_analysis()), "{language:?}: Run on a disabled row keeps the panel open");
        }

        // The last row (Chart) is disabled too; Down keeps the choice on it.
        press(&mut h, Key::End);
        assert_eq!(
            h.state().dialog.as_ref().and_then(|d| d.quick_analysis_choice()),
            Some(CHART_ROW),
            "{language:?}: End highlights the disabled Chart row"
        );
        press(&mut h, Key::Enter);
        assert!(
            h.state().dialog.as_ref().is_some_and(|d| d.in_quick_analysis()),
            "{language:?}: Enter on the disabled Chart row keeps the panel open"
        );
        assert_unchanged(&h, &before, "Enter on the disabled Chart row");
    }
}

#[test]
fn sum_confirm_runs_once_and_one_undo_restores_the_sheet() {
    for language in [Language::En, Language::Zh] {
        let mut h = harness_with(mixed_session(), language, vec2(1200.0, 800.0), 100);
        open_quick_analysis(&mut h, language);
        choose_with_keys(&mut h, language, SUM_ROW);
        let before = snapshot(&h);
        assert!(!before.dirty, "{language:?}: the fixture starts clean");
        press(&mut h, Key::Enter);
        assert!(h.state().dialog.is_none(), "{language:?}: a confirmed Sum closes the panel");
        let after = assert_ran_once(&h, &before, "formulas.autoSum", "Sum confirm");
        assert_eq!(after.tables, before.tables, "{language:?}: Sum adds no table");
        assert_eq!(after.charts, before.charts, "{language:?}: Sum adds no chart");
        assert_eq!(after.rules, before.rules, "{language:?}: Sum adds no rule");
        // A1:B4 ends with a non-empty row, so AutoSum writes the totals in row 5 under each column.
        let values = active_sheet_values(&h, &["A5", "B5"]);
        let b5 = values.iter().find(|(a1, _)| a1 == "B5").map(|(_, v)| v.clone()).expect("B5 exists");
        assert_eq!(b5, Value::Number(60.0), "{language:?}: B5 sums B1:B4 (the header is text and ignored): {values:?}");
        let sheet = h.state().session.active().unwrap().wb.active().unwrap();
        let a5 = CellRef::parse("A5").unwrap();
        assert!(
            sheet.cell(a5).and_then(|c| c.formula).is_some_and(|f| f.text_at(a5).is_some_and(|t| t.contains("SUM(A1:A4)"))),
            "{language:?}: A5 carries =SUM(A1:A4)"
        );
        undo_once(&mut h);
        assert_eq!(
            active_sheet_values(&h, &["A5", "B5"]),
            vec![("A5".to_string(), Value::Empty), ("B5".to_string(), Value::Empty)],
            "{language:?}: one undo clears the totals"
        );
        let s = &h.state().session;
        assert_eq!(s.active().unwrap().undo.len(), before.undo, "{language:?}: the undo stack is back where it started");
        assert!(!s.active().unwrap().is_dirty(), "{language:?}: undoing the only edit returns to the clean fixture");
        assert_eq!(s.active().unwrap().selection, before.selection, "{language:?}: undo restores the same selection");
        h.state_mut().run("edit.redo", json!({})).unwrap();
        h.run_steps(3);
        assert_eq!(active_sheet_values(&h, &["B5"]), vec![("B5".to_string(), Value::Number(60.0))], "{language:?}: redo restores the totals");
        assert_eq!(h.state().session.active().unwrap().selection, before.selection, "{language:?}: redo keeps the selection");
    }
}

struct FormulaFocus {
    label: String,
    click_focused: bool,
    diagnostic: String,
}

/// Focuses the New Formatting Rule formula field by pointer click and records what egui's focus
/// and accessibility state actually were. A missing focus is a product-level input failure; this
/// helper never falls back to an accessibility focus action.
fn focus_rule_formula_field(h: &mut Harness, language: Language) -> FormulaFocus {
    let full = language.tr("Format values where this formula is true:");
    // The visible label carries the colon; the TextInput's accessible name does not.
    let label = full.trim_end_matches([':', '：']).to_string();
    let mut last = None;
    for _ in 0..12 {
        let rect = h.get_by_role_and_label(Role::TextInput, &label).rect();
        if last == Some(rect) {
            break;
        }
        last = Some(rect);
        h.run_steps(1);
    }
    let (rect, disabled, auto_focused) = {
        let field = h.get_by_role_and_label(Role::TextInput, &label);
        (field.rect(), field.accesskit_node().is_disabled(), field.is_focused())
    };
    let dialog = dialog_rect(h, "cfQuick");
    let screen = h.ctx.content_rect();
    let focused_before = h.ctx.memory(|m| m.focused());
    let before_rect = focused_before.and_then(|id| h.ctx.read_response(id).map(|r| r.rect));
    h.get_by_role_and_label(Role::TextInput, &label).click();
    h.run_steps(2);
    let click_focused = h.get_by_role_and_label(Role::TextInput, &label).is_focused();
    let focused_after_click = h.ctx.memory(|m| m.focused());
    let after_click_rect = focused_after_click.and_then(|id| h.ctx.read_response(id).map(|r| r.rect));
    let diagnostic = format!(
        "field_rect={rect:?} center={:?} disabled={disabled} auto_focused={auto_focused} in_dialog={} in_screen={} dialog={dialog:?} screen={screen:?} focused_before={focused_before:?} before_rect={before_rect:?} focused_after_click={focused_after_click:?} after_click_rect={after_click_rect:?} click_focused={click_focused}",
        rect.center(),
        dialog.contains_rect(rect),
        screen.contains_rect(rect)
    );
    FormulaFocus { label, click_focused, diagnostic }
}

/// Opens New Formatting Rule the original way: command search → Conditional Formatting → Enter.
fn open_cf_quick_from_normal_search(h: &mut Harness, language: Language) {
    open_search(h);
    type_text(h, language.tr("Conditional Formatting"));
    press(h, Key::Enter);
    assert_eq!(
        h.state().dialog.as_ref().map(|d| d.name.as_str()),
        Some("cfQuick"),
        "{language:?}: the normal command search opens New Formatting Rule"
    );
}

#[test]
fn the_normal_search_route_focuses_the_rule_formula_field_by_mouse() {
    for language in [Language::En, Language::Zh] {
        let mut h = harness_with(mixed_session(), language, vec2(1200.0, 800.0), 100);
        open_cf_quick_from_normal_search(&mut h, language);
        h.run_steps(4);
        let field = focus_rule_formula_field(&mut h, language);
        assert!(field.click_focused, "{language:?}: a pointer click focuses the rule formula field from ordinary search; {}", field.diagnostic);
    }
}

#[test]
fn conditional_format_opens_the_existing_rule_dialog_and_ok_applies_once() {
    for language in [Language::En, Language::Zh] {
        let mut h = harness_with(mixed_session(), language, vec2(1200.0, 800.0), 100);
        open_quick_analysis(&mut h, language);
        choose_with_keys(&mut h, language, CF_ROW);
        let before = snapshot(&h);
        press(&mut h, Key::Enter);
        assert_eq!(
            h.state().dialog.as_ref().map(|d| d.name.as_str()),
            Some("cfQuick"),
            "{language:?}: Conditional Formatting opens the existing New Formatting Rule dialog"
        );
        assert_eq!(
            h.state().dialog.as_ref().map(|d| d.command),
            Some(Some("home.conditionalFormat")),
            "{language:?}: the dialog runs the real command"
        );
        assert_unchanged(&h, &before, "opening the conditional formatting dialog from Quick Analysis");
        // Let the freshly opened form finish its sizing pass before pointer input.
        h.run_steps(4);
        {
            let dialog = h.state().dialog.as_ref().unwrap();
            assert_eq!(dialog.values.get("type"), Some(&json!("expression")), "{language:?}: New Rule opens on the expression form");
            assert_eq!(dialog.values.get("preset"), Some(&json!("lightRedFillDarkRedText")), "{language:?}: the default preset is Home's");
            assert_eq!(dialog.values.get("period"), Some(&json!("today")), "{language:?}: the period default is Home's");
            assert_eq!(dialog.values.get("operator"), Some(&Json::Null), "{language:?}: the operator default is Home's");
        }
        let field = focus_rule_formula_field(&mut h, language);
        assert!(field.click_focused, "{language:?}: a pointer click focuses the rule formula field; {}", field.diagnostic);
        type_text(&mut h, "=B2>0");
        assert_eq!(
            h.state().dialog.as_ref().and_then(|d| d.values.get("formula")),
            Some(&json!("=B2>0")),
            "{language:?}: typing fills the rule formula field; {}",
            field.diagnostic
        );
        assert_eq!(
            h.get_by_role_and_label(Role::TextInput, &field.label).value().as_deref(),
            Some("=B2>0"),
            "{language:?}: the rule formula input shows the typed value; {}",
            field.diagnostic
        );
        assert_unchanged(&h, &before, "typing the rule formula");
        h.get_by_role_and_label(Role::Button, language.tr("OK")).click();
        h.run_steps(4);
        assert!(
            h.state().dialog.is_none(),
            "{language:?}: OK closes New Formatting Rule; dialog={:?}, values={:?}, message={:?}; {}",
            h.state().dialog.as_ref().map(|d| d.name.as_str()),
            h.state().dialog.as_ref().map(|d| d.values.clone()),
            h.state().message,
            field.diagnostic
        );
        let after = assert_ran_once(&h, &before, "home.conditionalFormat", "Conditional Formatting OK");
        assert_eq!(after.rules, before.rules + 1, "{language:?}: exactly one rule is added");
        let rules_after_confirm = h.state().session.active().unwrap().wb.active().unwrap().cond_formats.clone();
        assert_eq!(after.cells, before.cells, "{language:?}: conditional formatting changes no cell values");
        undo_once(&mut h);
        let sheet = h.state().session.active().unwrap().wb.active().unwrap();
        assert_eq!(sheet.cond_formats.len(), before.rules, "{language:?}: one undo removes the rule");
        assert_eq!(h.state().session.active().unwrap().undo.len(), before.undo, "{language:?}: the undo stack is back where it started");
        assert!(!h.state().session.active().unwrap().is_dirty(), "{language:?}: undoing the only edit returns to the clean fixture");
        h.state_mut().run("edit.redo", json!({})).unwrap();
        h.run_steps(3);
        let sheet = h.state().session.active().unwrap().wb.active().unwrap();
        assert_eq!(sheet.cond_formats.len(), before.rules + 1, "{language:?}: redo brings the rule back");
        assert_eq!(sheet.cond_formats, rules_after_confirm, "{language:?}: redo restores the identical rule, not just a rule");
        assert_eq!(h.state().session.active().unwrap().selection, before.selection, "{language:?}: redo keeps the selection");
    }
}

#[test]
fn table_confirm_creates_a_table_without_shifting_the_clean_header_row() {
    for language in [Language::En, Language::Zh] {
        let mut h = harness_with(mixed_session(), language, vec2(1200.0, 800.0), 100);
        open_quick_analysis(&mut h, language);
        choose_with_keys(&mut h, language, TABLE_ROW);
        let before = snapshot(&h);
        press(&mut h, Key::Enter);
        assert!(h.state().dialog.is_none(), "{language:?}: a confirmed Table closes the panel");
        let after = assert_ran_once(&h, &before, "insert.table", "Table confirm");
        assert_eq!(after.tables, before.tables + 1, "{language:?}: one table is created");
        assert_eq!(after.charts, before.charts, "{language:?}: Table adds no chart");
        assert_eq!(after.rules, before.rules, "{language:?}: Table adds no rule");
        let sheet = h.state().session.active().unwrap().wb.active().unwrap();
        assert_eq!(sheet.tables.len(), 1);
        assert_eq!(sheet.tables[0].range.a1(), "A1:B4", "{language:?}: the table covers the selection, no header row was inserted above it");
        assert_eq!(sheet.value(CellRef::parse("A1").unwrap()), Value::Text(Arc::from("Region")), "{language:?}: A1 keeps its header text");
        assert_eq!(sheet.value(CellRef::parse("B1").unwrap()), Value::Text(Arc::from("Sales")), "{language:?}: B1 keeps its header text");
        assert_eq!(sheet.value(CellRef::parse("B4").unwrap()), Value::Number(30.0), "{language:?}: the last row stays on row 4, not shifted down");
        let tables_after_confirm = h.state().session.active().unwrap().wb.active().unwrap().tables.clone();
        undo_once(&mut h);
        let sheet = h.state().session.active().unwrap().wb.active().unwrap();
        assert!(sheet.tables.is_empty(), "{language:?}: one undo removes the table");
        assert_eq!(
            sheet.value(CellRef::parse("A1").unwrap()),
            Value::Text(Arc::from("Region")),
            "{language:?}: one undo keeps the header row in place"
        );
        assert_eq!(sheet.value(CellRef::parse("B4").unwrap()), Value::Number(30.0), "{language:?}: one undo keeps the original row positions");
        assert_eq!(h.state().session.active().unwrap().undo.len(), before.undo, "{language:?}: the undo stack is back where it started");
        assert!(!h.state().session.active().unwrap().is_dirty(), "{language:?}: undoing the only edit returns to the clean fixture");
        h.state_mut().run("edit.redo", json!({})).unwrap();
        h.run_steps(3);
        let sheet = h.state().session.active().unwrap().wb.active().unwrap();
        assert_eq!(sheet.tables.len(), 1, "{language:?}: redo brings the table back");
        assert_eq!(sheet.tables, tables_after_confirm, "{language:?}: redo restores the identical table, not just a table");
        assert_eq!(h.state().session.active().unwrap().selection, before.selection, "{language:?}: redo keeps the selection");
    }
}

#[test]
fn chart_confirm_inserts_the_default_column_chart_without_changing_the_selection() {
    for language in [Language::En, Language::Zh] {
        let mut h = harness_with(mixed_session(), language, vec2(1200.0, 800.0), 100);
        open_quick_analysis(&mut h, language);
        choose_with_keys(&mut h, language, CHART_ROW);
        let before = snapshot(&h);
        press(&mut h, Key::Enter);
        assert!(h.state().dialog.is_none(), "{language:?}: a confirmed Chart closes the panel");
        let after = assert_ran_once(&h, &before, "insert.chart", "Chart confirm");
        assert_eq!(after.charts, before.charts + 1, "{language:?}: one chart is inserted");
        assert_eq!(after.tables, before.tables, "{language:?}: Chart adds no table");
        assert_eq!(after.rules, before.rules, "{language:?}: Chart adds no rule");
        let sheet = h.state().session.active().unwrap().wb.active().unwrap();
        let chart = &sheet.charts[0];
        assert_eq!(chart.kind, ChartKind::ColumnClustered, "{language:?}: the default chart is a clustered column chart");
        assert_eq!(chart.series.len(), 1, "{language:?}: the chart plots the numeric Sales column");
        assert_eq!(chart.series[0].values, "Sheet1!$B$2:$B$4", "{language:?}: the chart's values are the selected numeric cells below the header");
        let charts_after_confirm = h.state().session.active().unwrap().wb.active().unwrap().charts.clone();
        assert_eq!(chart.series[0].categories.as_deref(), Some("Sheet1!$A$2:$A$4"), "{language:?}: the chart's categories are the selected labels");
        undo_once(&mut h);
        let sheet = h.state().session.active().unwrap().wb.active().unwrap();
        assert!(sheet.charts.is_empty(), "{language:?}: one undo removes the chart");
        assert_eq!(h.state().session.active().unwrap().undo.len(), before.undo, "{language:?}: the undo stack is back where it started");
        assert!(!h.state().session.active().unwrap().is_dirty(), "{language:?}: undoing the only edit returns to the clean fixture");
        h.state_mut().run("edit.redo", json!({})).unwrap();
        h.run_steps(3);
        let sheet = h.state().session.active().unwrap().wb.active().unwrap();
        assert_eq!(sheet.charts.len(), before.charts + 1, "{language:?}: redo brings the chart back");
        assert_eq!(sheet.charts, charts_after_confirm, "{language:?}: redo restores the identical chart, not just a chart");
        assert_eq!(h.state().session.active().unwrap().selection, before.selection, "{language:?}: redo keeps the selection");
    }
}

#[test]
fn click_or_arrow_selection_with_enter_or_the_run_button_executes_exactly_once() {
    for language in [Language::En, Language::Zh] {
        // Click the Table row, click Run.
        let mut h = harness_with(mixed_session(), language, vec2(1200.0, 800.0), 100);
        open_quick_analysis(&mut h, language);
        let row = quick_rows(&h, language)[TABLE_ROW].rect;
        click_at(&mut h, row.center());
        assert_eq!(
            h.state().dialog.as_ref().and_then(|d| d.quick_analysis_choice()),
            Some(TABLE_ROW),
            "{language:?}: clicking the Table row selects it"
        );
        let before = snapshot(&h);
        let run = button_by_label(&h, language, language.tr("Run"));
        assert!(!run.disabled, "{language:?}: Run is enabled for the usable Table row");
        click_at(&mut h, run.rect.center());
        assert!(h.state().dialog.is_none(), "{language:?}: clicking Run closes the panel");
        let after = assert_ran_once(&h, &before, "insert.table", "Run button");
        assert_eq!(after.tables, before.tables + 1, "{language:?}: Run executes the selected row once");
        undo_once(&mut h);
        assert!(
            h.state().session.active().unwrap().wb.active().unwrap().tables.is_empty(),
            "{language:?}: one undo removes the table created by Run"
        );

        // Click the Sum row, press Enter.
        let mut h = harness_with(mixed_session(), language, vec2(1200.0, 800.0), 100);
        open_quick_analysis(&mut h, language);
        let row = quick_rows(&h, language)[SUM_ROW].rect;
        click_at(&mut h, row.center());
        assert_eq!(h.state().dialog.as_ref().and_then(|d| d.quick_analysis_choice()), Some(SUM_ROW), "{language:?}: clicking the Sum row selects it");
        let before = snapshot(&h);
        press(&mut h, Key::Enter);
        assert!(h.state().dialog.is_none(), "{language:?}: Enter confirms the clicked Sum row");
        assert_ran_once(&h, &before, "formulas.autoSum", "clicked row + Enter");

        // Arrow to the Table row, click Run.
        let mut h = harness_with(mixed_session(), language, vec2(1200.0, 800.0), 100);
        open_quick_analysis(&mut h, language);
        choose_with_keys(&mut h, language, TABLE_ROW);
        let before = snapshot(&h);
        let run = button_by_label(&h, language, language.tr("Run"));
        click_at(&mut h, run.rect.center());
        assert!(h.state().dialog.is_none(), "{language:?}: Run closes the panel after the arrow choice");
        assert_ran_once(&h, &before, "insert.table", "arrow choice + Run");
    }
}

#[test]
fn escape_cancel_and_the_title_bar_close_return_to_the_grid_without_running() {
    for language in [Language::En, Language::Zh] {
        // Escape.
        let mut h = harness_with(mixed_session(), language, vec2(1200.0, 800.0), 100);
        open_quick_analysis(&mut h, language);
        choose_with_keys(&mut h, language, SUM_ROW);
        let before = snapshot(&h);
        press(&mut h, Key::Escape);
        assert!(h.state().dialog.is_none(), "{language:?}: Escape closes the whole panel");
        assert_unchanged(&h, &before, "Escape from the panel");
        assert_focus_on_grid(&h, "Escape from the panel");

        // Cancel button.
        let mut h = harness_with(mixed_session(), language, vec2(1200.0, 800.0), 100);
        open_quick_analysis(&mut h, language);
        choose_with_keys(&mut h, language, TABLE_ROW);
        let before = snapshot(&h);
        let cancel = button_by_label(&h, language, language.tr("Cancel"));
        click_at(&mut h, cancel.rect.center());
        assert!(h.state().dialog.is_none(), "{language:?}: Cancel closes the whole panel");
        assert_unchanged(&h, &before, "Cancel from the panel");
        assert_focus_on_grid(&h, "Cancel from the panel");

        // Title-bar close button.
        let mut h = harness_with(mixed_session(), language, vec2(1200.0, 800.0), 100);
        open_quick_analysis(&mut h, language);
        choose_with_keys(&mut h, language, CHART_ROW);
        let before = snapshot(&h);
        let title = quick_title_text(&h, language);
        let close = h
            .query_all_by(|n| n.role() == Role::Window && n.label().as_deref() == Some(title.as_str()))
            .next()
            .expect("the Quick Analysis window")
            .children_recursive()
            .find(|n| {
                let node = n.accesskit_node();
                node.role() == Role::Button && node.label().as_deref() == Some(language.tr("Close"))
            })
            .expect("the title-bar close button")
            .rect();
        click_at(&mut h, close.center());
        assert!(h.state().dialog.is_none(), "{language:?}: the title-bar X closes the whole panel");
        assert_unchanged(&h, &before, "title-bar X from the panel");
        assert_focus_on_grid(&h, "title-bar X from the panel");
    }
}

#[test]
fn tab_moves_focus_inside_the_panel_without_choosing_or_running() {
    for language in [Language::En, Language::Zh] {
        let mut h = harness_with(mixed_session(), language, vec2(1200.0, 800.0), 100);
        open_quick_analysis(&mut h, language);
        let dialog = dialog_rect(&h, "commandSearch");
        let before = snapshot(&h);
        let mut focus_rects = Vec::new();
        for _ in 0..4 {
            press(&mut h, Key::Tab);
            let rect = focused_rect(&h).unwrap_or_else(|| panic!("{language:?}: Tab places keyboard focus inside the panel"));
            assert!(dialog.contains(rect.center()), "{language:?}: Tab focus stays inside the panel: {rect:?} in {dialog:?}");
            focus_rects.push(rect);
            assert!(h.state().dialog.as_ref().is_some_and(|d| d.in_quick_analysis()), "{language:?}: Tab does not close the panel");
            assert_eq!(h.state().dialog.as_ref().and_then(|d| d.quick_analysis_choice()), None, "{language:?}: Tab does not choose a row");
            assert_unchanged(&h, &before, "Tab inside the panel");
        }
        assert!(focus_rects.iter().any(|rect| *rect != focus_rects[0]), "{language:?}: Tab moves keyboard focus between panel controls");
        press_modifiers(&mut h, Modifiers::SHIFT, Key::Tab);
        let rect = focused_rect(&h).unwrap_or_else(|| panic!("{language:?}: Shift+Tab keeps keyboard focus inside the panel"));
        assert!(dialog.contains(rect.center()), "{language:?}: Shift+Tab focus stays inside the panel: {rect:?} in {dialog:?}");
        assert!(h.state().dialog.as_ref().is_some_and(|d| d.in_quick_analysis()), "{language:?}: Shift+Tab does not close the panel");
        assert_eq!(h.state().dialog.as_ref().and_then(|d| d.quick_analysis_choice()), None, "{language:?}: Shift+Tab does not choose a row");
        assert_unchanged(&h, &before, "Shift+Tab inside the panel");

        // Move focus to a row (skipping the title-bar Close button), then press Enter with no
        // explicit choice: the focused row only becomes the choice; nothing runs and the panel stays.
        let mut focused_row = None;
        for _ in 0..16 {
            let rows = quick_rows(&h, language);
            if let Some(rect) = focused_rect(&h)
                && let Some(index) = rows.iter().position(|row| row.rect.expand(1.0).contains(rect.center()))
            {
                focused_row = Some(index);
                break;
            }
            press(&mut h, Key::Tab);
            let rect = focused_rect(&h).unwrap_or_else(|| panic!("{language:?}: Tab keeps keyboard focus inside the panel"));
            assert!(dialog.contains(rect.center()), "{language:?}: Tab focus stays inside the panel: {rect:?} in {dialog:?}");
            assert!(h.state().dialog.as_ref().is_some_and(|d| d.in_quick_analysis()), "{language:?}: Tab does not close the panel");
            assert_eq!(h.state().dialog.as_ref().and_then(|d| d.quick_analysis_choice()), None, "{language:?}: Tab does not choose a row");
        }
        let row = focused_row.unwrap_or_else(|| panic!("{language:?}: Tab reaches a panel row"));
        press(&mut h, Key::Enter);
        assert!(
            h.state().dialog.as_ref().is_some_and(|d| d.in_quick_analysis()),
            "{language:?}: Enter on a focused row with no choice keeps the panel open"
        );
        assert_eq!(
            h.state().dialog.as_ref().and_then(|d| d.quick_analysis_choice()),
            Some(row),
            "{language:?}: Enter on a focused row selects that row only"
        );
        assert_unchanged(&h, &before, "Enter on a focused row with no choice");
    }
}

#[test]
fn ime_composition_in_search_does_not_open_or_run_and_escape_cancels_composition_first() {
    let mut h = harness_with(mixed_session(), Language::Zh, vec2(1200.0, 800.0), 100);
    open_search(&mut h);
    ime_preedit(&mut h, "kuai");
    let before = snapshot(&h);
    h.input_mut().events.extend([key_event(Key::Enter, true, Modifiers::NONE), key_event(Key::Enter, false, Modifiers::NONE)]);
    h.run_steps(3);
    h.input_mut().events.extend([key_event(Key::Space, true, Modifiers::NONE), key_event(Key::Space, false, Modifiers::NONE)]);
    h.run_steps(3);
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name.as_str()), Some("commandSearch"), "IME Enter/space keep the search open");
    assert!(!h.state().dialog.as_ref().is_some_and(|d| d.in_quick_analysis()), "IME Enter/space do not open Quick Analysis");
    assert_unchanged(&h, &before, "IME composition Enter/space");

    press(&mut h, Key::Escape);
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name.as_str()), Some("commandSearch"), "the first Escape ends composition, not the search");
    assert_unchanged(&h, &before, "Escape during IME composition");
    ime_preedit(&mut h, "");
    press(&mut h, Key::Escape);
    assert!(h.state().dialog.is_none(), "the next Escape closes the search");
    assert_focus_on_grid(&h, "Escape closing the search after IME");
}

#[test]
fn a_changed_selection_refuses_execution_with_the_stale_plan_notice() {
    for language in [Language::En, Language::Zh] {
        let mut h = harness_with(mixed_session(), language, vec2(1200.0, 800.0), 100);
        open_quick_analysis(&mut h, language);
        choose_with_keys(&mut h, language, SUM_ROW);
        // Changing the selection after opening invalidates the plan snapshot in the panel.
        h.state_mut().run("selection.set", json!({"range": "A1:B3"})).unwrap();
        h.run_steps(3);
        let before = snapshot(&h);
        press(&mut h, Key::Enter);
        assert!(h.state().dialog.as_ref().is_some_and(|d| d.in_quick_analysis()), "{language:?}: a stale plan leaves the panel open");
        assert_eq!(
            h.state().dialog.as_ref().and_then(|d| d.quick_analysis_notice()),
            Some(STALE_PLAN_NOTICE),
            "{language:?}: the panel reports why it refused to run"
        );
        assert_unchanged(&h, &before, "confirm with a stale plan");
        let notice = language.tr(STALE_PLAN_NOTICE);
        let painted = assert_text_unclipped(&h, notice, "stale-plan notice");
        assert!(dialog_rect(&h, "commandSearch").intersects(painted.rect), "{language:?}: the notice is inside the panel");
    }
}

#[test]
fn an_invalid_conditional_format_formula_reports_an_error_and_changes_nothing() {
    for language in [Language::En, Language::Zh] {
        let mut h = harness_with(mixed_session(), language, vec2(1200.0, 800.0), 100);
        open_quick_analysis(&mut h, language);
        choose_with_keys(&mut h, language, CF_ROW);
        press(&mut h, Key::Enter);
        assert_eq!(h.state().dialog.as_ref().map(|d| d.name.as_str()), Some("cfQuick"));
        h.run_steps(4);
        let sheet = h.state().session.active().unwrap().wb.active().unwrap();
        let rules = sheet.cond_formats.len();
        let field = focus_rule_formula_field(&mut h, language);
        assert!(field.click_focused, "{language:?}: a pointer click focuses the rule formula field; {}", field.diagnostic);
        type_text(&mut h, "=(");
        assert_eq!(
            h.state().dialog.as_ref().and_then(|d| d.values.get("formula")),
            Some(&json!("=(")),
            "{language:?}: the invalid rule formula was actually typed; {}",
            field.diagnostic
        );
        let before = snapshot(&h);
        h.get_by_role_and_label(Role::Button, language.tr("OK")).click();
        h.run_steps(4);
        assert_eq!(h.state().dialog.as_ref().map(|d| d.name.as_str()), Some("cfQuick"), "{language:?}: the dialog stays open after a failed rule");
        let after = snapshot(&h);
        assert_eq!(after.rules, before.rules, "{language:?}: a failed rule adds no conditional format (expected {rules})");
        assert_eq!(after.cells, before.cells, "{language:?}: a failed rule changes no cell");
        assert_eq!(after.journal, before.journal, "{language:?}: a failed rule journals nothing");
        assert_eq!(after.undo, before.undo, "{language:?}: a failed rule adds no undo step");
        assert_eq!(after.redo, before.redo, "{language:?}: redo is unchanged");
        assert_eq!(after.dirty, before.dirty, "{language:?}: a failed rule does not dirty the workbook");
        assert_eq!(after.revision, before.revision, "{language:?}: a failed rule leaves the document revision alone");
        assert_eq!(after.selection, before.selection, "{language:?}: a failed rule leaves the selection alone");
        assert_ne!(after.message, before.message, "{language:?}: the failure is shown as a message");
        assert!(h.state().message.as_ref().is_some_and(|(_, message)| !message.trim().is_empty()), "{language:?}: the failure message is readable");
    }
}

#[test]
fn tab_to_cancel_then_enter_cancels_the_panel_without_running() {
    for language in [Language::En, Language::Zh] {
        let mut h = harness_with(mixed_session(), language, vec2(1200.0, 800.0), 100);
        open_quick_analysis(&mut h, language);
        choose_with_keys(&mut h, language, SUM_ROW);
        let before = snapshot(&h);
        focus_cancel_with_tabs(&mut h, language);
        press(&mut h, Key::Enter);
        assert!(h.state().dialog.is_none(), "{language:?}: Enter on the focused Cancel button closes the panel");
        assert_unchanged(&h, &before, "Enter on the focused Cancel button");
        assert_focus_on_grid(&h, "Enter on the focused Cancel button");
    }
}

#[test]
fn tab_to_another_row_then_enter_does_not_run_the_previous_choice() {
    for language in [Language::En, Language::Zh] {
        let mut h = harness_with(mixed_session(), language, vec2(1200.0, 800.0), 100);
        open_quick_analysis(&mut h, language);
        choose_with_keys(&mut h, language, SUM_ROW);
        let before = snapshot(&h);
        let focused_row = focus_other_row_with_tabs(&mut h, language, SUM_ROW);
        assert_ne!(focused_row, SUM_ROW, "{language:?}: Tab moved focus to a different row");
        press(&mut h, Key::Enter);
        assert!(h.state().dialog.as_ref().is_some_and(|d| d.in_quick_analysis()), "{language:?}: Enter on another focused row keeps the panel open");
        assert_unchanged(&h, &before, "Enter on another focused row");
    }
}

#[test]
fn a_repeated_enter_does_not_run_the_chosen_row() {
    for language in [Language::En, Language::Zh] {
        let mut h = harness_with(mixed_session(), language, vec2(1200.0, 800.0), 100);
        open_quick_analysis(&mut h, language);
        // egui normalizes a key's first press to repeat=false even if the injected event says
        // repeat=true. Hold Enter down while no row is chosen (the panel ignores it), so the next
        // press arrives as a genuine repeat while the key is still down.
        h.input_mut().events.push(Event::Key { key: Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE });
        h.run_steps(2);
        assert!(h.state().dialog.as_ref().is_some_and(|d| d.in_quick_analysis()), "{language:?}: holding Enter with no choice keeps the panel open");
        assert_eq!(
            h.state().dialog.as_ref().and_then(|d| d.quick_analysis_choice()),
            None,
            "{language:?}: holding Enter with no choice selects nothing"
        );

        choose_with_keys(&mut h, language, SUM_ROW);
        let before = snapshot(&h);
        h.input_mut().events.push(Event::Key { key: Key::Enter, physical_key: None, pressed: true, repeat: true, modifiers: Modifiers::NONE });
        h.run_steps(2);
        assert!(h.state().dialog.as_ref().is_some_and(|d| d.in_quick_analysis()), "{language:?}: a repeated Enter keeps the panel open");
        assert_eq!(
            h.state().dialog.as_ref().and_then(|d| d.quick_analysis_choice()),
            Some(SUM_ROW),
            "{language:?}: a repeated Enter keeps the explicit choice"
        );
        assert_unchanged(&h, &before, "repeated Enter");
        // Release the held key, then a fresh (non-repeat) Enter still runs the row once.
        h.input_mut().events.push(Event::Key { key: Key::Enter, physical_key: None, pressed: false, repeat: false, modifiers: Modifiers::NONE });
        h.run_steps(2);
        let after_repeat = snapshot(&h);
        assert!(h.state().dialog.as_ref().is_some_and(|d| d.in_quick_analysis()), "{language:?}: releasing the key without a new press runs nothing");
        press(&mut h, Key::Enter);
        assert!(h.state().dialog.is_none(), "{language:?}: a fresh Enter runs the chosen row");
        assert_ran_once(&h, &after_repeat, "formulas.autoSum", "fresh Enter after a repeated Enter");
    }
}

#[test]
fn long_sheet_names_truncate_only_the_sheet_name_and_clear_the_close_button() {
    for language in [Language::En, Language::Zh] {
        for (size, scale) in [(vec2(640.0, 420.0), 200), (vec2(1440.0, 900.0), 100)] {
            let mut h = harness_full(long_sheet_session(), language, size, scale, false, false);
            open_quick_analysis_basic(&mut h, language);
            let title = h.state().dialog.as_ref().expect("the panel is open").title.clone();
            let prefix = format!("{} · ", quick_text(language));
            assert!(title.starts_with(&prefix), "{language:?} {size:?}x{scale}: the long title keeps the localized prefix: {title:?}");
            assert!(title.contains('…'), "{language:?} {size:?}x{scale}: the long sheet name is shortened with an ellipsis: {title:?}");
            assert!(!title.contains(LONG_SHEET), "{language:?} {size:?}x{scale}: the full 31-character sheet name does not fit: {title:?}");
            let range = h.state().session.active().expect("a document is open").selection.current().a1();
            let address = format!("!{range}");
            assert!(
                title.contains(&address),
                "{language:?} {size:?}x{scale}: the complete selection address stays after the shortened sheet name: {title:?}"
            );
            assert!(
                title.find('…').expect("the shortened sheet name has an ellipsis") < title.find(&address).expect("the selection address is present"),
                "{language:?} {size:?}x{scale}: only the sheet name is shortened; the selection address follows the ellipsis: {title:?}"
            );
            let window = dialog_rect(&h, "commandSearch");
            let close = close_button_rect(&h, &title, language);
            assert!(window.contains_rect(close), "{language:?} {size:?}x{scale}: the close button stays inside the window: {close:?} in {window:?}");
            let painted = assert_text_unclipped(&h, &title, &format!("{language:?} {size:?}x{scale} long title"));
            assert!(
                painted.rect.right() <= close.left() - 8.0 + 0.5,
                "{language:?} {size:?}x{scale}: the title clears the close button and its 8 px gap: title right {} close left {} (title rect {:?}, close {close:?})",
                painted.rect.right(),
                close.left(),
                painted.rect
            );
            assert!(
                !painted.rect.intersects(close),
                "{language:?} {size:?}x{scale}: the title does not cover the close button: {:?} vs {close:?}",
                painted.rect
            );
            assert!(window.contains_rect(painted.rect), "{language:?} {size:?}x{scale}: the whole painted title stays inside the panel");
        }
    }
}

#[test]
fn narrow_windows_both_languages_and_light_dark_high_contrast_stay_readable() {
    let scenarios = [
        (vec2(640.0, 420.0), 200, false, false),
        (vec2(640.0, 420.0), 200, true, false),
        (vec2(640.0, 420.0), 200, false, true),
        (vec2(640.0, 420.0), 100, false, false),
        (vec2(1440.0, 900.0), 100, false, false),
        (vec2(1440.0, 900.0), 100, true, false),
        (vec2(1440.0, 900.0), 100, false, true),
    ];
    for language in [Language::En, Language::Zh] {
        for (size, scale, dark, high_contrast) in scenarios {
            let mut h = harness_full(text_only_session(), language, size, scale, dark, high_contrast);
            let screen = h.ctx.content_rect();
            let scroll_before = h.ctx.global_style().spacing.scroll;
            let tokens = Tokens::get(&h.ctx);
            if high_contrast {
                assert_eq!(tokens.window, egui::Color32::BLACK, "{language:?} {size:?}x{scale}: high-contrast chrome");
                assert_eq!(tokens.text, egui::Color32::WHITE, "{language:?} {size:?}x{scale}: high-contrast text");
            } else {
                assert_eq!(tokens.dark, dark, "{language:?} {size:?}x{scale}: the requested theme is published");
            }
            open_quick_analysis_basic(&mut h, language);
            let before = snapshot(&h);
            let window = dialog_rect(&h, "commandSearch");
            assert!(
                screen.expand(0.75).contains_rect(window),
                "{language:?} {size:?}x{scale}: the panel stays fully inside the window: {window:?} in {screen:?}"
            );
            assert_eq!(
                h.ctx.global_style().spacing.scroll,
                scroll_before,
                "{language:?} {size:?}x{scale}: the panel restores the global scroll style after drawing"
            );
            let overflow = size == vec2(640.0, 420.0) && scale == 200;
            let mut bar_left = None;
            if overflow {
                // The list overflows (the scroll bar is only shown when needed). Rows outside
                // the viewport can still be in the accessibility tree, so assert geometry rather
                // than counting accessible action buttons.
                let bars = solid_scroll_bars(&h, window);
                assert!(!bars.is_empty(), "{language:?} {size:?}x{scale}: an overflowing list shows its fixed solid scroll bar");
                let left = bars.iter().map(|rect| rect.left()).fold(f32::NEG_INFINITY, f32::max);
                bar_left = Some(left);
                let actions = quick_actions(&h, language);
                for (index, row) in actions {
                    assert!(
                        row.rect.right() <= left - 2.5,
                        "{language:?} {size:?}x{scale}: the reserved scroll bar does not cover row {index}: row right {} bar left {left}",
                        row.rect.right()
                    );
                }
                for mesh in gradient_mesh_rects(&h) {
                    assert!(!mesh.intersects(window), "{language:?} {size:?}x{scale}: the list paints no fade gradient over its rows: {mesh:?}");
                }
            }
            let run = language.tr("Run");
            let cancel = language.tr("Cancel");
            for control in [run, cancel] {
                let button = button_by_label(&h, language, control);
                assert!(
                    window.contains_rect(button.rect),
                    "{language:?} {size:?}x{scale}: the {control:?} button stays visible inside the panel: {:?} in {window:?}",
                    button.rect
                );
                assert_area_text(&h, control, false, button.rect, &format!("{language:?} {size:?}x{scale} {control:?}"));
            }
            let title = quick_title_text(&h, language);
            assert_text_unclipped(&h, &title, &format!("{language:?} {size:?}x{scale} title"));

            // Display order (Sum, Average, CF, Table, Chart) differs from Plan.rows
            // logic order; map explicitly so navigation indices stay display indices.
            let full_plan = h
                .state()
                .dialog
                .as_ref()
                .expect("the quick analysis panel is open")
                .quick_analysis_plan()
                .expect("the panel has a read-only plan")
                .clone();
            let plan: [(String, Option<&'static str>); 5] = [
                (full_plan.rows[0].target.clone(), full_plan.rows[0].reason),
                (full_plan.average.target.clone(), full_plan.average.reason),
                (full_plan.rows[1].target.clone(), full_plan.rows[1].reason),
                (full_plan.rows[2].target.clone(), full_plan.rows[2].reason),
                (full_plan.rows[3].target.clone(), full_plan.rows[3].reason),
            ];
            for (index, (target, reason)) in plan.iter().enumerate() {
                press(&mut h, Key::ArrowDown);
                assert_eq!(
                    h.state().dialog.as_ref().and_then(|d| d.quick_analysis_choice()),
                    Some(index),
                    "{language:?} {size:?}x{scale}: navigation reaches row {index}"
                );
                let actions = quick_actions(&h, language);
                let row = actions.iter().find(|(visible, _)| *visible == index).map(|(_, row)| row).unwrap_or_else(|| {
                    panic!(
                        "{language:?} {size:?}x{scale}: selected row {index} is exposed after scrolling: {:?}",
                        actions.iter().map(|(i, row)| (*i, row.label.as_str())).collect::<Vec<_>>()
                    )
                });
                assert!(row.selected, "{language:?} {size:?}x{scale}: selected row {index} is marked selected");
                assert!(
                    window.expand(0.75).contains_rect(row.rect),
                    "{language:?} {size:?}x{scale}: selected row {index} is scrolled fully into view: {:?} in {window:?}",
                    row.rect
                );
                let label = assert_area_text(&h, &row.label, false, row.rect, &format!("{language:?} {size:?}x{scale} row {index} label"));
                assert!(screen.expand(0.75).contains_rect(label.rect), "{language:?} {size:?}x{scale}: row {index} label is on screen");
                let description =
                    row.description.as_deref().unwrap_or_else(|| panic!("{language:?} {size:?}x{scale}: row {index} has a description"));
                assert!(description.contains(target.as_str()), "{language:?} {size:?}x{scale}: row {index} states target {target:?}");
                if let Some(reason) = *reason {
                    let shown = language.tr(reason);
                    assert!(description.contains(shown), "{language:?} {size:?}x{scale}: row {index} states reason {shown:?}");
                    let painted = assert_area_text(&h, shown, false, row.rect, &format!("{language:?} {size:?}x{scale} row {index} reason"));
                    assert!(
                        row.rect.expand(1.0).contains_rect(painted.rect),
                        "{language:?} {size:?}x{scale}: row {index} reason is painted inside its row: {:?} in {:?}",
                        painted.rect,
                        row.rect
                    );
                } else {
                    let target_text =
                        assert_area_text(&h, target.as_str(), false, row.rect, &format!("{language:?} {size:?}x{scale} row {index} target"));
                    assert!(
                        row.rect.expand(1.0).contains_rect(target_text.rect),
                        "{language:?} {size:?}x{scale}: row {index} target is painted inside its row: {:?} in {:?}",
                        target_text.rect,
                        row.rect
                    );
                }
                for painted in painted_texts(&h) {
                    if row.rect.expand(1.0).contains(painted.rect.center()) {
                        assert!(
                            !painted.text.trim_end().ends_with('…'),
                            "{language:?} {size:?}x{scale}: row {index} paints no truncated label: {:?}",
                            painted.text
                        );
                    }
                }
                if let Some(expected_left) = bar_left {
                    let bars = solid_scroll_bars(&h, window);
                    assert!(!bars.is_empty(), "{language:?} {size:?}x{scale}: the solid scroll bar stays visible while scrolling to row {index}");
                    let left = bars.iter().map(|rect| rect.left()).fold(f32::NEG_INFINITY, f32::max);
                    assert!(
                        (left - expected_left).abs() <= 0.75,
                        "{language:?} {size:?}x{scale}: the scroll bar keeps its fixed x after scrolling to row {index}: {left} vs {expected_left}"
                    );
                    for (visible, visible_row) in quick_actions(&h, language) {
                        assert!(
                            visible_row.rect.right() <= left - 2.5,
                            "{language:?} {size:?}x{scale}: the fixed scroll bar does not cover row {visible} after scrolling"
                        );
                    }
                    for mesh in gradient_mesh_rects(&h) {
                        assert!(
                            !mesh.intersects(window),
                            "{language:?} {size:?}x{scale}: no fade gradient appears after scrolling to row {index}: {mesh:?}"
                        );
                    }
                }
            }
            assert_eq!(
                h.ctx.global_style().spacing.scroll,
                scroll_before,
                "{language:?} {size:?}x{scale}: the scroll style is still restored after list navigation"
            );
            // Scrolling/selection never changed the workbook.
            press(&mut h, Key::Escape);
            assert!(h.state().dialog.is_none(), "{language:?} {size:?}x{scale}: Escape closes the panel");
            assert_unchanged(&h, &before, "narrow/theme panel inspection");
        }
    }
}

// ---------------------------------------------------------------------------
// E2b sparkline row (test-first, RED until the product row exists).
//
// Spec under test: an additional, last quick-analysis action after the five
// fixed rows appears only for a single row of at least two finite numeric
// constant cells whose immediate right neighbour on the same sheet is free.
// Confirming it revalidates the plan generation and issues exactly one
// insert.sparkline {range, location} (default line, no markers). When
// inapplicable the action is not listed at all; a non-interactive reason is
// painted instead and the fixed rows' navigation is unchanged.

const SPARKLINE_ROW: usize = 5;
const SPARKLINE_LABEL_KEY: &str = "Sparkline";
const R_SPARK_FORMULA: &str = "Sparkline source cells must be numbers, not formulas.";
const R_SPARK_VALUE: &str = "Sparkline source cells must contain numbers only.";
const R_SPARK_SHAPE: &str = "A sparkline needs a single row of at least two cells.";
const R_SPARK_NO_ROOM: &str = "There is no room to the right of the selection for a sparkline.";
const R_SPARK_TARGET_VALUE: &str = "A sparkline cannot overwrite the cell immediately to the right.";
const R_SPARK_TARGET_SPARKLINE: &str = "The cell immediately to the right already has a sparkline.";
const R_SPARK_TARGET_TABLE: &str = "The cell immediately to the right is in a table; a sparkline needs a free cell.";
const R_SPARK_TARGET_OBJECT: &str = "The cell immediately to the right is covered by an object; a sparkline needs a free cell.";
const R_SPARK_TARGET_MERGED: &str = "The cell immediately to the right is merged; a sparkline needs a free cell.";
const R_GENERIC_HIDDEN: &str = "The selection contains hidden rows or columns.";
const R_GENERIC_MERGED: &str = "The selection contains merged cells.";
const R_GENERIC_PROTECTED: &str = "The worksheet is protected.";
const R_SPARK_TARGET_HIDDEN: &str = "The cell immediately to the right is hidden; a sparkline needs a visible free cell.";
const R_SPARK_TARGET_SPILL: &str = "The cell immediately to the right is in an array or spill range; a sparkline needs a free cell.";

fn sparkline_session() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "B2", "values": [[1, 2, 3, 4]]})).unwrap();
    s.execute("selection.set", json!({"range": "B2:E2"})).unwrap();
    settle_fixture(&mut s);
    s
}

fn sparkline_formula_session() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "B2", "values": [["=1+1", 2, 3, 4]]})).unwrap();
    s.execute("selection.set", json!({"range": "B2:E2"})).unwrap();
    settle_fixture(&mut s);
    s
}

fn sparkline_text_session() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "B2", "values": [[1, "x", 3, 4]]})).unwrap();
    s.execute("selection.set", json!({"range": "B2:E2"})).unwrap();
    settle_fixture(&mut s);
    s
}

fn sparkline_blank_session() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "B2", "values": [[1, null, 3, 4]]})).unwrap();
    s.execute("selection.set", json!({"range": "B2:E2"})).unwrap();
    settle_fixture(&mut s);
    s
}

fn sparkline_bool_session() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "B2", "values": [[1, true, 3, 4]]})).unwrap();
    s.execute("selection.set", json!({"range": "B2:E2"})).unwrap();
    settle_fixture(&mut s);
    s
}

fn sparkline_error_session() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "B2", "values": [["=NA()", 2, 3, 4]]})).unwrap();
    s.execute("selection.set", json!({"range": "B2:E2"})).unwrap();
    settle_fixture(&mut s);
    s
}

fn sparkline_target_hidden_session() -> Session {
    let mut s = sparkline_session();
    s.execute("home.hideColumns", json!({"cols": "F:F"})).unwrap();
    s.execute("selection.set", json!({"range": "B2:E2"})).unwrap();
    settle_fixture(&mut s);
    s
}

fn sparkline_target_value_session(formula: bool) -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "B2", "values": [[1, 2, 3, 4]]})).unwrap();
    if formula {
        s.execute("range.setValues", json!({"range": "F2", "values": [["=1+1"]]})).unwrap();
    } else {
        s.execute("range.setValues", json!({"range": "F2", "values": [[99]]})).unwrap();
    }
    s.execute("selection.set", json!({"range": "B2:E2"})).unwrap();
    settle_fixture(&mut s);
    s
}

fn sparkline_target_occupied_session() -> Session {
    let mut s = sparkline_session();
    s.execute("insert.sparkline", json!({"range": "B2:E2", "location": "F2"})).unwrap();
    s.execute("selection.set", json!({"range": "B2:E2"})).unwrap();
    settle_fixture(&mut s);
    s
}

fn sparkline_target_table_session() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "B2", "values": [[1, 2, 3, 4]]})).unwrap();
    s.execute("range.setValues", json!({"range": "F1", "values": [["H1", "H2"], [1, 2], [3, 4]]})).unwrap();
    s.execute("insert.table", json!({"range": "F1:G3", "header": true, "name": "SparkTargetT"})).unwrap();
    s.execute("selection.set", json!({"range": "B2:E2"})).unwrap();
    settle_fixture(&mut s);
    s
}

fn sparkline_target_chart_session() -> Session {
    let mut s = sparkline_session();
    s.execute("insert.chart", json!({"type": "column", "at": "F2", "width": 300, "height": 200})).unwrap();
    s.execute("selection.set", json!({"range": "B2:E2"})).unwrap();
    settle_fixture(&mut s);
    s
}

fn sparkline_target_spill_session() -> Session {
    let mut s = sparkline_session();
    s.execute("range.setValues", json!({"range": "F1", "values": [["=SEQUENCE(3,1,1,1)"]]})).unwrap();
    s.execute("selection.set", json!({"range": "B2:E2"})).unwrap();
    settle_fixture(&mut s);
    s
}

fn sparkline_target_merged_session() -> Session {
    let mut s = sparkline_session();
    s.execute("selection.set", json!({"range": "F2:G2"})).unwrap();
    s.execute("home.mergeCells", json!({})).unwrap();
    s.execute("selection.set", json!({"range": "B2:E2"})).unwrap();
    settle_fixture(&mut s);
    s
}

fn sparkline_rows(h: &Harness, language: Language) -> Vec<Row> {
    let mut labels: Vec<String> = (0..5).map(|index| row_name(language, index)).collect();
    labels.push(language.tr(SPARKLINE_LABEL_KEY).to_string());
    quick_buttons(h, language).into_iter().filter(|row| labels.contains(&row.label)).collect()
}

fn sparkline_choose_with_keys(h: &mut Harness, language: Language) {
    for _ in 0..=SPARKLINE_ROW {
        press(h, Key::ArrowDown);
    }
    assert_eq!(
        h.state().dialog.as_ref().and_then(|d| d.quick_analysis_choice()),
        Some(SPARKLINE_ROW),
        "{language:?}: the arrow keys choose the sparkline row"
    );
    let rows = sparkline_rows(h, language);
    assert_eq!(rows.len(), 6, "{language:?}: applicable panel lists six actions: {:?}", rows.iter().map(|r| r.label.as_str()).collect::<Vec<_>>());
    assert_eq!(rows[SPARKLINE_ROW].label, language.tr(SPARKLINE_LABEL_KEY), "{language:?}: the sparkline row is last");
    assert!(rows[SPARKLINE_ROW].selected, "{language:?}: only the sparkline row is highlighted");
    assert_eq!(rows.iter().filter(|r| r.selected).count(), 1, "{language:?}: exactly one row is highlighted");
}

fn sparkline_model(h: &Harness) -> Vec<cella_engine::model::Sparkline> {
    h.state().session.active().unwrap().wb.active().unwrap().sparklines.clone()
}

fn assert_sparkline_absent_with_reason(h: &Harness, language: Language, reason_en: &str, what: &str) {
    let rows = sparkline_rows(h, language);
    assert_eq!(rows.len(), 5, "{what}: no sparkline action is listed: {:?}", rows.iter().map(|r| r.label.as_str()).collect::<Vec<_>>());
    for (index, row) in rows.iter().enumerate() {
        assert_eq!(row.label, row_name(language, index), "{what}: row {index} keeps its name");
    }
    let reason = language.tr(reason_en);
    let painted = assert_text_unclipped(h, reason, what);
    assert!(dialog_rect(h, "commandSearch").intersects(painted.rect), "{what}: the reason is painted inside the panel");
    assert!(quick_buttons(h, language).iter().all(|row| row.label != reason), "{what}: the reason is not an interactive button");
}

#[test]
fn sparkline_row_is_last_confirms_once_and_undoes_and_redoes() {
    for language in [Language::En, Language::Zh] {
        let mut h = harness_with(sparkline_session(), language, vec2(1200.0, 800.0), 100);
        open_quick_analysis_basic(&mut h, language);
        assert_eq!(sparkline_rows(&h, language).len(), 6, "{language:?}: applicable panel lists the sparkline action last");
        assert!(painted_containing(&h, "B2:E2").is_some(), "{language:?}: the row shows the source range");
        assert!(painted_containing(&h, "F2").is_some(), "{language:?}: the row shows the target cell");
        sparkline_choose_with_keys(&mut h, language);
        let before = snapshot(&h);
        assert!(!before.dirty, "{language:?}: the fixture starts clean");
        press(&mut h, Key::Enter);
        assert!(h.state().dialog.is_none(), "{language:?}: a confirmed sparkline closes the panel");
        assert_ran_once(&h, &before, "insert.sparkline", "Sparkline confirm");
        let sparks = sparkline_model(&h);
        assert_eq!(sparks.len(), 1, "{language:?}: exactly one sparkline is inserted");
        assert_eq!(sparks[0].cell, CellRef::parse("F2").unwrap(), "{language:?}: the sparkline lands immediately right of the source");
        assert_eq!(sparks[0].source, "B2:E2", "{language:?}: the sparkline source is the selection");
        assert_eq!(sparks[0].kind, cella_engine::model::SparklineKind::Line, "{language:?}: default line sparkline");
        assert!(!sparks[0].markers, "{language:?}: no markers by default");
        undo_once(&mut h);
        assert!(sparkline_model(&h).is_empty(), "{language:?}: one undo removes the sparkline");
        assert_eq!(h.state().session.active().unwrap().undo.len(), before.undo, "{language:?}: the undo stack is back where it started");
        assert!(!h.state().session.active().unwrap().is_dirty(), "{language:?}: undoing the only edit returns to the clean fixture");
        assert_eq!(h.state().session.active().unwrap().selection, before.selection, "{language:?}: undo restores the selection");
        h.state_mut().run("edit.redo", json!({})).unwrap();
        h.run_steps(3);
        assert_eq!(sparkline_model(&h).len(), 1, "{language:?}: redo brings the sparkline back");
        assert_eq!(h.state().session.active().unwrap().selection, before.selection, "{language:?}: redo keeps the selection");
    }
}

#[test]
fn sparkline_row_confirms_by_mouse_click_and_run_button() {
    for language in [Language::En, Language::Zh] {
        let mut h = harness_with(sparkline_session(), language, vec2(1200.0, 800.0), 100);
        open_quick_analysis_basic(&mut h, language);
        let row = sparkline_rows(&h, language)[SPARKLINE_ROW].rect;
        click_at(&mut h, row.center());
        assert_eq!(
            h.state().dialog.as_ref().and_then(|d| d.quick_analysis_choice()),
            Some(SPARKLINE_ROW),
            "{language:?}: clicking the sparkline row selects it"
        );
        let before = snapshot(&h);
        let run = button_by_label(&h, language, language.tr("Run"));
        assert!(!run.disabled, "{language:?}: Run is enabled for the sparkline row");
        click_at(&mut h, run.rect.center());
        assert!(h.state().dialog.is_none(), "{language:?}: clicking Run closes the panel");
        assert_ran_once(&h, &before, "insert.sparkline", "Sparkline Run button");
        assert_eq!(sparkline_model(&h).len(), 1, "{language:?}: mouse confirm inserts one sparkline");
        undo_once(&mut h);
        assert!(sparkline_model(&h).is_empty(), "{language:?}: one undo removes it");
    }
}

#[test]
fn sparkline_open_hover_choose_and_escape_change_nothing() {
    for language in [Language::En, Language::Zh] {
        let mut h = harness_with(sparkline_session(), language, vec2(1200.0, 800.0), 100);
        let before = snapshot(&h);
        open_quick_analysis_basic(&mut h, language);
        assert_unchanged(&h, &before, "opening the panel with an applicable sparkline row");
        let row = sparkline_rows(&h, language)[SPARKLINE_ROW].rect;
        hover_at(&mut h, row.center());
        assert_unchanged(&h, &before, "hovering the sparkline row");
        sparkline_choose_with_keys(&mut h, language);
        assert_unchanged(&h, &before, "choosing the sparkline row");
        press(&mut h, Key::Escape);
        assert!(h.state().dialog.is_none(), "{language:?}: Escape closes the panel");
        assert_unchanged(&h, &before, "Escape after choosing sparkline");
        assert_focus_on_grid(&h, "sparkline Escape");
    }
}

#[test]
fn sparkline_absent_with_reason_when_a_source_cell_is_a_formula() {
    for language in [Language::En, Language::Zh] {
        let mut h = harness_with(sparkline_formula_session(), language, vec2(1200.0, 800.0), 100);
        open_quick_analysis_basic(&mut h, language);
        let before = snapshot(&h);
        assert_sparkline_absent_with_reason(&h, language, R_SPARK_FORMULA, "formula source");
        for _ in 0..5 {
            press(&mut h, Key::ArrowDown);
        }
        assert_eq!(
            h.state().dialog.as_ref().and_then(|d| d.quick_analysis_choice()),
            Some(CHART_ROW),
            "{language:?}: navigation still stops at the fourth row"
        );
        assert_unchanged(&h, &before, "navigating with a formula source");
        press(&mut h, Key::Escape);
        assert_unchanged(&h, &before, "Escape with a formula source");
        let mut h = harness_with(sparkline_error_session(), language, vec2(1200.0, 800.0), 100);
        open_quick_analysis_basic(&mut h, language);
        assert_sparkline_absent_with_reason(&h, language, R_SPARK_FORMULA, "error source");
        press(&mut h, Key::Escape);
    }
}

#[test]
fn sparkline_absent_with_reason_for_text_and_blank_sources() {
    for language in [Language::En, Language::Zh] {
        for (session, what) in
            [(sparkline_text_session(), "text source"), (sparkline_blank_session(), "blank source"), (sparkline_bool_session(), "boolean source")]
        {
            let mut h = harness_with(session, language, vec2(1200.0, 800.0), 100);
            open_quick_analysis_basic(&mut h, language);
            let before = snapshot(&h);
            assert_sparkline_absent_with_reason(&h, language, R_SPARK_VALUE, what);
            assert_unchanged(&h, &before, what);
            press(&mut h, Key::Escape);
            assert_unchanged(&h, &before, what);
        }
    }
}

#[test]
fn sparkline_absent_with_reason_when_target_has_value_or_formula() {
    for language in [Language::En, Language::Zh] {
        for formula in [false, true] {
            let mut h = harness_with(sparkline_target_value_session(formula), language, vec2(1200.0, 800.0), 100);
            open_quick_analysis_basic(&mut h, language);
            let before = snapshot(&h);
            assert_sparkline_absent_with_reason(&h, language, R_SPARK_TARGET_VALUE, "occupied target");
            assert_unchanged(&h, &before, "occupied target");
            press(&mut h, Key::Escape);
            assert_unchanged(&h, &before, "occupied target");
        }
    }
}

#[test]
fn sparkline_absent_with_reason_when_target_already_has_a_sparkline() {
    for language in [Language::En, Language::Zh] {
        let mut h = harness_with(sparkline_target_occupied_session(), language, vec2(1200.0, 800.0), 100);
        open_quick_analysis_basic(&mut h, language);
        let before = snapshot(&h);
        assert_eq!(sparkline_model(&h).len(), 1, "{language:?}: the fixture sparkline is present");
        assert_sparkline_absent_with_reason(&h, language, R_SPARK_TARGET_SPARKLINE, "target sparkline");
        assert_unchanged(&h, &before, "target sparkline");
        press(&mut h, Key::Escape);
        assert_unchanged(&h, &before, "target sparkline");
        assert_eq!(sparkline_model(&h).len(), 1, "{language:?}: the existing sparkline is untouched");
    }
}

#[test]
fn sparkline_absent_with_reason_when_target_is_in_a_table_covered_or_merged() {
    for language in [Language::En, Language::Zh] {
        let mut h = harness_with(sparkline_target_table_session(), language, vec2(1200.0, 800.0), 100);
        open_quick_analysis_basic(&mut h, language);
        let before = snapshot(&h);
        assert_sparkline_absent_with_reason(&h, language, R_SPARK_TARGET_TABLE, "target in table");
        assert_unchanged(&h, &before, "target in table");
        press(&mut h, Key::Escape);

        let mut h = harness_with(sparkline_target_chart_session(), language, vec2(1200.0, 800.0), 100);
        open_quick_analysis_basic(&mut h, language);
        let before = snapshot(&h);
        assert_sparkline_absent_with_reason(&h, language, R_SPARK_TARGET_OBJECT, "target covered by chart");
        assert_unchanged(&h, &before, "target covered by chart");
        press(&mut h, Key::Escape);

        let mut h = harness_with(sparkline_target_merged_session(), language, vec2(1200.0, 800.0), 100);
        open_quick_analysis_basic(&mut h, language);
        let before = snapshot(&h);
        assert_sparkline_absent_with_reason(&h, language, R_SPARK_TARGET_MERGED, "target merged");
        assert_unchanged(&h, &before, "target merged");
        press(&mut h, Key::Escape);

        let mut h = harness_with(sparkline_target_hidden_session(), language, vec2(1200.0, 800.0), 100);
        open_quick_analysis_basic(&mut h, language);
        let before = snapshot(&h);
        assert_sparkline_absent_with_reason(&h, language, R_SPARK_TARGET_HIDDEN, "target hidden column");
        assert_unchanged(&h, &before, "target hidden column");
        press(&mut h, Key::Escape);

        let mut h = harness_with(sparkline_target_spill_session(), language, vec2(1200.0, 800.0), 100);
        open_quick_analysis_basic(&mut h, language);
        let before = snapshot(&h);
        assert_sparkline_absent_with_reason(&h, language, R_SPARK_TARGET_SPILL, "target in spill range");
        assert_unchanged(&h, &before, "target in spill range");
        press(&mut h, Key::Escape);
    }
}

#[test]
fn sparkline_absent_with_reason_for_shapes_and_sheet_edge() {
    for language in [Language::En, Language::Zh] {
        let mut vertical = Session::new();
        vertical.new_workbook();
        vertical.execute("range.setValues", json!({"range": "B2", "values": [[1], [2], [3], [4]]})).unwrap();
        vertical.execute("selection.set", json!({"range": "B2:B5"})).unwrap();
        settle_fixture(&mut vertical);
        let mut h = harness_with(vertical, language, vec2(1200.0, 800.0), 100);
        open_quick_analysis_basic(&mut h, language);
        assert_sparkline_absent_with_reason(&h, language, R_SPARK_SHAPE, "vertical source");
        press(&mut h, Key::Escape);

        let mut two_rows = Session::new();
        two_rows.new_workbook();
        two_rows.execute("range.setValues", json!({"range": "B2", "values": [[1, 2, 3, 4], [5, 6, 7, 8]]})).unwrap();
        two_rows.execute("selection.set", json!({"range": "B2:E3"})).unwrap();
        settle_fixture(&mut two_rows);
        let mut h = harness_with(two_rows, language, vec2(1200.0, 800.0), 100);
        open_quick_analysis_basic(&mut h, language);
        assert_sparkline_absent_with_reason(&h, language, R_SPARK_SHAPE, "two-row source");
        press(&mut h, Key::Escape);

        let mut edge = Session::new();
        edge.new_workbook();
        edge.execute("range.setValues", json!({"range": "XFB1", "values": [[1, 2, 3]]})).unwrap();
        edge.execute("selection.set", json!({"range": "XFB1:XFD1"})).unwrap();
        settle_fixture(&mut edge);
        let mut h = harness_with(edge, language, vec2(1200.0, 800.0), 100);
        open_quick_analysis_basic(&mut h, language);
        assert_sparkline_absent_with_reason(&h, language, R_SPARK_NO_ROOM, "sheet right edge");
        press(&mut h, Key::Escape);
    }
}

#[test]
fn sparkline_absent_with_generic_reason_for_hidden_merged_and_protected_sources() {
    for language in [Language::En, Language::Zh] {
        let mut hidden = sparkline_session();
        hidden.execute("home.hideRows", json!({"rows": "2:2"})).unwrap();
        hidden.execute("selection.set", json!({"range": "B2:E2"})).unwrap();
        settle_fixture(&mut hidden);
        let mut h = harness_with(hidden, language, vec2(1200.0, 800.0), 100);
        open_quick_analysis_basic(&mut h, language);
        assert_sparkline_absent_with_reason(&h, language, R_GENERIC_HIDDEN, "hidden source row");
        press(&mut h, Key::Escape);

        let mut merged = sparkline_session();
        merged.execute("selection.set", json!({"range": "B2:E2"})).unwrap();
        merged.execute("home.mergeCells", json!({})).unwrap();
        settle_fixture(&mut merged);
        let mut h = harness_with(merged, language, vec2(1200.0, 800.0), 100);
        open_quick_analysis_basic(&mut h, language);
        assert_sparkline_absent_with_reason(&h, language, R_GENERIC_MERGED, "merged source");
        press(&mut h, Key::Escape);

        let mut protected = sparkline_session();
        protected.execute("review.protectSheet", json!({})).unwrap();
        protected.execute("selection.set", json!({"range": "B2:E2"})).unwrap();
        settle_fixture(&mut protected);
        let mut h = harness_with(protected, language, vec2(1200.0, 800.0), 100);
        open_quick_analysis_basic(&mut h, language);
        let before = snapshot(&h);
        assert_sparkline_absent_with_reason(&h, language, R_GENERIC_PROTECTED, "protected sheet");
        assert_unchanged(&h, &before, "protected sheet");
        press(&mut h, Key::Escape);
    }
}

#[test]
fn sparkline_stale_plan_is_rechecked_at_confirm_and_refuses_without_side_effects() {
    for language in [Language::En, Language::Zh] {
        let mut h = harness_with(sparkline_session(), language, vec2(1200.0, 800.0), 100);
        open_quick_analysis_basic(&mut h, language);
        sparkline_choose_with_keys(&mut h, language);
        h.state_mut().run("cell.set", json!({"cell": "F2", "input": "99"})).unwrap();
        h.run_steps(3);
        let before = snapshot(&h);
        press(&mut h, Key::Enter);
        assert!(h.state().dialog.as_ref().is_some_and(|d| d.in_quick_analysis()), "{language:?}: a stale sparkline plan leaves the panel open");
        assert_eq!(
            h.state().dialog.as_ref().and_then(|d| d.quick_analysis_notice()),
            Some(STALE_PLAN_NOTICE),
            "{language:?}: the panel reports the stale plan"
        );
        assert!(sparkline_model(&h).is_empty(), "{language:?}: no sparkline was inserted");
        assert_unchanged(&h, &before, "stale sparkline confirm");
        assert_eq!(
            active_sheet_values(&h, &["F2"]),
            vec![("F2".to_string(), Value::Number(99.0))],
            "{language:?}: the intervening edit is preserved"
        );
    }
}

#[test]
fn sparkline_row_is_readable_at_640x420_200_via_end_key() {
    for language in [Language::En, Language::Zh] {
        let mut h = harness_with(sparkline_session(), language, vec2(640.0, 420.0), 200);
        open_quick_analysis_basic(&mut h, language);
        press(&mut h, Key::End);
        assert_eq!(
            h.state().dialog.as_ref().and_then(|d| d.quick_analysis_choice()),
            Some(SPARKLINE_ROW),
            "{language:?}: End reaches the sparkline row in a narrow window"
        );
        let rows = sparkline_rows(&h, language);
        assert_eq!(rows.len(), 6, "{language:?}: after End the last row is discoverable in the accessibility tree");
        assert!(rows[SPARKLINE_ROW].selected, "{language:?}: the sparkline row is highlighted");
        let dialog = dialog_rect(&h, "commandSearch");
        assert!(
            dialog.contains_rect(rows[SPARKLINE_ROW].rect),
            "{language:?}: the sparkline row is inside the panel after End: {dialog:?} vs {:?}",
            rows[SPARKLINE_ROW].rect
        );
        // End also scrolls the list to reveal the pivot refusal below the
        // rows, so the selected sparkline row can sit at the scroll edge;
        // its label is painted and the refusal is fully readable.
        assert!(painted_containing(&h, language.tr(SPARKLINE_LABEL_KEY)).is_some(), "{language:?}: the sparkline row label is painted");
        assert_text_unclipped(&h, language.tr(R_PIVOT_SHAPE), "narrow pivot shape refusal after End");
        press(&mut h, Key::Escape);
        assert!(h.state().dialog.is_none(), "{language:?}: Escape closes the narrow panel");
    }
}

#[test]
fn sparkline_reason_is_readable_at_640x420_200_via_end_key_without_selecting_it() {
    for language in [Language::En, Language::Zh] {
        let mut h = harness_with(sparkline_target_value_session(false), language, vec2(640.0, 420.0), 200);
        open_quick_analysis_basic(&mut h, language);
        let before = snapshot(&h);
        press(&mut h, Key::End);
        assert_eq!(
            h.state().dialog.as_ref().and_then(|d| d.quick_analysis_choice()),
            Some(CHART_ROW),
            "{language:?}: End highlights the fourth row, never the sparkline"
        );
        assert_eq!(sparkline_rows(&h, language).len(), 5, "{language:?}: no sparkline action is listed");
        let painted = assert_text_unclipped(&h, language.tr(R_SPARK_TARGET_VALUE), "narrow sparkline reason");
        assert!(dialog_rect(&h, "commandSearch").intersects(painted.rect), "{language:?}: the reason is readable inside the panel after End");
        assert_unchanged(&h, &before, "narrow End navigation with an occupied target");
        press(&mut h, Key::Escape);
        assert!(h.state().dialog.is_none(), "{language:?}: Escape closes the narrow panel");
        assert_unchanged(&h, &before, "narrow Escape after reading the reason");
        assert_focus_on_grid(&h, "narrow sparkline reason Escape");
    }
}

// E2c average row + redo strengthening (test-first draft, prepared in e2c-work).
//
// Paste at the end of crates/ui-egui/tests/quick_analysis.rs as-is for the RED
// stage: do not touch any existing helper, constant or row-order test yet, so the
// old cases keep passing under the old order. Uses only existing harness helpers
// and accessibility labels (quick_buttons / sparkline_rows, never quick_rows or
// index constants): no new product API is referenced, so the average tests fail
// (RED) on the missing "Average" row rather than on a compile error. The numbering
// adaptation of the old tests happens only together with the product row, later
// (see Stage B in 31-average-tests-integration.md).
//
// Spec under test: a fixed Average row directly after Sum (always listed; when it
// cannot run it shows a concrete reason like the first four rows). Display order:
// Sum, Average, Conditional Formatting, Table, Chart, then the optional Sparkline
// last when applicable. Plan.rows keeps its four logic rows (SUM, CF, Table, Chart);
// Average and Sparkline stay separate plan fields, so display index != logic index
// for CF/Table/Chart. These tests therefore locate rows by accessible label and
// prove the mapping by the journal id/params of the command that actually runs.
//
// Average applicability: reuses the Sum target (sum_target) and its occupancy
// problems, plus: every output column has at least one finite number among the
// data rows (text header rows and blanks are allowed and ignored), and the source
// range contains no formulas, no stored errors and no non-finite numbers.
// Confirming revalidates the plan generation and issues exactly one
// formulas.autoSum {"function": "AVERAGE"}.

const AVERAGE_LABEL_KEY: &str = "Average";
const R_AVG_COLUMN: &str = "A column in the selection has no numbers.";
const R_AVG_FORMULA: &str = "The selection used for the average cannot contain formulas.";
const R_AVG_OVERWRITE: &str = "The output would overwrite existing values or formulas.";
const R_AVG_TABLE: &str = "The output would land inside a table.";

fn average_session() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "B1", "values": [["Sales"], [10], [20], [30]]})).unwrap();
    s.execute("selection.set", json!({"range": "B1:B4"})).unwrap();
    settle_fixture(&mut s);
    s
}

fn average_two_column_session() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [[10, 100], [20, 200], [30, 300]]})).unwrap();
    s.execute("selection.set", json!({"range": "A1:B3"})).unwrap();
    settle_fixture(&mut s);
    s
}

fn average_blank_last_row_session() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "B1", "values": [["Sales"], [10], [20], [30], [null]]})).unwrap();
    s.execute("selection.set", json!({"range": "B1:B5"})).unwrap();
    settle_fixture(&mut s);
    s
}

fn average_bool_header_session() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "B1", "values": [["Sales"], [10], [true], [30]]})).unwrap();
    s.execute("selection.set", json!({"range": "B1:B4"})).unwrap();
    settle_fixture(&mut s);
    s
}

fn average_formula_session() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "B1", "values": [["Sales"], [10], ["=1+1"], [30]]})).unwrap();
    s.execute("selection.set", json!({"range": "B1:B4"})).unwrap();
    settle_fixture(&mut s);
    s
}

fn average_error_session() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "B1", "values": [["Sales"], [10], ["=NA()"], [30]]})).unwrap();
    s.execute("selection.set", json!({"range": "B1:B4"})).unwrap();
    settle_fixture(&mut s);
    s
}

fn average_target_value_session(formula: bool) -> Session {
    let mut s = average_session();
    if formula {
        s.execute("range.setValues", json!({"range": "B5", "values": [["=1+1"]]})).unwrap();
    } else {
        s.execute("range.setValues", json!({"range": "B5", "values": [[99]]})).unwrap();
    }
    s.execute("selection.set", json!({"range": "B1:B4"})).unwrap();
    settle_fixture(&mut s);
    s
}

fn average_target_sparkline_session() -> Session {
    let mut s = average_session();
    s.execute("insert.sparkline", json!({"range": "B1:B4", "location": "B5"})).unwrap();
    s.execute("selection.set", json!({"range": "B1:B4"})).unwrap();
    settle_fixture(&mut s);
    s
}

fn average_target_chart_session() -> Session {
    let mut s = average_session();
    s.execute("insert.chart", json!({"type": "column", "at": "B5", "width": 300, "height": 200})).unwrap();
    s.execute("selection.set", json!({"range": "B1:B4"})).unwrap();
    settle_fixture(&mut s);
    s
}

fn average_target_table_session() -> Session {
    let mut s = average_session();
    s.execute("range.setValues", json!({"range": "A5", "values": [["H1", "H2"], [1, 2]]})).unwrap();
    s.execute("insert.table", json!({"range": "A5:B6", "header": true, "name": "AvgTargetT"})).unwrap();
    s.execute("selection.set", json!({"range": "B1:B4"})).unwrap();
    settle_fixture(&mut s);
    s
}

fn average_styled_target_session() -> Session {
    let mut s = average_session();
    s.execute("home.bold", json!({"range": "B5", "on": true})).unwrap();
    s.execute("selection.set", json!({"range": "B1:B4"})).unwrap();
    settle_fixture(&mut s);
    s
}

fn sparkline_styled_target_session() -> Session {
    let mut s = sparkline_session();
    s.execute("home.bold", json!({"range": "F2", "on": true})).unwrap();
    s.execute("selection.set", json!({"range": "B2:E2"})).unwrap();
    settle_fixture(&mut s);
    s
}

/// The fixed Average row, found by its accessible label (never by index).
fn average_row(h: &Harness, language: Language) -> Row {
    let label = language.tr(AVERAGE_LABEL_KEY);
    quick_buttons(h, language).into_iter().find(|row| row.label == label).unwrap_or_else(|| {
        panic!(
            "{language:?}: the panel lists a fixed Average row; buttons: {:?}",
            quick_buttons(h, language).iter().map(|r| r.label.as_str()).collect::<Vec<_>>()
        )
    })
}

/// ArrowDown until the Average row is the highlighted one. Bounded so a missing
/// row fails here (RED) instead of looping.
fn average_choose_with_keys(h: &mut Harness, language: Language) {
    let label = language.tr(AVERAGE_LABEL_KEY);
    for _ in 0..10 {
        press(h, Key::ArrowDown);
        let rows = quick_buttons(h, language);
        let selected: Vec<&Row> = rows.iter().filter(|row| row.selected).collect();
        assert!(selected.len() <= 1, "{language:?}: at most one row is highlighted while choosing Average");
        if selected.iter().any(|row| row.label == label) {
            assert!(h.state().dialog.as_ref().and_then(|d| d.quick_analysis_choice()).is_some(), "{language:?}: choosing Average sets a choice");
            return;
        }
    }
    panic!(
        "{language:?}: ArrowDown never highlights the Average row; buttons: {:?}",
        quick_buttons(h, language).iter().map(|r| r.label.as_str()).collect::<Vec<_>>()
    );
}

fn redo_once(h: &mut Harness) {
    h.state_mut().run("edit.redo", json!({})).unwrap();
    h.run_steps(3);
}

fn assert_average_disabled(h: &mut Harness, language: Language, target: &str, reason: Option<&str>, what: &str) {
    let before = snapshot(h);
    let row = average_row(h, language);
    let description = row.description.as_deref().unwrap_or_else(|| panic!("{what}: the Average row has an accessible description"));
    assert!(description.contains(target), "{what}: the disabled Average row still names its target {target:?}: {description:?}");
    if let Some(reason_en) = reason {
        let shown = language.tr(reason_en);
        assert!(description.contains(shown), "{what}: the Average row shows its reason {reason_en:?} ({shown:?}): {description:?}");
    }
    average_choose_with_keys(h, language);
    assert!(button_by_label(h, language, language.tr("Run")).disabled, "{what}: Run is disabled for the unavailable Average row");
    press(h, Key::Enter);
    assert!(h.state().dialog.as_ref().is_some_and(|d| d.in_quick_analysis()), "{what}: Enter on the disabled Average row keeps the panel open");
    assert_unchanged(h, &before, what);
}

#[test]
fn average_row_is_second_confirms_once_undoes_and_redoes() {
    for language in [Language::En, Language::Zh] {
        let mut h = harness_with(average_two_column_session(), language, vec2(1200.0, 800.0), 100);
        open_quick_analysis_basic(&mut h, language);
        // Display order is fixed: Sum, Average, Conditional Formatting, Table, Chart.
        // (This selection is multi-row, so no optional sparkline is listed.)
        let wanted: Vec<String> =
            ["Sum", "Average", "Conditional Formatting", "Table", "Chart"].iter().map(|key| language.tr(key).to_string()).collect();
        let shown: Vec<String> = quick_buttons(&h, language).into_iter().filter(|row| wanted.contains(&row.label)).map(|row| row.label).collect();
        assert_eq!(shown, wanted, "{language:?}: Average sits directly after Sum, other rows keep their order");
        let _ = average_row(&h, language); // panics (RED) while the row does not exist
        average_choose_with_keys(&mut h, language);
        let before = snapshot(&h);
        assert!(!before.dirty, "{language:?}: the fixture starts clean");
        press(&mut h, Key::Enter);
        assert!(h.state().dialog.is_none(), "{language:?}: a confirmed Average closes the panel");
        let after = assert_ran_once(&h, &before, "formulas.autoSum", "Average confirm");
        assert_eq!(
            after.journal.last().and_then(|(_, params)| params.get("function")),
            Some(&json!("AVERAGE")),
            "{language:?}: Average runs AutoSum with function AVERAGE, never the Sum arm: {:?}",
            after.journal.last()
        );
        assert_eq!(after.tables, before.tables, "{language:?}: Average adds no table");
        assert_eq!(after.charts, before.charts, "{language:?}: Average adds no chart");
        assert_eq!(after.rules, before.rules, "{language:?}: Average adds no rule");
        assert_eq!(
            active_sheet_values(&h, &["A4", "B4"]),
            vec![("A4".to_string(), Value::Number(20.0)), ("B4".to_string(), Value::Number(200.0))],
            "{language:?}: one undo step writes each column's average below the selection"
        );
        let sheet = h.state().session.active().unwrap().wb.active().unwrap();
        for (a1, expect) in [("A4", "AVERAGE(A1:A3)"), ("B4", "AVERAGE(B1:B3)")] {
            let cell = CellRef::parse(a1).unwrap();
            assert!(
                sheet.cell(cell).and_then(|c| c.formula).is_some_and(|f| f.text_at(cell).is_some_and(|t| t.contains(expect))),
                "{language:?}: {a1} carries ={expect}"
            );
        }
        undo_once(&mut h);
        assert_eq!(
            active_sheet_values(&h, &["A4", "B4"]),
            vec![("A4".to_string(), Value::Empty), ("B4".to_string(), Value::Empty)],
            "{language:?}: one undo clears the averages"
        );
        assert_eq!(h.state().session.active().unwrap().undo.len(), before.undo, "{language:?}: the undo stack is back where it started");
        assert!(!h.state().session.active().unwrap().is_dirty(), "{language:?}: undoing the only edit returns to the clean fixture");
        assert_eq!(h.state().session.active().unwrap().selection, before.selection, "{language:?}: undo restores the selection");
        redo_once(&mut h);
        assert_eq!(
            active_sheet_values(&h, &["A4", "B4"]),
            vec![("A4".to_string(), Value::Number(20.0)), ("B4".to_string(), Value::Number(200.0))],
            "{language:?}: redo restores the averages"
        );
        assert_eq!(h.state().session.active().unwrap().selection, before.selection, "{language:?}: redo keeps the selection");
    }
}

#[test]
fn average_counts_only_numbers_under_a_text_header() {
    for language in [Language::En, Language::Zh] {
        let mut h = harness_with(average_bool_header_session(), language, vec2(1200.0, 800.0), 100);
        open_quick_analysis_basic(&mut h, language);
        average_choose_with_keys(&mut h, language);
        let before = snapshot(&h);
        press(&mut h, Key::Enter);
        assert!(h.state().dialog.is_none(), "{language:?}: a confirmed Average closes the panel");
        let _ = assert_ran_once(&h, &before, "formulas.autoSum", "Average confirm");
        assert_eq!(
            active_sheet_values(&h, &["B5"]),
            vec![("B5".to_string(), Value::Number(20.0))],
            "{language:?}: the text header and the boolean are ignored, (10+30)/2"
        );
        undo_once(&mut h);
        redo_once(&mut h);
        assert_eq!(active_sheet_values(&h, &["B5"]), vec![("B5".to_string(), Value::Number(20.0))], "{language:?}: redo restores the average");
    }
}

#[test]
fn average_blank_last_row_writes_into_the_last_row() {
    for language in [Language::En, Language::Zh] {
        let mut h = harness_with(average_blank_last_row_session(), language, vec2(1200.0, 800.0), 100);
        open_quick_analysis_basic(&mut h, language);
        average_choose_with_keys(&mut h, language);
        let before = snapshot(&h);
        press(&mut h, Key::Enter);
        assert!(h.state().dialog.is_none(), "{language:?}: a confirmed Average closes the panel");
        let _ = assert_ran_once(&h, &before, "formulas.autoSum", "Average confirm");
        assert_eq!(
            active_sheet_values(&h, &["B5"]),
            vec![("B5".to_string(), Value::Number(20.0))],
            "{language:?}: the blank last row receives the average instead of the row below"
        );
        let sheet = h.state().session.active().unwrap().wb.active().unwrap();
        let b5 = CellRef::parse("B5").unwrap();
        assert!(
            sheet.cell(b5).and_then(|c| c.formula).is_some_and(|f| f.text_at(b5).is_some_and(|t| t.contains("AVERAGE(B1:B4)"))),
            "{language:?}: B5 averages only the data rows above the blank last row"
        );
        undo_once(&mut h);
        assert_eq!(active_sheet_values(&h, &["B5"]), vec![("B5".to_string(), Value::Empty)], "{language:?}: one undo clears the written last row");
        redo_once(&mut h);
        assert_eq!(active_sheet_values(&h, &["B5"]), vec![("B5".to_string(), Value::Number(20.0))], "{language:?}: redo rewrites the last row");
    }
}

#[test]
fn average_styled_empty_target_keeps_its_style() {
    for language in [Language::En, Language::Zh] {
        let mut h = harness_with(average_styled_target_session(), language, vec2(1200.0, 800.0), 100);
        let (styled_id, styled_bold) = {
            let d = h.state().session.active().unwrap();
            let sh = d.wb.active().unwrap();
            let id = sh.style_id(CellRef::parse("B5").unwrap());
            (id, d.wb.styles.get(id).font.bold)
        };
        assert!(styled_bold, "{language:?}: the fixture target cell really is styled (bold) but empty");
        open_quick_analysis_basic(&mut h, language);
        average_choose_with_keys(&mut h, language);
        let before = snapshot(&h);
        press(&mut h, Key::Enter);
        assert!(h.state().dialog.is_none(), "{language:?}: a styled empty target does not block Average");
        let _ = assert_ran_once(&h, &before, "formulas.autoSum", "Average confirm");
        assert_eq!(
            active_sheet_values(&h, &["B5"]),
            vec![("B5".to_string(), Value::Number(20.0))],
            "{language:?}: the styled target receives the average"
        );
        let check_style = |h: &Harness, what: &str| {
            let d = h.state().session.active().unwrap();
            let sh = d.wb.active().unwrap();
            assert_eq!(sh.style_id(CellRef::parse("B5").unwrap()), styled_id, "{language:?}: {what}: B5 keeps its style entry");
            assert!(d.wb.styles.get(styled_id).font.bold, "{language:?}: {what}: B5 stays bold");
        };
        check_style(&h, "after confirm");
        undo_once(&mut h);
        check_style(&h, "after undo");
        redo_once(&mut h);
        check_style(&h, "after redo");
        assert_eq!(
            active_sheet_values(&h, &["B5"]),
            vec![("B5".to_string(), Value::Number(20.0))],
            "{language:?}: redo restores the average in the styled cell"
        );
    }
}

#[test]
fn average_row_confirms_by_mouse_click_and_run_button() {
    for language in [Language::En, Language::Zh] {
        let mut h = harness_with(average_session(), language, vec2(1200.0, 800.0), 100);
        open_quick_analysis_basic(&mut h, language);
        let row = average_row(&h, language).rect;
        click_at(&mut h, row.center());
        let selected = quick_buttons(&h, language).into_iter().filter(|r| r.selected).collect::<Vec<_>>();
        assert_eq!(selected.len(), 1, "{language:?}: clicking Average highlights exactly one row");
        assert_eq!(selected[0].label, language.tr(AVERAGE_LABEL_KEY), "{language:?}: clicking the Average row selects it");
        let before = snapshot(&h);
        let run = button_by_label(&h, language, language.tr("Run"));
        assert!(!run.disabled, "{language:?}: Run is enabled for the usable Average row");
        click_at(&mut h, run.rect.center());
        assert!(h.state().dialog.is_none(), "{language:?}: clicking Run closes the panel");
        let after = assert_ran_once(&h, &before, "formulas.autoSum", "Average Run button");
        assert_eq!(
            after.journal.last().and_then(|(_, params)| params.get("function")),
            Some(&json!("AVERAGE")),
            "{language:?}: Run executes Average, never Sum"
        );
        assert_eq!(active_sheet_values(&h, &["B5"]), vec![("B5".to_string(), Value::Number(20.0))], "{language:?}: mouse confirm writes the average");
        undo_once(&mut h);
        assert_eq!(active_sheet_values(&h, &["B5"]), vec![("B5".to_string(), Value::Empty)], "{language:?}: one undo removes it");
        redo_once(&mut h);
        assert_eq!(active_sheet_values(&h, &["B5"]), vec![("B5".to_string(), Value::Number(20.0))], "{language:?}: redo brings it back");
    }
}

#[test]
fn average_open_hover_choose_and_escape_change_nothing() {
    for language in [Language::En, Language::Zh] {
        let mut h = harness_with(average_session(), language, vec2(1200.0, 800.0), 100);
        let before = snapshot(&h);
        open_quick_analysis_basic(&mut h, language);
        assert_unchanged(&h, &before, "opening the panel with a usable Average row");
        let row = average_row(&h, language).rect;
        hover_at(&mut h, row.center());
        assert_unchanged(&h, &before, "hovering the Average row");
        average_choose_with_keys(&mut h, language);
        assert_unchanged(&h, &before, "choosing the Average row");
        press(&mut h, Key::Escape);
        assert!(h.state().dialog.is_none(), "{language:?}: Escape closes the panel");
        assert_unchanged(&h, &before, "Escape after choosing Average");
        assert_focus_on_grid(&h, "Average Escape");
    }
}

#[test]
fn average_stale_selection_refuses_execution_and_changes_nothing() {
    for language in [Language::En, Language::Zh] {
        let mut h = harness_with(average_session(), language, vec2(1200.0, 800.0), 100);
        open_quick_analysis_basic(&mut h, language);
        average_choose_with_keys(&mut h, language);
        // Changing the selection after opening invalidates the pinned plan.
        h.state_mut().run("selection.set", json!({"range": "B1:B3"})).unwrap();
        h.run_steps(3);
        let before = snapshot(&h);
        press(&mut h, Key::Enter);
        assert!(h.state().dialog.as_ref().is_some_and(|d| d.in_quick_analysis()), "{language:?}: a stale Average plan leaves the panel open");
        assert_eq!(
            h.state().dialog.as_ref().and_then(|d| d.quick_analysis_notice()),
            Some(STALE_PLAN_NOTICE),
            "{language:?}: the panel reports why it refused to run Average"
        );
        assert_unchanged(&h, &before, "confirm Average with a stale plan");
    }
}

#[test]
fn average_disabled_when_a_column_has_no_numbers() {
    for language in [Language::En, Language::Zh] {
        // Mixed table: the Sales column is numeric but the Region column is all text,
        // so Average would write #DIV/0! under it. The row stays listed with its reason.
        let mut h = harness_with(mixed_session(), language, vec2(1200.0, 800.0), 100);
        open_quick_analysis_basic(&mut h, language);
        assert_average_disabled(&mut h, language, "A5:B5", Some(R_AVG_COLUMN), "mixed text column");
        press(&mut h, Key::Escape);

        // No numbers anywhere: same per-column reason, Sum keeps its own reason.
        let mut h = harness_with(text_only_session(), language, vec2(1200.0, 800.0), 100);
        open_quick_analysis_basic(&mut h, language);
        assert_average_disabled(&mut h, language, "A4:B4", Some(R_AVG_COLUMN), "text-only selection");
    }
}

#[test]
fn average_disabled_when_source_has_formula_or_error() {
    for language in [Language::En, Language::Zh] {
        let mut h = harness_with(average_formula_session(), language, vec2(1200.0, 800.0), 100);
        open_quick_analysis_basic(&mut h, language);
        assert_average_disabled(&mut h, language, "B5", Some(R_AVG_FORMULA), "formula source");
        press(&mut h, Key::Escape);

        let mut h = harness_with(average_error_session(), language, vec2(1200.0, 800.0), 100);
        open_quick_analysis_basic(&mut h, language);
        assert_average_disabled(&mut h, language, "B5", Some(R_AVG_FORMULA), "error source (a formula)");
    }
}

#[test]
fn average_disabled_when_target_is_occupied() {
    for language in [Language::En, Language::Zh] {
        let cases: Vec<(&str, Session, Option<&str>)> = vec![
            ("target value", average_target_value_session(false), Some(R_AVG_OVERWRITE)),
            ("target formula", average_target_value_session(true), Some(R_AVG_OVERWRITE)),
            ("target table", average_target_table_session(), Some(R_AVG_TABLE)),
            ("target sparkline", average_target_sparkline_session(), None),
            ("target chart anchor", average_target_chart_session(), None),
        ];
        for (what, session, reason) in cases {
            let mut h = harness_with(session, language, vec2(1200.0, 800.0), 100);
            open_quick_analysis_basic(&mut h, language);
            assert_average_disabled(&mut h, language, "B5", reason, what);
            press(&mut h, Key::Escape);
            assert!(h.state().dialog.is_none(), "{language:?}: Escape closes the panel after the {what} case");
        }
    }
}

#[test]
fn average_narrow_window_keeps_label_and_keyboard_path() {
    for language in [Language::En, Language::Zh] {
        for dark in [false, true] {
            let mut h = harness_full(average_session(), language, vec2(640.0, 420.0), 200, dark, false);
            open_quick_analysis_basic(&mut h, language);
            // Choose first so the row is scrolled into the visible list, then assert painting.
            average_choose_with_keys(&mut h, language);
            assert_text_unclipped(&h, language.tr(AVERAGE_LABEL_KEY), "Average label at 640x420@200%");
            assert!(painted_containing(&h, "B5").is_some(), "{language:?} dark={dark}: the Average target is painted");
            let before = snapshot(&h);
            press(&mut h, Key::Enter);
            assert!(h.state().dialog.is_none(), "{language:?} dark={dark}: keyboard confirm works in the narrow window");
            let _ = assert_ran_once(&h, &before, "formulas.autoSum", "Average narrow confirm");
            assert_eq!(
                active_sheet_values(&h, &["B5"]),
                vec![("B5".to_string(), Value::Number(20.0))],
                "{language:?} dark={dark}: narrow confirm writes the average"
            );
        }
    }
}

#[test]
fn sparkline_styled_empty_target_confirms_and_keeps_its_style() {
    for language in [Language::En, Language::Zh] {
        let mut h = harness_with(sparkline_styled_target_session(), language, vec2(1200.0, 800.0), 100);
        let (styled_id, styled_bold) = {
            let d = h.state().session.active().unwrap();
            let sh = d.wb.active().unwrap();
            let id = sh.style_id(CellRef::parse("F2").unwrap());
            (id, d.wb.styles.get(id).font.bold)
        };
        assert!(styled_bold, "{language:?}: the fixture sparkline target really is styled (bold) but empty");
        open_quick_analysis_basic(&mut h, language);
        let row = sparkline_rows(&h, language).into_iter().find(|r| r.label == language.tr(SPARKLINE_LABEL_KEY));
        assert!(row.is_some(), "{language:?}: a styled empty target still lists the sparkline action");
        sparkline_choose_with_keys(&mut h, language);
        let before = snapshot(&h);
        press(&mut h, Key::Enter);
        assert!(h.state().dialog.is_none(), "{language:?}: a confirmed sparkline closes the panel");
        let _ = assert_ran_once(&h, &before, "insert.sparkline", "Sparkline styled confirm");
        let check_style = |h: &Harness, what: &str| {
            let d = h.state().session.active().unwrap();
            let sh = d.wb.active().unwrap();
            assert_eq!(sh.value(CellRef::parse("F2").unwrap()), Value::Empty, "{language:?}: {what}: F2 value stays empty");
            assert_eq!(sh.style_id(CellRef::parse("F2").unwrap()), styled_id, "{language:?}: {what}: F2 keeps its style entry");
            assert!(d.wb.styles.get(styled_id).font.bold, "{language:?}: {what}: F2 stays bold");
        };
        check_style(&h, "after confirm");
        assert_eq!(sparkline_model(&h).len(), 1, "{language:?}: exactly one sparkline is inserted on the styled cell");
        undo_once(&mut h);
        check_style(&h, "after undo");
        assert!(sparkline_model(&h).is_empty(), "{language:?}: one undo removes the sparkline");
        redo_once(&mut h);
        check_style(&h, "after redo");
        assert_eq!(sparkline_model(&h).len(), 1, "{language:?}: redo brings the sparkline back on the styled cell");
    }
}

// E-final pivot row (test-first): the panel's last row is an unambiguous
// two-column pivot (first column groups, second column sums) prepared as a
// one-shot plan at preview time and consumed exactly once on confirmation.

const PIVOT_LABEL_KEY: &str = "PivotTable";
const PIVOT_EFFECT_KEY: &str = "Creates a pivot table on a new worksheet at A3.";
const R_PIVOT_SHAPE: &str = "A pivot table here needs exactly two columns: a category column and a numeric column.";
const R_PIVOT_SUM: &str = "The pivot sum column must contain numbers only.";
const R_PIVOT_HEADER: &str = "The pivot source needs unique, non-blank text headers.";

fn pivot_rows(h: &Harness, language: Language) -> Vec<Row> {
    let label = language.tr(PIVOT_LABEL_KEY);
    quick_buttons(h, language).into_iter().filter(|row| row.label == label).collect()
}

fn pivot_total(h: &Harness) -> usize {
    h.state().session.active().unwrap().wb.sheets.iter().map(|sh| sh.pivots.len()).sum()
}

fn pivot_choose_with_end(h: &mut Harness, language: Language) {
    press(h, Key::End);
    let rows = pivot_rows(h, language);
    assert_eq!(rows.len(), 1, "{language:?}: the pivot row is listed");
    let choice = h.state().dialog.as_ref().and_then(|d| d.quick_analysis_choice());
    assert!(choice.is_some_and(|index| rows[0].selected || index >= 5), "{language:?}: End selects the last (pivot) row, choice={choice:?}");
    assert!(rows[0].selected, "{language:?}: the pivot row is highlighted after End");
}

fn three_col_session() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Region", "Sales", "Note"], ["East", 10, "x"], ["West", 20, "y"]]})).unwrap();
    s.execute("selection.set", json!({"range": "A1:C3"})).unwrap();
    settle_fixture(&mut s);
    s
}

fn long_header_session() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    let long_header = "r".repeat(129);
    s.execute("range.setValues", json!({"range": "A1", "values": [[long_header, "Sales"], ["East", 10], ["West", 20]]})).unwrap();
    s.execute("selection.set", json!({"range": "A1:B3"})).unwrap();
    settle_fixture(&mut s);
    s
}

fn chinese_two_col_session() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [["区域", "销售额"], ["华东", 10], ["华西", 20], ["华北", 30]]})).unwrap();
    s.execute("selection.set", json!({"range": "A1:B4"})).unwrap();
    settle_fixture(&mut s);
    s
}

fn two_col_session(data_rows: usize) -> Session {
    let mut s = Session::new();
    s.new_workbook();
    let mut values: Vec<Json> = vec![json!(["Region", "Sales"])];
    for _ in 0..data_rows {
        values.push(json!(["East", 10]));
    }
    s.execute("range.setValues", json!({"range": "A1", "values": values})).unwrap();
    let last_row = data_rows + 1;
    s.execute("selection.set", json!({"range": format!("A1:B{last_row}")})).unwrap();
    settle_fixture(&mut s);
    s
}

#[test]
fn pivot_row_is_last_shows_source_fields_and_destination_and_confirms_once() {
    for language in [Language::En, Language::Zh] {
        let mut h = harness_with(mixed_session(), language, vec2(1200.0, 800.0), 100);
        open_quick_analysis_basic(&mut h, language);
        assert_eq!(pivot_rows(&h, language).len(), 1, "{language:?}: the unambiguous two-column selection lists the pivot row");
        assert!(painted_containing(&h, "A1:B4").is_some(), "{language:?}: the pivot row shows the exact source range");
        assert!(painted_containing(&h, "Region").is_some(), "{language:?}: the pivot row shows the group column");
        assert!(painted_containing(&h, "Sales").is_some(), "{language:?}: the pivot row shows the sum column");
        let effect = language.tr(PIVOT_EFFECT_KEY);
        assert!(painted_containing(&h, effect).is_some(), "{language:?}: the pivot row shows the new-worksheet A3 destination");
        pivot_choose_with_end(&mut h, language);
        let before = snapshot(&h);
        assert!(!before.dirty, "{language:?}: the fixture starts clean");
        press(&mut h, Key::Enter);
        assert!(h.state().dialog.is_none(), "{language:?}: a confirmed pivot closes the panel");
        let after = snapshot(&h);
        assert_eq!(after.journal.len(), before.journal.len() + 1, "{language:?}: exactly one command runs");
        assert_eq!(after.journal.last().map(|(id, _)| id.as_str()), Some("insert.pivotTable"), "{language:?}: the pivot command ran once");
        assert_eq!(after.undo, before.undo + 1, "{language:?}: one undo step");
        assert_eq!(h.state().session.active().unwrap().wb.sheets.len(), 2, "{language:?}: the pivot lands on a new worksheet");
        assert_eq!(pivot_total(&h), 1, "{language:?}: exactly one pivot table is created");
        h.run_steps(4);
        // The engine inserts the pivot worksheet before the source sheet and
        // makes it active (pinned engine-side by the E2f probe). Its rendered
        // report shows the summed values under the "Sum of Sales" header at
        // the A3 anchor: the three group sums plus the grand total.
        let pivot_sheet = h.state().session.active().unwrap().wb.active().unwrap().clone();
        assert_eq!(pivot_sheet.value(CellRef::new(2, 1)), Value::Text("Sum of Sales".into()), "{language:?}: the report header names the sum field");
        let rendered: std::collections::BTreeSet<i64> = (3..=6)
            .filter_map(|row| match pivot_sheet.value(CellRef::new(row, 1)) {
                Value::Number(n) => Some(n as i64),
                _ => None,
            })
            .collect();
        assert_eq!(rendered, std::collections::BTreeSet::from([10, 20, 30, 60]), "{language:?}: the grouped sums and grand total render at A3");
        // F4 must not replay the typed confirmation (not even a previous action).
        let journal_before_f4 = h.state().session.journal.len();
        press(&mut h, Key::F4);
        assert_eq!(pivot_total(&h), 1, "{language:?}: F4 does not build a second pivot");
        assert_eq!(h.state().session.active().unwrap().wb.sheets.len(), 2, "{language:?}: F4 adds no worksheet");
        assert_eq!(h.state().session.journal.len(), journal_before_f4, "{language:?}: F4 dispatched nothing");
        undo_once(&mut h);
        assert_eq!(pivot_total(&h), 0, "{language:?}: one undo removes the pivot");
        assert_eq!(h.state().session.active().unwrap().wb.sheets.len(), 1, "{language:?}: one undo removes the new worksheet");
        assert_eq!(h.state().session.active().unwrap().selection, before.selection, "{language:?}: undo restores the selection");
        redo_once(&mut h);
        assert_eq!(pivot_total(&h), 1, "{language:?}: redo brings the pivot back");
    }
}

#[test]
fn pivot_row_confirms_by_mouse_click_and_run_button() {
    let language = Language::En;
    let mut h = harness_with(mixed_session(), language, vec2(1200.0, 800.0), 100);
    open_quick_analysis_basic(&mut h, language);
    let row = pivot_rows(&h, language).pop().expect("the pivot row is listed");
    click_at(&mut h, row.rect.center());
    assert!(pivot_rows(&h, language)[0].selected, "clicking the pivot row selects it");
    let run = button_by_label(&h, language, language.tr("Run"));
    click_at(&mut h, run.rect.center());
    assert!(h.state().dialog.is_none(), "the Run button confirms the pivot and closes the panel");
    assert_eq!(pivot_total(&h), 1, "exactly one pivot table is created by mouse");
}

#[test]
fn pivot_row_refuses_three_columns_with_reason_and_no_side_effects() {
    for language in [Language::En, Language::Zh] {
        let mut h = harness_with(three_col_session(), language, vec2(1200.0, 800.0), 100);
        open_quick_analysis_basic(&mut h, language);
        assert!(pivot_rows(&h, language).is_empty(), "{language:?}: a three-column selection lists no pivot row");
        let before = snapshot(&h);
        press(&mut h, Key::End);
        press(&mut h, Key::Home);
        let painted = assert_text_unclipped(&h, language.tr(R_PIVOT_SHAPE), "pivot shape refusal");
        assert!(dialog_rect(&h, "commandSearch").intersects(painted.rect), "{language:?}: the refusal is painted inside the panel");
        assert!(quick_buttons(&h, language).iter().all(|row| row.label != language.tr(R_PIVOT_SHAPE)), "{language:?}: the refusal is not a button");
        assert_eq!(pivot_total(&h), 0, "{language:?}: no pivot is created");
        assert_unchanged(&h, &before, "pivot shape refusal navigation");
        press(&mut h, Key::Escape);
        assert_focus_on_grid(&h, "pivot shape refusal Escape");
    }
}

#[test]
fn pivot_row_refuses_text_sum_column_and_long_header_with_reasons() {
    for language in [Language::En, Language::Zh] {
        let mut h = harness_with(text_only_session(), language, vec2(1200.0, 800.0), 100);
        open_quick_analysis_basic(&mut h, language);
        assert!(pivot_rows(&h, language).is_empty(), "{language:?}: a text sum column lists no pivot row");
        assert_text_unclipped(&h, language.tr(R_PIVOT_SUM), "pivot sum refusal");
        assert_eq!(pivot_total(&h), 0, "{language:?}: no pivot is created for a text sum column");
        press(&mut h, Key::Escape);

        let mut h = harness_with(long_header_session(), language, vec2(1200.0, 800.0), 100);
        open_quick_analysis_basic(&mut h, language);
        assert!(pivot_rows(&h, language).is_empty(), "{language:?}: an over-long header lists no pivot row");
        assert_text_unclipped(&h, language.tr(R_PIVOT_HEADER), "pivot header refusal");
        assert_eq!(pivot_total(&h), 0, "{language:?}: no pivot is created for a long header");
        press(&mut h, Key::Escape);
    }
}

#[test]
fn pivot_row_is_readable_at_640x420_200_with_chinese_headers() {
    for language in [Language::En, Language::Zh] {
        let mut h = harness_with(chinese_two_col_session(), language, vec2(640.0, 420.0), 200);
        open_quick_analysis_basic(&mut h, language);
        pivot_choose_with_end(&mut h, language);
        assert_text_unclipped(&h, language.tr(PIVOT_LABEL_KEY), "narrow pivot row label");
        assert_text_unclipped(&h, "区域", "narrow pivot group field");
        assert_text_unclipped(&h, "销售额", "narrow pivot sum field");
        assert_text_unclipped(&h, "A1:B4", "narrow pivot source range");
        press(&mut h, Key::Escape);
        assert!(h.state().dialog.is_none(), "{language:?}: Escape closes the narrow panel");
        assert_focus_on_grid(&h, "narrow pivot Escape");
    }
}

#[test]
fn pivot_confirm_fails_closed_when_sheet_is_protected_after_preview() {
    for language in [Language::En, Language::Zh] {
        let mut h = harness_with(mixed_session(), language, vec2(1200.0, 800.0), 100);
        open_quick_analysis_basic(&mut h, language);
        pivot_choose_with_end(&mut h, language);
        h.state_mut().run("review.protectSheet", json!({"selectLockedCells": false})).unwrap();
        h.run_steps(3);
        let before = snapshot(&h);
        press(&mut h, Key::Enter);
        assert!(h.state().dialog.as_ref().is_some_and(|d| d.in_quick_analysis()), "{language:?}: a protected confirm leaves the panel open");
        assert!(h.state().dialog.as_ref().and_then(|d| d.quick_analysis_notice()).is_some(), "{language:?}: the panel reports the refusal");
        assert_eq!(pivot_total(&h), 0, "{language:?}: no pivot is created on a protected sheet");
        assert_unchanged(&h, &before, "protected pivot confirm");
        press(&mut h, Key::Escape);
    }
}

#[test]
fn pivot_confirm_refuses_structure_protection_that_keeps_the_cached_generation() {
    // The workbook-structure protection bit flipped directly, without a
    // revision bump or sheet replacement: the cached plan generation still
    // matches, so only the confirm-time live revalidation can refuse.
    let language = Language::En;
    let mut h = harness_with(mixed_session(), language, vec2(1200.0, 800.0), 100);
    open_quick_analysis_basic(&mut h, language);
    pivot_choose_with_end(&mut h, language);
    let revision_before = h.state().session.active().unwrap().revision;
    {
        let doc = h.state_mut().session.doc_mut().unwrap();
        Arc::make_mut(&mut doc.wb).protected_structure = true;
    }
    assert_eq!(h.state().session.active().unwrap().revision, revision_before, "the protection flip keeps the revision");
    h.run_steps(3);
    let journal_before = h.state().session.journal.len();
    press(&mut h, Key::Enter);
    assert!(h.state().dialog.as_ref().is_some_and(|d| d.in_quick_analysis()), "the panel stays open on refusal");
    assert!(h.state().dialog.as_ref().and_then(|d| d.quick_analysis_notice()).is_some(), "the panel reports the refusal");
    assert_eq!(pivot_total(&h), 0, "no pivot is created under structure protection");
    assert_eq!(h.state().session.journal.len(), journal_before, "the refused confirm dispatches nothing");
    press(&mut h, Key::Escape);
}

#[test]
fn pivot_row_respects_the_50k_selection_budget() {
    let language = Language::En;
    // 2 columns x 25,000 rows = 50,000 cells: inside the budget, pivot listed.
    let mut h = harness_with(two_col_session(24_999), language, vec2(1200.0, 800.0), 100);
    open_quick_analysis_basic(&mut h, language);
    assert_eq!(pivot_rows(&h, language).len(), 1, "a 50,000-cell two-column selection lists the pivot row");
    press(&mut h, Key::Escape);
    // 2 columns x 25,001 rows = 50,002 cells: over the budget, no pivot row.
    let mut h = harness_with(two_col_session(25_000), language, vec2(1200.0, 800.0), 100);
    open_quick_analysis_basic(&mut h, language);
    assert!(pivot_rows(&h, language).is_empty(), "a 50,002-cell selection lists no pivot row");
    assert_text_unclipped(&h, language.tr("The selection is larger than 50,000 cells."), "pivot over-budget refusal");
    assert_eq!(pivot_total(&h), 0, "no pivot is created over the budget");
    press(&mut h, Key::Escape);
}
