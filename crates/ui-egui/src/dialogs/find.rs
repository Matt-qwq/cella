use super::Dialog;
use super::show::{button_row, dialog_ime_owns_enter, ok_cancel};

use egui::{Key, vec2};
use serde_json::{Value as Json, json};

use crate::SheetApp;

/// The width of both text fields in Find and Replace at the normal dialog size.
const FIELD_WIDTH: f32 = 240.0;

/// Compact Find's tighter chrome: a shorter tab row, less air under it, and a shorter gap above
/// its button rows. The regular dialog keeps the shared 28 px tab row, 8 px rule gap and 12 px
/// button gap.
const COMPACT_TAB_HEIGHT: f32 = 22.0;
const COMPACT_TAB_GAP: f32 = 2.0;
const COMPACT_BUTTON_GAP: f32 = 2.0;

#[derive(Clone)]
struct FindState {
    what: String,
    with: String,
    case: bool,
    whole: bool,
    wb: bool,
}

impl FindState {
    fn read(d: &Dialog) -> Self {
        Self {
            what: d.values.get("what").and_then(Json::as_str).unwrap_or("").to_string(),
            with: d.values.get("with").and_then(Json::as_str).unwrap_or("").to_string(),
            case: d.values.get("matchCase").and_then(Json::as_bool).unwrap_or(false),
            whole: d.values.get("wholeCell").and_then(Json::as_bool).unwrap_or(false),
            wb: d.values.get("within").and_then(Json::as_str) == Some("workbook"),
        }
    }

    fn base(&self) -> Json {
        json!({
            "what": self.what.clone(),
            "matchCase": self.case,
            "wholeCell": self.whole,
            "within": if self.wb { "workbook" } else { "sheet" },
        })
    }

    fn store(&self, d: &mut Dialog) {
        d.values.insert("what".into(), json!(self.what.clone()));
        d.values.insert("with".into(), json!(self.with.clone()));
        d.values.insert("matchCase".into(), json!(self.case));
        d.values.insert("wholeCell".into(), json!(self.whole));
        d.values.insert("within".into(), json!(if self.wb { "workbook" } else { "sheet" }));
    }
}

/// A new window's first frame can be a sizing pass where a focus request is ignored. Keep
/// asking until a real frame starts with the field focused; after that a click elsewhere wins.
fn find_focus_started(ui: &egui::Ui, d: &mut Dialog, id: egui::Id) {
    if !d.values.contains_key("focused") && ui.ctx().memory(|m| m.has_focus(id)) {
        d.values.insert("focused".into(), json!(true));
    }
}

fn find_focus_request(ui: &egui::Ui, d: &Dialog, id: egui::Id) {
    if !d.values.contains_key("focused") {
        ui.ctx().memory_mut(|m| m.request_focus(id));
    }
}

/// A click on a dialog action button (Find Next/All, Replace, Replace All) is a turn back to
/// the dialog: focus may still sit on the sheet (that is how the user got back to the sheet to
/// copy a cell) or nowhere, and the next step is typing a query or pressing Enter again — an
/// Enter that reaches the sheet instead would paste a just-copied range. Dropping the one-shot
/// marker makes `find_focus_request` put the caret back in "Find what" next frame. Enter in a
/// field never takes this path; it already leaves the caret where it was.
fn refocus_find_what(d: &mut Dialog) {
    d.values.remove("focused");
}

fn find_next(app: &mut SheetApp, state: &FindState) {
    if let Err(e) = app.run("edit.find", state.base()) {
        app.message = Some(("Find and Replace".into(), crate::clean_error(&e)));
    }
    app.grid.ensure_visible = true;
}

fn find_all(app: &mut SheetApp, d: &mut Dialog, state: &FindState) {
    let mut p = state.base();
    p["all"] = json!(true);
    d.result = app.run("edit.find", p).ok();
}

fn replace_all(app: &mut SheetApp, ui: &mut egui::Ui, state: &FindState) {
    let mut p = state.base();
    p["with"] = json!(state.with.clone());
    p["all"] = json!(true);
    match app.run("edit.replace", p) {
        Ok(r) => {
            app.toast =
                Some((crate::widgets::tr(ui, "All done. We made {} replacements.").replace("{}", &r["replaced"].to_string()), crate::now_ms()));
        }
        Err(e) => app.message = Some(("Find and Replace".into(), crate::clean_error(&e))),
    }
}

fn replace_one(app: &mut SheetApp, state: &FindState) {
    let mut p = state.base();
    p["with"] = json!(state.with.clone());
    p["all"] = json!(false);
    let _ = app.run("edit.replace", p);
    let _ = app.run("edit.find", state.base());
}

fn find_what_id() -> egui::Id {
    egui::Id::unique("cella.find.what")
}

fn find_with_id() -> egui::Id {
    egui::Id::unique("cella.find.with")
}

/// The compact dialog's actions use the same shared buttons as `button_row`, with a tighter gap
/// above the row so the small safe area has more room for its scrolling body.
fn compact_button_row(ui: &mut egui::Ui, buttons: &[(&str, bool, bool)]) -> Vec<egui::Response> {
    ui.add_space(COMPACT_BUTTON_GAP);
    let mut out = Vec::with_capacity(buttons.len());
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            for (n, (label, primary, enabled)) in buttons.iter().enumerate() {
                if n > 0 {
                    ui.add_space(8.0);
                }
                out.push(super::show::dialog_button(ui, label, *primary, *enabled));
            }
        });
    });
    out
}

fn find_results(app: &mut SheetApp, ui: &mut egui::Ui, d: &Dialog) {
    if let Some(r) = &d.result
        && let Some(list) = r["results"].as_array()
    {
        ui.separator();
        ui.label(crate::widgets::tr(ui, "{} cell(s) found").replace("{}", &list.len().to_string()));
        egui::ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
            for item in list {
                let label = format!(
                    "{}  {}  {}",
                    item["sheet"].as_str().unwrap_or(""),
                    item["cell"].as_str().unwrap_or(""),
                    item["value"].as_str().unwrap_or("")
                );
                if ui.selectable_label(false, label).clicked() {
                    if let Some(s) = item["sheet"].as_str() {
                        let _ = app.run("sheet.activate", json!({"sheet": s}));
                    }
                    let _ = app.run("selection.set", json!({"cell": item["cell"]}));
                    app.grid.ensure_visible = true;
                }
            }
        });
    }
}

fn find_contents(app: &mut SheetApp, ui: &mut egui::Ui, d: &mut Dialog, compact: bool) {
    {
        let entries = [("Find", crate::widgets::tr(ui, "Find")), ("Replace", crate::widgets::tr(ui, "Replace"))];
        let entries: Vec<(&str, &str)> = entries.iter().map(|(k, l)| (*k, *l)).collect();
        if compact {
            super::show::tabs_sized(ui, &mut d.tab, &entries, COMPACT_TAB_HEIGHT, COMPACT_TAB_GAP);
        } else {
            super::show::tabs(ui, &mut d.tab, &entries);
        }
    }
    let replace = d.tab == "Replace";
    let what_id = find_what_id();
    let with_id = find_with_id();
    let mut state = FindState::read(d);
    find_focus_started(ui, d, what_id);
    let label_width = [crate::widgets::tr(ui, "Find what:"), crate::widgets::tr(ui, "Replace with:")]
        .iter()
        .map(|label| ui.painter().layout_no_wrap(label.to_string(), crate::theme::ui_font(13.0), crate::theme::Tokens::get(ui.ctx()).text).size().x)
        .fold(0.0_f32, f32::max);
    let short_label_width = if compact {
        // The short labels already exist as the two tab names, so the compact form gets a caption
        // without adding a translation; the field keeps its full accessible name.
        [crate::widgets::tr(ui, "Find"), crate::widgets::tr(ui, "Replace")]
            .iter()
            .map(|label| {
                ui.painter().layout_no_wrap(label.to_string(), crate::theme::ui_font(13.0), crate::theme::Tokens::get(ui.ctx()).text).size().x
            })
            .fold(0.0_f32, f32::max)
    } else {
        0.0
    };
    let mut reveal_field = None;
    if compact {
        let mut what_rect = None;
        ui.horizontal(|ui| {
            ui.allocate_ui_with_layout(
                vec2(short_label_width, ui.spacing().interact_size.y),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.label(crate::widgets::tr(ui, "Find"));
                },
            );
            let field_width = ui.available_width();
            let response = crate::widgets::text_field(ui, what_id, "Find what:", &mut state.what, field_width, false);
            what_rect = Some(response.rect);
        });
        find_focus_request(ui, d, what_id);
        if ui.ctx().read_response(what_id).is_some_and(|response| response.gained_focus()) {
            reveal_field = what_rect;
        }
        if replace {
            let mut with_rect = None;
            ui.horizontal(|ui| {
                ui.allocate_ui_with_layout(
                    vec2(short_label_width, ui.spacing().interact_size.y),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.label(crate::widgets::tr(ui, "Replace"));
                    },
                );
                let field_width = ui.available_width();
                let response = crate::widgets::text_field(ui, with_id, "Replace with:", &mut state.with, field_width, false);
                with_rect = Some(response.rect);
            });
            if ui.ctx().read_response(with_id).is_some_and(|response| response.gained_focus()) {
                reveal_field = with_rect;
            }
        }
    } else {
        ui.horizontal(|ui| {
            ui.allocate_ui_with_layout(vec2(label_width, ui.spacing().interact_size.y), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.label(crate::widgets::tr(ui, "Find what:"));
            });
            let _ = crate::widgets::text_field(ui, what_id, "Find what:", &mut state.what, FIELD_WIDTH, false);
        });
        find_focus_request(ui, d, what_id);
        if replace {
            ui.horizontal(|ui| {
                ui.allocate_ui_with_layout(vec2(label_width, ui.spacing().interact_size.y), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.label(crate::widgets::tr(ui, "Replace with:"));
                });
                let _ = crate::widgets::text_field(ui, with_id, "Replace with:", &mut state.with, FIELD_WIDTH, false);
            });
        } else {
            // Keep the dialog one size when switching between Find and Replace.
            ui.allocate_space(egui::vec2(0.0, ui.spacing().interact_size.y));
        }
    }
    if let Some(rect) = reveal_field
        && !ui.clip_rect().contains_rect(rect)
    {
        // A field that just gained focus (opening Find, Tab or Shift-Tab) is scrolled fully into
        // the body once. Focus staying put never re-scrolls, so the wheel remains the user's.
        ui.scroll_to_rect(rect, None);
    }
    if compact {
        ui.checkbox(&mut state.case, crate::widgets::tr(ui, "Match case"));
        ui.checkbox(&mut state.whole, crate::widgets::tr(ui, "Match entire cell contents"));
        ui.checkbox(&mut state.wb, crate::widgets::tr(ui, "Within workbook"));
    } else {
        ui.horizontal(|ui| {
            ui.checkbox(&mut state.case, crate::widgets::tr(ui, "Match case"));
            ui.checkbox(&mut state.whole, crate::widgets::tr(ui, "Match entire cell contents"));
        });
        ui.checkbox(&mut state.wb, crate::widgets::tr(ui, "Within workbook"));
    }
    state.store(d);
    if compact {
        let mut buttons: Vec<(&str, bool, bool)> = vec![("Find All", false, true)];
        if replace {
            buttons.push(("Replace", false, true));
            buttons.push(("Replace All", false, true));
        }
        let responses = compact_button_row(ui, &buttons);
        if responses[0].clicked() {
            find_all(app, d, &state);
            refocus_find_what(d);
        }
        if replace && responses[1].clicked() {
            replace_one(app, &state);
            refocus_find_what(d);
        }
        if replace && responses[2].clicked() {
            replace_all(app, ui, &state);
            refocus_find_what(d);
        }
        find_results(app, ui, d);
    }
}

pub(super) fn find(app: &mut SheetApp, ui: &mut egui::Ui, d: &mut Dialog, compact: bool) {
    // A cell copied on the sheet reaches the system clipboard as tab-separated text with a
    // trailing newline per row (`display::range_text`), and hosts may deliver it as CRLF.
    // egui's single-line fields turn CR/LF into spaces, so an untrimmed paste left the query
    // with trailing space(s) that match nothing — the copied cell itself could not be found.
    // Strip CR/LF at the ends of this frame's paste events before the fields see them (the
    // grid, drawn earlier, already read its own clone for a sheet paste, so a grid-focused
    // paste is unaffected); every other character, typed or pasted, is left exactly as-is.
    ui.ctx().input_mut(|i| {
        for event in &mut i.events {
            if let egui::Event::Paste(text) = event {
                let cleaned = text.trim_matches(['\r', '\n']).to_string();
                *text = cleaned;
            }
        }
    });
    // Read focus and consume Enter before the fields are drawn, so a plain Enter in what/with
    // runs Find Next once and leaves the caret in the field for the next query. Buttons do not
    // use this path; only their own clicked() responses act. An IME owns Enter in its preedit,
    // commit and across-frame composition frames and has already removed the key.
    let ime_owns_enter = dialog_ime_owns_enter(ui);
    let focused = ui.ctx().memory(|m| m.focused());
    let field_focused = matches!(focused, Some(id) if id == find_what_id() || id == find_with_id());
    // The field just took the keyboard (Find opening over a pending edit, or a click back from
    // an edit begun on the sheet): commit that edit once, as a click-away does, instead of
    // leaving it orphaned unfocused — its typing lost and Escape dead. A draft that cannot
    // commit (validation) keeps its message box and is not retried until the field is
    // re-entered, so this cannot loop.
    let field_was_focused = d.values.get("field_was_focused").and_then(Json::as_bool).unwrap_or(false);
    if field_focused && !field_was_focused && app.editor.is_some() {
        let _ = app.commit_edit(0, 0, false, false);
    }
    d.values.insert("field_was_focused".into(), json!(field_focused));
    let enter_for_find_next = field_focused && !ime_owns_enter && ui.ctx().input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter));
    if compact {
        // Compact Find trades decoration for body: tighter vertical rhythm, a smaller frame inset
        // and header (show.rs), and a shorter footer gap. The regular form keeps its existing
        // spacing, title row and shared action gap.
        ui.spacing_mut().item_spacing.y = 2.0;
        let footer = COMPACT_BUTTON_GAP + 28.0 + ui.spacing().item_spacing.y;
        // The vertical layout adds an item spacing above the scrolling body as well as above
        // the button row; leave room for both so the compact dialog never grows past the safe
        // rect. The scroll area must also stop using its own 64 px minimum scrolled height.
        let body_height = (ui.available_height() - footer - ui.spacing().item_spacing.y).max(0.0);
        egui::ScrollArea::vertical().id_salt("find_body").max_height(body_height).min_scrolled_height(body_height).auto_shrink([false, false]).show(
            ui,
            |ui| {
                let gutter = ui.spacing().scroll.bar_width + ui.spacing().scroll.bar_inner_margin;
                ui.set_max_width((ui.available_width() - gutter).max(0.0));
                find_contents(app, ui, d, true);
            },
        );
        let state = FindState::read(d);
        let responses = compact_button_row(ui, &[("Find Next", true, true)]);
        if responses[0].clicked() {
            find_next(app, &state);
            refocus_find_what(d);
        } else if enter_for_find_next {
            find_next(app, &state);
        }
    } else {
        find_contents(app, ui, d, false);
        let state = FindState::read(d);
        let replace = d.tab == "Replace";
        let mut buttons: Vec<(&str, bool, bool)> = vec![("Find Next", true, true), ("Find All", false, true)];
        if replace {
            buttons.push(("Replace", false, true));
            buttons.push(("Replace All", false, true));
        }
        let responses = button_row(ui, &buttons);
        if responses[0].clicked() {
            find_next(app, &state);
            refocus_find_what(d);
        } else if enter_for_find_next {
            find_next(app, &state);
        }
        if responses[1].clicked() {
            find_all(app, d, &state);
            refocus_find_what(d);
        }
        if replace && responses[2].clicked() {
            replace_one(app, &state);
            refocus_find_what(d);
        }
        if replace && responses[3].clicked() {
            replace_all(app, ui, &state);
            refocus_find_what(d);
        }
        find_results(app, ui, d);
    }
}

pub(super) fn go_to(app: &mut SheetApp, ui: &mut egui::Ui, d: &mut Dialog, confirm: &mut bool) {
    let names: Vec<String> = app.session.active().map(|doc| doc.wb.names.iter().map(|n| n.name.clone()).collect()).unwrap_or_default();
    for n in names {
        if ui.selectable_label(false, &n).clicked() {
            d.values.insert("reference".into(), json!(n));
        }
    }
    let mut r = d.values.get("reference").and_then(Json::as_str).unwrap_or("").to_string();
    ui.horizontal(|ui| {
        ui.label(crate::widgets::tr(ui, "Reference:"));
        let resp = ui.text_edit_singleline(&mut r);
        resp.request_focus();
        // The label beside a field is not the field's accessible name.
        let name = crate::widgets::tr(ui, "Reference:");
        let enabled = ui.is_enabled();
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, enabled, name));
    });
    d.values.insert("reference".into(), json!(r.clone()));
    if ui.button(crate::widgets::tr(ui, "Special…")).clicked() {
        app.open_dialog("goToSpecial", json!({}));
        return;
    }
    let mut open = true;
    ok_cancel(ui, confirm, &mut open);
    if *confirm {
        app.run_or_alert("edit.goTo", json!({"reference": r}));
        app.grid.ensure_visible = true;
    }
    if !open {
        *confirm = true;
    }
}
