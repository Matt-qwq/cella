//! Dialogs. Simple dialogs are forms (fields → a command with params); Format Cells, Insert
//! Function, Find & Replace, Sort, Name Manager and the command palette are custom.
//!
//! Every dialog is also reachable programmatically: `ui.dialog {name}` opens one,
//! `ui.dialog.set {field, value}` edits a field and `ui.dialog.confirm` presses OK.

use egui::vec2;
use serde_json::{Map, Value as Json, json};

use crate::SheetApp;
use analysis::toolpak_defaults;
use charts::select_chart;
use data::{abs, data_validation_fields, remove_duplicates_range, validation_defaults};
use zoom::zoom_preset;

mod about;
mod accessibility;
mod agent_control;
mod analysis;
mod charts;
mod command_search;
mod cond_format_rules;
mod data;
mod external_data;
mod find;
mod format_cells;
mod insert_function;
mod list_source;
mod macros;
mod names;
mod paste;
pub(crate) mod show;
mod spelling;
pub(crate) mod sql_window;
mod zoom;

pub(crate) use show::build_params;
pub use show::show;

#[derive(Clone, Debug, PartialEq)]
pub enum Field {
    Text {
        key: &'static str,
        label: &'static str,
    },
    Password {
        key: &'static str,
        label: &'static str,
    },
    Number {
        key: &'static str,
        label: &'static str,
    },
    Choice {
        key: &'static str,
        label: &'static str,
        options: Vec<(&'static str, &'static str)>,
    },
    Check {
        key: &'static str,
        label: &'static str,
    },
    /// A check whose text is data, not a literal: one per column of Remove Duplicates, labelled
    /// with that column's header cell. Its key is the column letter, which is what the command
    /// takes back.
    ColumnCheck {
        key: String,
        label: String,
    },
    Note(String),
}

/// The Remove Duplicates form for an area: the range, the header switch, then one tick per column
/// of that area, labelled with its header cell. Excel lists the columns; a box to type letters in
/// left every user comparing all of them, which makes any data with a unique column undeletable.
pub(crate) fn remove_duplicates_fields(app: &SheetApp, range: &str, header: bool) -> Vec<Field> {
    let mut fields = vec![Field::Text { key: "range", label: "Range:" }, Field::Check { key: "header", label: "My data has headers" }];
    fields.extend(remove_duplicates_columns(app, range, header));
    fields
}

/// The form's starting values: the area, the header flag, every column ticked (comparing the whole
/// row), and the range the ticks were built for — the form rebuilds its list when that changes.
pub(crate) fn remove_duplicates_values(fields: &[Field], range: &str, header: bool) -> Json {
    let mut v = json!({"range": range, "header": header, "__columnsFor": columns_key(range, header)});
    if let Some(m) = v.as_object_mut() {
        for f in fields {
            if let Field::ColumnCheck { key, .. } = f {
                m.insert(key.clone(), json!(true));
            }
        }
    }
    v
}

/// What the ticks belong to: a form whose range or header flag changed rebuilds its column list,
/// and the key says whether the list on screen is the one for the current values.
pub(crate) fn columns_key(range: &str, header: bool) -> String {
    format!("{range}|{header}")
}

/// One [`Field::ColumnCheck`] per column of the area, at most the first 32 — a whole-column range is
/// not a form with a million rows. The label is the column's header cell, or its letter when the
/// block has no headers.
fn remove_duplicates_columns(app: &SheetApp, range: &str, header: bool) -> Vec<Field> {
    use cella_engine::core::{CellRef, RangeRef, col_to_letters, split_sheet};
    let (sheet_name, body) = split_sheet(range);
    let Some(r) = RangeRef::parse(body) else { return Vec::new() };
    let Some(d) = app.session.active() else { return Vec::new() };
    let Some(sh) = (match &sheet_name {
        Some(name) => d.wb.sheet_index(name).and_then(|i| d.wb.sheet(i)),
        None => d.wb.active(),
    }) else {
        return Vec::new();
    };
    let last = r.start.col.saturating_add(31).min(r.end.col);
    (r.start.col..=last)
        .map(|col| {
            let letter = col_to_letters(col);
            let title = if header { sh.value(CellRef::new(r.start.row, col)).display() } else { String::new() };
            let title = title.trim();
            let label = if title.is_empty() { letter.clone() } else { format!("{letter}   {title}") };
            Field::ColumnCheck { key: format!("col_{letter}"), label }
        })
        .collect()
}

#[derive(Clone, Debug)]
pub struct Dialog {
    pub name: String,
    pub title: String,
    pub fields: Vec<Field>,
    pub values: Map<String, Json>,
    /// Command to run on OK (params = values, transformed by `build`).
    pub command: Option<&'static str>,
    pub tab: String,
    pub search: String,
    pub list_index: usize,
    /// Command search: the explicitly chosen result (click or arrow). `None` means only the
    /// unique-exact default Enter rule applies; a stale index never runs a different command.
    search_selected: Option<String>,
    /// Command search: the query the selection above belongs to.
    search_query: String,
    /// Command search: the user explicitly chose a result (click or arrow) for this query. If
    /// that result then disappears, Enter must not fall back to the default exact match.
    search_explicit: bool,
    /// Command search: an IME composition is active; Enter commits text and Esc cancels it.
    search_composing: bool,
    /// Command search: Quick Analysis panel state, replacing the result list in the same dialog.
    quick_analysis: Option<command_search::QuickState>,
    pub result: Option<Json>,
    /// "Show password" is ticked: password fields show their text.
    pub show_password: bool,
    /// The first text or number field still has to take keyboard focus (set when a form opens,
    /// used once): like Excel, Column Width opens ready to type, its value selected.
    focus_first_field: bool,
    picture_inbox: Option<crate::Inbox>,
    picture_target: Option<(u64, usize)>,
    /// Data Validation: the document and worksheet the dialog was opened on, as
    /// `(document uid, worksheet name, document revision)` — see
    /// `current_validation_identity`. The name, not the sheet index: deleting a sheet
    /// shifts every later sheet down an index, so the index alone (`SheetApp::view_key`)
    /// would happily write to the different sheet that lands at the same index. The
    /// revision is the conservative third leg: it moves on every real workbook edit
    /// (cell writes, sheet insert/delete/move/rename, undo/redo) but not on view-only
    /// commands, so merely switching away and back still confirms while any change made
    /// behind the dialog — including delete-and-recreate under the same name — refuses
    /// and asks for a reopen, because the locked target range names no sheet.
    validation_target: Option<(u64, String, u64)>,
    /// Data Validation: the same identity captured when a range pick began, kept after the
    /// pick finishes so a source picked on another worksheet cannot be submitted onto this
    /// dialog's worksheet after switching back. Cleared when a sheet switch cancels a pick.
    validation_pick_target: Option<(u64, String, u64)>,
    /// Sort / Sort Warning: the scope locked when the dialog opened — the validation
    /// identity plus the selection's A1 text at that moment. The locked ranges name no
    /// sheet, so a confirm after a document/worksheet switch, a workbook change or a
    /// selection move would sort the same A1 area somewhere else; `sort_scope_error`
    /// refuses those confirms (cancelling never does).
    pub(crate) sort_scope: Option<(u64, String, u64, String)>,
    /// The dialog this one was opened from (Name Manager › New…): it comes back when this closes.
    back: Option<Box<Dialog>>,
    focus_initialized: bool,
    /// Whether this open has already applied its remembered or default position. The window's
    /// egui area memory survives closing it, so a reopen must override it once (including after
    /// reset); later frames keep the user's drag.
    position_initialized: bool,
    /// The current position came from a stored preference or a drag. If that preference is reset
    /// while the dialog stays open, it returns to its default placement on the next frame.
    position_from_preference: bool,
    /// The window position where the current title-bar drag began. A drag that the safe area
    /// clamps completely must not overwrite the remembered position with the unchanged spot.
    drag_origin: Option<egui::Pos2>,
    /// Format Cells: the typed style the active cell had when the dialog opened. OK compares the
    /// draft against it so an untouched single cell writes nothing, and a Number-page-only change
    /// sends just `num_fmt` instead of overwriting a mixed selection's fonts and fills.
    format_original_style: Option<cella_engine::model::Style>,
    /// Format Cells: the user explicitly changed a control on a page other than Number. Merely
    /// browsing those pages does not set it.
    format_other_touched: bool,
    /// Format Cells: the user explicitly picked a category or preset, or edited the format code on
    /// the Number page. Merely opening the dialog does not set it.
    format_number_touched: bool,
    /// Data Validation (list): the Source mode — true for the manual comma list, false for a cell
    /// range reference. UI-only: never sent to the command.
    pub(crate) list_manual: bool,
    /// Whether `build_params` normalizes the list Source from the dialog's mode (true only for a
    /// dialog opened through the dialog builder; a bare `Dialog::form` keeps its values as-is).
    pub(crate) list_normalize: bool,
    /// Data Validation: every selected area the dialog was opened on (A1 form, comma-joined,
    /// sheet not included), locked while the dialog is open so a later selection change cannot
    /// write the rule elsewhere.
    pub(crate) vrange: Option<String>,
    /// Data Validation (list): a validation error to show under the dialog body and keep the
    /// dialog open (OK was pressed with an invalid Source / empty list). UI-only.
    pub(crate) list_error: Option<&'static str>,
    /// Data Validation: the Pick range button was pressed this frame (handled at the top of the
    /// next `show`, where the list_pick module takes over the dialog).
    pub(crate) pick_requested: bool,
    /// Data Validation: the cell-range picker in progress (owned by `crate::list_pick`).
    pub(crate) list_pick: Option<crate::list_pick::Pick>,
}

/// The identity a Data Validation dialog locks when it opens (and a range pick when it
/// begins): document uid, worksheet name and the document revision. Names are unique
/// within a workbook, so a deletion that moves a different sheet into the opened sheet's
/// index never matches; the revision then refuses any same-name replacement and any other
/// change made while the dialog was open. View-only commands (sheet activation, selection)
/// do not move the revision, so switching away and back still matches.
pub(crate) fn current_validation_identity(app: &SheetApp) -> Option<(u64, String, u64)> {
    let doc = app.session.active()?;
    let sheet = doc.wb.sheet(doc.wb.active_sheet)?;
    Some((doc.uid, sheet.name.clone(), doc.revision))
}

/// Why a captured validation identity no longer matches the current one, as a
/// translatable static string (shown through `list_error`; translated by the control
/// channel): a different document/worksheet asks for the original sheet back, the same
/// worksheet after the workbook moved on asks for a reopen. `None` while it still
/// matches, and for a dialog that never locked an identity (a bare form in tests).
pub(crate) fn validation_identity_error(captured: &Option<(u64, String, u64)>, current: &Option<(u64, String, u64)>) -> Option<&'static str> {
    let (uid, name, _) = captured.as_ref()?;
    match current.as_ref() {
        Some((u, n, _)) if u == uid && n == name => {
            if captured == current {
                None
            } else {
                Some("The worksheet changed after this dialog was opened. Cancel and reopen the dialog to continue.")
            }
        }
        _ => Some("Return to the worksheet this dialog was opened on, or cancel."),
    }
}

/// Why a Sort / Sort Warning confirm must refuse: the document or worksheet changed, the
/// workbook moved (the revision leg), or the selection is no longer the one the dialog
/// opened on. The locked ranges name no sheet, so confirming then would sort the same A1
/// area under whatever sheet is active now. `None` while everything still matches, and
/// for a dialog that never locked a scope (a bare custom dialog in tests). Cancelling
/// never consults this: Esc/Cancel stay available on a stale dialog, and direct command
/// calls never come through here at all.
pub(crate) fn sort_scope_error(d: &Dialog, app: &SheetApp) -> Option<&'static str> {
    let (uid, sheet, revision, selection) = d.sort_scope.as_ref()?;
    let captured = Some((*uid, sheet.clone(), *revision));
    if let Some(e) = validation_identity_error(&captured, &current_validation_identity(app)) {
        return Some(e);
    }
    let now = app.session.active().map(|doc| doc.selection.current().a1());
    if now.as_deref() != Some(selection.as_str()) {
        return Some("The selection changed after this dialog was opened. Cancel and reopen the dialog to continue.");
    }
    None
}

impl Dialog {
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Validates the dialog's fields that need it before OK (shared by the in-window OK and the
    /// control channel's `ui.dialog.confirm`). Returns the translated-error static string; the
    /// dialog stays open and shows it under the body. Only Data Validation's list Source is
    /// checked today; clearing (a `clear: true`) is a real command and not blocked.
    ///
    /// This only checks the draft: it never rewrites it. Encoding the Source (manual quotes,
    /// a reference's leading `=`) happens exactly once, in `build_params` on the params clone
    /// — rewriting the draft here made a second visit re-encode the already-encoded text
    /// (a manual list came back with its quotes as items and could never confirm again).
    pub(crate) fn validate(&mut self) -> Result<(), &'static str> {
        self.list_error = None;
        if self.name == "dataValidation" && self.values.get("type").and_then(Json::as_str) == Some("list") {
            let raw = self.values.get("formula1").and_then(Json::as_str).unwrap_or("");
            if let Err(e) = list_source::parse_source(raw, self.list_manual) {
                self.list_error = Some(e);
                return Err(e);
            }
        }
        Ok(())
    }

    /// The one submit path every OK goes through (the in-window buttons and the control
    /// channel's `ui.dialog.confirm` alike): refuse while a range pick owns the dialog
    /// (including one requested but not yet begun), refuse after the document or worksheet
    /// switched away from the one this dialog was opened on, refuse a source that was
    /// picked on another worksheet even after switching back, then check the draft and
    /// build the command params. Refusals return the translatable static string (shown
    /// inline here, translated by the control channel) and leave the dialog — draft
    /// included — untouched for another try. Merely switching away and back (no pick, no
    /// workbook change) still confirms; any change behind the dialog refuses and asks for
    /// a reopen instead of overwriting it.
    pub(crate) fn submit_params(&mut self, app: &SheetApp) -> Result<Json, &'static str> {
        if self.list_pick.is_some() || self.pick_requested {
            let e = "Finish picking a range or cancel the pick before confirming.";
            self.list_error = Some(e);
            return Err(e);
        }
        if self.name == "dataValidation" && self.validation_target.is_some() {
            if let Some(e) = validation_identity_error(&self.validation_target, &current_validation_identity(app)) {
                self.list_error = Some(e);
                return Err(e);
            }
            if self.validation_pick_target.is_some() && self.validation_pick_target != self.validation_target {
                // Picked on another worksheet, submitted after coming back: the current
                // sheet matches again, so the switched-sheet message would mislead.
                let e = "The picked range is on another worksheet. Pick the range again on this worksheet, or cancel.";
                self.list_error = Some(e);
                return Err(e);
            }
        }
        self.validate()?;
        Ok(build_params(self))
    }

    /// Sets a form value. In Zoom, a Magnification choice is also the percentage `view.zoom`
    /// stores, a typed percentage selects Custom, and Fit selection makes OK run
    /// `view.zoomToSelection` (its view size was captured when the dialog opened).
    pub(crate) fn set_value(&mut self, key: &str, value: Json) {
        if self.name == "zoom" {
            match key {
                "preset" => match value.as_str() {
                    Some("fit") => self.command = Some("view.zoomToSelection"),
                    Some(s) => {
                        self.command = Some("view.zoom");
                        if let Ok(p) = s.parse::<f64>() {
                            self.values.insert("percent".into(), json!(p));
                        }
                    }
                    None => {}
                },
                "percent" => {
                    self.command = Some("view.zoom");
                    self.values.insert("preset".into(), json!(zoom_preset(value.as_f64().unwrap_or(0.0))));
                }
                _ => {}
            }
        }
        // Move Chart's two choices run two commands: "New sheet" makes a chart sheet of the
        // chart, "Object in" puts a chart sheet's chart back on a worksheet.
        if self.name == "moveChart" && key == "where" {
            self.command = Some(if value.as_str() == Some("object") { "chart.moveToObject" } else { "chart.moveToSheet" });
        }
        // Data Validation's fields follow its Allow choice (Source for a list, bounds for a
        // number): without this the form kept the fields it opened with while the rule changed.
        if self.name == "dataValidation" && matches!(key, "type" | "operator") {
            let old_kind = self.values.get("type").and_then(Json::as_str).unwrap_or("any").to_string();
            self.values.insert(key.into(), value);
            let kind = self.values.get("type").and_then(Json::as_str).unwrap_or("any").to_string();
            // Crossing into or out of List starts the Source/bounds empty: a number bound
            // must not intrude as a list source, and list text must not become a bound.
            // Switching between two non-list kinds keeps the entered formula, as before.
            if key == "type" && kind != old_kind && (kind == "list" || old_kind == "list") {
                self.values.remove("formula1");
                self.values.remove("formula2");
                self.list_manual = true;
                self.list_error = None;
            }
            let op = self.values.get("operator").and_then(Json::as_str).unwrap_or("between").to_string();
            self.fields = data_validation_fields(&kind, &op);
            return;
        }
        // A programmatic `ui.dialog.set {field: "formula1", value}` may hand the list Source as
        // a stored reference (A1:D3 / =A1:D3) or as already-quoted/raw list text; pick the
        // matching Source mode so OK stores exactly what was set (legacy callers keep working).
        if self.name == "dataValidation"
            && key == "formula1"
            && let Some(raw) = value.as_str()
        {
            let trimmed = raw.trim();
            let looks_manual = trimmed.starts_with('"') || trimmed.contains(',');
            if looks_manual {
                self.list_manual = true;
            } else if list_source::parse_source(trimmed, false).is_ok() {
                self.list_manual = false;
            }
        }
        self.values.insert(key.into(), value);
    }

    fn form(name: &str, title: &str, command: &'static str, fields: Vec<Field>, defaults: Json) -> Dialog {
        Dialog {
            name: name.into(),
            title: title.into(),
            fields,
            values: defaults.as_object().cloned().unwrap_or_default(),
            command: Some(command),
            tab: String::new(),
            search: String::new(),
            list_index: 0,
            search_selected: None,
            search_query: String::new(),
            search_explicit: false,
            search_composing: false,
            quick_analysis: None,
            result: None,
            show_password: false,
            focus_first_field: true,
            picture_inbox: None,
            picture_target: None,
            validation_target: None,
            validation_pick_target: None,
            sort_scope: None,
            back: None,
            focus_initialized: false,
            position_initialized: false,
            position_from_preference: false,
            drag_origin: None,
            format_original_style: None,
            format_other_touched: false,
            format_number_touched: false,
            list_manual: true,
            list_normalize: false,
            vrange: None,
            list_error: None,
            pick_requested: false,
            list_pick: None,
        }
    }

    fn custom(name: &str, title: &str, defaults: Json) -> Dialog {
        Dialog {
            name: name.into(),
            title: title.into(),
            fields: vec![],
            values: defaults.as_object().cloned().unwrap_or_default(),
            command: None,
            tab: String::new(),
            search: String::new(),
            list_index: 0,
            search_selected: None,
            search_query: String::new(),
            search_explicit: false,
            search_composing: false,
            quick_analysis: None,
            result: None,
            show_password: false,
            focus_first_field: false,
            picture_inbox: None,
            picture_target: None,
            validation_target: None,
            validation_pick_target: None,
            sort_scope: None,
            back: None,
            focus_initialized: false,
            position_initialized: false,
            position_from_preference: false,
            drag_origin: None,
            format_original_style: None,
            format_other_touched: false,
            format_number_touched: false,
            list_manual: true,
            list_normalize: false,
            vrange: None,
            list_error: None,
            pick_requested: false,
            list_pick: None,
        }
    }

    pub fn open(app: &mut SheetApp, name: &str, params: Json) -> Option<Dialog> {
        let sel = app.session.active().map(|d| d.selection.current().a1()).unwrap_or_default();
        let sort_sel = sel.clone();
        let active = app.session.active().map(|d| d.selection.active.a1()).unwrap_or_default();
        let p = |k: &str| params.get(k).cloned().unwrap_or(Json::Null);
        use Field::*;
        let mut d = match name {
            "insertCells" => Dialog::form(
                "insertCells",
                "Insert",
                "home.insertCells",
                vec![Choice {
                    key: "shift",
                    label: "Insert",
                    options: vec![("right", "Shift cells right"), ("down", "Shift cells down"), ("row", "Entire row"), ("column", "Entire column")],
                }],
                json!({"shift": "down"}),
            ),
            "insertPaste" => Dialog::form(
                "insertPaste",
                "Insert Paste",
                "home.insertCopiedCells",
                vec![Choice { key: "shift", label: "Insert", options: vec![("right", "Shift cells right"), ("down", "Shift cells down")] }],
                json!({"shift": "down"}),
            ),
            "deleteCells" => Dialog::form(
                "deleteCells",
                "Delete",
                "home.deleteCells",
                vec![Choice {
                    key: "shift",
                    label: "Delete",
                    options: vec![("left", "Shift cells left"), ("up", "Shift cells up"), ("row", "Entire row"), ("column", "Entire column")],
                }],
                json!({"shift": "up"}),
            ),
            "rowHeight" => Dialog::form(
                "rowHeight",
                "Row Height",
                "home.rowHeight",
                vec![Number { key: "height", label: "Row height (pixels):" }],
                json!({"height": app.session.active().and_then(|d| d.wb.active().map(|s| s.row_height(d.selection.active.row))).unwrap_or(20.0)}),
            ),
            "columnWidth" => Dialog::form(
                "columnWidth",
                "Column Width",
                "home.columnWidth",
                vec![Number { key: "chars", label: "Column width (characters):" }],
                json!({"chars": app.session.active().and_then(|d| d.wb.active().map(|s| cella_engine::cmd::format::points_to_chars(s.col_width(d.selection.active.col) as f64))).unwrap_or(8.43)}),
            ),
            "defaultWidth" => Dialog::form(
                "defaultWidth",
                "Standard Width",
                "home.defaultWidth",
                vec![Number { key: "width", label: "Standard column width (pixels):" }],
                json!({"width": 64}),
            ),
            "renameSheet" => Dialog::form(
                "renameSheet",
                "Rename Sheet",
                "sheet.rename",
                vec![Text { key: "name", label: "Name:" }],
                json!({"name": app.session.active().and_then(|d| d.wb.active().map(|s| s.name.clone()))}),
            ),
            "moveSheet" => {
                let sheets: Vec<String> = app.session.active().map(|d| d.wb.sheets.iter().map(|s| s.name.clone()).collect()).unwrap_or_default();
                let mut d = Dialog::form(
                    "moveSheet",
                    "Move or Copy",
                    "sheet.move",
                    vec![
                        Number { key: "to", label: "Before sheet (position, 0 = first):" },
                        Check { key: "copy", label: "Create a copy" },
                        Note(app.ui.language.tr("Sheets: {sheets}").replace("{sheets}", &sheets.join(", "))),
                    ],
                    json!({"to": 0, "copy": false}),
                );
                if let Some(s) = params.get("sheet") {
                    d.values.insert("sheet".into(), s.clone());
                } else if let Some(s) = params.get("sheets") {
                    d.values.insert("sheets".into(), s.clone());
                } else if app.grid.sheet_group.len() > 1 {
                    // Opened from the ribbon/search with a group active: the move acts on
                    // the group, as Delete and Hide from the tab strip already do.
                    d.values.insert("sheets".into(), json!(app.grid.sheet_group.to_vec()));
                }
                d
            }
            "protectSheet" => Dialog::form(
                "protectSheet",
                "Protect Sheet",
                "review.protectSheet",
                vec![
                    Password { key: "password", label: "Password (optional):" },
                    Note("Allow all users of this sheet to:".into()),
                    Check { key: "selectLockedCells", label: "Select locked cells" },
                    Check { key: "selectUnlockedCells", label: "Select unlocked cells" },
                    Check { key: "formatCells", label: "Format cells" },
                    Check { key: "formatColumns", label: "Format columns" },
                    Check { key: "formatRows", label: "Format rows" },
                    Check { key: "insertColumns", label: "Insert columns" },
                    Check { key: "insertRows", label: "Insert rows" },
                    Check { key: "deleteColumns", label: "Delete columns" },
                    Check { key: "deleteRows", label: "Delete rows" },
                    Check { key: "sort", label: "Sort" },
                    Check { key: "autofilter", label: "Use AutoFilter" },
                ],
                json!({"selectLockedCells": true, "selectUnlockedCells": true}),
            ),
            "allowEditRanges" => {
                let lang = app.ui.language;
                let list = app.session.run("review.allowEditRanges", json!({})).unwrap_or(Json::Null);
                let rows: Vec<String> = list
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .map(|r| {
                                let lock = match (r["password"].as_bool(), r["unlocked"].as_bool()) {
                                    (Some(true), Some(true)) => lang.tr(" (password, unlocked)"),
                                    (Some(true), _) => lang.tr(" (password)"),
                                    _ => "",
                                };
                                format!("{}: {}{lock}", r["title"].as_str().unwrap_or(""), r["range"].as_str().unwrap_or(""))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let summary = if rows.is_empty() { lang.tr("No ranges yet.").to_string() } else { rows.join("\n") };
                Dialog::form(
                    "allowEditRanges",
                    "Allow Edit Ranges",
                    "review.allowEditRanges",
                    vec![
                        Note(format!("{}\n{summary}", lang.tr("Ranges that stay editable when the sheet is protected:"))),
                        Choice {
                            key: "action",
                            label: "Action",
                            options: vec![("add", "New"), ("modify", "Modify"), ("delete", "Delete"), ("unlock", "Unlock with password")],
                        },
                        Text { key: "title", label: "Title:" },
                        Text { key: "range", label: "Refers to cells:" },
                        Text { key: "password", label: "Range password:" },
                        Text { key: "newTitle", label: "New title (Modify):" },
                        Check { key: "removePassword", label: "Remove the password (Modify)" },
                    ],
                    json!({"action": "add", "range": sel}),
                )
            }
            "protectWorkbook" => Dialog::form(
                "protectWorkbook",
                "Protect Structure and Windows",
                "review.protectWorkbook",
                vec![
                    Password { key: "password", label: "Password (optional):" },
                    Note("Protect workbook for: Structure (sheets can't be added, moved, renamed, hidden or deleted).".into()),
                ],
                json!({"on": true}),
            ),
            "unprotectWorkbook" => Dialog::form(
                "unprotectWorkbook",
                "Unprotect Workbook",
                "review.protectWorkbook",
                vec![Password { key: "password", label: "Password:" }],
                json!({"on": false}),
            ),
            "openPassword" => {
                // The file rides along in the values (`path` on the desktop, `name` and `base64`
                // on the web) and goes back to `file.open` with the password.
                let source = p("path").as_str().or(p("name").as_str()).map(str::to_string).unwrap_or_default();
                let file = std::path::Path::new(&source).file_name().and_then(|n| n.to_str()).unwrap_or("This workbook").to_string();
                // An empty password from the start, so OK on the untouched field says "incorrect"
                // rather than asking for the password again.
                let mut values = params.clone();
                values["password"] = json!("");
                Dialog::form(
                    "openPassword",
                    "Password",
                    "file.open",
                    vec![Note(format!("'{file}' is protected.")), Password { key: "password", label: "Password:" }],
                    values,
                )
            }
            "unprotectSheet" => Dialog::form(
                "unprotectSheet",
                "Unprotect Sheet",
                "review.unprotectSheet",
                vec![Password { key: "password", label: "Password:" }],
                json!({}),
            ),
            "unhideSheet" => {
                let opts: Vec<String> =
                    p("sheets").as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
                let first = opts.first().cloned().unwrap_or_default();
                let mut d = Dialog::form(
                    "unhideSheet",
                    "Unhide",
                    "sheet.unhide",
                    vec![
                        Text { key: "sheet", label: "Unhide sheet:" },
                        Note(app.ui.language.tr("Hidden: {sheets}").replace("{sheets}", &opts.join(", "))),
                    ],
                    json!({"sheet": first}),
                );
                d.values.insert("sheet".into(), json!(first));
                d
            }
            "pasteSpecial" => Dialog::form(
                "pasteSpecial",
                "Paste Special",
                "edit.pasteSpecial",
                vec![
                    Choice {
                        key: "what",
                        label: "Paste",
                        options: vec![
                            ("all", "All"),
                            ("formulas", "Formulas (F)"),
                            ("values", "Values (V)"),
                            ("formats", "Formats (T)"),
                            ("comments", "Comments and notes (C)"),
                            ("validation", "Validation"),
                            ("allExceptBorders", "All except borders"),
                            ("columnWidths", "Column widths"),
                            ("formulasAndNumberFormats", "Formulas and number formats"),
                            ("valuesAndNumberFormats", "Values and number formats"),
                        ],
                    },
                    Choice {
                        key: "operation",
                        label: "Operation",
                        options: vec![("none", "None"), ("add", "Add"), ("subtract", "Subtract"), ("multiply", "Multiply"), ("divide", "Divide")],
                    },
                    Check { key: "skipBlanks", label: "Skip blanks" },
                    Check { key: "transpose", label: "Transpose (E)" },
                    Check { key: "link", label: "Paste Link" },
                ],
                json!({"what": "all", "operation": "none"}),
            ),
            "series" => Dialog::form(
                "series",
                "Series",
                "edit.fillSeries",
                vec![
                    Choice { key: "direction", label: "Series in", options: vec![("columns", "Columns"), ("rows", "Rows")] },
                    Choice { key: "type", label: "Type", options: vec![("linear", "Linear"), ("growth", "Growth"), ("date", "Date")] },
                    Choice {
                        key: "dateUnit",
                        label: "Date unit",
                        options: vec![("day", "Day"), ("weekday", "Weekday"), ("month", "Month"), ("year", "Year")],
                    },
                    Number { key: "step", label: "Step value:" },
                    Text { key: "stop", label: "Stop value:" },
                ],
                json!({"direction": if p("direction") == "rows" { "rows" } else { "columns" }, "type": "linear", "dateUnit": "day", "step": 1}),
            ),
            "comment" => {
                let threaded = p("threaded").as_bool().unwrap_or(true);
                let existing = app
                    .session
                    .active()
                    .and_then(|d| d.wb.active().and_then(|s| s.comments.get(&d.selection.active).map(|c| c.text.clone())))
                    .unwrap_or_default();
                Dialog::form(
                    if threaded { "comment" } else { "note" },
                    if threaded { "New Comment" } else { "New Note" },
                    if threaded { "review.newComment" } else { "review.newNote" },
                    vec![Text { key: "text", label: if threaded { "Start a conversation:" } else { "Note:" } }],
                    json!({"text": existing}),
                )
            }
            // Asks before a web or e-mail link leaves the workbook; OK runs `link.open`, which
            // refuses anything but http, https and mailto.
            "openLink" => {
                let url = params.get("url").and_then(Json::as_str).unwrap_or_default().to_string();
                Dialog::form(
                    "openLink",
                    "Open Hyperlink",
                    "link.open",
                    vec![Note(format!(
                        "{}\n\n{url}",
                        app.ui.language.tr("This workbook asks to open the address below. Links can lead to harmful sites or start other programs: open it only if you trust the workbook.")
                    ))],
                    json!({"url": url}),
                )
            }
            "insertLink" => Dialog::form(
                "insertLink",
                "Insert Hyperlink",
                "insert.link",
                vec![
                    Text { key: "text", label: "Display:" },
                    Text { key: "target", label: "Link to (web address, e-mail or Sheet!A1):" },
                    Text { key: "tooltip", label: "ScreenTip:" },
                ],
                json!({"target": "https://"}),
            ),
            "sparkline" => Dialog::form(
                "sparkline",
                "Create Sparklines",
                "insert.sparkline",
                vec![
                    Text { key: "range", label: "Data Range:" },
                    Text { key: "location", label: "Location Range:" },
                    Check { key: "markers", label: "Markers" },
                ],
                json!({"range": sel, "location": active, "type": p("type")}),
            ),
            "headerFooter" => Dialog::form(
                "headerFooter",
                "Header & Footer",
                "pageLayout.headerFooter",
                vec![
                    Text { key: "header", label: "Header (&L left, &C center, &R right; &P page, &N pages, &D date, &A sheet):" },
                    Text { key: "footer", label: "Footer:" },
                ],
                {
                    let sheet = app.session.active().and_then(|d| d.wb.active());
                    let (header, footer) = sheet.map(|s| (s.print.header.clone(), s.print.footer.clone())).unwrap_or_default();
                    json!({"header": header, "footer": footer})
                },
            ),
            "pageSetup" => {
                // Opens on the active sheet's saved margins and print options, so OK without edits
                // rewrites them unchanged.
                let print = app.session.active().and_then(|d| d.wb.active()).map(|s| s.print.clone()).unwrap_or_default();
                // Round off f32 noise so the form shows 0.1, not 0.10000000149.
                let [left, right, top, bottom, header, footer] = print.margins.map(|v| (f64::from(v) * 1e4).round() / 1e4);
                Dialog::form(
                    "pageSetup",
                    "Page Setup",
                    "pageLayout.pageSetup",
                    vec![
                        Number { key: "left", label: "Left margin (in):" },
                        Number { key: "right", label: "Right margin (in):" },
                        Number { key: "top", label: "Top margin (in):" },
                        Number { key: "bottom", label: "Bottom margin (in):" },
                        Number { key: "header", label: "Header (in):" },
                        Number { key: "footer", label: "Footer (in):" },
                        Choice {
                            key: "pageOrder",
                            label: "Page order:",
                            options: vec![("downThenOver", "Down, then over"), ("overThenDown", "Over, then down")],
                        },
                        Check { key: "blackAndWhite", label: "Black and white" },
                        Check { key: "draft", label: "Draft quality" },
                    ],
                    json!({
                        "left": left, "right": right, "top": top, "bottom": bottom, "header": header, "footer": footer,
                        "pageOrder": print.page_order.id(),
                        "blackAndWhite": print.black_and_white,
                        "draft": print.draft,
                    }),
                )
            }
            "textToColumns" => Dialog::form(
                "textToColumns",
                "Convert Text to Columns",
                "data.textToColumns",
                vec![
                    Check { key: "tab", label: "Tab" },
                    Check { key: "semicolon", label: "Semicolon" },
                    Check { key: "comma", label: "Comma" },
                    Check { key: "space", label: "Space" },
                    Text { key: "other", label: "Other:" },
                    Check { key: "treatConsecutive", label: "Treat consecutive delimiters as one" },
                    Text { key: "destination", label: "Destination:" },
                ],
                json!({"tab": true, "comma": true, "destination": active}),
            ),
            "removeDuplicates" => {
                // The dialog's command is the read-only check; removal is the form's separate
                // armed confirm. A caller that names a range/header opens it prefilled.
                let range =
                    p("range").as_str().filter(|r| !r.trim().is_empty()).map(str::to_string).unwrap_or_else(|| remove_duplicates_range(app, &sel));
                let header = p("header").as_bool().unwrap_or(true);
                let fields = remove_duplicates_fields(app, &range, header);
                let values = remove_duplicates_values(&fields, &range, header);
                Dialog::form("removeDuplicates", "Remove Duplicates", "data.checkDuplicates", fields, values)
            }
            "advancedFilter" => {
                let list = app
                    .session
                    .active()
                    .and_then(|d| d.wb.active().map(|sh| cella_engine::selection::current_region(sh, d.selection.active).a1()))
                    .unwrap_or(sel.clone());
                let mut d = Dialog::form(
                    "advancedFilter",
                    "Advanced Filter",
                    "data.advancedFilter",
                    vec![],
                    json!({"action": "inPlace", "range": list, "criteria": "", "copyTo": "", "unique": false}),
                );
                for key in ["action", "range", "criteria", "copyTo", "unique"] {
                    if let Some(value) = params.get(key) {
                        d.set_value(key, value.clone());
                    }
                }
                d
            }
            "goalSeek" => Dialog::custom("goalSeek", "Goal Seek", json!({"set": active, "to": "0", "changing": ""})),
            "forecastSheet" => Dialog::form(
                "forecastSheet",
                "Create Forecast Worksheet",
                "data.forecastSheet",
                vec![
                    Text { key: "timeline", label: "Timeline range (blank: first column of the selection):" },
                    Text { key: "values", label: "Values range (blank: second column of the selection):" },
                    Text { key: "end", label: "Forecast end (date or number; blank: a third of the history):" },
                    Text { key: "forecastStart", label: "Forecast start (a date or number in the history; blank: after the last point):" },
                    Check { key: "confidenceInterval", label: "Confidence interval" },
                    Text { key: "confidence", label: "Confidence level (%):" },
                    Text { key: "seasonality", label: "Seasonality (auto, 0 for none, or a season length):" },
                    Choice {
                        key: "fillMissing",
                        label: "Fill missing points using",
                        options: vec![("interpolate", "Interpolation"), ("zeros", "Zeros")],
                    },
                    Choice {
                        key: "aggregate",
                        label: "Aggregate duplicates using",
                        options: vec![
                            ("average", "Average"),
                            ("count", "Count"),
                            ("counta", "CountA"),
                            ("max", "Max"),
                            ("median", "Median"),
                            ("min", "Min"),
                            ("sum", "Sum"),
                        ],
                    },
                    Check { key: "statistics", label: "Include forecast statistics" },
                    Choice { key: "chart", label: "Chart", options: vec![("line", "Line chart"), ("column", "Column chart")] },
                ],
                json!({"confidenceInterval": true, "confidence": "95", "seasonality": "auto", "fillMissing": "interpolate", "aggregate": "average", "chart": "line"}),
            ),
            "analysisToolPak" => {
                // Opened with a known `tool`, it goes straight to that tool's form.
                let tool = params.get("tool").and_then(Json::as_str).unwrap_or("");
                let mut d = Dialog::custom("analysisToolPak", "Data Analysis", json!({"tool": "", "pick": tool}));
                if cella_engine::cmd::analysis::TOOLS.iter().any(|(id, _)| *id == tool) {
                    d.values = toolpak_defaults(&sel, tool);
                }
                d.command = Some("data.analysisToolPak");
                d
            }
            "solver" => {
                // Starts from the sheet's saved model, else the active cell as objective.
                let saved = app.session.active().and_then(|doc| cella_engine::cmd::solver::saved_model(&doc.wb, doc.wb.active_sheet));
                // The Solver Options the command already takes are on the form, so a headless
                // call and the dialog describe the same model.
                let mut values = json!({"objective": active, "goal": "max", "value": "0", "variables": "", "constraints": [], "nonNegative": true, "method": "grg",
                    "populationSize": 100, "mutationRate": 0.075, "randomSeed": 0, "convergence": 0.0001,
                    "generationsWithoutImprovement": 50, "requireBounds": true, "maxEvaluations": 20000, "integerOptimality": 0});
                if let (Some(m), Some(v)) = (saved.as_ref().and_then(Json::as_object), values.as_object_mut()) {
                    for (k, x) in m {
                        v.insert(k.clone(), if k == "value" { json!(x.to_string()) } else { x.clone() });
                    }
                }
                if let Some(v) = values.as_object_mut() {
                    v.insert("newOp".into(), json!("<="));
                }
                let mut d = Dialog::custom("solver", "Solver Parameters", values);
                d.command = Some("data.solver");
                d
            }
            "solverResults" => Dialog::custom("solverResults", "Solver Results", params.clone()),
            "subtotal" => Dialog::form(
                "subtotal",
                "Subtotal",
                "data.subtotal",
                vec![
                    Text { key: "groupBy", label: "At each change in (column letter):" },
                    Choice {
                        key: "function",
                        label: "Use function",
                        options: vec![
                            ("sum", "Sum"),
                            ("count", "Count"),
                            ("average", "Average"),
                            ("max", "Max"),
                            ("min", "Min"),
                            ("product", "Product"),
                        ],
                    },
                    Text { key: "columnsText", label: "Add subtotal to (columns, e.g. C,D):" },
                ],
                json!({"groupBy": "A", "function": "sum"}),
            ),
            "zoom" => {
                // The current zoom is pre-selected (Custom when it matches no preset). Fit
                // selection needs the grid's size, so it is captured here for `view.zoomToSelection`.
                let zoom = app.session.active().and_then(|d| d.wb.active().map(|s| s.zoom)).unwrap_or(100);
                let view = app.grid.cells_rect.unwrap_or(egui::Rect::from_min_size(egui::pos2(0.0, 0.0), vec2(1200.0, 700.0)));
                Dialog::form(
                    "zoom",
                    "Zoom",
                    "view.zoom",
                    vec![],
                    json!({"percent": zoom, "preset": zoom_preset(zoom as f64), "viewWidth": view.width(), "viewHeight": view.height()}),
                )
            }
            "defineName" => {
                // Name Manager › Edit… passes the name being edited (`oldName`, `oldScope`) and
                // its current fields; New… and Define Name start from the selection.
                let editing = params.get("oldName").and_then(Json::as_str).is_some();
                let selection = app
                    .session
                    .active()
                    .and_then(|d| d.wb.active().map(|s| format!("={}!{}", cella_engine::formula::quote_sheet(&s.name), abs(&d.selection.current()))));
                let mut defaults = json!({"scope": "Workbook", "refersTo": selection});
                for key in ["name", "scope", "comment", "refersTo", "oldName", "oldScope"] {
                    if let Some(v) = params.get(key).filter(|v| v.is_string()) {
                        defaults[key] = v.clone();
                    }
                }
                Dialog::form(
                    "defineName",
                    if editing { "Edit Name" } else { "New Name" },
                    "formulas.defineName",
                    vec![
                        Text { key: "name", label: "Name:" },
                        Text { key: "scope", label: "Scope (Workbook or sheet name):" },
                        Text { key: "comment", label: "Comment:" },
                        Text { key: "refersTo", label: "Refers to:" },
                    ],
                    defaults,
                )
            }
            "tableResize" => {
                let (table, range) = app
                    .session
                    .active()
                    .and_then(|d| {
                        let sh = d.wb.active()?;
                        let t = sh.table_at(d.selection.active)?;
                        Some((t.name.clone(), t.range.a1()))
                    })
                    .unwrap_or_default();
                Dialog::form(
                    "tableResize",
                    "Resize Table",
                    "table.resize",
                    vec![Text { key: "range", label: "New range for the table:" }],
                    json!({"table": table, "range": range}),
                )
            }
            "dataValidation" => {
                // The entry point may name the rule it opens on: the dropdown-list button starts
                // on a list (Source + dropdown), the Data Validation button on the cell's rule.
                let defs = validation_defaults(app);
                let ty = p("type").as_str().map(str::to_string).unwrap_or_else(|| defs["type"].as_str().unwrap_or("any").to_string());
                let op = defs["operator"].as_str().unwrap_or("between").to_string();
                let mut defs = defs;
                // A stored list rule's Source reads back into the field: a quoted literal
                // (manual list) loses its outer quotes, a stored reference keeps its text
                // without `=`, and an unrecognised source stays as shown (List mode). With
                // no list rule stored — a plain cell, or a number/date rule this entry point
                // opens as a list — the Source starts empty in manual mode: the old rule's
                // formula1 is a bound for its own kind, never a list source. Non-list rules
                // keep formula1 as-is.
                let mut list_manual = true;
                if ty == "list" {
                    let stored_is_list = defs.get("type").and_then(Json::as_str) == Some("list");
                    let stored = if stored_is_list { defs.get("formula1").and_then(Json::as_str).unwrap_or("").to_string() } else { String::new() };
                    let (shown, manual) = list_source::source_fields(&stored);
                    list_manual = manual;
                    if let Some(m) = defs.as_object_mut() {
                        // The Source key is always present on a list dialog (empty when
                        // nothing is stored): its field opens blank, never pre-filled.
                        m.insert("formula1".into(), json!(shown));
                        m.remove("formula2");
                    }
                }
                let mut d = Dialog::form("dataValidation", "Data Validation", "data.validation", data_validation_fields(&ty, &op), defs);
                d.values.insert("type".into(), json!(ty));
                d.list_manual = list_manual;
                d.list_normalize = true;
                // Lock every selected area and the document/worksheet the dialog was opened
                // on: a later selection change cannot move the rule, and a sheet switch is
                // refused at confirm instead of writing the sheetless range elsewhere.
                d.vrange = app.session.active().map(|doc| doc.selection.a1());
                d.validation_target = current_validation_identity(app);
                d
            }
            "cfQuick" => {
                let ty = p("type").as_str().unwrap_or("cellIs").to_string();
                let title = p("title").as_str().unwrap_or("Conditional Formatting").to_string();
                let mut fields = vec![];
                match ty.as_str() {
                    "cellIs" => {
                        fields.push(Text { key: "value", label: "Format cells that are (value):" });
                        if p("operator").as_str() == Some("between") {
                            fields.push(Text { key: "value2", label: "and:" });
                        }
                    }
                    "containsText" => fields.push(Text { key: "text", label: "Format cells that contain the text:" }),
                    "timePeriod" => fields.push(Choice {
                        key: "period",
                        label: "Format cells that contain a date occurring:",
                        options: vec![
                            ("yesterday", "Yesterday"),
                            ("today", "Today"),
                            ("tomorrow", "Tomorrow"),
                            ("last7Days", "In the last 7 days"),
                            ("lastWeek", "Last week"),
                            ("thisWeek", "This week"),
                            ("nextWeek", "Next week"),
                            ("lastMonth", "Last month"),
                            ("thisMonth", "This month"),
                            ("nextMonth", "Next month"),
                        ],
                    }),
                    _ => fields.push(Text { key: "formula", label: "Format values where this formula is true:" }),
                }
                fields.push(Choice {
                    key: "preset",
                    label: "with",
                    options: vec![
                        ("lightRedFillDarkRedText", "Light Red Fill with Dark Red Text"),
                        ("yellowFillDarkYellowText", "Yellow Fill with Dark Yellow Text"),
                        ("greenFillDarkGreenText", "Green Fill with Dark Green Text"),
                        ("lightRedFill", "Light Red Fill"),
                        ("redText", "Red Text"),
                        ("redBorder", "Red Border"),
                    ],
                });
                let mut d = Dialog::form(
                    "cfQuick",
                    &title,
                    "home.conditionalFormat",
                    fields,
                    json!({"preset": "lightRedFillDarkRedText", "period": "today"}),
                );
                d.values.insert("type".into(), json!(ty));
                d.values.insert("operator".into(), p("operator"));
                d
            }
            "formatCells" => {
                let mut d = Dialog::custom("formatCells", "Format Cells", json!({}));
                d.tab = p("tab").as_str().unwrap_or("Number").to_string();
                if let Ok(st) = app.session.run("cell.get", json!({})) {
                    let style = st["style"].clone();
                    d.format_original_style = serde_json::from_value(style.clone()).ok();
                    d.values.insert("style".into(), style);
                }
                d
            }
            "insertFunction" => Dialog::custom("insertFunction", "Formula Builder", json!({"category": "Most Recently Used"})),
            "find" => {
                let mut d = Dialog::custom("find", "Find and Replace", json!({"what": "", "with": "", "within": "sheet", "lookIn": "formulas"}));
                d.tab = if p("replace").as_bool() == Some(true) { "Replace".into() } else { "Find".into() };
                d
            }
            "goTo" => Dialog::custom("goTo", "Go To", json!({"reference": ""})),
            "pivotCalculatedField" => Dialog::form(
                "pivotCalculatedField",
                "Insert Calculated Field",
                "pivot.calculatedField",
                vec![Text { key: "name", label: "Name:" }, Text { key: "formula", label: "Formula:" }],
                json!({"pivot": p("pivot"), "name": p("name"), "formula": p("formula")}),
            ),
            "goToSpecial" => Dialog::form(
                "goToSpecial",
                "Go To Special",
                "edit.goToSpecial",
                vec![Choice {
                    key: "kind",
                    label: "Select",
                    options: vec![
                        ("blanks", "Blanks"),
                        ("constants", "Constants"),
                        ("formulas", "Formulas"),
                        ("notes", "Notes"),
                        ("errors", "Errors"),
                        ("numbers", "Numbers"),
                        ("text", "Text"),
                        ("currentRegion", "Current region"),
                        ("lastCell", "Last cell"),
                        ("visible", "Visible cells only"),
                        ("conditionalFormats", "Conditional formats"),
                        ("dataValidation", "Data validation"),
                    ],
                }],
                json!({"kind": "blanks"}),
            ),
            "sort" => {
                // Seed "Sort by" from the column the user is actually in (#1906). The range
                // and header the engine picked (the surrounding region, or the side of the
                // Sort Warning the user chose) ride along: the dialog sorts that range and
                // starts its header tick where the engine guessed it.
                let col = app.session.active().map(|d| cella_engine::core::col_to_letters(d.selection.active.col)).unwrap_or_else(|| "A".into());
                let mut d = Dialog::custom(
                    "sort",
                    "Sort",
                    json!({"header": p("header").as_bool().unwrap_or(true), "levels": [{"column": col, "order": "asc"}]}),
                );
                if let Some(range) = p("range").as_str() {
                    d.values.insert("range".into(), json!(range));
                }
                d
            }
            // Asked before an interactive sort of only part of the surrounding data: the
            // pending command and both ranges come from the engine, expanding is the
            // default, and cancelling runs nothing at all.
            "sortWarning" => Dialog::custom(
                "sortWarning",
                "Sort Warning",
                json!({
                    "expand": true,
                    "command": p("command"),
                    "pending": p("pending"),
                    "selectionRange": p("selectionRange"),
                    "expandedRange": p("expandedRange"),
                    "multiBlock": p("multiBlock"),
                }),
            ),
            "sqlQuery" => {
                let mut d = Dialog::custom("sqlQuery", "SQL", json!({"to": "Query", "at": "A1"}));
                if let Some(obj) = params.as_object() {
                    for (k, v) in obj {
                        // `name` in ui.dialog params is the dialog's id, not the SQL query's name.
                        if k != "name" {
                            d.values.insert(k.clone(), v.clone());
                        }
                    }
                }
                d
            }
            "compareRanges" => Dialog::form(
                "compareRanges",
                "Compare Ranges",
                "data.compareRanges",
                vec![
                    Text { key: "left", label: "First range:" },
                    Text { key: "right", label: "Second range:" },
                    Choice {
                        key: "mode",
                        label: "Compare",
                        options: vec![("rows", "Rows: what one list has and the other does not"), ("cells", "Cells: the same layout, side by side")],
                    },
                    Text { key: "to", label: "Report sheet (leave empty to only mark):" },
                ],
                json!({"left": sel, "right": "", "mode": "rows", "to": ""}),
            ),
            "nameManager" => Dialog::custom("nameManager", "Name Manager", json!({})),
            "editLinks" => Dialog::custom("editLinks", "Edit Links", json!({})),
            "manageRules" => Dialog::custom("manageRules", "Conditional Formatting Rules Manager", json!({})),
            "commandSearch" => {
                // Ctrl+Q passes {"quickAnalysis": true}: carried in values, the search's
                // first frame consumes it and switches to the panel (see command_search).
                let mut d = Dialog::custom("commandSearch", "Search Commands", json!({}));
                if p("quickAnalysis").as_bool() == Some(true) {
                    d.values.insert("quickAnalysis".into(), json!(true));
                }
                d
            }
            "agents" => Dialog::custom("agents", "Agent Control", json!({})),
            "fromWeb" => Dialog::custom("fromWeb", "From Web", json!({"url": ""})),
            "fromDatabase" => Dialog::custom("fromDatabase", "From Database", json!({"path": "", "sql": "SELECT * FROM "})),
            "about" => {
                let mut d = Dialog::custom("about", "About Cella", json!({}));
                d.tab = match p("tab").as_str() {
                    Some(t @ ("Contributors" | "Models")) => t.to_string(),
                    _ => "About".into(),
                };
                d
            }
            "insertChart" => {
                // Insert › Charts: every chart type for the selected data, with previews.
                let mut d = Dialog::custom("insertChart", "Insert Chart", json!({}));
                d.tab = "All Charts".into();
                select_chart(&mut d, 0);
                d
            }
            "selectData" => {
                // Chart Design › Select Data: data range, series to keep, category axis labels.
                let id = p("chart").as_u64();
                let found = app.session.active().and_then(|doc| {
                    let si = doc.wb.active_sheet;
                    let sh = doc.wb.sheet(si)?;
                    let ch = sh.charts.iter().find(|c| Some(u64::from(c.id)) == id)?;
                    let data = cella_chart::resolve(&doc.wb, si, ch);
                    let names: Vec<String> = data.series.iter().map(|x| x.name.clone()).collect();
                    let cats = ch.series.first().and_then(|x| x.categories.clone()).unwrap_or_default();
                    Some((ch.source.clone().unwrap_or_default(), cats, names))
                });
                let Some((range, cats, names)) = found else {
                    app.message = Some(("Select Data".into(), "Select a chart first.".into()));
                    return None;
                };
                let eq = |t: &str| if t.is_empty() { String::new() } else { format!("={t}") };
                Dialog::custom(
                    "selectData",
                    "Select Data Source",
                    json!({"chart": id, "range": eq(&range), "range0": eq(&range), "categories": eq(&cats), "categories0": eq(&cats), "names": names, "remove": []}),
                )
            }
            "journal" => Dialog::custom("journal", "Action Journal", json!({})),
            "macros" => {
                let mut d = Dialog::custom("macros", "Macros", json!({}));
                d.result = app.session.run("view.macros", json!({})).ok();
                d
            }
            "statistics" => {
                let mut d = Dialog::custom("statistics", "Workbook Statistics", json!({}));
                d.result = app.session.run("review.workbookStatistics", json!({})).ok();
                d
            }
            "accessibility" => {
                let mut d = Dialog::custom("accessibility", "Accessibility", json!({}));
                d.result = app.session.run("review.checkAccessibility", json!({})).ok();
                d
            }
            "errorChecking" => {
                let mut d = Dialog::custom("errorChecking", "Error Checking", json!({}));
                d.result = app.session.run("formulas.errorChecking", json!({})).ok();
                d
            }
            "evaluateFormula" => {
                let mut d = Dialog::custom("evaluateFormula", "Evaluate Formula", json!({}));
                d.result = app.session.run("formulas.evaluateFormula", json!({})).ok();
                d
            }
            "spelling" => {
                let mut d = Dialog::custom("spelling", "Spelling", json!({}));
                d.result = Some(app.session.run("review.spelling", json!({})).unwrap_or_else(|e| json!({"error": e})));
                d
            }
            "chartTitle" => Dialog::form(
                "chartTitle",
                "Chart Title",
                "chart.set",
                vec![
                    Text { key: "title", label: "Title:" },
                    Text { key: "xTitle", label: "Horizontal axis title:" },
                    Text { key: "yTitle", label: "Vertical axis title:" },
                ],
                json!({"chart": p("chart")}),
            ),
            "moveChart" => {
                // Chart Design ▸ Move Chart: the chart onto a chart sheet of its own ("New sheet"),
                // or a chart sheet's chart back onto a worksheet as a floating object ("Object in").
                // The chart's state decides which choice is proposed, as in Excel.
                let doc = app.session.active()?;
                let active = doc.wb.active_sheet;
                let chart_sheet = doc.wb.active().is_some_and(|s| s.is_chart_sheet());
                let wanted = p("chart").as_u64().and_then(|id| u32::try_from(id).ok()).or(app.selected_chart);
                let chart = doc.wb.active().and_then(|sh| {
                    if chart_sheet { sh.chart_sheet_chart().map(|c| c.id) } else { wanted.filter(|id| sh.charts.iter().any(|c| c.id == *id)) }
                });
                // Objects land on a worksheet: a chart sheet holds its own chart and no objects, so
                // it is never offered. The proposed one is the command's own default — the nearest
                // worksheet before the chart sheet.
                let sheets: Vec<String> = doc.wb.sheets.iter().filter(|s| !s.is_chart_sheet()).map(|s| s.name.clone()).collect();
                let sheet = if chart_sheet {
                    (0..active).rev().find_map(|i| doc.wb.sheet(i).filter(|s| !s.is_chart_sheet()).map(|s| s.name.clone()))
                } else {
                    doc.wb.sheet(active).filter(|s| !s.is_chart_sheet()).map(|s| s.name.clone())
                }
                .or_else(|| sheets.first().cloned())
                .unwrap_or_default();
                let name = doc.wb.next_chart_sheet_name();
                let Some(chart) = chart else {
                    app.message = Some(("Move Chart".into(), "Select a chart first.".into()));
                    return None;
                };
                let mut d = Dialog::custom(
                    "moveChart",
                    "Move Chart",
                    json!({
                        "where": if chart_sheet { "object" } else { "newSheet" },
                        "name": name,
                        "sheet": sheet,
                        "chart": chart,
                    }),
                );
                d.command = Some(if chart_sheet { "chart.moveToObject" } else { "chart.moveToSheet" });
                d
            }
            "insertPicture" => {
                let placement = params.get("placement").and_then(Json::as_str).unwrap_or("overCells");
                let mut dialog = Dialog::form(
                    "insertPicture",
                    if placement == "cell" { "Place Picture in Cell" } else { "Place Picture over Cells" },
                    "insert.picture",
                    vec![],
                    json!({"path": "", "placement": placement, "at": active}),
                );
                dialog.picture_target = app.view_key();
                dialog
            }
            "pickList" => Dialog::custom("pickList", "Pick From List", json!({})),
            "saveCopy" => Dialog::custom("saveCopy", "Save a Copy", json!({"format": p("format")})),
            "saveChanges" => Dialog::custom("saveChanges", "Save Changes?", json!({"title": p("title"), "quit": p("quit")})),
            "start" => Dialog::custom("start", "Cella", json!({})),
            "comments" => {
                app.grid.pane = None;
                app.run_or_alert("review.showComments", json!({"on": true}));
                return None;
            }
            "watch" | "selectionPane" | "formatChart" => {
                app.grid.pane = Some(
                    match name {
                        "watch" => "watch",
                        "selectionPane" => "selection",
                        _ => "formatChart",
                    }
                    .into(),
                );
                return None;
            }
            _ => return None,
        };
        // Sort and its warning lock the document, worksheet, revision and selection they
        // opened on: their ranges name no sheet, so a confirm after any of those moved
        // would sort somewhere else (see `sort_scope_error`).
        if matches!(d.name.as_str(), "sort" | "sortWarning") {
            d.sort_scope = current_validation_identity(app).map(|(uid, sheet, revision)| (uid, sheet, revision, sort_sel.clone()));
        }
        Some(d)
    }
}

#[cfg(test)]
mod data_validation_tests {
    use super::*;

    #[test]
    fn list_uses_one_source_and_does_not_submit_a_second_list() {
        let fields = data_validation_fields("list", "between");
        assert!(fields.iter().any(|f| matches!(f, Field::Text { key: "formula1", label: "Source:" })));
        assert!(!fields.iter().any(|f| matches!(f, Field::Text { key: "formula2", .. } | Field::Choice { key: "operator", .. })));

        let dialog = Dialog::form(
            "dataValidation",
            "Data Validation",
            "data.validation",
            fields,
            json!({"type": "list", "operator": "between", "formula1": "ABC,DEF", "formula2": "GHI,JKL", "dropdown": true}),
        );
        let params = build_params(&dialog);
        assert_eq!(params["formula1"], "ABC,DEF");
        assert!(params.get("formula2").is_none());
        assert!(params.get("operator").is_none());
    }

    #[test]
    fn only_between_operators_show_and_submit_two_bounds() {
        let two = data_validation_fields("whole", "between");
        assert!(two.iter().any(|f| matches!(f, Field::Text { key: "formula2", label: "Maximum:" })));
        let one = data_validation_fields("date", "lessOrEqual");
        assert!(one.iter().any(|f| matches!(f, Field::Text { key: "formula1", label: "End date:" })));
        assert!(!one.iter().any(|f| matches!(f, Field::Text { key: "formula2", .. })));

        let dialog = Dialog::form(
            "dataValidation",
            "Data Validation",
            "data.validation",
            one,
            json!({"type": "date", "operator": "lessOrEqual", "formula1": "2026-10-12", "formula2": "2030-01-01"}),
        );
        let params = build_params(&dialog);
        assert_eq!(params["operator"], "lessOrEqual");
        assert_eq!(params["formula1"], "2026-10-12");
        assert!(params.get("formula2").is_none());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remove_duplicates_prefills_the_selection_and_submits_the_edited_range() {
        let mut session = cella_engine::Session::default();
        session.new_workbook();
        session.execute("selection.set", json!({"range": "B2:C5"})).unwrap();
        let mut app = SheetApp::new(session, Default::default());
        let mut dialog = Dialog::open(&mut app, "removeDuplicates", json!({})).unwrap();
        assert_eq!(dialog.values.get("range"), Some(&json!("B2:C5")));
        assert!(dialog.fields.iter().any(|field| matches!(field, Field::Text { key: "range", .. })));
        assert_eq!(build_params(&dialog)["range"], "B2:C5");
        dialog.set_value("range", json!("D2:E6"));
        assert_eq!(build_params(&dialog)["range"], "D2:E6");
    }

    #[test]
    fn remove_duplicates_with_only_the_cursor_prefills_the_current_region() {
        let mut session = cella_engine::Session::default();
        session.new_workbook();
        session.execute("range.setValues", json!({"range": "B2:C4", "values": [["a", 1], ["a", 1], ["b", 2]]})).unwrap();
        session.execute("selection.set", json!({"range": "C3"})).unwrap();
        let mut app = SheetApp::new(session, Default::default());
        let dialog = Dialog::open(&mut app, "removeDuplicates", json!({})).unwrap();
        assert_eq!(dialog.values.get("range"), Some(&json!("B2:C4")));
    }

    #[test]
    fn remove_duplicates_opens_on_check_not_delete_dupes7291() {
        // The dialog's own command is the read-only check: confirming it can only report.
        // Deletion is reached only through the form's explicit armed confirm.
        let mut session = cella_engine::Session::default();
        session.new_workbook();
        session.execute("selection.set", json!({"range": "B2:C5"})).unwrap();
        let mut app = SheetApp::new(session, Default::default());
        let dialog = Dialog::open(&mut app, "removeDuplicates", json!({})).unwrap();
        assert_eq!(dialog.command, Some("data.checkDuplicates"));
        // A menu-style caller that names its area opens the same dialog prefilled with it.
        let named = Dialog::open(&mut app, "removeDuplicates", json!({"range": "D2:E6", "header": false})).unwrap();
        assert_eq!(named.command, Some("data.checkDuplicates"));
        assert_eq!(named.values.get("range"), Some(&json!("D2:E6")));
        assert_eq!(named.values.get("header"), Some(&json!(false)));
    }

    #[test]
    fn data_validation_opens_on_the_rule_of_the_active_cell() {
        let mut session = cella_engine::Session::default();
        session.new_workbook();
        let mut app = SheetApp::new(session, Default::default());
        app.run("data.validation", json!({"range": "A1", "type": "whole", "operator": "greater", "formula1": "5"})).unwrap();
        let d = Dialog::open(&mut app, "dataValidation", json!({})).unwrap();
        assert_eq!(d.values["type"], "whole");
        assert_eq!(d.values["operator"], "greater");
        assert_eq!(d.values["formula1"], "5");
        // OK without edits keeps the rule: 6 is accepted, 4 is rejected.
        app.run(d.command.unwrap(), build_params(&d)).unwrap();
        let doc = app.session.active().unwrap();
        let at = cella_engine::core::CellRef::new(0, 0);
        assert!(cella_engine::cmd::data::check_validation(&doc.wb, 0, at, "6").is_none());
        assert!(cella_engine::cmd::data::check_validation(&doc.wb, 0, at, "4").is_some());
    }

    #[test]
    fn data_validation_opens_on_the_rule_its_entry_names() {
        let mut session = cella_engine::Session::default();
        session.new_workbook();
        let mut app = SheetApp::new(session, Default::default());
        // The Data Validation button: no rule on the cell, so Any value (Excel's opener), and
        // nothing to ask for.
        let d = Dialog::open(&mut app, "dataValidation", json!({})).unwrap();
        assert_eq!(d.values["type"], "any");
        assert!(d.values.get("formula1").is_none());
        // The dropdown-list entry: the same dialog, opened on a list, with its Source field.
        let list = Dialog::open(&mut app, "dataValidation", json!({"type": "list"})).unwrap();
        assert_eq!(list.values["type"], "list");
        assert!(list.fields.iter().any(|f| matches!(f, Field::Text { key, .. } if *key == "formula1")));
    }

    #[test]
    fn validate_does_not_rewrite_the_draft_source() {
        let mut session = cella_engine::Session::default();
        session.new_workbook();
        let mut app = SheetApp::new(session, Default::default());
        let mut d = Dialog::open(&mut app, "dataValidation", json!({"type": "list"})).unwrap();
        d.set_value("formula1", json!("a,b"));
        d.validate().unwrap();
        assert_eq!(d.values["formula1"], "a,b", "validate checks the draft, it does not encode it");
        d.validate().unwrap();
        assert_eq!(d.values["formula1"], "a,b", "a second validate sees the same draft");
        d.set_value("formula1", json!("=D1:D3"));
        assert!(!d.list_manual, "a reference source selects cell-range mode");
        d.validate().unwrap();
        assert_eq!(d.values["formula1"], "=D1:D3", "the leading = stays in the draft until build_params");
    }

    #[test]
    fn list_dialog_on_a_plain_cell_opens_on_an_empty_manual_source() {
        let mut session = cella_engine::Session::default();
        session.new_workbook();
        let mut app = SheetApp::new(session, Default::default());
        let d = Dialog::open(&mut app, "dataValidation", json!({"type": "list"})).unwrap();
        assert_eq!(d.values["type"], "list");
        assert!(d.list_manual, "an empty list starts as manual entry, not cell range");
        assert_eq!(d.values.get("formula1").cloned(), Some(json!("")), "the Source opens present but empty");
    }

    #[test]
    fn a_number_rule_does_not_leak_into_a_list_opened_on_it() {
        let mut session = cella_engine::Session::default();
        session.new_workbook();
        let mut app = SheetApp::new(session, Default::default());
        app.run("data.validation", json!({"range": "A1", "type": "whole", "operator": "greater", "formula1": "5"})).unwrap();
        let list = Dialog::open(&mut app, "dataValidation", json!({"type": "list"})).unwrap();
        assert_eq!(list.values["type"], "list");
        assert!(list.list_manual, "the list starts manual and empty");
        assert_eq!(list.values.get("formula1").cloned(), Some(json!("")), "the bound `5` is not a list source");
        // The plain opener still shows the number rule exactly as stored.
        let whole = Dialog::open(&mut app, "dataValidation", json!({})).unwrap();
        assert_eq!(whole.values["type"], "whole");
        assert_eq!(whole.values["formula1"], "5");
    }

    #[test]
    fn switching_allow_across_list_clears_the_other_kinds_formula() {
        let mut session = cella_engine::Session::default();
        session.new_workbook();
        let mut app = SheetApp::new(session, Default::default());
        app.run("data.validation", json!({"range": "A1", "type": "whole", "operator": "greater", "formula1": "5"})).unwrap();
        let mut d = Dialog::open(&mut app, "dataValidation", json!({})).unwrap();
        assert_eq!(d.values["type"], "whole");
        d.set_value("type", json!("list"));
        assert!(d.list_manual, "switching to List defaults to manual entry");
        assert_eq!(d.values.get("formula1").cloned(), None, "the old bound does not become the Source");
        d.set_value("formula1", json!("a,b"));
        d.set_value("type", json!("whole"));
        assert_eq!(d.values.get("formula1").cloned(), None, "the list text does not become a number bound");
    }
}
