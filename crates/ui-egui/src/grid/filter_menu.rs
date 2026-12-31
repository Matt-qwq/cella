//! The AutoFilter dropdown menu.

use cella_engine::model::FilterCriterion;

use super::*;

const TEXT_OPS: &[(&str, &str)] = &[
    ("Equals…", "="),
    ("Does Not Equal…", "<>"),
    ("Begins With…", "beginsWith"),
    ("Ends With…", "endsWith"),
    ("Contains…", "contains"),
    ("Does Not Contain…", "notContains"),
];

const NUM_OPS: &[(&str, &str)] = &[
    ("Equals…", "="),
    ("Does Not Equal…", "<>"),
    ("Greater Than…", ">"),
    ("Greater Than Or Equal To…", ">="),
    ("Less Than…", "<"),
    ("Less Than Or Equal To…", "<="),
];

/// The menu's draft lives for one opening only. It is initialized from the engine's criterion
/// (so reopening shows the applied rule), and it is removed when the menu closes.
#[derive(Clone)]
struct Draft {
    revision: u64,
    tab: u8,
    checks: Vec<(String, bool, u32)>,
    search: String,
    op: usize,
    a: String,
    b: String,
    pick: Option<Option<u32>>,
    /// Something in the draft differs from what was opened.
    edited_tab: Option<u8>,
    /// The engine's current rule has no exact control set in this menu.
    unsupported: bool,
    more_values: bool,
    stats: Option<(u64, f64, f64, f64)>,
    buttons: Vec<egui::Id>,
    /// "Filter only this item" was clicked on this row: (value, blanks) to apply at once.
    only_this: Option<(String, bool)>,
    /// Where the current press on a value row began: (checks index, began in the action
    /// slot). The release frame reads it back, so the press origin — not the release
    /// point — decides between toggling and filtering only this item.
    only_press: Option<(usize, bool)>,
}

impl Draft {
    fn new(
        revision: u64,
        criterion: Option<&FilterCriterion>,
        values: Vec<(String, bool, u32)>,
        more_values: bool,
        ops: &[(&str, &str)],
        numeric: bool,
        wb: &Workbook,
    ) -> Draft {
        let mut draft = Draft {
            revision,
            tab: 0,
            checks: values,
            search: String::new(),
            op: 0,
            a: String::new(),
            b: String::new(),
            pick: None,
            edited_tab: None,
            unsupported: false,
            more_values,
            stats: None,
            buttons: Vec::new(),
            only_this: None,
            only_press: None,
        };
        match criterion {
            None => {}
            Some(FilterCriterion::Values { values: wanted, blanks }) => {
                let mut lossy = false;
                for (label, on, _) in &mut draft.checks {
                    *on = if label.as_str() == FILTER_BLANKS { *blanks } else { wanted.iter().any(|v| v.eq_ignore_ascii_case(label.as_str())) };
                }
                for value in wanted {
                    if !draft.checks.iter().any(|(label, _, _)| label.as_str() != FILTER_BLANKS && label.eq_ignore_ascii_case(value)) {
                        lossy = true;
                    }
                }
                if *blanks && !draft.checks.iter().any(|(label, _, _)| label.as_str() == FILTER_BLANKS) {
                    lossy = true;
                }
                draft.unsupported = lossy;
            }
            Some(FilterCriterion::Custom { a, b, and }) => {
                draft.tab = 2;
                match b {
                    Some(b) if *and && numeric && a.0.as_str() == ">=" && b.0.as_str() == "<=" => {
                        draft.op = ops.len();
                        draft.a = a.1.clone();
                        draft.b = b.1.clone();
                    }
                    Some(_) => draft.unsupported = true,
                    None => {
                        if let Some(i) = ops.iter().position(|(_, op)| *op == a.0.as_str()) {
                            draft.op = i;
                            draft.a = a.1.clone();
                        } else {
                            draft.unsupported = true;
                        }
                    }
                }
            }
            Some(FilterCriterion::FillColor(color)) => {
                draft.tab = 1;
                draft.pick = Some(color.resolve(&wb.theme).map(|[r, g, b]| u32::from_be_bytes([0, r, g, b])));
            }
            Some(_) => draft.unsupported = true,
        }
        draft
    }
}

fn search_words(search: &str) -> Vec<String> {
    search.split_whitespace().map(|w| w.to_lowercase()).collect()
}

fn value_matches(value: &str, words: &[String], blanks: &str) -> bool {
    if words.is_empty() {
        return true;
    }
    let value = value.to_lowercase();
    words.iter().any(|w| value.contains(w) || (value == FILTER_BLANKS && blanks.contains(w)))
}

fn visible_checks(checks: &[(String, bool, u32)], words: &[String], blanks: &str) -> Vec<(String, bool, u32)> {
    checks.iter().map(|(v, on, n)| (v.clone(), *on && value_matches(v, words, blanks), *n)).collect()
}

/// (visible, total) body rows of `range`, header excluded. Visible means not hidden on the
/// sheet — filter-hidden or hand-hidden alike, the same rows this menu's Analyse and Export
/// already skip — so a row hidden by hand is not counted as shown either.
pub(crate) fn visible_row_counts(sh: &Sheet, range: &RangeRef) -> (u32, u32) {
    let total = range.end.row.saturating_sub(range.start.row);
    let shown = (range.start.row + 1..=range.end.row).filter(|r| !sh.is_row_hidden(*r)).count();
    (shown.min(u32::MAX as usize) as u32, total)
}

fn value_sort_key(v: &Value) -> (u8, i64, String) {
    match v {
        Value::Number(n) => (0, (n * 1e6) as i64, String::new()),
        Value::Text(t) => (1, 0, t.to_lowercase()),
        Value::Bool(b) => (2, *b as i64, String::new()),
        Value::Empty => (9, 0, String::new()),
        _ => (3, 0, v.display()),
    }
}

/// The read-only twin of the engine's value list for a table filter that is not installed yet.
fn range_filter_values(wb: &Workbook, sh: &Sheet, col: u32, range: RangeRef) -> (Vec<(String, bool, u32)>, bool) {
    let mut seen = std::collections::BTreeMap::new();
    let mut truncated = false;
    for row in range.start.row + 1..=range.end.row.min(range.start.row + 1_000_000) {
        let c = CellRef::new(row, col);
        let v = sh.value(c);
        let blank = cella_engine::model::filter::filter_blank(&v);
        let t = if blank { FILTER_BLANKS.to_string() } else { cella_engine::display::cell_text(wb, sh, c) };
        let key = if blank { value_sort_key(&Value::Empty) } else { value_sort_key(&v) };
        let entry = seen.entry((key, t)).or_insert((true, 0u32));
        entry.1 = entry.1.saturating_add(1);
        if seen.len() > cella_engine::cmd::data::FILTER_VALUES_MAX {
            truncated = true;
            break;
        }
    }
    let mut out: Vec<(String, bool, u32)> = seen.into_iter().map(|((_, t), (on, n))| (t, on, n)).collect();
    if truncated {
        out.truncate(cella_engine::cmd::data::FILTER_VALUES_MAX);
    }
    (out, truncated)
}

/// The read-only twin of the engine's colour list for a table filter that is not installed yet.
fn range_fill_colours(wb: &Workbook, sh: &Sheet, col: u32, range: RangeRef) -> Vec<(Color, u32)> {
    let theme = &wb.theme;
    let mut seen: Vec<(Color, u32)> = Vec::new();
    for row in range.start.row + 1..=range.end.row.min(range.start.row + 1_000_000) {
        let c = CellRef::new(row, col);
        let fill = wb.styles.get(sh.style_id(c)).fill.fg;
        let key = fill.resolve(theme).map(|[r, g, b]| u32::from_be_bytes([0, r, g, b]));
        match seen.iter_mut().find(|(k, _)| k.resolve(theme).map(|[r, g, b]| u32::from_be_bytes([0, r, g, b])) == key) {
            Some((_, n)) => *n = n.saturating_add(1),
            None => {
                if seen.len() >= 64 {
                    break;
                }
                seen.push((fill, 1));
            }
        }
    }
    seen
}

fn run_menu_command(app: &mut SheetApp, id: &str, params: serde_json::Value) -> bool {
    match app.run(id, params) {
        Ok(_) => true,
        Err(e) => {
            app.message = Some(("Cella".into(), crate::clean_error(&e)));
            false
        }
    }
}

fn measure_text(ui: &egui::Ui, text: &str, font: &egui::FontId) -> f32 {
    ui.painter().layout_no_wrap(text.to_string(), font.clone(), Color32::PLACEHOLDER).size().x
}

/// Draw only the rows that intersect `viewport` of an outer scroll area, reserving the whole
/// list's height so the scroll bar and any content after the list stay right. `viewport` is the
/// relative view of the scroll content (the same coordinates `ScrollArea::show_viewport` gives).
fn show_rows_in_viewport(
    ui: &mut egui::Ui,
    viewport: Rect,
    row_height: f32,
    total_rows: usize,
    add_contents: impl FnOnce(&mut egui::Ui, std::ops::Range<usize>),
) {
    let spacing = ui.spacing().item_spacing.y;
    let row_height_with_spacing = row_height + spacing;
    let total_height = (row_height_with_spacing * total_rows as f32 - spacing).max(0.0);
    let content_top = ui.max_rect().top();
    let (_, list_rect) = ui.allocate_space(vec2(ui.available_width(), total_height));
    let list_top = list_rect.top() - content_top;
    if viewport.max.y <= list_top || viewport.min.y >= list_top + total_height {
        return;
    }
    let min_row = (((viewport.min.y - list_top) / row_height_with_spacing).floor().max(0.0) as usize).min(total_rows);
    let max_row = (((viewport.max.y - list_top) / row_height_with_spacing).ceil().max(0.0) as usize).saturating_add(1).min(total_rows);
    if min_row >= max_row {
        return;
    }
    let y_min = list_rect.top() + min_row as f32 * row_height_with_spacing;
    let y_max = (list_rect.top() + max_row as f32 * row_height_with_spacing - spacing).min(list_rect.bottom());
    let rect = Rect::from_min_max(pos2(list_rect.left(), y_min), pos2(list_rect.right(), y_max));
    let mut viewport_ui = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    viewport_ui.skip_ahead_auto_ids(min_row);
    add_contents(&mut viewport_ui, min_row..max_row);
}

/// Fit `text` into `max_w`, ending in an ellipsis when it does not fit.
fn fit_text(ui: &egui::Ui, text: &str, font: &egui::FontId, max_w: f32) -> String {
    if max_w <= 0.0 {
        return String::new();
    }
    let width = |s: &str| measure_text(ui, s, font);
    if width(text) <= max_w {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let mut candidate: String = chars[..mid].iter().collect();
        candidate.push('…');
        if width(&candidate) <= max_w {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let mut shown: String = chars[..lo].iter().collect();
    shown.push('…');
    shown
}

/// The air between a filter value's label and its count (or the hover-only action).
const FILTER_VALUE_GAP: f32 = 8.0;
/// The tick room `check_row` gives its labels; the value row keeps the same column.
const FILTER_CHECK_ROOM: f32 = 16.0;

/// `text` narrowed to `max_w`, shortened in the middle: the head and the tail both stay,
/// so long values that share a prefix still read apart at rest (the full text is one hover
/// away). A text that fits is returned unchanged.
fn fit_text_middle_with(text: &str, max_w: f32, measure: impl Fn(&str) -> f32) -> String {
    if max_w <= 0.0 || text.is_empty() {
        return String::new();
    }
    if measure(text) <= max_w {
        return text.to_string();
    }
    let ellipsis_w = measure("…");
    if ellipsis_w > max_w {
        return String::new();
    }
    let chars: Vec<char> = text.chars().collect();
    let candidate = |keep: usize| -> String {
        let head = keep.div_ceil(2);
        let tail = keep.saturating_sub(head);
        let mut out: String = chars[..head.min(chars.len())].iter().collect();
        out.push('…');
        if tail > 0 {
            out.extend(&chars[chars.len() - tail.min(chars.len())..]);
        }
        out
    };
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if measure(&candidate(mid)) <= max_w {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    candidate(lo)
}

/// [`fit_text_middle_with`] in the menu's own face.
fn fit_text_middle(ui: &egui::Ui, text: &str, max_w: f32, font: &egui::FontId) -> String {
    fit_text_middle_with(text, max_w, |s| measure_text(ui, s, font))
}

/// Where a value row's label may run to, and where its hover-only action starts (offsets
/// from the row's left edge). The count keeps the right edge in both states; the action
/// takes the slot to its left, so neither the count nor the action is ever under the label.
#[derive(Debug)]
struct FilterValueLayout {
    label_right: f32,
    action_left: Option<f32>,
}

fn filter_value_layout(row_width: f32, count_w: f32, action_w: f32) -> FilterValueLayout {
    let count_left = row_width - crate::widgets::MENU_TEXT_INSET - count_w;
    let (action_left, before) = if action_w > 0.0 {
        let left = count_left - FILTER_VALUE_GAP - action_w;
        (Some(left), left)
    } else {
        (None, count_left)
    };
    let label_right = (before - FILTER_VALUE_GAP).max(crate::widgets::MENU_TEXT_INSET + FILTER_CHECK_ROOM);
    FilterValueLayout { label_right, action_left }
}

/// The `data.filterBy` payload for "filter only this item": this column only, this one
/// value (or blanks). `range` is present only for a not-yet-installed table filter.
fn only_this_payload(column: &str, value: &str, blanks: bool, range: Option<&str>) -> serde_json::Value {
    let mut payload = if blanks {
        json!({"column": column, "values": Vec::<String>::new(), "blanks": true})
    } else {
        json!({"column": column, "values": [value], "blanks": false})
    };
    if let Some(range) = range
        && let Some(obj) = payload.as_object_mut()
    {
        obj.insert("range".into(), json!(range));
    }
    payload
}

/// What a click on a filter value row meant.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum FilterValueRow {
    None,
    Toggle,
    OnlyThis,
}

/// `text` on one line: newlines, carriage returns and tabs become spaces, character for
/// character — a stored value may carry any of them, and a menu row (and its tip) is
/// single-line, width-capped reading matter, never a multi-line galley clipped by the row.
fn filter_value_single_line(text: &str) -> String {
    text.chars().map(|c| if matches!(c, '\n' | '\r' | '\t') { ' ' } else { c }).collect()
}

/// What one frame of a value row decided. `action_rect`/`rect` are read by the multi-frame
/// tests that drive this row; production consumes only `click`/`press_in_action`.
#[allow(dead_code)]
struct FilterValueRowOutcome {
    click: FilterValueRow,
    /// This frame a press is down on the row: whether it began inside the action slot.
    /// The caller keeps it for the release frame; `None` when no press is down here.
    press_in_action: Option<bool>,
    /// The action slot while shown; `None` at rest or when another layer covers the row.
    action_rect: Option<Rect>,
    rect: Rect,
}

/// One row of the filter value list: the shared check row's geometry (tick column, menu
/// height, hover fill, right-aligned count) with the label middle-elided clear of the
/// count, the full value on hover, and — while hovered — a "filter only this item" action
/// at the right, left of the count. One interaction owns the whole row, so hover (and the
/// action slot) is stable frame to frame; the press origin, recorded while the button is
/// down, partitions the click: begun in the action slot filters to this value alone at
/// once, begun anywhere else on the row toggles, released off the row cancels. A row
/// covered by a higher layer shows no action and answers nothing.
#[allow(clippy::too_many_arguments)]
fn filter_value_row(
    ui: &mut egui::Ui,
    label: &str,
    full: &str,
    checked: bool,
    count: &str,
    width: f32,
    only_label: &str,
    press_in_action: Option<bool>,
) -> FilterValueRowOutcome {
    let t = crate::theme::Tokens::get(ui.ctx());
    let (rect, resp) = ui.allocate_exact_size(vec2(width, crate::widgets::MENU_ROW_HEIGHT), egui::Sense::click());
    let pointer = ui.ctx().pointer_hover_pos();
    // Exposed: this row's own layer is the topmost at the pointer, and egui's hit test
    // puts no other widget over this row. A covering popup, area or later widget demotes
    // the row — no action slot, no answers — even though the pointer is still
    // geometrically over the rect (the layer check alone misses covering widgets whose
    // layer rects have not registered, so both checks gate the row).
    let exposed = pointer.is_some_and(|p| ui.ctx().layer_id_at(p) == Some(resp.layer_id));
    let hovered = resp.hovered() && exposed && resp.contains_pointer();
    if hovered {
        ui.painter().rect_filled(rect, 0.0, t.hover);
    }
    let ink = t.text;
    let label_x = rect.left() + crate::widgets::MENU_TEXT_INSET + FILTER_CHECK_ROOM;
    if checked {
        let at = pos2(rect.left() + crate::widgets::MENU_TEXT_INSET + 5.0, rect.center().y);
        ui.painter().add(egui::Shape::line(
            vec![pos2(at.x - 4.5, at.y + 0.2), pos2(at.x - 0.8, at.y + 3.6), pos2(at.x + 5.0, at.y - 3.6)],
            egui::Stroke::new(1.6, ink),
        ));
    }
    let label_font = crate::theme::ui_font(13.0);
    let count_font = crate::theme::ui_font(11.0);
    let count_w = measure_text(ui, count, &count_font);
    let action_font = crate::theme::ui_font(12.0);
    let action_w = if hovered { measure_text(ui, only_label, &action_font) + 12.0 } else { 0.0 };
    let layout = filter_value_layout(width, count_w, action_w);
    let label_right = rect.left() + layout.label_right;
    let label_line = filter_value_single_line(label);
    let shown = fit_text_middle(ui, &label_line, (label_right - label_x).max(0.0), &label_font);
    let clip = Rect::from_min_max(pos2(label_x, rect.top()), pos2(label_right.max(label_x), rect.bottom()));
    ui.painter().with_clip_rect(clip).text(pos2(label_x, rect.center().y), egui::Align2::LEFT_CENTER, &shown, label_font, ink);
    ui.painter().text(
        pos2(rect.right() - crate::widgets::MENU_TEXT_INSET, rect.center().y),
        egui::Align2::RIGHT_CENTER,
        count,
        count_font,
        t.text_dim,
    );
    let action_rect = if hovered {
        layout
            .action_left
            .map(|action_left| Rect::from_min_size(pos2(rect.left() + action_left, rect.top() + 2.0), vec2(action_w, rect.height() - 4.0)))
    } else {
        None
    };
    let pointer_in_action = action_rect.is_some_and(|r| pointer.is_some_and(|p| r.contains(p)));
    if let Some(action_rect) = action_rect {
        if pointer_in_action {
            ui.painter().rect_filled(action_rect, 4.0, t.accent_soft);
        }
        ui.painter().text(action_rect.center(), egui::Align2::CENTER_CENTER, only_label, action_font, t.accent);
    }
    // The accessible name is the label as drawn — for the blanks group that is the
    // interface-language "(Blanks)", never the stored English key it renders from.
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label.to_string()));
    // `on_hover_ui` consumes and returns the response: take it back so the press/click
    // reads below still see this row's response.
    let resp = if shown != label_line && !pointer_in_action {
        // The full value, wrapped at the tip's own width instead of running off-menu:
        // a very long value (newlines already flattened) stays readable whole.
        let tip = filter_value_single_line(full);
        let tip_ink = t.text;
        resp.on_hover_ui(|ui| {
            ui.set_max_width(260.0);
            ui.label(egui::RichText::new(&tip).size(12.0).color(tip_ink));
        })
    } else {
        resp
    };
    // Record the press origin on the first frame the button is down on this row only: a
    // later drag frame must not overwrite it with wherever the pointer has wandered to.
    let press_now = (hovered && resp.is_pointer_button_down_on() && press_in_action.is_none()).then_some(pointer_in_action);
    let click = if resp.clicked() && hovered {
        match press_now.or(press_in_action) {
            Some(true) => FilterValueRow::OnlyThis,
            Some(false) => FilterValueRow::Toggle,
            // Press and release in one frame: no frame held the press, so the release
            // point partitions, as it would have at the press.
            None if pointer_in_action => FilterValueRow::OnlyThis,
            None => FilterValueRow::Toggle,
        }
    } else {
        FilterValueRow::None
    };
    FilterValueRowOutcome { click, press_in_action: press_now, action_rect, rect }
}

/// A single-line label that elides visually but keeps the whole name for accessibility and hover.
fn label_elided(ui: &mut egui::Ui, full: &str, max_w: f32, font: egui::FontId, color: Color32) -> egui::Response {
    let shown = fit_text(ui, full, &font, max_w);
    let galley = ui.painter().layout_no_wrap(shown.clone(), font, color);
    let (rect, resp) = ui.allocate_exact_size(vec2(max_w, 20.0), Sense::hover());
    let clip = ui.clip_rect().intersect(rect);
    ui.painter().with_clip_rect(clip).galley(pos2(rect.left(), rect.center().y - galley.size().y / 2.0), galley, color);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, full.to_string()));
    if shown != full { resp.on_hover_text(full.to_string()) } else { resp }
}

fn text_action(ui: &mut egui::Ui, label: &str, enabled: bool, font: egui::FontId, color: Color32, hover: Color32, height: f32) -> egui::Response {
    let width = measure_text(ui, label, &font) + 6.0;
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), sense);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label.to_string()));
    let ink = if enabled && resp.hovered() { hover } else { color };
    let galley = ui.painter().layout_no_wrap(label.to_string(), font, ink);
    ui.painter().galley(pos2(rect.center().x - galley.size().x / 2.0, rect.center().y - galley.size().y / 2.0), galley, ink);
    resp
}

pub(super) fn show(app: &mut SheetApp, ui: &mut egui::Ui, geo: &Geo, was_open: bool) {
    let Some((col, row, at)) = app.grid.filter_menu else { return };
    let Some(d) = app.session.active() else { return };
    let wb = d.wb.clone();
    let si = wb.active_sheet;
    let Some(sh) = wb.sheet(si) else { return };
    let _ = geo;
    let revision_pair = app.session.active().map(|d| (d.uid, d.revision)).unwrap_or((0, 0));
    let revision = revision_pair.1;
    let draft_key = egui::Id::unique(("filter_draft", revision_pair.0, si, col));
    let search_key = egui::Id::unique(("filter_search", col));
    let legacy_tab_key = egui::Id::unique(("filter_tab", col));

    // Work out the range this menu owns without writing the session. A table whose filter
    // buttons are on but whose filter is not installed yet is viewed through a virtual range:
    // sorting uses it, and the first `data.filterBy` command installs it through `range`.
    let owning_table = filter_table_range(sh, col, row).and_then(|range| sh.tables.iter().find(|t| t.range == range));
    let close_early = |app: &mut SheetApp, ui: &mut egui::Ui| {
        ui.ctx().data_mut(|d| {
            d.remove::<Option<Draft>>(draft_key);
            d.remove::<String>(search_key);
        });
        app.grid.filter_menu = None;
    };
    let (af_range, virtual_filter) = match sh.autofilter.as_ref() {
        Some(af) => {
            let valid = match owning_table {
                Some(t) => t.header_row && af.range == t.filter_range(),
                None => af.range.start.row == row && col >= af.range.start.col && col <= af.range.end.col,
            };
            if !valid {
                close_early(app, ui);
                return;
            }
            (af.range, false)
        }
        None => {
            let Some(t) = owning_table else {
                close_early(app, ui);
                return;
            };
            if !(t.header_row
                && t.filter_button
                && t.filter.is_empty()
                && row == t.range.start.row
                && col >= t.range.start.col
                && col <= t.range.end.col)
            {
                close_early(app, ui);
                return;
            }
            (t.filter_range(), true)
        }
    };
    // A virtual range has no criteria yet; an existing AutoFilter keeps its real ones.
    let criteria: &[(u32, FilterCriterion)] = sh.autofilter.as_ref().map(|af| af.criteria.as_slice()).unwrap_or(&[]);

    let off = col.saturating_sub(af_range.start.col);
    let letters = col_to_letters(col);
    let col_filtered = criteria.iter().any(|(o, _)| *o == off);
    let other_filtered = criteria.iter().any(|(o, _)| *o != off);
    let has_any = !criteria.is_empty();
    let hidden_in_body =
        sh.filter_hidden.count_before(af_range.end.row.saturating_add(1)) > sh.filter_hidden.count_before(af_range.start.row.saturating_add(1));
    let hidden_in_range = sh.filter_hidden.count_before(af_range.end.row.saturating_add(1)) > sh.filter_hidden.count_before(af_range.start.row);
    let show_clear_all = (has_any && (!col_filtered || other_filtered)) || (!has_any && hidden_in_range);
    let table_overlap = sh.tables.iter().any(|t| af_range.intersects(&t.range) && af_range != t.filter_range());
    let sort_blocked = hidden_in_body || table_overlap;
    let header_cell = CellRef::new(af_range.start.row, col);
    let header_text = cella_engine::display::cell_text(&wb, sh, header_cell);
    // The visible share of the body, stated while any criterion is applied (this column's
    // or another column's). An installed-but-unconditioned filter and a table's virtual
    // range state nothing. Built once per revision and cached like the value list.
    let row_counts: Option<(u32, u32)> = if has_any {
        let counts_key = egui::Id::unique(("filter_row_counts", si, col, revision_pair));
        let counts: Option<(u32, u32)> = ui.ctx().data_mut(|d| d.get_temp(counts_key));
        Some(match counts {
            Some(v) => v,
            None => {
                let v = visible_row_counts(sh, &af_range);
                ui.ctx().data_mut(|d| d.insert_temp(counts_key, v));
                v
            }
        })
    } else {
        None
    };
    let numeric = {
        let mut numeric = false;
        for r in af_range.start.row + 1..=af_range.end.row.min(af_range.start.row + 32) {
            let v = sh.value(CellRef::new(r, col));
            if !v.is_empty() {
                numeric = v.is_number();
                break;
            }
        }
        numeric
    };
    let ops: &[(&str, &str)] = if numeric { NUM_OPS } else { TEXT_OPS };

    // Take ownership of the open draft for this frame (one copy, not a clone per frame). The value
    // list is built only when a draft is created, once per sheet revision, never once per frame.
    let existing = ui.ctx().data_mut(|d| d.get_temp_mut_or_default::<Option<Draft>>(draft_key).take());
    let mut draft = match existing {
        Some(draft) if draft.revision == revision => draft,
        _ => {
            let values_key = egui::Id::unique(("filter_values", si, col, revision_pair));
            let (values, more_values): (Vec<(String, bool, u32)>, bool) = ui.ctx().data_mut(|d| match d.get_temp(values_key) {
                Some(v) => v,
                None => {
                    let v = if virtual_filter {
                        range_filter_values(&wb, sh, col, af_range)
                    } else {
                        cella_engine::cmd::data::filter_values(&wb, si, col)
                    };
                    d.insert_temp(values_key, v.clone());
                    v
                }
            });
            let criterion = criteria.iter().find(|(o, _)| *o == off).map(|(_, c)| c);
            let mut fresh = Draft::new(revision, criterion, values, more_values, ops, numeric, &wb);
            // `examples/snapshot --filter-tab` sets the old tab key before the first frame.
            if let Some(tab) = ui.ctx().data_mut(|d| {
                let tab: Option<u8> = d.get_temp(legacy_tab_key);
                d.remove::<u8>(legacy_tab_key);
                tab
            }) && tab < 3
            {
                fresh.tab = tab;
            }
            fresh
        }
    };

    // Enter is the menu's OK, as in Excel: taken before the search box (which would only drop its
    // focus) and the value checkboxes (which would toggle) see it. A focused button keeps it as its click.
    let on_button = ui.ctx().memory(|m| m.focused()).is_some_and(|f| draft.buttons.contains(&f));
    let enter = !on_button && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));

    let safe = crate::ribbon::popup_safe_rect(ui.ctx());
    let width = safe.width().clamp(0.0, 288.0);
    let tab_font = crate::theme::ui_font(13.0);
    let mut tab_labels: Vec<(u8, String)> = vec![
        (0, crate::widgets::tr(ui, "By Values").to_string()),
        (1, crate::widgets::tr(ui, "By Colour").to_string()),
        (2, if numeric { crate::widgets::tr(ui, "Number Filters").to_string() } else { crate::widgets::tr(ui, "Text Filters").to_string() }),
    ];
    if col_filtered {
        tab_labels.push((3, crate::widgets::tr(ui, "Clear Column").to_string()));
    }
    // Four English tabs do not fit one 288 px row; wrap them instead of letting the row widen
    // the menu. Leave the vertical scrollbar's width out of the row budget for the short layout.
    let tab_row_width = (width - ui.spacing().scroll.allocated_width()).max(0.0);
    let mut tab_rows: Vec<Vec<(u8, String, f32)>> = Vec::new();
    let mut tab_row: Vec<(u8, String, f32)> = Vec::new();
    let mut row_used = 12.0;
    for (i, label) in tab_labels {
        let w = measure_text(ui, &label, &tab_font) + 12.0;
        let cost = w + 4.0;
        if !tab_row.is_empty() && row_used + cost > tab_row_width {
            tab_rows.push(std::mem::take(&mut tab_row));
            row_used = 12.0;
        }
        row_used += cost;
        tab_row.push((i, label, w));
    }
    if !tab_row.is_empty() {
        tab_rows.push(tab_row);
    }
    let tab_extra = tab_rows.len().saturating_sub(1) as f32 * 26.0;
    // Fixed top chrome: one tab row plus the header, sort row (and its blocked reason),
    // separator and the gap below them; each additional wrapped tab row adds 26 px, and
    // the row-count line (when a criterion is applied) adds its own 20 px.
    let top_reserve = 120.0 + if row_counts.is_some() { 20.0 } else { 0.0 } + tab_extra + if sort_blocked { 20.0 } else { 0.0 };
    // Fixed footer: separator, pad, action row, optional stats row and bottom pad.
    let footer_reserve = 80.0;
    // Below this much body room the top chrome joins the body's scroll area; only the
    // footer stays put. The choice follows the measured safe height, not the scale.
    let min_body = 120.0;
    let compact = safe.height() < top_reserve + footer_reserve + min_body;
    let scroll_max = if compact { safe.height() - footer_reserve } else { safe.height() - top_reserve - footer_reserve }.max(0.0);
    let mut close = false;
    let response = filter_popup_area(ui, at, width, safe, |ui| {
        let t = crate::theme::Tokens::get(ui.ctx());
        egui::Frame::popup(ui.style())
            .fill(t.menu_bg)
            .stroke(egui::Stroke::new(1.0, t.separator))
            .corner_radius(10.0)
            .inner_margin(egui::Margin::ZERO)
            .show(ui, |ui| {
                ui.set_width(width);
                let pad = |ui: &mut egui::Ui, x: f32| {
                    ui.add_space(x);
                };

                let mut draw_chrome = |ui: &mut egui::Ui, app: &mut SheetApp, draft: &mut Draft| {
                    // ── Header: this column and its own state ──────────────────────────────
                    pad(ui, 8.0);
                    let status_text = crate::widgets::tr(ui, if col_filtered { "Column filtered" } else { "Column unfiltered" }).to_string();
                    let status_color = if col_filtered { t.text } else { t.text_dim };
                    let clear_all_label = show_clear_all.then(|| crate::widgets::tr(ui, "Clear All").to_string());
                    let status_font = crate::theme::ui_font(11.5);
                    let letter_font = crate::theme::ui_font(11.5);
                    let status_width = measure_text(ui, &status_text, &status_font);
                    let clear_all_width = clear_all_label.as_ref().map_or(0.0, |label| measure_text(ui, label, &status_font) + 6.0);
                    let mut clear_all_now = false;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.add_space(12.0);
                        ui.label(egui::RichText::new(&letters).font(letter_font.clone()).color(t.text_dim));
                        ui.add_space(6.0);
                        let reserved = status_width + if clear_all_label.is_some() { 8.0 + clear_all_width } else { 0.0 } + 12.0;
                        let name_w = (ui.available_width() - reserved).max(0.0);
                        if header_text.is_empty() {
                            ui.add_space(name_w);
                        } else {
                            label_elided(ui, &header_text, name_w, crate::theme::ui_font(13.0), t.text);
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            ui.add_space(12.0);
                            if let Some(label) = &clear_all_label {
                                if text_action(ui, label, true, status_font.clone(), t.text_dim, t.text, 20.0).clicked() {
                                    clear_all_now = true;
                                }
                                ui.add_space(8.0);
                            }
                            ui.label(egui::RichText::new(&status_text).font(status_font.clone()).color(status_color));
                        });
                    });
                    if clear_all_now && run_menu_command(app, "data.clearFilter", json!({})) {
                        close = true;
                    }

                    // ── How many rows the applied criteria leave visible ─────────────────
                    if let Some((shown, total)) = row_counts {
                        pad(ui, 2.0);
                        ui.horizontal(|ui| {
                            ui.add_space(12.0);
                            let text = crate::widgets::tr(ui, "Showing {shown} of {total} rows")
                                .replace("{shown}", &shown.to_string())
                                .replace("{total}", &total.to_string());
                            let resp = ui.label(egui::RichText::new(text.clone()).font(crate::theme::ui_font(11.5)).color(t.text_dim));
                            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text.clone()));
                        });
                    }

                    // ── Sort row ────────────────────────────────────────────────────────────
                    pad(ui, 6.0);
                    let mut sort_up = false;
                    let mut sort_down = false;
                    let mut sort_colour = false;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.add_space(12.0);
                        let sort = |ui: &mut egui::Ui, icon: Icon, label: &str, tip: &str, enabled: bool| -> bool {
                            let text = crate::widgets::tr(ui, label).to_string();
                            let font = crate::theme::ui_font(13.0);
                            let base = if enabled { t.text_dim } else { t.text_disabled };
                            let galley = ui.painter().layout_no_wrap(text.clone(), font.clone(), base);
                            let w = 18.0 + 4.0 + galley.size().x + 2.0;
                            let sense = if enabled { Sense::click() } else { Sense::hover() };
                            let (rect, resp) = ui.allocate_exact_size(vec2(w, 22.0), sense);
                            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, text.clone()));
                            if enabled && resp.hovered() {
                                ui.painter().rect_filled(rect.shrink2(vec2(2.0, 0.0)), 5.0, t.hover);
                            }
                            icons::paint(
                                ui.painter(),
                                Rect::from_center_size(pos2(rect.left() + 11.0, rect.center().y), vec2(14.0, 14.0)),
                                icon,
                                if enabled && resp.hovered() { t.text } else { base },
                            );
                            ui.painter().galley(pos2(rect.left() + 20.0, rect.center().y - galley.size().y / 2.0), galley, base);
                            let resp = resp.on_hover_text(crate::widgets::tr(ui, tip));
                            enabled && resp.clicked()
                        };
                        if sort(ui, Icon::SortAsc, "A→Z", "↑  Sort Ascending", !sort_blocked) {
                            sort_up = true;
                        }
                        ui.add_space(6.0);
                        if sort(ui, Icon::SortDesc, "Z→A", "↓  Sort Descending", !sort_blocked) {
                            sort_down = true;
                        }
                        ui.add_space(6.0);
                        if sort(ui, Icon::Fill, "Sort by Fill Colour", "Sorts by fill colour value; equal colours stay grouped.", !sort_blocked) {
                            sort_colour = true;
                        }
                    });
                    if sort_blocked {
                        pad(ui, 4.0);
                        ui.horizontal(|ui| {
                            ui.add_space(12.0);
                            let reason = if table_overlap {
                                "This filter covers a table; sorting is unavailable here."
                            } else {
                                "Clear the filter before sorting."
                            };
                            ui.label(egui::RichText::new(crate::widgets::tr(ui, reason)).font(crate::theme::ui_font(11.5)).color(t.text_dim));
                        });
                    }
                    if sort_up || sort_down {
                        let order = if sort_up { "asc" } else { "desc" };
                        if run_menu_command(
                            app,
                            "data.sort",
                            json!({"range": af_range.a1(), "header": true, "keys": [{"column": letters.as_str(), "order": order}]}),
                        ) {
                            close = true;
                        }
                    }
                    if sort_colour
                        && run_menu_command(
                            app,
                            "data.sort",
                            json!({
                                "range": af_range.a1(),
                                "header": true,
                                "keys": [{"column": letters.as_str(), "by": "cellColor", "order": "asc"}]
                            }),
                        )
                    {
                        close = true;
                    }

                    // ── Tabs ────────────────────────────────────────────────────────────────
                    pad(ui, 8.0);
                    let mut tab = draft.tab;
                    let mut clear_column_now = false;
                    ui.scope(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        for row in &tab_rows {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 0.0;
                                ui.add_space(12.0);
                                for (i, label, width) in row {
                                    let galley = ui.painter().layout_no_wrap(label.clone(), crate::theme::ui_font(13.0), t.text);
                                    let (rect, resp) = ui.allocate_exact_size(vec2(*width, 26.0), egui::Sense::click());
                                    let is_clear = *i == 3;
                                    if is_clear {
                                        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label.clone()));
                                    } else {
                                        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, tab == *i && *i < 3, label.clone()));
                                    }
                                    let active = !is_clear && tab == *i;
                                    let color = if active || resp.hovered() { t.text } else { t.text_dim };
                                    ui.painter().galley(
                                        pos2(rect.center().x - galley.size().x / 2.0, rect.center().y - galley.size().y / 2.0),
                                        galley,
                                        color,
                                    );
                                    if active {
                                        ui.painter().rect_filled(
                                            Rect::from_min_size(pos2(rect.left() + 6.0, rect.bottom() - 2.0), vec2(rect.width() - 12.0, 2.0)),
                                            1.0,
                                            t.accent,
                                        );
                                    }
                                    if resp.clicked() {
                                        if is_clear {
                                            clear_column_now = true;
                                        } else {
                                            tab = *i;
                                        }
                                    }
                                    ui.add_space(4.0);
                                }
                            });
                        }
                    });
                    draft.tab = tab;
                    if clear_column_now
                        && run_menu_command(app, "data.filterBy", json!({"column": letters.as_str(), "clear": true}))
                    {
                        close = true;
                    }
                    let line = ui.available_width();
                    let (sep, _) = ui.allocate_exact_size(vec2(line, 1.0), egui::Sense::hover());
                    ui.painter().rect_filled(sep, 0.0, t.separator);
                    pad(ui, 8.0);
                };

                // ── Body: the controls scroll; the footer stays put ─────────────────────
                let draw_body = |ui: &mut egui::Ui, draft: &mut Draft, viewport: Option<Rect>| {
                    let tab = draft.tab;
                    if draft.unsupported {
                        pad(ui, 4.0);
                        ui.horizontal(|ui| {
                            ui.add_space(12.0);
                            ui.label(
                                egui::RichText::new(crate::widgets::tr(ui, "This filter can't be shown here; changing it replaces the rule."))
                                    .font(crate::theme::ui_font(11.5))
                                    .color(t.text_dim),
                            );
                        });
                        pad(ui, 4.0);
                    }
                    if tab == 0 {
                        let checks_was = draft.checks.clone();
                        let search_was = draft.search.clone();
                        let mut checks = draft.checks.clone();
                        let mut search = draft.search.clone();
                        // ── Search field ───────────────────────────────────────────
                        let mut field: Option<egui::Response> = None;
                        ui.horizontal(|ui| {
                            ui.add_space(12.0);
                            let w = ui.available_width() - 12.0;
                            let (rect, _) = ui.allocate_exact_size(vec2(w, 30.0), egui::Sense::hover());
                            ui.painter().rect_filled(rect, 6.0, t.input_bg);
                            ui.painter().rect_stroke(rect, 6.0, egui::Stroke::new(1.0, t.input_border), egui::StrokeKind::Inside);
                            icons::paint(
                                ui.painter(),
                                Rect::from_center_size(pos2(rect.left() + 16.0, rect.center().y), vec2(14.0, 14.0)),
                                Icon::Search,
                                t.text_dim,
                            );
                            let edit_rect = Rect::from_min_max(pos2(rect.left() + 28.0, rect.top()), pos2(rect.right() - 10.0, rect.bottom()));
                            let mut child =
                                ui.new_child(egui::UiBuilder::new().max_rect(edit_rect).layout(egui::Layout::left_to_right(egui::Align::Center)));
                            let hint = crate::widgets::tr(&child, "Contains any keyword, separated by spaces").to_string();
                            let edit = egui::TextEdit::singleline(&mut search)
                                .id(egui::Id::unique(("filter_search_input", col)))
                                .frame(egui::Frame::NONE)
                                .font(crate::theme::ui_font(13.0))
                                .hint_text(egui::RichText::new(&hint).color(t.text_disabled))
                                .desired_width(f32::INFINITY);
                            let resp = child.add(edit);
                            child.ctx().accesskit_node_builder(resp.id, |n| n.set_label(hint));
                            field = Some(resp);
                        });
                        if !was_open && let Some(field) = &field {
                            field.request_focus();
                        }
                        pad(ui, 8.0);
                        let words = search_words(&search);
                        let blanks = crate::widgets::tr(ui, FILTER_BLANKS).to_lowercase();
                        let matching: Vec<usize> = (0..checks.len()).filter(|i| value_matches(&checks[*i].0, &words, &blanks)).collect();
                        let all = matching.iter().all(|i| checks[*i].1);
                        // ── Quick row ────────────────────────────────────────────────
                        ui.horizontal(|ui| {
                            let all_label = crate::widgets::tr(ui, "Select All");
                            let count = matching.len().to_string();
                            let room = crate::widgets::check_row_width_with_detail(ui, all_label, &count);
                            if crate::widgets::check_row(ui, all_label, all, Some(&count), room).clicked() {
                                let all_new = !all;
                                for &i in &matching {
                                    checks[i].1 = all_new;
                                }
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.add_space(12.0);
                                let quick = |ui: &mut egui::Ui, label: &str| {
                                    let text = crate::widgets::tr(ui, label);
                                    let galley = ui.painter().layout_no_wrap(text.to_string(), crate::theme::ui_font(12.0), t.text_dim);
                                    let (rect, resp) = ui.allocate_exact_size(vec2(galley.size().x + 8.0, 20.0), egui::Sense::click());
                                    let info_label = crate::widgets::tr(ui, label).to_string();
                                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, info_label.clone()));
                                    let c = if resp.hovered() { t.text } else { t.text_dim };
                                    ui.painter().galley(
                                        pos2(rect.center().x - galley.size().x / 2.0, rect.center().y - galley.size().y / 2.0),
                                        galley,
                                        c,
                                    );
                                    resp.clicked()
                                };
                                if quick(ui, "Unique") {
                                    for &i in &matching {
                                        checks[i].1 = checks[i].2 == 1;
                                    }
                                }
                                if quick(ui, "Duplicates") {
                                    for &i in &matching {
                                        checks[i].1 = checks[i].2 > 1;
                                    }
                                }
                                if quick(ui, "Invert") {
                                    for &i in &matching {
                                        checks[i].1 = !checks[i].1;
                                    }
                                }
                            });
                        });
                        pad(ui, 6.0);
                        // ── Value list ───────────────────────────────────────────────
                        let row_h = crate::widgets::MENU_ROW_HEIGHT;
                        let blanks_label = crate::widgets::tr(ui, FILTER_BLANKS).to_string();
                        if matching.is_empty() {
                            pad(ui, 18.0);
                            ui.horizontal(|ui| {
                                ui.add_space(12.0);
                                ui.label(egui::RichText::new(crate::widgets::tr(ui, "No matching values")).size(13.0).color(t.text_dim));
                            });
                            pad(ui, 18.0);
                        } else {
                            let only_label = crate::widgets::tr(ui, "Filter only this item").to_string();
                            let rows = |ui: &mut egui::Ui, range: std::ops::Range<usize>| {
                                let width = ui.available_width();
                                for &i in &matching[range] {
                                    let (v, on, n) = &mut checks[i];
                                    let label = if v == FILTER_BLANKS { blanks_label.clone() } else { v.clone() };
                                    let full = v.clone();
                                    let count = format!("{n}");
                                    let press_rec = draft.only_press.and_then(|(idx, began)| (idx == i).then_some(began));
                                    let out = filter_value_row(ui, &label, &full, *on, &count, width, &only_label, press_rec);
                                    if let Some(began) = out.press_in_action {
                                        draft.only_press = Some((i, began));
                                    }
                                    match out.click {
                                        FilterValueRow::Toggle => *on = !*on,
                                        FilterValueRow::OnlyThis => {
                                            draft.only_this = Some(if full == FILTER_BLANKS {
                                                (String::new(), true)
                                            } else {
                                                (full, false)
                                            });
                                        }
                                        FilterValueRow::None => {}
                                    }
                                    if matches!(out.click, FilterValueRow::Toggle | FilterValueRow::OnlyThis) {
                                        draft.only_press = None;
                                    }
                                }
                            };
                            if let Some(viewport) = viewport {
                                show_rows_in_viewport(ui, viewport, row_h, matching.len(), rows);
                            } else {
                                egui::ScrollArea::vertical()
                                    .id_salt("filter_values_list")
                                    .max_height(240.0)
                                    .auto_shrink([false, true])
                                    .show_rows(ui, row_h, matching.len(), rows);
                            }
                            // No button held anywhere: a press record from an earlier
                            // gesture (released off-row = cancelled) must not partition
                            // the next click. Cleared after every row has read it, so
                            // row order in the list cannot erase it mid-frame.
                            if !ui.input(|input| input.pointer.any_down()) {
                                draft.only_press = None;
                            }
                        }
                        if draft.more_values {
                            pad(ui, 4.0);
                            ui.horizontal(|ui| {
                                ui.add_space(12.0);
                                let note = crate::widgets::tr(ui, "Only the first {n} values are listed.")
                                    .replace("{n}", &cella_engine::cmd::data::FILTER_VALUES_MAX.to_string());
                                ui.label(egui::RichText::new(note).size(12.0).color(t.text_dim));
                            });
                        }
                        if checks != checks_was || search != search_was {
                            draft.edited_tab = Some(0);
                        }
                        draft.checks = checks;
                        draft.search = search;
                    } else if tab == 1 {
                        // ── By colour ──────────────────────────────────────────────
                        let colours_key = egui::Id::unique(("filter_colours", si, col, revision));
                        let colours: Vec<(Color, u32)> = ui.ctx().data_mut(|d| match d.get_temp(colours_key) {
                            Some(v) => v,
                            None => {
                                let v = if virtual_filter {
                                    range_fill_colours(&wb, sh, col, af_range)
                                } else {
                                    cella_engine::cmd::data::filter_fill_colours(&wb, si, col)
                                };
                                d.insert_temp(colours_key, v.clone());
                                v
                            }
                        });
                        // Only explicit RGB fills can be sent back losslessly: `data.filterBy` does
                        // not accept "auto" (no fill), and a theme colour compares by slot, not by
                        // the resolved hex this menu would send.
                        let has_unsupported_colours = colours.iter().any(|(c, _)| !matches!(c, Color::Rgb(_)));
                        let colours: Vec<(Color, u32)> = colours.into_iter().filter(|(c, _)| matches!(c, Color::Rgb(_))).collect();
                        if has_unsupported_colours {
                            pad(ui, 4.0);
                            ui.horizontal(|ui| {
                                ui.add_space(12.0);
                                ui.label(
                                    egui::RichText::new(crate::widgets::tr(ui, "No fill and theme colours can't be filtered here."))
                                        .font(crate::theme::ui_font(11.5))
                                        .color(t.text_dim),
                                );
                            });
                            pad(ui, 4.0);
                        }
                        let pick_was = draft.pick;
                        let mut pick = draft.pick;
                        let row_h = 26.0;
                        {
                            let rows = |ui: &mut egui::Ui, range: std::ops::Range<usize>| {
                                for (c, n) in &colours[range] {
                                    let rgb = c.resolve(&wb.theme);
                                    let key_rgb = rgb.map(|[r, g, b]| u32::from_be_bytes([0, r, g, b]));
                                    let selected = pick == Some(key_rgb);
                                    let label_for_row = match rgb {
                                        Some([r, g, b]) => format!("#{r:02X}{g:02X}{b:02X}"),
                                        None => crate::widgets::tr(ui, "No Fill").to_string(),
                                    };
                                    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), egui::Sense::click());
                                    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, label_for_row.clone()));
                                    if selected {
                                        ui.painter().rect_filled(rect.shrink2(vec2(8.0, 1.0)), 5.0, t.accent_soft);
                                    } else if resp.hovered() {
                                        ui.painter().rect_filled(rect.shrink2(vec2(8.0, 1.0)), 5.0, t.hover);
                                    }
                                    let swatch = Rect::from_center_size(pos2(rect.left() + 26.0, rect.center().y), vec2(16.0, 16.0));
                                    if let Some([r, g, b]) = rgb {
                                        ui.painter().rect_filled(swatch, 3.0, egui::Color32::from_rgb(r, g, b));
                                    }
                                    ui.painter().rect_stroke(swatch, 3.0, egui::Stroke::new(1.0, t.input_border), egui::StrokeKind::Inside);
                                    let label = match rgb {
                                        Some([r, g, b]) => format!("#{r:02X}{g:02X}{b:02X}"),
                                        None => crate::widgets::tr(ui, "No Fill").to_string(),
                                    };
                                    ui.painter().text(
                                        pos2(rect.left() + 40.0, rect.center().y),
                                        egui::Align2::LEFT_CENTER,
                                        label,
                                        crate::theme::ui_font(13.0),
                                        t.text,
                                    );
                                    ui.painter().text(
                                        pos2(rect.right() - 12.0, rect.center().y),
                                        egui::Align2::RIGHT_CENTER,
                                        format!("{n}"),
                                        crate::theme::ui_font(12.0),
                                        t.text_dim,
                                    );
                                    if resp.clicked() {
                                        pick = Some(key_rgb);
                                    }
                                }
                            };
                            if let Some(viewport) = viewport {
                                show_rows_in_viewport(ui, viewport, row_h, colours.len(), rows);
                            } else {
                                egui::ScrollArea::vertical()
                                    .id_salt("filter_colour_list")
                                    .max_height(240.0)
                                    .auto_shrink([false, true])
                                    .show_rows(ui, row_h, colours.len(), rows);
                            }
                        }
                        if pick != pick_was {
                            draft.edited_tab = Some(1);
                        }
                        draft.pick = pick;
                    } else {
                        // ── Conditions ─────────────────────────────────────────────
                        let mut op = draft.op;
                        let mut a = draft.a.clone();
                        let mut b = draft.b.clone();
                        let row_h = 24.0;
                        let op_rows = ops.len() + usize::from(numeric);
                        // The operator list is short and lives in the menu body's scroll area; drawing
                        // every row directly keeps the last one (Between…) clickable without a nested
                        // scroll viewport clipping it.
                        for i in 0..op_rows {
                            let is_between = numeric && i == ops.len();
                            let label = if is_between {
                                crate::widgets::tr(ui, "Between…").to_string()
                            } else {
                                crate::widgets::tr(ui, ops[i].0).to_string()
                            };
                            let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), egui::Sense::click());
                            let active = op == i;
                            let info_label = label.clone();
                            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::MenuItem, true, active, info_label.clone()));
                            if active {
                                ui.painter().rect_filled(rect.shrink2(vec2(8.0, 1.0)), 5.0, t.accent_soft);
                            } else if resp.hovered() {
                                ui.painter().rect_filled(rect.shrink2(vec2(8.0, 1.0)), 5.0, t.hover);
                            }
                            ui.painter().text(
                                pos2(rect.left() + 12.0, rect.center().y),
                                egui::Align2::LEFT_CENTER,
                                label,
                                crate::theme::ui_font(13.0),
                                t.text,
                            );
                            if resp.clicked() {
                                op = i;
                            }
                        }
                        pad(ui, 8.0);
                        let between = numeric && op == ops.len();
                        let field = |ui: &mut egui::Ui, text: &mut String, hint: &str| {
                            ui.horizontal(|ui| {
                                ui.add_space(12.0);
                                let w = ui.available_width() - 12.0;
                                let (rect, _) = ui.allocate_exact_size(vec2(w, 30.0), egui::Sense::hover());
                                ui.painter().rect_filled(rect, 6.0, t.input_bg);
                                ui.painter().rect_stroke(rect, 6.0, egui::Stroke::new(1.0, t.input_border), egui::StrokeKind::Inside);
                                let edit_rect = Rect::from_min_max(pos2(rect.left() + 10.0, rect.top()), pos2(rect.right() - 10.0, rect.bottom()));
                                let mut child = ui.new_child(
                                    egui::UiBuilder::new().max_rect(edit_rect).layout(egui::Layout::left_to_right(egui::Align::Center)),
                                );
                                let edit = egui::TextEdit::singleline(text)
                                    .id(egui::Id::unique(("filter_condition", hint)))
                                    .frame(egui::Frame::NONE)
                                    .font(crate::theme::ui_font(13.0))
                                    .hint_text(egui::RichText::new(hint).color(t.text_dim))
                                    .desired_width(f32::INFINITY);
                                let resp = child.add(edit);
                                child.ctx().accesskit_node_builder(resp.id, |n| n.set_label(hint));
                            });
                        };
                        field(ui, &mut a, crate::widgets::tr(ui, "Type a value to filter by"));
                        if between {
                            pad(ui, 6.0);
                            field(ui, &mut b, crate::widgets::tr(ui, "and"));
                        }
                        pad(ui, 8.0);
                        if op != draft.op || a != draft.a || b != draft.b {
                            draft.edited_tab = Some(2);
                        }
                        draft.op = op;
                        draft.a = a;
                        draft.b = b;
                    }
                };
                if compact {
                    egui::ScrollArea::vertical()
                        .id_salt("filter_body")
                        .max_height(scroll_max)
                        .auto_shrink([false, true])
                        .show_viewport(ui, |ui, viewport| {
                            draw_chrome(ui, app, &mut draft);
                            draw_body(ui, &mut draft, Some(viewport));
                        });
                } else {
                    draw_chrome(ui, app, &mut draft);
                    egui::ScrollArea::vertical()
                        .id_salt("filter_body")
                        .max_height(scroll_max)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            draw_body(ui, &mut draft, None);
                        });
                }

                // "Filter only this item": apply now, this column only (`data.filterBy`
                // replaces just this column's criterion), through the menu's range when the
                // table's filter is not installed yet.
                if let Some((value, blanks_only)) = draft.only_this.take() {
                    let payload = only_this_payload(&letters, &value, blanks_only, virtual_filter.then(|| af_range.a1()).as_deref());
                    if run_menu_command(app, "data.filterBy", payload) {
                        close = true;
                    }
                }

                let blanks = crate::widgets::tr(ui, FILTER_BLANKS).to_lowercase();
                let (apply, can_apply): (Option<serde_json::Value>, bool) = match draft.tab {
                    0 => {
                        let words = search_words(&draft.search);
                        let has_match = draft.checks.iter().any(|(v, _, _)| value_matches(v, &words, &blanks));
                        let visible = visible_checks(&draft.checks, &words, &blanks);
                        let can_apply = visible.iter().any(|(_, on, _)| *on);
                        let apply = if !has_match {
                            None
                        } else if visible.iter().all(|(_, on, _)| *on) {
                            Some(json!({"column": letters.as_str(), "clear": true}))
                        } else {
                            let blanks = visible.iter().any(|(v, on, _)| v == FILTER_BLANKS && *on);
                            let vals: Vec<String> = visible.iter().filter(|(v, on, _)| *on && v != FILTER_BLANKS).map(|(v, _, _)| v.clone()).collect();
                            Some(json!({"column": letters.as_str(), "values": vals, "blanks": blanks}))
                        };
                        (apply, can_apply)
                    }
                    1 => {
                        let can_apply = draft.pick.is_some();
                        let apply = match draft.pick {
                            Some(Some(rgb)) => json!({"column": letters.as_str(), "fillColor": format!("#{rgb:06X}")}),
                            Some(None) => json!({"column": letters.as_str(), "fillColor": "auto"}),
                            None => json!({"column": letters.as_str(), "clear": true}),
                        };
                        (Some(apply), can_apply)
                    }
                    _ => {
                        let between = numeric && draft.op == ops.len();
                        let complete = !draft.a.is_empty() && (!between || !draft.b.is_empty());
                        let can_apply = complete;
                        let apply = if between && !complete {
                            None
                        } else if draft.a.is_empty() {
                            Some(json!({"column": letters.as_str(), "clear": true}))
                        } else if between {
                            Some(json!({"column": letters.as_str(), "custom": {"op": ">=", "value": draft.a.clone(), "op2": "<=", "value2": draft.b.clone(), "and": true}}))
                        } else {
                            Some(json!({"column": letters.as_str(), "custom": {"op": ops.get(draft.op).map(|(_, o)| *o).unwrap_or("="), "value": draft.a.clone()}}))
                        };
                        (apply, can_apply)
                    }
                };

                // ── Fixed footer ────────────────────────────────────────────────────────
                let (sep, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), egui::Sense::hover());
                ui.painter().rect_filled(sep, 0.0, t.separator);
                pad(ui, 8.0);
                ui.horizontal(|ui| {
                    ui.add_space(12.0);
                    let link = |ui: &mut egui::Ui, label: &str| {
                        let text = crate::widgets::tr(ui, label);
                        let galley = ui.painter().layout_no_wrap(text.to_string(), crate::theme::ui_font(12.0), t.text_dim);
                        let (rect, resp) = ui.allocate_exact_size(vec2(galley.size().x + 6.0, 20.0), egui::Sense::click());
                        let info_label = crate::widgets::tr(ui, label).to_string();
                        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, info_label.clone()));
                        let c = if resp.hovered() { t.text } else { t.text_dim };
                        ui.painter().galley(pos2(rect.center().x - galley.size().x / 2.0, rect.center().y - galley.size().y / 2.0), galley, c);
                        resp.clicked()
                    };
                    if link(ui, "Analyse") {
                        let mut count = 0u64;
                        let (mut sum, mut min, mut max) = (0.0f64, f64::INFINITY, f64::NEG_INFINITY);
                        for r in af_range.start.row + 1..=af_range.end.row {
                            if sh.is_row_hidden(r) {
                                continue;
                            }
                            if let cella_engine::core::Value::Number(n) = sh.value(CellRef::new(r, col)) {
                                count += 1;
                                sum += n;
                                min = min.min(n);
                                max = max.max(n);
                            }
                        }
                        draft.stats = Some((count, sum, min, max));
                    }
                    ui.add_space(10.0);
                    if link(ui, "Export") {
                        let mut rows: Vec<serde_json::Value> = Vec::new();
                        for r in af_range.start.row..=af_range.end.row {
                            if r > af_range.start.row && sh.is_row_hidden(r) {
                                continue;
                            }
                            let mut line: Vec<serde_json::Value> = Vec::new();
                            for c in af_range.start.col..=af_range.end.col {
                                line.push(match sh.value(CellRef::new(r, c)) {
                                    cella_engine::core::Value::Empty => serde_json::Value::Null,
                                    cella_engine::core::Value::Number(n) => {
                                        serde_json::Number::from_f64(n).map(serde_json::Value::Number).unwrap_or(serde_json::Value::Null)
                                    }
                                    cella_engine::core::Value::Text(t) => serde_json::Value::String(t.to_string()),
                                    cella_engine::core::Value::Bool(b) => serde_json::Value::Bool(b),
                                    cella_engine::core::Value::Error(e) => serde_json::Value::String(e.as_str().to_string()),
                                    cella_engine::core::Value::Array(_) => serde_json::Value::Null,
                                });
                            }
                            rows.push(serde_json::Value::Array(line));
                        }
                        let _ = app.run("home.insertSheet", json!({"name": crate::widgets::tr(ui, "Filtered Rows")}));
                        let _ = app.run("range.setValues", json!({"range": "A1", "values": rows}));
                        close = true;
                    }
                    let buttons_width = ui.available_width();
                    ui.allocate_ui_with_layout(vec2(buttons_width, 28.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_space(12.0);
                        // A dialog's row, on the sheet: the same two buttons, the same 8 px apart.
                        let ok = crate::dialogs::show::dialog_button(ui, "OK", true, true);
                        ui.add_space(8.0);
                        let cancel = crate::dialogs::show::dialog_button(ui, "Cancel", false, true);
                        draft.buttons = vec![ok.id, cancel.id];
                        if cancel.clicked() {
                            close = true;
                        }
                        if ok.clicked() || (enter && can_apply) {
                            match draft.edited_tab {
                                Some(edited) if edited == draft.tab => {
                                    if let Some(mut payload) = apply.clone() {
                                        if virtual_filter
                                            && let Some(obj) = payload.as_object_mut()
                                        {
                                            obj.insert("range".into(), json!(af_range.a1()));
                                        }
                                        if run_menu_command(app, "data.filterBy", payload) {
                                            close = true;
                                        }
                                    }
                                }
                                Some(_) => {}
                                None => close = true,
                            }
                        }
                    });
                });
                if let Some((count, sum, min, max)) = draft.stats {
                    pad(ui, 4.0);
                    ui.horizontal(|ui| {
                        ui.add_space(12.0);
                        let avg = if count > 0 { sum / count as f64 } else { 0.0 };
                        let (min, max) = if count > 0 { (min, max) } else { (0.0, 0.0) };
                        for (label, value) in [
                            ("Count", format!("{count}")),
                            ("Sum", format!("{sum}")),
                            ("Average", format!("{avg:.2}")),
                            ("Min", format!("{min}")),
                            ("Max", format!("{max}")),
                        ] {
                            ui.label(egui::RichText::new(crate::widgets::tr(ui, label)).size(11.5).color(t.text_dim));
                            ui.label(egui::RichText::new(value).size(11.5).color(t.text));
                            ui.add_space(6.0);
                        }
                    });
                }
                pad(ui, 10.0);
            });
    });
    if close || popup_dismissed(&response.response, was_open) {
        ui.ctx().data_mut(|d| {
            d.remove::<Option<Draft>>(draft_key);
            d.remove::<String>(search_key);
            d.remove::<u8>(legacy_tab_key);
            d.remove::<Vec<egui::Id>>(egui::Id::unique(("filter_buttons", col)));
            d.remove::<Vec<(String, bool, u32)>>(egui::Id::unique(("filter_sel", col)));
        });
        app.grid.filter_menu = None;
    } else {
        let search_mirror = draft.search.clone();
        ui.ctx().data_mut(|d| {
            d.insert_temp(search_key, search_mirror);
            d.insert_temp(draft_key, Some(draft));
        });
    }
}

#[cfg(test)]
mod filter_value_tests {
    use super::*;

    fn char_measure(text: &str) -> f32 {
        text.chars().count() as f32 * 10.0
    }

    /// Regression (01): two long values sharing a prefix must still read apart at rest —
    /// the shown label keeps the tail, fits the budget, and a short value is shown whole.
    #[test]
    fn filter_long_same_prefix_values_keep_their_tails() {
        let prefix = "orders-2026-";
        let a = format!("{prefix}alpha-0001");
        let b = format!("{prefix}omega-9999");
        let shown_a = fit_text_middle_with(&a, 140.0, char_measure);
        let shown_b = fit_text_middle_with(&b, 140.0, char_measure);
        assert_ne!(shown_a, shown_b, "same-prefix values must not collapse to one label: {shown_a:?} vs {shown_b:?}");
        assert!(shown_a.ends_with("0001"), "tail of a stays visible: {shown_a:?}");
        assert!(shown_b.ends_with("9999"), "tail of b stays visible: {shown_b:?}");
        assert!(shown_a.starts_with("orders"), "head of a stays visible: {shown_a:?}");
        assert!(char_measure(&shown_a) <= 140.0, "a fits its budget: {shown_a:?}");
        assert!(char_measure(&shown_b) <= 140.0, "b fits its budget: {shown_b:?}");
        assert_eq!(fit_text_middle_with("short", 100.0, char_measure), "short");
        assert_eq!(fit_text_middle_with("", 100.0, char_measure), "");
        assert_eq!(fit_text_middle_with("anything", 0.0, char_measure), "");
    }

    /// Regression (01/02): the label's clip edge stays clear of the count, and of the
    /// hover-only action when it is shown; the count keeps its right edge either way.
    #[test]
    fn filter_value_layout_keeps_label_clear_of_count_and_action() {
        let resting = filter_value_layout(288.0, 24.0, 0.0);
        assert_eq!(resting.action_left, None);
        // label right edge + gap must not reach the count's left edge (288 - inset - count).
        let count_left = 288.0 - crate::widgets::MENU_TEXT_INSET - 24.0;
        assert!(resting.label_right + FILTER_VALUE_GAP <= count_left + 0.001, "{resting:?} vs count_left {count_left}");
        let hovered = filter_value_layout(288.0, 24.0, 72.0);
        let action_left = hovered.action_left.expect("hover shows the action slot");
        assert!(hovered.label_right + FILTER_VALUE_GAP <= action_left + 0.001, "{hovered:?}");
        assert!(action_left + 72.0 + FILTER_VALUE_GAP <= count_left + 0.001, "action must not cover the count: {hovered:?}");
        // A narrow row gives the label up first; the count (and action) keep their slots.
        let narrow = filter_value_layout(40.0, 48.0, 72.0);
        assert!(narrow.label_right <= crate::widgets::MENU_TEXT_INSET + FILTER_CHECK_ROOM + 0.001, "{narrow:?}");
    }

    /// Regression (02): "filter only this item" sends exactly this value (blanks included,
    /// long values verbatim); only this column is named, so other columns' criteria stay.
    #[test]
    fn filter_only_this_payload_carries_one_value_or_blanks() {
        let long = "orders-2026-".repeat(40) + "tail";
        let payload = only_this_payload("B", &long, false, None);
        assert_eq!(payload["column"], "B");
        assert_eq!(payload["values"], serde_json::json!([long.as_str()]));
        assert_eq!(payload["blanks"], false);
        assert!(payload.get("range").is_none(), "installed filters need no range: {payload}");
        assert!(payload.get("clear").is_none(), "must not clear other columns: {payload}");
        let blanks = only_this_payload("C", "", true, Some("A1:C9"));
        assert_eq!(blanks["values"], serde_json::json!([]));
        assert_eq!(blanks["blanks"], true);
        assert_eq!(blanks["range"], "A1:C9", "a virtual table filter installs through its range");
    }

    /// Regression (02 review): a value carrying newlines/tabs must read on one line in the
    /// row and in its (width-capped) tip — flattening is 1:1, nothing else is lost.
    #[test]
    fn filter_value_single_line_flattens_newlines_for_label_and_tip() {
        let long = format!("{}tail\nsecond\r\nthird\tend", "x".repeat(300));
        let line = filter_value_single_line(&long);
        assert!(!line.contains('\n') && !line.contains('\r') && !line.contains('\t'), "{line:?}");
        assert!(line.ends_with("third end"), "{line:?}");
        assert_eq!(line.chars().count(), long.chars().count(), "flattening replaces, never drops");
    }

    /// Drives one `filter_value_row` through real egui frames with synthetic pointer
    /// events, mirroring the production press-record bookkeeping in the rows closure.
    struct RowDrive {
        ctx: egui::Context,
        time: f64,
        press: Option<bool>,
        presses: Vec<Option<bool>>,
        outcomes: Vec<FilterValueRow>,
        actions: Vec<Option<Rect>>,
        rows: Vec<Rect>,
    }

    impl RowDrive {
        fn new() -> RowDrive {
            RowDrive {
                ctx: egui::Context::default(),
                time: 0.0,
                press: None,
                presses: Vec::new(),
                outcomes: Vec::new(),
                actions: Vec::new(),
                rows: Vec::new(),
            }
        }

        fn frame(&mut self, events: Vec<egui::Event>, cover: bool) {
            self.time += 0.016;
            let press = self.press;
            let mut seen: Option<(FilterValueRowOutcome, bool)> = None;
            let mut output = self.ctx.run_ui(
                egui::RawInput {
                    events,
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(320.0, 160.0))),
                    time: Some(self.time),
                    ..Default::default()
                },
                |ui| {
                    let out =
                        filter_value_row(ui, "orders-2026-alpha-0001", "orders-2026-alpha-0001", false, "3", 288.0, "Filter only this item", press);
                    if cover {
                        // A real covering surface: the shared popup host draws it (stable
                        // id across frames, painted frame on the Tooltip layer above the
                        // row), and a click-sense widget inside — a hover-only widget does
                        // not occlude the hit test below it, so it is not a real cover.
                        let _ = crate::widgets::floating_action_bar(ui.ctx(), ui.scope_id().with("filter_cover"), pos2(0.0, 0.0), |ui| {
                            ui.allocate_exact_size(vec2(320.0, 160.0), egui::Sense::click());
                        });
                    }
                    let down = ui.input(|i| i.pointer.any_down());
                    seen = Some((out, down));
                },
            );
            output.textures_delta.clear();
            let (out, down) = seen.expect("the row drew");
            if let Some(b) = out.press_in_action {
                self.press = Some(b);
            }
            if !down {
                self.press = None;
            }
            self.presses.push(out.press_in_action);
            self.outcomes.push(out.click);
            self.actions.push(out.action_rect);
            self.rows.push(out.rect);
        }

        fn button(pos: egui::Pos2, pressed: bool) -> egui::Event {
            egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE }
        }
    }

    /// Regression (02 review): the hover-only action must not flicker between frames (one
    /// interaction response owns the row), a press begun in the action filters only this
    /// item, a press begun on the label toggles even when released over the action, and
    /// dragging off cancels. Under a covering layer nothing responds.
    #[test]
    fn filter_only_this_action_is_stable_and_press_partitioned() {
        // Press in the action, held over several frames, released there: only-this, once.
        let mut d = RowDrive::new();
        d.frame(vec![egui::Event::PointerMoved(pos2(60.0, 10.0))], false);
        d.frame(vec![egui::Event::PointerMoved(pos2(60.0, 10.0))], false);
        let row = d.rows[0];
        let action = d.actions.last().copied().flatten().expect("hovering the row shows the action");
        for _ in 0..3 {
            d.frame(vec![egui::Event::PointerMoved(action.center())], false);
        }
        assert_eq!(&d.actions[2..], &[Some(action), Some(action), Some(action)], "action slot stable while hovering: {:?}", d.actions);
        assert!(d.outcomes.iter().all(|o| *o == FilterValueRow::None), "hover alone clicks nothing: {:?}", d.outcomes);
        d.frame(vec![RowDrive::button(action.center(), true)], false);
        assert_eq!(d.presses.last(), Some(&Some(true)), "press began in the action");
        d.frame(vec![], false);
        d.frame(vec![RowDrive::button(action.center(), false)], false);
        assert_eq!(d.outcomes.last(), Some(&FilterValueRow::OnlyThis), "release in the action fires only-this: {:?}", d.outcomes);
        assert_eq!(d.outcomes.iter().filter(|o| **o == FilterValueRow::OnlyThis).count(), 1);
        assert!(!d.outcomes.contains(&FilterValueRow::Toggle), "never fell back to a toggle: {:?}", d.outcomes);
        let _ = row;

        // Press just outside the action slot and release just inside it: a click (egui
        // registers a click only within a short distance of the press), and the press
        // origin decides — a toggle, not only-this, although the release point is in
        // the slot. Frames: press at slot.left-2, move to slot.left+2, release there.
        let mut d = RowDrive::new();
        d.frame(vec![egui::Event::PointerMoved(pos2(60.0, 10.0))], false);
        d.frame(vec![egui::Event::PointerMoved(pos2(60.0, 10.0))], false);
        let action = d.actions.last().copied().flatten().expect("hovering the row shows the action");
        let press_at = pos2(action.left() - 2.0, action.center().y);
        let release_at = pos2(action.left() + 2.0, action.center().y);
        d.frame(vec![RowDrive::button(press_at, true)], false);
        assert_eq!(d.presses.last(), Some(&Some(false)), "press began outside the action slot");
        d.frame(vec![egui::Event::PointerMoved(release_at)], false);
        d.frame(vec![RowDrive::button(release_at, false)], false);
        assert_eq!(d.outcomes.last(), Some(&FilterValueRow::Toggle), "press origin decides: {:?}", d.outcomes);
        assert!(!d.outcomes.contains(&FilterValueRow::OnlyThis));

        // A long drag from the label to the action centre is a drag, not a click (see
        // egui's click-distance rule): the press origin is still recorded, but nothing
        // fires on release. Frames: press on the label, move to the action centre,
        // release there.
        let mut d = RowDrive::new();
        d.frame(vec![egui::Event::PointerMoved(pos2(60.0, 10.0))], false);
        d.frame(vec![egui::Event::PointerMoved(pos2(60.0, 10.0))], false);
        let action = d.actions.last().copied().flatten().expect("hovering the row shows the action");
        d.frame(vec![RowDrive::button(pos2(60.0, 10.0), true)], false);
        assert_eq!(d.presses.last(), Some(&Some(false)), "press began on the label");
        d.frame(vec![egui::Event::PointerMoved(action.center())], false);
        d.frame(vec![RowDrive::button(action.center(), false)], false);
        assert!(d.outcomes.iter().all(|o| *o == FilterValueRow::None), "a long drag cancels: {:?}", d.outcomes);

        // Press in the action, drag off the row, release outside: cancelled, nothing fires.
        let mut d = RowDrive::new();
        d.frame(vec![egui::Event::PointerMoved(pos2(60.0, 10.0))], false);
        d.frame(vec![egui::Event::PointerMoved(pos2(60.0, 10.0))], false);
        let action = d.actions.last().copied().flatten().expect("hovering the row shows the action");
        d.frame(vec![RowDrive::button(action.center(), true)], false);
        d.frame(vec![egui::Event::PointerMoved(pos2(10.0, 120.0))], false);
        d.frame(vec![RowDrive::button(pos2(10.0, 120.0), false)], false);
        assert!(d.outcomes.iter().all(|o| *o == FilterValueRow::None), "drag-off cancels: {:?}", d.outcomes);

        // Covered by a higher layer: the action is not shown and clicks do not land.
        let mut d = RowDrive::new();
        d.frame(vec![egui::Event::PointerMoved(pos2(60.0, 10.0))], false);
        let row = d.rows[0];
        let at = pos2(row.right() - 40.0, row.center().y);
        d.frame(vec![egui::Event::PointerMoved(at)], true);
        d.frame(vec![egui::Event::PointerMoved(at)], true);
        // egui shows a new Area in a sizing pass first (invisible, not interactable);
        // it occludes only from its first real show on the next frame, exactly as a
        // real popup does. Asserting during the sizing frame measured that warm-up,
        // not the covered row.
        d.frame(vec![egui::Event::PointerMoved(at)], true);
        assert_eq!(d.actions.last(), Some(&None), "covered row shows no action: {:?}", d.actions);
        d.frame(vec![RowDrive::button(at, true)], true);
        d.frame(vec![RowDrive::button(at, false)], true);
        assert!(d.outcomes.iter().all(|o| *o == FilterValueRow::None), "covered row does not respond: {:?}", d.outcomes);
    }
}
