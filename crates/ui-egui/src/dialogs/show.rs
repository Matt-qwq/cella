use super::about::about;
use super::accessibility::accessibility;
use super::agent_control::agent_control;
use super::analysis::{analysis_toolpak, comments_view, error_checking_view, evaluate_view, goal_seek, solver, solver_results, statistics_view};
use super::charts::{insert_chart, move_chart, select_data};
use super::command_search::command_search;
use super::cond_format_rules::manage_rules;
use super::data::{advanced_filter_form, compare_ranges, data_validation_form, edit_links, sort, sort_warning};
use super::external_data::{from_database, from_web};
use super::find::{find, go_to};
use super::format_cells;
use super::insert_function::insert_function;
use super::macros::macros;
use super::names::name_manager;
use super::paste::{paste_special, paste_special_shortcuts};
use super::spelling::spelling;
use super::zoom::zoom;
use super::{Dialog, Field};

use egui::{Key, vec2};
use serde_json::{Map, Value as Json, json};

use crate::{DialogKind, SheetApp, command_fit};

/// Builds the command params from form values for dialogs that need translation.
/// The parameters OK sends to the dialog's command: its field values, reshaped per dialog.
pub(crate) fn build_params(d: &Dialog) -> Json {
    let mut v = Json::Object(d.values.clone());
    match d.name.as_str() {
        "advancedFilter" => {
            if let Some(m) = v.as_object_mut() {
                m.remove("action");
                if d.values.get("action").and_then(Json::as_str) != Some("copy") {
                    m.remove("copyTo");
                }
                if m.get("criteria").and_then(Json::as_str).is_some_and(|s| s.trim().is_empty()) {
                    m.remove("criteria");
                }
            }
        }
        "dataValidation" => {
            let kind = d.values.get("type").and_then(Json::as_str).unwrap_or("any");
            let operator = d.values.get("operator").and_then(Json::as_str).unwrap_or("between");
            if let Some(m) = v.as_object_mut() {
                if !matches!(operator, "between" | "notBetween") || matches!(kind, "any" | "list" | "custom") {
                    m.remove("formula2");
                }
                if matches!(kind, "any" | "list" | "custom") {
                    m.remove("operator");
                }
                if kind == "any" {
                    m.remove("formula1");
                }
                if kind != "list" {
                    m.remove("dropdown");
                    // showInput/showError travel only on a stock list edited as a list
                    // (backfilled in validation_defaults); every other kind leaves them
                    // absent so the command keeps its default. The dialog's values keep
                    // the keys, so switching away and back to List restores them.
                    m.remove("showInput");
                    m.remove("showError");
                }
                // UI-only fields the dialog carries: never sent to the command.
                m.remove("listManual");
                m.remove("__listManual");
                m.remove("__vrange");
                // Data Validation (list): the Source field is normalized as the dialog's mode
                // says (manual literal or cell reference); the stored value replaces the field's
                // raw text. An invalid source is left for OK to refuse (see validate_dialog).
                if kind == "list" && d.list_normalize {
                    let raw = m.get("formula1").and_then(Json::as_str).unwrap_or("").to_string();
                    if let Ok(stored) = super::list_source::parse_source(&raw, d.list_manual) {
                        m.insert("formula1".into(), json!(stored));
                    }
                }
                // The locked target range captured when the dialog opened wins over any later
                // selection change (the dialog is not modal, so the sheet stays clickable).
                if let Some(range) = &d.vrange {
                    m.insert("range".into(), json!(range));
                }
            }
        }
        "textToColumns" => {
            let mut delims = Vec::new();
            for (k, c) in [("tab", "\t"), ("semicolon", ";"), ("comma", ","), ("space", " ")] {
                if d.values.get(k).and_then(Json::as_bool) == Some(true) {
                    delims.push(json!(c));
                }
            }
            v["delimiters"] = Json::Array(delims);
        }
        "removeDuplicates" => {
            // The ticks are the columns; unticking every one is refused (the command needs at
            // least one), and ticking them all means the whole row is compared, which is what
            // leaving `columns` out says.
            let mut total = 0;
            let mut ticked = Vec::new();
            for (key, value) in &d.values {
                if let Some(letter) = key.strip_prefix("col_") {
                    total += 1;
                    if value.as_bool() == Some(true) {
                        ticked.push(json!(letter));
                    }
                }
            }
            if ticked.len() < total {
                // A range edited while the form was open leaves ticks outside it: those would name
                // columns the command refuses, so they are dropped here rather than failing the OK.
                if let Some(r) =
                    v.get("range").and_then(Json::as_str).map(|r| cella_engine::core::split_sheet(r).1).and_then(cella_engine::core::RangeRef::parse)
                {
                    ticked.retain(|c| {
                        c.as_str().and_then(cella_engine::core::letters_to_col).is_some_and(|col| (r.start.col..=r.end.col).contains(&col))
                    });
                }
                v["columns"] = Json::Array(ticked);
            }
            if let Some(m) = v.as_object_mut() {
                m.retain(|k, _| !k.starts_with("col_") && !k.starts_with("__") && k != "columnsText");
            }
        }
        "subtotal" => {
            if let Some(t) = d.values.get("columnsText").and_then(Json::as_str).filter(|t| !t.trim().is_empty()) {
                v["columns"] = Json::Array(t.split(',').map(|c| json!(c.trim().to_ascii_uppercase())).collect());
            }
        }
        "allowEditRanges" => {
            if let Some(m) = v.as_object_mut() {
                // Blank fields mean "unchanged"; the check box clears a password.
                m.retain(|_, x| x.as_str().is_none_or(|s| !s.trim().is_empty()));
                if m.remove("removePassword").and_then(|x| x.as_bool()) == Some(true) {
                    m.insert("password".into(), json!(""));
                }
            }
        }
        "cfQuick" => {
            let mut rule = Map::new();
            for (k, val) in &d.values {
                rule.insert(k.clone(), val.clone());
            }
            v = json!({"rule": Json::Object(rule)});
        }
        "series" => {
            if let Some(s) = d.values.get("stop").and_then(Json::as_str).and_then(|s| s.parse::<f64>().ok()) {
                v["stop"] = json!(s);
            } else if let Some(m) = v.as_object_mut() {
                m.remove("stop");
            }
        }
        "moveChart" => {
            // Each choice runs its own command and takes only that command's parameters; a blank
            // name means the workbook's next ChartN, which the command picks itself.
            if let Some(m) = v.as_object_mut() {
                m.remove("where");
                m.remove("sheets");
                if d.command == Some("chart.moveToObject") {
                    m.remove("chart");
                    m.remove("name");
                } else {
                    m.remove("sheet");
                    let name = m.get("name").and_then(Json::as_str).map(str::trim).unwrap_or("").to_string();
                    if name.is_empty() {
                        m.remove("name");
                    } else {
                        m.insert("name".into(), json!(name));
                    }
                }
            }
        }
        "defineName" => {
            if let Some(m) = v.as_object_mut() {
                for key in ["scope", "oldScope"] {
                    if m.get(key).and_then(Json::as_str) == Some("Workbook") {
                        m.remove(key);
                    }
                }
            }
        }
        _ => {}
    }
    v
}

/// The sheet-qualified address of the selection, shown beside the Format Cells title.
fn selection_address(session: &cella_engine::Session) -> String {
    let Some(doc) = session.active() else { return String::new() };
    let Some(sh) = doc.wb.active() else { return String::new() };
    let mut sel = doc.selection.clone();
    // A merged cell is one cell to the user: show the whole merge, as the grid's selection does.
    sel.expand_merges(sh);
    format!("{}!{}", cella_engine::formula::quote_sheet(&sh.name), sel.a1())
}

/// `text` narrowed with a trailing ellipsis when it would be wider than `max_width`.
fn fit_text(text: &str, max_width: f32, measure: impl Fn(&str) -> f32) -> String {
    if max_width <= 0.0 || text.is_empty() {
        return String::new();
    }
    if measure(text) <= max_width {
        return text.to_string();
    }
    let ellipsis = "…";
    let ellipsis_width = measure(ellipsis);
    if ellipsis_width > max_width {
        return String::new();
    }
    let budget = max_width - ellipsis_width;
    let mut out = String::new();
    for ch in text.chars() {
        out.push(ch);
        if measure(&out) > budget {
            out.pop();
            break;
        }
    }
    out.push_str(ellipsis);
    out
}

/// Where a new Format Cells window opens: to the right of the selected cells when there is room,
/// so it does not sit on the number being formatted, otherwise to the left and finally centred.
/// This is only a default position; once the window has been placed or dragged egui keeps it.
fn format_cells_default_pos(app: &SheetApp, ctx: &egui::Context, size: egui::Vec2) -> egui::Pos2 {
    let screen = ctx.content_rect();
    let margin = 12.0;
    let fallback = screen.center() + vec2(0.0, -40.0);
    let Some(doc) = app.session.active() else { return fallback };
    let Some(sh) = doc.wb.active() else { return fallback };
    let Some(geo) = app.grid.geo.as_ref() else { return fallback };
    let mut sel = doc.selection.clone();
    sel.expand_merges(sh);
    let cell = geo.range_rect(sh, sel.current());
    let min_x = screen.left() + margin;
    let min_y = screen.top() + margin;
    let max_x = (screen.right() - margin - size.x).max(min_x);
    let max_y = (screen.bottom() - margin - size.y).max(min_y);
    let mut x = cell.right() + 12.0;
    if x > max_x {
        x = cell.left() - 12.0 - size.x;
    }
    if x < min_x || x > max_x {
        x = ((screen.width() - size.x) * 0.5 + screen.left()).clamp(min_x, max_x);
    }
    let y = cell.top().clamp(min_y, max_y);
    egui::pos2(x, y) + size * 0.5
}

/// Per-viewport egui temporary state: the control that had focus before the command search
/// opened. It is kept while the search or a dialog launched from it is up, so cancelling that
/// dialog still returns to the opener; without an opener the focus is released for the grid.
fn search_focus_key(ctx: &egui::Context) -> egui::Id {
    egui::Id::unique("cella.search_return_focus").with(ctx.viewport_id())
}

fn remember_search_focus(ctx: &egui::Context) {
    let key = search_focus_key(ctx);
    if ctx.data(|data| data.get_temp::<Option<egui::Id>>(key)).is_none() {
        let origin = ctx.memory(|memory| memory.focused());
        ctx.data_mut(|data| data.insert_temp(key, origin));
    }
}

fn restore_search_focus(ctx: &egui::Context) {
    let key = search_focus_key(ctx);
    let Some(origin) = ctx.data(|data| data.get_temp::<Option<egui::Id>>(key)) else { return };
    ctx.data_mut(|data| data.remove_temp::<Option<egui::Id>>(key));
    if let Some(origin) = origin
        && ctx.read_response(origin).is_some()
    {
        ctx.memory_mut(|memory| memory.request_focus(origin));
    } else if let Some(current) = ctx.memory(|memory| memory.focused()) {
        // The opener is gone or hidden. Releasing focus lets the grid take the keyboard on its
        // next frame, so the next keystroke still edits the sheet.
        ctx.memory_mut(|memory| memory.surrender_focus(current));
    }
}

/// Whether an open cell edit is the widget that would take this frame's Escape: it is focused,
/// its focus request is still pending, or focus is nowhere (the editor wrapper's own virtual
/// focus — see `formula_bar::editor_widget`). An unfocused leftover edit returns false, so
/// Escape can still close Find instead of being swallowed by nobody.
fn find_editor_holds_keyboard(app: &SheetApp, ctx: &egui::Context) -> bool {
    let Some(ed) = app.editor.as_ref() else { return false };
    if ed.request_focus {
        return true;
    }
    let slot = if ed.from_formula_bar { egui::Id::unique("cella.formula_bar") } else { egui::Id::unique("cella.cell_editor") };
    ctx.memory(|m| m.focused()).is_none_or(|f| f == slot)
}

/// The SQL window's embedded fallback: the same large editor as a resizable window in the
/// main viewport, for shells without separate OS windows. This file hosts the app's popup
/// windows (the generic dialog window above), so the `egui::Window` lives here; the SQL
/// module only fills it. `open` is the window's own close state (its X button), kept
/// apart from the content's close flag by the caller.
pub(crate) fn sql_fallback_window(
    ctx: &egui::Context,
    title: String,
    size: egui::Vec2,
    constrain: egui::Rect,
    open: &mut bool,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    egui::Window::new(title)
        .id(egui::Id::unique("cella.sql_query.window"))
        .open(open)
        .resizable(true)
        .default_size(size)
        .min_width(size.x.min(480.0))
        .min_height(size.y.min(320.0))
        .constrain_to(constrain)
        .show(ctx, add_contents);
}

pub fn show(app: &mut SheetApp, ctx: &egui::Context) {
    let Some(mut d) = app.dialog.take() else {
        // No dialog is drawn. This also covers a command search dismissed by `ui.dialog.cancel` or
        // replaced by another dialog; it is the point where its cached sheet is no longer needed.
        command_fit::forget(ctx);
        return;
    };
    // Data Validation's Pick range: the button only set `pick_requested`; the picker module takes
    // the dialog over on the next show, paints its own overlay, and gives it back on pick/Esc.
    // The pick is sheet-checked at both ends: it may only begin on the worksheet the dialog
    // was opened on, and a switch mid-pick cancels it here, before the picker sees another
    // frame — otherwise a range chosen on the other sheet would land in this dialog's Source
    // and quietly apply to the original worksheet when the user switches back.
    if d.pick_requested {
        d.pick_requested = false;
        let current = super::current_validation_identity(app);
        if let Some(e) = super::validation_identity_error(&d.validation_target, &current) {
            d.list_error = Some(e);
        } else {
            d.validation_pick_target = current;
            crate::list_pick::begin(app, &mut d);
        }
    }
    if d.list_pick.is_some() {
        let current = super::current_validation_identity(app);
        let refused = super::validation_identity_error(&d.validation_pick_target, &current)
            .or_else(|| super::validation_identity_error(&d.validation_target, &current));
        if let Some(e) = refused {
            d.list_pick = None;
            d.validation_pick_target = None;
            d.list_error = Some(e);
        }
    }
    if d.list_pick.is_some() {
        crate::list_pick::show(app, ctx, &mut d);
        app.dialog = Some(d);
        return;
    }
    // SQL gets its own large window (a native viewport, or an equally large window where
    // separate OS windows are unavailable) instead of the small fixed dialog below; the
    // window owns its open/close state and hands the dialog back while it stays open.
    if d.name == "sqlQuery" {
        command_fit::forget(ctx);
        if super::sql_window::show(app, ctx, &mut d) {
            app.dialog = Some(d);
        }
        return;
    }
    let search = d.name == "commandSearch";
    let quick = d.in_quick_analysis();
    if !search {
        command_fit::forget(ctx);
    } else if app.session.active().is_none() {
        // The search can stay open while its document closes. Drop the sheet the cache keyed on
        // instead of waiting for the dialog to close.
        command_fit::forget(ctx);
    }
    let dialog_kind = DialogKind::from_key(&d.name);
    let is_find = dialog_kind == Some(DialogKind::Find);
    if d.name == "pasteSpecial" {
        paste_special_shortcuts(&mut d, ctx);
    }
    let mut open = true;
    let mut win_open = true;
    let mut confirm = false;
    let safe = (search || dialog_kind.is_some()).then(|| crate::ribbon::popup_safe_rect(ctx));
    // Normal Find measures about 390x254 including the frame. In a smaller safe area both pages
    // use the compact form; growing the window switches back, so it never stays a small frame.
    let find_compact = is_find && safe.is_some_and(|rect| rect.width() < 400.0 || rect.height() < 280.0);
    let width = match d.name.as_str() {
        "formatCells" => 560.0,
        "about" => 660.0,
        "insertFunction" | "nameManager" | "manageRules" | "journal" | "macros" => 520.0,
        // Agent Control's command lines wrap to the frame, so the frame itself can shrink
        // to a narrow window instead of hanging off both edges at its usual 520 points.
        "agents" => 520.0_f32.min(ctx.content_rect().width()).max(20.0),
        "commandSearch" => 520.0_f32.min(safe.map_or(520.0, |rect| rect.width())).max(0.0),
        "find" if find_compact => safe.map_or(380.0, |rect| rect.width()),
        "insertChart" => 600.0,
        "analysisToolPak" => 420.0,
        "solver" => 460.0,
        "sortWarning" => 460.0,
        "zoom" => 220.0,
        "fromWeb" => 420.0,
        "fromDatabase" => 540.0,
        "pasteSpecial" => 480.0,
        // Data Validation alone shrinks to the viewport: at 640x420@200% only 320 logical
        // points are wide, and the usual 380-wide window would hang off both edges.
        "dataValidation" => 380.0_f32.min(ctx.content_rect().width()).max(0.0),
        _ => 380.0,
    };
    let dialog_id = egui::Id::unique("dialog").with(&d.name);
    let format_cells = d.name == "formatCells";
    // Format Cells has a target footprint: 560x496 normally, and at most 560x396 in a 640x420
    // window, so its fixed tabs and footer fit without clipping. Other dialogs keep their sizes.
    let format_size = if format_cells {
        let screen = ctx.content_rect();
        Some(vec2((screen.width() - 24.0).clamp(0.0, 560.0), (screen.height() - 24.0).clamp(0.0, 496.0)))
    } else {
        None
    };
    // A dialog's saved position is its outer top-left. The previous frame's rendered size is a
    // precise clamp hint when the dialog has been open before; the fixed estimates below keep the
    // default (reset / first run) placement identical across repeats and rebuilds.
    let fallback_dialog_size = match dialog_kind {
        Some(DialogKind::Find) => vec2(width + 10.0, 254.0),
        Some(DialogKind::GoTo) => vec2(width + 10.0, 190.0),
        Some(DialogKind::Sort) => vec2(width + 10.0, 340.0),
        Some(DialogKind::SaveCopy) => vec2(width + 10.0, 150.0),
        _ => vec2(width + 10.0, 240.0),
    };
    let previous_dialog_rect = ctx.memory(|m| m.area_rect(dialog_id));
    let previous_dialog_size = previous_dialog_rect.map(|rect| rect.size());
    let dialog_size_from_previous = format_size.is_none() && !find_compact && previous_dialog_size.is_some();
    let dialog_size = if let Some(size) = format_size {
        size
    } else if find_compact {
        safe.map_or(fallback_dialog_size, |rect| rect.size())
    } else if let Some(size) = previous_dialog_size {
        size
    } else {
        fallback_dialog_size
    };
    let default_dialog_size = if let Some(size) = format_size {
        size
    } else if find_compact {
        safe.map_or(fallback_dialog_size, |rect| rect.size())
    } else {
        fallback_dialog_size
    };
    let content_origin = ctx.content_rect().min;
    // Format Cells can be taller than the title-bar safe area in a 640x420 window (its fixed
    // footprint is 560x396). In that case keep it clamped to the screen, as before, so its
    // buttons stay reachable; it still gets the safe area whenever it fits.
    let position_safe =
        if dialog_kind == Some(DialogKind::FormatCells) && safe.is_some_and(|rect| dialog_size.x > rect.width() || dialog_size.y > rect.height()) {
            Some(ctx.content_rect())
        } else {
            safe
        };
    let saved_top_left =
        dialog_kind.and_then(|kind| position_safe.and_then(|safe_rect| app.ui.visible_dialog_position(kind, content_origin, safe_rect, dialog_size)));
    let centered_top_left = ctx.content_rect().center() + vec2(0.0, -40.0) - default_dialog_size * 0.5;
    let first_show = !d.position_initialized;
    let preference_reset = !first_show && d.position_from_preference && saved_top_left.is_none();
    let recenter = first_show || preference_reset;
    // Format Cells and the command search own the keyboard while open: focus left on the sheet is
    // released and the window's layer becomes the modal layer, so Tab and the pointer cannot reach
    // the sheet behind. Other dialogs keep the behaviour they had (some are pickers over the sheet).
    if search {
        remember_search_focus(ctx);
    }
    if format_cells || search {
        ctx.memory_mut(|m| m.set_modal_layer(egui::LayerId::new(egui::Order::Middle, dialog_id)));
        if let Some(id) = ctx.memory(|m| m.focused())
            && ctx.read_response(id).is_none_or(|r| r.layer_id.order < egui::Order::Middle)
        {
            ctx.memory_mut(|m| m.surrender_focus(id));
        }
    }
    // Escape gives up a focused field first and cancels on the next press. egui clears focus at
    // the start of the Escape frame, so the previous frame's answer is what counts.
    let field_focused_before =
        if format_cells { ctx.data(|data| data.get_temp::<bool>(dialog_id.with("field_focus")).unwrap_or(false)) } else { false };
    let popup_was_open = format_cells && egui::Popup::is_any_open(ctx);
    let t = crate::theme::Tokens::get(ctx);
    // The dialog's own surface: the app's window colour, a 10 px corner, a hairline border and a
    // shadow with an offset, so it sits above the sheet instead of looking pasted on it.
    let frame = egui::Frame::window(&ctx.style_of(egui::Theme::Light))
        .fill(t.menu_bg)
        .stroke(egui::Stroke::new(1.0, t.separator))
        .corner_radius(10.0)
        // Compact Find trades vertical chrome for body rows; regular dialogs keep the 14 px inset.
        .inner_margin(if find_compact { egui::Margin { left: 14, right: 14, top: 4, bottom: 4 } } else { egui::Margin::same(14) })
        .shadow(egui::epaint::Shadow { offset: [0, 12], blur: 32, spread: 0, color: t.shadow });
    let window = egui::Window::new(egui::RichText::new(app.ui.language.tr(&d.title)).size(15.0).strong())
        .id(dialog_id)
        .frame(frame)
        // The header is drawn below, in the app's own type and surface: egui's title bar carries
        // its own grey strip, which read as a second product pasted into this one.
        .title_bar(false)
        // Without a title bar egui only moves the window from a drag area it knows about.
        .drag_area(egui::WindowDrag::Anywhere)
        .collapsible(false)
        .resizable(false)
        .default_width(width)
        // A default position, not an anchor: egui anchors can't be dragged, and dialogs move by their title bar.
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center() + vec2(0.0, -40.0));
    let window = match d.name.as_str() {
        "insertPicture" => window.default_height(240.0),
        "advancedFilter" => window.default_height(0.0),
        _ => window,
    };
    let window = match format_size {
        Some(size) => {
            let center = saved_top_left.map(|top_left| top_left + size * 0.5).unwrap_or_else(|| format_cells_default_pos(app, ctx, size));
            window.fixed_size(size).default_pos(center)
        }
        None => window,
    };
    let window = if search && let Some(safe) = safe {
        if quick {
            // A quick-analysis panel may use the whole viewport when the selection sits near an
            // edge; unlike the ordinary search list it is placed next to the cells, not under the
            // title bar. Still keep the shared 8 px margin so it never touches the frame edge.
            let screen = ctx.content_rect();
            let margin = 8.0_f32.min(screen.width() * 0.49).min(screen.height() * 0.49);
            let quick_safe = screen.shrink(margin);
            let estimated = previous_dialog_size.unwrap_or_else(|| vec2(width, quick_safe.height().min(240.0)));
            let top_left = super::command_search::preferred_top_left(app, quick_safe, estimated);
            window.pivot(egui::Align2::LEFT_TOP).default_pos(top_left).current_pos(top_left).constrain_to(quick_safe).max_height(quick_safe.height())
        } else {
            window.pivot(egui::Align2::CENTER_TOP).default_pos(egui::pos2(safe.center().x, safe.top())).constrain_to(safe).max_height(safe.height())
        }
    } else {
        window
    };
    let window = if let Some(kind) = dialog_kind {
        // The Area uses its own default size for the first frame's clamp. Leaving egui's 600x400
        // default there would push a restored position up before the real content height is known.
        let window = window.default_size(default_dialog_size);
        let window = if kind == DialogKind::FormatCells {
            if recenter && let Some(size) = format_size {
                let center = saved_top_left.map(|top_left| top_left + size * 0.5).unwrap_or_else(|| format_cells_default_pos(app, ctx, size));
                window.current_pos(center)
            } else {
                window
            }
        } else {
            let top_left = saved_top_left.unwrap_or(centered_top_left);
            let window = window.pivot(egui::Align2::LEFT_TOP).default_pos(top_left);
            if recenter { window.current_pos(top_left) } else { window }
        };
        let window = if let Some(safe) = position_safe { window.constrain_to(safe) } else { window };
        if is_find
            && find_compact
            && let Some(safe) = safe
        {
            window.max_width(safe.width()).max_height(safe.height())
        } else {
            window
        }
    } else {
        window
    };
    let window = if d.name == "dataValidation" {
        // Cap this dialog to the viewport and keep it inside it: at 320x210 logical points
        // the scrolling body (in data_validation_form) then gives up height, never the
        // OK/Cancel row. On a larger window both bounds are the full content rect, so the
        // usual placement is unchanged.
        let screen = ctx.content_rect();
        window.constrain_to(screen).max_width(screen.width()).max_height(screen.height())
    } else {
        window
    };
    let dialog_response = window.show(ctx, |ui| {
        // Composition owns Enter while it is active. Read and consume it before the header, any
        // body field or the match dispatch can treat the key as "finish this field" or "confirm".
        // The footer of every self-drawn form reuses this frame's answer through the shared cache.
        let _ = dialog_ime_owns_enter(ui);
        // One control vocabulary for every dialog: 22 px tall, 4 px corners, the app's 13 px type,
        // and the accent's soft fill for a selection. egui's defaults (18 px, sharper corners,
        // a blue selection) were showing through in every form.
        {
            let t = crate::theme::Tokens::get(ui.ctx());
            let style = ui.style_mut();
            style.spacing.interact_size.y = 22.0;
            style.text_styles.insert(egui::TextStyle::Button, crate::theme::ui_font(13.0));
            style.text_styles.insert(egui::TextStyle::Body, crate::theme::ui_font(13.0));
            style.visuals.selection.bg_fill = t.accent_soft;
            style.visuals.selection.stroke = egui::Stroke::new(1.0, t.accent);
            for w in [
                &mut style.visuals.widgets.inactive,
                &mut style.visuals.widgets.hovered,
                &mut style.visuals.widgets.active,
                &mut style.visuals.widgets.open,
            ] {
                w.corner_radius = egui::CornerRadius::same(4);
            }
        }
        match format_size {
            // The fixed outer width decides the window; the content must not ask for more than
            // the frame leaves it (14 px margin and 1 px stroke on each side).
            Some(size) => ui.set_min_width((size.x - 30.0).max(0.0)),
            None if search => ui.set_min_width((width - 30.0).max(0.0)),
            None if find_compact => ui.set_min_width((width - 30.0).max(0.0)),
            None if d.name == "dataValidation" && width < 380.0 => ui.set_min_width((width - 30.0).max(0.0)),
            // Agents shrinks to the viewport like dataValidation: its usual width-20 floor
            // is 10 px more than the frame leaves, which pushed the clamped dialog wider
            // than the window it was clamped to.
            None if d.name == "agents" && width < 520.0 => ui.set_min_width((width - 30.0).max(0.0)),
            None => ui.set_min_width(width - 20.0),
        }
        // Header: title at the left, ✕ at the right, a hairline under both; dragging it moves the
        // window, the job egui's title bar did.
        {
            let t = crate::theme::Tokens::get(ui.ctx());
            // Click only: the window's own drag area handles moving it, and a drag sense here would
            // swallow that gesture.
            let (rect, drag) = ui.allocate_exact_size(vec2(ui.available_width(), if find_compact { 26.0 } else { 30.0 }), egui::Sense::click());
            if drag.double_clicked() {
                let max = ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false));
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(!max));
            }
            let close_rect = egui::Rect::from_center_size(egui::pos2(rect.right() - 11.0, rect.center().y - 2.0), vec2(22.0, 22.0));
            let title_rect = ui.painter().text(
                rect.left_center() + vec2(0.0, -2.0),
                egui::Align2::LEFT_CENTER,
                app.ui.language.tr(&d.title),
                crate::theme::ui_bold(15.0),
                t.text,
            );
            // Format Cells names the selection beside its title. The address follows the active
            // sheet and selection (merges are included) and shortens with an ellipsis before it
            // could reach the close button, so a long sheet name never moves or covers the ✕.
            if d.name == "formatCells" {
                let full = selection_address(&app.session);
                let start = title_rect.right() + 8.0;
                let room = (close_rect.left() - 8.0 - start).max(0.0);
                if !full.is_empty() && room > 0.0 {
                    let font = crate::theme::ui_font(13.0);
                    let shown = fit_text(&full, room, |s| ui.painter().layout_no_wrap(s.to_owned(), font.clone(), t.text_dim).size().x);
                    ui.painter().text(egui::pos2(start, rect.center().y - 2.0), egui::Align2::LEFT_CENTER, shown, font, t.text_dim);
                }
            }
            let close = ui.interact(close_rect, ui.scope_id().with("dialog_close"), egui::Sense::click());
            let close_label = crate::i18n::current(ui.ctx()).tr("Close");
            close.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, close_label));
            let c = if close.hovered() { t.text } else { t.text_dim };
            if close.hovered() {
                ui.painter().rect_filled(close_rect, 5.0, t.hover);
            }
            crate::icons::paint(ui.painter(), close_rect.shrink(4.0), crate::icons::Icon::Close, c);
            if close.clicked() {
                win_open = false;
            }
            let line = egui::Rect::from_min_size(egui::pos2(rect.left(), rect.bottom() - 1.0), vec2(rect.width(), 1.0));
            ui.painter().rect_filled(line, 0.0, t.separator);
            ui.add_space(if find_compact { 2.0 } else { 8.0 });
        }
        match d.name.as_str() {
            "formatCells" => {
                // Tabs above and OK/Cancel below stay put; only the page body scrolls, so the
                // buttons stay on screen even when the dialog is squeezed into a 640x420 window.
                format_cells::format_cells_tabs(ui, &mut d);
                // The footer row plus the gap above it and the layout's own item spacing.
                let footer = BUTTON_GAP + 28.0 + ui.spacing().item_spacing.y;
                let body = (ui.available_height() - footer).max(0.0);
                egui::ScrollArea::vertical().id_salt("dialog_body").max_height(body).min_scrolled_height(body).auto_shrink([false, false]).show(
                    ui,
                    |ui| {
                        // egui's default scroll bar floats over the content; keep the right edge of
                        // every page clear of it so the last field is never covered.
                        let gutter = ui.spacing().scroll.bar_width + ui.spacing().scroll.bar_inner_margin;
                        ui.set_max_width((ui.available_width() - gutter).max(0.0));
                        format_cells::format_cells_body(app, ui, &mut d);
                    },
                );
                ok_cancel(ui, &mut confirm, &mut open);
            }
            "removeDuplicates" => remove_duplicates_form(app, ui, &mut d, &mut confirm, &mut open),
            "dataValidation" => data_validation_form(ui, &mut d, &mut confirm, &mut open),
            "advancedFilter" => advanced_filter_form(ui, &mut d, &mut confirm, &mut open),
            "insertFunction" => insert_function(app, ui, &mut d, &mut confirm),
            "find" => find(app, ui, &mut d, find_compact),
            "goTo" => go_to(app, ui, &mut d, &mut confirm),
            "zoom" => zoom(ui, &mut d, &mut confirm, &mut open),
            "fromWeb" => from_web(app, ui, &mut d, &mut confirm),
            "fromDatabase" => from_database(app, ui, &mut d, &mut confirm),
            "sort" => sort(app, ui, &mut d, &mut confirm),
            "sortWarning" => sort_warning(app, ui, &mut d, &mut confirm),
            "nameManager" => name_manager(app, ui, &mut d, &mut open),
            "compareRanges" => compare_ranges(app, ui, &mut d, &mut confirm, &mut open),
            "editLinks" => edit_links(app, ui, &mut d, &mut open),
            "manageRules" => manage_rules(app, ui),
            "insertChart" => insert_chart(app, ui, &mut d, &mut confirm, &mut open),
            "selectData" => select_data(app, ui, &mut d, &mut confirm, &mut open),
            "moveChart" => move_chart(app, ui, &mut d, &mut confirm, &mut open),
            "commandSearch" => command_search(app, ui, &mut d, &mut open),
            "goalSeek" => goal_seek(app, ui, &mut d, &mut confirm),
            "pasteSpecial" => paste_special(app, ui, &mut d, &mut confirm, &mut open),
            "analysisToolPak" => analysis_toolpak(app, ui, &mut d, &mut confirm, &mut open),
            "solver" => solver(ui, &mut d, &mut confirm, &mut open),
            "solverResults" => solver_results(app, ui, &mut d, &mut open),
            "spelling" => spelling(app, ui, &mut d, &mut open),
            "agents" => {
                agent_control(app, ui);
            }
            "about" => about(ui, &mut d),
            "journal" => {
                // What already ran is the raw material for a script: the journal is the record, and a
                // script is its replayable form (Automate > Macros edits it afterwards).
                ui.horizontal(|ui| {
                    ui.label(crate::widgets::tr(ui, "Save these steps as a script:"));
                    let mut name = d.values.get("scriptName").and_then(Json::as_str).unwrap_or("").to_string();
                    if name.is_empty() {
                        name = format!("Script {}", app.session.journal.len());
                    }
                    if ui.add(egui::TextEdit::singleline(&mut name).desired_width(160.0)).changed() {
                        d.values.insert("scriptName".into(), json!(name));
                    }
                    if ui.button(crate::widgets::tr(ui, "Save as script")).clicked() {
                        match app.session.run("automate.scriptFromJournal", json!({"name": name})) {
                            Ok(r) => {
                                let n = r["steps"].as_u64().unwrap_or(0);
                                app.toast =
                                    Some((crate::widgets::tr(ui, "Saved {n} steps as a script").replace("{n}", &n.to_string()), crate::now_ms()));
                            }
                            Err(e) => app.message = Some(("Cella".into(), crate::clean_error(&e))),
                        }
                    }
                });
                ui.separator();
                egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                    for (id, p) in app.session.journal.iter().rev().take(500) {
                        ui.monospace(format!("{id} {p}"));
                    }
                });
            }
            "macros" => macros(app, ui, &mut d),
            "accessibility" => accessibility(app, ui, &mut d),
            "statistics" => statistics_view(ui, &d),
            "errorChecking" => error_checking_view(ui, d.result.as_ref()),
            "evaluateFormula" => evaluate_view(ui, d.result.as_ref()),
            "comments" => comments_view(app, ui),
            "insertPicture" => {
                // A private inbox dies with this dialog; late browser results
                // cannot affect a later picture choice or another workbook.
                let arrived = d.picture_inbox.as_ref().and_then(|inbox| inbox.lock().unwrap_or_else(std::sync::PoisonError::into_inner).pop());
                if let Some((name, bytes)) = arrived {
                    d.picture_inbox = None;
                    if bytes.len() > 16 * 1024 * 1024 {
                        app.message = Some((d.title.clone(), "Choose a PNG or JPEG no larger than 16 MB.".into()));
                    } else {
                        d.values.remove("path");
                        d.values.insert("alt".into(), json!(name));
                        d.values.insert("base64".into(), json!(cella_engine::io::base64_encode(&bytes)));
                    }
                }
                if app.services.pick_picture_async.is_some() {
                    let name = d.values.get("alt").and_then(Json::as_str).unwrap_or("No picture selected");
                    ui.label(crate::widgets::tr(ui, name));
                } else {
                    ui.label(crate::widgets::tr(ui, "Picture file path (PNG or JPEG):"));
                    let mut path = d.values.get("path").and_then(Json::as_str).unwrap_or("").to_string();
                    if ui.text_edit_singleline(&mut path).changed() {
                        d.values.remove("base64");
                        d.values.insert("path".into(), json!(path));
                    }
                }
                if (app.services.pick_picture.is_some() || app.services.pick_picture_async.is_some())
                    && ui.button(crate::widgets::tr(ui, "Browse…")).clicked()
                {
                    if let Some(start) = &app.services.pick_picture_async {
                        let inbox = crate::Inbox::default();
                        start(inbox.clone());
                        d.picture_inbox = Some(inbox);
                    } else if let Some(pick) = &app.services.pick_picture
                        && let Some(path) = pick()
                    {
                        d.values.remove("base64");
                        let alt = std::path::Path::new(&path).file_name().and_then(|name| name.to_str()).unwrap_or("");
                        d.values.insert("alt".into(), json!(alt));
                        d.values.insert("path".into(), json!(path));
                    }
                }
                ui.label(crate::widgets::tr(ui, "Description (optional):"));
                let mut alt = d.values.get("alt").and_then(Json::as_str).unwrap_or("").to_string();
                if ui.text_edit_singleline(&mut alt).changed() {
                    d.values.insert("alt".into(), json!(alt));
                }
                if d.values.get("placement").and_then(Json::as_str) == Some("cell") {
                    ui.label(egui::RichText::new(crate::widgets::tr(ui, "Fits inside the selected cell and moves with its content.")).small());
                }
                ok_cancel(ui, &mut confirm, &mut open);
            }
            "pickList" => {
                let items: Vec<String> = app
                    .session
                    .active()
                    .and_then(|doc| {
                        let sh = doc.wb.active()?;
                        let a = doc.selection.active;
                        let mut seen = std::collections::BTreeSet::new();
                        let mut r = a.row;
                        while r > 0 && !sh.value(cella_engine::core::CellRef::new(r - 1, a.col)).is_empty() {
                            r -= 1;
                            seen.insert(sh.value(cella_engine::core::CellRef::new(r, a.col)).display());
                        }
                        Some(seen.into_iter().collect())
                    })
                    .unwrap_or_default();
                if items.is_empty() {
                    // An empty box under a title says nothing about why it is empty.
                    ui.label(
                        egui::RichText::new(crate::widgets::tr(ui, "There are no values above this cell to pick from."))
                            .color(crate::theme::Tokens::get(ui.ctx()).text_dim),
                    );
                }
                // The values are a list, not a menu: the same row the Alt+Down list on the cell
                // uses, so the two say the same thing the same way. Up/Down walk it, Enter takes
                // the row with the cursor — the list is what the dialog is for, so it opens with
                // the first value under the cursor and the keys act on it straight away.
                let last = items.len().saturating_sub(1);
                let mut at = d.values.get("pick").and_then(Json::as_u64).unwrap_or(0) as usize;
                at = at.min(last);
                if ui.ctx().input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown)) {
                    at = (at + 1).min(last);
                }
                if ui.ctx().input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp)) {
                    at = at.saturating_sub(1);
                }
                d.values.insert("pick".into(), json!(at));
                let enter = ui.ctx().input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
                let width = ui.available_width();
                for (i, it) in items.into_iter().enumerate() {
                    let row = crate::widgets::list_row(ui, &it, None, false, i == at, width);
                    if i == at {
                        row.scroll_to_me(Some(egui::Align::Center));
                    }
                    if row.clicked() || (enter && i == at) {
                        app.run_or_alert("cell.set", json!({"input": it}));
                        open = false;
                    }
                }
            }
            "saveCopy" => {
                let _ = dialog_ime_owns_enter(ui);
                let fmt = d.values.get("format").and_then(Json::as_str).unwrap_or("xlsx").to_string();
                ui.label(crate::widgets::tr(ui, "Save a copy as .{format}").replace("{format}", &fmt));
                let mut path = d.values.get("path").and_then(Json::as_str).unwrap_or("").to_string();
                let field = ui.text_edit_singleline(&mut path);
                // The path is this dialog's first field. Ask for it until focus lands, because the
                // first sizing pass can ignore a focus request; the one-shot guard keeps a later
                // click on another control from being pulled back here.
                if !d.focus_initialized {
                    if field.has_focus() {
                        d.focus_initialized = true;
                    } else {
                        field.request_focus();
                    }
                }
                d.values.insert("path".into(), json!(path.clone()));
                ok_cancel(ui, &mut confirm, &mut open);
                if confirm {
                    // A bare name has no folder: written as typed it would land in the
                    // process's working directory (`/` from the Finder, the install folder on
                    // Windows), never where the user looks. The picker chooses the folder.
                    let pick = app.services.pick_save.as_ref();
                    let target = if path.is_empty() {
                        pick.and_then(|f| f(&format!("Copy.{fmt}")))
                    } else if let Some(f) = pick.filter(|_| std::path::Path::new(&path).is_relative()) {
                        f(&if path.ends_with(&format!(".{fmt}")) { path } else { format!("{path}.{fmt}") })
                    } else {
                        Some(path)
                    };
                    if let Some(t) = target {
                        let id = match fmt.as_str() {
                            "csv" => "file.exportCsv",
                            "html" => "file.exportHtml",
                            _ => "file.saveAs",
                        };
                        app.run_or_alert(id, json!({"path": t}));
                    }
                }
            }
            "saveChanges" => {
                let title = d.values.get("title").and_then(Json::as_str).unwrap_or("");
                let ask = if title.is_empty() {
                    crate::widgets::tr(ui, "Do you want to save the changes you made to {title}?")
                        .replace("{title}", crate::widgets::tr(ui, "this workbook"))
                } else {
                    crate::widgets::tr(ui, "Do you want to save the changes you made to {title}?").replace("{title}", title)
                };
                ui.label(ask);
                // Asked while quitting: once answered, the next unsaved workbook is asked about.
                let quitting = d.values.get("quit").and_then(Json::as_bool) == Some(true);
                // The same right-aligned row as every other dialog's, with Save the primary
                // action: the three buttons used to sit against the left edge in egui's own style.
                let buttons = button_row(ui, &[("Save", true, true), ("Cancel", false, true), ("Don't Save", false, true)]);
                if buttons[2].clicked() {
                    app.run_or_alert("file.close", json!({"force": true}));
                    if quitting {
                        app.continue_quit(ui.ctx());
                    }
                    open = false;
                }
                if buttons[1].clicked() {
                    open = false;
                }
                // File operations must include the cell the user is still editing (as the File > Save menu item already does).
                if buttons[0].clicked() && app.commit_edit(0, 0, false, false) {
                    // Synchronously: the close below depends on the save having happened, and
                    // the deferred save behind the progress bar would leave the workbook dirty
                    // for one more frame -- long enough for the window never to close.
                    if let Err(e) = app.run("file.save", json!({})) {
                        app.alert(e);
                    }
                    if app.session.active().is_some_and(|x| !x.is_dirty()) {
                        app.run_or_alert("file.close", json!({"force": true}));
                        if quitting {
                            app.continue_quit(ui.ctx());
                        }
                    }
                    open = false;
                }
            }
            "start" => {
                ui.heading(crate::widgets::tr(ui, "Start a new workbook"));
                ui.horizontal_wrapped(|ui| {
                    if ui.button(crate::widgets::tr(ui, "Blank workbook")).clicked() {
                        app.run_or_alert("file.new", json!({}));
                        open = false;
                    }
                    for (n, t) in cella_engine::sample::SAMPLES {
                        if ui.button(crate::widgets::tr(ui, t)).clicked() {
                            app.run_or_alert("file.new", json!({"sample": n}));
                            open = false;
                        }
                    }
                });
                ui.separator();
                ui.label(egui::RichText::new(crate::widgets::tr(ui, "Recent")).strong());
                for path in app.ui.recent.clone() {
                    if ui.link(&path).clicked() {
                        app.open_path(&path);
                        open = false;
                    }
                }
                if ui.button(crate::widgets::tr(ui, "Open…")).clicked() {
                    app.open_dialog("open", json!({}));
                    open = false;
                }
            }
            _ => form(ui, &mut d, &mut confirm, &mut open),
        }
    });
    let rendered_dialog_size = dialog_response.as_ref().map(|shown| shown.response.rect.size());
    let drag_started = dialog_response.as_ref().is_some_and(|shown| shown.response.drag_started());
    let dragging = dialog_response.as_ref().is_some_and(|shown| shown.response.dragged());
    let drag_stopped = dialog_response.as_ref().is_some_and(|shown| shown.response.drag_stopped());
    if (drag_started || dragging) && d.drag_origin.is_none() {
        d.drag_origin = previous_dialog_rect.map(|rect| rect.min);
    }
    let drag_moved = drag_stopped
        && d.drag_origin.is_some_and(|origin| dialog_response.as_ref().is_some_and(|shown| (shown.response.rect.min - origin).length() > 0.5));
    if dialog_kind.is_some() {
        if drag_moved {
            d.position_initialized = true;
            d.position_from_preference = true;
        } else if first_show {
            d.position_from_preference = saved_top_left.is_some();
            // A fresh Context has no rendered area size yet; its first frame can only clamp
            // against a size guess. A remembered area can also be stale after a taller result
            // list. Only lock the position once the size used for the clamp matches this render.
            let size_ready = if dialog_size_from_previous {
                rendered_dialog_size.is_some_and(|size| (size - dialog_size).length() <= 1.0)
            } else {
                previous_dialog_size.is_some()
            };
            if size_ready {
                d.position_initialized = true;
            }
        } else if preference_reset {
            d.position_from_preference = false;
        }
    }
    if drag_stopped || !(drag_started || dragging) {
        d.drag_origin = None;
    }
    // Hyperlinks inside dialogs (About ▸ Contributors) open through the host's `open_url`, since
    // the native shell has no browser integration of its own.
    if let Some(open_url) = &app.services.open_url {
        let urls: Vec<String> = ctx.output_mut(|o| {
            let mut urls = vec![];
            o.commands.retain(|c| match c {
                egui::OutputCommand::OpenUrl(u) => {
                    urls.push(u.url.clone());
                    false
                }
                _ => true,
            });
            urls
        });
        for u in urls {
            open_url(&u);
        }
    }
    if format_cells {
        // Escape gives up a focused field first and cancels on the next press; an open popup closes
        // on its own first. The key is consumed here so it never reaches the sheet behind.
        let escape = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
        if escape && !popup_was_open {
            if field_focused_before {
                if let Some(id) = ctx.memory(|m| m.focused()) {
                    ctx.memory_mut(|m| m.surrender_focus(id));
                }
            } else {
                open = false;
            }
        }
    } else if ctx.input(|i| i.key_pressed(Key::Escape)) && !(is_find && find_editor_holds_keyboard(app, ctx)) {
        // Find is modeless: Escape while a cell edit holds the keyboard on the sheet cancels
        // that edit, not Find. (Escape with the grid itself focused never reaches here — the
        // grid keyboard consumes it for its own copy/format-painter cancel; see
        // grid::keyboard.) An edit that merely exists unfocused does not hold Escape hostage:
        // a Find field holding focus commits such an edit on entry (dialogs::find), and if one
        // is somehow left over, Escape still closes Find instead of doing nothing.
        open = false;
    }
    if !win_open {
        open = false;
    }
    if confirm && d.name == "insertPicture" && d.picture_target != app.view_key() {
        app.message = Some((d.title.clone(), "Return to the original worksheet to insert this picture, or cancel and choose another cell.".into()));
        confirm = false;
    }
    // Format Cells' OK writes the drafted style with one command. A single cell whose typed draft
    // is unchanged writes nothing. A change to any non-number field (or an explicit action on
    // another page, which may clear a mixed selection's fields) commits the full draft as before.
    // Otherwise a Number-page choice writes only `num_fmt`, so a mixed selection keeps its fonts
    // and fills; merely opening or browsing a page writes nothing.
    if confirm && d.name == "formatCells" {
        let draft: Option<cella_engine::model::Style> = d.values.get("style").and_then(|v| serde_json::from_value(v.clone()).ok());
        let single_cell = app.session.active().is_some_and(|doc| doc.selection.is_single_cell());
        let mut skip = false;
        let mut number_patch = None;
        if let (Some(draft), Some(original)) = (draft.as_ref(), d.format_original_style.as_ref()) {
            let unchanged = draft == original;
            let mut without_number = draft.clone();
            without_number.num_fmt = original.num_fmt.clone();
            let other_changed = without_number != *original;
            if single_cell && unchanged {
                skip = true;
            } else if other_changed || d.format_other_touched {
                // The full draft, as other pages have always committed (including their clears).
            } else if d.format_number_touched {
                number_patch = Some(json!({"style": {"num_fmt": draft.num_fmt.as_str()}}));
            } else {
                skip = true;
            }
        }
        if !skip {
            let params = match number_patch {
                Some(params) => params,
                None => build_params(&d),
            };
            if let Err(e) = app.run("home.formatCells", params) {
                app.message = Some((d.title.clone(), crate::clean_error(&e)));
            }
        }
        open = false;
    }
    if confirm && let Some(cmd) = d.command {
        // The one submit path every surface shares: a pick in progress, a switched
        // worksheet or an invalid list Source refuses here, the inline error
        // (d.list_error) stays under the Source field and the dialog stays open;
        // anything else runs its command exactly once with the built params.
        match d.submit_params(app) {
            Err(_e) => {}
            Ok(params) => match app.run(cmd, params) {
                Ok(r) => {
                    open = false;
                    // Removing duplicates is silent in the sheet: the rows are simply gone. Say how many,
                    // because "nothing happened" and "nothing to remove" look the same without it.
                    if matches!(cmd, "data.removeDuplicates" | "table.removeDuplicates") {
                        app.toast = Some((duplicates_toast(ctx, &r), crate::now_ms()));
                    }
                    if d.name == "solver" {
                        app.open_dialog("solverResults", r);
                    } else if d.name == "openPassword" {
                        let path = d.values.get("path").and_then(Json::as_str).map(str::to_string);
                        app.after_open(path.as_deref(), &r);
                    }
                }
                // Data Analysis asks before replacing data in its output range.
                Err(e) if d.name == "analysisToolPak" && e.contains(cella_engine::cmd::analysis::OVERWRITE_ERROR) => {
                    d.values.insert("askOverwrite".into(), json!(true));
                }
                // A wrong password: say so, clear the field and stay open for another try.
                Err(e) if d.name == "openPassword" => {
                    d.values.insert("password".into(), json!(""));
                    app.message = Some((d.title.clone(), crate::clean_error(&e)));
                }
                Err(e) => app.message = Some((d.title.clone(), crate::clean_error(&e))),
            },
        }
    } else if confirm {
        open = false;
    }
    // Remember whether the dialog ends this frame on a field: the next Escape gives up that field
    // before it cancels the dialog.
    if format_cells {
        // Outside the data lock: reading focus takes the context lock itself.
        let field_focused = open && ctx.text_edit_focused();
        ctx.data_mut(|data| data.insert_temp(dialog_id.with("field_focus"), field_focused));
    }
    if let Some(child) = app.dialog.as_mut() {
        // The body opened another dialog (Name Manager › New…). It takes over; this one waits
        // behind it and comes back when it closes, as Excel returns to the Name Manager. Go To
        // hands over to Go To Special for good, as in Excel.
        if open && d.name != "goTo" {
            child.back = Some(Box::new(d));
        } else if child.back.is_none() {
            child.back = d.back.take();
        }
        if search && !open {
            command_fit::forget(ctx);
        }
        return;
    }
    if open {
        app.dialog = Some(d);
    } else if let Some(back) = d.back.take() {
        app.dialog = Some(*back);
    } else {
        restore_search_focus(ctx);
    }
    if search && !open {
        command_fit::forget(ctx);
    }
    if let Some(kind) = dialog_kind
        && drag_moved
        && let Some(shown) = dialog_response
    {
        app.ui.remember_dialog_position(kind, ctx.content_rect().min, shown.response.rect.min);
    }
}

/// A dialog's tab strip: words with an accent rule under the current one, the marker the ribbon
/// and the filter menu use. `entries` are (key, label); the key is what the dialog stores.
///
/// The strip draws its own full-width rule at the bottom of its 28 px row, with the active tab's
/// accent segment sitting on it. Every tabbed dialog (Format Cells, Find and Replace, About) gets
/// one underline from here instead of one here plus a `Separator` of its own, so the rule is the
/// same distance below the words and no dialog shows two parallel lines.
pub(super) fn tabs(ui: &mut egui::Ui, current: &mut String, entries: &[(&str, &str)]) {
    tabs_sized(ui, current, entries, 28.0, 8.0);
}

/// The same tab strip at a caller-chosen row height and gap after the rule. Only compact Find
/// uses the tighter metrics; every other tabbed dialog keeps [`tabs`]' 28 px row and 8 px gap.
pub(super) fn tabs_sized(ui: &mut egui::Ui, current: &mut String, entries: &[(&str, &str)], row_height: f32, gap_after: f32) {
    let t = crate::theme::Tokens::get(ui.ctx());
    // Ctrl+Tab and Ctrl+Shift+Tab cycle the tabs. A tabbed dialog is many rows deep and a tab is not
    // where the pointer usually is, so the cycle is the shortcut rather than a walk down the tab
    // order; it is taken before any field is drawn, so the field's own Tab never sees it.
    // The shift case is asked first: `consume_key` matches Ctrl+Shift against Ctrl as well, and
    // the first branch that matches wins.
    let step: isize = ui.ctx().input_mut(|i| {
        if i.consume_key(egui::Modifiers::CTRL | egui::Modifiers::SHIFT, egui::Key::Tab) {
            -1
        } else if i.consume_key(egui::Modifiers::CTRL, egui::Key::Tab) {
            1
        } else {
            0
        }
    });
    let chosen = if step == 0 {
        None
    } else {
        let at = entries.iter().position(|(key, _)| key == current).unwrap_or(0) as isize;
        let n = entries.len() as isize;
        usize::try_from((at + step).rem_euclid(n)).ok()
    };
    let row = ui
        .horizontal(|ui| {
            for (key, label) in entries {
                let active = current == key;
                let galley = ui.painter().layout_no_wrap(label.to_string(), crate::theme::ui_font(13.0), t.text);
                let (r, _) = ui.allocate_exact_size(vec2(galley.size().x + 16.0, row_height), egui::Sense::hover());
                let tab_id = egui::Id::unique(("cella.dialog_tab", *key));
                let resp = ui.interact(r, tab_id, egui::Sense::click());
                if resp.hovered() && !active {
                    ui.painter().rect_filled(r.shrink2(vec2(0.0, 2.0)), 5.0, t.hover);
                }
                let colour = if active { t.text } else { t.text_dim };
                let font = if active { crate::theme::ui_bold(13.0) } else { crate::theme::ui_font(13.0) };
                ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, label, font, colour);
                let info = label.to_string();
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, active, info.clone()));
                if active {
                    // On the rule, not three pixels above it: two lines 11 px apart read as a
                    // stray border between the tabs and their content.
                    ui.painter().rect_filled(
                        egui::Rect::from_center_size(egui::pos2(r.center().x, r.bottom() - 1.0), vec2(galley.size().x + 6.0, 2.0)),
                        1.0,
                        t.accent,
                    );
                }
                if resp.clicked() {
                    // A clicked tab holds the keyboard, which is what makes the arrows work next.
                    resp.request_focus();
                    *current = key.to_string();
                }
            }
        })
        .response
        .rect;
    if let Some(next) = chosen
        && let Some((key, _)) = entries.get(next)
    {
        *current = (*key).to_string();
        // Keep the keyboard on the strip, so the next Tab out of it goes on into the body.
        ui.ctx().memory_mut(|m| m.request_focus(egui::Id::unique(("cella.dialog_tab", *key))));
        ui.ctx().request_repaint();
    }
    let line = egui::Rect::from_min_size(egui::pos2(ui.max_rect().left(), row.bottom() - 1.0), vec2(ui.max_rect().width(), 1.0));
    ui.painter().rect_filled(line, 0.0, t.separator);
    // Same distance from the rule to the first field in every tabbed dialog.
    ui.add_space(gap_after);
}

/// The gap between a form's last control and its OK/Cancel row. Every dialog uses it, so the
/// buttons sit the same distance from the content whether the last row is a field, a check or a
/// note.
pub(super) const BUTTON_GAP: f32 = 12.0;

pub(super) fn ok_cancel(ui: &mut egui::Ui, confirm: &mut bool, open: &mut bool) {
    ok_cancel_enabled(ui, confirm, open, true);
}

/// One dialog button: [`crate::widgets::text_button`], which is the same shape a pane's action
/// uses. Every dialog's buttons come through here, so a row of them never mixes shapes.
pub(crate) fn dialog_button(ui: &mut egui::Ui, label: &str, primary: bool, enabled: bool) -> egui::Response {
    crate::widgets::text_button(ui, label, primary, enabled)
}

/// A dialog's button row: [`BUTTON_GAP`] under the content, the buttons against the right edge in
/// the order they are given (the primary one first, so it sits furthest right). A row as tall as
/// the buttons, because a right-to-left layout straight in the window takes all the height it is
/// offered, which stretched every form dialog to the screen's height.
pub(crate) fn button_row(ui: &mut egui::Ui, buttons: &[(&str, bool, bool)]) -> Vec<egui::Response> {
    ui.add_space(BUTTON_GAP);
    let mut out = Vec::with_capacity(buttons.len());
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            for (n, (label, primary, enabled)) in buttons.iter().enumerate() {
                if n > 0 {
                    ui.add_space(8.0);
                }
                out.push(dialog_button(ui, label, *primary, *enabled));
            }
        });
    });
    out
}

/// A dialog that only reports something: one OK, where every other dialog has its buttons.
pub(super) fn ok_only(ui: &mut egui::Ui, open: &mut bool) {
    if button_row(ui, &[("OK", true, true)])[0].clicked() {
        *open = false;
    }
}

/// Whether an IME composition owns Enter in the current dialog frame. The composing state is
/// kept across frames for the focused widget: a composition can span frames between a Preedit and
/// a Commit, and an Enter arriving while it is still active must not confirm the dialog either.
/// The answer is captured before the body draws its text fields, because a single-line field that
/// sees Enter gives up focus while handling it; the footer reuses that frame's answer.
/// A fresh Enter after the commit or dismissal of the input method is allowed again.
#[allow(deprecated)]
pub(super) fn dialog_ime_owns_enter(ui: &egui::Ui) -> bool {
    let ctx = ui.ctx();
    let frame = ctx.cumulative_frame_nr();
    let frame_key = egui::Id::unique("cella.dialog_ime_frame").with(ctx.viewport_id()).with(ui.id());
    if let Some((stamp, busy)) = ctx.data(|d| d.get_temp::<(u64, bool)>(frame_key))
        && stamp == frame
    {
        return busy;
    }
    let key = egui::Id::unique("cella.dialog_ime_composition").with(ctx.viewport_id()).with(ui.id());
    let focused = ctx.memory(|m| m.focused());
    let mut active = ctx.data(|d| d.get_temp::<(Option<egui::Id>, bool)>(key)).is_some_and(|(id, active)| id == focused && active);
    let mut saw_ime = false;
    ctx.input(|i| {
        for event in &i.events {
            if let egui::Event::Ime(ime) = event {
                saw_ime = true;
                match ime {
                    egui::ImeEvent::Preedit { text, .. } => active = !text.is_empty(),
                    egui::ImeEvent::Commit(_) => active = false,
                    egui::ImeEvent::Enabled | egui::ImeEvent::Disabled => active = false,
                    _ => {}
                }
            }
        }
    });
    let busy = saw_ime || active;
    if busy {
        // Enter belongs to the input method while it is composing (or committing). Remove it before
        // the field can treat it as "finish my text" or the footer can read it as OK.
        ctx.input_mut(|i| {
            i.events.retain(|event| !matches!(event, egui::Event::Key { key: egui::Key::Enter, pressed: true, .. }));
        });
    }
    ctx.data_mut(|d| {
        d.insert_temp(key, (focused, active));
        d.insert_temp(frame_key, (frame, busy));
    });
    busy
}

/// `ok_cancel` with the accent button greyed out while the dialog's input is incomplete (Compare
/// Ranges needs both ranges before it can run).
pub(super) fn ok_cancel_enabled(ui: &mut egui::Ui, confirm: &mut bool, open: &mut bool, enabled: bool) {
    let buttons = button_row(ui, &[("OK", true, enabled), ("Cancel", false, true)]);
    let cancel_takes_enter = buttons[1].has_focus() || buttons[1].clicked();
    let ime_owns_enter = dialog_ime_owns_enter(ui);
    let enter_confirms = ui.input(|i| i.key_pressed(Key::Enter)) && !cancel_takes_enter && !ime_owns_enter;
    if enabled && (buttons[0].clicked() || enter_confirms) {
        *confirm = true;
    }
    if buttons[1].clicked() {
        *open = false;
    }
}

pub(super) fn form(ui: &mut egui::Ui, d: &mut Dialog, confirm: &mut bool, open: &mut bool) {
    form_fields(ui, d);
    ok_cancel(ui, confirm, open);
}

/// Gives keyboard focus to the first text or number field the first time a form is drawn. A
/// focused number field is in typing mode with its value selected, so Alt+H, O, W then 12 and
/// Enter sets the width, as in Excel.
/// Keeps asking until the field really has focus: a new window's first frame is an invisible
/// sizing pass where a focus request is ignored.
fn take_first_focus(d: &mut Dialog, r: &egui::Response) {
    if !d.focus_first_field {
        return;
    }
    if !r.has_focus() {
        r.request_focus();
        return;
    }
    // Focus has landed, and the field is now a text box: select its whole value so typing
    // replaces it (the field's own select-on-focus fired before it was a text box).
    let mut state = egui::text_edit::TextEditState::load(&r.ctx, r.id).unwrap_or_default();
    let all = egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(usize::MAX / 2));
    state.cursor.set_char_range(Some(all));
    state.store(&r.ctx, r.id);
    d.focus_first_field = false;
}

/// Draws `add` and then pads the dialog to at least `height` px below the point it started at.
/// Used by the tabbed and rule-driven bodies so a shorter tab or rule leaves the window the same
/// size instead of making it jump when the content changes.
pub(super) fn reserve_height(ui: &mut egui::Ui, height: f32, add: impl FnOnce(&mut egui::Ui)) {
    let top = ui.cursor().top();
    add(ui);
    let used = (ui.min_rect().bottom() - top).max(0.0);
    if used < height {
        ui.allocate_space(vec2(0.0, height - used));
    }
}

/// Draws a dialog's `fields`, editing its values.
pub(super) fn form_fields(ui: &mut egui::Ui, d: &mut Dialog) {
    // Capture IME ownership before the fields handle their events (a single-line field that sees
    // Enter gives up focus while handling it), so the footer still knows this frame was IME-owned.
    let _ = dialog_ime_owns_enter(ui);
    // Field labels, choices and notes are English source strings, translated as they are drawn.
    let lang = crate::i18n::current(ui.ctx());
    let tokens = crate::theme::Tokens::get(ui.ctx());
    // Data Validation's fields are the usual 320 px; in a narrow window that is the whole
    // viewport width, so this dialog alone takes the width actually available.
    let field_w = if d.name == "dataValidation" { 320.0_f32.min(ui.available_width()) } else { 320.0 };
    // One rhythm for every form: 4 px between a label and its field, 10 px from a field to the
    // next label. The row pitch is set by the Grid rather than left to egui's default item
    // spacing, so a five-row form and a twelve-row form breathe alike.
    ui.spacing_mut().item_spacing.y = 4.0;
    // Number fields share a label column and a right edge: sized to the widest label in this
    // dialog, then the same 64 px field. Page Setup's six margins used to start wherever their
    // label ended, so no two of them lined up.
    let label_font = crate::theme::ui_font(13.0);
    let number_label_width = d
        .fields
        .iter()
        .filter_map(|f| match f {
            Field::Number { label, .. } => Some(*label),
            _ => None,
        })
        .map(|label| ui.painter().layout_no_wrap(lang.tr(label).to_string(), label_font.clone(), tokens.text).size().x)
        .fold(0.0_f32, f32::max);
    let number_label = |label: &str, ui: &mut egui::Ui| {
        let used = ui.painter().layout_no_wrap(lang.tr(label).to_string(), label_font.clone(), tokens.text).size().x;
        ui.label(lang.tr(label));
        ui.add_space((number_label_width - used).max(0.0));
    };
    egui::Grid::new("form").num_columns(1).spacing(vec2(8.0, 10.0)).show(ui, |ui| {
        for f in d.fields.clone() {
            match f {
                Field::Text { key, label } => {
                    ui.vertical(|ui| {
                        ui.label(lang.tr(label));
                        let mut s = d
                            .values
                            .get(key)
                            .map(|v| v.as_str().map(str::to_string).unwrap_or_else(|| if v.is_null() { String::new() } else { v.to_string() }))
                            .unwrap_or_default();
                        // Multi-line text keeps egui's own box (a four-row field); a single line is
                        // drawn in the app's frame, the one the ribbon's fields use.
                        let multiline = key == "text";
                        let r = if multiline {
                            ui.add(egui::TextEdit::multiline(&mut s).desired_rows(4).desired_width(320.0))
                        } else {
                            crate::widgets::text_field(ui, ui.make_persistent_id(("form_field", key)), label, &mut s, field_w, false)
                        };
                        if multiline && r.has_focus() {
                            // Enter belongs to the multi-line box (it inserts a newline there);
                            // consume it before the shared OK/Cancel row can read it as a confirm.
                            ui.input_mut(|i| {
                                i.events.retain(|event| !matches!(event, egui::Event::Key { key: egui::Key::Enter, pressed: true, .. }));
                            });
                        }
                        take_first_focus(d, &r);
                        if r.changed() {
                            d.values.insert(key.into(), json!(s));
                        }
                    });
                }
                Field::Password { key, label } => {
                    // Masked as typed (Excel shows dots); "Show password" reveals it on purpose.
                    ui.vertical(|ui| {
                        ui.label(lang.tr(label));
                        let mut s = d.values.get(key).and_then(Json::as_str).unwrap_or_default().to_string();
                        let r = crate::widgets::text_field(ui, ui.make_persistent_id(("form_password", key)), label, &mut s, 320.0, !d.show_password);
                        if r.changed() {
                            d.values.insert(key.into(), json!(s));
                        }
                        ui.checkbox(&mut d.show_password, lang.tr("Show password"));
                    });
                }
                Field::Number { key, label } => {
                    ui.horizontal(|ui| {
                        number_label(label, ui);
                        ui.allocate_ui_with_layout(
                            vec2(64.0, ui.spacing().interact_size.y),
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                let mut n = d.values.get(key).and_then(Json::as_f64).unwrap_or(0.0);
                                // Typed values count straight away: otherwise Enter or OK in the same frame
                                // confirms the old value, because a number field only commits when it loses focus.
                                let r = ui.add(egui::DragValue::new(&mut n).speed(0.5).update_while_editing(true));
                                // A spin button is named for the field it sets: the label beside it is
                                // a separate node.
                                let name = lang.tr(label).trim_end_matches([':', '：']).to_string();
                                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::SpinButton, r.enabled(), name.clone()));
                                take_first_focus(d, &r);
                                if r.changed() {
                                    d.values.insert(key.into(), json!(n));
                                }
                            },
                        );
                    });
                }
                Field::Choice { key, label, options } => {
                    ui.vertical(|ui| {
                        ui.label(egui::RichText::new(lang.tr(label)).strong());
                        let cur = d.values.get(key).and_then(Json::as_str).unwrap_or("").to_string();
                        if d.name == "dataValidation" {
                            let selected = options.iter().find(|(val, _)| *val == cur).map(|(_, text)| lang.tr(text)).unwrap_or("");
                            // The form's field width (320 px, less in a narrow window); a combo
                            // 20 px narrower broke the right edge of every Data Validation form.
                            egui::ComboBox::from_id_salt(("dataValidation", key)).selected_text(selected).width(field_w).show_ui(ui, |ui| {
                                for (val, text) in options {
                                    if ui.selectable_label(cur == val, lang.tr(text)).clicked() {
                                        d.set_value(key, json!(val));
                                    }
                                }
                            });
                        } else {
                            for (val, text) in options {
                                if ui.radio(cur == val, lang.tr(text)).clicked() {
                                    d.set_value(key, json!(val));
                                }
                            }
                        }
                    });
                }
                Field::Check { key, label } => {
                    let mut b = d.values.get(key).and_then(Json::as_bool).unwrap_or(false);
                    if ui.checkbox(&mut b, lang.tr(label)).changed() {
                        d.values.insert(key.into(), json!(b));
                    }
                }
                Field::ColumnCheck { key, label } => {
                    // The label is the column's own header text, so it is shown, not translated.
                    let mut b = d.values.get(key.as_str()).and_then(Json::as_bool).unwrap_or(true);
                    if ui.checkbox(&mut b, label.clone()).changed() {
                        d.values.insert(key.clone(), json!(b));
                    }
                }
                Field::Note(t) => {
                    // A note can carry user data (a URL, a file or sheet name); `tr` reads a `|` as a
                    // context separator, so such a note is shown as it is.
                    let text = if t.contains('|') { t.as_str() } else { lang.tr(&t) };
                    ui.label(egui::RichText::new(text).small());
                }
            }
            ui.end_row();
        }
    });
}

/// Fingerprint of the exact params a duplicate check ran on, so editing the range, the header
/// switch or the ticked columns afterwards is seen as a different question.
pub(crate) fn duplicates_fingerprint(params: &Json) -> String {
    params.to_string()
}

/// The stored check result, only while it still describes what is on screen: same params, and
/// the same document, worksheet and workbook revision it ran on. Switching sheets is a view
/// change that moves no revision, so the worksheet name is part of the lock: a check made on
/// one sheet can never arm a removal on another. A stale result is no result.
fn dup_stored_check(d: &Dialog, fingerprint: &str, identity: &(u64, String, u64)) -> Option<Json> {
    if d.values.get("__dupCheckFor").and_then(Json::as_str) != Some(fingerprint) {
        return None;
    }
    if d.values.get("__dupCheckDoc").and_then(Json::as_u64) != Some(identity.0) {
        return None;
    }
    if d.values.get("__dupCheckSheet").and_then(Json::as_str) != Some(identity.1.as_str()) {
        return None;
    }
    if d.values.get("__dupCheckRev").and_then(Json::as_u64) != Some(identity.2) {
        return None;
    }
    d.values.get("__dupCheck").cloned()
}

/// Whether removal is armed: the user pressed Remove duplicates after a fresh check (same
/// params, document, worksheet and revision) found duplicates, and nothing has changed since.
pub(crate) fn dup_delete_armed(d: &Dialog, fingerprint: &str, identity: &(u64, String, u64)) -> bool {
    d.values.get("__dupArm").and_then(Json::as_bool) == Some(true)
        && dup_stored_check(d, fingerprint, identity).is_some_and(|r| r["duplicates"].as_u64().unwrap_or(0) > 0)
}

/// Drops everything a check stored, including the arm. Called the moment the stored check
/// stops matching the screen, so a later switch back finds nothing to reuse.
fn dup_clear_stored(d: &mut Dialog) {
    d.values.remove("__dupCheck");
    d.values.remove("__dupCheckFor");
    d.values.remove("__dupCheckDoc");
    d.values.remove("__dupCheckSheet");
    d.values.remove("__dupCheckRev");
    d.values.remove("__dupArm");
}

/// "A4, A5…" — the first `shown` duplicate rows of a check result, with an ellipsis when more
/// rows exist than are named here.
fn dup_rows_text(result: &Json, shown: usize) -> String {
    let rows: Vec<&str> = result["rows"].as_array().map(|a| a.iter().filter_map(Json::as_str).collect()).unwrap_or_default();
    let mut text = rows.iter().take(shown).copied().collect::<Vec<_>>().join(", ");
    if rows.len() > shown || result["truncated"].as_bool() == Some(true) {
        text.push('…');
    }
    text
}

/// The Remove Duplicates body: the form, with its column list rebuilt whenever the area or the
/// header switch changes. The ticks carry over by column letter, so widening or narrowing the range
/// keeps what the user already picked. Checking is the primary action and changes nothing;
/// removal is a separate button that a fresh check enables and a second press confirms.
fn remove_duplicates_form(app: &mut SheetApp, ui: &mut egui::Ui, d: &mut Dialog, confirm: &mut bool, open: &mut bool) {
    let range = d.values.get("range").and_then(Json::as_str).unwrap_or("").trim().to_string();
    let header = d.values.get("header").and_then(Json::as_bool).unwrap_or(true);
    let key = crate::dialogs::columns_key(&range, header);
    if d.values.get("__columnsFor").and_then(Json::as_str) != Some(key.as_str()) {
        let before: std::collections::HashMap<String, bool> = d
            .values
            .iter()
            .filter_map(|(k, v)| k.strip_prefix("col_").map(|letter| (format!("col_{letter}"), v.as_bool().unwrap_or(true))))
            .collect();
        d.fields = crate::dialogs::remove_duplicates_fields(app, &range, header);
        d.values.retain(|k, _| !k.starts_with("col_"));
        for f in &d.fields {
            if let crate::dialogs::Field::ColumnCheck { key, .. } = f {
                let ticked = before.get(key).copied().unwrap_or(true);
                d.values.insert(key.clone(), json!(ticked));
            }
        }
        d.values.insert("__columnsFor".into(), json!(key));
    }
    form_fields(ui, d);
    // The command compares at least one column: with every tick gone there is nothing to press.
    let any = d.values.iter().any(|(k, v)| k.starts_with("col_") && v.as_bool() == Some(true));
    // A check result belongs to the exact params and the exact document, worksheet and
    // workbook revision it ran on. Editing the range, the header switch or the ticks —
    // changing the data behind the dialog — or merely switching sheets voids it at once
    // (and clears it, so switching back cannot revive it), so a stale count can never
    // delete rows it did not describe.
    let params = build_params(d);
    let fingerprint = duplicates_fingerprint(&params);
    let identity = crate::dialogs::current_validation_identity(app).unwrap_or_default();
    let stored = dup_stored_check(d, &fingerprint, &identity);
    let armed = dup_delete_armed(d, &fingerprint, &identity);
    if stored.is_none() {
        dup_clear_stored(d);
        d.command = Some("data.checkDuplicates");
    }
    let tokens = crate::theme::Tokens::get(ui.ctx());
    match &stored {
        None => {
            ui.label(egui::RichText::new(crate::widgets::tr(ui, "Checking changes nothing — press Check duplicates first.")).color(tokens.text_dim));
        }
        Some(result) => {
            let n = result["duplicates"].as_u64().unwrap_or(0);
            let checked_range = result["range"].as_str().unwrap_or("");
            if n == 0 {
                ui.label(crate::widgets::tr(ui, "No duplicate rows found in {range}.").replace("{range}", checked_range));
            } else {
                ui.label(
                    crate::widgets::tr(ui, "{n} duplicate rows found in {range}.").replace("{n}", &n.to_string()).replace("{range}", checked_range),
                );
                let rows = dup_rows_text(result, 20);
                if !rows.is_empty() {
                    ui.label(egui::RichText::new(crate::widgets::tr(ui, "Duplicate rows: {rows}").replace("{rows}", &rows)).color(tokens.text_dim));
                }
            }
        }
    }
    if armed {
        let n = stored.as_ref().and_then(|r| r["duplicates"].as_u64()).unwrap_or(0);
        ui.label(
            egui::RichText::new(
                crate::widgets::tr(ui, "Remove {n} duplicate rows now? Kept rows move up; Undo can restore them.").replace("{n}", &n.to_string()),
            )
            .color(tokens.text),
        );
    }
    // Footer: checking is the primary, safe action. Removal is a separate button, enabled
    // only by a fresh check that found duplicates; pressing it arms the confirm primary.
    let n_stored = stored.as_ref().and_then(|r| r["duplicates"].as_u64()).unwrap_or(0);
    let can_remove = stored.is_some() && n_stored > 0;
    let confirm_label = crate::widgets::tr(ui, "Confirm removal of {n}").replace("{n}", &n_stored.to_string());
    let buttons = if armed {
        button_row(ui, &[(&confirm_label, true, true), ("Check duplicates", false, any), ("Cancel", false, true)])
    } else {
        button_row(ui, &[("Check duplicates", true, any), ("Remove duplicates", false, can_remove), ("Cancel", false, true)])
    };
    // Enter rechecks, never confirms removal. A focused Cancel keeps its Enter and an IME
    // composition owns Enter while composing, as in ok_cancel_enabled.
    let cancel_takes_enter = buttons[2].has_focus() || buttons[2].clicked();
    let ime_owns_enter = dialog_ime_owns_enter(ui);
    let enter_checks = !armed && any && !cancel_takes_enter && !ime_owns_enter && ui.input(|i| i.key_pressed(Key::Enter));
    let check_clicked = (if armed { buttons[1].clicked() } else { buttons[0].clicked() }) || enter_checks;
    if check_clicked {
        d.values.remove("__dupArm");
        d.command = Some("data.checkDuplicates");
        match app.run("data.checkDuplicates", params) {
            Ok(result) => {
                d.values.insert("__dupArm".into(), json!(false));
                d.values.insert("__dupCheckFor".into(), json!(fingerprint));
                d.values.insert("__dupCheckDoc".into(), json!(identity.0));
                d.values.insert("__dupCheckSheet".into(), json!(identity.1));
                d.values.insert("__dupCheckRev".into(), json!(identity.2));
                d.values.insert("__dupCheck".into(), result);
            }
            Err(e) => app.message = Some((d.title.clone(), crate::clean_error(&e))),
        }
    } else if !armed && buttons[1].clicked() && can_remove {
        d.values.insert("__dupArm".into(), json!(true));
    } else if armed && buttons[0].clicked() {
        // Re-verify at the press itself against the live document, worksheet, revision
        // and params — not only as this frame drew the buttons. Anything that moved
        // since the check disarms here and nothing is submitted.
        let fresh = duplicates_fingerprint(&build_params(d));
        let fresh_identity = crate::dialogs::current_validation_identity(app).unwrap_or_default();
        if dup_delete_armed(d, &fresh, &fresh_identity) {
            // The one path that runs the deletion: an explicit press on the armed
            // confirm, through the shared submit below (which toasts how many rows went).
            d.command = Some("data.removeDuplicates");
            *confirm = true;
        } else {
            dup_clear_stored(d);
            d.command = Some("data.checkDuplicates");
        }
    }
    if buttons[2].clicked() {
        *open = false;
    }
}

/// "Removed 4 duplicate rows, kept 5" — the sentence a sheet with no message cannot say.
pub(crate) fn duplicates_toast(ctx: &egui::Context, r: &Json) -> String {
    let lang = crate::i18n::current(ctx);
    let removed = r["removed"].as_u64().unwrap_or(0);
    let kept = r["remaining"].as_u64().unwrap_or(0);
    if removed == 0 {
        return lang.tr("No duplicate rows found").to_string();
    }
    lang.tr("Removed {removed} duplicate rows, kept {kept}").replace("{removed}", &removed.to_string()).replace("{kept}", &kept.to_string())
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_title_address_names_the_sheet_and_the_selection() {
        let mut s = cella_engine::Session::new();
        s.new_workbook();
        s.execute("sheet.rename", json!({"name": "Sales"})).unwrap();
        s.execute("selection.set", json!({"cell": "C5"})).unwrap();
        assert_eq!(selection_address(&s), "Sales!C5");
        s.execute("selection.set", json!({"range": "C5:G11"})).unwrap();
        assert_eq!(selection_address(&s), "Sales!C5:G11");
        s.execute("home.mergeCells", json!({"range": "C5:D6"})).unwrap();
        s.execute("selection.set", json!({"cell": "C5"})).unwrap();
        assert_eq!(selection_address(&s), "Sales!C5:D6");
    }

    #[test]
    fn a_long_title_address_is_shortened_with_an_ellipsis() {
        let measure = |s: &str| s.chars().count() as f32 * 8.0;
        assert_eq!(fit_text("Sales!C5:G11", 200.0, measure), "Sales!C5:G11");
        let long = "Quarterly Sales Dashboard With A Very Long Worksheet Name!C5:G11";
        let shown = fit_text(long, 120.0, measure);
        assert!(shown.ends_with('…'), "the shown address ends in an ellipsis: {shown:?}");
        assert!(measure(&shown) <= 120.0, "the shown address fits its room: {shown:?}");
        assert!(shown.chars().count() < long.chars().count(), "the address was shortened");
        assert_eq!(fit_text("abc", 4.0, measure), "", "no ellipsis fits in less than its width");
    }

    #[test]
    fn duplicates_delete_needs_a_fresh_check_and_an_explicit_arm_dupes7291() {
        // Removal stays disarmed until every part of the lock lines up: a check on these
        // exact params, in this document, on this worksheet, at this workbook revision
        // found duplicates, and the user then armed it.
        let params = json!({"range": "A1:B5", "header": true, "columns": ["A"]});
        let fingerprint = duplicates_fingerprint(&params);
        let here = (11, "Sheet1".to_string(), 7);
        let mut d = Dialog::form("removeDuplicates", "Remove Duplicates", "data.checkDuplicates", vec![], json!({"range": "A1:B5"}));
        assert!(!dup_delete_armed(&d, &fingerprint, &here), "no check yet");
        d.values.insert("__dupCheck".into(), json!({"duplicates": 2, "remaining": 3, "rows": ["A4", "A5"], "truncated": false}));
        d.values.insert("__dupCheckFor".into(), json!(fingerprint.clone()));
        d.values.insert("__dupCheckDoc".into(), json!(11));
        d.values.insert("__dupCheckSheet".into(), json!("Sheet1"));
        d.values.insert("__dupCheckRev".into(), json!(7));
        assert!(!dup_delete_armed(&d, &fingerprint, &here), "checked, but removal not armed");
        d.values.insert("__dupArm".into(), json!(true));
        assert!(dup_delete_armed(&d, &fingerprint, &here));
        // Editing the range/header/columns changes the fingerprint; editing the data
        // behind the dialog moves the revision. Either voids the old check and the arm.
        let edited = duplicates_fingerprint(&json!({"range": "A1:B9", "header": true, "columns": ["A"]}));
        assert!(!dup_delete_armed(&d, &edited, &here), "params changed after the check");
        assert!(!dup_delete_armed(&d, &fingerprint, &(11, "Sheet1".to_string(), 8)), "data changed after the check");
        assert!(!dup_delete_armed(&d, &fingerprint, &(12, "Sheet1".to_string(), 7)), "another document");
        // audit-data §3: switching sheets is view-only and moves no revision, so the
        // worksheet name itself is part of the lock — Sheet1's count must not arm Sheet2.
        let other_sheet = (11, "Sheet2".to_string(), 7);
        assert!(!dup_delete_armed(&d, &fingerprint, &other_sheet), "checked on Sheet1, armed on Sheet2");
        assert!(dup_stored_check(&d, &fingerprint, &other_sheet).is_none());
        // Switching away voids the stored check (the form clears it on sight), so switching
        // back cannot resurrect the old confirm.
        dup_clear_stored(&mut d);
        assert!(!dup_delete_armed(&d, &fingerprint, &here), "the old confirm must not survive a switch away and back");
        // A check that found nothing can never arm a removal.
        d.values.insert("__dupCheck".into(), json!({"duplicates": 0, "remaining": 4, "rows": [], "truncated": false}));
        d.values.insert("__dupCheckFor".into(), json!(fingerprint.clone()));
        d.values.insert("__dupCheckDoc".into(), json!(11));
        d.values.insert("__dupCheckSheet".into(), json!("Sheet1"));
        d.values.insert("__dupCheckRev".into(), json!(7));
        d.values.insert("__dupArm".into(), json!(true));
        assert!(!dup_delete_armed(&d, &fingerprint, &here));
        // The positions line names the duplicate rows and says when more exist than shown.
        assert_eq!(dup_rows_text(&json!({"rows": ["A4", "A5", "A9"], "truncated": false}), 2), "A4, A5…");
        assert_eq!(dup_rows_text(&json!({"rows": ["A4"], "truncated": true}), 20), "A4…");
        assert_eq!(dup_rows_text(&json!({"rows": ["A4"], "truncated": false}), 20), "A4");
    }
}
