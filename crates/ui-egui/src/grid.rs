//! The worksheet grid: virtualised painting of only the visible cells, frozen panes,
//! headers, selection, fill handle, column/row resizing, text overflow, borders, conditional
//! formats, tables, comments, filters, sparklines, floating charts/pictures/shapes and the
//! in-cell editor.

use std::sync::Arc;

use cella_engine::cf::{CfCache, CfLook};
use cella_engine::core::{CellRef, MAX_COLS, MAX_ROWS, RangeRef, Value, col_to_letters};
use cella_engine::model::{BorderLine, BorderStyle, Color, HAlign, LineIndex, PatternType, Sheet, Style, Underline, VAlign, Workbook};
use egui::{Align2, Color32, CursorIcon, FontId, Painter, Pos2, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use serde_json::json;

use crate::SheetApp;
use crate::editor::{EditState, REF_COLORS};
use crate::icons::{self, Icon};
use crate::theme::{self, Tokens};

pub(crate) mod filter_menu;

pub const COL_HEADER_H: f32 = 21.0;
/// Sheet units are 96-dpi pixels (as in XLSX), drawn one for one on screen, so a default 20 px row
/// is 20 pt tall and 11 pt text sits in it exactly as it does in Excel at 100%. (This used to be
/// 0.8, which made the grid 20% denser than Excel while the text stayed 11 pt: the glyphs filled
/// the row and every cell looked cramped.)
pub const DISPLAY_SCALE: f32 = 1.0;

/// The zoom percentages a Ctrl+wheel notch steps between: four per doubling (about 20% apart),
/// so 25, 50, 100, 200 and 400 are on it. Excel steps 15 points a notch instead; the status bar's
/// Zoom In / Zoom Out buttons keep their 10% steps.
pub const WHEEL_ZOOM_LADDER: [u16; 22] = [10, 12, 15, 18, 21, 25, 30, 35, 42, 50, 60, 70, 85, 100, 120, 140, 170, 200, 240, 280, 340, 400];

/// Seconds without Ctrl+wheel input after which part of a notch turned so far is forgotten.
const WHEEL_ZOOM_IDLE: f64 = 0.75;

/// The zoom one Ctrl+wheel notch goes to from `zoom`: the next step on [`WHEEL_ZOOM_LADDER`] in
/// that direction, skipping a step less than 5% away (121% out goes to 100%, not 120%), but never
/// 100% or the 10% / 400% limits (99% or 101% towards 100% goes to 100%).
pub fn wheel_zoom_step(zoom: u16, zoom_in: bool) -> u16 {
    let zoom = zoom.clamp(10, 400);
    let z = u32::from(zoom);
    let far = |l: u32| if zoom_in { l * 100 >= z * 105 } else { l * 105 <= z * 100 };
    let mut ahead = WHEEL_ZOOM_LADDER.iter().copied().filter(|&l| if zoom_in { l > zoom } else { l < zoom }).collect::<Vec<_>>();
    if !zoom_in {
        ahead.reverse();
    }
    let limit = ahead.last().copied().unwrap_or(zoom);
    ahead.into_iter().find(|&l| l == 100 || far(u32::from(l))).unwrap_or(limit)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Drag {
    #[default]
    None,
    Select,
    Rows(u32),
    Cols(u32),
    /// Reordering one contiguous whole-column selection by its header.
    MoveCols {
        source: RangeRef,
        before: Option<u32>,
    },
    ResizeCol {
        col: u32,
        start: f32,
        orig: f32,
    },
    ResizeRow {
        row: u32,
        start: f32,
        orig: f32,
    },
    /// Dragging the fill handle; `menu` when the right button drags it (the fill menu opens on release).
    Fill {
        target: Option<RangeRef>,
        menu: bool,
    },
    /// Dragging a freeze handle: `cols` for the column bar, `to` the line count it would freeze.
    Freeze {
        cols: bool,
        to: Option<u32>,
    },
    /// Moving the selection by its border (cut & paste).
    Move {
        grab: CellRef,
        to: Option<CellRef>,
    },
    /// Moving or resizing a floating object (chart, picture, shape, slicer). `orig` is the frame
    /// when the drag began, `handle` the edge grabbed (`None` moves the whole object), and `steps`
    /// the drag's own undo entries so far (`0`: the first move is about to be recorded).
    Object(ObjectDrag),
    /// Dragging one end of a timeline's selected date range, or sliding the range itself.
    Timeline(crate::slicer_view::TimelineDrag),
}

/// A drag of a floating object in progress.
#[derive(Clone, Debug, PartialEq)]
pub struct ObjectDrag {
    pub kind: &'static str,
    pub id: u32,
    /// Where the pointer pressed, in sheet units (`Geo::mirror_pos` applied).
    pub start: Pos2,
    pub orig: crate::chartview::Frame,
    pub handle: Option<crate::chartview::Handle>,
    /// Undo entries this drag has recorded, so only its first one starts a new entry.
    pub steps: u32,
}

impl ObjectDrag {
    pub fn new(kind: &'static str, id: u32, start: Pos2, orig: crate::chartview::Frame, handle: Option<crate::chartview::Handle>) -> ObjectDrag {
        ObjectDrag { kind, id, start, orig, handle, steps: 0 }
    }
    fn edges(&self) -> crate::chartview::Edges {
        self.handle.map_or(crate::chartview::Edges::MOVE, |h| h.edges())
    }
}

impl Drag {
    /// Whether this drag holds a floating object or a timeline range: both coalesce their moves
    /// into one undo entry and both are cancelled by Esc.
    fn is_object(&self) -> bool {
        matches!(self, Drag::Object(_) | Drag::Timeline(_))
    }
    /// Undo entries this drag has recorded so far.
    fn steps(&self) -> u32 {
        match self {
            Drag::Object(d) => d.steps,
            Drag::Timeline(d) => d.steps,
            _ => 0,
        }
    }
}

/// The one-shot flash that marks what an undo, a redo or a paste just touched: the range and when
/// it started. A flash is O(1) to paint — the visible part of one rectangle, or a marker when the
/// range is bigger than the screen — and it runs for [`FLASH_MS`] and then stops asking for frames.
#[derive(Clone, Debug, PartialEq)]
pub struct Flash {
    pub range: RangeRef,
    pub at: f64,
}

/// The change marker's colour: amber, deliberately not the selection's green — an undo restores the
/// selection to the range it changed, so a green flash would be indistinguishable from a selection.
pub const FLASH_COLOR: Color32 = Color32::from_rgb(255, 168, 38);

/// How long the change marker stays: a fifth of a second is enough to catch the eye, short enough
/// that it is gone before it can be mistaken for a selection.
pub const FLASH_MS: f64 = 140.0;

/// What the flash draws: the range's own outline when it fits on screen, a small marker at its
/// top-left corner when it does not. A million-row range cannot be outlined — its edges are off
/// screen and a full-screen tint says nothing — so the marker is what the eye gets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlashKind {
    Range,
    Marker,
}

/// Whether the changed area fits in `viewport` (with a margin, so an area as big as the screen is a
/// marker rather than a border that reads as the window frame). `rect` is the area's on-screen
/// rectangle, already measured by the caller from the live geometry.
pub fn flash_kind(rect: Rect, viewport: Rect) -> FlashKind {
    if rect.width() > viewport.width() * 0.8 || rect.height() > viewport.height() * 0.8 { FlashKind::Marker } else { FlashKind::Range }
}

/// The floating fill-options button after a drag fill (WPS and Excel both put one at the
/// filled range's corner): the source and dragged range, the mode the fill applied, and
/// the document revision it was shown for — a later edit spends it.
#[derive(Clone, Copy)]
pub struct FillOptions {
    pub src: RangeRef,
    pub target: RangeRef,
    pub mode: &'static str,
    pub doc: u64,
    pub revision: u64,
}

#[derive(Default)]
pub struct GridState {
    pub drag: Drag,
    /// The sheets the tab strip has selected besides the active one: Ctrl+click adds or removes a
    /// tab, Shift+click takes the run from the active sheet. Batch commands send it as `sheets`.
    pub sheet_group: Vec<usize>,
    /// `now_ms()` when the current drag began: the previews (fit handle target, move target,
    /// column insertion line) fade in over the first 90 ms instead of appearing at full weight.
    pub drag_at: f64,
    /// The last undo/redo/paste's range, marked for [`FLASH_MS`] (see [`Flash`]).
    pub flash: Option<Flash>,
    pub ensure_visible: bool,
    /// With `ensure_visible`: scroll to the moving end of the selection instead of the active cell
    /// (Shift/Ctrl+Shift+arrows keep the active cell on the anchor while the far corner moves).
    pub reveal_moving_end: bool,
    pub last_title: Option<String>,
    pub drag_select: bool,
    pub rect: Option<Rect>,
    pub cells_rect: Option<Rect>,
    /// Column and row of the clicked header cell, and where to open the menu.
    pub filter_menu: Option<(u32, u32, Pos2)>,
    pub context_menu: Option<Pos2>,
    /// The cell the open context menu was opened on: what the menu asks whether a saved SQL query
    /// covers, every frame, so the item cannot go stale between the click and the paint.
    pub menu_cell: Option<CellRef>,
    /// The frame a right-click opened `context_menu` in: that click's own press doesn't close it.
    pub context_menu_frame: u64,
    /// After a right-drag of the fill handle: the source, the dragged range and where to open the menu.
    pub fill_menu: Option<(RangeRef, RangeRef, Pos2)>,
    /// After a drag fill: the fill-options button floating at the filled range's corner.
    pub fill_options: Option<FillOptions>,
    /// The mode the drag fill applied while the fill-options button's menu is open, so a
    /// choice there converts the fill (undo once, fill again) instead of filling twice.
    pub fill_from_button: Option<&'static str>,
    /// The right-clicked chart, picture, shape or slicer: where to open its menu, its kind and id.
    pub object_menu: Option<(Pos2, &'static str, u32)>,
    /// The last click on a cell and when it happened (wall clock), for double-click-to-edit.
    pub last_click: Option<(CellRef, f64)>,
    pub hover_cell: Option<CellRef>,
    pub last_autosave: f64,
    pub last_border: String,
    pub last_fill: String,
    pub last_font_color: String,
    pub trace: Option<serde_json::Value>,
    pub renaming_tab: Option<usize>,
    pub rename_text: String,
    pub list_picker: Option<CellRef>,
    /// Open task pane: comments, watch, selection, formatChart, queries.
    pub pane: Option<String>,
    /// The query the Queries & Connections pane has expanded (by name).
    pub query_selected: Option<String>,
    /// Ink stroke being drawn (sheet points).
    pub ink: Vec<[f32; 2]>,
    /// Page ranges for Page Break Preview, cached per (doc uid, revision, sheet).
    pub pages: Option<((u64, u64, usize), Vec<(RangeRef, u32)>)>,
    /// The PivotTable Fields pane's `pivot.fields` answer, cached per (doc uid, revision, pivot):
    /// it scans the whole source list, far too slow to repeat every frame (#2113).
    pub pivot_fields: Option<((u64, u64, String), serde_json::Value)>,
    /// The grid's line geometry, cached per (doc uid, revision, sheet): a sheet with a custom
    /// height on every row would otherwise rebuild its prefix sums on every frame.
    pub line_geo: Option<LineGeo>,
    pub header_menu: Option<(Pos2, bool)>,
    /// Where the keyboard is in the open context menu (cell or row/column header), if any.
    pub menu_nav: Option<MenuNav>,
    /// The cell menu's open submenu: the index of its group row in the top-level entries
    /// (WPS groups Delete/Insert/Clear/Filter/Sort under submenu rows). `None` when no
    /// submenu is up; hovering a group row or typing its letter opens it.
    pub menu_submenu: Option<usize>,
    /// The keyboard-selected item inside the open submenu, when the keyboard entered it
    /// (ArrowRight/Enter on the group row, or its letter). `None` for a pointer-opened
    /// submenu, whose highlight follows the pointer alone.
    pub menu_submenu_nav: Option<usize>,
    /// Page Layout view pagination, cached per (doc uid, revision, sheet, rows, columns).
    pub paper: Option<crate::paper_view::PaperCache>,
    /// Header or footer being edited in place (Page Layout view).
    pub hf_edit: Option<crate::paper_view::HfEdit>,
    /// A page margin being dragged on a ruler (Page Layout view); committed on release.
    pub ruler_drag: Option<crate::paper_view::RulerDrag>,
    /// Insert › Header & Footer: start editing the first page's header once Page Layout view is up.
    pub hf_start: bool,
    /// Pivot slicer tile scroll offsets, by (document uid, slicer id): the first tile row shown.
    /// The widget elides tiles that do not fit; the wheel over a slicer moves this instead of the sheet.
    pub slicer_scroll: std::collections::HashMap<(u64, u32), usize>,
    /// The date axis of each timeline, by (document uid, timeline id), with the revision it was
    /// computed at: a scan of the report's source, cached until the document changes.
    pub timeline_axes: std::collections::HashMap<(u64, u32), (u64, Option<(f64, f64)>)>,
    /// The tile of the selected pivot slicer that Tab last focused, if any.
    pub slicer_focus: Option<(u32, usize)>,
    /// The grid geometry of the last frame (hit-testing for agents and tests).
    pub geo: Option<Geo>,
    /// The horizontal scrollbar's track in the sheet tab bar (hit-testing for tests).
    pub hscroll: Option<Rect>,
    /// The scrollbar widgets' ids as drawn last frame: the exact widgets whose focus is
    /// stranded when an editor disappears (see `keyboard`).
    pub vscroll_id: Option<egui::Id>,
    pub hscroll_id: Option<egui::Id>,
    /// The grid widget's own response id as drawn last frame: the one focus holder an
    /// opening editor may legitimately take focus from (all others keep theirs).
    pub grid_resp_id: Option<egui::Id>,
    /// Ctrl+wheel zoom in progress (see [`WheelZoom`]).
    pub wheel_zoom: Option<WheelZoom>,
    /// A one-finger touch drag in progress: it pans the sheet instead of selecting.
    pub touch_pan: bool,
    /// `review.checkAccessibility`'s issue count for the status bar, cached per document revision:
    /// the check walks every sheet's cells and objects, far too slow to repeat every frame.
    pub a11y: Option<((u64, u64), usize)>,
    /// The status bar's selection statistics, cached per (document uid, revision, sheet and that
    /// sheet's `Arc` identity) and the selection they were taken for: `display::stats` walks every
    /// selected cell, and a whole column or Ctrl+A on a 1M-row sheet cost 130 ms and 840 ms a
    /// frame. The key carries the selection too — a Sum left over from another selection is a wrong
    /// answer, not a slow one — and the sheet's identity, because a recalculation
    /// (`formulas.calculateNow`, F9) replaces the sheet's cells without bumping the revision, the
    /// same guard `paper_view::cache_key` makes for its page grid.
    pub stats: Option<((u64, u64, usize, usize), cella_engine::Selection, cella_engine::display::Stats)>,
    /// A selection too big to measure in a frame, being measured on a worker thread (see
    /// [`PendingStats`] and `tabs::selection_stats`).
    pub pending_stats: Option<PendingStats>,
    /// Conditional-format statistics and the laid-out charts and sparklines of the sheet being
    /// painted, kept across frames (see [`PaintCache`]).
    pub paint: Option<PaintCache>,
}

/// Selections over this many stored cells are measured off the UI thread: a whole column is a walk
/// over a million cells (57 ms of the first frame), which is felt as a dropped frame.
pub const STATS_SYNC_CELLS: u64 = 50_000;

/// The statistics job for a big selection: which answer it is computing, and the channel it will
/// arrive on. The key carries the document, revision, sheet and selection, so a result that is no
/// longer wanted is simply dropped.
pub struct PendingStats {
    pub key: (u64, u64, usize, usize),
    pub selection: cella_engine::Selection,
    pub rx: std::sync::mpsc::Receiver<cella_engine::display::Stats>,
}

/// The grid's line geometry: prefix sums over custom row heights and column widths, and the
/// outline axes built from the same maps. It changes only with the document (an edit, undo/redo, a
/// sheet switch), so [`GridState::line_geo_for`] keeps it for as long as the document revision and
/// sheet stay the same — a sheet with a custom height on every row would otherwise rebuild it once
/// or twice every frame.
#[derive(Clone)]
pub struct LineGeo {
    /// (document uid, document revision, sheet index).
    key: (u64, u64, usize),
    ri: Arc<LineIndex>,
    ci: Arc<LineIndex>,
    row_outline: Arc<crate::outline::Axis>,
    col_outline: Arc<crate::outline::Axis>,
}

impl LineGeo {
    /// The line geometry of `sh`, built from its row and column maps.
    fn of(sh: &Sheet) -> LineGeo {
        LineGeo {
            key: (0, 0, 0),
            ri: Arc::new(LineIndex::with_hidden(&sh.rows, &sh.filter_hidden, sh.default_row_height, MAX_ROWS)),
            ci: Arc::new(LineIndex::new(&sh.cols, sh.default_col_width, MAX_COLS)),
            row_outline: Arc::new(crate::outline::Axis::new(&sh.rows)),
            col_outline: Arc::new(crate::outline::Axis::new(&sh.cols)),
        }
    }
    /// The four `Arc`s, in [`Geo::new_with_lines`] order.
    fn into_arcs(self) -> (Arc<LineIndex>, Arc<LineIndex>, Arc<crate::outline::Axis>, Arc<crate::outline::Axis>) {
        (self.ri, self.ci, self.row_outline, self.col_outline)
    }
}

impl GridState {
    /// The line geometry for `key` — (document uid, revision, sheet) — rebuilt from `sh` when the
    /// document changed and reused (cloned `Arc`s) otherwise. The returned value owns its `Arc`s,
    /// so the borrow of `sh` ends with this call.
    pub fn line_geo_for(&mut self, key: (u64, u64, usize), sh: &Sheet) -> LineGeo {
        if let Some(cached) = self.line_geo.as_ref().filter(|g| g.key == key) {
            return cached.clone();
        }
        let g = LineGeo { key, ..LineGeo::of(sh) };
        self.line_geo = Some(g.clone());
        g
    }

    /// The paint cache for `key` — (document uid, revision, sheet) — kept across frames and
    /// rebuilt when the document changed. The caller owns it while the sheet is painted and puts
    /// it back afterwards.
    pub fn paint_cache(&mut self, key: (u64, u64, usize)) -> PaintCache {
        match self.paint.take() {
            Some(cache) if cache.key == key => cache,
            _ => PaintCache::new(key),
        }
    }
}

/// What the sheet is painted from, kept for as long as the document and sheet stay the same:
/// conditional-format statistics and the laid-out drawings of its charts and sparklines.
///
/// Every one of them is far too slow to rebuild each frame. A data bar, colour scale, icon set,
/// top/bottom-N, above-average or duplicate rule scans — and sorts — its whole range for its
/// statistics (up to 2,000,000 cells); a chart is laid out at its anchor size, axis ticks and
/// label measurement included; a sparkline parses and evaluates its source formula. The key
/// changes on every edit (undo and redo included), every sheet switch and every document switch,
/// so a stale picture — the wrong colour scale after an edit — is never shown: the cache is
/// dropped, never patched.
#[derive(Default)]
pub struct PaintCache {
    /// (document uid, document revision, sheet index).
    key: (u64, u64, usize),
    /// Conditional-format statistics, one set per rule of the sheet.
    pub(crate) cf: CfCache,
    /// Charts' drawings by their index in the sheet's list, with the anchor size they were laid
    /// out for (a resize changes the picture even before the document revision does).
    charts: Vec<Option<((u32, u32), cella_chart::Drawing)>>,
    /// Sparklines' paths by their index in the sheet's list, with the cell size they were laid
    /// out for (zoom and column width change the picture too). The index, not the cell, is the
    /// identity: a hand-edited file can carry two sparklines on one cell.
    sparks: Vec<Option<((u32, u32), Vec<cella_chart::Prim>)>>,
}

#[cfg(debug_assertions)]
thread_local! {
    /// Drawings laid out on this thread: a chart at its anchor size, a sparkline's path (tests
    /// count them to see that a repaint without a change lays nothing out). Compiled out of a
    /// release binary, where nothing reads it.
    static LAYOUTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Drawings (charts, sparklines) laid out on this thread since the process started. Tests read
/// it; nothing else does.
#[cfg(debug_assertions)]
pub fn object_layouts() -> usize {
    LAYOUTS.with(|n| n.get())
}

/// Counts one laid-out drawing (see [`object_layouts`]).
fn layout_built() {
    #[cfg(debug_assertions)]
    LAYOUTS.with(|n| n.set(n.get().saturating_add(1)));
}

impl PaintCache {
    fn new(key: (u64, u64, usize)) -> PaintCache {
        PaintCache { key, ..PaintCache::default() }
    }

    /// Whether chart `i` still needs laying out for an anchor of `size` (its width and height as
    /// `f32` bits).
    pub(crate) fn chart_stale(&self, i: usize, size: (u32, u32)) -> bool {
        !matches!(self.charts.get(i), Some(Some((s, _))) if *s == size)
    }

    /// The drawing laid out for chart `i`, if it is up to date.
    pub(crate) fn chart(&self, i: usize) -> Option<&cella_chart::Drawing> {
        self.charts.get(i).and_then(Option::as_ref).map(|(_, d)| d)
    }

    /// The click regions of chart `i` — the ones the layout that painted it produced, so a click
    /// on a bar never lays the chart out again.
    pub(crate) fn chart_hits(&self, i: usize) -> Option<&[cella_chart::HitRegion]> {
        self.chart(i).map(|d| d.hits.as_slice())
    }

    /// Keeps `drawing` as chart `i`'s layout for `size`.
    pub(crate) fn put_chart(&mut self, i: usize, size: (u32, u32), drawing: cella_chart::Drawing) {
        if self.charts.len() <= i {
            self.charts.resize_with(i.saturating_add(1), || None);
        }
        if let Some(slot) = self.charts.get_mut(i) {
            *slot = Some((size, drawing));
            layout_built();
        }
    }

    /// Whether sparkline `i` still needs drawing for a cell of `size` (its width and height as
    /// `f32` bits).
    pub(crate) fn spark_stale(&self, i: usize, size: (u32, u32)) -> bool {
        !matches!(self.sparks.get(i), Some(Some((s, _))) if *s == size)
    }

    /// The path drawn for sparkline `i`, if it is up to date.
    pub(crate) fn spark(&self, i: usize) -> Option<&[cella_chart::Prim]> {
        self.sparks.get(i).and_then(Option::as_ref).map(|(_, p)| p.as_slice())
    }

    /// Keeps `prims` as sparkline `i`'s path for `size`.
    pub(crate) fn put_spark(&mut self, i: usize, size: (u32, u32), prims: Vec<cella_chart::Prim>) {
        if self.sparks.len() <= i {
            self.sparks.resize_with(i.saturating_add(1), || None);
        }
        if let Some(slot) = self.sparks.get_mut(i) {
            *slot = Some((size, prims));
            layout_built();
        }
    }
}

/// Ctrl+wheel zoom for one (doc uid, sheet). A fine-grained wheel sends parts of a notch, so the
/// turning is counted in notches and each whole one steps [`WHEEL_ZOOM_LADDER`] at once.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WheelZoom {
    pub place: (u64, usize),
    /// Turned so far towards the next step, in notches (+ in, − out).
    pub notches: f32,
    /// When `notches` last changed.
    pub time: f64,
}

impl WheelZoom {
    /// The state for `place`: fresh for another document or sheet.
    fn at(app: &SheetApp, place: (u64, usize), now: f64) -> WheelZoom {
        app.grid.wheel_zoom.filter(|w| w.place == place).unwrap_or(WheelZoom { place, notches: 0.0, time: now })
    }
}

/// Geometry of the grid for one frame (handles zoom and frozen panes).
#[derive(Clone)]
pub struct Geo {
    pub rect: Rect,
    pub cells: Rect,
    pub z: f32,
    pub header_w: f32,
    pub header_h: f32,
    /// The outline bands (grouped rows / columns): left of the row headers and above the column
    /// headers; 0 without an outline (see `outline`).
    pub band_w: f32,
    pub band_h: f32,
    pub row_outline: Arc<crate::outline::Axis>,
    pub col_outline: Arc<crate::outline::Axis>,
    pub fr: u32,
    pub fc: u32,
    pub frozen_w: f32,
    pub frozen_h: f32,
    pub scroll: egui::Vec2,
    /// Sheet Right-to-Left: everything is laid out left-to-right as usual (these "logical"
    /// coordinates are what `x`, `cell_rect`, `col_at`… return) and mirrored across `rect`'s
    /// vertical centre line on screen: painted shapes by `mirror_painted`, widgets by
    /// `mirror_rect`/`mirror_pos`, and pointer input back by `mirror_pos` (an involution).
    pub rtl: bool,
    /// Prefix sums over custom row heights / column widths, cached per document revision.
    ri: Arc<LineIndex>,
    ci: Arc<LineIndex>,
    /// Page Layout view: cells sit on pages (`scroll` is then in page-layout units).
    pub paper: Option<Arc<cella_engine::paper::PageGrid>>,
}

impl Geo {
    /// The uncached constructor: builds the line geometry and wraps it. Per-frame callers go
    /// through `GridState::line_geo_for` and [`Geo::new_with_lines`] instead.
    pub fn new(sh: &Sheet, rect: Rect, scroll: egui::Vec2) -> Geo {
        let (ri, ci, row_outline, col_outline) = LineGeo::of(sh).into_arcs();
        Geo::new_with_lines(sh, rect, scroll, ri, ci, row_outline, col_outline)
    }
    /// The geometry from line geometry already built (the per-revision cache holds it across
    /// frames): prefix sums over custom row heights and column widths and the outline axes.
    pub fn new_with_lines(
        sh: &Sheet,
        rect: Rect,
        scroll: egui::Vec2,
        ri: Arc<LineIndex>,
        ci: Arc<LineIndex>,
        row_outline: Arc<crate::outline::Axis>,
        col_outline: Arc<crate::outline::Axis>,
    ) -> Geo {
        let zoom = (sh.zoom as f32 / 100.0).clamp(0.1, 4.0);
        let z = zoom * DISPLAY_SCALE;
        let header_h = if sh.show_headings { (COL_HEADER_H * zoom.max(0.75)).round() } else { 0.0 };
        let last_row = ri.at((scroll.y + rect.height() / z) as f64 + 200.0) + 1;
        let digits = (last_row as f32).log10().floor() as i32 + 1;
        let header_w = if sh.show_headings { ((digits.max(2) as f32 * 7.0 + 14.0) * zoom.max(0.75)).round() } else { 0.0 };
        let (fr, fc) = sh.freeze.unwrap_or((0, 0));
        let frozen_w = (ci.start(fc) as f32) * z;
        let frozen_h = (ri.start(fr) as f32) * z;
        // View › Show › Outline Symbols (Ctrl+8): with the symbols off the outline takes no room
        // beside the headings at all.
        let symbols = sh.show_outline_symbols;
        let mut band_w = if symbols { crate::outline::band(row_outline.levels, zoom) } else { 0.0 };
        let mut band_h = if symbols { crate::outline::band(col_outline.levels, zoom) } else { 0.0 };
        // Without headings the level buttons still need a corner to sit in.
        if symbols && row_outline.levels > 0 && header_h == 0.0 {
            band_h = band_h.max(crate::outline::lane(zoom) + 3.0);
        }
        if symbols && col_outline.levels > 0 && header_w == 0.0 {
            band_w = band_w.max(crate::outline::lane(zoom) + 3.0);
        }
        let cells = Rect::from_min_max(pos2(rect.left() + band_w + header_w, rect.top() + band_h + header_h), rect.max);
        Geo {
            rect,
            cells,
            z,
            header_w,
            header_h,
            band_w,
            band_h,
            row_outline,
            col_outline,
            fr,
            fc,
            frozen_w,
            frozen_h,
            scroll,
            rtl: sh.right_to_left,
            ri,
            ci,
            paper: None,
        }
    }
    /// Left edge of the row headers (right of the outline band).
    pub fn head_left(&self) -> f32 {
        self.cells.left() - self.header_w
    }
    /// Top edge of the column headers (below the outline band).
    pub fn head_top(&self) -> f32 {
        self.cells.top() - self.header_h
    }
    /// Page Layout view geometry: `rect` excludes the rulers; cells are drawn at the print scale
    /// on pages laid out by `grid`; frozen panes don't apply (as in Excel).
    pub fn paged(sh: &Sheet, rect: Rect, scroll: egui::Vec2, grid: Arc<cella_engine::paper::PageGrid>) -> Geo {
        let (ri, ci, row_outline, col_outline) = LineGeo::of(sh).into_arcs();
        Geo::paged_with_lines(sh, rect, scroll, grid, ri, ci, row_outline, col_outline)
    }
    /// [`Geo::paged`] from line geometry already built (the per-revision cache).
    #[allow(clippy::too_many_arguments)]
    pub fn paged_with_lines(
        sh: &Sheet,
        rect: Rect,
        scroll: egui::Vec2,
        grid: Arc<cella_engine::paper::PageGrid>,
        ri: Arc<LineIndex>,
        ci: Arc<LineIndex>,
        row_outline: Arc<crate::outline::Axis>,
        col_outline: Arc<crate::outline::Axis>,
    ) -> Geo {
        let mut g = Geo::new_with_lines(sh, rect, scroll, ri, ci, row_outline, col_outline);
        let zoom = (sh.zoom as f32 / 100.0).clamp(0.1, 4.0);
        g.z = zoom * DISPLAY_SCALE * grid.scale.clamp(0.1, 4.0);
        (g.fr, g.fc, g.frozen_w, g.frozen_h) = (0, 0, 0.0, 0.0);
        g.paper = Some(grid);
        g
    }
    /// The point is over cells (in Page Layout view: on a page, inside its margins).
    pub fn in_cells(&self, p: Pos2) -> bool {
        if !self.cells.contains(p) {
            return false;
        }
        match &self.paper {
            Some(pg) => pg.on_cells(
                self.scroll.x as f64 + ((p.x - self.cells.left()) / self.z) as f64,
                self.scroll.y as f64 + ((p.y - self.cells.top()) / self.z) as f64,
            ),
            None => true,
        }
    }
    /// Scroll offset (in `scroll` units) at which `row` reaches the top of the scrolled area.
    pub fn scroll_top_of(&self, sh: &Sheet, row: u32) -> f32 {
        match &self.paper {
            Some(pg) => pg.row_y(row) as f32,
            None => (sh.row_top(row) - sh.row_top(self.fr)) as f32,
        }
    }
    /// Scroll offset (in `scroll` units) at which `col` reaches the left of the scrolled area.
    pub fn scroll_left_of(&self, sh: &Sheet, col: u32) -> f32 {
        match &self.paper {
            Some(pg) => pg.col_x(col) as f32,
            None => (sh.col_left(col) - sh.col_left(self.fc)) as f32,
        }
    }
    /// Screen x for a logical x (and back): identity unless the sheet is right-to-left.
    pub fn mirror_x(&self, x: f32) -> f32 {
        if self.rtl { self.rect.left() + self.rect.right() - x } else { x }
    }
    pub fn mirror_pos(&self, p: Pos2) -> Pos2 {
        pos2(self.mirror_x(p.x), p.y)
    }
    pub fn mirror_rect(&self, r: Rect) -> Rect {
        if self.rtl { Rect::from_min_max(pos2(self.mirror_x(r.right()), r.top()), pos2(self.mirror_x(r.left()), r.bottom())) } else { r }
    }
    /// On-screen rectangle of a cell (`cell_rect` mirrored for right-to-left sheets).
    pub fn screen_cell_rect(&self, sh: &Sheet, c: CellRef) -> Rect {
        self.mirror_rect(self.cell_rect(sh, c))
    }
    pub fn x(&self, _sh: &Sheet, col: u32) -> f32 {
        if let Some(pg) = &self.paper {
            return self.cells.left() + (pg.col_x(col) - self.scroll.x as f64) as f32 * self.z;
        }
        if col < self.fc {
            self.cells.left() + self.ci.start(col) as f32 * self.z
        } else {
            self.cells.left() + self.frozen_w + (self.ci.start(col) as f32 - self.ci.start(self.fc) as f32 - self.scroll.x) * self.z
        }
    }
    pub fn y(&self, _sh: &Sheet, row: u32) -> f32 {
        if let Some(pg) = &self.paper {
            return self.cells.top() + (pg.row_y(row) - self.scroll.y as f64) as f32 * self.z;
        }
        if row < self.fr {
            self.cells.top() + self.ri.start(row) as f32 * self.z
        } else {
            self.cells.top() + self.frozen_h + (self.ri.start(row) as f32 - self.ri.start(self.fr) as f32 - self.scroll.y) * self.z
        }
    }
    pub fn cell_rect(&self, sh: &Sheet, c: CellRef) -> Rect {
        Rect::from_min_max(
            pos2(self.x(sh, c.col), self.y(sh, c.row)),
            pos2(self.x(sh, c.col) + sh.col_width(c.col) * self.z, self.y(sh, c.row) + sh.row_height(c.row) * self.z),
        )
    }
    pub fn range_rect(&self, sh: &Sheet, r: RangeRef) -> Rect {
        let a = self.cell_rect(sh, r.start);
        let b = self.cell_rect(sh, r.end);
        Rect::from_min_max(a.min, b.max)
    }
    pub fn col_at(&self, _sh: &Sheet, x: f32) -> u32 {
        if let Some(pg) = &self.paper {
            return pg.col_at(self.scroll.x as f64 + ((x - self.cells.left()) / self.z) as f64);
        }
        let dx = (x - self.cells.left()) / self.z;
        if dx < self.frozen_w / self.z {
            self.ci.at(dx.max(0.0) as f64)
        } else {
            self.ci.at(self.ci.start(self.fc) + self.scroll.x as f64 + (dx - self.frozen_w / self.z) as f64)
        }
    }
    pub fn row_at(&self, _sh: &Sheet, y: f32) -> u32 {
        if let Some(pg) = &self.paper {
            return pg.row_at(self.scroll.y as f64 + ((y - self.cells.top()) / self.z) as f64);
        }
        let dy = (y - self.cells.top()) / self.z;
        if dy < self.frozen_h / self.z {
            self.ri.at(dy.max(0.0) as f64)
        } else {
            self.ri.at(self.ri.start(self.fr) + self.scroll.y as f64 + (dy - self.frozen_h / self.z) as f64)
        }
    }
    pub fn cell_at(&self, sh: &Sheet, p: Pos2) -> CellRef {
        CellRef::new(self.row_at(sh, p.y), self.col_at(sh, p.x))
    }
    /// Visible scrolled rows (from the first visible row after the frozen ones).
    pub(crate) fn scroll_rows(&self, _sh: &Sheet) -> (u32, u32) {
        let top = self.ri.start(self.fr) + self.scroll.y as f64;
        let r0 = self.ri.at(top).max(self.fr);
        let r1 = self.ri.at(top + ((self.cells.height() - self.frozen_h) / self.z) as f64).min(MAX_ROWS - 1);
        (r0, r1)
    }
    pub(crate) fn scroll_cols(&self, _sh: &Sheet) -> (u32, u32) {
        let left = self.ci.start(self.fc) + self.scroll.x as f64;
        let c0 = self.ci.at(left).max(self.fc);
        let c1 = self.ci.at(left + ((self.cells.width() - self.frozen_w) / self.z) as f64).min(MAX_COLS - 1);
        (c0, c1)
    }
    /// Screen areas of the panes (frozen rows/columns or the scrolling part) that hold part of `r`.
    /// The panes share one coordinate system, so a range that is not clipped to these is also drawn
    /// over the frozen rows/columns when it is scrolled under them.
    pub fn range_panes(&self, r: RangeRef) -> Vec<Rect> {
        let split = pos2(self.cells.left() + self.frozen_w, self.cells.top() + self.frozen_h);
        let mut xs = Vec::new();
        if r.start.col < self.fc {
            xs.push((self.cells.left(), split.x));
        }
        if r.end.col >= self.fc {
            xs.push((split.x, self.cells.right()));
        }
        let mut ys = Vec::new();
        if r.start.row < self.fr {
            ys.push((self.cells.top(), split.y));
        }
        if r.end.row >= self.fr {
            ys.push((split.y, self.cells.bottom()));
        }
        ys.iter().flat_map(|&(y0, y1)| xs.iter().map(move |&(x0, x1)| Rect::from_min_max(pos2(x0, y0), pos2(x1, y1)))).collect()
    }
    /// True when cell `c` is in the scrolling pane but scrolled entirely under the frozen rows or columns.
    pub fn hidden_under_frozen(&self, sh: &Sheet, c: CellRef) -> bool {
        let r = self.cell_rect(sh, c);
        (self.fc > 0 && c.col >= self.fc && r.right() <= self.cells.left() + self.frozen_w)
            || (self.fr > 0 && c.row >= self.fr && r.bottom() <= self.cells.top() + self.frozen_h)
    }
}

/// The visible part of the focus crosshair (G): the active cell's row and column. Computed once
/// per frame from the active cell alone — never by walking the sheet; the painted band is clipped
/// to `geo.cells`, so an off-screen active cell costs nothing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crosshair {
    pub row: u32,
    pub col: u32,
}

/// The focus crosshair state for the active cell, or `None` when it must not draw: the sheet is
/// protected, it is a chart sheet, the active cell sits in a hidden row or column, under the
/// frozen panes, or the view is Page Layout (its pages paint through a different path). Hidden
/// ranges are never walked: only the active cell's own row/column is asked.
pub(crate) fn crosshair_geo(geo: &Geo, sh: &Sheet, active: CellRef) -> Option<Crosshair> {
    if sh.is_protected() || sh.is_chart_sheet() || geo.paper.is_some() {
        return None;
    }
    if sh.is_row_hidden(active.row) || sh.is_col_hidden(active.col) || geo.hidden_under_frozen(sh, active) {
        return None;
    }
    Some(Crosshair { row: active.row, col: active.col })
}

/// Whether a conditional format paints its own fill over the cell background (a differential
/// fill or a colour scale). Data bars and icons sit above the background and do not replace it.
fn cell_has_cf_fill(cfl: &Option<CfLook>) -> bool {
    cfl.as_ref().is_some_and(|l| l.scale_fill.is_some() || l.style.as_ref().is_some_and(|st| st.fill.pattern != PatternType::None))
}

/// Resolved look of a cell for painting. The style is borrowed from the workbook's (interned)
/// style table unless something — a table style or a conditional format — overrides it: cloning a
/// `Style` copies its font name `String`, once per visible cell, every frame.
struct Look<'a> {
    style: std::borrow::Cow<'a, Style>,
    fill: Option<Color32>,
    text_color: Color32,
}

fn col32(c: Color, wb: &Workbook, default: Color32) -> Color32 {
    c.resolve(&wb.theme).map(theme::color32).unwrap_or(default)
}

fn numfmt_color(c: cella_engine::numfmt::FormatColor) -> Color32 {
    c.rgb().map(|[r, g, b]| Color32::from_rgb(r, g, b)).unwrap_or(Color32::BLACK)
}

/// Last column of a Center Across Selection run starting at `start`: it extends over following columns (up to `limit`) while `continues` holds.
/// The colour behind a cell's text: its own fill, white on a merge that has none (the merge is
/// blanked with white above), the sheet background otherwise. What the subpixel path bakes its
/// glyphs over.
fn cell_bg(fill: Option<Color32>, merged: bool, sheet_bg: Color32) -> Color32 {
    match fill {
        Some(f) => f,
        None if merged => Color32::WHITE,
        None => sheet_bg,
    }
}

fn center_across_end(start: u32, limit: u32, continues: impl Fn(u32) -> bool) -> u32 {
    let mut end = start;
    while end < limit && end + 1 < MAX_COLS && continues(end + 1) {
        end += 1;
    }
    end
}

fn look<'a>(wb: &'a Workbook, si: usize, sh: &Sheet, c: CellRef, cf: &mut CfCache) -> (Look<'a>, Option<CfLook>) {
    let mut style = std::borrow::Cow::Borrowed(wb.styles.get(sh.style_id(c)));
    if let Some(t) = sh.table_at(c) {
        style = std::borrow::Cow::Owned(cella_engine::tables::table_cell_style(wb, si, t, c));
    }
    let cfl = cf.look(wb, si, c);
    if let Some(l) = &cfl
        && let Some(st) = &l.style
    {
        // Copied only now, when a conditional format actually changes something.
        let style = style.to_mut();
        if st.fill.pattern != PatternType::None {
            style.fill = st.fill;
        }
        if st.font.color != Color::Auto {
            style.font.color = st.font.color;
        }
        if st.font.bold {
            style.font.bold = true;
        }
        if st.font.italic {
            style.font.italic = true;
        }
        if st.font.underline != Underline::None {
            style.font.underline = st.font.underline;
        }
        if st.font.strike {
            style.font.strike = true;
        }
        // In a differential style General means "not set" (#1163).
        if st.num_fmt.as_str() != "General" {
            style.num_fmt = st.num_fmt.clone();
        }
        for (dst, src) in [
            (&mut style.borders.left, st.borders.left),
            (&mut style.borders.right, st.borders.right),
            (&mut style.borders.top, st.borders.top),
            (&mut style.borders.bottom, st.borders.bottom),
        ] {
            if !src.is_none() {
                *dst = src;
            }
        }
    }
    let mut fill = match style.fill.pattern {
        PatternType::None => None,
        PatternType::Solid => style.fill.fg.resolve(&wb.theme).map(theme::color32),
        _ => {
            // Patterns: approximate with a blend of foreground and background.
            let fg = style.fill.fg.resolve(&wb.theme).unwrap_or([0, 0, 0]);
            let bg = style.fill.bg.resolve(&wb.theme).unwrap_or([255, 255, 255]);
            Some(Color32::from_rgb(
                ((fg[0] as u16 + bg[0] as u16 * 3) / 4) as u8,
                ((fg[1] as u16 + bg[1] as u16 * 3) / 4) as u8,
                ((fg[2] as u16 + bg[2] as u16 * 3) / 4) as u8,
            ))
        }
    };
    if let Some(l) = &cfl
        && let Some(rgb) = l.scale_fill
    {
        fill = Some(theme::color32(rgb));
    }
    let text_color = col32(style.font.color, wb, Color32::BLACK);
    (Look { style, fill, text_color }, cfl)
}

/// Text for a value with General narrowing to the available width.
fn display_text(
    wb: &Workbook,
    sh: &Sheet,
    c: CellRef,
    v: &Value,
    st: &Style,
    width_px: f32,
    char_w: f32,
) -> (String, Option<Color32>, bool, Option<(char, usize)>) {
    if sh.show_formulas
        && let Some(f) = sh.cell(c).and_then(|x| x.formula)
    {
        return (format!("={}", f.text_at(c).unwrap_or_default()), None, false, None);
    }
    if !sh.show_zeros && v.as_f64() == Some(0.0) {
        return (String::new(), None, false, None);
    }
    let code = st.num_fmt.as_str();
    // A checkbox cell draws TRUE/FALSE (and empty) as a box; other values show as General.
    if code == "checkbox" && matches!(v, Value::Bool(_) | Value::Empty) {
        return (String::new(), None, false, None);
    }
    if code == "General"
        && let Value::Number(n) = v
    {
        let max_chars = ((width_px - 4.0) / char_w).floor().max(1.0) as usize;
        return match cella_engine::numfmt::format_general_fit(*n, max_chars.min(11)) {
            Some(t) => (t, None, true, None),
            None => ("#".repeat(max_chars.max(1)), None, true, None),
        };
    }
    let f = cella_engine::display::format(v, code, wb);
    (f.text, f.color.map(numfmt_color), f.numeric, f.fill)
}

/// Widths of a plain digit, memoised for one painted quadrant: laying `"0"` out is a font-set
/// lock, a shape run and a galley per call, and the grid asks for it once per visible cell, every
/// frame. A viewport holds a handful of fonts (one per size and style), so a linear scan beats
/// hashing.
#[derive(Default)]
struct ZeroWidths {
    measured: Vec<(FontId, f32)>,
}

impl ZeroWidths {
    /// Fonts remembered at most. A quadrant with more sizes and styles than this stops
    /// remembering rather than growing without bound.
    const MAX: usize = 32;

    /// Width of `"0"` in `font`, at least one point so callers can divide by it.
    fn of(&mut self, p: &Painter, font: &FontId) -> f32 {
        if let Some((_, w)) = self.measured.iter().find(|(f, _)| f == font) {
            return *w;
        }
        let w = p.layout_no_wrap("0".to_string(), font.clone(), Color32::PLACEHOLDER).size().x.max(1.0);
        if self.measured.len() < Self::MAX {
            self.measured.push((font.clone(), w));
        }
        w
    }
}

/// The one line Excel draws when Wrap Text is off: every explicit line break removed, everything
/// else kept (#1604). Nearly every cell has no break at all, and this runs for every visible cell
/// on every frame, so that case borrows the text instead of copying it through a filter.
fn first_line(text: &str) -> std::borrow::Cow<'_, str> {
    if text.contains(['\n', '\r']) {
        std::borrow::Cow::Owned(text.chars().filter(|&ch| ch != '\n' && ch != '\r').collect())
    } else {
        std::borrow::Cow::Borrowed(text)
    }
}

pub fn show(app: &mut SheetApp, ui: &mut egui::Ui) {
    let t = Tokens::get(ui.ctx());
    let available = ui.available_rect_before_wrap();
    // A right-to-left sheet has its vertical scrollbar on the left.
    let rtl = app.session.active().and_then(|d| d.wb.active()).is_some_and(|s| s.right_to_left);
    // File › Options › Advanced: a workbook whose vertical scroll bar is hidden gives its width to
    // the grid (view.showVerticalScrollBar).
    let show_bar = app.session.active().is_none_or(|d| d.wb.view.show_vertical_scroll);
    let bar = if show_bar { 14.0_f32.min(available.width()) } else { 0.0 };
    let rect = if rtl {
        Rect::from_min_max(pos2(available.left() + bar, available.top()), available.max)
    } else {
        Rect::from_min_max(available.min, pos2(available.right() - bar, available.bottom()))
    };
    let resp = ui.allocate_rect(rect, Sense::click_and_drag());
    app.grid.rect = Some(rect);
    let Some(d) = app.session.active() else { return };
    let wb: Arc<Workbook> = d.wb.clone();
    let si = wb.active_sheet;
    let Some(sh) = wb.sheet(si) else { return };
    let sel = d.selection.clone();
    let place = (d.uid, si);
    // The line geometry, the conditional-format statistics and the objects' layouts change only
    // with the document (an edit, undo/redo, a sheet switch): the revision is part of each key.
    let doc_key = (d.uid, d.revision, si);
    // The timeline axis is a source scan; the grid caches it per revision before painting.
    crate::slicer_view::ensure_timeline_axes(app, &wb, sh);
    let mut view = app.view();
    // Page Layout view: pages on a desk, rulers above and left of the headings.
    let paper = sh.view == cella_engine::model::SheetViewMode::PageLayout;
    let ruler = if paper && !app.session.hide_ruler { crate::paper_view::RULER } else { 0.0 };
    // Right-to-left sheets carry the vertical ruler on the right, beside the row headings.
    let grid_rect = if rtl {
        Rect::from_min_max(pos2(rect.left(), (rect.top() + ruler).min(rect.bottom())), pos2((rect.right() - ruler).max(rect.left()), rect.bottom()))
    } else {
        Rect::from_min_max(pos2((rect.left() + ruler).min(rect.right()), (rect.top() + ruler).min(rect.bottom())), rect.max)
    };
    let make_geo = |app: &mut SheetApp, scroll: egui::Vec2| -> Geo {
        let lines = app.grid.line_geo_for(doc_key, sh);
        if paper {
            let (ri, ci, row_outline, col_outline) = lines.clone().into_arcs();
            let probe = Geo::new_with_lines(sh, grid_rect, scroll, ri, ci, row_outline, col_outline);
            if let Some(g) = crate::paper_view::grid_for(app, &wb, si, sh, probe.cells.size(), scroll) {
                let g = crate::paper_view::with_dragged_margin(app, &wb, si, g);
                let (ri, ci, row_outline, col_outline) = lines.into_arcs();
                return Geo::paged_with_lines(sh, grid_rect, scroll, g, ri, ci, row_outline, col_outline);
            }
        }
        let (ri, ci, row_outline, col_outline) = lines.into_arcs();
        Geo::new_with_lines(sh, rect, scroll, ri, ci, row_outline, col_outline)
    };
    // Scrolling.
    let (scroll_delta, zoom_delta, modifiers, now) = ui.input(|i| (i.smooth_scroll_delta, i.zoom_delta(), i.modifiers, i.time));
    if (resp.hovered() || resp.contains_pointer()) && !crate::text_box::contains_pointer(app, ui.ctx()) {
        // While the list picker owns the sheet, zoom gestures (Ctrl+wheel / pinch) are ignored
        // — they would send `view.zoom` — but plain wheel panning below still works.
        if zoom_delta != 1.0 && !app.dialog.as_ref().is_some_and(|d| d.list_pick.is_some()) {
            // egui's zoom factor is e^(speed × points); one notch is `line_scroll_speed` points.
            let notch = ui.ctx().options(|o| o.input_options.scroll_zoom_speed * o.input_options.line_scroll_speed);
            let turned = zoom_delta.ln() / notch;
            let mut zooming = WheelZoom::at(app, place, now);
            if now - zooming.time > WHEEL_ZOOM_IDLE {
                zooming.notches = 0.0;
            }
            if turned.is_finite() {
                zooming.notches = (zooming.notches + turned).clamp(-32.0, 32.0);
            }
            zooming.time = now;
            // A notch steps once 60% of it has turned, and the rest of it brings `notches` back to
            // about 0 (past half, so what's left after a step can't step back).
            let from = sh.zoom;
            let mut z = from;
            while zooming.notches >= 0.6 {
                z = wheel_zoom_step(z, true);
                zooming.notches -= 1.0;
            }
            while zooming.notches <= -0.6 {
                z = wheel_zoom_step(z, false);
                zooming.notches += 1.0;
            }
            if z != from {
                let _ = app.session.run("view.zoom", json!({"percent": z}));
            }
            app.grid.wheel_zoom = Some(zooming);
        } else if scroll_delta != egui::Vec2::ZERO {
            // A pivot slicer under the pointer takes the wheel for its own tile list (the tiles
            // beyond the frame are elided), so the sheet does not scroll underneath it.
            let used = app
                .grid
                .geo
                .clone()
                .zip(ui.input(|i| i.pointer.hover_pos()))
                .is_some_and(|(geo, p)| crate::slicer_view::wheel(app, sh, &geo, geo.mirror_pos(p), scroll_delta));
            if used {
                ui.input_mut(|i| i.smooth_scroll_delta = egui::Vec2::ZERO);
            } else {
                let z = if paper { make_geo(app, view.scroll).z } else { sh.zoom as f32 / 100.0 * DISPLAY_SCALE };
                let mut d = scroll_delta;
                // A horizontal swipe moves the content the way the fingers go, which is towards
                // higher columns on a mirrored sheet.
                if sh.right_to_left {
                    d.x = -d.x;
                }
                if modifiers.shift && d.x == 0.0 {
                    d = vec2(d.y, 0.0);
                }
                view.scroll -= d / z;
            }
        }
    }
    // A one-finger touch drag pans the sheet, the content following the finger; it doesn't select.
    // (Two fingers pinch-zoom through `zoom_delta` above.)
    if resp.drag_started() && ui.input(|i| i.any_touches()) {
        app.grid.touch_pan = true;
    }
    if app.grid.touch_pan && resp.dragged() && ui.input(|i| i.multi_touch().is_none()) {
        let z = if paper { make_geo(app, view.scroll).z } else { sh.zoom as f32 / 100.0 * DISPLAY_SCALE };
        let mut d = resp.drag_delta();
        if sh.right_to_left {
            d.x = -d.x;
        }
        view.scroll -= d / z;
    }
    view.scroll = view.scroll.max(egui::Vec2::ZERO);
    let (mut max_x, mut max_y) = (sh.col_left(MAX_COLS - 20) as f32, sh.row_top(MAX_ROWS - 40) as f32);
    if paper {
        // Page layout units run past sheet units (margins and gaps); the end is known once the
        // pages reach the last row / column.
        let g = make_geo(app, view.scroll);
        if let Some(pg) = &g.paper {
            let (ex, ey) = pg.extent();
            max_x = if pg.cols_complete { (ex as f32 - g.cells.width() / g.z).max(0.0) } else { 1.0e9 };
            max_y = if pg.rows_complete { (ey as f32 - g.cells.height() / g.z).max(0.0) } else { 1.0e9 };
        }
    }
    view.scroll.x = view.scroll.x.min(max_x);
    view.scroll.y = view.scroll.y.min(max_y);
    let mut geo = make_geo(app, view.scroll);
    // Keep the active cell (or the moving end of an extension) visible after keyboard moves.
    // A list-picker reveal lives on the pick itself: take the current pick's one-time request
    // here (dropped when the active sheet is no longer the pick's sheet, so a sheet switch
    // cannot scroll another sheet to the pick cursor).
    let pick_reveal = {
        let key = app.view_key();
        app.dialog.as_mut().and_then(|d| d.list_pick.as_mut()).and_then(|p| p.take_reveal(key))
    };
    if app.grid.ensure_visible || pick_reveal.is_some() {
        app.grid.ensure_visible = false;
        let cell = if std::mem::take(&mut app.grid.reveal_moving_end) { sel.moving_end() } else { sel.active };
        let target = pick_reveal.or_else(|| app.editor.as_ref().and_then(|e| e.point_cell)).unwrap_or(cell);
        if paper {
            crate::paper_view::ensure_covers(app, &wb, si, target);
            geo = make_geo(app, view.scroll);
        }
        let cr = geo.cell_rect(sh, target);
        let area = Rect::from_min_max(pos2(geo.cells.left() + geo.frozen_w, geo.cells.top() + geo.frozen_h), geo.cells.max);
        if target.row >= geo.fr {
            if cr.top() < area.top() {
                view.scroll.y -= (area.top() - cr.top()) / geo.z;
            } else if cr.bottom() > area.bottom() - 2.0 {
                view.scroll.y += (cr.bottom() - area.bottom() + 2.0) / geo.z;
            }
        }
        if target.col >= geo.fc {
            if cr.left() < area.left() {
                view.scroll.x -= (area.left() - cr.left()) / geo.z;
            } else if cr.right() > area.right() - 2.0 {
                view.scroll.x += ((cr.right() - area.right() + 2.0) / geo.z).min(cr.left() - area.left());
            }
        }
        view.scroll = view.scroll.max(egui::Vec2::ZERO);
        geo = make_geo(app, view.scroll);
    }
    // Snap scrolling to whole rows/columns at rest like Excel? Keep smooth (better on trackpads).
    if let Some(v) = app.view_mut() {
        *v = view;
    }
    app.grid.cells_rect = Some(geo.mirror_rect(geo.cells));
    app.grid.geo = Some(geo.clone());
    // Screen readers walk the cells that are on screen (nothing is built without one).
    crate::a11y::expose_grid(ui, &wb, si, sh, &geo, sel.active, sel.current());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, t.grid_bg);
    // Everything up to the headers is painted in logical (left-to-right) coordinates.
    let mirror_from = painter.add(egui::Shape::Noop);
    // Conditional-format statistics and the charts' and sparklines' layouts are far too slow to
    // rebuild every frame, so they are kept across frames and dropped when the document changes
    // (see [`PaintCache`]).
    let mut paint = app.grid.paint_cache(doc_key);
    let quads = if geo.paper.is_some() {
        crate::paper_view::paint_pages(app, &painter, &geo, &wb, si, sh, &sel, &mut paint, &t)
    } else {
        paint_panes(app, &painter, &geo, &wb, si, sh, &sel, &mut paint, &t)
    };
    // Objects above cells. A hidden object can't stay selected: Delete or the Format pane would act
    // on something the user can't see.
    if crate::chartview::objects_hidden(&wb) {
        app.selected_chart = None;
    }
    let objects = crate::chartview::paint_objects(app, &painter.with_clip_rect(geo.cells), &geo, &wb, si, sh, &mut paint);
    // Form controls paint above every other object.
    crate::form_controls::paint(app, &painter.with_clip_rect(geo.cells), &geo, sh);
    // Back in the grid state, so the click and drag code (`chartview::element_at`) reads the click
    // regions of the layout that painted the chart instead of laying it out again.
    app.grid.paint = Some(paint);
    paint_overlays(app, ui, &painter.with_clip_rect(geo.cells), &geo, &wb, si, sh, &sel);
    if sh.view == cella_engine::model::SheetViewMode::PageBreakPreview {
        paint_pages(app, &painter.with_clip_rect(geo.cells), &geo, sh);
    }
    if geo.paper.is_some() {
        crate::paper_view::paint_headers_footers(app, ui, &painter, &geo, &wb, sh);
    }
    // Headers.
    if sh.show_headings {
        let headings = table_headings(&geo, sh, sel.active);
        let xh = (app.focus_crosshair && app.editor.is_none()).then(|| crosshair_geo(&geo, sh, sel.active)).flatten();
        paint_headers(&painter, &geo, sh, &sel, &t, &quads, &headings, xh.as_ref());
        // In the sheet's own coordinates, as the headers are painted (a right-to-left sheet mirrors
        // them after this).
        let near = ui.ctx().input(|i| i.pointer.hover_pos()).map(|p| geo.mirror_pos(p));
        paint_freeze_handles(&painter, &geo, sh, &app.grid.drag, &t, near);
    }
    if sh.show_outline_symbols {
        crate::outline::paint(&painter, &geo, sh, &t);
    }
    if geo.rtl {
        let mirror_to = painter.add(egui::Shape::Noop);
        mirror_painted(ui.ctx(), painter.layer_id(), mirror_from.0..mirror_to.0, &geo, &objects);
    }
    paint_drag_hint(app, ui, &geo, sh, &sel, &t);
    if geo.paper.is_some() {
        crate::paper_view::paint_rulers(app, &painter, rect, &geo, &t);
    }
    // Interaction.
    // H: while the Data Validation list picker owns the sheet, no other sheet interaction runs
    // either — Page Layout/header-footer clicks and cell editors must not commit over the pick
    // (`interact`/`keyboard` guard themselves below; these call sites guard here).
    let picking = app.dialog.as_ref().is_some_and(|d| d.list_pick.is_some());
    let previous_popups = (app.grid.filter_menu, app.grid.list_picker, app.grid.header_menu, app.grid.fill_menu);
    // A pan the grid never saw end (it was hidden mid-drag) must not swallow the next press.
    if app.grid.touch_pan && !resp.dragged() && !resp.drag_stopped() {
        app.grid.touch_pan = false;
    }
    if app.grid.touch_pan {
        // Skip the frames of a touch pan, its release included.
        if !resp.dragged() {
            app.grid.touch_pan = false;
        }
    } else {
        if !picking {
            crate::paper_view::interact(app, ui, &resp, &geo, sh, &wb);
        }
        interact(app, ui, &resp, &geo, sh, &wb);
    }
    update_cursor(app, ui, &resp, &geo, sh, &wb);
    if !picking {
        crate::text_box::show(app, ui, &geo, sh);
    }
    if !picking && app.editor.as_ref().is_some_and(|e| !e.from_formula_bar) {
        in_cell_editor(app, ui, &geo, sh, &wb);
    }
    filter_menu::show(app, ui, &geo, previous_popups.0 == app.grid.filter_menu);
    list_picker(app, ui, &geo, previous_popups.1 == app.grid.list_picker);
    header_menu(app, ui, previous_popups.2 == app.grid.header_menu);
    context_menu(app, ui, &geo, sh);
    fill_menu(app, ui, previous_popups.3 == app.grid.fill_menu);
    object_menu(app, ui);
    error_check_tag(app, ui, &geo, sh);
    let track_x = if rtl { (available.left(), rect.left()) } else { (rect.right(), available.right()) };
    // The track starts below the column headings and frozen rows; the bar's column beside them
    // takes its colour too instead of showing a light square in dark mode.
    ui.painter().rect_filled(Rect::from_min_max(pos2(track_x.0, rect.top()), pos2(track_x.1, rect.bottom())), 0.0, t.tab_bar);
    vertical_scrollbar(app, ui, sh, &geo, track_x, max_y, &t);
    if app.session.clipboard.is_some() {
        // The copied range keeps a dashed border that never moves; this repaint is what keeps the
        // clipboard on screen honest when something else changes it.
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(60));
    }
}

/// How long a drag preview takes to arrive: 0 at the press, full weight 90 ms later
/// (`docs/motion.md`, M4).
pub const PREVIEW_MS: f64 = 90.0;

/// How far a drag preview has arrived. The outline the drop will land in is there from the first
/// pixel of movement, but at full weight it reads as if the drop had already happened; 90 ms of
/// easing says "this is where it goes" without saying "it went". Reduced motion starts it at rest.
pub fn preview_weight(age_ms: f64, reduce_motion: bool) -> f32 {
    if reduce_motion {
        return 1.0;
    }
    crate::widgets::smoothstep(age_ms / PREVIEW_MS) as f32
}

/// How far the copy border's dashes have walked, in points: 16 px a second over an 8 px period,
/// which is one dash every half second. Reduced motion parks them at zero — the border stays, the
/// movement does not, so the label a person sees does not change, only the decoration.
pub fn ants_offset(now_ms: f64, reduce_motion: bool) -> f32 {
    if reduce_motion {
        return 0.0;
    }
    const PERIOD: f32 = 8.0;
    const POINTS_PER_SECOND: f32 = 16.0;
    ((now_ms / 1000.0) as f32 * POINTS_PER_SECOND).rem_euclid(PERIOD)
}

/// Normal view: up to four panes (frozen rows/columns), each painted with its own clip.
#[allow(clippy::too_many_arguments)]
fn paint_panes(
    app: &SheetApp,
    painter: &Painter,
    geo: &Geo,
    wb: &Workbook,
    si: usize,
    sh: &Sheet,
    sel: &cella_engine::Selection,
    cache: &mut PaintCache,
    t: &Tokens,
) -> Vec<((u32, u32), (u32, u32), Rect)> {
    // Quadrants: (rows, cols, clip).
    let (sr0, sr1) = geo.scroll_rows(sh);
    let (sc0, sc1) = geo.scroll_cols(sh);
    let fr_rows = (0, geo.fr.saturating_sub(1));
    let fr_cols = (0, geo.fc.saturating_sub(1));
    let split = pos2(geo.cells.left() + geo.frozen_w, geo.cells.top() + geo.frozen_h);
    let mut quads = vec![((sr0, sr1), (sc0, sc1), Rect::from_min_max(split, geo.cells.max))];
    if geo.fr > 0 {
        quads.push((fr_rows, (sc0, sc1), Rect::from_min_max(pos2(split.x, geo.cells.top()), pos2(geo.cells.right(), split.y))));
    }
    if geo.fc > 0 {
        quads.push(((sr0, sr1), fr_cols, Rect::from_min_max(pos2(geo.cells.left(), split.y), pos2(split.x, geo.cells.bottom()))));
    }
    if geo.fr > 0 && geo.fc > 0 {
        quads.push((fr_rows, fr_cols, Rect::from_min_max(geo.cells.min, split)));
    }
    for (rows, cols, clip) in &quads {
        if rows.0 > rows.1 || cols.0 > cols.1 {
            continue;
        }
        let p = painter.with_clip_rect(*clip);
        let xh = (app.focus_crosshair && app.editor.is_none()).then(|| crosshair_geo(geo, sh, sel.active)).flatten();
        paint_quadrant(&p, geo, wb, si, sh, *rows, *cols, cache, t, &app.text, &app.lcd, app.ui.subpixel_text, t.grid_bg, xh.as_ref(), Some(sel));
        paint_selection(&p, geo, sh, sel, t, app, *rows, *cols);
    }
    // Freeze lines.
    if geo.fr > 0 {
        painter.line_segment([pos2(geo.cells.left(), split.y), pos2(geo.cells.right(), split.y)], Stroke::new(1.0, Color32::from_gray(150)));
    }
    if geo.fc > 0 {
        painter.line_segment([pos2(split.x, geo.cells.top()), pos2(split.x, geo.cells.bottom())], Stroke::new(1.0, Color32::from_gray(150)));
    }
    // Fill handle, painted once over the panes with the cells-area clip: only this
    // square (bounded to its own rect, clipped to the cells area) may cross a freeze
    // split by a few points when the corner cell is visible; every other pane
    // painting keeps its pane clip. Hidden while editing or while the current area
    // is the copied range.
    if app.editor.is_none()
        && !selection_is_copied(app, sel)
        && let Some(h) = fill_handle_paint_rect(geo, sh, sel)
    {
        let p = painter.with_clip_rect(geo.cells);
        paint_fill_handle_square(&p, h, t);
    }
    quads
}

/// The worksheet is painted virtually, so it needs its own scrollbar rather than a
/// ScrollArea containing all million rows. Keep the scroll extent stable during a drag.
fn vertical_scrollbar(app: &mut SheetApp, ui: &mut egui::Ui, sh: &Sheet, geo: &Geo, track_x: (f32, f32), limit: f32, t: &Tokens) {
    let track = Rect::from_min_max(pos2(track_x.0, geo.cells.top() + geo.frozen_h), pos2(track_x.1, geo.cells.bottom()));
    if track.height() <= 0.0 || track.width() <= 0.0 {
        return;
    }
    let visible = track.height() / geo.z;
    let scroll = app.view().scroll.y;
    let last = sh.used_range().map(|r| r.end.row.saturating_add(10)).unwrap_or(100).clamp(100, MAX_ROWS - 1);
    let content = geo.scroll_top_of(sh, last);
    let extent = (content - visible).max(scroll).max(0.0).min(limit);
    let id = ui.scope_id().with("vscroll");
    app.grid.vscroll_id = Some(id);
    let resp = ui.interact(track, id, Sense::click_and_drag());
    let drag_id = id.with("extent");
    if resp.drag_started() {
        ui.ctx().data_mut(|d| d.insert_temp(drag_id, extent));
    }
    let extent = if resp.dragged() { ui.ctx().data(|d| d.get_temp::<f32>(drag_id)).unwrap_or(extent) } else { extent };
    let thumb_h = (track.height() * visible / (extent + visible)).clamp(24.0_f32.min(track.height()), track.height());
    let travel = track.height() - thumb_h;
    let thumb_top = track.top() + if extent > 0.0 { travel * (scroll / extent).clamp(0.0, 1.0) } else { 0.0 };
    let thumb = Rect::from_min_size(pos2(track.left() + 3.0, thumb_top), vec2((track.width() - 6.0).max(0.0), thumb_h));
    ui.painter().rect_filled(track, 0.0, t.tab_bar);
    ui.painter().rect_filled(thumb, 4.0, if resp.hovered() || resp.dragged() { t.text_dim } else { t.text_disabled });
    let mut next = scroll;
    if resp.dragged() && travel > 0.0 {
        next += resp.drag_delta().y / travel * extent;
    } else if resp.clicked()
        && let Some(p) = resp.interact_pointer_pos()
    {
        if p.y < thumb.top() {
            next -= visible;
        } else if p.y > thumb.bottom() {
            next += visible;
        }
    }
    if resp.hovered() {
        next -= ui.input(|i| i.smooth_scroll_delta.y) / geo.z;
    }
    next = next.clamp(0.0, limit);
    // A tenth of a point cannot be seen, and acting on less than that is how a residual smooth-scroll
    // value becomes a repaint in every pass (the window then redraws forever: #73).
    if (next - scroll).abs() > 0.1 {
        if let Some(v) = app.view_mut() {
            v.scroll.y = next;
        }
        ui.ctx().request_repaint();
    }
}

/// The horizontal counterpart of `vertical_scrollbar`, drawn in the sheet tab bar as in Excel. The tab
/// bar is laid out before the grid, so this reads the last frame's geometry and leaves clamping the
/// far end to the grid, which runs later in the same frame.
pub(crate) fn horizontal_scrollbar(app: &mut SheetApp, ui: &mut egui::Ui, track: Rect, t: &Tokens) {
    app.grid.hscroll = Some(track);
    if track.height() <= 0.0 || track.width() <= 0.0 {
        return;
    }
    let Some(geo) = app.grid.geo.clone() else { return };
    let Some(wb) = app.session.active().map(|d| d.wb.clone()) else { return };
    let Some(sh) = wb.active() else { return };
    let visible = ((geo.cells.width() - geo.frozen_w) / geo.z).max(0.0);
    let scroll = app.view().scroll.x;
    let last = sh.used_range().map(|r| r.end.col.saturating_add(10)).unwrap_or(26).clamp(26, MAX_COLS - 1);
    let content = geo.scroll_left_of(sh, last);
    let extent = (content - visible).max(scroll).max(0.0);
    let id = ui.scope_id().with("hscroll");
    app.grid.hscroll_id = Some(id);
    let resp = ui.interact(track, id, Sense::click_and_drag());
    let drag_id = id.with("extent");
    if resp.drag_started() {
        ui.ctx().data_mut(|d| d.insert_temp(drag_id, extent));
    }
    let extent = if resp.dragged() { ui.ctx().data(|d| d.get_temp::<f32>(drag_id)).unwrap_or(extent) } else { extent };
    let thumb_w = (track.width() * visible / (extent + visible).max(1.0)).clamp(24.0_f32.min(track.width()), track.width());
    let travel = track.width() - thumb_w;
    let offset = if extent > 0.0 { travel * (scroll / extent).clamp(0.0, 1.0) } else { 0.0 };
    // A right-to-left sheet scrolls towards the left, so its thumb starts at the right end.
    let dir = if geo.rtl { -1.0 } else { 1.0 };
    let thumb_left = if geo.rtl { track.right() - thumb_w - offset } else { track.left() + offset };
    // A 6 px thumb, centred: the sheet tab bar is a quiet strip, and a full-height bar reads as
    // a second panel edge.
    let thumb = Rect::from_min_size(pos2(thumb_left, track.center().y - 3.0), vec2(thumb_w, 6.0));
    ui.painter().rect_filled(track, 0.0, t.tab_bar);
    let idle = if t.dark { t.text_disabled } else { t.header_line };
    ui.painter().rect_filled(thumb, 3.0, if resp.hovered() || resp.dragged() { t.text_dim } else { idle });
    let mut next = scroll;
    if resp.dragged() && travel > 0.0 {
        next += dir * resp.drag_delta().x / travel * extent;
    } else if resp.clicked()
        && let Some(p) = resp.interact_pointer_pos()
    {
        if p.x < thumb.left() {
            next -= dir * visible;
        } else if p.x > thumb.right() {
            next += dir * visible;
        }
    }
    if resp.hovered() {
        let d = ui.input(|i| i.smooth_scroll_delta);
        next -= (if d.x != 0.0 { dir * d.x } else { d.y }) / geo.z;
    }
    next = next.max(0.0);
    if (next - scroll).abs() > 0.1 {
        if let Some(v) = app.view_mut() {
            v.scroll.x = next;
        }
        ui.ctx().request_repaint();
    }
}

pub(crate) fn wrapped_cell_text_y(valign: VAlign, rect: Rect, gh: f32, ink: (f32, f32), z: f32) -> f32 {
    let pad_v = 1.5 * z;
    let y_top = rect.top() + pad_v;
    // Not clamped to `y_top`: text taller than the row overflows upward (Bottom) or both ways
    // (Center), and the cell's clip rect trims it, so Middle and Bottom stay distinct from Top.
    let y_bottom = rect.bottom() - gh - pad_v;
    let y = match valign {
        VAlign::Top => y_top,
        VAlign::Center | VAlign::Justify | VAlign::Distributed => (y_top + y_bottom) / 2.0,
        VAlign::Bottom => y_bottom,
    };
    // The box placement above is the cell font's, but a fallback face's ink can leave that box
    // (a CJK glyph starts 2 px above a Latin box; see `cell_text_y`), and the cell clip then
    // cuts it at the edge -- a centred wrapped header sat on the row's top line. Keep the ink
    // inside the pads the unwrapped line uses, shifting the stack only as far as the escaping
    // ink requires: ink inside the box keeps the box placement, so Latin text does not move.
    let (ink_top, ink_bottom) = ink;
    let lo = rect.top() + 1.0 * z;
    let hi = rect.bottom() - 0.5 * z;
    match valign {
        VAlign::Top => y.max(lo - ink_top),
        VAlign::Bottom => y.min(hi - ink_bottom),
        _ if ink_bottom - ink_top > (hi - lo).max(0.0) => {
            // Taller than the row: centre the ink, clipped the same amount at both ends.
            rect.center().y - (ink_top + ink_bottom) / 2.0
        }
        _ if y + ink_top < lo => lo - ink_top,
        _ if y + ink_bottom > hi => hi - ink_bottom,
        _ => y,
    }
}

/// Where the top of an unwrapped line goes in a cell: the line's **ink box** is placed, not its
/// box and not the cell font's ascent/descent.
///
/// The galley box is the cell font's line and the ink can leave it — a CJK fallback face puts its
/// ink 13 px over a baseline the Latin box had 11 px over, so `身` starts 2 px above the box's top.
/// Aligning the box (or the cell font's baseline) therefore left Chinese text touching the top of
/// the cell, and clipped in a short row; WPS centres what it draws, and so does this now.
pub(crate) fn cell_text_y(valign: VAlign, rect: Rect, ink: (f32, f32), z: f32) -> f32 {
    let pad_top = 1.0 * z;
    let pad_bottom = 0.5 * z;
    let (ink_top, ink_bottom) = ink;
    match valign {
        VAlign::Top => rect.top() + pad_top - ink_top,
        VAlign::Center | VAlign::Justify | VAlign::Distributed => rect.center().y - (ink_top + ink_bottom) / 2.0,
        VAlign::Bottom => rect.bottom() - pad_bottom - ink_bottom,
    }
}

/// Where to put a `TextShape` holding a galley of `size` turned by `angle` (egui radians, so
/// negative for upward text) for it to sit in `rect` per the cell's alignment. egui turns the
/// galley about `pos`, its top-left corner, so the turned box is placed first and `pos` follows.
/// General keeps the text at the left. Bottom (the default) puts upward text at the bottom, but
/// downward text at the top, where it starts reading.
pub(crate) fn rotated_text_pos(rect: Rect, size: egui::Vec2, angle: f32, h: HAlign, v: VAlign, pad: f32, indent: f32) -> Pos2 {
    let rot = egui::emath::Rot2::from_angle(angle);
    let turned = Rect::from_points(&[vec2(0.0, 0.0), vec2(size.x, 0.0), vec2(0.0, size.y), size].map(|c| (rot * c).to_pos2()));
    let x = match h {
        HAlign::Center | HAlign::CenterAcross | HAlign::Distributed => rect.center().x - turned.width() / 2.0,
        HAlign::Right => rect.right() - pad - indent - turned.width(),
        _ => rect.left() + pad + indent,
    };
    let y = match v {
        VAlign::Center | VAlign::Justify | VAlign::Distributed => rect.center().y - turned.height() / 2.0,
        VAlign::Bottom if angle < 0.0 => rect.bottom() - pad - turned.height(),
        _ => rect.top() + pad,
    };
    pos2(x, y) - turned.min.to_vec2()
}

/// Mirror what the grid painted into `layer` (the shape indices in `range`) for a right-to-left
/// sheet. Geometry is reflected; text and meshes (glyphs, pictures) keep their reading direction
/// and only move so that their box lands mirrored. Floating objects (`objects`: shape index
/// ranges with their logical rect) move as a whole, so a chart keeps its axes and a picture
/// isn't flipped.
fn mirror_painted(ctx: &egui::Context, layer: egui::LayerId, range: std::ops::Range<usize>, geo: &Geo, objects: &[crate::chartview::PaintedObject]) {
    let axis = geo.rect.left() + geo.rect.right();
    ctx.graphics_mut(|g| {
        let list = g.entry(layer);
        for i in range {
            let object = objects.iter().find(|o| o.shapes.contains(&i));
            list.mutate_shape(egui::layers::ShapeIdx(i), |cs| {
                cs.clip_rect = geo.mirror_rect(cs.clip_rect);
                match object {
                    Some(o) => cs.shape.translate(vec2(axis - o.rect.right() - o.rect.left(), 0.0)),
                    None => mirror_shape(&mut cs.shape, axis),
                }
            });
        }
    });
}

/// Reflect one shape across the vertical line `x = axis / 2`.
fn mirror_shape(shape: &mut egui::Shape, axis: f32) {
    use egui::Shape;
    let flip = |p: &mut Pos2| p.x = axis - p.x;
    match shape {
        Shape::Noop | Shape::Callback(_) => {}
        Shape::Vec(v) => v.iter_mut().for_each(|s| mirror_shape(s, axis)),
        Shape::Circle(c) => flip(&mut c.center),
        Shape::Ellipse(e) => flip(&mut e.center),
        Shape::LineSegment { points, .. } => points.iter_mut().for_each(flip),
        Shape::Path(p) => {
            p.points.iter_mut().for_each(flip);
            // Keep the preferred (clockwise) winding for filled polygons.
            p.points.reverse();
        }
        Shape::Rect(r) => {
            r.rect = Rect::from_min_max(pos2(axis - r.rect.right(), r.rect.top()), pos2(axis - r.rect.left(), r.rect.bottom()));
            let c = r.corner_radius;
            r.corner_radius = egui::CornerRadius { nw: c.ne, ne: c.nw, sw: c.se, se: c.sw };
        }
        Shape::QuadraticBezier(b) => b.points.iter_mut().for_each(flip),
        Shape::CubicBezier(b) => b.points.iter_mut().for_each(flip),
        _ => {
            let b = shape.visual_bounding_rect();
            if b.is_finite() {
                shape.translate(vec2(axis - b.right() - b.left(), 0.0));
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn paint_quadrant(
    p: &Painter,
    geo: &Geo,
    wb: &Workbook,
    si: usize,
    sh: &Sheet,
    rows: (u32, u32),
    cols: (u32, u32),
    cache: &mut PaintCache,
    t: &Tokens,
    engine: &crate::text::GridText,
    lcd: &crate::lcd::LcdText,
    subpixel: bool,
    sheet_bg: Color32,
    crosshair: Option<&Crosshair>,
    selection: Option<&cella_engine::Selection>,
) {
    let z = geo.z;
    let (r0, r1) = rows;
    let (c0, c1) = cols;
    let range = RangeRef::new(CellRef::new(r0, c0), CellRef::new(r1, c1));
    // Merges are looked up 20 columns beyond the quadrant too: text overflowing in from off-screen cells stops at them.
    let near = RangeRef::new(CellRef::new(r0, c0.saturating_sub(20)), CellRef::new(r1, c1.saturating_add(20).min(MAX_COLS - 1)));
    let merges: Vec<RangeRef> = sh.merges.iter().filter(|m| m.intersects(&near)).copied().collect();
    let in_merge = |c: CellRef| merges.iter().find(|m| m.contains(c)).copied();
    // Gridlines. Drawn through this closure twice is never needed: the closure is called once,
    // after the focus crosshair band has been painted UNDER the lines (the band is a background,
    // not a cover for the grid).
    let paint_gridlines = |p: &Painter| {
        if !sh.show_gridlines {
            return;
        }
        let stroke = Stroke::new(1.0, t.gridline);
        let top = geo.y(sh, r0);
        let bottom = geo.y(sh, r1 + 1);
        let left = geo.x(sh, c0);
        let right = geo.x(sh, c1 + 1);
        for c in c0..=c1 + 1 {
            if c <= c1 && sh.col_width(c) == 0.0 {
                continue;
            }
            let x = geo.x(sh, c).round() - 0.5;
            p.line_segment([pos2(x, top), pos2(x, bottom)], stroke);
        }
        for r in r0..=r1 + 1 {
            if r <= r1 && sh.row_height(r) == 0.0 {
                continue;
            }
            let y = geo.y(sh, r).round() - 0.5;
            p.line_segment([pos2(left, y), pos2(right, y)], stroke);
        }
    };
    // The crosshair band is a background: painted before the gridlines (and under every real
    // fill, text and decoration). `crosshair`` is the per-quadrant active row/column.
    let xh_band = crosshair.copied();
    // Merged areas: blank them (no inner gridlines) and paint as one cell.
    let mut cells: Vec<CellRef> = Vec::new();
    for r in r0..=r1 {
        if sh.row_height(r) == 0.0 {
            continue;
        }
        for c in c0..=c1 {
            if sh.col_width(c) == 0.0 {
                continue;
            }
            cells.push(CellRef::new(r, c));
        }
    }
    let empty_ok = |c: CellRef| -> bool { sh.value_ref(c).is_none_or(|v| v.is_empty()) && in_merge(c).is_none() };
    // Backgrounds. The focus crosshair band is a separate background list painted BEFORE the
    // gridlines, so the lines stay visible through it; `lk.fill` keeps only the cell's real fill
    // (style/table/CF), which paints after the lines as before. Only the visible cells of this
    // quadrant are visited: one `look` per visible cell, one loop. The LCD path bakes the band
    // colour under the glyphs (same as a real fill), not the plain sheet background.
    let mut looks: Vec<(CellRef, Rect, Look<'_>, Option<CfLook>, bool)> = Vec::with_capacity(cells.len().min(20_000));
    // Band rects per row (rows are visited in ascending order), merged while contiguous: the
    // overflow text pass repaints the band portions its grid_bg patch covered. Sparse: only
    // rows with a band get an entry, and only banded cells are added (no full-viewport scan
    // when the crosshair is off). The Vec is empty (no allocation) when `xh_band` is None.
    let mut band_rows: Vec<(u32, Vec<Rect>)> = Vec::new();
    for &c in &cells {
        let (rect, anchor) = match in_merge(c) {
            Some(m) if m.start != c && !(c.row == r0.max(m.start.row) && c.col == c0.max(m.start.col)) => continue,
            Some(m) => (geo.range_rect(sh, m), m.start),
            None => (geo.cell_rect(sh, c), c),
        };
        let (lk, cfl) = look(wb, si, sh, anchor, &mut cache.cf);
        let banded = if let Some(xh) = xh_band
            && lk.fill.is_none()
            && in_merge(c).is_none()
            && (c.row == xh.row || c.col == xh.col)
            && !cell_has_cf_fill(&cfl)
            && !selection.is_some_and(|sel| sel.ranges.iter().any(|r| r.contains(c)))
        {
            // The band is a background UNDER the gridlines: painted right here, before the lines.
            p.rect_filled(rect, 0.0, t.crosshair_band);
            // Record it against its row: the band pass visits columns ascending, so a rect that
            // touches the previous one in the same row extends it, otherwise starts a new run.
            if let Some((_, runs)) = band_rows.last_mut().filter(|(row, _)| *row == c.row) {
                match runs.last_mut() {
                    Some(last)
                        if (last.right() - rect.left()).abs() <= 0.5
                            && (last.top() - rect.top()).abs() <= 0.5
                            && (last.bottom() - rect.bottom()).abs() <= 0.5 =>
                    {
                        last.max.x = rect.max.x;
                    }
                    _ => runs.push(rect),
                }
            } else {
                band_rows.push((c.row, vec![rect]));
            }
            true
        } else {
            false
        };
        looks.push((anchor, rect, lk, cfl, banded));
    }
    paint_gridlines(p);
    // A saved SQL query's answer is marked with a small refresh badge on its corner: the area is
    // about to be rewritten by a refresh, and nothing else on the sheet says so.
    for q in &wb.sql_queries {
        if q.rows == 0 || q.cols == 0 || q.sheet != sh.name {
            continue;
        }
        let Some(anchor_cell) = CellRef::parse(&q.at) else { continue };
        let end = anchor_cell.offset_clamped(i64::from(q.rows) - 1, i64::from(q.cols) - 1);
        let area = RangeRef::new(anchor_cell, end);
        if !area.intersects(&range) {
            continue;
        }
        let right = geo.x(sh, end.col + 1);
        let top = geo.y(sh, anchor_cell.row);
        let badge = Rect::from_center_size(pos2(right - 9.0, top + 9.0), vec2(13.0, 13.0));
        if !geo.rect.intersects(badge) {
            continue;
        }
        p.rect_filled(badge, 3.0, t.accent_soft);
        crate::icons::paint(p, badge.shrink(2.0), crate::icons::Icon::Redo, t.accent);
    }
    for (c, rect, lk, _, _) in looks.iter() {
        if let Some(f) = lk.fill {
            p.rect_filled(rect.expand(0.0), 0.0, f);
        } else if in_merge(*c).is_some() {
            p.rect_filled(rect.shrink(0.5), 0.0, Color32::WHITE);
        }
    }
    // Text cells just outside the quadrant whose text may overflow into it: the nearest non-empty
    // cell left of `c0` and right of `c1` in each row (within the same frozen / scrolled pane).
    let mut outside: Vec<(CellRef, Rect, Look<'_>, Option<CfLook>)> = Vec::new();
    let same_pane = |col: u32| (col < geo.fc) == (c0 < geo.fc);
    for r in r0..=r1 {
        if sh.row_height(r) == 0.0 {
            continue;
        }
        let left = (c0.saturating_sub(20)..c0).rev().map(|col| CellRef::new(r, col)).find(|&n| !empty_ok(n));
        let right = (c1.saturating_add(1)..=c1.saturating_add(20).min(MAX_COLS - 1)).map(|col| CellRef::new(r, col)).find(|&n| !empty_ok(n));
        for n in [left, right].into_iter().flatten() {
            if same_pane(n.col) && sh.col_width(n.col) > 0.0 && in_merge(n).is_none() {
                let (lk, cfl) = look(wb, si, sh, n, &mut cache.cf);
                outside.push((n, geo.cell_rect(sh, n), lk, cfl));
            }
        }
    }
    // Text and per-cell decorations.
    let mut zero_widths = ZeroWidths::default();
    // The store rebuilds a whole `Cell` per lookup (and has no borrowed accessor: cells live in
    // packed, paged bands), so the cell is asked for once here and the answers the pass below
    // needs again are kept: the value, whether it is a formula, and the background error check's
    // answer (a number stored as text draws a green corner).
    let mut corners: Vec<bool> = Vec::with_capacity(looks.len().saturating_add(outside.len()));
    for (c, rect, lk, cfl, banded) in
        looks.iter().map(|(c, r, l, f, b)| (c, r, l, f, *b)).chain(outside.iter().map(|(c, r, l, f)| (c, r, l, f, false)))
    {
        let c = *c;
        let cell = sh.cell(c);
        // Only the quadrant's own cells (the first leg of the chain) draw corners; the overflow
        // neighbours keep the lookup they already needed and skip the parse.
        let in_quadrant = corners.len() < looks.len();
        corners.push(in_quadrant && !sh.show_formulas && cell.as_ref().and_then(cella_engine::cmd::formulas::number_stored_as_text).is_some());
        if let Some(picture) = sh.cell_pictures.get(&c) {
            crate::cell_pictures::paint(p, *rect, picture);
            continue;
        }
        let is_formula = cell.as_ref().is_some_and(|cell| cell.formula.is_some());
        // The same answer `Sheet::value` gives, without a second store lookup: a cell that holds
        // nothing of its own shows the dynamic array value spilled onto it, if any.
        let v = match &cell {
            Some(cell) if !cell.value.is_empty() || cell.formula.is_some() => cell.value.clone(),
            _ => sh.spilled(c).unwrap_or(Value::Empty),
        };
        if let Some(l) = cfl
            && let Some((frac, rgb, gradient)) = l.bar
        {
            let bar = Rect::from_min_size(pos2(rect.left() + 2.0, rect.top() + 2.0), vec2((rect.width() - 4.0) * frac, rect.height() - 4.0));
            let col = theme::color32(rgb);
            if gradient {
                let mut mesh = egui::Mesh::default();
                let light = Color32::from_rgb(
                    ((rgb[0] as u16 + 255 * 3) / 4) as u8,
                    ((rgb[1] as u16 + 255 * 3) / 4) as u8,
                    ((rgb[2] as u16 + 255 * 3) / 4) as u8,
                );
                let i = mesh.vertices.len() as u32;
                for (pt, cc) in [(bar.left_top(), col), (bar.right_top(), light), (bar.right_bottom(), light), (bar.left_bottom(), col)] {
                    mesh.colored_vertex(pt, cc);
                }
                mesh.add_triangle(i, i + 1, i + 2);
                mesh.add_triangle(i, i + 2, i + 3);
                p.add(mesh);
                p.rect_stroke(bar, 0.0, Stroke::new(1.0, col), StrokeKind::Inside);
            } else {
                p.rect_filled(bar, 0.0, col);
            }
        }
        let mut text_left = rect.left();
        if let Some(l) = cfl
            && let Some((set, idx)) = &l.icon
        {
            let r = Rect::from_min_size(pos2(rect.left() + 2.0, rect.center().y - 6.0 * z), vec2(12.0 * z, 12.0 * z));
            paint_cf_icon(p, r, set, *idx);
            text_left += 15.0 * z;
        }
        if lk.style.num_fmt.as_str() == "checkbox" && matches!(v, Value::Bool(_) | Value::Empty) {
            let s = (11.0 * z * 1.2).clamp(8.0, 24.0);
            let b = Rect::from_center_size(rect.center(), vec2(s, s));
            let on = v == Value::Bool(true);
            p.rect_filled(b, 2.0, if on { Color32::from_rgb(0x10, 0x7C, 0x41) } else { Color32::WHITE });
            p.rect_stroke(
                b,
                2.0,
                Stroke::new(1.0, if on { Color32::from_rgb(0x10, 0x7C, 0x41) } else { Color32::from_gray(110) }),
                StrokeKind::Inside,
            );
            if on {
                crate::icons::paint(p, b.shrink(1.5), crate::icons::Icon::Check, Color32::WHITE);
            }
            continue;
        }
        if cfl.as_ref().is_some_and(|l| l.hide_value) || v.is_empty() {
            continue;
        }
        // Align and clip header text inside the content area, away from the dropdown.
        let filter_space = sh.filter_button_space(c) * z;
        let text_rect = Rect::from_min_max(rect.min, pos2((rect.right() - filter_space).max(rect.left()), rect.bottom()));
        let rect = &text_rect;
        let st = &lk.style;
        let size = st.font.size * 96.0 / 72.0 * z;
        let fam = theme::cell_family(&st.font.name, st.font.bold, st.font.italic);
        // 宋体 has one regular face: its Bold and Italic are synthesised here, the way Windows
        // paints them; a family with real faces (等线) answers NONE and is drawn as it is.
        let synth = theme::cell_synthesis(&st.font.name, st.font.bold, st.font.italic);
        let font = FontId::new(size, fam);
        // Digits fit by the cell's own font and size, not the default 11pt (9pt marks in narrow columns).
        let char_w = zero_widths.of(p, &font);
        let avail_w = rect.right() - text_left;
        let (mut text, ncolor, numeric, fill_char) = display_text(wb, sh, c, &v, st, avail_w / z.max(0.1) * z, char_w);
        if sh.show_formulas && is_formula {
            text = crate::formula_locale::display(&text, crate::i18n::current(p.ctx()).formula_locale(), wb, si);
        }
        if text.is_empty() {
            continue;
        }
        let color = ncolor.unwrap_or(lk.text_color);
        let mut halign = match st.align.h {
            HAlign::General => match v {
                Value::Number(_) => HAlign::Right,
                Value::Bool(_) | Value::Error(_) => HAlign::Center,
                _ if numeric => HAlign::Right,
                _ => HAlign::Left,
            },
            h => painted_halign(h, geo.rtl),
        };
        let indent = st.align.indent as f32 * 9.0 * z;
        let pad = 2.5 * z;
        let rotated = st.align.rotation != 0 && st.align.rotation != 255;
        // Rotated text wraps along its own direction (below), not across the column width.
        if !rotated && (st.align.wrap || st.align.h == HAlign::Justify) {
            let wrap_w = (rect.width() - 2.0 * pad - indent).max(4.0);
            // Shaped wrapping for text the bidi/joining/mark engines can change, with each line
            // shaped on its own; printable ASCII keeps epaint's wrap, which is bit-identical.
            let direction = crate::text::base_direction(&text, sh.right_to_left);
            if let Some(lines) = engine.wrap(p.ctx(), &font, &text, direction, color, wrap_w) {
                // General-aligned text follows its own reading direction, as the one-line path
                // does: a right-to-left paragraph in a left-to-right sheet aligns right.
                if !geo.rtl
                    && st.align.h == HAlign::General
                    && !numeric
                    && halign == HAlign::Left
                    && engine.direction_of(p.ctx(), &font, &text, direction).is_some_and(|d| d.is_rtl())
                {
                    halign = HAlign::Right;
                }
                let total: f32 = lines.iter().map(|l| l.height()).sum();
                // The stack's ink box: first line's top to last line's bottom. Ink can leave
                // the first/last line's box (CJK), which `wrapped_cell_text_y` guards against.
                let ink_top = lines.first().map_or(0.0, |l| crate::text::galley_ink(&l.galley).0);
                let ink_bottom =
                    total - lines.last().map_or(0.0, |l| l.height()) + lines.last().map_or(0.0, |l| crate::text::galley_ink(&l.galley).1);
                let mut y = wrapped_cell_text_y(st.align.v, *rect, total, (ink_top, ink_bottom), z);
                let clip = p.with_clip_rect(rect.intersect(p.clip_rect()));
                for line in &lines {
                    // Each line is aligned on its own, as the LayoutJob's halign did: the shaped
                    // galley has no alignment of its own, so the whole line's width is taken off
                    // for right and half of it for centre.
                    let lw = line.galley.size().x;
                    let lx = match halign {
                        HAlign::Center | HAlign::CenterAcross => rect.center().x - lw / 2.0,
                        HAlign::Right => rect.right() - pad - lw,
                        _ => text_left + pad + indent,
                    };
                    line.paint_styled(&clip, pos2(lx, y), color, synth);
                    y += line.height();
                }
                continue;
            }
            let mut job = egui::text::LayoutJob::simple(text.clone(), font.clone(), color, wrap_w);
            job.halign = match halign {
                HAlign::Center | HAlign::CenterAcross => egui::Align::Center,
                HAlign::Right => egui::Align::RIGHT,
                _ => egui::Align::LEFT,
            };
            let galley = p.layout_job(job);
            let x = match halign {
                HAlign::Center | HAlign::CenterAcross => rect.center().x,
                HAlign::Right => rect.right() - pad,
                _ => text_left + pad + indent,
            };
            let y = wrapped_cell_text_y(st.align.v, *rect, galley.size().y, crate::text::galley_ink(&galley), z);
            crate::text::paint_galley(&p.with_clip_rect(rect.intersect(p.clip_rect())), pos2(x, y), &galley, font.size, color, synth);
            continue;
        }
        // Wrap Text off: Excel ignores the line breaks and draws the whole string on one line.
        let first_line = first_line(&text);
        // The fill position indexes `text`; move it back by the breaks removed before it.
        let fill_char = fill_char.map(|(ch, pos)| (ch, pos.saturating_sub(text.get(..pos).map_or(0, |s| s.matches(['\n', '\r']).count()))));
        // One line of shaped text: bidi runs in visual order, Arabic joined, Indic reordered. The
        // measure it carries is the width the line is drawn at, so the #### test, Shrink to fit
        // and overflow all agree with the drawing (and with AutoFit, which asks the same engine).
        let direction = crate::text::base_direction(&first_line, sh.right_to_left);
        let mut line = engine.line(p.ctx(), &font, &first_line, direction, color);
        // General-aligned text follows its own reading direction: right-to-left text aligns
        // right, as in Excel. Numbers and dates keep the alignment their format asks for, and a
        // right-to-left *sheet* already puts general text on the right once the grid is mirrored.
        if !geo.rtl
            && st.align.h == HAlign::General
            && !numeric
            && halign == HAlign::Left
            && line.shaped.as_ref().is_some_and(|s| s.base_direction.is_rtl())
        {
            halign = HAlign::Right;
        }
        let mut w = line.width;
        // The text `line` was laid out from: the cell's own first line, or the #### run or the
        // fill run that replaced it. The subpixel path redraws exactly those glyphs.
        let mut line_text: std::borrow::Cow<'_, str> = std::borrow::Cow::Borrowed(first_line.as_ref());
        // Shrink to fit: too-wide content is drawn in a smaller font so it fits the cell (or the
        // merged area): it neither spills, nor is clipped, nor turns into ####.
        let small = (st.align.shrink && !rotated && st.align.h != HAlign::Fill && fill_char.is_none())
            .then(|| shrink_font(p, engine, &first_line, &font, avail_w - 2.0 * pad - indent, direction))
            .flatten();
        let shrunk = small.is_some();
        let font = small.unwrap_or(font);
        if shrunk {
            line = engine.line(p.ctx(), &font, &first_line, direction, color);
            w = line.width;
        }
        // Numbers and dates never overflow: they show #### when too narrow.
        if !shrunk && (numeric || matches!(v, Value::Number(_))) && w > avail_w - 2.0 * pad && st.align.h != HAlign::Fill {
            let n = ((avail_w - 2.0 * pad) / char_w).floor().max(1.0) as usize;
            let hashes = "#".repeat(n);
            w = engine.measure(p.ctx(), &font, &hashes, direction);
            line = engine.line(p.ctx(), &font, &hashes, direction, color);
            line_text = std::borrow::Cow::Owned(hashes);
        }
        // Repeat fill (`*` in number formats) / Fill alignment.
        if let Some((ch, pos)) = fill_char
            && pos <= first_line.len()
        {
            let base_w = w;
            let cw = p.layout_no_wrap(ch.to_string(), font.clone(), color).size().x.max(1.0);
            let n = (((avail_w - 2.0 * pad) - base_w) / cw).floor().max(0.0) as usize;
            let mut s = first_line.to_string();
            if first_line.is_char_boundary(pos) {
                s.insert_str(pos, &ch.to_string().repeat(n));
            }
            line = engine.line(p.ctx(), &font, &s, direction, color);
            w = line.width;
            line_text = std::borrow::Cow::Owned(s);
        }
        // Center Across Selection: the text is centred over this cell and the empty cells to its right that also use it.
        let across_end = if halign == HAlign::CenterAcross && !rotated && in_merge(c).is_none() {
            center_across_end(c.col, c1 + 20, |col| {
                let n = CellRef::new(c.row, col);
                empty_ok(n) && wb.styles.get(sh.style_id(n)).align.h == HAlign::CenterAcross
            })
        } else {
            c.col
        };
        // Overflow into empty neighbours for text (not upright text, whose width is its line height).
        let mut clip = *rect;
        let overflows = !numeric && !matches!(v, Value::Number(_)) && st.align.rotation.abs() != 90 && w > rect.width() - 2.0 * pad;
        if filter_space == 0.0 && (overflows || across_end > c.col) && in_merge(c).is_none() {
            let mut right = rect.right();
            let mut left = rect.left();
            if across_end > c.col {
                right = geo.x(sh, across_end + 1);
            }
            if matches!(halign, HAlign::Left | HAlign::Center | HAlign::Justify) {
                let mut cc = c.col + 1;
                while right - rect.left() < w + 2.0 * pad && cc < MAX_COLS && empty_ok(CellRef::new(c.row, cc)) && cc <= c1 + 20 {
                    right = geo.x(sh, cc + 1);
                    cc += 1;
                }
            }
            if matches!(halign, HAlign::Right | HAlign::Center) {
                let mut cc = c.col;
                while rect.right() - left < w + 2.0 * pad && cc > 0 && empty_ok(CellRef::new(c.row, cc - 1)) && cc + 20 > c0 {
                    cc -= 1;
                    left = geo.x(sh, cc);
                }
            }
            clip = Rect::from_min_max(pos2(left, rect.top()), pos2(right, rect.bottom()));
            // Paint over the gridlines the text passes through. The patch is the sheet bg
            // (`grid_bg`) for plain cells; painting it over a banded cell would erase the
            // highlight. The patch is painted first as before, then the band rects of this row
            // that intersect it are repainted in band colour, so the band survives on those
            // cells while the rest of the patch still covers the gridlines under the text.
            // Rows with a band are sparse (`band_rows`), and only when the crosshair is on.
            if lk.fill.is_none() {
                let inner = Rect::from_min_max(pos2(clip.left() + 1.0, clip.top() + 0.5), pos2(clip.right() - 1.0, clip.bottom() - 1.0));
                let extra_l = Rect::from_min_max(inner.min, pos2(rect.left() + 1.0, inner.bottom()));
                let extra_r = Rect::from_min_max(pos2(rect.right() - 1.0, inner.top()), inner.max);
                let patches = [extra_l, extra_r];
                for patch in &patches {
                    if patch.width() <= 0.0 {
                        continue;
                    }
                    p.rect_filled(*patch, 0.0, t.grid_bg);
                    if let Some((_, runs)) = band_rows.binary_search_by_key(&c.row, |&(row, _)| row).ok().and_then(|i| band_rows.get(i)) {
                        // Runs are in ascending x: only the ones intersecting the patch matter.
                        let lo = runs.partition_point(|r| r.right() < patch.left());
                        let hi = runs.partition_point(|r| r.left() <= patch.right());
                        for run in runs.get(lo..hi).unwrap_or_default() {
                            let x = run.intersect(*patch);
                            if x.width() > 0.0 {
                                p.rect_filled(x, 0.0, t.crosshair_band);
                            }
                        }
                    }
                }
            }
        }
        let x = match halign {
            HAlign::CenterAcross => clip.center().x - w / 2.0,
            HAlign::Center | HAlign::Distributed => rect.center().x - w / 2.0,
            HAlign::Right => rect.right() - pad - w - indent,
            _ => text_left + pad + indent,
        };
        let gh = line.height();
        // The baseline inside the galley (subpixel text and the underline need it); where the line
        // *ink* goes is the alignment's business, not the cell font's.
        let baseline_in_galley = crate::text::galley_baseline(&line.galley);
        let y = cell_text_y(st.align.v, *rect, crate::text::galley_ink(&line.galley), z);
        let cp = p.with_clip_rect(clip.intersect(p.clip_rect()));
        if rotated {
            let angle = -(st.align.rotation as f32).to_radians();
            // Upright (±90°) wrapped text wraps to the row height: lines then stack across the column.
            let galley = if st.align.wrap && st.align.rotation.abs() == 90 {
                let job = egui::text::LayoutJob::simple(text.clone(), font.clone(), color, (rect.height() - 2.0 * pad).max(4.0));
                p.layout_job(job)
            } else {
                line.galley.clone()
            };
            let pos = rotated_text_pos(*rect, galley.size(), angle, painted_halign(st.align.h, geo.rtl), st.align.v, pad, indent);
            crate::text::paint_galley_rotated(&cp, pos, &galley, font.size, color, synth, angle);
        } else {
            // Subpixel cell text (crate::lcd): only where the background behind the glyphs is one
            // flat colour this cell painted itself, so the per-channel blend can be baked into the
            // patch. Overflow (a neighbour's fill under the glyphs), a data bar or a conditional
            // icon behind the text, and the rotated branch above all keep epaint's text shape.
            let decorated = cfl.as_ref().is_some_and(|l| l.bar.is_some() || l.icon.is_some());
            // The band eligibility was decided in the first pass and rides along on the chain
            // item; overflow neighbours outside the quadrant never band. The LCD path bakes the
            // band colour (the colour behind this glyph, as it does for a real fill).
            let cell_fill = if banded { Some(t.crosshair_band) } else { lk.fill };
            let bg = cell_bg(cell_fill, in_merge(c).is_some(), sheet_bg);
            let done = subpixel
                && !decorated
                && clip == *rect
                && lcd.paint_line(&cp, engine, &font, line_text.as_ref(), direction, pos2(x, y), baseline_in_galley, color, bg, synth, &line.galley);
            if !done {
                line.paint_styled(&cp, pos2(x, y), color, synth);
            }
        }
        let baseline = y + baseline_in_galley;
        match st.font.underline {
            Underline::None => {}
            Underline::Double | Underline::DoubleAccounting => {
                cp.line_segment([pos2(x, baseline + 1.0), pos2(x + w, baseline + 1.0)], Stroke::new(1.0, color));
                cp.line_segment([pos2(x, baseline + 3.0), pos2(x + w, baseline + 3.0)], Stroke::new(1.0, color));
            }
            _ => {
                cp.line_segment([pos2(x, baseline + 1.0), pos2(x + w, baseline + 1.0)], Stroke::new(1.0, color));
            }
        }
        if st.font.strike {
            cp.line_segment([pos2(x, y + gh * 0.55), pos2(x + w, y + gh * 0.55)], Stroke::new(1.0, color));
        }
    }
    // Note markers are worksheet data, not chrome: they are deferred until after the filter
    // buttons, so a button's surface can never sit on top of one.
    let mut comment_marks: Vec<([Pos2; 3], Color32)> = Vec::new();
    // Borders (over fills and text).
    for (i, (c, rect, lk, _, _)) in looks.iter().enumerate() {
        let b = &lk.style.borders;
        let merge = merges.iter().find(|m| m.start == *c);
        let edges = match merge {
            // A merged area's outline lives on the cells along each of its edges (Excel writes the
            // right edge on the last column's cells and the bottom edge on the last row's), so each
            // edge is drawn cell by cell from the cell it belongs to.
            Some(m) => merged_edges(wb, si, sh, geo, *m, *rect, (r0, r1), (c0, c1), &mut cache.cf),
            None => vec![
                (b.top, [rect.left_top(), rect.right_top()]),
                (b.bottom, [rect.left_bottom(), rect.right_bottom()]),
                (b.left, [rect.left_top(), rect.left_bottom()]),
                (b.right, [rect.right_top(), rect.right_bottom()]),
            ],
        };
        for (line, pts) in edges {
            if line.is_none() {
                continue;
            }
            let col = col32(line.color, wb, Color32::BLACK);
            paint_border(p, pts, line.style, col);
        }
        if !b.diag_down.is_none() {
            paint_border(p, [rect.left_top(), rect.right_bottom()], b.diag_down.style, col32(b.diag_down.color, wb, Color32::BLACK));
        }
        if !b.diag_up.is_none() {
            paint_border(p, [rect.left_bottom(), rect.right_top()], b.diag_up.style, col32(b.diag_up.color, wb, Color32::BLACK));
        }
        // Comment / note indicator.
        if let Some(cm) = sh.comments.get(c) {
            let tri_col = if cm.threaded { Color32::from_rgb(0x88, 0x55, 0xC8) } else { Color32::from_rgb(0xD0, 0x2E, 0x2E) };
            comment_marks.push((marker_points(*rect, z), tri_col));
        }
        // Background error checking: a number stored as text gets Excel's green corner (#1994),
        // answered by the text pass above (`corners`, in `looks` order) so no cell is looked up
        // twice a frame.
        if corners.get(i).copied().unwrap_or(false) {
            let s = 6.0 * z.max(0.7);
            p.add(egui::Shape::convex_polygon(
                vec![rect.left_top(), pos2(rect.left() + s, rect.top()), pos2(rect.left(), rect.top() + s)],
                t.error_check_green,
                Stroke::NONE,
            ));
        }
    }
    // Sparklines. Parsing and evaluating the source formula once per frame is far too slow, so the
    // drawn path is kept for as long as the document and the cell's size stay the same.
    for (i, sp) in sh.sparklines.iter().enumerate() {
        if !range.contains(sp.cell) {
            continue;
        }
        let rect = geo.cell_rect(sh, sp.cell).shrink(3.0);
        let size = (rect.width().to_bits(), rect.height().to_bits());
        if cache.spark_stale(i, size) {
            let vals: Vec<Option<f64>> = match cella_engine::calc::evaluate(wb, si, sp.cell, &sp.source) {
                Value::Array(a) => a.data.iter().map(Value::as_f64).collect(),
                v => vec![v.as_f64()],
            };
            let col = sp.color.resolve(&wb.theme).unwrap_or([0x2B, 0x7C, 0xD3]);
            let prims = cella_chart::render_sparkline(sp.kind, &vals, [col[0], col[1], col[2], 255], sp.markers, rect.width(), rect.height());
            cache.put_spark(i, size, prims);
        }
        if let Some(prims) = cache.spark(i) {
            crate::chartview::paint_prims(p, rect.min, prims, 1.0, None);
        }
    }
    // Filter buttons.
    let mut buttons: Vec<(CellRef, bool)> = Vec::new();
    if let Some(af) = &sh.autofilter {
        for col in af.range.start.col..=af.range.end.col {
            let active = af.criteria.iter().any(|(o, _)| af.range.start.col + o == col);
            buttons.push((CellRef::new(af.range.start.row, col), active));
        }
    }
    for tb in &sh.tables {
        if tb.filter_button && tb.header_row {
            for col in tb.range.start.col..=tb.range.end.col {
                let crit = tb.filter.iter().any(|(o, _)| tb.range.start.col + o == col);
                buttons.push((CellRef::new(tb.range.start.row, col), crit));
            }
        }
    }
    let hidden = sh.autofilter.as_ref().is_some_and(|af| (af.range.start.row..=af.range.end.row).any(|row| sh.is_row_hidden(row)));
    for (c, active) in buttons {
        if !range.contains(c) {
            continue;
        }
        // The fill actually behind the button: a workbook table header can be any colour, so the
        // theme's dim ink is not enough to tell the funnel apart from it.
        let looked = looks.iter().find(|looked| looked.0 == c);
        let looked_fill = looked.and_then(|l| l.2.fill.or_else(|| l.4.then_some(t.crosshair_band)));
        let bg = cell_bg(looked_fill, in_merge(c).is_some(), sheet_bg);
        let marker = looked.and_then(|looked| sh.comments.get(&c).map(|_| marker_corner(looked.1, z)));
        paint_filter_button(p, filter_button_rect(geo, sh, c), geo.cell_rect(sh, c), bg, marker, active, hidden);
    }
    // Notes are worksheet data: their markers go over the filter button's surface, never under it.
    for (points, color) in comment_marks {
        p.add(egui::Shape::convex_polygon(points.to_vec(), color, Stroke::NONE));
    }
}

pub fn filter_button_rect(geo: &Geo, sh: &Sheet, c: CellRef) -> Rect {
    let rect = geo.cell_rect(sh, c);
    // Keep the button within the same header slot that AutoFit reserves.
    let pad = 2.0 * geo.z;
    let s = (rect.height() - 4.0).clamp(10.0, 18.0).min((sh.filter_button_space(c) * geo.z - pad).max(0.0));
    Rect::from_min_size(pos2(rect.right() - s - pad, rect.bottom() - s - pad), vec2(s, s))
}

/// A Table column heading that shows the column's header name in place of its letters.
#[derive(Clone, Debug)]
pub struct TableHeading {
    pub col: u32,
    /// The table's header row, which the filter menu is keyed by.
    pub header_row: u32,
    pub name: String,
    /// The heading slot over the column (logical coordinates).
    pub rect: Rect,
    /// The filter button, when the table shows filter buttons.
    pub button: Option<Rect>,
    /// The column is filtered (the button shows the funnel).
    pub filtered: bool,
    /// Rows of this table are hidden right now: the header says so with a filled button and a rule.
    pub hidden: bool,
}

/// The Table whose header names replace the column letters: the one holding the active cell,
/// with its header row scrolled out of view and some of its rows still in view (Excel, #1423).
pub fn heading_table<'a>(geo: &Geo, sh: &'a Sheet, active: CellRef) -> Option<&'a cella_engine::model::Table> {
    // Page Layout view keeps the letters.
    if geo.paper.is_some() || geo.header_h <= 0.0 {
        return None;
    }
    let tb = sh.tables.iter().find(|t| t.header_row && t.range.contains(active))?;
    let header = tb.range.start.row;
    // A header row in the frozen rows is always on screen.
    if header < geo.fr {
        return None;
    }
    let top = geo.cells.top() + geo.frozen_h;
    let bottom = |r: u32| geo.y(sh, r) + sh.row_height(r) * geo.z;
    (bottom(header) <= top + 0.5 && bottom(tb.range.end.row) > top + 0.5).then_some(tb)
}

/// The headings of `heading_table`'s visible columns.
pub fn table_headings(geo: &Geo, sh: &Sheet, active: CellRef) -> Vec<TableHeading> {
    let Some(tb) = heading_table(geo, sh, active) else { return Vec::new() };
    let af = sh.autofilter.as_ref().filter(|af| af.range == tb.range);
    let mut out = Vec::new();
    for col in tb.range.start.col..=tb.range.end.col {
        let w = sh.col_width(col) * geo.z;
        let off = col - tb.range.start.col;
        let Some(column) = tb.columns.get(off as usize) else { continue };
        if w <= 0.0 {
            continue;
        }
        let rect = Rect::from_min_size(pos2(geo.x(sh, col), geo.head_top()), vec2(w, geo.header_h));
        // Clear of the 4-point column resize edge, and never wider than the column.
        let s = (rect.height() - 6.0).clamp(10.0, 16.0).min(w - 7.0);
        let button = (tb.filter_button && s > 0.0).then(|| Rect::from_min_size(pos2(rect.right() - s - 5.0, rect.center().y - s / 2.0), vec2(s, s)));
        let filtered = tb.filter.iter().any(|(o, _)| *o == off) || af.is_some_and(|af| af.criteria.iter().any(|(o, _)| *o == off));
        let hidden = (tb.range.start.row..=tb.range.end.row).any(|row| sh.is_row_hidden(row));
        out.push(TableHeading { col, header_row: tb.range.start.row, name: column.name.clone(), rect, button, filtered, hidden });
    }
    out
}

/// WCAG's minimum contrast for a graphical object — an icon, a rule, a marker — and the floor
/// every header mark in this file keeps.
const GRAPHIC_CONTRAST: f32 = 3.0;
/// How far the resting funnel steps back toward its header fill. Clamped by `filter_quiet_ink`
/// so it never crosses the graphic floor.
const QUIET_INK: f32 = 0.66;
/// How far the active header's fill leans toward the accent: enough to read as "here", little
/// enough that the header ink keeps its contrast.
const ACTIVE_HEADER_TINT: f32 = 0.12;

/// WCAG relative luminance of an opaque colour: 0 (black) to 1 (white).
fn luminance(c: Color32) -> f32 {
    let channel = |v: u8| {
        let v = f32::from(v) / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * channel(c.r()) + 0.7152 * channel(c.g()) + 0.0722 * channel(c.b())
}

/// WCAG contrast ratio between two opaque colours: 1.0 (identical) to 21.0 (black on white).
fn contrast(a: Color32, b: Color32) -> f32 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// `bg` moved `t` of the way to `ink`, solid: a mark stepped back toward the fill it sits on.
fn blend(bg: Color32, ink: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgb(mix(bg.r(), ink.r()), mix(bg.g(), ink.g()), mix(bg.b(), ink.b()))
}

/// The funnel's ink on the fill behind it: the theme's header ink when it reads there, black or
/// white chosen for that fill otherwise. A header fill is not always the theme's own — a workbook
/// table style can name any colour — and a grey theme ink on a dark blue table header disappears.
fn filter_ink(bg: Color32, t: &Tokens) -> Color32 {
    if contrast(t.header_text, bg) >= GRAPHIC_CONTRAST {
        return t.header_text;
    }
    // Whichever of black and white reads better: one of them always clears the floor. This is
    // the one literal ink in the header, and it is the same case as a chart label's (`ink_on`):
    // the fill is the workbook's, not a theme surface.
    if contrast(Color32::WHITE, bg) >= contrast(Color32::BLACK, bg) { Color32::WHITE } else { Color32::BLACK }
}

/// The resting funnel: the full ink stepped back toward the fill, never below the graphic floor.
fn filter_quiet_ink(bg: Color32, t: &Tokens) -> Color32 {
    let ink = filter_ink(bg, t);
    let quiet = blend(bg, ink, QUIET_INK);
    if contrast(quiet, bg) >= GRAPHIC_CONTRAST { quiet } else { ink }
}

/// How a header funnel is drawn: filled when a rule is set on this column, an outline at
/// rest. The shape carries the state, so it reads apart even where the accent cannot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FilterMarkShape {
    Filled,
    Outline,
}

/// One header funnel mark: its shape and the ink chosen against the fill behind it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct FilterMark {
    shape: FilterMarkShape,
    ink: Color32,
}

/// The mark for a button: a filtered column takes the filled funnel in the theme accent
/// whenever the accent reads on this fill (the full header ink otherwise, where a green
/// funnel on a dark blue table header would be a second invisible mark); a resting button
/// is the outline funnel stepped back toward its fill, full-strength under the pointer.
fn filter_mark(filtered: bool, hot: bool, bg: Color32, t: &Tokens) -> FilterMark {
    if filtered {
        let ink = if contrast(t.accent, bg) >= GRAPHIC_CONTRAST { t.accent } else { filter_ink(bg, t) };
        FilterMark { shape: FilterMarkShape::Filled, ink }
    } else if hot {
        FilterMark { shape: FilterMarkShape::Outline, ink: filter_ink(bg, t) }
    } else {
        FilterMark { shape: FilterMarkShape::Outline, ink: filter_quiet_ink(bg, t) }
    }
}

/// The funnel's design points (the `Icon::Filter` drawing, on its 16-unit grid) scaled
/// into `rect`: every point stays inside the rect, so the mark never strays toward the
/// header's sort or crosshair marks.
fn filter_shape_points(rect: Rect) -> [Pos2; 6] {
    let design = [(2.0, 3.0), (14.0, 3.0), (9.5, 8.5), (9.5, 13.5), (6.5, 12.0), (6.5, 8.5)];
    let at = |x: f32, y: f32| pos2(rect.left() + x / 16.0 * rect.width(), rect.top() + y / 16.0 * rect.height());
    design.map(|(x, y)| at(x, y))
}

/// The outline funnel: the same points stroked shut — the resting counterpart of the
/// filled `Icon::Filter`.
fn paint_filter_outline(p: &Painter, rect: Rect, ink: Color32) {
    let pts = filter_shape_points(rect);
    let mut closed: Vec<Pos2> = pts.to_vec();
    closed.push(pts[0]);
    p.add(egui::Shape::line(closed, Stroke::new(1.25, ink)));
}

/// The triangle a comment or note puts in its cell's top-right corner.
fn marker_points(cell: Rect, z: f32) -> [Pos2; 3] {
    let s = 6.0 * z.max(0.7);
    [cell.right_top(), pos2(cell.right(), cell.top() + s), pos2(cell.right() - s, cell.top())]
}

/// The corner a comment or note marker owns in `cell`.
fn marker_corner(cell: Rect, z: f32) -> Rect {
    let s = 6.0 * z.max(0.7);
    Rect::from_min_max(pos2(cell.right() - s, cell.top()), pos2(cell.right(), cell.top() + s))
}

/// A filter button's painted surface, cut out of a comment marker's corner. On a 20 px row the
/// button starts 2 px below the cell top and the marker is 6 px tall, so the two rectangles do
/// overlap: the chrome gives way, because the marker is worksheet data.
fn filter_surface(button: Rect, marker: Option<Rect>) -> [Rect; 2] {
    let Some(marker) = marker else { return [button, Rect::NOTHING] };
    let cut = button.intersect(marker);
    if !cut.is_positive() {
        return [button, Rect::NOTHING];
    }
    [Rect::from_min_max(button.min, pos2(cut.left(), button.bottom())), Rect::from_min_max(pos2(cut.left(), cut.bottom()), button.max)]
}

/// Paint `color` into the filter button's surface, rounding only the button's own corners: the
/// cut corner is under the marker anyway.
fn paint_filter_surface(p: &Painter, button: Rect, marker: Option<Rect>, color: Color32) {
    let cut = marker.is_some_and(|marker| button.intersect(marker).is_positive());
    let radius = |part: usize| match (cut, part) {
        (false, _) => egui::CornerRadius::same(2),
        (true, 0) => egui::CornerRadius { nw: 2, ne: 0, sw: 2, se: 0 },
        (true, _) => egui::CornerRadius { nw: 0, ne: 0, sw: 0, se: 2 },
    };
    for (i, part) in filter_surface(button, marker).into_iter().enumerate() {
        if part.is_positive() {
            p.rect_filled(part, radius(i), color);
        }
    }
}

/// A header's filter menu, in states that read apart at 100 % and on any header fill: the
/// outline funnel, stepped back toward its own fill, at rest; the filled funnel in the
/// theme accent when a rule is set on this column; and, while rows are hidden, the accent
/// wash and a rule under the cell — the funnel still filled only on the filtered column.
/// The ink comes from the fill actually behind the button, so a dark table header gets a
/// light funnel, and the shape (not ink alone) carries the filtered state.
fn paint_filter_button(p: &Painter, button: Rect, cell: Rect, bg: Color32, marker: Option<Rect>, filtered: bool, hidden: bool) {
    let t = Tokens::get(p.ctx());
    let ink = filter_ink(bg, &t);
    let hot = p.ctx().pointer_hover_pos().is_some_and(|pos| button.expand(2.0).contains(pos));
    let mark = filter_mark(filtered, hot, bg, &t);
    let icon_rect = button.shrink(1.5);
    let paint_mark = |p: &Painter, ink: Color32| match mark.shape {
        FilterMarkShape::Filled => crate::icons::paint(p, icon_rect, crate::icons::Icon::Filter, ink),
        FilterMarkShape::Outline => paint_filter_outline(p, icon_rect, ink),
    };
    if hidden {
        paint_filter_surface(p, button, marker, t.accent_soft);
        paint_mark(p, t.accent);
        let rule = Rect::from_min_size(pos2(cell.left(), cell.bottom() - 2.0), vec2(cell.width(), 2.0));
        p.rect_filled(rule, 0.0, t.accent);
        return;
    }
    if hot && !filtered {
        // A surface tinted from the header's own ink, not a grey chrome box: a workbook table
        // header can be any colour, and a token hover grey would fight it. The filtered
        // funnel needs no wash — its fill and accent already say so.
        paint_filter_surface(p, button, marker, blend(bg, ink, 0.18));
    }
    paint_mark(p, mark.ink);
}

/// The outline segments of merged area `m` drawn at `rect`: the top and left edges come from the
/// first row's and first column's cells, the bottom and right edges from the last row's and last
/// column's cells, one segment per visible cell (limited to the visible `rows` × `cols`).
#[allow(clippy::too_many_arguments)]
fn merged_edges(
    wb: &Workbook,
    si: usize,
    sh: &Sheet,
    geo: &Geo,
    m: RangeRef,
    rect: Rect,
    rows: (u32, u32),
    cols: (u32, u32),
    cf: &mut CfCache,
) -> Vec<(BorderLine, [Pos2; 2])> {
    let mut out = Vec::new();
    let (cs, ce) = (m.start.col.max(cols.0), m.end.col.min(cols.1));
    for col in cs..=ce {
        if sh.col_width(col) == 0.0 {
            continue;
        }
        let (x0, x1) = (geo.x(sh, col), geo.x(sh, col.saturating_add(1)));
        let top = look(wb, si, sh, CellRef::new(m.start.row, col), cf).0.style.borders.top;
        let bottom = look(wb, si, sh, CellRef::new(m.end.row, col), cf).0.style.borders.bottom;
        out.push((top, [pos2(x0, rect.top()), pos2(x1, rect.top())]));
        out.push((bottom, [pos2(x0, rect.bottom()), pos2(x1, rect.bottom())]));
    }
    let (rs, re) = (m.start.row.max(rows.0), m.end.row.min(rows.1));
    for row in rs..=re {
        if sh.row_height(row) == 0.0 {
            continue;
        }
        let (y0, y1) = (geo.y(sh, row), geo.y(sh, row.saturating_add(1)));
        let left = look(wb, si, sh, CellRef::new(row, m.start.col), cf).0.style.borders.left;
        let right = look(wb, si, sh, CellRef::new(row, m.end.col), cf).0.style.borders.right;
        out.push((left, [pos2(rect.left(), y0), pos2(rect.left(), y1)]));
        out.push((right, [pos2(rect.right(), y0), pos2(rect.right(), y1)]));
    }
    out
}

/// The smaller font that makes `text` fit in `room` points of width (Shrink to fit), or `None`
/// when it already fits at its own size.
fn shrink_font(
    p: &Painter,
    engine: &crate::text::GridText,
    text: &str,
    font: &FontId,
    room: f32,
    direction: cella_engine::core::text::Direction,
) -> Option<FontId> {
    let natural = engine.measure(p.ctx(), font, text, direction);
    let room = room.max(1.0);
    if natural.is_nan() || natural <= room {
        return None;
    }
    // Glyph advances don't scale exactly linearly (rounding), so leave a little slack.
    let size = (font.size * room / natural * 0.97).max(1.0);
    Some(FontId::new(size, font.family.clone()))
}

pub(crate) fn paint_border(p: &Painter, pts: [Pos2; 2], style: BorderStyle, col: Color32) {
    let w = style.width();
    let (a, b) = (pts[0], pts[1]);
    match style {
        BorderStyle::Double => {
            let horiz = (a.y - b.y).abs() < 0.5;
            let off = if horiz { vec2(0.0, 1.5) } else { vec2(1.5, 0.0) };
            p.line_segment([a - off, b - off], Stroke::new(1.0, col));
            p.line_segment([a + off, b + off], Stroke::new(1.0, col));
        }
        BorderStyle::Dashed
        | BorderStyle::MediumDashed
        | BorderStyle::DashDot
        | BorderStyle::MediumDashDot
        | BorderStyle::DashDotDot
        | BorderStyle::MediumDashDotDot
        | BorderStyle::SlantDashDot => {
            p.extend(egui::Shape::dashed_line(&[a, b], Stroke::new(w, col), 4.0, 2.0));
        }
        BorderStyle::Dotted | BorderStyle::Hair => {
            p.extend(egui::Shape::dotted_line(&[a, b], col, 2.0, w * 0.5));
        }
        _ => {
            p.line_segment([a, b], Stroke::new(w, col));
        }
    }
}

fn paint_cf_icon(p: &Painter, r: Rect, set: &str, idx: usize) {
    let n = cella_engine::cf::icon_count(set);
    let palette3 = [Color32::from_rgb(0xD1, 0x3B, 0x2F), Color32::from_rgb(0xF2, 0xB8, 0x2E), Color32::from_rgb(0x2E, 0x9E, 0x4F)];
    let col = if n <= 3 {
        palette3.get(idx).copied().unwrap_or(Color32::GRAY)
    } else {
        let t = idx as f32 / (n - 1).max(1) as f32;
        Color32::from_rgb(
            (0xD1 as f32 * (1.0 - t) + 0x2E as f32 * t) as u8,
            (0x3B as f32 * (1.0 - t) + 0x9E as f32 * t) as u8,
            (0x2F as f32 * (1.0 - t) + 0x4F as f32 * t) as u8,
        )
    };
    let lower = set.to_ascii_lowercase();
    if lower.contains("arrow") {
        let c = r.center();
        let s = r.width() / 2.0;
        let pts = if idx + 1 == n {
            vec![pos2(c.x, c.y - s), pos2(c.x + s, c.y + 0.1 * s), pos2(c.x - s, c.y + 0.1 * s)]
        } else if idx == 0 {
            vec![pos2(c.x, c.y + s), pos2(c.x - s, c.y - 0.1 * s), pos2(c.x + s, c.y - 0.1 * s)]
        } else {
            vec![pos2(c.x + s, c.y), pos2(c.x - 0.1 * s, c.y - s), pos2(c.x - 0.1 * s, c.y + s)]
        };
        p.add(egui::Shape::convex_polygon(pts, col, Stroke::NONE));
    } else if lower.contains("rating") || lower.contains("quarter") {
        p.circle_stroke(r.center(), r.width() / 2.0 - 0.5, Stroke::new(1.0, Color32::GRAY));
        let frac = idx as f32 / (n - 1).max(1) as f32;
        p.rect_filled(
            Rect::from_min_size(pos2(r.left() + 2.0, r.bottom() - 2.0 - (r.height() - 4.0) * frac), vec2(r.width() - 4.0, (r.height() - 4.0) * frac)),
            1.0,
            Color32::from_rgb(0x2B, 0x7C, 0xD3),
        );
    } else {
        p.circle_filled(r.center(), r.width() / 2.0 - 0.5, col);
    }
}

/// Where the active cell is on screen: the whole merged cell when it is part of one.
fn active_rect(geo: &Geo, sh: &Sheet, sel: &cella_engine::Selection) -> Rect {
    match sh.merge_at(sel.active) {
        Some(m) => geo.range_rect(sh, m),
        None => geo.cell_rect(sh, sel.active),
    }
}

/// The rectangles shaded for a selection: every area except the active cell, which stays clear so
/// it is plain where typing goes. A single selected cell has no fill.
pub fn selection_fill(geo: &Geo, sh: &Sheet, sel: &cella_engine::Selection) -> Vec<Rect> {
    selection_fill_where(geo, sh, sel, |_| true)
}

/// `selection_fill` for the areas `keep` accepts (a frozen pane draws only the areas it shows).
fn selection_fill_where(geo: &Geo, sh: &Sheet, sel: &cella_engine::Selection, keep: impl Fn(&RangeRef) -> bool) -> Vec<Rect> {
    if sel.is_single_cell() {
        return vec![];
    }
    let active = active_rect(geo, sh, sel);
    let area = |r: &RangeRef| geo.range_rect(sh, *r);
    sel.ranges.iter().filter(|r| keep(r)).flat_map(|r| rect_around(area(r), active)).collect()
}

/// `area` without `hole`: the strips above and below the hole, then what is left beside it. The
/// selection fill is translucent, so the active cell can't be cleared by painting over it; the
/// pieces never overlap for the same reason. Pieces with no size, or whose numbers aren't finite,
/// are dropped.
fn rect_around(area: Rect, hole: Rect) -> impl Iterator<Item = Rect> {
    // `intersect` takes the sane side of a NaN, which would make a broken hole cover the area.
    let hole = if hole.is_finite() { area.intersect(hole) } else { Rect::NOTHING };
    let parts = if hole.is_positive() {
        [
            Rect::from_min_max(area.min, pos2(area.max.x, hole.min.y)),
            Rect::from_min_max(pos2(area.min.x, hole.max.y), area.max),
            Rect::from_min_max(pos2(area.min.x, hole.min.y), pos2(hole.min.x, hole.max.y)),
            Rect::from_min_max(pos2(hole.max.x, hole.min.y), pos2(area.max.x, hole.max.y)),
        ]
    } else {
        [area, Rect::NOTHING, Rect::NOTHING, Rect::NOTHING]
    };
    parts.into_iter().filter(|r| r.is_positive() && r.is_finite())
}

/// True when `r` covers at least one cell of the pane that shows `rows` x `cols` (inclusive).
/// The panes of a frozen sheet share one coordinate system, so a range that lives only in the
/// scrolling pane would otherwise be drawn over the frozen pane as well.
fn range_in_pane(r: RangeRef, rows: (u32, u32), cols: (u32, u32)) -> bool {
    r.start.row <= rows.1 && r.end.row >= rows.0 && r.start.col <= cols.1 && r.end.col >= cols.0
}

/// The four sides of a `width` wide outline centred on `rect`, cut to `clip` (a little beyond it).
///
/// A stroked rectangle that spans a whole column (20 million points tall) loses its precision in
/// the tessellator and its left and right sides vanish; sides filled from rectangles that stay
/// near the viewport do not. Sides wholly outside `clip` are left out.
pub(crate) fn outline_bands(rect: Rect, width: f32, clip: Rect) -> Vec<Rect> {
    if !rect.is_finite() || !clip.is_finite() {
        return Vec::new();
    }
    let h = width / 2.0;
    let clip = clip.expand(width * 2.0);
    let sides = [
        Rect::from_min_max(pos2(rect.left() - h, rect.top() - h), pos2(rect.left() + h, rect.bottom() + h)),
        Rect::from_min_max(pos2(rect.right() - h, rect.top() - h), pos2(rect.right() + h, rect.bottom() + h)),
        Rect::from_min_max(pos2(rect.left() - h, rect.top() - h), pos2(rect.right() + h, rect.top() + h)),
        Rect::from_min_max(pos2(rect.left() - h, rect.bottom() - h), pos2(rect.right() + h, rect.bottom() + h)),
    ];
    sides.into_iter().map(|s| s.intersect(clip)).filter(|s| s.is_finite() && s.width() > 0.0 && s.height() > 0.0).collect()
}

/// A band the clip cuts on its outer side — the selection outline at the very top of the
/// cells area, where only the inside half of the band survives — keeps its full `width`
/// inside the clip instead. Interior bands are untouched, and a band that lies wholly
/// outside the clip on that side is left alone (the painter clips it away regardless).
/// Only the band's thickness dimension is adjusted: a horizontal band at the clip's top
/// edge grows downward, a vertical band at its left edge grows rightward, and so on.
pub(crate) fn band_full_width_at_clip(band: Rect, clip: Rect, width: f32) -> Rect {
    if !band.is_finite() || !clip.is_finite() || !width.is_finite() || width <= 0.0 {
        return band;
    }
    if band.height() <= band.width() {
        if band.top() < clip.top() && band.bottom() > clip.top() {
            Rect::from_min_max(pos2(band.left(), clip.top()), pos2(band.right(), clip.top() + width))
        } else if band.bottom() > clip.bottom() && band.top() < clip.bottom() {
            Rect::from_min_max(pos2(band.left(), clip.bottom() - width), pos2(band.right(), clip.bottom()))
        } else {
            band
        }
    } else if band.left() < clip.left() && band.right() > clip.left() {
        Rect::from_min_max(pos2(clip.left(), band.top()), pos2(clip.left() + width, band.bottom()))
    } else if band.right() > clip.right() && band.left() < clip.right() {
        Rect::from_min_max(pos2(clip.right() - width, band.top()), pos2(clip.right(), band.bottom()))
    } else {
        band
    }
}

/// Snap a filled rect outward to whole physical pixels, so an axis-aligned fill covers
/// every pixel it touches at full strength instead of spreading its edge over partial
/// pixels (at 125% a 2 pt band is 2.5 px and its far edge otherwise lands mid-pixel,
/// reading as a thin, light line). This is the identity only when every edge already lies
/// on a physical pixel boundary — at an integer pixels-per-point a fractional edge still
/// snaps outward by up to a pixel; non-finite input passes through unchanged.
pub(crate) fn snap_rect_outward_px(rect: Rect, pixels_per_point: f32) -> Rect {
    if !rect.is_finite() || !pixels_per_point.is_finite() || pixels_per_point <= 0.0 {
        return rect;
    }
    let ppp = pixels_per_point;
    Rect::from_min_max(
        pos2((rect.left() * ppp).floor() / ppp, (rect.top() * ppp).floor() / ppp),
        pos2((rect.right() * ppp).ceil() / ppp, (rect.bottom() * ppp).ceil() / ppp),
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn paint_selection(
    p: &Painter,
    geo: &Geo,
    sh: &Sheet,
    sel: &cella_engine::Selection,
    t: &Tokens,
    app: &SheetApp,
    rows: (u32, u32),
    cols: (u32, u32),
) {
    let outline = geo.range_rect(sh, sel.current());
    // Fill all areas except the active cell.
    for rect in selection_fill_where(geo, sh, sel, |r| range_in_pane(*r, rows, cols)) {
        p.rect_filled(rect, 0.0, t.sel_fill);
    }
    let active_range = sh.merge_at(sel.active).unwrap_or_else(|| RangeRef::cell(sel.active));
    let active = active_rect(geo, sh, sel);
    let active_here = range_in_pane(active_range, rows, cols);
    let cur_here = range_in_pane(sel.current(), rows, cols);
    // The copied range's border is the marching dashes painted at the end of this function; a solid
    // outline under the same colour would hide them (and Excel drops the fill handle while ants are
    // on the copied range, because a drag from there means something else).
    let copied_here = selection_is_copied(app, sel);
    // Editing a formula: outline its references instead of the selection.
    if let Some(ed) = &app.editor
        && ed.is_formula()
    {
        let origin = app.session.active().and_then(|d| d.wb.sheet(ed.sheet)).map_or(sh.name.as_str(), |o| o.name.as_str());
        for (_, _, r, sheet, idx) in crate::editor::formula_refs(&ed.text) {
            if !crate::editor::ref_is_on_sheet(sheet.as_deref(), origin, &sh.name) {
                continue;
            }
            if !range_in_pane(r, rows, cols) {
                continue;
            }
            let rr = geo.range_rect(sh, r);
            let col = REF_COLORS[idx];
            p.rect_filled(rr, 0.0, col.gamma_multiply(0.12));
            p.rect_stroke(rr, 0.0, Stroke::new(1.5, col), StrokeKind::Inside);
            for corner in [rr.left_top(), rr.right_top(), rr.left_bottom(), rr.right_bottom()] {
                p.rect_filled(Rect::from_center_size(corner, vec2(4.0, 4.0)), 0.0, col);
            }
        }
    }
    if cur_here && !copied_here {
        let clip = p.clip_rect();
        let ppp = p.pixels_per_point();
        for side in outline_bands(outline.expand(0.5), 2.0, clip) {
            // At the cells area's edge the clip would keep only the inside half of the
            // band (the A1 top edge read as a 0.5 pt sliver), and at fractional scales
            // the band's far edge lands mid-pixel; keep the full width, snapped outward
            // to whole physical pixels so every covered pixel is full-strength.
            let side = snap_rect_outward_px(band_full_width_at_clip(side, clip, 2.0), ppp);
            p.rect_filled(side, 0.0, t.sel_border);
        }
    }
    if active_here && sel.ranges.len() > 1 {
        p.rect_stroke(active, 0.0, Stroke::new(1.0, t.sel_border), StrokeKind::Inside);
    }
    // Fill handle (bottom-right of the current area). Page Layout paints it here,
    // clipped to the page content rect by the caller; Normal view paints it once
    // over the panes in paint_panes (see there).
    if geo.paper.is_some() && app.editor.is_none() && !copied_here && range_in_pane(RangeRef::cell(sel.current().end), rows, cols) {
        let h = Rect::from_center_size(outline.right_bottom(), vec2(6.0, 6.0));
        paint_fill_handle_square(p, h, t);
    }
    // The previews arrive over 90 ms rather than popping in: a target outline at full weight on
    // the first pixel of movement reads as if the drop had already happened. Reduced motion
    // paints them at full weight immediately.
    let preview = preview_weight(crate::now_ms() - app.grid.drag_at, app.ui.reduce_motion);

    // Fill-handle drag preview: only the cells beyond the source will be written.
    if let crate::grid::Drag::Fill { target: Some(tr), .. } = &app.grid.drag
        && let Some(write) = fill_write_range(sel.current(), *tr)
        && range_in_pane(write, rows, cols)
    {
        let rr = geo.range_rect(sh, write);
        p.extend(egui::Shape::dashed_line(
            &[rr.left_top(), rr.right_top(), rr.right_bottom(), rr.left_bottom(), rr.left_top()],
            Stroke::new(1.5, Color32::from_gray(90).gamma_multiply(preview)),
            4.0,
            3.0,
        ));
    }
    if let crate::grid::Drag::Move { to: Some(to), .. } = &app.grid.drag {
        let moved = moved_range(sel.current(), *to);
        if moved != sel.current() && range_in_pane(moved, rows, cols) {
            let rr = geo.range_rect(sh, moved);
            // A wash, not a lid: the cells' contents show through. The same range drives the
            // floating label and the release, so what is previewed is where the cells go.
            p.rect_filled(rr, 0.0, t.sel_fill.gamma_multiply(0.75 * preview));
            p.rect_stroke(rr, 0.0, Stroke::new(2.0, t.accent.gamma_multiply(preview)), StrokeKind::Inside);
            // WPS (wps-detail-parity §还没对照完的 1) also ghosts the moving cells' own
            // contents at the landing place, translucent, so the drop reads as "these values
            // go there" before the release — the wash alone would show the destination's
            // cells, not the cargo. Capped: past 256 non-empty cells the wash and the label
            // carry the preview, as a whole-column drag would otherwise paint a sheet of text.
            let src = sel.current();
            let dr = to.row as i64 - src.start.row as i64;
            let dc = to.col as i64 - src.start.col as i64;
            let mut painted = 0usize;
            'ghost: for r in src.start.row..=src.end.row {
                for c in src.start.col..=src.end.col {
                    if painted >= 256 {
                        break 'ghost;
                    }
                    let from = CellRef::new(r, c);
                    let value = sh.value(from);
                    let text = value.display();
                    if text.is_empty() {
                        continue;
                    }
                    let at = CellRef::new(
                        (r as i64 + dr).clamp(0, i64::from(MAX_ROWS) - 1) as u32,
                        (c as i64 + dc).clamp(0, i64::from(MAX_COLS) - 1) as u32,
                    );
                    let rect = geo.cell_rect(sh, at);
                    if !rect.intersects(geo.rect) {
                        continue;
                    }
                    painted += 1;
                    let font = theme::ui_font(12.0 * geo.z);
                    let ink = t.text.gamma_multiply(0.55 * preview);
                    let galley = p.layout_no_wrap(text, font, ink);
                    let x = if value.is_number() { rect.right() - galley.size().x - 2.0 } else { rect.left() + 2.0 };
                    let pos = pos2(x, rect.bottom() - galley.size().y - 1.0);
                    p.with_clip_rect(rect.shrink(1.0)).galley(pos, galley, ink);
                }
            }
        }
    }
    if let crate::grid::Drag::MoveCols { before: Some(before), .. } = &app.grid.drag {
        let x = geo.x(sh, *before);
        p.line_segment([pos2(x, geo.rect.top()), pos2(x, geo.rect.bottom())], Stroke::new(3.0, t.accent.gamma_multiply(preview)));
    }
    // The fill-options button at the filled range's corner (WPS/Excel): shown only while
    // the selection is still that range at the revision the fill produced.
    if let Some(fo) = app.grid.fill_options
        && fill_options_shown(app, sel, fo)
        && range_in_pane(RangeRef::cell(fo.target.end), rows, cols)
    {
        let rect = fill_options_button_rect(geo, sh, fo.target);
        p.rect_filled(rect, 5.0, t.menu_bg);
        p.rect_stroke(rect.shrink(0.5), 5.0, Stroke::new(1.0, t.text_dim), StrokeKind::Inside);
        icons::paint(p, rect.shrink(3.0), Icon::More, t.text);
    }
    // What the last undo, redo or paste touched, for a fifth of a second. One rectangle when it
    // fits on screen, a marker at its corner when it does not: a million-row range has no visible
    // border, and tinting the whole viewport would say "something happened somewhere".
    if let Some(flash) = &app.grid.flash {
        let age = crate::now_ms() - flash.at;
        if age < FLASH_MS {
            let left = (1.0 - (age / FLASH_MS) as f32).clamp(0.0, 1.0);
            let alpha = left * left;
            let rect = geo.range_rect(sh, flash.range);
            match flash_kind(rect, geo.rect) {
                FlashKind::Range => {
                    // Amber, not the selection's green: the restored range is *also* the
                    // selection, and the same colour would say nothing had changed.
                    p.rect_filled(rect, 0.0, FLASH_COLOR.gamma_multiply(0.30 * alpha));
                    p.rect_stroke(rect, 0.0, Stroke::new(2.0, FLASH_COLOR.gamma_multiply(alpha)), StrokeKind::Inside);
                }
                FlashKind::Marker => {
                    let m = Rect::from_center_size(rect.left_top() + vec2(11.0, 11.0), vec2(22.0, 22.0));
                    p.rect_filled(m, 4.0, FLASH_COLOR.gamma_multiply(0.9 * alpha));
                }
            }
            p.ctx().request_repaint_after(std::time::Duration::from_millis(16));
        }
    }

    // Marching ants around the copied range.
    if let Some(clip) = &app.session.clipboard
        && app.session.active().is_some_and(|d| d.uid == clip.doc_uid && d.wb.active_sheet == clip.sheet)
        && range_in_pane(clip.range, rows, cols)
    {
        // A multi-area copy marks each area as selected.
        let areas = if clip.areas.is_empty() { std::slice::from_ref(&clip.range) } else { clip.areas.as_slice() };
        // The dashes march: the offset moves at 16 px a second, so a 4-on/4-off border walks one
        // whole dash every half second. Reduced motion keeps the border and stops the walk.
        let offset = ants_offset(crate::now_ms(), app.ui.reduce_motion);
        for area in areas {
            let rr = geo.range_rect(sh, *area).expand(0.5);
            let pts = [rr.left_top(), rr.right_top(), rr.right_bottom(), rr.left_bottom(), rr.left_top()];
            p.extend(egui::Shape::dashed_line_with_offset(&pts, Stroke::new(2.0, t.sel_border), &[4.0], &[4.0], offset));
        }
    }
}

/// The gap between the drop label and the target it describes.
const DROP_HINT_GAP: f32 = 6.0;
/// Clearance between the label and the edge of the pane it may occupy.
const DROP_HINT_EDGE: f32 = 4.0;
/// Clearance from the pointer, so the hint never sits under the hand doing the drag.
const DROP_HINT_POINTER_CLEARANCE: f32 = 4.0;
/// The hint's padding around its text.
const DROP_HINT_PAD: egui::Margin = egui::Margin::symmetric(6, 3);

/// The range a border drag lands on with its grab cell at `to`.
fn moved_range(src: RangeRef, to: CellRef) -> RangeRef {
    RangeRef::new(to, to.offset_clamped(src.height() as i64 - 1, src.width() as i64 - 1))
}

/// The part of a drop target that is visible, and the pane with the largest part of it. A target
/// scrolled under frozen rows or columns has no visible part; the label is not shown for it.
fn visible_drop_target(geo: &Geo, sh: &Sheet, target: RangeRef) -> Option<(Rect, Rect)> {
    let target_rect = geo.range_rect(sh, target);
    let mut visible: Option<Rect> = None;
    let mut bounds: Option<Rect> = None;
    let mut largest = 0.0;
    for pane in geo.range_panes(target) {
        let pane = pane.intersect(geo.cells);
        let piece = target_rect.intersect(pane);
        if piece.width() <= 0.0 || piece.height() <= 0.0 {
            continue;
        }
        visible = Some(visible.map_or(piece, |rect: Rect| rect.union(piece)));
        let area = piece.area();
        if bounds.is_none() || area > largest {
            largest = area;
            bounds = Some(pane);
        }
    }
    Some((visible?, bounds?))
}

/// Where the label sits outside `target`: above then below, flipping sides when either edge has no
/// room, clamped into `bounds` and kept clear of the pointer. `None` when the pane has no room.
fn drop_hint_position(target: Rect, pointer: Option<Pos2>, bounds: Rect, size: egui::Vec2) -> Option<Pos2> {
    let bounds = bounds.shrink(DROP_HINT_EDGE);
    if bounds.width() < size.x || bounds.height() < size.y {
        return None;
    }
    let pointer = pointer.map(|p| Rect::from_center_size(p, vec2(1.0, 1.0)).expand(DROP_HINT_POINTER_CLEARANCE));
    let candidates = [
        pos2(target.left(), target.top() - DROP_HINT_GAP - size.y),
        pos2(target.right() - size.x, target.top() - DROP_HINT_GAP - size.y),
        pos2(target.left(), target.bottom() + DROP_HINT_GAP),
        pos2(target.right() - size.x, target.bottom() + DROP_HINT_GAP),
        pos2(target.left() - DROP_HINT_GAP - size.x, target.top()),
        pos2(target.right() + DROP_HINT_GAP, target.top()),
        pos2(target.left() - DROP_HINT_GAP - size.x, target.bottom() - size.y),
        pos2(target.right() + DROP_HINT_GAP, target.bottom() - size.y),
    ];
    for at in candidates {
        let at = pos2(at.x.clamp(bounds.left(), bounds.right() - size.x), at.y.clamp(bounds.top(), bounds.bottom() - size.y));
        let rect = Rect::from_min_size(at, size);
        if rect.intersects(target) || pointer.is_some_and(|p| rect.intersects(p)) {
            continue;
        }
        return Some(at);
    }
    None
}

/// The moving/copying or filling label shown beside a drag. It names the cells the release will
/// change, follows the live modifier where one changes the command, and is drawn above the sheet
/// without taking the pointer from the drag. The border drag's target is its destination; a fill's
/// target is the whole source-plus-extension area, while the label names only the written part.
fn paint_drag_hint(app: &SheetApp, ui: &egui::Ui, geo: &Geo, sh: &Sheet, sel: &cella_engine::Selection, t: &Tokens) {
    let src = sel.current();
    let (target, named, template) = match &app.grid.drag {
        Drag::Move { to: Some(to), .. } => {
            if *to == src.start {
                return;
            }
            let target = moved_range(src, *to);
            let template = if ui.input(|i| i.modifiers.command) { "Copy to {}" } else { "Move to {}" };
            (target, target, template)
        }
        Drag::Fill { target: Some(target), menu, .. } => {
            let Some(write) = fill_write_range(src, *target) else { return };
            let template = if *menu {
                "Release to choose fill mode {}"
            } else if fill_drag_mode(ui.input(|i| i.modifiers.command)) == "alternate" {
                "Alternate fill {}"
            } else {
                "AutoFill {}"
            };
            (*target, write, template)
        }
        _ => return,
    };
    let Some((visible, bounds)) = visible_drop_target(geo, sh, target) else { return };
    let visible = geo.mirror_rect(visible);
    let bounds = geo.mirror_rect(bounds);
    let label = crate::widgets::tr(ui, template).replace("{}", &named.a1());
    let font = theme::ui_font(12.0);
    let galley = ui.painter().layout_no_wrap(label.clone(), font.clone(), t.text);
    let size = galley.size() + vec2(f32::from(DROP_HINT_PAD.left) * 2.0 + 2.0, f32::from(DROP_HINT_PAD.top) * 2.0 + 2.0);
    let pointer = ui.input(|i| i.pointer.interact_pos().or(i.pointer.hover_pos()));
    let Some(at) = drop_hint_position(visible, pointer, bounds, size) else { return };
    egui::Area::new(egui::Id::unique("cella.drag_drop_hint")).order(egui::Order::Tooltip).constrain(false).interactable(false).fixed_pos(at).show(
        ui.ctx(),
        |ui| {
            egui::Frame::new().fill(t.menu_bg).stroke(Stroke::new(1.0, t.input_border)).corner_radius(4.0).inner_margin(DROP_HINT_PAD).show(
                ui,
                |ui| {
                    ui.add(egui::Label::new(egui::RichText::new(label).font(font).color(t.text)).extend());
                },
            );
        },
    );
}

/// How a row or column header reads: the plain strip, one crossed by the selection, or the one
/// holding the active cell — the point the correction line starts from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HeaderState {
    Idle,
    Selected,
    Active,
}

impl HeaderState {
    fn of(selected: bool, active: bool) -> HeaderState {
        if active {
            HeaderState::Active
        } else if selected {
            HeaderState::Selected
        } else {
            HeaderState::Idle
        }
    }

    /// The fill behind the header's letters. The active header leans toward the accent, so its
    /// fill, the selection fill and the outline read as one line instead of three unrelated marks.
    fn fill(self, t: &Tokens) -> Color32 {
        match self {
            HeaderState::Idle => t.header_bg,
            HeaderState::Selected => t.header_sel_bg,
            HeaderState::Active => blend(t.header_sel_bg, t.accent, ACTIVE_HEADER_TINT),
        }
    }

    fn ink(self, t: &Tokens) -> Color32 {
        match self {
            HeaderState::Idle => t.header_text,
            HeaderState::Selected | HeaderState::Active => t.header_sel_text,
        }
    }

    /// The active header draws the rule; a header merely crossed by the selection does not.
    fn draws_rule(self) -> bool {
        self == HeaderState::Active
    }
}

/// A rule that reads on `fill`: the selection outline's own ink when it clears the graphic floor
/// (so the header's rule and the outline are one line), the accent when the outline does not read
/// on a dark header, and the funnel's ink otherwise (high contrast paints yellow on yellow).
fn header_rule_color(t: &Tokens, fill: Color32) -> Color32 {
    [t.sel_border, t.accent].into_iter().find(|ink| contrast(*ink, fill) >= GRAPHIC_CONTRAST).unwrap_or_else(|| filter_ink(fill, t))
}

/// The 2 px rule a header draws where it meets the grid: a whole-line selection keeps its rule (as
/// before), and the active header in a range selection gets one at the selection outline's weight,
/// so the header and the outline are the same line. Plain and merely selected headers draw none.
fn header_rule(state: HeaderState, full: bool, t: &Tokens) -> Option<Stroke> {
    if full {
        Some(Stroke::new(2.0, header_rule_color(t, t.header_all_bg)))
    } else if state.draws_rule() {
        Some(Stroke::new(2.0, header_rule_color(t, state.fill(t))))
    } else {
        None
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn paint_headers(
    p: &Painter,
    geo: &Geo,
    sh: &Sheet,
    sel: &cella_engine::Selection,
    t: &Tokens,
    quads: &[((u32, u32), (u32, u32), Rect)],
    headings: &[TableHeading],
    crosshair: Option<&Crosshair>,
) {
    let font = theme::ui_font(heading_font_size(geo.z));
    let active = sel.active;
    // Header rules are painted after the strip's own 1 px edge: drawn first they lose half their
    // width to it (a 2 px rule and a 1 px line share the same edge).
    let mut rules: Vec<(Painter, [Pos2; 2], Stroke)> = Vec::new();
    // The headers' own area: inside the outline bands.
    let r = Rect::from_min_max(pos2(geo.head_left(), geo.head_top()), geo.rect.max);
    let top = Rect::from_min_max(pos2(geo.cells.left(), r.top()), pos2(r.right(), geo.cells.top()));
    let left = Rect::from_min_max(pos2(r.left(), geo.cells.top()), pos2(geo.cells.left(), r.bottom()));
    p.rect_filled(top, 0.0, t.header_bg);
    p.rect_filled(left, 0.0, t.header_bg);
    let bounds = sel.bounds();
    let col_sel = |c: u32| sel.ranges.iter().any(|x| c >= x.start.col && c <= x.end.col);
    let row_sel = |rr: u32| sel.ranges.iter().any(|x| rr >= x.start.row && rr <= x.end.row);
    let full_col = |c: u32| sel.ranges.iter().any(|x| x.is_full_cols() && c >= x.start.col && c <= x.end.col);
    let full_row = |rr: u32| sel.ranges.iter().any(|x| x.is_full_rows() && rr >= x.start.row && rr <= x.end.row);
    let _ = bounds;
    // Hidden columns and rows leave a double divider where they sit, as in Excel.
    let hidden_mark = Stroke::new(1.0, t.header_text.gamma_multiply(0.6));
    // A filter that is hiding rows marks its range in the gutter too: the numbers take the accent
    // and a 2 px rule runs down the inner edge, beside the double line a hidden row already draws.
    // The header's funnel says which column; this says which block.
    let filter_range = sh
        .autofilter
        .as_ref()
        .filter(|af| (af.range.start.row..=af.range.end.row).any(|row| sh.is_row_hidden(row)))
        .map(|af| (af.range.start.row, af.range.end.row));
    let mut done_cols = std::collections::HashSet::new();
    let mut done_rows = std::collections::HashSet::new();
    for (rows, cols, clip) in quads {
        let pc = p.with_clip_rect(Rect::from_min_max(pos2(clip.left(), top.top()), pos2(clip.right(), top.bottom())));
        if cols.0 <= cols.1 {
            for c in cols.0..=cols.1 {
                if !done_cols.insert((c, clip.left() as i32)) {
                    continue;
                }
                let w = sh.col_width(c) * geo.z;
                if w <= 0.0 {
                    continue;
                }
                let x = geo.x(sh, c);
                let cr = Rect::from_min_size(pos2(x, top.top()), vec2(w, top.height()));
                let state = HeaderState::of(col_sel(c), c == active.col);
                let full = full_col(c);
                let fill = if full { t.header_all_bg } else { state.fill(t) };
                if state != HeaderState::Idle || full {
                    pc.rect_filled(cr, 0.0, fill);
                }
                if let Some(stroke) = header_rule(state, full, t) {
                    rules.push((pc.clone(), [pos2(cr.left(), cr.bottom() - 1.0), pos2(cr.right(), cr.bottom() - 1.0)], stroke));
                }
                pc.line_segment([pos2(cr.right() - 0.5, cr.top() + 3.0), pos2(cr.right() - 0.5, cr.bottom())], Stroke::new(1.0, t.header_line));
                let (before, after) = hidden_around(c, |i| sh.col_width(i));
                for x in [before.then_some(cr.left()), after.then_some(cr.right())].into_iter().flatten() {
                    for dx in [-1.5, 1.5] {
                        pc.line_segment([pos2(x + dx, cr.top() + 3.0), pos2(x + dx, cr.bottom())], hidden_mark);
                    }
                }
                let color = state.ink(t);
                match headings.iter().find(|h| h.col == c) {
                    Some(h) => {
                        // The name is cut off at the button, as a cell's text is at its neighbour.
                        let end = h.button.map_or(cr.right(), |b| b.left()) - 2.0;
                        let room = Rect::from_min_max(cr.min, pos2(end.max(cr.left()), cr.bottom())).intersect(pc.clip_rect());
                        let pad = 4.0 * (geo.z / DISPLAY_SCALE).max(0.75);
                        pc.with_clip_rect(room).text(pos2(cr.left() + pad, cr.center().y), Align2::LEFT_CENTER, &h.name, font.clone(), color);
                        if let Some(b) = h.button {
                            paint_filter_button(&pc, b, cr, fill, None, h.filtered, h.hidden);
                        }
                    }
                    None => {
                        pc.text(cr.center(), Align2::CENTER_CENTER, col_to_letters(c), font.clone(), color);
                    }
                }
                if crosshair.is_some_and(|xh| xh.col == c) {
                    let k = (geo.z / DISPLAY_SCALE).max(0.75);
                    let w = (cr.width() * 0.35).clamp(6.0, 24.0 * k);
                    let r = Rect::from_min_max(pos2(cr.center().x - w / 2.0, cr.bottom() - 3.0 * k), pos2(cr.center().x + w / 2.0, cr.bottom()));
                    pc.rect_filled(r, 1.0, t.crosshair_tick);
                }
            }
        }
        let pr = p.with_clip_rect(Rect::from_min_max(pos2(left.left(), clip.top()), pos2(left.right(), clip.bottom())));
        if rows.0 <= rows.1 {
            for rr in rows.0..=rows.1 {
                if !done_rows.insert((rr, clip.top() as i32)) {
                    continue;
                }
                let h = sh.row_height(rr) * geo.z;
                if h <= 0.0 {
                    continue;
                }
                let y = geo.y(sh, rr);
                let cr = Rect::from_min_size(pos2(left.left(), y), vec2(left.width(), h));
                let state = HeaderState::of(row_sel(rr), rr == active.row);
                let full = full_row(rr);
                let fill = if full { t.header_all_bg } else { state.fill(t) };
                if state != HeaderState::Idle || full {
                    pr.rect_filled(cr, 0.0, fill);
                }
                if let Some(stroke) = header_rule(state, full, t) {
                    rules.push((pr.clone(), [pos2(cr.right() - 1.0, cr.top()), pos2(cr.right() - 1.0, cr.bottom())], stroke));
                }
                pr.line_segment([pos2(cr.left() + 3.0, cr.bottom() - 0.5), pos2(cr.right(), cr.bottom() - 0.5)], Stroke::new(1.0, t.header_line));
                let (before, after) = hidden_around(rr, |i| sh.row_height(i));
                for y in [before.then_some(cr.top()), after.then_some(cr.bottom())].into_iter().flatten() {
                    for dy in [-1.5, 1.5] {
                        pr.line_segment([pos2(cr.left() + 3.0, y + dy), pos2(cr.right(), y + dy)], hidden_mark);
                    }
                }
                let filtered_row = filter_range.is_some_and(|(a, b)| rr >= a && rr <= b);
                if filtered_row && !row_sel(rr) {
                    pr.line_segment([pos2(cr.right() - 1.0, cr.top()), pos2(cr.right() - 1.0, cr.bottom())], Stroke::new(2.0, t.accent));
                }
                let color = if filtered_row && state == HeaderState::Idle { t.accent } else { state.ink(t) };
                pr.text(cr.center(), Align2::CENTER_CENTER, (rr as u64 + 1).to_string(), font.clone(), color);
                if crosshair.is_some_and(|xh| xh.row == rr) {
                    let k = (geo.z / DISPLAY_SCALE).max(0.75);
                    let w = 3.0 * k;
                    let h = (cr.height() * 0.35).clamp(4.0, 18.0 * k);
                    let r = Rect::from_min_max(pos2(cr.right() - w, cr.center().y - h / 2.0), pos2(cr.right(), cr.center().y + h / 2.0));
                    pr.rect_filled(r, 1.0, t.crosshair_tick);
                }
            }
        }
    }
    // Corner (select all) and edges.
    let corner = Rect::from_min_max(r.min, geo.cells.min);
    p.rect_filled(corner, 0.0, t.header_bg);
    let tri = vec![
        pos2(corner.right() - 3.0, corner.top() + 5.0),
        pos2(corner.right() - 3.0, corner.bottom() - 3.0),
        pos2(corner.left() + 7.0, corner.bottom() - 3.0),
    ];
    p.add(egui::Shape::convex_polygon(tri, filter_quiet_ink(t.header_bg, t), Stroke::NONE));
    p.line_segment([pos2(r.left(), geo.cells.top() - 0.5), pos2(r.right(), geo.cells.top() - 0.5)], Stroke::new(1.0, t.header_line));
    p.line_segment([pos2(geo.cells.left() - 0.5, r.top()), pos2(geo.cells.left() - 0.5, r.bottom())], Stroke::new(1.0, t.header_line));
    // Now the selected and active headers' rules: over the 1 px edge they share with the grid, so
    // the header's fill and the line that meets the selection read as one mark.
    for (painter, points, stroke) in rules {
        painter.line_segment(points, stroke);
    }
}

/// Whether the line before / after visible line `i` is hidden (zero size), so its header edges
/// get the hidden marker. Line 0 has nothing before it.
fn hidden_around(i: u32, size: impl Fn(u32) -> f32) -> (bool, bool) {
    (i > 0 && size(i - 1) <= 0.0, i < u32::MAX && size(i + 1) <= 0.0)
}

#[cfg(test)]
mod header_paint_tests {
    use super::*;

    /// Every fill a header can put a mark on: the strip itself, a selected header, the active
    /// header, a whole-column selection, and a workbook table header's own fill — the sample
    /// table's dark blue, where the theme's dim funnel ink used to vanish.
    fn header_fills(t: &Tokens) -> [(&'static str, Color32); 8] {
        [
            ("idle", HeaderState::Idle.fill(t)),
            ("selected", HeaderState::Selected.fill(t)),
            ("active", HeaderState::Active.fill(t)),
            ("whole column", t.header_all_bg),
            ("table header", Color32::from_rgb(0x15, 0x60, 0x82)),
            // Mid tones are where a luminance-threshold choice gives up: the ink is measured.
            ("mid blue", Color32::from_rgb(0x00, 0xB0, 0xFF)),
            ("bright blue", Color32::from_rgb(0x00, 0xC0, 0xFF)),
            ("mid grey", Color32::from_rgb(0x80, 0x80, 0x80)),
        ]
    }

    #[test]
    fn the_active_header_reads_apart_from_the_selected_one() {
        assert_eq!(HeaderState::of(false, false), HeaderState::Idle);
        assert_eq!(HeaderState::of(true, false), HeaderState::Selected);
        // The active cell always sits inside a selected area; the active state wins.
        assert_eq!(HeaderState::of(true, true), HeaderState::Active);
        assert_eq!(HeaderState::of(false, true), HeaderState::Active);
        for t in [Tokens::light(), Tokens::dark(), Tokens::high_contrast()] {
            assert_ne!(HeaderState::Active.fill(&t), HeaderState::Selected.fill(&t), "the active header has its own fill");
            // Only the active header draws the rule, at the selection outline's weight.
            assert!(header_rule(HeaderState::Idle, false, &t).is_none());
            assert!(header_rule(HeaderState::Selected, false, &t).is_none());
            assert_eq!(header_rule(HeaderState::Active, false, &t).map(|s| s.width), Some(2.0));
            for state in [HeaderState::Idle, HeaderState::Selected, HeaderState::Active] {
                assert_eq!(header_rule(state, true, &t).map(|s| s.width), Some(2.0), "a whole-column selection keeps its rule");
            }
        }
    }

    /// G: the focus-crosshair tick is painted only on the active header, on top of
    /// `HeaderState::Active.fill(t)` (the real blended active fill, not a copy of the formula).
    /// WCAG graphical contrast needs 3:1 there for all three themes.
    #[test]
    fn crosshair_tick_reads_on_the_active_header_fill() {
        for t in [Tokens::light(), Tokens::dark(), Tokens::high_contrast()] {
            let active_fill = HeaderState::Active.fill(&t);
            let ratio = contrast(t.crosshair_tick, active_fill);
            assert!(ratio >= GRAPHIC_CONTRAST, "crosshair tick on active header {ratio:.2}:1");
        }
    }

    #[test]
    fn every_header_ink_reads_on_its_own_fill() {
        for t in [Tokens::light(), Tokens::dark(), Tokens::high_contrast()] {
            let active_fill = HeaderState::Active.fill(&t);
            for ink in [HeaderState::Active.ink(&t), HeaderState::Selected.ink(&t)] {
                let ratio = contrast(ink, active_fill);
                assert!(ratio >= GRAPHIC_CONTRAST, "active header ink {ratio:.2}:1");
            }
            for (state, fill) in [
                (HeaderState::Idle, HeaderState::Idle.fill(&t)),
                (HeaderState::Selected, HeaderState::Selected.fill(&t)),
                (HeaderState::Active, active_fill),
            ] {
                if let Some(rule) = header_rule(state, false, &t) {
                    let ratio = contrast(rule.color, fill);
                    assert!(ratio >= GRAPHIC_CONTRAST, "active header rule {ratio:.2}:1");
                }
            }
            if let Some(rule) = header_rule(HeaderState::Selected, true, &t) {
                let ratio = contrast(rule.color, t.header_all_bg);
                assert!(ratio >= GRAPHIC_CONTRAST, "whole-column rule {ratio:.2}:1");
            }
        }
    }

    /// The bug: on the sample's dark blue table header the funnel took its ink from the theme
    /// alone and disappeared. The ink is chosen against the fill, so the mark reads on any header.
    #[test]
    fn the_funnel_reads_on_a_dark_table_header() {
        let blue = Color32::from_rgb(0x15, 0x60, 0x82);
        for t in [Tokens::light(), Tokens::dark(), Tokens::high_contrast()] {
            let full = contrast(filter_ink(blue, &t), blue);
            assert!(full >= GRAPHIC_CONTRAST, "full funnel on the table header {full:.2}:1");
            let quiet = contrast(filter_quiet_ink(blue, &t), blue);
            assert!(quiet >= GRAPHIC_CONTRAST, "resting funnel on the table header {quiet:.2}:1");
            let filtered = contrast(filter_mark(true, false, blue, &t).ink, blue);
            assert!(filtered >= GRAPHIC_CONTRAST, "filtered funnel on the table header {filtered:.2}:1");
        }
    }

    #[test]
    fn the_funnel_and_its_quiet_state_read_on_every_header_fill() {
        for t in [Tokens::light(), Tokens::dark(), Tokens::high_contrast()] {
            for (name, bg) in header_fills(&t) {
                let full = contrast(filter_ink(bg, &t), bg);
                let quiet = contrast(filter_quiet_ink(bg, &t), bg);
                assert!(full >= GRAPHIC_CONTRAST, "{name}: full funnel {full:.2}:1");
                assert!(quiet >= GRAPHIC_CONTRAST, "{name}: resting funnel {quiet:.2}:1");
                // A filtered header reads as the fuller mark; the quiet state is never stronger.
                assert!(full >= quiet, "{name}: {full:.2} vs {quiet:.2}");
                let filtered = contrast(filter_mark(true, false, bg, &t).ink, bg);
                assert!(filtered >= GRAPHIC_CONTRAST, "{name}: filtered funnel {filtered:.2}:1");
            }
        }
    }

    /// Regression (05): a filtered column's mark differs from the resting one in shape
    /// (filled funnel vs outline) and takes the theme accent whenever the accent reads on
    /// the fill — on light, dark and high-contrast headers and on coloured table headers —
    /// and the funnel's ink always stays inside its button, clear of sort/crosshair marks.
    #[test]
    fn a_filtered_header_mark_differs_in_shape_and_theme_colour() {
        for t in [Tokens::light(), Tokens::dark(), Tokens::high_contrast()] {
            for (name, bg) in header_fills(&t) {
                let resting = filter_mark(false, false, bg, &t);
                let filtered = filter_mark(true, false, bg, &t);
                assert_ne!(resting.shape, filtered.shape, "{name}: filtered must not share the resting shape");
                assert_eq!(filtered.shape, FilterMarkShape::Filled, "{name}");
                assert_eq!(resting.shape, FilterMarkShape::Outline, "{name}");
                let ratio = contrast(filtered.ink, bg);
                assert!(ratio >= GRAPHIC_CONTRAST, "{name}: filtered funnel {ratio:.2}:1");
                if contrast(t.accent, bg) >= GRAPHIC_CONTRAST {
                    assert_eq!(filtered.ink, t.accent, "{name}: filtered funnel takes the theme accent");
                }
            }
        }
        for side in [10.0_f32, 16.0, 18.0] {
            let icon_rect = Rect::from_min_size(pos2(100.0, 50.0), vec2(side, side)).shrink(1.5);
            for pt in filter_shape_points(icon_rect) {
                assert!(icon_rect.contains(pt), "funnel point {pt:?} stays inside {icon_rect:?}");
            }
        }
    }

    #[test]
    fn the_select_all_corner_triangle_reads_on_the_header() {
        for t in [Tokens::light(), Tokens::dark(), Tokens::high_contrast()] {
            let ratio = contrast(filter_quiet_ink(t.header_bg, &t), t.header_bg);
            assert!(ratio >= GRAPHIC_CONTRAST, "corner triangle {ratio:.2}:1");
        }
    }

    /// A note's marker owns the cell's top-right corner, and on a default 20 px row the filter
    /// button (2 px in from the bottom and right, 16 px tall) overlaps that corner. Chrome must
    /// not paint there: the button's surface is cut out of the marker's corner, and the marker is
    /// painted after the button.
    #[test]
    fn a_note_marker_keeps_its_corner_clear_of_the_filter_button() {
        let cell = Rect::from_min_size(pos2(100.0, 50.0), vec2(64.0, 20.0));
        let button = Rect::from_min_size(pos2(cell.right() - 18.0, cell.bottom() - 18.0), vec2(16.0, 16.0));
        let corner = marker_corner(cell, 1.0);
        assert!(button.intersects(corner), "the 20 px row is why the button has to give way");
        for part in filter_surface(button, Some(corner)) {
            assert!(!part.intersects(corner.shrink(0.01)), "no button paint inside the marker's corner: {part:?}");
            if part.is_positive() {
                assert!(button.contains_rect(part), "the surface stays inside the button: {part:?}");
            }
        }
        // A tall row keeps the button clear of the marker, so its surface is the whole button.
        let tall = Rect::from_min_size(pos2(100.0, 50.0), vec2(64.0, 44.0));
        let tall_button = Rect::from_min_size(pos2(tall.right() - 20.0, tall.bottom() - 20.0), vec2(18.0, 18.0));
        assert_eq!(filter_surface(tall_button, Some(marker_corner(tall, 1.0))), [tall_button, Rect::NOTHING]);
        assert_eq!(filter_surface(button, None), [button, Rect::NOTHING]);
        // The marker's triangle covers exactly that corner.
        let pts = marker_points(cell, 1.0);
        assert_eq!(pts[0], cell.right_top());
        assert!((pts[1].x - cell.right()).abs() < 1e-4 && (pts[1].y - (cell.top() + 6.0)).abs() < 1e-4);
        assert!((pts[2].x - (cell.right() - 6.0)).abs() < 1e-4 && (pts[2].y - cell.top()).abs() < 1e-4);
    }

    /// The sample's Growth (H4) sits in a 44 px table-header row at 2×: a 12 px marker corner and
    /// an 18 px filter button two zoomed pixels in from the edges. They do not touch there — the
    /// tight 4×4 overlap only happens on a default 20 px row (the test above).
    #[test]
    fn the_sample_table_header_keeps_its_note_clear_of_the_filter_button() {
        let cell = Rect::from_min_size(pos2(1350.0, 569.0), vec2(88.0, 44.0));
        let corner = marker_corner(cell, 2.0);
        let button = Rect::from_min_size(pos2(cell.right() - 22.0, cell.bottom() - 22.0), vec2(18.0, 18.0));
        assert!(cell.contains_rect(corner), "the marker stays inside the header cell");
        assert!(!button.intersects(corner), "a tall header row keeps the button away from the marker");
        assert_eq!(filter_surface(button, Some(corner)), [button, Rect::NOTHING]);
        // A right triangle with its legs on the cell's top and right edges: nothing is cut off.
        let pts = marker_points(cell, 2.0);
        assert_eq!(pts[0], cell.right_top());
        assert!((pts[1].y - (cell.top() + 12.0)).abs() < 1e-4 && (pts[1].x - cell.right()).abs() < 1e-4);
        assert!((pts[2].x - (cell.right() - 12.0)).abs() < 1e-4 && (pts[2].y - cell.top()).abs() < 1e-4);
    }
}

// ------------------------------------------------------------------ interaction

/// The toast shown while an object is dragged: its size, or its position.
///
/// The noun goes through the catalog on its own, not the whole sentence, so a chart reads "图表"
/// here the way it does in the ribbon and the Format pane.
fn object_toast(kind: &str, f: &crate::chartview::Frame, moving: bool, language: crate::i18n::Language) -> String {
    let name = language.tr(object_name(kind));
    if moving {
        // "Chart at 10, 20": the words are in the template, the number is the drag's.
        language
            .tr("{object} at {x}, {y}")
            .replace("{object}", name)
            .replace("{x}", &f.x.round().to_string())
            .replace("{y}", &f.y.round().to_string())
    } else {
        // A size is a noun and two numbers in every language ("Chart 120 × 60"), so only the
        // noun comes from the catalog and no template without a word is catalogued.
        format!("{name} {:.0} × {:.0}", f.w.round(), f.h.round())
    }
}

/// The object kind as the interface names it: the catalog's English key, translated by the caller.
fn object_name(kind: &str) -> &'static str {
    match kind {
        "chart" => "Chart",
        "image" => "Picture",
        "slicer" | "pivotSlicer" => "Slicer",
        "timeline" => "Timeline",
        _ => "Shape",
    }
}

/// Decide after interaction so drag start and release use the new state in the same frame.
fn update_cursor(app: &mut SheetApp, ui: &egui::Ui, resp: &egui::Response, geo: &Geo, sh: &Sheet, wb: &Workbook) {
    if app.text_box_editor.is_some() || app.grid.hf_edit.is_some() {
        return;
    }
    let ctx = ui.ctx();
    let pointer = ctx.input(|i| i.pointer.clone());
    let pos = pointer.interact_pos().or(pointer.hover_pos()).map(|p| geo.mirror_pos(p));
    let in_cells = pos.is_some_and(|p| geo.in_cells(p));
    let (freeze_cols, freeze_rows) = freeze_handles(geo);
    // Hover bookkeeping also serves cell notes, independently of who owns the cursor.
    if resp.hovered()
        && let Some(p) = pos
        && !freeze_cols.contains(p)
        && !freeze_rows.contains(p)
        && !matches!(app.grid.drag, Drag::Freeze { .. })
    {
        app.grid.hover_cell = in_cells.then(|| geo.cell_at(sh, p));
    }
    // Draw tools own the cursor over cells, including while recording a stroke.
    if !app.session.draw_tool.is_empty() && in_cells {
        ctx.set_cursor_icon(CursorIcon::Crosshair);
        return;
    }
    // A held drag owns the cursor even outside the grid; a press below egui's threshold still
    // has Drag::None and uses hover. A click can briefly leave a drag state after release.
    if resp.dragged() && pointer.primary_down() {
        let cursor = match app.grid.drag {
            Drag::None => None,
            Drag::Select => Some(CursorIcon::Cell),
            Drag::Rows(_) | Drag::Cols(_) => Some(CursorIcon::Default),
            Drag::Fill { .. } => Some(CursorIcon::Crosshair),
            Drag::Move { .. } | Drag::MoveCols { .. } => Some(CursorIcon::Move),
            Drag::ResizeCol { .. } => Some(CursorIcon::ResizeColumn),
            Drag::ResizeRow { .. } => Some(CursorIcon::ResizeRow),
            Drag::Freeze { cols, .. } => Some(if cols { CursorIcon::ResizeHorizontal } else { CursorIcon::ResizeVertical }),
            Drag::Object(ref d) => Some(d.handle.map_or(CursorIcon::Move, |h| h.cursor(geo.rtl))),
            Drag::Timeline(ref d) => {
                Some(if d.grab == crate::slicer_view::TimelineGrab::Move { CursorIcon::Move } else { CursorIcon::ResizeHorizontal })
            }
        };
        if let Some(cursor) = cursor {
            ctx.set_cursor_icon(cursor);
            return;
        }
    }
    if !resp.hovered() {
        return;
    }
    let Some(p) = pos else { return };
    // A timeline's handles and selected band are draggable and say so with their cursor; the
    // caption, the unit and the rest of the frame stay cell cursor.
    if app.grid.drag == Drag::None
        && let Some(icon) = crate::slicer_view::timeline_cursor(app, geo, sh, wb, p)
    {
        ctx.set_cursor_icon(icon);
        return;
    }
    if freeze_cols.contains(p) || freeze_rows.contains(p) {
        let cols = freeze_cols.contains(p);
        ctx.set_cursor_icon(if cols { CursorIcon::ResizeHorizontal } else { CursorIcon::ResizeVertical });
        if app.grid.drag == Drag::None && !pointer.any_down() {
            let tip = if cols { "Drag to freeze columns" } else { "Drag to freeze rows" };
            resp.clone().on_hover_text_at_pointer(crate::i18n::current(ctx).tr(tip));
        }
        return;
    }
    let in_col_header = p.y < geo.cells.top() && p.y >= geo.head_top() && p.x >= geo.cells.left();
    let in_row_header = p.x < geo.cells.left() && p.x >= geo.head_left() && p.y >= geo.cells.top();
    let sel = app.session.active().map(|d| d.selection.clone()).unwrap_or_default();
    let cur_rect = geo.range_rect(sh, sel.current());
    let handle = Rect::from_center_size(cur_rect.right_bottom(), vec2(9.0, 9.0));
    let border_panes = geo.range_panes(sel.current());
    let on_handle = fill_handle_hit(geo, sh, &sel, handle, p);
    let on_cur_border = on_border(cur_rect, p) && border_panes.iter().any(|r| r.contains(p));
    // A timeline shows no resize handles (it has no move command), so it must not show their cursors either.
    let selected_object = crate::chartview::hit(app, geo, sh, p).filter(|&(kind, id, _)| kind != "timeline" && app.selected_chart == Some(id));
    let handle = selected_object.and_then(|(_, _, rect)| crate::chartview::handle_at(rect, p));
    if app.grid.drag == Drag::None
        && let Some(h) = handle
    {
        ctx.set_cursor_icon(h.cursor(geo.rtl));
    } else if (in_col_header && col_edge(geo, sh, p.x).is_some()) || (in_row_header && row_edge(geo, sh, p.y).is_some()) {
        let near_col_edge = in_col_header && col_edge(geo, sh, p.x).is_some();
        // Just past a hidden column or row, Excel shows a split cursor: dragging or
        // double-clicking there unhides it.
        let hidden = app.grid.drag == Drag::None
            && if near_col_edge { hidden_col_edge(geo, sh, p.x).is_some() } else { hidden_row_edge(geo, sh, p.y).is_some() };
        match pointer.hover_pos() {
            Some(at) if hidden => paint_split_cursor(ctx, at, near_col_edge),
            _ => ctx.set_cursor_icon(if near_col_edge { CursorIcon::ResizeColumn } else { CursorIcon::ResizeRow }),
        }
    } else if on_handle && app.editor.is_none() {
        ctx.set_cursor_icon(CursorIcon::Crosshair);
        if app.grid.drag == Drag::None && !pointer.any_down() {
            resp.clone().on_hover_text_at_pointer(crate::widgets::tr(ui, "Drag to fill cells. Drag from inside a cell to select a range."));
        }
    } else if in_cells && app.editor.is_none() && on_cur_border {
        ctx.set_cursor_icon(CursorIcon::Move);
    } else if in_cells {
        ctx.set_cursor_icon(CursorIcon::Cell);
    } else if in_col_header {
        let col = geo.col_at(sh, p.x);
        let selected = sel.ranges.len() == 1 && sel.current().is_full_cols() && sel.current().contains(CellRef::new(0, col));
        ctx.set_cursor_icon(if selected { CursorIcon::Move } else { CursorIcon::Default });
    }
}

fn interact(app: &mut SheetApp, ui: &mut egui::Ui, resp: &egui::Response, geo: &Geo, sh: &Sheet, wb: &Workbook) {
    // Text selection and editing must not also move the object or edit worksheet cells.
    if app.text_box_editor.is_some() || app.grid.hf_edit.is_some() {
        return;
    }
    // H: while the Data Validation list picker owns the sheet, grid pointer handling must not
    // change the real selection, start a fill/move/resize drag, or edit a cell (list_pick.rs).
    if app.dialog.as_ref().is_some_and(|d| d.list_pick.is_some()) {
        return;
    }
    let ctx = ui.ctx().clone();
    // Enter/Space synthesize egui clicks; only real pointer clicks use sheet coordinates.
    let primary_clicked = resp.clicked_by(egui::PointerButton::Primary);
    let pointer = ctx.input(|i| i.pointer.clone());
    let mods = ctx.input(|i| i.modifiers);
    // Hit-testing works in logical coordinates (see `Geo::rtl`).
    let pos = pointer.interact_pos().or(pointer.hover_pos()).map(|p| geo.mirror_pos(p));
    let in_cells = pos.is_some_and(|p| geo.in_cells(p));
    let in_col_header = pos.is_some_and(|p| p.y < geo.cells.top() && p.y >= geo.head_top() && p.x >= geo.cells.left());
    let in_row_header = pos.is_some_and(|p| p.x < geo.cells.left() && p.x >= geo.head_left() && p.y >= geo.cells.top());
    let in_corner = pos.is_some_and(|p| p.x < geo.cells.left() && p.y < geo.cells.top() && p.x >= geo.head_left() && p.y >= geo.head_top());
    let sel = app.session.active().map(|d| d.selection.clone()).unwrap_or_default();
    let cur_rect = geo.range_rect(sh, sel.current());
    let handle = Rect::from_center_size(cur_rect.right_bottom(), vec2(9.0, 9.0));
    // The move border only reacts in the panes where it is painted, not over the frozen
    // rows/columns that a scrolled selection lies under. The fill handle is painted as an
    // overlay square centred on the selection corner, which can sit on a freeze boundary,
    // so it reacts anywhere on that square.
    let border_panes = geo.range_panes(sel.current());
    let on_handle = |p: Pos2| fill_handle_hit(geo, sh, &sel, handle, p);
    let on_cur_border = |p: Pos2| on_border(cur_rect, p) && border_panes.iter().any(|r| r.contains(p));

    let (freeze_cols, freeze_rows) = freeze_handles(geo);
    // Draw tab tools: the pen records a stroke, the eraser deletes ink under the pointer.
    if !app.session.draw_tool.is_empty() && in_cells {
        ctx.set_cursor_icon(CursorIcon::Crosshair);
        if app.session.draw_tool == "pen" {
            if let Some(p) = pos
                && resp.dragged()
            {
                // Through the cell under the pointer, so frozen panes and pages map right.
                let c = geo.cell_at(sh, p);
                let sx = sh.col_left(c.col) as f32 + (p.x - geo.x(sh, c.col)) / geo.z;
                let sy = sh.row_top(c.row) as f32 + (p.y - geo.y(sh, c.row)) / geo.z;
                app.grid.ink.push([sx, sy]);
            }
            if !app.grid.ink.is_empty() {
                // Live preview.
                let pts: Vec<Pos2> = app
                    .grid
                    .ink
                    .iter()
                    .map(|q| {
                        let (col, row) = (sh.col_at(q[0].max(0.0) as f64), sh.row_at(q[1].max(0.0) as f64));
                        geo.mirror_pos(pos2(
                            geo.x(sh, col) + (q[0] - sh.col_left(col) as f32) * geo.z,
                            geo.y(sh, row) + (q[1] - sh.row_top(row) as f32) * geo.z,
                        ))
                    })
                    .collect();
                ui.painter().add(egui::epaint::PathShape::line(pts, egui::epaint::PathStroke::new(2.0 * geo.z, Color32::from_rgb(0x1F, 0x5F, 0xC9))));
            }
            if resp.drag_stopped() && app.grid.ink.len() >= 2 {
                let pts: Vec<[f32; 2]> = std::mem::take(&mut app.grid.ink);
                let _ = app.run("draw.stroke", json!({"points": pts}));
            }
            return;
        }
        if app.session.draw_tool == "eraser" && (primary_clicked || resp.dragged()) {
            if let Some(p) = pos
                && let Some(("shape", id, _)) = crate::chartview::hit(app, geo, sh, p)
                && sh.shapes.iter().any(|s| s.id == id && s.kind == cella_engine::model::ShapeKind::Ink)
            {
                let _ = app.run("object.delete", json!({"kind": "shape", "id": id}));
            }
            return;
        }
    }
    // Form controls: a click on a button runs its action, a slider follows a drag, a spin button's
    // arrow steps it. They paint above every object, so they take the pointer first.
    if crate::form_controls::interact(app, &ctx, resp, geo, sh) {
        return;
    }
    // A plain click on a pivot slicer's value tile toggles it (Ctrl/Cmd for multi-select); the
    // clear button selects every tile again. One click is one command, so one undo step.
    if primary_clicked
        && !resp.drag_started()
        && let Some(p) = pos
        && let Some((id, act)) = crate::slicer_view::click(app, geo, sh, wb, p)
    {
        app.selected_chart = Some(id);
        match act {
            crate::slicer_view::SlicerAction::Toggle { index, label } => {
                app.grid.slicer_focus = Some((id, index));
                let _ = app.run("slicer.toggle", json!({"slicer": id, "value": label, "multi": mods.command || mods.ctrl}));
            }
            crate::slicer_view::SlicerAction::Clear => {
                let _ = app.run("slicer.clear", json!({"slicer": id}));
            }
        }
        return;
    }
    // A plain click on a table slicer value tile toggles it (Ctrl/Cmd for multi-select); the clear
    // button resets it. Runs before the generic object select/drag so tiles stay clickable.
    if primary_clicked
        && !resp.drag_started()
        && let Some(p) = pos
        && let Some((id, act)) = crate::chartview::slicer_click(geo, sh, wb, wb.active_sheet, p)
    {
        app.selected_chart = Some(id);
        match act {
            crate::chartview::SlicerAction::Toggle(value) => {
                let _ = app.run("slicer.toggle", json!({"slicer": id, "value": value, "multi": mods.command || mods.ctrl}));
            }
            crate::chartview::SlicerAction::Clear => {
                let _ = app.run("slicer.clear", json!({"slicer": id}));
            }
        }
        return;
    }
    // Objects (charts, pictures, shapes, slicers) take clicks first. Only the primary button moves
    // them: a right-click that wobbles into a drag still opens the object's menu (#2067).
    let primary_drag = resp.drag_started_by(egui::PointerButton::Primary);
    if primary_drag || primary_clicked {
        // A drag is recognised only after the pointer has moved, so grab the object where the press began.
        let at = if primary_drag { pointer.press_origin().or(pos) } else { pos };
        if let Some(p) = at
            && let Some((kind, id, rect)) = crate::chartview::hit(app, geo, sh, p)
        {
            let already = app.selected_chart == Some(id);
            let handle = if already { crate::chartview::handle_at(rect, p) } else { None };
            app.selected_chart = Some(id);
            if kind == "shape"
                && resp.double_clicked()
                && sh
                    .shapes
                    .iter()
                    .any(|s| s.id == id && matches!(s.kind, cella_engine::model::ShapeKind::TextBox | cella_engine::model::ShapeKind::WordArt))
            {
                app.begin_text_box_edit(id);
                return;
            }
            if kind == "chart" && resp.double_clicked() {
                app.grid.pane = Some("formatChart".into());
            }
            // A fresh click starts at the chart area, then a click on a selected chart picks the
            // element under the pointer (Excel: the first click selects the chart, the next one
            // the axis, series, point or chart area).
            if kind == "chart" && primary_clicked && !already {
                app.format_selection = crate::chart_format::Selection::Chart;
            }
            if kind == "chart"
                && primary_clicked
                && already
                && let Some((i, ch)) = sh.charts.iter().enumerate().find(|(_, c)| c.id == id)
                // The click regions of the layout that painted the chart: a click never lays it out.
                && let Some(hit) = crate::chartview::element_at(
                    ui.painter(),
                    wb,
                    wb.active_sheet,
                    ch,
                    rect,
                    p,
                    Some(&app.text),
                    app.grid.paint.as_ref().and_then(|cache| cache.chart_hits(i)),
                )
            {
                crate::chart_format::select_element(app, ui, id, hit);
            }
            if primary_drag {
                // A handle belongs to the object that was selected before this press: the first
                // press on an object selects it, the next one moves or resizes it. A timeline is
                // grabbed by its range handles or selected band instead of being moved itself.
                if app.grid.drag == Drag::None {
                    if kind == "timeline" {
                        if let Some(d) = crate::slicer_view::begin_timeline_drag(app, geo, sh, wb, p) {
                            app.grid.drag = Drag::Timeline(d);
                        }
                    } else if let Some(a) = object_anchor(sh, kind, id) {
                        app.grid.drag = Drag::Object(ObjectDrag::new(kind, id, p, crate::chartview::frame_of(sh, &a), handle));
                    }
                }
            }
            return;
        } else {
            app.selected_chart = None;
        }
    }
    // A right-click on a chart, picture, shape or slicer opens the object's menu, not the cell's
    // under it; a right press that wobbles into a drag counts too (#2067).
    let secondary_drag = resp.drag_started_by(egui::PointerButton::Secondary);
    if (resp.secondary_clicked() || secondary_drag)
        && let Some(p) = if secondary_drag { pointer.press_origin().map(|p| geo.mirror_pos(p)).or(pos) } else { pos }
        && let Some((kind, id, _)) = crate::chartview::hit(app, geo, sh, p)
    {
        app.selected_chart = Some(id);
        app.grid.object_menu = Some((geo.mirror_pos(p), kind, id));
        return;
    }

    // A double-click is also a click: handle header AutoFit before resize setup returns.
    if resp.double_clicked()
        && let Some(p) = pos
    {
        let unhide = if in_col_header {
            hidden_col_edge(geo, sh, p.x).map(|col| ("home.unhideColumns", json!({"cols": RangeRef::cols(col, col).a1()})))
        } else if in_row_header {
            hidden_row_edge(geo, sh, p.y).map(|row| ("home.unhideRows", json!({"rows": RangeRef::rows(row, row).a1()})))
        } else {
            None
        };
        let autofit = if unhide.is_some() {
            unhide
        } else if in_col_header {
            col_edge(geo, sh, p.x).map(|(col, _)| {
                let selected = sel.ranges.iter().any(|r| r.is_full_cols() && col >= r.start.col && col <= r.end.col);
                ("home.autofitColumnWidth", if selected { json!({}) } else { json!({"cols": RangeRef::cols(col, col).a1()}) })
            })
        } else if in_row_header {
            row_edge(geo, sh, p.y).map(|(row, _)| {
                let selected = sel.ranges.iter().any(|r| r.is_full_rows() && row >= r.start.row && row <= r.end.row);
                ("home.autofitRowHeight", if selected { json!({}) } else { json!({"rows": RangeRef::rows(row, row).a1()}) })
            })
        } else {
            None
        };
        if let Some((command, params)) = autofit {
            app.grid.drag = Drag::None;
            app.grid.drag_select = false;
            app.run_or_alert(command, params);
            resp.request_focus();
            return;
        }
    }

    // Double-click a PivotTable value: Excel's Show Details, which writes the source rows behind the
    // number into a sheet of its own. A label cell, a cell outside the report and a cell of another
    // object's area fall through to the normal double-click edit.
    if resp.double_clicked()
        && let Some(p) = pos
        && !in_col_header
        && !in_row_header
    {
        let at = geo.cell_at(sh, if secondary_drag { geo.mirror_pos(p) } else { p });
        let in_report = sh.pivots.iter().any(|pt| pt.last_range.is_some_and(|r| r.contains(at)));
        if in_report && app.run("pivot.showDetails", json!({"cell": at.a1()})).is_ok() {
            app.grid.drag = Drag::None;
            app.grid.drag_select = false;
            resp.request_focus();
            return;
        }
    }

    // Double-click the fill handle: a double-click is also a click, so run it before the handle press returns.
    if resp.double_clicked()
        && let Some(p) = pos
        && on_handle(p)
    {
        // Fill down as far as the neighbouring column goes.
        let src = sel.current();
        let neighbour = if src.start.col > 0 { src.start.col - 1 } else { src.end.col + 1 };
        let cap = src.end.row.saturating_add(1_000_000).min(MAX_ROWS - 1);
        let last = if src.end.row < cap { sh.last_contiguous_nonempty(neighbour, src.end.row + 1, cap) } else { src.end.row };
        if last > src.end.row {
            let target = RangeRef::new(src.start, CellRef::new(last, src.end.col));
            if app.run("edit.autoFill", json!({"source": src.a1(), "target": target.a1()})).is_ok() {
                let (doc, revision) = app.session.active().map(|d| (d.uid, d.revision)).unwrap_or((0, 0));
                app.grid.fill_options = Some(FillOptions { src, target, mode: "series", doc, revision });
            }
        }
        app.grid.drag = Drag::None;
        app.grid.drag_select = false;
        resp.request_focus();
        return;
    }

    // Press: decide the drag mode.
    if resp.drag_started() || (primary_clicked && app.grid.drag == Drag::None) {
        // A new press starts a fresh gesture: the `Drag::Select` a previous release left behind
        // (egui still reports it as dragged) is not this gesture's state, and keeping it made the
        // release below skip the click handler — the double-click-to-edit branch and Shift+Click
        // were unreachable after the first click.
        if !primary_clicked {
            app.grid.drag = Drag::None;
            app.grid.drag_select = false;
        }
        // Where the press began (a drag is only recognised after the pointer has moved).
        let Some(p) = pointer.press_origin().map(|p| geo.mirror_pos(p)).or(pos) else { return };
        // This press branch returns early on most paths (the plain-cell select below included),
        // before the request_focus at the end of `interact`. egui only auto-focuses a widget
        // once a drag starts, so a plain click — press and release without movement — selected
        // the cell but left keyboard focus wherever it was (a Find field, say), and every
        // following keypress was dead on the sheet. Take focus here, for every press path.
        resp.request_focus();
        // The outline band's − / + and level buttons act on release, like buttons.
        if let Some(action) = crate::outline::hit(geo, sh, p) {
            if primary_clicked {
                let (command, params) = action.command();
                app.run_or_alert(command, params);
            }
            return;
        }
        // Freeze handles sit on the header edges (and the corner's edges when nothing is frozen).
        if freeze_cols.contains(p) || freeze_rows.contains(p) {
            app.grid.drag = Drag::Freeze { cols: freeze_cols.contains(p), to: None };
            return;
        }
        if in_corner {
            let _ = app.session.run("selection.set", json!({"range": RangeRef::all().a1()}));
            return;
        }
        if in_col_header {
            if let Some((c, x)) = col_edge(geo, sh, p.x) {
                app.grid.drag = Drag::ResizeCol { col: c, start: p.x, orig: sh.col_width(c).max(0.0) * 0.0 + (x - geo.x(sh, c)) / geo.z };
                return;
            }
            let c = geo.col_at(sh, p.x);
            // A Table heading's filter button, while the header names stand in for the letters.
            if let Some(h) = table_headings(geo, sh, sel.active).into_iter().find(|h| h.col == c && h.button.is_some_and(|b| b.contains(p))) {
                app.grid.filter_menu = Some((c, h.header_row, geo.mirror_pos(p)));
                return;
            }
            if point_header(app, wb, sh, RangeRef::cols(c, c), mods.shift, mods.command) {
                return;
            }
            // An armed Format Painter paints the columns dragged over instead of moving them.
            if resp.drag_started()
                && !mods.any()
                && app.session.format_painter.is_none()
                && sel.ranges.len() == 1
                && sel.current().is_full_cols()
                && sel.current().contains(CellRef::new(0, c))
            {
                app.grid.drag = Drag::MoveCols { source: sel.current(), before: None };
                app.grid.drag_at = crate::now_ms();
                return;
            }
            let range = if mods.shift { RangeRef::cols(sel.anchor.col.min(c), sel.anchor.col.max(c)) } else { RangeRef::cols(c, c) };
            select_ranges(app, range, mods.command, CellRef::new(geo.row_at(sh, geo.cells.top() + 1.0), c));
            app.grid.drag = Drag::Cols(if mods.shift { sel.anchor.col } else { c });
            return;
        }
        if in_row_header {
            if let Some((r, y)) = row_edge(geo, sh, p.y) {
                app.grid.drag = Drag::ResizeRow { row: r, start: p.y, orig: (y - geo.y(sh, r)) / geo.z };
                return;
            }
            let r = geo.row_at(sh, p.y);
            if point_header(app, wb, sh, RangeRef::rows(r, r), mods.shift, mods.command) {
                return;
            }
            let range = if mods.shift { RangeRef::rows(sel.anchor.row.min(r), sel.anchor.row.max(r)) } else { RangeRef::rows(r, r) };
            select_ranges(app, range, mods.command, CellRef::new(r, geo.col_at(sh, geo.cells.left() + 1.0)));
            app.grid.drag = Drag::Rows(if mods.shift { sel.anchor.row } else { r });
            return;
        }
        if !in_cells {
            return;
        }
        let c = geo.cell_at(sh, p);
        // Data validation list arrow next to the active cell.
        if let Some(r) = validation_arrow(sh, geo, sel.active)
            && r.contains(p)
        {
            app.grid.list_picker = Some(sel.active);
            return;
        }
        // Filter dropdown buttons.
        if is_filter_button(sh, geo, p) {
            app.grid.filter_menu = Some((c.col, c.row, geo.mirror_pos(p)));
            return;
        }
        // Point mode while editing a formula: clicking inserts a reference.
        if let Some(ed) = app.editor.as_mut()
            && ed.can_point()
        {
            let anchor = if mods.shift && ed.point_at_caret() {
                ed.point_anchor.filter(|(sheet, _)| *sheet == wb.active_sheet).map(|(_, cell)| cell).unwrap_or(c)
            } else {
                c
            };
            let range = RangeRef::new(anchor, c);
            let r = point_text(wb, wb.active_sheet, &sh.name, ed.sheet, range, c);
            if mods.command && !mods.shift {
                ed.append_ref(&r);
            } else {
                ed.insert_ref(&r);
            }
            ed.request_focus = true;
            ed.point_cell = Some(c);
            ed.point_anchor = Some((wb.active_sheet, anchor));
            app.grid.drag = Drag::Select;
            app.grid.drag_select = true;
            if resp.drag_started()
                && let Some(p) = pos
            {
                select_to_pointer(app, geo, sh, wb, p);
            }
            return;
        }
        if app.editor.is_some() && !app.commit_edit(0, 0, false, false) {
            return;
        }
        // The fill-options button floating at the filled range's corner: a press on it
        // opens the fill menu (flagged, so a choice converts the fill just made) instead
        // of starting a cell drag. Any other press spends the button.
        if let Some(fo) = app.grid.fill_options
            && fill_options_shown(app, &sel, fo)
            && fill_options_button_rect(geo, sh, fo.target).contains(p)
        {
            let at = geo.mirror_pos(fill_options_button_rect(geo, sh, fo.target).left_bottom() + vec2(0.0, 4.0));
            app.grid.fill_menu = Some((fo.src, fo.target, at));
            app.grid.fill_from_button = Some(fo.mode);
            app.grid.fill_options = None;
            return;
        }
        app.grid.fill_options = None;
        if on_handle(p) {
            app.grid.drag = Drag::Fill { target: None, menu: resp.drag_started_by(egui::PointerButton::Secondary) };
            app.grid.drag_at = crate::now_ms();
            return;
        }
        if on_cur_border(p) && resp.drag_started() {
            app.grid.drag = Drag::Move { grab: c, to: None };
            app.grid.drag_at = crate::now_ms();
            return;
        }
        // Double-click edits: our own click timer rather than egui's, because a click (and a
        // double click with it) can arrive with the press still armed as a selection drag.
        let now = crate::now_ms();
        if let Some((last, at)) = app.grid.last_click
            && last == c
            && now - at < 450.0
            && !mods.shift
        {
            app.grid.last_click = None;
            // Following a hyperlink requires a single click in Excel; double-click edits, with the
            // caret where the pointer was (Excel and WPS do that; the bar put it at the end).
            app.begin_edit(None, false);
            if let Some(ed) = app.editor.as_mut() {
                let rect = geo.cell_rect(sh, c);
                let chars = sh.value(c).as_text().map(|t| t.chars().count()).unwrap_or(0);
                if chars > 0 && rect.width() > 1.0 {
                    let frac = ((p.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
                    ed.caret = ((chars as f32 * frac).round() as usize).min(chars);
                    ed.caret_to_end = false;
                }
            }
            return;
        }
        app.grid.last_click = Some((c, now));
        if mods.shift {
            let _ = app.session.run("selection.set", json!({"range": RangeRef::new(sel.anchor, c).a1(), "active": sel.active.a1()}));
            if let Some(d) = app.session.active_mut() {
                d.selection.anchor = sel.anchor;
            }
        } else if mods.command {
            select_ranges(app, RangeRef::cell(c), true, c);
        } else {
            let _ = app.session.run("selection.set", json!({"cell": c.a1()}));
            if primary_clicked && wb.styles.get(sh.style_id(c)).num_fmt.as_str() == "checkbox" {
                let _ = app.run("cell.toggleCheckbox", json!({"cell": c.a1()}));
            }
            // A click on a hyperlink's text follows it (like Excel); elsewhere in the cell selects.
            if let Some(h) = sh.hyperlinks.get(&c).cloned()
                && primary_clicked
                && !mods.any()
            {
                let r = geo.cell_rect(sh, c);
                if p.x < r.left() + r.width() * 0.8 {
                    follow_link(app, &h.target);
                }
            }
        }
        app.grid.drag = Drag::Select;
        app.grid.drag_select = true;
        if resp.drag_started()
            && let Some(p) = pos
        {
            // The first recognised drag already includes movement away from the press.
            select_to_pointer(app, geo, sh, wb, p);
        }
        return;
    }

    // Dragging.
    if resp.dragged()
        && let Some(p) = pos
    {
        // Auto-scroll near edges: one step per frame, applied below. A still pointer produces
        // no new frames on its own, so an in-band hold requests the next frame itself.
        let auto = edge_auto_scroll(geo.cells, p, &app.grid.drag);
        let pc = CellRef::new(
            geo.row_at(sh, p.y.clamp(geo.cells.top() + 1.0, geo.cells.bottom() - 1.0)),
            geo.col_at(sh, p.x.clamp(geo.cells.left() + 1.0, geo.cells.right() - 1.0)),
        );
        // Esc ends an object drag where it started. The drag records one undo entry, so one undo
        // puts the object back and the workbook is not left dirty by a cancelled drag.
        if app.grid.drag.is_object() && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            let steps = std::mem::take(&mut app.grid.drag).steps();
            if steps > 0 {
                let _ = app.session.run("edit.undo", json!({}));
            }
            app.toast = None;
            return;
        }
        // A border drag or a left-button fill changes nothing until release, so Esc only has to
        // drop the preview. A right-button fill's own release path already owns its Escape.
        if matches!(app.grid.drag, Drag::Move { .. } | Drag::Fill { menu: false, .. })
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            app.grid.drag = Drag::None;
            app.grid.drag_select = false;
            return;
        }
        match app.grid.drag.clone() {
            Drag::Select => {
                select_to_pointer(app, geo, sh, wb, p);
                scroll_by(app, auto);
            }
            Drag::Rows(anchor) => {
                let r = geo.row_at(sh, p.y);
                let _ =
                    app.session.run("selection.set", json!({"range": RangeRef::rows(anchor.min(r), anchor.max(r)).a1(), "active": sel.active.a1()}));
                scroll_by(app, vec2(0.0, auto.y));
            }
            Drag::Cols(anchor) => {
                let c = geo.col_at(sh, p.x);
                let _ =
                    app.session.run("selection.set", json!({"range": RangeRef::cols(anchor.min(c), anchor.max(c)).a1(), "active": sel.active.a1()}));
                scroll_by(app, vec2(auto.x, 0.0));
            }
            Drag::MoveCols { source, .. } => {
                let col = geo.col_at(sh, p.x.clamp(geo.cells.left() + 1.0, geo.cells.right() - 1.0));
                let midpoint = geo.x(sh, col) + sh.col_width(col) * geo.z * 0.5;
                let before = (col + u32::from(p.x >= midpoint)).min(MAX_COLS - 1);
                let before = (!(source.start.col..=source.end.col + 1).contains(&before)).then_some(before);
                app.grid.drag = Drag::MoveCols { source, before };
                scroll_by(app, vec2(auto.x, 0.0));
            }
            Drag::ResizeCol { col, start, orig } => {
                let w = (orig + (p.x - start) / geo.z).max(0.0);
                app.toast = Some((
                    crate::widgets::tr(ui, "Width: {:.2} ({} pixels)")
                        .replace("{:.2}", &format!("{:.2}", cella_engine::cmd::format::points_to_chars(w as f64)))
                        .replace("{}", &w.round().to_string()),
                    crate::now_ms(),
                ));
                // Inside a selection of whole columns, every selected column takes the new width
                // (Ctrl-selected areas included); otherwise only the dragged one.
                let cols = if sel.ranges.iter().any(|r| r.is_full_cols() && col >= r.start.col && col <= r.end.col) {
                    sel.ranges.iter().filter(|r| r.is_full_cols()).map(|r| r.a1()).collect::<Vec<_>>().join(",")
                } else {
                    RangeRef::cols(col, col).a1()
                };
                let _ = app.session.run("home.columnWidth", json!({"cols": cols, "width": w.round()}));
                coalesce_last_undo(app);
            }
            Drag::ResizeRow { row, start, orig } => {
                let h = (orig + (p.y - start) / geo.z).max(0.0);
                app.toast = Some((
                    crate::widgets::tr(ui, "Height: {:.2} ({} pixels)")
                        .replace("{:.2}", &format!("{:.2}", h * 0.75))
                        .replace("{}", &h.round().to_string()),
                    crate::now_ms(),
                ));
                let rows = if sel.ranges.iter().any(|r| r.is_full_rows() && row >= r.start.row && row <= r.end.row) {
                    sel.ranges
                        .iter()
                        .filter(|r| r.is_full_rows())
                        .map(|r| format!("{}:{}", r.start.row + 1, r.end.row + 1))
                        .collect::<Vec<_>>()
                        .join(",")
                } else {
                    format!("{}:{}", row + 1, row + 1)
                };
                let _ = app.session.run("home.rowHeight", json!({"rows": rows, "height": h.round()}));
                coalesce_last_undo(app);
            }
            Drag::Freeze { cols, .. } => {
                app.grid.drag = Drag::Freeze { cols, to: Some(freeze_boundary(geo, sh, p, cols)) };
            }
            Drag::Fill { menu, .. } => {
                let src = sel.current();
                let target = fill_target(src, pc);
                app.grid.drag = Drag::Fill { target: Some(target), menu };
                scroll_by(app, auto);
            }
            Drag::Move { grab, .. } => {
                let src = sel.current();
                let dr = pc.row as i64 - grab.row as i64;
                let dc = pc.col as i64 - grab.col as i64;
                app.grid.drag = Drag::Move { grab, to: Some(src.start.offset_clamped(dr, dc)) };
                scroll_by(app, auto);
            }
            Drag::Object(d) => {
                let shift = ctx.input(|i| i.modifiers.shift);
                let delta = (p - d.start) / geo.z;
                let f = crate::chartview::drag_frame(d.orig, d.edges(), delta, shift);
                let (cell, dx, dy, w, h) = crate::chartview::anchor_of(sh, f);
                let (command, params) = object_move_call(d.kind, d.id, cell, dx, dy, w, h);
                let before = app.session.active().map(|x| x.revision).unwrap_or(0);
                // A pivot slicer moves through `slicer.move`, which stores only whole-cell anchors:
                // skip a frame whose target its command cannot represent rather than recording an
                // undo entry that changes nothing.
                let unchanged = object_anchor(sh, d.kind, d.id).is_some_and(|a| {
                    a.cell == cell
                        && (a.width - w).abs() < 0.01
                        && (a.height - h).abs() < 0.01
                        && (d.kind == "pivotSlicer" || ((a.dx - dx).abs() < 0.01 && (a.dy - dy).abs() < 0.01))
                });
                if !unchanged {
                    let _ = app.session.run(command, params);
                }
                let changed = app.session.active().map(|x| x.revision).unwrap_or(0) != before;
                let mut d = d;
                if changed {
                    // One drag is one undo step: its first change opens the entry, later changes
                    // join it rather than piling up a step per frame.
                    if d.steps > 0 {
                        coalesce_last_undo(app);
                    }
                    d.steps = d.steps.saturating_add(1);
                }
                app.toast = Some((object_toast(d.kind, &f, d.handle.is_none(), app.ui.language), crate::now_ms()));
                app.grid.drag = Drag::Object(d);
                scroll_by(app, auto);
            }
            Drag::None => {}
            Drag::Timeline(d) => {
                let range = crate::slicer_view::dragged_range(&d, p);
                let current = sh.pivot_timelines.iter().find(|t| t.id == d.id).and_then(|t| t.range);
                // A handle dragged back to the axis's own end on a timeline that shows every date
                // says nothing new: no command, no empty undo entry.
                let full = range.start == d.bounds.0 && range.end == d.bounds.1;
                if current != Some(range)
                    && !(current.is_none() && full)
                    && let Some(params) = crate::slicer_view::range_params(wb, d.id, range)
                {
                    let before = app.session.active().map(|x| x.revision).unwrap_or(0);
                    let _ = app.session.run("slicer.setRange", params);
                    let changed = app.session.active().map(|x| x.revision).unwrap_or(0) != before;
                    let mut d = d;
                    if changed {
                        if d.steps > 0 {
                            coalesce_last_undo(app);
                        }
                        d.steps = d.steps.saturating_add(1);
                    }
                    app.toast = Some((crate::slicer_view::range_toast(wb, range), crate::now_ms()));
                    app.grid.drag = Drag::Timeline(d);
                }
            }
        }
        if auto != egui::Vec2::ZERO {
            // The step above lands after this frame's paint, and holding still in the band
            // brings no pointer events to drive another frame: ask for the next one so the
            // hold keeps scrolling. Out of band the step is zero and the loop stops, as it
            // does on release, when `dragged` clears.
            ctx.request_repaint();
        }
    }

    // Release.
    if resp.drag_stopped() || (!pointer.any_down() && app.grid.drag != Drag::None && !resp.dragged()) {
        // A fill released outside the sheet is cancelled: the last in-grid target must not write.
        if matches!(app.grid.drag, Drag::Fill { .. }) && !pos.is_some_and(|p| geo.in_cells(p)) {
            let _ = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
            app.grid.drag = Drag::None;
            app.grid.drag_select = false;
            return;
        }
        // Esc ends a border drag or a left-button fill without touching the cells or the clipboard.
        if matches!(app.grid.drag, Drag::Move { .. } | Drag::Fill { menu: false, .. })
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            app.grid.drag = Drag::None;
            app.grid.drag_select = false;
            return;
        }
        // Esc mid-drag (egui ends the drag on Esc too): the object goes back, and the drag's own
        // undo entry is dropped with it, so a cancelled drag leaves no step behind.
        if app.grid.drag.is_object() && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            let steps = std::mem::take(&mut app.grid.drag).steps();
            if steps > 0 {
                let _ = app.session.run("edit.undo", json!({}));
            }
            app.toast = None;
            app.grid.drag_select = false;
            return;
        }
        match std::mem::take(&mut app.grid.drag) {
            Drag::Select => {
                if resp.drag_stopped()
                    && let Some(p) = pos
                {
                    select_to_pointer(app, geo, sh, wb, p);
                }
                format_painter_apply(app);
            }
            // Whole rows or columns clicked or dragged over by their headers.
            Drag::Rows(_) | Drag::Cols(_) => format_painter_apply(app),
            // Esc mid-drag lands here too (egui ends the drag on Esc): no menu, and the key is
            // spent on the drag so the grid's Esc doesn't also drop the copy.
            // The release frame no longer reports `dragged`, so a fill recomputes its target from
            // this frame's pointer: a same-frame move or a return into the source must win.
            Drag::Fill { target: Some(_), menu: true } => {
                if let Some(p) = pos
                    && !ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
                {
                    let src = sel.current();
                    let target = fill_target(src, geo.cell_at(sh, p));
                    if target != src {
                        app.grid.fill_menu = Some((src, target, geo.mirror_pos(p)));
                    }
                }
            }
            Drag::Fill { target: Some(_), menu: false } => {
                if let Some(p) = pos {
                    let src = sel.current();
                    let target = fill_target(src, geo.cell_at(sh, p));
                    if target != src {
                        // Ctrl (Cmd on macOS) swaps copying and extending, as in Excel.
                        let mode = fill_drag_mode(mods.command);
                        match app.run("edit.autoFill", json!({"source": src.a1(), "target": target.a1(), "mode": mode})) {
                            Ok(_) => {
                                let (doc, revision) = app.session.active().map(|d| (d.uid, d.revision)).unwrap_or((0, 0));
                                app.grid.fill_options = Some(FillOptions { src, target, mode, doc, revision });
                            }
                            Err(e) => app.message = Some(("Cella".into(), crate::clean_error(&e))),
                        }
                    }
                }
            }
            Drag::Freeze { cols, to: Some(to) } => {
                let (rows_now, cols_now) = (geo.fr, geo.fc);
                let (rows, cols) = if cols { (rows_now, to) } else { (to, cols_now) };
                if (rows, cols) != (rows_now, cols_now) {
                    // A1 (nothing left frozen) unfreezes.
                    app.run_or_alert("view.freezePanes", json!({"cell": CellRef::new(rows, cols).a1()}));
                }
            }
            Drag::Move { to: Some(to), .. } => {
                let src = sel.current();
                if to != src.start {
                    // Ctrl (Cmd on macOS) drags a copy, as in Excel and WPS.
                    if mods.command {
                        let _ = app.session.run("edit.copy", json!({"range": src.a1()}));
                    } else {
                        let _ = app.session.run("edit.cut", json!({"range": src.a1()}));
                    }
                    let _ = app.run("edit.paste", json!({"at": to.a1()}));
                }
            }
            Drag::MoveCols { source, before: Some(before) } => {
                if let Err(e) = app.run("sheet.moveColumns", json!({"cols": source.a1(), "before": before})) {
                    app.message = Some(("Cella".into(), crate::clean_error(&e)));
                }
            }
            _ => {}
        }
        app.grid.drag_select = false;
    }

    // Right-click: context menu.
    if resp.secondary_clicked()
        && let Some(p) = pos
    {
        if in_cells && !sel.contains(geo.cell_at(sh, p)) {
            let _ = app.session.run("selection.set", json!({"cell": geo.cell_at(sh, p).a1()}));
        }
        if in_col_header || in_row_header {
            let (rows, idx) = if in_row_header { (true, geo.row_at(sh, p.y)) } else { (false, geo.col_at(sh, p.x)) };
            let inside = sel.ranges.iter().any(|r| {
                if rows {
                    r.is_full_rows() && idx >= r.start.row && idx <= r.end.row
                } else {
                    r.is_full_cols() && idx >= r.start.col && idx <= r.end.col
                }
            });
            if !inside {
                let range = if rows { RangeRef::rows(idx, idx) } else { RangeRef::cols(idx, idx) };
                let _ = app.session.run("selection.set", json!({"range": range.a1()}));
            }
            app.grid.menu_nav = None;
            app.grid.header_menu = Some((geo.mirror_pos(p), rows));
        } else {
            app.grid.menu_nav = None;
            app.grid.context_menu = Some(geo.mirror_pos(p));
            app.grid.context_menu_frame = ui.ctx().cumulative_frame_nr();
            // A right-click inside a saved query's answer offers to refresh it (see context_menu).
            app.grid.menu_cell = Some(geo.cell_at(sh, p));
        }
    }

    if primary_clicked || resp.drag_started() {
        resp.request_focus();
    }
    keyboard(app, &ctx, resp, geo, sh);
}

/// An armed Format Painter pastes onto the cells just clicked or dragged over (not while
/// pointing a formula reference, which also drags a Select).
fn format_painter_apply(app: &mut SheetApp) {
    if app.session.format_painter.is_some() && !app.editor.as_ref().is_some_and(|ed| ed.can_point()) {
        let dest = app.session.active().map(|d| d.selection.current().a1());
        if let Some(dest) = dest
            && let Err(e) = app.run("edit.formatPainter", json!({"apply": dest}))
        {
            app.message = Some(("Cella".into(), crate::clean_error(&e)));
        }
    }
}

/// Point mode on a header: inserts a whole-row or whole-column reference instead of selecting.
fn point_header(app: &mut SheetApp, wb: &Workbook, sh: &Sheet, range: RangeRef, extend: bool, add: bool) -> bool {
    let Some(ed) = app.editor.as_mut().filter(|ed| ed.can_point()) else { return false };
    let edit_sheet = ed.sheet;
    let active_sheet = wb.active_sheet;
    let range = if extend {
        ed.point
            .and_then(|point| crate::editor::formula_refs(&ed.text).into_iter().find(|(start, end, ..)| (*start, *end) == point))
            .and_then(|(_, _, previous, previous_sheet, _)| {
                let previous_sheet = previous_sheet.as_deref().map(|name| wb.sheet_index(name)).unwrap_or(Some(edit_sheet));
                if previous_sheet != Some(active_sheet) {
                    return None;
                }
                if range.is_full_cols() && previous.is_full_cols() {
                    Some(RangeRef::cols(previous.start.col.min(range.start.col), previous.end.col.max(range.end.col)))
                } else if range.is_full_rows() && previous.is_full_rows() {
                    Some(RangeRef::rows(previous.start.row.min(range.start.row), previous.end.row.max(range.end.row)))
                } else {
                    None
                }
            })
            .unwrap_or(range)
    } else {
        range
    };
    let reference = range.a1();
    let reference = if ed.sheet != wb.active_sheet { format!("{}!{reference}", cella_engine::formula::quote_sheet(&sh.name)) } else { reference };
    if add {
        ed.append_ref(&reference);
    } else {
        ed.insert_ref(&reference);
    }
    ed.point_anchor = None;
    ed.point_cell = Some(range.start);
    ed.request_focus = true;
    true
}

fn select_to_pointer(app: &mut SheetApp, geo: &Geo, sh: &Sheet, wb: &Workbook, p: Pos2) {
    let cell = CellRef::new(
        geo.row_at(sh, p.y.clamp(geo.cells.top() + 1.0, geo.cells.bottom() - 1.0)),
        geo.col_at(sh, p.x.clamp(geo.cells.left() + 1.0, geo.cells.right() - 1.0)),
    );
    if let Some(ed) = app.editor.as_mut()
        && ed.point.is_some()
    {
        if let Some(start) = ed.point_anchor.filter(|(sheet, _)| *sheet == wb.active_sheet).map(|(_, cell)| cell).or(ed.point_cell) {
            let range = RangeRef::new(start, cell);
            let text = if range.is_single() { range.start.a1() } else { range.a1() };
            let text = if ed.sheet != wb.active_sheet { format!("{}!{text}", cella_engine::formula::quote_sheet(&sh.name)) } else { text };
            ed.insert_ref(&text);
            ed.point_cell = Some(cell);
            ed.point_anchor = Some((wb.active_sheet, start));
        }
    } else if let Some(d) = app.session.active() {
        // Read the current anchor: starting a drag may have just replaced the selection.
        let anchor = d.selection.anchor;
        let active = d.selection.active;
        let mut ranges: Vec<String> = d.selection.ranges.iter().map(|r| r.a1()).collect();
        ranges.pop();
        ranges.push(RangeRef::new(anchor, cell).a1());
        let _ = app.session.run("selection.set", json!({"range": ranges.join(","), "active": active.a1()}));
        if let Some(d) = app.session.active_mut() {
            d.selection.anchor = anchor;
        }
    }
}

fn coalesce_last_undo(app: &mut SheetApp) {
    // Merge consecutive drag steps into one undo entry.
    if let Some(d) = app.session.active_mut()
        && d.undo.len() >= 2
    {
        let n = d.undo.len();
        if d.undo[n - 1].label == d.undo[n - 2].label {
            d.undo.remove(n - 1);
        }
    }
}

fn scroll_by(app: &mut SheetApp, d: egui::Vec2) {
    if d != egui::Vec2::ZERO
        && let Some(v) = app.view_mut()
    {
        v.scroll = (v.scroll + d).max(egui::Vec2::ZERO);
    }
}

/// The per-frame scroll step while a drag is held in a grid edge band: 24 px bands at the
/// right and bottom edges, 12 px at the left and top, stepping 30 px sideways and 20 px up or
/// down per frame. Each drag kind scrolls only the axes its handler in `interact` passes to
/// `scroll_by`, so kinds that never scroll (resizing, freezing, timelines) read as zero here —
/// which is also what keeps the caller from requesting frames for them.
fn edge_auto_scroll(cells: Rect, p: Pos2, drag: &Drag) -> egui::Vec2 {
    let edge = 24.0;
    let mut auto = egui::Vec2::ZERO;
    if p.y > cells.bottom() - edge {
        auto.y = 20.0;
    }
    if p.y < cells.top() + edge * 0.5 && !matches!(drag, Drag::ResizeRow { .. }) {
        auto.y = -20.0;
    }
    if p.x > cells.right() - edge {
        auto.x = 30.0;
    }
    if p.x < cells.left() + edge * 0.5 && !matches!(drag, Drag::ResizeCol { .. }) {
        auto.x = -30.0;
    }
    match drag {
        Drag::Select | Drag::Move { .. } | Drag::Object(_) => auto,
        Drag::Rows(_) => vec2(0.0, auto.y),
        Drag::Cols(_) | Drag::MoveCols { .. } => vec2(auto.x, 0.0),
        Drag::Fill { .. } => {
            // When the vertical edge zones overlap, require crossing an edge to scroll rows.
            if cells.height() < edge + edge * 0.5 && cells.y_range().contains(p.y) {
                auto.y = 0.0;
            }
            auto
        }
        Drag::None | Drag::ResizeCol { .. } | Drag::ResizeRow { .. } | Drag::Freeze { .. } | Drag::Timeline(_) => egui::Vec2::ZERO,
    }
}

/// The mode a left-button fill release sends: the Ctrl/Cmd swap is the same input the hint names.
fn fill_drag_mode(command: bool) -> &'static str {
    if command { "alternate" } else { "series" }
}

/// The fill-options button's rect: a 22 px box straddling the filled range's bottom-right
/// corner (mostly outside it, as WPS and Excel draw theirs), in the geo's own coordinates.
pub fn fill_options_button_rect(geo: &Geo, sh: &Sheet, target: RangeRef) -> Rect {
    let corner = geo.range_rect(sh, target).right_bottom();
    Rect::from_center_size(corner + vec2(5.0, 5.0), vec2(22.0, 22.0))
}

/// Whether the fill-options button still belongs to what is on screen: the document is the
/// one it was shown for at the same revision, and the selection is still the filled range.
/// Anything else (an edit, a new selection) spends it without a frame in between.
fn fill_options_shown(app: &SheetApp, sel: &cella_engine::Selection, fo: FillOptions) -> bool {
    sel.current() == fo.target && app.session.active().is_some_and(|d| d.uid == fo.doc && d.revision == fo.revision)
}

/// The drag's applied mode and the menu's word for it are the same fill when the menu calls
/// extending a series "extend" and the drag calls it "series".
fn same_fill_mode(a: &str, b: &str) -> bool {
    a == b || matches!((a, b), ("series", "extend") | ("extend", "series"))
}

/// The cells a fill from `src` into `target` actually writes: the target beyond the source, not the
/// source itself. `None` when the target has not grown, as when the handle is dragged back into it.
fn fill_write_range(src: RangeRef, target: RangeRef) -> Option<RangeRef> {
    if target == src {
        return None;
    }
    if target.start.row < src.start.row {
        Some(RangeRef::new(target.start, CellRef::new(src.start.row.saturating_sub(1), src.end.col)))
    } else if target.end.row > src.end.row {
        Some(RangeRef::new(CellRef::new(src.end.row.saturating_add(1), src.start.col), CellRef::new(target.end.row, src.end.col)))
    } else if target.start.col < src.start.col {
        Some(RangeRef::new(target.start, CellRef::new(src.end.row, src.start.col.saturating_sub(1))))
    } else if target.end.col > src.end.col {
        Some(RangeRef::new(CellRef::new(src.start.row, src.end.col.saturating_add(1)), CellRef::new(src.end.row, target.end.col)))
    } else {
        None
    }
}

fn fill_target(src: RangeRef, pc: CellRef) -> RangeRef {
    let below = pc.row as i64 - src.end.row as i64;
    let above = src.start.row as i64 - pc.row as i64;
    let right = pc.col as i64 - src.end.col as i64;
    let left = src.start.col as i64 - pc.col as i64;
    let vert = below.max(above);
    let horiz = right.max(left);
    if vert <= 0 && horiz <= 0 {
        return src;
    }
    if vert >= horiz {
        if below > 0 {
            RangeRef::new(src.start, CellRef::new(pc.row, src.end.col))
        } else {
            RangeRef::new(CellRef::new(pc.row, src.start.col), src.end)
        }
    } else if right > 0 {
        RangeRef::new(src.start, CellRef::new(src.end.row, pc.col))
    } else {
        RangeRef::new(CellRef::new(src.start.row, pc.col), src.end)
    }
}

/// The marching-ants predicate: the current area is the copied range (same document,
/// active sheet). Shared by the selection painter and the fill-handle painters (Excel
/// drops the handle while ants are on the copied range).
fn selection_is_copied(app: &SheetApp, sel: &cella_engine::Selection) -> bool {
    app.session.active().is_some_and(|d| {
        app.session.clipboard.as_ref().is_some_and(|c| c.doc_uid == d.uid && c.sheet == d.wb.active_sheet && c.range == sel.current())
    })
}

/// Paints the fill-handle square: white backing expanded by 1pt, cobalt square inside.
fn paint_fill_handle_square(p: &Painter, h: Rect, t: &Tokens) {
    p.rect_filled(h.expand(1.0), 0.0, Color32::WHITE);
    p.rect_filled(h, 0.0, t.sel_border);
}

/// Whether the selection's current-area end cell is actually visible in one of its panes
/// (positive-area overlap only: merely touching a pane edge does not count). A selection
/// scrolled under the frozen rows/columns is visible in none and paints/hits nothing.
fn fill_end_visible(geo: &Geo, sh: &Sheet, sel: &cella_engine::Selection) -> bool {
    let end = sel.current().end;
    let cell = geo.cell_rect(sh, end);
    geo.range_panes(RangeRef::cell(end)).iter().any(|pane| {
        let overlap_w = pane.right().min(cell.right()) - pane.left().max(cell.left());
        let overlap_h = pane.bottom().min(cell.bottom()) - pane.top().max(cell.top());
        overlap_w > 0.0 && overlap_h > 0.0
    })
}

/// The painted fill-handle square (6x6 centred on the current area's bottom-right
/// corner), present only when the end cell is visible in its pane. The square may
/// extend a few points past a freeze split into the neighbouring pane; painting
/// stays bounded to this rect.
pub fn fill_handle_paint_rect(geo: &Geo, sh: &Sheet, sel: &cella_engine::Selection) -> Option<Rect> {
    if fill_end_visible(geo, sh, sel) { Some(Rect::from_center_size(geo.range_rect(sh, sel.current()).right_bottom(), vec2(6.0, 6.0))) } else { None }
}

/// Fill-handle hit test, shared by the cursor and press paths: inside the 9pt handle
/// square around the corner AND the end cell actually visible in its pane (see
/// [`fill_end_visible`]). A press on the frozen cells covering a scrolled-under
/// corner must not start a fill drag.
fn fill_handle_hit(geo: &Geo, sh: &Sheet, sel: &cella_engine::Selection, handle: Rect, p: Pos2) -> bool {
    if !handle.contains(p) {
        return false;
    }
    fill_end_visible(geo, sh, sel)
}

fn on_border(r: Rect, p: Pos2) -> bool {
    let outer = r.expand(3.0);
    let inner = r.shrink(3.0);
    outer.contains(p) && !inner.contains(p)
}

/// The freeze handles, as in Excel for the web: a bar in the upper part of the column-header strip
/// on the frozen columns' right edge, and one in the left part of the row-header strip on the
/// frozen rows' bottom edge. With nothing frozen they sit on the corner's edges. The rest of the
/// header edge keeps resizing the column or row.
pub fn freeze_handles(geo: &Geo) -> (Rect, Rect) {
    let x = geo.cells.left() + geo.frozen_w;
    let y = geo.cells.top() + geo.frozen_h;
    let cols = Rect::from_min_max(pos2(x - 3.0, geo.head_top()), pos2(x + 3.0, geo.head_top() + geo.header_h * 0.4));
    let rows = Rect::from_min_max(pos2(geo.head_left(), y - 3.0), pos2(geo.head_left() + geo.header_w * 0.4, y + 3.0));
    (cols, rows)
}

/// How many columns (or rows) a freeze handle dropped at `p` freezes: the line boundary nearest
/// the pointer, limited so the frozen pane leaves room for the scrolling one.
fn freeze_boundary(geo: &Geo, sh: &Sheet, p: Pos2, cols: bool) -> u32 {
    if cols {
        if p.x <= geo.cells.left() {
            return 0;
        }
        let c = geo.col_at(sh, p.x);
        let (l, r) = (geo.x(sh, c), geo.x(sh, c.saturating_add(1).min(MAX_COLS - 1)));
        let b = if p.x - l > r - p.x { c.saturating_add(1) } else { c };
        let room = geo.ci.at((((geo.cells.width() - 40.0) / geo.z).max(0.0)) as f64);
        b.min(room).min(MAX_COLS - 1)
    } else {
        if p.y <= geo.cells.top() {
            return 0;
        }
        let rr = geo.row_at(sh, p.y);
        let (t, b2) = (geo.y(sh, rr), geo.y(sh, rr.saturating_add(1).min(MAX_ROWS - 1)));
        let b = if p.y - t > b2 - p.y { rr.saturating_add(1) } else { rr };
        let room = geo.ri.at((((geo.cells.height() - 40.0) / geo.z).max(0.0)) as f64);
        b.min(room).min(MAX_ROWS - 1)
    }
}

/// How near the pointer must come to a freeze handle for its bar to appear.
const FREEZE_HANDLE_REVEAL: f32 = 24.0;

/// Whether the freeze handles are drawn this frame: while one is being dragged, or while the
/// pointer is within [`FREEZE_HANDLE_REVEAL`] of one of them. Always drawn, the two bars read as
/// stray ticks on the corner rather than as something to grab; WPS and Excel desktop show nothing
/// there at all, and Excel for the web shows them on approach.
fn freeze_handles_visible(cols: Rect, rows: Rect, near: Option<Pos2>, dragging: bool) -> bool {
    dragging || near.is_some_and(|at| cols.expand(FREEZE_HANDLE_REVEAL).contains(at) || rows.expand(FREEZE_HANDLE_REVEAL).contains(at))
}

/// Paints the freeze handles (see [`freeze_handles_visible`]) and, while one is dragged, where the
/// freeze line will go.
fn paint_freeze_handles(p: &Painter, geo: &Geo, sh: &Sheet, drag: &Drag, t: &Tokens, near: Option<Pos2>) {
    let (cols, rows) = freeze_handles(geo);
    if freeze_handles_visible(cols, rows, near, matches!(drag, Drag::Freeze { .. })) {
        let bar = Color32::from_gray(150);
        p.rect_filled(Rect::from_center_size(cols.center(), vec2(3.0, cols.height())), 1.0, bar);
        p.rect_filled(Rect::from_center_size(rows.center(), vec2(rows.width(), 3.0)), 1.0, bar);
    }
    if let Drag::Freeze { cols, to: Some(to) } = *drag {
        let stroke = Stroke::new(2.0, t.accent);
        if cols {
            let x = geo.cells.left() + sh.col_left(to) as f32 * geo.z;
            p.line_segment([pos2(x, geo.head_top()), pos2(x, geo.cells.bottom())], stroke);
        } else {
            let y = geo.cells.top() + sh.row_top(to) as f32 * geo.z;
            p.line_segment([pos2(geo.head_left(), y), pos2(geo.cells.right(), y)], stroke);
        }
    }
}

fn col_edge(geo: &Geo, sh: &Sheet, x: f32) -> Option<(u32, f32)> {
    let c = geo.col_at(sh, x);
    for cc in [c, c.saturating_sub(1)] {
        let edge = geo.x(sh, cc) + sh.col_width(cc) * geo.z;
        if (x - edge).abs() <= 4.0 {
            return Some((cc, edge));
        }
    }
    None
}

fn row_edge(geo: &Geo, sh: &Sheet, y: f32) -> Option<(u32, f32)> {
    let r = geo.row_at(sh, y);
    for rr in [r, r.saturating_sub(1)] {
        let edge = geo.y(sh, rr) + sh.row_height(rr) * geo.z;
        if (y - edge).abs() <= 3.0 {
            return Some((rr, edge));
        }
    }
    None
}

/// The hidden column whose (zero-width) edge is at `x`: only just right of the boundary, as the
/// edge just left of it belongs to the visible column there.
fn hidden_col_edge(geo: &Geo, sh: &Sheet, x: f32) -> Option<u32> {
    col_edge(geo, sh, x).map(|(c, _)| c).filter(|&c| sh.col_width(c) <= 0.0)
}

fn hidden_row_edge(geo: &Geo, sh: &Sheet, y: f32) -> Option<u32> {
    row_edge(geo, sh, y).map(|(r, _)| r).filter(|&r| sh.row_height(r) <= 0.0)
}

/// A split cursor (two bars with arrows either side) painted in place of the OS cursor, which
/// has no such shape. Black on a white outline, like the system cursors.
fn paint_split_cursor(ctx: &egui::Context, at: Pos2, cols: bool) {
    ctx.set_cursor_icon(CursorIcon::None);
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("cella.split_cursor")));
    // Drawn for columns (bars vertical); rows swap the axes.
    let pt = |x: f32, y: f32| if cols { pos2(at.x + x, at.y + y) } else { pos2(at.x + y, at.y + x) };
    let arrow = |dir: f32| vec![pt(dir * 10.0, 0.0), pt(dir * 6.0, -4.0), pt(dir * 6.0, 4.0)];
    for (width, color) in [(3.0, Color32::WHITE), (1.0, Color32::BLACK)] {
        let stroke = Stroke::new(width, color);
        for bx in [-1.5, 1.5] {
            p.line_segment([pt(bx, -8.0), pt(bx, 8.0)], stroke);
        }
        p.line_segment([pt(-7.0, 0.0), pt(7.0, 0.0)], stroke);
        for dir in [-1.0, 1.0] {
            p.add(egui::Shape::convex_polygon(arrow(dir), color, Stroke::new(width - 1.0, color)));
        }
    }
}

fn is_filter_button(sh: &Sheet, geo: &Geo, p: Pos2) -> bool {
    let c = geo.cell_at(sh, p);
    sh.has_filter_button(c) && filter_button_rect(geo, sh, c).contains(p)
}

fn object_anchor(sh: &Sheet, kind: &str, id: u32) -> Option<cella_engine::model::Anchor> {
    match kind {
        "chart" => sh.charts.iter().find(|c| c.id == id).map(|c| c.anchor),
        "image" => sh.images.iter().find(|c| c.id == id).map(|c| c.anchor),
        "slicer" => sh.slicers.iter().find(|c| c.id == id).map(|c| c.anchor),
        "pivotSlicer" => sh.pivot_slicers.iter().find(|c| c.id == id).map(|c| c.anchor),
        "timeline" => sh.pivot_timelines.iter().find(|c| c.id == id).map(|c| c.anchor),
        "equation" => sh.equations.iter().find(|c| c.id == id).map(|c| c.anchor),
        _ => sh.shapes.iter().find(|c| c.id == id).map(|c| c.anchor),
    }
}

/// The object `Shift+F10` targets when one is selected: its kind, id and anchor, else none. With
/// no object selected the key opens the cell's context menu instead.
pub(crate) fn selected_object(sh: &Sheet, selected: Option<u32>) -> Option<(&'static str, u32, cella_engine::model::Anchor)> {
    let id = selected?;
    let kind = object_kind(sh, id)?;
    let anchor = object_anchor(sh, kind, id)?;
    Some((kind, id, anchor))
}

/// The kind of object `id` names on `sh`, as `object.move` spells it.
fn object_kind(sh: &Sheet, id: u32) -> Option<&'static str> {
    if sh.charts.iter().any(|o| o.id == id) {
        Some("chart")
    } else if sh.images.iter().any(|o| o.id == id) {
        Some("image")
    } else if sh.slicers.iter().any(|o| o.id == id) {
        Some("slicer")
    } else if sh.pivot_slicers.iter().any(|o| o.id == id) {
        Some("pivotSlicer")
    } else if sh.pivot_timelines.iter().any(|o| o.id == id) {
        Some("timeline")
    } else if sh.equations.iter().any(|o| o.id == id) {
        Some("equation")
    } else if sh.shapes.iter().any(|o| o.id == id) {
        Some("shape")
    } else {
        None
    }
}

/// The command that writes a dragged or nudged object's new place. A PivotTable slicer moves
/// through `slicer.move`; that command has no `dx`/`dy`, so only the anchor cell and the size are
/// written and a drag lands on a cell boundary. `timeline` never gets here: it has no move path.
fn object_move_call(kind: &str, id: u32, cell: CellRef, dx: f32, dy: f32, w: f32, h: f32) -> (&'static str, serde_json::Value) {
    if kind == "pivotSlicer" {
        ("slicer.move", json!({"slicer": id, "at": cell.a1(), "width": w, "height": h}))
    } else {
        ("object.move", json!({"kind": kind, "id": id, "at": cell.a1(), "dx": dx, "dy": dy, "width": w, "height": h}))
    }
}

/// Arrow keys on a selected object: moves it by 10 points (1 with Ctrl/Cmd), or resizes it from
/// the edge they point at with Shift. One key press is one undo step. Returns whether an object
/// took the key, so the cells' cursor stays put.
fn nudge_selected_object(app: &mut SheetApp, sh: &Sheet, key: egui::Key, shift: bool, fine: bool) -> bool {
    let Some(id) = app.selected_chart else { return false };
    let Some(kind) = object_kind(sh, id) else { return false };
    // A timeline has no move command (`slicer.move` handles slicers only), so arrows keep their
    // cell meaning for it instead of pretending to move it.
    if kind == "timeline" {
        return false;
    }
    let Some(anchor) = object_anchor(sh, kind, id) else { return false };
    let (dx, dy) = match key {
        egui::Key::ArrowLeft => (-1.0, 0.0),
        egui::Key::ArrowRight => (1.0, 0.0),
        egui::Key::ArrowUp => (0.0, -1.0),
        egui::Key::ArrowDown => (0.0, 1.0),
        _ => return false,
    };
    // Arrows follow the screen: on a right-to-left sheet the drawing is mirrored.
    let delta = if sh.right_to_left { vec2(-dx, dy) } else { vec2(dx, dy) } * if fine { 1.0 } else { 10.0 };
    let edges = if !shift {
        crate::chartview::Edges::MOVE
    } else if delta.x != 0.0 {
        // Resizing from the edge the arrow points at: grow towards it, shrink away from it.
        if delta.x > 0.0 {
            crate::chartview::Edges { right: true, ..Default::default() }
        } else {
            crate::chartview::Edges { left: true, ..Default::default() }
        }
    } else if delta.y > 0.0 {
        crate::chartview::Edges { bottom: true, ..Default::default() }
    } else {
        crate::chartview::Edges { top: true, ..Default::default() }
    };
    let f = crate::chartview::drag_frame(crate::chartview::frame_of(sh, &anchor), edges, delta, false);
    let (cell, adx, ady, w, h) = crate::chartview::anchor_of(sh, f);
    // `slicer.move` stores the anchor cell and the size but has no dx/dy, so a nudge that stays
    // inside a cell has nothing to write: keep the key and add no empty undo step.
    if kind == "pivotSlicer" && anchor.cell == cell && (anchor.width - w).abs() < 0.01 && (anchor.height - h).abs() < 0.01 {
        return true;
    }
    let (command, params) = object_move_call(kind, id, cell, adx, ady, w, h);
    let _ = app.session.run(command, params);
    app.toast = Some((object_toast(kind, &f, !shift, app.ui.language), crate::now_ms()));
    true
}

fn delete_selected_object(app: &mut SheetApp, sh: &Sheet) -> bool {
    let Some(id) = app.selected_chart else { return false };
    let Some(kind) = object_kind(sh, id) else { return false };
    if matches!(kind, "pivotSlicer" | "timeline") {
        // A PivotTable widget has its own delete command, which also clears the report's filter.
        app.run_or_alert("slicer.delete", json!({"slicer": id}));
    } else {
        app.run_or_alert("object.delete", json!({"kind": kind, "id": id}));
    }
    app.selected_chart = None;
    true
}

/// A click on a hyperlink. References select; web and e-mail addresses ask first (the dialog's
/// OK runs `link.open`); every other kind is refused with a message. The decision is the
/// engine's ([`cella_engine::links::classify`]), the same one `link.open` applies.
pub fn follow_link(app: &mut SheetApp, target: &str) {
    use cella_engine::links::{LinkKind, classify};
    match classify(target) {
        LinkKind::Internal(r) => {
            let _ = app.session.run("edit.goTo", json!({"reference": r.trim_start_matches('#')}));
            app.grid.ensure_visible = true;
        }
        LinkKind::External(url) => app.open_dialog("openLink", json!({"url": url})),
        LinkKind::Refused(why) => app.message = Some(("Hyperlink".into(), why)),
    }
}

/// The areas after a click: with `add` (Ctrl) the clicked area is added, or removed when it is already
/// selected (unless it is the only one, so the selection never ends up empty).
fn toggled_ranges(mut ranges: Vec<String>, clicked: String, add: bool) -> Vec<String> {
    if !add {
        return vec![clicked];
    }
    if ranges.len() > 1 && ranges.contains(&clicked) {
        ranges.retain(|x| *x != clicked);
    } else if !ranges.contains(&clicked) {
        ranges.push(clicked);
    }
    ranges
}

fn select_ranges(app: &mut SheetApp, r: RangeRef, add: bool, active: CellRef) {
    let current: Vec<String> =
        if add { app.session.active().map(|d| d.selection.ranges.iter().map(|x| x.a1()).collect()).unwrap_or_default() } else { vec![] };
    let clicked = r.a1();
    let ranges = toggled_ranges(current, clicked.clone(), add);
    // A removed area takes the active cell with it; `selection.set` then puts it at the start of the last area.
    let params =
        if ranges.contains(&clicked) { json!({"range": ranges.join(","), "active": active.a1()}) } else { json!({"range": ranges.join(",")}) };
    let _ = app.session.run("selection.set", params);
}

/// Publish the grid's IME anchor when the grid owns the keyboard: the active cell's on-screen
/// rectangle is the candidate window's anchor before the first key. Other controls and menus
/// keep the anchor they already published; no editor, focus request or key replay is created.
fn grid_ime(app: &SheetApp, ctx: &egui::Context, geo: &Geo, sh: &Sheet) {
    if ctx.output(|o| o.ime.is_some())
        || (app.dialog.is_some() && !find_dialog_open(app))
        || app.message.is_some()
        || app.grid.context_menu.is_some()
        || app.grid.object_menu.is_some()
        || app.grid.header_menu.is_some()
        || app.grid.fill_menu.is_some()
        || app.grid.filter_menu.is_some()
        || app.grid.list_picker.is_some()
        || app.grid.renaming_tab.is_some()
        || app.grid.drag != Drag::None
        || app.keytips.prefix().is_some()
        || egui::Popup::is_any_open(ctx)
    {
        return;
    }
    let Some(d) = app.session.active() else { return };
    let cell = d.selection.active;
    let r = geo.screen_cell_rect(sh, cell).intersect(geo.cells);
    if !(r.is_positive() && r.width() >= 1.0 && r.height() >= 1.0) {
        return;
    }
    if geo.paper.is_some() {
        let (x, y) = (
            f64::from((r.center().x - geo.cells.left()) / geo.z) + f64::from(geo.scroll.x),
            f64::from((r.center().y - geo.cells.top()) / geo.z) + f64::from(geo.scroll.y),
        );
        if !geo.paper.as_ref().is_some_and(|pg| pg.on_cells(x, y)) {
            return;
        }
    } else if sh.is_row_hidden(cell.row) || sh.is_col_hidden(cell.col) || geo.hidden_under_frozen(sh, cell) {
        return;
    }
    let cursor_x = if geo.rtl { r.right() - r.width().min(1.0) } else { r.left() };
    let spot_y = if app.x11_ime_spot { r.bottom() } else { r.top() };
    ctx.output_mut(|o| {
        o.ime = Some(egui::output::IMEOutput {
            purpose: egui::IMEPurpose::Normal,
            rect: r,
            // The candidate window must open below the cell, never over it: X11 takes
            // only the cursor rect's minimum as the spot location, so on X11 the minimum
            // sits at the cell's bottom edge (the height is kept for rect-aware platforms).
            // Other backends keep the original rect (top edge) untouched.
            cursor_rect: Rect::from_min_size(pos2(cursor_x, spot_y), vec2(1.0, r.height())),
            should_interrupt_composition: false,
        });
    });
}

/// Drop the in-flight IME preedit segment from a composition-opened edit, keeping any
/// already-committed prefix as ordinary editor text. With nothing committed yet this
/// session, restore the original cell text so the editor can never be submitted empty
/// (or as uncommitted pinyin) by accident. The edit is handed back to the normal
/// focused path.
fn drop_ime_segment(app: &mut SheetApp) {
    let Some(ed) = app.editor.as_mut() else { return };
    let seg = ed.ime_segment.chars().count();
    let total = ed.text.chars().count();
    let cut = ed.text.char_indices().nth(total.saturating_sub(seg)).map(|(i, _)| i).unwrap_or(ed.text.len());
    let base = ed.text[..cut].to_string();
    ed.text = if base.is_empty() && ed.opened_by_ime { ed.original_text.clone() } else { base };
    ed.caret = ed.text.chars().count();
    ed.caret_anchor = None;
    ed.opened_by_ime = false;
    ed.ime_segment = String::new();
    ed.ime = false;
    // No focus request here: the pending `request_focus` from edit creation is honoured
    // by the editor widget only once no competing owner holds the keyboard (stealing it
    // back unconditionally would yank focus from dialogs/menus/fields mid-interaction).
    ed.sync_caret = true;
}
/// Whether the open dialog is Find and Replace: the one dialog Excel keeps modeless, so the
/// sheet stays clickable underneath it. This only names the dialog; the grid still takes its
/// keys back only while the grid itself holds focus (see `keyboard`), so a focused Find field
/// keeps Copy/Paste/Text for itself and the sheet never receives them.
pub(crate) fn find_dialog_open(app: &SheetApp) -> bool {
    app.dialog.as_ref().is_some_and(|d| d.name == "find" && d.list_pick.is_none())
}

/// Grid keyboard handling when no text field has focus.
fn keyboard(app: &mut SheetApp, ctx: &egui::Context, resp: &egui::Response, geo: &Geo, sh: &Sheet) {
    app.grid.grid_resp_id = Some(resp.id);
    // Focus left on an editor that no longer exists goes back to the grid.
    let stale = [egui::Id::unique("cella.cell_editor"), egui::Id::unique("cella.formula_bar"), crate::text_box::editor_id()];
    let editing = app.editor.is_some() || app.text_box_editor.is_some();
    // Focus stranded on the grid's own scrollbar: when an editor disappears while focused
    // (Tab commits its cell), egui's fallback can land focus on the scrollbar segment,
    // which then owns the keyboard and every typed character is lost until a click.
    // Reclaim only that exact widget (ids stored when the scrollbars draw), never a
    // text input that legitimately holds focus.
    let focused = ctx.memory(|m| m.focused());
    let stranded_scroll = focused.is_some() && (focused == app.grid.vscroll_id || focused == app.grid.hscroll_id);
    if !editing && focused.is_some_and(|f| stale.contains(&f) || stranded_scroll) {
        if let Some(f) = focused {
            ctx.memory_mut(|m| m.surrender_focus(f));
        }
        resp.request_focus();
    }
    let other_focus = ctx.memory(|m| m.focused()).is_some_and(|f| f != resp.id && (editing || !stale.contains(&f)));
    // Find and Replace is modeless: while it is open the grid takes its keys only when the grid
    // itself holds focus (clicking a cell moves focus there, clicking a Find field moves it
    // back). No focus at all also stays with the dialog side, so the `request_focus` below can
    // never pull the keyboard off Find while focus is merely nowhere.
    let find_grid_keys = find_dialog_open(app) && focused == Some(resp.id);
    // Ordered single pass over this frame's events for a composition that opened (or is
    // opening) this edit on an actual Wayland IME backend: the editor widget has not taken
    // focus yet (gaining it would interrupt the composition and drop its opening syllable),
    // so preedit/commit updates are routed into the edit text here, in batch order, until
    // the commit lands or the composition is cancelled. Enter/Tab/Esc during the composition
    // belong to the IME (its commit/cancel arrives as Ime events this or the next batch).
    // The pass honours the same competing-owner guards as the grid keyboard entry below
    // (dialog, message box, menus, another focused widget): while one owns the IME, an
    // opening composition is abandoned back to its original cell text — never left as a
    // submittable empty/preedit editor — and the guards below then run normally.
    if app.wayland_ime && app.text_box_editor.is_none() {
        let opened_now = app.editor.as_ref().is_some_and(|ed| ed.opened_by_ime);
        let competing = (app.dialog.is_some() && !find_grid_keys)
            || app.message.is_some()
            || app.grid.filter_menu.is_some()
            || app.grid.fill_menu.is_some()
            || app.grid.context_menu.is_some()
            || app.grid.header_menu.is_some()
            || matches!(app.grid.drag, Drag::Fill { menu: true, .. })
            || other_focus;
        if opened_now && competing {
            // A competing owner took the IME: drop only the uncommitted segment (keeping
            // any committed prefix, or the original text when nothing committed yet).
            drop_ime_segment(app);
        } else if !competing && (opened_now || !editing) {
            let events = ctx.input(|i| i.events.clone());
            // Committed base: the edit text minus the in-flight preedit segment. Preedit
            // updates replace only the segment; commits append to the base in order.
            let mut base = app
                .editor
                .as_ref()
                .map(|ed| {
                    let seg = ed.ime_segment.chars().count();
                    let total = ed.text.chars().count();
                    let cut = ed.text.char_indices().nth(total.saturating_sub(seg)).map(|(i, _)| i).unwrap_or(ed.text.len());
                    ed.text[..cut].to_string()
                })
                .unwrap_or_default();
            // One activity flag for the in-flight segment: set by a non-empty preedit,
            // cleared by its commit or cancellation. A trailing empty preedit right after
            // a commit (no segment in flight) is ignored; one after a NEW segment cancels
            // that segment only.
            let mut seg_active = app.editor.as_ref().is_some_and(|ed| ed.ime);
            let mut handled_ime = false;
            for (idx, ev) in events.iter().enumerate() {
                match ev {
                    egui::Event::Ime(egui::ImeEvent::Preedit { text, .. }) => {
                        if text.is_empty() {
                            if seg_active {
                                handled_ime = true;
                                seg_active = false;
                                // An empty preedit followed by a Commit in the same batch is
                                // the IME clearing its composition on the way to committing
                                // (the commit arm below applies onto the untouched base) —
                                // not a user cancellation. Only without a following commit
                                // is it a cancel: drop just the segment (base survives).
                                let commit_follows =
                                    events[idx + 1..].iter().any(|e| matches!(e, egui::Event::Ime(egui::ImeEvent::Commit(t)) if !t.is_empty()));
                                if !commit_follows {
                                    drop_ime_segment(app);
                                    base = app.editor.as_ref().map(|ed| ed.text.clone()).unwrap_or_default();
                                }
                            }
                        } else {
                            handled_ime = true;
                            seg_active = true;
                            if app.editor.is_none() {
                                app.begin_edit(Some(text.clone()), false);
                                if let Some(ed) = app.editor.as_mut() {
                                    ed.caret = ed.text.chars().count();
                                    ed.opened_by_ime = true;
                                    ed.ime_segment = text.clone();
                                }
                                base = String::new();
                            } else if let Some(ed) = app.editor.as_mut() {
                                ed.text = format!("{base}{text}");
                                ed.caret = ed.text.chars().count();
                                ed.caret_anchor = None;
                                ed.ime_segment = text.clone();
                                // A new segment in an editor this pass already owns (just
                                // opened by a commit, or handed back by a cancel above)
                                // must stay routed here next frame, not fall to the
                                // unfocused widget's own IME handling.
                                ed.opened_by_ime = true;
                            }
                        }
                    }
                    egui::Event::Ime(egui::ImeEvent::Commit(text)) if !text.is_empty() => {
                        handled_ime = true;
                        seg_active = false;
                        base.push_str(text);
                        if app.editor.is_none() {
                            app.begin_edit(Some(base.clone()), false);
                            if let Some(ed) = app.editor.as_mut() {
                                ed.caret = ed.text.chars().count();
                                ed.ime_segment = String::new();
                            }
                        } else if let Some(ed) = app.editor.as_mut() {
                            ed.text = base.clone();
                            ed.caret = ed.text.chars().count();
                            ed.caret_anchor = None;
                            ed.ime_segment = String::new();
                            ed.request_focus = true;
                            ed.sync_caret = true;
                        }
                    }
                    #[allow(deprecated)]
                    egui::Event::Ime(egui::ImeEvent::Disabled) if seg_active => {
                        // The platform IME went away mid-composition (defensive: egui-winit
                        // currently discards winit's Disabled, so cancellations arrive as
                        // empty preedits; keep the transition correct if that changes).
                        handled_ime = true;
                        seg_active = false;
                        drop_ime_segment(app);
                        base = app.editor.as_ref().map(|ed| ed.text.clone()).unwrap_or_default();
                    }
                    _ => {}
                }
            }
            if let Some(ed) = app.editor.as_mut() {
                ed.ime = seg_active;
                if !seg_active {
                    ed.opened_by_ime = false;
                }
            }
            let still_opened = app.editor.as_ref().is_some_and(|ed| ed.opened_by_ime);
            if handled_ime || still_opened {
                // Keep the anchor published while the editor widget is still unfocused, so
                // the frame never reports "no IME" (which would toggle the platform IME).
                if app.editor.is_some() {
                    grid_ime(app, ctx, geo, sh);
                }
                return;
            }
        }
    }
    // An open filter menu owns the keyboard even when a click inside it left focus on nothing (#1516).
    // So do the fill menu (its Esc closes it, not the copy) and the right-drag that opens it (an
    // arrow key would move the selection the menu fills from).
    if app.dialog.as_ref().is_some_and(|d| d.list_pick.is_some()) {
        // H: the list picker consumes arrows / Shift+arrows / Enter / Esc itself.
        return;
    }
    if editing
        || (app.dialog.is_some() && !find_grid_keys)
        || other_focus
        || app.message.is_some()
        || app.grid.filter_menu.is_some()
        || app.grid.fill_menu.is_some()
        // An open context menu owns the keyboard for its own navigation (grid::menu_keys).
        || app.grid.context_menu.is_some()
        || app.grid.object_menu.is_some()
        || app.grid.header_menu.is_some()
        || matches!(app.grid.drag, Drag::Fill { menu: true, .. })
    {
        return;
    }
    if ctx.memory(|m| m.focused()).is_none() {
        resp.request_focus();
    }
    // The grid owns arrows, Tab and Escape (egui would otherwise move focus between widgets).
    ctx.memory_mut(|m| {
        m.set_focus_lock_filter(resp.id, egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true })
    });
    let events = ctx.input(|i| i.events.clone());
    if find_grid_keys {
        // Escape on the sheet (cancel a copy, clear the format painter) is the sheet's, not
        // Find's: take it out of this frame's input so the dialog shell does not also close Find
        // on the same press. The cloned events above still carry it to the loop below.
        let _ = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    }
    // A shortcut key that also types a character (Shift+Space sends Text(" ")) must not start an edit.
    let shortcut_pressed = events.iter().any(|e| {
        matches!(e, egui::Event::Key { pressed: true, modifiers: m, key, .. }
            if !m.alt && (m.ctrl || m.command || (m.shift && *key == egui::Key::Space)))
    });
    let page = ((geo.cells.height() / geo.z) / sh.default_row_height).floor().max(1.0) as i64;
    // Alt shortcuts type their character too on Windows and Linux (Alt+= sends Text("=")): once
    // a shortcut ran, that text must not start an edit over what it just did.
    let mut shortcut_ran = false;
    for ev in events {
        match ev {
            egui::Event::Copy => {
                app.copy_to_clipboard(ctx, "edit.copy");
            }
            egui::Event::Cut => {
                app.copy_to_clipboard(ctx, "edit.cut");
            }
            egui::Event::Paste(text) => app.paste_external(text),
            // A composing IME does not send `Text`: the platform's commit arrives as an `Ime`
            // event. With no editor open it starts one — the edit Excel opens as the composition
            // begins — and the commit's characters are placed in it. The preedit that opened the
            // edit is not kept as text: the IME's next update carries the whole composition.
            egui::Event::Ime(egui::ImeEvent::Commit(text)) if !text.is_empty() => {
                app.begin_edit(Some(text), false);
                if let Some(ed) = app.editor.as_mut() {
                    ed.caret = ed.text.chars().count();
                }
                return;
            }
            egui::Event::Ime(egui::ImeEvent::Preedit { text, .. }) if !text.is_empty() => {
                app.begin_edit(Some(String::new()), false);
                return;
            }
            egui::Event::Text(_) if shortcut_pressed || shortcut_ran => {}
            egui::Event::Text(text) if text.chars().all(|c| !c.is_control()) && !text.is_empty() => {
                app.begin_edit(Some(text), false);
                if let Some(ed) = app.editor.as_mut() {
                    ed.caret = ed.text.chars().count();
                }
                return;
            }
            egui::Event::Key { key, physical_key, pressed: true, modifiers: m, .. } => {
                use egui::Key;
                if crate::keymap::dispatch(app, ctx, key, physical_key, m, geo, sh) {
                    shortcut_ran = true;
                    continue;
                }
                let cmd = m.command;
                let shift = m.shift;
                // Tab moves between the value tiles of a selected pivot slicer (Shift+Tab back),
                // keeping grid focus where it is; every other selection keeps Tab for cells.
                // Arrows are not used for tiles: a selected object takes them for nudging.
                if key == Key::Tab && crate::slicer_view::tab(app, sh, if shift { -1 } else { 1 }) {
                    continue;
                }
                // A selected object takes the arrows: move it, or resize it with Shift (Ctrl or
                // Cmd for one-point steps), as Excel does. Escape below drops the selection.
                if matches!(key, Key::ArrowUp | Key::ArrowDown | Key::ArrowLeft | Key::ArrowRight)
                    && nudge_selected_object(app, sh, key, shift, cmd || m.ctrl)
                {
                    continue;
                }
                let mv = |app: &mut SheetApp, dr: i64, dc: i64| {
                    let _ = app.session.run("selection.move", json!({"dr": dr, "dc": dc, "extend": shift, "jump": cmd}));
                    app.grid.ensure_visible = true;
                    app.grid.reveal_moving_end = shift;
                };
                match key {
                    Key::ArrowUp => mv(app, -1, 0),
                    Key::ArrowDown => mv(app, 1, 0),
                    // Arrows follow the screen: on a right-to-left sheet Left goes to the next column.
                    Key::ArrowLeft => mv(app, 0, if sh.right_to_left { 1 } else { -1 }),
                    Key::ArrowRight => mv(app, 0, if sh.right_to_left { -1 } else { 1 }),
                    Key::PageDown if !cmd => mv(app, page, 0),
                    Key::PageUp if !cmd => mv(app, -page, 0),
                    Key::PageDown => app.run_or_alert("sheet.next", json!({})),
                    Key::PageUp => app.run_or_alert("sheet.previous", json!({})),
                    Key::Home if cmd => {
                        let r = sh.freeze.map(|f| f.0).unwrap_or(0);
                        let c = sh.freeze.map(|f| f.1).unwrap_or(0);
                        let _ = app.session.run("selection.set", json!({"cell": CellRef::new(r, c).a1()}));
                        app.grid.ensure_visible = true;
                    }
                    Key::End if cmd => {
                        let end = sh.used_range().map(|u| u.end).unwrap_or_default();
                        let _ = app.session.run("selection.set", json!({"cell": end.a1()}));
                        app.grid.ensure_visible = true;
                    }
                    Key::Home => {
                        let a = app.session.active().map(|d| d.selection.active).unwrap_or_default();
                        let _ = app.session.run("selection.set", json!({"cell": CellRef::new(a.row, 0).a1()}));
                        app.grid.ensure_visible = true;
                    }
                    // A focused tile of the selected slicer toggles through `slicer.toggle`.
                    Key::Enter if crate::slicer_view::toggle_focused(app, sh) => {}
                    // Excel: Enter while a copied range is marked pastes it and ends copy mode.
                    Key::Enter if !m.alt && !m.ctrl && !shift && !cmd && app.session.clipboard.is_some() => {
                        app.run_or_alert("edit.paste", json!({}));
                        app.session.clipboard = None;
                        app.grid.ensure_visible = true;
                    }
                    Key::Enter => {
                        if m.alt || m.ctrl {
                            app.begin_edit(None, false);
                        } else {
                            app.move_after_enter(if shift { -1 } else { 1 }, 0);
                        }
                    }
                    Key::Tab => app.move_after_enter(0, if shift { -1 } else { 1 }),
                    Key::F2 => app.begin_edit(None, false),
                    Key::Delete if delete_selected_object(app, sh) => {}
                    Key::Delete => app.run_or_alert("edit.clearContents", json!({})),
                    Key::Backspace if delete_selected_object(app, sh) => {}
                    Key::Backspace => {
                        // Excel for Mac: Delete clears the cell and starts editing it.
                        app.run_or_alert("edit.clearContents", json!({}));
                        if app.session.active().is_some_and(|d| d.selection.is_single_cell()) {
                            app.begin_edit(Some(String::new()), false);
                        }
                    }
                    Key::Escape => {
                        app.session.clipboard = None;
                        app.session.format_painter = None;
                        // Excel: Escape leaves the object and returns to the cells.
                        app.selected_chart = None;
                    }
                    Key::Space if !cmd && !shift && is_checkbox(sh, app) => app.run_or_alert("cell.toggleCheckbox", json!({})),
                    Key::F8 if m.alt => {
                        app.open_dialog("macros", json!({}));
                    }
                    Key::F9 => app.run_or_alert("formulas.calculateNow", json!({})),
                    // F4 repeats the last edit or format, as in Excel and WPS. A command that
                    // takes a target runs on the current selection instead of the one it ran on:
                    // bold on A1, select C3, F4, and C3 goes bold.
                    Key::F4 if !cmd => {
                        if let Some((id, mut params)) = app.last_action.clone() {
                            if let Some(obj) = params.as_object_mut() {
                                let target = app.session.active().map(|d| d.selection.current().a1()).unwrap_or_default();
                                for key in ["range", "cell"] {
                                    if obj.contains_key(key) {
                                        obj.insert(key.to_string(), json!(target));
                                    }
                                }
                            }
                            let _ = app.run(&id, params);
                        }
                    }
                    _ if cmd && !crate::keymap::altgr_text(ctx, m, ctx.os() == egui::os::OperatingSystem::Mac) => {
                        crate::ribbon::shortcut(app, key, m)
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    // Publish the anchor only when the grid owns the keyboard, or while a composition that
    // opened the edit is still running unfocused (the one-fill gap). A real focused control
    // (formula field, text box, search) keeps its own anchor and is never overwritten:
    // `grid_ime` itself also yields whenever this frame already published an IME output.
    if resp.has_focus() || app.editor.as_ref().is_some_and(|ed| ed.opened_by_ime) {
        grid_ime(app, ctx, geo, sh);
    }
}

fn in_cell_editor(app: &mut SheetApp, ui: &mut egui::Ui, geo: &Geo, sh: &Sheet, wb: &Workbook) {
    let Some(ed) = app.editor.as_ref() else { return };
    if ed.sheet != wb.active_sheet {
        return;
    }
    let cell = ed.cell;
    let rect = match sh.merge_at(cell) {
        Some(m) => geo.range_rect(sh, m),
        None => geo.cell_rect(sh, cell),
    };
    let st = wb.styles.get(sh.style_id(cell)).clone();
    let size = st.font.size * 96.0 / 72.0 * geo.z;
    let font = FontId::new(size, theme::cell_family(&st.font.name, st.font.bold, st.font.italic));
    let lines = ed.text.lines().count().max(1) as f32 + if ed.text.ends_with('\n') { 1.0 } else { 0.0 };
    // Wrap Text: the editor keeps the column's width and wraps, growing down as Excel's does.
    // Otherwise it widens to the text's one-line width.
    let wrap = st.align.wrap;
    let (w, h) = if wrap {
        // The field wraps at the width it is given (the editor's less its 2 px inset a side): its
        // frame is `Frame::NONE`, so no text margin is taken off.
        let wrapped = ui.painter().layout(ed.text.clone(), font.clone(), Color32::BLACK, (rect.width() - 4.0).max(1.0));
        (rect.width(), (wrapped.size().y.max(size * 1.3 * lines) + 4.0).max(rect.height()))
    } else {
        let text_w = app.text.measure(ui.ctx(), &font, &ed.text, crate::text::base_direction(&ed.text, sh.right_to_left));
        // Excel keeps the cell's height for one line and only grows for extra lines.
        let h = if lines > 1.0 { (size * 1.3 * lines + 4.0).max(rect.height()) } else { rect.height() };
        ((text_w + 14.0).max(rect.width()).min(geo.cells.right() - rect.left()), h)
    };
    // Grows to the left on a right-to-left sheet.
    let erect = geo.mirror_rect(Rect::from_min_size(rect.min, vec2(w, h)));
    let fill = match st.fill.pattern {
        PatternType::Solid => st.fill.fg.resolve(&wb.theme).map(theme::color32).unwrap_or(Color32::WHITE),
        _ => Color32::WHITE,
    };
    let split = pos2(geo.cells.left() + geo.frozen_w, geo.cells.top() + geo.frozen_h);
    let quadrant = Rect::from_min_max(
        pos2(if cell.col >= geo.fc { split.x } else { geo.cells.left() }, if cell.row >= geo.fr { split.y } else { geo.cells.top() }),
        pos2(if cell.col >= geo.fc { geo.cells.right() } else { split.x }, if cell.row >= geo.fr { geo.cells.bottom() } else { split.y }),
    );
    let clip = ui.clip_rect().intersect(quadrant);
    let painter = ui.painter().with_clip_rect(clip);
    painter.rect_filled(erect, 0.0, fill);
    painter.rect_stroke(erect.expand(1.0), 0.0, Stroke::new(2.0, Tokens::get(ui.ctx()).sel_border), StrokeKind::Middle);
    let id = egui::Id::unique("cella.cell_editor");
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(erect.shrink2(vec2(2.0, 1.0))));
    child.set_clip_rect(clip);
    // The theme's caret is meant for the UI chrome and vanishes on some fills (and, in the dark
    // theme, on the white paper): pick black or white against the fill, like Excel.
    child.visuals_mut().text_cursor.stroke.color = ink_on(fill);
    crate::formula_bar::editor_widget(app, &mut child, id, font, wrap, erect.width() - 4.0);
}

/// Test the popup itself, not whether the pointer is over any part of the app.
/// A trigger can sit outside its popup, so its opening click must be ignored.
fn popup_dismissed(response: &egui::Response, was_open: bool) -> bool {
    response.ctx.input(|i| !i.focused || i.key_pressed(egui::Key::Escape)) || (was_open && response.clicked_elsewhere())
}

/// Black or white, whichever reads on `fill` (the threshold chart labels use).
fn ink_on(fill: Color32) -> Color32 {
    let l = 0.299 * fill.r() as f32 + 0.587 * fill.g() as f32 + 0.114 * fill.b() as f32;
    if l < 150.0 { Color32::WHITE } else { Color32::BLACK }
}

/// The table whose header cell (`row`, `col`) was clicked, not just the first table in the column.
fn filter_table_range(sh: &Sheet, col: u32, row: u32) -> Option<RangeRef> {
    sh.tables.iter().find(|t| t.range.start.row == row && col >= t.range.start.col && col <= t.range.end.col).map(|t| t.range)
}

/// Hosts the filter dropdown inside `safe`, the shared popup area below the title bar. Its
/// position, layer and identity are grid popup concerns; the menu body lives in
/// `grid::filter_menu`.
fn filter_popup_area<R>(
    ui: &mut egui::Ui,
    at: Pos2,
    width: f32,
    safe: Rect,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    egui::Area::new(egui::Id::unique("filter_menu"))
        .fixed_pos(at + vec2(-(width / 2.0), 10.0))
        .order(egui::Order::Foreground)
        .constrain_to(safe)
        .show(ui.ctx(), add_contents)
}

/// The filter list's entry for a column's blank cells, as the engine spells it: the one label in
/// the menu that is chrome rather than a cell's text, so it is drawn in the interface language.
const FILTER_BLANKS: &str = "(Blanks)";

/// Where the keyboard is in an open context menu. `items` records the list it was moved in, so a
/// menu whose items changed (Insert Copied Cells appeared) starts unhighlighted instead of
/// activating the wrong row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MenuNav {
    pub items: usize,
    pub selected: usize,
}

/// The keys an open context menu owns, consumed before the grid's own keyboard pass: arrows,
/// Home/End, Enter/Space and Escape. Nothing is focused, so the grid keeps the keyboard for
/// everything else and loses nothing when the menu closes. Returns `(close, activate, moved)`
/// where `activate` is an index into `items` and `moved` says a navigation key was taken, so a
/// scrollable menu can bring the highlighted row into view even when the highlight did not change.
fn menu_keys(ui: &egui::Ui, items: &[(&str, &str)], nav: &mut Option<MenuNav>) -> (bool, Option<usize>, bool) {
    let actionable: Vec<usize> = items.iter().enumerate().filter(|(_, (label, _))| *label != "-").map(|(at, _)| at).collect();
    let Some(first) = actionable.first().copied() else { return (false, None, false) };
    let (down, up, home, end, enter, space, escape) = ui.input_mut(|i| {
        let plain = egui::Modifiers::NONE;
        (
            i.consume_key(plain, egui::Key::ArrowDown),
            i.consume_key(plain, egui::Key::ArrowUp),
            i.consume_key(plain, egui::Key::Home),
            i.consume_key(plain, egui::Key::End),
            i.consume_key(plain, egui::Key::Enter),
            i.consume_key(plain, egui::Key::Space),
            i.consume_key(plain, egui::Key::Escape),
        )
    });
    // Space also arrives as text: it must not start editing the cell behind the menu.
    ui.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Text(text) if text.trim().is_empty())));
    if escape {
        return (true, None, false);
    }
    let current = nav.filter(|n| n.items == items.len()).map(|n| n.selected).filter(|at| actionable.contains(at));
    if down || up || home || end {
        let at = current.and_then(|sel| actionable.iter().position(|item| *item == sel));
        let next = if home {
            actionable.first().copied()
        } else if end {
            actionable.last().copied()
        } else if down {
            let step = at.map_or(0, |i| i.saturating_add(1) % actionable.len());
            actionable.get(step).copied()
        } else {
            let step = at.map_or(actionable.len().saturating_sub(1), |i| (i + actionable.len().saturating_sub(1)) % actionable.len());
            actionable.get(step).copied()
        };
        if let Some(next) = next {
            *nav = Some(MenuNav { items: items.len(), selected: next });
        }
    }
    if enter || space {
        // Excel opens the menu unhighlighted and Enter takes the first item.
        return (false, current.or(Some(first)), false);
    }
    (false, None, down || up || home || end)
}

/// Run the action a context-menu row names. Shared by mouse clicks and keyboard activation.
/// The saved SQL query whose answer covers a cell, if one does: the rule the right-click and the
/// grid's badge both answer to.
/// What a click on a cell inserts into the formula being typed: Excel's "Generate GetPivotData"
/// writes a GETPIVOTDATA call when the cell is a value of a PivotTable report (unless that report
/// has the option off), and a reference - with its sheet named when it is another sheet - otherwise.
pub(crate) fn point_text(wb: &Workbook, active_sheet: usize, active_name: &str, editor_sheet: usize, range: RangeRef, at: CellRef) -> String {
    if range.is_single()
        && let Some(f) = cella_engine::pivot::click_reference(wb, active_sheet, at)
    {
        return f;
    }
    let text = if range.is_single() { at.a1() } else { range.a1() };
    if editor_sheet != active_sheet { format!("{}!{text}", cella_engine::formula::quote_sheet(active_name)) } else { text }
}

pub(crate) fn query_covering<'a>(wb: &'a Workbook, sheet: &str, cell: CellRef) -> Option<&'a str> {
    wb.sql_queries.iter().find_map(|q| {
        if q.rows == 0 || q.cols == 0 || q.sheet != sheet {
            return None;
        }
        let anchor = CellRef::parse(&q.at)?;
        let end = anchor.offset_clamped(i64::from(q.rows) - 1, i64::from(q.cols) - 1);
        RangeRef::new(anchor, end).contains(cell).then_some(q.name.as_str())
    })
}

fn run_menu_item(app: &mut SheetApp, ui: &egui::Ui, id: &str) {
    match id {
        "ui:pasteValues" => {
            // The row was painted from a valid copy; check again because the clipboard can move
            // while the menu stands open.
            if paste_values_available(app) {
                app.run_or_alert("edit.pasteSpecial", json!({"what": "values"}));
            }
        }
        "ui:pasteSpecial" => app.open_dialog("pasteSpecial", json!({})),
        "ui:insertPaste" => app.open_dialog("insertPaste", json!({})),
        "ui:insertCells" => {
            if whole_sheet_selected(app) {
                whole_sheet_toast(app);
            } else {
                app.open_dialog("insertCells", json!({}));
            }
        }
        "ui:deleteCells" => {
            if whole_sheet_selected(app) {
                whole_sheet_toast(app);
            } else {
                app.open_dialog("deleteCells", json!({}));
            }
        }
        "ui:wholeSheetNoop" => whole_sheet_toast(app),
        "ui:formatCells" => app.open_dialog("formatCells", json!({})),
        "ui:newComment" => app.open_dialog("comment", json!({"threaded": true})),
        "ui:newNote" => app.open_dialog("comment", json!({"threaded": false})),
        "ui:defineName" => app.open_dialog("defineName", json!({})),
        "ui:insertLink" => app.open_dialog("insertLink", json!({})),
        "ui:pickList" => app.open_dialog("pickList", json!({})),
        "ui:rowHeight" => app.open_dialog("rowHeight", json!({})),
        "ui:columnWidth" => app.open_dialog("columnWidth", json!({})),
        "ui:refreshQuery" => {
            if let Some(name) = app.grid.menu_cell.and_then(|cell| {
                let d = app.session.active()?;
                let sh = d.wb.active()?;
                query_covering(&d.wb, &sh.name, cell).map(str::to_string)
            }) {
                app.run_or_alert("data.sqlRefresh", json!({"name": name}));
            }
        }
        "ui:filterValue" => {
            if let Some(d) = app.session.active() {
                let a = d.selection.active;
                let text = d.wb.active().map(|sh| cella_engine::display::cell_text(&d.wb, sh, a)).unwrap_or_default();
                let has = d.wb.active().is_some_and(|sh| sh.autofilter.is_some());
                if !has {
                    let _ = app.run("data.filter", json!({}));
                }
                app.run_or_alert("data.filterBy", json!({"column": col_to_letters(a.col), "values": [text]}));
            }
        }
        "edit.copy" | "edit.cut" => app.copy_to_clipboard(ui.ctx(), id),
        "edit.paste" => app.paste_from_clipboard(),
        "ui:insertColumnsRight" => insert_columns_to_right(app),
        other => app.run_or_alert(other, json!({})),
    }
}

/// Insert as many blank columns immediately to the right of the current selection as it holds
/// (WPS 在右侧插入列）. `home.insertColumns` inserts at the start of the `cols` range and takes
/// `count` (defaulting to the range width), so passing the column after the selection with the
/// selection's width as the count lands the new columns exactly there; the vacated columns and
/// every formula pointing at them shift right with the old data. A range running off the sheet
/// is refused by the engine and shown as an alert, never a panic.
///
/// With several areas selected, every area gets its own blank run to its right: the right-edge
/// columns are built in the selection's own coordinates, rightmost first, and handed to the
/// engine as one comma-separated `cols` list, so the batch is one command (one undo step,
/// refused whole at the sheet edge) instead of one call per area. A single area keeps the
/// `count` form it always used.
fn insert_columns_to_right(app: &mut SheetApp) {
    let params = {
        let Some(d) = app.session.active() else { return };
        match d.selection.ranges.as_slice() {
            [cur] => {
                let count = cur.end.col.saturating_sub(cur.start.col).saturating_add(1).max(1);
                let Some(at) = cur.end.col.checked_add(1) else { return };
                json!({"cols": col_to_letters(at), "count": count})
            }
            areas if areas.len() > 1 => {
                let mut rights: Vec<(u32, u32)> = Vec::new();
                for r in areas {
                    let Some(at) = r.end.col.checked_add(1) else { return };
                    let width = r.end.col.saturating_sub(r.start.col).saturating_add(1).max(1);
                    rights.push((at, width));
                }
                rights.sort_unstable_by_key(|b| std::cmp::Reverse(b.0));
                let cols = rights
                    .iter()
                    .map(|&(at, width)| {
                        if width == 1 {
                            col_to_letters(at)
                        } else {
                            format!("{}:{}", col_to_letters(at), col_to_letters(at.saturating_add(width - 1)))
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(",");
                json!({"cols": cols})
            }
            _ => return,
        }
    };
    app.run_or_alert("home.insertColumns", params);
}

/// The rows of the cell menu, as data: the tests sweep this list so a new row cannot arrive
/// without its letter, and the menu itself is only the renderer of it.
/// One row of the cell menu: a plain action, or a group whose items open in a submenu,
/// as WPS groups Delete/Insert/Clear/Filter/Sort (see `plan/wps-detail-parity.md`).
/// Separators are `Item("-", "")`, as in the flat lists the header menus still use.
#[derive(Clone, Debug, PartialEq)]
pub enum CellMenuEntry {
    Item(&'static str, &'static str),
    /// Label, group id, items.
    Group(&'static str, &'static str, Vec<(&'static str, &'static str)>),
}

impl CellMenuEntry {
    pub fn label(&self) -> &'static str {
        match self {
            CellMenuEntry::Item(label, _) | CellMenuEntry::Group(label, ..) => label,
        }
    }

    pub fn is_group(&self) -> bool {
        matches!(self, CellMenuEntry::Group(..))
    }

    /// The group's items, or the row itself as a one-item list for a plain action.
    pub fn items(&self) -> Vec<(&'static str, &'static str)> {
        match self {
            CellMenuEntry::Item(label, id) => vec![(*label, *id)],
            CellMenuEntry::Group(_, _, items) => items.clone(),
        }
    }
}

pub fn cell_menu_entries(app: &mut SheetApp) -> Vec<CellMenuEntry> {
    let paste_values = paste_values_available(app);
    cell_menu_entries_with(app, paste_values)
}

/// Whether the selection is the whole sheet (every area spans all rows and all columns, as
/// Ctrl+A twice selects). Inserting or deleting rows or columns there has no meaning, so the
/// context menus' Insert/Delete rows and the Ctrl+Shift+= / Ctrl+- shortcuts explain that with a
/// toast instead of opening the shift dialog. Mirrors `whole_sheet` in the ribbon shortcuts.
fn whole_sheet_selected(app: &SheetApp) -> bool {
    app.session.active().is_some_and(|d| !d.selection.ranges.is_empty() && d.selection.ranges.iter().all(|r| r.is_full_rows() && r.is_full_cols()))
}

/// The toast for an insert/delete that has nowhere to go on a whole-sheet selection. The
/// English text is the translation key; the toast widget translates it for display.
fn whole_sheet_toast(app: &mut SheetApp) {
    app.toast = Some(("Whole sheet selected: nothing to insert or delete here.".to_string(), crate::now_ms()));
}

/// The cell menu's Delete row: with whole rows or whole columns selected it deletes them
/// straight away, as the header menu and Ctrl+- already do (WPS/Excel: right-click, D, done),
/// so a multi-column selection does not stop at a dialog asking how to shift. Any other
/// selection keeps the dialog, except the whole sheet, which does nothing (see
/// `whole_sheet_selected`). Mirrors `whole_lines` in the ribbon shortcuts.
fn cell_menu_delete_item(app: &SheetApp) -> (&'static str, &'static str) {
    if whole_sheet_selected(app) {
        return ("Delete", "ui:wholeSheetNoop");
    }
    let (cols, rows) = match app.session.active() {
        Some(d) => {
            let sel = &d.selection;
            let whole = |rows: bool| {
                !sel.ranges.is_empty()
                    && sel.ranges.iter().all(|r| if rows { r.is_full_rows() && !r.is_full_cols() } else { r.is_full_cols() && !r.is_full_rows() })
            };
            (whole(false), whole(true))
        }
        None => (false, false),
    };
    if cols {
        ("Delete", "home.deleteColumns")
    } else if rows {
        ("Delete", "home.deleteRows")
    } else {
        ("Delete…", "ui:deleteCells")
    }
}

/// The cell menu's Insert rows: a whole-column selection offers inserting straight away
/// on either side (WPS: 在左侧插入列 / 在右侧插入列）, as Ctrl+Shift+= does on the left; a
/// whole-row selection inserts above. Several areas go direct too, exactly like Delete:
/// the engine inserts at every selected area at once (`home.insertRows` /
/// `home.insertColumns` on a selection inserts above/left of each area), and the
/// right-hand insert builds one run per area. A partial selection keeps the dialog.
/// Mirrors `whole_lines` in the ribbon shortcuts.
fn cell_menu_insert_items(app: &SheetApp) -> Vec<(&'static str, &'static str)> {
    if whole_sheet_selected(app) {
        return vec![("Insert", "ui:wholeSheetNoop")];
    }
    let direct = match app.session.active() {
        Some(d) => {
            let sel = &d.selection;
            let whole = |rows: bool| {
                !sel.ranges.is_empty()
                    && sel.ranges.iter().all(|r| if rows { r.is_full_rows() && !r.is_full_cols() } else { r.is_full_cols() && !r.is_full_rows() })
            };
            if whole(false) {
                "home.insertColumns"
            } else if whole(true) {
                "home.insertRows"
            } else {
                ""
            }
        }
        None => "",
    };
    match direct {
        "home.insertColumns" => vec![("Insert Columns to the Left", "home.insertColumns"), ("Insert Columns to the Right", "ui:insertColumnsRight")],
        "home.insertRows" => vec![("Insert", "home.insertRows")],
        _ => vec![("Insert…", "ui:insertCells")],
    }
}

/// The rows for an open menu. `paste_values` is decided when the menu opens and stays
/// for its lifetime, so a clipboard read cannot make a row disappear and move the ones
/// below it under the pointer or the keyboard.
///
/// WPS order (probed 2026-12-30, `plan/wps-detail-parity.md`): clipboard first, then the
/// Delete/Insert/Clear groups, Pick From Drop-down, Filter, Sort, the comment rows, Link,
/// Format Painter and Format Cells. Cella-only rows WPS does not carry (Paste Special and
/// Paste Values in the clipboard block, New Note after New Comment, Insert Copied Cells
/// inside Insert, Define Name at the end) keep their places beside their WPS neighbours so
/// no command leaves the menu.
fn cell_menu_entries_with(app: &mut SheetApp, paste_values: bool) -> Vec<CellMenuEntry> {
    use CellMenuEntry::{Group, Item};
    let mut insert_items = cell_menu_insert_items(app);
    if let Some(item) = insert_copied_item(app) {
        insert_items.push(item);
    }
    let mut entries: Vec<CellMenuEntry> = vec![Item("Cut", "edit.cut"), Item("Copy", "edit.copy"), Item("Paste", "edit.paste")];
    if paste_values {
        entries.push(Item("Paste Values", "ui:pasteValues"));
    }
    entries.extend([
        Item("Paste Special…", "ui:pasteSpecial"),
        Item("-", ""),
        // The delete row keeps its direct/dialog shape (see `cell_menu_delete_item`); only
        // its home changes, from a flat row to the Delete group's one item.
        Group("Delete", "delete", vec![cell_menu_delete_item(app)]),
        Group("Insert", "insert", insert_items),
        // The clearing group: Clear Contents first (the Delete-key action, where it always
        // sat), then the ribbon Clearing group's other commands under their own names, so
        // each row removes exactly what its label says and nothing else.
        Group(
            "Clear Contents",
            "clear",
            vec![
                ("Clear Contents", "edit.clearContents"),
                ("Clear All", "edit.clearAll"),
                ("Clear Formats", "edit.clearFormats"),
                ("Clear Comments and Notes", "edit.clearComments"),
                ("Clear Hyperlinks", "edit.clearHyperlinks"),
            ],
        ),
        Item("Pick From Drop-down List…", "ui:pickList"),
        Group("Filter", "filter", vec![("Filter by Selected Cell's Value", "ui:filterValue")]),
        Group("Sort", "sort", vec![("Sort A to Z", "data.sortAscending"), ("Sort Z to A", "data.sortDescending")]),
        Item("-", ""),
        Item("New Comment", "ui:newComment"),
        Item("New Note", "ui:newNote"),
        Item("-", ""),
        Item("Link…", "ui:insertLink"),
        Item("Format Painter", "edit.formatPainter"),
        Item("Format Cells…", "ui:formatCells"),
        Item("Define Name…", "ui:defineName"),
    ]);
    // A saved SQL query's answer can be refreshed from the area it lands in, which is the gesture a
    // person reaches for when they see the badge on it.
    // A saved query's answer can be refreshed from the area it lands in, which is the gesture the
    // badge on it invites. Asked every frame from the click's cell, so a stale name cannot be acted
    // on after the workbook changes under an open menu.
    let query = app.grid.menu_cell.and_then(|cell| {
        let d = app.session.active()?;
        let sh = d.wb.active()?;
        query_covering(&d.wb, &sh.name, cell).map(str::to_string)
    });
    if query.is_some() {
        entries.insert(0, Item("Refresh Query", "ui:refreshQuery"));
        entries.insert(1, Item("-", ""));
    }
    entries
}

/// Whether the cell menu may offer Paste Values: Cella itself copied a block (a cut is not a
/// copy), and the system clipboard has not moved to other text. An unpublished copy (control
/// channel or MCP) is still current while the system clipboard keeps the text recorded at copy
/// time, the rule ordinary Paste already follows. A host that cannot read its clipboard falls back
/// to Cella's copy, as ordinary Paste does. A cut is never offered: values-only would leave the
/// cut pending, and the next ordinary paste could then move the source.
fn paste_values_available(app: &mut SheetApp) -> bool {
    if app.session.clipboard.as_ref().is_none_or(|clip| clip.cut) {
        return false;
    }
    match app.system_clipboard_text() {
        None => true,
        Some(system) => {
            let Some(clip) = app.session.clipboard.as_ref() else { return false };
            SheetApp::same_clipboard_text(Some(system.as_str()), Some(clip.text.as_str()))
                || app.clipboard_text_at_copy.as_deref().is_some_and(|old| SheetApp::same_clipboard_text(Some(system.as_str()), Some(old)))
        }
    }
}

/// The id of the one clipboard decision an open cell menu keeps.
fn cell_menu_paste_values_id() -> egui::Id {
    egui::Id::unique("cella.cell_menu_paste_values")
}

/// Whether this open cell menu includes Paste Values. The system clipboard is read once
/// when the menu opens, plus once when the row is clicked; a row appearing or vanishing
/// between frames would shift every later row under the pointer or the keyboard. The
/// click re-checks freshness, so a menu opened before the clipboard changed cannot run
/// the stale snapshot, and a miss runs no other row.
fn menu_paste_values(app: &mut SheetApp, ui: &egui::Ui) -> bool {
    let frame = ui.ctx().cumulative_frame_nr();
    if let Some((last, available)) = ui.ctx().data(|d| d.get_temp::<(u64, bool)>(cell_menu_paste_values_id()))
        && (last == frame || last.saturating_add(1) == frame)
    {
        ui.ctx().data_mut(|d| d.insert_temp(cell_menu_paste_values_id(), (frame, available)));
        return available;
    }
    let available = paste_values_available(app);
    ui.ctx().data_mut(|d| d.insert_temp(cell_menu_paste_values_id(), (frame, available)));
    available
}

/// The header menus' (and cell-menu submenus') mnemonics over the plain sequential pool
/// ([`crate::widgets::menu_letters`]), with some rows holding a letter of their own, as
/// WPS/Excel spell them: Insert Columns to the Right answers to R, Format Cells… to F and
/// Hide (header menus) to H; the cell menu's top level has its own table
/// ([`cell_menu_letters`], WPS letters for its groups) and Paste Values' V lives there.
/// The reserved letters are held before the pool runs, so rows that would have taken them
/// in order slide to their next free letter instead. The conditional rows (Insert Copied
/// Cells, Refresh Query) stay outside the pool too: they appear only with a clipboard
/// copy or a saved query underneath. They take a leftover letter afterwards, if one is
/// left in their own label.
fn menu_letters_with_forced_rows(items: &[(&str, &str)]) -> Vec<Option<char>> {
    fn forced_letter(label: &str, id: &str) -> Option<char> {
        Some(match (label, id) {
            // On the whole sheet the column header's Insert Right row becomes the no-op toast
            // row; it keeps R by label so I and R both answer (and toast) there, as they
            // insert everywhere else.
            (_, "ui:insertColumnsRight") | ("Insert Columns to the Right", _) => 'r',
            (_, "ui:formatCells") => 'f',
            (_, "ui:insertLink") => 'l',
            (_, "home.hideRows" | "home.hideColumns") => 'h',
            _ => return None,
        })
    }
    fn conditional_row(id: &str) -> bool {
        matches!(id, "ui:pasteValues" | "home.insertCopiedCells" | "ui:insertPaste" | "ui:refreshQuery")
    }
    fn first_free(label: &str, used: &[char]) -> Option<char> {
        label.chars().filter(char::is_ascii_alphabetic).map(|c| c.to_ascii_lowercase()).find(|c| !used.contains(c))
    }
    let mut used: Vec<char> = items.iter().filter_map(|(label, id)| forced_letter(label, id)).collect();
    let mut letters: Vec<Option<char>> = Vec::with_capacity(items.len());
    for (label, id) in items {
        if conditional_row(id) {
            letters.push(None);
            continue;
        }
        if let Some(c) = forced_letter(label, id) {
            letters.push(Some(c));
            continue;
        }
        let letter = first_free(label, &used);
        if let Some(c) = letter {
            used.push(c);
        }
        letters.push(letter);
    }
    for (index, (label, id)) in items.iter().enumerate() {
        if !conditional_row(id) || *id == "ui:pasteValues" {
            continue;
        }
        if let Some(c) = first_free(label, &used) {
            used.push(c);
            letters[index] = Some(c);
        }
    }
    if let Some(index) = items.iter().position(|(_, id)| *id == "ui:pasteValues")
        && !used.contains(&'v')
    {
        letters[index] = Some('v');
    }
    letters
}

/// The cell menu's top-level letters, over [`CellMenuEntry`]s: the WPS letters for the
/// grouped rows (Delete D, Insert I, Clear Contents N, Pick From Drop-down List K, Filter L,
/// Sort U, New Comment M, Link H, Format Cells E), the clipboard block's established
/// C/O/P/A held for Cut/Copy/Paste/Paste Special, and Paste Values' V. Held letters are
/// reserved before the first-free-letter pool runs, so a pool row slides to its next label
/// letter instead of stealing one (New Note takes W once N and E are held; Format Painter
/// takes R because Copy holds O). The conditional rows (Paste Values, Refresh Query) stay
/// outside the pool, exactly as in [`menu_letters_with_forced_rows`], so their appearing
/// cannot move any other row's letter.
pub fn cell_menu_letters(entries: &[CellMenuEntry]) -> Vec<Option<char>> {
    fn forced(entry: &CellMenuEntry) -> Option<char> {
        Some(match entry {
            CellMenuEntry::Group(_, "delete", _) => 'd',
            CellMenuEntry::Group(_, "insert", _) => 'i',
            CellMenuEntry::Group(_, "clear", _) => 'n',
            CellMenuEntry::Group(_, "filter", _) => 'l',
            CellMenuEntry::Group(_, "sort", _) => 'u',
            CellMenuEntry::Item(_, "edit.cut") => 'c',
            CellMenuEntry::Item(_, "edit.copy") => 'o',
            CellMenuEntry::Item(_, "edit.paste") => 'p',
            CellMenuEntry::Item(_, "ui:pasteSpecial") => 'a',
            CellMenuEntry::Item(_, "ui:pickList") => 'k',
            CellMenuEntry::Item(_, "ui:newComment") => 'm',
            CellMenuEntry::Item(_, "ui:insertLink") => 'h',
            CellMenuEntry::Item(_, "ui:formatCells") => 'e',
            // F is Define's own third letter, held so Format Painter's pool run (which
            // precedes it in the menu) cannot take it and leave Define Name letterless.
            CellMenuEntry::Item(_, "ui:defineName") => 'f',
            _ => return None,
        })
    }
    fn conditional(entry: &CellMenuEntry) -> bool {
        matches!(entry, CellMenuEntry::Item(_, "ui:pasteValues" | "ui:refreshQuery"))
    }
    fn first_free(label: &str, used: &[char]) -> Option<char> {
        label.chars().filter(char::is_ascii_alphabetic).map(|c| c.to_ascii_lowercase()).find(|c| !used.contains(c))
    }
    let mut used: Vec<char> = entries.iter().filter_map(forced).collect();
    let mut letters: Vec<Option<char>> = Vec::with_capacity(entries.len());
    for entry in entries {
        if conditional(entry) {
            letters.push(None);
            continue;
        }
        if let Some(c) = forced(entry) {
            letters.push(Some(c));
            continue;
        }
        let letter = first_free(entry.label(), &used);
        if let Some(c) = letter {
            used.push(c);
        }
        letters.push(letter);
    }
    for (index, entry) in entries.iter().enumerate() {
        if !conditional(entry) || matches!(entry, CellMenuEntry::Item(_, "ui:pasteValues")) {
            continue;
        }
        if let Some(c) = first_free(entry.label(), &used) {
            used.push(c);
            letters[index] = Some(c);
        }
    }
    if let Some(index) = entries.iter().position(|e| matches!(e, CellMenuEntry::Item(_, "ui:pasteValues")))
        && !used.contains(&'v')
    {
        letters[index] = Some('v');
    }
    letters
}

/// A submenu's letters, scoped to the submenu: the same forced-row pool the header menus
/// use (Insert Columns to the Right keeps R), but no other menu's letters constrain it.
pub fn cell_menu_group_letters(items: &[(&str, &str)]) -> Vec<Option<char>> {
    menu_letters_with_forced_rows(items)
}

/// The header menus' letters: the same forced rows (R for Insert Right, F for Format Cells, H
/// for Hide); no Paste Values or Link row lives here.
pub fn header_menu_letters(items: &[(&str, &str)]) -> Vec<Option<char>> {
    menu_letters_with_forced_rows(items)
}

/// The real platform shortcut a cell-menu row shows. Only the bindings the app actually has are
/// listed: Pick From Drop-down List has none of its own (Alt+Down opens the cell's list or filter
/// menu, depending on the cell) and the temporary clipboard/query rows have none. The clipboard
/// rows reuse the ribbon's platform table ([`tooltip_shortcut`]) instead of restating it.
fn cell_menu_shortcut(id: &str, mac: bool) -> Option<&'static str> {
    let tip = match id {
        "edit.cut" => "Cut",
        "edit.copy" => "Copy",
        "edit.paste" => "Paste",
        "ui:insertLink" => "Insert Link",
        _ => "",
    };
    if !tip.is_empty() {
        return crate::widgets::tooltip_shortcut(tip, mac);
    }
    Some(match id {
        "ui:pasteSpecial" => {
            if mac {
                "⌃⌘V"
            } else {
                "Ctrl+Alt+V"
            }
        }
        "ui:insertCells" | "home.insertRows" | "home.insertColumns" => {
            if mac {
                "⌘⇧="
            } else {
                "Ctrl+Shift+="
            }
        }
        "ui:deleteCells" | "home.deleteRows" | "home.deleteColumns" => {
            if mac {
                "⌘-"
            } else {
                "Ctrl+-"
            }
        }
        "edit.clearContents" => "Delete",
        "ui:newComment" => {
            if mac {
                "⌘⇧F2"
            } else {
                "Ctrl+Shift+F2"
            }
        }
        "ui:newNote" => "Shift+F2",
        "ui:formatCells" => {
            if mac {
                "⌘1"
            } else {
                "Ctrl+1"
            }
        }
        "ui:defineName" if mac => "⌘F3",
        _ => return None,
    })
}

/// The ASCII names of a symbol shortcut, for a font face that lacks the symbols: "⌘⇧=" becomes
/// "Cmd+Shift+=". The names match egui's own modifier fallback ("Cmd", "Shift", "Option", "Ctrl").
fn shortcut_ascii(shortcut: &str) -> String {
    let mut out = String::with_capacity(shortcut.len() + 8);
    for ch in shortcut.chars() {
        match ch {
            '⌃' => out.push_str("Ctrl+"),
            '⌥' => out.push_str("Option+"),
            '⇧' => out.push_str("Shift+"),
            '⌘' => out.push_str("Cmd+"),
            _ => out.push(ch),
        }
    }
    out
}

/// The shortcut text the current font can actually draw. `fits` asks the same 11 px face the
/// shortcut column paints with, so a checked string can never reach a missing-glyph panic. macOS
/// uses its key symbols when the font has them (the normal case with Apple Symbols), but the
/// control glyph is missing from some fallback faces; there Paste Special falls back to its other
/// real binding (⌘⌥V) and then to ASCII.
fn cell_menu_shortcut_text(mut fits: impl FnMut(&str) -> bool, id: &str, mac: bool) -> Option<String> {
    let shortcut = cell_menu_shortcut(id, mac)?;
    if fits(shortcut) {
        return Some(shortcut.to_string());
    }
    if mac && id == "ui:pasteSpecial" && fits("⌘⌥V") {
        return Some("⌘⌥V".to_string());
    }
    Some(shortcut_ascii(shortcut))
}

/// The icons the cell menu uses: the three clipboard rows and Format Painter, and only icons
/// the app already draws.
fn cell_menu_icon(id: &str) -> Option<Icon> {
    match id {
        "edit.cut" => Some(Icon::Cut),
        "edit.copy" => Some(Icon::Copy),
        "edit.paste" => Some(Icon::Paste),
        "edit.formatPainter" => Some(Icon::Brush),
        _ => None,
    }
}

/// The first menu letter the pending input carries, without consuming it: the cell menu
/// peeks before deciding whether a letter belongs to the open submenu or to the top level
/// (see [`context_menu`]). Mirrors [`crate::widgets::typed_menu_letter`]'s text-field bail.
fn peek_menu_letter(ui: &egui::Ui) -> Option<char> {
    if let Some(id) = ui.memory(|m| m.focused())
        && egui::text_edit::TextEditState::load(ui.ctx(), id).is_some()
    {
        return None;
    }
    ui.input(|i| {
        i.events
            .iter()
            .filter_map(|e| match e {
                egui::Event::Text(t) => t.chars().find(|c| c.is_ascii_alphabetic()).map(|c| c.to_ascii_lowercase()),
                _ => None,
            })
            .next()
    })
}

fn context_menu(app: &mut SheetApp, ui: &mut egui::Ui, geo: &Geo, sh: &Sheet) {
    let Some(at) = app.grid.context_menu else { return };
    let paste_values = menu_paste_values(app, ui);
    let entries = cell_menu_entries_with(app, paste_values);
    // Letters, as WPS and Excel take them even in a Chinese menu: right-click, D, the Delete
    // submenu opens; a second D runs its row. Paste Values owns V.
    let letters = cell_menu_letters(&entries);
    // Flat label/id view for `menu_keys`: a group row participates in arrow navigation like
    // any row; activating it opens its submenu instead of running (intercepted below).
    let top_items: Vec<(&'static str, &'static str)> = entries
        .iter()
        .map(|e| match e {
            CellMenuEntry::Item(label, id) => (*label, *id),
            CellMenuEntry::Group(label, ..) => (*label, ""),
        })
        .collect();
    // The submenu left open by an earlier frame, if it is still a group in today's entries.
    let open_group = app.grid.menu_submenu.filter(|&gi| matches!(entries.get(gi), Some(CellMenuEntry::Group(..))));
    if app.grid.menu_submenu != open_group {
        app.grid.menu_submenu = open_group;
        app.grid.menu_submenu_nav = None;
    }
    let mut close = false;
    let mut run = None;
    let mut activate = None;
    let mut nav_pressed = false;
    let mut typed = None;
    // A typed letter belongs to the deepest open menu: while a submenu is up (hovered or
    // keyboard-entered alike), a letter one of its rows owns is left for `menu_list` below
    // to consume; any other letter is read here for the top level, where it may switch
    // groups or run a row.
    if let Some(gi) = open_group {
        let gitems = entries[gi].items();
        let sub_letters = cell_menu_group_letters(&gitems);
        let peeked = peek_menu_letter(ui);
        if peeked.is_none_or(|c| !sub_letters.contains(&Some(c))) {
            typed = crate::widgets::typed_menu_letter(ui);
        }
    } else {
        typed = crate::widgets::typed_menu_letter(ui);
    }
    if let Some(gi) = open_group.filter(|_| app.grid.menu_submenu_nav.is_some()) {
        // The keyboard is inside the submenu: arrows, Enter and Escape belong to it, and a
        // typed letter belongs to its rows first (the deepest open menu takes the letter,
        // as the ribbon menus do). A letter no submenu row owns falls through to the top
        // level, where it may switch groups or run a row.
        let gitems = entries[gi].items();
        let plain = egui::Modifiers::NONE;
        let (down, up, home, end, enter, space, escape, left) = ui.input_mut(|i| {
            (
                i.consume_key(plain, egui::Key::ArrowDown),
                i.consume_key(plain, egui::Key::ArrowUp),
                i.consume_key(plain, egui::Key::Home),
                i.consume_key(plain, egui::Key::End),
                i.consume_key(plain, egui::Key::Enter),
                i.consume_key(plain, egui::Key::Space),
                i.consume_key(plain, egui::Key::Escape),
                i.consume_key(plain, egui::Key::ArrowLeft),
            )
        });
        // Space also arrives as text: it must not start editing the cell behind the menu.
        ui.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Text(text) if text.trim().is_empty())));
        if escape || left {
            app.grid.menu_submenu_nav = None;
            app.grid.menu_nav = Some(MenuNav { items: entries.len(), selected: gi });
        } else if !gitems.is_empty() {
            let n = gitems.len();
            let cur = app.grid.menu_submenu_nav.unwrap_or(0).min(n - 1);
            let next = if home {
                0
            } else if end {
                n - 1
            } else if down {
                (cur + 1) % n
            } else if up {
                (cur + n - 1) % n
            } else {
                cur
            };
            app.grid.menu_submenu_nav = Some(next);
            if enter || space {
                close = true;
                run = Some(gitems[next].1);
            }
        }
    } else {
        let (keys_closed, act, moved) = menu_keys(ui, &top_items, &mut app.grid.menu_nav);
        close = keys_closed;
        activate = act;
        nav_pressed = moved;
        // ArrowRight on a highlighted group row, and Enter/Space on it, enter its submenu
        // from the keyboard instead of running anything.
        let right = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight));
        if right
            && let Some(sel) = app.grid.menu_nav.filter(|n| n.items == entries.len()).map(|n| n.selected)
            && matches!(entries.get(sel), Some(CellMenuEntry::Group(..)))
        {
            app.grid.menu_submenu = Some(sel);
            app.grid.menu_submenu_nav = Some(0);
        }
        if let Some(ai) = activate
            && matches!(entries.get(ai), Some(CellMenuEntry::Group(..)))
        {
            app.grid.menu_submenu = Some(ai);
            app.grid.menu_submenu_nav = Some(0);
            activate = None;
        }
    }
    let hover_moved = ui.input(|i| i.pointer.delta().length_sq() > 0.0);
    let mac = ui.ctx().os() == egui::os::OperatingSystem::Mac;
    let lang = crate::i18n::current(ui.ctx());
    let translated: Vec<&str> = entries.iter().map(|e| lang.tr(e.label())).collect();
    let shortcuts: Vec<Option<String>> = {
        let font = crate::theme::ui_font(11.0);
        // One font lock for the whole menu, not one per row.
        ui.ctx().fonts_mut(|f| {
            entries
                .iter()
                .map(|e| match e {
                    CellMenuEntry::Item(_, id) => cell_menu_shortcut_text(|text| f.has_glyphs(&font, text), id, mac),
                    CellMenuEntry::Group(..) => None,
                })
                .collect()
        })
    };
    let icons: Vec<Option<Icon>> = entries
        .iter()
        .map(|e| match e {
            CellMenuEntry::Item(_, id) => cell_menu_icon(id),
            CellMenuEntry::Group(..) => None,
        })
        .collect();
    let label_width = crate::widgets::menu_label_width(ui, &translated);
    let shortcut_min = {
        let refs: Vec<Option<&str>> = shortcuts.iter().map(|shortcut| shortcut.as_deref()).collect();
        crate::widgets::menu_shortcut_text_width(ui, &refs)
    };
    let width = crate::widgets::menu_width_with_columns(ui, &translated, true, 190.0);
    // The popup frame's stroke is part of its outer size: inner margin plus one stroke width on
    // each side. Accounting for it here makes the placed rectangle the menu's real outer rectangle.
    let margin = ui.style().spacing.menu_margin.sum();
    let stroke = ui.style().visuals.window_stroke().width;
    let chrome = margin + vec2(2.0 * stroke, 2.0 * stroke);
    let rows = entries.len() as f32 * crate::widgets::MENU_ROW_HEIGHT;
    // The cell the menu belongs to: the right-clicked cell, or the active one for Shift+F10.
    // Both open paths record it (in `menu_cell`) once, so scrolling or zooming the grid while the
    // menu is open cannot switch a multi-cell selection's menu to another cell.
    let cell = app.grid.menu_cell.unwrap_or_else(|| app.session.active().map(|d| d.selection.active).unwrap_or_default());
    let cell = geo.screen_cell_rect(sh, cell);
    // The left edge follows the pointer for a right-click and the cell's centre for Shift+F10.
    let anchor_x = if cell.contains(at) { at.x } else { cell.center().x };
    let placed = crate::widgets::place_menu(cell, pos2(anchor_x, at.y), vec2(width + chrome.x, rows + chrome.y), ui.ctx().content_rect(), 4.0);
    // What the clamped outer rectangle actually leaves inside the frame. A narrow window trims the
    // shortcut column first and only then ellipsizes labels; the mnemonic letter column stays put.
    let inner_width = (placed.width() - chrome.x).max(0.0);
    let content_height = (placed.height() - chrome.y).max(0.0);
    let viewport_height = rows.min(content_height);
    // Each group row's rectangle, for the submenu's anchor; filled as the rows are drawn.
    let mut group_rects: Vec<Option<Rect>> = vec![None; entries.len()];
    let resp = egui::Area::new(egui::Id::unique("cell_context")).fixed_pos(placed.min).order(egui::Order::Foreground).show(ui.ctx(), |ui| {
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            // Rows touch, as in a menu, and the separators carry the breathing room.
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.set_width(inner_width);
            egui::ScrollArea::vertical()
                .id_salt("cell_context_rows")
                .max_height(content_height)
                .min_scrolled_height(viewport_height)
                .min_scrolled_width(0.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    let row_width = ui.available_width();
                    let shortcut_width = crate::widgets::menu_shortcut_column_width(row_width, label_width, shortcut_min, true);
                    for (index, entry) in entries.iter().enumerate() {
                        let label = entry.label();
                        if label == "-" {
                            crate::widgets::menu_separator(ui, row_width);
                            continue;
                        }
                        let selected = app.grid.menu_nav.is_some_and(|n| n.items == entries.len() && n.selected == index);
                        let accel = letters.get(index).copied().flatten();
                        let row = crate::widgets::menu_row_with_columns_fitted(
                            ui,
                            translated.get(index).copied().unwrap_or(label),
                            accel,
                            shortcuts.get(index).and_then(|s| s.as_deref()),
                            icons.get(index).copied().flatten(),
                            true,
                            true,
                            selected,
                            row_width,
                            shortcut_width,
                        );
                        if entry.is_group() {
                            crate::widgets::menu_submenu_arrow(ui, row.rect, true);
                            group_rects[index] = Some(row.rect);
                        }
                        // The keyboard highlight follows the rows into view, as a scrollable menu
                        // must; the pointer cannot reach a row that is not drawn. This also runs
                        // for Home/End on the row already highlighted, which must still scroll back.
                        if nav_pressed && selected {
                            row.scroll_to_me(Some(egui::Align::Center));
                        }
                        if hover_moved && row.hovered() {
                            app.grid.menu_nav = Some(MenuNav { items: entries.len(), selected: index });
                            // The pointer owns the submenu: a group row opens its group, any
                            // other row closes it. Moving into the submenu itself hovers no
                            // top row, so it leaves the open group alone.
                            app.grid.menu_submenu_nav = None;
                            app.grid.menu_submenu = entry.is_group().then_some(index);
                        }
                        let by_letter = typed.is_some() && typed == letters.get(index).copied().flatten();
                        match entry {
                            CellMenuEntry::Group(..) => {
                                if row.clicked() || activate == Some(index) || by_letter {
                                    app.grid.menu_submenu = Some(index);
                                    if activate != Some(index) {
                                        app.grid.menu_submenu_nav = None;
                                    }
                                    app.grid.menu_nav = Some(MenuNav { items: entries.len(), selected: index });
                                }
                            }
                            CellMenuEntry::Item(_, id) => {
                                if row.clicked() || activate == Some(index) || by_letter {
                                    close = true;
                                    run = Some(*id);
                                }
                            }
                        }
                    }
                });
        });
    });
    // The open group's submenu, beside its row: rows drawn with the shared `menu_row`
    // renderer, but letters from `cell_menu_group_letters` — `menu_list`'s own pool would
    // answer N for Insert Columns to the Right where the routing above (and WPS) holds R.
    // The letter this frame is read here when the top level peeked it for this submenu.
    let mut submenu_rect: Option<Rect> = None;
    let mut submenu_hovered = false;
    if let Some(gi) = app.grid.menu_submenu.filter(|&i| matches!(entries.get(i), Some(CellMenuEntry::Group(..))))
        && let Some(parent) = group_rects.get(gi).copied().flatten()
        && placed.contains(parent.center())
        && let CellMenuEntry::Group(_, _, gitems) = &entries[gi]
    {
        let glabels: Vec<&str> = gitems.iter().map(|(label, _)| lang.tr(label)).collect();
        // The submenu rows carry the same shortcut column as the top level (Delete… shows
        // Ctrl+- there), so the width and the elision follow the top-level rules.
        let gshortcuts: Vec<Option<String>> = {
            let font = crate::theme::ui_font(11.0);
            ui.ctx().fonts_mut(|f| gitems.iter().map(|(_, id)| cell_menu_shortcut_text(|text| f.has_glyphs(&font, text), id, mac)).collect())
        };
        let gwidth = crate::widgets::menu_width_with_columns(ui, &glabels, false, 190.0);
        // A submenu wider than the window is clamped like the top menu was, so its labels
        // elide (with the hover tooltip) instead of running off-screen.
        let bounds = ui.ctx().content_rect();
        let gwidth = gwidth.min((bounds.width() - chrome.x).max(0.0));
        let glabel_width = crate::widgets::menu_label_width(ui, &glabels);
        let gshortcut_min = {
            let refs: Vec<Option<&str>> = gshortcuts.iter().map(|shortcut| shortcut.as_deref()).collect();
            crate::widgets::menu_shortcut_text_width(ui, &refs)
        };
        let gshortcut_width = crate::widgets::menu_shortcut_column_width(gwidth, glabel_width, gshortcut_min, false);
        let gheight = gitems.len() as f32 * crate::widgets::MENU_ROW_HEIGHT + chrome.y;
        let mut x = parent.right() + 1.0;
        if x + gwidth + chrome.x > bounds.right() {
            x = (parent.left() - 1.0 - gwidth - chrome.x).max(bounds.left());
        }
        let y = parent.top().clamp(bounds.top(), (bounds.bottom() - gheight).max(bounds.top()));
        let sub_letters = cell_menu_group_letters(gitems);
        let sub_typed = crate::widgets::typed_menu_letter(ui);
        let sub_nav = app.grid.menu_submenu_nav;
        let sresp =
            egui::Area::new(egui::Id::unique("cell_context_submenu")).fixed_pos(pos2(x, y)).order(egui::Order::Foreground).show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.set_min_width(gwidth);
                    for (i, (label, id)) in gitems.iter().enumerate() {
                        if *label == "-" {
                            crate::widgets::menu_separator(ui, gwidth);
                            continue;
                        }
                        let accel = sub_letters.get(i).copied().flatten();
                        let row = crate::widgets::menu_row_with_columns_fitted(
                            ui,
                            glabels[i],
                            accel,
                            gshortcuts.get(i).and_then(|s| s.as_deref()),
                            None,
                            false,
                            true,
                            sub_nav == Some(i),
                            gwidth,
                            gshortcut_width,
                        );
                        if run.is_none() && (row.clicked() || sub_typed.is_some() && sub_typed == accel) {
                            close = true;
                            run = Some(*id);
                        }
                    }
                });
            });
        submenu_rect = Some(sresp.response.rect);
        submenu_hovered = sresp.response.contains_pointer() || sresp.response.hovered();
    }
    if let Some(id) = run {
        run_menu_item(app, ui, id);
    }
    // A quick right-click presses and releases in one frame, and the menu's corner snaps to the
    // nearest physical pixel, which can put the pointer just outside it: that press opened the
    // menu, so it doesn't count as a click elsewhere.
    let opened_now = app.grid.context_menu_frame == ui.ctx().cumulative_frame_nr();
    let press_in_submenu = submenu_hovered || ui.input(|i| i.pointer.interact_pos()).is_some_and(|p| submenu_rect.is_some_and(|r| r.contains(p)));
    if close
        || (!opened_now
            && !press_in_submenu
            && ui.input(|i| i.pointer.any_pressed())
            && !resp.response.contains_pointer()
            && !resp.response.hovered()
            && ui.input(|i| i.pointer.interact_pos()).is_some_and(|p| !resp.response.rect.contains(p)))
    {
        app.grid.context_menu = None;
        app.grid.menu_cell = None;
        app.grid.menu_nav = None;
        app.grid.menu_submenu = None;
        app.grid.menu_submenu_nav = None;
        ui.ctx().data_mut(|d| d.remove_temp::<(u64, bool)>(cell_menu_paste_values_id()));
    }
}

/// The menu a right-drag of the fill handle opens on release, as in Excel.
fn fill_menu(app: &mut SheetApp, ui: &mut egui::Ui, was_open: bool) {
    let Some((src, target, at)) = app.grid.fill_menu else { return };
    let mut close = false;
    let response = egui::Area::new(egui::Id::unique("fill_menu")).fixed_pos(at).order(egui::Order::Foreground).show(ui.ctx(), |ui| {
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let items = [
                ("Copy Cells", "copy"),
                ("Fill Series", "extend"),
                ("Fill Formatting Only", "formats"),
                ("Fill Without Formatting", "values"),
                ("-", ""),
                ("Series…", "ui:series"),
            ];
            let lang = crate::i18n::current(ui.ctx());
            let width = crate::widgets::menu_width(ui, &items.iter().map(|(label, _)| lang.tr(label)).collect::<Vec<_>>(), 180.0);
            ui.set_min_width(width);
            let rows: Vec<crate::widgets::MenuRow> = items.iter().map(|(l, _)| crate::widgets::MenuRow::new(lang.tr(l), l)).collect();
            if let Some(chosen) = crate::widgets::menu_list(ui, &rows, None, width) {
                let (_, mode) = items[chosen];
                close = true;
                if mode == "ui:series" {
                    let _ = app.session.run("selection.set", json!({"range": target.union(&src).a1(), "active": src.start.a1()}));
                    let direction = if target.width() != src.width() { "rows" } else { "columns" };
                    app.open_dialog("series", json!({"direction": direction}));
                } else if let Some(applied) = app.grid.fill_from_button {
                    // Opened from the fill-options button: choosing converts the fill just
                    // made — undo it once, then fill again in the chosen mode, so one undo
                    // afterwards is back before the fill, as WPS/Excel keep it. The mode
                    // already applied is a no-op choice.
                    if !same_fill_mode(applied, mode) {
                        let _ = app.run("edit.undo", json!({}));
                        if let Err(e) = app.run("edit.autoFill", json!({"source": src.a1(), "target": target.a1(), "mode": mode})) {
                            app.message = Some(("Cella".into(), crate::clean_error(&e)));
                        }
                    }
                } else if let Err(e) = app.run("edit.autoFill", json!({"source": src.a1(), "target": target.a1(), "mode": mode})) {
                    app.message = Some(("Cella".into(), crate::clean_error(&e)));
                } else {
                    // A right-drag fill offers the button too: the mode just chosen can be
                    // changed again from the filled range's corner.
                    let (doc, revision) = app.session.active().map(|d| (d.uid, d.revision)).unwrap_or((0, 0));
                    app.grid.fill_options = Some(FillOptions { src, target, mode, doc, revision });
                }
            }
        });
    });
    if close || popup_dismissed(&response.response, was_open) {
        app.grid.fill_menu = None;
        app.grid.fill_from_button = None;
    }
}

/// The right-click menu of a chart, picture, shape, slicer or timeline.
fn object_menu(app: &mut SheetApp, ui: &mut egui::Ui) {
    let Some((at, kind, id)) = app.grid.object_menu else { return };
    let mut close = false;
    let lang = crate::i18n::current(ui.ctx());
    let widget = matches!(kind, "pivotSlicer" | "timeline");
    let resp = egui::Area::new(egui::Id::unique("object_context")).fixed_pos(at).order(egui::Order::Foreground).show(ui.ctx(), |ui| {
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            // A PivotTable widget deletes through `slicer.delete` (it also clears the report's
            // filter); a table slicer and the drawing objects use `object.delete`.
            let mut items: Vec<(&str, &str)> = vec![("Delete", if widget { "slicer.delete" } else { "object.delete" })];
            if kind == "chart" {
                items.extend([("-", ""), ("Select Data…", "ui:selectData"), ("Format Chart Area…", "ui:formatChart")]);
            }
            // A shape or a picture opens the same Format pane, with its own sections.
            if matches!(kind, "image" | "shape") {
                items.extend([("-", ""), ("Format Object…", "ui:formatChart")]);
            }
            if kind == "pivotSlicer" {
                items.extend([("-", ""), ("Select All", "slicer.selectAll"), ("Clear Filter", "slicer.clear")]);
            }
            let styles_label = lang.tr("Slicer Styles");
            let mut labels: Vec<&str> = items.iter().map(|(l, _)| lang.tr(l)).collect();
            if kind == "pivotSlicer" {
                labels.push(styles_label);
            }
            let width = crate::widgets::menu_width(ui, &labels, 190.0);
            ui.set_min_width(width);
            let rows: Vec<crate::widgets::MenuRow> = items.iter().map(|(l, _)| crate::widgets::MenuRow::new(lang.tr(l), l)).collect();
            if let Some(chosen) = crate::widgets::menu_list(ui, &rows, None, width) {
                close = true;
                let (_, action) = items[chosen];
                match action {
                    "ui:selectData" => app.open_dialog("selectData", json!({"chart": id})),
                    "ui:formatChart" => app.grid.pane = Some("formatChart".into()),
                    "slicer.selectAll" => {
                        app.run_or_alert("slicer.selectAll", json!({"slicer": id}));
                    }
                    "slicer.clear" => {
                        app.run_or_alert("slicer.clear", json!({"slicer": id}));
                    }
                    "slicer.delete" => {
                        app.run_or_alert("slicer.delete", json!({"slicer": id}));
                        app.selected_chart = None;
                    }
                    _ => {
                        app.run_or_alert("object.delete", json!({"kind": kind, "id": id}));
                        app.selected_chart = None;
                    }
                }
            }
            // Slicer styles are a submenu: the file's style names are the only choices (an
            // unknown name is refused by the command, not written into the file).
            if kind == "pivotSlicer" {
                crate::widgets::menu_separator(ui, width);
                crate::widgets::menu_submenu(ui, styles_label, None, None, true, width, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let rows: Vec<crate::widgets::MenuRow> =
                        cella_engine::model::SLICER_STYLES.iter().map(|style| crate::widgets::MenuRow::new(style, style)).collect();
                    if let Some(chosen) = crate::widgets::menu_list(ui, &rows, None, 160.0)
                        && let Some(style) = cella_engine::model::SLICER_STYLES.get(chosen)
                    {
                        app.run_or_alert("slicer.setStyle", json!({"slicer": id, "style": style}));
                        close = true;
                    }
                });
            }
        });
    });
    // A click inside an open submenu (Slicer Styles) lands outside this area and must not close
    // the menu before the submenu's item handles it. The frame the menu opens is never a dismissal
    // either: its area is placed at the click point and rounds its top-left by a fraction of a
    // point, so the press that opened it can sit a hair outside and close it at once.
    let first_frame = {
        let key = egui::Id::unique("cella.object_menu_frame");
        let frame = ui.ctx().cumulative_frame_nr();
        let fresh = ui.data(|d| d.get_temp::<u64>(key)).is_none_or(|shown| shown != frame);
        ui.data_mut(|d| d.insert_temp(key, frame));
        fresh
    };
    let submenu_open = egui::Popup::is_any_open(ui.ctx());
    if close
        || ui.input(|i| i.key_pressed(egui::Key::Escape))
        || (!first_frame
            && !submenu_open
            && ui.input(|i| i.pointer.any_pressed())
            && !resp.response.contains_pointer()
            && !resp.response.hovered()
            && ui.input(|i| i.pointer.interact_pos()).is_some_and(|p| !resp.response.rect.contains(p)))
    {
        app.grid.object_menu = None;
        ui.data_mut(|d| d.remove_temp::<u64>(egui::Id::unique("cella.object_menu_frame")));
    }
}

/// The warning button beside an active cell holding a number stored as text, as in Excel: its
/// menu names the problem and offers Convert to Number for the selection (#1994).
fn error_check_tag(app: &mut SheetApp, ui: &mut egui::Ui, geo: &Geo, sh: &Sheet) {
    if app.editor.is_some() || app.dialog.is_some() || sh.show_formulas || app.grid.drag != Drag::None {
        return;
    }
    let Some(active) = app.session.active().map(|d| d.selection.active) else { return };
    if sh.cell(active).as_ref().and_then(cella_engine::cmd::formulas::number_stored_as_text).is_none() {
        return;
    }
    let cell = geo.cell_rect(sh, active);
    let size = vec2(18.0, 18.0);
    // Left of the cell, or right of it when that would cover the row headings.
    let left = if cell.left() - size.x - 2.0 >= geo.cells.left() { cell.left() - size.x - 2.0 } else { cell.right() + 2.0 };
    let tag = geo.mirror_rect(Rect::from_min_size(pos2(left, cell.top()), size));
    if !geo.cells.intersects(tag) {
        return;
    }
    let lang = crate::i18n::current(ui.ctx());
    let resp = ui.interact(tag, egui::Id::unique("cella.error_check_tag"), Sense::click()).on_hover_text(lang.tr("Number Stored as Text"));
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, lang.tr("Error checking options")));
    let t = Tokens::get(ui.ctx());
    let p = ui.painter();
    p.rect_filled(tag, 3.0, if resp.hovered() { t.hover } else { t.window });
    p.rect_stroke(tag, 3.0, Stroke::new(1.0, t.separator), egui::StrokeKind::Inside);
    // A warning sign: an amber diamond with an exclamation mark.
    let c = tag.center();
    let r = 6.0;
    p.add(egui::Shape::convex_polygon(
        vec![pos2(c.x, c.y - r), pos2(c.x + r, c.y), pos2(c.x, c.y + r), pos2(c.x - r, c.y)],
        t.warning_fill,
        Stroke::NONE,
    ));
    p.text(c, egui::Align2::CENTER_CENTER, "!", egui::FontId::proportional(10.0), t.warning_ink);
    egui::Popup::menu(&resp).show(|ui| {
        ui.label(egui::RichText::new(lang.tr("Number Stored as Text")).strong());
        ui.separator();
        if ui.button(lang.tr("Convert to Number")).clicked() {
            app.run_or_alert("formulas.convertToNumber", json!({}));
            ui.close();
        }
    });
}

/// Used by `EditState` users to keep the active cell visible while pointing.
pub fn point_move(app: &mut SheetApp, ed: &mut EditState, dr: i64, dc: i64, extend: bool) {
    let Some(d) = app.session.active() else { return };
    let from = ed.point_cell.unwrap_or(ed.cell);
    let to = from.offset_clamped(dr, dc);
    let anchor = if extend {
        // The anchor is the corner opposite the moving end: the written range is normalized, so
        // after extending up or left its first cell is the moving end, not the anchor.
        let pointed = ed.point.and_then(|(s, e)| ed.text.get(s..e)).and_then(RangeRef::parse);
        let inferred_anchor = pointed
            .map(|r| {
                CellRef::new(
                    if from.row == r.start.row { r.end.row } else { r.start.row },
                    if from.col == r.start.col { r.end.col } else { r.start.col },
                )
            })
            .unwrap_or(from);
        ed.point_anchor.filter(|(sheet, _)| *sheet == d.wb.active_sheet).map(|(_, cell)| cell).unwrap_or(inferred_anchor)
    } else {
        to
    };
    let text = if extend { RangeRef::new(anchor, to).a1() } else { to.a1() };
    let sheet = d.wb.active_sheet;
    ed.insert_ref(&text);
    ed.point_cell = Some(to);
    ed.point_anchor = Some((sheet, anchor));
    app.grid.ensure_visible = true;
}

/// The dropdown arrow beside a cell with an in-cell list validation.
pub fn validation_arrow(sh: &Sheet, geo: &Geo, c: CellRef) -> Option<Rect> {
    let dv = sh.validations.iter().find(|d| d.ranges.iter().any(|r| r.contains(c)))?;
    if dv.kind != cella_engine::model::ValidationKind::List || !dv.in_cell_dropdown || geo.hidden_under_frozen(sh, c) {
        return None;
    }
    let r = geo.cell_rect(sh, c);
    let s = r.height().clamp(14.0, 22.0);
    Some(Rect::from_min_size(pos2(r.right() + 1.0, r.bottom() - s), vec2(s, s)))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn paint_overlays(
    app: &mut SheetApp,
    ui: &egui::Ui,
    p: &Painter,
    geo: &Geo,
    wb: &Workbook,
    si: usize,
    sh: &Sheet,
    sel: &cella_engine::Selection,
) {
    // Validation dropdown arrow for the active cell.
    if app.editor.is_none()
        && let Some(r) = validation_arrow(sh, geo, sel.active)
    {
        p.rect_filled(r, 2.0, Color32::from_gray(245));
        p.rect_stroke(r, 2.0, Stroke::new(1.0, Color32::from_gray(160)), StrokeKind::Inside);
        crate::icons::paint(p, r.shrink(3.0), crate::icons::Icon::Chevron, Color32::from_gray(60));
    }
    // Input message of the active cell's validation, hidden while its list is open: it would cover the items.
    if app.editor.is_none()
        && app.grid.list_picker != Some(sel.active)
        && let Some(dv) = sh.validations.iter().find(|d| d.ranges.iter().any(|r| r.contains(sel.active)))
        && dv.show_input
        && !(dv.input_title.is_empty() && dv.input_message.is_empty())
        && !geo.hidden_under_frozen(sh, sel.active)
    {
        let r = geo.cell_rect(sh, sel.active);
        let (at, pivot) = (geo.mirror_pos(pos2(r.left() + 8.0, r.bottom() + 6.0)), if geo.rtl { Align2::RIGHT_TOP } else { Align2::LEFT_TOP });
        egui::Area::new(egui::Id::unique("dv_input")).fixed_pos(at).pivot(pivot).order(egui::Order::Tooltip).interactable(false).show(
            ui.ctx(),
            |ui| {
                egui::Frame::popup(ui.style()).fill(Color32::from_rgb(0xFF, 0xFF, 0xE1)).show(ui, |ui| {
                    ui.set_max_width(220.0);
                    if !dv.input_title.is_empty() {
                        ui.label(egui::RichText::new(&dv.input_title).strong().color(Color32::BLACK));
                    }
                    ui.label(egui::RichText::new(&dv.input_message).color(Color32::BLACK));
                });
            },
        );
    }
    // Notes: shown on hover (or always when marked visible).
    let hover = app.grid.hover_cell;
    let all_notes = app.session.show_all_notes;
    for (c, cm) in &sh.comments {
        let show = cm.visible || (all_notes && !cm.threaded) || hover == Some(*c);
        if !show || app.grid.drag != Drag::None {
            continue;
        }
        let r = geo.cell_rect(sh, *c);
        if !p.clip_rect().intersects(r) || geo.hidden_under_frozen(sh, *c) {
            continue;
        }
        let at = pos2(r.right() + 10.0, r.top());
        p.line_segment([r.right_top(), at + vec2(0.0, 6.0)], Stroke::new(1.0, Color32::from_gray(90)));
        let (at, pivot) = (geo.mirror_pos(at), if geo.rtl { Align2::RIGHT_TOP } else { Align2::LEFT_TOP });
        egui::Area::new(egui::Id::unique(("note", c.row, c.col))).fixed_pos(at).pivot(pivot).order(egui::Order::Tooltip).interactable(false).show(
            ui.ctx(),
            |ui| {
                egui::Frame::popup(ui.style()).fill(if cm.threaded { Color32::WHITE } else { Color32::from_rgb(0xFF, 0xFF, 0xE1) }).show(ui, |ui| {
                    ui.set_max_width(240.0);
                    ui.label(egui::RichText::new(format!("{}:", cm.author)).strong().color(Color32::BLACK));
                    ui.label(egui::RichText::new(&cm.text).color(Color32::BLACK));
                    for (a, t) in &cm.replies {
                        ui.separator();
                        ui.label(egui::RichText::new(format!("{a}: {t}")).color(Color32::BLACK));
                    }
                });
            },
        );
    }
    // Hyperlink tooltip.
    if let Some(h) = hover.and_then(|c| sh.hyperlinks.get(&c))
        && app.editor.is_none()
    {
        let tip = h.tooltip.clone().unwrap_or_else(|| {
            crate::widgets::tr(ui, "{target}\nClick once to follow. Click and hold to select this cell.").replace("{target}", &h.target)
        });
        egui::Tooltip::always_open(ui.ctx().clone(), ui.layer_id(), egui::Id::unique("link_tip"), egui::PopupAnchor::Pointer).show(|ui| {
            ui.label(tip);
        });
    }
    // Trace precedents / dependents arrows.
    if let Some(trace) = app.grid.trace.clone()
        && let Some(items) = trace.as_array()
    {
        let blue = Color32::from_rgb(0x1F, 0x5F, 0xC9);
        let active = geo.cell_rect(sh, sel.active).center();
        for it in items {
            if it["sheet"].as_str().is_some_and(|s| !s.eq_ignore_ascii_case(&sh.name)) {
                continue;
            }
            let target = it["range"].as_str().or(it["cell"].as_str()).and_then(RangeRef::parse);
            let Some(t) = target else { continue };
            let tr = geo.range_rect(sh, t);
            if !t.is_single() {
                for pane in geo.range_panes(t) {
                    p.with_clip_rect(pane.intersect(p.clip_rect())).rect_stroke(tr, 0.0, Stroke::new(1.5, blue), StrokeKind::Inside);
                }
            }
            let (from, to) = if it.get("range").is_some() { (tr.center(), active) } else { (active, tr.center()) };
            p.line_segment([from, to], Stroke::new(1.5, blue));
            p.circle_filled(from, 3.0, blue);
            let d = (to - from).normalized();
            let n = vec2(-d.y, d.x);
            p.add(egui::Shape::convex_polygon(vec![to, to - d * 9.0 + n * 4.0, to - d * 9.0 - n * 4.0], blue, Stroke::NONE));
        }
    }
    let _ = (wb, si);
}

/// Rows the list-validation dropdown shows before it scrolls (Excel shows 8).
const LIST_PICKER_MAX_ROWS: usize = 8;
/// A row of the cell's list is a menu row: the shared height, so the popup is sized for what it
/// draws.
const LIST_PICKER_ROW_H: f32 = crate::widgets::MENU_ROW_HEIGHT;
/// Popup frame around the rows: 2 px inner margin and the window stroke on each side, rounded up.
const LIST_PICKER_CHROME: f32 = 8.0;

/// Popup height for `n` items: every item up to `LIST_PICKER_MAX_ROWS`, then a scrollbar.
fn list_picker_height(n: usize, row_h: f32, gap: f32) -> f32 {
    let rows = n.clamp(1, LIST_PICKER_MAX_ROWS) as f32;
    rows * row_h + (rows - 1.0) * gap
}

fn list_picker(app: &mut SheetApp, ui: &mut egui::Ui, geo: &Geo, was_open: bool) {
    let Some(c) = app.grid.list_picker else { return };
    let Some(d) = app.session.active() else { return };
    let wb = d.wb.clone();
    let si = wb.active_sheet;
    let Some(sh) = wb.sheet(si) else { return };
    let Some(dv) = sh.validations.iter().find(|x| x.ranges.iter().any(|r| r.contains(c))).cloned() else {
        app.grid.list_picker = None;
        return;
    };
    let items = cella_engine::cmd::data::list_items(&wb, si, &dv);
    let r = geo.cell_rect(sh, c);
    // Fit the popup to its rows (up to LIST_PICKER_MAX_ROWS); without a minimum the scroll area collapses to its 64 px default.
    let height = list_picker_height(items.len(), LIST_PICKER_ROW_H, ui.spacing().item_spacing.y);
    // Open below the cell, or above it when the rows would run past the bottom of the window (as Excel does).
    let screen = ui.ctx().content_rect();
    let above = r.bottom() + height + LIST_PICKER_CHROME > screen.bottom() && r.top() - height - LIST_PICKER_CHROME >= screen.top();
    let (at, pivot) = match (above, geo.rtl) {
        (false, false) => (geo.mirror_pos(r.left_bottom()), Align2::LEFT_TOP),
        (false, true) => (geo.mirror_pos(r.left_bottom()), Align2::RIGHT_TOP),
        (true, false) => (geo.mirror_pos(r.left_top()), Align2::LEFT_BOTTOM),
        (true, true) => (geo.mirror_pos(r.left_top()), Align2::RIGHT_BOTTOM),
    };
    let mut close = false;
    let response = egui::Area::new(egui::Id::unique("dv_list")).fixed_pos(at).pivot(pivot).order(egui::Order::Foreground).show(ui.ctx(), |ui| {
        egui::Frame::popup(ui.style()).inner_margin(2.0).show(ui, |ui| {
            ui.set_min_width(r.width().max(100.0));
            egui::ScrollArea::vertical().max_height(height).min_scrolled_height(height).show(ui, |ui| {
                let width = r.width().max(100.0);
                for it in &items {
                    if crate::widgets::list_row(ui, it, None, false, false, width).clicked() {
                        app.run_or_alert("cell.set", json!({"cell": c.a1(), "input": it}));
                        close = true;
                    }
                }
            });
        });
    });
    if close || popup_dismissed(&response.response, was_open) {
        app.grid.list_picker = None;
    }
}

/// The rows of the row/column header menu, as data (see [`cell_menu_entries`]).
pub fn header_menu_items(app: &mut SheetApp, rows: bool) -> Vec<(&'static str, &'static str)> {
    let insert_copied = insert_copied_item(app);
    let mut items: Vec<(&str, &str)> = if rows {
        vec![
            ("Cut", "edit.cut"),
            ("Copy", "edit.copy"),
            ("Paste", "edit.paste"),
            ("-", ""),
            ("Insert", "home.insertRows"),
            ("Delete", "home.deleteRows"),
            ("Clear Contents", "edit.clearContents"),
            ("Clear All", "edit.clearAll"),
            ("Clear Formats", "edit.clearFormats"),
            ("Clear Comments and Notes", "edit.clearComments"),
            ("Clear Hyperlinks", "edit.clearHyperlinks"),
            ("-", ""),
            ("Format Cells…", "ui:formatCells"),
            ("Row Height…", "ui:rowHeight"),
            ("AutoFit Row Height", "home.autofitRowHeight"),
            ("Hide", "home.hideRows"),
            ("Unhide", "home.unhideRows"),
            ("Group", "data.group"),
        ]
    } else {
        vec![
            ("Cut", "edit.cut"),
            ("Copy", "edit.copy"),
            ("Paste", "edit.paste"),
            ("-", ""),
            ("Insert Columns to the Left", "home.insertColumns"),
            ("Insert Columns to the Right", "ui:insertColumnsRight"),
            ("Delete", "home.deleteColumns"),
            ("Clear Contents", "edit.clearContents"),
            ("Clear All", "edit.clearAll"),
            ("Clear Formats", "edit.clearFormats"),
            ("Clear Comments and Notes", "edit.clearComments"),
            ("Clear Hyperlinks", "edit.clearHyperlinks"),
            ("-", ""),
            ("Format Cells…", "ui:formatCells"),
            ("Column Width…", "ui:columnWidth"),
            ("AutoFit Column Width", "home.autofitColumnWidth"),
            ("Hide", "home.hideColumns"),
            ("Unhide", "home.unhideColumns"),
            ("Sort A to Z", "data.sortAscending"),
            ("Group", "data.group"),
        ]
    };
    // On the whole sheet a header right-click leaves the selection untouched (the clicked
    // line is already inside it), so the direct Insert/Delete rows would run against every
    // row/column of the sheet. Mirror the cell menu: those rows become the no-op toast row
    // (`run_menu_item` already dispatches `ui:wholeSheetNoop` to the toast). Every other row
    // is unchanged.
    if whole_sheet_selected(app) {
        for item in &mut items {
            if matches!(item.1, "home.insertRows" | "home.deleteRows" | "home.insertColumns" | "home.deleteColumns" | "ui:insertColumnsRight") {
                item.1 = "ui:wholeSheetNoop";
            }
        }
    }
    if let Some(item) = insert_copied {
        // After the Insert row(s): one for rows, the left/right pair for columns.
        items.insert(if rows { 5 } else { 6 }, item);
    }
    items
}

fn header_menu(app: &mut SheetApp, ui: &mut egui::Ui, was_open: bool) {
    let Some((at, rows)) = app.grid.header_menu else { return };
    let items = header_menu_items(app, rows);
    let letters = header_menu_letters(&items);
    let typed = crate::widgets::typed_menu_letter(ui);
    let (keys_closed, activate, _) = menu_keys(ui, &items, &mut app.grid.menu_nav);
    let mut close = keys_closed;
    let mut run = None;
    let hover_moved = ui.input(|i| i.pointer.delta().length_sq() > 0.0);
    let response = egui::Area::new(egui::Id::unique("header_menu")).fixed_pos(at).order(egui::Order::Foreground).show(ui.ctx(), |ui| {
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let lang = crate::i18n::current(ui.ctx());
            let translated: Vec<&str> = items.iter().map(|(label, _)| lang.tr(label)).collect();
            let width = crate::widgets::menu_width(ui, &translated, 180.0);
            ui.set_min_width(width);
            for (index, (label, id)) in items.iter().enumerate() {
                if *label == "-" {
                    crate::widgets::menu_separator(ui, width);
                    continue;
                }
                let selected = app.grid.menu_nav.is_some_and(|n| n.items == items.len() && n.selected == index);
                let accel = letters.get(index).copied().flatten();
                let row = crate::widgets::menu_row(ui, translated.get(index).copied().unwrap_or(*label), accel, true, selected, width);
                if hover_moved && row.hovered() {
                    app.grid.menu_nav = Some(MenuNav { items: items.len(), selected: index });
                }
                let by_letter = typed.is_some() && typed == letters.get(index).copied().flatten();
                if row.clicked() || activate == Some(index) || by_letter {
                    close = true;
                    run = Some(*id);
                }
            }
        });
    });
    if let Some(id) = run {
        run_menu_item(app, ui, id);
    }
    if close || popup_dismissed(&response.response, was_open) {
        app.grid.header_menu = None;
        app.grid.menu_nav = None;
    }
}

/// The context-menu entry for Insert Copied Cells / Insert Cut Cells, when the clipboard holds a
/// copy or cut of this app: whole rows or columns insert at once, a block asks which way to shift
/// (Insert Paste). A cut block can only be pasted, so it gets no entry.
fn insert_copied_item(app: &SheetApp) -> Option<(&'static str, &'static str)> {
    let clip = app.session.clipboard.as_ref()?;
    let lines = clip.selected.is_full_rows() != clip.selected.is_full_cols();
    let cut = clip.cut && app.session.active().is_some_and(|d| d.uid == clip.doc_uid);
    match (cut, lines) {
        (true, true) => Some(("Insert Cut Cells", "home.insertCopiedCells")),
        (true, false) => None,
        (false, true) => Some(("Insert Copied Cells", "home.insertCopiedCells")),
        (false, false) => Some(("Insert Copied Cells…", "ui:insertPaste")),
    }
}

fn is_checkbox(sh: &Sheet, app: &SheetApp) -> bool {
    let Some(d) = app.session.active() else { return false };
    d.wb.styles.get(sh.style_id(d.selection.active)).num_fmt.as_str() == "checkbox"
}

fn paint_pages(app: &mut SheetApp, p: &Painter, geo: &Geo, sh: &Sheet) {
    let Some(d) = app.session.active() else { return };
    let key = (d.uid, d.revision, d.wb.active_sheet);
    if app.grid.pages.as_ref().is_none_or(|(k, _)| *k != key) {
        let pages: Vec<(RangeRef, u32)> = app
            .session
            .run("file.printPreview", json!({}))
            .ok()
            .and_then(|v| {
                v["pageList"].as_array().map(|a| {
                    a.iter()
                        .filter(|pg| pg["sheet"].as_str() == Some(sh.name.as_str()))
                        .filter_map(|pg| Some((RangeRef::parse(pg["range"].as_str()?)?, pg["page"].as_u64()? as u32)))
                        .collect()
                })
            })
            .unwrap_or_default();
        app.grid.pages = Some((key, pages));
    }
    let Some((_, pages)) = &app.grid.pages else { return };
    if pages.is_empty() {
        return;
    }
    // Grey everything, then clear the printed pages.
    let mut printed = pages[0].0;
    for (r, _) in pages {
        printed = printed.union(r);
    }
    let pr = geo.range_rect(sh, printed);
    let grey = Color32::from_black_alpha(70);
    let c = p.clip_rect();
    for r in [
        Rect::from_min_max(c.min, pos2(c.right(), pr.top())),
        Rect::from_min_max(pos2(c.left(), pr.bottom()), c.max),
        Rect::from_min_max(pos2(c.left(), pr.top()), pos2(pr.left(), pr.bottom())),
        Rect::from_min_max(pos2(pr.right(), pr.top()), pos2(c.right(), pr.bottom())),
    ] {
        if r.is_positive() {
            p.rect_filled(r, 0.0, grey);
        }
    }
    let blue = Color32::from_rgb(0x2E, 0x6F, 0xD8);
    for (r, n) in pages {
        let rr = geo.range_rect(sh, *r);
        if !rr.intersects(c) {
            continue;
        }
        p.extend(egui::Shape::dashed_line(
            &[rr.left_top(), rr.right_top(), rr.right_bottom(), rr.left_bottom(), rr.left_top()],
            Stroke::new(2.0, blue),
            6.0,
            3.0,
        ));
        p.text(
            rr.center(),
            Align2::CENTER_CENTER,
            app.ui.language.tr("Page {n}").replace("{n}", &n.to_string()),
            theme::ui_bold((rr.height().min(rr.width()) / 6.0).clamp(14.0, 72.0)),
            Color32::from_black_alpha(45),
        );
    }
    p.rect_stroke(pr, 0.0, Stroke::new(3.0, blue), StrokeKind::Outside);
}

#[cfg(test)]
mod selection_fill_tests {
    use super::*;

    #[test]
    fn rect_around_leaves_the_hole_and_never_overlaps() {
        let area = Rect::from_min_max(pos2(100.0, 50.0), pos2(400.0, 250.0));
        let check = |hole: Rect, pieces: usize| {
            let parts: Vec<Rect> = rect_around(area, hole).collect();
            assert_eq!(parts.len(), pieces, "{hole:?}: {parts:?}");
            let cut = area.intersect(hole);
            let cut_area = if cut.is_positive() { cut.area() } else { 0.0 };
            let shaded: f32 = parts.iter().map(Rect::area).sum();
            assert!((shaded - (area.area() - cut_area)).abs() < 0.5, "everything but the hole is shaded: {hole:?}");
            for (i, a) in parts.iter().enumerate() {
                assert!(area.contains_rect(*a), "nothing outside the area: {a:?}");
                assert!(!a.shrink(0.01).intersects(hole), "the hole stays clear: {a:?} vs {hole:?}");
                // The fill is translucent: a part shaded twice would show darker.
                assert!(parts.iter().skip(i + 1).all(|b| !a.shrink(0.01).intersects(*b)), "{parts:?}");
            }
        };
        let cell = |x: f32, y: f32| Rect::from_min_size(pos2(x, y), vec2(64.0, 16.0));
        // In the middle, in each corner (where a drag began), along an edge.
        check(cell(200.0, 100.0), 4);
        check(cell(100.0, 50.0), 2);
        check(cell(336.0, 50.0), 2);
        check(cell(100.0, 234.0), 2);
        check(cell(336.0, 234.0), 2);
        check(cell(100.0, 100.0), 3);
        // A merged cell as wide, or as tall, as the area; one that is all of it, or more.
        check(Rect::from_min_max(pos2(100.0, 100.0), pos2(400.0, 132.0)), 2);
        check(Rect::from_min_max(pos2(200.0, 50.0), pos2(264.0, 250.0)), 2);
        check(area, 0);
        check(area.expand(30.0), 0);
        // The active cell is in another area, touches this one, or is only partly inside it.
        check(cell(500.0, 300.0), 1);
        check(cell(400.0, 50.0), 1);
        check(cell(380.0, 240.0), 2);
    }

    #[test]
    fn rect_around_survives_hostile_numbers() {
        let sane = Rect::from_min_max(pos2(0.0, 0.0), pos2(64.0, 16.0));
        let bad = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, f32::MAX, f32::MIN, -1.0, 0.0];
        for a in bad {
            for b in bad {
                let weird = Rect::from_min_max(pos2(a, b), pos2(b, a));
                for (area, hole) in [(sane, weird), (weird, sane), (weird, weird)] {
                    for part in rect_around(area, hole) {
                        assert!(part.is_positive() && part.is_finite(), "{area:?} around {hole:?}: {part:?}");
                    }
                }
                // A hole that makes no sense leaves the whole area shaded.
                if !weird.intersects(sane) {
                    assert_eq!(rect_around(sane, weird).collect::<Vec<_>>(), vec![sane]);
                }
            }
        }
    }
}

/// The horizontal alignment to paint with. Cells are painted left to right and a right-to-left
/// sheet is mirrored afterwards, so an explicit Left or Right is swapped first to end up on the
/// side the user chose: Align Right stays on the right in either sheet direction, as in Excel.
/// General alignment is resolved from the value before this and follows the sheet direction.
fn painted_halign(h: HAlign, rtl: bool) -> HAlign {
    match h {
        HAlign::Left if rtl => HAlign::Right,
        HAlign::Right if rtl => HAlign::Left,
        h => h,
    }
}

/// Row and column heading labels grow with the zoom as the cells do, as in Excel (at 400% the
/// labels are four times their 100% size), and never get smaller than a readable 8.5 points.
pub(crate) fn heading_font_size(zoom: f32) -> f32 {
    (11.5 * (zoom / DISPLAY_SCALE)).max(8.5)
}

#[cfg(test)]
mod tests {

    #[test]
    fn explicit_left_and_right_keep_their_side_on_a_right_to_left_sheet() {
        use super::{HAlign, painted_halign};
        // Painted before the mirror: swapped, so they land where the user put them.
        assert_eq!(painted_halign(HAlign::Right, true), HAlign::Left);
        assert_eq!(painted_halign(HAlign::Left, true), HAlign::Right);
        // Left-to-right sheets and the other alignments are painted as they are.
        assert_eq!(painted_halign(HAlign::Right, false), HAlign::Right);
        assert_eq!(painted_halign(HAlign::Left, false), HAlign::Left);
        for h in [HAlign::Center, HAlign::Justify, HAlign::Fill] {
            assert_eq!(painted_halign(h, true), h);
        }
    }

    #[test]
    fn heading_labels_scale_with_the_zoom_without_a_cap() {
        use super::{DISPLAY_SCALE, heading_font_size};
        let at = |percent: f32| heading_font_size(percent / 100.0 * DISPLAY_SCALE);
        assert!((at(400.0) / at(100.0) - 4.0).abs() < 1e-4, "four times as large at 400%");
        assert!(at(200.0) > at(100.0) && at(400.0) > at(200.0));
        assert_eq!(at(10.0), 8.5, "never below a readable size");
    }

    /// Wrap Text off draws one line: the fast path (which copies nothing when there is no break to
    /// drop) must equal the filtered copy it replaced, character for character, over the shapes
    /// cell text comes in — breaks, CRLF, tabs, CJK, combining marks, an empty string, breaks only.
    #[test]
    fn one_line_text_fast_path_equals_the_filtered_copy() {
        for text in [
            "",
            "plain text",
            "Active\n\nUnits: LF 2x10\r\nBand: 60-20000 Hz",
            "a\rb\nc\r\n",
            "\n",
            "\r\n\r\n",
            "tab\tseparated\ttext",
            "漢字、かな、한글 中文",
            "e\u{301}\u{308} combining, ü, и\u{308}",
            "😀 emoji\nwith a break",
            "trailing\n",
        ] {
            let filtered: String = text.chars().filter(|&ch| ch != '\n' && ch != '\r').collect();
            let fast = first_line(text);
            assert_eq!(fast.as_ref(), filtered.as_str(), "{text:?}");
            // Borrowed exactly when there is no break: that is where the saving is.
            assert_eq!(matches!(fast, std::borrow::Cow::Borrowed(_)), !text.contains(['\n', '\r']), "{text:?}");
        }
    }

    /// The digit width is laid out once per font and answered from the memo after that, with the
    /// same value a fresh measure gives (a new frame starts with an empty memo).
    #[test]
    fn digit_width_is_measured_once_per_font() {
        let ctx = crate::text::test_context("test-ubuntu", epaint_default_fonts::UBUNTU_LIGHT, 0);
        let mut widths = super::ZeroWidths::default();
        let font = FontId::new(13.0, egui::FontFamily::Name("test-ubuntu".into()));
        let mut checked = false;
        let mut out = ctx.run_ui(Default::default(), |ui| {
            let p = ui.painter();
            let first = widths.of(p, &font);
            // A second ask for the same font is answered from the memo: one entry, same value.
            assert_eq!(widths.of(p, &font), first);
            assert_eq!(widths.measured.len(), 1);
            // A fresh memo (what the next frame starts with) measures the same width.
            let mut fresh = super::ZeroWidths::default();
            assert_eq!(fresh.of(p, &font), first);
            // The size is part of the key: another size is measured, not reused.
            let big = FontId::new(26.0, egui::FontFamily::Name("test-ubuntu".into()));
            let wide = fresh.of(p, &big);
            assert!(wide > first, "{wide} > {first}");
            assert_eq!(widths.of(p, &big), wide);
            assert_eq!(widths.measured.len(), 2);
            checked = true;
        });
        // The fonts were first used while laying out: the atlas update has to be claimed.
        out.textures_delta.clear();
        assert!(checked, "the frame ran");
    }
    use super::*;

    #[test]
    fn list_picker_fits_up_to_eight_rows_then_scrolls() {
        assert_eq!(list_picker_height(5, 18.0, 3.0), 5.0 * 18.0 + 4.0 * 3.0);
        assert_eq!(list_picker_height(8, 18.0, 3.0), 8.0 * 18.0 + 7.0 * 3.0);
        assert_eq!(list_picker_height(30, 18.0, 3.0), list_picker_height(8, 18.0, 3.0));
        assert_eq!(list_picker_height(0, 18.0, 3.0), 18.0);
    }

    #[test]
    fn number_format_colors_resolve_named_and_indexed_rgb() {
        use cella_engine::numfmt::FormatColor as F;
        assert_eq!(numfmt_color(F::Green), Color32::from_rgb(0, 255, 0));
        assert_eq!(numfmt_color(F::Indexed(1)), Color32::BLACK);
        assert_eq!(numfmt_color(F::Indexed(10)), Color32::from_rgb(0, 128, 0));
        assert_eq!(numfmt_color(F::Indexed(46)), Color32::from_rgb(255, 102, 0));
        assert_eq!(numfmt_color(F::Indexed(56)), Color32::from_rgb(51, 51, 51));
        for index in [0, 57, 255] {
            assert_eq!(numfmt_color(F::Indexed(index)), Color32::BLACK);
        }
    }

    #[test]
    fn wheel_zoom_steps_along_the_ladder_and_stops_at_100() {
        for (from, zoom_in, to) in [
            (100, true, 120),
            (120, false, 100),
            (100, false, 85),
            // Between steps, the next one each way (Excel: 112% goes to 115% or 100%).
            (112, true, 120),
            (112, false, 100),
            // A step less than 5% away is skipped…
            (121, false, 100),
            (86, false, 70),
            (139, true, 170),
            // …but never 100% or a limit.
            (99, true, 100),
            (101, false, 100),
            (96, true, 100),
            (385, true, 400),
            (11, false, 10),
            (400, true, 400),
            (10, false, 10),
            // Out-of-range zooms (from a file) come into range first.
            (5, true, 12),
            (1000, false, 340),
            (0, false, 10),
            (u16::MAX, true, 400),
        ] {
            assert_eq!(wheel_zoom_step(from, zoom_in), to, "{from}% {}", if zoom_in { "in" } else { "out" });
        }
        // Every step on the ladder is 15–25% from the next, and a notch in then out returns.
        for w in WHEEL_ZOOM_LADDER.windows(2) {
            let ratio = f32::from(w[1]) / f32::from(w[0]);
            assert!((1.15..=1.25).contains(&ratio), "{w:?}");
            assert_eq!(wheel_zoom_step(w[0], true), w[1]);
            assert_eq!(wheel_zoom_step(w[1], false), w[0]);
        }
    }

    #[test]
    fn center_across_run_stops_at_first_non_continuing_column() {
        assert_eq!(center_across_end(0, 20, |c| c <= 2), 2);
        assert_eq!(center_across_end(0, 20, |_| false), 0);
        assert_eq!(center_across_end(0, 1, |_| true), 1);
    }

    #[test]
    fn conditional_number_format_reaches_the_cell_text() {
        // #1163: a rule's number format replaces the cell's own; unmatched cells keep theirs.
        let mut session = cella_engine::Session::new();
        session.new_workbook();
        session.execute("range.setValues", json!({"range": "A1", "values": [[1], [3], [4]]})).unwrap();
        session.execute("home.numberFormat", json!({"range": "A3", "code": "0.0"})).unwrap();
        let rule = json!({"type": "cellIs", "operator": "greater", "value": "2", "style": {"num_fmt": "0.00"}});
        session.execute("home.conditionalFormat", json!({"range": "A1:A3", "rule": rule})).unwrap();
        let wb = session.active().unwrap().wb.clone();
        let sh = wb.sheet(0).unwrap();
        let mut cf = CfCache::new();
        let text = |row: u32, cf: &mut CfCache| {
            let c = CellRef::new(row, 0);
            let (lk, _) = look(&wb, 0, sh, c, cf);
            display_text(&wb, sh, c, &sh.value(c), &lk.style, 200.0, 7.0).0
        };
        assert_eq!(text(0, &mut cf), "1");
        assert_eq!(text(1, &mut cf), "3.00");
        assert_eq!(text(2, &mut cf), "4.00");
    }

    /// A rule's statistics scan and sort its whole range, so the frame-to-frame cache must build
    /// them once — and must be dropped when an edit can have changed the numbers they came from.
    #[test]
    fn conditional_format_statistics_are_built_once_and_dropped_on_an_edit() {
        use cella_engine::cf::stats_built;
        let mut session = cella_engine::Session::new();
        session.new_workbook();
        session.execute("range.setValues", json!({"range": "A1", "values": [[1], [10]]})).unwrap();
        session.execute("home.conditionalFormat", json!({"range": "A1:A2", "rule": {"type": "colorScale"}})).unwrap();
        // A1 is the range's minimum, so the scale paints it at the low end.
        let scale = |wb: &Workbook, cache: &mut CfCache| -> Option<[u8; 3]> {
            let sh = wb.sheet(0)?;
            look(wb, 0, sh, CellRef::new(0, 0), cache).1.and_then(|l| l.scale_fill)
        };
        let doc_key = {
            let d = session.active().unwrap();
            (d.uid, d.revision, d.wb.active_sheet)
        };
        let wb = session.active().unwrap().wb.clone();
        let mut grid = GridState::default();
        // Frame one, then frame two of the same document: the statistics are built once.
        let mut paint = grid.paint_cache(doc_key);
        let built = stats_built();
        let low = scale(&wb, &mut paint.cf);
        grid.paint = Some(paint);
        let mut paint = grid.paint_cache(doc_key);
        assert_eq!(scale(&wb, &mut paint.cf), low, "the same document paints the same scale");
        assert_eq!(stats_built(), built.saturating_add(1), "one build for the rule, not one per frame");
        grid.paint = Some(paint);

        // A cache that outlives an edit keeps the old numbers (it is keyed by rule, not by value):
        // that is the wrong colour scale the revision key exists to prevent.
        session.execute("range.setValues", json!({"range": "A2", "values": [[0]]})).unwrap();
        let d = session.active().unwrap();
        let edited_key = (d.uid, d.revision, d.wb.active_sheet);
        let wb2 = d.wb.clone();
        assert_ne!(edited_key, doc_key, "an edit changes the key");
        let mut stale = CfCache::new();
        assert_eq!(scale(&wb, &mut stale), low);
        assert_eq!(scale(&wb2, &mut stale), low, "a kept cache answers with the numbers it scanned");
        // The grid drops it instead: the new revision builds afresh and shows the new scale.
        let before = stats_built();
        let mut paint = grid.paint_cache(edited_key);
        let high = scale(&wb2, &mut paint.cf);
        assert_ne!(high, low, "A1 is the range's maximum now, so the scale's other end paints it");
        assert!(stats_built() > before, "the edited document's statistics are built again");
        grid.paint = Some(paint);
        // And they are kept again: another frame of the edited document builds nothing.
        let settled = stats_built();
        let mut paint = grid.paint_cache(edited_key);
        assert_eq!(scale(&wb2, &mut paint.cf), high);
        assert_eq!(stats_built(), settled);
    }

    #[test]
    fn filter_menu_uses_the_table_whose_header_was_clicked() {
        use cella_engine::model::Table;
        let table = |id: u32, r0: u32, r1: u32| Table {
            id,
            name: format!("T{id}"),
            range: RangeRef::new(CellRef::new(r0, 0), CellRef::new(r1, 0)),
            header_row: true,
            totals_row: false,
            columns: vec![],
            style: String::new(),
            banded_rows: true,
            banded_cols: false,
            first_col: false,
            last_col: false,
            filter_button: true,
            filter: vec![],
            table_type: None,
            connection_id: None,
        };
        let mut sh = Sheet::new("S");
        sh.tables.push(table(1, 0, 2));
        sh.tables.push(table(2, 4, 7));
        assert_eq!(filter_table_range(&sh, 0, 4), Some(sh.tables[1].range));
        assert_eq!(filter_table_range(&sh, 0, 0), Some(sh.tables[0].range));
        assert_eq!(filter_table_range(&sh, 1, 4), None);
    }

    #[test]
    fn cell_text_y_moves_monotonically_in_standard_and_tall_rows() {
        let rect_std = Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 20.0));
        let (ink, z) = ((2.0, 13.0), 1.0);

        let y_top_std = cell_text_y(VAlign::Top, rect_std, ink, z);
        let y_center_std = cell_text_y(VAlign::Center, rect_std, ink, z);
        let y_bottom_std = cell_text_y(VAlign::Bottom, rect_std, ink, z);

        assert!(y_top_std < y_center_std, "Top ({y_top_std}) must be higher than Center ({y_center_std})");
        assert!(y_center_std < y_bottom_std, "Center ({y_center_std}) must be higher than Bottom ({y_bottom_std})");

        // A tall row moves Bottom down and leaves Top where it was.
        let rect_tall = Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 40.0));
        let y_top_tall = cell_text_y(VAlign::Top, rect_tall, ink, z);
        let y_center_tall = cell_text_y(VAlign::Center, rect_tall, ink, z);
        let y_bottom_tall = cell_text_y(VAlign::Bottom, rect_tall, ink, z);

        assert!((y_top_tall - y_top_std).abs() < 0.01, "Top does not move with the row");
        assert!(y_center_tall > y_center_std && y_bottom_tall > y_bottom_std, "the rest do");
        assert!(y_top_tall < y_center_tall && y_center_tall < y_bottom_tall);
    }

    /// The ink is what gets centred: a line whose ink reaches above its galley (a CJK face) still
    /// sits inside the row, and one taller than the row is clipped the same amount top and bottom.
    #[test]
    fn cell_text_y_centres_the_ink_not_the_box() {
        let rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 20.0));
        // `身` in a Calibri 11 cell: the glyph's ink runs from 2 px above the box to 13 px down.
        let y = cell_text_y(VAlign::Center, rect, (-2.0, 13.0), 1.0);
        let top_gap = y + (-2.0) - rect.top();
        let bottom_gap = rect.bottom() - (y + 13.0);
        assert!(top_gap >= 0.0 && bottom_gap >= 0.0, "the ink stays inside the row: {top_gap} / {bottom_gap}");
        assert!((top_gap - bottom_gap).abs() < 0.01, "and is centred: {top_gap} vs {bottom_gap}");
        // Taller than the row: clipped symmetrically rather than at the top alone.
        let y = cell_text_y(VAlign::Center, rect, (-2.0, 18.0), 1.0);
        let top_gap = y + (-2.0) - rect.top();
        let bottom_gap = rect.bottom() - (y + 18.0);
        assert!((top_gap - bottom_gap).abs() < 0.01, "symmetrical clipping: {top_gap} vs {bottom_gap}");
    }

    #[test]
    fn wrapped_cell_text_y_positions_correctly_and_safeguards_overflow() {
        let rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 40.0));
        let gh = 30.0;
        let z = 1.0;

        // Ink filling the box is the old placement: the box rules below are unchanged.
        let y_top = wrapped_cell_text_y(VAlign::Top, rect, gh, (0.0, gh), z);
        let y_center = wrapped_cell_text_y(VAlign::Center, rect, gh, (0.0, gh), z);
        let y_bottom = wrapped_cell_text_y(VAlign::Bottom, rect, gh, (0.0, gh), z);

        assert!(y_top < y_center);
        assert!(y_center < y_bottom);

        // Overflow case: gh exceeds rect height; Top still starts inside the cell.
        let gh_overflow = 60.0;
        let y_top_ovf = wrapped_cell_text_y(VAlign::Top, rect, gh_overflow, (0.0, gh_overflow), z);
        assert!(y_top_ovf >= rect.top());
    }

    #[test]
    fn wrapped_cell_text_y_keeps_vertical_alignment_when_text_is_taller_than_the_row() {
        // A default-height row holding three wrapped lines.
        let rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 20.0));
        let (gh, z) = (60.0, 1.0);
        let y_top = wrapped_cell_text_y(VAlign::Top, rect, gh, (0.0, gh), z);
        let y_center = wrapped_cell_text_y(VAlign::Center, rect, gh, (0.0, gh), z);
        let y_bottom = wrapped_cell_text_y(VAlign::Bottom, rect, gh, (0.0, gh), z);
        // Taller text overflows upward for Bottom and both ways for Center (the cell clips it).
        assert!((y_top - 1.5).abs() < 0.01, "Top starts at the top edge, got {y_top}");
        assert!((y_center + gh / 2.0 - rect.center().y).abs() < 0.01, "Center is centred, got {y_center}");
        assert!((y_bottom + gh - (rect.bottom() - 1.5)).abs() < 0.01, "Bottom ends at the bottom edge, got {y_bottom}");
    }

    /// Ink that leaves the wrapped stack's box -- a CJK glyph in a Latin-sized box starts
    /// 2 px above it -- must not be clipped at the cell edge or sit on the top line, which
    /// is where a centred wrapped header landed. The stack shifts only as far as the
    /// escaping ink requires; ink inside the box keeps the box placement exactly.
    #[test]
    fn wrapped_cell_text_y_keeps_escaping_ink_inside_the_cell() {
        let rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 20.0));
        let (gh, z) = (17.9, 1.0);
        // `身` in a Calibri 11 cell: ink from 2 px above the box to 13 px down it.
        let ink = (-2.0, 13.0);
        let y_top = wrapped_cell_text_y(VAlign::Top, rect, gh, ink, z);
        assert!((y_top + ink.0 - (rect.top() + 1.0)).abs() < 0.01, "Top keeps the ink {z} below the top edge, got {y_top}");
        let y_center = wrapped_cell_text_y(VAlign::Center, rect, gh, ink, z);
        assert!((y_center + ink.0 - (rect.top() + 1.0)).abs() < 0.01, "Center lifts the ink off the top edge, got {y_center}");
        assert!(y_center + ink.1 <= rect.bottom() - 0.5, "and the ink still ends inside the cell");
        // Bottom needs no rescue here: the ink already ends well inside the box.
        let y_bottom = wrapped_cell_text_y(VAlign::Bottom, rect, gh, ink, z);
        assert!((y_bottom - (rect.bottom() - gh - 1.5)).abs() < 0.01, "Bottom keeps the box placement, got {y_bottom}");
        // Ink escaping below the box (a deep descender) is kept off the bottom edge.
        let y_bottom = wrapped_cell_text_y(VAlign::Bottom, rect, gh, (2.0, 20.0), z);
        assert!((y_bottom + 20.0 - (rect.bottom() - 0.5)).abs() < 0.01, "Bottom lifts escaping ink, got {y_bottom}");
        // Ink inside the box: every alignment keeps the box placement, unmoved.
        let inside = (2.0, 13.0);
        assert!((wrapped_cell_text_y(VAlign::Top, rect, gh, inside, z) - 1.5).abs() < 0.01);
        assert!((wrapped_cell_text_y(VAlign::Center, rect, gh, inside, z) - (rect.center().y - gh / 2.0)).abs() < 0.01);
        assert!((wrapped_cell_text_y(VAlign::Bottom, rect, gh, inside, z) - (rect.bottom() - gh - 1.5)).abs() < 0.01);
    }

    /// The screen box of a galley of `size` drawn at `pos` turned by `angle` about `pos`, as egui
    /// draws a rotated `TextShape`.
    fn rotated_box(pos: Pos2, size: egui::Vec2, angle: f32) -> Rect {
        let rot = egui::emath::Rot2::from_angle(angle);
        let pts = [vec2(0.0, 0.0), vec2(size.x, 0.0), vec2(0.0, size.y), size].map(|v| pos + rot * v);
        Rect::from_points(&pts)
    }

    #[test]
    fn rotated_text_box_follows_the_cell_alignment() {
        // A tall, narrow merged block (one 3-character column over four 60pt rows).
        let rect = Rect::from_min_max(pos2(10.0, 20.0), pos2(40.0, 340.0));
        let size = vec2(90.0, 15.0);
        let pad = 2.5;
        let near = |a: f32, b: f32| (a - b).abs() < 0.01;
        for deg in [90i16, -90, 45, -45] {
            let angle = -(deg as f32).to_radians();
            for v in [VAlign::Top, VAlign::Center, VAlign::Bottom] {
                for h in [HAlign::Left, HAlign::Center, HAlign::Right] {
                    let bb = rotated_box(rotated_text_pos(rect, size, angle, h, v, pad, 0.0), size, angle);
                    let what = format!("{deg}° {h:?}/{v:?}: {bb:?} in {rect:?}");
                    assert!(near(bb.height(), rotated_box(Pos2::ZERO, size, angle).height()), "{what}");
                    assert!(bb.top() >= rect.top() && bb.bottom() <= rect.bottom(), "{what}");
                    // A narrow column can't hold a 45° line across: only check where it fits.
                    let fits_x = bb.width() <= rect.width() - 2.0 * pad;
                    match h {
                        HAlign::Left => assert!(near(bb.left(), rect.left() + pad), "{what}"),
                        HAlign::Right => assert!(near(bb.right(), rect.right() - pad), "{what}"),
                        _ => assert!(near(bb.center().x, rect.center().x), "{what}"),
                    }
                    if fits_x {
                        assert!(bb.left() >= rect.left() && bb.right() <= rect.right(), "{what}");
                    }
                    match v {
                        VAlign::Top => assert!(near(bb.top(), rect.top() + pad), "{what}"),
                        VAlign::Center => assert!(near(bb.center().y, rect.center().y), "{what}"),
                        // Bottom is the default: downward text keeps starting at the top, as before.
                        _ if deg < 0 => assert!(near(bb.top(), rect.top() + pad), "{what}"),
                        _ => assert!(near(bb.bottom(), rect.bottom() - pad), "{what}"),
                    }
                }
            }
        }
    }

    #[test]
    fn upright_text_with_default_alignment_keeps_its_place() {
        let rect = Rect::from_min_max(pos2(10.0, 20.0), pos2(40.0, 340.0));
        let size = vec2(90.0, 15.0);
        let pad = 2.5;
        let near = |a: Pos2, b: Pos2| (a - b).length() < 0.01;
        // Upward text starts at the bottom-left corner, downward text one block-height in from the top-left.
        let up = rotated_text_pos(rect, size, -std::f32::consts::FRAC_PI_2, HAlign::General, VAlign::Bottom, pad, 0.0);
        assert!(near(up, pos2(rect.left() + pad, rect.bottom() - pad)), "{up:?}");
        let down = rotated_text_pos(rect, size, std::f32::consts::FRAC_PI_2, HAlign::General, VAlign::Bottom, pad, 0.0);
        assert!(near(down, pos2(rect.left() + pad + size.y, rect.top() + pad)), "{down:?}");
    }

    #[test]
    fn upward_text_with_middle_align_is_centred_in_a_merged_block() {
        // Issue #435: "Licht Strom (?)" turned up in A1:A4 with Middle Align was drawn at the bottom.
        let rect = Rect::from_min_max(pos2(10.0, 20.0), pos2(40.0, 340.0));
        let size = vec2(90.0, 15.0);
        let angle = -std::f32::consts::FRAC_PI_2;
        let bb = rotated_box(rotated_text_pos(rect, size, angle, HAlign::Center, VAlign::Center, 2.5, 0.0), size, angle);
        assert!((bb.center().y - rect.center().y).abs() < 0.01, "{bb:?} not centred in {rect:?}");
        assert!((bb.center().x - rect.center().x).abs() < 0.01, "{bb:?} not centred in {rect:?}");
    }
}

#[cfg(test)]
mod pane_tests {
    use super::*;

    fn rng(r0: u32, c0: u32, r1: u32, c1: u32) -> RangeRef {
        RangeRef::new(CellRef::new(r0, c0), CellRef::new(r1, c1))
    }

    #[test]
    fn selection_in_scrolling_pane_is_not_drawn_in_frozen_pane() {
        // Frozen: 2 rows and 2 columns; the scrolling pane shows rows 2..=20 and columns 2..=10.
        let frozen_cols = ((2, 20), (0, 1));
        let frozen_rows = ((0, 1), (2, 10));
        let corner = ((0, 1), (0, 1));
        let scrolled = ((2, 20), (2, 10));
        let sel = rng(5, 4, 7, 6);
        assert!(range_in_pane(sel, scrolled.0, scrolled.1));
        assert!(!range_in_pane(sel, frozen_cols.0, frozen_cols.1));
        assert!(!range_in_pane(sel, frozen_rows.0, frozen_rows.1));
        assert!(!range_in_pane(sel, corner.0, corner.1));
    }

    #[test]
    fn ctrl_click_on_a_selected_header_deselects_it() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(toggled_ranges(s(&["A:A", "C:C"]), "C:C".into(), true), s(&["A:A"]));
        assert_eq!(toggled_ranges(s(&["A:A"]), "C:C".into(), true), s(&["A:A", "C:C"]));
        assert_eq!(toggled_ranges(s(&["A:A"]), "A:A".into(), true), s(&["A:A"]));
        assert_eq!(toggled_ranges(s(&["A1", "B2", "3:3"]), "B2".into(), true), s(&["A1", "3:3"]));
        assert_eq!(toggled_ranges(s(&["A:A", "C:C"]), "C:C".into(), false), s(&["C:C"]));
    }

    #[test]
    fn selection_across_the_freeze_line_is_drawn_in_both_panes() {
        let sel = rng(5, 0, 7, 6);
        assert!(range_in_pane(sel, (2, 20), (0, 1)));
        assert!(range_in_pane(sel, (2, 20), (2, 10)));
    }

    /// Two frozen rows and columns, scrolled right so that columns C:E lie under the frozen columns.
    fn frozen_geo(sh: &mut Sheet) -> Geo {
        sh.freeze = Some((2, 2));
        let scroll = vec2(3.0 * sh.default_col_width + 8.0, 0.0);
        Geo::new(sh, Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0)), scroll)
    }

    #[test]
    fn the_edge_just_past_a_hidden_line_unhides_it() {
        let mut sh = Sheet::new("S");
        sh.cols.entry(11).or_default().hidden = true; // L
        sh.rows.entry(26).or_default().hidden = true; // 27
        let geo = Geo::new(&sh, Rect::from_min_size(pos2(0.0, 0.0), vec2(2000.0, 1200.0)), vec2(0.0, 0.0));
        let x = geo.x(&sh, 12); // between K and M
        assert_eq!(hidden_col_edge(&geo, &sh, x + 2.0), Some(11));
        assert_eq!(hidden_col_edge(&geo, &sh, x - 2.0), None); // K's own edge
        assert_eq!(hidden_col_edge(&geo, &sh, geo.x(&sh, 5)), None);
        let y = geo.y(&sh, 27); // between 26 and 28
        assert_eq!(hidden_row_edge(&geo, &sh, y + 2.0), Some(26));
        assert_eq!(hidden_row_edge(&geo, &sh, y - 2.0), None);
    }

    #[test]
    fn headers_mark_the_edges_next_to_hidden_lines() {
        let mut sh = Sheet::new("S");
        sh.cols.entry(0).or_default().hidden = true; // A
        sh.cols.entry(11).or_default().hidden = true; // L
        sh.rows.entry(26).or_default().hidden = true; // 27
        let col = |c| hidden_around(c, |i| sh.col_width(i));
        assert_eq!(col(1), (true, false)); // B, after hidden A
        assert_eq!(col(10), (false, true)); // K
        assert_eq!(col(12), (true, false)); // M
        assert_eq!(col(5), (false, false));
        let row = |r| hidden_around(r, |i| sh.row_height(i));
        assert_eq!(row(25), (false, true));
        assert_eq!(row(27), (true, false));
        assert_eq!(row(0), (false, false));
    }

    #[test]
    fn overlays_skip_cells_scrolled_under_the_frozen_columns() {
        let mut sh = Sheet::new("S");
        let geo = frozen_geo(&mut sh);
        assert!(geo.hidden_under_frozen(&sh, CellRef::new(5, 2)));
        assert!(geo.hidden_under_frozen(&sh, CellRef::new(5, 4)));
        assert!(!geo.hidden_under_frozen(&sh, CellRef::new(5, 5)));
        assert!(!geo.hidden_under_frozen(&sh, CellRef::new(5, 0)));
        let unscrolled = Geo::new(&sh, geo.rect, vec2(0.0, 0.0));
        assert!(!unscrolled.hidden_under_frozen(&sh, CellRef::new(5, 2)));
    }

    #[test]
    fn ranges_are_clipped_to_the_panes_that_hold_them() {
        let mut sh = Sheet::new("S");
        let geo = frozen_geo(&mut sh);
        let split = pos2(geo.cells.left() + geo.frozen_w, geo.cells.top() + geo.frozen_h);
        assert_eq!(geo.range_panes(rng(5, 3, 7, 6)), [Rect::from_min_max(split, geo.cells.max)]);
        assert_eq!(geo.range_panes(rng(5, 0, 7, 6)).len(), 2);
        assert_eq!(geo.range_panes(rng(0, 0, 7, 6)).len(), 4);
        assert_eq!(geo.range_panes(rng(0, 0, 1, 1)), [Rect::from_min_max(geo.cells.min, split)]);
        // The fill handle of D6:E7 sits over the frozen columns, where nothing of it is shown.
        let handle = geo.range_rect(&sh, rng(5, 3, 6, 4)).right_bottom();
        assert!(handle.x < split.x);
        assert!(!geo.range_panes(rng(6, 4, 6, 4)).iter().any(|r| r.contains(handle)));
    }
}

#[cfg(test)]
mod outline_band_tests {
    use super::*;

    #[test]
    fn whole_column_outline_keeps_left_and_right_sides_near_viewport() {
        let clip = Rect::from_min_max(pos2(0.0, 0.0), pos2(800.0, 600.0));
        let col = Rect::from_min_max(pos2(100.0, 40.0), pos2(180.0, 20_971_540.0));
        let sides = outline_bands(col, 2.0, clip);
        // Left, right and top (in view); the bottom is 20 million points away.
        assert_eq!(sides.len(), 3);
        assert!(sides.iter().all(|s| s.bottom() <= clip.bottom() + 4.0 + f32::EPSILON));
        assert!(sides.iter().any(|s| s.left() < 100.0 && s.right() > 100.0 && s.height() > 500.0));
        assert!(sides.iter().any(|s| s.left() < 180.0 && s.right() > 180.0 && s.height() > 500.0));
    }

    #[test]
    fn outline_outside_the_view_and_non_finite_draw_nothing() {
        let clip = Rect::from_min_max(pos2(0.0, 0.0), pos2(800.0, 600.0));
        assert!(outline_bands(Rect::from_min_max(pos2(900.0, 0.0), pos2(950.0, 20.0)), 2.0, clip).is_empty());
        assert!(outline_bands(Rect::from_min_max(pos2(f32::NAN, 0.0), pos2(1.0, 1.0)), 2.0, clip).is_empty());
    }

    #[test]
    fn band_at_the_clip_edge_keeps_its_full_width_inside() {
        // The A1 case: outline top coincides with the clip top (the cells area's top).
        // The painter would keep only [top, top+0.5]; the band must grow to full width.
        let clip = Rect::from_min_max(pos2(0.0, 10.0), pos2(500.0, 400.0));
        let outline = Rect::from_min_max(pos2(20.0, 10.0), pos2(84.0, 30.0));
        let top = outline_bands(outline.expand(0.5), 2.0, clip).into_iter().find(|s| s.height() <= 2.1 && s.top() < clip.top()).expect("top band");
        let fixed = band_full_width_at_clip(top, clip, 2.0);
        assert_eq!((fixed.top(), fixed.bottom()), (10.0, 12.0), "top band keeps 2 pt inside the clip");

        // Bottom edge at the clip's bottom, and left edge at its left, mirror the top.
        let clip_b = Rect::from_min_max(pos2(0.0, 10.0), pos2(500.0, 400.0));
        let outline_b = Rect::from_min_max(pos2(20.0, 380.0), pos2(84.0, 400.0));
        let bottom = outline_bands(outline_b.expand(0.5), 2.0, clip_b)
            .into_iter()
            .find(|s| s.height() <= 2.1 && s.bottom() > clip_b.bottom())
            .expect("bottom band");
        let fixed_b = band_full_width_at_clip(bottom, clip_b, 2.0);
        assert_eq!((fixed_b.top(), fixed_b.bottom()), (398.0, 400.0));

        let outline_l = Rect::from_min_max(pos2(0.0, 50.0), pos2(64.0, 70.0));
        let left =
            outline_bands(outline_l.expand(0.5), 2.0, clip).into_iter().find(|s| s.width() <= 2.1 && s.left() < clip.left()).expect("left band");
        let fixed_l = band_full_width_at_clip(left, clip, 2.0);
        assert_eq!((fixed_l.left(), fixed_l.right()), (0.0, 2.0));

        // An interior band is untouched, non-finite input passes through, and a band
        // wholly above the clip is not pulled inside.
        let outline_i = Rect::from_min_max(pos2(20.0, 100.0), pos2(84.0, 120.0));
        let inner =
            outline_bands(outline_i.expand(0.5), 2.0, clip).into_iter().find(|s| s.height() <= 2.1 && s.top() > clip.top()).expect("inner top band");
        assert_eq!(band_full_width_at_clip(inner, clip, 2.0), inner);
        let above = Rect::from_min_max(pos2(20.0, 0.0), pos2(84.0, 2.0));
        assert_eq!(band_full_width_at_clip(above, clip, 2.0), above);
        let nan = Rect::from_min_max(pos2(f32::NAN, 0.0), pos2(1.0, 1.0));
        assert!(band_full_width_at_clip(nan, clip, 2.0).left().is_nan(), "non-finite input passes through");
    }

    #[test]
    fn snapped_band_edges_land_on_physical_pixels_at_fractional_scales() {
        // 125%: a 2 pt band is 2.5 px; snapped outward it covers 3 whole pixels.
        let clip = Rect::from_min_max(pos2(0.0, 10.3), pos2(500.0, 400.0));
        let adjusted = band_full_width_at_clip(Rect::from_min_max(pos2(20.0, 8.8), pos2(84.0, 10.8)), clip, 2.0);
        let snapped = snap_rect_outward_px(adjusted, 1.25);
        for edge in [snapped.left(), snapped.top(), snapped.right(), snapped.bottom()] {
            assert!(((edge * 1.25) - (edge * 1.25).round()).abs() < 1e-3, "edge {edge} is not on a physical pixel");
        }
        assert_eq!(((snapped.bottom() - snapped.top()) * 1.25).round(), 4.0, "clipped band snapped to whole pixels");
        // Aligned rects at integer scales and degenerate scales pass through unchanged.
        let aligned = Rect::from_min_max(pos2(10.0, 10.0), pos2(20.0, 22.0));
        assert_eq!(snap_rect_outward_px(aligned, 1.0), aligned);
        assert_eq!(snap_rect_outward_px(aligned, 2.0), aligned);
        assert_eq!(snap_rect_outward_px(aligned, 0.0), aligned);
        assert_eq!(snap_rect_outward_px(aligned, f32::NAN), aligned);
    }
}

#[cfg(test)]
mod line_geo_tests {
    use super::*;

    #[test]
    fn line_geometry_is_reused_until_the_revision_changes() {
        let mut sh = Sheet::new("S");
        let mut grid = GridState::default();
        let key = (7, 1, 0);
        let first = grid.line_geo_for(key, &sh);
        let second = grid.line_geo_for(key, &sh);
        assert!(Arc::ptr_eq(&first.ri, &second.ri), "the same revision reuses the row prefix sums");
        assert!(Arc::ptr_eq(&first.ci, &second.ci), "the same revision reuses the column prefix sums");
        assert!(Arc::ptr_eq(&first.row_outline, &second.row_outline));
        assert!(Arc::ptr_eq(&first.col_outline, &second.col_outline));
        // Scrolling, selecting and zooming leave the revision alone: the cached lines survive them.
        let scrolled = grid.line_geo_for(key, &sh);
        assert!(Arc::ptr_eq(&first.ri, &scrolled.ri));

        // A row height is an edit: the revision moves, so the geometry is rebuilt from the new map.
        let before = first.ri.start(2);
        sh.rows.entry(1).or_default().size = Some(60.0);
        let after = grid.line_geo_for((7, 2, 0), &sh);
        assert!(!Arc::ptr_eq(&first.ri, &after.ri), "a new revision rebuilds the row prefix sums");
        assert!(after.ri.start(2) > before, "the added height shifts the rows below it");
        assert_eq!(after.ri.start(2), before + 40.0);

        // The rebuilt geometry is cached in turn, and another sheet is a different key.
        let again = grid.line_geo_for((7, 2, 0), &sh);
        assert!(Arc::ptr_eq(&after.ri, &again.ri));
        let other_sheet = grid.line_geo_for((7, 2, 1), &sh);
        assert!(!Arc::ptr_eq(&after.ri, &other_sheet.ri), "the key tells sheets apart");
    }
}

#[cfg(test)]
mod selected_object_tests {
    use super::selected_object;
    use cella_engine::core::CellRef;
    use cella_engine::model::{Anchor, AnchorMode, Chart, Image, Shape, ShapeKind, Sheet};

    fn anchor() -> Anchor {
        Anchor { cell: CellRef::new(2, 1), dx: 1.0, dy: 2.0, width: 30.0, height: 40.0, mode: AnchorMode::MoveOnly }
    }

    #[test]
    fn shift_f10_targets_the_selected_chart_picture_or_shape() {
        let mut sh = Sheet::new("Data");
        sh.charts.push(Chart { id: 7, anchor: anchor(), ..Chart::default() });
        let im = Image { id: 8, anchor: anchor(), data: std::sync::Arc::new(vec![]), mime: "image/png".into(), alt: String::new() };
        sh.images.push(im);
        sh.shapes.push(Shape {
            id: 9,
            anchor: anchor(),
            kind: ShapeKind::Rectangle,
            fill: Default::default(),
            line: Default::default(),
            text: String::new(),
            alt: None,
            format: Default::default(),
        });
        // Each kind comes back with the object's own anchor; an id nothing holds (or no selection
        // at all) leaves the key to the cell's context menu.
        assert_eq!(selected_object(&sh, Some(7)).map(|(k, i, _)| (k, i)), Some(("chart", 7)));
        assert_eq!(selected_object(&sh, Some(8)).map(|(k, i, _)| (k, i)), Some(("image", 8)));
        assert_eq!(selected_object(&sh, Some(9)).map(|(k, i, _)| (k, i)), Some(("shape", 9)));
        assert_eq!(selected_object(&sh, Some(7)).map(|(_, _, a)| a), Some(anchor()));
        assert_eq!(selected_object(&sh, Some(99)), None);
        assert_eq!(selected_object(&sh, None), None);
    }
}

#[cfg(test)]
mod toast_i18n_tests {
    use super::{object_name, object_toast};
    use crate::chartview::Frame;
    use crate::i18n::Language;

    /// The placeholders a template carries, in order: a translation keeps them all.
    fn placeholders(text: &str) -> Vec<&str> {
        text.split('{').skip(1).filter_map(|rest| rest.split_once('}').map(|(name, _)| name)).collect()
    }

    fn frame() -> Frame {
        Frame { x: 10.0, y: 20.0, w: 120.0, h: 60.0 }
    }

    /// The object kind is the catalog's word: the same one the ribbon and the Format pane show, so
    /// a chart is not "图表" in the ribbon and "Chart" under the pointer.
    #[test]
    fn every_object_kind_is_a_catalog_word() {
        for (kind, english) in [
            ("chart", "Chart"),
            ("image", "Picture"),
            ("slicer", "Slicer"),
            ("pivotSlicer", "Slicer"),
            ("timeline", "Timeline"),
            ("shape", "Shape"),
            ("not a kind any sheet holds", "Shape"),
        ] {
            assert_eq!(object_name(kind), english, "{kind:?}");
            assert_ne!(Language::Zh.tr(english), english, "{english:?} has no Simplified Chinese");
        }
    }

    /// The drag toast reads Chinese in a Chinese build: the numbers survive and no English letter
    /// is left around them, for a position and for a size.
    #[test]
    fn the_drag_toast_reads_chinese() {
        assert_eq!(object_toast("chart", &frame(), true, Language::En), "Chart at 10, 20");
        assert_eq!(object_toast("chart", &frame(), true, Language::Zh), "图表 位于 10, 20");
        assert_eq!(object_toast("chart", &frame(), false, Language::En), "Chart 120 × 60");
        assert_eq!(object_toast("chart", &frame(), false, Language::Zh), "图表 120 × 60");
        assert_eq!(object_toast("timeline", &frame(), false, Language::Zh), "日程表 120 × 60");
        for moving in [true, false] {
            for kind in ["chart", "image", "slicer", "pivotSlicer", "timeline", "shape"] {
                let zh = object_toast(kind, &frame(), moving, Language::Zh);
                assert!(!zh.is_empty(), "{kind:?} toasts nothing");
                assert!(!zh.chars().any(|c| c.is_ascii_alphabetic()), "{kind:?} ({moving}) still reads English: {zh:?}");
            }
        }
    }

    /// The templates this wave landed keep their placeholders in Chinese, so what fills them still
    /// lands in its slot (a lost placeholder shows a sentence with a hole in it).
    #[test]
    fn the_new_templates_keep_their_placeholders_in_chinese() {
        for template in [
            "{object} at {x}, {y}",
            "Page {n}",
            "{target}\nClick once to follow. Click and hold to select this cell.",
            "{count} items in this file were handled differently. First: {first}",
            "{:.2} cm",
            "{:.2} in",
            "Worksheet {name}{hidden}, active cell {cell}{value}, {cells} cells selected",
            "Chart sheet {name}{hidden}, {charts} charts",
        ] {
            let zh = Language::Zh.tr(template);
            assert_ne!(zh, template, "{template:?} has no Simplified Chinese");
            assert_eq!(placeholders(zh), placeholders(template), "{template:?} => {zh:?}");
            assert_eq!(Language::En.tr(template), template, "{template:?} stays English");
        }
    }
}

#[cfg(test)]
mod query_covering_tests {
    use super::query_covering;
    use cella_engine::core::CellRef;
    use cella_engine::model::sql::SqlQuery;

    #[test]
    fn a_query_covers_its_answer_and_nothing_else() {
        let mut wb = cella_engine::model::Workbook::default();
        wb.sql_queries.push(SqlQuery {
            name: "Totals".into(),
            sql: "SELECT 1".into(),
            tables: Vec::new(),
            header: true,
            starred: false,
            sheet: "Summary".into(),
            at: "B2".into(),
            rows: 3,
            cols: 2,
        });
        let at = |row, col| CellRef { row, col };
        assert_eq!(query_covering(&wb, "Summary", at(1, 1)), Some("Totals"), "the anchor cell");
        assert_eq!(query_covering(&wb, "Summary", at(3, 2)), Some("Totals"), "the far corner");
        assert_eq!(query_covering(&wb, "Summary", at(4, 2)), None, "one row past the answer");
        assert_eq!(query_covering(&wb, "Summary", at(1, 0)), None, "one column before it");
        assert_eq!(query_covering(&wb, "Sheet1", at(1, 1)), None, "another sheet");
        wb.sql_queries[0].rows = 0;
        assert_eq!(query_covering(&wb, "Summary", at(1, 1)), None, "a query that never ran covers nothing");
    }
}

#[cfg(test)]
mod point_text_tests {
    use super::point_text;
    use cella_engine::Session;
    use cella_engine::core::{CellRef, RangeRef};
    use serde_json::json;

    /// A workbook with a written PivotTable: Region on rows, Sum of Amount as the value.
    fn with_a_pivot() -> Session {
        let mut s = Session::new();
        s.new_workbook();
        s.execute(
            "range.setValues",
            json!({"range": "A1:B5", "values": [["Region", "Amount"], ["East", 10], ["West", 20], ["East", 30], ["West", 40]]}),
        )
        .unwrap();
        s.execute("insert.pivotTable", json!({"source": "A1:B5", "to": "D1"})).unwrap();
        s.execute("pivot.addField", json!({"field": "Region", "area": "rows"})).unwrap();
        s.execute("pivot.addField", json!({"field": "Amount", "area": "values"})).unwrap();
        s.execute("pivot.refresh", json!({})).unwrap();
        s
    }

    #[test]
    fn a_click_on_a_pivot_value_types_a_getpivotdata_call() {
        let s = with_a_pivot();
        let d = s.doc().unwrap();
        let wb = &d.wb;
        let sh = wb.active().unwrap();
        let area = sh.pivots[0].last_range.expect("the report is written");
        let mut found = None;
        for row in area.start.row..=area.end.row {
            for col in area.start.col..=area.end.col {
                let at = CellRef { row, col };
                let text = point_text(wb, wb.active_sheet, &sh.name, wb.active_sheet, RangeRef::new(at, at), at);
                if text.starts_with("GETPIVOTDATA(") {
                    found = Some(text);
                    break;
                }
            }
            if found.is_some() {
                break;
            }
        }
        let text = found.expect("a value cell of the report inserts a GETPIVOTDATA call");
        assert!(text.contains("Sum of Amount"), "the value field is named: {text}");
        assert!(text.contains("Region"), "the row field is named: {text}");
    }

    #[test]
    fn an_ordinary_cell_still_types_a_plain_reference() {
        let s = with_a_pivot();
        let d = s.doc().unwrap();
        let wb = &d.wb;
        let sh = wb.active().unwrap();
        let at = CellRef { row: 1, col: 1 };
        let text = point_text(wb, wb.active_sheet, &sh.name, wb.active_sheet, RangeRef::new(at, at), at);
        assert_eq!(text, "B2", "a cell outside the report is a plain reference");
        let other = point_text(wb, wb.active_sheet, &sh.name, wb.active_sheet + 1, RangeRef::new(at, at), at);
        assert!(other.contains('!'), "a cross-sheet reference names its sheet: {other}");
    }

    /// Edge auto-scroll bands: 24 px at the right/bottom, 12 px at the left/top, strict on the
    /// boundary line, and only the axes each drag kind actually scrolls.
    #[test]
    fn edge_auto_scroll_bands_directions_and_drag_kinds() {
        use super::{Drag, edge_auto_scroll};
        use cella_engine::core::{CellRef, RangeRef};
        use egui::{Pos2, Rect, Vec2, pos2, vec2};
        let cells = Rect::from_min_max(pos2(100.0, 100.0), pos2(500.0, 400.0));
        let at = |x: f32, y: f32| Pos2::new(x, y);
        // Centre: outside every band.
        assert_eq!(edge_auto_scroll(cells, at(300.0, 250.0), &Drag::Select), Vec2::ZERO);
        // The right/bottom bands step +30/+20 per frame, the corner included.
        assert_eq!(edge_auto_scroll(cells, at(492.0, 392.0), &Drag::Select), vec2(30.0, 20.0));
        assert_eq!(edge_auto_scroll(cells, at(477.0, 377.0), &Drag::Select), vec2(30.0, 20.0));
        // On the boundary line itself nothing steps: the comparisons are strict.
        assert_eq!(edge_auto_scroll(cells, at(476.0, 376.0), &Drag::Select), Vec2::ZERO);
        // The left/top bands are half as wide and step backwards.
        assert_eq!(edge_auto_scroll(cells, at(104.0, 104.0), &Drag::Select), vec2(-30.0, -20.0));
        assert_eq!(edge_auto_scroll(cells, at(112.0, 112.0), &Drag::Select), Vec2::ZERO);
        // Row and column header drags scroll along their own axis only.
        assert_eq!(edge_auto_scroll(cells, at(492.0, 392.0), &Drag::Rows(0)), vec2(0.0, 20.0));
        assert_eq!(edge_auto_scroll(cells, at(492.0, 392.0), &Drag::Cols(0)), vec2(30.0, 0.0));
        let cols = RangeRef::cols(0, 0);
        let move_cols = Drag::MoveCols { source: cols, before: None };
        assert_eq!(edge_auto_scroll(cells, at(492.0, 392.0), &move_cols), vec2(30.0, 0.0));
        // Resizing never auto-scrolls, at either edge.
        let resize_col = Drag::ResizeCol { col: 0, start: 0.0, orig: 0.0 };
        assert_eq!(edge_auto_scroll(cells, at(104.0, 250.0), &resize_col), Vec2::ZERO);
        let resize_row = Drag::ResizeRow { row: 0, start: 0.0, orig: 0.0 };
        assert_eq!(edge_auto_scroll(cells, at(492.0, 392.0), &resize_row), Vec2::ZERO);
        // A fill on a grid too short for separate vertical bands does not scroll rows,
        // where a border move at the same point still does.
        let short = Rect::from_min_max(pos2(100.0, 100.0), pos2(500.0, 130.0));
        let fill = Drag::Fill { target: None, menu: false };
        assert_eq!(edge_auto_scroll(short, at(300.0, 120.0), &fill), Vec2::ZERO);
        let mov = Drag::Move { grab: CellRef::new(0, 0), to: None };
        assert_eq!(edge_auto_scroll(short, at(300.0, 120.0), &mov), vec2(0.0, 20.0));
    }
}

#[cfg(test)]
mod context_menu_shortcut_tests {
    use super::{cell_menu_shortcut, shortcut_ascii};

    #[test]
    fn ascii_fallbacks_use_the_modifier_names_the_menu_shortcut_column_understands() {
        assert_eq!(shortcut_ascii("⌘X"), "Cmd+X");
        assert_eq!(shortcut_ascii("⌃⌘V"), "Ctrl+Cmd+V");
        assert_eq!(shortcut_ascii("⌘⇧F2"), "Cmd+Shift+F2");
        assert_eq!(shortcut_ascii("⌘⌥V"), "Cmd+Option+V");
        assert_eq!(shortcut_ascii("Shift+F2"), "Shift+F2");
        assert_eq!(shortcut_ascii("Delete"), "Delete");
    }

    /// The cell menu's table shows only real bindings, with this platform's keys. The rendering
    /// path (symbols, the other real Paste Special binding, then ASCII) is exercised by the
    /// simulated macOS menu in tests/context_menu_layout.rs.
    #[test]
    fn cell_menu_shortcuts_are_platform_accurate_and_only_real_bindings() {
        assert_eq!(cell_menu_shortcut("edit.cut", false), Some("Ctrl+X"));
        assert_eq!(cell_menu_shortcut("edit.copy", true), Some("⌘C"));
        assert_eq!(cell_menu_shortcut("edit.paste", false), Some("Ctrl+V"));
        assert_eq!(cell_menu_shortcut("ui:pasteSpecial", false), Some("Ctrl+Alt+V"));
        assert_eq!(cell_menu_shortcut("ui:pasteSpecial", true), Some("⌃⌘V"));
        assert_eq!(cell_menu_shortcut("ui:insertCells", false), Some("Ctrl+Shift+="));
        assert_eq!(cell_menu_shortcut("ui:insertCells", true), Some("⌘⇧="));
        assert_eq!(cell_menu_shortcut("ui:deleteCells", false), Some("Ctrl+-"));
        assert_eq!(cell_menu_shortcut("ui:deleteCells", true), Some("⌘-"));
        assert_eq!(cell_menu_shortcut("home.insertRows", false), Some("Ctrl+Shift+="));
        assert_eq!(cell_menu_shortcut("home.insertColumns", false), Some("Ctrl+Shift+="));
        assert_eq!(cell_menu_shortcut("home.insertColumns", true), Some("⌘⇧="));
        assert_eq!(cell_menu_shortcut("home.deleteRows", false), Some("Ctrl+-"));
        assert_eq!(cell_menu_shortcut("home.deleteColumns", false), Some("Ctrl+-"));
        assert_eq!(cell_menu_shortcut("home.deleteColumns", true), Some("⌘-"));
        assert_eq!(cell_menu_shortcut("ui:insertColumnsRight", false), None, "inserting right has no shortcut of its own");
        assert_eq!(cell_menu_shortcut("edit.clearContents", false), Some("Delete"));
        assert_eq!(cell_menu_shortcut("ui:newComment", false), Some("Ctrl+Shift+F2"));
        assert_eq!(cell_menu_shortcut("ui:newComment", true), Some("⌘⇧F2"));
        assert_eq!(cell_menu_shortcut("ui:newNote", true), Some("Shift+F2"));
        assert_eq!(cell_menu_shortcut("ui:formatCells", false), Some("Ctrl+1"));
        assert_eq!(cell_menu_shortcut("ui:formatCells", true), Some("⌘1"));
        assert_eq!(cell_menu_shortcut("ui:insertLink", true), Some("⌘K"));
        assert_eq!(cell_menu_shortcut("ui:defineName", true), Some("⌘F3"));
        assert_eq!(cell_menu_shortcut("ui:defineName", false), None, "Ctrl+F3 is Name Manager, not Define Name");
        assert_eq!(cell_menu_shortcut("ui:pickList", false), None, "Alt+Down depends on the cell's validation or filter");
        assert_eq!(cell_menu_shortcut("ui:pickList", true), None);
        assert_eq!(cell_menu_shortcut("ui:refreshQuery", true), None);
        assert_eq!(cell_menu_shortcut("home.insertCopiedCells", true), None);
    }
}
