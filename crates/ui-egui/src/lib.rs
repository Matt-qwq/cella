//! Cella's egui frontend: an Excel-style window (title bar with Quick Access Toolbar,
//! ribbon, formula bar, grid, sheet tabs, status bar) over `cella-engine`.
//!
//! The UI is thin: it reads engine state and acts through [`SheetApp::run`] (engine commands by
//! id). Everything it can do is also reachable over the control channel ([`control`]).
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]
#![forbid(unsafe_code)]

mod a11y;
pub mod backstage;
mod border_preview;
mod cell_pictures;
pub mod chart_format;
pub mod chartview;
pub mod chrome;
pub mod command_fit;
pub mod control;
pub mod credits;
pub mod dialogs;
pub mod editor;
mod floating_pictures;
pub mod fonts;
mod form_controls;
pub mod formula_bar;
mod formula_locale;
pub mod grid;
pub mod i18n;
pub mod icons;
pub mod keymap;
pub mod keytips;
pub mod lcd;
mod list_pick;
pub mod outline;
pub mod panes;
pub mod paper_view;
pub mod pivot_pane;
pub mod printing;
pub mod ribbon;
pub mod slicer_view;
pub(crate) mod sql_auto;
pub(crate) mod sql_editor;
pub(crate) mod sql_feedback;
pub(crate) mod sql_result;
pub mod tabs;
pub mod text;
pub mod text_box;
pub mod theme;
pub mod ui_prefs;
pub mod widgets;
mod window_ui;
pub mod wordart;

pub use window_ui::WindowUi;

use std::collections::HashMap;

use cella_engine::core::{CellRef, RangeRef};
use cella_engine::{Session, UiRequest, WindowId};
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};

pub use control::{ControlRequest, ControlResponse};
pub use ui_prefs::{DialogKind, DialogPositions, LogicalPoint, PaneKind, PaneWidths, StatusBarItems, StatusItem, StatusNumberFormat};
pub mod desktop_theme;

/// Persisted UI preferences.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct UiState {
    /// The manual preference, retained when following the system appearance.
    pub dark: bool,
    pub system_theme: bool,
    /// High-contrast chrome (black, white and yellow) for people who need stronger contrast; the
    /// sheet itself keeps its own colours. A preference, kept across restarts like the theme.
    #[serde(default)]
    pub high_contrast: bool,
    pub ribbon_tab: String,
    pub ribbon_collapsed: bool,
    pub formula_bar_expanded: bool,
    pub status_bar: bool,
    /// Enable AutoComplete for cell values (File ▸ Options ▸ Editing): typed text is completed
    /// from the one matching entry in the same column.
    pub autocomplete: bool,
    /// AutoSave (the title-bar switch): save saved-to-file .xlsx workbooks shortly after every
    /// change. A preference like the rest of this struct — it stays on across restarts (#1901).
    pub autosave: bool,
    /// Draw no moving decoration: no marching dashes on a copied range, no sliding progress
    /// block. The status bar still says what is happening; it just stops moving (File ▸ Options ▸
    /// Editing). Off by default.
    pub reduce_motion: bool,
    /// Draw text from its outlines without hinting, the way macOS and Linux do (File ▸ Options ▸
    /// Editing): rounder and softer at 100 %, where a hinted stem is one pixel wide. Off is
    /// epaint's hinting — the crisper setting, and the default.
    pub soft_text: bool,
    /// How heavy a stroke reads at a 100 % display (File ▸ Options ▸ Editing): 0 is the raw
    /// antialiased coverage, 100 the heaviest, and 50 — the default — is what Excel and WPS look
    /// like. It is a curve over glyph coverage, not a bold face, so the glyphs keep their outlines
    /// (`theme::gamma_from_weight`). A value outside 0–100 is clamped when the curve is computed.
    #[serde(default = "default_text_weight")]
    pub text_weight: f32,
    /// Subpixel (LCD / ClearType) cell text: each glyph rasterized on a subpixel grid -- three
    /// samples per device pixel column, one per colour channel -- and blended per channel over the
    /// cell's own fill, so a stem lands on whole pixels and a diagonal keeps the fringe ClearType
    /// has. It needs a flat background behind the text, which the grid always has; a rotated cell,
    /// a wrapped paragraph, overflowing text or a data bar keeps the grayscale path. On by default
    /// where it can be used ([crate::lcd]); a preference so it can be compared side by side.
    #[serde(default = "on_by_default")]
    pub subpixel_text: bool,
    /// How much colour a subpixel edge keeps, 0..=1: 1 is full ClearType, 0 is the grayscale
    /// coverage. The default (0.85) matches the colour share WPS's own rendering measures.
    #[serde(default = "default_lcd_strength")]
    pub lcd_strength: f32,
    pub recent: Vec<String>,
    /// A dialog field the sheet is picking a range for: the dialog's name and the field's key.
    /// While it is set, the field follows the selection and clicking the pick button again stops.
    #[serde(skip)]
    pub picking: Option<(String, String)>,
    /// One-shot keytip request for a ribbon control: set when a keytip action resolves to
    /// [`keytips::Action::Control`], consumed (and cleared) by the control's render site.
    #[serde(skip)]
    pub keytip_invoke: Option<&'static str>,
    /// Interface language. English by default (so tests and headless renders never depend on the
    /// host's locale); the desktop app starts from [`i18n::Language::system`] when `ui.json` has
    /// no usable language (see [`i18n::saved_language`]). An unknown saved value reads as English
    /// rather than failing the whole `UiState`.
    #[serde(deserialize_with = "i18n::lenient")]
    pub language: i18n::Language,
    /// Interface size in percent on top of the desktop's scale (100 = Auto), applied as egui's
    /// zoom factor so the ribbon, menus, dialogs and grid grow together. Kept within
    /// [`INTERFACE_SCALE_MIN`]..=[`INTERFACE_SCALE_MAX`]; a malformed saved value reads as 100.
    #[serde(deserialize_with = "lenient_interface_scale")]
    pub interface_scale: u16,
    /// Optional status-bar figures and groups; blocking statuses are never controlled here.
    pub status_bar_items: StatusBarItems,
    /// Explicit outer widths of task panes, in logical points; missing families use defaults.
    pub pane_widths: PaneWidths,
    /// Last top-left of confirmed dialogs, relative to the viewport content origin; missing
    /// dialogs keep their existing default placement.
    pub dialog_positions: DialogPositions,
}

pub const INTERFACE_SCALE_MIN: u16 = 75;
pub const INTERFACE_SCALE_MAX: u16 = 200;

/// Long work the status bar reports: a label, how far along it is when the work has stages, and
/// when it started. The bar shows an indeterminate sweep for an unmeasured command and a filled
/// track for a save, which knows its own stages.
#[derive(Clone, Debug)]
pub struct Busy {
    pub label: String,
    /// `0.0..=1.0` when the work counts stages; `None` for work with no known length.
    pub fraction: Option<f32>,
    /// `now_ms()` when it started: the elapsed count and the minimum display time.
    pub started: f64,
    /// The file the work is about, under the label: "book.xlsx · 12,400 rows". Empty when the
    /// command has no file to name.
    pub detail: String,
    /// Cover the window with a card instead of a line in the status bar. A save or an open holds
    /// the frame for seconds, and a label at the bottom of a frozen window reads as a crash.
    pub modal: bool,
}

/// A save running on its own thread. The interface keeps drawing — the card over the sheet sweeps
/// and counts — and `logic` takes the result and brings the document up to date with the file.
pub struct SaveTask {
    rx: std::sync::mpsc::Receiver<Result<usize, String>>,
    plan: cella_engine::cmd::file::SavePlan,
    started: f64,
}

/// An open reading its file on its own thread: the parse is the slow half and touches nothing the
/// interface draws.
pub struct OpenTask {
    rx: std::sync::mpsc::Receiver<Result<Option<cella_engine::cmd::file::OpenedBook>, String>>,
    path: String,
    force: bool,
    started: f64,
    /// The rows the reader has parsed, for the card's track.
    progress: std::sync::Arc<cella_engine::progress::Progress>,
}

/// A command that takes longer than this is shown as busy the next time it is asked for: the
/// page paints the indicator first and runs the command on the frame after (`docs/feel.md`, F5).
pub const SLOW_COMMAND_MS: f64 = 100.0;
/// Commands that block on real data, seeded so their **first** run also says what it is doing
/// (nothing has measured a command the first time it runs). The first real measurement replaces
/// the seed: a sort on a small sheet runs immediately from then on.
fn seeded_slow_commands() -> std::collections::HashMap<String, f64> {
    [
        "formulas.calculateNow",
        "data.sortAscending",
        "data.sortDescending",
        "data.subtotal",
        "data.removeDuplicates",
        "data.advancedFilter",
        "sheet.move",
    ]
    .into_iter()
    .map(|id| (id.to_string(), SLOW_COMMAND_MS))
    .collect()
}

/// A requested interface size, rounded and clamped to the supported range; `None` when it isn't
/// a finite number.
pub fn clamp_interface_scale(percent: f64) -> Option<u16> {
    percent.is_finite().then(|| percent.round().clamp(INTERFACE_SCALE_MIN as f64, INTERFACE_SCALE_MAX as f64) as u16)
}

fn lenient_interface_scale<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u16, D::Error> {
    let v = Json::deserialize(d)?;
    Ok(v.as_f64().and_then(clamp_interface_scale).unwrap_or(100))
}

impl Default for UiState {
    fn default() -> Self {
        UiState {
            dark: false,
            system_theme: false,
            high_contrast: false,
            ribbon_tab: "Home".into(),
            ribbon_collapsed: false,
            formula_bar_expanded: false,
            status_bar: true,
            autocomplete: true,
            autosave: false,
            reduce_motion: false,
            soft_text: false,
            text_weight: theme::TEXT_WEIGHT_DEFAULT,
            subpixel_text: true,
            lcd_strength: lcd::DEFAULT_STRENGTH,
            picking: None,
            recent: vec![],
            keytip_invoke: None,
            language: i18n::Language::En,
            interface_scale: 100,
            status_bar_items: StatusBarItems::default(),
            pane_widths: PaneWidths::default(),
            dialog_positions: DialogPositions::default(),
        }
    }
}

/// The default for a persisted switch that is on unless it was saved off.
fn on_by_default() -> bool {
    true
}

/// The default subpixel colour strength, from the module that owns the number.
fn default_lcd_strength() -> f32 {
    lcd::DEFAULT_STRENGTH
}

/// The default text weight, from the module that owns the number.
fn default_text_weight() -> f32 {
    theme::TEXT_WEIGHT_DEFAULT
}

impl UiState {
    pub fn theme_preference(&self) -> egui::ThemePreference {
        if self.system_theme {
            egui::ThemePreference::System
        } else if self.dark {
            egui::ThemePreference::Dark
        } else {
            egui::ThemePreference::Light
        }
    }

    /// The zoom factor for the interface size preference.
    pub fn zoom_factor(&self) -> f32 {
        clamp_interface_scale(self.interface_scale as f64).unwrap_or(100) as f32 / 100.0
    }

    pub fn theme_mode(&self) -> &'static str {
        if self.system_theme {
            "system"
        } else if self.dark {
            "dark"
        } else {
            "light"
        }
    }

    /// Whether optional status-bar item `item` is shown.
    pub fn status_item(&self, item: StatusItem) -> bool {
        match item {
            StatusItem::Sum => self.status_bar_items.sum,
            StatusItem::Average => self.status_bar_items.average,
            StatusItem::Count => self.status_bar_items.count,
            StatusItem::NumericalCount => self.status_bar_items.numerical_count,
            StatusItem::Min => self.status_bar_items.min,
            StatusItem::Max => self.status_bar_items.max,
            StatusItem::ViewSwitch => self.status_bar_items.view_switch,
            StatusItem::Zoom => self.status_bar_items.zoom,
            StatusItem::Accessibility => self.status_bar_items.accessibility,
        }
    }

    /// Shows or hides one optional status-bar item.
    pub fn set_status_item(&mut self, item: StatusItem, on: bool) {
        match item {
            StatusItem::Sum => self.status_bar_items.sum = on,
            StatusItem::Average => self.status_bar_items.average = on,
            StatusItem::Count => self.status_bar_items.count = on,
            StatusItem::NumericalCount => self.status_bar_items.numerical_count = on,
            StatusItem::Min => self.status_bar_items.min = on,
            StatusItem::Max => self.status_bar_items.max = on,
            StatusItem::ViewSwitch => self.status_bar_items.view_switch = on,
            StatusItem::Zoom => self.status_bar_items.zoom = on,
            StatusItem::Accessibility => self.status_bar_items.accessibility = on,
        }
    }

    /// The six selection statistics in their fixed order: sum, average, count, numerical count,
    /// minimum, maximum.
    pub fn status_stats(&self) -> [bool; 6] {
        let items = &self.status_bar_items;
        [items.sum, items.average, items.count, items.numerical_count, items.min, items.max]
    }

    /// Sets the six selection statistics in their fixed order: sum, average, count, numerical
    /// count, minimum, maximum.
    pub fn set_status_stats(&mut self, values: [bool; 6]) {
        let [sum, average, count, numerical_count, min, max] = values;
        self.status_bar_items.sum = sum;
        self.status_bar_items.average = average;
        self.status_bar_items.count = count;
        self.status_bar_items.numerical_count = numerical_count;
        self.status_bar_items.min = min;
        self.status_bar_items.max = max;
    }

    /// The digit grouping the status-bar figures use (see [`StatusNumberFormat`]).
    pub fn status_number_format(&self) -> StatusNumberFormat {
        self.status_bar_items.number_format
    }

    /// Sets the digit grouping the status-bar figures use.
    pub fn set_status_number_format(&mut self, format: StatusNumberFormat) {
        self.status_bar_items.number_format = format;
    }

    /// Restores the whole status bar to its default display: `status_bar` on and all nine
    /// optional items at their defaults. Other preference groups are untouched.
    pub fn reset_status_bar_items(&mut self) {
        self.status_bar = true;
        self.status_bar_items = StatusBarItems::default();
    }

    /// The stored width of a pane family, or that family's built-in default. This is the
    /// preference itself, not the window-clamped display width.
    pub fn pane_width(&self, kind: PaneKind) -> f32 {
        if let Some(width) = self.pane_widths.get(kind) { width } else { kind.default_width() }
    }

    /// The width to draw a pane at: the stored width temporarily clamped by the current
    /// available width and the 220..=520 logical-point range. Never writes the clamped value.
    pub fn visible_pane_width(&self, kind: PaneKind, available_width: f32) -> f32 {
        ui_prefs::visible_pane_width(self.pane_width(kind), available_width)
    }

    /// Remembers a width the user explicitly chose (call only after a drag ends or a reset).
    /// Non-finite and out-of-range values are ignored.
    pub fn remember_pane_width(&mut self, kind: PaneKind, outer_width: f32) {
        if ui_prefs::valid_pane_width(outer_width) {
            self.pane_widths.insert(kind, outer_width);
        }
    }

    /// Forgets one pane family's width; its default applies again.
    pub fn reset_pane_width(&mut self, kind: PaneKind) {
        self.pane_widths.remove(kind);
    }

    /// Forgets every pane width; all families return to their defaults.
    pub fn reset_pane_widths(&mut self) {
        self.pane_widths.clear();
    }

    /// The stored top-left offset of a confirmed dialog, if it has one.
    pub fn dialog_position(&self, kind: DialogKind) -> Option<LogicalPoint> {
        self.dialog_positions.get(kind)
    }

    /// Where to draw a confirmed dialog: its stored offset restored from the viewport content
    /// origin and clamped inside `safe`. `safe` is already inset by the caller (including any
    /// title-bar clearance); its margins are not added to the stored offset again. Never writes
    /// the clamped position back.
    pub fn visible_dialog_position(
        &self,
        kind: DialogKind,
        content_origin: egui::Pos2,
        safe: egui::Rect,
        dialog_size: egui::Vec2,
    ) -> Option<egui::Pos2> {
        let point = self.dialog_positions.get(kind)?;
        Some(ui_prefs::visible_dialog_top_left(point, content_origin, safe, dialog_size))
    }

    /// Remembers a dialog top-left the user explicitly dragged to. The offset is stored relative
    /// to `content_origin`; non-finite or implausibly large offsets are ignored.
    pub fn remember_dialog_position(&mut self, kind: DialogKind, content_origin: egui::Pos2, top_left: egui::Pos2) {
        if let Some(point) = ui_prefs::relative_dialog_point(content_origin, top_left) {
            self.dialog_positions.insert(kind, point);
        }
    }

    /// Forgets all stored dialog positions; every dialog uses its default placement again.
    pub fn reset_dialog_positions(&mut self) {
        self.dialog_positions.clear();
    }
}

/// Per-sheet view state (scroll position in sheet points).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SheetView {
    pub scroll: egui::Vec2,
}

/// Severity of a notice shown in the info bar under the ribbon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeKind {
    Info,
    Warning,
}

/// A dismissible bar under the ribbon, in the spirit of Excel's message bar. Used to tell the
/// user what an opened file carried that Cella handled differently (e.g. preserved macros).
#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    pub text: String,
    pub kind: NoticeKind,
    /// Optional button: `(label, dialog name)` — opens that dialog when clicked.
    pub action: Option<(String, String)>,
}

/// The renderer as the shell sees it. The backend is chosen **before the window exists**, so the
/// choice lives in a file the shell reads at startup and this is how the interface reaches it: what
/// the file says, a way to change it, and what this run actually draws with ("DirectX 12 · AMD
/// Radeon RX 9070 GRE"). The web build has none: its renderer is the browser's (WebGPU, else WebGL2).
pub struct RendererService {
    /// The saved choice's key: `"auto"`, `"dx12"`, `"gl"` or `"vulkan"`.
    pub choice: Box<dyn Fn() -> String>,
    /// Save a choice (the key above). An unknown key, or a settings folder that cannot be written,
    /// is the `Err` the Options page shows.
    pub set: Box<dyn Fn(&str) -> Result<(), String>>,
    /// What this run draws with, for display; empty before the window's adapter is known.
    pub current: Box<dyn Fn() -> String>,
}

/// Host services the platform shell provides (file pickers, opening URLs).
#[derive(Default)]
pub struct Services {
    /// Desktop: discover configured printers on a worker.
    pub printers: Option<printing::Discover>,
    /// Desktop: submit the PDF with the chosen settings on a worker.
    pub print_native: Option<printing::Submit>,
    pub pick_open: Option<Box<dyn Fn() -> Option<String>>>,
    pub pick_save: Option<Box<dyn Fn(&str) -> Option<String>>>,
    /// Native picture picker (PNG/JPEG), separate from workbook opening.
    pub pick_picture: Option<Box<dyn Fn() -> Option<String>>>,
    /// Browser picture picker. Each dialog owns its inbox, so canceled picks cannot
    /// insert into a subsequent dialog or open the image as a workbook.
    pub pick_picture_async: Option<Box<dyn Fn(Inbox)>>,
    pub open_url: Option<Box<dyn Fn(&str)>>,
    /// Publish HTML and its plain-text alternative together. `Ok` means the host owns the
    /// write (including any asynchronous fallback); an immediate error uses egui's text path.
    pub copy_html: Option<Box<dyn FnMut(&str, &str) -> Result<(), String>>>,
    /// Read the HTML flavour of the system clipboard when the user pastes text, so cells the
    /// source spreadsheet recorded as numbers stay numbers ("Rp10,000.00" → 10000). `None` from
    /// the host pastes the plain text alone.
    pub paste_html: Option<Box<dyn FnMut() -> Option<String>>>,
    /// Read the system clipboard's plain text for the ribbon and menu Paste commands (Cmd/Ctrl+V
    /// gets it from egui's `Event::Paste`). `None` from the host, or no service (web), pastes
    /// Cella's own clipboard.
    pub paste_text: Option<Box<dyn FnMut() -> Option<String>>>,
    /// Web: deliver a file to the user (name, bytes).
    pub download: Option<Box<dyn Fn(&str, &[u8])>>,
    /// Web: start an asynchronous file pick; the bytes arrive later in `inbox`.
    pub open_async: Option<Box<dyn Fn()>>,
    /// Files delivered asynchronously (name, bytes), opened on the next frame.
    pub inbox: Option<Inbox>,
    /// Web: hand PDF bytes to the browser's print flow directly (no download,
    /// no intermediate file) — opens the system print dialog on that PDF.
    pub print: Option<Box<dyn Fn(&[u8])>>,
    /// Desktop: the graphics backend this run uses and the setting that picks it (see
    /// [`RendererService`]).
    pub renderer: Option<RendererService>,
}

/// Shared queue of files read asynchronously (browser file picker, drag and drop).
pub type Inbox = std::sync::Arc<std::sync::Mutex<Vec<(String, Vec<u8>)>>>;

/// The name the interface shows for a backend key (`"dx12"` → "DirectX 12").
pub fn backend_label(key: &str) -> &'static str {
    match key {
        "dx12" => "DirectX 12",
        "gl" => "OpenGL",
        "vulkan" => "Vulkan",
        "metal" => "Metal",
        _ => "the graphics driver",
    }
}

#[derive(Clone, Debug, Default)]
pub struct Perf {
    pub frame_ms: f64,
    pub grid_ms: f64,
    pub fps: f64,
    last: f64,
}

/// Which parts of the app's own window chrome are drawn. Everything is on by default; a host
/// that embeds the sheet in its own window (and owns files itself) can turn off the title bar
/// and the File tab, whose Backstage view then never opens. Not persisted: it describes the
/// host, not a user preference.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chrome {
    /// The title bar: AutoSave, Home, Save, Undo/Redo, the file name, Comments, Share, Search and
    /// the theme switch.
    pub title_bar: bool,
    /// The ribbon's File tab and the Backstage view it opens (also reached by keyboard and
    /// commands such as `ui.backstage`).
    pub file_tab: bool,
}

impl Default for Chrome {
    fn default() -> Self {
        Chrome { title_bar: true, file_tab: true }
    }
}

pub struct SheetApp {
    pub session: Session,
    pub ui: UiState,
    /// The window chrome to draw (see [`Chrome`]).
    pub chrome: Chrome,
    /// Scroll position per window and sheet: two windows on one document scroll on their own,
    /// which is the point of opening a second one.
    pub views: HashMap<(WindowId, usize), SheetView>,
    pub editor: Option<editor::EditState>,
    /// The X11 spot-location workaround is active (Linux X11 session): the published IME
    /// cursor rect's minimum sits at the edit area's bottom edge so the candidate window
    /// opens below it. Other backends keep the original rect untouched.
    pub x11_ime_spot: bool,
    /// This session actually runs on a Wayland IME backend (real display handle, else env
    /// fallback). Gates the grid's composition-open routing; macOS/Windows are never Wayland.
    pub wayland_ime: bool,
    pub text_box_editor: Option<text_box::EditState>,
    pub dialog: Option<dialogs::Dialog>,
    /// Opt-in periodic refresh for one saved query while its workbook stays open; off by default.
    pub(crate) sql_auto: Option<sql_auto::SqlAutoRefresh>,
    /// The SQL window's active background preview task, if any.
    pub(crate) sql_task: Option<sql_result::SqlUiTask>,
    /// Cancelled SQL preview tasks whose worker threads have not finished yet (bounded).
    pub(crate) sql_retired: Vec<sql_result::SqlUiTask>,
    /// The SQL window's preview result view (paged in memory, never saved in the workbook).
    pub(crate) sql_view: Option<sql_result::SqlPreviewView>,
    /// Monotonic request number for SQL previews: older answers are discarded.
    pub(crate) sql_request_seq: u64,
    /// The File tab's Backstage view, when open (UI-only; replaces the ribbon, grid and tabs).
    pub backstage: Option<backstage::Backstage>,
    pub message: Option<(String, String)>,
    pub toast: Option<(String, f64)>,
    /// The density and sharpness the text curves were last set for: a display change, an
    /// interface-scale change or the smooth-text switch re-applies them ([`theme::text_gamma`]).
    text_ppp: f32,
    text_soft: bool,
    text_weight: f32,
    /// What the status bar says while work the window cannot paint through is running, so a slow
    /// operation is not a frozen window with no explanation (a command, or a save being written).
    pub busy: Option<Busy>,
    /// What the last undo, redo or paste said it touched: the status bar line for a moment, so the
    /// answer survives even when the range is bigger than the window.
    pub flash_note: Option<(String, f64)>,
    /// A command waiting for the frame after the one that put [`busy`](Self::busy) on screen.
    pending_slow: Option<(String, Json)>,
    /// A save writing on a worker thread; polled by `logic` every frame.
    save_task: Option<SaveTask>,
    /// An open reading on a worker thread; polled by the same frame.
    open_task: Option<OpenTask>,
    /// How long each command took the last time it ran, for the commands that ran long enough to
    /// matter (under 100 ms is forgotten again).
    slow_commands: std::collections::HashMap<String, f64>,
    /// Dismissible info bar under the ribbon (open-time notices).
    pub notice: Option<Notice>,
    pub services: Services,
    pub printing: printing::State,
    print_feedback_seen: Option<printing::Feedback>,
    /// Synthetic input from agents, one batch per frame (drags need several frames).
    pub synthetic: std::collections::VecDeque<Vec<egui::Event>>,
    pub control_rx: Option<std::sync::mpsc::Receiver<ControlRequest>>,
    /// The port the control channel is listening on, for the Agent Control dialog to show. None
    /// when the window was started without one.
    pub control_port: Option<u16>,
    pub grid: grid::GridState,
    /// G: highlight the active cell's visible row and column (View ▸ Show ▸ Focus Cell). Off by
    /// default; a session-only view toggle, never saved to the workbook, the undo history or the
    /// journal. Painted by the grid; the command is `view.focusCrosshair`.
    pub focus_crosshair: bool,
    /// The app's text engine: the one place shaped cell text (bidi, Arabic joining, Indic
    /// reordering) is produced, measured and mapped to caret positions. Shared with the engine's
    /// AutoFit measure, so the width AutoFit fits and the width the grid paints are one number.
    pub text: std::sync::Arc<text::GridText>,
    /// The subpixel (LCD) text atlas: the grid's one-line cell text is rasterized on a subpixel
    /// grid and composited per channel over the cell's own fill ([crate::lcd]).
    pub lcd: lcd::LcdText,
    pub perf: Perf,
    pub fonts_ready: bool,
    fonts_set: bool,
    /// Workbook fonts bound into the current font set; a change rebinds (installed fonts only).
    fonts_bound: Vec<String>,
    /// The (doc uid, revision) `fonts_bound` was computed for, so the style table is walked only
    /// when the workbook changes.
    fonts_seen: (u64, u64),
    /// Set while a font-set change is pending activation: skip this frame's paint, like the
    /// startup `fonts_ready` gate (egui applies new definitions at the next pass).
    fonts_rebind: bool,
    /// Han face order the installed fonts were built with; a language switch rebuilds the fonts
    /// only when it changes this (see `theme::HanOrder`).
    fonts_han: Option<theme::HanOrder>,
    effective_dark: bool,
    /// The desktop's light/dark choice, watched while the app runs (Linux has no winit answer).
    desktop_theme: desktop_theme::DesktopTheme,
    /// The last answer [`desktop_theme`] gave, so a frame that asks costs nothing.
    desktop_dark: Option<bool>,
    pub name_box: Option<String>,
    /// Transient ribbon keyboard navigation; never saved with UI preferences.
    pub keytips: keytips::KeyTips,
    pub(crate) shots: control::Shots,
    /// Chart selected on the sheet (id).
    pub selected_chart: Option<u32>,
    /// What the Format pane is editing: the chart area, an axis or one series.
    pub format_selection: chart_format::Selection,
    /// The last command F4 repeats, with the params it ran with (see [`repeats_on_f4`]).
    pub last_action: Option<(String, serde_json::Value)>,
    /// The system clipboard's text when Cella last copied without publishing to it (a
    /// control-channel or MCP `edit.copy`/`edit.cut`). While the system clipboard still holds this
    /// text, Cella's copy is the newer one and Paste uses it.
    clipboard_text_at_copy: Option<String>,
    /// The system clipboard's text right after Cella's last cut (the published text, or the
    /// text noted for an unpublished cut); `None` after a copy, or once the clipboard is seen
    /// holding other text. Once the cut has been pasted, Paste leaves this text alone.
    cut_text: Option<String>,
    /// A run of Tabs: (doc uid, sheet, column it started in, cell the last Tab landed on).
    /// Enter on that cell goes to the next row in the starting column, as in Excel (#911).
    tab_run: Option<(u64, usize, u32, CellRef)>,
    pub started: f64,
    /// Every unsaved workbook has been answered for quitting (or `app.quit` asked): the next
    /// window close goes through.
    pub allow_close: bool,
    /// The interface state of every window other than the one the per-window fields hold (see
    /// [`window_ui`]).
    parked: HashMap<WindowId, WindowUi>,
    /// The window whose interface state the per-window fields hold: the draft, the dialog and the
    /// Backstage view in them are that window's.
    ui_window: Option<WindowId>,
    /// The window the app's own viewport shows. Bound to a visible window on the first frame and
    /// when that one is hidden or closed; the control channel's `ui.screenshot` and pointer
    /// methods are that viewport, so this is what they see.
    pub window_root: Option<WindowId>,
    /// The window whose content the current pass paints, so scroll positions and geometry belong
    /// to the window being drawn (the app's own one after a frame ends).
    painted_window: Option<WindowId>,
    /// The window a frame has to end on, when something during its passes named one: a command
    /// that switched windows (Switch Windows, New Window, Unhide, a close) or the window the
    /// operating system reports as focused.
    window_requested: Option<WindowId>,
    /// The window the app last moved the OS focus to, so a window switch made by a command moves
    /// it once instead of every frame.
    window_focused: Option<WindowId>,
    /// Extra windows whose close button has already been answered: the operating system keeps
    /// reporting the request until the window goes, and answering it twice would ask twice.
    window_close_handled: std::collections::HashSet<WindowId>,
    /// Whether the frame the title bar assumes has been asked for (see [`chrome`]): asked once.
    frame_asked: bool,
    /// Whether CELLA_FONT_DEBUG has been served for this font set.
    fonts_dump_written: bool,
    /// When the current run of passes began in which every one asked for another repaint while no
    /// input arrived (in ms, `now_ms`), and how many passes it has run: "the window keeps flashing"
    /// is that shape, and a burst is logged once with its numbers so the next report has evidence.
    storm_started: Option<f64>,
    storm_frames: u32,
}

/// Which display backend winit actually selected, as far as the app can tell
/// from the real display handle. `Other` means "unknown": fall back to env.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DisplayBackend {
    X11,
    Wayland,
    Other,
}

/// Map an actual display backend to the X11 IME-spot decision: `Some` when the
/// backend is known (X11 shifts the spot, Wayland must not), `None` to fall
/// back to the environment rule.
pub fn x11_ime_spot_for_backend(backend: DisplayBackend) -> Option<bool> {
    match backend {
        DisplayBackend::X11 => Some(true),
        DisplayBackend::Wayland => Some(false),
        DisplayBackend::Other => None,
    }
}

/// Environment fallback mirroring winit's Linux backend choice: Wayland when
/// WAYLAND_DISPLAY or WAYLAND_SOCKET is set, else X11 when DISPLAY is set.
/// Empty strings count as unset (winit filters them out).
pub fn x11_ime_spot_from_env(
    display: Option<&std::ffi::OsStr>,
    wayland_display: Option<&std::ffi::OsStr>,
    wayland_socket: Option<&std::ffi::OsStr>,
) -> bool {
    fn nonempty(value: Option<&std::ffi::OsStr>) -> bool {
        value.map(|v| !v.is_empty()).unwrap_or(false)
    }
    nonempty(display) && !nonempty(wayland_display) && !nonempty(wayland_socket)
}

#[cfg(target_os = "linux")]
fn detect_x11_ime_spot() -> bool {
    x11_ime_spot_from_env(
        std::env::var_os("DISPLAY").as_deref(),
        std::env::var_os("WAYLAND_DISPLAY").as_deref(),
        std::env::var_os("WAYLAND_SOCKET").as_deref(),
    )
}

#[cfg(not(target_os = "linux"))]
fn detect_x11_ime_spot() -> bool {
    false
}

/// Map an actual display backend to the Wayland-IME decision (the cursor-rect IME
/// behaviour: on Wayland the opening composition must be routed by the grid, see
/// `grid::keyboard`). Only an actual Wayland backend counts — macOS/Windows/Web
/// are not Wayland and must never take that path by negation of the X11 flag.
pub fn wayland_ime_for_backend(backend: DisplayBackend) -> Option<bool> {
    match backend {
        DisplayBackend::Wayland => Some(true),
        DisplayBackend::X11 => Some(false),
        DisplayBackend::Other => None,
    }
}

/// Environment fallback for the Wayland decision, mirroring winit: Wayland when
/// WAYLAND_DISPLAY or WAYLAND_SOCKET is set (non-empty). Empty strings count as unset.
pub fn wayland_ime_from_env(wayland_display: Option<&std::ffi::OsStr>, wayland_socket: Option<&std::ffi::OsStr>) -> bool {
    fn nonempty(value: Option<&std::ffi::OsStr>) -> bool {
        value.map(|v| !v.is_empty()).unwrap_or(false)
    }
    nonempty(wayland_display) || nonempty(wayland_socket)
}

#[cfg(target_os = "linux")]
fn detect_wayland_ime() -> bool {
    wayland_ime_from_env(std::env::var_os("WAYLAND_DISPLAY").as_deref(), std::env::var_os("WAYLAND_SOCKET").as_deref())
}

#[cfg(not(target_os = "linux"))]
fn detect_wayland_ime() -> bool {
    false
}

impl SheetApp {
    pub fn new(session: Session, services: Services) -> SheetApp {
        SheetApp {
            session,
            ui: UiState::default(),
            chrome: Chrome::default(),
            views: HashMap::new(),
            editor: None,
            x11_ime_spot: detect_x11_ime_spot(),
            wayland_ime: detect_wayland_ime(),
            text_box_editor: None,
            dialog: None,
            sql_auto: None,
            sql_task: None,
            sql_retired: Vec::new(),
            sql_view: None,
            sql_request_seq: 0,
            backstage: None,
            message: None,
            toast: None,
            notice: None,
            busy: None,
            flash_note: None,
            text_ppp: f32::NAN,
            text_soft: false,
            text_weight: f32::NAN,
            pending_slow: None,
            save_task: None,
            open_task: None,
            slow_commands: seeded_slow_commands(),
            services,
            printing: Default::default(),
            print_feedback_seen: None,
            synthetic: Default::default(),
            control_rx: None,
            control_port: None,
            grid: grid::GridState {
                last_border: "bottom".into(),
                last_fill: "#FFFF00".into(),
                last_font_color: "#C00000".into(),
                ..Default::default()
            },
            focus_crosshair: false,
            perf: Perf::default(),
            text: std::sync::Arc::new(text::GridText::new()),
            lcd: lcd::LcdText::new(),
            fonts_ready: false,
            fonts_set: false,
            fonts_bound: Vec::new(),
            fonts_seen: (0, 0),
            fonts_rebind: false,
            fonts_han: None,
            effective_dark: false,
            desktop_theme: desktop_theme::DesktopTheme::default(),
            desktop_dark: None,
            name_box: None,
            keytips: keytips::KeyTips::default(),
            shots: control::Shots::default(),
            selected_chart: None,
            format_selection: chart_format::Selection::Chart,
            last_action: None,
            clipboard_text_at_copy: None,
            cut_text: None,
            tab_run: None,
            started: now_ms(),
            allow_close: false,
            parked: HashMap::new(),
            ui_window: None,
            window_root: None,
            painted_window: None,
            window_requested: None,
            window_focused: None,
            window_close_handled: std::collections::HashSet::new(),
            frame_asked: false,
            fonts_dump_written: false,
            storm_started: None,
            storm_frames: 0,
        }
    }

    /// One-time context setup: start cataloging the machine's fonts, then install the fonts and
    /// visuals. Workbook-specific fonts are bound later, once the scan is done (see [`logic`]).
    ///
    /// [`logic`]: SheetApp::logic
    pub fn setup_context(ctx: &egui::Context, dark: bool) {
        // The catalog of installed fonts is what makes a workbook's own face (宋体, 仿宋…) render
        // with its real bold and italic. Reading the machine's font folders is the host's decision,
        // not a library one: the desktop app calls this (see apps/cella) and so does the
        // snapshot example; a headless test keeps its own font state untouched.
        fonts::start_scan();
        Self::setup_context_for_language(ctx, dark, i18n::Language::En);
    }

    /// Sets up fonts and visuals for a specific persisted interface language.
    pub fn setup_context_for_language(ctx: &egui::Context, dark: bool, language: i18n::Language) {
        ctx.set_fonts(theme::font_definitions_for_language(language));
        theme::apply(ctx, dark);
    }

    /// The font names the active workbook uses: every style's font plus the theme's heading/body
    /// fonts. These are the families [`fonts`] binds an installed file for.
    pub fn used_fonts(&self) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        if let Some(d) = self.session.active() {
            names.extend(d.wb.styles.iter().map(|(_, s)| s.font.name.clone()));
            names.push(d.wb.theme.major_font.clone());
            names.push(d.wb.theme.minor_font.clone());
            names.extend(self.ea_fonts());
            // Text boxes and shapes name their own typefaces.
            names.extend(d.wb.sheets.iter().flat_map(|sh| sh.shapes.iter().filter_map(|s| s.format.font.clone())));
        }
        names
    }

    /// The workbook theme's East Asian typeface (`script="Hans"` → 宋体 in a Chinese Excel file):
    /// Excel draws the Chinese in a Calibri cell with it, and so does Cella (see
    /// [`theme::font_definitions_with`]).
    pub fn ea_fonts(&self) -> Vec<String> {
        let Some(d) = self.session.active() else { return Vec::new() };
        d.wb.theme.body_ea_font(self.ui.language.east_asian_script()).map(|f| vec![f.to_string()]).unwrap_or_default()
    }

    /// Runs an engine command (or a UI command) and handles UI requests it makes.
    pub fn run(&mut self, id: &str, params: Json) -> Result<Json, String> {
        let started = now_ms();
        let r = self.run_command(id, params.clone());
        // F4 repeats the last command a person would want repeated: a formatting or edit action,
        // not a selection move, a view change or an undo. Stored with the params it ran with.
        if r.is_ok() && repeats_on_f4(id) {
            self.last_action = Some((id.to_string(), params));
        }
        self.record_command_time(id, now_ms() - started);
        // An undo, a redo or a paste moved the selection to what it touched (the engine restores it
        // for undo and redo, the paste sets it): flash that range and make sure the view is on it,
        // so a change somewhere in a million rows is seen rather than hunted for.
        if r.is_ok()
            && matches!(id, "edit.undo" | "edit.redo" | "edit.paste")
            && let Some(range) = self.session.active().map(|d| d.selection.current())
        {
            self.grid.flash = Some(grid::Flash { range, at: now_ms() });
            self.grid.ensure_visible = true;
            let verb = cella_engine::find_command(id).map(|c| c.label).unwrap_or("Edit");
            self.flash_note = Some((format!("{} {}", self.ui.language.tr(verb), range.a1()), now_ms()));
        }
        // This copy leaves the system clipboard alone: note what it holds, so Paste can tell
        // that Cella's copy is newer while that text is still there.
        if matches!(id, "edit.copy" | "edit.cut") && r.is_ok() {
            self.clipboard_text_at_copy = self.system_clipboard_text();
            self.cut_text = if id == "edit.cut" { self.clipboard_text_at_copy.clone() } else { None };
        }
        r
    }

    fn run_command(&mut self, id: &str, params: Json) -> Result<Json, String> {
        if matches!(id, "file.save" | "file.saveAs" | "file.saveBytes") {
            self.store_view_state();
        }
        if id.starts_with("file.")
            || matches!(
                id,
                "window.activate"
                    | "sheet.activate"
                    | "sheet.next"
                    | "sheet.previous"
                    | "sheet.move"
                    | "sheet.hide"
                    | "sheet.unhide"
                    | "view.newWindow"
                    | "view.hideWindow"
                    | "view.unhideWindow"
                    | "view.closeWindow"
                    | "home.insertSheet"
                    | "home.deleteSheet"
                    | "edit.undo"
                    | "edit.redo"
                    | "object.delete"
                    | "object.move"
            )
        {
            self.commit_text_box_edit()?;
        }
        if let Some(r) = self.run_ui_command(id, &params) {
            // A UI command can make another window current too (View ▸ New Window).
            self.follow_active_window();
            return r;
        }
        // A new chart's placeholder title is interface text, not data: Excel and WPS write it in
        // the window's language, so the interface supplies it and a programmatic caller (which
        // sends none) still gets the engine's English default.
        let params = if id == "insert.chart" && params.get("placeholderTitle").is_none() {
            let mut p = params;
            if let Some(obj) = p.as_object_mut() {
                obj.insert("placeholderTitle".into(), json!(self.ui.language.tr("Chart Title")));
            }
            p
        } else {
            params
        };
        // A sort clicked in the interface asks before sorting only part of the surrounding
        // data (the engine queues the Sort Warning and sorts nothing yet). The ask is
        // opt-in by this one parameter: programmatic callers never carry it (the control
        // channel forces it off, MCP/CLI go straight to the engine), an explicit `range`
        // already answers the question (the filter menu, the warning's own re-run), and a
        // caller that set the flag either way keeps its setting.
        let params = if matches!(id, "data.sortAscending" | "data.sortDescending" | "data.sort")
            && params.is_object()
            && params.get("range").is_none()
            && params.get("warnPartial").is_none()
        {
            let mut p = params;
            if let Some(obj) = p.as_object_mut() {
                obj.insert("warnPartial".into(), json!(true));
            }
            p
        } else {
            params
        };
        let r = self.session.run(id, params);
        // The interface state belongs to the window the command left current: Switch Windows,
        // New Window, Unhide and Close hand it over to the next window's parked state.
        self.follow_active_window();
        self.after_engine();
        // The new chart is selected, as after inserting any object, so Delete removes it, not its data.
        if id == "insert.chart"
            && let Ok(r) = &r
            && let Some(chart) = r.get("chart").and_then(Json::as_u64).and_then(|id| u32::try_from(id).ok())
        {
            self.selected_chart = Some(chart);
        }
        if id == "file.exportPdf"
            && let Ok(r) = &r
        {
            self.deliver_pdf(r);
        }
        r
    }

    /// Copy or cut the selected cells to the system clipboard. Engine-only commands keep
    /// their existing internal clipboard behavior and do not write to the host clipboard.
    pub fn copy_to_clipboard(&mut self, ctx: &egui::Context, command: &str) {
        // Only ask the engine for HTML when the host can publish it.
        let result = match self.run_command(command, json!({"html": self.services.copy_html.is_some()})) {
            Ok(result) => result,
            Err(e) => return self.alert(e),
        };
        let Some(text) = result.get("text").and_then(Json::as_str) else { return };
        // The system clipboard gets this copy, so its text decides what Paste pastes.
        self.clipboard_text_at_copy = None;
        self.cut_text = (command == "edit.cut").then(|| text.replace("\r\n", "\n"));
        if let Some(html) = result.get("html").and_then(Json::as_str)
            && let Some(copy_html) = &mut self.services.copy_html
        {
            match copy_html(html, text) {
                Ok(()) => return,
                Err(error) => log::warn!("HTML clipboard unavailable; copying plain text: {error}"),
            }
        }
        ctx.copy_text(text.to_string());
    }

    /// Paste text that came from the system clipboard (Cmd/Ctrl+V, or the ribbon and menu Paste),
    /// with the clipboard's HTML flavour when the host can read it.
    ///
    /// Excel pastes a cut once: after Cella's cut has been pasted, the system clipboard text
    /// that came with it is not pasted again over the moved block; Cella's own (empty)
    /// clipboard is pasted instead, which reports "Nothing to paste.". Other text means the
    /// clipboard has moved on, so the cut's text is forgotten and pastes normally later.
    pub fn paste_external(&mut self, text: String) {
        if Self::same_clipboard_text(Some(&text), self.cut_text.as_deref()) {
            if self.session.clipboard.is_none() {
                return self.run_or_alert("edit.paste", json!({}));
            }
        } else {
            self.cut_text = None;
        }
        let html = self.services.paste_html.as_mut().and_then(|read| read());
        let params = match html {
            Some(html) => json!({"text": text, "html": html}),
            None => json!({"text": text}),
        };
        self.run_or_alert("edit.paste", params);
    }

    /// Ribbon and menu Paste: paste the text on the system clipboard, as Cmd/Ctrl+V does. With no
    /// text there, no host clipboard (web), or the text that was there when Cella last copied
    /// without publishing, Cella's own clipboard is pasted.
    pub fn paste_from_clipboard(&mut self) {
        match self.system_clipboard_text() {
            Some(text) if self.session.clipboard.is_none() || self.clipboard_text_at_copy.as_ref() != Some(&text) => self.paste_external(text),
            _ => self.run_or_alert("edit.paste", json!({})),
        }
    }

    /// The system clipboard's plain text, with the line endings of egui's `Event::Paste` text.
    /// `None` when it holds no text or the host can't read it.
    fn system_clipboard_text(&mut self) -> Option<String> {
        self.services.paste_text.as_mut().and_then(|read| read()).filter(|t| !t.is_empty()).map(|t| t.replace("\r\n", "\n"))
    }

    /// Whether two clipboard texts are the same copy: trailing line breaks don't count, as in the
    /// engine's `edit.paste`, and CRLF matches LF (egui's `Event::Paste` text may keep the host's).
    fn same_clipboard_text(a: Option<&str>, b: Option<&str>) -> bool {
        fn chars(t: &str) -> impl Iterator<Item = char> + '_ {
            t.trim_end_matches(['\r', '\n']).chars().filter(|c| *c != '\r')
        }
        match (a, b) {
            (Some(a), Some(b)) => chars(a).eq(chars(b)),
            _ => false,
        }
    }

    /// Web: `file.exportPdf` without a path returns the PDF as base64; hand it to the browser as a download.
    fn deliver_pdf(&self, result: &Json) {
        if result.get("path").is_some() {
            return;
        }
        if let Some(dl) = &self.services.download
            && let Some(b) = result.get("base64").and_then(Json::as_str).and_then(cella_engine::io::base64_decode)
        {
            let title = self.session.active().map(|d| d.display_title()).unwrap_or_else(|| "Book1".into());
            dl(&std::path::Path::new(&title).with_extension("pdf").to_string_lossy(), &b);
        }
    }

    /// Runs a command and shows its error in a message box (for menu/ribbon clicks).
    /// Follow the desktop's light/dark choice while the app runs (Linux; the desktop app calls
    /// this once — tests and embedders don't start the watcher thread).
    pub fn watch_desktop_theme(&mut self) {
        self.desktop_theme = desktop_theme::DesktopTheme::start();
    }

    /// The current selection as one range reference (A1:B2, Sheet2!A1:B2, D1:D4): what a dialog
    /// field shows while the sheet is picking a range for it.
    pub fn selection_text(&self) -> String {
        let Some(d) = self.session.active() else { return String::new() };
        let active_sheet = d.wb.active_sheet;
        let mut parts: Vec<String> = Vec::new();
        let ranges: Vec<cella_engine::core::RangeRef> =
            if d.selection.ranges.is_empty() { vec![cella_engine::core::RangeRef::cell(d.selection.active)] } else { d.selection.ranges.clone() };
        for r in ranges {
            let text = if r.is_single() { r.start.a1() } else { format!("{}:{}", r.start.a1(), r.end.a1()) };
            // The range is on the active sheet, so it needs no sheet prefix.
            let _ = &active_sheet;
            parts.push(text);
        }
        parts.join(", ")
    }

    pub fn run_or_alert(&mut self, id: &str, params: Json) {
        // A menu/shortcut opens the settings first; the Print page's button submits explicitly.
        if id == "file.print" {
            if self.services.print_native.is_some() {
                self.open_backstage(backstage::Page::Print);
                return;
            }
            return self.print_now(params);
        }
        // Menu-style Export as PDF with no file named: ask where to save, like Save As does.
        // Programmatic callers use `run` and keep getting the PDF bytes back.
        if id == "file.exportPdf" && self.services.pick_save.is_some() && params.get("path").and_then(Json::as_str).is_none_or(str::is_empty) {
            return self.export_pdf_with_picker(params);
        }
        // The ribbon Charts button (which passes a tab, and no chart type) asks which
        // chart to insert; keytips and programmatic callers keep running the command.
        if id == "insert.chart" && params.get("type").is_none() && params.get("tab").is_some() {
            let tab = params.get("tab").cloned().unwrap_or_else(|| json!("All Charts"));
            return self.open_dialog("insertChart", json!({"tab": tab}));
        }
        // Move Chart with no sheet named (ribbon path, command search) asks where the chart goes;
        // programmatic callers of `run` still move it straight onto the sheet they named.
        if id == "chart.move" && params.get("sheet").and_then(Json::as_str).is_none_or(str::is_empty) {
            return self.open_dialog("moveChart", json!({}));
        }
        // Remove Duplicates from a menu, ribbon button or keytip opens its dialog first,
        // where checking is the main action and removal needs its own confirm — a menu
        // click must never delete rows on the spot. Programmatic `run` callers keep the
        // command's own contract.
        if id == "data.removeDuplicates" {
            return self.open_dialog("removeDuplicates", params);
        }
        // A save or an open that will hold the frame — measured slow last time, a workbook big
        // enough that it cannot be quick, or a file whose size says the read will take a while —
        // is announced with a card over the sheet before it runs, and confirmed with a toast when
        // it is done. The card is painted by *this* frame and the command runs at the top of the
        // next one (`logic` drains the queue), so the window says "saving" while it is saving
        // instead of looking dead.
        let saving = matches!(id, "file.save" | "file.saveAs") && self.pending_slow.is_none() && self.busy.is_none() && self.save_task.is_none();
        if saving && (self.command_is_slow(id) || self.save_is_likely_slow()) {
            // The workbook is serialised and written on a worker thread: the card over the sheet
            // keeps sweeping and counting while the bytes are made, which a save on this thread
            // could never do. A plan with no path means Save As still has to ask where.
            match cella_engine::cmd::file::plan_save(&self.session, &params) {
                Ok(Some(mut plan)) => {
                    // The writer counts its rows off this, so the card fills a track instead of
                    // sweeping one.
                    let progress = std::sync::Arc::new(cella_engine::progress::Progress::new());
                    plan.progress = Some(progress.clone());
                    let (tx, rx) = std::sync::mpsc::channel();
                    let worker = plan.clone();
                    std::thread::spawn(move || {
                        let _ = tx.send(worker.write().map_err(|e| e.to_string()));
                    });
                    let name = self.save_target_name(&params);
                    let detail = self.save_detail();
                    self.busy = Some(Busy {
                        label: self.ui.language.tr("Saving").to_string(),
                        fraction: progress.fraction(),
                        started: now_ms(),
                        detail: format!("{name} · {detail}"),
                        modal: true,
                    });
                    self.save_task = Some(SaveTask { rx, plan, started: now_ms() });
                    return;
                }
                Ok(None) => {}
                Err(e) => {
                    self.alert(e.to_string());
                    return;
                }
            }
        }
        // A command that took over 100 ms last time gets its indicator on screen *before* it
        // blocks again: this frame ends with the status bar saying what is about to happen, and
        // the next one runs it (`logic` drains the queue).
        if self.command_is_slow(id) && self.pending_slow.is_none() && self.busy.is_none() {
            let label = self.busy_label(id);
            self.busy = Some(Busy { label, fraction: None, started: now_ms(), detail: String::new(), modal: false });
            self.pending_slow = Some((id.to_string(), params));
            return;
        }
        if matches!(id, "data.sqlRefresh" | "data.refreshAll") {
            let lang = self.ui.language;
            let refresh_all = id == "data.refreshAll";
            let outcome = self.run(id, params);
            crate::sql_feedback::apply_refresh_outcome(self, lang, outcome, refresh_all);
            return;
        }
        if let Err(e) = self.run(id, params) {
            self.alert(e);
        }
    }

    /// "Saved book.xlsx · 0.7 MB · 0.4 s": the sentence that answers "did it actually save".
    fn saved_toast(&self, name: &str, bytes: u64, ms: f64) -> String {
        let lang = self.ui.language;
        let template = if bytes > 0 { lang.tr("Saved {name} · {size} MB · {sec} s") } else { lang.tr("Saved {name} · {sec} s") };
        template
            .replace("{name}", name)
            .replace("{size}", &format!("{:.1}", bytes as f64 / (1024.0 * 1024.0)))
            .replace("{sec}", &format!("{:.1}", ms / 1000.0))
    }

    /// "Opened big.xlsx · 12 sheets · 2.1 s".
    fn opened_toast(&self, path: &str, sheets: u64, ms: f64) -> String {
        let lang = self.ui.language;
        let name = std::path::Path::new(path).file_name().and_then(|n| n.to_str()).unwrap_or(path);
        let template = lang.tr("Opened {name} · {sheets} sheets · {sec} s");
        template.replace("{name}", name).replace("{sheets}", &crate::widgets::grouped(sheets)).replace("{sec}", &format!("{:.1}", ms / 1000.0))
    }

    /// What the status bar says while the frame is held. A recalculation is the one command whose
    /// size is known before it runs — the last pass counted the cells it evaluated — and the bar
    /// cannot move while that pass blocks, so the count is the whole message (`docs/motion.md`, M6).
    fn busy_label(&self, id: &str) -> String {
        if let Some(cells) = self.recalc_size(id) {
            let template = self.ui.language.tr("Recalculating {} cells");
            return format!("{}…", template.replacen("{}", &crate::widgets::grouped(u64::try_from(cells).unwrap_or(u64::MAX)), 1));
        }
        let label = cella_engine::find_command(id).map(|c| c.label).unwrap_or(id);
        format!("{}…", self.ui.language.tr(label))
    }

    /// How many cells the last recalculation evaluated, when this command is one and the number is
    /// big enough to be worth saying: below the threshold the pass is a frame, and a count there
    /// is noise. The number is last time's, which is the honest one available before the run.
    fn recalc_size(&self, id: &str) -> Option<usize> {
        const WORTH_SAYING: usize = 10_000;
        if !matches!(id, "formulas.calculateNow" | "formulas.calculateSheet") {
            return None;
        }
        let cells = self.session.active()?.calc.last_recalc_cells;
        (cells >= WORTH_SAYING).then_some(cells)
    }

    /// How long a command took stays known for the ones that ran long enough to matter, so the
    /// next run can show [`busy`](Self::busy) before it blocks. Anything fast is forgotten again.
    pub fn record_command_time(&mut self, id: &str, ms: f64) {
        if ms >= SLOW_COMMAND_MS {
            if self.slow_commands.len() >= 64 {
                self.slow_commands.clear();
            }
            self.slow_commands.insert(id.to_string(), ms);
        } else {
            self.slow_commands.remove(id);
        }
    }

    /// Whether saving this workbook is likely to block: the stored cells say how much there is to
    /// write, which is what a workbook with a million rows looks like. Cheap — each sheet keeps a
    /// count.
    pub fn save_is_likely_slow(&self) -> bool {
        const BIG_ENOUGH_TO_BLOCK: u64 = 150_000;
        // An existing file that is already megabytes means megabytes to write back, whatever the
        // cell count says (a sheet of long strings is small in cells and big on disk).
        const FILE_BIG_ENOUGH: u64 = 4 * 1024 * 1024;
        let Some(d) = self.session.active() else { return false };
        let cells: u64 = d.wb.sheets.iter().map(|s| s.cells.len() as u64).sum();
        if cells > BIG_ENOUGH_TO_BLOCK {
            return true;
        }
        d.path.as_deref().and_then(|p| std::fs::metadata(p).ok()).is_some_and(|m| m.len() > FILE_BIG_ENOUGH)
    }

    /// The file a save is about to write, as a name: the path it was given, the document's own
    /// file, or the title it would save under.
    fn save_target_name(&self, params: &Json) -> String {
        let path = params
            .get("path")
            .and_then(Json::as_str)
            .filter(|p| !p.is_empty())
            .map(str::to_string)
            .or_else(|| self.session.active().and_then(|d| d.path.clone()));
        match path {
            Some(p) => std::path::Path::new(&p).file_name().and_then(|n| n.to_str()).unwrap_or(&p).to_string(),
            None => self.session.active().map(|d| d.display_title()).unwrap_or_default(),
        }
    }

    /// What the save card says under the file name: the bytes it is about to write, or the cells it
    /// has to serialise.
    fn save_detail(&self) -> String {
        let cells: u64 = self.session.active().map(|d| d.wb.sheets.iter().map(|s| s.cells.len() as u64).sum()).unwrap_or(0);
        let template = self.ui.language.tr("{} cells");
        template.replacen("{}", &crate::widgets::grouped(cells), 1)
    }

    /// Whether the last run of `id` took long enough to be worth an indicator.
    pub fn command_is_slow(&self, id: &str) -> bool {
        self.slow_commands.get(id).is_some_and(|ms| *ms >= SLOW_COMMAND_MS)
    }

    /// Asks for a `.pdf` path with the save picker, then re-runs `file.exportPdf` with it. Other
    /// params (range, sheets, fitToPage) are kept. A cancelled picker does nothing.
    fn export_pdf_with_picker(&mut self, mut params: Json) {
        if !self.commit_edit(0, 0, false, false) {
            return;
        }
        let title = self.session.active().map(|d| d.display_title()).unwrap_or_else(|| "Book1".into());
        let stem = std::path::Path::new(&title).file_stem().and_then(|s| s.to_str()).unwrap_or("Book1").to_string();
        let Some(pick) = &self.services.pick_save else { return };
        let Some(path) = pick(&format!("{stem}.pdf")) else { return };
        // The picker may suggest a workbook extension; the export writes a PDF.
        let path = std::path::Path::new(&path).with_extension("pdf").to_string_lossy().into_owned();
        match &mut params {
            Json::Object(map) => {
                map.insert("path".into(), Json::String(path));
            }
            other => *other = json!({"path": path}),
        }
        if let Err(e) = self.run("file.exportPdf", params) {
            self.alert(e);
        }
    }

    /// Shows a command error: a toast for an unavailable command, else a message box.
    fn alert(&mut self, e: String) {
        if e.contains("is not available right now") {
            self.toast = Some((e, now_ms()));
        } else {
            self.message = Some(("Cella".into(), clean_error(&e)));
        }
    }

    /// Builds the selected sheets' print-ready PDF and hands it to the desktop worker or the
    /// browser. Rendering errors use the usual alert; asynchronous spooler errors stay visible
    /// on the Print page. The engine command still returns PDF bytes without submitting.
    pub fn print_now(&mut self, params: Json) {
        if let Err(error) = self.submit_print(params) {
            self.alert(error);
        }
    }

    fn submit_print(&mut self, params: Json) -> Result<Json, String> {
        if self.services.print_native.is_some() && !self.printing.ready() {
            return Err("Select an available printer in File > Print before submitting.".into());
        }
        let pdf = self.run("file.print", params)?;
        let encoded = pdf.get("base64").and_then(Json::as_str).ok_or("The print command did not produce a PDF.")?;
        let bytes = cella_engine::io::base64_decode(encoded).ok_or("Couldn't decode the generated PDF.")?;
        let len = bytes.len();
        if let Some(submit) = &self.services.print_native {
            self.printing.begin(submit(bytes, self.printing.settings.clone())).map_err(|_| "A print job is already being submitted.".to_owned())?;
            self.print_feedback_seen = None;
        } else if let Some(print) = &self.services.print {
            print(&bytes);
        } else {
            return Err("Printing is unavailable here; export a PDF instead.".into());
        }
        Ok(json!({"printing": true, "bytes": len, "pending": self.services.print_native.is_some()}))
    }

    /// UI-only commands (dialogs, view toggles that aren't saved in the file).
    fn run_ui_command(&mut self, id: &str, p: &Json) -> Option<Result<Json, String>> {
        let r = match id {
            "ui.printSettings" => printing::settings(&mut self.printing, p, self.services.printers.as_ref()),
            "ui.printSubmit" => self.submit_print(p.clone()),
            "ui.ribbonTab" => {
                self.ui.ribbon_tab = p.get("tab").and_then(Json::as_str).unwrap_or("Home").to_string();
                Ok(Json::Null)
            }
            "view.collapseRibbon" => {
                self.ui.ribbon_collapsed = !self.ui.ribbon_collapsed;
                Ok(Json::Null)
            }
            // The palette is published from `logic` each frame, so the switch takes effect on the
            // next one.
            "view.highContrast" => {
                self.ui.high_contrast = p.get("on").and_then(Json::as_bool).unwrap_or(!self.ui.high_contrast);
                Ok(json!({"on": self.ui.high_contrast}))
            }
            // G: highlight the active cell's visible row and column. A session-only view toggle:
            // no workbook, selection, undo or journal change; empty params flip, `on` sets.
            "view.focusCrosshair" => {
                self.focus_crosshair = p.get("on").and_then(Json::as_bool).unwrap_or(!self.focus_crosshair);
                Ok(json!({"on": self.focus_crosshair}))
            }
            "view.darkMode" => {
                let current = if self.ui.system_theme { self.effective_dark } else { self.ui.dark };
                self.ui.dark = p.get("on").and_then(Json::as_bool).unwrap_or(!current);
                self.ui.system_theme = false;
                Ok(json!({"on": self.ui.dark}))
            }
            "view.theme" => {
                match p.get("mode").and_then(Json::as_str) {
                    Some("system") => self.ui.system_theme = true,
                    Some(mode @ ("light" | "dark")) => {
                        self.ui.dark = mode == "dark";
                        self.ui.system_theme = false;
                    }
                    _ => return Some(Err("theme mode must be system, light, or dark".into())),
                }
                Ok(json!({"mode": self.ui.theme_mode()}))
            }
            "options.autoComplete" => {
                self.ui.autocomplete = p.get("on").and_then(Json::as_bool).unwrap_or(!self.ui.autocomplete);
                Ok(json!({"on": self.ui.autocomplete}))
            }
            // Smooth text rendering: the outlines, no hinting (`theme::apply_text_transfer`).
            "options.softText" => {
                self.ui.soft_text = p.get("on").and_then(Json::as_bool).unwrap_or(!self.ui.soft_text);
                Ok(json!({"on": self.ui.soft_text}))
            }
            // Reduced motion: keep the information, drop the movement.
            "options.reduceMotion" => {
                self.ui.reduce_motion = p.get("on").and_then(Json::as_bool).unwrap_or(!self.ui.reduce_motion);
                Ok(json!({"on": self.ui.reduce_motion}))
            }
            // How heavy a stroke reads at 100 %: 0 is the raw antialiased coverage, 100 the heaviest.
            "options.textWeight" => {
                let value = p.get("value").and_then(Json::as_f64).map(|v| (v as f32).clamp(0.0, 100.0)).unwrap_or(theme::TEXT_WEIGHT_DEFAULT);
                self.ui.text_weight = value;
                Ok(json!({"value": value}))
            }
            // The switch this replaced: on is weight 90, the 0.82 curve it used to apply.
            "options.boldText" => {
                let on = p.get("on").and_then(Json::as_bool).unwrap_or(self.ui.text_weight < 90.0);
                self.ui.text_weight = if on { 90.0 } else { theme::TEXT_WEIGHT_DEFAULT };
                Ok(json!({"on": on}))
            }
            // Subpixel cell text: three-phase coverage per channel instead of one grayscale alpha.
            "options.subpixelText" => {
                self.ui.subpixel_text = p.get("on").and_then(Json::as_bool).unwrap_or(!self.ui.subpixel_text);
                Ok(json!({"on": self.ui.subpixel_text}))
            }
            // How much colour a subpixel edge keeps, 0..=1. The atlas is rebuilt for it, so the
            // change is visible on the next frame.
            "options.subpixelStrength" => {
                let value = p.get("value").and_then(Json::as_f64).map(|v| v as f32).unwrap_or(lcd::DEFAULT_STRENGTH).clamp(0.0, 1.0);
                self.ui.lcd_strength = value;
                if lcd::set_strength(value) {
                    self.lcd.invalidate();
                }
                Ok(json!({"value": value}))
            }
            "view.interfaceScale" => {
                // `{"percent": 125}` or `{"percent": "auto"}`; out-of-range values are clamped.
                let percent = match p.get("percent") {
                    Some(Json::String(s)) if s.eq_ignore_ascii_case("auto") => Some(100),
                    Some(v) => v.as_f64().and_then(clamp_interface_scale),
                    None => None,
                };
                match percent {
                    Some(v) => {
                        self.ui.interface_scale = v;
                        Ok(json!({"percent": v}))
                    }
                    None => Err(format!("missing `percent` ({INTERFACE_SCALE_MIN}–{INTERFACE_SCALE_MAX}, or \"auto\")")),
                }
            }
            "app.language.set" => {
                // `{"language": "zh"}`; `code` is accepted as an alias.
                let code = p.get("language").or_else(|| p.get("code")).and_then(Json::as_str).unwrap_or("");
                match i18n::Language::parse(code) {
                    Some(l) => {
                        self.ui.language = l;
                        Ok(json!({"language": l}))
                    }
                    None => Err(format!("unknown language {code:?} (use one of {})", i18n::Language::code_list(", "))),
                }
            }
            "app.language.english" => {
                self.ui.language = i18n::Language::En;
                Ok(json!({"language": i18n::Language::En}))
            }
            "ui.backstage" => {
                // `{"page": "info"}` opens File › Info; `{"page": "close"}` returns to the sheet.
                match p.get("page").and_then(Json::as_str).map(str::trim) {
                    Some("close" | "none" | "") => self.backstage = None,
                    Some(id) => match backstage::Page::parse(id) {
                        Some(page) => self.open_backstage(page),
                        None => {
                            return Some(Err(format!(
                                "unknown File page {id:?} (use home, new, open, info, saveAs, print, export, options or close)"
                            )));
                        }
                    },
                    None => self.open_backstage(backstage::Page::Home),
                }
                Ok(json!({"page": self.backstage.as_ref().map(|b| b.page.id())}))
            }
            "ui.dialog" => {
                let name = p.get("name").and_then(Json::as_str).unwrap_or("");
                self.open_dialog(name, p.clone());
                Ok(json!({"dialog": self.dialog.as_ref().map(|d| d.name())}))
            }
            "view.newWindow" => {
                // The browser build has one window — the page — so it says so rather than
                self.session.run(id, p.clone()).map_err(|e| e.to_string())
            }
            "ui.message.dismiss" => {
                self.message = None;
                Ok(Json::Null)
            }
            "ui.notice" => Ok(match &self.notice {
                Some(n) => json!({
                    "text": n.text,
                    "kind": match n.kind { NoticeKind::Warning => "warning", NoticeKind::Info => "info" },
                    "action": n.action,
                }),
                None => Json::Null,
            }),
            "ui.notice.dismiss" => {
                self.notice = None;
                Ok(Json::Null)
            }
            _ => return None,
        };
        Some(r)
    }

    /// Picks up requests commands made (dialogs, edit mode…).
    pub fn after_engine(&mut self) {
        for req in self.session.take_ui_requests() {
            match req {
                UiRequest::Dialog(name, params) => self.open_dialog(&name, params),
                UiRequest::Message(m) => self.message = Some(("Cella".into(), m)),
                UiRequest::EditCell(text) => {
                    let text = text.map(|text| {
                        self.session
                            .active()
                            .map(|d| formula_locale::display_template(&text, self.ui.language.formula_locale(), &d.wb, d.wb.active_sheet))
                            .unwrap_or(text)
                    });
                    self.begin_edit(text, false);
                }
                UiRequest::InsertName(name) => match self.editor.as_mut() {
                    // Into the cell being edited, at the caret.
                    Some(ed) => {
                        let at = ed.caret.min(ed.text.chars().count());
                        let byte = ed.text.char_indices().nth(at).map_or(ed.text.len(), |(i, _)| i);
                        ed.text.insert_str(byte, &name);
                        ed.caret = at.saturating_add(name.chars().count());
                        ed.sync_caret = true;
                        // A name inserted after a point-mode reference replaces nothing.
                        ed.point = None;
                    }
                    None => self.begin_edit(Some(format!("={name}")), false),
                },
                UiRequest::OpenUrl(u) => {
                    if let Some(f) = &self.services.open_url {
                        f(&u);
                    }
                }
            }
        }
    }

    /// Whether the active sheet of the active document is protected (drives the Protect/Unprotect
    /// Sheet labels and actions).
    pub fn active_sheet_protected(&self) -> bool {
        self.session.active().and_then(|d| d.wb.active().map(|s| s.is_protected())).unwrap_or(false)
    }

    pub fn open_dialog(&mut self, name: &str, params: Json) {
        if let Err(e) = self.commit_text_box_edit() {
            self.message = Some(("Text Box".into(), clean_error(&e)));
            return;
        }
        // Every Protect Sheet entry point (ribbon menus, keytips, tab menu) becomes Unprotect Sheet
        // on a protected sheet. A sheet without a password is unprotected straight away.
        let name = if name == "protectSheet" && self.active_sheet_protected() { "unprotectSheet" } else { name };
        if name == "unprotectSheet"
            && self
                .session
                .active()
                .and_then(|d| d.wb.active())
                .and_then(|s| s.protection.as_ref())
                .is_some_and(|p| p.password.is_none() && p.legacy_password_hash.is_none())
        {
            self.run_or_alert("review.unprotectSheet", json!({}));
            return;
        }
        match name {
            "open" => {
                if let Some(start) = &self.services.open_async {
                    start();
                } else if let Some(pick) = &self.services.pick_open {
                    // The dialog runs a system message loop inside this pass, so it is bracketed in
                    // the log like the read it leads to (#73).
                    let started = now_ms();
                    log::info!("file dialog: up");
                    let picked = pick();
                    log::info!("file dialog: {} after {:.0} ms", if picked.is_some() { "a path" } else { "cancelled" }, now_ms() - started);
                    if let Some(path) = picked {
                        self.open_path(&path);
                    }
                }
            }
            "saveAs" => {
                let suggested = self.session.active().map(|d| d.display_title()).unwrap_or_else(|| "Book1".into());
                if let Some(pick) = &self.services.pick_save {
                    if let Some(path) = pick(&suggested) {
                        let path = if std::path::Path::new(&path).extension().is_none() { format!("{path}.xlsx") } else { path };
                        self.run_or_alert("file.save", json!({"path": path}));
                    }
                } else if self.services.download.is_some()
                    && let Ok(r) = self.run("file.saveBytes", json!({"format": "xlsx"}))
                    && let Some(dl) = &self.services.download
                    && let Some(b) = r.get("base64").and_then(Json::as_str).and_then(cella_engine::io::base64_decode)
                {
                    let name = r.get("name").and_then(Json::as_str).unwrap_or("Book.xlsx").to_string();
                    dl(&name, &b);
                }
            }
            // The chart template commands ask for a file; the system picker supplies it.
            "saveChartTemplate" => {
                let suggested = "Chart Template".to_string();
                if let Some(pick) = &self.services.pick_save
                    && let Some(path) = pick(&suggested)
                {
                    let path = if std::path::Path::new(&path).extension().is_none() { format!("{path}.crtx") } else { path };
                    self.run_or_alert("chart.saveTemplate", json!({"path": path}));
                }
            }
            "openChartTemplate" => {
                if let Some(pick) = &self.services.pick_open
                    && let Some(path) = pick()
                {
                    self.run_or_alert("chart.applyTemplate", json!({"path": path}));
                }
            }
            // File › Options (`file.options`) and the File tab itself open the Backstage view.
            "options" => self.open_backstage(backstage::Page::Options),
            "backstage" => {
                let page = params.get("page").and_then(Json::as_str).and_then(backstage::Page::parse).unwrap_or(backstage::Page::Home);
                self.open_backstage(page);
            }
            // Custom Sort from a menu goes through the engine first, without a range: on
            // only part of the surrounding data it queues the Sort Warning, else the Sort
            // dialog on the region. The engine's own dialog request always carries the
            // chosen `range`, so it lands in the arm below and cannot loop back here.
            "sort" if params.get("range").is_none() => {
                let mut p = params;
                if let Some(obj) = p.as_object_mut() {
                    obj.entry("warnPartial".to_string()).or_insert_with(|| json!(true));
                }
                self.run_or_alert("data.sort", p);
            }
            other => self.dialog = dialogs::Dialog::open(self, other, params),
        }
    }

    /// Opens the File tab's Backstage view on `page`, committing a cell still being edited first
    /// (File actions work on the whole workbook). A draft that can't be committed keeps the sheet.
    pub fn open_backstage(&mut self, page: backstage::Page) {
        if !self.chrome.file_tab {
            return;
        }
        if !self.commit_edit(0, 0, false, false) {
            return;
        }
        match &mut self.backstage {
            Some(b) => b.page = page,
            None => self.backstage = Some(backstage::Backstage::new(page)),
        }
    }

    pub fn open_path(&mut self, path: &str) {
        // A file big enough that reading it will hold the frame is announced first: the card goes
        // up on this frame and the read runs at the top of the next one, so a multi-second open
        // says what it is doing instead of leaving a dead window. Small files open straight away —
        // a card that appears and vanishes inside one frame is a flicker, not feedback.
        const ANNOUNCE_FROM: u64 = 2 * 1024 * 1024;
        let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        if size >= ANNOUNCE_FROM && self.pending_slow.is_none() && self.busy.is_none() && self.open_task.is_none() {
            let name = std::path::Path::new(path).file_name().and_then(|n| n.to_str()).unwrap_or(path).to_string();
            let progress = std::sync::Arc::new(cella_engine::progress::Progress::new());
            let (tx, rx) = std::sync::mpsc::channel();
            let worker = path.to_string();
            let counter = progress.clone();
            std::thread::spawn(move || {
                let _ = tx.send(cella_engine::cmd::file::read_opened(&worker, None, true, Some(&counter)).map_err(|e| e.to_string()));
            });
            self.busy = Some(Busy {
                label: self.ui.language.tr("Opening").to_string(),
                fraction: progress.fraction(),
                started: now_ms(),
                detail: format!("{name} · {:.1} MB", size as f64 / (1024.0 * 1024.0)),
                modal: true,
            });
            self.open_task = Some(OpenTask { rx, path: path.to_string(), force: true, started: now_ms(), progress });
            return;
        }
        self.open_blocking(path);
    }

    /// The read itself: it blocks the frame (a 112 MB workbook takes 2–3 s, a 219 MB one 6–20 s),
    /// and the log lines either side are how a report of "the window kept flashing" gets measured
    /// rather than guessed at.
    fn open_blocking(&mut self, path: &str) {
        // `force`: the person picked this file, so it gets the room its own parts declare even when
        // that is past the usual size limits — a 300 MB archival workbook unpacks to gigabytes and
        // refusing it would be refusing real work (#73). The limits still guard every open no
        // interface asked for, and the reader still refuses a package that claims a bomb's size.
        let started = now_ms();
        log::info!("opening {path}");
        match self.run("file.open", json!({"path": path, "force": true})) {
            Ok(r) => {
                log::info!("opened {path} in {:.0} ms", now_ms() - started);
                self.after_open(Some(path), &r);
            }
            // A password-protected workbook: ask for the password; the dialog opens it.
            // `force` rides along into the password dialog's values, so the open it finally runs is
            // still the one the person asked for.
            Err(e) if e.contains(cella_engine::io::PASSWORD_REQUIRED) => {
                self.open_dialog("openPassword", json!({"path": path, "force": true}));
            }
            Err(e) => {
                log::warn!("could not open {path} after {:.0} ms: {e}", now_ms() - started);
                self.message = Some(("Cella".into(), clean_error(&e)));
            }
        }
        self.after_engine();
    }

    /// What follows a successful `file.open`: the workbook shows (not the Backstage), the Recent
    /// list (for a file on disk) and the open warnings notice. Shared by File › Open, the
    /// password dialog and the control channel.
    pub fn after_open(&mut self, path: Option<&str>, r: &Json) {
        self.backstage = None;
        if let Some(path) = path {
            self.ui.recent.retain(|p| p != path);
            self.ui.recent.insert(0, path.to_string());
            self.ui.recent.truncate(20);
        }
        self.show_open_warnings(r);
    }

    /// Turns the `warnings` a `file.open` result carries into an info-bar notice, choosing the
    /// most important one (a preserved VBA project outranks, say, a skipped optional part).
    /// Kept deliberately generic: any open-time warning can reach the user this way.
    pub fn show_open_warnings(&mut self, r: &Json) {
        let Some(list) = r.get("warnings").and_then(Json::as_array) else {
            self.notice = None;
            return;
        };
        let msgs: Vec<&str> = list.iter().filter_map(Json::as_str).collect();
        if msgs.is_empty() {
            // A clean open clears any notice left over from the previous document.
            self.notice = None;
            return;
        }
        let vba: Vec<&str> = msgs.iter().copied().filter(|m| m.to_lowercase().contains("macro") || m.contains("VBA")).collect();
        if !vba.is_empty() {
            // The reader says "dropped" when the VBA project was missing or unreadable; never promise to keep it then.
            let dropped = vba.iter().any(|m| m.contains("dropped"));
            let text = if dropped {
                "This workbook's VBA macros could not be loaded and were dropped, so they will not be in the saved file. Keep the original file."
            } else {
                "This workbook contains VBA macros. Cella keeps them when you save as .xlsm, but does not run them."
            };
            self.notice = Some(Notice { text: text.into(), kind: NoticeKind::Warning, action: Some(("What this means".into(), "macros".into())) });
        } else {
            let text = if msgs.len() == 1 {
                msgs[0].to_string()
            } else {
                // The count and the first item go into a catalog template: a format! here would
                // hand the bar an English sentence it can no longer look up.
                self.ui
                    .language
                    .tr("{count} items in this file were handled differently. First: {first}")
                    .replace("{count}", &msgs.len().to_string())
                    .replace("{first}", msgs[0])
            };
            self.notice = Some(Notice { text, kind: NoticeKind::Info, action: None });
        }
    }

    /// Says that this start follows a run that did not close: which backend that run was using and
    /// which one this start is on (#76). Set once, when the window is created; a run that dies in
    /// its driver never gets to say anything.
    pub fn after_unclean_exit(&mut self, crashed: &str, started: &str) {
        let lang = self.ui.language;
        let crashed = lang.tr(backend_label(crashed));
        let started = lang.tr(backend_label(started));
        let text = if crashed == started {
            lang.tr("The last run did not close properly ({crashed}). Your Renderer setting picks {started}, so nothing changed; File › Options › Renderer offers another.")
        } else {
            lang.tr("The last run did not close properly ({crashed}). Cella started on {started} instead; the Renderer setting on Automatic always switches after a crash.")
        };
        self.notice =
            Some(Notice { text: text.replace("{crashed}", crashed).replace("{started}", started), kind: NoticeKind::Warning, action: None });
    }

    /// A window's name in the window menu and its title bar: the document's title, numbered
    /// from the second window on (`Book1`, `Book1:2`), as Excel names them.
    pub fn window_label(&self, window: WindowId) -> String {
        let Some(d) = self.session.window_doc(window).and_then(|i| self.session.documents().get(i)) else {
            return String::new();
        };
        let nth = d.windows.iter().position(|w| w.id == window).unwrap_or(0);
        if nth == 0 { d.display_title() } else { format!("{}:{}", d.display_title(), nth + 1) }
    }

    /// The document and sheet a dialog or a text box is about, which is the active one.
    pub fn view_key(&self) -> Option<(u64, usize)> {
        self.session.active().map(|d| (d.uid, d.wb.active_sheet))
    }

    /// The window whose scroll position this frame uses: the one being painted, or — between
    /// frames — the window the session is on (the one the user works in), else the app's own.
    pub fn painted_window(&self) -> Option<WindowId> {
        self.painted_window.or_else(|| self.session.active_window()).or(self.window_root)
    }

    fn scroll_key(&self) -> Option<(WindowId, usize)> {
        Some((self.painted_window()?, self.session.active()?.wb.active_sheet))
    }

    pub fn view(&self) -> SheetView {
        self.scroll_key().and_then(|k| self.views.get(&k).copied()).unwrap_or_else(|| self.saved_view())
    }

    pub fn view_mut(&mut self) -> Option<&mut SheetView> {
        let k = self.scroll_key()?;
        let saved = self.saved_view();
        Some(self.views.entry(k).or_insert(saved))
    }

    /// The view a sheet opens with: scrolled to the file's saved first visible cell (`topLeftCell`).
    fn saved_view(&self) -> SheetView {
        let Some(sh) = self.session.active().and_then(|d| d.wb.active()) else { return SheetView::default() };
        if sh.view != cella_engine::model::SheetViewMode::Normal {
            return SheetView::default();
        }
        let (fr, fc) = sh.freeze.unwrap_or((0, 0));
        let top = sh.view_top_left;
        let y = sh.row_top(top.row.max(fr)) - sh.row_top(fr);
        let x = sh.col_left(top.col.max(fc)) - sh.col_left(fc);
        SheetView { scroll: egui::vec2(x.max(0.0) as f32, y.max(0.0) as f32) }
    }

    /// Hands the active document's scroll positions (first visible cell per sheet) and active
    /// cell to the engine so a save writes them (`sheetView topLeftCell`). Normal view only:
    /// Page Layout view scrolls over pages, not cells.
    pub fn store_view_state(&mut self) {
        // A document is saved with one first visible cell per sheet, and with the view the window
        // the user works in shows: its sheet and selection are the ones in the document.
        let window = self.session.active_window();
        let mut tops = Vec::new();
        if let Some(d) = self.session.active() {
            for (&(window_of, si), v) in &self.views {
                if window != Some(window_of) {
                    continue;
                }
                let Some(sh) = d.wb.sheets.get(si).filter(|sh| sh.view == cella_engine::model::SheetViewMode::Normal) else {
                    continue;
                };
                let (fr, fc) = sh.freeze.unwrap_or((0, 0));
                // A hair past the edge so a row that starts exactly at the scroll offset is the one found.
                let row = sh.row_at(sh.row_top(fr) + v.scroll.y.max(0.0) as f64 + 0.01);
                let col = sh.col_at(sh.col_left(fc) + v.scroll.x.max(0.0) as f64 + 0.01);
                tops.push((si, CellRef::new(row, col)));
            }
        }
        if let Some(d) = self.session.active_mut() {
            d.store_view(&tops);
        }
    }

    /// Starts editing the active cell. `text` replaces the content (typing) or pre-fills it.
    pub fn begin_edit(&mut self, text: Option<String>, from_formula_bar: bool) {
        // The source formula is display-only on spill children. Grid replacement keeps its
        // existing behavior, but no formula-bar entry path may edit that displayed formula.
        if from_formula_bar && formula_bar::active_spill_anchor(self).is_some() {
            return;
        }
        if let Err(e) = self.commit_text_box_edit() {
            self.message = Some(("Text Box".into(), clean_error(&e)));
            return;
        }
        let Some(d) = self.session.active() else { return };
        let Some(sh) = d.wb.active() else { return };
        let at = sh.merge_at(d.selection.active).map(|m| m.start).unwrap_or(d.selection.active);
        // A picture has no editable scalar text. Selecting it, F2, or clicking
        // the formula bar must not turn its fallback value into a text edit.
        // Typing still starts an intentional replacement.
        if text.is_none() && sh.cell_pictures.contains_key(&at) {
            return;
        }
        let locale = self.ui.language.formula_locale();
        let current = if sh.cell_pictures.contains_key(&at) {
            String::new()
        } else {
            match sh.cell(at) {
                Some(c) if c.formula.is_some() => formula_locale::display(&c.input_text_at(at), locale, &d.wb, d.wb.active_sheet),
                _ => cella_engine::display::edit_text(&d.wb, sh, at),
            }
        };
        let (text, replace) = match text {
            Some(t) => (t, true),
            None => (current.clone(), false),
        };
        let mut ed = editor::EditState::new(d.wb.active_sheet, at, text, replace, from_formula_bar);
        ed.original_text = current.clone();
        ed.locale = locale;
        if replace && self.ui.autocomplete && !ed.is_formula() {
            ed.completion = editor::column_completion(sh, at, &ed.text);
        }
        self.editor = Some(ed);
        self.session.mode = if replace { cella_engine::Mode::Enter } else { cella_engine::Mode::Edit };
    }

    /// Commits the edit; `then` moves the selection (dr, dc) afterwards.
    pub fn commit_edit(&mut self, dr: i64, dc: i64, array: bool, fill_selection: bool) -> bool {
        let Some(ed) = self.editor.take() else { return true };
        // An edit a composition opened still shows uncommitted preedit text: it must never
        // be committed as cell data. Discard it like a cancel (session untouched); the
        // routing clears `opened_by_ime` when the real commit lands, before any commit
        // path can run.
        if ed.opened_by_ime {
            self.session.mode = cella_engine::Mode::Ready;
            return true;
        }
        self.session.mode = cella_engine::Mode::Ready;
        let text = match &ed.completion {
            Some(full) if full.to_lowercase().starts_with(&ed.text.to_lowercase()) => full.clone(),
            _ => ed.text.clone(),
        };
        let text = match self.session.active().map(|d| formula_locale::canonical(&text, ed.locale, &d.wb, ed.sheet, ed.cell)) {
            Some(Ok(text)) => text,
            Some(Err(error)) => {
                self.message = Some(("Cella".into(), error.to_string()));
                self.editor = Some(ed);
                self.session.mode = cella_engine::Mode::Edit;
                return false;
            }
            None => text,
        };
        // Data validation.
        if let Some(d) = self.session.active()
            && let Some((dv, msg)) = cella_engine::cmd::data::check_validation(&d.wb, ed.sheet, ed.cell, &text)
        {
            if dv.error_style == cella_engine::model::ErrorStyle::Stop {
                let title = if dv.error_title.is_empty() { "Cella".to_string() } else { dv.error_title.clone() };
                self.message = Some((title, msg));
                self.editor = Some(ed);
                self.session.mode = cella_engine::Mode::Edit;
                return false;
            }
            self.toast = Some((msg, now_ms()));
        }
        // Point mode can leave another sheet active; the edit belongs to the sheet it started on.
        if self.session.active().is_some_and(|d| d.wb.active_sheet != ed.sheet)
            && let Err(e) = self.session.run("sheet.activate", json!({"sheet": ed.sheet}))
        {
            self.message = Some(("Cella".into(), clean_error(&e)));
            self.editor = Some(ed);
            self.session.mode = cella_engine::Mode::Edit;
            return false;
        }
        // Committing nothing into an empty cell changes nothing: no undo step (#1855, Backspace has
        // already cleared the cell as its own step).
        let unchanged = !fill_selection
            && !array
            && text.is_empty()
            && self
                .session
                .active()
                .and_then(|d| d.wb.sheet(ed.sheet))
                .is_some_and(|sh| sh.cell(ed.cell).is_none_or(|c| c.formula.is_none() && c.value == cella_engine::core::Value::Empty));
        let r = if unchanged {
            Ok(json!({}))
        } else if fill_selection {
            self.session.run("range.fill", json!({"input": text}))
        } else {
            self.session.run("cell.set", json!({"cell": ed.cell.a1(), "input": text, "array": array}))
        };
        match r {
            Ok(_) => {
                if dr != 0 || dc != 0 {
                    self.move_after_enter(dr, dc);
                }
                self.after_engine();
                true
            }
            Err(e) => {
                self.message = Some(("Cella".into(), clean_error(&e)));
                self.editor = Some(ed);
                self.session.mode = cella_engine::Mode::Edit;
                false
            }
        }
    }

    /// Commits the edit with an arrow key. The arrow is an ordinary move, so it ends a run of Tabs
    /// instead of continuing it (Right) or going back to its column like Enter (Down), as in Excel.
    pub fn commit_edit_arrow(&mut self, dr: i64, dc: i64) -> bool {
        let run = self.tab_run.take();
        let ok = self.commit_edit(dr, dc, false, false);
        self.tab_run = if ok { None } else { run };
        ok
    }

    pub fn cancel_edit(&mut self) {
        self.editor = None;
        self.session.mode = cella_engine::Mode::Ready;
    }

    /// Enter/Tab move inside a multi-cell selection, otherwise to the next cell.
    pub fn move_after_enter(&mut self, dr: i64, dc: i64) {
        let multi = self.session.active().is_some_and(|d| !d.selection.is_single_cell());
        // Any other move (arrows, clicks, another sheet) leaves the selection off the cell the
        // last Tab landed on, which ends the run.
        let here = self.session.active().map(|d| (d.uid, d.wb.active_sheet, d.selection.active));
        let run = self.tab_run.take().filter(|&(uid, sheet, _, at)| here == Some((uid, sheet, at)));
        if multi {
            let fwd = dr > 0 || dc > 0;
            let _ = self.session.run("selection.next", json!({"forward": fwd, "byRow": dc != 0}));
        } else if let (Some((_, _, col, at)), 1, 0) = (run, dr, dc) {
            let back = i64::from(col) - i64::from(at.col);
            let _ = self.session.run("selection.move", json!({"dr": 1, "dc": back}));
        } else {
            let _ = self.session.run("selection.move", json!({"dr": dr, "dc": dc}));
            if dr == 0 && dc != 0 {
                let start = run.map(|r| r.2);
                self.tab_run = self.session.active().and_then(|d| {
                    let (uid, sheet) = (d.uid, d.wb.active_sheet);
                    let col = start.or(here.map(|h| h.2.col))?;
                    Some((uid, sheet, col, d.selection.active))
                });
            }
        }
        self.grid.ensure_visible = true;
    }

    /// Terminal feedback also reaches the normal window when printing starts through control.
    pub fn poll_printing(&mut self, ctx: &egui::Context) {
        self.printing.poll(ctx);
        if self.printing.message == self.print_feedback_seen {
            return;
        }
        self.print_feedback_seen = self.printing.message.clone();
        let Some(message @ (printing::Feedback::Submitted(_) | printing::Feedback::Failed(_) | printing::Feedback::WorkerStopped)) =
            self.printing.message.clone()
        else {
            return;
        };
        let text = printing::feedback(&message, self.ui.language, |label| self.ui.language.tr(label).to_owned());
        if matches!(message, printing::Feedback::Submitted(_)) {
            self.toast = Some((text, now_ms()));
        } else {
            self.alert(text);
        }
    }

    /// Holds back a window close (the close button, Alt+F4, the OS quitting the app) while a
    /// workbook has unsaved changes, and asks about them first.
    fn guard_window_close(&mut self, ctx: &egui::Context) {
        if self.allow_close || !ctx.input(|i| i.viewport().close_requested()) {
            return;
        }
        // A cell still being edited is part of the workbook, as for File › Close.
        if !self.commit_edit(0, 0, false, false) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            return;
        }
        if !self.session.documents().iter().any(|d| d.is_dirty()) {
            return;
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        match self.dialog.as_mut() {
            // Already asking about a workbook (File › Close): answering it now goes on to quit.
            Some(d) if d.name() == "saveChanges" => {
                d.values.insert("quit".into(), json!(true));
            }
            _ => self.continue_quit(ctx),
        }
    }

    /// Asks about the next unsaved workbook before quitting, or closes the window once none is left.
    pub(crate) fn continue_quit(&mut self, ctx: &egui::Context) {
        match self.session.documents().iter().position(|d| d.is_dirty()) {
            Some(i) => {
                self.session.set_active(i);
                let title = self.session.active().map(|d| d.display_title()).unwrap_or_default();
                self.open_dialog("saveChanges", json!({"title": title, "quit": true}));
            }
            None => {
                self.allow_close = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    /// The idle work a frame does before that frame's commands run: a history step the byte
    /// budget evicted waits for a `free()` an edit does not pay (see
    /// [`Session::release_deferred`]), and a session that stopped after a bulk edit has no later
    /// command to pay it. The check costs one `Vec::is_empty` per document, so a frame with
    /// nothing waiting pays nothing for asking; draining touches no command path, no workbook
    /// state and no history the user can reach. Returns the bytes freed.
    pub(crate) fn release_idle(&mut self) -> usize {
        if !self.session.has_pending_release() {
            return 0;
        }
        self.session.release_deferred()
    }

    /// Watches for a frame loop with nothing to react to: passes that each ask for another repaint
    /// while no input arrives. A window that keeps redrawing (a 1 GB sheet takes ~50 ms a pass, so
    /// it strobes) looks exactly like that, and the log is where the evidence survives (#73): a
    /// burst is reported once with its length, and its end again.
    fn watch_repaint_storm(&mut self, ctx: &egui::Context) {
        // A couple of passes in a row with no input is ordinary (a load repaints once when it lands).
        // Only a run long enough to be seen as a flashing window is worth a line in the log.
        const STORM_PASSES: u32 = 60;
        let busy = ctx.has_requested_repaint() && ctx.input(|i| i.events.is_empty());
        let now = now_ms();
        let seconds = |since: f64| (now - since) / 1000.0;
        if !busy {
            if let Some(since) = self.storm_started.take()
                && self.storm_frames >= STORM_PASSES
            {
                log::warn!("repaint storm ended after {} passes in {:.1} s", self.storm_frames, seconds(since));
            }
            self.storm_frames = 0;
            return;
        }
        if self.storm_started.is_none() {
            self.storm_started = Some(now);
        }
        self.storm_frames += 1;
        if self.storm_frames == STORM_PASSES {
            let since = self.storm_started.unwrap_or(now);
            log::warn!("repainting every pass with no input for {:.1} s: something in the frame asks for a repaint every time", seconds(since));
        }
    }

    /// Per-frame logic (control channel, screenshots). Call before `ui`.
    pub fn logic(&mut self, ctx: &egui::Context) {
        // A new frame for the subpixel text atlas: forget the last frame's counters, and drop the
        // atlas if the patches from the last one filled it (nothing it holds has been drawn yet).
        self.lcd.begin_frame();
        // The subpixel colour strength: a stored preference, applied once per frame (the setter
        // compares, so the atlas is only thrown away when the number actually changed).
        if lcd::set_strength(self.ui.lcd_strength) {
            self.lcd.invalidate();
        }
        // A display or interface-scale change changes how dense the glyph rasterization is, and
        // the coverage curve follows it; the smooth-text switch changes hinting and the curve
        // outright. Either re-applies the text options, and egui rebuilds its atlas for them.
        let ppp = ctx.pixels_per_point();
        // The cached weight starts at NaN, which never compares equal to anything, so the first pass
        // always applies; that is also why this compares with `!=` rather than a tolerance.
        if (ppp - self.text_ppp).abs() > 0.01 || self.text_soft != self.ui.soft_text || self.text_weight != self.ui.text_weight {
            self.text_ppp = ppp;
            self.text_soft = self.ui.soft_text;
            self.text_weight = self.ui.text_weight;
            theme::apply_text_transfer(ctx, ppp, self.ui.soft_text, self.ui.text_weight);
        }
        // The command the last frame put a busy indicator up for: run it now, before anything else
        // in this frame, and take the indicator down when it has.
        if let Some(task) = self.open_task.take() {
            match task.rx.try_recv() {
                Ok(Ok(Some(book))) => {
                    self.busy = None;
                    let path = book.path.clone();
                    match book.install(&mut self.session) {
                        Ok(r) => {
                            let sheets = r.get("sheets").and_then(Json::as_array).map(|a| a.len() as u64).unwrap_or(0);
                            self.after_open(Some(&path), &r);
                            self.after_engine();
                            self.toast = Some((self.opened_toast(&path, sheets, now_ms() - task.started), now_ms()));
                        }
                        Err(e) => self.alert(e.to_string()),
                    }
                }
                // Not a package (a CSV or another single-file format): the ordinary path reads it.
                Ok(Ok(None)) => {
                    self.busy = None;
                    self.open_blocking(&task.path);
                }
                Ok(Err(e)) if e.contains(cella_engine::io::PASSWORD_REQUIRED) => {
                    self.busy = None;
                    self.open_dialog("openPassword", json!({"path": task.path, "force": task.force}));
                }
                Ok(Err(e)) => {
                    self.busy = None;
                    self.alert(e);
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    if let Some(busy) = self.busy.as_mut() {
                        busy.fraction = task.progress.fraction();
                    }
                    ctx.request_repaint_after(std::time::Duration::from_millis(16));
                    self.open_task = Some(task);
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.busy = None;
                    self.alert("the open stopped without telling us why".to_string());
                }
            }
        }
        if let Some(task) = self.save_task.take() {
            match task.rx.try_recv() {
                Ok(Ok(bytes)) => {
                    self.busy = None;
                    match task.plan.commit(&mut self.session) {
                        Ok(_) => {
                            let name =
                                std::path::Path::new(&task.plan.path).file_name().and_then(|n| n.to_str()).unwrap_or(&task.plan.path).to_string();
                            let took = now_ms() - task.started;
                            self.toast = Some((self.saved_toast(&name, bytes as u64, took), now_ms()));
                        }
                        Err(e) => self.alert(e.to_string()),
                    }
                }
                Ok(Err(e)) => {
                    self.busy = None;
                    self.alert(e);
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    // Still writing: put the task back and keep the frames coming, so the card's
                    // track, its sweep and its count move while the worker does.
                    if let (Some(busy), Some(progress)) = (self.busy.as_mut(), task.plan.progress.as_ref()) {
                        busy.fraction = progress.fraction();
                    }
                    ctx.request_repaint_after(std::time::Duration::from_millis(16));
                    self.save_task = Some(task);
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.busy = None;
                    self.alert("the save stopped without telling us why".to_string());
                }
            }
        }
        if let Some((id, params)) = self.pending_slow.take() {
            // A save fills its track as it goes: nothing is written yet, then the bytes exist and
            // the file does. The bar is read on the *next* frame, when the work has finished.
            let saving = matches!(id.as_str(), "file.save" | "file.saveAs");
            let opening = id == "file.open";
            if saving && let Some(busy) = self.busy.as_mut() {
                busy.fraction = Some(0.35);
            }
            let started = now_ms();
            let result = self.run(&id, params.clone());
            let took = now_ms() - started;
            self.busy = None;
            match result {
                // The toast names the file and what it cost: "已保存 book.xlsx · 0.7 MB · 0.4 秒".
                Ok(r) if saving => {
                    let bytes = r.get("bytes").and_then(Json::as_u64).unwrap_or(0);
                    let name = r
                        .get("path")
                        .and_then(Json::as_str)
                        .map(|p| std::path::Path::new(p).file_name().and_then(|n| n.to_str()).unwrap_or(p).to_string());
                    self.toast = Some((self.saved_toast(name.as_deref().unwrap_or(""), bytes, took), now_ms()));
                }
                Ok(r) if opening => {
                    let path = params.get("path").and_then(Json::as_str).unwrap_or("").to_string();
                    self.after_open(Some(&path), &r);
                    let sheets = r.get("sheets").and_then(Json::as_u64).unwrap_or(0);
                    self.toast = Some((self.opened_toast(&path, sheets, took), now_ms()));
                }
                Ok(r) if matches!(id.as_str(), "data.sqlRefresh" | "data.refreshAll") => {
                    let lang = self.ui.language;
                    let refresh_all = id == "data.refreshAll";
                    crate::sql_feedback::apply_refresh_outcome(self, lang, Ok(r), refresh_all);
                }
                Ok(_) => {}
                Err(e) => self.alert(e),
            }
        }
        crate::sql_auto::tick_at(self, crate::now_ms(), self.ui.language);
        self.watch_repaint_storm(ctx);
        // A step an edit's eviction deferred is freed here, on the frame's idle moment: never on
        // the command path (the edit does not pay the `free()`), and never left waiting for a
        // next command a user who stopped will not send (see `SheetApp::release_idle`).
        self.release_idle();
        if self.session.text_width.is_none() {
            let ctx = ctx.clone();
            let text = std::sync::Arc::clone(&self.text);
            self.session.text_width = Some(std::sync::Arc::new(move |line, font, exact| text.cell_text_width(&ctx, line, font, exact)));
        }
        // A keytip control request lives one frame: the ribbon consumes it during `ui`, and
        // anything that never reached a control (collapsed ribbon, tab switch) is dropped.
        self.ui.keytip_invoke = None;
        // Floating pictures' textures go with their workbook, even when no sheet is painted.
        let open: Vec<u64> = self.session.documents().iter().map(|d| d.uid).collect();
        floating_pictures::forget_closed(ctx, &open);
        if self.fonts_han.is_some_and(|han| han != theme::HanOrder::of(self.ui.language)) {
            self.fonts_ready = false;
            self.fonts_set = false;
        }
        if !self.fonts_ready {
            // New fonts apply from the next frame on: paint nothing until then.
            if self.fonts_set {
                self.fonts_ready = true;
            } else {
                SheetApp::setup_context_for_language(ctx, self.ui.dark, self.ui.language);
                // `theme::apply` installs the default (crisp) text options; the preference is
                // applied again below, on the next logic pass.
                self.text_ppp = f32::NAN;
                self.fonts_set = true;
                // The rebuilt set has no workbook fonts yet: bind them again once it is active.
                self.fonts_bound.clear();
                self.fonts_seen = (0, 0);
                self.fonts_han = Some(theme::HanOrder::of(self.ui.language));
                ctx.request_repaint();
            }
        } else if self.fonts_rebind {
            // A font-set change made last frame is active now.
            self.fonts_rebind = false;
        } else if fonts::scan_done() {
            // Bind the workbook's installed fonts once the background scan has finished. Adding
            // fonts re-applies the font set, which egui activates at the next pass, so skip this
            // frame's paint (same one-frame cost as startup). Only when the workbook changed.
            let seen = self.session.active().map(|d| (d.uid, d.revision)).unwrap_or((0, 0));
            if seen != self.fonts_seen {
                let used = self.used_fonts();
                self.fonts_seen = seen;
                if used != self.fonts_bound {
                    ctx.set_fonts(theme::font_definitions_with(self.ui.language, &used, &self.ea_fonts()));
                    self.fonts_bound = used;
                    self.fonts_rebind = true;
                    ctx.request_repaint();
                }
            }
        }
        // CELLA_FONT_DEBUG=<path>: write what the font set bound and what it has to fake.
        // "bold does nothing" is a question about these two lists, and they only exist in a
        // running app (the scan and the workbook's fonts are process state).
        if self.fonts_ready
            && !self.fonts_dump_written
            && let Some(path) = std::env::var_os("CELLA_FONT_DEBUG")
        {
            let used = self.used_fonts();
            let mut out = String::new();
            out.push_str(&format!("used: {used:?} scan_done={}\n", crate::fonts::scan_done()));
            for name in &used {
                let faces = crate::fonts::faces_of(name);
                out.push_str(&format!("faces {name}: {:?}\n", faces.iter().map(|f| (f.weight, f.italic)).collect::<Vec<_>>()));
            }
            out.push_str(&format!("installed among: {:?}\n", crate::fonts::installed_among(&used)));
            for (role, synth) in crate::fonts::bound_roles() {
                out.push_str(&format!("{role}\tbold={} italic={}\n", synth.bold, synth.italic));
            }
            for name in &used {
                for (b, i) in [(false, false), (true, false), (false, true), (true, true)] {
                    let f = theme::cell_family(name, b, i);
                    let s = theme::cell_synthesis(name, b, i);
                    out.push_str(&format!("cell {name} bold={b} italic={i}\t{f:?}\tbold={} italic={}\n", s.bold, s.italic));
                }
            }
            self.fonts_dump_written = true;
            let _ = std::fs::write(std::path::PathBuf::from(path), out);
        }
        if let Some(answer) = self.desktop_theme.take_change() {
            self.desktop_dark = Some(answer);
        }
        let preference = if self.ui.high_contrast {
            // High contrast is a black chrome: egui's own widgets (menus, dialogs, tooltips) go
            // dark with it so their text stays readable on it.
            egui::ThemePreference::Dark
        } else {
            match (
                self.ui.system_theme,
                ctx.system_theme().or_else(|| self.desktop_dark.map(|d| if d { egui::Theme::Dark } else { egui::Theme::Light })),
            ) {
                (true, Some(egui::Theme::Dark)) => egui::ThemePreference::Dark,
                (true, Some(egui::Theme::Light)) => egui::ThemePreference::Light,
                _ => self.ui.theme_preference(),
            }
        };
        if ctx.options(|o| o.theme_preference) != preference {
            ctx.set_theme(preference);
            ctx.request_repaint();
        }
        self.effective_dark = ctx.theme() == egui::Theme::Dark;
        // The palette lookups only get a context, so the preference is published for the frame.
        crate::theme::set_high_contrast(ctx, self.ui.high_contrast);
        // Interface size: the preference owns the zoom factor, so egui's own Ctrl/Cmd +/-/0 zoom
        // keys stay off (they would also swallow Cella's shortcuts).
        if ctx.options(|o| o.zoom_with_keyboard) {
            ctx.options_mut(|o| o.zoom_with_keyboard = false);
        }
        // egui closes the window on Ctrl+Q (and with Shift or Alt held too) without asking to save
        // (#1443). Excel for Windows has no such key (Ctrl+Q is Quick Analysis); macOS keeps Cmd+Q,
        // the app's Quit there.
        if ctx.os() != egui::os::OperatingSystem::Mac && ctx.options(|o| !o.quit_shortcuts.is_empty()) {
            ctx.options_mut(|o| o.quit_shortcuts.clear());
        }
        let zoom = self.ui.zoom_factor();
        if (ctx.zoom_factor() - zoom).abs() > 0.001 {
            ctx.set_zoom_factor(zoom);
            ctx.request_repaint();
        }
        control::poll(self, ctx);
        self.guard_window_close(ctx);
        // Files read asynchronously (web file picker, dropped files).
        let arrived: Vec<(String, Vec<u8>)> = self
            .services
            .inbox
            .as_ref()
            .map(|i| std::mem::take(&mut *i.lock().unwrap_or_else(std::sync::PoisonError::into_inner)))
            .unwrap_or_default();
        for (name, bytes) in arrived {
            let b64 = cella_engine::io::base64_encode(&bytes);
            // A dropped or picked file is the person's own choice: give it the room its parts declare.
            match self.run("file.open", json!({"name": &name, "base64": &b64, "force": true})) {
                // A file picked from File › Open (web) arrives here: show it, not the Backstage.
                Ok(r) => {
                    self.backstage = None;
                    self.show_open_warnings(&r);
                }
                Err(e) if e.contains(cella_engine::io::PASSWORD_REQUIRED) => {
                    self.backstage = None;
                    self.open_dialog("openPassword", json!({"name": name, "base64": b64, "force": true}));
                }
                Err(e) => self.message = Some(("Cella".into(), clean_error(&e))),
            }
            self.after_engine();
        }
        if self.session.active().is_none() {
            self.session.new_workbook();
        }
    }

    pub fn raw_input_hook(&mut self, raw: &mut egui::RawInput) {
        if let Some(mut batch) = self.synthetic.pop_front() {
            raw.events.append(&mut batch);
        }
    }

    /// Flip AutoSave (title-bar switch / Options ▸ Save). Persisted with the other UI
    /// preferences, so it stays as the user left it across restarts (#1901).
    pub fn toggle_autosave(&mut self) {
        self.ui.autosave = !self.ui.autosave;
    }

    /// Lays out the app's own window, and every other window of every open document as a window
    /// of its own (an egui viewport).
    ///
    /// The engine owns the window list (`Session::windows`), so View ▸ New Window is one engine
    /// command: the extra windows appear here because the list grew.
    pub fn ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.poll_printing(&ctx);
        if !self.fonts_ready || self.fonts_rebind {
            ctx.request_repaint();
            return;
        }
        let t0 = now_ms();
        // The extra windows first, the app's own last: a window is painted in a pass of its own,
        // and the state the frame leaves behind (the grid geometry the control channel reads, the
        // focused window's document) belongs to the app's own window. Painting a window makes its
        // view the one its document shows, so the frame remembers the window the user works in and
        // ends on it again.
        let focused = self.session.active_window();
        self.window_requested = None;
        self.show_extra_windows(&ctx);
        let root = self.window_root;
        self.window_ui(ui, root, true);
        self.follow_focused_window(&ctx, focused);
        let now = now_ms();
        self.perf.frame_ms = now - t0;
        if self.perf.last > 0.0 {
            let dt = now - self.perf.last;
            if dt > 0.0 {
                self.perf.fps = self.perf.fps * 0.9 + 100.0 / dt;
            }
        }
        self.perf.last = now;
        // AutoSave: save workbooks that have a file shortly after they change.
        if self.ui.autosave
            && self.editor.is_none()
            && self.text_box_editor.is_none()
            && now - self.grid.last_autosave > 2000.0
            && self.session.active().is_some_and(|d| d.is_dirty() && d.path.as_deref().is_some_and(|p| p.ends_with(".xlsx")))
        {
            self.grid.last_autosave = now;
            self.store_view_state();
            let _ = self.session.run("file.save", json!({}));
        }
    }

    /// One window's content: the app chrome and grid, for the document that window shows. `own`
    /// is the app's own viewport — the only one that runs the app-wide parts (cell-text layout,
    /// the File view's keytips, dialogs, messages, toasts, the control channel's screenshots) and
    /// whose title bar text is pushed to the operating system.
    ///
    /// Painting a window makes the document it shows the active one, so the commands the user's
    /// clicks run apply to that document; [`SheetApp::follow_active_window`] puts the session back
    /// on the focused window afterwards.
    fn window_ui(&mut self, ui: &mut egui::Ui, window: Option<WindowId>, own: bool) {
        let ctx = ui.ctx().clone();
        self.painted_window = window;
        // The window being painted is the one the grid draws: its own active sheet and selection
        // become the document's for this pass, since one workbook shows one view at a time — and
        // with them the interface state the window keeps (its draft, its dialog, its File view).
        if let Some(w) = window {
            self.show_window(w);
        }
        // Focus follows the window the user works in: the window list, Switch Windows and the
        // commands that follow (Hide, Close) then name the window they mean.
        if let Some(w) = window
            && ctx.input(|i| i.focused)
            && self.window_focused != Some(w)
        {
            self.window_focused = Some(w);
            self.window_requested = Some(w);
        }
        if own {
            text_box::before_ui(self, &ctx);
        }
        // The language the widgets translate with this frame (see `i18n::current`).
        i18n::set_current(&ctx, self.ui.language);
        let t = theme::Tokens::get(&ctx);
        // A host can turn the File tab off while Backstage is already open: close it.
        if !self.chrome.file_tab {
            self.backstage = None;
        }
        if own && (self.backstage.is_none() || self.keytips.prefix().is_some()) {
            // Keytips opened the File view (Alt, F): its letters keep working there.
            self.ribbon_keys(&ctx);
        }
        // Each window has widgets of its own: an id salt per window keeps their state apart (a
        // scroll area, a popup, the ribbon's menus).
        ui.push_id(("cella.window", window.map_or(0, |w| w.0)), |ui| {
            if self.chrome.title_bar {
                // The strip is the window's caption where the platform has none of its own; ask
                // for that frame once, before drawing it.
                self.own_window_frame(&ctx);
                ribbon::title_bar(self, ui);
            }
            if self.backstage.is_some() {
                // File tab: the Backstage view replaces everything below the title bar.
                backstage::show(self, ui);
            } else {
                ribbon::show(self, ui);
                widgets::notice_bar(self, ui);
                if self.session.prefs.formula_bar {
                    formula_bar::show(self, ui);
                }
                if self.ui.status_bar {
                    tabs::status_bar(self, ui);
                }
                tabs::sheet_tabs(self, ui);
                pivot_pane::show(self, ui);
                panes::show(self, ui);
                egui::CentralPanel::default().frame(egui::Frame::NONE.fill(t.grid_bg)).show(ui, |ui| {
                    let g0 = now_ms();
                    grid::show(self, ui);
                    if own {
                        self.perf.grid_ms = now_ms() - g0;
                    }
                });
            }
        });
        // The window's edges are dragged here when the app owns the frame; after the panels, so the
        // band sits over whatever is at the edge.
        if self.chrome.title_bar {
            let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
            chrome::resize_grips(ui, maximized);
        }
        // A command in this window's pass named another window (Switch Windows, a close, File ▸
        // New): the frame ends there, the way clicking it would have.
        if let Some(w) = window
            && self.session.active_window() != Some(w)
        {
            self.window_requested = self.session.active_window();
        }
        if !own {
            return;
        }
        dialogs::show(self, &ctx);
        widgets::busy_card(self, &ctx);
        widgets::message_box(self, &ctx);
        widgets::toast(self, &ctx);
        control::issue_screenshots(self, &ctx);
        control::collect_screenshots(self);
        // The app's own window carries the document (and window) it shows in its title bar.
        if let Some(w) = window {
            let edited = i18n::current(&ctx).tr(" — Edited");
            let dirty = self.session.documents().get(self.session.active_index()).is_some_and(|d| d.is_dirty());
            let title = format!("{}{}", self.window_label(w), if dirty { edited } else { "" });
            if self.grid.last_title.as_deref() != Some(title.as_str()) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
                self.grid.last_title = Some(title);
            }
        }
    }

    /// Binds the app's own viewport to a visible window and draws every other window of the
    /// session as an OS window of its own (an egui viewport). A hidden window is not drawn, which
    /// closes its OS window; View ▸ Unhide draws it again. The same goes for a window that closed:
    /// it leaves the engine's list and its viewport stops being drawn.
    fn show_extra_windows(&mut self, ctx: &egui::Context) {
        let windows = self.session.windows();
        let visible: Vec<WindowId> = windows.iter().filter(|(_, w)| !w.hidden).map(|(_, w)| w.id).collect();
        // The app's own window stays put while it lives, so the control channel keeps driving — and
        // screenshotting — one window; it moves only when that window is hidden or closed.
        if self.window_root.is_none_or(|w| !visible.contains(&w)) {
            self.window_root = self.session.active_window().filter(|w| visible.contains(w)).or_else(|| visible.first().copied());
        }
        // The scroll positions and parked interface state of windows that closed go with them.
        let live: Vec<WindowId> = windows.iter().map(|(_, w)| w.id).collect();
        self.views.retain(|k, _| live.contains(&k.0));
        self.parked.retain(|w, _| live.contains(w));
        self.window_close_handled.retain(|w| live.contains(w));
        let Some(root) = self.window_root else { return };
        for id in visible.into_iter().filter(|w| *w != root) {
            let Some(doc) = self.session.window_doc(id) else { continue };
            let dirty = self.session.documents().get(doc).is_some_and(|d| d.is_dirty());
            let edited = if dirty { i18n::current(ctx).tr(" — Edited") } else { "" };
            let title = format!("{}{}", self.window_label(id), edited);
            // An extra window gets the same frame policy as the app's own: a second window with a
            // system caption above an app-drawn strip would be the double title this module exists
            // to avoid.
            let builder = chrome::viewport(
                egui::ViewportBuilder::default()
                    .with_title(title)
                    .with_inner_size([1200.0, 800.0])
                    .with_min_inner_size([640.0, 420.0])
                    .with_app_id("io.github.matt-qwq.cella"),
            );
            ctx.show_viewport_immediate(window_viewport(id), builder, |ui, class| {
                // A shell without separate windows (egui's `embed_viewports`: the browser build,
                // and a test harness) would paint this window inside the main one, in the same
                // pass — a second copy of the app with duplicate widget ids. Such a shell refuses
                // View ▸ New Window up front (`can_open_window`), so a window with no OS window of
                // its own is simply not drawn.
                if class != egui::ViewportClass::Immediate {
                    return;
                }
                self.window_ui(ui, Some(id), false);
                // Its close button: the last window of a document closes the document too,
                // asking about unsaved changes first (see `view.closeWindow`). Answered once:
                // the request is reported again every pass until the window goes, and a second
                // answer would ask to save twice.
                if ui.ctx().input(|i| i.viewport().close_requested()) && self.window_close_handled.insert(id) {
                    self.close_extra_window(id);
                }
            });
        }
    }

    /// A window switch made by a command (View ▸ Switch Windows, Unhide, New Window) moves the OS
    /// focus to the window it activated, as Excel does: the window the list calls active is the
    /// one the next keystroke reaches. The session ends the frame on the focused window's
    /// document, so the commands an agent runs next apply where the user is working.
    fn follow_focused_window(&mut self, ctx: &egui::Context, focused: Option<WindowId>) {
        // The frame ended on the last window painted; the window the user works in has to be the
        // one the next command, script or shortcut acts in. A window a command named wins, then the
        // window the user focused, then whatever the session still has.
        let active = self.window_requested.or(focused).filter(|w| self.session.window_doc(*w).is_some()).or_else(|| self.session.active_window());
        if let Some(w) = active {
            self.session.focus_window(w);
            if self.window_focused != Some(w) {
                if Some(w) == self.window_root {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                } else if self.window_root.is_some() {
                    ctx.send_viewport_cmd_to(window_viewport(w), egui::ViewportCommand::Focus);
                }
                self.window_focused = Some(w);
            }
        }
        // The frame ends on the window the user works in, and on the interface state it keeps.
        self.follow_active_window();
    }

    /// A close button of one of the app's extra windows, or a `view.closeWindow`: closes that
    /// window (and, for a document's last window, the document, asking about unsaved changes).
    pub fn close_extra_window(&mut self, window: WindowId) {
        if let Err(e) = self.run("view.closeWindow", json!({"window": window.0})) {
            self.alert(clean_error(&e));
        }
    }

    fn ribbon_keys(&mut self, ctx: &egui::Context) {
        let before = self.keytips.prefix().map(str::to_string);
        let enabled = self.editor.is_none()
            && self.dialog.is_none()
            && self.message.is_none()
            && self.name_box.is_none()
            && !ctx.text_edit_focused()
            && self.grid.context_menu.is_none()
            && self.grid.object_menu.is_none()
            && self.grid.header_menu.is_none()
            && self.grid.fill_menu.is_none()
            && self.grid.filter_menu.is_none()
            && self.grid.list_picker.is_none()
            && self.grid.renaming_tab.is_none()
            && (before.is_some() || !egui::Popup::is_any_open(ctx));
        let actions = self.keytips.process(ctx, enabled);
        // Backing out of F to the tab letters, or finishing an F sequence, closes the File view
        // that Alt, F opened: the command runs on the sheet, as it did without the view.
        if self.backstage.is_some() && before.is_some() && (self.keytips.prefix() == Some("") || !actions.is_empty()) {
            self.backstage = None;
        }
        if before.is_some() && before.as_deref() != self.keytips.prefix() && !ctx.input(|i| i.pointer.any_pressed()) {
            // Leave pointer cancellation to the popup so clicking a menu item still works.
            egui::Popup::close_all(ctx);
        }
        for action in actions {
            match action {
                keytips::Action::Tab("File") => self.open_backstage(backstage::Page::Home),
                keytips::Action::Tab(tab) => {
                    // A contextual tab opens only while its context exists (see ribbon::tab_available).
                    if crate::ribbon::tab_available(self, tab) {
                        self.run_or_alert("ui.ribbonTab", json!({"tab": tab}));
                        self.ui.ribbon_collapsed = false;
                    }
                }
                keytips::Action::Command(id @ ("edit.copy" | "edit.cut")) => self.copy_to_clipboard(ctx, id),
                keytips::Action::Command("edit.paste") => self.paste_from_clipboard(),
                keytips::Action::Command(id) => self.run_or_alert(id, json!({})),
                keytips::Action::Dialog(name) => self.open_dialog(name, json!({})),
                // Reserved sequence: fires silently while its command is missing. When the
                // command lands in the catalog it goes live with no table edit.
                keytips::Action::Pending(id) => {
                    if cella_engine::find_command(id).is_some() {
                        self.run_or_alert(id, json!({}));
                    }
                }
                // Route to the ribbon control that owns this keytip: it opens its dropdown or
                // runs its click handler with the right params (the engine command alone would
                // be missing them).
                keytips::Action::Control(id) => self.ui.keytip_invoke = Some(id),
            }
        }
    }

    /// Current selection's top-left cell text as A1 (for the Name Box).
    pub fn name_box_text(&self) -> String {
        let Some(d) = self.session.active() else { return String::new() };
        let sel = &d.selection;
        let cur = sel.current();
        // A named range that exactly matches shows its name.
        let sh = d.wb.active();
        if let Some(sh) = sh {
            for n in &d.wb.names {
                let target = n.formula.replace('$', "");
                let (sheet, body) = match target.rsplit_once('!') {
                    Some((s, b)) => (Some(cella_engine::core::unquote_sheet(s)), b.to_string()),
                    None => (None, target.clone()),
                };
                if sheet.as_deref().is_none_or(|s| s.eq_ignore_ascii_case(&sh.name)) && RangeRef::parse(&body) == Some(cur) {
                    return n.name.clone();
                }
            }
        }
        if self.grid.drag_select && !cur.is_single() {
            // The rows-by-columns shorthand the Name Box shows while a range is dragged ("4R x 3C").
            // The letters are the interface's, so they are a template; the counts are the selection's.
            return self.ui.language.tr("{rows}R x {cols}C").replace("{rows}", &cur.height().to_string()).replace("{cols}", &cur.width().to_string());
        }
        sel.active.a1()
    }
}

/// Strips the engine's error prefixes for message boxes.
pub fn clean_error(e: &str) -> String {
    if let Some(rest) = e.split_once("`: ").map(|(_, r)| r) {
        return rest.to_string();
    }
    e.to_string()
}

pub fn now_ms() -> f64 {
    cella_engine::core::date::unix_now_ms().unwrap_or(0.0)
}

/// The OS window (egui viewport) that shows an engine window: one per window of a document, and
/// stable for as long as that window lives.
pub fn window_viewport(window: WindowId) -> egui::ViewportId {
    egui::ViewportId::from_hash_of(("cella.window", window.0))
}

pub fn cell(r: u32, c: u32) -> CellRef {
    CellRef::new(r, c)
}

#[cfg(test)]
mod name_box_tests {
    use super::*;
    use crate::i18n::Language;

    /// The Name Box's rows-by-columns shorthand is a catalog template, so a Chinese build reads
    /// "4 行 x 3 列" where an English one reads "4R x 3C".
    #[test]
    fn the_name_box_counts_rows_and_columns_in_the_interface_language() {
        let mut session = cella_engine::Session::new();
        session.new_workbook();
        let mut app = SheetApp::new(session, Default::default());
        app.session.run("selection.set", json!({"range": "A1:C4"})).expect("the selection is set");
        app.grid.drag_select = true;
        assert_eq!(app.name_box_text(), "4R x 3C");
        app.ui.language = Language::Zh;
        assert_eq!(app.name_box_text(), "4 行 x 3 列");
        // One cell keeps showing its address: the shorthand is for a dragged range only.
        app.session.run("selection.set", json!({"cell": "B2"})).expect("the selection is set");
        assert_eq!(app.name_box_text(), "B2");
    }
}

#[cfg(test)]
mod idle_release_tests {
    use super::*;
    use cella_engine::core::Value;

    /// A frame with nothing waiting in the eviction queue is free and changes nothing: the idle
    /// release a host's loop calls every frame must not move the revision, a history step, a cell
    /// or a memory line. Five frames stand in for a running loop.
    #[test]
    fn a_frame_with_nothing_waiting_is_free_and_changes_nothing() {
        let mut session = Session::new();
        session.new_workbook();
        session.run("cell.set", json!({"cell": "A1", "input": "1"})).expect("the edit lands");
        let mut app = SheetApp::new(session, Default::default());
        // Warm the report once so the comparison below is one steady state against another.
        let before = app.session.memory_report();
        let revision = app.session.doc().expect("a document").revision;
        let undo = app.session.doc().expect("a document").undo.len();
        for frame in 0..5 {
            assert_eq!(app.release_idle(), 0, "frame {frame}: nothing waits, so the frame is free");
        }
        let doc = app.session.doc().expect("a document");
        assert_eq!(doc.revision, revision, "no revision moved");
        assert_eq!(doc.undo.len(), undo, "no history step moved");
        assert_eq!(
            doc.wb.sheets.first().and_then(|sheet| sheet.cells.get(cell(0, 0))).map(|c| c.value),
            Some(Value::from(1.0)),
            "the sheet is untouched"
        );
        let after = app.session.memory_report();
        assert_eq!(after.total, before.total, "no memory line moved");
        assert_eq!(after.undo, before.undo);
        assert_eq!(after.pending_release, 0, "and the queue line stays zero");
    }
}

/// Whether F4 may repeat a command: the edit and formatting families, never selection, view,
/// file or history traffic (repeating an undo or a scroll would be nonsense).
pub(crate) fn repeats_on_f4(id: &str) -> bool {
    const SKIP: &[&str] =
        &["edit.undo", "edit.redo", "edit.copy", "edit.cut", "edit.paste", "selection.set", "file.save", "file.open", "file.new", "file.close"];
    if SKIP.contains(&id) {
        return false;
    }
    ["home.", "edit.", "data.", "insert.", "formulas."].iter().any(|p| id.starts_with(p))
}
