//! Reading the workbook part and everything hanging off it.

use std::sync::Arc;

use cella_core::{DateSystem, RangeRef};
use cella_model::{
    CalcMode, CellPicture, DefinedName, PhoneticString, Sheet, ShowObjects, Style, StyleId, StyleTable, Visibility, Workbook, WorkbookView,
};

use crate::ReadOptions;
use crate::package::{Package, Rel};
use crate::sheet_read::{ReadPlan, SpillTarget};
use crate::styles::{StylesIn, read_styles};
use crate::xml::{self, El};
use crate::{IoError, ReadReport};

/// State shared while reading one package.
pub struct Ctx<'a> {
    pub pkg: Package<'a>,
    pub report: ReadReport,
    pub sst: Vec<Arc<str>>,
    /// Phonetic (furigana) data of the shared strings, one entry per base text.
    pub phonetics: Vec<PhoneticString>,
    /// Cell format index → model style.
    pub xf_map: Vec<StyleId>,
    pub dxfs: Vec<Style>,
    pub palette: Vec<u32>,
    pub date_system: DateSystem,
    pub styles: StyleTable,
    /// Threaded-comment person id → display name.
    pub persons: std::collections::HashMap<String, String>,
    pub next_id: u32,
    /// Custom number formats from the styles part, by id.
    pub num_fmts: std::collections::HashMap<u32, String>,
    /// Value metadata blocks, indexed by the worksheet's one-based `vm` attribute.
    pub cell_pictures: Vec<Option<Arc<CellPicture>>>,
    /// x14 conditional-format ids of the current sheet's data bars, with the index of the rule in `cond_formats`.
    pub cf_ext_ids: Vec<(String, usize)>,
    /// Whether the sheet part being read had an `<extLst>`: the pass-through scans the part again
    /// only when it has one.
    pub sheet_ext: bool,
    /// The anchors drawings give slicer and timeline views, by view name. A slicer part carries no
    /// position, so the model takes the anchor from here.
    pub widget_frames: Vec<crate::drawing::WidgetFrame>,
    /// The VML shape numbers of the form controls the sheet reader modelled: the pass-through
    /// leaves those shapes, and their `<control>` entries, out of what it keeps.
    pub controls_modelled: std::collections::HashSet<u64>,
    /// The sheet's VML drawing holds a control only it lists (a check box) that is not modelled, so
    /// the drawing is kept even when no `<controls>` element is left to keep.
    pub vml_only_unmodelled: bool,
}

impl Ctx<'_> {
    pub fn warn(&mut self, m: impl Into<String>) {
        self.report.warn(m);
    }
    /// Stores the phonetic data read from `xl/sharedStrings.xml`.
    ///
    /// One entry per base text: the writer rebuilds the shared string table from the values the
    /// sheets use and holds each text once (the format's `uniqueCount`), so only one reading can be
    /// written per text. A later `<si>` with a text that is already there is dropped — with a
    /// warning when its data differs, so nothing is lost silently.
    pub fn keep_phonetics(&mut self, list: Vec<PhoneticString>) {
        let mut kept: Vec<PhoneticString> = Vec::new();
        let mut index: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
        let mut conflicts = 0usize;
        for p in list {
            match index.get(p.text.as_str()) {
                Some(&i) => {
                    if kept.get(i).is_some_and(|k| *k != p) {
                        conflicts += 1;
                    }
                }
                None => {
                    index.insert(p.text.clone(), kept.len());
                    kept.push(p);
                }
            }
        }
        if conflicts > 0 {
            self.warn(format!("shared strings: {conflicts} phonetic readings were dropped because another <si> with the same text already had one"));
        }
        self.phonetics = kept;
    }
    /// A fresh id for a chart, picture, shape or table.
    pub fn next_object_id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        id
    }
    pub fn style(&self, xf: Option<u32>) -> StyleId {
        xf.and_then(|i| self.xf_map.get(i as usize).copied()).unwrap_or_default()
    }
    /// Reads and parses an optional part: problems other than size limits become warnings.
    pub fn optional_xml(&mut self, part: &str) -> Result<Option<El>, IoError> {
        match self.pkg.read_xml(part) {
            Ok(Some(e)) => Ok(Some(e)),
            Ok(None) => {
                self.warn(format!("missing part {part}"));
                Ok(None)
            }
            Err(IoError::TooLarge(m)) => Err(IoError::TooLarge(m)),
            Err(e) => {
                self.warn(format!("skipped {part}: {e}"));
                Ok(None)
            }
        }
    }

    /// Reads and parses an optional part, also returning its text: a chart part is kept byte for
    /// byte so its unmodelled options survive a save. Problems other than size limits become
    /// warnings, as in [`Self::optional_xml`].
    pub fn optional_xml_text(&mut self, part: &str) -> Result<Option<(El, String)>, IoError> {
        match self.pkg.read(part) {
            Ok(Some(bytes)) => match xml::parse(&bytes) {
                Ok(e) => Ok(Some((e, String::from_utf8_lossy(&bytes).into_owned()))),
                Err(e) => {
                    self.warn(format!("skipped {part}: {e}"));
                    Ok(None)
                }
            },
            Ok(None) => {
                self.warn(format!("missing part {part}"));
                Ok(None)
            }
            Err(IoError::TooLarge(m)) => Err(IoError::TooLarge(m)),
            Err(e) => {
                self.warn(format!("skipped {part}: {e}"));
                Ok(None)
            }
        }
    }
}

pub fn find_rel<'r>(rels: &'r [Rel], kind: &str) -> Option<&'r Rel> {
    rels.iter().find(|r| r.kind == kind)
}

pub fn read_xlsx(bytes: &[u8]) -> Result<(Workbook, ReadReport), IoError> {
    read_xlsx_with(bytes, ReadPlan::default())
}

/// [`read_xlsx`], choosing whether completed bands go to a page file while the sheets are read.
/// The engine passes true for a package large enough that the live model would dominate memory;
/// the plain entry point stays live so tests and small files pay nothing for paging. A workbook
/// opened from bytes has no folder, so its pages go to the temp directory.
pub fn read_xlsx_paged(bytes: &[u8], paging: bool) -> Result<(Workbook, ReadReport), IoError> {
    read_xlsx_with(bytes, ReadPlan { paging, ..ReadPlan::default() })
}

/// [`read_xlsx_with`]'s plan builder for a public [`ReadOptions`].
impl ReadPlan {
    pub(crate) fn from_options(options: ReadOptions) -> ReadPlan {
        let spill = options.paging.then_some(SpillTarget { dir: options.spill_dir, name: options.spill_name, temp: options.spill_temp });
        let (part, total) = crate::package::limits();
        let limits = (options.max_part.unwrap_or(part), options.max_total.unwrap_or(total));
        ReadPlan { paging: options.paging, spill, known_function: options.known_function, limits, ..ReadPlan::default() }
    }
}

/// [`read_xlsx`] with the row-reading plan spelled out: tests use it to read one fixture whole, in
/// chunks and streamed, and to hold the three against each other.
pub(crate) fn read_xlsx_with(bytes: &[u8], plan: ReadPlan) -> Result<(Workbook, ReadReport), IoError> {
    read_package(Package::open_with(bytes, plan.limits)?, plan)
}

/// [`read_xlsx`] from a file, decompressing parts as they are needed instead of holding the file.
pub fn read_xlsx_file(path: &std::path::Path) -> Result<(Workbook, ReadReport), IoError> {
    read_xlsx_file_with(path, ReadOptions::default())
}

/// [`read_xlsx_file`] with the reader allowed to spill completed bands to a page file.
pub fn read_xlsx_file_paged(path: &std::path::Path, paging: bool) -> Result<(Workbook, ReadReport), IoError> {
    read_xlsx_file_with(path, ReadOptions { paging, ..ReadOptions::default() })
}

/// [`read_xlsx_file`] with everything the read may be told: whether to page, and where the page
/// file may live and what it may be called. The engine opens by path through this, so a spill goes
/// beside the document rather than into the system temp directory (which may be a tmpfs, where
/// paging would silently land in RAM).
pub fn read_xlsx_file_with(path: &std::path::Path, options: ReadOptions) -> Result<(Workbook, ReadReport), IoError> {
    read_xlsx_file_with_progress(path, options, None)
}

/// [`read_xlsx_file_with`] counting its rows off `progress`: the same unit the writer counts in, so
/// one card fills a track for either end of the file.
pub fn read_xlsx_file_with_progress(
    path: &std::path::Path,
    options: ReadOptions,
    progress: Option<&crate::progress::Progress>,
) -> Result<(Workbook, ReadReport), IoError> {
    let plan = ReadPlan::from_options(options);
    let file = std::fs::File::open(path).map_err(|e| IoError::Format(format!("{}: {e}", path.display())))?;
    read_package_progress(Package::open_file_with(file, plan.limits)?, plan, progress)
}

fn read_package(pkg: Package<'_>, plan: ReadPlan) -> Result<(Workbook, ReadReport), IoError> {
    read_package_progress(pkg, plan, None)
}

/// [`read_package`] reporting how far it has got, in rows: the same unit the writer counts in, so
/// one card can show either end of the file.
fn read_package_progress(pkg: Package<'_>, plan: ReadPlan, progress: Option<&crate::progress::Progress>) -> Result<(Workbook, ReadReport), IoError> {
    let mut cx = Ctx {
        pkg,
        report: ReadReport::default(),
        sst: vec![],
        phonetics: vec![],
        xf_map: vec![],
        dxfs: vec![],
        palette: crate::tables::INDEXED.to_vec(),
        date_system: DateSystem::D1900,
        styles: StyleTable::default(),
        persons: Default::default(),
        next_id: 1,
        num_fmts: Default::default(),
        cell_pictures: vec![],
        cf_ext_ids: vec![],
        sheet_ext: false,
        widget_frames: vec![],
        controls_modelled: std::collections::HashSet::new(),
        vml_only_unmodelled: false,
    };
    let root_rels = cx.pkg.rels("")?;
    let wb_part = find_rel(&root_rels, "officeDocument").map(|r| r.target.clone()).unwrap_or_else(|| "xl/workbook.xml".into());
    let wb_xml = match cx.pkg.read_xml(&wb_part)? {
        Some(x) => x,
        None => {
            if cx.pkg.has("xl/workbook.xml") && wb_part != "xl/workbook.xml" {
                cx.pkg.read_xml("xl/workbook.xml")?.ok_or_else(|| IoError::Format("no workbook part".into()))?
            } else if cx.pkg.has("content.xml") {
                return Err(IoError::Format("this is an OpenDocument file, not XLSX".into()));
            } else {
                return Err(IoError::Format("no workbook part".into()));
            }
        }
    };
    if wb_xml.name != "workbook" {
        return Err(IoError::Format(format!("unexpected root element <{}> in workbook part", wb_xml.name)));
    }
    let wb_rels = cx.pkg.rels(&wb_part)?;
    let mut kept = crate::passthrough::KeptReader::new(&mut cx);
    cx.cell_pictures = match crate::richdata::read(&mut cx, &wb_rels) {
        Ok(pictures) => pictures,
        Err(error) => {
            cx.warn(format!("cell-picture data could not be read ({error}); scalar fallbacks were retained"));
            vec![]
        }
    };
    let mut wb = Workbook::new();
    wb.sheets.clear();

    // Styles and theme. Cell checkboxes live in the feature property bags, which styles refer to.
    let mut checkboxes = Vec::new();
    if let Some(r) = find_rel(&wb_rels, "FeaturePropertyBag").cloned()
        && let Some(x) = cx.optional_xml(&r.target)?
    {
        checkboxes = crate::feature_bags::checkbox_complements(&x);
    }
    if let Some(r) = find_rel(&wb_rels, "styles").cloned() {
        if let Some(x) = cx.optional_xml(&r.target)? {
            let StylesIn { xfs, dxfs, palette, named, num_fmts } = read_styles(&x, &checkboxes);
            cx.num_fmts = num_fmts;
            // Cell format 0 is the Normal cell format: everything on it (font, number format,
            // fill, borders, alignment, protection) is what a cell without its own format shows
            // (#1013).
            if let Some(normal) = xfs.first() {
                cx.styles = StyleTable::with_default(normal.clone());
            }
            cx.xf_map = xfs.into_iter().enumerate().map(|(i, s)| if i == 0 { StyleId::DEFAULT } else { cx.styles.intern(s) }).collect();
            cx.dxfs = dxfs;
            cx.palette = palette;
            wb.cell_styles = named;
        }
    } else {
        cx.warn("no styles part");
    }
    if let Some(r) = find_rel(&wb_rels, "theme").cloned()
        && let Some(x) = cx.optional_xml(&r.target)?
    {
        wb.theme = crate::theme::read_theme(&x);
    }
    // Shared strings, streamed item by item. Phonetic (furigana) runs are kept next to the text
    // they annotate, so an open + save does not delete them.
    if let Some(r) = find_rel(&wb_rels, "sharedStrings").cloned() {
        match cx.pkg.read(&r.target)? {
            Some(b) => {
                let mut sst = Vec::new();
                let mut phonetics = Vec::new();
                let mut dropped = 0usize;
                let res = xml::parse_streaming(&b, &["si"], &mut |si| {
                    let text = xml::rich_text(si);
                    let raw = si.kids("rPh").count();
                    let (runs, props) = xml::phonetic_data(si, &text);
                    dropped += raw.saturating_sub(runs.len());
                    if !runs.is_empty() || props.is_some() {
                        phonetics.push(PhoneticString { text: text.clone(), runs, props });
                    }
                    sst.push(Arc::from(text));
                    Ok(())
                });
                if let Err(e) = res {
                    cx.warn(format!("shared strings are damaged ({e}); kept {} strings", sst.len()));
                }
                if dropped > 0 {
                    cx.warn(format!("shared strings: {dropped} phonetic runs were dropped (bad sb/eb or no reading)"));
                }
                cx.sst = sst;
                cx.keep_phonetics(phonetics);
            }
            None => cx.warn(format!("missing part {}", r.target)),
        }
    }

    if let Some(r) = find_rel(&wb_rels, "person").cloned()
        && let Ok(Some(x)) = cx.pkg.read_xml(&r.target)
    {
        for p in x.kids("person") {
            if let (Some(id), Some(n)) = (p.attr("id"), p.attr("displayName")) {
                cx.persons.insert(id.to_string(), n.to_string());
            }
        }
    }

    // Workbook properties.
    if let Some(p) = wb_xml.child("workbookPr") {
        if p.flag("date1904", false) {
            cx.date_system = DateSystem::D1904;
        }
        wb.show_objects = match p.attr("showObjects") {
            Some("none") => ShowObjects::None,
            Some("placeholders") => ShowObjects::Placeholders,
            _ => ShowObjects::All,
        };
        // Trust Center › Privacy Options › "Remove personal information from file properties on
        // save". Kept so saving does not clear it.
        wb.remove_personal_info = p.flag("filterPrivacy", false);
    }
    wb.date_system = cx.date_system;
    if let Some(c) = wb_xml.child("calcPr") {
        wb.calc.mode = match c.attr("calcMode") {
            Some("manual") => CalcMode::Manual,
            Some("autoNoTable") => CalcMode::AutomaticExceptTables,
            _ => CalcMode::Automatic,
        };
        wb.calc.iterative = c.flag("iterate", false);
        wb.calc.full_calc_on_load = c.flag("fullCalcOnLoad", false);
        if let Some(n) = c.attr_u32("iterateCount") {
            wb.calc.set_max_iterations(n);
        }
        if let Some(d) = c.attr_f64("iterateDelta") {
            wb.calc.set_max_change(d);
        }
        wb.calc.precision_as_displayed = !c.flag("fullPrecision", true);
        // R1C1 reference style: kept with the file (Cella itself shows A1 references).
        wb.calc.r1c1 = c.attr("refMode") == Some("R1C1");
    }
    if let Some(p) = wb_xml.child("workbookProtection") {
        wb.protected_structure = p.flag("lockStructure", false);
        wb.structure_password = if wb.protected_structure { crate::sheet_read::read_password(p, "workbook") } else { None };
    }
    // The workbook window: which sheet is active and how the window displays it. Absent attributes
    // take the format's defaults, which is also what a workbook without a <workbookView> gets.
    let view_el = wb_xml.path(&["bookViews", "workbookView"]);
    let active_tab = view_el.and_then(|v| v.attr_u32("activeTab")).unwrap_or(0) as usize;
    if let Some(v) = view_el {
        wb.view = WorkbookView {
            show_sheet_tabs: v.flag("showSheetTabs", true),
            show_horizontal_scroll: v.flag("showHorizontalScroll", true),
            show_vertical_scroll: v.flag("showVerticalScroll", true),
            tab_ratio: v.attr_u32("tabRatio").unwrap_or(600).min(WorkbookView::MAX_TAB_RATIO),
        };
    }

    // Sheets. `file_to_model[i]` maps the i-th <sheet> to a model sheet index.
    let mut file_to_model: Vec<Option<usize>> = vec![];
    // Legacy formula cells per model sheet, rewritten once names and tables are known.
    let mut legacy_formulas: Vec<(usize, Vec<cella_core::CellRef>)> = vec![];
    let mut pivot_caches = crate::pivot::CachesIn::new(&wb_xml, &wb_rels);
    let sheet_els: Vec<El> = wb_xml.child("sheets").map(|s| s.kids("sheet").cloned().collect()).unwrap_or_default();
    if let Some(p) = progress {
        // A worksheet says how many rows it holds in its `<dimension>`; peeking the first few
        // kilobytes of each part is cheap and gives the bar a real length before the first row is
        // decoded. A part without one gets a row for its header, and the read's `finish` covers
        // whatever the estimate missed.
        for se in &sheet_els {
            let Some(rel) = se.attr("id").and_then(|id| wb_rels.iter().find(|r| r.id == id)) else { continue };
            if rel.kind != "worksheet" {
                continue;
            }
            let rows = cx.pkg.peek(&rel.target, 8192).as_deref().and_then(dimension_rows).unwrap_or(1);
            p.add_total(rows);
        }
    }
    for (i, se) in sheet_els.iter().enumerate() {
        let name = se.attr("name").unwrap_or("").to_string();
        let rel = se.attr("id").and_then(|id| wb_rels.iter().find(|r| r.id == id)).cloned();
        let Some(rel) = rel else {
            cx.warn(format!("sheet \"{name}\" has no part; skipped"));
            file_to_model.push(None);
            continue;
        };
        if rel.kind == "chartsheet" {
            // A chart sheet: one chart on a tab of its own, no cells. Modelled like a worksheet, so
            // it is saved as a real chartsheet part instead of being carried through untouched.
            let name = unique_name(&wb, &name, i);
            let mut sheet = Sheet::empty_chart_sheet(name.clone());
            let representable = match read_chart_sheet(&mut cx, &rel.target, &name, &mut sheet) {
                Ok(ok) => ok,
                Err(IoError::TooLarge(m)) => return Err(IoError::TooLarge(m)),
                Err(e) => {
                    cx.warn(format!("chart sheet \"{name}\" could not be read ({e}); it was kept as it was and is not shown"));
                    false
                }
            };
            if !representable {
                // Kept whole through the pass-through, exactly as before chart sheets were modelled:
                // a sheet Cella cannot represent is never half-modelled.
                file_to_model.push(None);
                continue;
            }
            sheet.visibility = match se.attr("state") {
                Some("hidden") => Visibility::Hidden,
                Some("veryHidden") => Visibility::VeryHidden,
                _ => Visibility::Visible,
            };
            sheet.preserved = kept.chart_sheet(&mut cx, &rel.target, &name);
            file_to_model.push(Some(wb.sheets.len()));
            wb.sheets.push(Arc::new(sheet));
            continue;
        }
        if rel.kind != "worksheet" {
            cx.warn(format!("sheet \"{name}\" is a {} and was skipped", rel.kind));
            file_to_model.push(None);
            continue;
        }
        let name = unique_name(&wb, &name, i);
        cx.sheet_ext = false;
        let (mut sheet, legacy) = match crate::sheet_read::read_sheet_with_progress(&mut cx, &rel.target, &name, &plan, progress) {
            Ok(s) => s,
            Err(IoError::TooLarge(m)) => return Err(IoError::TooLarge(m)),
            Err(e) => {
                cx.warn(format!("sheet \"{name}\" could not be read: {e}"));
                (Sheet::new(name.clone()), Vec::new())
            }
        };
        match crate::pivot::read_pivots(&mut cx, &mut pivot_caches, &rel.target, &name) {
            Ok(p) => sheet.pivots = p,
            Err(IoError::TooLarge(m)) => return Err(IoError::TooLarge(m)),
            Err(e) => cx.warn(format!("PivotTables on sheet \"{name}\" could not be read: {e}")),
        }
        sheet.preserved = kept.sheet(&mut cx, &rel.target, &name, &sheet.pivots);
        sheet.visibility = match se.attr("state") {
            Some("hidden") => Visibility::Hidden,
            Some("veryHidden") => Visibility::VeryHidden,
            _ => Visibility::Visible,
        };
        if !legacy.is_empty() {
            legacy_formulas.push((wb.sheets.len(), legacy));
        }
        file_to_model.push(Some(wb.sheets.len()));
        wb.sheets.push(Arc::new(sheet));
    }
    if wb.sheets.is_empty() {
        cx.warn("the workbook has no worksheets; added an empty sheet");
        wb.sheets.push(Arc::new(Sheet::new("Sheet1")));
    }
    wb.active_sheet = file_to_model.get(active_tab).copied().flatten().unwrap_or(0);

    // A row's `hidden` bit means one of two things, and the file cannot say which: the filter hid
    // it, or a person did. The sheet keeps the first in the filter's bitmap (which Clear Filter
    // gives back) and the second in the line map. Ask the filtering rules, once the workbook can
    // format a cell — that is why this runs here and not per sheet.
    heal_filter_hidden(&mut wb);

    // Defined names. Chartex parts refer to their data through hidden `_xlchart.*` names.
    let mut chart_names: Vec<(String, String)> = vec![];
    if let Some(dn) = wb_xml.child("definedNames") {
        for d in dn.kids("definedName") {
            let Some(name) = d.attr("name") else { continue };
            let scope = match d.attr_u32("localSheetId") {
                Some(i) => match file_to_model.get(i as usize).copied().flatten() {
                    Some(m) => Some(m),
                    None => continue,
                },
                None => None,
            };
            let text = d.text.trim();
            let lname = name.to_ascii_lowercase();
            if lname == "_xlnm._filterdatabase" {
                continue;
            }
            if lname.starts_with("_xlchart.") {
                chart_names.push((lname, crate::fmla::from_file(&crate::chart::chart_ref_from_file(text))));
                continue;
            }
            if lname == "_xlnm.print_area" || lname == "_xlnm.print_titles" {
                if let Some(si) = scope
                    && let Some(sheet) = wb.sheet_mut(si)
                {
                    if lname == "_xlnm.print_area" {
                        sheet.print.print_area = parse_print_area(text);
                    } else {
                        let (rows, cols) = parse_print_titles(text);
                        sheet.print.title_rows = rows;
                        sheet.print.title_cols = cols;
                    }
                }
                continue;
            }
            wb.names.push(DefinedName {
                name: name.to_string(),
                scope,
                formula: crate::fmla::from_file(text),
                comment: d.attr("comment").unwrap_or("").to_string(),
                hidden: d.flag("hidden", false),
            });
        }
    }

    if !chart_names.is_empty() {
        let resolve = |f: &mut String| {
            if let Some((_, r)) = chart_names.iter().find(|(n, _)| f.eq_ignore_ascii_case(n)) {
                *f = r.clone();
            }
        };
        for sheet in wb.sheets.iter_mut().filter(|s| !s.charts.is_empty()) {
            for ch in Arc::make_mut(sheet).charts.iter_mut() {
                for s in ch.series.iter_mut() {
                    resolve(&mut s.values);
                    s.categories.iter_mut().for_each(&resolve);
                    s.name.iter_mut().for_each(&resolve);
                }
                // A kept chartex part refers to its data through these names: keep them with the
                // part so the writer can define them again.
                ch.keep_chart_names(&chart_names);
            }
        }
    }

    // Document properties.
    if let Some(r) = find_rel(&root_rels, "core-properties").cloned()
        && let Ok(Some(x)) = cx.pkg.read_xml(&r.target)
    {
        let get = |n: &str| x.child(n).map(|e| e.text.clone()).unwrap_or_default();
        wb.props.title = get("title");
        wb.props.subject = get("subject");
        wb.props.author = get("creator");
        wb.props.keywords = get("keywords");
        wb.props.description = get("description");
    }
    if let Some(r) = find_rel(&root_rels, "extended-properties").cloned()
        && let Ok(Some(x)) = cx.pkg.read_xml(&r.target)
    {
        wb.props.company = x.child("Company").map(|e| e.text.clone()).unwrap_or_default();
    }

    // A VBA project is carried through unchanged: Cella never runs macros, but preserving the
    // binary keeps macro-enabled workbooks from being silently stripped on save.
    if let Some(r) = find_rel(&wb_rels, "vbaProject").cloned() {
        match cx.pkg.read(&r.target) {
            Ok(Some(data)) => {
                wb.vba_project = Some(data.into());
                cx.warn("macros (VBA project) were kept but not executed");
            }
            Ok(None) => cx.warn("macros (VBA project) reference a missing part and were dropped"),
            Err(IoError::TooLarge(m)) => return Err(IoError::TooLarge(m)),
            Err(e) => cx.warn(format!("macros (VBA project) could not be read and were dropped: {e}")),
        }
    }
    wb.preserved = kept.workbook(&mut cx, &wb_part, &wb_xml, &file_to_model);
    // Slicers and timelines the pass-through kept: model the plain ones and take them out of the
    // kept content (anything it cannot model stays byte-identical). Needs the preserved parts, so
    // it runs after them.
    crate::slicer::read(&mut wb, &mut cx, &wb_xml, &wb_rels);
    // The workbook's Get & Transform queries, from our own part. A part that is missing, oversized
    // or broken is a warning, never a failure of the open.
    crate::queries::read(&mut cx, &mut wb);
    // Model PivotTables, from our own part: their definition is not an Excel PivotTable.
    crate::model_pivots::read(&mut cx, &mut wb);
    // Calls of LAMBDA names are spelled like the names (the parser upper-cases them).
    wb.apply_name_call_case();
    // Legacy formulas read as dynamic-array formulas with Excel's implicit `@`. Names and tables
    // are loaded by now, which is what the analysis reads.
    crate::array_formula::apply_legacy(&mut wb, legacy_formulas);
    wb.styles = cx.styles;
    wb.phonetics = cx.phonetics;
    if let Some(p) = progress {
        p.finish();
    }
    Ok((wb, cx.report))
}

/// Reads the chart a chart sheet shows: `<chartsheet><drawing r:id="…"/></chartsheet>` → a
/// drawing part → one chart frame → the chart part (ECMA-376 Part 1, §19.3 chart sheets). Returns
/// whether the sheet can be represented at all, warning about what stopped it (a missing drawing or
/// chart part, a chart kind Cella does not model). `false` leaves the sheet to the
/// pass-through, which keeps it byte for byte — a sheet is never half-modelled.
fn read_chart_sheet(cx: &mut Ctx<'_>, part: &str, name: &str, sheet: &mut Sheet) -> Result<bool, IoError> {
    let Some(x) = cx.optional_xml(part)? else { return Ok(false) };
    let Some(rid) = x.child("drawing").and_then(|d| d.attr("id")) else {
        cx.warn(format!("chart sheet \"{name}\" shows no drawing: it was kept as it was and is not shown"));
        return Ok(false);
    };
    let rels = cx.pkg.rels(part)?;
    let Some(rel) = rels.iter().find(|r| r.id == rid && !r.external) else {
        cx.warn(format!("chart sheet \"{name}\": the relationship {rid} of its drawing names nothing; it was kept as it was"));
        return Ok(false);
    };
    let drawing = rel.target.clone();
    crate::drawing::read_drawing(cx, &drawing, sheet)?;
    // A chart sheet is one chart and nothing else: pictures, shapes and equations a drawing carries
    // there are not part of the sheet, and only the first chart fits.
    sheet.images.clear();
    sheet.shapes.clear();
    sheet.equations.clear();
    if !sheet.kept_charts.is_empty() {
        sheet.kept_charts.clear();
        sheet.charts.clear();
        cx.warn(format!("chart sheet \"{name}\" holds a chart kind Cella does not model; it was kept as it was and is not shown"));
        return Ok(false);
    }
    match sheet.charts.len() {
        0 => {
            cx.warn(format!("chart sheet \"{name}\": its chart part is missing or damaged; it was kept as it was and is not shown"));
            Ok(false)
        }
        n => {
            if n > 1 {
                cx.warn(format!("chart sheet \"{name}\" holds {n} charts; a chart sheet shows one, so the rest were dropped"));
            }
            sheet.charts.truncate(1);
            Ok(true)
        }
    }
}

pub(crate) fn unique_name(wb: &Workbook, name: &str, i: usize) -> String {
    let mut base: String = name.chars().filter(|c| !matches!(c, ':' | '\\' | '/' | '?' | '*' | '[' | ']')).take(31).collect();
    if base.trim().is_empty() {
        base = format!("Sheet{}", i + 1);
    }
    if wb.sheet_index(&base).is_none() {
        return base;
    }
    (2..).map(|n| format!("{} ({n})", base.chars().take(25).collect::<String>())).find(|n| wb.sheet_index(n).is_none()).unwrap_or(base)
}

/// Strips a sheet qualifier (`'My Sheet'!$A$1` → `$A$1`).
fn strip_sheet(s: &str) -> &str {
    match s.rfind('!') {
        Some(i) => s.get(i + 1..).unwrap_or(""),
        None => s,
    }
}

pub fn parse_print_area(text: &str) -> Option<RangeRef> {
    let first = text.split(',').next()?;
    let r = strip_sheet(first.trim()).replace('$', "");
    RangeRef::parse(&r)
}

pub fn parse_print_titles(text: &str) -> (Option<(u32, u32)>, Option<(u32, u32)>) {
    let mut rows = None;
    let mut cols = None;
    for part in text.split(',') {
        let p = strip_sheet(part.trim()).replace('$', "");
        let Some((a, b)) = p.split_once(':') else { continue };
        if let (Ok(r0), Ok(r1)) = (a.parse::<u32>(), b.parse::<u32>()) {
            if r0 >= 1 && r1 >= r0 && r1 <= cella_core::MAX_ROWS {
                rows = Some((r0 - 1, r1 - 1));
            }
        } else if let (Some(c0), Some(c1)) = (cella_core::letters_to_col(a), cella_core::letters_to_col(b))
            && c1 >= c0
        {
            cols = Some((c0, c1));
        }
    }
    (rows, cols)
}

/// Move every hidden row's bit to where the sheet keeps it: the filter's bitmap when the filter
/// would hide that row too, the line map when it would not.
fn heal_filter_hidden(wb: &mut Workbook) {
    for si in 0..wb.sheets.len() {
        heal_sheet_filter_hidden(wb, si);
    }
}

/// The per-sheet half of [`heal_filter_hidden`].
///
/// A file stores a row its filter hides as `hidden="1"`, and the row carries its other attributes
/// (a height, a whole-row style, an outline level) in the same element — the format has one place
/// for all of them. The sheet keeps the hidden bit somewhere else: in its filter bitmap, which
/// answers "hidden?" and `row_top` in constant time and gives the rows back when the filter is
/// cleared. Read the way the file is written, a million-row filter becomes a million line infos,
/// which every scroll and every frame then walked (see `FilterHidden`).
///
/// A row hidden *by hand* inside a filter's range is the case the format cannot express: the
/// filter would show it, so it belongs in the line map and stays hidden when the filter clears.
/// Moving every hidden row into the bitmap hid it in a way no Clear Filter could show, and the
/// sheet in memory disagreed with the one read back (the command-sequence soak's seed 9).
fn heal_sheet_filter_hidden(wb: &mut Workbook, si: usize) {
    let Some(sh) = wb.sheets.get(si) else { return };
    let ranges = sh.filter_row_ranges();
    if ranges.is_empty() {
        return;
    }
    let by_a_filter = |row: u32| ranges.iter().any(|(a, b)| row >= *a && row <= *b);
    let hidden: Vec<u32> = sh.rows.iter().filter(|(_, info)| info.hidden).map(|(row, _)| row).collect();
    let inside: Vec<u32> = hidden.into_iter().filter(|row| by_a_filter(*row)).collect();
    if inside.is_empty() {
        return;
    }
    let mut the_filter_hides: std::collections::BTreeSet<u32> = std::collections::BTreeSet::new();
    if let Some(af) = &sh.autofilter {
        the_filter_hides.extend(cella_model::filter::hidden_among(wb, sh, af, &inside));
    }
    // A second filtered table keeps its own criteria (the first one was promoted to the sheet's
    // filter on read); its dropdown is as real as the sheet's.
    for t in &sh.tables {
        if !t.filter.is_empty() {
            let af = cella_model::AutoFilter { range: t.filter_range(), criteria: t.filter.clone() };
            the_filter_hides.extend(cella_model::filter::hidden_among(wb, sh, &af, &inside));
        }
    }
    let moved: Vec<u32> = inside.into_iter().filter(|row| the_filter_hides.contains(row)).collect();
    let Some(sheet) = std::sync::Arc::get_mut(&mut wb.sheets[si]) else { return };
    for row in &moved {
        // Only the bit moves: the height, style and outline level stay where the writer looks for
        // them. An entry with nothing left but the hidden bit is the bitmap's alone, as before.
        let emptied = match sheet.rows.get_mut(row) {
            Some(info) => {
                info.hidden = false;
                *info == cella_model::LineInfo::default()
            }
            None => false,
        };
        if emptied {
            sheet.rows.remove(row);
        }
    }
    let mut rows: Vec<u32> = sheet.filter_hidden.rows().collect();
    rows.extend(moved);
    let saved = sheet.filter_hidden.take_saved();
    sheet.filter_hidden = cella_model::FilterHidden::build(rows, saved);
}

/// The rows a worksheet part's `<dimension ref="A1:X1048576"/>` says it holds, from the part's
/// first bytes. `None` when the header has no dimension or it cannot be read.
fn dimension_rows(head: &[u8]) -> Option<u64> {
    let text = String::from_utf8_lossy(head);
    let at = text.find("<dimension")?;
    let tag = &text[at..];
    let ref_at = tag.find("ref=\"")? + 5;
    let end = tag[ref_at..].find('"')? + ref_at;
    let r = cella_core::RangeRef::parse(&tag[ref_at..end])?;
    Some(u64::from(r.end.row) + 1)
}
