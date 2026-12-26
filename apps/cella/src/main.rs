//! Cella desktop app.
//!
//! Usage: `cella [--control <port>] [--sample <name>] [files…]`
//!
//! `--control <port>` (or `CELLA_CONTROL_PORT`) starts a localhost JSON-lines control
//! server: `{"id":1,"method":"ui.inspect","params":{}}` → `{"id":1,"ok":true,"result":…}`.
//! See `cella_ui_egui::control` and `docs/control-protocol.md` for the methods.
#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

#[cfg(target_os = "macos")]
mod apple_events;
mod control_server;
#[cfg(any(target_os = "windows", test))]
mod graphics;
mod logging;
#[cfg(target_os = "macos")]
mod native_menu;
mod print;
mod renderer;
mod window;

use std::cell::RefCell;
use std::rc::Rc;

use cella_engine::Session;
use cella_ui_egui::{Services, SheetApp};
use serde_json::json;

/// What the interface may ask about the renderer (see [`renderer`]): the saved choice, and what
/// this run actually draws with, which is known only once the window has been created.
#[derive(Default)]
struct RendererShared {
    settings: renderer::Settings,
    /// "DirectX 12 · AMD Radeon RX 9070 GRE", or empty before the adapter is known.
    current: String,
}

/// Shared between the shell and the interface.
type RendererHandle = std::sync::Arc<std::sync::Mutex<RendererShared>>;

/// Frame statistics for a benchmark run (`CELLA_FRAME_STATS=1`): what one frame of the app costs
/// and how far apart frames are. A memory number says nothing about smoothness, and a screenshot
/// is a poor proxy - it adds a readback and a PNG encode - so the app measures itself, one line
/// every sixty frames.
/// A monotonic reading for the frame stats. The workspace lint that forbids `Instant` exists because
/// the app reads the clock once at start-up, here.
/// here rather than wrapped in a `cfg`.
fn frame_now() -> std::time::Instant {
    std::time::Instant::now()
}

#[derive(Default)]
struct FrameStats {
    frames: u32,
    paint_ms: f64,
    paint_max_ms: f64,
    interval_ms: f64,
    last_frame: Option<std::time::Instant>,
}

struct App {
    sheet: SheetApp,
    /// `Some` when `CELLA_FRAME_STATS` is set: the app then repaints continuously and prints one
    /// line every sixty frames.
    frame_stats: Option<FrameStats>,
    /// The window geometry kept for the next start (see [`window`]).
    window: window::WindowState,
    /// Set until the window has been asked to maximize: see the first `logic` frame.
    start_maximized: bool,
    #[cfg(target_os = "macos")]
    menu: Option<native_menu::NativeMenu>,
    #[cfg(target_os = "macos")]
    events: fmv_macos_events::Inbox,
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Maximize once the window exists, never at creation: on Windows a `with_maximized(true)`
        // in the viewport builder races egui's own `request_inner_size`, which lands after it and
        // leaves the window with the maximize flag but the restored rectangle. This is the same
        // path as clicking the maximize button, and it keeps the created size as the restore size.
        if self.start_maximized {
            self.start_maximized = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
        }
        // Remember the size a restore returns to; the window always starts maximized (`window.rs`).
        let (maximized, inner) = ctx.input(|i| {
            let viewport = i.viewport();
            (viewport.maximized, viewport.inner_rect.map(|r| (r.width(), r.height())))
        });
        self.window.observe(maximized, inner);
        #[cfg(target_os = "macos")]
        {
            if self.menu.is_none() && std::env::var_os("CELLA_NO_NATIVE_MENU").is_none() {
                self.menu = Some(native_menu::NativeMenu::install(ctx));
            }
            if let Some(m) = &self.menu {
                m.poll(&mut self.sheet, ctx);
            }
            apple_events::poll(&self.events, &mut self.sheet, ctx);
        }
        self.sheet.logic(ctx);
        self.sheet.poll_printing(ctx);
        if ctx.input(|input| input.viewport().close_requested()) && self.sheet.printing.busy() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
    }
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        self.sheet.raw_input_hook(raw);
        // Files dropped on the window open as workbooks.
        for f in std::mem::take(&mut raw.dropped_files) {
            if let Some(p) = f.path().to_str().map(str::to_string).filter(|p| !p.is_empty()) {
                self.sheet.open_path(&p);
            }
        }
    }
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let started = frame_now();
        self.sheet.ui(ui);
        let Some(stats) = &mut self.frame_stats else { return };
        let paint = started.elapsed().as_secs_f64() * 1000.0;
        let now = frame_now();
        let interval = stats.last_frame.map_or(0.0, |last| (now - last).as_secs_f64() * 1000.0);
        stats.last_frame = Some(now);
        stats.frames = stats.frames.saturating_add(1);
        stats.paint_ms += paint;
        stats.paint_max_ms = stats.paint_max_ms.max(paint);
        stats.interval_ms += interval;
        if stats.frames >= 60 {
            let n = f64::from(stats.frames);
            eprintln!(
                "frame stats: {} frames, paint avg {:.2} ms (max {:.2}), interval avg {:.1} ms",
                stats.frames,
                stats.paint_ms / n,
                stats.paint_max_ms,
                stats.interval_ms / n
            );
            stats.frames = 0;
            stats.paint_ms = 0.0;
            stats.paint_max_ms = 0.0;
            stats.interval_ms = 0.0;
        }
        // Continuous painting is what makes the interval meaningful: nothing else in an empty
        // window asks for a repaint.
        ui.ctx().request_repaint();
    }
    fn on_exit(&mut self) {
        print::finish_pending_jobs();
        save_prefs(&self.sheet);
        save_window(&self.window);
        // macOS (#117): end the process here, before eframe tears the window down. AccessKit's
        // macOS adapter subclasses the window's content view and restores its class on teardown;
        // AppKit's Touch Bar support observes that view (KVO), so in the next display cycle
        // `-[_NSTouchBarFinderObservation invalidate]` throws "not registered" and the quit ends
        // in a crash report. eframe calls `on_exit` on every way of quitting (Quit/⌘Q, the Dock,
        // the close button, `app.quit`), and nothing after it is needed: the preferences are
        // saved and the log file is unbuffered. eframe does the same when it doesn't
        // run-and-return. `on_exit` only runs once the app exists, never on a failed start.
        #[cfg(target_os = "macos")]
        std::process::exit(0);
    }
}

fn config_dir() -> Option<std::path::PathBuf> {
    if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join("Library/Application Support/Cella"))
    } else if cfg!(windows) {
        std::env::var_os("APPDATA").map(|a| std::path::PathBuf::from(a).join("Cella"))
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(std::path::PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config")))
            .map(|c| c.join("cella"))
    }
}

/// Runs without preferences (`CELLA_NO_PREFS`, agents' test runs) neither read nor write
/// them, and keep no log file.
fn prefs_enabled() -> bool {
    std::env::var_os("CELLA_NO_PREFS").is_none()
}

/// Where the log files live: `logs` in the settings folder, next to `ui.json` (see `logging`).
fn log_dir() -> Option<std::path::PathBuf> {
    Some(config_dir()?.join("logs"))
}

fn load_prefs(app: &mut SheetApp) {
    if !prefs_enabled() {
        return;
    }
    // First run (or a ui.json without a usable language): follow the desktop's language.
    app.ui.language = cella_ui_egui::i18n::Language::system();
    // ...and its light or dark appearance (#239), until a theme is chosen and saved in ui.json.
    app.ui.system_theme = true;
    let Some(dir) = config_dir() else { return };
    if let Ok(b) = std::fs::read(dir.join("ui.json"))
        && let Ok(ui) = serde_json::from_slice::<cella_ui_egui::UiState>(&b)
    {
        let saved = serde_json::from_slice(&b).ok().and_then(|v| cella_ui_egui::i18n::saved_language(&v));
        let language = saved.unwrap_or(app.ui.language);
        app.ui = ui;
        app.ui.language = language;
    }
    if let Ok(b) = std::fs::read(dir.join("prefs.json"))
        && let Ok(p) = serde_json::from_slice(&b)
    {
        app.session.prefs = p;
    }
    // The Normal style of new workbooks follows the app's language, as Excel's does (a Chinese
    // install creates workbooks in 等线 11). prefs.json written before this option did anything
    // holds the built-in Calibri, which only means "never chosen", so it moves to the language's.
    let built_in = cella_engine::Prefs::default();
    if app.session.prefs.default_font == built_in.default_font && app.session.prefs.default_font_size == built_in.default_font_size {
        app.session.prefs.default_font = app.ui.language.default_cell_font().to_string();
    }
}

fn save_prefs(app: &SheetApp) {
    if !prefs_enabled() {
        return;
    }
    let Some(dir) = config_dir() else { return };
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(b) = serde_json::to_vec_pretty(&app.ui) {
        let _ = std::fs::write(dir.join("ui.json"), b);
    }
    if let Ok(b) = serde_json::to_vec_pretty(&app.session.prefs) {
        let _ = std::fs::write(dir.join("prefs.json"), b);
    }
}

/// The window geometry the last run left behind, so a maximized window comes back maximized.
fn load_window() -> window::WindowState {
    if !prefs_enabled() {
        return window::WindowState::default();
    }
    window::WindowState::load(config_dir().as_deref())
}

fn save_window(state: &window::WindowState) {
    if !prefs_enabled() {
        return;
    }
    let Some(dir) = config_dir() else { return };
    let _ = state.save(&dir);
}

/// Read the system clipboard through the shared handle, creating it on first use.
fn read_clipboard<T>(
    handle: &RefCell<Option<arboard::Clipboard>>,
    read: impl FnOnce(&mut arboard::Clipboard) -> Result<T, arboard::Error>,
) -> Option<T> {
    let mut clipboard = handle.try_borrow_mut().ok()?;
    if clipboard.is_none() {
        *clipboard = arboard::Clipboard::new().ok();
    }
    read(clipboard.as_mut()?).ok()
}

fn services(renderer_handle: RendererHandle) -> Services {
    let (choice_of, current_of, set_to) = (renderer_handle.clone(), renderer_handle.clone(), renderer_handle);
    // Keep the owner alive: X11/Wayland serve clipboard data from this handle.
    let clipboard: Rc<RefCell<Option<arboard::Clipboard>>> = Rc::default();
    let (html_clipboard, text_clipboard) = (clipboard.clone(), clipboard.clone());
    Services {
        copy_html: Some(Box::new(move |html, text| {
            let mut clipboard = clipboard.borrow_mut();
            if clipboard.is_none() {
                *clipboard = Some(arboard::Clipboard::new().map_err(|e| e.to_string())?);
            }
            clipboard.as_mut().ok_or("clipboard unavailable")?.set_html(html, Some(text)).map_err(|e| e.to_string())
        })),
        paste_html: Some(Box::new(move || read_clipboard(&html_clipboard, |clipboard| clipboard.get().html()))),
        paste_text: Some(Box::new(move || read_clipboard(&text_clipboard, |clipboard| clipboard.get_text()))),
        pick_open: Some(Box::new(|| {
            rfd::FileDialog::new()
                .add_filter("Spreadsheets", &["xlsx", "xlsm", "xls", "xlsb", "ods", "csv", "tsv", "txt", "json"])
                .add_filter("Excel Workbook", &["xlsx", "xlsm"])
                .add_filter("Excel 97-2003 Workbook (import)", &["xls"])
                .add_filter("Excel Binary Workbook (data import)", &["xlsb"])
                .add_filter("OpenDocument Spreadsheet (data import)", &["ods"])
                .add_filter("CSV", &["csv"])
                .pick_file()
                .and_then(|p| p.to_str().map(str::to_string))
        })),
        pick_picture: Some(Box::new(|| {
            rfd::FileDialog::new()
                .add_filter("Pictures (PNG, JPEG)", &["png", "jpg", "jpeg"])
                .pick_file()
                .and_then(|p| p.to_str().map(str::to_string))
        })),
        pick_save: Some(Box::new(|suggested: &str| {
            let path = std::path::Path::new(suggested);
            let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Book1").to_string();
            // The suggested name's type (an export asks for .pdf, .csv or .html) comes first.
            const TYPES: [(&str, &str); 4] =
                [("Excel Workbook (.xlsx)", "xlsx"), ("CSV UTF-8 (.csv)", "csv"), ("Web Page (.html)", "html"), ("PDF (.pdf)", "pdf")];
            let ext = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).filter(|e| TYPES.iter().any(|(_, x)| x == e));
            let ext = ext.unwrap_or_else(|| "xlsx".to_string());
            let mut dialog = rfd::FileDialog::new().set_file_name(format!("{stem}.{ext}"));
            for (label, x) in TYPES.iter().filter(|(_, x)| *x == ext).chain(TYPES.iter().filter(|(_, x)| *x != ext)) {
                dialog = dialog.add_filter(*label, &[*x]);
            }
            dialog.save_file().and_then(|p| p.to_str().map(str::to_string))
        })),
        open_url: Some(Box::new(|url: &str| open_with_system(url))),
        printers: Some(print::discover()),
        print_native: Some(print::submit()),
        // The renderer is picked before the window exists, so the Options page reads and writes
        // the file the next start reads, and shows what this run got (#76).
        renderer: Some(cella_ui_egui::RendererService {
            choice: Box::new(move || {
                choice_of.lock().map(|shared| shared.settings.choice.key().to_string()).unwrap_or_else(|_| renderer::Choice::Auto.key().to_string())
            }),
            set: Box::new(move |key: &str| {
                if !prefs_enabled() {
                    return Err("this run keeps no preferences (CELLA_NO_PREFS)".to_string());
                }
                let choice = renderer::Choice::from_key(key).ok_or_else(|| format!("unknown renderer `{key}`"))?;
                let dir = config_dir().ok_or_else(|| "no settings folder".to_string())?;
                let mut shared = set_to.lock().map_err(|_| "the renderer settings are unavailable".to_string())?;
                shared.settings.choice = choice;
                shared.settings.save(&dir).map_err(|e| format!("renderer.json: {e}"))
            }),
            current: Box::new(move || current_of.lock().map(|shared| shared.current.clone()).unwrap_or_default()),
        }),
        ..Default::default()
    }
}

/// Opens a URL or file with the system's default application.
fn open_with_system(target: &str) {
    // Last line of defence behind `link.open` and the click prompt: the system only ever gets
    // http, https and mailto addresses.
    let cella_engine::links::LinkKind::External(target) = cella_engine::links::classify(target) else {
        log::warn!("refused to open {target:?}: only http, https and mailto links are opened");
        return;
    };
    let target = target.as_str();
    let cmd = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(windows) {
        "explorer"
    } else {
        "xdg-open"
    };
    if let Err(e) = std::process::Command::new(cmd).arg(target).spawn() {
        log::warn!("{cmd} {target}: {e}");
    }
}

fn icon() -> Option<egui::IconData> {
    #[cfg(target_os = "macos")]
    let bytes = include_bytes!("../../../assets/app-icon/cella-macos-512.png");
    #[cfg(not(target_os = "macos"))]
    let bytes = include_bytes!("../../../assets/app-icon/hicolor/256x256/apps/io.github.matt-qwq.cella.png");
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    Some(egui::IconData { width: img.width(), height: img.height(), rgba: img.into_raw() })
}

/// The display backend winit actually selected, from the real display handle
/// (env vars can lie: WAYLAND_SOCKET may be consumed before we read them, and
/// empty strings do not mean what winit thinks they mean).
fn display_backend(cc: &eframe::CreationContext) -> cella_ui_egui::DisplayBackend {
    use raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
    match cc.display_handle() {
        Ok(handle) => match handle.as_raw() {
            RawDisplayHandle::Xlib(_) | RawDisplayHandle::Xcb(_) => cella_ui_egui::DisplayBackend::X11,
            RawDisplayHandle::Wayland(_) => cella_ui_egui::DisplayBackend::Wayland,
            _ => cella_ui_egui::DisplayBackend::Other,
        },
        Err(_) => cella_ui_egui::DisplayBackend::Other,
    }
}

fn main() -> eframe::Result<()> {
    // First, so the panic hook and every start-up warning are recorded (`logging`).
    let logger = logging::install();
    // Commands catch their panics (`Session::execute`), but the default hook only prints to
    // standard error; this one sends every panic, caught or not, to the log file too, with a
    // backtrace when RUST_BACKTRACE is set.
    std::panic::set_hook(Box::new(|info| {
        let trace = std::backtrace::Backtrace::capture();
        let report = if trace.status() == std::backtrace::BacktraceStatus::Captured {
            format!("internal error: {info}\n{trace}")
        } else {
            format!("internal error: {info}")
        };
        // Standard error and the log file; standard error alone when RUST_LOG turned errors off.
        if log::log_enabled!(log::Level::Error) {
            log::error!("{report}");
        } else {
            // `eprintln!` panics on a broken stderr pipe, and a panic inside the panic hook aborts.
            let _ = std::io::Write::write_fmt(&mut std::io::stderr(), format_args!("cella: {report}\n"));
        }
    }));
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("Cella {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let mut control_port: Option<u16> = std::env::var("CELLA_CONTROL_PORT").ok().and_then(|p| p.parse().ok());
    let mut sample: Option<String> = None;
    let mut files: Vec<String> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--control" => {
                i += 1;
                control_port = args.get(i).and_then(|p| p.parse().ok());
            }
            "--sample" => {
                i += 1;
                sample = Some(args.get(i).cloned().unwrap_or_else(|| "sales".into()));
            }
            a if a.starts_with("-psn_") => {}
            a => files.push(a.to_string()),
        }
        i += 1;
    }
    // The log file lives in the settings folder, next to the preferences; opened after the
    // arguments, so `--version` leaves no file behind. Records logged until now are written to it
    // first. Runs without preferences (agents' test runs) log to standard error only, so they
    // don't rotate away the user's own logs.
    if let Some(logger) = logger {
        match log_dir().filter(|_| prefs_enabled()) {
            Some(dir) => match logger.attach_dir(&dir) {
                Ok(path) => log::info!("Cella {}, log file {}", env!("CARGO_PKG_VERSION"), path.display()),
                // Standard error only by now (`attach_dir` gave up on the file); unlike `eprintln!`, never panics.
                Err(e) => log::warn!("no log file: {e}"),
            },
            None => logger.no_file(),
        }
    }
    // The preferences come first: they decide the UI language, and the Normal style of the blank
    // workbook created below (等线 on a Chinese install, as Excel's own default is).
    // The renderer is chosen before the window exists: its saved choice and the marker a run that
    // died left behind are read here. `CELLA_NO_PREFS` runs keep no files at all.
    let prefs_dir = if prefs_enabled() { config_dir() } else { None };
    let renderer_settings = renderer::Settings::load(prefs_dir.as_deref());
    let crashed_backend = if prefs_enabled() { renderer::Marker::load(prefs_dir.as_deref()).map(|m| m.backend) } else { None };
    let renderer_handle: RendererHandle =
        std::sync::Arc::new(std::sync::Mutex::new(RendererShared { settings: renderer_settings.clone(), current: String::new() }));
    let mut app = SheetApp::new(Session::new(), services(renderer_handle.clone()));
    app.watch_desktop_theme();
    let control_port = control_port;
    load_prefs(&mut app);
    if let Some(s) = &sample
        && let Err(e) = app.session.execute("file.new", json!({"sample": s}))
    {
        log::warn!("sample {s}: {e}");
    }
    if app.session.documents().is_empty() {
        app.session.new_workbook();
    }
    app.after_engine(); // Show the sample's warnings before the window opens.
    // Files named on the command line (a double-click on Windows and Linux) open as File › Open
    // opens them: a password-protected one asks for its password, and errors are shown, not
    // only logged. Each replaces the untouched blank Book1, as a file opened from Finder does.
    for f in &files {
        app.open_path(f);
    }
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Cella")
        .with_inner_size([1440.0, 900.0])
        .with_min_inner_size([640.0, 420.0])
        .with_app_id("io.github.matt-qwq.cella")
        .with_drag_and_drop(true);
    // Who draws the window's frame is the library's decision, not this entry point's: macOS gets
    // the caption band with the app's strip inside it, Linux the app's own frame from the first
    // frame (a system caption the app cannot match is what #54 was), Windows its own caption.
    viewport = cella_ui_egui::chrome::viewport(viewport);
    if let Some(i) = icon() {
        viewport = viewport.with_icon(i);
    }
    // Maximized on every start; the saved size is where a restore returns to.
    let window_state = load_window();
    viewport = window_state.apply(viewport);
    let options = native_options(viewport);
    // Before eframe creates the wgpu instance: Windows starts on DirectX 12, or OpenGL when
    // DirectX 12 has no GPU driver, and never touches Vulkan unless asked (see graphics.rs).
    #[cfg(target_os = "windows")]
    let backend_override = eframe::wgpu::Backends::from_env();
    // The saved choice, moved off the backend a run that never exited was drawing with — only when
    // the choice is Automatic (see graphics::plan).
    #[cfg(target_os = "windows")]
    let (options, first_backends) = {
        let mut configured = options;
        let plan = graphics::configure(&mut configured, renderer_settings.choice, crashed_backend, backend_override);
        (configured, plan.backends)
    };
    #[cfg(target_os = "windows")]
    let retry_options = options.clone();
    // Registered before the event loop starts, so it catches the Finder event that launched us as
    // well as later ones. Lives until the event loop returns; the app creator only borrows it.
    #[cfg(target_os = "macos")]
    let apple_events = apple_events::AppleEvents::install();
    #[cfg(target_os = "macos")]
    let apple_events = &apple_events;
    // The app waits here until a start gets as far as creating it; a start that fails before
    // (no graphics adapter, device or surface) leaves it here for the next attempt.
    let pending = std::cell::Cell::new(Some(app));
    let run = |options: eframe::NativeOptions| {
        eframe::run_native(
            "Cella",
            options,
            Box::new(|cc| {
                let Some(mut app) = pending.take() else {
                    return Err("the app was already created".into());
                };
                let backend = display_backend(cc);
                if let Some(spot) = cella_ui_egui::x11_ime_spot_for_backend(backend) {
                    app.x11_ime_spot = spot;
                }
                if let Some(wayland) = cella_ui_egui::wayland_ime_for_backend(backend) {
                    app.wayland_ime = wayland;
                }
                // Catalog the machine's fonts before the first frame: without the catalog no
                // workbook font is ever bound, so a file set in 宋体 drew in a substitute family and
                // its bold and italic fell back to Latin faces with no Chinese glyphs.
                cella_ui_egui::fonts::start_scan();
                SheetApp::setup_context_for_language(&cc.egui_ctx, app.ui.dark, app.ui.language);
                // What this run actually draws with, from the adapter wgpu selected: logged, shown
                // by the Options page, and written as the marker the next start reads as "the last
                // run died" when it is still there (#76). Nothing here may stop a start.
                let mut started_backend: Option<renderer::Choice> = None;
                if let Some(state) = cc.wgpu_render_state.as_ref() {
                    let info = state.adapter.get_info();
                    let name = format!("{:?}", info.backend);
                    log::info!(
                        "renderer: {name} adapter {:?} (vendor 0x{:04x}, device 0x{:04x}, driver {:?} {:?})",
                        info.name,
                        info.vendor,
                        info.device,
                        info.driver,
                        info.driver_info
                    );
                    if let Ok(mut shared) = renderer_handle.lock() {
                        // The interface shows the product name ("DirectX 12 · AMD Radeon…"), the
                        // log keeps wgpu's own spelling.
                        shared.current = format!("{} · {}", cella_ui_egui::backend_label(&name.to_ascii_lowercase()), info.name);
                    }
                    started_backend = renderer::choice_of_backend(&name);
                    if let (Some(dir), Some(choice)) = (prefs_dir.as_deref(), started_backend)
                        && let Err(e) = renderer::Marker::write(dir, choice)
                    {
                        log::warn!("renderer: no session marker: {e}");
                    }
                }
                if let (Some(crashed), Some(started)) = (crashed_backend, started_backend) {
                    log::warn!("renderer: the last run did not close (it was on {}); this one is on {}", crashed.key(), started.key());
                    app.after_unclean_exit(crashed.key(), started.key());
                }
                if let Some(port) = control_port {
                    match control_server::start(port, cc.egui_ctx.clone()) {
                        Ok(rx) => {
                            app.control_rx = Some(rx);
                            app.control_port = Some(port);
                        }
                        Err(e) => log::error!("control channel on port {port}: {e}"),
                    }
                }
                Ok(Box::new(App {
                    sheet: app,
                    frame_stats: std::env::var_os("CELLA_FRAME_STATS").map(|_| FrameStats::default()),
                    window: window_state.clone(),
                    start_maximized: true,
                    #[cfg(target_os = "macos")]
                    menu: None,
                    #[cfg(target_os = "macos")]
                    events: apple_events.connect(&cc.egui_ctx),
                }))
            }),
        )
    };
    let result = run(options);
    // A graphics error before the app existed: start once more with the other backend (eframe
    // reuses its event loop for the second run). Errors after that, or from winit, are returned.
    #[cfg(target_os = "windows")]
    let result = if let Err(eframe::Error::Wgpu(e)) = &result
        && let Some(app) = pending.take()
        && let Some(backends) = graphics::fallback_backends(backend_override, first_backends)
    {
        log::error!("graphics: the renderer didn't start on {first_backends:?} ({e}); trying {backends:?}");
        pending.set(Some(app));
        let mut options = retry_options;
        graphics::configure_backends(&mut options, backends);
        run(options)
    } else {
        result
    };
    // A run that quits on purpose clears the marker, so the next start is not read as a crash.
    if result.is_ok()
        && let Some(dir) = prefs_dir.as_deref()
    {
        renderer::Marker::clear(dir);
    }
    result
}

/// The window options every native start uses.
///
/// The surface asks for **one frame in flight** instead of eframe's default of two. A spreadsheet's
/// GPU work is a few megabytes of shapes, so the CPU is never the bottleneck, and two queued frames
/// put a second frame of delay between a keystroke and the glyph — ~33 ms at 60 Hz, which is the
/// "typing feels laggy" report the feel round starts from (`docs/feel.md`, F1). egui-wgpu calls this
/// `LOW_LATENCY` and recommends it for GUIs with little GPU work; the renderer choice and its
/// crash fallback are untouched (they are `wgpu_setup`, this is `surface`).
fn native_options(viewport: egui::ViewportBuilder) -> eframe::NativeOptions {
    let mut options = eframe::NativeOptions { viewport, ..Default::default() };
    options.wgpu_options.surface = eframe::SurfaceConfig::LOW_LATENCY;
    options
}

#[cfg(test)]
mod latency_tests {
    /// The window asks for one frame in flight: the second queued frame is a frame of typing
    /// latency and buys nothing on a spreadsheet's GPU work.
    #[test]
    fn the_window_asks_for_one_frame_in_flight() {
        let options = super::native_options(egui::ViewportBuilder::default());
        assert_eq!(options.wgpu_options.surface.desired_maximum_frame_latency, Some(1));
    }
}

#[cfg(test)]
mod packaging_tests {
    use cella_engine::io::FileKind;

    /// The text between `start` and `end` that follows each `marker` in `text`, sorted (e.g. the
    /// `xlsb` in `Classes\.xlsb\OpenWithProgids`).
    fn extensions(text: &str, marker: &str, start: &str, end: char) -> Vec<String> {
        let mut v: Vec<String> = text.split(marker).skip(1).filter_map(|s| s.split_once(start)?.1.split(end).next()).map(str::to_string).collect();
        v.sort();
        v
    }

    /// macOS Open With (`CFBundleDocumentTypes`) offers Cella for the same files as Windows
    /// Open with, and Cella opens each of them. #321 added `.xlsb` and `.ods` on Windows and
    /// Linux only.
    #[test]
    fn macos_and_windows_offer_the_same_file_types() {
        let plist = include_str!("../../../packaging/macos/Info.plist.in");
        let wxs = include_str!("../../../packaging/windows/cella.wxs");
        let mac = extensions(plist, "<key>CFBundleTypeExtensions</key>", "<string>", '<');
        let win = extensions(wxs, "Key=\"Software\\Classes\\.", "", '\\');
        assert!(mac.iter().any(|e| e == "xlsx"), "Info.plist.in extensions not found: {mac:?}");
        assert_eq!(mac, win);
        for ext in &mac {
            assert!(FileKind::from_path(&format!("book.{ext}")).is_some(), "Cella doesn't open .{ext}");
        }
    }
}
