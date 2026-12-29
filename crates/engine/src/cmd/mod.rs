//! The command registry. Ids follow Excel's ribbon (`home.bold`, `insert.chart`,
//! `data.sortAscending`) plus primitive editing commands (`cell.set`, `selection.set`).

pub mod analysis;
pub mod chart;
pub mod compare;
pub mod controls;
pub mod data;
pub mod draw;
pub mod edit;
pub mod ext;
pub mod extra;
pub mod file;
pub mod forecast;
pub mod format;
pub mod formulas;
pub mod insert;
pub mod inspect;
pub mod links;
pub mod macros;
pub mod model;
pub mod pivot;
pub mod print;
pub mod query;
pub mod review;
pub mod sheet;
pub mod slicer;
pub mod solver;
pub mod spelling;
pub mod sql;
pub mod stash;
pub mod view;
pub mod whatif;
pub mod wordart;

use cella_calc::Key;
use cella_core::{CellRef, RangeRef};
use cella_model::Workbook;
use serde::Serialize;
use serde_json::Value as Json;

use crate::{DocState, EngineError, Result, Selection, Session};

pub type Run = fn(&mut Session, &Json) -> Result<Json>;
pub type Enabled = fn(&Session) -> std::result::Result<(), String>;

pub struct CommandSpec {
    pub id: &'static str,
    pub label: &'static str,
    /// Ribbon/menu placement, e.g. `["Home", "Font"]`. Empty = not in menus.
    pub menu: &'static [&'static str],
    pub shortcut: Option<&'static str>,
    pub params: &'static str,
    pub enabled: Enabled,
    pub run: Run,
    pub journal: bool,
    pub undoable: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct CommandInfo {
    pub id: &'static str,
    pub label: &'static str,
    pub menu: Vec<&'static str>,
    pub shortcut: Option<&'static str>,
    pub params: &'static str,
    pub enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disabled_reason: Option<String>,
}

impl CommandSpec {
    pub fn info(&self, s: &Session) -> CommandInfo {
        let e = (self.enabled)(s);
        CommandInfo {
            id: self.id,
            label: self.label,
            menu: self.menu.to_vec(),
            shortcut: self.shortcut,
            params: self.params,
            enabled: e.is_ok(),
            disabled_reason: e.err(),
        }
    }
}

/// Params that hold a secret: `password`, or a name ending in `Password`.
pub fn is_secret_param(key: &str) -> bool {
    key == "password" || key.ends_with("Password")
}

/// The longest string a journal entry keeps. A file.open from base64 carries the whole
/// workbook, so an entry without this cap held tens of megabytes alive for one open; a paste of
/// ten thousand rows is the same story. The entry still records that the parameter was there and
/// how big it was — what a replay cannot do is use the bytes.
pub const JOURNAL_MAX_STRING: usize = 64 * 1024;

/// The params as the journal records them: secret params are left out, so a password never
/// reaches the journal dialog, engine.journal or a recorded script (saved in the workbook),
/// and a string longer than JOURNAL_MAX_STRING is replaced by a marker that keeps its length.
/// Replaying such an entry runs the command without that param.
///
/// Takes the params by value — the journal entry owns them — so a tree with no secret key and
/// no oversized string moves straight through instead of being rebuilt: a bulk import's params
/// are tens of thousands of cells, and the per-command clone was the journal's largest cost.
pub fn journal_params(params: Json) -> Json {
    let kept = match params {
        Json::Object(o) if o.iter().any(|(k, _)| is_secret_param(k)) => Json::Object(o.into_iter().filter(|(k, _)| !is_secret_param(k)).collect()),
        other => other,
    };
    boxed_large_strings(kept)
}

/// Replaces every string longer than JOURNAL_MAX_STRING with "<omitted: N chars>", at any depth
/// (the base64 of a file, the values of a paste). Everything else is returned untouched — and
/// when no string is oversized, the tree that came in is the tree that goes out.
fn boxed_large_strings(v: Json) -> Json {
    if !holds_oversized_string(&v) {
        return v;
    }
    match v {
        Json::String(s) if s.len() > JOURNAL_MAX_STRING => Json::String(format!("<omitted: {} chars>", s.chars().count())),
        Json::Array(items) => Json::Array(items.into_iter().map(boxed_large_strings).collect()),
        Json::Object(map) => Json::Object(map.into_iter().map(|(k, v)| (k, boxed_large_strings(v))).collect()),
        other => other,
    }
}

/// Whether any string in the tree is longer than the journal keeps, so `boxed_large_strings`
/// only rebuilds a tree it actually has to.
fn holds_oversized_string(v: &Json) -> bool {
    match v {
        Json::String(s) => s.len() > JOURNAL_MAX_STRING,
        Json::Array(items) => items.iter().any(holds_oversized_string),
        Json::Object(map) => map.values().any(holds_oversized_string),
        _ => false,
    }
}

pub fn always(_: &Session) -> std::result::Result<(), String> {
    Ok(())
}
pub fn has_doc(s: &Session) -> std::result::Result<(), String> {
    s.active().map(|_| ()).ok_or_else(|| "no workbook open".into())
}
pub fn can_undo(s: &Session) -> std::result::Result<(), String> {
    has_doc(s)?;
    not_grouping(s)?;
    if s.active().is_some_and(|d| !d.undo.is_empty()) { Ok(()) } else { Err("nothing to undo".into()) }
}
pub fn can_redo(s: &Session) -> std::result::Result<(), String> {
    has_doc(s)?;
    not_grouping(s)?;
    if s.active().is_some_and(|d| !d.redo.is_empty()) { Ok(()) } else { Err("nothing to redo".into()) }
}
/// Undo and Redo wait while an undo group is open on the active document: the group is one step
/// until it ends or is rolled back, so undoing the steps it is made of would leave half of it.
fn not_grouping(s: &Session) -> std::result::Result<(), String> {
    if s.active().is_some_and(|d| s.in_group(d.uid)) { Err("finish or roll back the open undo group first".into()) } else { Ok(()) }
}
pub fn has_clipboard(s: &Session) -> std::result::Result<(), String> {
    has_doc(s)?;
    if s.clipboard.is_some() { Ok(()) } else { Err("the clipboard is empty".into()) }
}

macro_rules! cmd {
    ($id:literal, $label:literal, [$($m:literal),*], $sc:expr, $params:literal, $en:expr, $run:expr) => {
        $crate::cmd::CommandSpec { id: $id, label: $label, menu: &[$($m),*], shortcut: $sc, params: $params, enabled: $en, run: $run, journal: true, undoable: true }
    };
    (query $id:literal, $label:literal, [$($m:literal),*], $sc:expr, $params:literal, $en:expr, $run:expr) => {
        $crate::cmd::CommandSpec { id: $id, label: $label, menu: &[$($m),*], shortcut: $sc, params: $params, enabled: $en, run: $run, journal: false, undoable: false }
    };
    (noundo $id:literal, $label:literal, [$($m:literal),*], $sc:expr, $params:literal, $en:expr, $run:expr) => {
        $crate::cmd::CommandSpec { id: $id, label: $label, menu: &[$($m),*], shortcut: $sc, params: $params, enabled: $en, run: $run, journal: true, undoable: false }
    };
}
pub(crate) use cmd;

pub fn command_specs() -> &'static [CommandSpec] {
    static SPECS: std::sync::OnceLock<Vec<CommandSpec>> = std::sync::OnceLock::new();
    SPECS.get_or_init(|| {
        let mut v = Vec::new();
        v.extend(file::specs());
        v.extend(edit::specs());
        v.extend(format::specs());
        v.extend(sheet::specs());
        v.extend(insert::specs());
        v.extend(data::specs());
        v.extend(compare::specs());
        v.extend(sql::specs());
        v.extend(formulas::specs());
        v.extend(review::specs());
        v.extend(view::specs());
        v.extend(inspect::specs());
        v.extend(links::specs());
        v.extend(extra::specs());
        v.extend(self::macros::specs());
        v.extend(ext::specs());
        v.extend(query::specs());
        v.extend(model::specs());
        v.extend(chart::specs());
        v.extend(controls::specs());
        v.extend(draw::specs());
        v.extend(spelling::specs());
        v.extend(solver::specs());
        v.extend(pivot::specs());
        v.extend(slicer::specs());
        v.extend(whatif::specs());
        v.extend(forecast::specs());
        v.extend(analysis::specs());
        v.extend(print::specs());
        v.extend(wordart::specs());
        v
    })
}

pub fn find_command(id: &str) -> Option<&'static CommandSpec> {
    if let Some(spec) = command_specs().iter().find(|c| c.id == id) {
        return Some(spec);
    }
    // Commands registered by UI integration tests (pending keytips go live
    // the moment their command lands, with no table edit).
    test_commands().iter().find(|c| c.id == id).copied()
}

static TEST_COMMANDS: std::sync::Mutex<Vec<&'static CommandSpec>> = std::sync::Mutex::new(Vec::new());

/// Test-only: register an extra command so UI integration tests can prove a pending
/// keytip becomes live the moment its command lands (see crates/ui-egui/tests/keytips.rs).
/// Not part of the public API; harmless no-op for production callers who never call it.
#[doc(hidden)]
pub fn register_test_command(id: &'static str, run: Run) {
    // Leaked intentionally: test commands live for the whole process.
    let spec: &'static CommandSpec = Box::leak(Box::new(CommandSpec {
        id,
        label: id,
        menu: &[],
        shortcut: None,
        params: "",
        enabled: |_| Ok(()),
        run,
        journal: true,
        undoable: false,
    }));
    test_commands().push(spec);
}

fn test_commands() -> std::sync::MutexGuard<'static, Vec<&'static CommandSpec>> {
    #[allow(clippy::unwrap_used)] // a poisoned test registry has no meaningful recovery
    match TEST_COMMANDS.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

// ---------------------------------------------------------------- param helpers

pub(crate) fn bad(cmd: &str, msg: impl Into<String>) -> EngineError {
    EngineError::BadParams { cmd: cmd.into(), msg: msg.into() }
}
pub(crate) fn str_param<'a>(p: &'a Json, key: &str) -> Option<&'a str> {
    p.get(key).and_then(Json::as_str)
}
pub(crate) fn f64_param(p: &Json, key: &str) -> Option<f64> {
    p.get(key).and_then(Json::as_f64)
}
pub(crate) fn bool_param(p: &Json, key: &str) -> Option<bool> {
    p.get(key).and_then(Json::as_bool)
}
pub(crate) fn u32_param(p: &Json, key: &str) -> Option<u32> {
    p.get(key).and_then(Json::as_u64).map(|v| v.min(u32::MAX as u64) as u32)
}

/// An object anchor mode from Excel's wording or the model's: `"moveAndSize"`/`"twoCell"`,
/// `"moveOnly"`/`"oneCell"`, `"absolute"`/`"don't move or size"` (case-insensitive).
pub(crate) fn anchor_mode_param(p: &Json) -> Option<cella_model::AnchorMode> {
    parse_anchor_mode(str_param(p, "mode").or_else(|| str_param(p, "anchorMode"))?)
}

pub(crate) fn parse_anchor_mode(s: &str) -> Option<cella_model::AnchorMode> {
    match s.to_ascii_lowercase().replace([' ', '-', '_', '\''], "").as_str() {
        "moveandsize" | "moveandsizeandcells" | "twocell" => Some(cella_model::AnchorMode::MoveAndSize),
        "moveonly" | "movebutdontsize" | "movebutdontsizewithcells" | "onecell" => Some(cella_model::AnchorMode::MoveOnly),
        "absolute" | "dontmoveorsize" | "dontmoveorsizewithcells" | "none" => Some(cella_model::AnchorMode::Absolute),
        _ => None,
    }
}

/// The wire name of an anchor mode (matches the `mode` param of [`anchor_mode_param`]).
pub(crate) fn anchor_mode_name(m: cella_model::AnchorMode) -> &'static str {
    match m {
        cella_model::AnchorMode::MoveAndSize => "moveAndSize",
        cella_model::AnchorMode::MoveOnly => "moveOnly",
        cella_model::AnchorMode::Absolute => "absolute",
    }
}
pub(crate) fn ok() -> Result<Json> {
    Ok(Json::Null)
}

/// A range parameter (`"A1:B2"`, `"Sheet2!A1"`, `"B:B"`), defaulting to the current selection's
/// areas.
pub(crate) fn target_ranges(s: &Session, p: &Json) -> Result<Vec<RangeRef>> {
    if let Some(r) = str_param(p, "range").or_else(|| str_param(p, "cell")) {
        let (_, body) = split_sheet(r);
        let mut out = Vec::new();
        for part in body.split(',') {
            out.push(RangeRef::parse(part).ok_or_else(|| bad("range", format!("not a range: `{part}`")))?);
        }
        return Ok(out);
    }
    Ok(s.doc()?.selection.ranges.clone())
}

/// A `rows`/`cols` parameter: `3:5` and `B:C`, or a single `3` or `B`.
pub(crate) fn parse_lines(t: &str) -> Option<RangeRef> {
    RangeRef::parse(t).or_else(|| if t.contains(':') { None } else { RangeRef::parse(&format!("{t}:{t}")) })
}

pub(crate) fn target_range(s: &Session, p: &Json) -> Result<RangeRef> {
    Ok(target_ranges(s, p)?.first().copied().unwrap_or_default())
}

/// The sheet a call names (`sheet` param or a `Sheet!` prefix on `range`), else the active one,
/// whatever kind it is. For the sheet-level commands — rename, move, hide, delete, tab colour,
/// activate, print setup, protect — a chart sheet is an ordinary sheet.
pub(crate) fn target_any_sheet(s: &Session, p: &Json) -> Result<usize> {
    let d = s.doc()?;
    if let Some(v) = p.get("sheet") {
        if let Some(i) = v.as_u64() {
            return if (i as usize) < d.wb.sheets.len() { Ok(i as usize) } else { Err(bad("sheet", "no such sheet")) };
        }
        if let Some(n) = v.as_str() {
            return d.wb.sheet_index(n).ok_or_else(|| bad("sheet", format!("no sheet named `{n}`")));
        }
    }
    if let Some(r) = str_param(p, "range").or_else(|| str_param(p, "cell"))
        && let (Some(sh), _) = split_sheet(r)
    {
        return d.wb.sheet_index(&sh).ok_or_else(|| bad("range", format!("no sheet named `{sh}`")));
    }
    Ok(d.wb.active_sheet)
}

/// The sheet a call names, for a command that reads or writes **cells**: a chart sheet is refused
/// by name.
///
/// A chart sheet has no cells — its whole content is its one chart — and the file format gives it
/// nowhere to keep them, so anything a command wrote into `A1` of one was invisible and gone on the
/// next save. Found by the command-sequence fuzz (seed 30): `insert.table` on a chart sheet put its
/// header cells there and the reload came back empty. Every command whose subject is cells ("a cell,
/// a range, a row, a column, a table, a note, a rule, a name for cells") goes through here; the ones
/// that address the sheet itself use [`target_any_sheet`].
pub(crate) fn target_sheet(s: &Session, p: &Json) -> Result<usize> {
    let i = target_any_sheet(s, p)?;
    worksheet_only(s, i)
}

/// [`target_sheet`]'s rule for a sheet resolved some other way (the active sheet, a table's sheet,
/// a chart's host): a chart sheet holds no cells, so a cell command refuses to work on one.
pub(crate) fn worksheet_only(s: &Session, i: usize) -> Result<usize> {
    let d = s.doc()?;
    let sh = d.wb.sheet(i).ok_or(EngineError::NoDocument)?;
    if sh.is_chart_sheet() {
        return Err(EngineError::Other(format!("`{}` is a chart sheet; cells live on a worksheet.", sh.name)));
    }
    Ok(i)
}

/// What an edit put on a chart sheet, if anything: the file format has nowhere to keep cells or
/// objects on one, so a save would drop it. `None` for a chart sheet that is just its chart.
fn chart_sheet_content(sh: &cella_model::Sheet) -> Option<&'static str> {
    [
        (!sh.cells.is_empty()).then_some("cells"),
        (!sh.cell_pictures.is_empty()).then_some("a cell picture"),
        (!sh.merges.is_empty()).then_some("merged cells"),
        (!sh.tables.is_empty()).then_some("a table"),
        (!sh.validations.is_empty() || !sh.cond_formats.is_empty()).then_some("a cell rule"),
        (!sh.comments.is_empty() || !sh.hyperlinks.is_empty()).then_some("a note or a link"),
        (!sh.sparklines.is_empty()).then_some("a sparkline"),
        (!sh.pivots.is_empty()).then_some("a PivotTable"),
        sh.autofilter.is_some().then_some("a filter"),
        (!sh.images.is_empty() || !sh.shapes.is_empty() || !sh.equations.is_empty()).then_some("an object"),
        (!sh.controls.is_empty()).then_some("a form control"),
        (!sh.slicers.is_empty() || !sh.pivot_slicers.is_empty() || !sh.pivot_timelines.is_empty()).then_some("a slicer"),
        (!sh.spill_ranges.is_empty()).then_some("a spilled value"),
        (!sh.edit_ranges.is_empty()).then_some("an edit range"),
    ]
    .into_iter()
    .flatten()
    .next()
}

/// Refuses an edit that leaves content on a chart sheet, naming the sheet.
///
/// [`target_sheet`] is the rule for the commands that name their sheet; this is the backstop for the
/// paths that resolve one some other way — the active sheet a command reads for itself, or a table's
/// header reconciler writing cells straight into the store (which is where the command-sequence
/// fuzz, seed 30, found a chart sheet's `A4` holding a header). A chart sheet that already carried
/// content in the file is left alone: refusing every edit would make such a workbook impossible to
/// repair.
fn check_chart_sheets(old: &Workbook, wb: &Workbook) -> Result<()> {
    for sh in wb.sheets.iter().filter(|sh| sh.is_chart_sheet()) {
        let Some(kind) = chart_sheet_content(sh) else { continue };
        if old.sheet_index(&sh.name).and_then(|i| old.sheet(i)).and_then(chart_sheet_content).is_some() {
            continue;
        }
        return Err(EngineError::Other(format!("`{}` is a chart sheet; cells live on a worksheet (it cannot hold {kind}).", sh.name)));
    }
    Ok(())
}

pub(crate) use cella_core::split_sheet;

/// A single-cell parameter. Absent or null is `Ok(None)` (callers default it); a value that is not
/// a cell reference, or that names a sheet other than the active one, is an error rather than a
/// silent fallback to some other cell.
pub(crate) fn cell_param(s: &Session, p: &Json, key: &str) -> Result<Option<CellRef>> {
    cell_param_on(s, p, key, s.doc()?.wb.active_sheet)
}

/// Like [`cell_param`], for a command that operates on `sheet` (a `Sheet!` prefix must name it).
pub(crate) fn cell_param_on(s: &Session, p: &Json, key: &str, sheet: usize) -> Result<Option<CellRef>> {
    let t = match p.get(key) {
        None | Some(Json::Null) => return Ok(None),
        Some(Json::String(t)) => t,
        Some(v) => return Err(bad("cell", format!("invalid cell reference `{v}` for `{key}`"))),
    };
    let (sh, body) = split_sheet(t);
    let c = CellRef::parse(body).ok_or_else(|| bad("cell", format!("invalid cell reference `{t}` for `{key}`")))?;
    if let Some(name) = sh
        && s.doc()?.wb.sheet_index(&name) != Some(sheet)
    {
        return Err(bad("cell", format!("`{t}` for `{key}` names a sheet other than the one this command works on")));
    }
    Ok(Some(c))
}

/// Applies an edit to a copy of the active workbook, then recalculates and commits it.
/// `changed` collects cells whose content changed; set `structural` for row/column/sheet edits
/// (full recalc).
/// The most cells one bulk command may touch in memory at once. It allows a million rows by ten
/// columns (10.5M, the shape of a real 1M-row sheet) and refuses the 20M-cell sheets that made
/// Remove Duplicates grow to gigabytes. Fill has its own 5M limit in `fill.rs`.
pub(crate) const MAX_BULK_CELLS: u64 = 12_000_000;

/// Refuses a bulk range that would build more than [`MAX_BULK_CELLS`] cells at once.
pub(crate) fn check_bulk(cells: u64) -> Result<()> {
    if cells > MAX_BULK_CELLS {
        return Err(EngineError::Other(format!("The range is too large ({cells} cells; the limit is {MAX_BULK_CELLS}).")));
    }
    Ok(())
}

pub struct Ctx<'a> {
    pub wb: Workbook,
    pub changed: Vec<Key>,
    /// The edit may change sheet geometry (rows, columns, sheets, a table's or a name's meaning):
    /// the dependency graph is rebuilt and every formula evaluated.
    pub structural: bool,
    /// The edit changed only which rows are hidden (a filter, a group, a row height): no cell's
    /// content changed, so only the formulas that read that state (`SUBTOTAL`, `AGGREGATE`) and
    /// their dependents are evaluated.
    pub visibility: bool,
    pub sel: &'a mut Selection,
    /// Rows whose automatic height should be recomputed (sheet, row).
    pub fit_rows: Vec<(usize, u32)>,
    /// The command applied sheet protection itself (row/column inserts and deletes the
    /// protection allows), so cells it shifts aren't refused as edits of locked cells.
    pub protection_checked: bool,
    /// The edit held no formula at any changed cell and left none there (a sort of a block that
    /// carries values only): the dependency graph's nodes are exactly what they were, so the
    /// recalculation has to find the dependents of the changed cells but has nothing to re-index.
    pub formulas_unchanged: bool,
    /// The changed cells whose formula the edit actually replaced, when it can name them: a graph
    /// node is (the formula's shape, the address it sits at), so a permutation that gives an
    /// address back the shape it held leaves that node exactly as it was, and a sort of a million
    /// formulas re-indexes the two lines where two shapes traded places instead of every cell it
    /// rewrote (see [`cella_calc::Calc::cells_moved`]). `None` is the generic case: any changed
    /// cell may hold a different formula.
    pub relabelled: Option<Vec<Key>>,
    /// The changed cells that hold a formula, when the edit can name them — a sort has just read
    /// every cell it moved, so it knows which of them carry one. The recalculation queues those as
    /// formulas without probing the dependency graph for each, and every other changed cell is
    /// still a seed, so a formula reading a value the edit moved still recalculates (see
    /// [`cella_calc::Calc::cells_moved_seeded`]). `None` is the generic case: every changed cell is
    /// probed, and an empty list says none of them can be a node.
    pub formula_seeds: Option<Vec<Key>>,
    /// The command wrote only cells whose style cannot change an automatic row height (no wrap,
    /// no font larger than the default) and removed no cell; see `commit`'s fit-row scheduling.
    /// A bulk value import knows this as it builds each cell, where asking the store again per
    /// cell is the tax this saves.
    pub fit_plain: bool,
}

pub(crate) fn edit<R>(s: &mut Session, f: impl FnOnce(&mut Ctx) -> Result<R>) -> Result<R> {
    let d = s.doc_mut()?;
    commit(d, |cx| {
        let r = f(cx)?;
        let command_cells = cx.changed.len();
        crate::tables::sync_headers(cx);
        if cx.changed.len() != command_cells {
            // A table header was written back after the command finished: the command did not see
            // that cell's style, so its fit claim no longer covers every changed cell.
            cx.fit_plain = false;
        }
        Ok(r)
    })
}

pub(crate) fn commit<R>(d: &mut DocState, f: impl FnOnce(&mut Ctx) -> Result<R>) -> Result<R> {
    // `CELLA_PROFILE` timing. Read the clock only when profiling: there
    // `Instant::now` traps (`RuntimeError: unreachable`), which broke every edit in the web app.
    let t0 = { std::env::var_os("CELLA_PROFILE").map(|_| std::time::Instant::now()) };
    let mut sel = d.selection.clone();
    let mut ctx = Ctx {
        wb: (*d.wb).clone(),
        changed: Vec::new(),
        structural: false,
        visibility: false,
        sel: &mut sel,
        fit_rows: Vec::new(),
        protection_checked: false,
        formulas_unchanged: false,
        relabelled: None,
        formula_seeds: None,
        fit_plain: false,
    };
    let r = f(&mut ctx)?;
    let Ctx {
        mut wb,
        mut changed,
        structural,
        visibility,
        mut fit_rows,
        protection_checked,
        formulas_unchanged,
        relabelled,
        formula_seeds,
        fit_plain,
        ..
    } = ctx;
    check_chart_sheets(&d.wb, &wb)?;
    if !protection_checked {
        check_protection(&d.wb, &wb, &d.unlocked_ranges)?;
    }
    if !structural {
        check_arrays(&d.wb, &wb)?;
    }
    if wb.calc.precision_as_displayed {
        round_edited_as_displayed(&d.wb, &mut wb, &mut changed, structural);
    }
    if fit_plain {
        // Every changed cell the command wrote keeps a plain style, so none of them can grow a
        // row; the only pass still owed is clearing a height an *earlier* edit set on a row this
        // one lands in. Scheduling all 60,000 changed cells of a ten-thousand-row import and
        // walking each row's cells again to find that out was 2.4 ms of every such command.
        let mut last: Option<(usize, u32)> = None;
        for &(si, c) in &changed {
            if last == Some((si, c.row)) {
                continue;
            }
            last = Some((si, c.row));
            let stale = wb.sheet(si).and_then(|sh| sh.rows.get(&c.row)).is_some_and(|i| !i.custom && i.size.is_some());
            if stale {
                fit_rows.push((si, c.row));
            }
        }
    } else if changed.len() <= 200_000 {
        fit_rows.extend(changed.iter().map(|(s, c)| (*s, c.row)));
    }
    if let Some(t0) = t0 {
        eprintln!("commit: edit {:?}, {} changed", t0.elapsed(), changed.len());
    }
    if structural {
        d.calc.recalc_all(&mut wb);
    } else {
        if !changed.is_empty() {
            // One timestamp around used-range checks, only when the existing native probe is on.
            let used_started = t0.map(|_| std::time::Instant::now());
            let used = used_range_changes(&d.calc, &d.wb, &wb, &changed);
            if let Some(started) = used_started {
                eprintln!("commit: used range {:?} ({} sheets)", started.elapsed(), used.len());
            }
            if let Some(formula_seeds) = formula_seeds {
                // The edit named every changed cell that holds a formula, so the recalculation
                // need not probe the graph for the ones that cannot be nodes (see
                // [`cella_calc::Calc::cells_moved_seeded`]). An empty `relabelled` is a values-only
                // edit: no changed cell may hold a different formula than its address held.
                d.calc.cells_moved_seeded(&mut wb, &changed, &used, relabelled.as_deref().unwrap_or(&[]), &formula_seeds);
            } else if formulas_unchanged {
                d.calc.cells_changed_values_only(&mut wb, &changed, &used);
            } else if let Some(relabelled) = relabelled {
                d.calc.cells_moved(&mut wb, &changed, &used, &relabelled);
            } else {
                d.calc.cells_changed_with_used(&mut wb, &changed, &used);
            }
        }
        if visibility {
            d.calc.visibility_changed(&mut wb);
        }
    }
    if let Some(t0) = t0 {
        eprintln!("commit: + recalc {:?}", t0.elapsed());
    }
    // A slider or spin button whose linked cell now holds a number moves to it.
    controls::sync_linked_values(&mut wb);
    fit_rows.sort_unstable();
    fit_rows.dedup();
    for (si, row) in fit_rows {
        auto_row_height(&mut wb, si, row);
    }
    if let Some(t0) = t0 {
        eprintln!("commit: + rows {:?}", t0.elapsed());
    }
    d.wb = std::sync::Arc::new(wb);
    d.selection = sel;
    Ok(r)
}

/// "Set precision as displayed": a number typed, pasted or reformatted is stored as its format
/// shows it (Excel rounds a constant when it is entered and when its cell's format changes,
/// observed through COM). Only cells the edit touched are visited, so this costs nothing for the
/// rest of the workbook; formula cells whose format changed are recalculated, and the
/// recalculation rounds them. A structural edit recalculates everything anyway, so it only rounds
/// its constants (a sheet the edit created, for one, holds written numbers).
fn round_edited_as_displayed(old: &Workbook, wb: &mut Workbook, changed: &mut Vec<Key>, structural: bool) {
    let mut prec = cella_calc::DisplayedPrecision::new();
    for si in 0..wb.sheets.len() {
        let Some(after) = wb.sheets.get(si) else { continue };
        // Sheets are matched by name. A sheet the edit created has no earlier version, so all of
        // its cells are new.
        let before = old.sheet_index(&after.name).and_then(|i| old.sheets.get(i));
        if before.is_some_and(|b| std::sync::Arc::ptr_eq(b, after)) {
            continue;
        }
        let diffs: Vec<CellRef> = match before {
            Some(before) => before.cells.diff(&after.cells),
            None => after.cells.iter().map(|(c, _)| c).collect(),
        };
        let mut anchors = std::collections::HashSet::new();
        for &c in &diffs {
            if !structural && after.cell(c).is_some_and(|cell| cell.formula.is_some()) {
                changed.push((si, c));
                anchors.insert(c);
            }
        }
        let updates = displayed_updates(&mut prec, wb, si, diffs.iter().copied());
        // A spill destination is no stored cell: reformatting it (or its row or column) leaves no
        // change in the store, so its anchor is recalculated to round the new element.
        if let (Some(_), false) = (before, structural) {
            for (&anchor, range) in &after.spill_ranges {
                if !anchors.contains(&anchor) && diffs.iter().any(|d| range.contains(*d)) {
                    changed.push((si, anchor));
                }
            }
        }
        if updates.is_empty() {
            continue;
        }
        let Some(sh) = wb.sheet_mut(si) else { continue };
        for (c, r) in updates {
            sh.cells.set_value(c, &cella_core::Value::Number(r));
            if !structural {
                changed.push((si, c));
            }
        }
    }
}

/// Turning "Set precision as displayed" on rounds every number constant in the workbook to its
/// format, permanently (Excel warns "Data will permanently lose accuracy"). Formulas are rounded
/// by the recalculation that follows.
pub(crate) fn round_all_constants_as_displayed(wb: &mut Workbook) {
    let mut prec = cella_calc::DisplayedPrecision::new();
    for si in 0..wb.sheets.len() {
        let Some(sh) = wb.sheets.get(si) else { continue };
        let updates = displayed_updates(&mut prec, wb, si, sh.cells.iter().map(|(c, _)| c));
        if updates.is_empty() {
            continue;
        }
        let Some(sh) = wb.sheet_mut(si) else { continue };
        for (c, r) in updates {
            sh.cells.set_value(c, &cella_core::Value::Number(r));
        }
    }
}

/// The constants among `cells` on sheet `si` whose value the option changes, with their rounded
/// values. A locked constant on a protected sheet keeps its value: protection keeps its content,
/// and rounding it by its format would change the content that the sheet protects.
fn displayed_updates(
    prec: &mut cella_calc::DisplayedPrecision,
    wb: &Workbook,
    si: usize,
    cells: impl Iterator<Item = CellRef>,
) -> Vec<(CellRef, f64)> {
    let Some(sh) = wb.sheet(si) else { return Vec::new() };
    cells
        .filter(|&c| !(sh.is_protected() && wb.styles.get(sh.style_id(c)).protection.locked))
        .filter_map(|c| {
            let cell = sh.cell(c)?;
            match cell.value {
                cella_core::Value::Number(n) if cell.formula.is_none() => {
                    let r = prec.round(wb, si, c, n);
                    (r.to_bits() != n.to_bits()).then_some((c, r))
                }
                _ => None,
            }
        })
        .collect()
}

/// Sheets whose used range the edit moved, among those holding a formula that reads a reference
/// through it (a whole column or row): the formula has to be evaluated again even though none of
/// the cells it names changed. Sheets without such a formula are skipped without walking the store.
pub(crate) fn used_range_changes(calc: &cella_calc::Calc, before: &Workbook, after: &Workbook, changed: &[Key]) -> Vec<usize> {
    // Bulk edits usually emit one run of cells per sheet. Collapse each run before sorting so
    // a million-row edit does not allocate a sheet index for every changed cell.
    let mut sheets = Vec::new();
    for &(si, _) in changed {
        if sheets.last() != Some(&si) {
            sheets.push(si);
        }
    }
    sheets.sort_unstable();
    sheets.dedup();
    sheets
        .into_iter()
        .filter(|si| calc.trims_used_range(*si))
        .filter(|si| before.sheet(*si).and_then(|s| s.used_range()) != after.sheet(*si).and_then(|s| s.used_range()))
        .collect()
}

#[cfg(test)]
#[test]
fn used_range_changes_handles_same_sheet_runs_and_interleaved_sheets() {
    use cella_core::Value;
    use cella_model::{Cell, Formula, Sheet};
    use std::sync::Arc;

    let at = CellRef::new(0, 1);
    let edge = CellRef::new(10, 0);
    let mut before = Workbook::new();
    before.sheets.extend(["Second", "NoTrim", "SameRange"].map(|name| Arc::new(Sheet::new(name))));
    for si in [0, 1, 3] {
        before.sheet_mut(si).unwrap().set_cell(at, Cell::formula(Formula::new("=SUM(A:A)")));
    }
    let mut calc = cella_calc::Calc::new();
    calc.rebuild(&before);
    let mut after = before.clone();
    for si in [0, 1, 2] {
        after.sheet_mut(si).unwrap().set_cell(edge, Cell::value(Value::Number(2.0)));
    }

    assert!(used_range_changes(&calc, &before, &after, &[]).is_empty());
    assert_eq!(used_range_changes(&calc, &before, &after, &[(1, edge), (1, at), (1, edge)]), vec![1]);
    let interleaved = [(1, edge), (2, edge), (0, edge), (1, at), (3, at), (0, at), (usize::MAX, edge)];
    assert_eq!(used_range_changes(&calc, &before, &after, &interleaved), vec![0, 1]);
}

/// Excel's message for an edit of a locked cell on a protected sheet.
pub(crate) const PROTECTED: &str = "The cell or chart you're trying to change is on a protected sheet.";

/// Refuses an edit that changed what a locked cell on a protected sheet holds (its value or
/// formula), whichever command made it. Sheets are matched by name, so moving, renaming or
/// deleting a sheet isn't an edit of its cells. A style-only change to a locked cell refuses
/// too while the sheet's `format_cells` tick box is off — the tick is the sheet's word on
/// styles, the cell's lock its word on contents — and is allowed when the tick is on. The
/// style comparison lives here rather than in `same_content`, whose content-only meaning the
/// array check relies on.
fn check_protection(old: &Workbook, new: &Workbook, unlocked: &[(String, String)]) -> Result<()> {
    for sh in &old.sheets {
        if !sh.is_protected() {
            continue;
        }
        let Some(after) = new.sheet_index(&sh.name).and_then(|i| new.sheets.get(i)) else { continue };
        if std::sync::Arc::ptr_eq(sh, after) || !after.is_protected() {
            continue;
        }
        let format_allowed = sh.protection.as_ref().is_some_and(|pr| pr.format_cells);
        for c in sh.cells.diff(&after.cells) {
            let before_style = sh.style_id(c);
            // Only a cell that held its own stored cell before counts: a never-stored blank
            // (its style inherited from a band, its row/column or the default) that a shift
            // lands a moved blank on is machinery, not a formatting write — insert-cells
            // materialises band blanks and shifts them past the band's edge onto
            // default-styled blanks, and refusing that would refuse an unlocked-only insert.
            // Every content cell and every directly formatted blank is stored, so formatting
            // writes to those refuse whole here.
            let style_changed = !format_allowed && sh.cell(c).is_some() && before_style != after.style_id(c);
            if (!same_content(sh.cell(c), after.cell(c)) || style_changed)
                && old.styles.get(before_style).protection.locked
                && let Some(m) = locked_cell_error(sh, c, unlocked)
            {
                return Err(EngineError::Other(m));
            }
        }
    }
    Ok(())
}

/// Refuses an action a protected sheet does not allow, by the tick box for it in Review ▸ Protect
/// Sheet. `what` names the action in the message. An unprotected sheet allows everything.
///
/// Cell edits are guarded separately, by whether the cell is locked (`locked_cell_error`): these
/// permissions are the ones that are not about one cell's contents.
pub(crate) fn refuse_unless_allowed(s: &Session, sheet: usize, what: &str, pick: fn(&cella_model::SheetProtection) -> bool) -> Result<()> {
    if s.doc()?.wb.sheet(sheet).is_some_and(|sh| sh.protection.as_ref().is_some_and(|pr| !pick(pr))) {
        return Err(EngineError::Other(format!("{what} isn't allowed on this protected sheet (Review › Unprotect Sheet).")));
    }
    Ok(())
}

/// Whether a locked cell on a protected sheet stays locked: `None` when it's in an Allow Edit
/// Range without a password or one unlocked in this session, else the message to show.
pub(crate) fn locked_cell_error(sh: &cella_model::Sheet, c: CellRef, unlocked: &[(String, String)]) -> Option<String> {
    let mut needs_password = None;
    for r in sh.edit_ranges.iter().filter(|r| r.contains(c)) {
        if r.password.is_none() || unlocked.iter().any(|(s, t)| *s == sh.name && *t == r.title) {
            return None;
        }
        needs_password.get_or_insert(r.title.as_str());
    }
    Some(match needs_password {
        Some(t) => format!("The range \"{t}\" needs its password before it can be changed (Review › Allow Edit Ranges)."),
        None => PROTECTED.into(),
    })
}

/// Refuses an edit that put something into a cell of a multi-cell legacy array other than its
/// formula cell, while the array stays (Excel: "You can't change part of an array."). The array
/// would show its value there while the file kept the new content. Cells shifted by row and
/// column edits aren't edits of their content, so structural commits aren't checked.
fn check_arrays(old: &Workbook, new: &Workbook) -> Result<()> {
    for sh in &old.sheets {
        let Some(after) = new.sheet_index(&sh.name).and_then(|i| new.sheets.get(i)) else { continue };
        if std::sync::Arc::ptr_eq(sh, after) {
            continue;
        }
        // A sheet holding no multi-cell legacy array has nothing this check can refuse an edit
        // of, and both walks below cover the whole store: `diff` reads every band key, and
        // `formulas` walks every row. The store answers "does any formula own one?" in constant
        // time — it raises the flag whenever such a formula is written and only ever raises it —
        // so an ordinary commit costs nothing here however large the sheet.
        if !after.cells.has_array_anchors() {
            continue;
        }
        // What changed, before looking for arrays: most commits change one cell (or only
        // formatting), and `diff` shares every band it did not touch.
        let changed: Vec<CellRef> = sh
            .cells
            .diff(&after.cells)
            .into_iter()
            .filter(|c| after.cell(*c).is_some_and(|x| x.formula.is_some() || !x.value.is_empty()) && !same_content(sh.cell(*c), after.cell(*c)))
            .collect();
        if changed.is_empty() {
            continue;
        }
        // An array anchors at its top-left cell, so only anchors at or above the lowest edit can
        // own a changed cell: a 100k-formula sheet whose first row was edited scans one formula,
        // not a hundred thousand (formulas are yielded in row order).
        let max_row = changed.iter().map(|c| c.row).max().unwrap_or(u32::MAX);
        // The anchors of multi-cell legacy (Ctrl+Shift+Enter) arrays; their other cells are
        // derived from the formula. A blocked array (no spilled values) still owns them.
        let anchors: Vec<CellRef> = sh
            .cells
            .formulas()
            .take_while(|(c, _, _)| c.row <= max_row)
            .filter_map(|(c, f, _)| f.array.as_deref().filter(|r| !r.is_single() && r.start == c).map(|_| c))
            .collect();
        if anchors.is_empty() {
            continue;
        }
        for c in changed {
            // The anchor still holds its array (replacing the whole array, anchor included, is
            // fine) and the edited cell is inside the range it occupies now.
            let in_array = anchors.iter().any(|anchor| {
                *anchor != c && after.cell(*anchor).and_then(|x| x.formula).and_then(|f| f.array.as_deref().copied()).is_some_and(|a| a.contains(c))
            });
            if in_array {
                return Err(EngineError::Other("You can't change part of an array.".into()));
            }
        }
    }
    Ok(())
}

/// Two cells hold the same value or formula (formats aside).
fn same_content(a: Option<cella_model::Cell>, b: Option<cella_model::Cell>) -> bool {
    let empty = |c: &Option<cella_model::Cell>| c.as_ref().is_none_or(|c| c.formula.is_none() && c.value.is_empty());
    match (&a, &b) {
        (Some(a), Some(b)) => match (&a.formula, &b.formula) {
            (Some(x), Some(y)) => x.text == y.text && x.array == y.array,
            (None, None) => a.value == b.value,
            _ => false,
        },
        _ => empty(&a) && empty(&b),
    }
}

/// Lines a single text line needs when word-wrapped into `width` points. The grid wraps whole
/// words (egui's LayoutJob), so dividing the total width by the column width undercounts: each
/// drawn line ends early at the last word that fits. A word wider than the column breaks
/// mid-word, the way egui does. (#1969)
fn wrapped_line_count(line: &str, width: f32, size: f32, bold: bool) -> f32 {
    let word_w = |w: &str| crate::cmd::format::approx_text_width(w, size, bold);
    let space_w = word_w(" ");
    let mut lines = 1.0f32;
    let mut used = 0.0f32;
    for word in line.split_whitespace() {
        let w = word_w(word);
        if w > width {
            // wider than the column: egui fills the current line, then breaks it across lines
            if used > 0.0 {
                lines += 1.0;
            }
            let chunks = (w / width).ceil();
            lines += chunks - 1.0;
            used = w - (chunks - 1.0) * width;
            continue;
        }
        let gap = if used > 0.0 { space_w } else { 0.0 };
        if used + gap + w > width {
            lines += 1.0;
            used = w;
        } else {
            used += gap + w;
        }
    }
    lines
}

/// Recomputes an automatic row height from its content: the largest font, and wrapped text.
/// Rows with a user-set height keep it.
///
/// Line breaks in a cell's text count only when the cell wraps, as in Excel: with Wrap Text off
/// a multi-line value shows on one line and AutoFit gives a one-line row.
pub fn auto_row_height(wb: &mut Workbook, si: usize, row: u32) {
    let Some(sh) = wb.sheet(si) else { return };
    // A row the filter is hiding isn't laid out, and the filter already took its line info off
    // the row: an entry here would put the row in the line map and the bitmap at once. The save
    // then writes `hidden="1"` with a height, which the reader cannot turn back into a
    // filter-hidden row, so the file reopens with a hand-hidden row where the model has a filtered
    // one (the command-sequence fuzzer's "rows differ after reload").
    if sh.filter_hidden.contains(row) {
        return;
    }
    if sh.rows.get(&row).is_some_and(|i| i.custom) {
        return;
    }
    let default = sh.default_row_height;
    // Fast path: rows of default-size, unwrapped content keep the default height.
    let plain = sh.cells.row(row, 0, cella_core::MAX_COLS - 1).all(|(_, cell)| {
        let st = wb.styles.get(cell.style);
        st.font.size <= cella_model::DEFAULT_FONT_SIZE && !st.align.wrap
    });
    if plain {
        if sh.rows.get(&row).is_some_and(|i| i.size.is_some())
            && let Some(shm) = wb.sheet_mut(si)
            && let Some(e) = shm.rows.get_mut(&row)
        {
            {
                e.size = None;
                if *e == cella_model::LineInfo::default() {
                    shm.rows.remove(&row);
                }
            }
        }
        return;
    }
    let mut need: f32 = default;
    for (c, cell) in sh.cells.row(row, 0, cella_core::MAX_COLS - 1) {
        // Merged cells never auto-fit their rows, like Excel (column autofit skips them too).
        if sh.merge_at(CellRef::new(row, c)).is_some_and(|m| !m.is_single()) {
            continue;
        }
        let st = wb.styles.get(cell.style);
        let size = st.font.size;
        // Scaled from an 11pt row's height, not the sheet's default: a sheet whose default
        // already fits a bigger font (21pt rows for 16pt text) would otherwise scale it twice.
        let line = (size * 1.8).round().max(cella_model::DEFAULT_ROW_HEIGHT * size / cella_model::DEFAULT_FONT_SIZE);
        let mut lines = 1.0f32;
        if !cell.value.is_empty() || cell.formula.is_some() {
            // Only a wrapping cell is laid out over several lines: each explicit line break
            // starts one, and each line folds at the column width.
            if st.align.wrap {
                let text = crate::display::cell_text(wb, sh, CellRef::new(row, c));
                let w = sh.col_width(c).max(1.0) - 6.0;
                lines = text.lines().map(|l| wrapped_line_count(l, w.max(1.0), size, st.font.bold)).sum::<f32>().max(1.0);
            }
        } else if st.font.size <= cella_model::DEFAULT_FONT_SIZE {
            continue;
        }
        let h = if lines > 1.0 { (size * 96.0 / 72.0 * 1.22 * lines + 5.0).ceil() } else { line };
        need = need.max(h.min(546.0));
    }
    let Some(shm) = wb.sheet_mut(si) else { return };
    let e = shm.rows.entry(row).or_default();
    e.size = if (need - default).abs() < 0.5 { None } else { Some(need) };
    if *e == cella_model::LineInfo::default() {
        shm.rows.remove(&row);
    }
}

impl Ctx<'_> {
    pub fn sheet_index(&self) -> usize {
        self.wb.active_sheet
    }
    pub fn sheet_mut(&mut self, i: usize) -> Result<&mut cella_model::Sheet> {
        self.wb.sheet_mut(i).ok_or_else(|| EngineError::Other("no such sheet".into()))
    }
    pub fn touch(&mut self, sheet: usize, c: CellRef) {
        self.changed.push((sheet, c));
    }
    /// Expands any style band this sheet carries into cells **before** an edit that moves them: a
    /// band is a live-model rectangle, and a shift would move the cells under it while the
    /// rectangle stayed where it was (gaps §32, slice 4 of plan/STYLE-BANDS.md). Free on a sheet
    /// no format command has banded.
    pub fn materialise_bands(&mut self, sheet: usize) {
        if let Some(sh) = self.wb.sheet_mut(sheet)
            && !sh.style_bands.is_empty()
        {
            sh.materialise_style_bands();
        }
    }
}
