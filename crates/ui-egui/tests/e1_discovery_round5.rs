//! Round 5 E1 discovery: the command search is the discovery surface for a real command.
//!
//! Searching for Conditional Formatting and confirming `home.conditionalFormat` must land on the
//! same New Formatting Rule form as Home › Styles › Conditional Formatting › New Rule…, without
//! applying a rule or touching the workbook. The sheet is a loaded sample, so the test also covers
//! a real populated selection.

use std::sync::Arc;

use cella_engine::cmd::CommandInfo;
use cella_engine::core::{CellRef, Value};
use cella_engine::model::Workbook;
use cella_engine::{Selection, Session};
use cella_ui_egui::SheetApp;
use cella_ui_egui::dialogs::Field;
use cella_ui_egui::i18n::Language;
use egui::accesskit::Role;
use egui::os::OperatingSystem;
use egui::{Event, Key, Modifiers, Pos2, Rect, Shape, Vec2, vec2};
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use serde_json::{Value as Json, json};

type Harness = egui_kittest::Harness<'static, SheetApp>;

const QUERY: &str = "条件格式";
const COMMAND: &str = "home.conditionalFormat";
/// C's original result set for this query: one exact hit, in this order.
const EXPECTED_IDS: [&str; 1] = [COMMAND];

fn session() -> Session {
    let mut s = Session::new();
    s.execute("file.new", json!({"sample": "sales"})).expect("the built-in sales workbook");
    s.execute("selection.set", json!({"range": "B4:C5"})).expect("a populated rectangular selection");
    s
}

/// A populated rectangular workbook with no table, so all six whitelisted command families
/// can apply to the selection.
fn applicable_session() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Region", "Q1"], ["East", 10], ["West", 20]]})).unwrap();
    s.execute("selection.set", json!({"range": "A1:B3"})).unwrap();
    s
}

/// A non-empty text block: AutoSum and Recommended Charts are enabled but not applicable.
fn text_only_session() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Name", "City"], ["East", "West"]]})).unwrap();
    s.execute("selection.set", json!({"range": "A1:B2"})).unwrap();
    s
}

fn harness_with(session: Session, language: Language, size: Vec2, scale: u16) -> Harness {
    let mut app = SheetApp::new(session, Default::default());
    app.ui.language = language;
    app.ui.interface_scale = scale;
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

fn harness(session: Session) -> Harness {
    harness_with(session, Language::Zh, vec2(1200.0, 800.0), 100)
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

fn clear_query(h: &mut Harness) {
    let chars = h.state().dialog.as_ref().map(|d| d.search.chars().count()).unwrap_or(0);
    for _ in 0..chars {
        h.key_press(Key::Backspace);
        h.run_steps(1);
    }
    assert_eq!(h.state().dialog.as_ref().map(|d| d.search.as_str()), Some(""), "Backspace clears the query");
}

/// The first frames of a newly opened form are its sizing pass: its buttons can still move under
/// the pointer after the dialog state exists. Wait until the button's drawn rect is stable before
/// queueing a pointer click at its centre.
fn settle_button(h: &mut Harness, label: &str) -> Rect {
    let mut last = None;
    for _ in 0..12 {
        let rect = h.get_by_role_and_label(Role::Button, label).rect();
        if last == Some(rect) {
            return rect;
        }
        last = Some(rect);
        h.run_steps(1);
    }
    panic!("the {label:?} button kept moving while the dialog settled");
}

fn dialog_rect(h: &Harness, name: &str) -> Rect {
    h.ctx.memory(|m| m.area_rect(egui::Id::unique("dialog").with(name))).expect("the dialog has drawn a window")
}

#[derive(Clone, Debug)]
struct Row {
    rect: Rect,
    label: String,
    description: Option<String>,
    disabled: bool,
    selected: bool,
}

/// The button rows inside the command-search window, in top-to-bottom order. A row's accessible
/// name is the action label; its description is `label — path [· shortcut] [· marker sentence]
/// [· reason]`.
fn result_rows(h: &Harness) -> Vec<Row> {
    let title = h.state().dialog.as_ref().map(|d| h.state().ui.language.tr(&d.title).to_string()).expect("a dialog is open");
    let dialog = dialog_rect(h, "commandSearch");
    let close = h.state().ui.language.tr("Close").to_string();
    let window = h
        .query_all_by(|n| n.role() == Role::Window && n.label().as_deref() == Some(title.as_str()))
        .next()
        .unwrap_or_else(|| panic!("the command-search window {title:?} is in the accessibility tree"));
    let mut rows: Vec<(Rect, Row)> = window
        .children_recursive()
        // kittest's Node::rect panics for nodes without a bounding box (text-edit internals, wrappers).
        .filter(|n| n.accesskit_node().bounding_box().is_some())
        .filter_map(|n| {
            let node = n.accesskit_node();
            if node.role() != Role::Button {
                return None;
            }
            let label = node.label()?;
            if label.trim().is_empty() || label == close || !dialog.intersects(n.rect()) {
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

fn command_by_id(h: &Harness, id: &str) -> CommandInfo {
    h.state().session.commands().into_iter().find(|c| c.id == id).unwrap_or_else(|| panic!("missing command {id}"))
}

fn command_description(language: Language, command: &CommandInfo, marker_full: Option<&str>) -> Option<String> {
    let mut detail = command.menu.iter().map(|m| language.tr(m)).collect::<Vec<_>>().join(" › ");
    if let Some(shortcut) = command.shortcut {
        if !detail.is_empty() {
            detail.push_str(" · ");
        }
        detail.push_str(shortcut);
    }
    if let Some(reason) = command.disabled_reason.as_deref().map(str::trim).filter(|reason| !reason.is_empty()) {
        if !detail.is_empty() {
            detail.push_str(" · ");
        }
        detail.push_str(reason);
    }
    if let Some(marker_full) = marker_full {
        if !detail.is_empty() {
            detail.push_str(" · ");
        }
        detail.push_str(marker_full);
    }
    (!detail.is_empty()).then(|| format!("{} — {detail}", language.tr(command.label)))
}

/// The lookup list for 条件格式 must stay the C result: the same one ID, menu path and empty
/// shortcut/reason as before this fixture started driving the command's dialog.
fn assert_conditional_formatting_hits(h: &Harness) {
    let language = h.state().ui.language;
    let marker_full = marker_text(language).1;
    let commands = h.state().session.commands();
    let rows = result_rows(h);
    assert_eq!(rows.len(), EXPECTED_IDS.len(), "query {QUERY:?} hit set changed: {:?}", rows.iter().map(|r| &r.label).collect::<Vec<_>>());

    let mut actual_ids = Vec::with_capacity(rows.len());
    for row in &rows {
        let matches: Vec<&str> = commands
            .iter()
            .filter(|command| {
                let label = language.tr(command.label);
                row.label.as_str() == label
                    && row.description == command_description(language, command, Some(marker_full))
                    && row.disabled == !command.enabled
            })
            .map(|command| command.id)
            .collect();
        assert_eq!(matches.len(), 1, "one registered command must own the row {:?}: {matches:?}", row.label);
        actual_ids.push(matches[0]);
    }
    assert_eq!(actual_ids.as_slice(), EXPECTED_IDS.as_slice(), "query {QUERY:?} hit IDs/order changed in C");

    let command = command_by_id(h, COMMAND);
    let label = language.tr(command.label);
    let path = command.menu.iter().map(|m| language.tr(m)).collect::<Vec<_>>().join(" › ");
    assert_eq!(label, QUERY);
    assert_eq!(path.as_str(), "开始 › 样式");
    assert_eq!(command.shortcut, None, "the hit's shortcut is unchanged");
    assert!(command.enabled, "the hit is enabled");
    assert_eq!(command.disabled_reason, None, "an enabled command has no disabled reason");
    assert!(!rows[0].disabled);
    let expected_description = command_description(language, &command, Some(marker_full)).expect("the hit paints a path and the marker sentence");
    assert_eq!(rows[0].description.as_deref(), Some(expected_description.as_str()), "the row keeps the C path plus the applicability sentence");
    assert_marked_row(h, &rows[0], language, &command, marker_normal(language));

    let dialog = h.state().dialog.as_ref().expect("the command search is still open");
    assert_eq!(dialog.search.as_str(), QUERY, "the query that produced the rows is the one being checked");
}

/// The Home menu's New Rule… handler opens `cfQuick` with
/// `{"type":"expression","title":"New Formatting Rule"}` (ribbon/home.rs). Its form is the shared
/// `Dialog::form` below; assert the search route reproduces that exact form and defaults.
fn assert_cf_quick_dialog(h: &Harness) {
    let dialog = h.state().dialog.as_ref().expect("the New Formatting Rule dialog is open");
    assert_eq!(dialog.name, "cfQuick");
    assert_eq!(dialog.title, "New Formatting Rule");
    assert_eq!(dialog.command, Some(COMMAND));
    assert_eq!(dialog.values.get("type"), Some(&json!("expression")));
    assert_eq!(dialog.values.get("preset"), Some(&json!("lightRedFillDarkRedText")));
    assert_eq!(dialog.values.get("period"), Some(&json!("today")));
    assert_eq!(dialog.values.get("operator"), Some(&Json::Null));
    assert_eq!(dialog.values.len(), 4, "Home's cfQuick defaults are unchanged: {:?}", dialog.values);
    assert_eq!(dialog.fields.len(), 2, "the New Rule form has the formula field and style choice");
    assert!(
        matches!(&dialog.fields[0], Field::Text { key: "formula", label: "Format values where this formula is true:" }),
        "the expression form uses Home's formula field: {:?}",
        dialog.fields
    );
    assert!(matches!(&dialog.fields[1], Field::Choice { key: "preset", .. }), "the form has Home's style choice: {:?}", dialog.fields);
}

struct State {
    uid: u64,
    workbook: Arc<Workbook>,
    cells: Vec<(CellRef, Value)>,
    rules: usize,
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
        rules: sh.cond_formats.len(),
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
    assert_eq!(after.rules, before.rules, "{what}: the conditional formatting rules changed");
    assert_eq!(after.selection, before.selection, "{what}: the selection changed");
    assert_eq!(after.journal, before.journal, "{what}: the command journal changed");
    assert_eq!(after.undo, before.undo, "{what}: the undo stack changed");
    assert_eq!(after.redo, before.redo, "{what}: the redo stack changed");
    assert_eq!(after.revision, before.revision, "{what}: the document revision changed");
    assert_eq!(after.dirty, before.dirty, "{what}: the dirty state changed");
    assert_eq!(after.message, before.message, "{what}: a message appeared");
}

#[derive(Clone, Debug)]
struct PaintedText {
    text: String,
    origin: Pos2,
    rect: Rect,
    clip: Rect,
}

fn painted_texts(h: &Harness) -> Vec<PaintedText> {
    fn walk(shape: &Shape, clip: Rect, out: &mut Vec<PaintedText>) {
        match shape {
            Shape::Text(text) => {
                out.push(PaintedText { text: text.galley.job.text.clone(), origin: text.pos, rect: text.visual_bounding_rect(), clip })
            }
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

fn row_painted_texts(h: &Harness, row: &Row) -> Vec<PaintedText> {
    // Row text is clipped to the row's own 20 px band. Background sheet, formula-bar and ribbon
    // shapes overlap that band on screen but carry their own, larger clip rectangles.
    painted_texts(h).into_iter().filter(|text| row.rect.contains(text.rect.center()) && row.rect.expand(0.75).contains_rect(text.clip)).collect()
}

fn painted_exact<'a>(texts: &'a [PaintedText], needle: &str) -> Option<&'a PaintedText> {
    texts.iter().find(|text| text.text == needle)
}

fn marker_text(language: Language) -> (&'static str, &'static str) {
    (language.tr("Applies"), language.tr("Applies to the current selection"))
}

fn marker_normal(language: Language) -> &'static str {
    language.tr("Applies to selection")
}

fn expected_shortcut(id: &str) -> Option<&'static str> {
    let mac = cfg!(target_os = "macos");
    match id {
        "formulas.autoSum" => cella_ui_egui::widgets::tooltip_shortcut("AutoSum", mac),
        "insert.table" => cella_ui_egui::widgets::tooltip_shortcut("Table", mac),
        _ => None,
    }
}

fn command_path(language: Language, command: &CommandInfo) -> String {
    command.menu.iter().map(|m| language.tr(m)).collect::<Vec<_>>().join(" › ")
}

fn assert_text_visible_inside(text: &PaintedText, row: &Row, what: &str) {
    assert!(text.rect.width() > 0.0, "{what}: the painted text has no width");
    assert!(row.rect.expand(0.75).contains_rect(text.rect), "{what}: {:?} is outside the row {:?}", text.rect, row.rect);
    assert!(text.clip.expand(0.75).contains_rect(text.rect), "{what}: {:?} is clipped by {:?}", text.rect, text.clip);
}

/// Picks the row's painted menu path by content: the full path, or a non-empty prefix plus the
/// ellipsis the row actually draws. Other shapes in the band (sheet cells, the formula bar, other
/// rows) are not this row's path and are ignored.
fn row_path_text<'a>(texts: &'a [PaintedText], path: &str) -> &'a PaintedText {
    let matches = |text: &PaintedText| {
        let prefix = text.text.trim_end_matches('…');
        text.text == path || (prefix.len() < text.text.len() && !prefix.is_empty() && path.starts_with(prefix))
    };
    texts.iter().find(|text| matches(text)).unwrap_or_else(|| {
        panic!("the row paints {path:?} or a non-empty prefix plus an ellipsis; candidates: {:?}", texts.iter().map(|t| &t.text).collect::<Vec<_>>())
    })
}

fn assert_marked_row(h: &Harness, row: &Row, language: Language, command: &CommandInfo, visible_marker: &str) {
    assert!(!row.disabled, "{} is enabled and applicable", command.id);
    let (marker_short, marker_full) = marker_text(language);
    let marker_normal = marker_normal(language);
    assert!(
        visible_marker == marker_normal || visible_marker == marker_short,
        "{}: expected a known selection marker tag, got {visible_marker:?}",
        command.id
    );
    let hidden_marker = if visible_marker == marker_normal { marker_short } else { marker_normal };
    let path = command_path(language, command);
    let shortcut = expected_shortcut(command.id);
    let description = row.description.as_deref().unwrap_or("");
    assert!(description.contains(marker_full), "{}: the accessible description carries {marker_full:?}: {description:?}", command.id);
    assert!(description.contains(path.as_str()), "{}: the full path {path:?} stays in the accessible description: {description:?}", command.id);
    if let Some(shortcut) = shortcut {
        assert!(description.contains(shortcut), "{}: the shortcut {shortcut:?} stays in the accessible description: {description:?}", command.id);
    }
    assert!((row.rect.height() - 20.0).abs() < 0.01, "{}: row height is 20, got {}", command.id, row.rect.height());

    let texts = row_painted_texts(h, row);
    let label_text = painted_exact(&texts, row.label.as_str()).unwrap_or_else(|| {
        panic!(
            "{}: the full label {:?} must be painted without an ellipsis; painted: {:?}",
            command.id,
            row.label,
            texts.iter().map(|t| &t.text).collect::<Vec<_>>()
        )
    });
    assert!(!label_text.text.ends_with('…'), "{}: a marked row keeps its whole label, not an ellipsis: {:?}", command.id, label_text.text);
    let marker_paint = painted_exact(&texts, visible_marker).unwrap_or_else(|| {
        panic!("{}: the visible marker {visible_marker:?} is painted: {:?}", command.id, texts.iter().map(|t| &t.text).collect::<Vec<_>>())
    });
    assert!(
        texts.iter().all(|text| text.text != hidden_marker),
        "{}: the other marker variant {hidden_marker:?} is not painted: {:?}",
        command.id,
        texts.iter().map(|t| &t.text).collect::<Vec<_>>()
    );
    let shortcut_text = shortcut.map(|shortcut| {
        painted_exact(&texts, shortcut).unwrap_or_else(|| {
            panic!("{}: the visible shortcut {shortcut:?} is painted: {:?}", command.id, texts.iter().map(|t| &t.text).collect::<Vec<_>>())
        })
    });
    let path_text = row_path_text(&texts, path.as_str());

    // F6: the label's own drawing clip must stop at least the row gap before the marker's layout
    // origin, so a label wider than the marker's available space cannot paint under the marker.
    let label_gap = marker_paint.origin.x - label_text.clip.right();
    assert!(
        label_gap >= 12.0 - 0.75,
        "{}: the label clip stops before the marker: clip right {:?}, marker origin {:?}",
        command.id,
        label_text.clip.right(),
        marker_paint.origin.x
    );

    assert_text_visible_inside(label_text, row, &format!("{} label", command.id));
    assert_text_visible_inside(path_text, row, &format!("{} path", command.id));
    assert_text_visible_inside(marker_paint, row, &format!("{} marker", command.id));
    if let Some(shortcut_text) = shortcut_text {
        assert_text_visible_inside(shortcut_text, row, &format!("{} shortcut", command.id));
    }
    assert!(
        label_text.rect.right() <= path_text.rect.left() + 0.75,
        "{}: label and path overlap: {:?} {:?}",
        command.id,
        label_text.rect,
        path_text.rect
    );
    assert!(
        path_text.rect.right() <= marker_paint.rect.left() + 0.75,
        "{}: path and marker overlap: {:?} {:?}",
        command.id,
        path_text.rect,
        marker_paint.rect
    );
    if let Some(shortcut_text) = shortcut_text {
        assert!(
            marker_paint.rect.right() <= shortcut_text.rect.left() + 0.75,
            "{}: marker and shortcut overlap: {:?} {:?}",
            command.id,
            marker_paint.rect,
            shortcut_text.rect
        );
    }
}

fn assert_unmarked_row(h: &Harness, row: &Row, language: Language) {
    let (marker_short, marker_full) = marker_text(language);
    let marker_normal = marker_normal(language);
    let description = row.description.as_deref().unwrap_or("");
    assert!(!description.contains(marker_full), "an unmarked row has no marker sentence: {description:?}");
    let texts = row_painted_texts(h, row);
    assert!(
        texts.iter().all(|text| text.text != marker_short && text.text != marker_normal),
        "an unmarked row paints no marker tag: {:?}",
        texts.iter().map(|t| &t.text).collect::<Vec<_>>()
    );
    assert!((row.rect.height() - 20.0).abs() < 0.01, "an unmarked row keeps the 20 px row height");
}

fn select_marked_result(h: &mut Harness, label: &str, marker_full: &str) -> Row {
    press_modifiers(h, Modifiers::CTRL, Key::Home);
    for _ in 0..42 {
        h.run_steps(4);
        if let Some(row) = result_rows(h).into_iter().find(|row| row.selected)
            && row.label == label
            && row.description.as_deref().is_some_and(|description| description.contains(marker_full))
        {
            h.run_steps(10);
            let settled = result_rows(h)
                .into_iter()
                .find(|row| {
                    row.selected && row.label == label && row.description.as_deref().is_some_and(|description| description.contains(marker_full))
                })
                .unwrap_or(row);
            let dialog = dialog_rect(h, "commandSearch");
            assert!(dialog.contains_rect(settled.rect), "the selected marked {label:?} row is fully inside the search window: {:?}", settled.rect);
            return settled;
        }
        press(h, Key::ArrowDown);
    }
    panic!("the marked command-search result {label:?} was never reachable");
}

fn select_visible_result(h: &mut Harness, label: &str) -> Row {
    press_modifiers(h, Modifiers::CTRL, Key::Home);
    for _ in 0..42 {
        h.run_steps(4);
        if let Some(row) = result_rows(h).into_iter().find(|row| row.selected && row.label == label) {
            // `scroll_to_me` can animate; give it time to settle before measuring painted text here.
            h.run_steps(10);
            let settled = result_rows(h).into_iter().find(|row| row.selected && row.label == label).unwrap_or(row);
            let dialog = dialog_rect(h, "commandSearch");
            assert!(dialog.contains_rect(settled.rect), "the selected {label:?} row is fully inside the search window: {:?}", settled.rect);
            return settled;
        }
        press(h, Key::ArrowDown);
    }
    panic!("the command-search result {label:?} was never reachable");
}

#[test]
fn conditional_formatting_search_enter_opens_home_new_rule_and_cancel_changes_nothing() {
    let mut h = harness(session());
    let before = snapshot(&h);
    open_search(&mut h);
    type_text(&mut h, QUERY);
    assert_conditional_formatting_hits(&h);

    // One exact hit, so Enter is C's unique-exact default; this must open the Home dialog, not
    // execute home.conditionalFormat with an empty rule.
    press(&mut h, Key::Enter);
    assert_eq!(
        h.state().dialog.as_ref().map(|d| d.name.as_str()),
        Some("cfQuick"),
        "Enter on the unique exact hit home.conditionalFormat must open New Formatting Rule"
    );
    assert_cf_quick_dialog(&h);
    assert_unchanged(&h, &before, "opening New Formatting Rule from search");

    let cancel = h.state().ui.language.tr("Cancel").to_string();
    let _ = settle_button(&mut h, cancel.as_str());
    h.get_by_role_and_label(Role::Button, cancel.as_str()).click();
    h.run_steps(4);
    assert!(h.state().dialog.is_none(), "Cancel closes New Formatting Rule");
    assert_unchanged(&h, &before, "Cancel in New Formatting Rule");
}

#[test]
fn conditional_formatting_search_explicit_choice_opens_home_new_rule_and_escape_changes_nothing() {
    let mut h = harness(session());
    let before = snapshot(&h);
    open_search(&mut h);
    type_text(&mut h, QUERY);
    assert_conditional_formatting_hits(&h);

    // An arrow key makes the one hit an explicit choice, then Enter runs that row.
    press(&mut h, Key::ArrowDown);
    press(&mut h, Key::Enter);
    assert_eq!(
        h.state().dialog.as_ref().map(|d| d.name.as_str()),
        Some("cfQuick"),
        "Enter on the explicitly chosen home.conditionalFormat must open New Formatting Rule"
    );
    assert_cf_quick_dialog(&h);
    assert_unchanged(&h, &before, "opening New Formatting Rule from an explicit search choice");

    press(&mut h, Key::Escape);
    assert!(h.state().dialog.is_none(), "Escape closes New Formatting Rule");
    assert_unchanged(&h, &before, "Escape in New Formatting Rule");
}

#[test]
fn every_applicable_whitelisted_command_paints_a_marker_with_full_accessibility() {
    let whitelist = ["formulas.autoSum", "insert.table", "home.formatAsTable", "insert.pivotTable", "home.conditionalFormat"];
    let non_whitelist = ["insert.chart", "insert.sparkline"];
    for language in [Language::En, Language::Zh] {
        let mut h = harness_with(applicable_session(), language, vec2(1400.0, 900.0), 100);
        open_search(&mut h);
        for id in whitelist {
            clear_query(&mut h);
            type_text(&mut h, id);
            let command = command_by_id(&h, id);
            let label = language.tr(command.label);
            let rows = result_rows(&h);
            let row = rows
                .iter()
                .find(|row| row.label == label)
                .unwrap_or_else(|| panic!("{id}: the row labelled {label:?} is shown: {:?}", rows.iter().map(|r| &r.label).collect::<Vec<_>>()));
            assert_marked_row(&h, row, language, &command, marker_normal(language));
        }
        for id in non_whitelist {
            clear_query(&mut h);
            type_text(&mut h, id);
            let command = command_by_id(&h, id);
            let label = language.tr(command.label);
            let rows = result_rows(&h);
            let row = rows
                .iter()
                .find(|row| row.label == label)
                .unwrap_or_else(|| panic!("{id}: the row labelled {label:?} is shown: {:?}", rows.iter().map(|r| &r.label).collect::<Vec<_>>()));
            assert!(!row.disabled, "{id} is enabled for this selection");
            assert_unmarked_row(&h, row, language);
        }

        // insert.chartRecommendations is out of the search surface entirely (product
        // scope): querying its id returns no row carrying its label, while the plain
        // chart command above stays discoverable.
        clear_query(&mut h);
        type_text(&mut h, "insert.chartRecommendations");
        let rows = result_rows(&h);
        let rec_label = language.tr(command_by_id(&h, "insert.chartRecommendations").label);
        assert!(
            rows.iter().all(|row| row.label != rec_label),
            "insert.chartRecommendations stays hidden from search: {:?}",
            rows.iter().map(|r| &r.label).collect::<Vec<_>>()
        );

        // Recommended Charts left the search surface entirely (product scope): no row the
        // query returns may carry the applies marker.
        if language == Language::Zh {
            clear_query(&mut h);
            type_text(&mut h, "推荐的图表");
            let rows = result_rows(&h);
            let (_, marker_full) = marker_text(language);
            let marked = rows.iter().filter(|row| row.description.as_deref().is_some_and(|description| description.contains(marker_full))).count();
            assert_eq!(marked, 0, "no Recommendations row is marked: {:?}", rows.iter().map(|r| &r.label).collect::<Vec<_>>());
        }
    }
}

#[test]
fn disabled_and_inapplicable_rows_keep_their_layout_without_markers() {
    for language in [Language::En, Language::Zh] {
        // The real UI always has a blank workbook open; Undo is genuinely disabled there because
        // the undo stack is empty (AutoSum is enabled and applicable).
        let mut blank = Session::new();
        blank.new_workbook();
        let mut h = harness_with(blank, language, vec2(1200.0, 800.0), 100);
        open_search(&mut h);
        type_text(&mut h, "edit.undo");
        let command = command_by_id(&h, "edit.undo");
        let label = language.tr(command.label);
        let rows = result_rows(&h);
        let row = rows.iter().find(|row| row.label == label).expect("Undo row");
        assert!(row.disabled, "Undo is disabled while the undo stack is empty");
        let raw_reason = command.disabled_reason.clone().expect("Undo has a real disabled reason");
        let shown_reason = language.tr(raw_reason.trim());
        let description = row.description.as_deref().unwrap_or("");
        assert!(description.contains(shown_reason), "the disabled reason stays in the description: {description:?}");
        assert_unmarked_row(&h, row, language);
    }

    for language in [Language::En, Language::Zh] {
        let mut h = harness_with(text_only_session(), language, vec2(1200.0, 800.0), 100);
        open_search(&mut h);
        type_text(&mut h, "sum");
        let command = command_by_id(&h, "formulas.autoSum");
        let label = language.tr(command.label);
        let rows = result_rows(&h);
        let row = rows.iter().find(|row| row.label == label).expect("AutoSum row");
        assert!(!row.disabled, "AutoSum is enabled for a text-only selection");
        let shortcut = expected_shortcut("formulas.autoSum").expect("AutoSum has a shortcut");
        let description = row.description.as_deref().unwrap_or("");
        assert!(description.contains(shortcut), "the enabled inapplicable row keeps its shortcut: {description:?}");
        assert!(description.contains(language.tr("Formulas")), "the enabled inapplicable row keeps its path: {description:?}");
        assert_unmarked_row(&h, row, language);
    }
}

#[test]
fn marker_layout_keeps_path_shortcut_and_row_height_at_640x420() {
    let cases = [("sum", "formulas.autoSum"), ("a", "formulas.autoSum"), ("table", "insert.table")];
    for language in [Language::En, Language::Zh] {
        for scale in [100u16, 200] {
            for (query, id) in cases {
                let mut h = harness_with(applicable_session(), language, vec2(640.0, 420.0), scale);
                open_search(&mut h);
                type_text(&mut h, query);
                let command = command_by_id(&h, id);
                let label = language.tr(command.label);
                let row = select_visible_result(&mut h, label);
                let visible_marker = if scale == 100 { marker_normal(language) } else { marker_text(language).0 };
                assert_marked_row(&h, &row, language, &command, visible_marker);

                if language == Language::En && scale == 200 && query == "sum" {
                    let other_label = language.tr("Summarize with PivotTable");
                    let auto_texts = row_painted_texts(&h, &row);
                    let auto_x = row_path_text(&auto_texts, &command_path(language, &command)).origin.x;
                    // The hint row leaves one result visible at 640x420@200%; select the other
                    // row in turn so its layout can still be measured without both on screen.
                    let other = select_visible_result(&mut h, other_label);
                    let other_command = command_by_id(&h, "table.summarizePivot");
                    let other_texts = row_painted_texts(&h, &other);
                    let other_x = row_path_text(&other_texts, &command_path(language, &other_command)).origin.x;
                    assert!(
                        auto_x + 1.0 < other_x,
                        "the narrow English sum row reclaims the shared label column tail for its path: {auto_x} vs {other_x}"
                    );
                }
            }
        }
    }
}

#[test]
fn wide_window_keeps_shared_path_alignment_and_marker_tooltip() {
    for language in [Language::En, Language::Zh] {
        let mut h = harness_with(applicable_session(), language, vec2(1400.0, 900.0), 100);
        open_search(&mut h);
        type_text(&mut h, "sum");
        let label = language.tr("AutoSum");
        let rows = result_rows(&h);
        let auto = rows.iter().find(|row| row.label == label).expect("AutoSum row");
        let command = command_by_id(&h, "formulas.autoSum");
        assert_marked_row(&h, auto, language, &command, marker_normal(language));

        let other_label = language.tr("Summarize with PivotTable");
        let other = rows.iter().find(|row| row.label == other_label).expect("Summarize with PivotTable row");
        assert_unmarked_row(&h, other, language);
        let (_, marker_full) = marker_text(language);
        let auto_texts = row_painted_texts(&h, auto);
        let auto_path = row_path_text(&auto_texts, &command_path(language, &command));
        let other_command = command_by_id(&h, "table.summarizePivot");
        let other_texts = row_painted_texts(&h, other);
        let other_path = row_path_text(&other_texts, &command_path(language, &other_command));
        assert!(
            (auto_path.origin.x - other_path.origin.x).abs() <= 0.75,
            "a wide window keeps the marked row on the shared path alignment: {:?} vs {:?}",
            auto_path.origin,
            other_path.origin
        );

        h.ctx.all_styles_mut(|style| {
            style.interaction.tooltip_delay = 0.0;
            style.spacing.tooltip_width = 1000.0;
        });
        h.hover_at(auto.rect.center());
        h.run_steps(3);
        let full_text = auto.description.as_deref().unwrap_or("");
        assert!(full_text.contains(marker_full), "the full description carries the marker sentence before hover");
        let painted_tooltip = painted_texts(&h).into_iter().any(|text| text.text.contains(marker_full));
        let accessible_tooltip = h.query_all_by_label(full_text).next().is_some();
        assert!(painted_tooltip || accessible_tooltip, "hovering a marked row shows the complete applicability sentence in its tooltip");
    }
}

#[test]
fn marker_layout_covers_all_five_whitelisted_ids_at_640x420_200_percent() {
    let ids = ["formulas.autoSum", "insert.table", "home.formatAsTable", "insert.pivotTable", "home.conditionalFormat"];
    for language in [Language::En, Language::Zh] {
        let mut h = harness_with(applicable_session(), language, vec2(640.0, 420.0), 200);
        open_search(&mut h);
        for id in ids {
            clear_query(&mut h);
            type_text(&mut h, id);
            let command = command_by_id(&h, id);
            let label = language.tr(command.label);
            let row = select_visible_result(&mut h, label);
            assert_marked_row(&h, &row, language, &command, marker_text(language).0);
        }
    }
}

#[test]
fn wide_natural_queries_at_640x420_200_percent_keep_all_marked_labels_whole() {
    let whitelist = ["formulas.autoSum", "insert.table", "home.formatAsTable", "insert.pivotTable", "home.conditionalFormat"];
    for language in [Language::En, Language::Zh] {
        let mut h = harness_with(applicable_session(), language, vec2(640.0, 420.0), 200);
        open_search(&mut h);
        let (_, marker_full) = marker_text(language);
        let conditional_query = match language {
            Language::En => "conditional",
            Language::Zh => "条件格式",
        };
        // Each query is a natural broad query whose hits stretch the shared label column. The
        // expected list is every whitelisted row that query returns; taken together they cover all
        // five whitelisted commands, not just one exact-ID lookup each.
        let auto_sum_ids = ["formulas.autoSum"];
        let table_ids = ["insert.table", "home.formatAsTable", "insert.pivotTable"];
        let conditional_ids = ["home.conditionalFormat"];
        let queries: &[(&str, &[&str])] =
            &[("a", &auto_sum_ids), ("sum", &auto_sum_ids), ("table", &table_ids), (conditional_query, &conditional_ids)];
        let mut seen = [false; 5];
        for &(query, ids) in queries {
            clear_query(&mut h);
            type_text(&mut h, query);
            for &id in ids {
                let command = command_by_id(&h, id);
                let label = language.tr(command.label);
                let row = select_marked_result(&mut h, label, marker_full);
                assert_marked_row(&h, &row, language, &command, marker_text(language).0);
                let index = whitelist.iter().position(|candidate| *candidate == id).expect("the requested id is on the whitelist");
                seen[index] = true;
            }
        }
        assert!(seen.into_iter().all(|seen| seen), "{language:?}: natural wide queries cover every whitelisted ID");
    }
}
