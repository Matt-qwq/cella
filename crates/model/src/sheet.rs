//! Worksheets.

use std::collections::BTreeMap;
use std::sync::Arc;

use cella_core::{CellRef, RangeRef, Value};
use serde::{Deserialize, Serialize};

use crate::cell::{Cell, CellPicture};
use crate::equation::Equation;
use crate::features::*;
use crate::line::{FilterHidden, LineMap};
use crate::store::CellStore;
use crate::style::{Color, StyleId};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Visibility {
    #[default]
    Visible,
    Hidden,
    VeryHidden,
}

/// How a sheet is displayed (View › Workbook Views; `<sheetView view="…">` in XLSX).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SheetViewMode {
    #[default]
    Normal,
    /// Pages on paper with rulers, margins and in-place headers and footers.
    PageLayout,
    PageBreakPreview,
}

impl SheetViewMode {
    /// The XLSX / command spelling: `normal`, `pageLayout` or `pageBreakPreview`.
    pub fn as_str(self) -> &'static str {
        match self {
            SheetViewMode::Normal => "normal",
            SheetViewMode::PageLayout => "pageLayout",
            SheetViewMode::PageBreakPreview => "pageBreakPreview",
        }
    }
    pub fn parse(s: &str) -> Option<SheetViewMode> {
        match s {
            "normal" => Some(SheetViewMode::Normal),
            "pageLayout" => Some(SheetViewMode::PageLayout),
            "pageBreakPreview" => Some(SheetViewMode::PageBreakPreview),
            _ => None,
        }
    }
}

/// What a sheet holds. A *worksheet* is a grid of cells; a *chart sheet* (Excel's
/// Move Chart ▸ New sheet) is one chart on a tab of its own, with no cells and no grid.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SheetKind {
    #[default]
    Worksheet,
    ChartSheet,
}

impl SheetKind {
    /// The XLSX / JSON spelling: worksheet or chartSheet.
    pub fn as_str(self) -> &'static str {
        match self {
            SheetKind::Worksheet => "worksheet",
            SheetKind::ChartSheet => "chartSheet",
        }
    }
    pub fn parse(s: &str) -> Option<SheetKind> {
        match s {
            "worksheet" => Some(SheetKind::Worksheet),
            "chartSheet" => Some(SheetKind::ChartSheet),
            _ => None,
        }
    }
}

/// Drops one row from a list of inclusive row spans, splitting the span that holds it.
fn drop_row(spans: &mut Vec<(u32, u32)>, row: u32) {
    let mut out = Vec::with_capacity(spans.len().saturating_add(1));
    for (a, b) in spans.drain(..) {
        if row < a || row > b {
            out.push((a, b));
            continue;
        }
        if a < row {
            out.push((a, row.saturating_sub(1)));
        }
        if row < b {
            out.push((row.saturating_add(1), b));
        }
    }
    *spans = out;
}

/// A style a **rectangle** carries where no cell is stored: one style for a rectangle of blanks
/// instead of a stored cell for each (`gaps` §32, slice 1 of `plan/STYLE-BANDS.md`).
///
/// The last band covering a cell wins; a **stored cell's own style still beats every band**, and a
/// band beats the row and column line styles — so typing into a formatted blank keeps the format
/// (`set_value` reads `style_id`), and clearing a cell inside a band stores the default style and
/// thereby says "not the band". Nothing writes a band yet: the format command, the writer and every
/// structural edit learn about them in the next slices.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StyleBand {
    pub range: RangeRef,
    pub style: StyleId,
}

/// The saved result of one pure external reference cell, read from a file: its formula's
/// canonical text (the fingerprint the fallback checks) and the value the file carried for
/// the cell. Registered only at read time for pure direct external references; replacing
/// the cell drops it (see `Sheet::external_caches`), so an edited-then-restored formula
/// cannot resurrect it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ExternalCellCache {
    pub formula: String,
    pub value: Value,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sheet {
    pub name: String,
    pub cells: CellStore,
    /// Static pictures are sparse rich content. Ordinary cells carry no picture pointer.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty", with = "picture_map")]
    pub cell_pictures: BTreeMap<CellRef, Arc<CellPicture>>,
    /// The values dynamic-array formulas spilled (maintained by calc), keyed by **anchor**: one
    /// array per spill instead of a `BTreeMap` entry a cell. A million-cell result used to cost a
    /// million tree nodes to lay out — 75–78 ms of the formula's 142 (`gaps` §49).
    #[serde(skip)]
    pub spill_values: BTreeMap<CellRef, Arc<cella_core::Array>>,
    /// Anchor → spill range.
    #[serde(skip)]
    pub spill_ranges: BTreeMap<CellRef, RangeRef>,
    #[serde(default = "crate::line::default_cols", deserialize_with = "crate::line::deserialize_cols")]
    pub cols: LineMap,
    #[serde(default = "crate::line::default_rows", deserialize_with = "crate::line::deserialize_rows")]
    pub rows: LineMap,
    /// Rows the applied filter hides, as a bitmap rather than a line-info entry each.
    #[serde(default, skip_serializing_if = "FilterHidden::is_empty")]
    pub filter_hidden: FilterHidden,
    /// Default column width and row height in pixels at 96 dpi (a file stores row heights in points).
    pub default_col_width: f32,
    pub default_row_height: f32,
    pub merges: Vec<RangeRef>,
    /// Styles a rectangle carries where no cell is stored ([StyleBand]): the answer for a blank
    /// cell, behind the cell's own style and in front of the line styles.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub style_bands: Vec<StyleBand>,
    /// Frozen rows and columns (top/left).
    pub freeze: Option<(u32, u32)>,
    pub tab_color: Option<Color>,
    pub visibility: Visibility,
    pub show_gridlines: bool,
    pub show_headings: bool,
    pub show_formulas: bool,
    pub show_zeros: bool,
    /// The outline's level buttons and brackets (Excel's Show Outline Symbols, Ctrl+8); the
    /// outline itself stays. Saved as `sheetView showOutlineSymbols`.
    #[serde(default = "default_true")]
    pub show_outline_symbols: bool,
    /// Outline summary rows sit below their detail, and summary columns right of it (Data ▸
    /// Outline ▸ Settings; off puts them above / left). Saved as `sheetPr outlinePr summaryBelow`
    /// and `summaryRight`.
    #[serde(default = "default_true")]
    pub summary_below: bool,
    #[serde(default = "default_true")]
    pub summary_right: bool,
    pub right_to_left: bool,
    pub zoom: u16,
    pub cond_formats: Vec<CondFormat>,
    pub validations: Vec<Validation>,
    pub tables: Vec<Table>,
    pub autofilter: Option<AutoFilter>,
    #[serde(with = "crate::cellmap")]
    pub comments: BTreeMap<CellRef, Comment>,
    #[serde(with = "crate::cellmap")]
    pub hyperlinks: BTreeMap<CellRef, Hyperlink>,
    /// Rich-text runs of individual cells (inline strings and formatted shared strings), keyed by
    /// the cell itself — not by text, so two cells holding the same words with different segments
    /// cannot bleed into each other. An entry lives only while the cell's text still equals the
    /// concatenation of its runs: replacing the cell clears it (see `set_cell_reporting`), and
    /// the writer re-checks before emitting, so an edited cell never resurrects old runs.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub rich_texts: BTreeMap<CellRef, Arc<[RichRun]>>,
    /// Saved results of pure external references (`='[1]Sheet'!A1`) read from this sheet's own
    /// cells: the fallback an external cell resolves from when the linked book's cached data
    /// has no entry for it. Sparse like `rich_texts` — only sheets with external pure
    /// references carry entries. Replacing the cell (edit, paste, clear) drops its entry, so
    /// an edited formula never resurrects the file's old result; moving the cell through a
    /// structural edit or a cut carries it. See `ExternalCellCache`.
    #[serde(default, with = "crate::cellmap", skip_serializing_if = "BTreeMap::is_empty")]
    pub external_caches: BTreeMap<CellRef, ExternalCellCache>,
    /// A formula on this sheet mentions an external reference (marked by the XLSX reader
    /// from the shapes it interned). Gates the reader's external-cache registration scan so
    /// workbooks without external references never pay for it; not serialized (a JSON-loaded
    /// workbook re-derives it from its external books).
    #[serde(skip)]
    pub has_external_refs: bool,
    pub charts: Vec<Chart>,
    /// Charts of kinds Cella cannot model (3-D, surface, pie of pie…), kept whole: their
    /// drawing frame and part are written back as they were. Not in JSON, not drawn, not
    /// selectable.
    #[serde(skip)]
    pub kept_charts: Vec<KeptChart>,
    pub images: Vec<Image>,
    pub shapes: Vec<Shape>,
    /// Excel's equation objects: floating shapes whose text body is an OMML math paragraph. Painted
    /// as their linear text; the file's own markup is kept verbatim (see `crate::equation`).
    #[serde(default)]
    pub equations: Vec<Equation>,
    pub sparklines: Vec<Sparkline>,
    /// On-sheet slicer widgets (filter a table column by clicking value tiles).
    #[serde(default)]
    pub slicers: Vec<Slicer>,
    /// Form controls (buttons, sliders, spin buttons). They paint above every other object.
    #[serde(default)]
    pub controls: Vec<crate::controls::FormControl>,
    /// Slicers bound to a PivotTable's cache (Excel's Insert ▸ Slicer); saved in `.xlsx`.
    #[serde(default)]
    pub pivot_slicers: Vec<crate::slicer::PivotSlicer>,
    /// Timelines bound to a PivotTable's cache (Excel's Insert ▸ Timeline).
    #[serde(default)]
    pub pivot_timelines: Vec<crate::slicer::PivotTimeline>,
    /// PivotTables whose output lives on this sheet.
    #[serde(default)]
    pub pivots: Vec<PivotTable>,
    pub protection: Option<SheetProtection>,
    /// Allow Edit Ranges (meaningful while the sheet is protected).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub edit_ranges: Vec<crate::EditRange>,
    pub print: PrintSettings,
    /// Last selection and scroll position, saved with the file.
    pub view_active: CellRef,
    pub view_top_left: CellRef,
    /// Normal, Page Layout or Page Break Preview.
    #[serde(default)]
    pub view: SheetViewMode,
    /// Unmodelled file content of this sheet kept for saving (form controls, OLE objects, query
    /// tables). Goes away with the sheet; not in JSON.
    #[serde(skip)]
    pub preserved: Option<Arc<crate::preserved::Preserved>>,
    /// Whether this is a grid of cells or one chart on a tab of its own.
    ///
    /// A chart sheet holds **no cells**: everything a worksheet keeps in cells, merges, tables,
    /// pivots, validations… stays empty, and the sheet's whole content is the single chart in
    /// charts (see Sheet::chart_sheet, the only way to make one). Its chart fills the window, so
    /// its anchor is unused. Older JSON without the field is a worksheet.
    #[serde(default)]
    pub kind: SheetKind,
    /// Fields of this sheet's object in a JSON file that this version does not model (a newer
    /// Cella's, or one a later build dropped). Serde collects them on a read and writes them
    /// back on a save, so an older build never destroys a newer file's data. Not in XLSX.
    #[serde(flatten)]
    pub json_kept: crate::JsonKept,
}

/// Default width of a column and height of a row (pixels at 96 dpi) for the default font.
pub const DEFAULT_COL_WIDTH: f32 = 64.0;
pub const DEFAULT_ROW_HEIGHT: f32 = 20.0;

/// Column width (points) → characters of the default font's digit width (7 px), without the
/// cell padding: the value the Column Width dialog shows.
pub fn points_to_chars(px: f64) -> f64 {
    if px <= 12.0 { (px / 12.0 * 100.0).round() / 100.0 } else { ((px - 5.0) / 7.0 * 100.0 + 0.5).trunc() / 100.0 }
}

/// `true` for a field whose absence means "on": the format's default for the view and outline
/// flags, which older JSON does not carry.
fn default_true() -> bool {
    true
}

impl Sheet {
    pub fn new(name: impl Into<String>) -> Sheet {
        Sheet {
            name: name.into(),
            cells: CellStore::new(),
            cell_pictures: BTreeMap::new(),
            spill_values: BTreeMap::new(),
            spill_ranges: BTreeMap::new(),
            cols: LineMap::cols(),
            rows: LineMap::rows(),
            filter_hidden: FilterHidden::default(),
            default_col_width: DEFAULT_COL_WIDTH,
            default_row_height: DEFAULT_ROW_HEIGHT,
            merges: vec![],
            style_bands: vec![],
            freeze: None,
            tab_color: None,
            visibility: Visibility::Visible,
            show_gridlines: true,
            show_headings: true,
            show_formulas: false,
            show_zeros: true,
            show_outline_symbols: true,
            summary_below: true,
            summary_right: true,
            right_to_left: false,
            zoom: 100,
            cond_formats: vec![],
            validations: vec![],
            tables: vec![],
            autofilter: None,
            comments: BTreeMap::new(),
            hyperlinks: BTreeMap::new(),
            rich_texts: BTreeMap::new(),
            external_caches: BTreeMap::new(),
            has_external_refs: false,
            charts: vec![],
            kept_charts: vec![],
            images: vec![],
            shapes: vec![],
            equations: vec![],
            sparklines: vec![],
            slicers: vec![],
            controls: vec![],
            pivot_slicers: vec![],
            pivot_timelines: vec![],
            pivots: vec![],
            protection: None,
            edit_ranges: vec![],
            print: PrintSettings::default(),
            view_active: CellRef::default(),
            view_top_left: CellRef::default(),
            view: SheetViewMode::Normal,
            preserved: None,
            kind: SheetKind::Worksheet,
            json_kept: crate::JsonKept::default(),
        }
    }

    /// A chart sheet named `name` showing `chart`: a tab whose whole content is one chart, the
    /// sheet Excel's Move Chart ▸ New sheet makes. It has no cells, no grid and no headings, and
    /// the chart in `charts` is the sheet — so nothing else is ever put on it.
    pub fn chart_sheet(name: impl Into<String>, chart: Chart) -> Sheet {
        Sheet { kind: SheetKind::ChartSheet, charts: vec![chart], show_gridlines: false, show_headings: false, ..Sheet::new(name) }
    }

    /// A chart sheet whose chart has not been read yet: the file reader makes the sheet, reads the
    /// chart into it, and drops the whole sheet (keeping the file's own part) when the chart cannot
    /// be read. Prefer Sheet::chart_sheet.
    pub fn empty_chart_sheet(name: impl Into<String>) -> Sheet {
        Sheet { kind: SheetKind::ChartSheet, show_gridlines: false, show_headings: false, ..Sheet::new(name) }
    }

    /// Whether this sheet is one chart on a tab of its own rather than a grid of cells.
    pub fn is_chart_sheet(&self) -> bool {
        self.kind == SheetKind::ChartSheet
    }

    /// The chart a chart sheet is (`None` on a worksheet). A chart sheet holds exactly one.
    pub fn chart_sheet_chart(&self) -> Option<&Chart> {
        if self.is_chart_sheet() { self.charts.first() } else { None }
    }

    /// The chart a chart sheet is, to change.
    pub fn chart_sheet_chart_mut(&mut self) -> Option<&mut Chart> {
        if self.is_chart_sheet() { self.charts.first_mut() } else { None }
    }

    pub fn cell(&self, c: CellRef) -> Option<Cell> {
        self.cells.get(c)
    }
    /// The source of a non-anchor dynamic-array spill cell, from the current calc state.
    /// Anchors, ordinary cells and cells outside successfully generated spills return `None`.
    pub fn spill_anchor(&self, c: CellRef) -> Option<CellRef> {
        self.spill_ranges.iter().find(|(anchor, range)| **anchor != c && range.contains(c)).map(|(anchor, _)| *anchor)
    }

    /// Displayed value of a cell: its own value, or a spilled value. Read through the store's
    /// value path, not `CellStore::get`: a recalculation asks this of every cell it evaluates, and
    /// rebuilding the `Cell` cost it an `Arc` for the formula and one for the band each time.
    pub fn value(&self, c: CellRef) -> Value {
        match self.cells.value_with_formula(c) {
            Some((value, has_formula)) if !value.is_empty() || has_formula => value,
            _ => self.spilled(c).unwrap_or(Value::Empty),
        }
    }
    pub fn value_ref(&self, c: CellRef) -> Option<Value> {
        match self.cells.value_with_formula(c) {
            Some((value, has_formula)) if !value.is_empty() || has_formula => Some(value),
            _ => self.spilled(c),
        }
    }

    /// The value a **spilled** cell shows: the array its anchor produced, at the offset the cell
    /// sits from that anchor. Anchors, ordinary cells and cells outside a working spill give
    /// `None`. The array is shared, so this clones a `Value`, not a tree node.
    pub fn spilled(&self, c: CellRef) -> Option<Value> {
        let anchor = self.spill_anchor(c)?;
        let range = *self.spill_ranges.get(&anchor)?;
        let arr = self.spill_values.get(&anchor)?;
        arr.get(c.row.saturating_sub(range.start.row) as usize, c.col.saturating_sub(range.start.col) as usize).cloned()
    }

    /// Every spilled cell of `range`, in anchor order then row order — the cells a block reads,
    /// written the way the per-cell map used to hand them out.
    pub fn spilled_in(&self, range: RangeRef) -> Vec<(CellRef, Value)> {
        let mut out = Vec::new();
        for (anchor, area) in &self.spill_ranges {
            let Some(arr) = self.spill_values.get(anchor) else { continue };
            if !area.intersects(&range) {
                continue;
            }
            let start = CellRef::new(area.start.row.max(range.start.row), area.start.col.max(range.start.col));
            let end = CellRef::new(area.end.row.min(range.end.row), area.end.col.min(range.end.col));
            if start.row > end.row || start.col > end.col {
                continue;
            }
            for c in RangeRef::new(start, end).iter() {
                if c == *anchor {
                    continue;
                }
                if let Some(v) = arr.get(c.row.saturating_sub(area.start.row) as usize, c.col.saturating_sub(area.start.col) as usize).cloned() {
                    out.push((c, v));
                }
            }
        }
        out
    }

    /// Whether any spilled cell falls in `range` — the question a block read asks before it lets a
    /// scan answer for it.
    pub fn any_spilled_in(&self, range: RangeRef) -> bool {
        self.spill_ranges.values().any(|r| r.intersects(&range))
    }
    /// Last row (inclusive) of the maximal contiguous run of non-empty values in `col`, starting
    /// at `from_row` and capped at `cap` (inclusive). `from_row - 1` when `from_row` itself is
    /// empty (or `from_row > cap`), same as a cell-by-cell `value_ref` scan would find, but
    /// without calling `value_ref` once per row: `CellStore::contiguous_value_run` walks each
    /// band's row map directly for the common case (a run of stored cells), only falling back to
    /// a per-row `value_ref` check where the stored run stops short of `cap`. Used by the fill-handle
    /// double-click, where `col` can be densely populated for very long stretches.
    pub fn last_contiguous_nonempty(&self, col: u32, from_row: u32, cap: u32) -> u32 {
        if from_row > cap {
            return from_row.saturating_sub(1);
        }
        let mut row = from_row;
        loop {
            if row > cap {
                return cap;
            }
            let c = CellRef::new(row, col);
            match self.cells.contiguous_value_run(c, cap) {
                Some(last) => row = last + 1,
                None => {
                    // The run stopped short of `row`: ask `value_ref` for this one row, which also
                    // covers a stored cell with no value and no formula (a formatted spill child)
                    // falling through to `spill`.
                    let qualifies = self.value_ref(c).is_some_and(|v| !v.is_empty());
                    if qualifies {
                        row += 1;
                    } else {
                        return row.saturating_sub(1);
                    }
                }
            }
        }
    }
    pub fn style_id(&self, c: CellRef) -> StyleId {
        self.cells.style(c).unwrap_or_else(|| self.blank_style(c))
    }
    /// The style a blank at `c` answers with: the newest [`StyleBand`](StyleBand) over it, then
    /// its row's, then its column's. [`style_id`](`Self::style_id`) is this behind the cell's own.
    pub fn blank_style(&self, c: CellRef) -> StyleId {
        self.band_style(c)
            .or_else(|| self.rows.get(&c.row).and_then(|r| r.style))
            // A row the filter hides has no line-map entry: hiding parked its height, style and
            // outline in the filter's saved map, and the cells of that row still show the row's
            // format — hidden is not unformatted (soak seeds 33/63/132/146: a styled hidden row
            // read back with a different style than the one it was saved from).
            .or_else(|| self.filter_hidden.saved().get(&c.row).and_then(|r| r.style))
            .or_else(|| self.cols.get(&c.col).and_then(|r| r.style))
            .unwrap_or_default()
    }
    /// The style the newest [`StyleBand`](StyleBand) covering `c` carries: the answer for a blank
    /// cell, which [`style_id`](Self::style_id) reads after the cell's own style.
    pub fn band_style(&self, c: CellRef) -> Option<StyleId> {
        self.style_bands.iter().rev().find(|b| b.range.contains(c)).map(|b| b.style)
    }
    /// Clear Contents over every stored cell of this sheet: each value and formula goes, and a
    /// cell stays only where its own style says more than the sheet already answers for a blank
    /// there (a [`StyleBand`], a row style or a column style is what the blank answers with, so the
    /// cell under it has nothing left to add). Returns how many styled blanks stayed.
    ///
    /// It builds the survivor store in one uncached scan rather than collecting the cells it is
    /// about to rewrite and writing each back. That collection is a `Cell` clone a cell (its formula
    /// text included) and the write shifts a band's stripes per cell: a thousand-column sheet of
    /// eight million cells paid 5.4 s and a several-hundred-megabyte spike for a clear whose
    /// answer is that no cell is left. A sheet whose formats live in bands or lines keeps none.
    pub fn clear_contents_keeping_formats(&mut self) -> usize {
        // Where neither a band nor a line formats anything and no stored cell carries a style of
        // its own, every cell is a plain value or formula and nothing of it survives: the store
        // goes without being walked, which is the whole-sheet Delete of an ordinary sheet.
        let banded = !self.style_bands.is_empty();
        let lined = self.rows.iter().any(|(_, l)| l.style.is_some()) || self.cols.iter().any(|(_, l)| l.style.is_some());
        if !banded && !lined && self.cells.all_styles_default() {
            self.cells = CellStore::default();
            self.cell_pictures.clear();
            self.spill_values.clear();
            self.spill_ranges.clear();
            return 0;
        }
        let all = RangeRef::new(CellRef::new(0, 0), CellRef::new(u32::MAX, u32::MAX));
        let mut fresh = CellStore::default();
        let mut stayed = 0usize;
        for (at, cell) in self.cells.iter_scan(all) {
            // A band or a line style already answers for the blank, so a cell that repeats one
            // is not stored; the lookups are skipped when the sheet has neither, which keeps a
            // tall sheet's walk down to a style compare a cell.
            let mut blank = if banded { self.band_style(at) } else { None };
            if blank.is_none() && lined {
                blank = self.rows.get(&at.row).and_then(|r| r.style).or_else(|| self.cols.get(&at.col).and_then(|r| r.style));
            }
            if cell.style != blank.unwrap_or_default() {
                fresh.set(at, Cell { value: Value::Empty, formula: None, style: cell.style });
                stayed = stayed.saturating_add(1);
            }
        }
        self.cells = fresh;
        // A picture in a cell is content, so it goes with the value it replaced (a per-cell
        // `set_cell` removes it the same way); a floating object is not a cell and stays.
        self.cell_pictures.clear();
        self.spill_values.clear();
        self.spill_ranges.clear();
        stayed
    }
    /// Expands the style bands into stored cells: an unstored cell takes the newest band covering
    /// it, and a stored cell keeps its own style (that is what [`style_id`](Self::style_id) already
    /// answers, so the sheet reads the same before and after). The bands are gone afterwards.
    ///
    /// A band is a live-model answer — the file has no range style and a structural edit moves
    /// cells — so the writer and every edit that moves cells ask this first
    /// (`plan/STYLE-BANDS.md`, slices 3 and 4).
    pub fn materialise_style_bands(&mut self) {
        if self.style_bands.is_empty() {
            return;
        }
        let bands = std::mem::take(&mut self.style_bands);
        // Newest first: the first band to reach a cell is the one it answers with, and the older
        // ones find the cell taken.
        for b in bands.iter().rev() {
            for row in b.range.start.row..=b.range.end.row {
                for col in b.range.start.col..=b.range.end.col {
                    let at = CellRef::new(row, col);
                    if self.cells.get(at).is_none() {
                        self.cells.set(at, Cell { style: b.style, ..Cell::default() });
                    }
                }
            }
        }
    }
    /// Removes `r` from every style band: a band keeps the parts of its rectangle outside `r` (up to
    /// four strips), so a clear reaches the cells inside it while the rest of the rectangle keeps the
    /// format — the cheap half of slice 5 in `plan/STYLE-BANDS.md` (expanding the whole sheet was
    /// correct but wrote a cell per blank cell of the rectangle).
    pub fn clip_style_bands(&mut self, r: RangeRef) {
        if self.style_bands.is_empty() {
            return;
        }
        let mut out: Vec<StyleBand> = Vec::with_capacity(self.style_bands.len() + 3);
        let push = |out: &mut Vec<StyleBand>, a: CellRef, z: CellRef, style: StyleId| {
            if a.row > z.row || a.col > z.col {
                return;
            }
            out.push(StyleBand { range: RangeRef::new(a, z), style });
        };
        for b in std::mem::take(&mut self.style_bands) {
            let Some(inter) = b.range.intersection(&r) else {
                out.push(b);
                continue;
            };
            let (bs, be, is, ie) = (b.range.start, b.range.end, inter.start, inter.end);
            // Above and below run the band's whole width; left and right only the cleared rows.
            push(&mut out, bs, CellRef::new(is.row.saturating_sub(1), be.col), b.style);
            push(&mut out, CellRef::new(ie.row.saturating_add(1), bs.col), be, b.style);
            push(&mut out, CellRef::new(is.row, bs.col), CellRef::new(ie.row, is.col.saturating_sub(1)), b.style);
            push(&mut out, CellRef::new(is.row, ie.col.saturating_add(1)), CellRef::new(ie.row, be.col), b.style);
        }
        self.style_bands = out;
    }
    /// This sheet with its style bands expanded ([materialise_style_bands](Self::materialise_style_bands)):
    /// what a save writes while the writer has no lazy expansion of its own.
    pub fn materialised(&self) -> Sheet {
        let mut sh = self.clone();
        sh.materialise_style_bands();
        sh
    }
    pub fn set_value(&mut self, c: CellRef, v: Value) {
        let style = self.style_id(c);
        self.set_cell(c, Cell { value: v, formula: None, style });
    }
    /// Replaces content, removing any picture at this address. Style-only edits use set_style.
    ///
    /// A chart sheet has no cells, so a write to one is dropped here, at the model's own door: no
    /// code path can leave cells on a chart sheet, where they would be invisible and lost on save.
    pub fn set_cell(&mut self, c: CellRef, cell: Cell) {
        let _ = self.set_cell_reporting(c, cell);
    }

    /// [`set_cell`](Self::set_cell), answering whether the cell it replaced held a formula — what a
    /// bulk write of values tells the recalculation (see `Ctx::formulas_unchanged`).
    pub fn set_cell_reporting(&mut self, c: CellRef, cell: Cell) -> bool {
        if self.is_chart_sheet() {
            return false;
        }
        self.cell_pictures.remove(&c);
        // Replacing a cell's content drops its rich-text runs with it: a later edit (even typing
        // the same words back) must not resurrect the file's old segments. The external
        // reference cache drops with it for the same reason; style-only edits do not come
        // through here (`set_style`), so restyling keeps the saved external result.
        self.rich_texts.remove(&c);
        self.external_caches.remove(&c);
        self.cells.set(c, cell)
    }
    /// Stores a whole row of cells at once (what a file reader does); see [`CellStore::set_row`].
    /// Dropped on a chart sheet, which has no cells.
    pub fn set_row_cells(&mut self, row: u32, cells: &mut Vec<(u32, Cell)>) {
        if self.is_chart_sheet() {
            return;
        }
        self.cells.set_row(row, cells);
    }
    pub fn remove_cell(&mut self, c: CellRef) -> Option<Cell> {
        self.cell_pictures.remove(&c);
        self.rich_texts.remove(&c);
        self.external_caches.remove(&c);
        self.cells.remove(c)
    }
    /// Removes content in a range; returns scalar cells, with pictures removed from the side map.
    pub fn take_cells(&mut self, range: RangeRef) -> Vec<(CellRef, Cell)> {
        self.cell_pictures.retain(|c, _| !range.contains(*c));
        self.rich_texts.retain(|c, _| !range.contains(*c));
        self.external_caches.retain(|c, _| !range.contains(*c));
        self.cells.take_range(range)
    }
    /// Pictures retain a scalar fallback for calculation and unsupported consumers.
    /// Dropped on a chart sheet, which has no cells to hold one.
    pub fn set_picture(&mut self, c: CellRef, picture: Arc<CellPicture>) {
        if self.is_chart_sheet() {
            return;
        }
        let style = self.style_id(c);
        self.external_caches.remove(&c);
        self.cells.set(c, Cell { value: Value::Error(cella_core::CellError::Value), formula: None, style });
        self.cell_pictures.insert(c, picture);
    }
    pub fn input_text(&self, c: CellRef) -> String {
        if self.cell_pictures.contains_key(&c) { String::new() } else { self.cell(c).map(|cell| cell.input_text_at(c)).unwrap_or_default() }
    }
    /// Formatting a chart sheet's (non-existent) cells is dropped, like a content write.
    pub fn set_style(&mut self, c: CellRef, style: StyleId) {
        if self.is_chart_sheet() {
            return;
        }
        let mut cell = self.cells.get(c).unwrap_or_default();
        cell.style = style;
        self.cells.set(c, cell);
    }

    // ---- geometry

    /// Whether this cell has a table or ordinary AutoFilter dropdown.
    pub fn has_filter_button(&self, c: CellRef) -> bool {
        self.autofilter.as_ref().is_some_and(|af| af.range.start.row == c.row && af.range.contains(c))
            || self.tables.iter().any(|t| t.filter_button && t.header_row && t.range.start.row == c.row && t.range.contains(c))
    }

    /// Horizontal header space in unzoomed grid units (96 units per inch).
    /// Observed in Windows Excel 16.0 build 20326: AutoFit reserves 12.5 pt at
    /// 100-200% zoom, 25 pt at 50%, regardless of header row height. Below 100%
    /// the dropdown keeps its screen width. This is geometry, not font padding.
    pub fn filter_button_space(&self, c: CellRef) -> f32 {
        if self.has_filter_button(c) { (12.5 * 96.0 / 72.0) / (self.zoom as f32 / 100.0).clamp(0.1, 1.0) } else { 0.0 }
    }

    pub fn col_width(&self, col: u32) -> f32 {
        match self.cols.get(&col) {
            Some(i) if i.hidden => 0.0,
            Some(LineInfo { size: Some(w), .. }) => *w,
            _ => self.default_col_width,
        }
    }
    pub fn row_height(&self, row: u32) -> f32 {
        if self.filter_hidden.contains(row) {
            return 0.0;
        }
        match self.rows.get(&row) {
            Some(i) if i.hidden => 0.0,
            Some(LineInfo { size: Some(h), .. }) => *h,
            _ => self.default_row_height,
        }
    }
    pub fn is_row_hidden(&self, row: u32) -> bool {
        self.filter_hidden.contains(row) || self.rows.get(&row).is_some_and(|r| r.hidden)
    }
    /// The rows an applied filter covers: a sheet AutoFilter's body (its header row excluded) and
    /// each filtered table's data rows (its header and totals rows excluded). A row a filter hides
    /// lies inside one of these, so a hidden row outside all of them is left over from a structural
    /// edit — deleting rows can move a filtered row onto a table's totals row — and must not be
    /// written as a filtered row: the reader would keep it as a hand-hidden row and the file would
    /// not reopen identical (the command-sequence fuzzer's "rows differ after reload").
    pub fn filter_row_ranges(&self) -> Vec<(u32, u32)> {
        let mut out = Vec::new();
        if let Some(af) = &self.autofilter
            && !af.criteria.is_empty()
        {
            let first = af.range.start.row.saturating_add(1);
            if first <= af.range.end.row {
                out.push((first, af.range.end.row));
            }
        }
        for t in &self.tables {
            if !t.filter.is_empty()
                && let Some(d) = t.data_range()
                && d.start.row <= d.end.row
            {
                out.push((d.start.row, d.end.row));
            }
            // A table's totals row is never filtered, whatever the sheet AutoFilter's range says:
            // when a table's filter is the sheet's, the two ranges overlap and the AutoFilter's
            // covers the totals row.
            if t.totals_row && t.range.end.row > t.range.start.row {
                drop_row(&mut out, t.range.end.row);
            }
        }
        out
    }

    /// Whether `row` is hidden by an applied filter: a hidden row below the header of the
    /// sheet AutoFilter while it has criteria, or a hidden data row of a filtered table.
    /// Other hidden rows were hidden by hand.
    pub fn is_row_filtered(&self, row: u32) -> bool {
        if self.filter_hidden.contains(row) {
            return true;
        }
        if !self.is_row_hidden(row) {
            return false;
        }
        // A table filter still writes its hidden rows as line info; the sheet AutoFilter's are
        // the bitmap above.
        self.tables.iter().any(|t| !t.filter.is_empty() && t.data_range().is_some_and(|r| row >= r.start.row && row <= r.end.row))
    }
    pub fn is_col_hidden(&self, col: u32) -> bool {
        self.cols.get(&col).is_some_and(|r| r.hidden)
    }
    /// Y offset (points) of the top of `row`.
    pub fn row_top(&self, row: u32) -> f64 {
        let default = self.default_row_height as f64;
        let mut y = row as f64 * default;
        for (_, info) in self.rows.range(..row) {
            let h = if info.hidden { 0.0 } else { info.size.unwrap_or(self.default_row_height) };
            y += h as f64 - default;
        }
        // Filter-hidden rows keep no line info, so they are not in the map: take their height off
        // in one step instead of walking them (a million-row filter would walk a million rows).
        y - self.filter_hidden.count_before(row) as f64 * default
    }
    pub fn col_left(&self, col: u32) -> f64 {
        let mut x = col as f64 * self.default_col_width as f64;
        for (_, info) in self.cols.range(..col) {
            let w = if info.hidden { 0.0 } else { info.size.unwrap_or(self.default_col_width) };
            x += w as f64 - self.default_col_width as f64;
        }
        x
    }
    /// Row containing y (points from the top), clamped.
    pub fn row_at(&self, y: f64) -> u32 {
        if self.filter_hidden.is_empty() {
            return line_at(y, self.default_row_height as f64, &self.rows, cella_core::MAX_ROWS);
        }
        // Filter-hidden rows take no space, so the uniform-line break is wrong: the answer is the
        // last row whose top is at or above y, found on row_top (monotone in row).
        let (mut lo, mut hi) = (0u32, cella_core::MAX_ROWS - 1);
        while lo < hi {
            let mid = lo + (hi - lo).div_ceil(2);
            if self.row_top(mid) <= y {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        lo
    }
    pub fn col_at(&self, x: f64) -> u32 {
        line_at(x, self.default_col_width as f64, &self.cols, cella_core::MAX_COLS)
    }

    /// The merged range containing `c`, if any.
    pub fn merge_at(&self, c: CellRef) -> Option<RangeRef> {
        self.merges.iter().find(|m| m.contains(c)).copied()
    }
    pub fn table_at(&self, c: CellRef) -> Option<&Table> {
        self.tables.iter().find(|t| t.range.contains(c))
    }
    pub fn used_range(&self) -> Option<RangeRef> {
        let mut r = self.cells.used_range();
        for sr in self.spill_ranges.values() {
            r = Some(r.map_or(*sr, |x| x.union(sr)));
        }
        // A formatted blank is a used cell as far as a save, `Ctrl+End` and every range command is
        // concerned — that is what a stored styled blank already made it, and a band replaces those.
        for b in &self.style_bands {
            r = Some(r.map_or(b.range, |x| x.union(&b.range)));
        }
        r
    }
    pub fn is_protected(&self) -> bool {
        self.protection.is_some()
    }
}

/// Prefix sums over the custom-sized lines of an axis: O(log n) position ↔ line lookups even
/// when every row has an explicit height (common in imported files).
#[derive(Clone, Debug, Default)]
pub struct LineIndex {
    default: f64,
    max: u32,
    /// (line, start position of that line, its size), sorted by line. A row a filter hides is
    /// not here: it lives in `hidden`.
    lines: Vec<(u32, f64, f64)>,
    /// Rows a filter hides: they take no space, and a million of them cost a bitmap, not an
    /// entry each (the grid rebuilds this index per edit, not per frame).
    hidden: FilterHidden,
}

impl LineIndex {
    pub fn new(custom: &LineMap, default: f32, max: u32) -> LineIndex {
        LineIndex::with_hidden(custom, &FilterHidden::default(), default, max)
    }
    /// An index over `custom` that also closes the rows a filter hides: they have no line info
    /// to count, so the bitmap answers for them.
    pub fn with_hidden(custom: &LineMap, hidden: &FilterHidden, default: f32, max: u32) -> LineIndex {
        let default = default as f64;
        let mut lines = Vec::with_capacity(custom.len());
        let mut pos = 0.0;
        let mut prev = 0u32;
        for (line, info) in custom.iter() {
            pos += (line - prev) as f64 * default;
            let size = if info.hidden { 0.0 } else { info.size.map_or(default, |s| s as f64) };
            lines.push((line, pos, size));
            pos += size;
            prev = line + 1;
        }
        LineIndex { default, max, lines, hidden: hidden.clone() }
    }
    /// Start position of `line`.
    pub fn start(&self, line: u32) -> f64 {
        if self.hidden.is_empty() {
            return self.start_of_custom(line);
        }
        let mut y = line as f64 * self.default;
        for &(_, _, size) in self.lines.iter().take_while(|e| e.0 < line) {
            y += size - self.default;
        }
        y - self.hidden.count_before(line) as f64 * self.default
    }
    fn start_of_custom(&self, line: u32) -> f64 {
        match self.lines.binary_search_by(|e| e.0.cmp(&line)) {
            Ok(i) => self.lines.get(i).map_or(0.0, |e| e.1),
            Err(0) => line as f64 * self.default,
            Err(i) => match self.lines.get(i - 1) {
                Some(&(l, p, s)) => p + s + (line - l - 1) as f64 * self.default,
                None => line as f64 * self.default,
            },
        }
    }
    /// The line containing `pos`.
    pub fn at(&self, pos: f64) -> u32 {
        if pos <= 0.0 {
            return 0;
        }
        if !self.hidden.is_empty() {
            // Filter-hidden lines take no space, so positions are not uniform: the answer is the
            // last line whose start is at or above `pos`, found on the (monotone) start.
            let (mut lo, mut hi) = (0u32, self.max - 1);
            while lo < hi {
                let mid = lo + (hi - lo).div_ceil(2);
                if self.start(mid) <= pos {
                    lo = mid;
                } else {
                    hi = mid - 1;
                }
            }
            return lo;
        }
        // Last custom line starting at or before pos.
        let i = self.lines.partition_point(|e| e.1 <= pos);
        let (base_line, base_pos) = match i.checked_sub(1).and_then(|k| self.lines.get(k)) {
            Some(&(l, p, s)) => {
                if pos < p + s {
                    return l.min(self.max - 1);
                }
                (l + 1, p + s)
            }
            None => (0, 0.0),
        };
        if self.default <= 0.0 {
            return base_line.min(self.max - 1);
        }
        let k = ((pos - base_pos) / self.default).floor();
        let r = base_line as f64 + k;
        if r >= self.max as f64 { self.max - 1 } else { r as u32 }
    }
}

/// Inverse of the cumulative size along an axis with sparse custom sizes.
fn line_at(pos: f64, default: f64, custom: &LineMap, max: u32) -> u32 {
    if pos <= 0.0 {
        return 0;
    }
    let mut start_pos = 0.0; // position of line `idx`
    let mut idx: u32 = 0;
    for (line, info) in custom.iter() {
        // Lines idx..line have default size.
        let span = (line - idx) as f64 * default;
        if pos < start_pos + span {
            let k = ((pos - start_pos) / default).floor() as u32;
            return (idx + k).min(max - 1);
        }
        start_pos += span;
        let size = if info.hidden { 0.0 } else { info.size.map_or(default, |s| s as f64) };
        if pos < start_pos + size {
            return line.min(max - 1);
        }
        start_pos += size;
        idx = line + 1;
    }
    if default <= 0.0 {
        return idx.min(max - 1);
    }
    let k = ((pos - start_pos) / default).floor();
    let r = idx as f64 + k;
    if r >= max as f64 { max - 1 } else { r as u32 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cell::Formula;

    /// Lays `values` down one column from `anchor` as a spill, the way calc does: one array for the
    /// anchor and the area it covers.
    fn lay_spill(s: &mut Sheet, anchor: CellRef, values: &[Value]) {
        let rows = values.len() as u32;
        let array = cella_core::Array::new(values.len(), 1, values.to_vec()).expect("an array");
        let end = CellRef::new(anchor.row.saturating_add(rows).saturating_sub(1), anchor.col);
        s.spill_ranges.insert(anchor, RangeRef::new(anchor, end));
        s.spill_values.insert(anchor, Arc::new(array));
    }

    /// The grid places rows through LineIndex, not row_top: after a filter hides rows it must
    /// close them too, or a filtered sheet draws blank (the visible row sits a thousand points
    /// below the header, where the old line-info entries used to put it).
    #[test]
    fn line_index_closes_filter_hidden_rows() {
        let mut s = Sheet::new("S");
        s.rows.insert(3, LineInfo { size: Some(30.0), ..Default::default() });
        s.filter_hidden = FilterHidden::build([1u32, 2, 5], BTreeMap::new());
        let idx = LineIndex::with_hidden(&s.rows, &s.filter_hidden, s.default_row_height, cella_core::MAX_ROWS);
        for row in [0u32, 1, 2, 3, 4, 5, 6, 10, 1000] {
            assert!((idx.start(row) - s.row_top(row)).abs() < 1e-6, "start({row}) = {}, row_top = {}", idx.start(row), s.row_top(row));
        }
        assert_eq!(idx.at(idx.start(4)), 4);
        assert_eq!(idx.at(idx.start(1000) + 1.0), 1000);
        // Without a filter the index is the plain line map.
        let plain = LineIndex::new(&s.rows, s.default_row_height, cella_core::MAX_ROWS);
        assert_eq!(plain.start(4), 4.0 * s.default_row_height as f64 + 10.0);
    }

    /// A chart sheet is one chart and no cells, and older JSON (which has no kind) is a worksheet.
    /// A band answers for the cells no stored cell holds — behind the cell's own style, in front of
    /// the line styles — and it makes the sheet "used" where it covers (`gaps` §32, slice 1 of
    /// `plan/STYLE-BANDS.md`).
    #[test]
    fn a_style_band_answers_where_no_cell_is_stored() {
        let mut sh = Sheet::new("S");
        let band = StyleId(7);
        sh.style_bands.push(StyleBand { range: RangeRef::parse("B2:D9").unwrap(), style: band });
        assert_eq!(sh.style_id(CellRef::parse("C5").unwrap()), band, "a blank inside the band");
        assert_eq!(sh.style_id(CellRef::parse("A1").unwrap()), StyleId::DEFAULT, "outside it, nothing");
        // A stored cell beats every band — what "clear this cell" stores, and what a value written
        // before the band was made already holds.
        sh.set_value(CellRef::parse("C5").unwrap(), Value::Number(1.0));
        assert_eq!(sh.style_id(CellRef::parse("C5").unwrap()), band, "typing into a formatted blank keeps it");
        sh.set_style(CellRef::parse("C5").unwrap(), StyleId::DEFAULT);
        assert_eq!(sh.style_id(CellRef::parse("C5").unwrap()), StyleId::DEFAULT, "a cleared cell says not-the-band");
        // A line style is behind the band; a second band over the first wins.
        sh.rows.entry(1).or_default().style = Some(StyleId(9));
        assert_eq!(sh.style_id(CellRef::new(1, 2)), band, "the band is in front of the row style");
        assert_eq!(sh.style_id(CellRef::new(1, 0)), StyleId(9), "and behind it outside the band");
        sh.style_bands.push(StyleBand { range: RangeRef::parse("D5:D9").unwrap(), style: StyleId(5) });
        assert_eq!(sh.style_id(CellRef::new(5, 3)), StyleId(5), "the newest band wins over the older one");
        assert_eq!(sh.style_id(CellRef::new(4, 2)), StyleId::DEFAULT, "the cleared cell still beats both");
        // Used range: the band is a used area on its own.
        let bare = Sheet::new("T");
        assert_eq!(bare.used_range(), None);
        assert_eq!(
            Sheet { style_bands: vec![StyleBand { range: RangeRef::parse("B2:D9").unwrap(), style: band }], ..Sheet::new("U") }.used_range(),
            Some(RangeRef::parse("B2:D9").unwrap())
        );
    }

    /// Clear Contents keeps a format that no cell holds and drops the cell that only repeated
    /// one: a plain sheet keeps no cell at all, which is what makes a whole-sheet Delete cheap
    /// (`Sheet::clear_contents_keeping_formats`).
    #[test]
    fn a_clear_keeps_only_the_styles_a_blank_does_not_already_answer() {
        let mut sh = Sheet::new("S");
        sh.set_value(CellRef::parse("A1").unwrap(), Value::Number(1.0));
        let bold = StyleId(7);
        sh.cells.set(CellRef::parse("B1").unwrap(), Cell { value: Value::Text("x".into()), style: bold, ..Cell::default() });
        assert_eq!(sh.clear_contents_keeping_formats(), 1, "only the styled cell stays");
        assert!(sh.cells.get(CellRef::parse("A1").unwrap()).is_none(), "a plain cell is not kept");
        let kept = sh.cells.get(CellRef::parse("B1").unwrap()).expect("the styled cell stays as a blank");
        assert!(kept.value.is_empty() && kept.formula.is_none());
        assert_eq!(kept.style, bold);
        assert_eq!(sh.style_id(CellRef::parse("B1").unwrap()), bold);
    }

    /// Every cell of a banded block that holds only a value is dropped, because the band still
    /// answers for the blank left behind; a cell that opts out of its row style is kept.
    #[test]
    fn a_clear_leaves_a_band_formatted_blank_unstored() {
        let band = StyleId(3);
        let mut sh = Sheet::new("S");
        sh.style_bands.push(StyleBand { range: RangeRef::parse("B2:D9").unwrap(), style: band });
        for row in 1..4 {
            for col in 1..4 {
                sh.set_value(CellRef::new(row, col), Value::Number(f64::from(row * 10 + col)));
            }
        }
        sh.rows.entry(20).or_default().style = Some(StyleId(9));
        sh.set_value(CellRef::new(20, 0), Value::Number(5.0));
        assert_eq!(sh.clear_contents_keeping_formats(), 0, "the band and the row style cover every cell");
        assert!(sh.cells.is_empty());
        assert_eq!(sh.style_id(CellRef::new(1, 1)), band, "the band still formats the blank");
        assert_eq!(sh.style_id(CellRef::new(20, 0)), StyleId(9), "and so does the row style");
    }
    #[test]
    fn chart_sheets_hold_one_chart_and_no_cells() {
        let chart = Chart { id: 7, kind: crate::features::ChartKind::ColumnClustered, title: Some("Sales".into()), ..Chart::default() };
        let s = Sheet::chart_sheet("Chart1", chart.clone());
        assert!(s.is_chart_sheet());
        assert_eq!(s.chart_sheet_chart().map(|c| c.id), Some(7));
        assert!(s.cells.is_empty(), "a chart sheet must not carry cells");
        assert!(!s.show_gridlines && !s.show_headings, "a chart sheet has no grid");
        // A write to a chart sheet's cells is refused rather than stored somewhere invisible and
        // lost on save.
        let mut s = s;
        s.set_value(CellRef::new(0, 0), cella_core::Value::Number(1.0));
        s.set_style(CellRef::new(0, 0), StyleId::DEFAULT);
        let mut row = vec![(0u32, Cell::default())];
        s.set_row_cells(0, &mut row);
        assert!(s.cells.is_empty(), "a chart sheet cannot store cells");
        // A worksheet is the default and has no chart sheet chart.
        let w = Sheet::new("Sheet1");
        assert!(!w.is_chart_sheet());
        assert!(w.chart_sheet_chart().is_none());
        // JSON keeps the kind, and a file written before the field existed is a worksheet.
        let json = serde_json::to_value(&s).expect("serialize");
        assert_eq!(json.get("kind").and_then(|k| k.as_str()), Some("chartSheet"));
        let back: Sheet = serde_json::from_value(json.clone()).expect("deserialize");
        assert!(back.is_chart_sheet());
        assert_eq!(back.charts, s.charts);
        let mut older = json;
        older.as_object_mut().expect("an object").remove("kind");
        let older: Sheet = serde_json::from_value(older).expect("older JSON");
        assert!(!older.is_chart_sheet());
        assert_eq!(older.kind, SheetKind::Worksheet);
        assert_eq!(SheetKind::parse("chartSheet"), Some(SheetKind::ChartSheet));
        assert_eq!(SheetKind::ChartSheet.as_str(), "chartSheet");
    }

    #[test]
    fn line_index_matches_linear() {
        let mut s = Sheet::new("S");
        for r in (0..5000).step_by(3) {
            s.rows.insert(r, LineInfo { size: Some(10.0 + (r % 7) as f32), hidden: r % 11 == 0, ..Default::default() });
        }
        let idx = LineIndex::new(&s.rows, s.default_row_height, cella_core::MAX_ROWS);
        for r in [0u32, 1, 2, 3, 4, 100, 999, 4998, 5000, 6000] {
            assert!((idx.start(r) - s.row_top(r)).abs() < 1e-6, "start {r}");
        }
        for y in [0.0, 5.0, 33.3, 1000.0, 47_000.0, 90_000.0] {
            assert_eq!(idx.at(y), s.row_at(y), "at {y}");
        }
    }

    /// After a row insert the metadata lives on shifted logical lines; the prefix index and the
    /// linear scans must speak the same logical lines as the entries.
    #[test]
    fn line_index_and_geometry_follow_a_shifted_line_map() {
        let mut s = Sheet::new("S");
        for r in (0..300).step_by(4) {
            s.rows.insert(r, LineInfo { size: Some(10.0 + (r % 7) as f32), hidden: r % 13 == 0, ..Default::default() });
        }
        let moved = s.rows.get(&52).copied().unwrap();
        s.rows.insert_lines(50, 7);
        assert_eq!(s.rows.get(&53), None, "the inserted rows are empty");
        assert_eq!(s.rows.get(&59), Some(&moved), "row 52 moved to 59");
        assert_eq!(s.rows.get(&52), None);
        let idx = LineIndex::new(&s.rows, s.default_row_height, cella_core::MAX_ROWS);
        for r in [0u32, 1, 49, 50, 56, 57, 60, 299, 310, 400] {
            assert!((idx.start(r) - s.row_top(r)).abs() < 1e-6, "start {r}");
        }
        for y in [0.0, 5.0, 990.0, 1000.0, 1050.0, 5000.0, 9000.0] {
            assert_eq!(idx.at(y), s.row_at(y), "at {y}");
        }
        s.rows.delete_lines(50, 7);
        assert_eq!(s.rows.get(&52), Some(&moved), "row 52 is back");
        assert!((LineIndex::new(&s.rows, s.default_row_height, cella_core::MAX_ROWS).start(52) - s.row_top(52)).abs() < 1e-6);
    }

    /// Reference implementation: one `value_ref` call per row, exactly the loop
    /// `last_contiguous_nonempty` replaces (from `grid.rs`'s fill-handle double-click).
    fn last_contiguous_nonempty_naive(s: &Sheet, col: u32, from_row: u32, cap: u32) -> u32 {
        let mut row = from_row;
        while row <= cap && s.value_ref(CellRef::new(row, col)).is_some_and(|v| !v.is_empty()) {
            row += 1;
        }
        row.saturating_sub(1).max(from_row.saturating_sub(1))
    }

    /// Deterministic xorshift32 so failures reproduce without pulling in a `rand` dependency
    /// just for this test.
    struct Xorshift32(u32);
    impl Xorshift32 {
        fn next(&mut self) -> u32 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 17;
            self.0 ^= self.0 << 5;
            self.0
        }
        fn below(&mut self, n: u32) -> u32 {
            self.next() % n.max(1)
        }
    }

    /// `value` and `value_ref` read a cell's own value or the value spilled under it exactly as
    /// rebuilding the cell (and inspecting its formula) did — the store's value-only path has to
    /// keep both of those apart from a stored empty value and a formula whose result is empty.
    #[test]
    fn value_matches_the_rebuilt_cell_and_the_spill() {
        let mut s = Sheet::new("S");
        s.set_value(CellRef::new(0, 0), Value::Number(1.0));
        s.set_value(CellRef::new(1, 0), Value::Text(Arc::from("t")));
        s.set_value(CellRef::new(2, 0), Value::Error(cella_core::CellError::Div0));
        // A formatted spill child: stored with a style only, so the spill value shows through.
        s.set_cell(CellRef::new(3, 0), Cell { style: StyleId(1), ..Default::default() });
        // A formula whose cached value is empty: its own answer wins over the spill under it.
        s.set_cell(CellRef::new(5, 0), Cell { formula: Some(Arc::new(Formula::new("\"\""))), ..Default::default() });
        // One array anchored on row 2 covers rows 2 to 5: row 3 (a styled cell) and row 4 (nothing
        // stored at all) show its values, and row 5's own formula answer still wins.
        lay_spill(&mut s, CellRef::new(2, 0), &[Value::Number(0.0), Value::Number(9.0), Value::Number(4.0), Value::Number(7.0)]);
        let wanted: [(Value, Option<Value>); 6] = [
            (Value::Number(1.0), Some(Value::Number(1.0))),
            (Value::Text(Arc::from("t")), Some(Value::Text(Arc::from("t")))),
            (Value::Error(cella_core::CellError::Div0), Some(Value::Error(cella_core::CellError::Div0))),
            (Value::Number(9.0), Some(Value::Number(9.0))),
            (Value::Number(4.0), Some(Value::Number(4.0))),
            (Value::Empty, Some(Value::Empty)),
        ];
        for (row, (own, value_ref)) in wanted.iter().enumerate() {
            let at = CellRef::new(row as u32, 0);
            assert_eq!(s.value(at), *own, "{at:?}");
            assert_eq!(s.value_ref(at), *value_ref, "{at:?}");
        }
    }

    #[test]
    fn last_contiguous_nonempty_matches_naive() {
        let mut rng = Xorshift32(0x9e3779b9);
        for trial in 0..300u32 {
            let mut s = Sheet::new("S");
            let rows = rng.below(400);
            // A mix of directly-stored values, formulas (value empty but formula present),
            // spill-only cells, blank-but-stored cells, and gaps, like a real sheet. One span covers
            // the whole column first, so every row below has a spilled value to fall through to.
            if rows > 0 {
                let values: Vec<Value> = (0..rows).map(|r| Value::Number(r as f64)).collect();
                lay_spill(&mut s, CellRef::new(0, 0), &values);
            }
            for r in 0..rows {
                match rng.below(5) {
                    0 => s.set_value(CellRef::new(r, 0), Value::Number(r as f64)),
                    1 => s.set_cell(CellRef::new(r, 0), Cell { formula: Some(Arc::new(Formula::new("1"))), ..Default::default() }),
                    2 => {}
                    3 => {
                        // Stored but blank: does not count (matches `has_value`/`value_ref`).
                        s.set_value(CellRef::new(r, 0), Value::Text("".into()));
                    }
                    4 if rng.below(2) == 0 => {
                        // A style-only stored cell over a spill value: `value_ref` falls through
                        // to the spill value, so the row counts.
                        s.set_cell(CellRef::new(r, 0), Cell { style: StyleId(1), ..Default::default() });
                    }
                    _ => {} // gap
                }
            }
            for _ in 0..5 {
                let from_row = rng.below(420);
                let cap = from_row.saturating_add(rng.below(450));
                let got = s.last_contiguous_nonempty(0, from_row, cap);
                let want = last_contiguous_nonempty_naive(&s, 0, from_row, cap);
                assert_eq!(got, want, "trial {trial}: col 0, from_row {from_row}, cap {cap}, rows up to {rows}");
            }
        }
    }

    #[test]
    fn last_contiguous_nonempty_dense_run() {
        let mut s = Sheet::new("S");
        for r in 0..2000u32 {
            s.set_value(CellRef::new(r, 2), Value::Number(r as f64));
        }
        assert_eq!(s.last_contiguous_nonempty(2, 0, 1_999), 1999);
        assert_eq!(s.last_contiguous_nonempty(2, 0, 1_000), 1000); // capped
        assert_eq!(s.last_contiguous_nonempty(2, 500, 1_999), 1999);
        assert_eq!(s.last_contiguous_nonempty(2, 2000, 3000), 1999); // nothing at from_row
        assert_eq!(s.last_contiguous_nonempty(2, 2001, 3000), 2000); // from_row > cap: from_row - 1
    }

    #[test]
    fn last_contiguous_nonempty_formula_with_empty_value_ends_the_run() {
        let mut s = Sheet::new("S");
        s.set_value(CellRef::new(0, 1), Value::Number(1.0));
        s.set_value(CellRef::new(1, 1), Value::Number(2.0));
        // row 2: a formula (e.g. `=""`) whose cached value is empty. It does not count, same as
        // `value_ref(...).is_some_and(|v| !v.is_empty())` says for it, even though it has a
        // formula (unlike `CellStore::has`, used for Ctrl+arrow navigation, which counts it).
        s.set_cell(CellRef::new(2, 1), Cell { formula: Some(Arc::new(Formula::new("\"\""))), ..Default::default() });
        s.set_value(CellRef::new(3, 1), Value::Number(4.0)); // would extend the run if row 2 didn't stop it
        assert_eq!(s.last_contiguous_nonempty(1, 0, 100), 1);
        assert_eq!(s.last_contiguous_nonempty(1, 2, 100), 1); // from_row itself is the stop
    }

    #[test]
    fn last_contiguous_nonempty_spill_extends_a_style_only_stored_row() {
        let mut s = Sheet::new("S");
        s.set_value(CellRef::new(0, 1), Value::Number(1.0));
        // row 1: a formatted spill child: stored with a style only, value from `spill`.
        lay_spill(&mut s, CellRef::new(0, 1), &[Value::Number(1.0), Value::Number(2.0)]);
        s.set_cell(CellRef::new(1, 1), Cell { style: StyleId(1), ..Default::default() });
        s.set_value(CellRef::new(2, 1), Value::Number(3.0));
        assert_eq!(s.last_contiguous_nonempty(1, 0, 100), 2);
        assert_eq!(s.last_contiguous_nonempty(1, 1, 100), 2);
    }

    #[test]
    fn last_contiguous_nonempty_spill_extends_an_unstored_row() {
        let mut s = Sheet::new("S");
        s.set_value(CellRef::new(0, 1), Value::Number(1.0));
        // row 1: nothing stored, but a spill value from an array formula anchored elsewhere.
        lay_spill(&mut s, CellRef::new(0, 1), &[Value::Number(1.0), Value::Number(2.0)]);
        s.set_value(CellRef::new(2, 1), Value::Number(3.0));
        // row 3: a genuine gap (nothing stored, no spill).
        assert_eq!(s.last_contiguous_nonempty(1, 0, 100), 2);
        assert_eq!(s.last_contiguous_nonempty(1, 3, 100), 2); // from_row itself is the gap
    }

    #[test]
    fn geometry() {
        let mut s = Sheet::new("S");
        assert_eq!(s.row_top(3), 60.0);
        s.rows.insert(1, LineInfo { size: Some(40.0), ..Default::default() });
        s.rows.insert(2, LineInfo { hidden: true, ..Default::default() });
        assert_eq!(s.row_top(1), 20.0);
        assert_eq!(s.row_top(2), 60.0);
        assert_eq!(s.row_top(3), 60.0);
        assert_eq!(s.row_top(4), 80.0);
        assert_eq!(s.row_at(10.0), 0);
        assert_eq!(s.row_at(30.0), 1);
        assert_eq!(s.row_at(59.0), 1);
        assert_eq!(s.row_at(61.0), 3);
        assert_eq!(s.row_at(85.0), 4);
        assert_eq!(s.col_at(1e12), cella_core::MAX_COLS - 1);
        assert_eq!(s.col_at(-5.0), 0);
        assert_eq!(s.col_left(2), 128.0);
    }
}

// CellRef is a struct, so encode the sparse map as entries for JSON as well as other formats.
mod picture_map {
    use super::*;
    use serde::{Deserializer, Serializer};
    pub fn serialize<S: Serializer>(map: &BTreeMap<CellRef, Arc<CellPicture>>, serializer: S) -> Result<S::Ok, S::Error> {
        map.iter().collect::<Vec<_>>().serialize(serializer)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<BTreeMap<CellRef, Arc<CellPicture>>, D::Error> {
        Ok(Vec::<(CellRef, Arc<CellPicture>)>::deserialize(deserializer)?.into_iter().collect())
    }
}
