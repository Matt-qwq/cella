use super::Dialog;

mod quick_analysis;
pub(crate) use quick_analysis::State as QuickState;
pub(crate) use quick_analysis::preferred_top_left;

use std::collections::HashSet;

use egui::Key;
use serde_json::{Value as Json, json};

use crate::SheetApp;
use crate::command_fit;
use crate::i18n::Language;
use crate::widgets::{MENU_ROW_HEIGHT, search_label_width, search_row};

const MAX_RESULTS: usize = 40;
const MAX_LIST_HEIGHT: f32 = 320.0;
/// The visible normal-width tag on a row whose command applies to the current selection.
const FIT_MARKER_NORMAL: &str = "Applies to selection";
/// The short tag painted when the row cannot fit the normal-width tag.
const FIT_MARKER_SHORT: &str = "Applies";
/// The complete applicability sentence carried by the row's accessible description and tooltip.
const FIT_MARKER_FULL: &str = "Applies to the current selection";
/// Keyboard guidance shown only when a result set needs an explicit selection before Enter.
const SELECT_HINT: &str = "↓ to select, Enter to run";
/// The commands product scope (docs/product-scope.md) keeps out of every user-facing UI
/// surface (engines retained where they exist): the eleven UI-hidden Excel features,
/// plus the auxiliary `insert.chartRecommendations` query whose displayed name
/// ("Chart Recommendations" / 「推荐的图表」) is the hidden Recommended Charts name in
/// both languages. The removed features are not listed here: they have no registration
/// to filter, and the product-scope tests pin their absence negatively instead.
const UI_SCOPED_OUT_COMMANDS: [&str; 12] = [
    "review.translate",
    "review.smartLookup",
    "data.analyzeData",
    "review.thesaurus",
    "insert.smartArt",
    "insert.recommendedCharts",
    "insert.chartRecommendations",
    "insert.recommendedPivotTables",
    "data.stocks",
    "data.geography",
    "insert.map",
    "insert.object",
];
/// Window chrome around the list in `dialogs::show` without the keyboard-hint row: frame margins
/// and stroke, title and gap, field and layout spacing, plus slack for the window's own outer
/// chrome. The hint row is measured separately and reserved by `search_list_height`.
const LIST_CHROME_HEIGHT: f32 = 102.0;

/// The command search window's normal outer width, as `dialogs::show` requests it. A narrower
/// protected area puts the window in its narrow layout, where the selection marker keeps the short
/// tag instead of the normal-width sentence.
const SEARCH_WINDOW_WIDTH: f32 = 520.0;

impl Dialog {
    /// Whether this command-search dialog is showing the Quick Analysis panel instead of the
    /// ordinary result list.
    pub fn in_quick_analysis(&self) -> bool {
        self.quick_analysis.is_some()
    }

    /// The explicitly selected Quick Analysis row index, 0..=3 in plan order
    /// (Sum, Conditional Formatting, Table, Chart), or `None` before a choice.
    pub fn quick_analysis_choice(&self) -> Option<usize> {
        self.quick_analysis.as_ref().and_then(|state| state.choice)
    }

    /// The pinned read-only plan for the open Quick Analysis panel, if any.
    pub fn quick_analysis_plan(&self) -> Option<&crate::command_fit::quick::Plan> {
        self.quick_analysis.as_ref().map(|state| &state.plan)
    }

    /// The English source key of the panel's inline notice, if one is showing.
    pub fn quick_analysis_notice(&self) -> Option<&'static str> {
        self.quick_analysis.as_ref().and_then(|state| state.notice)
    }
}

/// The result list's height cap for a protected window area of `available_height`: the panel
/// follows its rows (see the scroll area's vertical auto-shrink) but never grows past 320 px or the
/// room left below the search window's chrome and its keyboard-hint row.
fn search_list_height(available_height: f32, hint_height: f32) -> f32 {
    (available_height - LIST_CHROME_HEIGHT - hint_height).clamp(0.0, MAX_LIST_HEIGHT)
}

#[derive(Clone)]
enum SearchAction {
    /// A command whose empty parameters are its own action.
    Run,
    /// Copy/Cut through the desktop clipboard, not only Cella's internal one.
    Copy,
    Cut,
    /// Paste from the desktop clipboard, not only Cella's internal one.
    Paste,
    /// Open an existing dialog the way the ribbon menu does.
    Dialog(&'static str, Json),
    /// Switch this dialog to the UI-only Quick Analysis panel.
    QuickAnalysis,
}

struct SearchHit {
    id: &'static str,
    label: String,
    path: String,
    shortcut: Option<&'static str>,
    action: Option<SearchAction>,
    enabled: bool,
    reason: Option<String>,
    exact: bool,
    rank: u8,
    requires_explicit: bool,
}

/// The dialog entries the search can safely reuse. Commands whose UI is a dialog must not be run
/// with empty parameters: some of them add a default object or paste at once. A label with an
/// ellipsis and no entry here stays visible but unavailable.
fn dialog_action(id: &str) -> Option<SearchAction> {
    let (name, params) = match id {
        "file.open" => ("open", json!({})),
        "file.saveAs" => ("saveAs", json!({})),
        "home.formatCells" => ("formatCells", json!({})),
        "home.conditionalFormat" => ("cfQuick", json!({"type": "expression", "title": "New Formatting Rule"})),
        "home.rowHeight" => ("rowHeight", json!({})),
        "home.columnWidth" => ("columnWidth", json!({})),
        "home.defaultWidth" => ("defaultWidth", json!({})),
        "home.insertCells" => ("insertCells", json!({})),
        "home.deleteCells" => ("deleteCells", json!({})),
        "sheet.move" => ("moveSheet", json!({})),
        "sheet.rename" => ("renameSheet", json!({})),
        "edit.goTo" => ("goTo", json!({})),
        "edit.goToSpecial" => ("goToSpecial", json!({})),
        "edit.pasteSpecial" => ("pasteSpecial", json!({})),
        "edit.fillSeries" => ("series", json!({})),
        "edit.find" => ("find", json!({})),
        "edit.replace" => ("find", json!({"replace": true})),
        "formulas.insertFunction" => ("insertFunction", json!({})),
        "formulas.defineName" => ("defineName", json!({})),
        "formulas.nameManager" => ("nameManager", json!({})),
        "formulas.errorChecking" => ("errorChecking", json!({})),
        "formulas.evaluateFormula" => ("evaluateFormula", json!({})),
        "home.manageRules" => ("manageRules", json!({})),
        "data.sort" => ("sort", json!({})),
        "data.validation" => ("dataValidation", json!({})),
        "data.dropdownList" => ("dataValidation", json!({"type": "list"})),
        "data.advancedFilter" => ("advancedFilter", json!({})),
        "data.removeDuplicates" => ("removeDuplicates", json!({})),
        "data.textToColumns" => ("textToColumns", json!({})),
        "data.forecastSheet" => ("forecastSheet", json!({})),
        "data.compareRanges" => ("compareRanges", json!({})),
        "data.analysisToolPak" => ("analysisToolPak", json!({})),
        "data.solver" => ("solver", json!({})),
        "data.subtotal" => ("subtotal", json!({})),
        "data.goalSeek" => ("goalSeek", json!({})),
        "insert.link" => ("insertLink", json!({})),
        "insert.picture" => ("insertPicture", json!({})),
        "insert.sparkline" => ("sparkline", json!({"type": "line"})),
        "links.list" => ("editLinks", json!({})),
        "review.newComment" => ("comment", json!({"threaded": true})),
        "review.newNote" => ("comment", json!({"threaded": false})),
        "review.protectSheet" => ("protectSheet", json!({})),
        "review.protectWorkbook" => ("protectWorkbook", json!({})),
        "review.allowEditRanges" => ("allowEditRanges", json!({})),
        "review.spelling" => ("spelling", json!({})),
        "review.workbookStatistics" => ("statistics", json!({})),
        "review.checkAccessibility" => ("accessibility", json!({})),
        "view.zoom" => ("zoom", json!({})),
        "pageLayout.headerFooter" => ("headerFooter", json!({})),
        "table.resize" => ("tableResize", json!({})),
        "chart.move" => ("moveChart", json!({})),
        _ => return None,
    };
    Some(SearchAction::Dialog(name, params))
}

fn search_action(id: &str, label: &str) -> Option<SearchAction> {
    // Print has its own menu path (backstage when the native print service exists).
    if id == "file.print" {
        return Some(SearchAction::Run);
    }
    if let Some(action) = dialog_action(id) {
        return Some(action);
    }
    if let Some(action) = match id {
        "edit.copy" => Some(SearchAction::Copy),
        "edit.cut" => Some(SearchAction::Cut),
        "edit.paste" => Some(SearchAction::Paste),
        _ => None,
    } {
        return Some(action);
    }
    if label.ends_with('…') || label.ends_with("...") {
        return None;
    }
    Some(SearchAction::Run)
}

fn shortcut_for(id: &str) -> Option<&'static str> {
    let mac = cfg!(target_os = "macos");
    let tip = match id {
        "file.save" => "Save",
        "edit.undo" => "Undo",
        "edit.redo" => "Redo",
        "edit.paste" => "Paste",
        "edit.cut" => "Cut",
        "edit.copy" => "Copy",
        "home.bold" => "Bold",
        "home.italic" => "Italic",
        "home.underline" => "Underline",
        "formulas.autoSum" => "AutoSum",
        "insert.table" => "Table",
        "insert.link" => "Insert Link",
        "data.filter" => "Filter",
        "edit.flashFill" => "Flash Fill",
        _ => "",
    };
    if !tip.is_empty() {
        return crate::widgets::tooltip_shortcut(tip, mac);
    }
    match id {
        "edit.pasteSpecial" => Some(if mac { "⌃⌘V" } else { "Ctrl+Alt+V" }),
        "data.sort" if mac => Some("⌘⇧R"),
        "edit.find" => Some(if mac { "⌘F" } else { "Ctrl+F" }),
        "file.saveAs" => Some(if mac { "⌘⇧S" } else { "Ctrl+Shift+S" }),
        "file.print" => Some(if mac { "⌘P" } else { "Ctrl+P" }),
        _ => None,
    }
}

/// A disabled reason is only useful when it is shown. Prefer an existing catalogue translation;
/// a live reason the catalogue does not know stays visible as written. The generic line is only
/// for a command that gives no reason at all.
fn unavailable_reason(lang: Language, reason: Option<&str>) -> String {
    let Some(reason) = reason.map(str::trim).filter(|r| !r.is_empty()) else {
        return lang.tr("Currently unavailable").to_string();
    };
    // Use an existing translation when the catalogue has one; a live reason the catalogue does
    // not know stays readable rather than being replaced by a vague unavailable line.
    lang.tr(reason).to_string()
}

/// Clear actions and their aliases stay searchable and keep their enabled state, but a bare Enter
/// must not run one just because the exact label or command ID is unique. The user runs them by
/// clicking the row or selecting it with the arrow keys first.
fn requires_explicit_choice(id: &str) -> bool {
    matches!(
        id,
        "data.clearFilter"
            | "edit.clearAll"
            | "edit.clearContents"
            | "edit.clearFormats"
            | "edit.clearComments"
            | "edit.clearHyperlinks"
            | "home.clearRules"
            | "slicer.clear"
            | "slicer.selectAll"
    )
}

fn auto_target(hits: &[SearchHit], q: &str) -> Option<usize> {
    if q.is_empty() {
        return None;
    }
    let mut exact = hits.iter().enumerate().filter(|(_, hit)| hit.exact);
    let (index, first) = exact.next()?;
    if exact.next().is_some() || !first.enabled || first.requires_explicit || first.action.is_none() {
        return None;
    }
    Some(index)
}

fn run_action(app: &mut SheetApp, ctx: &egui::Context, id: &str, action: SearchAction) {
    match action {
        SearchAction::Run => app.run_or_alert(id, json!({})),
        SearchAction::Copy => app.copy_to_clipboard(ctx, "edit.copy"),
        SearchAction::Cut => app.copy_to_clipboard(ctx, "edit.cut"),
        SearchAction::Paste => app.paste_from_clipboard(),
        SearchAction::Dialog(name, params) => app.open_dialog(name, params),
        // Handled by `activate` before the search closes; never a direct run action.
        SearchAction::QuickAnalysis => {}
    }
}

fn enter_quick_analysis(app: &mut SheetApp, ctx: &egui::Context, d: &mut Dialog) {
    let state = quick_analysis::enter_state(app, ctx);
    d.title = quick_analysis::window_title(ctx, app.ui.language, &state.address);
    d.quick_analysis = Some(state);
    d.search_selected = None;
    d.search_explicit = false;
    d.search_composing = false;
    if let Some(focused) = ctx.memory(|memory| memory.focused()) {
        ctx.memory_mut(|memory| memory.surrender_focus(focused));
    }
}

fn activate(app: &mut SheetApp, ctx: &egui::Context, d: &mut Dialog, open: &mut bool, id: &str, action: SearchAction) {
    match action {
        SearchAction::QuickAnalysis => enter_quick_analysis(app, ctx, d),
        action => {
            *open = false;
            run_action(app, ctx, id, action);
        }
    }
}

pub(super) fn command_search(app: &mut SheetApp, ui: &mut egui::Ui, d: &mut Dialog, open: &mut bool) {
    // Opened with {"quickAnalysis": true} (Ctrl+Q): switch to the panel on the first
    // frame. The flag is consumed here so later frames never re-enter and reset the panel.
    if d.quick_analysis.is_none() && d.values.remove("quickAnalysis").is_some() {
        let ctx = ui.ctx().clone();
        enter_quick_analysis(app, &ctx, d);
    }
    let quick_title = d.quick_analysis.as_ref().map(|state| quick_analysis::window_title(ui.ctx(), app.ui.language, &state.address));
    if let Some(title) = quick_title {
        d.title = title;
    }
    if d.quick_analysis.is_some() {
        if let Some(state) = d.quick_analysis.as_mut() {
            quick_analysis::panel(app, ui, state, open);
        }
        return;
    }

    let ctx = ui.ctx().clone();
    // IME composition owns Enter and Escape (and arrows while candidates are open). Track the
    // state from the raw events before the TextEdit consumes them this frame.
    let (ime_busy, composing_after) = ui.input(|i| {
        let mut active = d.search_composing;
        let mut busy = d.search_composing;
        for event in &i.events {
            if let egui::Event::Ime(ime) = event {
                busy = true;
                if let egui::ImeEvent::Preedit { text, .. } = ime {
                    active = !text.is_empty();
                } else if let egui::ImeEvent::Commit(_) = ime {
                    active = false;
                }
            }
        }
        (busy, active)
    });
    d.search_composing = composing_after;

    let (down, up, home, end, pgup, pgdn) = if ime_busy {
        (false, false, false, false, false, false)
    } else {
        ui.input_mut(|i| {
            (
                i.consume_key(egui::Modifiers::NONE, Key::ArrowDown),
                i.consume_key(egui::Modifiers::NONE, Key::ArrowUp),
                i.consume_key(egui::Modifiers::CTRL, Key::Home),
                i.consume_key(egui::Modifiers::CTRL, Key::End),
                i.consume_key(egui::Modifiers::NONE, Key::PageUp),
                i.consume_key(egui::Modifiers::NONE, Key::PageDown),
            )
        })
    };

    let width = ui.available_width();
    let field_id = ui.make_persistent_id("command_search_field");
    let _field = crate::widgets::search_field(ui, field_id, "Search commands", "Type a command, e.g. freeze, chart, bold…", &mut d.search, width);
    if !d.focus_initialized {
        ctx.memory_mut(|m| m.request_focus(field_id));
        d.focus_initialized = true;
    }
    if ime_busy {
        // Escape leaves the input method first; the dialog stays open for the next Escape.
        let esc = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
        if esc {
            ctx.memory_mut(|m| {
                m.interrupt_ime();
                m.request_focus(field_id);
            });
            d.search_composing = false;
        }
    }

    if d.search_query != d.search {
        d.search_query = d.search.clone();
        d.search_selected = None;
        d.search_explicit = false;
        d.list_index = 0;
    }

    let q = d.search.trim().to_lowercase();
    let lang = app.ui.language;
    let mut hits: Vec<SearchHit> = Vec::new();
    if !q.is_empty() {
        let mut seen: HashSet<&'static str> = HashSet::new();
        for info in app.session.commands() {
            if !seen.insert(info.id) {
                continue;
            }
            if UI_SCOPED_OUT_COMMANDS.contains(&info.id) {
                continue;
            }
            let display_label = if info.id == "data.clearFilter" { lang.tr("Clear Filter").to_string() } else { lang.tr(info.label).to_string() };
            let short_label = lang.tr(info.label).to_string();
            // The catalogue's original English name is searchable in every interface language.
            // Clear Filter's full English name is longer than its short command label "Clear".
            let english_label = Language::En.tr(info.label).to_lowercase();
            let full_english_label = if info.id == "data.clearFilter" { Language::En.tr("Clear Filter").to_lowercase() } else { String::new() };
            let label_l = display_label.to_lowercase();
            let short_l = short_label.to_lowercase();
            let id_l = info.id.to_lowercase();
            if !label_l.contains(&q) && !short_l.contains(&q) && !id_l.contains(&q) && !english_label.contains(&q) && !full_english_label.contains(&q)
            {
                continue;
            }
            let exact = label_l == q || short_l == q || id_l == q || english_label == q || full_english_label == q;
            let rank = if exact {
                0
            } else if label_l.starts_with(&q)
                || short_l.starts_with(&q)
                || id_l.starts_with(&q)
                || english_label.starts_with(&q)
                || full_english_label.starts_with(&q)
            {
                1
            } else {
                2
            };
            // A reply is written in the Comments pane, never by running the command with empty
            // parameters. Keep the search hit so the action remains discoverable, but hand it the
            // disabled row and a reason that says where to type the reply.
            let reply_manual_only = info.id == "review.replyComment";
            let action = if reply_manual_only { None } else { search_action(info.id, info.label) };
            let engine_reason = info.disabled_reason.as_deref().map(str::trim).filter(|reason| !reason.is_empty());
            let reason = if let Some(reason) = engine_reason {
                Some(unavailable_reason(lang, Some(reason)))
            } else if !info.enabled {
                Some(lang.tr("Currently unavailable").to_string())
            } else if reply_manual_only {
                Some(lang.tr("Type a reply in the Comments pane.").to_string())
            } else if action.is_none() {
                Some(lang.tr("Currently unavailable").to_string())
            } else {
                None
            };
            let enabled = info.enabled && action.is_some();
            let path = info.menu.iter().map(|m| lang.tr(m)).collect::<Vec<_>>().join(" › ");
            hits.push(SearchHit {
                id: info.id,
                label: display_label,
                path,
                shortcut: shortcut_for(info.id),
                action,
                enabled,
                reason,
                exact,
                rank,
                requires_explicit: requires_explicit_choice(info.id),
            });
        }
        hits.sort_by_key(|hit| hit.rank);
        hits.truncate(MAX_RESULTS);
        // G: the UI-only Focus Cell (view.focusCrosshair) entry is appended after the catalogue
        // results like Quick Analysis, so existing matches keep their order and the cap. It
        // matches its id, English and Chinese short/long names (English source names are
        // searchable in Chinese too, as the catalogue entries are).
        let focus_terms = ["view.focuscrosshair", "focus cell", "highlight active row and column", "行列高亮", "高亮当前行列"];
        if focus_terms.iter().any(|term| term.contains(&q)) {
            let exact = focus_terms.contains(&q.as_str());
            hits.push(SearchHit {
                id: "view.focusCrosshair",
                label: lang.tr("Focus Cell").to_string(),
                path: lang.tr("View").to_string(),
                shortcut: None,
                action: Some(SearchAction::Run),
                enabled: true,
                reason: None,
                exact,
                rank: if exact {
                    0
                } else if focus_terms.iter().any(|term| term.starts_with(&q)) {
                    1
                } else {
                    2
                },
                requires_explicit: false,
            });
        }
        // The UI-only Quick Analysis entry is appended after the catalogue results, so existing
        // matches keep their order and the 40-result cap. It appears only for an explicit keyword.
        if quick_analysis::matches_entry_keyword(&d.search) {
            let exact = quick_analysis::exact_entry_query(&d.search);
            hits.push(SearchHit {
                id: quick_analysis::ENTRY_ID,
                label: quick_analysis::entry_label(lang),
                path: String::new(),
                shortcut: None,
                action: Some(SearchAction::QuickAnalysis),
                enabled: true,
                reason: None,
                exact,
                rank: if exact { 0 } else { 2 },
                requires_explicit: false,
            });
        }
    }

    // Compute selection applicability only while the search has a real query and at least one
    // enabled whitelisted hit to mark. `cached` keys on the document, sheet and complete selection,
    // so changing the query or repainting reuses the result instead of walking cells again.
    let fit = if q.is_empty() || hits.is_empty() {
        None
    } else if hits.iter().any(|hit| hit.enabled && hit.action.is_some() && command_fit::is_whitelisted(hit.id)) {
        Some(command_fit::cached(&app.session, &ctx))
    } else {
        None
    };

    // The hint is only for a result set that waits for an explicit choice, and only while no IME
    // composition owns Enter. Its row keeps its slot for such a result set even while the text is
    // hidden (composition started, or a row is already chosen), so choosing with the arrow keys
    // never resizes the window.
    let needs_choice =
        !q.is_empty() && !hits.is_empty() && auto_target(&hits, &q).is_none() && hits.iter().any(|hit| hit.enabled && hit.action.is_some());
    let hint = (needs_choice && !ime_busy && !d.search_explicit).then(|| lang.tr(SELECT_HINT));
    let hint_font = crate::theme::ui_font(11.0);
    let hint_room = if needs_choice {
        ui.painter().layout_no_wrap(lang.tr(SELECT_HINT).to_string(), hint_font.clone(), egui::Color32::PLACEHOLDER).size().y
            + ui.spacing().item_spacing.y
            + 2.0
    } else {
        0.0
    };
    let safe = crate::ribbon::popup_safe_rect(&ctx);
    let narrow_window = safe.width() < SEARCH_WINDOW_WIDTH;
    let list_height = search_list_height(safe.height(), hint_room);
    let row_step = MENU_ROW_HEIGHT + ui.spacing().item_spacing.y;
    let page_size = ((list_height / row_step).floor() as usize).saturating_sub(1).max(1);

    if q.is_empty() || hits.is_empty() {
        d.search_selected = None;
        d.list_index = 0;
    } else {
        if let Some(selected) = d.search_selected.as_deref() {
            if let Some(index) = hits.iter().position(|hit| hit.id == selected) {
                d.list_index = index;
            } else {
                d.search_selected = None;
            }
        }
        d.list_index = d.list_index.min(hits.len().saturating_sub(1));
    }

    if !hits.is_empty() && (down || up || home || end || pgup || pgdn) {
        let last = hits.len().saturating_sub(1);
        if down {
            d.list_index = (d.list_index + 1).min(last);
        }
        if up {
            d.list_index = d.list_index.saturating_sub(1);
        }
        if pgdn {
            d.list_index = (d.list_index + page_size).min(last);
        }
        if pgup {
            d.list_index = d.list_index.saturating_sub(page_size);
        }
        if home {
            d.list_index = 0;
        }
        if end {
            d.list_index = last;
        }
        d.list_index = d.list_index.min(last);
        d.search_selected = hits.get(d.list_index).map(|hit| hit.id.to_string());
        d.search_explicit = true;
    }

    let highlighted = if d.search_explicit {
        d.search_selected.as_deref().and_then(|selected| hits.iter().position(|hit| hit.id == selected))
    } else {
        auto_target(&hits, &q)
    };

    let mut clicked: Option<(String, SearchAction)> = None;
    // An empty query has no default or stale result to execute.
    if !q.is_empty() {
        if hits.is_empty() {
            ui.add_space(2.0);
            ui.label(
                egui::RichText::new(crate::widgets::tr(ui, "No matching commands. Try another keyword."))
                    .font(crate::theme::ui_font(12.5))
                    .color(crate::theme::Tokens::get(&ctx).text_dim),
            );
        } else {
            let labels: Vec<&str> = hits.iter().map(|hit| hit.label.as_str()).collect();
            let label_width = search_label_width(ui, &labels);
            egui::ScrollArea::vertical().max_height(list_height).min_scrolled_height(0.0).auto_shrink([false, true]).show(ui, |ui| {
                let scroll_width = ui.available_width();
                for (index, hit) in hits.iter().enumerate() {
                    let marker = (hit.enabled
                        && hit.action.is_some()
                        && command_fit::is_whitelisted(hit.id)
                        && fit.as_ref().is_some_and(|fit| fit.is_applicable(hit.id)))
                    .then_some((if narrow_window { "" } else { lang.tr(FIT_MARKER_NORMAL) }, lang.tr(FIT_MARKER_SHORT), lang.tr(FIT_MARKER_FULL)));
                    let row = search_row(
                        ui,
                        &hit.label,
                        label_width,
                        if hit.path.is_empty() { None } else { Some(hit.path.as_str()) },
                        hit.shortcut,
                        marker,
                        hit.enabled,
                        hit.reason.as_deref(),
                        highlighted == Some(index),
                        scroll_width,
                    );
                    if (down || up || home || end || pgup || pgdn) && highlighted == Some(index) && !ui.clip_rect().contains_rect(row.rect) {
                        row.scroll_to_me(Some(if down || end || pgdn { egui::Align::Max } else { egui::Align::Min }));
                    }
                    if row.clicked()
                        && hit.enabled
                        && let Some(action) = hit.action.clone()
                    {
                        clicked = Some((hit.id.to_string(), action));
                    }
                }
            });
        }
    }

    if needs_choice {
        // Keep the hint row in the layout even when its text is hidden, so applying a choice or
        // finishing composition does not resize the window under the pointer or keyboard.
        ui.add_space(2.0);
        let hint = hint.unwrap_or(" ");
        ui.label(egui::RichText::new(hint).font(hint_font).color(crate::theme::Tokens::get(&ctx).text_dim));
    }

    if let Some((id, action)) = clicked {
        activate(app, &ctx, d, open, &id, action);
        return;
    }

    let enter = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter));
    if enter && ime_busy {
        ctx.memory_mut(|m| m.request_focus(field_id));
        return;
    }
    if enter {
        let target = if d.search_explicit {
            d.search_selected.as_deref().and_then(|selected| {
                hits.iter()
                    .find(|hit| hit.id == selected)
                    .filter(|hit| hit.enabled && hit.action.is_some())
                    .and_then(|hit| hit.action.clone().map(|action| (hit.id.to_string(), action)))
            })
        } else {
            auto_target(&hits, &q).and_then(|index| hits.get(index).and_then(|hit| hit.action.clone().map(|action| (hit.id.to_string(), action))))
        };
        if let Some((id, action)) = target {
            activate(app, &ctx, d, open, &id, action);
        } else {
            // Enter in the shared text field drops its focus; a no-op Enter keeps the caret in the
            // input so the next characters still refine the query.
            ctx.memory_mut(|m| m.request_focus(field_id));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use cella_engine::Session;
    use egui::accesskit::Role;
    use egui::os::OperatingSystem;
    use egui::{Event, ImeEvent, Key, Modifiers, Rect, Vec2, vec2};
    use egui_kittest::kittest::{NodeT as _, Queryable as _};

    type Harness = egui_kittest::Harness<'static, SheetApp>;

    fn harness_session(session: Session, language: Language, size: Vec2, scale: u16) -> Harness {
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

    fn harness(language: Language, size: Vec2, scale: u16) -> Harness {
        let mut session = Session::new();
        session.new_workbook();
        harness_session(session, language, size, scale)
    }

    fn applicable_session() -> Session {
        let mut session = Session::new();
        session.new_workbook();
        session
            .execute("range.setValues", serde_json::json!({"range": "A1", "values": [["Region", "Q1"], ["East", 10], ["West", 20]]}))
            .expect("the selection data is written");
        session.execute("selection.set", serde_json::json!({"range": "A1:B3"})).expect("a rectangular selection is set");
        session
    }

    fn open_search(h: &mut Harness) {
        h.state_mut().open_dialog("commandSearch", serde_json::json!({}));
        h.run_steps(6);
        assert_eq!(h.state().dialog.as_ref().map(|d| d.name.as_str()), Some("commandSearch"));
    }

    #[test]
    fn opening_search_with_the_quick_analysis_flag_enters_the_panel() {
        // Ctrl+Q's path: the flag in the open params switches the freshly opened dialog
        // into the Quick Analysis panel on its first frame — no query typed, no entry picked.
        let mut h = harness_session(applicable_session(), Language::En, vec2(1200.0, 800.0), 100);
        h.state_mut().open_dialog("commandSearch", serde_json::json!({"quickAnalysis": true}));
        h.run_steps(6);
        let d = h.state().dialog.as_ref().expect("the dialog opened");
        assert!(d.in_quick_analysis(), "the panel is showing");
        assert!(d.quick_analysis_plan().is_some(), "the plan was built for the selection");
    }

    fn type_text(h: &mut Harness, text: &str) {
        for ch in text.chars() {
            h.input_mut().events.push(Event::Text(ch.to_string()));
            h.run_steps(1);
        }
        h.run_steps(2);
    }

    fn clear_query(h: &mut Harness) {
        let chars = h.state().dialog.as_ref().map(|d| d.search.chars().count()).unwrap_or(0);
        for _ in 0..chars {
            h.key_press(Key::Backspace);
            h.run_steps(1);
        }
        h.run_steps(2);
    }

    fn press(h: &mut Harness, key: Key) {
        h.key_press(key);
        h.run_steps(2);
    }

    fn key_event(key: Key, pressed: bool) -> Event {
        Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE }
    }

    fn dialog_rect(h: &Harness) -> Rect {
        h.ctx.memory(|m| m.area_rect(egui::Id::unique("dialog").with("commandSearch"))).expect("the search window has drawn")
    }

    #[derive(Clone, Debug)]
    struct DialogNode {
        role: Role,
        label: Option<String>,
        description: Option<String>,
        rect: Rect,
        selected: bool,
    }

    /// Only the widgets inside the search window, not the ribbon or grid behind it.
    fn dialog_nodes(h: &Harness) -> Vec<DialogNode> {
        let title = h.state().dialog.as_ref().map(|d| h.state().ui.language.tr(&d.title).to_string()).unwrap_or_default();
        let window = h
            .query_all_by(|n| n.role() == Role::Window && n.label().as_deref() == Some(title.as_str()))
            .next()
            .unwrap_or_else(|| panic!("the search window {title:?} is in the accessibility tree"));
        window
            .children_recursive()
            .filter(|n| n.accesskit_node().bounding_box().is_some())
            .map(|n| {
                let node = n.accesskit_node();
                DialogNode {
                    role: node.role(),
                    label: node.label(),
                    description: node.description(),
                    rect: n.rect(),
                    selected: node.is_selected() == Some(true),
                }
            })
            .collect()
    }

    fn field_rect(h: &Harness, dialog: Rect) -> Rect {
        dialog_nodes(h)
            .into_iter()
            .find(|n| n.role == Role::TextInput && dialog.contains(n.rect.center()))
            .expect("the search window has a text field")
            .rect
    }

    fn first_result_top(h: &Harness) -> Option<f32> {
        let dialog = dialog_rect(h);
        let field = field_rect(h, dialog);
        let mut tops: Vec<f32> = dialog_nodes(h)
            .into_iter()
            .filter(|n| n.role == Role::Button && dialog.contains(n.rect.center()) && n.rect.top() >= field.bottom() - 0.5)
            .map(|n| n.rect.top())
            .collect();
        tops.sort_by(f32::total_cmp);
        tops.first().copied()
    }

    fn selected_button_count(h: &Harness, dialog: Rect) -> usize {
        dialog_nodes(h).into_iter().filter(|n| n.role == Role::Button && dialog.contains(n.rect.center()) && n.selected).count()
    }

    fn painted_text(h: &Harness, text: &str) -> bool {
        h.output().shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.job.text == text))
    }

    /// The painted text's visual bounds and clip rect, walking nested shapes.
    fn painted_text_bounds(h: &Harness, text: &str) -> Option<(Rect, Rect)> {
        fn walk(shape: &egui::Shape, clip: Rect, found: &mut Option<(Rect, Rect)>, needle: &str) {
            match shape {
                egui::Shape::Text(t) if t.galley.job.text == needle => *found = Some((t.visual_bounding_rect(), clip)),
                egui::Shape::Vec(shapes) => {
                    for shape in shapes {
                        walk(shape, clip, found, needle);
                    }
                }
                _ => {}
            }
        }
        let mut found = None;
        for clipped in &h.output().shapes {
            walk(&clipped.shape, clipped.clip_rect, &mut found, text);
        }
        found
    }

    fn assert_same_rect(actual: Rect, expected: Rect, what: &str) {
        assert!((actual.min - expected.min).length() <= 0.5 && (actual.max - expected.max).length() <= 0.5, "{what}: {actual:?} vs {expected:?}");
    }

    #[test]
    fn one_result_shrinks_the_panel_and_typing_many_results_keeps_the_field_and_first_row_put() {
        assert_eq!(search_list_height(1000.0, 0.0), MAX_LIST_HEIGHT);
        assert_eq!(search_list_height(LIST_CHROME_HEIGHT + 90.0, 20.0), 70.0);
        assert_eq!(search_list_height(LIST_CHROME_HEIGHT + 90.0, 0.0) - search_list_height(LIST_CHROME_HEIGHT + 90.0, 20.0), 20.0);
        assert_eq!(search_list_height(5.0, 20.0), 0.0);

        let mut h = harness(Language::En, vec2(1200.0, 800.0), 100);
        open_search(&mut h);
        let empty = dialog_rect(&h);
        let field_before = field_rect(&h, empty);
        type_text(&mut h, "view.freezePanes");
        let single = dialog_rect(&h);
        assert!(single.height() < 260.0, "one result must not leave the old results-height blank: {single:?}");
        assert!(single.height() > empty.height(), "the result row still grows the panel: {empty:?} -> {single:?}");
        assert_same_rect(field_rect(&h, single), field_before, "the field stays put when the first result appears");
        let single_top = first_result_top(&h).expect("one visible result row");
        clear_query(&mut h);
        type_text(&mut h, "a");
        let many = dialog_rect(&h);
        assert!(many.height() > single.height(), "more results grow the panel: {single:?} -> {many:?}");
        assert!(many.height() <= MAX_LIST_HEIGHT + 240.0, "the panel stays within the list cap plus its chrome: {many:?}");
        assert!(h.ctx.content_rect().contains_rect(many), "a long result list still fits on screen: {many:?}");
        assert_same_rect(field_rect(&h, many), field_before, "the field stays put as the result set grows");
        let many_top = first_result_top(&h).expect("visible result rows");
        assert!((many_top - single_top).abs() <= 0.5, "the first result row stays put under a fixed field: {single_top} vs {many_top}");
    }

    #[test]
    fn non_exact_results_show_the_select_then_enter_hint_and_enter_before_a_choice_runs_nothing() {
        let mut h = harness(Language::Zh, vec2(1200.0, 800.0), 100);
        open_search(&mut h);
        type_text(&mut h, "sum");
        let dialog = dialog_rect(&h);
        let hint = Language::Zh.tr("↓ to select, Enter to run");
        assert_eq!(hint, "↓ 选中，Enter 执行");
        assert!(painted_text(&h, hint), "the non-exact results show the keyboard hint");
        assert_eq!(selected_button_count(&h, dialog), 0, "non-exact results are not preselected");
        let journal = h.state().session.journal.len();
        let revision = h.state().session.active().map(|d| d.revision);
        press(&mut h, Key::Enter);
        h.run_steps(4);
        assert_eq!(h.state().dialog.as_ref().map(|d| d.name.as_str()), Some("commandSearch"), "Enter before choosing keeps the search open");
        assert_eq!(h.state().session.journal.len(), journal, "Enter before choosing runs no command");
        assert_eq!(h.state().session.active().map(|d| d.revision), revision, "the document stays untouched");
        press(&mut h, Key::ArrowDown);
        assert_eq!(selected_button_count(&h, dialog), 1, "ArrowDown highlights one row");
        assert_eq!(h.state().session.journal.len(), journal, "highlighting a row runs nothing");
        assert!(!painted_text(&h, hint), "once a row is chosen, the arrow-selection hint is no longer needed");
        assert_same_rect(dialog_rect(&h), dialog, "choosing a row keeps the search window from resizing");
    }

    #[test]
    fn exact_results_do_not_show_the_selection_hint() {
        for language in [Language::En, Language::Zh] {
            let mut h = harness(language, vec2(1200.0, 800.0), 100);
            open_search(&mut h);
            type_text(&mut h, "view.freezePanes");
            let hint = language.tr("↓ to select, Enter to run");
            assert!(!painted_text(&h, hint), "{language:?}: a unique exact match runs on Enter and does not ask for arrow selection");
        }
    }

    #[test]
    fn arrow_selecting_a_single_non_exact_result_does_not_resize_the_window() {
        let mut h = harness(Language::En, vec2(1200.0, 800.0), 100);
        open_search(&mut h);
        type_text(&mut h, "view.freezepane");
        let hint = Language::En.tr("↓ to select, Enter to run");
        assert!(painted_text(&h, hint), "the unique non-exact result waits for an explicit choice");
        let dialog = dialog_rect(&h);
        let field = field_rect(&h, dialog);
        let rows = dialog_nodes(&h)
            .into_iter()
            .filter(|n| n.role == Role::Button && dialog.contains(n.rect.center()) && n.rect.top() >= field.bottom() - 0.5)
            .count();
        assert_eq!(rows, 1, "the query has exactly one result to select");
        press(&mut h, Key::ArrowDown);
        assert_eq!(selected_button_count(&h, dialog), 1, "ArrowDown selects the only result");
        assert!(!painted_text(&h, hint), "a selected row no longer needs the arrow-selection hint");
        assert_same_rect(dialog_rect(&h), dialog, "selecting the single result must not resize the window");
        assert_same_rect(field_rect(&h, dialog), field, "the search field stays put after selecting the single result");
    }

    #[test]
    fn ime_composition_hides_the_selection_hint_until_the_text_is_committed() {
        for language in [Language::En, Language::Zh] {
            let mut h = harness(language, vec2(1200.0, 800.0), 100);
            open_search(&mut h);
            let hint = language.tr("↓ to select, Enter to run");
            h.input_mut().events.push(Event::Ime(ImeEvent::Preedit { text: "sum".into(), active_range_chars: None }));
            h.run_steps(3);
            let dialog = dialog_rect(&h);
            let field = field_rect(&h, dialog);
            let rows = dialog_nodes(&h)
                .into_iter()
                .filter(|n| n.role == Role::Button && dialog.contains(n.rect.center()) && n.rect.top() >= field.bottom() - 0.5)
                .count();
            assert!(rows >= 1, "{language:?}: the preedit already lists non-exact results");
            assert!(!painted_text(&h, hint), "{language:?}: IME composition hides the execution hint because Enter only commits the preedit");
            h.input_mut().events.push(Event::Ime(ImeEvent::Commit("sum".into())));
            h.run_steps(4);
            assert!(painted_text(&h, hint), "{language:?}: after the commit the non-exact results ask for an explicit choice");
        }
    }

    #[test]
    fn ime_enter_and_space_run_nothing_and_escape_cancels_composition_before_closing() {
        let mut h = harness(Language::Zh, vec2(1200.0, 800.0), 100);
        open_search(&mut h);
        h.input_mut().events.push(Event::Ime(ImeEvent::Preedit { text: "sum".into(), active_range_chars: None }));
        h.run_steps(3);
        let journal = h.state().session.journal.len();
        let revision = h.state().session.active().map(|d| d.revision);
        h.input_mut().events.extend([key_event(Key::Enter, true), key_event(Key::Enter, false)]);
        h.run_steps(3);
        h.input_mut().events.extend([key_event(Key::Space, true), key_event(Key::Space, false)]);
        h.run_steps(3);
        assert_eq!(h.state().dialog.as_ref().map(|d| d.name.as_str()), Some("commandSearch"), "composition keys never close the search");
        assert_eq!(h.state().session.journal.len(), journal, "composition Enter/space runs nothing");
        assert_eq!(h.state().session.active().map(|d| d.revision), revision, "composition keys change nothing");

        h.input_mut().events.push(Event::Ime(ImeEvent::Preedit { text: "shai".into(), active_range_chars: None }));
        h.run_steps(2);
        press(&mut h, Key::Escape);
        assert_eq!(h.state().dialog.as_ref().map(|d| d.name.as_str()), Some("commandSearch"), "Escape first ends the composition");
        h.input_mut().events.push(Event::Ime(ImeEvent::Preedit { text: String::new(), active_range_chars: None }));
        h.run_steps(2);
        press(&mut h, Key::Escape);
        h.run_steps(3);
        assert!(h.state().dialog.is_none(), "the next Escape closes the search");
        let grid = h.state().grid.rect.expect("the grid has drawn");
        let focused = h.ctx.memory(|m| m.focused()).expect("the grid regains the keyboard");
        let response = h.ctx.read_response(focused).expect("the focused widget has a rect");
        assert!((response.rect.center() - grid.center()).length() < 2.0, "focus returned to the grid: {:?} vs {:?}", response.rect, grid);
    }

    #[test]
    fn narrow_window_keeps_the_hint_and_a_reachable_result_below_the_field() {
        for language in [Language::En, Language::Zh] {
            let mut h = harness(language, vec2(640.0, 420.0), 200);
            let screen = h.ctx.content_rect();
            assert!(
                (screen.width() - 320.0).abs() <= 0.75 && (screen.height() - 210.0).abs() <= 0.75,
                "{language:?}: 640x420 physical at 200% leaves the 320x210 logical screen: {screen:?}"
            );
            open_search(&mut h);
            type_text(&mut h, "a");
            let dialog = dialog_rect(&h);
            assert!(screen.contains_rect(dialog), "{language:?}: the search stays fully inside the 320x210 logical window: {dialog:?} in {screen:?}");
            assert!(dialog.left() >= screen.left() + 8.0 - 0.75 && dialog.right() <= screen.right() - 8.0 + 0.75);
            assert!(dialog.bottom() <= screen.bottom() - 8.0 + 0.75, "{language:?}: many results do not push the search off screen: {dialog:?}");
            let field = field_rect(&h, dialog);
            assert!(dialog.contains_rect(field), "{language:?}: the field stays in the window");
            let hint = language.tr("↓ to select, Enter to run");
            let (hint_rect, hint_clip) = painted_text_bounds(&h, hint).unwrap_or_else(|| panic!("{language:?}: the keyboard hint is painted"));
            assert!(
                dialog.contains_rect(hint_rect),
                "{language:?}: the hint row is fully inside the window, not clipped by a long list: {hint_rect:?} in {dialog:?}"
            );
            assert!(
                hint_clip.expand(0.75).contains_rect(hint_rect),
                "{language:?}: the hint painting is not clipped: {hint_rect:?} in {hint_clip:?}"
            );
            let reachable = dialog_nodes(&h)
                .into_iter()
                .filter(|n| n.role == Role::Button && dialog.contains_rect(n.rect) && n.rect.top() >= field.bottom())
                .count();
            assert!(reachable >= 1, "{language:?}: at least one result row is fully inside the narrow window");
        }
    }

    #[test]
    fn search_results_use_the_selection_sentence_at_normal_width_and_the_short_tag_when_narrow() {
        for language in [Language::En, Language::Zh] {
            for (size, scale, normal_width) in [(vec2(1200.0, 800.0), 100u16, true), (vec2(640.0, 420.0), 200, false)] {
                let mut h = harness_session(applicable_session(), language, size, scale);
                open_search(&mut h);
                type_text(&mut h, "autoSum");
                let (normal, short, full) = match language {
                    Language::En => ("Applies to selection", "Applies", "Applies to the current selection"),
                    Language::Zh => ("适用于选区", "适用", "适用于当前选区"),
                };
                let (painted, hidden) = if normal_width { (normal, short) } else { (short, normal) };
                assert!(painted_text(&h, painted), "{language:?} at {size:?}x{scale}%: the row paints {painted:?}");
                assert!(!painted_text(&h, hidden), "{language:?} at {size:?}x{scale}%: the other marker variant {hidden:?} is not painted");
                let row = dialog_nodes(&h)
                    .into_iter()
                    .find(|n| n.role == Role::Button && n.label.as_deref() == Some(language.tr("AutoSum")))
                    .unwrap_or_else(|| panic!("{language:?}: the AutoSum result row is in the search window"));
                assert!(
                    row.description.as_deref().is_some_and(|description| description.contains(full)),
                    "{language:?}: the accessible sentence stays complete: {:?}",
                    row.description
                );
            }
        }
    }

    /// Product scope (docs/product-scope.md): UI-hidden and removed commands never turn
    /// up as search results, even though the registered ones still exist in the engine.
    /// The auxiliary recommendation query shares the hidden name in both languages and
    /// by id, so it is checked all three ways.
    #[test]
    fn scoped_out_commands_stay_out_of_search_results() {
        for (query, label) in [
            ("thesaurus", "Thesaurus"),
            ("recommended charts", "Recommended Charts"),
            ("chart recommendations", "Chart Recommendations"),
            ("insert.chartRecommendations", "Chart Recommendations"),
            ("ink to shape", "Ink to Shape"),
        ] {
            let mut h = harness_session(applicable_session(), Language::En, vec2(1200.0, 800.0), 100);
            open_search(&mut h);
            type_text(&mut h, query);
            let labels: Vec<String> = dialog_nodes(&h).into_iter().filter(|n| n.role == Role::Button).filter_map(|n| n.label.clone()).collect();
            assert!(!labels.iter().any(|l| l == label), "{query:?}: scoped-out {label:?} must not be a search result: {labels:?}");
        }

        // The same names in Chinese: neither recommendation command may surface.
        for (query, label) in [("推荐的图表", "推荐的图表"), ("推荐的数据透视表", "推荐的数据透视表")] {
            let mut h = harness_session(applicable_session(), Language::Zh, vec2(1200.0, 800.0), 100);
            open_search(&mut h);
            type_text(&mut h, query);
            let labels: Vec<String> = dialog_nodes(&h).into_iter().filter(|n| n.role == Role::Button).filter_map(|n| n.label.clone()).collect();
            assert!(!labels.iter().any(|l| l == label), "{query:?}: scoped-out {label:?} must not be a search result: {labels:?}");
        }

        // Retained neighbours stay discoverable: local extension management.
        {
            let mut h = harness_session(applicable_session(), Language::En, vec2(1200.0, 800.0), 100);
            open_search(&mut h);
            type_text(&mut h, "add-ins");
            let labels: Vec<String> = dialog_nodes(&h).into_iter().filter(|n| n.role == Role::Button).filter_map(|n| n.label.clone()).collect();
            assert!(labels.iter().any(|l| l == "Add-ins"), "retained local extension management stays discoverable: {labels:?}");
        }
    }
}
