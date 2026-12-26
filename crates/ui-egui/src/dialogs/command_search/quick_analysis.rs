//! The Quick Analysis panel drawn in the command-search window.
//!
//! It is a UI-only surface over `command_fit::quick`: the plan is read once when the panel opens,
//! every row is a read-only preview, and an action runs once only after an explicit choice and a
//! matching plan generation. The entry itself appears only for an explicit keyword in the command
//! search query; no engine command, shortcut, right-click item or persisted preference is added.

use egui::{Key, Modifiers, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2, pos2, vec2};
use serde_json::json;

use std::sync::{Arc, Mutex};

use crate::SheetApp;
use crate::command_fit::pivot_confirm::{Deny as PivotDeny, PivotConfirmPlan, prepare_pivot_confirm};
use crate::command_fit::quick::{self, Plan, Row};
use crate::i18n::Language;
use crate::theme::{self, Tokens};

pub(super) const ENTRY_ID: &str = "ui.quickAnalysis";
pub(super) const STALE_NOTICE: &str = "Selection or worksheet changed. Close and reopen Quick Analysis.";
pub(super) const PIVOT_FAIL_NOTICE: &str = "The pivot table could not be created. Close and reopen Quick Analysis.";
const TITLE_KEY: &str = "Quick Analysis";
const ACTION_KEYS: [&str; 7] = ["Sum", "Average", "Conditional Formatting", "Table", "Chart", "Sparkline", "PivotTable"];
const EFFECT_KEYS: [&str; 7] = [
    "Writes SUM formulas to the cells shown.",
    "Writes AVERAGE formulas to the cells shown.",
    "Opens the New Formatting Rule dialog.",
    "Creates a filtered table from the selection.",
    "Inserts a column chart; its anchor may cover data.",
    "Adds a line sparkline immediately to the right of the selection.",
    "Creates a pivot table on a new worksheet at A3.",
];
const ROW_PAD_X: f32 = 8.0;
const ROW_PAD_Y: f32 = 4.0;
const ROW_TEXT_GAP: f32 = 1.0;
const ROW_CORNER: f32 = 4.0;
const POSITION_GAP: f32 = 12.0;

/// The panel's pinned plan and interaction state for one open panel.
#[derive(Clone)]
pub(crate) struct State {
    pub(super) plan: Plan,
    pub(super) address: String,
    pub(super) choice: Option<usize>,
    pub(super) notice: Option<&'static str>,
    /// The one-shot pivot confirmation prepared with the preview when the
    /// pivot row is ready. Confirmation consumes it exactly once; it is
    /// never cloned, rebuilt at confirm time, or reachable from the raw
    /// command queue.
    pub(super) pivot_plan: Option<Arc<Mutex<Option<PivotConfirmPlan>>>>,
}

impl std::fmt::Debug for State {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("QuickAnalysis")
            .field("address", &self.address)
            .field("choice", &self.choice)
            .field("notice", &self.notice)
            .finish_non_exhaustive()
    }
}

impl State {
    pub(super) fn new(plan: Plan, address: String) -> Self {
        Self { plan, address, choice: None, notice: None, pivot_plan: None }
    }
}

/// True only for a deliberate Quick Analysis query keyword. The comparison ignores surrounding
/// and embedded whitespace as well as case, so "Quick Analysis", "quickanalysis", "analysis",
/// "快速分析" and "分析" all reach it, while an unrelated sentence containing 分析 does not.
pub(super) fn matches_entry_keyword(query: &str) -> bool {
    let compact = compact_query(query);
    matches!(compact.as_str(), "quickanalysis" | "quick-analysis" | "analysis" | "快速分析" | "分析")
}

/// Whether the query names the Quick Analysis entry itself, so the ordinary unique exact-match
/// Enter rule can open it without a separate arrow choice.
pub(super) fn exact_entry_query(query: &str) -> bool {
    let compact = compact_query(query);
    matches!(compact.as_str(), "quickanalysis" | "quick-analysis" | "快速分析")
}

fn compact_query(query: &str) -> String {
    query.chars().filter(|c| !c.is_whitespace()).flat_map(|c| c.to_lowercase()).collect()
}

pub(super) fn entry_label(lang: Language) -> String {
    lang.tr(TITLE_KEY).to_string()
}

fn title_width(ctx: &egui::Context, text: &str) -> f32 {
    ctx.fonts_mut(|fonts| fonts.layout_no_wrap(text.to_owned(), theme::ui_bold(15.0), egui::Color32::PLACEHOLDER)).size().x
}

fn title_prefix(ctx: &egui::Context, text: &str, max_width: f32) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut lo = 0usize;
    let mut hi = chars.len();
    while lo < hi {
        let mid = lo + (hi - lo).div_ceil(2);
        let candidate: String = chars[..mid].iter().collect();
        if title_width(ctx, &candidate) <= max_width {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    chars[..lo].iter().collect()
}

/// Keeps `address` complete and makes room for it by shortening the localized heading instead.
fn title_with_address(ctx: &egui::Context, name: &str, sep: &str, address: &str, room: f32) -> String {
    let ellipsis = "…";
    let with_sep = format!("{sep}{address}");
    let full = format!("{name}{with_sep}");
    if title_width(ctx, &full) <= room {
        return full;
    }
    if title_width(ctx, &with_sep) <= room {
        let heading_room = room - title_width(ctx, &with_sep) - title_width(ctx, ellipsis);
        if heading_room > 0.0 {
            let heading = title_prefix(ctx, name, heading_room);
            if !heading.is_empty() {
                return format!("{heading}{ellipsis}{with_sep}");
            }
        }
    }
    if title_width(ctx, address) <= room {
        let heading_room = (room - title_width(ctx, address) - title_width(ctx, ellipsis)).max(0.0);
        let heading = title_prefix(ctx, name, heading_room);
        if !heading.is_empty() {
            return format!("{heading}{ellipsis}{address}");
        }
        return address.to_string();
    }
    // The address alone cannot fit beside the close button at this width; never truncate it.
    address.to_string()
}

/// The localized title plus the selection address. When the full title would reach the close
/// button, shorten only the worksheet name first, keeping `!A1:B4` complete; if the range alone
/// leaves no usable room for the sheet name, hide the sheet name, then shorten the heading while
/// keeping the complete address. The room comes from the header's content width minus the 22 px
/// close box and an 8 px gap.
pub(super) fn window_title(ctx: &egui::Context, lang: Language, address: &str) -> String {
    let name = lang.tr(TITLE_KEY);
    if address.is_empty() {
        return name.to_string();
    }
    let sep = " · ";
    let ellipsis = "…";
    let full = format!("{name}{sep}{address}");
    let safe_width = crate::ribbon::popup_safe_rect(ctx).width();
    let room = (520.0_f32.min(safe_width) - 60.0).max(0.0);
    if room <= 0.0 {
        return name.to_string();
    }
    if title_width(ctx, &full) <= room {
        return full;
    }
    let Some((sheet, range)) = address.rsplit_once('!') else {
        return title_with_address(ctx, name, sep, address, room);
    };
    let range = format!("!{range}");
    let prefix = format!("{name}{sep}");
    let sheet_room = room - title_width(ctx, &prefix) - title_width(ctx, ellipsis) - title_width(ctx, &range);
    if sheet_room > 0.0 {
        let short = title_prefix(ctx, sheet, sheet_room);
        // Too short a piece of the sheet name is noise; hide the sheet name instead of a stub.
        if short.chars().count() >= 3 {
            return format!("{prefix}{short}{ellipsis}{range}");
        }
    }
    title_with_address(ctx, name, sep, &range, room)
}

/// The sheet-qualified selection address shown beside the title, matching Format Cells' title.
pub(super) fn selection_address(session: &cella_engine::Session) -> String {
    let Some(doc) = session.active() else { return String::new() };
    let Some(sh) = doc.wb.active() else { return String::new() };
    let mut sel = doc.selection.clone();
    sel.expand_merges(sh);
    format!("{}!{}", cella_engine::formula::quote_sheet(&sh.name), sel.a1())
}

/// Snapshots the read-only plan and selection address when the panel opens.
pub(super) fn enter_state(app: &SheetApp, ctx: &egui::Context) -> State {
    let mut plan = quick::cached(ctx, app);
    let address = selection_address(&app.session);
    let mut state = State::new(plan.clone(), address);
    if plan.pivot.reason.is_none() {
        // Prepare the one-shot credential with the preview, from the live
        // derivation, so the fields on screen are the fields confirmation
        // will consume. A failed preparation downgrades the row to its
        // plain-text refusal instead of listing a row that cannot run.
        let prepared = quick::pivot_derivation(&app.session).and_then(|(group, sum)| prepare_pivot_confirm(&app.session, &group, &sum).ok());
        match prepared {
            Some(prepared) => state.pivot_plan = Some(Arc::new(Mutex::new(Some(prepared)))),
            None => {
                plan.pivot = Row { target: String::new(), reason: Some(quick::R_PIVOT_UNAVAILABLE) };
                state.plan = plan;
            }
        }
    }
    state
}

/// Places the panel top-left next to the selection: right side first, then left, both avoiding
/// the fill handle and staying in the safe area; when neither side fits, a position inside the
/// viewport remains. The selection and rendered size do not change while choosing or scrolling
/// rows, so the window stays put during those interactions.
pub(crate) fn preferred_top_left(app: &SheetApp, safe: Rect, size: Vec2) -> Pos2 {
    let size = vec2(size.x.max(0.0), size.y.max(0.0));
    let max_x = (safe.right() - size.x).max(safe.left());
    let max_y = (safe.bottom() - size.y).max(safe.top());
    let fallback = pos2((safe.center().x - size.x * 0.5).clamp(safe.left(), max_x), safe.top());
    let Some(doc) = app.session.active() else { return fallback };
    let Some(sh) = doc.wb.active() else { return fallback };
    let Some(geo) = app.grid.geo.as_ref() else { return fallback };
    let mut sel = doc.selection.clone();
    sel.expand_merges(sh);
    let sel_rect = geo.mirror_rect(geo.range_rect(sh, sel.current()));
    let y = sel_rect.top().clamp(safe.top(), max_y);
    // The fill handle is painted as a 6 px square centred on the selection's bottom-right corner
    // and reacts in a 9 px square; keep a few pixels clear of its hit area.
    let handle = Rect::from_center_size(sel_rect.right_bottom(), vec2(16.0, 16.0));
    let right = pos2(sel_rect.right() + POSITION_GAP, y);
    let left = pos2(sel_rect.left() - POSITION_GAP - size.x, y);
    let fits = |p: Pos2| {
        let rect = Rect::from_min_size(p, size);
        safe.contains_rect(rect) && !rect.intersects(handle)
    };
    if fits(right) {
        return right;
    }
    if fits(left) {
        return left;
    }
    // Neither side can hold the panel without covering the handle: stay inside the viewport,
    // as close to the selection as the available room allows.
    let x = if sel_rect.right() + POSITION_GAP <= max_x {
        sel_rect.right() + POSITION_GAP
    } else if sel_rect.left() - POSITION_GAP - size.x >= safe.left() {
        sel_rect.left() - POSITION_GAP - size.x
    } else {
        (sel_rect.center().x - size.x * 0.5).clamp(safe.left(), max_x)
    };
    pos2(x.clamp(safe.left(), max_x), y)
}

/// Draws the panel body in the existing command-search dialog window. Rows only select; Enter on
/// an explicit, applicable choice or the Run button executes once; Cancel closes the dialog.
pub(super) fn panel(app: &mut SheetApp, ui: &mut egui::Ui, state: &mut State, open: &mut bool) {
    let ctx = ui.ctx().clone();
    let lang = crate::i18n::current(&ctx);
    let t = Tokens::get(&ctx);
    // Display order is not Plan.rows logic order: the fixed Average row (a
    // separate plan field) shows directly after SUM, shifting the logic rows
    // CF/Table/Chart one display slot down; the optional sparkline and pivot
    // rows follow, with the pivot row always last.
    // `execute` maps display indices back through this same layout.
    // Each row carries its own action/effect keys: the optional sparkline
    // and pivot rows shift positions depending on which are listed, so the
    // labels must follow row identity, not the display index.
    let mut rows: Vec<(String, Option<&'static str>, &'static str, &'static str)> = vec![
        (state.plan.rows[0].target.clone(), state.plan.rows[0].reason, ACTION_KEYS[0], EFFECT_KEYS[0]),
        (state.plan.average.target.clone(), state.plan.average.reason, ACTION_KEYS[1], EFFECT_KEYS[1]),
        (state.plan.rows[1].target.clone(), state.plan.rows[1].reason, ACTION_KEYS[2], EFFECT_KEYS[2]),
        (state.plan.rows[2].target.clone(), state.plan.rows[2].reason, ACTION_KEYS[3], EFFECT_KEYS[3]),
        (state.plan.rows[3].target.clone(), state.plan.rows[3].reason, ACTION_KEYS[4], EFFECT_KEYS[4]),
    ];
    if state.plan.sparkline.reason.is_none() {
        rows.push((state.plan.sparkline.target.clone(), None, ACTION_KEYS[5], EFFECT_KEYS[5]));
    }
    // The pivot row stays last and is listed only while its one-shot plan
    // prepared at preview time is still held unconsumed.
    if state.plan.pivot.reason.is_none() && state.pivot_plan.is_some() {
        rows.push((state.plan.pivot.target.clone(), None, ACTION_KEYS[6], EFFECT_KEYS[6]));
    }
    let row_count = rows.len();

    let (down, up, home, end, pgup, pgdn) = ui.input_mut(|i| {
        (
            i.consume_key(Modifiers::NONE, Key::ArrowDown),
            i.consume_key(Modifiers::NONE, Key::ArrowUp),
            i.consume_key(Modifiers::NONE, Key::Home),
            i.consume_key(Modifiers::NONE, Key::End),
            i.consume_key(Modifiers::NONE, Key::PageUp),
            i.consume_key(Modifiers::NONE, Key::PageDown),
        )
    });
    // egui's begin_pass treats an arrow key as focus navigation too. The panel handles the
    // arrows itself to move the explicit choice, so cancel that focus direction for this frame;
    // otherwise the requested focus on the chosen row would slide to the next row.
    if down || up || home || end || pgup || pgdn {
        ui.ctx().memory_mut(|memory| memory.move_focus(egui::FocusDirection::None));
    }
    // Enter is routed by focus after the rows and buttons are drawn. Consume every Enter press
    // (repeat included) first so a focused row/button cannot receive egui's synthesized click and
    // run the action twice; only a fresh (non-repeat) press may confirm.
    let enter_fresh = take_enter(ui);

    let mut moved = false;
    if row_count > 0 && (down || up || home || end || pgup || pgdn) {
        let last = row_count.saturating_sub(1);
        let valid = state.choice.filter(|index| *index < row_count);
        let mut next = match (valid, down, up) {
            (None, true, _) => Some(0),
            (None, _, true) => Some(last),
            (Some(index), true, _) => Some((index + 1).min(last)),
            (Some(index), _, true) => Some(index.saturating_sub(1)),
            (Some(index), _, _) => Some(index),
            _ => None,
        };
        if home {
            next = Some(0);
        }
        if end {
            next = Some(last);
        }
        if pgdn {
            next = Some(next.map_or(0, |index| (index + 2).min(last)));
        }
        if pgup {
            next = Some(next.map_or(last, |index| index.saturating_sub(2)));
        }
        if let Some(index) = next {
            state.choice = Some(index);
            moved = true;
        }
    }

    if let Some(key) = state.notice {
        ui.add(egui::Label::new(egui::RichText::new(lang.tr(key)).font(theme::ui_font(11.5)).color(t.danger)).wrap());
        ui.add_space(2.0);
    }

    let footer_room = super::super::show::BUTTON_GAP + 28.0 + ui.spacing().item_spacing.y;
    // The window's own auto-size uses the previous frame's content height, so `available_height`
    // would shrink the list to zero on the first panel frame. Budget from the viewport instead:
    // 8 px top/bottom margin (show.rs), 14 px frame margin + stroke each way, and the 30 px
    // header with its hairline and 8 px gap. The footer stays pinned below a scrollable list.
    let viewport = (ctx.content_rect().height() - 16.0).max(0.0);
    let chrome = 30.0 + 39.0 + 8.0;
    let list_height = (viewport - chrome - footer_room).max(0.0);

    let mut focused_row: Option<usize> = None;
    // A fixed, non-floating scroll bar keeps the list width clear of the handle and stays
    // visible whenever the rows overflow; zero fade stops the last line of a row being washed
    // out at the clip edge.
    let previous_scroll = ui.spacing().scroll;
    let mut scroll = egui::style::ScrollStyle::solid();
    scroll.bar_width = 5.0;
    scroll.bar_inner_margin = 4.0;
    scroll.bar_outer_margin = 0.0;
    scroll.foreground_color = true;
    scroll.fade.strength = 0.0;
    ui.style_mut().spacing.scroll = scroll;
    egui::ScrollArea::vertical()
        .id_salt("quick_analysis_rows")
        .max_height(list_height)
        .min_scrolled_height(0.0)
        .auto_shrink([false, true])
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
        .show(ui, |ui| {
            let width = ui.available_width();
            for (index, (target, reason, action_key, effect_key)) in rows.iter().enumerate() {
                let selected = state.choice == Some(index);
                let response = row(ui, width, target, *reason, action_key, effect_key, lang, t, selected);
                if response.clicked() {
                    state.choice = Some(index);
                    response.request_focus();
                }
                if moved && selected {
                    response.request_focus();
                    response.scroll_to_me(Some(egui::Align::Min));
                }
                if response.gained_focus() {
                    response.scroll_to_me(Some(egui::Align::Min));
                }
                if response.has_focus() {
                    focused_row = Some(index);
                }
            }
            if let Some(reason) = state.plan.sparkline.reason
                && Some(reason) != rows.first().and_then(|(_, first, _, _)| *first)
            {
                ui.add_space(4.0);
                let inner_width = (width - ROW_PAD_X * 2.0).max(0.0);
                let mut job = egui::text::LayoutJob::default();
                job.wrap.max_width = inner_width;
                job.append(lang.tr(reason), 0.0, egui::text::TextFormat::simple(theme::ui_font(11.0), t.danger));
                let galley = ui.painter().layout_job(job);
                let (rect, response) = ui.allocate_exact_size(vec2(width, galley.size().y), egui::Sense::hover());
                ui.painter().galley(pos2(rect.left() + ROW_PAD_X, rect.top()), galley, t.danger);
                if end || pgdn {
                    response.scroll_to_me(Some(egui::Align::Max));
                }
            }
            if let Some(reason) = state.plan.pivot.reason
                && Some(reason) != rows.first().and_then(|(_, first, _, _)| *first)
                && Some(reason) != state.plan.sparkline.reason
            {
                ui.add_space(4.0);
                let inner_width = (width - ROW_PAD_X * 2.0).max(0.0);
                let mut job = egui::text::LayoutJob::default();
                job.wrap.max_width = inner_width;
                job.append(lang.tr(reason), 0.0, egui::text::TextFormat::simple(theme::ui_font(11.0), t.danger));
                let galley = ui.painter().layout_job(job);
                let (rect, response) = ui.allocate_exact_size(vec2(width, galley.size().y), egui::Sense::hover());
                ui.painter().galley(pos2(rect.left() + ROW_PAD_X, rect.top()), galley, t.danger);
                if end || pgdn {
                    response.scroll_to_me(Some(egui::Align::Max));
                }
            }
        });
    ui.style_mut().spacing.scroll = previous_scroll;

    let selected = state.choice.and_then(|index| rows.get(index));
    let can_run = selected.is_some_and(|(_, reason, _, _)| reason.is_none());
    let buttons = super::super::show::button_row(ui, &[("Run", true, can_run), ("Cancel", false, true)]);
    let run_clicked = buttons.first().is_some_and(|button| button.clicked());
    let cancel_clicked = buttons.get(1).is_some_and(|button| button.clicked());
    let run_focused = buttons.first().is_some_and(|button| button.has_focus());
    let cancel_focused = buttons.get(1).is_some_and(|button| button.has_focus());
    if cancel_clicked || (enter_fresh && cancel_focused) {
        *open = false;
        return;
    }
    let mut target: Option<usize> = None;
    if run_clicked && can_run {
        target = state.choice;
    }
    if enter_fresh {
        if let Some(index) = focused_row {
            if state.choice == Some(index) {
                if rows.get(index).is_some_and(|(_, reason, _, _)| reason.is_none()) {
                    target = Some(index);
                }
            } else {
                // Enter on another focused row selects that row only; it never runs the old choice.
                state.choice = Some(index);
            }
        } else if run_focused && can_run {
            target = state.choice;
        }
    }
    if let Some(index) = target
        && execute(app, &ctx, state, index)
    {
        *open = false;
    }
}

/// Consumes every Enter press (fresh or repeat) and reports whether there was a fresh one. The
/// events are removed before the rows and buttons draw, so egui cannot also synthesize a click
/// from the same key for a focused widget. Repeat presses are swallowed without confirming.
fn take_enter(ui: &egui::Ui) -> bool {
    ui.input_mut(|input| {
        let mut fresh = false;
        input.events.retain(|event| match event {
            egui::Event::Key { key: Key::Enter, pressed: true, repeat, modifiers, .. } if modifiers.matches_logically(Modifiers::NONE) => {
                if !*repeat {
                    fresh = true;
                }
                false
            }
            _ => true,
        });
        fresh
    })
}

#[allow(clippy::too_many_arguments)]
fn row(
    ui: &mut egui::Ui,
    width: f32,
    target: &str,
    reason: Option<&'static str>,
    action_key: &str,
    effect_key: &str,
    lang: Language,
    t: Tokens,
    selected: bool,
) -> egui::Response {
    let action = lang.tr(action_key);
    let effect = lang.tr(effect_key);
    let reason_text = reason.map(|text| lang.tr(text));
    let line1 = if target.is_empty() { action.to_string() } else { format!("{action} · {target}") };
    let line2 = match reason_text {
        Some(reason) if effect.is_empty() => reason.to_string(),
        Some(reason) => format!("{effect} {reason}"),
        None => effect.to_string(),
    };

    let font1 = theme::ui_font(13.0);
    let small_font = theme::ui_font(11.0);
    let inner_width = (width - ROW_PAD_X * 2.0).max(0.0);
    let ink1 = if reason.is_none() { t.text } else { t.text_dim };
    let g1 = ui.painter().layout_job(egui::text::LayoutJob::simple(line1.clone(), font1, ink1, inner_width));
    let mut job2 = egui::text::LayoutJob::default();
    job2.wrap.max_width = inner_width;
    let effect_format = egui::text::TextFormat::simple(small_font.clone(), t.text_dim);
    if !effect.is_empty() {
        job2.append(effect, 0.0, effect_format.clone());
    }
    if let Some(reason) = reason_text {
        if !effect.is_empty() {
            job2.append(" ", 0.0, effect_format);
        }
        job2.append(reason, 0.0, egui::text::TextFormat::simple(small_font, t.danger));
    }
    let g2 = ui.painter().layout_job(job2);
    let g1_height = g1.size().y;
    let height = ROW_PAD_Y * 2.0 + g1_height + ROW_TEXT_GAP + g2.size().y;
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let focused = response.has_focus();
    if selected || response.hovered() || focused {
        let fill = if selected { t.accent_soft } else { t.hover };
        ui.painter().rect_filled(rect, ROW_CORNER, fill);
    }
    if selected || focused || response.hovered() {
        let stroke = if selected || focused { Stroke::new(1.0, t.accent) } else { Stroke::new(1.0, t.input_border) };
        ui.painter().rect_stroke(rect, ROW_CORNER, stroke, StrokeKind::Inside);
    }
    let text_x = rect.left() + ROW_PAD_X;
    let text_y = rect.top() + ROW_PAD_Y;
    ui.painter().galley(pos2(text_x, text_y), g1, ink1);
    ui.painter().galley(pos2(text_x, text_y + g1_height + ROW_TEXT_GAP), g2, t.text_dim);
    let description = format!("{line1} — {line2}");
    let action_name = action.to_string();
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, action_name.clone()));
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_selected(selected);
        node.set_description(description.clone());
    });
    response
}

fn selection_a1(app: &SheetApp) -> Option<String> {
    let doc = app.session.active()?;
    Some(doc.selection.current().a1())
}

fn execute(app: &mut SheetApp, ctx: &egui::Context, state: &mut State, index: usize) -> bool {
    // Display indices (see the rows layout in `panel`): 0 Sum, 1 Average,
    // 2 Conditional Formatting, 3 Table, 4 Chart, 5 Sparkline (only when listed),
    // then PivotTable last (only when listed, its one-shot plan held).
    // Plan.rows logic indices stay SUM=0, CF=1, Table=2, Chart=3.
    let sparkline_listed = state.plan.sparkline.reason.is_none();
    let sparkline_ready = index == 5 && sparkline_listed;
    let pivot_index = if sparkline_listed { 6 } else { 5 };
    let pivot_ready = index == pivot_index && state.plan.pivot.reason.is_none() && state.pivot_plan.is_some();
    let average_ready = index == 1 && state.plan.average.reason.is_none();
    let logic_row = match index {
        0 => state.plan.rows.first(),
        2 => state.plan.rows.get(1),
        3 => state.plan.rows.get(2),
        4 => state.plan.rows.get(3),
        _ => None,
    };
    if !sparkline_ready && !average_ready && !pivot_ready && logic_row.is_none_or(|row| row.reason.is_some()) {
        return false;
    }
    let current = quick::cached(ctx, app);
    if !state.plan.same_generation(&current) {
        state.notice = Some(STALE_NOTICE);
        return false;
    }
    if pivot_ready {
        // Consume the exact plan prepared at preview time. Its confirm
        // revalidates document, sheet, gate, revision and selection against
        // live state before dispatching once; no new parameters are built
        // here and nothing is taken from the raw command queue.
        let prepared = state.pivot_plan.as_ref().and_then(|cell| cell.lock().ok()).and_then(|mut held| held.take());
        let Some(mut prepared) = prepared else {
            state.notice = Some(PIVOT_FAIL_NOTICE);
            return false;
        };
        return match prepared.confirm(app) {
            Ok(_) => true,
            Err(PivotDeny::Gate(reason)) => {
                state.notice = Some(reason);
                false
            }
            Err(
                PivotDeny::StaleDocument | PivotDeny::StaleSheet | PivotDeny::StaleRevision | PivotDeny::StaleSelection | PivotDeny::AlreadyConsumed,
            ) => {
                state.notice = Some(STALE_NOTICE);
                false
            }
            Err(_) => {
                state.notice = Some(PIVOT_FAIL_NOTICE);
                false
            }
        };
    }
    // The average and sparkline arms below additionally revalidate gate, source
    // and target against live state (quick::average_recheck /
    // quick::sparkline_recheck) before issuing their commands; the cached plan
    // alone never authorizes those writes.
    state.notice = None;
    match index {
        0 => app.run_or_alert("formulas.autoSum", json!({})),
        1 => {
            let Some(target) = quick::average_recheck(&app.session) else {
                state.notice = Some(STALE_NOTICE);
                return false;
            };
            if target != state.plan.average.target {
                state.notice = Some(STALE_NOTICE);
                return false;
            }
            app.run_or_alert("formulas.autoSum", json!({"function": "AVERAGE"}));
        }
        2 => app.open_dialog("cfQuick", json!({"type": "expression", "title": "New Formatting Rule"})),
        3 => {
            let Some(range) = selection_a1(app) else {
                state.notice = Some(STALE_NOTICE);
                return false;
            };
            app.run_or_alert("insert.table", json!({"range": range, "header": true}));
        }
        4 => app.run_or_alert("insert.chart", json!({"type": "column"})),
        5 => {
            let Some((range, location)) = quick::sparkline_recheck(&app.session) else {
                state.notice = Some(STALE_NOTICE);
                return false;
            };
            if location != state.plan.sparkline.target {
                state.notice = Some(STALE_NOTICE);
                return false;
            }
            app.run_or_alert("insert.sparkline", json!({"range": range, "location": location}));
        }
        _ => return false,
    }
    true
}
