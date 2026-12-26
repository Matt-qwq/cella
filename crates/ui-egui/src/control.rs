//! Programmatic control of the running app (agents, tests, MCP).
//!
//! Methods (JSON lines over the host's transport, see `docs/control-protocol.md`):
//! - `engine.execute {command, params}` — run any engine or UI command
//! - `engine.commands {search?}` — every command with enablement and params docs
//! - `document.inspect`, `sheet.read {range?}`, `cell.get {cell?}` — read state
//! - `ui.inspect` — UI state (ribbon tab, editor, dialog, grid geometry, perf)
//! - `ui.widgets {filter?}` — previous pass's widgets (id, role, label, enabled, rect, viewport,
//!   layer); read-only, so a client can aim a real `ui.click` by label. See `widget_list`.
//! - `ui.click {x, y, button?, count?, shift?, cmd?, alt?}`, `ui.drag {x, y, toX, toY}`,
//!   `ui.move {x, y}` — real pointer input in window points
//! - `ui.cell.click {cell}`, `ui.cell.drag {from, to}` — pointer input on a cell's centre, or on the centre of its visible part when the centre is out of view (refused when no part of the cell is visible; never scrolls)
//! - `ui.key {key, shift?, cmd?, alt?, ctrl?}`, `ui.text {text}` — keyboard input
//! - `ui.ribbon {tab}`, `ui.dialog {name}`, `ui.dialog.set {field, value}`,
//!   `ui.dialog.confirm`, `ui.dialog.cancel`, `ui.message.dismiss`
//! - `ui.edit.begin {text?}`, `ui.edit.commit {move?}`, `ui.edit.cancel`
//! - `ui.screenshot {path?}` — PNG of the app's own window, the one `ui.inspect` marks
//!   `mainWindow` (base64 when no path): a document may have several windows, and the control
//!   channel drives and captures this one
//! - `ui.resize {width, height}`, `ui.set {dark?, formulaBar?, ribbonCollapsed?}`
//! - `app.open {path, password?}`, `app.save {path?}`, `app.quit`

use std::sync::mpsc::Sender;

use cella_engine::core::CellRef;
use serde_json::{Value as Json, json};

use crate::SheetApp;

pub type ControlResponse = Json;

pub struct ControlRequest {
    pub method: String,
    pub params: Json,
    pub reply: Sender<ControlResponse>,
    /// Who has the request: [`PENDING`], [`TAKEN`] (the app runs it) or [`ABANDONED`] (the sender
    /// gave up waiting, so the app must not run it late: a client told its request timed out had
    /// it applied anyway on the next UI pass, and an agent that retried ran it twice (#1914).
    pub state: std::sync::Arc<std::sync::atomic::AtomicU8>,
}

/// Queued, not yet run.
pub const PENDING: u8 = 0;
/// The app has started it: it will answer.
pub const TAKEN: u8 = 1;
/// Its sender gave up waiting (the reply timeout expired): it is dropped unrun.
pub const ABANDONED: u8 = 2;

impl ControlRequest {
    pub fn new(method: impl Into<String>, params: Json) -> (Self, std::sync::mpsc::Receiver<ControlResponse>) {
        let (tx, rx) = std::sync::mpsc::channel();
        (Self { method: method.into(), params, reply: tx, state: Default::default() }, rx)
    }

    /// Claim the request for running; false when its sender already gave up on it.
    pub fn take(&self) -> bool {
        use std::sync::atomic::Ordering;
        self.state.compare_exchange(PENDING, TAKEN, Ordering::SeqCst, Ordering::SeqCst).is_ok() || self.state.load(Ordering::SeqCst) == TAKEN
    }

    /// Give up on the request; false when the app has already started it (it will answer).
    pub fn abandon(state: &std::sync::atomic::AtomicU8) -> bool {
        use std::sync::atomic::Ordering;
        state.compare_exchange(PENDING, ABANDONED, Ordering::SeqCst, Ordering::SeqCst).is_ok() || state.load(Ordering::SeqCst) == ABANDONED
    }
}

pub enum Outcome {
    Done(Json),
    Screenshot { path: Option<String> },
}

#[derive(Default)]
pub struct Shots {
    token: u64,
    queued: Vec<(u64, f64, u32)>,
    pending: Vec<(u64, Option<String>, Sender<ControlResponse>, f64)>,
    /// Frames the integration has already read, and the token each one answers.
    inbox: std::sync::Arc<std::sync::Mutex<Vec<(u64, std::sync::Arc<egui::ColorImage>)>>>,
}

fn ok(v: Json) -> Outcome {
    Outcome::Done(json!({"ok": true, "result": v}))
}
fn err(e: impl std::fmt::Display) -> Outcome {
    Outcome::Done(json!({"ok": false, "error": e.to_string()}))
}
fn wrap(r: Result<Json, String>) -> Outcome {
    match r {
        Ok(v) => ok(v),
        Err(e) => err(e),
    }
}

/// Command ids the control channel refuses when their dialog-only parameter is missing, instead
/// of letting `app.run` queue a UI dialog and the GUI open it. Mirrors `Session::execute_headless`:
/// a programmatic call (engine.execute, command, a direct command alias) has no one to answer a
/// dialog. `clear` on validation is a real edit and stays allowed without a type; `ui.menu.invoke`
/// is the menu path and is not checked here (it keeps opening the dialog).
fn refuse_dialog_only_control(id: &str, params: &Json) -> Result<(), String> {
    match id {
        "data.dropdownList" => {
            let source = params.get("source").and_then(Json::as_str).map(str::trim).filter(|s| !s.is_empty());
            if source.is_none() {
                return Err("missing `source`: programmatic calls never open dialogs".into());
            }
        }
        "data.validation" => {
            let clearing = params.get("clear").and_then(Json::as_bool).unwrap_or(false);
            let kind = params.get("type").and_then(Json::as_str).map(str::trim).filter(|s| !s.is_empty());
            if !clearing && kind.is_none() {
                return Err("missing `type`: programmatic calls never open dialogs".into());
            }
        }
        _ => {}
    }
    Ok(())
}

/// Runs a command for an agent. Commands that move the selection scroll the active cell into
/// view, as the Go To dialog, the Name Box and the arrow keys do. `programmatic` marks the
/// control entry points (engine.execute / command / direct command alias); `ui.menu.invoke` is
/// the menu path and keeps its dialog behaviour.
fn run(app: &mut SheetApp, id: &str, params: Json, programmatic: bool) -> Result<Json, String> {
    if programmatic {
        refuse_dialog_only_control(id, &params)?;
    }
    // Programmatic calls never open dialogs: the Sort Warning ask the interface adds to a
    // sort is forced off here (present-but-false, so the interface does not add it back),
    // and the sort runs on exactly the range/selection the caller named. `ui.menu.invoke`
    // keeps the ask, like every other dialog behaviour on that path.
    let params = if programmatic && matches!(id, "data.sortAscending" | "data.sortDescending" | "data.sort") {
        let mut p = params;
        if let Some(obj) = p.as_object_mut() {
            obj.insert("warnPartial".into(), json!(false));
        }
        p
    } else {
        params
    };
    let r = app.run(id, params);
    if r.is_ok() && matches!(id, "edit.goTo" | "edit.goToSpecial" | "selection.set" | "selection.move") {
        app.grid.ensure_visible = true;
    }
    r
}

pub fn inspect(app: &SheetApp, ctx: &egui::Context) -> Json {
    let r = ctx.content_rect();
    let v = app.view();
    json!({
        "ui": serde_json::to_value(&app.ui).unwrap_or_default(),
        "focus_crosshair": app.focus_crosshair,
        "window": [r.width(), r.height()],
        "grid": app.grid.cells_rect.map(|c| json!([c.left(), c.top(), c.width(), c.height()])),
        "scroll": [v.scroll.x, v.scroll.y],
        "editor": app.editor.as_ref().map(|e| json!({"cell": e.cell.a1(), "text": e.text, "formulaBar": e.from_formula_bar, "point": e.can_point()})),
        "dialog": app.dialog.as_ref().map(|d| json!({"name": d.name, "title": d.title, "values": d.values, "tab": d.tab})),
        "backstage": app.backstage.as_ref().map(|b| b.page.id()),
        "message": app.message.as_ref().map(|(t, m)| json!({"title": t, "text": m})),
        "selectedChart": app.selected_chart,
        "mode": format!("{:?}", app.session.mode),
        "documents": app.session.documents().iter().map(|d| json!({"title": d.display_title(), "dirty": d.is_dirty()})).collect::<Vec<_>>(),
        "activeDocument": app.session.active_index(),
        // Windows are views onto a document: one workbook can be shown in several (`view.newWindow`).
        "windows": app
            .session
            .windows()
            .iter()
            .map(|(doc, w)| {
                json!({
                    "window": w.id.0,
                    "title": app.window_label(w.id),
                    "document": doc,
                    "active": app.session.active_window() == Some(w.id),
                    "hidden": w.hidden,
                })
            })
            .collect::<Vec<_>>(),
        "activeWindow": app.session.active_window().map(|w| w.0),
        "mainWindow": app.window_root.map(|w| w.0),
        "perf": {"frameMs": app.perf.frame_ms, "gridMs": app.perf.grid_ms, "fps": app.perf.fps},
    })
}

/// Most widgets one `ui.widgets` reply returns. Every match is still counted in `total`.
const MAX_WIDGETS_RETURNED: usize = 2_000;
/// Longest filter needle used for matching, in characters; longer filters are cut, never fatal.
const MAX_WIDGET_FILTER_CHARS: usize = 256;
/// Longest label copied into a reply, in characters.
const MAX_WIDGET_LABEL_CHARS: usize = 512;

fn truncated_chars(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

/// `ui.widgets`: the interactive widgets of the previous completed pass, so a client can find a
/// control by label and click its centre with a real pointer event (`ui.click`).
///
/// egui 0.38 has no `Context::widgets()`; the previous pass's `WidgetRects` are reachable through
/// the public `Context::viewport`/`viewport_for` (each `ViewportState` exposes `prev_pass`), and
/// every layer is enumerated — popup layers (menus, combo-box popups, dialogs drawn as windows in
/// the main viewport) included. Each widget's `WidgetRect` carries its rect (window points: the
/// same space `ui.click` events use, for the root viewport), its layer, its enabled and visible
/// flags and its sense. Role and label come from `WidgetRects::info`, which egui only fills in
/// debug builds (with `show_interactive_widgets`) or for widgets the user just interacted with —
/// in a release build `role`/`label` are therefore `null` for most widgets and `note` says so
/// instead of guessing. A widget with no usable rect keeps its entry with `rect: null` and a
/// `note`, never a silent drop. Separate OS windows are covered by name: the current and root
/// viewports, one viewport per engine window (`crate::window_viewport`), and the SQL window's
/// viewport. A viewport the previous pass never painted (never opened, or embedded by the shell
/// instead of given an OS window) is listed under `viewports` with a `note` and zero widgets;
/// querying it creates an empty egui viewport state, which changes nothing on screen. Rects of
/// non-root viewports are in that window's own points — `ui.click` drives the root window only.
fn widget_list(app: &SheetApp, ctx: &egui::Context, filter: Option<&str>) -> Json {
    let needle = filter.map(|f| truncated_chars(f, MAX_WIDGET_FILTER_CHARS).to_lowercase());
    let matches = |label: Option<&str>, id: &str| -> bool {
        let Some(q) = &needle else { return true };
        label.is_some_and(|l| truncated_chars(l, MAX_WIDGET_LABEL_CHARS).to_lowercase().contains(q.as_str()))
            || id.to_lowercase().contains(q.as_str())
    };
    let mut viewport_ids = vec![ctx.viewport_id(), egui::ViewportId::ROOT];
    for (_, w) in app.session.windows() {
        viewport_ids.push(crate::window_viewport(w.id));
    }
    viewport_ids.push(crate::dialogs::sql_window::sql_viewport_id());
    let mut seen_viewports = std::collections::HashSet::new();
    viewport_ids.retain(|v| seen_viewports.insert(*v));

    let mut out: Vec<Json> = Vec::new();
    let mut total = 0usize;
    let mut viewport_reports = Vec::new();
    for vp in &viewport_ids {
        let vp_name = format!("{vp:?}");
        let rows = ctx.viewport_for(*vp, |state| {
            let mut rows = Vec::new();
            let mut seen_ids = std::collections::HashSet::new();
            for pass_widgets in [&state.prev_pass.widgets, &state.this_pass.widgets] {
                let mut layers: Vec<_> = pass_widgets.layers().collect();
                layers.sort_by_key(|(layer_id, _)| format!("{layer_id:?}"));
                for (layer_id, rects) in layers {
                    for w in rects {
                        if !seen_ids.insert(w.id) {
                            continue;
                        }
                        let info = pass_widgets.info(w.id);
                        // Containers (every `Ui`) register a rect too; a control is what senses
                        // interaction, plus label-only widgets egui recorded info for.
                        if !w.sense.interactive() && info.is_none() {
                            continue;
                        }
                        let rect = if w.rect.is_finite() && w.rect.is_positive() {
                            Some(json!([w.rect.left(), w.rect.top(), w.rect.width(), w.rect.height()]))
                        } else {
                            None
                        };
                        let role = info.and_then(|i| match egui::role_description(i.role).as_str() {
                            "" => None,
                            name => Some(name.to_string()),
                        });
                        let note = if rect.is_none() {
                            Some("no usable rect in the previous completed pass")
                        } else if !w.visible {
                            Some("recorded as not visible in the previous completed pass")
                        } else if info.is_none() {
                            Some("egui recorded no role/label for this widget (release builds keep WidgetInfo only for interacted widgets)")
                        } else {
                            None
                        };
                        rows.push(json!({
                            "id": w.id.value().to_string(),
                            "role": role,
                            "label": info.and_then(|i| i.label.as_ref()).map(|l| truncated_chars(l, MAX_WIDGET_LABEL_CHARS)),
                            "enabled": w.enabled,
                            "rect": rect,
                            "viewport": vp_name.as_str(),
                            "layer": format!("{layer_id:?}"),
                            "note": note,
                        }));
                    }
                }
            }
            rows
        });
        let recorded = rows.len();
        let matched: Vec<Json> = rows
            .into_iter()
            .filter(|r| {
                let label = r.get("label").and_then(Json::as_str);
                let id = r.get("id").and_then(Json::as_str).unwrap_or("");
                matches(label, id)
            })
            .collect();
        let vp_matched = matched.len();
        total = total.saturating_add(vp_matched);
        for row in matched {
            if out.len() < MAX_WIDGETS_RETURNED {
                out.push(row);
            }
        }
        viewport_reports.push(json!({
            "id": vp_name.as_str(),
            "widgets": vp_matched,
            "note": if recorded == 0 {
                Some("no widgets recorded for this viewport in the previous completed pass (never shown, or embedded by the shell instead of given its own OS window)")
            } else {
                None
            },
        }));
    }
    let returned = out.len();
    json!({
        "widgets": out,
        "returned": returned,
        "total": total,
        "limit": MAX_WIDGETS_RETURNED,
        "truncated": total > returned,
        "viewports": viewport_reports,
    })
}

fn key_from(name: &str) -> Option<egui::Key> {
    egui::Key::from_name(name).or(match name.to_ascii_lowercase().as_str() {
        "enter" | "return" => Some(egui::Key::Enter),
        "esc" | "escape" => Some(egui::Key::Escape),
        "delete" | "del" => Some(egui::Key::Delete),
        "backspace" => Some(egui::Key::Backspace),
        "left" => Some(egui::Key::ArrowLeft),
        "right" => Some(egui::Key::ArrowRight),
        "up" => Some(egui::Key::ArrowUp),
        "down" => Some(egui::Key::ArrowDown),
        "space" => Some(egui::Key::Space),
        "tab" => Some(egui::Key::Tab),
        "pageup" => Some(egui::Key::PageUp),
        "pagedown" => Some(egui::Key::PageDown),
        "home" => Some(egui::Key::Home),
        "end" => Some(egui::Key::End),
        "menu" => Some(egui::Key::Menu),
        "f2" => Some(egui::Key::F2),
        "f4" => Some(egui::Key::F4),
        "f9" => Some(egui::Key::F9),
        _ => None,
    })
}

fn modifiers(p: &Json) -> egui::Modifiers {
    let b = |n: &str| p.get(n).and_then(Json::as_bool).unwrap_or(false);
    egui::Modifiers {
        alt: b("alt"),
        ctrl: b("ctrl"),
        shift: b("shift"),
        mac_cmd: b("cmd") && cfg!(target_os = "macos"),
        command: b("cmd") || (b("ctrl") && !cfg!(target_os = "macos")),
    }
}

/// The pointer point a `ui.cell.click`/`ui.cell.drag` endpoint lands on: the centre of
/// the part of the cell that is actually visible. A cell straddling the viewport edge
/// (its centre below the grid's bottom at 640x420@200%, say) is clicked on its visible
/// sliver — the same point a real mouse click selects it from — instead of on its
/// geometric centre outside the grid, where the grid's own hit test ignores the click
/// (and the point can land on the sheet bar or scrollbar instead). No scrolling is
/// triggered to make the cell visible; a cell with no visible part is refused. The
/// grid's pixel hit test itself is unchanged.
fn cell_click_point(app: &SheetApp, c: CellRef) -> Result<egui::Pos2, &'static str> {
    let d = app.session.active().ok_or("no grid yet")?;
    let sh = d.wb.active().ok_or("no grid yet")?;
    let rect = app.grid.rect.ok_or("no grid yet")?;
    let geo = crate::grid::Geo::new(sh, rect, app.view().scroll);
    let visible = geo.screen_cell_rect(sh, c).intersect(geo.cells);
    if !visible.is_finite() || visible.width() <= 0.0 || visible.height() <= 0.0 {
        return Err("cell is not visible");
    }
    Ok(visible.center())
}

/// Most synthetic pointer events a control client may keep queued at once (the queue drains one batch per frame).
const MAX_QUEUED_POINTER_EVENTS: usize = 10_000;

/// Refuses a request that would push the queued pointer events past [`MAX_QUEUED_POINTER_EVENTS`]; the queue is left unchanged.
fn pointer_budget(app: &SheetApp, extra: usize) -> Result<(), String> {
    let queued: usize = app.synthetic.iter().map(Vec::len).sum();
    if queued.saturating_add(extra) > MAX_QUEUED_POINTER_EVENTS {
        return Err(format!("too many pointer events (limit {MAX_QUEUED_POINTER_EVENTS} queued at once)"));
    }
    Ok(())
}

fn push_click(app: &mut SheetApp, pos: egui::Pos2, button: egui::PointerButton, count: u32, m: egui::Modifiers) -> Result<(), String> {
    let count = count.max(1) as usize;
    pointer_budget(app, count.saturating_mul(2).saturating_add(1))?;
    app.synthetic.push_back(vec![egui::Event::PointerMoved(pos)]);
    let mut batch = Vec::with_capacity(count * 2);
    for _ in 0..count {
        batch.push(egui::Event::PointerButton { pos, button, pressed: true, modifiers: m });
        batch.push(egui::Event::PointerButton { pos, button, pressed: false, modifiers: m });
    }
    app.synthetic.push_back(batch);
    Ok(())
}

fn push_drag(app: &mut SheetApp, a: egui::Pos2, b: egui::Pos2, steps: usize, m: egui::Modifiers) -> Result<(), String> {
    let steps = steps.max(1);
    pointer_budget(app, steps.saturating_add(3))?;
    app.synthetic.push_back(vec![egui::Event::PointerMoved(a)]);
    app.synthetic.push_back(vec![egui::Event::PointerButton { pos: a, button: egui::PointerButton::Primary, pressed: true, modifiers: m }]);
    for i in 1..=steps {
        let t = i as f32 / steps as f32;
        app.synthetic.push_back(vec![egui::Event::PointerMoved(a + (b - a) * t)]);
    }
    app.synthetic.push_back(vec![egui::Event::PointerButton { pos: b, button: egui::PointerButton::Primary, pressed: false, modifiers: m }]);
    Ok(())
}

/// Keeps the commands whose id, label or ribbon path contains `search` (case-insensitive); `None` keeps all.
fn filter_commands(commands: Vec<Json>, search: Option<&str>) -> Vec<Json> {
    let Some(q) = search.map(str::to_ascii_lowercase) else { return commands };
    let has = |c: &Json, k: &str| c.get(k).and_then(Json::as_str).is_some_and(|v| v.to_ascii_lowercase().contains(&q));
    let in_menu = |c: &Json| {
        let menu = c.get("menu").and_then(Json::as_array);
        menu.is_some_and(|m| m.iter().filter_map(Json::as_str).any(|v| v.to_ascii_lowercase().contains(&q)))
    };
    commands.into_iter().filter(|c| has(c, "id") || has(c, "label") || in_menu(c)).collect()
}

/// The string parameter `k` of a request: its value, or `None` when it is missing or not a string.
fn str_param<'a>(p: &'a Json, k: &str) -> Option<&'a str> {
    p.get(k).and_then(Json::as_str)
}

/// The number parameter `k` of a request, 0 when it is missing or not a number.
fn num_param(p: &Json, k: &str) -> f32 {
    p.get(k).and_then(Json::as_f64).unwrap_or(0.0) as f32
}

/// Run one control request. The params come in owned: a request that hands its whole params tree to
/// a command — `engine.execute` of a whole-sheet `range.setValues`, or the command's own id as the
/// method — takes it without a copy. Copying it once here and once in the host's control server is
/// what made one 6M-cell write peak hundreds of megabytes above the same write in 20 chunks.
pub fn handle(app: &mut SheetApp, ctx: &egui::Context, method: &str, mut p: Json) -> Outcome {
    let out = match method {
        "engine.execute" | "command" | "ui.menu.invoke" => {
            let Some(id) = str_param(&p, "command").or(str_param(&p, "id")).map(str::to_string) else {
                return err("missing `command`");
            };
            // Moved out of the request rather than copied: this tree is the bulk of a big write.
            let params = match p.get_mut("params").map(Json::take) {
                Some(params) if !params.is_null() => params,
                _ => json!({}),
            };
            // Programmatic calls never open dialogs: refuse the dialog-only command before the
            // engine runs it (so nothing is journaled and no UI request is queued). The menu
            // path `ui.menu.invoke` keeps the dialog behaviour.
            wrap(run(app, &id, params, method != "ui.menu.invoke"))
        }
        "engine.commands" => {
            let mut v: Vec<Json> = app.session.commands().into_iter().map(|c| serde_json::to_value(c).unwrap_or_default()).collect();
            let language_params = format!("{{language: {}}} (alias: code)", crate::i18n::Language::code_list("|"));
            for (id, label, params) in [
                ("ui.ribbonTab", "Ribbon Tab", ""),
                ("view.collapseRibbon", "Collapse Ribbon", ""),
                ("view.darkMode", "Dark Mode", ""),
                ("view.focusCrosshair", "Focus Cell", "{on?: bool} (toggles without it) → {on}"),
                ("view.theme", "Display Theme", ""),
                ("options.autoComplete", "Enable AutoComplete for cell values", "{on?: bool} (toggles without it) → {on}"),
                ("options.softText", "Smooth text rendering (no hinting)", "{on?: bool} (toggles without it) → {on}"),
                ("options.textWeight", "Text weight at 100 %", "{value?: 0-100} (default 50) → {value}"),
                ("options.boldText", "Heavier text (the switch the slider replaced)", "{on?: bool} (toggles without it) → {on}"),
                ("options.subpixelText", "Subpixel cell text", "{on?: bool} (toggles without it) → {on}"),
                ("options.subpixelStrength", "Subpixel colour strength", "{value: 0.0–1.0} (clamped) → {value}"),
                ("options.reduceMotion", "Reduce motion", "{on?: bool} (toggles without it) → {on}"),
                ("view.interfaceScale", "Interface Size", "{percent: 75–200 | \"auto\"} (100 = auto; clamped)"),
                ("ui.dialog", "Open Dialog", ""),
                ("ui.backstage", "File (Backstage view)", "{page?: home|new|open|info|saveAs|print|export|options|account|close}"),
                (
                    "ui.printSettings",
                    "Print Settings",
                    "{printer?: discovered name, copies?: 1..999, duplex?: printerDefault|off|longEdge|shortEdge|null, grayscale?: bool, refresh?: bool} → {printer,copies,duplex,grayscale,printers,ready,busy,discovering,status,detail}; {} inspects without submitting",
                ),
                (
                    "ui.printSubmit",
                    "Submit Print Job",
                    "existing file.print sheet/pagination params → {printing,bytes,pending}; submits without opening a dialog",
                ),
                ("app.language.set", "Interface Language", language_params.as_str()),
                ("app.language.english", "Interface Language: English", ""),
            ] {
                v.push(json!({"id": id, "label": label, "params": params, "enabled": true, "ui": true}));
            }
            ok(Json::Array(filter_commands(v, str_param(&p, "search"))))
        }
        "engine.journal" => ok(json!(app.session.journal.iter().map(|(id, p)| json!({"command": id, "params": p})).collect::<Vec<_>>())),
        "document.inspect" | "sheet.read" | "cell.get" | "selection.stats" => wrap(app.session.run(method, p)),
        "ui.inspect" => ok(inspect(app, ctx)),
        "ui.widgets" => ok(widget_list(app, ctx, str_param(&p, "filter"))),
        "ui.ribbon" => {
            app.ui.ribbon_tab = str_param(&p, "tab").unwrap_or("Home").to_string();
            app.ui.ribbon_collapsed = false;
            ok(Json::Null)
        }
        "ui.set" => {
            if let Some(v) = p.get("dark").and_then(Json::as_bool) {
                app.ui.dark = v;
                app.ui.system_theme = false;
            }
            if let Some(v) = p.get("formulaBar").and_then(Json::as_bool) {
                let _ = app.run("view.formulaBar", json!({"on": v}));
            }
            if let Some(v) = p.get("ribbonCollapsed").and_then(Json::as_bool) {
                app.ui.ribbon_collapsed = v;
            }
            let mut out = serde_json::to_value(&app.ui).unwrap_or_default();
            if let Some(o) = out.as_object_mut() {
                o.insert("formulaBar".into(), json!(app.session.prefs.formula_bar));
            }
            ok(out)
        }
        "ui.dialog" => {
            let name = str_param(&p, "name").unwrap_or("").to_string();
            app.open_dialog(&name, p);
            ok(json!({"dialog": app.dialog.as_ref().map(|d| d.name.clone())}))
        }
        "ui.dialog.set" => match app.dialog.as_mut() {
            Some(d) => {
                let Some(field) = str_param(&p, "field") else { return err("missing `field`") };
                if field == "tab" {
                    d.tab = str_param(&p, "value").unwrap_or("").to_string();
                } else if field == "search" {
                    d.search = str_param(&p, "value").unwrap_or("").to_string();
                } else {
                    d.set_value(field, p.get("value").cloned().unwrap_or(Json::Null));
                }
                ok(json!(d.values))
            }
            None => err("no dialog is open"),
        },
        "ui.dialog.confirm" => match app.dialog.take() {
            Some(mut d) => match d.command {
                Some(cmd) => {
                    // The same submit path as the in-window OK: a pick in progress, a
                    // switched document/worksheet or an invalid list Source (or an empty
                    // one) keeps the dialog open and returns the translatable reason.
                    let params = match d.submit_params(app) {
                        Ok(params) => params,
                        Err(e) => {
                            app.dialog = Some(d);
                            return err(crate::i18n::current(ctx).tr(e).to_string());
                        }
                    };
                    // The Remove Duplicates dialog's command is the check: confirming it
                    // here reports and keeps the dialog open with the result stored (the
                    // form's armed confirm is the only dialog path that deletes). If the
                    // command is already the removal (armed, then left open), it may run
                    // only when that arm still matches the live document, worksheet,
                    // revision and params — switching sheets behind the dialog voids it,
                    // and this confirm then falls back to the check instead of deleting.
                    let identity = crate::dialogs::current_validation_identity(app).unwrap_or_default();
                    let fingerprint = crate::dialogs::show::duplicates_fingerprint(&params);
                    let cmd = if d.name == "removeDuplicates"
                        && cmd == "data.removeDuplicates"
                        && !crate::dialogs::show::dup_delete_armed(&d, &fingerprint, &identity)
                    {
                        "data.checkDuplicates"
                    } else {
                        cmd
                    };
                    let is_dup_check = d.name == "removeDuplicates" && cmd == "data.checkDuplicates";
                    let r = app.run(cmd, params);
                    if let Ok(v) = &r
                        && matches!(cmd, "data.removeDuplicates" | "table.removeDuplicates")
                    {
                        // A dialog's OK says what it did, whichever surface pressed it.
                        app.toast = Some((crate::dialogs::show::duplicates_toast(ctx, v), crate::now_ms()));
                    }
                    if r.is_err() {
                        app.dialog = Some(d);
                    } else if is_dup_check {
                        if let Ok(v) = &r {
                            d.values.insert("__dupArm".into(), json!(false));
                            d.values.insert("__dupCheckFor".into(), json!(fingerprint));
                            d.values.insert("__dupCheckDoc".into(), json!(identity.0));
                            d.values.insert("__dupCheckSheet".into(), json!(identity.1));
                            d.values.insert("__dupCheckRev".into(), json!(identity.2));
                            d.values.insert("__dupCheck".into(), v.clone());
                        }
                        app.dialog = Some(d);
                    }
                    wrap(r)
                }
                None => {
                    app.dialog = Some(d);
                    err("this dialog has no OK command; drive it with its own commands")
                }
            },
            None => err("no dialog is open"),
        },
        "ui.dialog.cancel" => {
            app.dialog = None;
            ok(Json::Null)
        }
        "ui.message.dismiss" => {
            app.message = None;
            ok(Json::Null)
        }
        "ui.edit.begin" => {
            app.begin_edit(str_param(&p, "text").map(str::to_string), false);
            ok(Json::Null)
        }
        "ui.edit.text" => match app.editor.as_mut() {
            Some(e) => {
                e.text = str_param(&p, "text").unwrap_or("").to_string();
                e.caret = e.text.chars().count();
                ok(Json::Null)
            }
            None => err("not editing"),
        },
        "ui.edit.commit" => {
            let (dr, dc) = match str_param(&p, "move") {
                Some("right") => (0, 1),
                Some("up") => (-1, 0),
                Some("left") => (0, -1),
                Some("none") => (0, 0),
                _ => (1, 0),
            };
            if app.commit_edit(dr, dc, false, false) {
                ok(Json::Null)
            } else {
                err(app.message.clone().map(|m| m.1).unwrap_or_else(|| "could not commit".into()))
            }
        }
        "ui.edit.cancel" => {
            app.cancel_edit();
            ok(Json::Null)
        }
        "ui.key" => {
            let Some(k) = str_param(&p, "key").and_then(key_from) else { return err("unknown or missing `key`") };
            let m = modifiers(&p);
            app.synthetic.push_back(vec![
                egui::Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: m },
                egui::Event::Key { key: k, physical_key: None, pressed: false, repeat: false, modifiers: m },
            ]);
            ok(Json::Null)
        }
        "ui.text" => {
            app.synthetic.push_back(vec![egui::Event::Text(str_param(&p, "text").unwrap_or("").to_string())]);
            ok(Json::Null)
        }
        "ui.move" => {
            app.synthetic.push_back(vec![egui::Event::PointerMoved(egui::pos2(num_param(&p, "x"), num_param(&p, "y")))]);
            ok(Json::Null)
        }
        "ui.click" => {
            let button = if str_param(&p, "button") == Some("right") { egui::PointerButton::Secondary } else { egui::PointerButton::Primary };
            let count = p.get("count").and_then(Json::as_u64).unwrap_or(1).min(u64::from(u32::MAX)) as u32;
            match push_click(app, egui::pos2(num_param(&p, "x"), num_param(&p, "y")), button, count, modifiers(&p)) {
                Ok(()) => ok(Json::Null),
                Err(e) => err(e),
            }
        }
        "ui.drag" => {
            let steps = p.get("steps").and_then(Json::as_u64).unwrap_or(8).min(u64::from(u32::MAX)) as usize;
            match push_drag(
                app,
                egui::pos2(num_param(&p, "x"), num_param(&p, "y")),
                egui::pos2(num_param(&p, "toX"), num_param(&p, "toY")),
                steps,
                modifiers(&p),
            ) {
                Ok(()) => ok(Json::Null),
                Err(e) => err(e),
            }
        }
        "ui.cell.click" => {
            let Some(c) = str_param(&p, "cell").and_then(CellRef::parse) else { return err("missing `cell`") };
            let pos = match cell_click_point(app, c) {
                Ok(pos) => pos,
                Err(e) => return err(e),
            };
            let button = if str_param(&p, "button") == Some("right") { egui::PointerButton::Secondary } else { egui::PointerButton::Primary };
            let count = p.get("count").and_then(Json::as_u64).unwrap_or(1).min(u64::from(u32::MAX)) as u32;
            match push_click(app, pos, button, count, modifiers(&p)) {
                Ok(()) => ok(json!({"x": pos.x, "y": pos.y})),
                Err(e) => err(e),
            }
        }
        "ui.cell.drag" => {
            let (Some(a), Some(b)) = (str_param(&p, "from").and_then(CellRef::parse), str_param(&p, "to").and_then(CellRef::parse)) else {
                return err("missing `from`/`to`");
            };
            let (pa, pb) = match (cell_click_point(app, a), cell_click_point(app, b)) {
                (Ok(a), Ok(b)) => (a, b),
                (Err(e), _) | (_, Err(e)) => return err(e),
            };
            match push_drag(app, pa, pb, 8, modifiers(&p)) {
                Ok(()) => ok(Json::Null),
                Err(e) => err(e),
            }
        }
        "ui.resize" => {
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(
                num_param(&p, "width").max(400.0),
                num_param(&p, "height").max(300.0),
            )));
            ok(Json::Null)
        }
        "ui.focus" => {
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            ok(Json::Null)
        }
        "ui.screenshot" => return Outcome::Screenshot { path: str_param(&p, "path").map(str::to_string) },
        "app.open" => {
            let Some(path) = str_param(&p, "path") else { return err("missing `path`") };
            // Not `open_path`: that asks for a missing password in a dialog, and programmatic
            // calls never open one. A password-protected workbook takes `password` instead.
            let r = app.run("file.open", json!({"path": path, "password": str_param(&p, "password")}));
            if let Ok(r) = &r {
                app.after_open(Some(path), r);
            }
            app.after_engine();
            match (r, app.message.take()) {
                (Err(e), _) => err(crate::clean_error(&e)),
                (Ok(_), Some((_, m))) => err(m),
                (Ok(_), None) => ok(json!({"title": app.session.active().map(|d| d.display_title())})),
            }
        }
        "app.save" => wrap(app.run("file.save", json!({"path": str_param(&p, "path")}))),
        "app.quit" => {
            // Programmatic calls never open dialogs: quitting from here doesn't ask about unsaved work.
            app.allow_close = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            ok(Json::Null)
        }
        // Anything else that names a command runs it.
        other if cella_engine::find_command(other).is_some() => wrap(run(app, other, p, true)),
        other => err(format!("unknown method `{other}`")),
    };
    ctx.request_repaint();
    out
}

pub fn poll(app: &mut SheetApp, ctx: &egui::Context) {
    let Some(rx) = app.control_rx.take() else { return };
    while let Ok(req) = rx.try_recv() {
        // A request whose sender stopped waiting is dropped unrun: running it would apply a
        // command the client was told had failed, and its reply would go nowhere (#1914).
        if !req.take() {
            continue;
        }
        // The params move into the handler: a big request's tree is handed to its command whole,
        // never copied on the way (see `handle`).
        let ControlRequest { method, params, reply, .. } = req;
        let outcome = handle(app, ctx, &method, params);
        match outcome {
            Outcome::Done(v) => {
                let _ = reply.send(v);
            }
            Outcome::Screenshot { path } => {
                app.shots.token += 1;
                let token = app.shots.token;
                app.shots.queued.push((token, crate::now_ms() + 100.0, 0));
                app.shots.pending.push((token, path, reply, crate::now_ms() + 8000.0));
            }
        }
    }
    app.control_rx = Some(rx);
    if !app.synthetic.is_empty() {
        ctx.request_repaint();
    }
}

pub fn issue_screenshots(app: &mut SheetApp, ctx: &egui::Context) {
    let now = crate::now_ms();
    let inbox = app.shots.inbox.clone();
    app.shots.queued.retain_mut(|(token, at, frames)| {
        *frames += 1;
        if now >= *at && *frames >= 3 {
            // The integration reads the pixels and hands them back through this callback; there
            // is no event to carry a token any more, so the token rides in the closure.
            let token = *token;
            let inbox = inbox.clone();
            ctx.request_screenshot(move |image| {
                inbox.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push((token, image));
            });
            false
        } else {
            true
        }
    });
    if !app.shots.queued.is_empty() || !app.shots.pending.is_empty() {
        ctx.request_repaint_after(std::time::Duration::from_millis(16));
    }
}

pub fn collect_screenshots(app: &mut SheetApp) {
    if app.shots.pending.is_empty() {
        return;
    }
    // The pixels arrive through the callback `issue_screenshots` registered.
    let events: Vec<(u64, std::sync::Arc<egui::ColorImage>)> =
        std::mem::take(&mut *app.shots.inbox.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
    for (token, image) in events {
        if let Some(i) = app.shots.pending.iter().position(|(t, ..)| *t == token) {
            let (_, path, reply, _) = app.shots.pending.remove(i);
            let _ = reply.send(save_image(&image, path.as_deref()));
        }
    }
    let now = crate::now_ms();
    app.shots.pending.retain(|(_, _, reply, deadline)| {
        if now < *deadline {
            return true;
        }
        let _ = reply.send(json!({"ok": false, "error": "no frame was presented before the screenshot timeout; make the window visible, use `ui.focus`, then retry `ui.screenshot`"}));
        false
    });
}

/// Encodes a screenshot as PNG to `path`, or returns it as base64.
pub fn save_image(image: &egui::ColorImage, path: Option<&str>) -> Json {
    let [w, h] = image.resolution();
    let mut rgba = Vec::with_capacity(w * h * 4);
    for p in image.pixels() {
        rgba.extend_from_slice(&p.to_array());
    }
    let Some(img) = image::RgbaImage::from_raw(w as u32, h as u32, rgba) else { return json!({"ok": false, "error": "bad image"}) };
    let mut png = Vec::new();
    if let Err(e) = image::DynamicImage::ImageRgba8(img).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png) {
        return json!({"ok": false, "error": e.to_string()});
    }
    match path {
        Some(p) => match std::fs::write(p, &png) {
            Ok(()) => json!({"ok": true, "result": {"path": p, "width": w, "height": h}}),
            Err(e) => json!({"ok": false, "error": e.to_string()}),
        },
        None => json!({"ok": true, "result": {"base64": cella_engine::io::base64_encode(&png), "width": w, "height": h}}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<Json> {
        vec![
            json!({"id": "home.borders", "label": "Borders", "menu": ["Home", "Font"]}),
            json!({"id": "home.bold", "label": "Bold", "menu": ["Home", "Font"]}),
            json!({"id": "ui.ribbonTab", "label": "Ribbon Tab", "enabled": true, "ui": true}),
        ]
    }

    fn ids(v: &[Json]) -> Vec<&str> {
        v.iter().filter_map(|c| c.get("id").and_then(Json::as_str)).collect()
    }

    #[test]
    fn search_filters_case_insensitively() {
        assert_eq!(ids(&filter_commands(sample(), Some("border"))), ["home.borders"]);
        assert_eq!(filter_commands(sample(), Some("BORDER")), filter_commands(sample(), Some("border")));
        assert_eq!(ids(&filter_commands(sample(), Some("ribbon"))), ["ui.ribbonTab"]);
        assert_eq!(ids(&filter_commands(sample(), Some("font"))), ["home.borders", "home.bold"]);
        assert!(filter_commands(sample(), Some("catalog_no_match_7391")).is_empty());
        assert_eq!(filter_commands(sample(), None).len(), 3);
    }

    fn test_app() -> SheetApp {
        let mut session = cella_engine::Session::new();
        session.new_workbook();
        SheetApp::new(session, crate::Services::default())
    }

    #[test]
    fn oversized_pointer_requests_are_refused_and_leave_the_queue_alone() {
        let mut app = test_app();
        let p = egui::pos2(20.0, 20.0);
        let m = egui::Modifiers::NONE;
        let btn = egui::PointerButton::Primary;
        assert!(push_click(&mut app, p, btn, 2, m).is_ok());
        assert_eq!(app.synthetic.iter().map(Vec::len).sum::<usize>(), 5);
        assert!(push_click(&mut app, p, btn, u32::MAX, m).is_err());
        assert!(push_drag(&mut app, p, p, usize::MAX, m).is_err());
        assert!(push_drag(&mut app, p, p, MAX_QUEUED_POINTER_EVENTS, m).is_err());
        assert_eq!(app.synthetic.len(), 2);
        assert_eq!(app.synthetic.iter().map(Vec::len).sum::<usize>(), 5);
        // Already queued input counts toward the budget.
        assert!(push_click(&mut app, p, btn, (MAX_QUEUED_POINTER_EVENTS / 2) as u32, m).is_err());
        assert_eq!(app.synthetic.len(), 2);
        // Normal requests still queue in full.
        assert!(push_drag(&mut app, p, p + egui::vec2(40.0, 40.0), 3, m).is_ok());
        assert_eq!(app.synthetic.len(), 8);
    }

    #[test]
    fn cell_click_point_uses_the_visible_intersection_when_the_centre_is_out_of_view() {
        let rect_for = |h: f32| egui::Rect::from_min_size(egui::pos2(0.0, 100.0), egui::vec2(320.0, h));
        let c2 = CellRef::parse("C2").unwrap();
        let mut app = test_app();
        // Measure C2 in a tall grid, then shrink the grid so only a 3 pt sliver of
        // row 2 shows (the 640x420@200% case: centre below the grid's bottom edge).
        let sliver_top = {
            let d = app.session.active().unwrap();
            let sh = d.wb.active().unwrap();
            let geo = crate::grid::Geo::new(sh, rect_for(210.0), egui::Vec2::ZERO);
            geo.screen_cell_rect(sh, c2).top()
        };
        app.grid.rect = Some(rect_for((sliver_top - 100.0) + 3.0));
        let (point, centre_outside, hits_c2) = {
            let point = cell_click_point(&app, c2).expect("a visible sliver is clickable");
            let d = app.session.active().unwrap();
            let sh = d.wb.active().unwrap();
            let geo = crate::grid::Geo::new(sh, rect_for((sliver_top - 100.0) + 3.0), egui::Vec2::ZERO);
            let cell = geo.screen_cell_rect(sh, c2);
            (point, cell.center().y > geo.cells.bottom(), geo.cell_at(sh, point) == c2)
        };
        assert!(centre_outside, "precondition: C2's centre is below the visible grid");
        assert!((point.y - (sliver_top + 1.5)).abs() < 0.01, "point is the sliver's centre, got {point}");
        assert!(hits_c2, "the visible-intersection point hit-tests back to C2, not a neighbour");
        // A wholly visible cell still clicks its exact centre, and a cell with no
        // visible part is refused rather than clicked at its off-screen centre.
        let b1 = CellRef::parse("B1").unwrap();
        let (b_pt, b_centre) = {
            let d = app.session.active().unwrap();
            let sh = d.wb.active().unwrap();
            let geo = crate::grid::Geo::new(sh, rect_for((sliver_top - 100.0) + 3.0), egui::Vec2::ZERO);
            (cell_click_point(&app, b1).unwrap(), geo.screen_cell_rect(sh, b1).center())
        };
        assert_eq!(b_pt, b_centre);
        assert_eq!(cell_click_point(&app, CellRef::parse("C20").unwrap()), Err("cell is not visible"));
    }

    #[test]
    fn print_command_discovery_documents_settings_and_submission() {
        let mut session = cella_engine::Session::new();
        session.new_workbook();
        let mut app = SheetApp::new(session, crate::Services::default());
        let Outcome::Done(reply) = handle(&mut app, &egui::Context::default(), "engine.commands", json!({"search":"print"})) else {
            panic!("command discovery must return immediately");
        };
        assert_eq!(reply["ok"], true);
        let commands = reply["result"].as_array().unwrap();
        for (id, expected_docs) in [
            ("ui.printSettings", &["copies", "duplex", "refresh", "discovering", "status", "detail"][..]),
            ("ui.printSubmit", &["file.print", "pagination", "pending", "without opening a dialog"][..]),
        ] {
            let command = commands.iter().find(|command| command["id"] == id).unwrap();
            assert_eq!(command["ui"], true);
            let docs = command["params"].as_str().unwrap();
            for expected in expected_docs {
                assert!(docs.contains(expected), "{id}: missing {expected}");
            }
        }
        assert!(!app.printing.busy(), "discovery must not submit a job");
        assert!(app.backstage.is_none(), "discovery must not open settings");
    }

    #[test]
    fn language_command_docs_list_every_language() {
        let mut session = cella_engine::Session::new();
        session.new_workbook();
        let mut app = SheetApp::new(session, crate::Services::default());
        let Outcome::Done(reply) = handle(&mut app, &egui::Context::default(), "engine.commands", json!({"search":"language"})) else {
            panic!("command discovery must return immediately");
        };
        let commands = reply["result"].as_array().unwrap();
        let docs = commands.iter().find(|c| c["id"] == "app.language.set").unwrap()["params"].as_str().unwrap();
        for l in crate::i18n::Language::ALL {
            assert!(docs.contains(&format!("\"{}\"", l.code())), "app.language.set docs miss {:?}: {docs}", l.code());
        }
    }

    #[test]
    fn widgets_lists_the_previous_pass_and_filters_by_label_or_id() {
        let mut app = test_app();
        let ctx = egui::Context::default();
        // WidgetInfo (role/label) is only recorded in debug builds, and only with this flag on.
        #[cfg(debug_assertions)]
        ctx.global_style_mut(|s| s.debug.show_interactive_widgets = true);
        let raw =
            egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(800.0, 600.0))), ..Default::default() };
        let mut on = false;
        let mut frame = ctx.run_ui(raw, |ui| {
            let _ = ui.button("Bold");
            ui.checkbox(&mut on, "Dark Mode");
            ui.label("Hint text");
        });
        frame.textures_delta.clear(); // nothing consumes the atlas in a headless test

        let Outcome::Done(reply) = handle(&mut app, &ctx, "ui.widgets", json!({})) else {
            panic!("ui.widgets must answer immediately");
        };
        assert_eq!(reply["ok"], true);
        let result = &reply["result"];
        let widgets = result["widgets"].as_array().unwrap();
        assert!(result["total"].as_u64().unwrap() >= 2, "the button and checkbox are listed: {result}");
        assert_eq!(result["limit"].as_u64().unwrap(), MAX_WIDGETS_RETURNED as u64);
        assert_eq!(result["truncated"], false);
        // Every entry carries the fixed shape; a missing rect is explained, never dropped.
        for w in widgets {
            for field in ["id", "role", "label", "enabled", "rect", "viewport", "layer", "note"] {
                assert!(w.get(field).is_some(), "missing {field}: {w}");
            }
            assert!(!w["id"].as_str().unwrap().is_empty());
            assert!(!w["viewport"].as_str().unwrap().is_empty());
            assert!(w["rect"].is_array() || w["note"].is_string(), "rect-less entries say why: {w}");
        }
        // Viewports the test pass never painted (the SQL window, the extra engine window) are
        // reported with a note instead of being silently skipped.
        let viewports = result["viewports"].as_array().unwrap();
        assert!(viewports.len() >= 2, "root and SQL viewports are both reported: {viewports:?}");
        assert!(viewports.iter().any(|v| v["note"].is_string()), "an unpainted viewport is flagged: {viewports:?}");

        #[cfg(debug_assertions)]
        {
            let bold = widgets.iter().find(|w| w["label"] == "Bold").expect("the button carries its label");
            assert_eq!(bold["role"], "button");
            assert_eq!(bold["enabled"], true);
            let rect = bold["rect"].as_array().unwrap();
            assert!(rect[2].as_f64().unwrap() > 0.0 && rect[3].as_f64().unwrap() > 0.0, "button rect: {rect:?}");
            assert!(widgets.iter().any(|w| w["label"] == "Dark Mode"), "the checkbox is listed by label");
            assert!(widgets.iter().any(|w| w["label"] == "Hint text"), "a label-only widget with recorded info is listed");

            let Outcome::Done(filtered) = handle(&mut app, &ctx, "ui.widgets", json!({"filter": "BOLD"})) else {
                panic!("ui.widgets must answer immediately");
            };
            let hits = filtered["result"]["widgets"].as_array().unwrap();
            assert_eq!(hits.len(), 1, "filter is case-insensitive: {filtered}");
            assert_eq!(hits[0]["label"], "Bold");
        }

        // A hostile filter: no panic, no unbounded matching work, just an empty result here.
        let Outcome::Done(huge) = handle(&mut app, &ctx, "ui.widgets", json!({"filter": "x".repeat(100_000)})) else {
            panic!("ui.widgets must answer immediately");
        };
        assert_eq!(huge["ok"], true);
        assert_eq!(huge["result"]["total"], 0);
    }
}
