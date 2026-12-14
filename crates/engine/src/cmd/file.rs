//! File menu: new, open, save, close, export, properties, options.

use serde_json::{Value as Json, json};

use super::*;
use crate::DocState;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(noundo "file.new", "New Workbook", ["File"], Some("Cmd+N"), "{sample?: \"budget\"|\"sales\"|\"grades\"}", always, new_workbook),
        cmd!(noundo "file.open", "Open…", ["File"], Some("Cmd+O"), "{path} | {name, base64}, plus {password} for a password-protected workbook, {csvAsText?: bool} to keep every csv/tsv/txt field as text, with no number or date conversion, and {force?: bool} to open a workbook whose parts unpack past the usual 2 GiB / 4 GiB limits by giving it the room its own parts declare (an interface passes it for a file the user picked; the limits are a guard against damaged or malicious files)", always, open),
        cmd!(noundo "file.save", "Save", ["File"], Some("Cmd+S"), "{path?, password?, encryption?} (xlsx by default; .csv/.tsv/.json/.html/.pdf by extension; without `password` the workbook keeps the one it was opened with, and `\"\"` removes it; `encryption` picks `agile` — the default — or `standard` for the AES-128/SHA-1 form Excel 2007 wrote, and without it a workbook opened from a Standard file stays Standard)", has_doc, save),
        cmd!(noundo "file.saveAs", "Save As…", ["File"], Some("Cmd+Shift+S"), "{path, password?, encryption?} (.xlsx, .csv, .tsv, .json, .html, or .pdf: a PDF of the active sheet; a password encrypts an .xlsx, with `encryption`: `agile` — the default — or `standard`)", has_doc, save_as),
        cmd!(query "file.saveBytes", "Encode Workbook", [], None, "{format?: xlsx|csv|tsv|json|html, password?, encryption?: agile|standard} → {base64} (without `encryption` the document's scheme is used)", has_doc, save_bytes),
        cmd!(noundo "file.close", "Close", ["File"], Some("Cmd+W"), "{force?: bool}", has_doc, close),
        cmd!(noundo "file.exportCsv", "Export as CSV", ["File", "Export"], None, "{path, sheet?}", has_doc, |s, p| export(s, p, "csv")),
        cmd!(noundo "file.exportHtml", "Save as Web Page", ["File", "Export"], None, "{path}", has_doc, |s, p| export(s, p, "html")),
        cmd!(
            noundo "file.exportParquet",
            "Export as Parquet",
            ["File", "Export"],
            None,
            "{path, sheet?, header?: bool = true, range?} — the sheet (or the range) as a typed columnar file for DuckDB, pandas and Spark: whole numbers become INT64, other numbers DOUBLE, TRUE/FALSE BOOLEAN, everything else STRING, blanks nulls",
            has_doc,
            export_parquet
        ),
        cmd!("file.properties", "Properties", ["File"], None, "{title?, subject?, author?, company?, keywords?, description?}", has_doc, properties),
        cmd!(
            query "file.options",
            "Options",
            ["File"],
            None,
            "{} → {calculation: {mode, iterative, maxIterations, maxChange, precisionAsDisplayed}} for the active workbook (the interface opens File › Options; change settings with their own commands, e.g. formulas.calculationOptions, view.theme, app.language.set)",
            always,
            options
        ),
        cmd!(
            noundo "window.activate",
            "Switch Window",
            ["Window"],
            None,
            "{index | window}: makes one window of the open document the active one — its own active sheet and selection become the ones commands see — and brings it to the front. Without either parameter it goes to the next window in the list, wrapping around (Excel’s Ctrl+F6)",
            has_doc,
            activate_window
        ),
        cmd!(
            query "window.list",
            "Windows",
            ["Window"],
            None,
            "{} → [{index, window, title, sheet, selection, active, hidden}] the open document’s windows, in Switch Windows order (`index` is what `window.activate` takes; `window` is the id `view.closeWindow` and the other window commands take; `sheet` and `selection` are what each window shows, not what the active one shows)",
            has_doc,
            list_windows
        ),
    ]
}

fn new_workbook(s: &mut Session, p: &Json) -> Result<Json> {
    let i = match str_param(p, "sample") {
        Some(name) => {
            let wb = crate::sample::build(name).ok_or_else(|| bad("file.new", format!("unknown sample `{name}`")))?;
            let title = crate::sample::title(name);
            s.add_document(DocState::new(wb, None, title))
        }
        None => s.new_workbook(),
    };
    Ok(json!({"index": i, "title": s.doc()?.display_title()}))
}

fn open(s: &mut Session, p: &Json) -> Result<Json> {
    // A workbook read straight from its file never comes back as bytes: a package of a gigabyte
    // whose sheets are small then costs the parts it reads instead of a gigabyte of buffer.
    let password = str_param(p, "password");
    // `force` is the person who picked the file saying yes: the parts are given the room their own
    // directory declares instead of the process limits, which is how a 300 MB archival workbook
    // opens at all. Interfaces pass it for a file the user chose; an agent that does not ask for it
    // keeps the limits.
    let force = bool_param(p, "force").unwrap_or(false);
    if let Some(b64) = str_param(p, "base64") {
        let name = str_param(p, "name").unwrap_or("Book.xlsx").to_string();
        let bytes = crate::io::base64_decode(b64).ok_or_else(|| bad("file.open", "invalid base64"))?;
        let (wb, warnings) = crate::io::open_bytes_room(&name, &bytes, password, bool_param(p, "csvAsText").unwrap_or(false), force)?;
        return install_open(s, &name, wb, warnings, str_param(p, "path"), password, false, &bytes);
    }
    let Some(path) = str_param(p, "path") else {
        s.ui_requests.push(crate::UiRequest::Dialog("open".into(), json!({})));
        return ok();
    };
    // Already open? Switch to it.
    if let Some(i) = s.documents().iter().position(|d| d.path.as_deref() == Some(path)) {
        s.set_active(i);
        return Ok(json!({"index": i, "alreadyOpen": true}));
    }
    match crate::io::open_from_path(path, path, password, force)? {
        // A package read part by part comes back as a workbook already: no bytes to carry.
        Some((wb, warnings)) => install_open(s, path, wb, warnings, Some(path), password, true, &[]),
        None => {
            let bytes = crate::io::read_file(path)?;
            let (wb, warnings) = crate::io::open_bytes_room(path, &bytes, password, bool_param(p, "csvAsText").unwrap_or(false), force)?;
            install_open(s, path, wb, warnings, Some(path), password, false, &bytes)
        }
    }
}

/// A workbook read off a worker thread, waiting for the session: the read and the parse are the
/// slow half of an open and they touch nothing the interface is drawing.
pub struct OpenedBook {
    pub path: String,
    pub wb: Workbook,
    pub warnings: Vec<String>,
    pub password: Option<String>,
}

impl OpenedBook {
    /// Put the workbook on screen. Runs on the interface's thread; the work left is adding a
    /// document and its warnings.
    pub fn install(self, s: &mut Session) -> Result<Json> {
        install_open(s, &self.path, self.wb, self.warnings, Some(&self.path), self.password.as_deref(), true, &[])
    }
}

/// Read a workbook for `open` on the calling thread. `Ok(None)` means the file is not a package
/// (a CSV or another single-file format): the caller reads it the ordinary way.
pub fn read_opened(path: &str, password: Option<&str>, force: bool, progress: Option<&cella_xlsx::progress::Progress>) -> Result<Option<OpenedBook>> {
    match crate::io::open_from_path_progress(path, path, password, force, progress)? {
        Some((wb, warnings)) => Ok(Some(OpenedBook { path: path.to_string(), wb, warnings, password: password.map(str::to_string) })),
        None => Ok(None),
    }
}

/// The half of an open that needs the session: the document appears, the blank one it replaces goes,
/// and the warnings come back for the info bar. `from_file` says the package was read part by part
/// (so it is not base64, and its bytes are not in hand).
#[allow(clippy::too_many_arguments)]
pub fn install_open(
    s: &mut Session,
    name: &str,
    mut wb: Workbook,
    warnings: Vec<String>,
    path_param: Option<&str>,
    password: Option<&str>,
    from_file: bool,
    bytes: &[u8],
) -> Result<Json> {
    wb.source_dir = path_param.and_then(crate::io::source_dir);
    // What `CELL("filename")` reports (#1489). A workbook opened from bytes knows its name but
    // never a folder, so it reports `[name]Sheet` with none; an import reports the file it came
    // from, as Excel does, even though Save must still ask where to put the .xlsx.
    wb.source_path = match path_param {
        Some(path) => crate::io::source_path(path),
        None => Some(std::path::PathBuf::from(&name)),
    };
    let imported =
        matches!(crate::io::FileKind::from_path(name), Some(crate::io::FileKind::Ods | crate::io::FileKind::Xlsb | crate::io::FileKind::Xls))
            || matches!(cella_xlsx::sniff(bytes), cella_xlsx::Format::Ods | cella_xlsx::Format::Xlsb | cella_xlsx::Format::Xls);
    let title = if imported {
        format!("{} (imported).xlsx", std::path::Path::new(&name).file_stem().and_then(|n| n.to_str()).unwrap_or("Book"))
    } else {
        std::path::Path::new(&name).file_name().and_then(|n| n.to_str()).unwrap_or("Book").to_string()
    };
    // An import has no save target: ordinary Save must ask for a new destination. An encrypted
    // workbook keeps its file (and its password, below), so Save writes the protection back.
    let path = path_param.filter(|_| !imported).map(str::to_string);
    // Replace an untouched blank Book1 like Excel does.
    if s.documents().len() == 1
        && s.active().is_some_and(|d| d.path.is_none() && !d.is_dirty() && d.undo.is_empty() && d.wb.sheets.iter().all(|sh| sh.cells.is_empty()))
    {
        s.close_document(0);
    }
    let mut doc = DocState::new(wb, path, title);
    // An encrypted workbook is saved back with the password it was opened with, and with the
    // scheme it was written in: a Standard file stays Standard instead of silently changing form.
    let encrypted = !from_file && cella_xlsx::sniff(bytes) == cella_xlsx::Format::Encrypted;
    doc.password = if encrypted { password.map(str::to_string) } else { None };
    doc.encryption = if encrypted { cella_xlsx::encryption_scheme(bytes).unwrap_or_default() } else { Default::default() };
    if crate::io::FileKind::from_path(name).is_none() && cella_xlsx::sniff(bytes) == cella_xlsx::Format::Xlsx {
        doc.content_kind = Some(crate::io::FileKind::Xlsx);
    }
    let i = s.add_document(doc);
    // The decrypted-workbook notice is for the info bar, not a message box.
    // The decrypt and the raised-size lines are for the info bar, not a message box: each says what
    // the open did, and the interface shows it there.
    let shown: Vec<&str> =
        warnings.iter().map(String::as_str).filter(|w| *w != crate::io::DECRYPTED_NOTICE && !w.contains(crate::io::ROOMED_FOR_SIZE)).collect();
    if !shown.is_empty() {
        let mut message = shown.iter().take(5).copied().collect::<Vec<_>>().join("\n\n");
        if shown.len() > 5 {
            message.push_str(&format!("\n\n{} additional import warnings.", shown.len() - 5));
        }
        s.ui_requests.push(crate::UiRequest::Message(message));
    }
    let d = s.doc()?;
    let out = json!({"index": i, "title": d.display_title(), "sheets": d.wb.sheets.iter().map(|s| s.name.clone()).collect::<Vec<_>>(), "warnings": warnings});
    Ok(out)
}

/// The scheme a password-protected save writes: the `encryption` param (`"agile"` — the default —
/// or `"standard"`), else the one the document's file was written with. An unknown name is an
/// error that lists the two accepted values.
fn scheme_param(cmd: &str, p: &Json, d: &DocState) -> Result<cella_xlsx::EncryptionScheme> {
    use cella_xlsx::EncryptionScheme;
    match str_param(p, "encryption") {
        Some(name) => EncryptionScheme::from_name(name).ok_or_else(|| {
            bad(
                cmd,
                format!("unknown encryption scheme `{name}`: use `{}` (the default) or `{}`", EncryptionScheme::NAMES[0], EncryptionScheme::NAMES[1]),
            )
        }),
        None => Ok(d.encryption),
    }
}

/// A save, worked out on the interface's thread and carried out where it can take its time.
///
/// The plan borrows nothing from the session: it holds the `Arc` of the workbook to serialise, so
/// a worker thread can build the bytes and write the file while the interface keeps drawing. The
/// workbook a save started from is the one written — an edit made during the write goes to the
/// next save, as it does in Excel.
#[derive(Clone, Debug)]
pub struct SavePlan {
    pub path: String,
    pub kind: Option<crate::io::FileKind>,
    pub password: Option<String>,
    pub scheme: cella_xlsx::EncryptionScheme,
    pub wb: std::sync::Arc<Workbook>,
    /// How far the write has got, for the card over the sheet. `None` for a caller that does not
    /// draw one.
    pub progress: Option<std::sync::Arc<cella_xlsx::progress::Progress>>,
}

impl SavePlan {
    /// Make the bytes and put them on disk. Safe to run on any thread: it reads the workbook it
    /// was planned from and touches nothing in the session.
    pub fn write(&self) -> Result<usize> {
        let rebased = crate::io::source_dir(&self.path).and_then(|f| cella_xlsx::rebase_links(&self.wb, &f));
        let wb = rebased.as_ref().unwrap_or(&self.wb);
        // No known extension: the ordinary path refuses it with the sentence that lists the formats
        // a save can write, rather than a message of this function's own.
        let bytes = match self.kind {
            Some(kind) => {
                crate::io::save_bytes_as_with_progress(wb, &self.path, kind, self.password.as_deref(), self.scheme, self.progress.as_deref())?
            }
            None => crate::io::save_bytes_with(wb, &self.path, self.password.as_deref(), self.scheme)?,
        };
        crate::io::write_file(&self.path, &bytes)?;
        Ok(bytes.len())
    }

    /// The document catches up with the file: only a full-fidelity format clears the dirty flag and
    /// becomes the document's own file.
    pub fn commit(&self, s: &mut Session) -> Result<Json> {
        let d = s.doc_mut()?;
        // The file holds the workbook as it was when the save was planned. An edit made while the
        // bytes were being written is not in it, so the document stays dirty and the next save
        // writes the newer version — the alternative marks unsaved work as saved.
        let unchanged = std::sync::Arc::ptr_eq(&self.wb, &d.wb);
        if !unchanged {
            if matches!(self.kind, Some(crate::io::FileKind::Xlsx | crate::io::FileKind::Json)) {
                d.path = Some(self.path.clone());
                d.password = self.password.clone();
                d.encryption = self.scheme;
            }
            return Ok(json!({"path": self.path, "bytes": 0, "raced": true}));
        }
        if matches!(self.kind, Some(crate::io::FileKind::Xlsx | crate::io::FileKind::Json)) {
            let file = crate::io::source_path(&self.path);
            if d.wb.source_path != file {
                std::sync::Arc::make_mut(&mut d.wb).source_path = file;
            }
            super::inspect::compact_document(d, None);
            d.saved = d.wb.clone();
            d.path = Some(self.path.clone());
            d.password = self.password.clone();
            d.encryption = self.scheme;
        }
        Ok(json!({"path": self.path, "bytes": 0}))
    }
}

/// What a save would do, without doing it: the path (asking for one when there is none), the
/// format, the password to write and the workbook to serialise. `None` means the interface has a
/// dialog to open first, and the save is not happening yet.
pub fn plan_save(s: &Session, p: &Json) -> Result<Option<SavePlan>> {
    let path = str_param(p, "path").map(str::to_string).or_else(|| s.active().and_then(|d| d.path.clone()));
    let Some(path) = path else { return Ok(None) };
    let d = s.doc()?;
    // The password the file keeps: a `password` param changes it (`""` removes the protection),
    // and without one the document is saved with the password it was opened with.
    let asked = str_param(p, "password").map(|pw| if pw.is_empty() { None } else { Some(pw.to_string()) });
    let password = asked.unwrap_or_else(|| d.password.clone());
    let scheme = scheme_param("file.save", p, d)?;
    // The document's own file keeps the format its content had when opened; any other path goes
    // by its extension.
    let kind = crate::io::FileKind::from_path(&path).or(d.content_kind.filter(|_| d.path.as_deref() == Some(path.as_str())));
    Ok(Some(SavePlan { path, kind, password, scheme, wb: d.wb.clone(), progress: None }))
}

fn save(s: &mut Session, p: &Json) -> Result<Json> {
    let asking = s.active().is_none_or(|d| d.path.is_none()) && str_param(p, "path").is_none();
    let Some(plan) = plan_save(s, p)? else {
        if asking {
            s.ui_requests.push(crate::UiRequest::Dialog("saveAs".into(), json!({})));
        }
        return ok();
    };
    let path = plan.path.clone();
    // A PDF is a print of the sheet (Page Setup applies), not a copy of the workbook: the
    // document keeps its file and its unsaved changes.
    if std::path::Path::new(&path).extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("pdf")) {
        return super::print::export_pdf(s, &json!({"path": path}));
    }
    let bytes = plan.write()?;
    let out = plan.commit(s)?;
    Ok(json!({"path": out["path"], "bytes": bytes}))
}
fn save_as(s: &mut Session, p: &Json) -> Result<Json> {
    if str_param(p, "path").is_none() {
        s.ui_requests.push(crate::UiRequest::Dialog("saveAs".into(), json!({})));
        return ok();
    }
    // Checked here as well, so a bad `encryption` names `file.saveAs` and not `file.save`.
    scheme_param("file.saveAs", p, s.doc()?)?;
    save(s, p)
}

fn save_bytes(s: &mut Session, p: &Json) -> Result<Json> {
    let fmt = str_param(p, "format").unwrap_or("xlsx");
    let d = s.doc()?;
    let name = format!("{}.{fmt}", std::path::Path::new(&d.display_title()).file_stem().and_then(|x| x.to_str()).unwrap_or("Book"));
    // The file name goes into a PivotChart's link to its PivotTable. A password encrypts an
    // `.xlsx`; any other format refuses one rather than writing it unprotected.
    let asked = str_param(p, "password").map(|pw| if pw.is_empty() { None } else { Some(pw.to_string()) });
    let password = match asked {
        // An explicit `""` removes the protection; no param keeps the document's password.
        Some(asked) => asked,
        None => d.password.clone(),
    };
    let scheme = scheme_param("file.saveBytes", p, d)?;
    let probe = std::env::var_os("CELLA_PROFILE").map(|_| std::time::Instant::now());
    let bytes = crate::io::save_bytes_with(&d.wb, &name, password.as_deref(), scheme)?;
    if let Some(started) = probe {
        eprintln!("saveBytes: {:.1} ms, {} sheets, {} bytes", started.elapsed().as_secs_f64() * 1000.0, d.wb.sheets.len(), bytes.len());
    }
    let b64_started = std::env::var_os("CELLA_PROFILE").map(|_| std::time::Instant::now());
    let encoded = crate::io::base64_encode(&bytes);
    if let Some(started) = b64_started {
        eprintln!("saveBytes: base64 {:.1} ms", started.elapsed().as_secs_f64() * 1000.0);
    }
    Ok(json!({"name": name, "base64": encoded, "bytes": bytes.len()}))
}

fn close(s: &mut Session, p: &Json) -> Result<Json> {
    let force = bool_param(p, "force").unwrap_or(false);
    let d = s.doc()?;
    if d.is_dirty() && !force {
        s.ui_requests.push(crate::UiRequest::Dialog("saveChanges".into(), json!({"title": d.display_title()})));
        return Ok(json!({"closed": false, "dirty": true}));
    }
    let i = s.active_index();
    s.close_document(i);
    Ok(json!({"closed": true}))
}

fn export(s: &mut Session, p: &Json, ext: &str) -> Result<Json> {
    let path = str_param(p, "path").ok_or_else(|| bad("file.export", "missing `path`"))?.to_string();
    let d = s.doc()?;
    let mut wb = (*d.wb).clone();
    if p.get("sheet").is_some() {
        wb.active_sheet = target_any_sheet(s, p)?;
    }
    let target = if path.ends_with(&format!(".{ext}")) { path.clone() } else { format!("{path}.{ext}") };
    let bytes = crate::io::save_bytes(&wb, &target)?;
    crate::io::write_file(&target, &bytes)?;
    Ok(json!({"path": target, "bytes": bytes.len()}))
}

/// `file.exportParquet`: the sheet as a Parquet file, typed by what its columns hold.
fn export_parquet(s: &mut Session, p: &Json) -> Result<Json> {
    let path = str_param(p, "path").ok_or_else(|| bad("file.exportParquet", "missing `path`"))?.to_string();
    let sheet = target_sheet(s, p)?;
    let range = match str_param(p, "range") {
        Some(text) => Some(RangeRef::parse(text).ok_or_else(|| bad("file.exportParquet", "`range` is not a range"))?),
        None => None,
    };
    let header = bool_param(p, "header").unwrap_or(true);
    let (bytes, report) = {
        let d = s.doc()?;
        let sh = d.wb.sheet(sheet).ok_or_else(|| bad("file.exportParquet", "no such sheet"))?;
        cella_parquet::export_sheet(sh, cella_parquet::Options { header, range }).map_err(|e| bad("file.exportParquet", e.to_string()))?
    };
    let target = if path.to_ascii_lowercase().ends_with(".parquet") { path } else { format!("{path}.parquet") };
    crate::io::write_file(&target, &bytes)?;
    Ok(json!({
        "path": target,
        "bytes": bytes.len(),
        "rows": report.rows,
        "columns": report.columns.iter().map(|(name, kind)| json!({"name": name, "type": kind.as_str()})).collect::<Vec<_>>(),
    }))
}

fn properties(s: &mut Session, p: &Json) -> Result<Json> {
    edit(s, |cx| {
        let pr = &mut cx.wb.props;
        for (k, slot) in [
            ("title", &mut pr.title),
            ("subject", &mut pr.subject),
            ("author", &mut pr.author),
            ("company", &mut pr.company),
            ("keywords", &mut pr.keywords),
            ("description", &mut pr.description),
        ] {
            if let Some(v) = str_param(p, k) {
                *slot = v.to_string();
            }
        }
        Ok(serde_json::to_value(&cx.wb.props).unwrap_or_default())
    })
}

/// File › Options: reports the workbook-level settings and asks the interface to show its Options
/// page. Nothing changes here; every setting has its own command.
fn options(s: &mut Session, _: &Json) -> Result<Json> {
    s.ui_requests.push(crate::UiRequest::Dialog("options".into(), json!({})));
    let calculation = s.active().map(|d| {
        let c = &d.wb.calc;
        let mode = match c.mode {
            cella_model::CalcMode::Automatic => "automatic",
            cella_model::CalcMode::AutomaticExceptTables => "automaticExceptTables",
            cella_model::CalcMode::Manual => "manual",
        };
        json!({"mode": mode, "iterative": c.iterative, "maxIterations": c.max_iterations, "maxChange": c.max_change, "precisionAsDisplayed": c.precision_as_displayed})
    });
    Ok(json!({"calculation": calculation}))
}

/// The Window tab's list: the windows of the open document (View ▸ New Window opens more than
/// one on the same document). `view.switchWindows` lists every window of every document and names
/// the document each one shows; this one is the document's own list, so it leaves that out and
/// `index` is still what `window.activate` takes.
fn list_windows(s: &mut Session, _: &Json) -> Result<Json> {
    let uid = s.doc()?.uid;
    let active = s.active_window();
    let docs = s.documents();
    let list: Vec<Json> = s
        .windows()
        .iter()
        .enumerate()
        .filter(|(_, (doc, _))| docs.get(*doc).is_some_and(|d| d.uid == uid))
        .map(|(index, (doc, w))| {
            // What this window shows of the shared workbook, not what the active window shows.
            let view = s.window_view(w.id);
            json!({
                "index": index,
                "window": w.id.0,
                "title": docs.get(*doc).map(|d| d.display_title()).unwrap_or_default(),
                "sheet": view.as_ref().map(|v| v.sheet),
                "selection": view.as_ref().map(|v| v.selection.a1()),
                "active": active == Some(w.id),
                "hidden": w.hidden,
            })
        })
        .collect();
    Ok(Json::Array(list))
}

/// Switch to a window by its place in the window list (`view.switchWindows`), which for a session
/// with one window per document is the document order it has always been. A `window` id names one
/// too, and with neither parameter the next window in the list comes forward, as Ctrl+F6 does: the
/// command always has something to do.
///
/// Activating a window swaps its view into the shared workbook, so the active sheet and selection
/// commands act on from here on are that window's.
fn activate_window(s: &mut Session, p: &Json) -> Result<Json> {
    let windows = s.windows();
    let i = match p.get("window").and_then(Json::as_u64) {
        Some(id) => {
            let id = crate::WindowId(id);
            windows.iter().position(|(_, w)| w.id == id).ok_or_else(|| bad("window.activate", "no such window"))?
        }
        None => match u32_param(p, "index") {
            Some(i) => usize::try_from(i).map_err(|_| bad("window.activate", "no such window"))?,
            // Next window (Ctrl+F6), wrapping around.
            None => {
                let at = s.active_window().and_then(|w| windows.iter().position(|(_, x)| x.id == w)).unwrap_or(0);
                at.saturating_add(1) % windows.len().max(1)
            }
        },
    };
    let window = windows.get(i).map(|(_, w)| w.id).ok_or_else(|| bad("window.activate", "no such window"))?;
    if !s.focus_window(window) {
        return Err(bad("window.activate", "no such window"));
    }
    let view = s.window_view(window);
    Ok(json!({
        "index": i,
        "window": window.0,
        "title": s.doc()?.display_title(),
        "sheet": view.as_ref().map(|v| v.sheet),
        "selection": view.as_ref().map(|v| v.selection.a1()),
    }))
}

#[cfg(test)]
mod progress_tests {
    use super::*;

    /// A planned save counts its rows off the counter it was handed, and ends at 100 %.
    #[test]
    fn a_save_reports_its_rows_and_finishes() {
        let mut s = Session::new();
        s.new_workbook();
        let rows: Vec<Vec<String>> = (0..300).map(|r| (0..40).map(|c| format!("r{r}c{c}")).collect()).collect();
        s.execute("range.setValues", json!({"range": "A1", "values": rows})).unwrap();
        let progress = std::sync::Arc::new(cella_xlsx::progress::Progress::new());
        let path = std::env::temp_dir().join("cella-progress.xlsx");
        let mut plan = plan_save(&s, &json!({"path": path.to_string_lossy()})).unwrap().expect("a plan");
        plan.progress = Some(progress.clone());
        assert_eq!(progress.fraction(), None, "nothing planned yet");
        let written = plan.write().expect("write");
        assert!(written > 0);
        assert_eq!(progress.fraction(), Some(1.0), "the bar ends full");
        let _ = std::fs::remove_file(&plan.path);
    }
}
