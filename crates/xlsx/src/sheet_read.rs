//! Reading worksheet parts.

use crate::IoError;
use crate::fmla::from_file;
use crate::package::Rel;
use crate::read::Ctx;
use crate::styles::read_color;
use crate::tables::{col_width_to_px, paper_name, pt_to_px};
use crate::xml::{self, El};
use cella_core::date::{serial_from_ymd, time_fraction};
use cella_core::{CellError, CellRef, DateSystem, MAX_COLS, MAX_ROWS, RangeRef, Value};
use cella_model::{
    AutoFilter, Cell, CfOperator, CfRule, CfValueKind, Comment, CondFormat, EditRange, ErrorStyle, FilterCriterion, Formula, Hyperlink, LineInfo,
    NoteBox, NoteCorner, Orientation, PageOrder, PasswordHash, Sheet, SheetProtection, Sparkline, SparklineKind, Table, TableColumn, TotalsFn,
    Validation, ValidationKind, XmlColumnPr,
};
use std::collections::HashMap;
use std::sync::Arc;
#[cfg(test)]
use std::sync::atomic::{AtomicU64, Ordering};

mod parts;
mod rules;

pub(crate) use parts::{promote_table_filter, read_comments, read_hyperlinks, read_note_shapes, read_threaded};
pub use parts::{read_autofilter, read_table};
pub(crate) use rules::{read_cf, read_validation};

/// One `t="shared"` family: the master cell's shape, so a member is a print and an `Arc` clone
/// instead of a parse and a tree shift (a file from Excel names its families, which is what makes
/// one parse for two million formulas possible — SHAPE-SHARING.md §3.4.3).
struct Shared {
    anchor: CellRef,
    shape: Option<Arc<cella_formula::Shape>>,
    text: String,
    /// The master formula was unwrapped from Google Sheets' export wrapper: its copies are
    /// dynamic-array formulas too.
    unwrapped: bool,
}
/// First-version limits for T (ordinary fill-formula reuse): see `try_fill_reuse`. These are
/// optimization bounds, not file limits — a formula past any of them takes the unmodified path.
const MAX_FILL_CANDIDATES: usize = 32;
const MAX_FILL_TEXT_LEN: usize = 128;
const MAX_FILL_NODES: usize = 15;
/// One column's T candidate: a previously parsed, proven fill formula for `prev`, kept only
/// inside one `RowState` (one sheet read or one decode chunk). Lazy and capped: the vec stays
/// empty on a pure-data sheet and never holds more than [`MAX_FILL_CANDIDATES`] columns.
struct FillCandidate {
    col: u32,
    prev: CellRef,
    shape: Arc<cella_formula::Shape>,
}
/// Test-only counters for T, shared through one read's `ReadPlan`/`DecodeCtx`/`RowState`s
/// (atomics, because chunk threads record into the same counters). Never in production builds.
#[cfg(test)]
#[derive(Debug, Default)]
pub(crate) struct FillReuseStats {
    attempt_count: AtomicU64,
    hit_count: AtomicU64,
    fallback_count: AtomicU64,
    chunk_count: AtomicU64,
    seed_count: AtomicU64,
}
#[cfg(test)]
impl FillReuseStats {
    pub(crate) fn attempts(&self) -> u64 {
        self.attempt_count.load(Ordering::Relaxed)
    }
    pub(crate) fn hits(&self) -> u64 {
        self.hit_count.load(Ordering::Relaxed)
    }
    pub(crate) fn fallbacks(&self) -> u64 {
        self.fallback_count.load(Ordering::Relaxed)
    }
    pub(crate) fn chunks_started(&self) -> u64 {
        self.chunk_count.load(Ordering::Relaxed)
    }
    pub(crate) fn seeds(&self) -> u64 {
        self.seed_count.load(Ordering::Relaxed)
    }
    fn record_attempt(&self) {
        self.attempt_count.fetch_add(1, Ordering::Relaxed);
    }
    fn record_hit(&self) {
        self.hit_count.fetch_add(1, Ordering::Relaxed);
    }
    fn record_fallback(&self) {
        self.fallback_count.fetch_add(1, Ordering::Relaxed);
    }
    fn record_chunk(&self) {
        self.chunk_count.fetch_add(1, Ordering::Relaxed);
    }
    fn record_seed(&self) {
        self.seed_count.fetch_add(1, Ordering::Relaxed);
    }
}
#[derive(Default)]
struct RowState {
    next_row: u32,
    shared: HashMap<u32, Shared>,
    /// The shapes this part's formulas intern into: one table per worksheet part read, entries
    /// `Weak`, so a shape dies with the last cell that holds it. It lives here because the shapes
    /// are made here — a read is where the same shape is seen a million times (the `t="shared"`
    /// families, or two columns of one fill) — and it needs no plumbing past the read: the cells
    /// hold the `Arc`s. Never a `static` (it would share shapes across documents and never free
    /// them); one table per workbook is a session's own choice, and equal shapes from two parts of
    /// one workbook simply end up as two `Arc`s with the same tree.
    shapes: cella_formula::ShapeTable,
    /// Legacy array ranges: cached values inside them (other than the anchor) are not stored, so
    /// the formula fills them again on recalculation. Dynamic-array spills are not here: the file
    /// keeps their values, which [`adopt_spills`] moves to the sheet's spill map afterwards.
    derived: Vec<RangeRef>,
    dropped: u64,
    rows: u64,
    /// The row being read (0-based) and the next column when a `<c>` has no `r`.
    row: u32,
    next_col: u32,
    /// The current `<row>` was outside the grid, so its cells are dropped.
    skip_row: bool,
    /// The cells of the row being read, handed to the store in one go and reused for the next row.
    row_cells: Vec<(u32, Cell)>,
    /// Cells whose formula arrived without dynamic-array metadata (see
    /// [`crate::array_formula::apply_legacy`]): rewritten once names and tables are loaded.
    legacy: Vec<CellRef>,
    /// A formula on this part mentions an external reference: gates the reader's
    /// external-cache registration scan (see `Sheet::has_external_refs`).
    saw_external: bool,
    /// T candidates by column (see [`FillCandidate`]). Empty until a normal formula proves
    /// itself reusable; never shared across sheets, chunks or reads.
    fill: Vec<FillCandidate>,
    #[cfg(test)]
    fill_stats: Option<Arc<FillReuseStats>>,
    #[cfg(test)]
    fill_reuse_disabled: bool,
}
/// The read-only half of [`Ctx`] that row decoding needs: shared strings, cell formats, value
/// metadata and the date system. Nothing here mutates, so row chunks can share one — that is what
/// makes the parallel read below possible. Warnings are collected by the caller instead, in
/// document order.
pub(crate) struct DecodeCtx<'a> {
    sst: &'a [Arc<str>],
    sst_rich: &'a std::collections::BTreeMap<usize, Arc<[cella_model::RichRun]>>,
    xf_map: &'a [cella_model::StyleId],
    pictures: &'a [Option<Arc<cella_model::CellPicture>>],
    date_system: DateSystem,
    /// The functions the evaluator can calculate: a Google Sheets export wrapper is unwrapped
    /// only when every function it holds is one.
    known: crate::KnownFunctions,
    #[cfg(test)]
    fill_stats: Option<Arc<FillReuseStats>>,
    #[cfg(test)]
    fill_reuse_disabled: bool,
}
impl DecodeCtx<'_> {
    fn style(&self, xf: Option<u32>) -> cella_model::StyleId {
        xf.and_then(|i| self.xf_map.get(i as usize).copied()).unwrap_or_default()
    }
}
/// Copies the test-only T switches from the decode context into a fresh row state.
#[cfg(test)]
fn apply_fill_test_config(st: &mut RowState, dc: &DecodeCtx<'_>) {
    st.fill_stats = dc.fill_stats.clone();
    st.fill_reuse_disabled = dc.fill_reuse_disabled;
}
const MAX_HYPERLINK_CELLS: u64 = 10_000;
const MAX_COLUMN_ASSIGNMENTS: u64 = 1_000_000;
/// How a worksheet part is read. Parts at least `stream_min` bytes long are decompressed as they
/// are decoded, window by window, so the buffer never grows to the size of the part; smaller ones
/// are read whole, which is faster when the whole part fits in a window anyway.
#[derive(Clone, Debug)]
pub(crate) struct ReadPlan {
    /// Parts at least this big are decompressed as they are decoded.
    pub stream_min: u64,
    /// Bytes of rows held in memory at a time while streaming.
    pub window: usize,
    /// Rows region at least this long may be cut into parallel chunks. Tests lower it so a small
    /// fixture exercises the chunked path.
    pub chunk_min: usize,
    /// Spill completed bands to a page file while reading. The engine turns this on for a
    /// workbook large enough that holding all its cells live is not worth it.
    pub paging: bool,
    /// Where the page file may live and what it may be called. `None`, or a target with no
    /// directory, leaves the store to choose the system temp directory under its own name.
    pub spill: Option<SpillTarget>,
    /// The functions the evaluator can calculate, for unwrapping Google Sheets' export wrappers.
    pub known_function: crate::KnownFunctions,
    /// The room one part and the package in all may unpack to for this read (see `ReadOptions`).
    pub limits: (u64, u64),
    /// Test-only T counters for this read; `None` outside tests that ask for them.
    #[cfg(test)]
    pub fill_stats: Option<Arc<FillReuseStats>>,
    /// Test-only switch forcing the reference (pre-T) formula path, so one test can read the
    /// same fixture with reuse on and off and compare the workbooks.
    #[cfg(test)]
    pub fill_reuse_disabled: bool,
}
/// A place and a name hint for the page file a paging read creates. The model sanitizes the hint
/// and applies the `CELLA_SPILL` policy; nothing here reaches a document or a sheet name.
#[derive(Clone, Debug, Default)]
pub(crate) struct SpillTarget {
    /// The directory to try first: the document's folder.
    pub dir: Option<std::path::PathBuf>,
    /// The document's stem, used in the file's name.
    pub name: Option<String>,
    /// The directory tried when `dir` is unusable; `None` is the system temp directory.
    pub temp: Option<std::path::PathBuf>,
}
impl Default for ReadPlan {
    fn default() -> Self {
        // One window is big enough to keep the parallel row decode busy and small enough that a
        // sheet unpacks through memory instead of into it.
        ReadPlan {
            stream_min: 64 * 1024 * 1024,
            window: 24 * 1024 * 1024,

            chunk_min: 8 * 1024 * 1024,
            paging: false,
            spill: None,
            known_function: crate::KnownFunctions::default(),
            limits: crate::package::limits(),
            #[cfg(test)]
            fill_stats: None,
            #[cfg(test)]
            fill_reuse_disabled: false,
        }
    }
}
/// What a read says when paging was asked for and no spill file could be created. It names no sheet
/// so a multi-sheet workbook reports it once: [`ReadReport`](crate::ReadReport) keeps one copy of an
/// identical warning.
fn no_spill_warning(dir: Option<&std::path::Path>) -> String {
    match dir {
        Some(dir) => format!(
            "opened without paging: no spill file could be created in {} or the temporary directory; a workbook this large will use much more memory",
            dir.display()
        ),
        None => "opened without paging: no spill file could be created in the temporary directory; a workbook this large will use much more memory"
            .to_string(),
    }
}
/// A worksheet read, counting the rows it decodes off a shared counter so the open card can
/// fill a track the way the save card does.
pub(crate) fn read_sheet_with_progress(
    cx: &mut Ctx<'_>,
    part: &str,
    name: &str,
    plan: &ReadPlan,
    progress: Option<&crate::progress::Progress>,
) -> Result<(Sheet, Vec<CellRef>), IoError> {
    let rels = cx.pkg.rels(part)?;
    let mut sheet = Sheet::new(name);
    if plan.paging {
        // Start the page file before the first row is packed, so no band is ever held live only to
        // be spilled later. A file that cannot be created leaves the sheet in the ordinary store
        // and costs one warning: a large workbook will use much more memory, but it still opens.
        let spill = plan.spill.as_ref();
        let enabled = sheet.cells.enable_paging_with(cella_model::SpillOptions {
            dir: spill.and_then(|s| s.dir.as_deref()),
            name: spill.and_then(|s| s.name.as_deref()),
            cache_bytes: None,
            temp: spill.and_then(|s| s.temp.as_deref()),
        });
        if !enabled {
            cx.warn(no_spill_warning(spill.and_then(|s| s.dir.as_deref())));
        }
    }
    let default_height = sheet.default_row_height;
    // A big worksheet is decompressed and decoded window by window; a small one is read whole,
    // which the chunked row decode then splits on its own.
    let streamed = if cx.pkg.declared_size(part).is_some_and(|size| size >= plan.stream_min) {
        stream_rows(cx, part, &mut sheet, default_height, plan, progress)?
    } else {
        Streamed::Whole(cx.pkg.read(part)?.ok_or_else(|| IoError::Format(format!("missing part {part}")))?)
    };
    let (root, warn, rows_read, dropped, legacy) = match streamed {
        Streamed::Rows(r) => r,
        Streamed::Whole(bytes) => {
            let dc = DecodeCtx {
                sst: &cx.sst,
                sst_rich: &cx.sst_rich,
                xf_map: &cx.xf_map,
                pictures: &cx.cell_pictures,
                date_system: cx.date_system,
                known: plan.known_function,
                #[cfg(test)]
                fill_stats: plan.fill_stats.clone(),
                #[cfg(test)]
                fill_reuse_disabled: plan.fill_reuse_disabled,
            };
            read_rows(&bytes, &dc, &mut sheet, default_height, name, plan, progress)
        }
    };
    for w in warn {
        cx.warn(w);
    }
    if dropped > 0 {
        cx.warn(format!("sheet \"{name}\": {dropped} cells or rows outside the 1,048,576 × 16,384 grid were dropped"));
    }
    let _ = rows_read;
    adopt_spills(&mut sheet);

    let mut fit_to_page = false;
    let mut column_assignments_left = MAX_COLUMN_ASSIGNMENTS;
    // The relationship id of the sheet's legacy VML drawing (`<legacyDrawing r:id>`), where form
    // controls keep their shapes.
    let mut legacy_rid: Option<String> = None;
    cx.cf_ext_ids.clear();
    for e in &root.children {
        match e.name.as_str() {
            "sheetPr" => {
                if let Some(t) = e.child("tabColor") {
                    sheet.tab_color = Some(read_color(t, &cx.palette));
                }
                // Data ▸ Outline ▸ Settings: where the summary line of a group sits.
                if let Some(o) = e.child("outlinePr") {
                    sheet.summary_below = o.flag("summaryBelow", true);
                    sheet.summary_right = o.flag("summaryRight", true);
                }
                fit_to_page = e.child("pageSetUpPr").is_some_and(|p| p.flag("fitToPage", false));
            }
            "sheetViews" => read_views(e, &mut sheet),
            "sheetFormatPr" => {
                if let Some(h) = e.attr_f64("defaultRowHeight") {
                    let px = pt_to_px(h);
                    if px > 0.0 {
                        sheet.default_row_height = px;
                    }
                }
                if let Some(w) = e.attr_f64("defaultColWidth") {
                    // A written width is the sheet's width, zero included: rejecting 0 kept 64 and
                    // made every column the writer sized from the default come back with an
                    // explicit width (the fuzzer's `cols differ after reload`).
                    let px = col_width_to_px(w);
                    if w.is_finite() && w >= 0.0 {
                        sheet.default_col_width = px;
                    }
                } else if let Some(b) = e.attr_f64("baseColWidth") {
                    let px = ((b.clamp(0.0, 255.0) * 7.0 + 5.0) / 8.0).ceil() * 8.0;
                    sheet.default_col_width = px as f32;
                }
            }
            "cols" => read_cols(cx, e, &mut sheet, &mut column_assignments_left)?,
            "mergeCells" => {
                for m in e.kids("mergeCell") {
                    if let Some(r) = m.attr("ref").and_then(RangeRef::parse)
                        && !r.is_single()
                    {
                        sheet.merges.push(r);
                    }
                }
            }
            "conditionalFormatting" => read_cf(cx, e, &mut sheet),
            "dataValidations" => {
                for v in e.kids("dataValidation") {
                    if let Some(v) = read_validation(v) {
                        sheet.validations.push(v);
                    }
                }
            }
            "hyperlinks" => read_hyperlinks(cx, name, e, &rels, &mut sheet),
            "autoFilter" => sheet.autofilter = read_autofilter(cx, e),
            "printOptions" => {
                sheet.print.gridlines = e.flag("gridLines", false);
                sheet.print.headings = e.flag("headings", false);
                sheet.print.center_h = e.flag("horizontalCentered", false);
                sheet.print.center_v = e.flag("verticalCentered", false);
            }
            "pageMargins" => {
                let m = &mut sheet.print.margins;
                for (i, k) in ["left", "right", "top", "bottom", "header", "footer"].iter().enumerate() {
                    if let (Some(v), Some(slot)) = (e.attr_f64(k), m.get_mut(i)) {
                        *slot = v.clamp(0.0, 50.0) as f32;
                    }
                }
            }
            "pageSetup" => {
                if e.attr("orientation") == Some("landscape") {
                    sheet.print.orientation = Orientation::Landscape;
                }
                if let Some(p) = e.attr_u32("paperSize").and_then(paper_name) {
                    sheet.print.paper = p.to_string();
                }
                if let Some(s) = e.attr_u32("scale") {
                    sheet.print.scale = s.clamp(10, 400) as u16;
                }
                if let Some(o) = e.attr("pageOrder").and_then(PageOrder::parse) {
                    sheet.print.page_order = o;
                }
                sheet.print.black_and_white = e.flag("blackAndWhite", false);
                sheet.print.draft = e.flag("draft", false);
                if fit_to_page || root.child("sheetPr").and_then(|p| p.child("pageSetUpPr")).is_some_and(|p| p.flag("fitToPage", false)) {
                    let w = e.attr_u32("fitToWidth").unwrap_or(1).min(32767) as u16;
                    let h = e.attr_u32("fitToHeight").unwrap_or(1).min(32767) as u16;
                    sheet.print.fit_to = Some((w, h));
                }
            }
            "headerFooter" => {
                let pr = &mut sheet.print;
                for (tag, slot) in [
                    ("oddHeader", &mut pr.header),
                    ("oddFooter", &mut pr.footer),
                    ("evenHeader", &mut pr.even_header),
                    ("evenFooter", &mut pr.even_footer),
                    ("firstHeader", &mut pr.first_header),
                    ("firstFooter", &mut pr.first_footer),
                ] {
                    // Excel caps each at 255 characters; a hostile file can't make them huge.
                    *slot = e.child(tag).map(|h| h.text.chars().take(255).collect()).unwrap_or_default();
                }
                pr.different_first = e.flag("differentFirst", false);
                pr.different_odd_even = e.flag("differentOddEven", false);
                pr.hf_scale_with_doc = e.flag("scaleWithDoc", true);
                pr.hf_align_with_margins = e.flag("alignWithMargins", true);
            }
            "rowBreaks" => sheet.print.row_breaks = e.kids("brk").filter_map(|b| b.attr_u32("id")).filter(|&r| r > 0 && r < MAX_ROWS).collect(),
            "colBreaks" => sheet.print.col_breaks = e.kids("brk").filter_map(|b| b.attr_u32("id")).filter(|&c| c > 0 && c < MAX_COLS).collect(),
            "sheetProtection" if e.flag("sheet", false) => {
                sheet.protection = Some(SheetProtection {
                    password: read_password(e, ""),
                    legacy_password_hash: None,
                    select_locked: !e.flag("selectLockedCells", false),
                    select_unlocked: !e.flag("selectUnlockedCells", false),
                    format_cells: !e.flag("formatCells", true),
                    format_columns: !e.flag("formatColumns", true),
                    format_rows: !e.flag("formatRows", true),
                    insert_columns: !e.flag("insertColumns", true),
                    insert_rows: !e.flag("insertRows", true),
                    delete_columns: !e.flag("deleteColumns", true),
                    delete_rows: !e.flag("deleteRows", true),
                    sort: !e.flag("sort", true),
                    autofilter: !e.flag("autoFilter", true),
                });
            }
            "drawing" => {
                if let Some(rel) = e.attr("id").and_then(|id| rels.iter().find(|r| r.id == id)) {
                    let target = rel.target.clone();
                    crate::drawing::read_drawing(cx, &target, &mut sheet)?;
                }
            }
            "tableParts" => {
                for tp in e.kids("tablePart") {
                    if let Some(rel) = tp.attr("id").and_then(|id| rels.iter().find(|r| r.id == id)) {
                        let target = rel.target.clone();
                        if let Some(x) = cx.optional_xml(&target)?
                            && let Some(mut t) = read_table(cx, &x)
                        {
                            t.id = cx.next_object_id();
                            sheet.tables.push(t);
                        }
                    }
                }
            }
            "legacyDrawing" => legacy_rid = e.attr("id").map(str::to_string),
            "extLst" => read_ext(cx, e, &mut sheet),
            "protectedRanges" => read_protected_ranges(e, &mut sheet),
            _ => {}
        }
    }
    // Comments are related to the sheet without an element in it.
    for rel in rels.iter().filter(|r| r.kind == "comments") {
        if let Some(x) = cx.optional_xml(&rel.target)? {
            read_comments(&x, &mut sheet);
        }
    }
    for rel in rels.iter().filter(|r| r.kind == "threadedComment") {
        if let Some(x) = cx.optional_xml(&rel.target)? {
            read_threaded(cx, &x, &mut sheet);
        }
    }
    // Which notes are displayed (`<x:Visible/>`) and where their boxes sit live in the VML shapes.
    // Best effort: the VML is only read for those, so a part that doesn't parse is skipped without
    // a warning.
    if !sheet.comments.is_empty() {
        for rel in rels.iter().filter(|r| r.kind == "vmlDrawing") {
            if let Ok(Some(x)) = cx.pkg.read_xml(&rel.target) {
                read_note_shapes(&x, &mut sheet, 0);
            }
        }
    }
    // Form controls: the sheet's `<controls>` element with the properties part of each control,
    // falling back to the shapes of the legacy VML drawing. What was modelled is recorded so the
    // pass-through keeps only the controls this reader left alone.
    cx.controls_modelled.clear();
    cx.vml_only_unmodelled = false;
    let controls_el = root.children.iter().find_map(crate::controls::controls_of);
    let read = crate::controls::read(cx, controls_el, legacy_rid.as_deref(), &rels, &mut sheet);
    cx.controls_modelled = read.modelled;
    cx.vml_only_unmodelled = read.vml_only_unmodelled;
    promote_table_filter(&mut sheet);
    Ok((sheet, legacy))
}
/// A protection password hash: the iterated attributes (`algorithmName`, `hashValue`,
/// `saltValue`, `spinCount`) or the legacy 16-bit `password`, each name preceded by `prefix`
/// (`workbook` gives `workbookHashValue`…). One that can't be read keeps a hash that never
/// matches, so what it protects stays locked rather than open.
pub(crate) fn read_password(e: &El, prefix: &str) -> Option<PasswordHash> {
    let attr = |base: &str| e.attr(&password_attr(prefix, base));
    if attr("algorithmName").is_some() || attr("hashValue").is_some() {
        return Some(PasswordHash::Iterated {
            algorithm: attr("algorithmName").unwrap_or("").to_string(),
            hash: attr("hashValue").unwrap_or("").to_string(),
            salt: attr("saltValue").unwrap_or("").to_string(),
            spin_count: e.attr_u32(&password_attr(prefix, "spinCount")).unwrap_or(0),
        });
    }
    attr("password").map(|h| match u16::from_str_radix(h.trim(), 16) {
        Ok(h) => PasswordHash::Legacy(h),
        Err(_) => PasswordHash::Iterated { algorithm: String::new(), hash: String::new(), salt: String::new(), spin_count: 0 },
    })
}
/// `base` preceded by `prefix` in camel case: ("workbook", "hashValue") → `workbookHashValue`.
pub(crate) fn password_attr(prefix: &str, base: &str) -> String {
    let mut chars = base.chars();
    match chars.next() {
        Some(c) if !prefix.is_empty() => format!("{prefix}{}{}", c.to_ascii_uppercase(), chars.as_str()),
        _ => base.to_string(),
    }
}
/// Allow Edit Ranges. A range whose password can't be read keeps a hash that never matches
/// (or an unsupported algorithm), so it stays locked rather than open.
fn read_protected_ranges(e: &El, sheet: &mut Sheet) {
    for p in e.kids("protectedRange") {
        let ranges: Vec<RangeRef> = p.attr("sqref").unwrap_or("").split_whitespace().filter_map(RangeRef::parse).collect();
        if ranges.is_empty() {
            continue;
        }
        let password = read_password(p, "");
        let title = p.attr("name").unwrap_or("").to_string();
        sheet.edit_ranges.push(EditRange { title, ranges, password, security_descriptor: p.attr("securityDescriptor").map(str::to_string) });
    }
}
fn read_views(e: &El, sheet: &mut Sheet) {
    let Some(v) = e.child("sheetView") else { return };
    sheet.show_gridlines = v.flag("showGridLines", true);
    sheet.show_headings = v.flag("showRowColHeaders", true);
    sheet.show_formulas = v.flag("showFormulas", false);
    sheet.show_zeros = v.flag("showZeros", true);
    sheet.show_outline_symbols = v.flag("showOutlineSymbols", true);
    sheet.right_to_left = v.flag("rightToLeft", false);
    sheet.show_outline_symbols = v.flag("showOutlineSymbols", true);
    sheet.view = v.attr("view").and_then(cella_model::SheetViewMode::parse).unwrap_or_default();
    if let Some(z) = v.attr_u32("zoomScale") {
        sheet.zoom = z.clamp(10, 400) as u16;
    }
    if let Some(c) = v.attr("topLeftCell").and_then(CellRef::parse) {
        sheet.view_top_left = c;
    }
    let mut active_pane = None;
    if let Some(p) = v.child("pane") {
        if matches!(p.attr("state"), Some("frozen") | Some("frozenSplit")) {
            let cols = p.attr_f64("xSplit").unwrap_or(0.0).clamp(0.0, (MAX_COLS - 1) as f64) as u32;
            let rows = p.attr_f64("ySplit").unwrap_or(0.0).clamp(0.0, (MAX_ROWS - 1) as f64) as u32;
            if rows > 0 || cols > 0 {
                sheet.freeze = Some((rows, cols));
                // With frozen panes the scroll position is the scrolling pane's first cell.
                if let Some(c) = p.attr("topLeftCell").and_then(CellRef::parse) {
                    sheet.view_top_left = c;
                }
            }
        }
        active_pane = p.attr("activePane");
    }
    let sel = v.kids("selection").find(|s| s.attr("pane") == active_pane).or_else(|| v.kids("selection").last());
    if let Some(c) = sel.and_then(|s| s.attr("activeCell")).and_then(CellRef::parse) {
        sheet.view_active = c;
    }
}
fn read_cols(cx: &Ctx<'_>, e: &El, sheet: &mut Sheet, remaining: &mut u64) -> Result<(), IoError> {
    for c in e.kids("col") {
        let (Some(min), Some(max)) = (c.attr_u32("min"), c.attr_u32("max")) else { continue };
        if min == 0 || min > MAX_COLS || max < min {
            continue;
        }
        let max = max.min(MAX_COLS);
        let mut info = LineInfo::default();
        // A width without `customWidth` that equals the default is just the default.
        if let Some(w) = c.attr_f64("width") {
            let px = col_width_to_px(w);
            if c.flag("customWidth", false) || px != sheet.default_col_width {
                info.size = Some(px);
            }
        }
        info.hidden = c.flag("hidden", false);
        info.outline = c.attr_u32("outlineLevel").unwrap_or(0).min(7) as u8;
        info.collapsed = c.flag("collapsed", false);
        if let Some(s) = c.attr_u32("style") {
            let id = cx.style(Some(s));
            if id != cella_model::StyleId::DEFAULT {
                info.style = Some(id);
            }
        }
        // A custom width equal to the default still pins the column (Standard Width leaves it alone).
        if info == LineInfo::default() {
            continue;
        }
        // Overlapping declarations repeat work even when the final map stays small.
        // Charge the clipped span before expansion, sharing the budget across <cols> blocks.
        *remaining = remaining
            .checked_sub(u64::from(max - min + 1))
            .ok_or_else(|| IoError::TooLarge(format!("sheet \"{}\": more than {MAX_COLUMN_ASSIGNMENTS} expanded column assignments", sheet.name)))?;
        for col in (min - 1)..max {
            sheet.cols.insert(col, info);
        }
    }
    Ok(())
}
/// A dynamic array's spilled cells are cached in the file as ordinary cells, so a reader that
/// doesn't know about spills still shows the values. They are derived state, not content: keep
/// them in the sheet's spill map (where `Sheet::value` finds them), and only a stored cell for
/// its formatting. A stored cell over every spilled value would make the array `#SPILL!` against
/// its own output on the next recalculation.
fn adopt_spills(sheet: &mut Sheet) {
    // The anchors and ranges were recorded while the rows were decoded; the values are in the
    // store now. A range whose cells were written out of document order still works here.
    let spills: Vec<(CellRef, RangeRef)> = sheet.spill_ranges.iter().map(|(a, r)| (*a, *r)).collect();
    for (anchor, range) in spills {
        // Only cells the file actually stored: walking the whole range would cost its area, and a
        // damaged anchor's `ref` can name the whole sheet.
        let stored: Vec<CellRef> = sheet.cells.iter_range(range).map(|(c, _)| c).filter(|c| *c != anchor).collect();
        if stored.is_empty() {
            continue;
        }
        // One array for the whole area, built from the cells the file cached: a million-cell spill
        // is one entry here, not a million.
        let rows = (range.end.row.saturating_sub(range.start.row)).saturating_add(1) as usize;
        let cols = (range.end.col.saturating_sub(range.start.col)).saturating_add(1) as usize;
        let mut data = vec![Value::Empty; rows.saturating_mul(cols)];
        for c in stored {
            let Some(cell) = sheet.cells.get(c) else { continue };
            if cell.formula.is_some() {
                continue;
            }
            if !cell.value.is_empty() {
                let row = c.row.saturating_sub(range.start.row) as usize;
                let col = c.col.saturating_sub(range.start.col) as usize;
                if let Some(slot) = data.get_mut(row.saturating_mul(cols).saturating_add(col)) {
                    *slot = cell.value.clone();
                }
            }
            if cell.style == cella_model::StyleId::DEFAULT {
                sheet.cells.remove(c);
            } else {
                sheet.cells.set(c, Cell { value: Value::Empty, ..cell });
            }
        }
        if let Some(array) = cella_core::Array::new(rows, cols, data) {
            sheet.spill_values.insert(anchor, std::sync::Arc::new(array));
        }
    }
}
/// Reads the rows of a worksheet part into `sheet`, returning the rest of the document (views,
/// columns, merges, tables…), the warnings in document order and the two counters.
///
/// The part is split at `<sheetData>`: what comes before it and after it is a small document of its
/// own and goes through the `El` tree, while the rows in between are decoded straight from the XML
/// events. A rows region whose rows carry no cross-row state (no shared or array formulas) is cut
/// at row boundaries and decoded on several threads; the rows are then applied in document order,
/// so the model sees exactly the sequence a single pass gives it.
fn read_rows(
    bytes: &[u8],
    dc: &DecodeCtx<'_>,
    sheet: &mut Sheet,
    default_height: f32,
    name: &str,
    plan: &ReadPlan,
    progress: Option<&crate::progress::Progress>,
) -> (El, Vec<String>, u64, u64, Vec<CellRef>) {
    let mut warn = Vec::new();
    let Some((open_start, open_end, self_closing)) = sheet_data_span(bytes) else {
        // No `<sheetData>` at all: read the part as the document it is.
        return match xml::parse(bytes) {
            Ok(root) => (root, warn, 0, 0, Vec::new()),
            Err(e) => {
                warn.push(format!("sheet \"{name}\" is damaged ({e})"));
                (El::default(), warn, 0, 0, Vec::new())
            }
        };
    };
    let mut root = worksheet_part(&bytes[..open_start], Part::Head, &mut warn);
    let (rows, suffix) = if self_closing {
        (&bytes[open_end..open_end], &bytes[open_end..])
    } else {
        match sheet_data_close(&bytes[open_end..]) {
            Some((close, past)) => (&bytes[open_end..open_end + close], &bytes[open_end + past..]),
            // A damaged part that never closes `<sheetData>`: read the rest as rows.
            None => (&bytes[open_end..], &bytes[bytes.len()..]),
        }
    };
    let mut st = RowState::default();
    #[cfg(test)]
    apply_fill_test_config(&mut st, dc);
    let mut parallel = true;
    let mut rows_read = 0u64;
    let mut dropped = 0u64;
    let mut legacy = Vec::new();
    decode_rows(rows, dc, sheet, default_height, &mut st, &mut parallel, &mut warn, &mut rows_read, &mut dropped, &mut legacy, plan, progress);
    let tail = worksheet_part(suffix, Part::Tail, &mut warn);
    root.children.extend(tail.children);
    (root, warn, rows_read, dropped, legacy)
}
/// Which end of `<sheetData>` a fragment of a worksheet part comes from.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    Head,
    Tail,
}
/// Parses the small document around `<sheetData>` (the sheet's views, columns, merges, page setup…)
/// by closing it into the fragment it is. A damaged fragment costs those elements, not the rows.
fn worksheet_part(fragment: &[u8], part: Part, warn: &mut Vec<String>) -> El {
    let mut doc = Vec::with_capacity(fragment.len() + 24);
    if part == Part::Tail {
        let end = trim_end_len(fragment);
        doc.extend_from_slice(b"<worksheet>");
        doc.extend_from_slice(&fragment[..end]);
        if !doc.ends_with(b"</worksheet>") {
            doc.extend_from_slice(b"</worksheet>");
        }
    } else {
        doc.extend_from_slice(fragment);
        doc.extend_from_slice(b"</worksheet>");
    }
    match xml::parse(&doc) {
        Ok(el) => el,
        Err(e) => {
            warn.push(format!("the sheet's settings are damaged ({e}); kept its rows"));
            El::default()
        }
    }
}
fn trim_end_len(bytes: &[u8]) -> usize {
    bytes.len() - bytes.iter().rev().take_while(|b| b.is_ascii_whitespace()).count()
}
/// Decodes the complete rows in `bytes` into `sheet`: on several threads when the rows can be cut
/// apart, otherwise in one pass whose [`RowState`] carries over from the previous window (a shared
/// formula's master may sit in an earlier window).
// Two of its arguments drive the parallel chunk path:
// unused by design rather than dead.
#[allow(clippy::too_many_arguments)]
fn decode_rows(
    bytes: &[u8],
    dc: &DecodeCtx<'_>,
    sheet: &mut Sheet,
    default_height: f32,
    st: &mut RowState,
    parallel: &mut bool,
    warn: &mut Vec<String>,
    rows_read: &mut u64,
    dropped: &mut u64,
    legacy: &mut Vec<CellRef>,
    plan: &ReadPlan,
    progress: Option<&crate::progress::Progress>,
) {
    if bytes.is_empty() {
        return;
    }

    if *parallel {
        if has_cross_row_formulas(bytes) {
            // Shared and array formulas tie rows together, so from here on the rows are decoded by
            // one pass that carries its state — the same rule a whole-part read follows.
            *parallel = false;
        } else if let Some(ranges) = plan_chunks(bytes, plan.chunk_min) {
            for wave in ranges.chunks(threads()) {
                let decoded: Vec<Chunk> = std::thread::scope(|scope| {
                    let handles: Vec<_> = wave.iter().map(|&(a, b)| scope.spawn(move || decode_chunk(&bytes[a..b], dc, default_height))).collect();
                    handles.into_iter().map(|h| h.join()).filter_map(Result::ok).collect()
                });
                if let Some(p) = progress {
                    let rows: u64 = decoded.iter().map(|c| c.rows_read).sum();
                    if rows > 0 {
                        p.step(rows);
                    }
                }
                for mut chunk in decoded {
                    *rows_read += chunk.rows_read;
                    *dropped += chunk.dropped;
                    sheet.has_external_refs |= chunk.saw_external;
                    warn.extend(std::mem::take(&mut chunk.warn));
                    legacy.append(&mut chunk.legacy);
                    apply_chunk(sheet, chunk);
                }
            }
            legacy.append(&mut st.legacy);
            sheet.has_external_refs |= st.saw_external;
            return;
        }
    }
    let rows_before = st.rows;
    let dropped_before = st.dropped;
    // Rows are counted off the counter as they are parsed, a thousand at a time, so the open card
    // moves through one big sheet instead of waiting for it to finish.
    let mut reported = 0u64;
    let parsed = crate::rows::parse(bytes, &mut |item| {
        if let (Some(p), crate::rows::Item::RowStart(_)) = (progress, &item) {
            let seen = st.rows.saturating_sub(rows_before).saturating_add(1);
            if seen.saturating_sub(reported) >= 1000 {
                p.step(seen - reported);
                reported = seen;
            }
        }
        match item {
            crate::rows::Item::RowStart(a) => row_start(dc, sheet, st, default_height, &a),
            crate::rows::Item::Cell(c) => cell(dc, sheet, st, &c, warn),
            crate::rows::Item::RowEnd => row_end(sheet, st),
        }
        Ok(())
    });
    if let Err(e) = parsed {
        warn.push(format!("the sheet's rows are damaged ({e}); kept {} rows", st.rows));
    }
    *rows_read += st.rows - rows_before;
    *dropped += st.dropped - dropped_before;
    sheet.has_external_refs |= st.saw_external;
    legacy.append(&mut st.legacy);
}
/// One cell after decoding: either a value/formula cell, or a picture with its style (a picture
/// cell stores no value — the picture is held beside the cells).
struct DecodedCell {
    at: CellRef,
    style: cella_model::StyleId,
    cell: Option<Cell>,
    picture: Option<Arc<cella_model::CellPicture>>,
    /// For a dynamic array's anchor, the range the file says its result spilled into.
    spill: Option<RangeRef>,
    /// The cell's rich-text runs, when its string (inline or shared) carried formatted segments.
    rich: Option<Arc<[cella_model::RichRun]>>,
}
/// Rows decoded off one slice of the part: packed into bands on the thread that decoded them, with
/// the row settings, pictures and stray cells (a `<c>` whose reference names another row) that the
/// sheet, not the store, holds.
struct Chunk {
    bands: cella_model::BandBatch,
    rows: Vec<(u32, Option<LineInfo>)>,
    pictures: Vec<(CellRef, Arc<cella_model::CellPicture>, cella_model::StyleId)>,
    strays: Vec<(CellRef, Cell)>,
    /// Rich-text runs decoded in this slice, applied to the sheet with the chunk.
    rich: Vec<(CellRef, Arc<[cella_model::RichRun]>)>,
    rows_read: u64,
    dropped: u64,
    warn: Vec<String>,
    /// Legacy formula cells of this chunk (see [`RowState::legacy`]).
    legacy: Vec<CellRef>,
    /// A formula in this chunk mentions an external reference (see `RowState::saw_external`).
    saw_external: bool,
}
/// How many threads to read rows on: the machine's parallelism, capped so a big sheet does not
/// spawn more workers than it can keep fed.
fn threads() -> usize {
    #[cfg(target_os = "linux")]
    {
        // One answer per process: the cgroup path/quota does not move under an open. A finite
        // quota uses its ceiling (1.5 cores -> 2 workers) instead of available_parallelism's
        // quota floor (1). Missing/unlimited/invalid quota and other platforms keep the old
        // answer. `plan_chunks` still refuses to start workers for parts below chunk_min, so a
        // small sheet does not pay for threads.
        use std::sync::OnceLock;
        static WORKERS: OnceLock<usize> = OnceLock::new();
        *WORKERS.get_or_init(|| {
            let available = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).clamp(1, 8);
            crate::cgroup::detect_workers(available)
        })
    }
    #[cfg(not(target_os = "linux"))]
    {
        std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).clamp(1, 8)
    }
}
/// True when the rows depend on each other: a shared formula's uses need its master, and an array
/// range's cached values are only read at the anchor.
fn has_cross_row_formulas(bytes: &[u8]) -> bool {
    find(bytes, b"t=\"shared\"").is_some() || find(bytes, b"t=\"array\"").is_some()
}
/// Where `<sheetData>` opens: the offset of `<`, the offset just past its `>`, and whether the tag
/// closes itself (a sheet with no rows). `None` when the part has no `<sheetData>`.
fn sheet_data_span(bytes: &[u8]) -> Option<(usize, usize, bool)> {
    for tag in [&b"<sheetData"[..], &b"<x:sheetData"[..]] {
        if let Some(start) = find(bytes, tag)
            && let Some(len) = bytes[start..].iter().position(|b| *b == b'>')
        {
            let end = start + len + 1;
            let self_closing = bytes[..end].iter().rev().skip(1).find(|b| !b.is_ascii_whitespace()) == Some(&b'/');
            return Some((start, end, self_closing));
        }
    }
    None
}
/// Where the `</sheetData>` that closes the rows starts and ends, if the slice holds it.
fn sheet_data_close(bytes: &[u8]) -> Option<(usize, usize)> {
    let a = find(bytes, b"</sheetData>").map(|p| (p, p + 12));
    let b = find(bytes, b"</x:sheetData>").map(|p| (p, p + 14));
    match (a, b) {
        (Some(a), Some(b)) => Some(if a.0 <= b.0 { a } else { b }),
        (a, b) => a.or(b),
    }
}
/// Offset just past the last complete `</row>` in the slice, so the rest can wait for more bytes.
fn last_row_end(bytes: &[u8]) -> Option<usize> {
    let a = rfind(bytes, b"</row>").map(|p| p + 6);
    let b = rfind(bytes, b"</x:row>").map(|p| p + 8);
    match (a, b) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (a, b) => a.or(b),
    }
}
/// First offset of `needle` in `haystack` (SIMD search: these scans run over every byte of every
/// window, so a hand-written loop is the wrong tool).
fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    memchr::memmem::find(haystack, needle)
}
/// Last offset of `needle` in `haystack`.
fn rfind(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    memchr::memmem::rfind(haystack, needle)
}
/// Where a part may be cut so that every piece starts at a row that carries its own `r`. `None`
/// means "read it in one pass": too small, not UTF-8, or carrying the two kinds of formula that
/// make rows depend on each other (shared masters and array ranges).
fn plan_chunks(bytes: &[u8], min_bytes: usize) -> Option<Vec<(usize, usize)>> {
    if bytes.len() < min_bytes || threads() < 2 {
        return None;
    }
    // The caller has already established that no row depends on another.
    let close: &[u8] = if find(bytes, b"</row>").is_some() { b"</row>" } else { b"</x:row>" };
    let open: &[u8] = if close == b"</row>" { b"<row " } else { b"<x:row " };
    // Enough pieces to balance the threads, but never so many that the fixed cost of a piece
    // (its own thread, its own row state, its own row buffers) outweighs the rows in it.
    const PIECE: usize = 4 * 1024 * 1024;
    let parts = (threads() * 3).max(2).min(1 + bytes.len() / PIECE);
    let mut cuts = Vec::with_capacity(parts + 1);
    let mut at = 0usize;
    for i in 1..parts {
        let want = bytes.len() / parts * i;
        if want <= at {
            continue;
        }
        let rel = find(&bytes[want..], close)?;
        let end = want + rel + close.len();
        let mut next = end;
        while bytes.get(next).is_some_and(|b| b.is_ascii_whitespace()) {
            next += 1;
        }
        if !bytes[next..].starts_with(open) {
            break;
        }
        let tag_end = next + find(&bytes[next..], b">")?;
        find(&bytes[next..tag_end], b" r=\"")?;
        if next <= at {
            continue;
        }
        cuts.push(at);
        at = next;
    }
    if cuts.is_empty() {
        return None;
    }
    cuts.push(at);
    cuts.push(bytes.len());
    Some(cuts.windows(2).map(|w| (w[0], w[1])).collect())
}

fn decode_chunk(bytes: &[u8], dc: &DecodeCtx<'_>, default_height: f32) -> Chunk {
    let mut chunk = Chunk {
        bands: cella_model::BandBatch::new(),
        rows: Vec::new(),
        pictures: Vec::new(),
        strays: Vec::new(),
        rich: Vec::new(),
        rows_read: 0,
        dropped: 0,
        warn: Vec::new(),
        legacy: Vec::new(),
        saw_external: false,
    };
    let mut st = RowState::default();
    #[cfg(test)]
    apply_fill_test_config(&mut st, dc);
    #[cfg(test)]
    if let Some(stats) = &dc.fill_stats {
        stats.record_chunk();
    }
    // The row being decoded and whether one is open. The cells buffer is reused for every row of
    // the chunk, so a narrow row after a wide one does not allocate again; its capacity only
    // grows from cells the file actually had and is released with the chunk.
    let mut row_active = false;
    let mut row_number = 0u32;
    let mut row_line: Option<LineInfo> = None;
    let mut row_cells: Vec<DecodedCell> = Vec::new();
    let mut next_row = 0u32;
    // Reused for every row: the store drains it, so one buffer serves the whole chunk.
    let mut batch: Vec<(u32, Cell)> = Vec::new();
    let mut take = |chunk: &mut Chunk, item: crate::rows::Item<'_>| match item {
        crate::rows::Item::RowStart(a) => {
            chunk.rows_read += 1;
            // The cell positions come from the state, not from the row tuple: a `<c>` without `r`
            // belongs to this row and to the column after the previous cell.
            st.skip_row = false;
            st.row = 0;
            st.next_col = 0;
            if let Some((r, info)) = row_fields(dc, default_height, &a, next_row) {
                // A new valid row start while a row is still open drops that row's cells, exactly
                // as the old per-row vector did when it was overwritten; they must not leak into
                // the new row.
                row_cells.clear();
                next_row = r + 1;
                st.row = r;
                row_active = true;
                row_number = r;
                row_line = (info != LineInfo::default()).then_some(info);
            } else {
                st.skip_row = true;
                chunk.dropped += 1;
                // A0 leaves a pending row alone here: its cells stay buffered and a later RowEnd
                // still packs them, while this invalid row's cells are skipped by `cell_pos`.
            }
        }
        crate::rows::Item::Cell(c) => {
            if row_active
                && let Some(pos) = cell_pos(&mut st, &c)
                && let Some(cell) = decode_cell(dc, &mut chunk.warn, &mut st, &c, pos)
            {
                row_cells.push(cell);
            }
        }
        crate::rows::Item::RowEnd => {
            if row_active {
                row_active = false;
                pack_row(chunk, &mut batch, row_number, row_line, &mut row_cells);
            }
        }
    };
    let _ = crate::rows::parse(bytes, &mut |it| {
        take(&mut chunk, it);
        Ok(())
    });
    if row_active {
        pack_row(&mut chunk, &mut batch, row_number, row_line, &mut row_cells);
    }
    chunk.dropped += st.dropped;
    chunk.legacy = std::mem::take(&mut st.legacy);
    chunk.saw_external = st.saw_external;
    chunk
}
/// What a streaming read produced: the rows it could decode, or — when the part turned out not to
/// be streamable (UTF-16, or no `<sheetData>`) — its bytes, to be read the ordinary way.
enum Streamed {
    Rows((El, Vec<String>, u64, u64, Vec<CellRef>)),
    Whole(Vec<u8>),
}
/// Bytes asked of the decompressor at a time while filling a window.
const READ_CHUNK: usize = 1024 * 1024;
/// Reads a worksheet part as it decompresses: rows are decoded window by window, so a sheet that
/// unpacks to a gigabyte costs a window instead of a gigabyte. Everything outside `<sheetData>` is
/// small and still goes through the `El` tree, exactly as the whole-buffer read does it.
fn stream_rows(
    cx: &mut Ctx<'_>,
    part: &str,
    sheet: &mut Sheet,
    default_height: f32,
    plan: &ReadPlan,
    progress: Option<&crate::progress::Progress>,
) -> Result<Streamed, IoError> {
    // The reader borrows the package; the decode context borrows the shared strings and the
    // formats. Two disjoint halves of `cx`, which is what lets the inflating thread take the first
    // and this thread keep the second.
    let Ctx { pkg, sst, sst_rich, xf_map, cell_pictures, date_system, .. } = cx;
    let dc = DecodeCtx {
        sst,
        sst_rich,
        xf_map,
        pictures: cell_pictures,
        date_system: *date_system,
        known: plan.known_function,
        #[cfg(test)]
        fill_stats: plan.fill_stats.clone(),
        #[cfg(test)]
        fill_reuse_disabled: plan.fill_reuse_disabled,
    };
    let Some(reader) = pkg.open_part(part)? else {
        return Ok(Streamed::Whole(Vec::new()));
    };
    // Compressing takes 0.55 s and decoding 1.45 s of the 614 MB sheet this was measured on, and
    // they took turns. Inflating the next window while this one decodes takes the inflate out of
    // the open.
    let (tx, rx) = std::sync::mpsc::sync_channel::<Inflated>(2);
    std::thread::scope(|scope| {
        scope.spawn(move || inflate_windows(reader, plan.window, tx));
        consume_windows(rx, &dc, sheet, part, default_height, plan, progress)
    })
}
/// One window of a part, decompressed: the bytes, whether more may follow, and whether the part
/// stopped at the package's decompression limit rather than at its own end.
type Inflated = Result<(Vec<u8>, bool, bool), IoError>;
/// Fills `buf` to at least `target` bytes, or to the end of `input`. Returns whether more may come.
fn fill(input: &mut impl std::io::Read, buf: &mut Vec<u8>, target: usize) -> Result<bool, IoError> {
    while buf.len() < target {
        let start = buf.len();
        let want = (target - start).clamp(READ_CHUNK, 4 * READ_CHUNK);
        buf.resize(start + want, 0);
        match input.read(&mut buf[start..]) {
            Ok(0) => {
                buf.truncate(start);
                return Ok(false);
            }
            Ok(n) => buf.truncate(start + n),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => buf.truncate(start),
            Err(e) => {
                buf.truncate(start);
                return Err(IoError::Zip(e.to_string()));
            }
        }
    }
    Ok(true)
}
/// Decompresses a part a window at a time for [`consume_windows`] to decode.
fn inflate_windows(
    mut reader: crate::package::PartReader<'_, Box<dyn crate::package::Source + '_>>,
    window: usize,
    tx: std::sync::mpsc::SyncSender<Inflated>,
) {
    let mut buf = Vec::new();
    loop {
        let more = match fill(&mut reader, &mut buf, window) {
            Ok(more) => more,
            Err(e) => {
                let _ = tx.send(Err(e));
                return;
            }
        };
        let cut_at_limit = reader.hit_limit();
        let sent = tx.send(Ok((std::mem::take(&mut buf), more, cut_at_limit)));
        if sent.is_err() || !more {
            return;
        }
    }
}
/// The decode side: the same walk a whole-buffer read does, over bytes that arrive in windows.
fn consume_windows(
    rx: std::sync::mpsc::Receiver<Inflated>,
    dc: &DecodeCtx<'_>,
    sheet: &mut Sheet,
    part: &str,
    default_height: f32,
    plan: &ReadPlan,
    progress: Option<&crate::progress::Progress>,
) -> Result<Streamed, IoError> {
    let mut warn = Vec::new();
    let mut cut_at_limit = false;
    let mut buf = Vec::new();
    // Pulls the next window in; the second argument says whether the part has ended.
    let mut pull = |buf: &mut Vec<u8>, eof: &mut bool| -> Result<(), IoError> {
        if *eof {
            return Ok(());
        }
        match rx.recv() {
            Ok(Ok((bytes, more, cut))) => {
                cut_at_limit |= cut;
                buf.extend_from_slice(&bytes);
                *eof = !more;
                Ok(())
            }
            Ok(Err(e)) => Err(e),
            // The inflating thread stopped without a word: treat it as the end of the part.
            Err(_) => {
                *eof = true;
                Ok(())
            }
        }
    };
    let mut eof = false;
    while buf.len() < 8 * 1024 && !eof {
        pull(&mut buf, &mut eof)?;
    }
    if !starts_like_utf8_xml(&buf) {
        // A UTF-16 part, or one opening with something else: the window scan works on bytes, so
        // read it whole and let the XML layer decide.
        while !eof {
            pull(&mut buf, &mut eof)?;
        }
        return Ok(Streamed::Whole(buf));
    }
    let (open_start, open_end, self_closing) = loop {
        if let Some(span) = sheet_data_span(&buf) {
            break span;
        }
        if eof {
            while !eof {
                pull(&mut buf, &mut eof)?;
            }
            return Ok(Streamed::Whole(buf));
        }
        pull(&mut buf, &mut eof)?;
    };
    let mut root = worksheet_part(&buf[..open_start], Part::Head, &mut warn);
    buf.drain(..open_end);

    let mut st = RowState::default();
    #[cfg(test)]
    apply_fill_test_config(&mut st, dc);
    let mut parallel = true;
    let mut rows_read = 0u64;
    let mut dropped = 0u64;
    let mut legacy: Vec<CellRef> = Vec::new();
    let mut suffix: Vec<u8> = Vec::new();
    if self_closing {
        suffix = std::mem::take(&mut buf);
        while !eof {
            pull(&mut suffix, &mut eof)?;
        }
    } else {
        loop {
            if let Some((close, past)) = sheet_data_close(&buf) {
                decode_rows(
                    &buf[..close],
                    dc,
                    sheet,
                    default_height,
                    &mut st,
                    &mut parallel,
                    &mut warn,
                    &mut rows_read,
                    &mut dropped,
                    &mut legacy,
                    plan,
                    progress,
                );
                suffix = buf.split_off(past);
                while !eof {
                    pull(&mut suffix, &mut eof)?;
                }
                break;
            }
            if eof {
                // A part that never closes `<sheetData>`: decode what came and stop.
                decode_rows(
                    &buf,
                    dc,
                    sheet,
                    default_height,
                    &mut st,
                    &mut parallel,
                    &mut warn,
                    &mut rows_read,
                    &mut dropped,
                    &mut legacy,
                    plan,
                    progress,
                );
                break;
            }
            if buf.len() >= plan.window
                && let Some(cut) = last_row_end(&buf)
            {
                decode_rows(
                    &buf[..cut],
                    dc,
                    sheet,
                    default_height,
                    &mut st,
                    &mut parallel,
                    &mut warn,
                    &mut rows_read,
                    &mut dropped,
                    &mut legacy,
                    plan,
                    progress,
                );
                buf.drain(..cut);
                continue;
            }
            pull(&mut buf, &mut eof)?;
        }
    }
    if cut_at_limit {
        warn.push(format!("sheet \"{}\": {part} was cut at the decompression limit", sheet.name));
    }
    let tail = worksheet_part(&suffix, Part::Tail, &mut warn);
    root.children.extend(tail.children);
    Ok(Streamed::Rows((root, warn, rows_read, dropped, legacy)))
}
/// `AB123` → the cell, for the exact form a spreadsheet writes in a cell's `r=`. Anything else
/// (a `$`, a missing row, an out-of-range address) is `None` and goes through `CellRef::parse`,
/// whose error handling the decoder then reports.
fn fast_cell_ref(b: &[u8]) -> Option<CellRef> {
    let mut i = 0usize;
    let mut col: u32 = 0;
    while i < 3 {
        match b.get(i) {
            Some(x) if x.is_ascii_alphabetic() => {
                col = col * 26 + u32::from(x.to_ascii_uppercase() - b'A') + 1;
                i += 1;
            }
            _ => break,
        }
    }
    if i == 0 || i >= b.len() {
        return None;
    }
    let mut row: u32 = 0;
    while let Some(d) = b.get(i) {
        if !d.is_ascii_digit() {
            return None;
        }
        row = row.checked_mul(10)?.checked_add(u32::from(d - b'0'))?;
        i += 1;
    }
    if row == 0 || row > cella_core::MAX_ROWS {
        return None;
    }
    Some(CellRef::new(row - 1, col - 1))
}
/// A part that opens with `<` after an optional UTF-8 BOM and whitespace can be scanned for tags;
/// a UTF-16 one cannot, and is read whole.
fn starts_like_utf8_xml(head: &[u8]) -> bool {
    let head = head.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(head);
    match head.iter().position(|b| !b.is_ascii_whitespace()) {
        Some(i) => head[i] == b'<' && head.get(i + 1) != Some(&0),
        None => true,
    }
}

fn apply_chunk(sheet: &mut Sheet, chunk: Chunk) {
    sheet.cells.insert_batch(chunk.bands);
    for (r, info) in chunk.rows {
        if let Some(info) = info {
            sheet.rows.insert(r, info);
        }
    }
    for (at, picture, style) in chunk.pictures {
        sheet.set_picture(at, picture);
        sheet.set_style(at, style);
    }
    // A cell whose own reference names another row (a malformed file) cannot join its row's band.
    for (at, cell) in chunk.strays {
        sheet.cells.set(at, cell);
    }
    for (at, rich) in chunk.rich {
        sheet.rich_texts.insert(at, rich);
    }
}
/// Packs one decoded row into the chunk's bands, keeping aside what the sheet holds itself. The
/// caller's cell buffer is drained, not taken, so its capacity serves the next row.
fn pack_row(chunk: &mut Chunk, batch: &mut Vec<(u32, Cell)>, r: u32, info: Option<LineInfo>, cells: &mut Vec<DecodedCell>) {
    chunk.rows.push((r, info));
    for d in cells.drain(..) {
        if let Some(rich) = d.rich {
            chunk.rich.push((d.at, rich));
        }
        if let Some(picture) = d.picture {
            chunk.pictures.push((d.at, picture, d.style));
            continue;
        }
        if let Some(cell) = d.cell {
            // The cell's own reference wins over the row it sits in.
            if d.at.row == r {
                batch.push((d.at.col, cell));
            } else {
                chunk.strays.push((d.at, cell));
            }
        }
    }
    chunk.bands.set_row(r, batch);
}
/// The row number and line settings of a `<row>`, or `None` when it falls outside the grid.
fn row_fields(dc: &DecodeCtx<'_>, default_height: f32, row: &crate::rows::RowAttrs<'_>, fallback: u32) -> Option<(u32, LineInfo)> {
    let r = match row.r.and_then(|v| v.trim().parse::<u32>().ok()) {
        Some(r) if r >= 1 => r - 1,
        Some(_) => return None,
        // A row without `r` continues from the row before it.
        None => fallback,
    };
    if r >= MAX_ROWS {
        return None;
    }
    let mut info = LineInfo::default();
    if let Some(ht) = row.ht.and_then(|v| v.trim().parse::<f64>().ok()) {
        info.custom = row.custom_height;
        // Automatic heights equal to the default are noise.
        if info.custom || (pt_to_px(ht) - default_height).abs() > 0.5 {
            info.size = Some(pt_to_px(ht));
        }
    }
    info.hidden = row.hidden;
    info.outline = row.outline.and_then(|v| v.trim().parse::<u32>().ok()).unwrap_or(0).min(7) as u8;
    info.collapsed = row.collapsed;
    if row.custom_format
        && let Some(s) = row.s.and_then(|v| v.trim().parse::<u32>().ok())
    {
        info.style = Some(dc.style(Some(s)));
    }
    Some((r, info))
}
fn row_start(dc: &DecodeCtx<'_>, sheet: &mut Sheet, st: &mut RowState, default_height: f32, row: &crate::rows::RowAttrs<'_>) {
    st.rows += 1;
    st.skip_row = false;
    st.row_cells.clear();
    match row_fields(dc, default_height, row, st.next_row) {
        Some((r, info)) => {
            st.row = r;
            st.next_col = 0;
            st.next_row = r + 1;
            if info != LineInfo::default() {
                sheet.rows.insert(r, info);
            }
        }
        None => {
            st.dropped += 1;
            st.skip_row = true;
        }
    }
}
/// The position of a `<c>`, advancing the row's column cursor. `None` means it was dropped.
fn cell_pos(st: &mut RowState, c: &crate::rows::CellAttrs<'_>) -> Option<CellRef> {
    if st.skip_row {
        return None;
    }
    let pos = match c.r {
        // The general parser handles `$`, ranges and the rest of the address grammar; a cell's own
        // `r=` is always letters then digits, and there is one per cell of the sheet.
        Some(a) => match fast_cell_ref(a.trim().as_bytes()) {
            Some(p) => p,
            None => match CellRef::parse(a.trim()) {
                Some(p) => p,
                None => {
                    st.dropped += 1;
                    return None;
                }
            },
        },
        None => CellRef::new(st.row, st.next_col),
    };
    if pos.col >= MAX_COLS || pos.row >= MAX_ROWS {
        st.dropped += 1;
        return None;
    }
    st.next_col = pos.col + 1;
    Some(pos)
}
fn cell(dc: &DecodeCtx<'_>, sheet: &mut Sheet, st: &mut RowState, c: &crate::rows::CellAttrs<'_>, warn: &mut Vec<String>) {
    let Some(pos) = cell_pos(st, c) else { return };
    let Some(d) = decode_cell(dc, warn, st, c, pos) else { return };
    if let Some(range) = d.spill {
        sheet.spill_ranges.insert(pos, range);
    }
    if let Some(rich) = d.rich {
        sheet.rich_texts.insert(pos, rich);
    }
    if let Some(picture) = d.picture {
        sheet.set_picture(d.at, picture);
        sheet.set_style(d.at, d.style);
        return;
    }
    match d.cell {
        // The cell's own reference wins over the row it sits in (a file may put a cell in a
        // different row); only the common case goes through the row batch.
        Some(cell) if d.at.row == st.row => st.row_cells.push((d.at.col, cell)),
        Some(cell) => {
            sheet.cells.set(d.at, cell);
        }
        None => {}
    }
}
fn row_end(sheet: &mut Sheet, st: &mut RowState) {
    if !st.skip_row {
        sheet.set_row_cells(st.row, &mut st.row_cells);
    }
    st.row_cells.clear();
}
fn decode_cell(dc: &DecodeCtx<'_>, warn: &mut Vec<String>, st: &mut RowState, c: &crate::rows::CellAttrs<'_>, pos: CellRef) -> Option<DecodedCell> {
    let style = dc.style(c.s.and_then(|v| v.trim().parse::<u32>().ok()));
    let v = c.v;
    // Rich runs of this cell's string, taken from the shared string it references or from its own
    // inline string. They travel beside the value and land in `Sheet::rich_texts` on apply.
    let mut rich: Option<Arc<[cella_model::RichRun]>> = None;
    let value = match c.t.unwrap_or("n") {
        "s" => match v.and_then(|v| v.trim().parse::<usize>().ok()) {
            Some(i) => match dc.sst.get(i) {
                Some(s) => {
                    rich = dc.sst_rich.get(&i).cloned();
                    Value::Text(s.clone())
                }
                None => {
                    warn.push("some cells refer to missing shared strings".into());
                    Value::Empty
                }
            },
            None => Value::Empty,
        },
        "str" => v.map(|v| Value::text(xml::decode_xstring(v))).unwrap_or(Value::Empty),
        "inlineStr" => {
            if let Some(is) = c.inline {
                let runs = xml::rich_runs(is);
                if xml::rich_is_formatted(&runs) {
                    rich = Some(Arc::from(runs.into_boxed_slice()));
                }
            }
            c.inline.map(|is| Value::text(xml::rich_text(is))).or_else(|| v.map(|v| Value::text(xml::decode_xstring(v)))).unwrap_or(Value::Empty)
        }
        "b" => v.map(|v| Value::Bool(matches!(v.trim(), "1" | "true" | "TRUE"))).unwrap_or(Value::Empty),
        "e" => v.map(|v| Value::Error(CellError::parse(v.trim()).unwrap_or(CellError::Value))).unwrap_or(Value::Empty),
        "d" => match v.and_then(|v| parse_iso_datetime(v.trim(), dc.date_system)) {
            Some(n) => Value::number(n),
            None => {
                if let Some(v) = v
                    && !v.trim().is_empty()
                {
                    warn.push("some date cells could not be read".into());
                }
                Value::Empty
            }
        },
        _ => match v.map(str::trim).filter(|v| !v.is_empty()) {
            Some(t) => match t.parse::<f64>() {
                Ok(n) if n.is_finite() => Value::Number(if n == 0.0 { 0.0 } else { n }),
                _ => {
                    warn.push("some numeric cells could not be read".into());
                    Value::Empty
                }
            },
            None => Value::Empty,
        },
    };
    let picture = c.vm.and_then(|vm| {
        if vm == "0" {
            return None;
        }
        let picture = vm.parse::<usize>().ok().and_then(|n| n.checked_sub(1)).and_then(|n| dc.pictures.get(n)).cloned().flatten().clone();
        if picture.is_none() {
            warn.push("some cells have unsupported or missing value metadata; kept their scalar fallback (cell pictures may be missing)".into());
        }
        picture
    });
    if let Some(picture) = picture {
        if c.f.is_some() {
            warn.push("formula-generated cell pictures were imported as static pictures; their formulas were not retained".into());
        }
        return Some(DecodedCell { at: pos, style, cell: None, picture: Some(picture), spill: None, rich: None });
    }
    let dynamic = c.cm;
    let (formula, spill) = match c.f.as_ref().and_then(|f| read_formula(warn, st, f, pos, dynamic, dc.known)) {
        Some((fm, spill)) => (Some(fm), spill),
        None => (None, None),
    };
    // A formula without dynamic-array metadata is a legacy formula, unless entered as a
    // Ctrl+Shift+Enter array or unwrapped from Google Sheets' export (both mark it dynamic).
    // "It parses" without asking the text again: a formula the reader could parse holds a shape
    // (or, from the legacy-array rewriter, a tree), and one it could not holds neither.
    if formula.as_ref().is_some_and(|f| !f.dynamic && f.array.is_none() && f.shape.is_some()) {
        st.legacy.push(pos);
    }
    let value = if formula.is_none() && st.derived.iter().any(|r| r.contains(pos) && r.start != pos) { Value::Empty } else { value };
    Some(DecodedCell { at: pos, style, cell: Some(Cell { value, formula: formula.map(Arc::new), style }), picture: None, spill, rich })
}
/// The formula and, for a dynamic array that spills into more than its anchor, the file's `ref`
/// range.
fn read_formula(
    warn: &mut Vec<String>,
    st: &mut RowState,
    f: &crate::rows::FormulaAttrs<'_>,
    pos: CellRef,
    dynamic: bool,
    known: crate::KnownFunctions,
) -> Option<(Formula, Option<RangeRef>)> {
    // Keep the file's dynamic-array mark (and treat a formula unwrapped from Google Sheets'
    // export as dynamic), so saving never turns the formula into a legacy one.
    let mut unwrapped = false;
    let (fm, spill) = read_formula_text(warn, st, f, pos, dynamic, known, &mut unwrapped)?;
    // Cheap pre-screen on the file text: an external sheet name always contains `[`, so
    // bracket-free formulas (the overwhelming majority) never build a tree just for this.
    if !st.saw_external && f.text.contains('[') && fm.text_tree_at(pos).is_some_and(|e| cella_formula::has_external_ref(&e)) {
        st.saw_external = true;
    }
    let dynamic = dynamic || unwrapped;
    Some((Formula { dynamic, ..fm }, spill))
}
fn read_formula_text(
    warn: &mut Vec<String>,
    st: &mut RowState,
    f: &crate::rows::FormulaAttrs<'_>,
    pos: CellRef,
    dynamic: bool,
    known: crate::KnownFunctions,
    unwrapped: &mut bool,
) -> Option<(Formula, Option<RangeRef>)> {
    // T, first: reuse the previous row's proven formula for this column when the file text is
    // exactly what its shape prints here. This is a strict subset of the normal path below —
    // every precondition is cheap and the syntax verdict comes from the candidate's already
    // parsed canonical tree (see `seed_fill_candidate`), never from the characters. Anything
    // else removes this column's candidate and falls through unmodified, Google pre-screen,
    // shared/array/dataTable handling, external tracking and legacy registration included.
    let raw = f.text;
    let kind_normal = matches!(f.kind, None | Some("normal"));
    let fill_eligible = kind_normal
        && f.si.is_none()
        && f.range.is_none()
        && !dynamic
        && !raw.is_empty()
        && raw.len() <= MAX_FILL_TEXT_LEN
        && !raw.starts_with('=')
        && raw.trim() == raw
        && pos.row == st.row;
    #[cfg(test)]
    let fill_disabled = st.fill_reuse_disabled;
    #[cfg(not(test))]
    let fill_disabled = false;
    if fill_eligible && !fill_disabled {
        if let Some(fm) = try_fill_reuse(st, raw, pos) {
            return Some((fm, None));
        }
    } else {
        st.fill.retain(|c| c.col != pos.col);
    }
    // One parse for the whole conversion (`formula_from_file_at`): the file's text, in the model's
    // spelling, with the shape already interned at this cell.
    let mut fm = crate::fmla::formula_from_file_at(f.text.trim(), pos, &mut st.shapes);
    if let Some(known) = known.given()
        // The wrapper's name can only reach the printed formula if the file text spells it: the
        // parser/printer never invents the letters, and word/string escapes are not decoded here.
        && crate::fmla::mentions_dummy_function(f.text)
        && let Some(u) = crate::fmla::unwrap_google_sheets(&fm.text_at(pos).unwrap_or_default(), known)
    {
        fm = crate::fmla::formula_from_file_at(&u, pos, &mut st.shapes);
        *unwrapped = true;
    }
    match f.kind.unwrap_or("normal") {
        "shared" => {
            let si = f.si.and_then(|v| v.trim().parse::<u32>().ok())?;
            if !f.text.trim().is_empty() {
                st.shared
                    .insert(si, Shared { anchor: pos, shape: fm.shape.clone(), text: fm.text_at(pos).unwrap_or_default(), unwrapped: *unwrapped });
                Some((fm, None))
            } else {
                // The family is named by the file: the member reuses the master's shape, so the
                // family costs one parse however many cells it has (2M formulas in a handful of
                // families on an Excel-written sheet, where every cell would otherwise parse).
                let Some(sh) = st.shared.get(&si) else {
                    warn.push("a shared formula refers to a missing master cell; kept the cached value".into());
                    return None;
                };
                *unwrapped |= sh.unwrapped;
                Some((Formula::copied_from(sh.shape.as_ref(), Some(&sh.text), sh.anchor, pos).unwrap_or_else(|| Formula::new(&sh.text)), None))
            }
        }
        "array" => {
            if f.text.trim().is_empty() {
                return None;
            }
            let range = f.range.and_then(RangeRef::parse).unwrap_or(RangeRef::cell(pos));
            if dynamic {
                // The file names the range the result occupies; its inner cells are cached values
                // that [`adopt_spills`] hands to the sheet after all rows are read.
                return Some((fm, (!range.is_single()).then_some(range)));
            }
            if !range.is_single() {
                st.derived.push(range);
            }
            fm.array = Some(Box::new(range));
            Some((fm, None))
        }
        "dataTable" => {
            warn.push("what-if data tables are not supported; kept their values".into());
            None
        }
        _ => {
            if f.text.trim().is_empty() {
                None
            } else {
                // A miss may seed the next row — but only a result that itself proves the
                // strict subset (see `seed_fill_candidate`); anything else leaves no candidate.
                if fill_eligible && !fill_disabled {
                    seed_fill_candidate(st, &fm, raw, pos);
                }
                Some((fm, None))
            }
        }
    }
}
/// Whether a canonical shape tree is in T's first-version subset: leaves only current-sheet
/// relative single-cell references, internal nodes only `+ - * /`, at most
/// [`MAX_FILL_NODES`] nodes. No `$` part, range, whole row/column, sheet name, name, string,
/// number, call, unary operator or parenthesis can pass, however its text is spelled.
fn fill_syntax_allowed(shape: &cella_formula::Shape) -> bool {
    use cella_formula::{BinOp, Expr, RefKind, SheetSel};
    let mut nodes = 0usize;
    let mut allowed = true;
    shape.tree().walk(&mut |e| {
        nodes += 1;
        if nodes > MAX_FILL_NODES {
            allowed = false;
        }
        match e {
            Expr::Ref(r) => {
                let ok = matches!(r.sheet, SheetSel::Current) && matches!(&r.kind, RefKind::Cell(a) if !a.row_abs && !a.col_abs);
                if !ok {
                    allowed = false;
                }
            }
            Expr::Binary(BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div, _, _) => {}
            _ => allowed = false,
        }
    });
    allowed && (1..=MAX_FILL_NODES).contains(&nodes)
}
/// Attempts T for one eligible cell: only the same column on the immediately following row
/// (checked arithmetic on real coordinates). A hit requires the shape to fit here and to
/// print, byte for byte over its whole length, exactly the file text. A miss drops the
/// candidate so damaged or different text cannot pollute the next cell; the caller then runs
/// the old path and may re-seed from its result.
fn try_fill_reuse(st: &mut RowState, raw: &str, pos: CellRef) -> Option<Formula> {
    let idx = st.fill.iter().position(|c| c.col == pos.col)?;
    let prev = st.fill[idx].prev;
    let shape = Arc::clone(&st.fill[idx].shape);
    if prev.col != pos.col || prev.row.checked_add(1) != Some(pos.row) {
        return None;
    }
    #[cfg(test)]
    if let Some(stats) = &st.fill_stats {
        stats.record_attempt();
    }
    if !shape.fits(pos) || shape.print_at(pos).is_none_or(|printed| printed != raw) {
        #[cfg(test)]
        if let Some(stats) = &st.fill_stats {
            stats.record_fallback();
        }
        st.fill.remove(idx);
        return None;
    }
    match Formula::copied_from(Some(&shape), None, prev, pos) {
        Some(fm) => {
            #[cfg(test)]
            if let Some(stats) = &st.fill_stats {
                stats.record_hit();
            }
            st.fill[idx].prev = pos;
            Some(fm)
        }
        None => {
            #[cfg(test)]
            if let Some(stats) = &st.fill_stats {
                stats.record_fallback();
            }
            st.fill.remove(idx);
            None
        }
    }
}
/// Seeds (or replaces) this column's T candidate from a formula the old path just produced,
/// when it proves the subset: it has a shape, no fallback text, no array/dynamic mark, the
/// shape fits here, is not file-rewritten, is in the allowed syntax, and prints at this cell
/// exactly the raw file text. Any failure removes the column's old candidate instead. A full
/// table (32 other columns) simply does not seed the new column; it never evicts another.
fn seed_fill_candidate(st: &mut RowState, fm: &Formula, raw: &str, pos: CellRef) {
    if fm.text.is_some() || fm.dynamic || fm.array.is_some() {
        st.fill.retain(|c| c.col != pos.col);
        return;
    }
    let Some(shape) = fm.shape() else {
        st.fill.retain(|c| c.col != pos.col);
        return;
    };
    if shape.file_rewrite || !shape.fits(pos) || !fill_syntax_allowed(&shape) || shape.print_at(pos).as_deref() != Some(raw) {
        st.fill.retain(|c| c.col != pos.col);
        return;
    }
    if let Some(slot) = st.fill.iter_mut().find(|c| c.col == pos.col) {
        slot.prev = pos;
        slot.shape = shape;
    } else if st.fill.len() < MAX_FILL_CANDIDATES {
        st.fill.push(FillCandidate { col: pos.col, prev: pos, shape });
    } else {
        // Full of other columns: a miss, and the seeded count below must not move.
    }
    #[cfg(test)]
    if st.fill.iter().any(|c| c.col == pos.col && c.prev == pos)
        && let Some(stats) = &st.fill_stats
    {
        stats.record_seed();
    }
}
/// `2024-03-15`, `2024-03-15T10:30:00Z`, `10:30:00` → serial.
pub fn parse_iso_datetime(s: &str, sys: DateSystem) -> Option<f64> {
    let s = s.trim_end_matches('Z');
    let (date, time) = match s.split_once('T') {
        Some((d, t)) => (d, Some(t)),
        None if s.contains(':') => ("", Some(s)),
        None => (s, None),
    };
    let mut serial = 0.0;
    if !date.is_empty() {
        let mut it = date.split('-');
        let y: i64 = it.next()?.parse().ok()?;
        let m: i64 = it.next()?.parse().ok()?;
        let d: i64 = it.next()?.parse().ok()?;
        if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
            return None;
        }
        serial = serial_from_ymd(sys, y, m, d)?;
    }
    if let Some(t) = time {
        // Drop a time-zone offset.
        let t = t.split(['+']).next().unwrap_or(t);
        let mut it = t.split(':');
        let h: f64 = it.next()?.parse().ok()?;
        let mi: f64 = it.next().unwrap_or("0").parse().ok()?;
        let se: f64 = it.next().unwrap_or("0").parse().ok()?;
        if !(0.0..24.0).contains(&h) || !(0.0..60.0).contains(&mi) || !(0.0..61.0).contains(&se) {
            return None;
        }
        serial += time_fraction(h, mi, se);
    }
    Some(serial)
}
pub fn parse_sqref(s: Option<&str>) -> Vec<RangeRef> {
    s.unwrap_or("").split_whitespace().filter_map(RangeRef::parse).collect()
}
/// Worksheet extensions: x14 data validations and sparklines.
fn read_ext(cx: &mut Ctx<'_>, e: &El, sheet: &mut Sheet) {
    // The pass-through keeps the extensions this doesn't read, and has to know whether to look:
    // the sheet part is the file's biggest, and is only read again when there is something to keep.
    if e.kids("ext").any(crate::passthrough::sheet_ext_unknown) {
        cx.sheet_ext = true;
    }
    for ext in e.kids("ext") {
        for c in &ext.children {
            match c.name.as_str() {
                "dataValidations" => {
                    for v in c.kids("dataValidation") {
                        if let Some(v) = read_validation(v) {
                            sheet.validations.push(v);
                        }
                    }
                }
                "sparklineGroups" => {
                    for g in c.kids("sparklineGroup") {
                        let kind = match g.attr("type") {
                            Some("column") => SparklineKind::Column,
                            Some("stacked") => SparklineKind::WinLoss,
                            _ => SparklineKind::Line,
                        };
                        let color = g.child("colorSeries").map(|c| read_color(c, &cx.palette)).unwrap_or_default();
                        let markers = g.flag("markers", false);
                        for s in g.child("sparklines").map(|s| s.kids("sparkline").collect::<Vec<_>>()).unwrap_or_default() {
                            let source = s.child("f").map(|f| f.text.trim().to_string()).unwrap_or_default();
                            if let Some(cell) = s.child("sqref").and_then(|q| CellRef::parse(q.text.trim())) {
                                sheet.sparklines.push(Sparkline { cell, source, kind, color, markers });
                            }
                        }
                    }
                }
                "conditionalFormattings" => {
                    let mut skipped = false;
                    for r in c.kids("conditionalFormatting").flat_map(|f| f.kids("cfRule")) {
                        let idx = r.attr("id").and_then(|id| cx.cf_ext_ids.iter().find(|(i, _)| i == id)).map(|(_, n)| *n);
                        match (idx.and_then(|n| sheet.cond_formats.get_mut(n)), r.child("dataBar")) {
                            (Some(CondFormat { rule: CfRule::DataBar { gradient, .. }, .. }), Some(db)) => {
                                *gradient = db.flag("gradient", true);
                                // Only the fill style is modelled; borders, lengths, axis or negative colours are lost.
                                skipped |= db.attrs.iter().any(|(k, _)| k != "gradient") || db.children.iter().any(|k| k.name != "cfvo");
                            }
                            _ => skipped = true,
                        }
                    }
                    if skipped {
                        cx.warn("some Excel 2010 conditional format extensions were skipped");
                    }
                }
                _ => {}
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_dates() {
        assert_eq!(parse_iso_datetime("1900-01-01", DateSystem::D1900), Some(1.0));
        assert_eq!(parse_iso_datetime("2024-01-01T12:00:00Z", DateSystem::D1900), Some(45292.5));
        assert_eq!(parse_iso_datetime("1904-01-02", DateSystem::D1904), Some(1.0));
        assert_eq!(parse_iso_datetime("06:00:00", DateSystem::D1900), Some(0.25));
        assert_eq!(parse_iso_datetime("garbage", DateSystem::D1900), None);
        assert_eq!(parse_iso_datetime("2024-13-01", DateSystem::D1900), None);
    }

    #[test]
    fn sqref_keeps_more_than_ten_thousand_ranges() {
        let sq = (1..=12_000).map(|r| format!("A{r}")).collect::<Vec<_>>().join(" ");
        let ranges = parse_sqref(Some(&sq));
        assert_eq!(ranges.len(), 12_000);
        assert_eq!(ranges.last().copied(), RangeRef::parse("A12000"));
    }

    /// `plan_chunks` is the chunked path's gate: a rows region over its piece size must actually
    /// split (at row starts carrying `r`) when two workers are available, or a chunked read
    /// silently degenerates to the sequential one and proves nothing.
    #[test]
    fn plan_chunks_splits_a_big_rows_region_at_row_starts() {
        let mut bytes = String::new();
        for r in 1..=100_000u32 {
            bytes.push_str(&format!("<row r=\"{r}\"><c r=\"A{r}\"><v>1</v></c></row>"));
        }
        let ranges = plan_chunks(bytes.as_bytes(), 256);
        if threads() < 2 {
            assert!(ranges.is_none(), "one worker cannot chunk");
            return;
        }
        let ranges = ranges.expect("a >4 MiB rows region chunks");
        assert!(ranges.len() >= 2, "expected at least two chunks, got {}", ranges.len());
        assert_eq!(ranges[0].0, 0);
        assert_eq!(ranges.last().map(|r| r.1), Some(bytes.len()));
        for &(a, b) in &ranges {
            assert!(a < b, "empty chunk {a}..{b}");
            assert!(a == 0 || bytes[a..].starts_with("<row "), "chunk at {a} does not start at a row: {:?}", &bytes[a..(a + 16).min(bytes.len())]);
        }
        for w in ranges.windows(2) {
            assert_eq!(w[0].1, w[1].0, "chunks must tile the region");
        }
    }
}
