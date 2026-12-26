//! File tab Backstage view (#174): a full-window page that replaces the ribbon, formula bar, grid
//! and sheet tabs until Esc or the back arrow returns to the sheet.
//!
//! A navigation column on the left picks a page (Home, New, Open, Info, Save As, Print, Export,
//! Options, Account); Save and Close act at once. Every action runs an existing command through
//! [`SheetApp::run`] or an existing dialog through [`SheetApp::open_dialog`]; the state here is
//! UI-only and never saved. Recent workbooks are listed by path, with when each was last changed:
//! that is asked of the file system on a thread of its own, never while drawing, and only the
//! files' metadata is read. No workbook is opened until the user picks one.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use egui::{Align2, Color32, Key, Modifiers, Rect, RichText, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use serde_json::{Value as Json, json};

use crate::SheetApp;
use crate::i18n::{self, Language};
use crate::icons::{self, Icon};
use crate::theme::{self, Tokens};

/// Width of the navigation column.
const NAV_W: f32 = 196.0;
/// Width of the content column (pages are left-aligned like a document, not stretched).
const CONTENT_W: f32 = 760.0;
/// Height of a page row in the navigation column.
const NAV_ROW_H: f32 = 32.0;
/// Height of the back row, fixed above the pages' scroll area.
const NAV_BACK_H: f32 = 36.0;
/// Inset of the rows from the column's left edge.
const NAV_INSET: f32 = 2.0;
/// Air kept right of every row, so a scroll bar never covers its end.
const NAV_GUTTER: f32 = 14.0;
/// The one row width: it does not move when the pages' scroll bar appears.
const NAV_ROW_W: f32 = NAV_W - NAV_INSET - NAV_GUTTER;
/// Height of the separator row between Open and Info.
const NAV_SEP_H: f32 = 19.0;
/// Air between the last page row and Account/Options in a short window that has no room to spare.
const NAV_BOTTOM_GAP: f32 = 8.0;

/// A Backstage page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Home,
    New,
    Open,
    Info,
    SaveAs,
    Print,
    Export,
    Options,
    Account,
}

impl Page {
    pub const ALL: [Page; 9] = [Page::Home, Page::New, Page::Open, Page::Info, Page::SaveAs, Page::Print, Page::Export, Page::Options, Page::Account];

    /// The id `ui.backstage` and `ui.dialog {"name": "backstage", "page": …}` take.
    pub fn id(self) -> &'static str {
        match self {
            Page::Home => "home",
            Page::New => "new",
            Page::Open => "open",
            Page::Info => "info",
            Page::SaveAs => "saveAs",
            Page::Print => "print",
            Page::Export => "export",
            Page::Options => "options",
            Page::Account => "account",
        }
    }

    pub fn parse(id: &str) -> Option<Page> {
        let id = id.trim();
        Page::ALL.into_iter().find(|p| p.id().eq_ignore_ascii_case(id))
    }

    /// English label (navigation entry and page heading); translated when drawn.
    pub fn label(self) -> &'static str {
        match self {
            Page::Home => "Home",
            Page::New => "New",
            Page::Open => "Open",
            Page::Info => "Info",
            Page::SaveAs => "Save As",
            Page::Print => "Print",
            Page::Export => "Export",
            Page::Options => "Options",
            Page::Account => "Account",
        }
    }

    fn icon(self) -> Icon {
        match self {
            Page::Home => Icon::Home,
            Page::New => Icon::NewFile,
            Page::Open => Icon::OpenFolder,
            Page::Info => Icon::Info,
            Page::SaveAs => Icon::Save,
            Page::Print => Icon::Print,
            Page::Export => Icon::Share,
            Page::Options => Icon::Settings,
            Page::Account => Icon::Info,
        }
    }
}

/// Document properties shown on the Info page: (`file.properties` key, label).
const PROPERTIES: [(&str, &str); 6] = [
    ("title", "Title"),
    ("subject", "Subject"),
    ("author", "Author"),
    ("company", "Company"),
    ("keywords", "Keywords"),
    ("description", "Description"),
];

/// The open Backstage view.
#[derive(Clone, Debug)]
pub struct Backstage {
    pub page: Page,
    /// Info: property drafts while a field is being edited (committed when it loses focus).
    props: [String; 6],
    /// Print: the whole workbook rather than the active sheet.
    pub print_all: bool,
    /// Print: fit each sheet on one page.
    pub fit_to_page: bool,
    /// Print: the previewed page (0-based).
    preview_page: usize,
    /// Print: the preview for (document, revision, whole workbook, fit to page).
    preview: Option<((u64, u64, bool, bool), Json)>,
    /// Save As: the chosen file type (an extension from [`SAVE_TYPES`]).
    pub save_format: &'static str,
    /// Home and Open: when the recent workbooks were last changed.
    recent: RecentFiles,
    /// This frame the pointer went down on a navigation entry; a page field that loses focus to
    /// that press must keep its draft instead of committing it under the navigation.
    pub(crate) nav_press: bool,
    /// The page row the list last revealed. A different page asks for one scroll into view; the
    /// wheel keeps its place every frame after that.
    revealed: Option<Page>,
}

/// Save As file types: (extension, label). The first is the workbook itself; the others are
/// exports that leave the workbook's own file and unsaved state alone.
pub const SAVE_TYPES: [(&str, &str); 4] =
    [("xlsx", "Excel Workbook (*.xlsx)"), ("csv", "CSV UTF-8 (Comma delimited) (*.csv)"), ("html", "Web Page (*.html)"), ("pdf", "PDF (*.pdf)")];

impl Backstage {
    pub fn new(page: Page) -> Backstage {
        Backstage {
            page,
            props: Default::default(),
            print_all: false,
            fit_to_page: false,
            preview_page: 0,
            preview: None,
            save_format: "xlsx",
            recent: RecentFiles::default(),
            nav_press: false,
            revealed: None,
        }
    }
}

/// What a click asked for, applied after drawing.
#[derive(Default)]
struct Outcome {
    close: bool,
    page: Option<Page>,
    /// File › Save was pressed: run it after the page has committed a focused field on blur.
    save: Option<u64>,
    /// File › Close was pressed: run it after that same write-back.
    close_file: Option<u64>,
}

/// Draws the Backstage view in place of the ribbon, formula bar, grid and sheet tabs.
pub fn show(app: &mut SheetApp, ui: &mut Ui) {
    let Some(mut bs) = app.backstage.take() else { return };
    let ctx = ui.ctx().clone();
    // Esc inside a text field leaves the field; it closes the view only from outside one.
    let typing = ctx.text_edit_focused();
    // A page's combo list is a popup that closes itself while the page draws, so ask before the
    // pages are drawn: this frame's Esc belongs to that layer, not to the whole File view.
    let popup_open = egui::Popup::is_any_open(&ctx);
    let t = Tokens::get(&ctx);
    let lang = app.ui.language;
    let mut out = Outcome::default();
    // A page body that loses focus to a pressed navigation entry must keep its draft instead of
    // committing it: this frame's press is navigation, not a click elsewhere on the page.
    bs.nav_press = false;
    // A newly opened or newly selected page scrolls its row into view once. After that the wheel
    // owns the offset: re-revealing every frame would fight the user's scroll.
    let reveal = (bs.revealed != Some(bs.page)).then_some(bs.page);
    bs.revealed = Some(bs.page);
    let nav = egui::Panel::left("backstage_nav")
        .exact_size(NAV_W)
        .resizable(false)
        .frame(egui::Frame::NONE.fill(t.ribbon).inner_margin(egui::Margin { left: NAV_INSET as i8, right: 0, top: 4, bottom: 12 }))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            // The way out is fixed above the pages, not part of their scroll.
            if nav_back(ui, &mut bs.nav_press, Icon::Back, lang.tr("Back to worksheet"), t.text).clicked() {
                out.close = true;
            }
            let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
            ui.painter().hline(line.left() - NAV_INSET..=line.right(), line.center().y, Stroke::new(1.0, t.separator));
            ui.add_space(8.0);
            let list_h = ui.available_height();
            egui::ScrollArea::vertical().id_salt("backstage_nav_pages").auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let top = ui.cursor().top();
                for page in [Page::Home, Page::New, Page::Open] {
                    if nav_entry(ui, Some(&mut bs.nav_press), page.icon(), lang.tr(page.label()), bs.page == page, t.text_dim, reveal == Some(page))
                        .clicked()
                    {
                        out.page = Some(page);
                    }
                }
                nav_separator(ui);
                if nav_entry(
                    ui,
                    Some(&mut bs.nav_press),
                    Page::Info.icon(),
                    lang.tr("Info"),
                    bs.page == Page::Info,
                    t.text_dim,
                    reveal == Some(Page::Info),
                )
                .clicked()
                {
                    out.page = Some(Page::Info);
                }
                // Save, Save As and Close are not "leaving the page": a focused Info field writes
                // its draft on that blur, and Save/Close wait for it below (see the deferral after
                // the page is drawn). Their own actions must not run before that write.
                if nav_entry(ui, None, Icon::Save, lang.tr("Save"), false, t.text_dim, false).clicked() {
                    out.save = app.session.active().map(|d| d.uid);
                }
                if nav_entry(ui, None, Page::SaveAs.icon(), lang.tr("Save As"), bs.page == Page::SaveAs, t.text_dim, reveal == Some(Page::SaveAs))
                    .clicked()
                {
                    out.page = Some(Page::SaveAs);
                }
                for page in [Page::Print, Page::Export] {
                    if nav_entry(ui, Some(&mut bs.nav_press), page.icon(), lang.tr(page.label()), bs.page == page, t.text_dim, reveal == Some(page))
                        .clicked()
                    {
                        out.page = Some(page);
                    }
                }
                if nav_entry(ui, None, Icon::Close, lang.tr("Close"), false, t.text_dim, false).clicked() {
                    out.close_file = app.session.active().map(|d| d.uid);
                }
                // A tall window keeps Account above Options at the bottom; a short one lets
                // them follow the list through the same scroll area.
                let used = ui.cursor().top() - top;
                let filler = (list_h - used - NAV_BOTTOM_GAP - 2.0 * NAV_ROW_H).max(0.0).floor();
                ui.add_space(filler + NAV_BOTTOM_GAP);
                for page in [Page::Account, Page::Options] {
                    if nav_entry(ui, Some(&mut bs.nav_press), page.icon(), lang.tr(page.label()), bs.page == page, t.text_dim, reveal == Some(page))
                        .clicked()
                    {
                        out.page = Some(page);
                    }
                }
            });
        });
    // The white column and the page share a surface: one hairline is what separates them.
    ui.painter().vline(nav.response.rect.right() - 0.5, nav.response.rect.y_range(), Stroke::new(1.0, t.separator));
    egui::CentralPanel::default().frame(egui::Frame::NONE.fill(t.ribbon)).show(ui, |ui| {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            egui::Frame::NONE.inner_margin(egui::Margin { left: 44, right: 32, top: 26, bottom: 32 }).show(ui, |ui| {
                // Cap the document column; never widen a narrow page to it. `set_max_width`
                // also moves the child's maximum, so asking for CONTENT_W alone would hand a
                // 640 px window a 760 px page and push fields and the recent list off screen.
                let page_w = ui.available_width().min(CONTENT_W);
                ui.set_max_width(page_w);
                ui.label(RichText::new(lang.tr(bs.page.label())).font(theme::ui_bold(16.0)).color(t.text));
                ui.add_space(18.0);
                match bs.page {
                    Page::Home => home(app, ui, &mut bs, &mut out),
                    Page::New => new_page(app, ui, &mut out),
                    Page::Open => open_page(app, ui, &mut bs, &mut out),
                    Page::Info => info(app, ui, &mut bs),
                    Page::SaveAs => save_as(app, ui, &mut bs, &mut out),
                    Page::Print => print(app, ui, &mut bs, &mut out),
                    Page::Export => export(app, ui, &mut out),
                    Page::Options => options(app, ui),
                    Page::Account => account(app, ui),
                }
            });
        });
    });
    // A focused Info field has written its draft through `file.properties` by now, because Save,
    // Save As and Close did not claim the blur as navigation. Run their file action afterwards, on
    // the document the click named, so Save writes the new value and Close asks about it.
    if let Some(uid) = out.save
        && app.session.active().is_some_and(|d| d.uid == uid)
    {
        save(app, &mut out);
    }
    if let Some(uid) = out.close_file
        && app.session.active().is_some_and(|d| d.uid == uid)
        && app.commit_edit(0, 0, false, false)
    {
        app.run_or_alert("file.close", json!({}));
        out.close = true;
    }
    if !typing && app.dialog.is_none() && app.message.is_none() && !popup_open && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        out.close = true;
    }
    if let Some(page) = out.page {
        bs.page = page;
    }
    // A command run from a page may itself have opened (or replaced) the view; keep that.
    if out.close {
        app.backstage = None;
    } else if app.backstage.is_none() {
        app.backstage = Some(bs);
    }
}

/// Save: saves a workbook that has a file and returns to the sheet; a new workbook goes to the
/// Save As page first, like Excel's.
fn save(app: &mut SheetApp, out: &mut Outcome) {
    if !app.commit_edit(0, 0, false, false) {
        return;
    }
    if app.session.active().is_some_and(|d| d.path.is_some()) {
        app.run_or_alert("file.save", json!({}));
        out.close = true;
    } else {
        out.page = Some(Page::SaveAs);
    }
}

// ---------------------------------------------------------------- navigation

/// Draws one row inside the pages' scroll area. `reveal` brings a newly opened page's row into
/// view once; keyboard focus follows itself every time either way. `nav_press` is `None` for Save,
/// Save As and Close: their blur is a normal commit, not a page exit.
fn nav_entry(ui: &mut Ui, nav_press: Option<&mut bool>, icon: Icon, label: &str, selected: bool, icon_ink: Color32, reveal: bool) -> egui::Response {
    let resp = nav_item(ui, icon, label, selected, icon_ink, NAV_ROW_H);
    // Same-frame press+release (a synthetic click, or a touch) clears the down flag before the
    // page body draws; a click on a page entry is navigation either way, so a focused draft is
    // kept. Save, Save As and Close are not navigation: their blur commits normally.
    if let Some(nav_press) = nav_press {
        *nav_press |= resp.is_pointer_button_down_on() || resp.clicked();
    }
    if reveal || resp.gained_focus() {
        resp.scroll_to_me(None);
    }
    resp
}

/// The fixed Back row, a little taller and above the scroll area. It is always visible, so it only
/// takes the pointer press that cancels a page draft; there is nothing in the list to scroll to.
fn nav_back(ui: &mut Ui, nav_press: &mut bool, icon: Icon, label: &str, icon_ink: Color32) -> egui::Response {
    let resp = nav_item(ui, icon, label, false, icon_ink, NAV_BACK_H);
    *nav_press |= resp.is_pointer_button_down_on() || resp.clicked();
    resp
}

/// A navigation row. The current page is a light wash with a 2 px locator line; hover and keyboard
/// focus are drawn on top of that, so "where I am", "what the pointer is on" and "where Tab is" each
/// read as their own state.
fn nav_item(ui: &mut Ui, icon: Icon, label: &str, selected: bool, icon_ink: Color32, height: f32) -> egui::Response {
    let t = Tokens::get(ui.ctx());
    let width = ui.available_width().clamp(0.0, NAV_ROW_W);
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, label));
    // The wash sits one pixel inside the row, as it does in the design.
    let fill = Rect::from_min_max(pos2(rect.left(), rect.top() + 1.0), pos2(rect.right(), rect.bottom() - 1.0));
    let p = ui.painter();
    if selected {
        p.rect_filled(fill, 4.0, t.accent_soft);
        p.rect_filled(Rect::from_min_size(fill.min, vec2(2.0, fill.height())), 0.0, t.accent);
        if resp.hovered() && !resp.has_focus() {
            p.rect_stroke(fill, 4.0, Stroke::new(1.0, t.accent), StrokeKind::Inside);
        }
    } else if resp.hovered() {
        p.rect_filled(fill, 4.0, if resp.is_pointer_button_down_on() { t.pressed } else { t.hover });
    }
    if resp.has_focus() {
        p.rect_stroke(fill.shrink(1.0), 3.0, Stroke::new(2.0, t.accent), StrokeKind::Inside);
    }
    icons::paint(p, Rect::from_center_size(pos2(rect.left() + 18.0, rect.center().y), vec2(17.0, 17.0)), icon, icon_ink);
    let ink = p.with_clip_rect(Rect::from_min_max(rect.min, pos2(rect.right() - 4.0, rect.bottom())).intersect(p.clip_rect()));
    ink.text(pos2(rect.left() + 36.0, rect.center().y), Align2::LEFT_CENTER, label, theme::ui_font(14.0), t.text);
    resp
}

fn nav_separator(ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    let width = ui.available_width().clamp(0.0, NAV_ROW_W);
    let (rect, _) = ui.allocate_exact_size(vec2(width, NAV_SEP_H), Sense::hover());
    let y = rect.center().y;
    ui.painter().line_segment([pos2(rect.left() + 14.0, y), pos2(rect.right() - 6.0, y)], Stroke::new(1.0, t.separator));
}

// ---------------------------------------------------------------- shared pieces

fn section(ui: &mut Ui, lang: Language, title: &str) {
    let t = Tokens::get(ui.ctx());
    ui.add_space(6.0);
    ui.label(RichText::new(lang.tr(title)).font(theme::ui_bold(15.0)).color(t.text));
    ui.add_space(8.0);
}

fn dim(ui: &mut Ui, text: &str) {
    let t = Tokens::get(ui.ctx());
    ui.label(RichText::new(text).font(theme::ui_font(12.5)).color(t.text_dim));
}

/// A new-workbook tile: a small sheet drawn in code over its name.
fn tile(ui: &mut Ui, label: &str, sample: Option<usize>) -> egui::Response {
    let t = Tokens::get(ui.ctx());
    let (rect, resp) = ui.allocate_exact_size(vec2(150.0, 140.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let p = ui.painter();
    let thumb = Rect::from_min_size(rect.min, vec2(rect.width(), 104.0));
    p.rect_filled(thumb, 4.0, t.grid_bg);
    // The hairline greys with the rest of the chrome (ribbon_border is all but invisible on a
    // dark page); hover still draws the accent.
    let edge = if resp.hovered() { Stroke::new(2.0, t.accent) } else { Stroke::new(1.0, t.separator) };
    let inner = thumb.shrink(10.0);
    let (rows, cols) = (7, 4);
    let (rh, cw) = (inner.height() / rows as f32, inner.width() / cols as f32);
    if let Some(i) = sample {
        // A header band and a few "values" so each sample reads differently from a blank book.
        p.rect_filled(Rect::from_min_size(inner.min, vec2(inner.width(), rh)), 0.0, t.accent_soft);
        for r in 1..rows {
            let len = ((r * (i + 2) * 7 + i * 3) % 10) as f32 / 10.0;
            let bar = Rect::from_min_size(
                pos2(inner.left() + cw + 3.0, inner.top() + r as f32 * rh + 3.0),
                vec2((cw * 3.0 - 6.0) * (0.25 + 0.75 * len), rh - 6.0),
            );
            p.rect_filled(bar, 1.0, t.accent.gamma_multiply(0.75));
        }
    }
    for r in 0..=rows {
        let y = inner.top() + r as f32 * rh;
        p.line_segment([pos2(inner.left(), y), pos2(inner.right(), y)], Stroke::new(1.0, t.gridline));
    }
    for c in 0..=cols {
        let x = inner.left() + c as f32 * cw;
        p.line_segment([pos2(x, inner.top()), pos2(x, inner.bottom())], Stroke::new(1.0, t.gridline));
    }
    p.rect_stroke(thumb, 4.0, edge, StrokeKind::Inside);
    let galley = p.layout(label.to_string(), theme::ui_font(12.5), t.text, rect.width());
    p.galley(pos2(rect.left(), thumb.bottom() + 6.0), galley, t.text);
    resp
}

/// Blank workbook and the built-in samples.
fn new_tiles(app: &mut SheetApp, ui: &mut Ui, out: &mut Outcome) {
    let lang = app.ui.language;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(18.0, 14.0);
        if tile(ui, lang.tr("Blank workbook"), None).clicked() {
            app.run_or_alert("file.new", json!({}));
            out.close = true;
        }
        for (i, (name, title)) in cella_engine::sample::SAMPLES.iter().enumerate() {
            // The template's name is chrome; the workbook it builds keeps its own title.
            if tile(ui, lang.tr(title), Some(i)).clicked() {
                app.run_or_alert("file.new", json!({"sample": name}));
                out.close = true;
            }
        }
    });
}

/// File name and folder of a recent path, split as text.
fn split_path(path: &str) -> (String, String) {
    let p = std::path::Path::new(path);
    let name = p.file_name().and_then(|n| n.to_str()).unwrap_or(path).to_string();
    let folder = p.parent().and_then(|f| f.to_str()).unwrap_or("").to_string();
    (name, folder)
}

/// Width of the column that tells when a recent workbook was last changed.
const MODIFIED_W: f32 = 150.0;

/// A recent line is measured whole only up to this many characters. Longer paths are elided by
/// their ends without ever being laid out whole, so a hostile recent list cannot make one frame
/// work or allocate by the path's length.
const FIT_CHARS: usize = 256;
/// Characters kept at the start of an overlong recent line.
const FIT_HEAD: usize = 64;
/// Characters kept at the end of an overlong recent line: an extension or a folder's last word.
const FIT_TAIL: usize = 24;
/// What replaces the middle of an overlong recent line.
const ELLIPSIS: &str = "…";

/// Where a folder first tells itself apart from one whose file name is the same: a character
/// index. None for a unique file name, or when the first difference lies beyond what one line can
/// ever show. The fitter keeps that position visible, wherever in the folder it is.
fn folder_focus(entries: &[(String, String, String)]) -> Vec<Option<usize>> {
    entries
        .iter()
        .enumerate()
        .map(|(i, (_, name, folder))| {
            let mut focus = None;
            for (j, (_, other, other_folder)) in entries.iter().enumerate() {
                if j == i || other.as_str() != name.as_str() {
                    continue;
                }
                if let Some(difference) = first_difference(folder, other_folder) {
                    focus = Some(focus.map_or(difference, |at: usize| at.min(difference)));
                }
            }
            focus
        })
        .collect()
}

/// The first character where two paths differ, or None when one is the other or the shared prefix
/// runs past the bound. Only a bounded prefix is compared, and no string is copied.
fn first_difference(a: &str, b: &str) -> Option<usize> {
    let mut a_chars = a.chars();
    let mut b_chars = b.chars();
    for i in 0..FIT_CHARS {
        match (a_chars.next(), b_chars.next()) {
            (Some(x), Some(y)) if x == y => {}
            (None, None) => return None,
            _ => return Some(i),
        }
    }
    None
}

/// Width of one line at the chrome's font, laid out the way it will be drawn.
fn text_width(painter: &egui::Painter, text: &str, font: &egui::FontId, color: Color32) -> f32 {
    painter.layout_no_wrap(text.to_string(), font.clone(), color).size().x
}

/// The characters of a short line, or None when it is longer than FIT_CHARS. The scan and the
/// vector stop at the bound, so an overlong path is never copied whole.
fn bounded_chars(text: &str) -> Option<Vec<char>> {
    let mut chars = Vec::new();
    for c in text.chars() {
        if chars.len() == FIT_CHARS {
            return None;
        }
        chars.push(c);
    }
    Some(chars)
}

/// A file name's extension with its dot, or an empty string when it has none.
fn file_extension(name: &str) -> &str {
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && !ext.is_empty() => &name[stem.len()..],
        _ => "",
    }
}

/// A line fitted into the available width with the middle replaced by an ellipsis.
///
/// The start and the end of the line survive, so a folder whose last character is what tells it
/// apart, and a file's extension, stay readable. Nothing is cut mid-character, and only a bounded
/// number of characters is read, laid out or returned. The tail is the ending that must survive
/// (an extension for a file name; empty for a folder).
fn fitted(painter: &egui::Painter, text: &str, font: &egui::FontId, color: Color32, width: f32, tail: &str) -> String {
    if width <= 0.0 {
        return String::new();
    }
    if text.chars().take(FIT_CHARS + 1).count() <= FIT_CHARS && text_width(painter, text, font, color) <= width {
        return text.to_string();
    }
    let (body, tail) = if tail.is_empty() {
        (text, "")
    } else {
        match text.strip_suffix(tail) {
            Some(body) => (body, tail),
            None => (text, ""),
        }
    };
    if tail.is_empty() {
        return elide_middle(painter, body, font, color, width);
    }
    let tail_w = text_width(painter, tail, font, color);
    let body_w = width - tail_w;
    if body_w <= text_width(painter, ELLIPSIS, font, color) {
        return if tail_w <= width { tail.to_string() } else { elide_middle(painter, tail, font, color, width) };
    }
    let line = format!("{}{}", elide_middle(painter, body, font, color, body_w), tail);
    if text_width(painter, &line, font, color) <= width { line } else { elide_middle(painter, text, font, color, width) }
}

/// The middle of a too-wide line replaced by an ellipsis, keeping its beginning and its end.
fn elide_middle(painter: &egui::Painter, text: &str, font: &egui::FontId, color: Color32, width: f32) -> String {
    if width <= 0.0 {
        return String::new();
    }
    let ell_w = text_width(painter, ELLIPSIS, font, color);
    if ell_w > width {
        return String::new();
    }
    // At most FIT_HEAD + FIT_TAIL characters are read: the line's ends are all that can show.
    let (head, tail): (Vec<char>, Vec<char>) = match bounded_chars(text) {
        Some(chars) => {
            let tail_len = FIT_TAIL.min(chars.len());
            let head_len = FIT_HEAD.min(chars.len() - tail_len);
            let head = chars.get(..head_len).unwrap_or(&[]).to_vec();
            let tail = chars.get(chars.len() - tail_len..).unwrap_or(&[]).to_vec();
            (head, tail)
        }
        None => {
            let head = text.chars().take(FIT_HEAD).collect();
            let mut tail: Vec<char> = text.chars().rev().take(FIT_TAIL).collect();
            tail.reverse();
            (head, tail)
        }
    };
    let render = |head: &[char], tail: &[char]| -> String {
        let mut line = String::with_capacity(head.len() + 1 + tail.len());
        line.extend(head.iter().copied());
        line.push_str(ELLIPSIS);
        line.extend(tail.iter().copied());
        line
    };
    // Keep at most 45 % of the width for the end: the extension and the telling character live
    // there, so the end is the part that must not be dropped.
    let end_budget = width * 0.45;
    let mut keep = tail.len();
    while keep > 0 {
        let Some(part) = tail.get(tail.len() - keep..) else { break };
        let part: String = part.iter().copied().collect();
        if text_width(painter, &part, font, color) <= end_budget {
            break;
        }
        keep -= 1;
    }
    let Some(tail) = tail.get(tail.len() - keep..) else { return ELLIPSIS.to_string() };
    let fits = |count: usize| -> bool {
        let Some(head) = head.get(..count) else { return false };
        text_width(painter, &render(head, tail), font, color) <= width
    };
    let mut lo = 0;
    let mut hi = head.len();
    while lo < hi {
        let mid = lo + (hi - lo).div_ceil(2);
        if fits(mid) {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    while lo > 0 && !fits(lo) {
        lo -= 1;
    }
    if !fits(lo) {
        return ELLIPSIS.to_string();
    }
    render(head.get(..lo).unwrap_or(&[]), tail)
}

/// The folder line under a recent workbook: the whole folder when it fits, otherwise fitted around
/// the character where same-name rows differ, so the telling character is never the part dropped.
fn fitted_folder(painter: &egui::Painter, text: &str, focus: Option<usize>, font: &egui::FontId, color: Color32, width: f32) -> String {
    let Some(focus) = focus else { return fitted(painter, text, font, color, width, "") };
    if width <= 0.0 {
        return String::new();
    }
    if text.chars().take(FIT_CHARS + 1).count() <= FIT_CHARS && text_width(painter, text, font, color) <= width {
        return text.to_string();
    }
    elide_around(painter, text, focus, font, color, width)
}

/// A too-wide line shown as a window around the character at focus, with an ellipsis on each side
/// that had to be dropped. The window grows both ways while it fits, so the difference keeps its
/// context; only a bounded window of the text is read, laid out or returned.
fn elide_around(painter: &egui::Painter, text: &str, focus: usize, font: &egui::FontId, color: Color32, width: f32) -> String {
    if width <= 0.0 {
        return String::new();
    }
    let ell_w = text_width(painter, ELLIPSIS, font, color);
    if ell_w > width {
        return String::new();
    }
    let start_index = focus.saturating_sub(FIT_HEAD);
    let mut chars: Vec<char> = text.chars().skip(start_index).take(FIT_HEAD * 2 + 1).collect();
    let more_after = chars.len() > FIT_HEAD * 2;
    if more_after {
        chars.truncate(FIT_HEAD * 2);
    }
    if chars.is_empty() {
        return ELLIPSIS.to_string();
    }
    let focus = focus.saturating_sub(start_index).min(chars.len() - 1);
    let more_before = start_index > 0;
    let render = |start: usize, end: usize| -> String {
        let mut line = String::new();
        if start > 0 || more_before {
            line.push_str(ELLIPSIS);
        }
        if let Some(part) = chars.get(start..end) {
            line.extend(part.iter().copied());
        }
        if end < chars.len() || more_after {
            line.push_str(ELLIPSIS);
        }
        line
    };
    let fits = |start: usize, end: usize| text_width(painter, &render(start, end), font, color) <= width;
    let (mut start, mut end) = (focus, focus + 1);
    if !fits(start, end) {
        return ELLIPSIS.to_string();
    }
    loop {
        let mut grew = false;
        if end < chars.len() && fits(start, end + 1) {
            end += 1;
            grew = true;
        }
        if start > 0 && fits(start - 1, end) {
            start -= 1;
            grew = true;
        }
        if !grew {
            break;
        }
    }
    render(start, end)
}

/// Recent workbooks, newest first, each with when it was last changed. Opening one is the user's
/// explicit choice. Home's empty state carries the real open entry; Open already has Browse… above
/// its list, so it does not repeat one.
fn recent_list(app: &mut SheetApp, ui: &mut Ui, bs: &mut Backstage, out: &mut Outcome, limit: usize) {
    let t = Tokens::get(ui.ctx());
    let lang = app.ui.language;
    if app.ui.recent.is_empty() {
        dim(ui, lang.tr("No recent workbooks yet."));
        if bs.page == Page::Home {
            ui.add_space(10.0);
            if page_button(ui, Icon::OpenFolder, lang.tr("Open…")).clicked() {
                browse(app, bs, out);
            }
        }
        return;
    }
    let width = ui.available_width().min(CONTENT_W);
    // What the file system has said so far; the rest arrives in later frames (see `RecentFiles`).
    let known = bs.recent.known(ui.ctx(), &app.ui.recent);
    // The web build has no files to ask about, and a narrow window leaves the names their room.
    let modified_w = if width < 420.0 { 0.0 } else { MODIFIED_W };
    if modified_w > 0.0 {
        let (head, _) = ui.allocate_exact_size(vec2(width, 20.0), Sense::hover());
        ui.painter().text(
            pos2(head.right() - modified_w, head.center().y),
            Align2::LEFT_CENTER,
            lang.tr("Modified"),
            theme::ui_font(11.5),
            t.text_dim,
        );
    }
    let entries: Vec<(String, String, String)> = app
        .ui
        .recent
        .iter()
        .take(limit)
        .map(|path| {
            let (name, folder) = split_path(path);
            (path.clone(), name, folder)
        })
        .collect();
    let focus = folder_focus(&entries);
    let now = crate::now_ms() / 1000.0;
    for ((path, name, folder), focus) in entries.iter().zip(focus) {
        let (rect, resp) = ui.allocate_exact_size(vec2(width, 44.0), Sense::click());
        // The accessible name keeps the whole path; the row itself shows the file name over the
        // folder, and the hover tip below repeats the path.
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, path));
        let p = ui.painter();
        if resp.hovered() {
            p.rect_filled(rect, 4.0, t.hover);
        }
        icons::paint(p, Rect::from_center_size(pos2(rect.left() + 20.0, rect.center().y), vec2(20.0, 20.0)), Icon::FileName, t.text);
        // Both lines are fitted to the room the modified column leaves, so a long name or folder
        // is elided in its middle instead of being cut at the clip: the ends stay readable.
        let room = if modified_w > 0.0 { rect.right() - modified_w - 14.0 } else { rect.right() };
        let start = rect.left() + 42.0;
        let line_w = (room - start - 2.0).max(0.0);
        let name_font = theme::ui_font(13.5);
        let folder_font = theme::ui_font(11.5);
        let name = fitted(p, name, &name_font, t.text, line_w, file_extension(name));
        let folder = fitted_folder(p, folder, focus, &folder_font, t.text_dim, line_w);
        let text = p.with_clip_rect(Rect::from_min_max(rect.min, pos2(room, rect.bottom())).intersect(p.clip_rect()));
        text.text(pos2(start, rect.center().y - 8.0), Align2::LEFT_CENTER, name, name_font, t.text);
        text.text(pos2(start, rect.center().y + 9.0), Align2::LEFT_CENTER, folder, folder_font, t.text_dim);
        if modified_w > 0.0 {
            let (words, color) = match known.get(path.as_str()) {
                Some(Modified::At(seconds)) => (age(lang, now - seconds), t.text_dim),
                Some(Modified::Unknown) => (lang.tr("Not available").to_string(), t.text_disabled),
                None => (String::new(), t.text_dim),
            };
            p.text(pos2(rect.right() - modified_w, rect.center().y), Align2::LEFT_CENTER, words, theme::ui_font(12.0), color);
        }
        // A keyboard focus is not the pointer: the row says where Tab is with the locator ring.
        if resp.has_focus() {
            p.rect_stroke(rect.shrink(1.0), 4.0, Stroke::new(2.0, t.accent), StrokeKind::Inside);
        }
        let resp = resp.on_hover_text(path);
        if resp.gained_focus() {
            resp.scroll_to_me(None);
        }
        if resp.clicked() {
            app.open_path(path);
            if app.session.active().and_then(|d| d.path.as_deref()) == Some(path.as_str()) {
                out.close = true;
            }
        }
    }
}

/// What the file system said about a recent workbook.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Modified {
    /// When it was last changed, in seconds since 1970.
    At(f64),
    /// It can't be reached: moved, deleted, or on a drive that is away.
    Unknown,
}

/// One thread at a time asks about recent workbooks, so a drive that never answers holds up one
/// thread, not one for every time the view is opened.
static ASKING: AtomicBool = AtomicBool::new(false);

/// When the listed workbooks were last changed, as far as the file system has answered.
///
/// Asking can take long (a network drive that is asleep, a share that is away), so it is never
/// done while drawing: a thread asks, and the list shows each answer as it comes back. Only the
/// files' metadata is read. A view opened anew asks anew.
#[derive(Clone, Debug, Default)]
pub struct RecentFiles {
    /// The list the answers are for.
    asked: Vec<String>,
    found: Arc<Mutex<HashMap<String, Modified>>>,
}

impl RecentFiles {
    /// What is known this frame about the files in `recent`; starts asking when the list is new.
    fn known(&mut self, ctx: &egui::Context, recent: &[String]) -> HashMap<String, Modified> {
        if self.asked != recent && !ASKING.swap(true, Ordering::SeqCst) {
            self.asked = recent.to_vec();
            if !ask(ctx.clone(), recent.to_vec(), self.found.clone()) {
                ASKING.store(false, Ordering::SeqCst);
            }
        }
        self.found.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

/// Starts the thread that asks. Returns whether it started.
fn ask(ctx: egui::Context, paths: Vec<String>, found: Arc<Mutex<HashMap<String, Modified>>>) -> bool {
    /// Lets the next list ask, however the thread ends.
    struct Done;
    impl Drop for Done {
        fn drop(&mut self) {
            ASKING.store(false, Ordering::SeqCst);
        }
    }
    let asking = std::thread::Builder::new().name("cella-recent-files".into()).spawn(move || {
        let _done = Done;
        for path in paths {
            let changed = std::fs::metadata(&path).and_then(|m| m.modified()).ok().and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok());
            let answer = changed.map_or(Modified::Unknown, |since| Modified::At(since.as_secs_f64()));
            found.lock().unwrap_or_else(PoisonError::into_inner).insert(path, answer);
            ctx.request_repaint();
        }
    });
    asking.is_ok()
}

/// How long ago, in words. The clock's time zone isn't known here, so the list tells ages rather
/// than dates, which could be a day out. From two days on the counts are never one, so each
/// language needs one form of "days", "weeks", "months" and "years".
fn age(lang: Language, seconds: f64) -> String {
    const DAY: f64 = 86_400.0;
    let s = if seconds.is_finite() { seconds.max(0.0) } else { 0.0 };
    let counted = |pattern: &str, n: f64| lang.tr(pattern).replace("{n}", &(n.floor() as u64).to_string());
    if s < 60.0 {
        lang.tr("Just now").to_string()
    } else if s < 3600.0 {
        counted("{n} min ago", s / 60.0)
    } else if s < DAY {
        counted("{n} h ago", s / 3600.0)
    } else if s < 2.0 * DAY {
        lang.tr("Yesterday").to_string()
    } else if s < 14.0 * DAY {
        counted("{n} days ago", s / DAY)
    } else if s < 61.0 * DAY {
        counted("{n} weeks ago", s / (7.0 * DAY))
    } else if s < 731.0 * DAY {
        counted("{n} months ago", s / (30.44 * DAY))
    } else {
        counted("{n} years ago", s / (365.25 * DAY))
    }
}

/// A large clickable row (icon, title, one-line description).
fn action_row(ui: &mut Ui, icon: Icon, title: &str, detail: &str) -> egui::Response {
    let t = Tokens::get(ui.ctx());
    let width = ui.available_width().min(CONTENT_W);
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 56.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(rect, 4.0, t.hover);
    }
    icons::paint(p, Rect::from_center_size(pos2(rect.left() + 24.0, rect.center().y), vec2(24.0, 24.0)), icon, t.text);
    p.text(pos2(rect.left() + 52.0, rect.center().y - 9.0), Align2::LEFT_CENTER, title, theme::ui_bold(13.5), t.text);
    p.text(pos2(rect.left() + 52.0, rect.center().y + 10.0), Align2::LEFT_CENTER, detail, theme::ui_font(12.0), t.text_dim);
    resp
}

/// A bordered square command button (Browse…, Print, Protect Workbook).
fn square_button(ui: &mut Ui, icon: Icon, label: &str) -> egui::Response {
    let t = Tokens::get(ui.ctx());
    let (rect, resp) = ui.allocate_exact_size(vec2(96.0, 88.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let p = ui.painter();
    p.rect_filled(rect, 6.0, if resp.hovered() { t.hover } else { t.ribbon });
    p.rect_stroke(rect, 6.0, Stroke::new(1.0, if resp.hovered() { t.accent } else { t.ribbon_border }), StrokeKind::Inside);
    icons::paint(p, Rect::from_center_size(pos2(rect.center().x, rect.top() + 32.0), vec2(30.0, 30.0)), icon, t.text);
    let galley = p.layout(label.to_string(), theme::ui_font(12.0), t.text, rect.width() - 8.0);
    p.galley(pos2(rect.center().x - galley.size().x / 2.0, rect.top() + 56.0), galley, t.text);
    resp
}

/// A page's main action in the design's horizontal form: the primary fill, 28 px tall, with its
/// icon beside the word. The File view paints its own buttons; this is the shape Browse… and the
/// empty state's Open… use.
fn page_button(ui: &mut Ui, icon: Icon, label: &str) -> egui::Response {
    let t = Tokens::get(ui.ctx());
    let ink = if t.dark { Color32::BLACK } else { Color32::WHITE };
    let galley = ui.painter().layout_no_wrap(label.to_string(), theme::ui_font(13.0), ink);
    let width = (14.0 + 16.0 + 8.0 + galley.size().x + 14.0).max(72.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 28.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let p = ui.painter();
    p.rect_filled(rect, 6.0, if resp.hovered() { t.accent_dark } else { t.accent });
    icons::paint(p, Rect::from_center_size(pos2(rect.left() + 22.0, rect.center().y), vec2(16.0, 16.0)), icon, ink);
    p.galley(pos2(rect.left() + 38.0, rect.center().y - galley.size().y / 2.0), galley, ink);
    // The accent fill would swallow an accent ring, so a focused primary action rings in its
    // own ink; Tab still shows where it is.
    if resp.has_focus() {
        p.rect_stroke(rect.shrink(2.0), 4.0, Stroke::new(2.0, ink), StrokeKind::Inside);
    }
    resp
}

/// The existing File › Open entry: the platform's picker, which runs file.open when the user
/// picks a workbook. Home's empty state and Open's Browse… both go through it.
///
/// The view has been taken out of the app for this frame, so it is handed back for the call: a
/// successful open runs after_open, which clears it and is the signal to return to the sheet. The
/// same workbook as the active one takes the engine's already-open path and leaves the uid alone,
/// so the cleared view rather than a uid change is what says the click did something. A cancelled
/// picker, a failed read, a password prompt or a read still running in the background leaves the
/// view as it was, and it is put back whole.
fn browse(app: &mut SheetApp, bs: &mut Backstage, out: &mut Outcome) {
    let page = bs.page;
    let stashed = std::mem::replace(bs, Backstage::new(page));
    app.backstage = Some(stashed);
    app.open_dialog("open", json!({}));
    if let Some(stashed) = app.backstage.take() {
        *bs = stashed;
    } else {
        out.close = true;
    }
}

// ---------------------------------------------------------------- pages

fn home(app: &mut SheetApp, ui: &mut Ui, bs: &mut Backstage, out: &mut Outcome) {
    let lang = app.ui.language;
    section(ui, lang, "New");
    new_tiles(app, ui, out);
    ui.add_space(22.0);
    section(ui, lang, "Recent");
    recent_list(app, ui, bs, out, 8);
    if app.ui.recent.len() > 8 {
        ui.add_space(6.0);
        if ui.link(lang.tr("More workbooks")).clicked() {
            out.page = Some(Page::Open);
        }
    }
}

fn new_page(app: &mut SheetApp, ui: &mut Ui, out: &mut Outcome) {
    new_tiles(app, ui, out);
}

fn open_page(app: &mut SheetApp, ui: &mut Ui, bs: &mut Backstage, out: &mut Outcome) {
    let lang = app.ui.language;
    if page_button(ui, Icon::OpenFolder, lang.tr("Browse…")).clicked() {
        browse(app, bs, out);
    }
    ui.add_space(22.0);
    section(ui, lang, "Recent");
    recent_list(app, ui, bs, out, usize::MAX);
}

/// Review › Protect Workbook and File › Info › Protect Workbook: the protect dialog (with an
/// optional password) when the structure is open; when it's locked, the password prompt if one
/// was set, else unprotect right away.
pub fn protect_workbook(app: &mut SheetApp) {
    let (on, password) = app.session.active().map(|d| (d.wb.protected_structure, d.wb.structure_password.is_some())).unwrap_or((false, false));
    if !on {
        app.open_dialog("protectWorkbook", json!({}));
    } else if password {
        app.open_dialog("unprotectWorkbook", json!({}));
    } else {
        app.run_or_alert("review.protectWorkbook", json!({"on": false}));
    }
}

fn info(app: &mut SheetApp, ui: &mut Ui, bs: &mut Backstage) {
    let t = Tokens::get(ui.ctx());
    let lang = app.ui.language;
    let Some(d) = app.session.active() else {
        dim(ui, lang.tr("No workbook is open."));
        return;
    };
    let title = d.display_title();
    let path = d.path.clone();
    let sheets = d.wb.sheets.len();
    let protected = d.wb.protected_structure;
    let current: Vec<String> = {
        let pr = &d.wb.props;
        vec![pr.title.clone(), pr.subject.clone(), pr.author.clone(), pr.company.clone(), pr.keywords.clone(), pr.description.clone()]
    };
    // A press in the left navigation (Back or another page) leaves a property field without
    // committing; the same frame's press inside the page is an ordinary blur and commits.
    let nav_press = bs.nav_press;
    let escape = ui.input(|i| i.key_pressed(Key::Escape));

    // The page's own width, measured once: the header and the two property columns take what is
    // left after their icon row, so a long name or path wraps instead of widening the page.
    let row_w = ui.available_width();
    let header_w = (row_w - 62.0).max(80.0);
    ui.horizontal(|ui| {
        icons::paint(ui.painter(), Rect::from_min_size(ui.cursor().min, vec2(28.0, 28.0)), Icon::Book, t.text);
        ui.add_space(38.0);
        ui.vertical(|ui| {
            ui.set_max_width(header_w);
            ui.add(egui::Label::new(RichText::new(&title).font(theme::ui_bold(16.0)).color(t.text)).wrap());
            let shown = path.as_deref().unwrap_or_else(|| lang.tr("Not saved yet"));
            ui.add(egui::Label::new(RichText::new(shown).font(theme::ui_font(12.5)).color(t.text_dim)).wrap());
        });
    });
    ui.add_space(18.0);
    let note_w = (row_w - 140.0).max(80.0);
    ui.horizontal(|ui| {
        if square_button(ui, Icon::Lock, lang.tr("Protect Workbook")).clicked() {
            protect_workbook(app);
        }
        ui.add_space(12.0);
        ui.vertical(|ui| {
            ui.set_max_width(note_w);
            ui.add_space(14.0);
            ui.label(RichText::new(lang.tr("Protect Workbook")).font(theme::ui_bold(13.5)).color(t.text));
            let text = if protected {
                "Sheet structure is locked: sheets can't be added, moved, renamed or deleted."
            } else {
                "Lock the sheet structure so sheets can't be added, moved, renamed or deleted."
            };
            ui.add(egui::Label::new(RichText::new(lang.tr(text)).font(theme::ui_font(12.5)).color(t.text_dim)).wrap());
        });
    });
    ui.add_space(22.0);
    section(ui, lang, "Properties");
    // Two columns whose label keeps its place and whose value takes the room that is left; the
    // value column is measured before the row so its wrapping does not depend on the row's cursor.
    let label_w = (row_w * 0.26).clamp(56.0, 96.0);
    let value_w = (row_w - label_w - 24.0).max(80.0);
    let info_row = |ui: &mut Ui, label: &str, draw: &mut dyn FnMut(&mut Ui)| {
        ui.horizontal_top(|ui| {
            // Reserve the label's whole column: a child sized to its text would let each value
            // start right after its own label, so the column would not align.
            let (rect, _) = ui.allocate_exact_size(vec2(label_w, 18.0), Sense::hover());
            let mut cell = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
            let _ = cell.add(egui::Label::new(RichText::new(lang.tr(label)).font(theme::ui_font(12.5)).color(t.text_dim)).wrap());
            ui.vertical(|ui| {
                ui.set_max_width(value_w);
                draw(ui);
            });
        });
        ui.add_space(8.0);
    };
    info_row(ui, "Location", &mut |ui| {
        let shown = path.as_deref().unwrap_or_else(|| lang.tr("Not saved yet"));
        ui.add(egui::Label::new(RichText::new(shown).font(theme::ui_font(13.0)).color(t.text)).wrap());
    });
    info_row(ui, "Sheets", &mut |ui| {
        ui.label(sheets.to_string());
    });
    for (i, (key, label)) in PROPERTIES.iter().enumerate() {
        let (Some(draft), Some(saved)) = (bs.props.get_mut(i), current.get(i)) else { continue };
        info_row(ui, label, &mut |ui| {
            let id = ui.make_persistent_id(("backstage_prop", *key));
            // The shared field returns its hover box's union response, which does not carry the
            // input's id, and Escape clears focus before the field is drawn: remember whether
            // this field was being edited before the frame, and compare after it is drawn.
            let marker = id.with("editing");
            let was = ui.ctx().data(|d| d.get_temp::<bool>(marker)).unwrap_or(false);
            // Show the workbook's value unless the field is being edited (undo, another window).
            if !was {
                draft.clone_from(saved);
            }
            let width = value_w.clamp(80.0, 360.0);
            let _ = crate::widgets::text_field(ui, id, label, draft, width, false);
            let focused = ui.ctx().memory(|m| m.has_focus(id));
            ui.ctx().data_mut(|d| d.insert_temp(marker, focused));
            if !(was && !focused) {
                return;
            }
            if escape {
                // The first Escape gives up the field and drops the draft; consuming the key here
                // keeps it from also closing the File view on the same press.
                draft.clone_from(saved);
                ui.ctx().input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
            } else if nav_press {
                // Back or another page in the left column: leaving is not a commit.
                draft.clone_from(saved);
            } else if draft != saved {
                let mut params = serde_json::Map::new();
                params.insert((*key).to_string(), json!(draft.clone()));
                app.run_or_alert("file.properties", Json::Object(params));
            }
        });
    }
}

fn save_as(app: &mut SheetApp, ui: &mut Ui, bs: &mut Backstage, out: &mut Outcome) {
    let lang = app.ui.language;
    dim(ui, lang.tr("Save the workbook under another name or in another folder."));
    ui.add_space(14.0);
    let fmt = bs.save_format;
    let current = SAVE_TYPES.iter().find(|(ext, _)| *ext == fmt).map_or("Excel Workbook (*.xlsx)", |(_, label)| *label);
    ui.horizontal(|ui| {
        ui.label(lang.tr("Save as type"));
        // The chooser takes the room the label leaves, up to its usual 280 px, so a narrow page
        // shrinks it instead of letting it run under the window edge.
        let width = (ui.available_width() - 2.0).clamp(120.0, 280.0);
        let combo = egui::ComboBox::from_id_salt("backstage_save_type").width(width).selected_text(lang.tr(current)).show_ui(ui, |ui| {
            for (ext, label) in SAVE_TYPES {
                if ui.selectable_label(fmt == ext, lang.tr(label)).clicked() {
                    bs.save_format = ext;
                }
            }
        });
        // A combo shows its value, not what it sets: name it for assistive tech.
        let field = lang.tr("Save as type");
        combo.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, ui.is_enabled(), field));
    });
    ui.add_space(14.0);
    // Desktop: the system Save dialog. Web: the file downloads.
    let web = app.services.pick_save.is_none() && app.services.download.is_some();
    let label = if web { format!("{} (.{fmt})", lang.tr("Download")) } else { lang.tr("Browse…").to_string() };
    if square_button(ui, Icon::OpenFolder, &label).clicked() && app.commit_edit(0, 0, false, false) {
        if fmt == "xlsx" {
            let before = app.session.active().map(|d| (d.path.clone(), d.is_dirty()));
            app.open_dialog("saveAs", json!({}));
            let after = app.session.active().map(|d| (d.path.clone(), d.is_dirty()));
            if after != before || app.services.pick_save.is_none() {
                out.close = true;
            }
        } else if export_as(app, fmt) {
            out.close = true;
        }
    }
    ui.add_space(18.0);
    dim(ui, lang.tr("A CSV file, web page or PDF is a copy: the workbook keeps its own file."));
}

fn print(app: &mut SheetApp, ui: &mut Ui, bs: &mut Backstage, out: &mut Outcome) {
    let Some((uid, revision)) = app.session.active().map(|d| (d.uid, d.revision)) else {
        dim(ui, app.ui.language.tr("No workbook is open."));
        return;
    };
    let mut params = json!({"sheets": if bs.print_all { "all" } else { "active" }});
    if bs.fit_to_page {
        params["fitToPage"] = json!(true);
    }
    let key = (uid, revision, bs.print_all, bs.fit_to_page);
    if bs.preview.as_ref().is_none_or(|(k, _)| *k != key) {
        let preview = app.session.run("file.printPreview", params.clone()).unwrap_or(Json::Null);
        bs.preview = Some((key, preview));
    }
    let pages: Vec<Json> = bs.preview.as_ref().and_then(|(_, p)| p.get("pageList")).and_then(Json::as_array).cloned().unwrap_or_default();
    // A wide page sets the controls beside the paper; a narrow one stacks them above it, so
    // neither the settings nor the preview is cut off at 640 px.
    if ui.available_width() >= 620.0 {
        ui.horizontal_top(|ui| {
            print_controls(app, ui, bs, out, params.clone());
            ui.add_space(24.0);
            print_preview(app, ui, bs, &pages);
        });
    } else {
        print_controls(app, ui, bs, out, params.clone());
        ui.add_space(16.0);
        print_preview(app, ui, bs, &pages);
    }
}

/// Print: the settings column (printer, copies, scope, fit).
fn print_controls(app: &mut SheetApp, ui: &mut Ui, bs: &mut Backstage, out: &mut Outcome, params: Json) {
    let lang = app.ui.language;
    ui.vertical(|ui| {
        ui.set_width(250.0);
        if let Some(discover) = &app.services.printers {
            crate::printing::show(&mut app.printing, ui, discover, |label| lang.tr(label).to_owned());
        }
        let can_print = app.services.print_native.is_none() || app.printing.ready();
        if ui.add_enabled_ui(can_print, |ui| square_button(ui, Icon::Print, lang.tr("Print"))).inner.clicked() && app.commit_edit(0, 0, false, false)
        {
            app.print_now(params);
            out.close = app.services.print_native.is_none();
        }
        ui.add_space(16.0);
        let scope = if bs.print_all { "Print Entire Workbook" } else { "Print Active Sheets" };
        let combo = egui::ComboBox::from_id_salt("backstage_print_scope").width(230.0).selected_text(lang.tr(scope)).show_ui(ui, |ui| {
            for (all, label) in [(false, "Print Active Sheets"), (true, "Print Entire Workbook")] {
                if ui.selectable_label(bs.print_all == all, lang.tr(label)).clicked() {
                    bs.print_all = all;
                    bs.preview_page = 0;
                }
            }
        });
        // A combo shows its value, not what it sets: name it for assistive tech.
        let field = lang.tr("Print");
        combo.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, ui.is_enabled(), field));
        ui.add_space(8.0);
        if ui.checkbox(&mut bs.fit_to_page, lang.tr("Fit Sheet on One Page")).changed() {
            bs.preview_page = 0;
        }
        ui.add_space(8.0);
        if ui.link(lang.tr("Page Setup…")).clicked() {
            app.open_dialog("pageSetup", json!({}));
        }
    });
}

/// Print: the miniature page, its caption and its paging arrows.
fn print_preview(app: &mut SheetApp, ui: &mut Ui, bs: &mut Backstage, pages: &[Json]) {
    let t = Tokens::get(ui.ctx());
    let lang = app.ui.language;
    ui.vertical(|ui| {
        if pages.is_empty() {
            dim(ui, lang.tr("Nothing to print."));
            return;
        }
        let last = pages.len().saturating_sub(1);
        bs.preview_page = bs.preview_page.min(last);
        let Some(page) = pages.get(bs.preview_page) else { return };
        // Paper proportions from the preview (points); hostile sizes fall back to Letter.
        let w = page.get("width").and_then(Json::as_f64).filter(|w| w.is_finite() && *w > 1.0).unwrap_or(612.0) as f32;
        let h = page.get("height").and_then(Json::as_f64).filter(|h| h.is_finite() && *h > 1.0).unwrap_or(792.0) as f32;
        // The paper takes the width the page can give it (its column beside the controls, or the
        // whole page when they are stacked), and no more than 440 x 520.
        let room = ui.available_width().clamp(120.0, 440.0);
        let scale = (520.0 / h).min(room / w);
        let (rect, _) = ui.allocate_exact_size(vec2(w * scale, h * scale), Sense::hover());
        let p = ui.painter();
        p.rect_filled(rect.translate(vec2(2.0, 3.0)), 2.0, t.shadow);
        p.rect_filled(rect, 2.0, t.grid_bg);
        p.rect_stroke(rect, 2.0, Stroke::new(1.0, t.ribbon_border), StrokeKind::Inside);
        if let Some(d) = app.session.active() {
            paint_page(p, rect, w, page, &d.wb, &t);
        }
        let sheet = page.get("sheet").and_then(Json::as_str).unwrap_or("");
        let range = page.get("range").and_then(Json::as_str).unwrap_or("");
        ui.add_space(4.0);
        dim(ui, &format!("{sheet} · {range}"));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let previous = bs.preview_page > 0;
            let ink = if previous { t.text } else { t.text_disabled };
            let back = ui.add_enabled_ui(previous, |ui| crate::widgets::icon_button(ui, Icon::Left, ink, "Previous page", vec2(22.0, 22.0))).inner;
            if back.clicked() {
                bs.preview_page = bs.preview_page.saturating_sub(1);
            }
            let text =
                lang.tr("Page {page} of {pages}").replace("{page}", &(bs.preview_page + 1).to_string()).replace("{pages}", &pages.len().to_string());
            ui.label(text);
            let next = bs.preview_page < last;
            let ink = if next { t.text } else { t.text_disabled };
            let forward = ui.add_enabled_ui(next, |ui| crate::widgets::icon_button(ui, Icon::Right, ink, "Next page", vec2(22.0, 22.0))).inner;
            if forward.clicked() {
                bs.preview_page = (bs.preview_page + 1).min(last);
            }
        });
    });
}

/// Most rows and columns one preview page draws (a page holds far fewer at any readable scale).
const PREVIEW_ROWS: u32 = 200;
const PREVIEW_COLS: u32 = 60;

/// Draws one printed page in miniature: the cells' displayed text at the page's print scale,
/// inside the sheet's margins. `paper_w` is the page width in points.
fn paint_page(p: &egui::Painter, rect: Rect, paper_w: f32, page: &Json, wb: &cella_engine::model::Workbook, t: &Tokens) {
    let Some(range) = page.get("range").and_then(Json::as_str).and_then(cella_engine::core::RangeRef::parse) else { return };
    let Some(sh) = page.get("sheet").and_then(Json::as_str).and_then(|n| wb.sheet_index(n)).and_then(|i| wb.sheets.get(i)) else { return };
    // Preview pixels per point, and per sheet pixel (sheet geometry is 96 dpi: 0.75 pt per pixel).
    let per_pt = rect.width() / paper_w;
    let print_scale =
        page.get("scale").and_then(Json::as_f64).filter(|s| s.is_finite() && *s > 0.0).map_or(1.0, |s| (s / 100.0) as f32).clamp(0.1, 4.0);
    let per_px = per_pt * 0.75 * print_scale;
    let margin =
        |i: usize, default: f32| sh.print.margins.get(i).copied().filter(|m| m.is_finite()).unwrap_or(default).clamp(0.0, 3.0) * 72.0 * per_pt;
    let body = Rect::from_min_max(
        pos2(rect.left() + margin(0, 0.7), rect.top() + margin(2, 0.75)),
        pos2(rect.right() - margin(1, 0.7), rect.bottom() - margin(3, 0.75)),
    );
    if !body.is_positive() {
        return;
    }
    let font = theme::ui_font((11.0 * per_pt * print_scale).clamp(3.0, 14.0));
    let last_row = range.end.row.min(range.start.row.saturating_add(PREVIEW_ROWS));
    let last_col = range.end.col.min(range.start.col.saturating_add(PREVIEW_COLS));
    let mut y = body.top();
    for row in range.start.row..=last_row {
        let h = sh.row_height(row) * per_px;
        if h <= 0.0 {
            continue;
        }
        if y >= body.bottom() {
            break;
        }
        let mut x = body.left();
        for col in range.start.col..=last_col {
            let w = sh.col_width(col) * per_px;
            if w <= 0.0 {
                continue;
            }
            if x >= body.right() {
                break;
            }
            let cell = cella_engine::core::CellRef::new(row, col);
            let text = cella_engine::display::cell_text(wb, sh, cell);
            if !text.is_empty() {
                let numeric = sh.value(cell).as_f64().is_some();
                // Text runs on over empty neighbours, as on the sheet; numbers stay in their cell.
                let mut span = w;
                if !numeric {
                    let mut next = col.saturating_add(1);
                    while next <= last_col && x + span < body.right() && sh.value(cella_engine::core::CellRef::new(row, next)).is_empty() {
                        span += sh.col_width(next) * per_px;
                        next = next.saturating_add(1);
                    }
                }
                let clip = Rect::from_min_size(pos2(x, y), vec2(span, h)).intersect(body);
                let (anchor, at) =
                    if numeric { (Align2::RIGHT_CENTER, pos2(x + w - 1.0, y + h / 2.0)) } else { (Align2::LEFT_CENTER, pos2(x + 1.0, y + h / 2.0)) };
                p.with_clip_rect(clip).text(at, anchor, text, font.clone(), t.cell_text);
            }
            x += w;
        }
        y += h;
    }
}

fn export(app: &mut SheetApp, ui: &mut Ui, out: &mut Outcome) {
    let lang = app.ui.language;
    // Wide pages keep the roomy row; a narrow one wraps the sentence instead of letting it run
    // under the window edge.
    let wide = ui.available_width() >= 640.0;
    let row = |ui: &mut Ui, icon: Icon, title: &str, detail: &str| {
        if wide { action_row(ui, icon, title, detail) } else { export_row(ui, icon, title, detail) }
    };
    if row(ui, Icon::Paper, lang.tr("Create PDF"), lang.tr("Save the sheet as a PDF document that keeps its page layout.")).clicked()
        && export_as(app, "pdf")
    {
        out.close = true;
    }
    ui.add_space(14.0);
    section(ui, lang, "Change File Type");
    for (fmt, icon, title, detail) in [
        ("csv", Icon::TextColumns, "CSV (Comma delimited)", "Save the active sheet as comma-separated text."),
        ("html", Icon::Link, "Web Page (.html)", "Save the workbook as a web page."),
        ("parquet", Icon::FormatTable, "Parquet (.parquet)", "Save the active sheet as a typed columnar file for DuckDB, pandas and Spark."),
    ] {
        if row(ui, icon, lang.tr(title), lang.tr(detail)).clicked() && export_as(app, fmt) {
            out.close = true;
        }
    }
}

/// One export row whose description wraps in the room beside its icon. [`action_row`] paints its
/// two lines unwrapped, which is right on a wide page and runs the sentence off a narrow one.
fn export_row(ui: &mut Ui, icon: Icon, title: &str, detail: &str) -> egui::Response {
    let t = Tokens::get(ui.ctx());
    let width = ui.available_width().min(CONTENT_W);
    let text_w = (width - 60.0).max(80.0);
    let title_galley = ui.painter().layout(title.to_string(), theme::ui_bold(13.5), t.text, text_w);
    let detail_galley = ui.painter().layout(detail.to_string(), theme::ui_font(12.0), t.text_dim, text_w);
    let (title_h, detail_h) = (title_galley.size().y, detail_galley.size().y);
    let height = (title_h + detail_h + 16.0).max(56.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(rect, 4.0, t.hover);
    }
    icons::paint(p, Rect::from_center_size(pos2(rect.left() + 24.0, rect.center().y), vec2(24.0, 24.0)), icon, t.text);
    let top = rect.center().y - (title_h + detail_h + 4.0) / 2.0;
    p.galley(pos2(rect.left() + 52.0, top), title_galley, t.text);
    p.galley(pos2(rect.left() + 52.0, top + title_h + 4.0), detail_galley, t.text_dim);
    resp
}

/// Exports the active workbook as `pdf`, `csv` or `html`: through the save picker on the desktop,
/// as a browser download on the web. Returns whether a file was written or handed over.
pub fn export_as(app: &mut SheetApp, fmt: &str) -> bool {
    if !app.commit_edit(0, 0, false, false) {
        return false;
    }
    let id = match fmt {
        "pdf" => "file.exportPdf",
        "csv" => "file.exportCsv",
        "html" => "file.exportHtml",
        "parquet" => "file.exportParquet",
        _ => return false,
    };
    let title = app.session.active().map(|d| d.display_title()).unwrap_or_else(|| "Book1".into());
    let stem = std::path::Path::new(&title).file_stem().and_then(|s| s.to_str()).unwrap_or("Book1").to_string();
    if let Some(pick) = &app.services.pick_save {
        let Some(path) = pick(&format!("{stem}.{fmt}")) else { return false };
        // The picker may suggest a workbook extension; the export writes the chosen format.
        let path = std::path::Path::new(&path).with_extension(fmt).to_string_lossy().into_owned();
        return match app.run(id, json!({"path": path})) {
            Ok(_) => true,
            Err(e) => {
                app.message = Some(("Cella".into(), crate::clean_error(&e)));
                false
            }
        };
    }
    if app.services.download.is_none() {
        app.message = Some(("Cella".into(), "Exporting needs a file picker, which this window doesn't have.".into()));
        return false;
    }
    if fmt == "pdf" {
        // Without a path the PDF comes back as bytes, which `SheetApp::run` hands to the browser.
        return match app.run(id, json!({})) {
            Ok(_) => true,
            Err(e) => {
                app.message = Some(("Cella".into(), crate::clean_error(&e)));
                false
            }
        };
    }
    app.store_view_state();
    match app.session.run("file.saveBytes", json!({"format": fmt})) {
        Ok(r) => {
            let bytes = r.get("base64").and_then(Json::as_str).and_then(cella_engine::io::base64_decode);
            let name = r.get("name").and_then(Json::as_str).map_or_else(|| format!("{stem}.{fmt}"), str::to_string);
            match (bytes, &app.services.download) {
                (Some(b), Some(dl)) => {
                    dl(&name, &b);
                    true
                }
                _ => false,
            }
        }
        Err(e) => {
            app.message = Some(("Cella".into(), crate::clean_error(&e)));
            false
        }
    }
}

fn options(app: &mut SheetApp, ui: &mut Ui) {
    let lang = app.ui.language;
    section(ui, lang, "Options|General");
    egui::Grid::new("backstage_options_general").num_columns(2).spacing(vec2(18.0, 10.0)).show(ui, |ui| {
        ui.label(lang.tr("Display theme"));
        let mode = app.ui.theme_mode();
        let current = match mode {
            "system" => "System",
            "dark" => "Dark",
            _ => "Light",
        };
        let combo = egui::ComboBox::from_id_salt("backstage_theme").width(160.0).selected_text(lang.tr(current)).show_ui(ui, |ui| {
            for (value, label) in [("system", "System"), ("light", "Light"), ("dark", "Dark")] {
                if ui.selectable_label(mode == value, lang.tr(label)).clicked() {
                    app.run_or_alert("view.theme", json!({"mode": value}));
                }
            }
        });
        // A combo shows its value, not what it sets: name it for assistive tech.
        let field = lang.tr("Display theme");
        combo.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, ui.is_enabled(), field));

        ui.end_row();
        ui.label(lang.tr("Interface language"));
        let combo = egui::ComboBox::from_id_salt("backstage_language").width(160.0).selected_text(lang.name()).show_ui(ui, |ui| {
            for l in i18n::Language::for_picker() {
                if ui.selectable_label(l == lang, l.name()).clicked() {
                    app.run_or_alert("app.language.set", json!({"language": l.code()}));
                }
            }
        });
        // A combo shows its value, not what it sets: name it for assistive tech.
        let field = lang.tr("Interface language");
        combo.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, ui.is_enabled(), field));

        ui.end_row();
    });
    ui.add_space(6.0);
    let mut formula_bar = app.session.prefs.formula_bar;
    if ui.checkbox(&mut formula_bar, lang.tr("Show formula bar")).changed() {
        app.run_or_alert("view.formulaBar", json!({"on": formula_bar}));
    }
    ui.add_space(18.0);
    section(ui, lang, "Options|Editing");
    let mut autocomplete = app.ui.autocomplete;
    if ui.checkbox(&mut autocomplete, lang.tr("Enable AutoComplete for cell values")).changed() {
        app.run_or_alert("options.autoComplete", json!({"on": autocomplete}));
    }
    ui.add_space(6.0);
    // Text rendering: hinted (crisper) or from the outlines (rounder, the way macOS and Linux
    // draw the same fonts). Applies immediately — the glyph atlas is rebuilt for it.
    let mut soft = app.ui.soft_text;
    if ui.checkbox(&mut soft, lang.tr("Smooth text rendering (no hinting)")).changed() {
        app.run_or_alert("options.softText", json!({"on": soft}));
    }
    dim(ui, lang.tr("Draws text from its outlines, as macOS and Linux do: rounder at 100 %, softer at 200 %. Takes effect immediately."));
    ui.add_space(6.0);
    // How heavy a stroke reads at 100 %: a slider, because the right value is a taste, not a fact.
    // Wider than egui's 100 px default: this one is dragged to compare, and the page's own text
    // redraws at the new weight while it moves.
    ui.spacing_mut().slider_width = 160.0;
    let mut weight = app.ui.text_weight.round() as i32;
    if ui.add(egui::Slider::new(&mut weight, 0..=100).text(lang.tr("Text weight at 100 %"))).changed() {
        app.run_or_alert("options.textWeight", json!({"value": weight}));
    }
    dim(ui, lang.tr("How heavy a stroke reads at 100 %: 0 is the raw antialiased coverage, 100 the heaviest. 50 is the default and matches how Excel and WPS look; 200 % displays barely change, so it is a 100 % setting. Takes effect immediately."));
    // A sample in the sheet's own face and size: the grid is behind this page, and the weight
    // applies to every style at once, so this line redraws while the slider moves.
    let tokens = crate::theme::Tokens::get(ui.ctx());
    let face = crate::theme::cell_family("", false, false);
    egui::Frame::new().fill(tokens.grid_bg).stroke(egui::Stroke::new(1.0, tokens.gridline)).inner_margin(egui::Margin::symmetric(10, 6)).show(
        ui,
        |ui| {
            for line in ["The quick brown fox 0123 · €1,234.50", "简体中文 输入法与字体 · 123"] {
                ui.label(egui::RichText::new(line).font(egui::FontId::new(11.0, face.clone())).color(tokens.cell_text));
            }
        },
    );
    // Subpixel colour: how much of the ClearType colour an edge keeps, under the switch below.
    let mut strength = app.ui.lcd_strength;
    if ui.add(egui::Slider::new(&mut strength, 0.0..=1.0).text(lang.tr("Subpixel text colour"))).changed() {
        app.run_or_alert("options.subpixelStrength", json!({"value": strength}));
    }
    dim(ui, lang.tr("How much colour a subpixel edge keeps: 1 is ClearType's full fringe, 0 is the grayscale coverage. Weight does not change."));
    ui.add_space(6.0);
    // Movement is decoration: reduced motion keeps the information and drops the animation.
    let mut calm = app.ui.reduce_motion;
    if ui.checkbox(&mut calm, lang.tr("Reduce motion")).changed() {
        app.run_or_alert("options.reduceMotion", json!({"on": calm}));
    }
    dim(ui, lang.tr("Stops the moving dashes on a copied range and the sliding progress block. Nothing else changes."));
    ui.add_space(18.0);
    section(ui, lang, "Options|Save");
    let mut autosave = app.ui.autosave;
    if ui.checkbox(&mut autosave, lang.tr("Save .xlsx workbooks automatically after every change")).changed() {
        app.toggle_autosave();
    }
    // The renderer is picked before the window exists, so this writes the file the next start
    // reads instead of switching anything now — and says what this run actually got (#76).
    let mut renderer_error: Option<String> = None;
    if let Some(service) = app.services.renderer.as_ref() {
        let current = (service.choice)();
        let running = (service.current)();
        ui.add_space(18.0);
        section(ui, lang, "Options|Graphics");
        let selected = match current.as_str() {
            "dx12" => "DirectX 12",
            "gl" => "OpenGL",
            "vulkan" => "Vulkan",
            _ => "Automatic",
        };
        let title = format!("{}: {}", lang.tr("Renderer"), lang.tr(selected));
        let combo = egui::ComboBox::from_id_salt("backstage_renderer").width(220.0).selected_text(title.clone()).show_ui(ui, |ui| {
            for (key, label) in [("auto", "Automatic"), ("dx12", "DirectX 12"), ("gl", "OpenGL"), ("vulkan", "Vulkan")] {
                if ui.selectable_label(current == key, lang.tr(label)).clicked()
                    && let Err(e) = (service.set)(key)
                {
                    renderer_error = Some(e);
                }
            }
        });
        // A combo shows its value, not what it sets: name it for assistive tech.
        let field = lang.tr("Renderer");
        combo.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, ui.is_enabled(), field));
        if !running.is_empty() {
            dim(ui, &lang.tr("In use now: {backend}").replace("{backend}", &running));
        }
        dim(ui, lang.tr("A change takes effect the next time Cella starts."));
    }
    if let Some(e) = renderer_error {
        app.message = Some((lang.tr("Renderer").to_string(), e));
    }
    let Some(calc) = app.session.active().map(|d| d.wb.calc.clone()) else { return };
    ui.add_space(18.0);
    section(ui, lang, "Formulas");
    ui.label(lang.tr("Workbook calculation"));
    use cella_engine::model::CalcMode;
    for (mode, id, label) in [
        (CalcMode::Automatic, "automatic", "Automatic"),
        (CalcMode::AutomaticExceptTables, "automaticExceptTables", "Automatic Except for Data Tables"),
        (CalcMode::Manual, "manual", "Manual"),
    ] {
        if ui.radio(calc.mode == mode, lang.tr(label)).clicked() && calc.mode != mode {
            app.run_or_alert("formulas.calculationOptions", json!({"mode": id}));
        }
    }
    ui.add_space(4.0);
    let mut iterative = calc.iterative;
    if ui.checkbox(&mut iterative, lang.tr("Enable iterative calculation")).changed() {
        app.run_or_alert("formulas.calculationOptions", json!({"iterative": iterative}));
    }
    ui.add_space(6.0);
    dim(ui, lang.tr("Calculation settings are saved with the workbook."));
}

/// The platform the app was built for, e.g. "macOS (aarch64)"; the web build reports "Web".
fn platform() -> String {
    let os = match std::env::consts::OS {
        "macos" => "macOS",
        "windows" => "Windows",
        "linux" => "Linux",
        "freebsd" => "FreeBSD",
        "openbsd" => "OpenBSD",
        "netbsd" => "NetBSD",
        other => other,
    };
    format!("{os} ({})", std::env::consts::ARCH)
}

/// Excel's File › Account: product information and the About window.
fn account(app: &mut SheetApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    let lang = app.ui.language;
    section(ui, lang, "Product Information");
    ui.label(RichText::new("Cella").font(theme::ui_bold(16.0)).color(t.text));
    ui.add_space(8.0);
    egui::Grid::new("backstage_account").num_columns(2).spacing(vec2(18.0, 8.0)).show(ui, |ui| {
        for (label, value) in
            [("Version", env!("CARGO_PKG_VERSION").to_string()), ("Platform", platform()), ("Licence", env!("CARGO_PKG_LICENSE").to_string())]
        {
            ui.label(RichText::new(lang.tr(label)).color(t.text_dim));
            ui.label(value);
            ui.end_row();
        }
    });
    ui.add_space(18.0);
    ui.horizontal(|ui| {
        if square_button(ui, Icon::Info, lang.tr("About Cella")).clicked() {
            app.open_dialog("about", json!({}));
        }
        ui.add_space(12.0);
        ui.vertical(|ui| {
            let width = ui.available_width();
            ui.set_max_width(width);
            ui.add_space(14.0);
            ui.label(RichText::new(lang.tr("About Cella")).font(theme::ui_bold(13.5)).color(t.text));
            ui.add(
                egui::Label::new(
                    RichText::new(lang.tr("Version, contributors and the AI models that helped")).font(theme::ui_font(12.5)).color(t.text_dim),
                )
                .wrap(),
            );
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ages_are_told_in_words() {
        const DAY: f64 = 86_400.0;
        for (seconds, words) in [
            (0.0, "Just now"),
            (59.9, "Just now"),
            (60.0, "1 min ago"),
            (150.0, "2 min ago"),
            (3600.0, "1 h ago"),
            (23.9 * 3600.0, "23 h ago"),
            (DAY, "Yesterday"),
            (1.99 * DAY, "Yesterday"),
            // From here on a count is never one.
            (2.0 * DAY, "2 days ago"),
            (13.9 * DAY, "13 days ago"),
            (14.0 * DAY, "2 weeks ago"),
            (60.9 * DAY, "8 weeks ago"),
            (61.0 * DAY, "2 months ago"),
            (730.9 * DAY, "24 months ago"),
            (731.0 * DAY, "2 years ago"),
            (4000.0 * DAY, "10 years ago"),
            // A clock that is behind the file's, or a number that isn't one.
            (-5.0, "Just now"),
            (f64::NAN, "Just now"),
            (f64::NEG_INFINITY, "Just now"),
            (f64::INFINITY, "Just now"),
        ] {
            assert_eq!(age(Language::En, seconds), words, "{seconds}");
        }
        assert!(age(Language::En, f64::MAX).ends_with(" years ago"));
        // Chinese puts the count where its own words want it.
        assert_eq!(age(Language::Zh, 3.0 * DAY), "3 天前");
        assert_eq!(age(Language::Zh, 90.0), "1 分钟前");
        for lang in Language::ALL {
            for seconds in [10.0, 600.0, 7200.0, 1.5 * DAY, 5.0 * DAY, 30.0 * DAY, 200.0 * DAY, 2000.0 * DAY] {
                let words = age(lang, seconds);
                assert!(!words.is_empty() && !words.contains('{'), "{lang:?} {seconds}: {words}");
            }
        }
    }

    #[test]
    fn the_recent_list_learns_when_its_files_were_last_changed() {
        let dir = std::env::temp_dir().join(format!("cella-recent-files-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let there = dir.join("There.xlsx").to_string_lossy().into_owned();
        let gone = dir.join("Gone.xlsx").to_string_lossy().into_owned();
        std::fs::write(&there, b"a file, if not a workbook").unwrap();
        let ctx = egui::Context::default();
        let recent = vec![there.clone(), gone.clone()];
        let mut files = RecentFiles::default();
        // Nothing is read while drawing: the answers arrive from a thread, in later frames.
        let mut known = HashMap::new();
        for _ in 0..2_000 {
            known = files.known(&ctx, &recent);
            if known.len() == recent.len() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(matches!(known.get(&there), Some(Modified::At(seconds)) if *seconds > 1.0e9), "{known:?}");
        assert_eq!(known.get(&gone), Some(&Modified::Unknown));
        // The same list is not asked about twice; an empty one is never asked about.
        assert_eq!(files.known(&ctx, &recent), known);
        assert!(RecentFiles::default().known(&ctx, &[]).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn page_ids_round_trip_and_unknown_ids_are_refused() {
        for page in Page::ALL {
            assert_eq!(Page::parse(page.id()), Some(page));
        }
        assert_eq!(Page::parse(" SAVEAS "), Some(Page::SaveAs));
        assert_eq!(Page::parse("feedback"), None);
        assert_eq!(Page::parse(""), None);
    }

    #[test]
    fn recent_paths_split_without_touching_the_disk() {
        assert_eq!(split_path("/home/me/Budget.xlsx"), ("Budget.xlsx".into(), "/home/me".into()));
        assert_eq!(split_path("Budget.xlsx"), ("Budget.xlsx".into(), "".into()));
    }
}
