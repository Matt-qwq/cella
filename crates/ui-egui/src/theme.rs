//! Design tokens and fonts.
//!
//! Colours are our own. The chrome is a white tool surface on a cool blue-gray backplate (the title
//! bar, the tab strip, the formula-bar row), deep cool ink, and one cobalt for position: the
//! selection border and the selected header's letters are that cobalt, and the washes under a
//! selection are its light, low-saturation tint. The sheet keeps its own white page and black cell
//! text in both themes. Fonts come from the operating system at runtime (nothing bundled): the UI
//! uses the platform UI font, cells use the best available match for the workbook font
//! (Calibri/Carlito/Aptos/Arial…) with egui's built-in fonts as the last resort.

use std::sync::Arc;

use egui::{Color32, FontData, FontDefinitions, FontFamily, FontId, Stroke, Visuals};

/// WCAG relative luminance of a colour: the shared measure of the theme and icon tests.
#[cfg(test)]
pub(crate) fn luminance_of(c: Color32) -> f32 {
    let channel = |v: u8| {
        let s = f32::from(v) / 255.0;
        if s <= 0.03928 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * channel(c.r()) + 0.7152 * channel(c.g()) + 0.0722 * channel(c.b())
}

/// The contrast ratio between two colours, 1.0 (identical) to 21.0 (black on white).
#[cfg(test)]
pub(crate) fn contrast_ratio(a: Color32, b: Color32) -> f32 {
    let (x, y) = (luminance_of(a), luminance_of(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tokens {
    pub dark: bool,
    pub window: Color32,
    pub ribbon: Color32,
    pub ribbon_border: Color32,
    pub text: Color32,
    pub text_dim: Color32,
    pub text_disabled: Color32,
    pub accent: Color32,
    pub accent_dark: Color32,
    pub accent_soft: Color32,
    pub hover: Color32,
    pub pressed: Color32,
    pub separator: Color32,
    pub grid_bg: Color32,
    /// Behind the pages in Page Layout view.
    pub desk: Color32,
    pub gridline: Color32,
    pub header_bg: Color32,
    pub header_text: Color32,
    pub header_line: Color32,
    pub header_sel_bg: Color32,
    pub header_sel_text: Color32,
    pub header_all_bg: Color32,
    pub sel_fill: Color32,
    pub sel_border: Color32,
    pub input_bg: Color32,
    pub input_border: Color32,
    pub tab_bar: Color32,
    pub tab_active: Color32,
    pub status_bar: Color32,
    pub cell_text: Color32,
    pub menu_bg: Color32,
    pub shadow: Color32,
    pub danger: Color32,
    /// Background error checking: the corner triangle, and the warning button's diamond and mark.
    pub error_check_green: Color32,
    pub warning_fill: Color32,
    pub warning_ink: Color32,
    /// Info-bar (notice strip) fills, by severity.
    pub notice_warn_bg: Color32,
    pub notice_warn_border: Color32,
    pub notice_info_bg: Color32,
    pub notice_info_border: Color32,
    /// Focus crosshair (G): a very light low-saturation wash on the active row and column and a
    /// short tick where the headers meet the grid.
    pub crosshair_band: Color32,
    pub crosshair_tick: Color32,
}

impl Tokens {
    /// The light world: white paper and a white tool surface on a cool blue-gray backplate, deep
    /// cool ink, and one cobalt for position — the selection border and the selected header's
    /// letters are that cobalt, and the washes under a selection are its light, low-saturation tint.
    pub fn light() -> Tokens {
        Tokens {
            dark: false,
            window: Color32::from_rgb(0xE7, 0xED, 0xF5),
            ribbon: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            ribbon_border: Color32::from_rgb(0xCF, 0xDA, 0xE8),
            text: Color32::from_rgb(0x1A, 0x22, 0x30),
            text_dim: Color32::from_rgb(0x4C, 0x58, 0x68),
            text_disabled: Color32::from_rgb(0x98, 0xA3, 0xB3),
            accent: Color32::from_rgb(0x23, 0x59, 0xC4),
            accent_dark: Color32::from_rgb(0x1A, 0x46, 0xA0),
            accent_soft: Color32::from_rgb(0xD7, 0xE3, 0xF8),
            hover: Color32::from_rgb(0xED, 0xF2, 0xF9),
            pressed: Color32::from_rgb(0xDD, 0xE5, 0xF1),
            separator: Color32::from_rgb(0xCB, 0xD6, 0xE4),
            grid_bg: Color32::WHITE,
            desk: Color32::from_rgb(0xD2, 0xDA, 0xE6),
            gridline: Color32::from_rgb(0xE3, 0xE8, 0xEF),
            header_bg: Color32::from_rgb(0xED, 0xF1, 0xF7),
            header_text: Color32::from_rgb(0x3E, 0x4A, 0x5C),
            header_line: Color32::from_rgb(0xD3, 0xDC, 0xE8),
            header_sel_bg: Color32::from_rgb(0xD5, 0xE1, 0xF7),
            header_sel_text: Color32::from_rgb(0x23, 0x59, 0xC4),
            header_all_bg: Color32::from_rgb(0xCE, 0xDC, 0xF8),
            sel_fill: Color32::from_rgba_unmultiplied(0x23, 0x59, 0xC4, 0x22),
            sel_border: Color32::from_rgb(0x23, 0x59, 0xC4),
            input_bg: Color32::WHITE,
            input_border: Color32::from_rgb(0xC7, 0xD2, 0xE3),
            tab_bar: Color32::from_rgb(0xE7, 0xED, 0xF5),
            tab_active: Color32::WHITE,
            status_bar: Color32::from_rgb(0xE7, 0xED, 0xF5),
            cell_text: Color32::BLACK,
            menu_bg: Color32::WHITE,
            shadow: Color32::from_black_alpha(40),
            danger: Color32::from_rgb(0xB3, 0x26, 0x1E),
            error_check_green: Color32::from_rgb(0x1E, 0x8E, 0x3E),
            warning_fill: Color32::from_rgb(0xF2, 0xB7, 0x05),
            warning_ink: Color32::BLACK,
            notice_warn_bg: Color32::from_rgb(0xFF, 0xF4, 0xCE),
            notice_warn_border: Color32::from_rgb(0xF0, 0xC3, 0x6E),
            notice_info_bg: Color32::from_rgb(0xED, 0xF3, 0xFC),
            notice_info_border: Color32::from_rgb(0xBC, 0xD0, 0xEE),
            // Opaque: the band is composited over the white sheet as an ordinary cell background
            // (#5B7CB8 at alpha 0x10 over #FFFFFF).
            crosshair_band: Color32::from_rgb(0xF1, 0xF4, 0xF9),
            // G: the tick must read on the active header's blue wash (#C0D1F1 at 12 % tint) as
            // well as on the selected/idle header: cobalt #2359C4 gives 4.13:1 at its worst
            // (active row/col header) and 5.62:1 on the idle header.
            crosshair_tick: Color32::from_rgb(0x23, 0x59, 0xC4),
        }
    }

    /// The dark world: the same surfaces lifted off black and cooled toward blue, with a brighter
    /// cobalt — the page stays white paper with black cell text, so the theme lives in the chrome.
    pub fn dark() -> Tokens {
        Tokens {
            dark: true,
            window: Color32::from_rgb(0x26, 0x2C, 0x37),
            ribbon: Color32::from_rgb(0x2D, 0x33, 0x3E),
            ribbon_border: Color32::from_rgb(0x41, 0x4A, 0x59),
            text: Color32::from_rgb(0xE9, 0xED, 0xF3),
            text_dim: Color32::from_rgb(0xB6, 0xC0, 0xCE),
            text_disabled: Color32::from_rgb(0x6D, 0x77, 0x87),
            accent: Color32::from_rgb(0x9C, 0xC0, 0xFF),
            accent_dark: Color32::from_rgb(0x6C, 0x97, 0xEF),
            accent_soft: Color32::from_rgb(0x2F, 0x42, 0x5E),
            hover: Color32::from_rgb(0x37, 0x3F, 0x4C),
            pressed: Color32::from_rgb(0x41, 0x4B, 0x5A),
            separator: Color32::from_rgb(0x3D, 0x47, 0x54),
            grid_bg: Color32::WHITE,
            desk: Color32::from_rgb(0x29, 0x2F, 0x39),
            gridline: Color32::from_rgb(0xE3, 0xE8, 0xEF),
            header_bg: Color32::from_rgb(0x2E, 0x35, 0x40),
            header_text: Color32::from_rgb(0xC6, 0xCF, 0xDB),
            header_line: Color32::from_rgb(0x44, 0x4E, 0x5D),
            header_sel_bg: Color32::from_rgb(0x31, 0x44, 0x60),
            header_sel_text: Color32::from_rgb(0x9C, 0xC0, 0xFF),
            header_all_bg: Color32::from_rgb(0x3A, 0x4C, 0x6F),
            sel_fill: Color32::from_rgba_unmultiplied(0x4F, 0x7F, 0xF0, 0x2A),
            sel_border: Color32::from_rgb(0x4F, 0x7F, 0xF0),
            input_bg: Color32::from_rgb(0x1F, 0x24, 0x2D),
            input_border: Color32::from_rgb(0x4E, 0x59, 0x6A),
            tab_bar: Color32::from_rgb(0x26, 0x2C, 0x37),
            tab_active: Color32::from_rgb(0x31, 0x38, 0x44),
            status_bar: Color32::from_rgb(0x26, 0x2C, 0x37),
            cell_text: Color32::BLACK,
            menu_bg: Color32::from_rgb(0x2D, 0x33, 0x3E),
            shadow: Color32::from_black_alpha(90),
            danger: Color32::from_rgb(0xFF, 0x8A, 0x7A),
            error_check_green: Color32::from_rgb(0x4C, 0xC2, 0x6B),
            warning_fill: Color32::from_rgb(0xF2, 0xB7, 0x05),
            warning_ink: Color32::BLACK,
            notice_warn_bg: Color32::from_rgb(0x4A, 0x3F, 0x1E),
            notice_warn_border: Color32::from_rgb(0x7A, 0x67, 0x30),
            notice_info_bg: Color32::from_rgb(0x24, 0x30, 0x3F),
            notice_info_border: Color32::from_rgb(0x3C, 0x55, 0x73),
            crosshair_band: Color32::from_rgb(0xF0, 0xF3, 0xF9),
            crosshair_tick: Color32::from_rgb(0xA9, 0xBE, 0xE6),
        }
    }

    pub fn get(ctx: &egui::Context) -> Tokens {
        if high_contrast(ctx) {
            Tokens::high_contrast()
        } else if ctx.global_style().visuals.dark_mode {
            Tokens::dark()
        } else {
            Tokens::light()
        }
    }

    /// Excel-class high contrast: black chrome, white text, yellow accents and separators, and a
    /// yellow selection. The sheet keeps its white cells and black text (Excel's high-contrast
    /// themes do the same): the page is the document, not the chrome.
    pub fn high_contrast() -> Tokens {
        Tokens {
            dark: true,
            window: Color32::BLACK,
            ribbon: Color32::BLACK,
            ribbon_border: Color32::from_rgb(0xFF, 0xFF, 0x00),
            text: Color32::WHITE,
            text_dim: Color32::from_rgb(0xFF, 0xFF, 0x00),
            text_disabled: Color32::from_rgb(0x9E, 0x9E, 0x9E),
            accent: Color32::from_rgb(0x00, 0xFF, 0xFF),
            accent_dark: Color32::from_rgb(0x00, 0xC8, 0xC8),
            accent_soft: Color32::from_rgb(0x00, 0x3F, 0x3F),
            hover: Color32::from_rgb(0x26, 0x26, 0x26),
            pressed: Color32::from_rgb(0x3D, 0x3D, 0x3D),
            separator: Color32::WHITE,
            grid_bg: Color32::WHITE,
            desk: Color32::from_rgb(0x33, 0x33, 0x33),
            gridline: Color32::from_rgb(0x80, 0x80, 0x80),
            header_bg: Color32::BLACK,
            header_text: Color32::WHITE,
            header_line: Color32::WHITE,
            header_sel_bg: Color32::from_rgb(0xFF, 0xFF, 0x00),
            header_sel_text: Color32::BLACK,
            header_all_bg: Color32::from_rgb(0xFF, 0xFF, 0x00),
            sel_fill: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0x00, 0x40),
            sel_border: Color32::from_rgb(0xFF, 0xFF, 0x00),
            input_bg: Color32::BLACK,
            input_border: Color32::WHITE,
            tab_bar: Color32::BLACK,
            tab_active: Color32::from_rgb(0x26, 0x26, 0x26),
            status_bar: Color32::BLACK,
            cell_text: Color32::BLACK,
            menu_bg: Color32::BLACK,
            shadow: Color32::from_black_alpha(200),
            danger: Color32::from_rgb(0xFF, 0x7A, 0x7A),
            error_check_green: Color32::from_rgb(0x00, 0xFF, 0x00),
            warning_fill: Color32::from_rgb(0xFF, 0xFF, 0x00),
            warning_ink: Color32::BLACK,
            notice_warn_bg: Color32::BLACK,
            notice_warn_border: Color32::from_rgb(0xFF, 0xFF, 0x00),
            notice_info_bg: Color32::BLACK,
            notice_info_border: Color32::from_rgb(0x00, 0xFF, 0xFF),
            crosshair_band: Color32::from_rgb(0xE4, 0xFF, 0xFF),
            // G: high contrast's active header is yellow (#FFFF00 with the 12 % cyan tint to
            // #E0FF1F); the old cyan tick was 1.1:1 there. Black reads 18.5:1 on the yellow
            // header and 19.6:1 on the pure yellow selection fill, so the tick stays black.
            crosshair_tick: Color32::BLACK,
        }
    }
}

/// The egui-memory key the app sets each frame and [`Tokens::get`] reads: the app owns the
/// preference, the palette lookups (which only get a context) follow it.
fn high_contrast_key() -> egui::Id {
    egui::Id::unique("cella.high_contrast")
}

/// Whether the app asked for the high-contrast palette this frame.
pub fn high_contrast(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(high_contrast_key())).unwrap_or(false)
}

/// Records the preference for this frame's palette lookups (called once a frame by the app).
pub fn set_high_contrast(ctx: &egui::Context, on: bool) {
    ctx.data_mut(|d| d.insert_temp(high_contrast_key(), on));
}

pub const UI: &str = "ui";
pub const UI_BOLD: &str = "ui-bold";
pub const CELL: &str = "cell";
pub const CELL_BOLD: &str = "cell-bold";
pub const CELL_ITALIC: &str = "cell-italic";
pub const CELL_BOLD_ITALIC: &str = "cell-bold-italic";
pub const SERIF: &str = "serif";
pub const MONO: &str = "mono";

pub fn ui_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(UI.into()))
}
pub fn ui_bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(UI_BOLD.into()))
}

/// How many [`cell_family`] answers a thread keeps. A workbook draws nearly every cell in one
/// family, and the table is direct-mapped, so a sheet with more families than this only loses
/// hits, never correctness.
const FAMILY_SLOTS: usize = 8;

/// One memoised [`cell_family`] answer, tagged with the font-set generation it was computed under.
struct FamilySlot {
    generation: u64,
    name: String,
    bold: bool,
    italic: bool,
    family: FontFamily,
    /// What the painter has to fake for this role (see [`crate::fonts::Synthesis`]).
    synthesis: crate::fonts::Synthesis,
}

thread_local! {
    /// [`cell_family`]'s memo. Building the role key, taking the bound-family lock and hashing a
    /// `HashSet<String>` per visible cell is measurable on a full viewport, and the answer only
    /// changes when the font set is rebuilt (see [`crate::fonts::bound_generation`]).
    static FAMILY_MEMO: std::cell::RefCell<[Option<FamilySlot>; FAMILY_SLOTS]> =
        std::cell::RefCell::new(std::array::from_fn(|_| None));
}

/// The slot a lookup uses: the font name hashed with FNV-1a (a few bytes, no dependency) mixed
/// with the weight and slant, so families differing only in style rarely share one.
fn family_slot(name: &str, bold: bool, italic: bool) -> usize {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in name.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h ^= (u64::from(bold) << 1) | (u64::from(italic) << 2);
    (h % FAMILY_SLOTS as u64) as usize
}

/// The font family to use for a cell font name and weight.
///
/// When the name is an installed font whose faces were bound by [`font_definitions`], that family
/// is used; otherwise the name is bucketed to one of the built-in roles (mono/serif/cell). egui
/// panics on a family that was never bound, so the installed branch is gated on
/// [`crate::fonts::is_bound`] and never names a family egui hasn't been given.
///
/// The answer is memoised per thread (see [`FAMILY_MEMO`]): the grid asks once per visible cell,
/// every frame, and this is on that path.
pub fn cell_family(name: &str, bold: bool, italic: bool) -> FontFamily {
    cell_role_at(name, bold, italic, crate::fonts::bound_generation()).0
}

/// What the painter has to fake for this cell's font: 宋体 (`simsun.ttc`) is one regular face, so
/// its Bold is painted twice and its Italic sheared, the way Windows does it; 等线 has real faces
/// and answers [`crate::fonts::Synthesis::NONE`]. Same memo and same cost as [`cell_family`]: one
/// lookup per (name, weight, slant) per font set, never a per-cell font-file search.
pub fn cell_synthesis(name: &str, bold: bool, italic: bool) -> crate::fonts::Synthesis {
    cell_role_at(name, bold, italic, crate::fonts::bound_generation()).1
}

/// [`cell_family`] against a font set named by its generation.
///
/// The generation is a parameter so the memo can be tested without racing every other test in the
/// binary that binds fonts (which moves the live generation under this one's feet): a memo keyed by
/// a number is exactly as testable as the number is.
#[cfg(test)]
fn cell_family_at(name: &str, bold: bool, italic: bool, generation: u64) -> FontFamily {
    cell_role_at(name, bold, italic, generation).0
}

/// The memoised pair behind [`cell_family`] and [`cell_synthesis`]: the role family and what has to
/// be faked for it, computed together so a cell asks once.
fn cell_role_at(name: &str, bold: bool, italic: bool, generation: u64) -> (FontFamily, crate::fonts::Synthesis) {
    let slot = family_slot(name, bold, italic);
    let remembered = FAMILY_MEMO.with(|memo| {
        let memo = memo.borrow();
        match memo.get(slot).and_then(Option::as_ref) {
            Some(e) if e.generation == generation && e.bold == bold && e.italic == italic && e.name == name => Some((e.family.clone(), e.synthesis)),
            _ => None,
        }
    });
    if let Some(answer) = remembered {
        return answer;
    }
    let (family, synthesis) = resolve_cell_role(name, bold, italic);
    FAMILY_MEMO.with(|memo| {
        if let Some(slot) = memo.borrow_mut().get_mut(slot) {
            *slot = Some(FamilySlot { generation, name: name.to_owned(), bold, italic, family: family.clone(), synthesis });
        }
    });
    (family, synthesis)
}

/// [`cell_family`] without the memo: the role family built from the name and style.
#[cfg(test)]
fn resolve_cell_family(name: &str, bold: bool, italic: bool) -> FontFamily {
    resolve_cell_role(name, bold, italic).0
}

/// The role family for a cell font name and style, and what has to be faked for it.
fn resolve_cell_role(name: &str, bold: bool, italic: bool) -> (FontFamily, crate::fonts::Synthesis) {
    let role = crate::fonts::role_key(name, bold, italic);
    if crate::fonts::is_bound(&role) {
        return (FontFamily::Name(role.clone().into()), crate::fonts::synthesis(&role));
    }
    let lower = name.to_ascii_lowercase();
    if lower.contains("courier") || lower.contains("mono") || lower.contains("consolas") {
        return (FontFamily::Name(MONO.into()), crate::fonts::Synthesis::NONE);
    }
    if lower.contains("times")
        || lower.contains("georgia")
        || lower.contains("cambria")
        || lower.contains("serif") && !lower.contains("sans")
        || lower.contains("garamond")
    {
        return (FontFamily::Name(SERIF.into()), crate::fonts::Synthesis::NONE);
    }
    let role = match (bold, italic) {
        (true, true) => CELL_BOLD_ITALIC,
        (true, false) => CELL_BOLD,
        (false, true) => CELL_ITALIC,
        (false, false) => CELL,
    };
    (FontFamily::Name(role.into()), crate::fonts::synthesis(role))
}

/// Width in points, at 100% zoom, of one line of cell text drawn as the grid draws it: in the
/// face [`cell_family`] picks, which on a machine without the named font is a wider or narrower
/// substitute (#1316). A family the active font set doesn't have yet (bound fonts apply from the
/// next frame) falls back to the engine's estimate rather than letting egui panic on it.
///
/// `exact` lays the text out (a galley kept until the end of the frame); otherwise the glyph
/// advances are summed without kerning, which is cheap and never narrower. This takes the
/// Context lock (`fonts_mut`): never call it, or run a command, while an egui lock is held.
pub fn cell_text_width(ctx: &egui::Context, text: &str, font: &cella_engine::model::Font, exact: bool) -> f32 {
    let family = cell_family(&font.name, font.bold, font.italic);
    let id = FontId::new(font.size * 96.0 / 72.0, family);
    ctx.fonts_mut(|f| {
        f.families().contains(&id.family).then(|| {
            if exact {
                f.layout_no_wrap(text.to_owned(), id, Color32::PLACEHOLDER).size().x
            } else {
                // Half a point covers the galley's rounding of its width up to the pixel grid.
                text.chars().map(|c| f.glyph_width(&id, c)).sum::<f32>() + 0.5
            }
        })
    })
    .unwrap_or_else(|| cella_engine::cmd::format::approx_text_width(text, font.size, font.bold))
}

/// Whether epaint can open face `index` of this font file and it maps characters to glyphs.
/// epaint panics (in `Context::set_fonts`, i.e. on startup) on a face it can't open, so every font
/// file we did not ship is checked first with the same parser and the same call epaint makes
/// (`skrifa::FontRef::from_index`): a corrupt file, something that is not an sfnt at all, or a
/// collection index past the end is rejected instead of crashing the app (#226). A face whose
/// character map is unreadable (a truncated file) would open but draw nothing, so it is refused
/// too and the next candidate gets its turn.
pub(crate) fn font_parses(bytes: &[u8], index: u32) -> bool {
    use skrifa::MetadataProvider;
    skrifa::FontRef::from_index(bytes, index).is_ok_and(|font| font.charmap().has_map())
}

/// Loads the first candidate that exists and parses. A file that exists but can't be parsed is
/// skipped with a warning and the next candidate is tried.
fn try_load(paths: &[(&str, u32)]) -> Option<FontData> {
    for (p, index) in paths {
        if let Some(bytes) = font_file(p, *index) {
            let mut fd = FontData::from_static(bytes);
            fd.index = *index;
            return Some(fd);
        }
    }
    None
}

/// The interface and script fallback font files, each read once per run and kept for the rest of
/// it. egui copies an owned font's bytes into its text engine and keeps the original too
/// (`epaint`'s `blob_from_font_data`), so every one of these files was in memory twice, about
/// 100 MB on a Mac; bytes it borrows for `'static` it shares instead. These faces are loaded by
/// every font rebuild for as long as the app runs, so keeping them costs nothing, and rebuilds no
/// longer read them from disk again. Only a file that parses is kept: a missing or broken one is
/// looked for again next time.
fn font_file(path: &str, index: u32) -> Option<&'static [u8]> {
    static FILES: std::sync::Mutex<std::collections::BTreeMap<String, &'static [u8]>> = std::sync::Mutex::new(std::collections::BTreeMap::new());
    let mut files = FILES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(&bytes) = files.get(path) {
        return font_parses(bytes, index).then_some(bytes);
    }
    let bytes = std::fs::read(path).ok()?;
    if !font_parses(&bytes, index) {
        log::warn!("skipping font {path} (face {index}): not a font file egui can read");
        return None;
    }
    let bytes: &'static [u8] = Box::leak(bytes.into_boxed_slice());
    files.insert(path.to_string(), bytes);
    Some(bytes)
}

/// Last line of defence before [`FontDefinitions`] reach egui: drops every face epaint could not
/// parse (and its key from every family), so a bad font costs a fallback, never a crash.
pub(crate) fn drop_unparseable_fonts(fonts: &mut FontDefinitions) {
    let bad: Vec<String> = fonts.font_data.iter().filter(|(_, fd)| !font_parses((*fd.font).as_ref(), fd.index)).map(|(k, _)| k.clone()).collect();
    for key in &bad {
        log::warn!("dropping font {key:?}: egui can't parse it");
        fonts.font_data.remove(key);
    }
    if !bad.is_empty() {
        for chain in fonts.families.values_mut() {
            chain.retain(|k| !bad.contains(k));
        }
    }
}

fn home_fonts(file: &str) -> String {
    let home = std::env::var("HOME").unwrap_or_default();
    format!("{home}/Library/Fonts/{file}")
}

/// Candidate font files per role, in preference order.
fn candidates(role: &str) -> Vec<(String, u32)> {
    let mac_sys = "/System/Library/Fonts";
    let mac_sup = "/System/Library/Fonts/Supplemental";
    let win = std::env::var("WINDIR").map(|w| format!("{w}\\Fonts")).unwrap_or_else(|_| "C:\\Windows\\Fonts".into());
    // ChromeOS's Linux container (Crostini) mounts the host's fonts under `chromeos/` (#1762).
    let lin = ["/usr/share/fonts/truetype", "/usr/share/fonts", "/usr/local/share/fonts", "/usr/share/fonts/TTF", "/usr/share/fonts/chromeos"];
    let mut v: Vec<(String, u32)> = Vec::new();
    let mut add = |s: String, i: u32| v.push((s, i));
    match role {
        "ui" => {
            add(format!("{mac_sys}/SFNS.ttf"), 0);
            add(format!("{mac_sys}/HelveticaNeue.ttc"), 0);
            add(format!("{win}\\segoeui.ttf"), 0);
            for d in lin {
                add(format!("{d}/cantarell/Cantarell-Regular.otf"), 0);
                add(format!("{d}/noto/NotoSans-Regular.ttf"), 0);
                add(format!("{d}/dejavu/DejaVuSans.ttf"), 0);
                add(format!("{d}/liberation/LiberationSans-Regular.ttf"), 0);
            }
            // Fedora keeps each family in its own package folder (#54).
            add("/usr/share/fonts/abattis-cantarell-fonts/Cantarell-Regular.otf".into(), 0);
            add("/usr/share/fonts/google-noto/NotoSans-Regular.ttf".into(), 0);
            add("/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf".into(), 0);
            add("/usr/share/fonts/liberation-sans-fonts/LiberationSans-Regular.ttf".into(), 0);
        }
        "ui-bold" => {
            add(format!("{mac_sys}/HelveticaNeue.ttc"), 1);
            add(format!("{win}\\segoeuib.ttf"), 0);
            for d in lin {
                add(format!("{d}/noto/NotoSans-Bold.ttf"), 0);
                add(format!("{d}/dejavu/DejaVuSans-Bold.ttf"), 0);
                add(format!("{d}/liberation/LiberationSans-Bold.ttf"), 0);
            }
            add("/usr/share/fonts/google-noto/NotoSans-Bold.ttf".into(), 0);
            add("/usr/share/fonts/dejavu-sans-fonts/DejaVuSans-Bold.ttf".into(), 0);
            add("/usr/share/fonts/liberation-sans-fonts/LiberationSans-Bold.ttf".into(), 0);
        }
        "cell" | "cell-bold" | "cell-italic" | "cell-bold-italic" => {
            let (carlito, calibri_win, calibri_mac, arial_mac, arial_win, lib, dejavu) = match role {
                "cell" => {
                    ("Carlito-Regular.ttf", "calibri.ttf", "Calibri.ttf", "Arial.ttf", "arial.ttf", "LiberationSans-Regular.ttf", "DejaVuSans.ttf")
                }
                "cell-bold" => (
                    "Carlito-Bold.ttf",
                    "calibrib.ttf",
                    "Calibri Bold.ttf",
                    "Arial Bold.ttf",
                    "arialbd.ttf",
                    "LiberationSans-Bold.ttf",
                    "DejaVuSans-Bold.ttf",
                ),
                "cell-italic" => (
                    "Carlito-Italic.ttf",
                    "calibrii.ttf",
                    "Calibri Italic.ttf",
                    "Arial Italic.ttf",
                    "ariali.ttf",
                    "LiberationSans-Italic.ttf",
                    "DejaVuSans-Oblique.ttf",
                ),
                _ => (
                    "Carlito-BoldItalic.ttf",
                    "calibriz.ttf",
                    "Calibri Bold Italic.ttf",
                    "Arial Bold Italic.ttf",
                    "arialbi.ttf",
                    "LiberationSans-BoldItalic.ttf",
                    "DejaVuSans-BoldOblique.ttf",
                ),
            };
            // Calibri if the user has it installed system-wide (never from an Office bundle).
            add(format!("/Library/Fonts/{calibri_mac}"), 0);
            add(home_fonts(calibri_mac), 0);
            add(format!("{win}\\{calibri_win}"), 0);
            for d in lin {
                add(format!("{d}/crosextra/{carlito}"), 0);
                add(format!("{d}/carlito/{carlito}"), 0);
            }
            // Fedora keeps each family in its own package folder, as for the UI fonts (#54).
            add(format!("/usr/share/fonts/google-carlito-fonts/{carlito}"), 0);
            add(home_fonts(carlito), 0);
            add(format!("{mac_sup}/{arial_mac}"), 0);
            add(format!("{win}\\{arial_win}"), 0);
            for d in lin {
                add(format!("{d}/liberation/{lib}"), 0);
                add(format!("{d}/dejavu/{dejavu}"), 0);
            }
            add(format!("/usr/share/fonts/liberation-sans-fonts/{lib}"), 0);
            add(format!("/usr/share/fonts/dejavu-sans-fonts/{dejavu}"), 0);
        }
        "serif" => {
            add(format!("{mac_sup}/Times New Roman.ttf"), 0);
            add(format!("{win}\\times.ttf"), 0);
            for d in lin {
                add(format!("{d}/liberation/LiberationSerif-Regular.ttf"), 0);
                add(format!("{d}/dejavu/DejaVuSerif.ttf"), 0);
            }
            add("/usr/share/fonts/liberation-serif-fonts/LiberationSerif-Regular.ttf".into(), 0);
            add("/usr/share/fonts/dejavu-serif-fonts/DejaVuSerif.ttf".into(), 0);
        }
        "mono" => {
            add(format!("{mac_sys}/SFNSMono.ttf"), 0);
            add(format!("{mac_sys}/Menlo.ttc"), 0);
            add(format!("{win}\\consola.ttf"), 0);
            for d in lin {
                add(format!("{d}/dejavu/DejaVuSansMono.ttf"), 0);
            }
            add("/usr/share/fonts/dejavu-sans-mono-fonts/DejaVuSansMono.ttf".into(), 0);
            // Fedora installs DejaVu Sans Mono only on request. Liberation Mono comes with LibreOffice
            // (in Workstation and KDE by default), Noto Sans Mono (variable, Regular by default) always.
            for d in lin {
                add(format!("{d}/liberation/LiberationMono-Regular.ttf"), 0);
            }
            add("/usr/share/fonts/liberation-mono-fonts/LiberationMono-Regular.ttf".into(), 0);
            add("/usr/share/fonts/google-noto-vf/NotoSansMono[wght].ttf".into(), 0);
        }
        _ => {}
    }
    v
}

/// Builds the font set from system fonts (with egui's defaults as fallback), with the default
/// (non-Japanese) Han order. Never reads the host locale, so tests and snapshots are stable.
pub fn font_definitions() -> FontDefinitions {
    font_definitions_for_language(crate::i18n::Language::En)
}

/// Which Han face leads the fallback chain. Both Han faces cover kana and most kanji, so this only
/// decides glyph shapes (and which face catches a glyph the other lacks); switching between two
/// languages with the same order needs no font rebuild.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HanOrder {
    /// Japanese glyph shapes first, for Japanese workbook text.
    Japanese,
    /// Simplified Chinese first: the widest Han coverage, and the order both shipped interface
    /// languages read.
    Chinese,
}

impl HanOrder {
    pub fn of(language: crate::i18n::Language) -> Self {
        match language {
            // English only draws the CJK inside workbook text and the Chinese interface is
            // Chinese: neither asks for Japanese glyph shapes.
            crate::i18n::Language::En | crate::i18n::Language::Zh => Self::Chinese,
        }
    }
}

/// Builds the font set with the Han fallback faces ordered for the interface language.
pub fn font_definitions_for_language(language: crate::i18n::Language) -> FontDefinitions {
    font_definitions_with(language, &[], &[])
}

/// [`font_definitions_for_language`] that also binds the workbook fonts in `used` that are
/// installed, so cells set in them render with them; the rest fall back to the roles. The bound
/// families are recorded in [`crate::fonts`] so [`cell_family`] only names a family egui has.
///
/// `ea` names the workbook's East Asian typeface (the theme's 宋体, see
/// [`cella_model::Theme::body_ea_font`]): its faces go behind every workbook family, so the
/// Chinese in a Calibri cell is drawn in 宋体 the way Excel and WPS draw it.
pub fn font_definitions_with(language: crate::i18n::Language, used: &[String], ea: &[String]) -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let base_prop: Vec<String> = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let base_mono: Vec<String> = fonts.families.get(&FontFamily::Monospace).cloned().unwrap_or_default();
    let mut bound: Vec<crate::fonts::BoundRole> = Vec::new();
    // The non-Latin fallback faces have to sit at the end of each chain: a Latin font owns Latin,
    // and epaint picks the first face that has the glyph, so they only catch their own scripts.
    let fallback = load_fallback(&mut fonts, HanOrder::of(language));
    let bold_fallback = load_bold_fallback(&mut fonts);
    for role in [UI, UI_BOLD, CELL, CELL_BOLD, CELL_ITALIC, CELL_BOLD_ITALIC, SERIF, MONO] {
        let paths = candidates(role);
        let refs: Vec<(&str, u32)> = paths.iter().map(|(p, i)| (p.as_str(), *i)).collect();
        let mut chain: Vec<String> = Vec::new();
        if let Some(mut fd) = try_load(&refs) {
            // Helvetica Neue Bold's own TrueType hints close Cyrillic е into ө at 13 pt on a Retina
            // screen (#1184). Core Text never runs them, so this draws it the way macOS does.
            if cfg!(target_os = "macos") && role == UI_BOLD {
                fd.tweak.hinting = Some(false);
            }
            let key = format!("sys-{role}");
            fonts.font_data.insert(key.clone(), Arc::new(fd));
            chain.push(key);
        } else if role == UI_BOLD {
            chain.push(format!("sys-{UI}"));
        } else if role.starts_with("cell-") {
            chain.push(format!("sys-{CELL}"));
        }
        chain.extend(if role == MONO { base_mono.clone() } else { base_prop.clone() });
        // Bold interface text takes its Han glyphs from the bold face, ahead of the regular
        // fallbacks. Only this family: the cell roles fake a missing weight themselves (the
        // decision is made when they are bound), and doubling it there would embolden twice.
        if role == UI_BOLD
            && let Some(key) = &bold_fallback
        {
            chain.push(key.clone());
        }
        chain.extend(fallback.iter().cloned());
        chain.retain(|k| fonts.font_data.contains_key(k));
        let synthesis = builtin_synthesis(role, &chain);
        fonts.families.insert(FontFamily::Name(role.into()), chain);
        bound.push(crate::fonts::BoundRole { key: role.to_string(), synthesis });
    }
    // Installed workbook fonts, so a cell's chosen font actually renders in it. The workbook's
    // East Asian face follows each of them, for the scripts the Latin face has no glyphs for.
    let script: Vec<crate::fonts::Face> = ea.iter().flat_map(|name| crate::fonts::faces_of(name)).collect();
    for family in crate::fonts::installed_among(used) {
        bound.extend(if script.is_empty() {
            crate::fonts::bind_family(&mut fonts, &family)
        } else {
            crate::fonts::bind_family_with_script(&mut fonts, &family, &script)
        });
    }
    // Interface text (formula bar, name box, dialogs) falls back to the cell font before the
    // script faces: whatever a cell can draw, the formula bar can draw too, even where no script
    // fallback face was found (#349: macOS UI font without Hebrew, cells in Arial with it).
    let cell_key = format!("sys-{CELL}");
    if fonts.font_data.contains_key(&cell_key) {
        for role in [UI, UI_BOLD, SERIF, MONO] {
            if let Some(chain) = fonts.families.get_mut(&FontFamily::Name(role.into()))
                && !chain.contains(&cell_key)
            {
                let at = chain.iter().position(|k| fallback.contains(k)).unwrap_or(chain.len());
                chain.insert(at, cell_key.clone());
            }
        }
    }
    // Default proportional text in widgets uses the UI font.
    if let Some(ui) = fonts.families.get(&FontFamily::Name(UI.into())).cloned() {
        fonts.families.insert(FontFamily::Proportional, ui);
    }
    drop_unparseable_fonts(&mut fonts);
    // Only families egui still has data for count as bound (a dropped face can empty a chain).
    bound.retain(|r| fonts.families.get(&FontFamily::Name(r.key.as_str().into())).is_some_and(|c| !c.is_empty()));
    crate::fonts::set_bound(bound.into_iter().map(|r| (r.key, r.synthesis)));
    fonts
}

/// What a built-in cell role has to fake: its candidates are files named per style
/// (`calibrib.ttf`, `arialbi.ttf`), so a chain that starts with one of those has the face it
/// asked for. A machine with none of them (no Calibri, Carlito, Arial, Liberation or DejaVu) chains
/// down to the plain regular `sys-cell`, and then the weight or slant is synthesised, as for a
/// workbook family that ships only one face.
fn builtin_synthesis(role: &str, chain: &[String]) -> crate::fonts::Synthesis {
    let head = chain.first().map(String::as_str).unwrap_or_default();
    let bold = matches!(role, CELL_BOLD | CELL_BOLD_ITALIC) && head != "sys-cell-bold" && head != "sys-cell-bold-italic";
    let italic = matches!(role, CELL_ITALIC | CELL_BOLD_ITALIC) && head != "sys-cell-italic" && head != "sys-cell-bold-italic";
    crate::fonts::Synthesis { bold, italic }
}

/// Loads the system non-Latin fallback faces (one file per script family) and returns their keys so
/// every family can carry them as fallback. egui's bundled fonts have no coverage beyond Latin, so
/// without this a Thai, Hebrew, Japanese or Chinese workbook shows tofu boxes even though the text
/// was read correctly. With a face installed those scripts get real glyphs instead of tofu; nothing
/// is bundled, and a machine without the face keeps the old behaviour.
fn load_fallback(fonts: &mut FontDefinitions, han: HanOrder) -> Vec<String> {
    let mut keys = Vec::new();
    // Files already loaded as a fallback face. A file serves at most one key: the region-merged
    // Noto Sans CJK .ttc found for Han also carries Hangul (and Tahoma carries both Thai and
    // Hebrew), so loading it again for a later script would only duplicate tens of MB in memory.
    let mut loaded: Vec<String> = Vec::new();
    for (key, cands) in fallback_faces(han) {
        for (path, index) in &cands {
            if loaded.contains(path) {
                break; // a face loaded for an earlier script already covers this one
            }
            if let Some(mut fd) = try_load(&[(path.as_str(), *index)]) {
                // Complex scripts benefit from the unhinted outlines: a hinted CJK stroke at 12 pt
                // is a one-pixel line with the curves snapped square.
                fd.tweak.hinting = Some(false);
                // A variable collection's default instance can be lighter than the regular weight
                // the interface asks for: Fedora's NotoSansCJK-VF.ttc defaults to Thin (wght 100),
                // which drew every Chinese label as a hairline beside regular Latin. A static face,
                // or one already at regular or heavier, is left exactly as it is.
                crate::fonts::pin_regular_weight(&mut fd);
                fonts.font_data.insert(key.to_string(), Arc::new(fd));
                keys.push(key.to_string());
                loaded.push(path.clone());
                break;
            }
        }
    }
    keys
}

/// Every fallback face we look for, in chain order: `(key, candidate files)`. One file per script
/// family is enough — epaint picks the first face with the glyph, and a script's glyphs live in one
/// file. Order only matters between faces that both cover a glyph (Japanese vs Chinese kanji), so
/// the interface language reorders the two Han entries and nothing else.
fn fallback_faces(han: HanOrder) -> Vec<(&'static str, Vec<(String, u32)>)> {
    let ja = ("sys-cjk-han-ja", cjk_han_japanese());
    let zh = ("sys-cjk-han-zh", cjk_han_simplified());
    let (first, second) = match han {
        HanOrder::Japanese => (ja, zh),
        HanOrder::Chinese => (zh, ja),
    };
    vec![
        first,
        second,
        ("sys-cjk-hangul", cjk_hangul()),
        ("sys-thai", thai()),
        ("sys-lao", lao()),
        ("sys-hebrew", hebrew()),
        ("sys-arabic", arabic()),
        ("sys-devanagari", devanagari()),
        ("sys-symbols", symbols()),
        ("sys-symbols-2", symbols_more()),
        ("sys-symbols-3", symbols_math()),
    ]
}

/// Arabic faces. A workbook face that covers Arabic (Calibri, Arial, Segoe UI) is used first; this
/// is the fallback for the machine whose family has none — Windows always has Segoe UI and Tahoma,
/// macOS has Geeza Pro, and a Linux box usually has Noto Sans Arabic or DejaVu Sans.
fn arabic() -> Vec<(String, u32)> {
    let mac_sys = "/System/Library/Fonts";
    let mac_sup = "/System/Library/Fonts/Supplemental";
    let win = std::env::var("WINDIR").map(|w| format!("{w}\\Fonts")).unwrap_or_else(|_| "C:\\Windows\\Fonts".into());
    let mut v: Vec<(String, u32)> = Vec::new();
    v.push((format!("{win}\\segoeui.ttf"), 0)); // Segoe UI, Arabic since Windows 8
    v.push((format!("{win}\\tahoma.ttf"), 0));
    v.push((format!("{win}\\arial.ttf"), 0));
    v.push((format!("{mac_sys}/GeezaPro.ttc"), 0));
    v.push((format!("{mac_sup}/GeezaPro.ttc"), 0));
    for d in [
        "/usr/share/fonts/truetype/noto",
        "/usr/share/fonts/opentype/noto",
        "/usr/share/fonts/truetype",
        "/usr/share/fonts/google-noto",
        "/usr/share/fonts",
    ] {
        v.push((format!("{d}/NotoSansArabic-Regular.ttf"), 0));
        v.push((format!("{d}/NotoSansArabic[wght].ttf"), 0));
    }
    v.push(("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf".into(), 0));
    v.push(("/usr/share/fonts/freefont/FreeSerif.ttf".into(), 0));
    // Fedora keeps each font family in its own package folder, so the variable face lives in
    // `google-noto-vf/` and none of the layouts above matches. Without this entry the chain ends
    // with no Arabic face at all, and those cells draw tofu. (Found by the contact sheet, whose
    // harness refuses tofu: egui_kittest selects the Panic missing-glyph policy.) Last, so
    // wherever an earlier candidate matched nothing changes.
    v.push(("/usr/share/fonts/google-noto-vf/NotoSansArabic[wght].ttf".into(), 0));
    v
}

/// Devanagari faces, so a Hindi workbook draws its cells instead of boxes. Windows ships Nirmala
/// UI (and Mangal with the Indic support files); macOS has Kohinoor Devanagari and Devanagari Sangam
/// MN; Linux distributions ship Noto Sans Devanagari, Lohit or FreeSerif. Nothing is bundled.
fn devanagari() -> Vec<(String, u32)> {
    let mac_sys = "/System/Library/Fonts";
    let mac_sup = "/System/Library/Fonts/Supplemental";
    let win = std::env::var("WINDIR").map(|w| format!("{w}\\Fonts")).unwrap_or_else(|_| "C:\\Windows\\Fonts".into());
    let lin = [
        "/usr/share/fonts/truetype/noto",
        "/usr/share/fonts/opentype/noto",
        "/usr/share/fonts/truetype",
        "/usr/share/fonts",
        "/usr/share/fonts/chromeos/noto", // ChromeOS's Linux container (#1762)
    ];
    let mut v: Vec<(String, u32)> = Vec::new();
    v.push((format!("{win}\\Nirmala.ttc"), 0)); // Nirmala UI
    v.push((format!("{win}\\NirmalaB.ttc"), 0));
    v.push((format!("{win}\\mangal.ttf"), 0)); // Mangal
    v.push((format!("{mac_sys}/Kohinoor.ttc"), 0)); // Kohinoor Devanagari
    v.push((format!("{mac_sup}/Devanagari Sangam MN.ttc"), 0));
    v.push((format!("{mac_sup}/DevanagariMT.ttc"), 0));
    for d in lin {
        v.push((format!("{d}/NotoSansDevanagari-Regular.ttf"), 0));
        v.push((format!("{d}/lohit-devanagari/Lohit-Devanagari.ttf"), 0));
    }
    v.push(("/usr/share/fonts/google-noto-vf/NotoSansDevanagari[wght].ttf".into(), 0));
    v.push(("/usr/share/fonts/freefont/FreeSerif.ttf".into(), 0));
    v
}

/// Linux directories that hold CJK fonts across distributions: Debian/Ubuntu (`opentype/noto`,
/// `truetype/wqy`), Fedora (`google-noto-cjk`, the `google-noto-sans-cjk-vf-fonts` variable
/// collection newer releases ship, and the static `google-noto-sans-cjk-fonts` collection that
/// carries the bold face), Arch (`noto-cjk`, `wenquanyi`), ChromeOS's Linux
/// container (`chromeos/notocjk`, #1762), plus local and
/// flat layouts. Flatpak exposes the same host layouts through read-only font mounts.
const LINUX_CJK_DIRS: [&str; 28] = [
    // Flatpak mounts host fonts here without a broad filesystem permission. Keep the same
    // distribution layouts as below; /usr/share/fonts inside the sandbox belongs to the runtime.
    "/run/host/fonts/opentype/noto",
    "/run/host/fonts/google-noto-cjk",
    "/run/host/fonts/google-noto-sans-cjk-vf-fonts",
    "/run/host/fonts/google-noto-sans-cjk-fonts",
    "/run/host/fonts/wqy-microhei-fonts",
    "/run/host/fonts/noto-cjk",
    "/run/host/fonts/truetype/noto",
    "/run/host/fonts/noto",
    "/run/host/fonts/truetype",
    "/run/host/fonts/TTF",
    "/run/host/fonts",
    "/run/host/local-fonts",
    "/run/host/local-fonts/noto-cjk",
    "/run/host/user-fonts",
    "/usr/share/fonts/opentype/noto",
    "/usr/share/fonts/google-noto-cjk",
    "/usr/share/fonts/google-noto-sans-cjk-vf-fonts",
    "/usr/share/fonts/google-noto-sans-cjk-fonts",
    "/usr/share/fonts/wqy-microhei-fonts",
    "/usr/share/fonts/noto-cjk",
    "/usr/share/fonts/truetype/noto",
    "/usr/share/fonts/noto",
    "/usr/share/fonts/truetype",
    "/usr/share/fonts/TTF",
    "/usr/share/fonts",
    "/usr/local/share/fonts",
    "/usr/local/share/fonts/noto-cjk",
    "/usr/share/fonts/chromeos/notocjk",
];

/// Japanese Han + Kana faces (Japanese kanji glyph shapes).
///
/// The region-merged `NotoSansCJK-Regular.ttc` holds one face per locale (JP 0, KR 1, SC 2, TC 3,
/// HK 4) with the same glyph coverage, so the index only picks glyph shapes. Whichever Han list
/// comes first loads it; [`load_fallback`] does not load the same file again for the other.
fn cjk_han_japanese() -> Vec<(String, u32)> {
    let mac = "/System/Library/Fonts";
    let win = std::env::var("WINDIR").map(|w| format!("{w}\\Fonts")).unwrap_or_else(|_| "C:\\Windows\\Fonts".into());
    let mut v: Vec<(String, u32)> = Vec::new();
    v.push((format!("{win}\\YuGothR.ttc"), 0)); // Yu Gothic
    v.push((format!("{win}\\msgothic.ttc"), 0)); // MS Gothic
    v.push((format!("{mac}/ヒラギノ角ゴシック W3.ttc"), 0)); // Hiragino Sans
    for d in LINUX_CJK_DIRS {
        v.push((format!("{d}/NotoSansCJKjp-Regular.otf"), 0));
        v.push((format!("{d}/NotoSansCJK-Regular.ttc"), 0)); // JP face
        v.push((format!("{d}/NotoSansCJK-VF.ttc"), 0)); // variable collection (Fedora): JP face
    }
    v
}

/// Simplified Chinese Han faces. Loaded apart from the Japanese ones so a glyph one family lacks
/// (simplified-only hanzi in a Japanese font) still falls through to a real glyph.
fn cjk_han_simplified() -> Vec<(String, u32)> {
    let mac = "/System/Library/Fonts";
    let win = std::env::var("WINDIR").map(|w| format!("{w}\\Fonts")).unwrap_or_else(|_| "C:\\Windows\\Fonts".into());
    let mut v: Vec<(String, u32)> = Vec::new();
    v.push((format!("{win}\\msyh.ttc"), 0)); // Microsoft YaHei
    v.push((format!("{win}\\simsun.ttc"), 0)); // SimSun
    v.push((format!("{win}\\simhei.ttf"), 0)); // SimHei
    v.push((format!("{mac}/Hiragino Sans GB.ttc"), 0)); // ships on every recent macOS
    v.push((format!("{mac}/PingFang.ttc"), 0)); // older macOS only; now a downloadable asset
    for d in LINUX_CJK_DIRS {
        v.push((format!("{d}/NotoSansCJKsc-Regular.otf"), 0));
        v.push((format!("{d}/NotoSansCJK-Regular.ttc"), 2)); // SC face
        v.push((format!("{d}/NotoSansCJK-VF.ttc"), 2)); // variable collection (Fedora): SC face
    }
    for d in LINUX_CJK_DIRS {
        v.push((format!("{d}/wqy/wqy-microhei.ttc"), 0));
        v.push((format!("{d}/wenquanyi/wqy-microhei.ttc"), 0));
        v.push((format!("{d}/wqy-microhei.ttc"), 0));
    }
    v
}

/// Bold Han faces, for the interface's bold family (see [`load_bold_fallback`]). A static bold
/// collection only: a variable font's weight axis is not reachable through egui's font data, so a
/// machine that ships just the variable collection keeps the regular face for bold text.
fn cjk_han_bold() -> Vec<(String, u32)> {
    let win = std::env::var("WINDIR").map(|w| format!("{w}\\Fonts")).unwrap_or_else(|_| "C:\\Windows\\Fonts".into());
    let mut v: Vec<(String, u32)> = Vec::new();
    v.push((format!("{win}\\msyhbd.ttc"), 0)); // Microsoft YaHei Bold
    v.push((format!("{win}\\simhei.ttf"), 0)); // SimHei
    for d in LINUX_CJK_DIRS {
        v.push((format!("{d}/NotoSansCJKsc-Bold.otf"), 0));
        v.push((format!("{d}/NotoSansCJK-Bold.ttc"), 2)); // SC face, as in the regular collection
    }
    v
}

/// The key of the bold Han face in `fonts`, once one is loaded.
///
/// The interface's bold family starts with a Latin bold face, which has no Han glyphs, and ends
/// with the regular script fallbacks: without a bold face of its own every Chinese heading drew at
/// regular weight right beside its bold Latin words ("从 **Web**", "关于 **Cella**"). Cells fake
/// the weight by drawing twice; interface text cannot, so it gets the real face when one is
/// installed, and the regular one when none is (nothing is bundled).
fn load_bold_fallback(fonts: &mut FontDefinitions) -> Option<String> {
    for (path, index) in cjk_han_bold() {
        if let Some(mut fd) = try_load(&[(path.as_str(), index)]) {
            // As for the regular script faces: a hinted CJK stroke at 12 pt is a one-pixel line.
            fd.tweak.hinting = Some(false);
            let key = "sys-cjk-han-bold".to_string();
            fonts.font_data.insert(key.clone(), Arc::new(fd));
            return Some(key);
        }
    }
    None
}

/// Hangul faces (Korean). The Han faces above that come from the region-merged Noto Sans CJK file
/// already carry Hangul; [`load_fallback`] then skips this list rather than load the file twice.
fn cjk_hangul() -> Vec<(String, u32)> {
    let mac = "/System/Library/Fonts";
    let win = std::env::var("WINDIR").map(|w| format!("{w}\\Fonts")).unwrap_or_else(|_| "C:\\Windows\\Fonts".into());
    let mut v: Vec<(String, u32)> = Vec::new();
    v.push((format!("{win}\\malgun.ttf"), 0)); // Malgun Gothic
    v.push((format!("{mac}/AppleSDGothicNeo.ttc"), 0));
    for d in LINUX_CJK_DIRS {
        v.push((format!("{d}/NotoSansCJKkr-Regular.otf"), 0));
        v.push((format!("{d}/NotoSansCJK-Regular.ttc"), 1)); // KR face
        v.push((format!("{d}/NotoSansCJK-VF.ttc"), 1)); // variable collection (Fedora): KR face
    }
    v
}

/// Thai faces. Windows ships Leelawadee UI and Tahoma/Microsoft Sans Serif (both carry Thai);
/// macOS has Thonburi; Linux usually has Noto Sans Thai or Garuda.
fn thai() -> Vec<(String, u32)> {
    let mac_sys = "/System/Library/Fonts";
    let mac_sup = "/System/Library/Fonts/Supplemental";
    let win = std::env::var("WINDIR").map(|w| format!("{w}\\Fonts")).unwrap_or_else(|_| "C:\\Windows\\Fonts".into());
    let lin = [
        "/usr/share/fonts/truetype/noto",
        "/usr/share/fonts/opentype/noto",
        "/usr/share/fonts/truetype",
        "/usr/share/fonts",
        "/usr/share/fonts/chromeos/noto", // ChromeOS's Linux container (#1762)
    ];
    let mut v: Vec<(String, u32)> = Vec::new();
    v.push((format!("{win}\\LeelawUI.ttf"), 0)); // Leelawadee UI
    v.push((format!("{win}\\tahoma.ttf"), 0)); // Tahoma
    v.push((format!("{win}\\micross.ttf"), 0)); // Microsoft Sans Serif
    v.push((format!("{mac_sup}/Thonburi.ttc"), 0));
    v.push((format!("{mac_sys}/SukhumvitSet.ttc"), 0));
    for d in lin {
        v.push((format!("{d}/NotoSansThai-Regular.ttf"), 0));
        v.push((format!("{d}/tlwg/Garuda.ttf"), 0));
        v.push((format!("{d}/garuda/Garuda.ttf"), 0));
    }
    // Fedora ships the variable Noto Sans Thai; its default instance is Regular.
    v.push(("/usr/share/fonts/google-noto-vf/NotoSansThai[wght].ttf".into(), 0));
    v
}

/// Lao faces. Windows ships Leelawadee UI (and DokChampa on older versions); macOS has Lao Sangam
/// MN and Lao MN; Linux usually has Noto Sans Lao or Phetsarath OT.
fn lao() -> Vec<(String, u32)> {
    let mac_sup = "/System/Library/Fonts/Supplemental";
    let win = std::env::var("WINDIR").map(|w| format!("{w}\\Fonts")).unwrap_or_else(|_| "C:\\Windows\\Fonts".into());
    let lin = ["/usr/share/fonts/truetype/noto", "/usr/share/fonts/opentype/noto", "/usr/share/fonts/truetype", "/usr/share/fonts"];
    let mut v: Vec<(String, u32)> = Vec::new();
    v.push((format!("{win}\\LeelawUI.ttf"), 0)); // Leelawadee UI
    v.push((format!("{win}\\dokchamp.ttf"), 0)); // DokChampa
    v.push((format!("{mac_sup}/Lao Sangam MN.ttf"), 0));
    v.push((format!("{mac_sup}/Lao MN.ttc"), 0));
    for d in lin {
        v.push((format!("{d}/NotoSansLao-Regular.ttf"), 0));
        v.push((format!("{d}/lao/Phetsarath_OT.ttf"), 0));
        v.push((format!("{d}/Phetsarath_OT.ttf"), 0));
    }
    v
}

/// Hebrew faces. Windows has David and FrankRuehl (and Tahoma/Courier New carry Hebrew); macOS has
/// Arial Hebrew and David; Linux usually has Noto Sans Hebrew or DejaVu Sans.
fn hebrew() -> Vec<(String, u32)> {
    let mac_sys = "/System/Library/Fonts";
    let mac_sup = "/System/Library/Fonts/Supplemental";
    let win = std::env::var("WINDIR").map(|w| format!("{w}\\Fonts")).unwrap_or_else(|_| "C:\\Windows\\Fonts".into());
    let lin = [
        "/usr/share/fonts/truetype/noto",
        "/usr/share/fonts/opentype/noto",
        "/usr/share/fonts/truetype",
        "/usr/share/fonts",
        "/usr/share/fonts/chromeos/noto", // ChromeOS's Linux container (#1762)
    ];
    let mut v: Vec<(String, u32)> = Vec::new();
    v.push((format!("{win}\\david.ttf"), 0)); // David
    v.push((format!("{win}\\frank.ttf"), 0)); // FrankRuehl
    v.push((format!("{win}\\tahoma.ttf"), 0)); // Tahoma
    v.push((format!("{mac_sys}/ArialHB.ttc"), 0)); // Arial Hebrew
    v.push((format!("{mac_sys}/SFHebrew.ttf"), 0));
    v.push((format!("{mac_sup}/Arial Hebrew.ttf"), 0));
    v.push((format!("{mac_sup}/David.ttf"), 0));
    v.push((format!("{mac_sys}/LucidaGrande.ttc"), 0));
    v.push((format!("{mac_sys}/Lucida Grande.ttc"), 0));
    for d in lin {
        v.push((format!("{d}/NotoSansHebrew-Regular.ttf"), 0));
        v.push((format!("{d}/dejavu/DejaVuSans.ttf"), 0));
        v.push((format!("{d}/freefont/FreeSans.ttf"), 0));
    }
    v.push(("/usr/share/fonts/google-noto-vf/NotoSansHebrew[wght].ttf".into(), 0));
    v
}

/// Symbol faces behind the UI font. Interface fonts such as Noto Sans and Cantarell (and egui's
/// built-in Ubuntu) lack arrows, check marks, geometric shapes and keyboard symbols (▾ ✓ ✕ ▲ ↳ ⇧),
/// which then render as empty boxes (#197, #54). DejaVu Sans covers most of them; the paths cover
/// Debian/Ubuntu, Fedora and Arch layouts. [`load_fallback`] skips the file if Hebrew already
/// loaded it.
fn symbols() -> Vec<(String, u32)> {
    let win = std::env::var("WINDIR").map(|w| format!("{w}\\Fonts")).unwrap_or_else(|_| "C:\\Windows\\Fonts".into());
    let mut v: Vec<(String, u32)> = vec![(format!("{win}\\seguisym.ttf"), 0), ("/System/Library/Fonts/Apple Symbols.ttf".into(), 0)];
    for d in [
        "/usr/share/fonts/truetype/dejavu",
        "/usr/share/fonts/dejavu-sans-fonts",
        "/usr/share/fonts/TTF",
        "/usr/share/fonts/dejavu",
        "/usr/share/fonts/truetype/ttf-dejavu",
        "/usr/local/share/fonts/dejavu",
        "/usr/local/share/fonts",
    ] {
        v.push((format!("{d}/DejaVuSans.ttf"), 0));
    }
    v
}

/// A second symbol face for what the first lacks (⌘ and other technical symbols): Noto Sans
/// Symbols 2 where it is installed, or Segoe UI Symbol behind Segoe UI.
fn symbols_more() -> Vec<(String, u32)> {
    let mut v: Vec<(String, u32)> = Vec::new();
    for d in [
        "/usr/share/fonts/noto",
        "/usr/share/fonts/truetype/noto",
        "/usr/share/fonts/opentype/noto",
        "/usr/share/fonts/google-noto-sans-symbols-2-fonts",
        "/usr/share/fonts/google-noto",
        "/usr/local/share/fonts/noto",
        "/usr/share/fonts/chromeos/noto",
    ] {
        v.push((format!("{d}/NotoSansSymbols2-Regular.ttf"), 0));
    }
    v
}

/// A third symbol face for arrows the first two lack (↳ in Noto Sans Math, which ships in the
/// same noto dirs as Symbols 2): the loader takes the first existing file per key, so Math
/// needs its own key to be reached wherever Symbols 2 is installed ahead of it.
fn symbols_math() -> Vec<(String, u32)> {
    let mut v: Vec<(String, u32)> = Vec::new();
    for d in [
        "/usr/share/fonts/noto",
        "/usr/share/fonts/truetype/noto",
        "/usr/share/fonts/opentype/noto",
        "/usr/share/fonts/google-noto-sans-math-fonts",
        "/usr/share/fonts/google-noto",
        "/usr/local/share/fonts/noto",
        "/usr/share/fonts/chromeos/noto",
    ] {
        v.push((format!("{d}/NotoSansMath-Regular.ttf"), 0));
    }
    v
}

/// Whether any symbol fallback face is installed (tests skip their glyph checks without one).
pub fn symbol_face_installed() -> bool {
    symbols().iter().chain(symbols_more().iter()).chain(symbols_math().iter()).any(|(p, _)| std::path::Path::new(p).exists())
}

/// The default text weight on the 0–100 scale File ▸ Options ▸ Editing shows (see
/// [`gamma_from_weight`]).
pub const TEXT_WEIGHT_DEFAULT: f32 = 50.0;

/// The coverage exponent the default weight gives at about one pixel per point (a 100 % display):
/// 0.90. Raw coverage (1.00) still reads lighter than a hinted native application: at this density
/// a stem is one pixel wide, so an antialiased edge sits at 60–75 % alpha, where Excel and WPS land
/// near black. 0.90 keeps the stems solid without the edges turning chunky; the weight setting takes
/// it from there.
pub const TEXT_GAMMA_1X: f32 = 0.90;

/// The two ends of the weight scale: raw coverage, and 0.80 — heavier than the 0.82 the old
/// "Heavier text" switch applied, which is weight 90 now.
pub const TEXT_GAMMA_LIGHTEST: f32 = 1.00;
pub const TEXT_GAMMA_HEAVIEST: f32 = 0.80;

/// The same at two or more pixels per point (a Retina display, or 200 % zoom): the stems are wide
/// enough that a little lightening keeps them from looking bold. Measured: at 2× the difference
/// between 1.0 and 1.4 is barely visible, at 1× it is the whole character of the text. The weight
/// does not move this one — the setting is about the 100 % case, where a stem is one pixel wide.
pub const TEXT_GAMMA_2X: f32 = 1.2;

/// The coverage exponent a weight names: 0 is the raw antialiased coverage (the lightest text),
/// 100 the heaviest, and [`TEXT_WEIGHT_DEFAULT`] gives [`TEXT_GAMMA_1X`]. Linear between the ends
/// because that is what dragging a slider should feel like; a value outside 0–100 — a hand-edited
/// preference, a control-channel call — is clamped, and a non-finite one falls back to the default,
/// so no request can ask for an exponent that eats the letterforms.
pub fn gamma_from_weight(weight: f32) -> f32 {
    let w = if weight.is_finite() { weight.clamp(0.0, 100.0) } else { TEXT_WEIGHT_DEFAULT };
    // In f64 so the ends and the round stops (0, 50, 90, 100) land on the exact f32 values a doc or
    // a test writes down: 0.90, 0.82 and 0.80, not their nearest neighbours.
    let t = f64::from(w) / 100.0;
    let gamma = f64::from(TEXT_GAMMA_LIGHTEST) + (f64::from(TEXT_GAMMA_HEAVIEST) - f64::from(TEXT_GAMMA_LIGHTEST)) * t;
    gamma as f32
}

/// The coverage-to-alpha gamma for text rasterized at `pixels_per_point` with `weight`: the weighted
/// 100 % curve up to 1.5, the denser one above (where a stem is at least two pixels wide).
pub fn text_gamma(pixels_per_point: f32, weight: f32) -> f32 {
    if pixels_per_point < 1.5 { gamma_from_weight(weight) } else { TEXT_GAMMA_2X }
}

/// Sets the text curves for `pixels_per_point`, the user's weight and the smoothing preference on
/// every style. `apply` calls it; the app calls it again when the display, the interface scale or a
/// preference changes.
///
/// `soft` asks for the outlines with no hinting — the way macOS and Linux draw the same fonts. At
/// 100 % it changes the hinting, not the curve (the weight still decides the weight of the stroke);
/// at 2× and above it also takes the light curve down to the raw coverage, which is what the
/// unhinted outlines need there. Epaint rebuilds its glyph atlas when either option changes, so both
/// take effect on the next pass.
pub fn apply_text_transfer(ctx: &egui::Context, pixels_per_point: f32, soft: bool, weight: f32) {
    let gamma = if soft && pixels_per_point >= 1.5 { TEXT_GAMMA_LIGHTEST } else { text_gamma(pixels_per_point, weight) };
    ctx.all_styles_mut(|st| {
        st.visuals.text_options.font_hinting = !soft;
        st.visuals.text_options.color_transfer_function = if st.visuals.dark_mode {
            egui::epaint::image::FontColorTransferFunction::DARK_MODE_DEFAULT
        } else {
            egui::epaint::image::FontColorTransferFunction::Gamma(gamma)
        };
    });
}

pub fn apply(ctx: &egui::Context, dark: bool) {
    // Install both palettes before System can switch between the style slots.
    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        let dark = theme == egui::Theme::Dark;
        let t = if dark { Tokens::dark() } else { Tokens::light() };
        let mut v = if dark { Visuals::dark() } else { Visuals::light() };
        v.panel_fill = t.window;
        v.window_fill = t.menu_bg;
        v.extreme_bg_color = t.input_bg;
        v.selection.bg_fill = t.accent_soft;
        v.selection.stroke = Stroke::new(1.0, t.accent);
        v.hyperlink_color = t.accent;
        v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, t.text);
        // Every plain `ui.separator()` is the same cool hairline as the ribbon's own rules, so a
        // boundary means the same thing on the tool surface and in a pane.
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, t.separator);
        v.widgets.inactive.fg_stroke = Stroke::new(1.0, t.text);
        v.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
        v.widgets.hovered.weak_bg_fill = t.hover;
        v.widgets.active.weak_bg_fill = t.pressed;
        v.widgets.inactive.bg_stroke = Stroke::new(1.0, t.input_border);
        v.window_corner_radius = egui::CornerRadius::same(10);
        v.menu_corner_radius = egui::CornerRadius::same(8);
        v.popup_shadow = egui::epaint::Shadow { offset: [0, 4], blur: 16, spread: 0, color: t.shadow };
        ctx.set_visuals_of(theme, v);
    }
    // Text: the coverage curve follows the rasterization density ([`text_gamma`]) — a slight
    // darkening at one pixel per point, where a hinted native application lands near black and the
    // raw coverage reads pale.
    apply_text_transfer(ctx, ctx.pixels_per_point(), false, TEXT_WEIGHT_DEFAULT);
    ctx.options_mut(|o| o.fallback_theme = egui::Theme::Light);
    ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
    ctx.all_styles_mut(|s| {
        // Nothing moves. A spreadsheet is a work tool: a hover that fades in over 80 ms and a
        // selection outline that takes 120 ms to arrive are waiting, not polish. egui animates
        // widget states, popups and scrolling by default; all of it goes.
        s.animation_time = 0.0;
        s.scroll_animation = egui::style::ScrollAnimation::none();
        s.spacing.item_spacing = egui::vec2(6.0, 4.0);
        s.spacing.button_padding = egui::vec2(6.0, 3.0);
        s.spacing.interact_size.y = 22.0;
        s.text_styles.insert(egui::TextStyle::Body, ui_font(13.0));
        s.text_styles.insert(egui::TextStyle::Button, ui_font(13.0));
        s.text_styles.insert(egui::TextStyle::Small, ui_font(11.0));
        s.text_styles.insert(egui::TextStyle::Heading, ui_bold(18.0));
        s.text_styles.insert(egui::TextStyle::Monospace, FontId::new(12.0, FontFamily::Name(MONO.into())));
    });
}

/// Model colour → egui colour.
pub fn color32(rgb: [u8; 3]) -> Color32 {
    Color32::from_rgb(rgb[0], rgb[1], rgb[2])
}

#[cfg(test)]
mod font_binding_tests {
    use super::*;

    /// The families [`font_definitions`] always binds, whatever is installed, with nothing to
    /// fake (each comes from a per-style font file).
    fn always_bound() -> Vec<(String, crate::fonts::Synthesis)> {
        [UI, UI_BOLD, CELL, CELL_BOLD, CELL_ITALIC, CELL_BOLD_ITALIC, SERIF, MONO]
            .iter()
            .map(|s| (s.to_string(), crate::fonts::Synthesis::NONE))
            .collect()
    }

    #[test]
    fn a_name_that_is_not_an_installed_font_gets_a_built_in_role() {
        let _g = crate::fonts::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        // Nothing installed: every name buckets to a role that font_definitions bound.
        crate::fonts::set_bound(always_bound());
        for name in ["", "Calibri", "Courier New", "Times New Roman", "Grossly Missing Font", "\u{1F600}"] {
            for (b, i) in [(false, false), (true, false), (false, true), (true, true)] {
                let FontFamily::Name(fam) = cell_family(name, b, i) else { panic!("{name:?} should name a family") };
                assert!(crate::fonts::is_bound(&fam), "{name:?} {b} {i} → unbound {fam:?}");
            }
        }
    }

    #[test]
    fn a_bound_installed_font_is_used_by_name() {
        let _g = crate::fonts::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let role = crate::fonts::role_key("Ubuntu", true, false);
        crate::fonts::set_bound(always_bound().into_iter().chain([(role.clone(), crate::fonts::Synthesis::NONE)]));
        assert!(matches!(cell_family("Ubuntu", true, false), FontFamily::Name(f) if *f == *role));
        // The same family in a style that wasn't bound falls back to a built-in role that is.
        let FontFamily::Name(fallback) = cell_family("Ubuntu", false, true) else { panic!("should name a family") };
        assert!(crate::fonts::is_bound(&fallback), "the fallback is a bound role");
        crate::fonts::set_bound(always_bound());
    }

    #[test]
    fn arbitrary_names_never_yield_an_unbound_family() {
        let _g = crate::fonts::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        // A workbook can hold any font name; none may name a family egui has no data for.
        crate::fonts::set_bound(always_bound());
        for seed in 0..500u32 {
            let name: String =
                (0..(seed % 40)).map(|k| char::from_u32(0x20 + (seed.wrapping_mul(31).wrapping_add(k) % 0x5F)).unwrap_or('x')).collect();
            let FontFamily::Name(fam) = cell_family(&name, seed % 2 == 0, seed % 3 == 0) else { continue };
            assert!(crate::fonts::is_bound(&fam), "{name:?} → unbound {fam:?}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Language;

    /// Glyph coverage follows the density: a slight darkening at one pixel per point (a 100 %
    /// display, where raw coverage reads pale next to a hinted native application) and a lighter
    /// bend at 2× (where the stems are wide enough to keep from looking bold). Dark text keeps
    /// egui's light-on-dark curve.
    #[test]
    fn light_text_is_darker_where_the_pixels_are_dense() {
        use egui::epaint::image::FontColorTransferFunction as F;
        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(1.0);
        apply(&ctx, false);
        assert_eq!(ctx.style_of(egui::Theme::Light).visuals.text_options.color_transfer_function, F::Gamma(0.90));
        ctx.set_pixels_per_point(2.0);
        apply_text_transfer(&ctx, 2.0, false, TEXT_WEIGHT_DEFAULT);
        assert_eq!(ctx.style_of(egui::Theme::Light).visuals.text_options.color_transfer_function, F::Gamma(1.2));
        apply(&ctx, true);
        assert_eq!(ctx.style_of(egui::Theme::Dark).visuals.text_options.color_transfer_function, F::DARK_MODE_DEFAULT);
        // The weight moves only the 100 % curve, and it moves it down: a half-covered edge gains
        // alpha instead of losing it.
        assert_eq!(text_gamma(1.0, TEXT_WEIGHT_DEFAULT), 0.90);
        assert!(text_gamma(1.0, 100.0) < text_gamma(1.0, 0.0));
        assert_eq!(text_gamma(2.0, 100.0), TEXT_GAMMA_2X, "the slider is a 100 % setting");
        assert_eq!(gamma_from_weight(TEXT_WEIGHT_DEFAULT), TEXT_GAMMA_1X);
        assert_eq!(gamma_from_weight(0.0), 1.0);
        assert_eq!(gamma_from_weight(100.0), 0.80);
        assert_eq!(gamma_from_weight(90.0), 0.82, "the old Heavier text switch is weight 90");
        assert_eq!(gamma_from_weight(-20.0), 1.0, "a hand-edited value is clamped");
        assert_eq!(gamma_from_weight(f32::NAN), TEXT_GAMMA_1X, "and a broken one falls back");
        assert!(F::Gamma(0.90).alpha_from_coverage(0.5) > 0.5, "a half-covered edge gains 4 % alpha");
        assert!(F::Gamma(1.4).alpha_from_coverage(0.5) < 0.4, "the old curve washed half-covered edges out");
    }

    #[test]
    fn the_high_contrast_palette_is_black_white_and_yellow() {
        let ctx = egui::Context::default();
        ctx.set_theme(egui::ThemePreference::Light);
        ctx.set_visuals(egui::Visuals::light());
        // Light and dark stay as they were until the app asks for high contrast.
        set_high_contrast(&ctx, false);
        assert_eq!(Tokens::get(&ctx).window, Tokens::light().window, "light by default");
        set_high_contrast(&ctx, true);
        let t = Tokens::get(&ctx);
        assert_eq!(t.window, Color32::BLACK, "black chrome");
        assert_eq!(t.text, Color32::WHITE, "white text");
        assert_eq!(t.separator, Color32::WHITE, "strong separators");
        assert_eq!(t.sel_border, Color32::from_rgb(0xFF, 0xFF, 0x00), "a yellow selection");
        assert_eq!(t.grid_bg, Color32::WHITE, "the sheet keeps its own white page");
        assert_eq!(t.cell_text, Color32::BLACK, "and its black text");
        // Every colour is opaque or a deliberate wash: nothing is left transparent by accident.
        for (name, c) in [("window", t.window), ("ribbon", t.ribbon), ("text", t.text), ("grid_bg", t.grid_bg)] {
            assert_eq!(c.a(), 255, "{name} is opaque");
        }
        set_high_contrast(&ctx, false);
    }

    /// Every palette's ink reads on every surface the chrome paints it on.
    ///
    /// Icons and chrome labels are drawn in [`Tokens::text`], [`Tokens::text_dim`] and
    /// [`Tokens::accent`] on window, ribbon, hover, pressed and menu fills. WCAG asks 3:1 for
    /// graphical objects; a palette edit is the change most likely to drop a pair below it without
    /// anyone noticing, so the light, dark and high-contrast palettes are all measured here.
    #[test]
    fn every_chrome_ink_reads_on_every_chrome_surface() {
        const GRAPHIC: f32 = 3.0;
        for (name, t) in [("light", Tokens::light()), ("dark", Tokens::dark()), ("high contrast", Tokens::high_contrast())] {
            let inks = [("text", t.text), ("text_dim", t.text_dim), ("accent", t.accent)];
            let surfaces = [
                ("window", t.window),
                ("ribbon", t.ribbon),
                ("hover", t.hover),
                ("pressed", t.pressed),
                ("tab_bar", t.tab_bar),
                ("menu_bg", t.menu_bg),
                ("status_bar", t.status_bar),
                ("header_bg", t.header_bg),
            ];
            for (ink, c) in inks {
                for (surface, bg) in surfaces {
                    let ratio = contrast_ratio(c, bg);
                    assert!(ratio >= GRAPHIC, "{name}: {ink} on {surface} is {ratio:.2}:1");
                }
            }
            // The column and row headers pair their own ink with their own fill.
            // A selected header draws its own ink (`header_sel_text`) on its own fill.
            for (name, (ink, bg)) in [
                ("header_text/header_bg", (t.header_text, t.header_bg)),
                ("header_sel_text/header_sel_bg", (t.header_sel_text, t.header_sel_bg)),
                ("header_sel_text/header_all_bg", (t.header_sel_text, t.header_all_bg)),
            ] {
                let ratio = contrast_ratio(ink, bg);
                assert!(ratio >= GRAPHIC, "{name} is {ratio:.2}:1");
            }
        }
    }

    #[test]
    fn fallback_faces_are_appended_to_every_family() {
        // Structural: whatever loaded, the non-Latin fallback keys must sit at the end of each chain
        // (after the Latin/default fonts) so Latin still wins for Latin text, in the language's order.
        for language in Language::ALL {
            let fonts = font_definitions_for_language(language);
            let fb_keys: Vec<String> =
                fallback_faces(HanOrder::of(language)).into_iter().map(|(k, _)| k.to_string()).filter(|k| fonts.font_data.contains_key(k)).collect();
            if fb_keys.is_empty() {
                return; // no fallback face on this machine (minimal Linux)
            }
            for role in [UI, UI_BOLD, CELL, CELL_BOLD, CELL_ITALIC, CELL_BOLD_ITALIC, SERIF, MONO] {
                let chain = fonts.families.get(&FontFamily::Name(role.into())).map(Vec::as_slice).unwrap_or_default();
                assert!(chain.len() >= fb_keys.len(), "{role} chain too short for its fallback");
                let tail = &chain[chain.len() - fb_keys.len()..];
                assert_eq!(tail, fb_keys.as_slice(), "{role} must end its chain with the fallback faces");
            }
        }
    }

    #[test]
    fn interface_families_fall_back_to_the_cell_font() {
        // Structural (#349): the formula bar, name box and dialogs draw every script the cells can,
        // so each interface chain carries the cell face, ahead of the script fallback faces.
        let fonts = font_definitions_for_language(Language::En);
        let cell = format!("sys-{CELL}");
        if !fonts.font_data.contains_key(&cell) {
            return; // no system cell font on this machine
        }
        let fb: Vec<String> = fallback_faces(HanOrder::Chinese).into_iter().map(|(k, _)| k.to_string()).collect();
        for family in [FontFamily::Proportional, FontFamily::Name(UI.into()), FontFamily::Name(UI_BOLD.into()), FontFamily::Name(MONO.into())] {
            let chain = fonts.families.get(&family).cloned().unwrap_or_default();
            let at = chain.iter().position(|k| *k == cell);
            assert!(at.is_some(), "{family:?} lacks the cell face: {chain:?}");
            let first_fb = chain.iter().position(|k| fb.contains(k)).unwrap_or(chain.len());
            assert!(at.unwrap_or(usize::MAX) < first_fb, "{family:?}: cell face must precede the script faces");
        }
    }

    #[test]
    fn language_reorders_only_the_han_faces() {
        let keys = |han| fallback_faces(han).into_iter().map(|(k, _)| k).collect::<Vec<_>>();
        assert_eq!(
            keys(HanOrder::Japanese),
            [
                "sys-cjk-han-ja",
                "sys-cjk-han-zh",
                "sys-cjk-hangul",
                "sys-thai",
                "sys-lao",
                "sys-hebrew",
                "sys-arabic",
                "sys-devanagari",
                "sys-symbols",
                "sys-symbols-2",
                "sys-symbols-3"
            ]
        );
        assert_eq!(
            keys(HanOrder::Chinese),
            [
                "sys-cjk-han-zh",
                "sys-cjk-han-ja",
                "sys-cjk-hangul",
                "sys-thai",
                "sys-lao",
                "sys-hebrew",
                "sys-arabic",
                "sys-devanagari",
                "sys-symbols",
                "sys-symbols-2",
                "sys-symbols-3"
            ]
        );
        for l in Language::ALL {
            assert_eq!(HanOrder::of(l), HanOrder::Chinese, "{l:?} reads Chinese glyph shapes (no font rebuild)");
        }
    }

    #[test]
    fn cjk_fallback_probes_flatpak_fonts_with_the_correct_locale_faces() {
        // Exercise the candidates the fallback loader actually consumes, not just the directory
        // constant. This must work on CI without an installed CJK font or a Flatpak runtime.
        for (candidates, face) in [(cjk_han_japanese(), 0), (cjk_han_simplified(), 2), (cjk_hangul(), 1)] {
            for directory in [
                "/run/host/fonts/opentype/noto",
                "/run/host/fonts/google-noto-cjk",
                "/run/host/fonts/noto-cjk",
                "/run/host/fonts/truetype/noto",
                "/run/host/fonts/noto",
                "/run/host/fonts/truetype",
                "/run/host/fonts/TTF",
                "/run/host/fonts",
                "/run/host/local-fonts",
                "/run/host/local-fonts/noto-cjk",
                "/run/host/user-fonts",
            ] {
                let path = format!("{directory}/NotoSansCJK-Regular.ttc");
                assert!(candidates.contains(&(path.clone(), face)), "missing Flatpak CJK candidate {path}, face {face}");
            }
        }
        let chinese = cjk_han_simplified();
        assert!(chinese.contains(&("/run/host/fonts/truetype/wqy/wqy-microhei.ttc".into(), 0)));
        assert!(chinese.contains(&("/run/host/fonts/wenquanyi/wqy-microhei.ttc".into(), 0)));
    }

    #[test]
    fn cjk_fallback_probes_fedora_font_packages() {
        // Current Fedora ships Noto Sans CJK only as a variable collection in
        // `google-noto-sans-cjk-vf-fonts` (one .ttc, JP 0 / KR 1 / SC 2 / TC 3 / HK 4) and WenQuanYi
        // Micro Hei directly under `wqy-microhei-fonts`. The older `google-noto-cjk` and
        // `truetype/wqy` layouts these lists used to rely on are not installed, which left a Fedora
        // box with an interface of tofu boxes while the text was read correctly.
        for (candidates, face) in [(cjk_han_japanese(), 0), (cjk_han_simplified(), 2), (cjk_hangul(), 1)] {
            let path = "/usr/share/fonts/google-noto-sans-cjk-vf-fonts/NotoSansCJK-VF.ttc";
            assert!(candidates.contains(&(path.to_string(), face)), "missing Fedora CJK candidate {path}, face {face}");
        }
        assert!(cjk_han_simplified().contains(&("/usr/share/fonts/wqy-microhei-fonts/wqy-microhei.ttc".into(), 0)));
    }

    /// Fedora's variable CJK collection defaults to its Thin instance (wght 100), so every Chinese
    /// label drew as a hairline beside regular Latin. A variable fallback face lighter than regular
    /// must load pinned to regular; a static face, and one already at or above regular, stay as they
    /// are (a bold fallback must never be lightened).
    #[test]
    fn a_variable_fallback_lighter_than_regular_is_pinned_to_regular() {
        let fonts = font_definitions_for_language(Language::Zh);
        let wght = egui::epaint::text::Tag::new(b"wght");
        for key in ["sys-cjk-han-zh", "sys-cjk-han-ja", "sys-cjk-hangul", "sys-thai", "sys-arabic", "sys-devanagari"] {
            let Some(fd) = fonts.font_data.get(key) else { continue };
            let Some(axis) = fd.variation_axes().into_iter().find(|a| a.tag == wght) else { continue };
            if axis.default < 400.0 {
                assert_eq!(
                    fd.tweak.coords.as_ref(),
                    &[(wght, 400.0)][..],
                    "{key}: a {:.0}-weight default must draw at regular, not as a hairline",
                    axis.default
                );
            } else {
                assert!(fd.tweak.coords.as_ref().iter().all(|(tag, _)| *tag != wght), "{key}: a face at or above regular must not be re-weighted");
            }
        }
    }

    #[test]
    fn fallback_faces_load_each_file_once() {
        // The region-merged Noto Sans CJK .ttc serves Japanese, Chinese and Hangul; it must be loaded
        // once, not once per script (tens of MB each).
        for language in Language::ALL {
            let fonts = font_definitions_for_language(language);
            let present: Vec<&Arc<FontData>> =
                fallback_faces(HanOrder::of(language)).into_iter().filter_map(|(k, _)| fonts.font_data.get(k)).collect();
            for (i, a) in present.iter().enumerate() {
                for b in present.iter().skip(i + 1) {
                    assert!(a.font.as_ref().as_ref() != b.font.as_ref().as_ref(), "the same font file is loaded for two fallback scripts");
                }
            }
        }
    }

    #[test]
    fn fallback_covers_its_script() {
        // Real render check, per script: the proportional family (what cells and the UI use) must
        // resolve a sample string to a real glyph, not the tofu replacement char. Skips a script
        // whose face is absent (a minimal machine) and fails if a face is present but not wired in.
        let cases: [(&str, Vec<(String, u32)>, &str); 8] = [
            ("sys-cjk-han-ja", cjk_han_japanese(), "カテゴリ"),
            ("sys-cjk-han-zh", cjk_han_simplified(), "页面布局 客户端配置"),
            ("sys-cjk-hangul", cjk_hangul(), "한글"),
            ("sys-thai", thai(), "ทดสอบ"),
            ("sys-lao", lao(), "ພາສາລາວ"),
            ("sys-hebrew", hebrew(), "עברית"),
            ("ui", candidates(UI), "Русский"),
            // Czech interface labels: every Czech accented letter, in both cases.
            ("ui", candidates(UI), "Příliš žluťoučký kůň úpěl ďábelské ódy ŘŠČŽÝÁÍÉÚŮĚŤĎŇÓ"),
        ];
        for language in Language::ALL {
            let ctx = egui::Context::default();
            ctx.set_fonts(font_definitions_for_language(language));
            let mut out = ctx.run_ui(egui::RawInput::default(), |_ui| {});
            out.textures_delta.clear(); // nothing consumes the atlas in a headless test
            // `has_glyphs` is a false negative when the face that owns the script is also the face
            // that draws the replacement glyph (DejaVu Sans as the UI font owns Hebrew), so compare
            // the laid out glyphs with the tofu glyph itself instead.
            for family in [FontFamily::Proportional, FontFamily::Name(CELL.into())] {
                let font = FontId::new(14.0, family);
                let glyphs = |text: &str| {
                    let galley = ctx.fonts_mut(|f| f.layout_no_wrap(text.to_owned(), font.clone(), Color32::BLACK));
                    galley.rows.iter().flat_map(|r| r.glyphs.iter().filter(|g| g.chr != ' ').map(|g| g.uv_rect)).collect::<Vec<_>>()
                };
                let tofu = glyphs("\u{25FB}");
                for (key, cands, sample) in &cases {
                    if !cands.iter().any(|(p, _)| std::path::Path::new(p).exists()) {
                        continue; // no face for this script on this machine; nothing to assert
                    }
                    let drawn = glyphs(sample);
                    assert!(
                        !drawn.is_empty() && drawn.iter().all(|g| !tofu.contains(g)),
                        "{key} is present but {sample:?} still renders as tofu ({language:?}, {:?})",
                        font.family
                    );
                }
            }
        }
    }

    #[test]
    fn chromeos_font_layout_is_probed() {
        // #1762: Crostini mounts the host's fonts under /usr/share/fonts/chromeos, one folder per
        // family set; a script whose list misses it renders as tofu with the font installed.
        let probes = |cands: Vec<(String, u32)>, path: &str| cands.iter().any(|(p, _)| p == path);
        let cros = "/usr/share/fonts/chromeos";
        assert!(probes(thai(), &format!("{cros}/noto/NotoSansThai-Regular.ttf")));
        assert!(probes(hebrew(), &format!("{cros}/noto/NotoSansHebrew-Regular.ttf")));
        assert!(probes(cjk_han_japanese(), &format!("{cros}/notocjk/NotoSansCJK-Regular.ttc")));
        assert!(probes(cjk_han_simplified(), &format!("{cros}/notocjk/NotoSansCJK-Regular.ttc")));
        assert!(probes(cjk_hangul(), &format!("{cros}/notocjk/NotoSansCJK-Regular.ttc")));
        assert!(probes(symbols_more(), &format!("{cros}/noto/NotoSansSymbols2-Regular.ttf")));
        assert!(probes(candidates(UI), &format!("{cros}/noto/NotoSans-Regular.ttf")));
        assert!(probes(candidates(CELL), &format!("{cros}/crosextra/Carlito-Regular.ttf")));
    }

    #[test]
    fn unparseable_font_files_are_rejected_not_fatal() {
        // #226: epaint panics in `set_fonts` on a face it can't parse ("An offset was out of
        // bounds"). Garbage, a truncated real font and a bad collection index must all be refused.
        let real = FontDefinitions::default().font_data.values().next().map(|fd| (*fd.font).as_ref().to_vec()).unwrap_or_default();
        assert!(font_parses(&real, 0), "egui's own font must parse");
        assert!(!font_parses(b"", 0));
        assert!(!font_parses(&[0xAB; 64], 0));
        assert!(!font_parses(real.get(..20).unwrap_or_default(), 0), "a truncated font must be refused");
        assert!(!font_parses(&real, 3), "a single-face file has no face 3");

        // A bad face that slipped into the definitions is dropped (key and family entries), and the
        // context builds its fonts without panicking.
        let mut fonts = font_definitions();
        fonts.font_data.insert("sys-hebrew".into(), Arc::new(FontData::from_owned(vec![0, 1, 0, 0, 0, 0xFF, 0, 0])));
        for chain in fonts.families.values_mut() {
            chain.push("sys-hebrew".into());
        }
        drop_unparseable_fonts(&mut fonts);
        assert!(!fonts.font_data.contains_key("sys-hebrew"));
        assert!(fonts.families.values().all(|c| !c.iter().any(|k| k == "sys-hebrew")));
        let ctx = egui::Context::default();
        ctx.set_fonts(fonts);
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            ui.label("Hebrew עברית");
        });
        out.textures_delta.clear(); // nothing consumes the atlas in a headless test
    }

    #[test]
    fn try_load_skips_a_broken_candidate() {
        // A candidate that exists but is not a readable font must not win over a good one behind it.
        let dir = std::env::temp_dir().join(format!("cella-font-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let bad = dir.join("broken.ttf");
        let good = dir.join("good.ttf");
        let real = FontDefinitions::default().font_data.values().next().map(|fd| (*fd.font).as_ref().to_vec()).unwrap_or_default();
        let _ = std::fs::write(&bad, real.get(..40).unwrap_or_default());
        let _ = std::fs::write(&good, &real);
        let (bad_s, good_s) = (bad.to_string_lossy().into_owned(), good.to_string_lossy().into_owned());
        assert!(try_load(&[(bad_s.as_str(), 0)]).is_none());
        let loaded = try_load(&[(bad_s.as_str(), 0), (good_s.as_str(), 0)]);
        assert_eq!(loaded.map(|fd| (*fd.font).as_ref().len()), Some(real.len()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn interface_fonts_are_read_once_and_shared_with_egui() {
        // egui copies owned font bytes into its text engine and keeps the original too; borrowed
        // bytes it shares. A rebuild of the font set reuses the file read the first time.
        let path = std::env::temp_dir().join(format!("cella-font-shared-{}.ttf", std::process::id()));
        std::fs::write(&path, epaint_default_fonts::UBUNTU_LIGHT).unwrap();
        let p = path.to_string_lossy().into_owned();
        let first = try_load(&[(p.as_str(), 0)]).unwrap();
        std::fs::remove_file(&path).unwrap();
        let second = try_load(&[(p.as_str(), 0)]).expect("kept from the first read");
        let (a, b) = ((*first.font).as_ref(), (*second.font).as_ref());
        assert!(std::ptr::eq(a, b), "interface font bytes are shared, so egui does not copy them a second time");
        assert_eq!(a, epaint_default_fonts::UBUNTU_LIGHT);
        assert!(try_load(&[(p.as_str(), 3)]).is_none(), "a face the kept file doesn't have is still refused");
    }

    #[test]
    fn macos_bold_interface_face_is_drawn_unhinted() {
        // #1184: Helvetica Neue Bold's own TrueType hints close Cyrillic е into ө at 13 pt on a
        // Retina screen. Core Text never runs them, so on macOS the face goes unhinted like every
        // other app draws it; the regular face and the other platforms keep egui's default.
        let fonts = font_definitions_for_language(Language::En);
        let hinting = |key: &str| fonts.font_data.get(key).map(|fd| fd.tweak.hinting);
        if let Some(bold) = hinting(&format!("sys-{UI_BOLD}")) {
            assert_eq!(bold, if cfg!(target_os = "macos") { Some(false) } else { None });
        }
        if let Some(regular) = hinting(&format!("sys-{UI}")) {
            assert_eq!(regular, None, "only the bold face is affected");
        }
    }

    #[test]
    fn fedora_package_folders_are_searched_after_the_other_linux_layouts() {
        // #1694: Fedora keeps each font family in its own package folder, so without these entries
        // no cell face is found there and bold and italic cells draw as regular text. Each comes
        // after the existing Linux folders for the same font, so wherever one of those matched,
        // nothing changes.
        let paths = |cands: Vec<(String, u32)>| cands.into_iter().map(|(p, _)| p).collect::<Vec<_>>();
        let cases: [(&str, Vec<String>, &str, &str); 10] = [
            (CELL, paths(candidates(CELL)), "google-carlito-fonts/Carlito-Regular.ttf", "/carlito/Carlito-Regular.ttf"),
            (CELL_BOLD, paths(candidates(CELL_BOLD)), "google-carlito-fonts/Carlito-Bold.ttf", "/carlito/Carlito-Bold.ttf"),
            (CELL_ITALIC, paths(candidates(CELL_ITALIC)), "google-carlito-fonts/Carlito-Italic.ttf", "/carlito/Carlito-Italic.ttf"),
            (CELL_BOLD_ITALIC, paths(candidates(CELL_BOLD_ITALIC)), "google-carlito-fonts/Carlito-BoldItalic.ttf", "/carlito/Carlito-BoldItalic.ttf"),
            (CELL_BOLD, paths(candidates(CELL_BOLD)), "liberation-sans-fonts/LiberationSans-Bold.ttf", "/liberation/LiberationSans-Bold.ttf"),
            (SERIF, paths(candidates(SERIF)), "liberation-serif-fonts/LiberationSerif-Regular.ttf", "/liberation/LiberationSerif-Regular.ttf"),
            (MONO, paths(candidates(MONO)), "liberation-mono-fonts/LiberationMono-Regular.ttf", "/dejavu/DejaVuSansMono.ttf"),
            ("thai", paths(thai()), "google-noto-vf/NotoSansThai[wght].ttf", "/NotoSansThai-Regular.ttf"),
            ("hebrew", paths(hebrew()), "google-noto-vf/NotoSansHebrew[wght].ttf", "/NotoSansHebrew-Regular.ttf"),
            ("arabic", paths(arabic()), "google-noto-vf/NotoSansArabic[wght].ttf", "/NotoSansArabic-Regular.ttf"),
        ];
        for (role, list, fedora_file, earlier) in &cases {
            let at = list.iter().position(|p| *p == format!("/usr/share/fonts/{fedora_file}"));
            let last_earlier = list.iter().rposition(|p| p.ends_with(earlier));
            assert!(at.is_some(), "{role}: Fedora's {fedora_file} is not a candidate");
            assert!(last_earlier.is_some(), "{role}: no existing {earlier} candidate to compare with");
            assert!(at > last_earlier, "{role}: {fedora_file} must come after every existing {earlier}");
        }
        // Liberation Mono only stands in for DejaVu Sans Mono, wherever that is installed.
        let mono = paths(candidates(MONO));
        let first_liberation = mono.iter().position(|p| p.ends_with("LiberationMono-Regular.ttf"));
        let last_dejavu = mono.iter().rposition(|p| p.ends_with("DejaVuSansMono.ttf"));
        assert!(first_liberation.is_some() && first_liberation > last_dejavu, "Liberation Mono must follow DejaVu Sans Mono: {mono:?}");
        let noto = mono.iter().position(|p| p == "/usr/share/fonts/google-noto-vf/NotoSansMono[wght].ttf");
        assert!(noto.is_some() && noto.unwrap_or(0) + 1 == mono.len(), "Fedora's default Noto Sans Mono must be the last resort: {mono:?}");
    }

    /// [`cell_family`] is asked once per visible cell every frame, so it memoises per thread. The
    /// memo must answer the live slot as it stands, ignore a slot from an older font set, and keep
    /// keys that differ only in weight or slant apart. (White-box on purpose: planting the slot is
    /// the only way to tell a hit from a recompute without timing.)
    #[test]
    fn cell_family_memo_answers_from_the_slot_and_follows_the_font_set() {
        // The memo is keyed by the font set's generation, and the binding tests change that
        // generation: without the lock this test reads a set it did not start with.
        let _g = crate::fonts::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        const NAME: &str = "Cella Memo Test Face";
        let slot = family_slot(NAME, true, false);
        // A generation of this test's own: the memo is keyed by one, so a test that names one does
        // not care what the rest of the binary has bound.
        let generation = 1_000_003;
        let family = |name: &str, bold: bool, italic: bool| cell_family_at(name, bold, italic, generation);
        // Nothing binds that name, so the answer is the built-in bold role family.
        assert_eq!(family(NAME, true, false), FontFamily::Name(CELL_BOLD.into()));
        assert_eq!(family(NAME, true, false), resolve_cell_family(NAME, true, false), "the memo agrees with the real answer");
        let planted = |generation: u64| FamilySlot {
            generation,
            name: NAME.to_owned(),
            bold: true,
            italic: false,
            family: FontFamily::Name(SERIF.into()),
            synthesis: crate::fonts::Synthesis::NONE,
        };
        // A live slot is used as it stands: that is what makes this a memo and not a recompute.
        FAMILY_MEMO.with(|memo| memo.borrow_mut()[slot] = Some(planted(generation)));
        assert_eq!(family(NAME, true, false), FontFamily::Name(SERIF.into()));
        // A slot from a font set ago is not: it is recomputed (and the slot rewritten).
        FAMILY_MEMO.with(|memo| memo.borrow_mut()[slot] = Some(planted(generation.wrapping_sub(1))));
        assert_eq!(family(NAME, true, false), FontFamily::Name(CELL_BOLD.into()));
        // The weight and slant are part of the key, so these never read the bold slot above.
        assert_eq!(family(NAME, false, false), FontFamily::Name(CELL.into()));
        assert_eq!(family(NAME, false, true), FontFamily::Name(CELL_ITALIC.into()));
        assert_eq!(family(NAME, true, true), FontFamily::Name(CELL_BOLD_ITALIC.into()));
    }

    /// The built-in cell roles pick a file per style; only a chain that had to fall back to the
    /// plain regular face has anything to fake.
    #[test]
    fn a_built_in_cell_role_fakes_only_the_style_it_could_not_load() {
        let chain = |keys: &[&str]| keys.iter().map(|k| k.to_string()).collect::<Vec<_>>();
        let none = crate::fonts::Synthesis::NONE;
        // Every style has its own file.
        assert_eq!(builtin_synthesis(CELL, &chain(&["sys-cell", "base"])), none);
        assert_eq!(builtin_synthesis(CELL_BOLD, &chain(&["sys-cell-bold", "base"])), none);
        assert_eq!(builtin_synthesis(CELL_ITALIC, &chain(&["sys-cell-italic", "base"])), none);
        assert_eq!(builtin_synthesis(CELL_BOLD_ITALIC, &chain(&["sys-cell-bold-italic", "base"])), none);
        // No bold file at all: the bold roles chained to the regular face, so the weight is faked.
        assert_eq!(builtin_synthesis(CELL_BOLD, &chain(&["sys-cell", "base"])), crate::fonts::Synthesis { bold: true, italic: false });
        assert_eq!(builtin_synthesis(CELL_ITALIC, &chain(&["sys-cell", "base"])), crate::fonts::Synthesis { bold: false, italic: true });
        // Both missing: both faked; a regular role never is.
        assert_eq!(builtin_synthesis(CELL_BOLD_ITALIC, &chain(&["sys-cell", "base"])), crate::fonts::Synthesis { bold: true, italic: true });
        assert_eq!(builtin_synthesis(CELL, &chain(&[])), none);
        // A bold file but no bold-italic: the chain starts at the regular face, and faking both is
        // closer to Excel than drawing it plain.
        assert_eq!(builtin_synthesis(CELL_BOLD_ITALIC, &chain(&["sys-cell", "base"])), crate::fonts::Synthesis { bold: true, italic: true });
    }

    #[test]
    fn the_interface_does_not_animate() {
        // A spreadsheet is a work tool: a hover that fades in over 80 ms and a selection that takes
        // 120 ms to arrive are waiting, not polish. Both themes, since egui keeps them apart.
        let ctx = egui::Context::default();
        apply(&ctx, false);
        for theme in [egui::Theme::Light, egui::Theme::Dark] {
            let dark = theme == egui::Theme::Dark;
            let style = ctx.style_of(theme);
            assert_eq!(style.animation_time, 0.0, "no widget or popup fading (dark: {dark})");
            assert_eq!(style.scroll_animation.points_per_second, f32::INFINITY, "no scroll easing (dark: {dark})");
        }
    }

    /// The light chrome is the committed world: a white tool surface, a cool blue-gray backplate
    /// under the title bar and the tab strip, deep cool ink, and one cobalt for position.
    #[test]
    fn light_chrome_is_a_white_tool_surface_on_a_cool_backplate() {
        let t = Tokens::light();
        // Paper: the tool surface, the menus, the fields and the active sheet tab are white.
        assert_eq!(t.ribbon, Color32::WHITE, "the tool surface is white");
        assert_eq!(t.menu_bg, Color32::WHITE, "menus are white paper");
        assert_eq!(t.input_bg, Color32::WHITE, "fields are white paper");
        assert_eq!(t.tab_active, Color32::WHITE, "the active sheet tab is white paper");
        // The backplate under the title bar, the tab strip and the formula bar: light and cool.
        assert!(u16::from(t.window.b()) >= u16::from(t.window.r()) + 8, "the backplate leans blue: {:?}", t.window);
        assert!(luminance_of(t.window) > 0.7, "the backplate stays a light surface: {:.2}", luminance_of(t.window));
        assert!(luminance_of(t.window) < luminance_of(t.ribbon), "and sits under the tool surface");
        // Deep ink, not grey: a cool cast, and far from the paper.
        assert!(luminance_of(t.text) < 0.05, "body ink is deep: {:.3}", luminance_of(t.text));
        assert!(t.text.b() >= t.text.r(), "the ink leans cool");
        // One cobalt for position.
        assert_eq!(t.accent, Color32::from_rgb(0x23, 0x59, 0xC4), "the positioning cobalt");
        assert!(t.accent.b() > t.accent.g() && t.accent.g() > t.accent.r(), "cobalt: blue leads, then green, then red");
    }

    /// A selection is a low-saturation blue wash, a hover is a lighter one and a press the deepest:
    /// the pointer never outshouts the selection, and no two states share one fill.
    #[test]
    fn selection_is_a_soft_blue_wash_and_hover_stays_lighter() {
        let t = Tokens::light();
        assert!(luminance_of(t.accent_soft) > 0.6, "the selection wash is light: {:.2}", luminance_of(t.accent_soft));
        assert!(t.accent_soft.b() > t.accent_soft.r(), "and blue");
        let spread = f32::from(u16::from(t.accent_soft.b()) - u16::from(t.accent_soft.r())) / f32::from(t.accent_soft.b());
        assert!(spread < 0.2, "the wash is low in saturation: {spread:.2}");
        assert!(luminance_of(t.hover) > luminance_of(t.accent_soft), "hover is lighter than the selection");
        assert!(luminance_of(t.pressed) < luminance_of(t.hover), "a press is deeper than a hover");
        assert_ne!(t.hover, t.accent_soft, "a hovered row and the current row are two fills");
        assert_ne!(t.hover, t.pressed, "a hovered row and a pressed control are two fills");
        // The fill under a selected cell is a wash, so the cell's own ink still reads through it.
        assert!(t.sel_fill.a() < 0x40, "the selection fill is a wash: alpha {}", t.sel_fill.a());
        assert!(t.sel_fill.b() > t.sel_fill.r(), "the wash leans blue");
    }

    /// Body text, dim ink and the cobalt all clear 4.5:1 on every surface the chrome paints them on;
    /// the header's own letters clear it on each header fill.
    #[test]
    fn body_ink_keeps_four_and_a_half_contrast_on_every_chrome_surface() {
        const BODY: f32 = 4.5;
        for (name, t) in [("light", Tokens::light()), ("dark", Tokens::dark())] {
            let surfaces = [
                ("window", t.window),
                ("ribbon", t.ribbon),
                ("hover", t.hover),
                ("pressed", t.pressed),
                ("tab_bar", t.tab_bar),
                ("status_bar", t.status_bar),
                ("menu_bg", t.menu_bg),
                ("header_bg", t.header_bg),
                ("input_bg", t.input_bg),
                ("current-row fill", t.accent_soft),
            ];
            for (ink, c) in [("text", t.text), ("text_dim", t.text_dim), ("accent", t.accent)] {
                for (surface, bg) in surfaces {
                    let ratio = contrast_ratio(c, bg);
                    assert!(ratio >= BODY, "{name}: {ink} on {surface} is {ratio:.2}:1");
                }
            }
            // A header pairs its own ink with the fill it sits on.
            for (pair, (ink, bg)) in [
                ("header_text/header_bg", (t.header_text, t.header_bg)),
                ("header_sel_text/header_sel_bg", (t.header_sel_text, t.header_sel_bg)),
                ("header_sel_text/header_all_bg", (t.header_sel_text, t.header_all_bg)),
            ] {
                let ratio = contrast_ratio(ink, bg);
                assert!(ratio >= BODY, "{name}: {pair} is {ratio:.2}:1");
            }
        }
    }

    /// Removing colour must not remove the state: the selection border reads on the page and on the
    /// chrome, a focused field rings above 3:1, and the current-row fill separates from the paper.
    #[test]
    fn selection_and_focus_stay_visible_in_both_themes() {
        const GRAPHIC: f32 = 3.0;
        for (name, t) in [("light", Tokens::light()), ("dark", Tokens::dark())] {
            for (surface, bg) in [("page", t.grid_bg), ("tool surface", t.ribbon), ("backplate", t.window)] {
                let ratio = contrast_ratio(t.sel_border, bg);
                assert!(ratio >= GRAPHIC, "{name}: the selection border on the {surface} is {ratio:.2}:1");
            }
            let ring = contrast_ratio(t.accent, t.input_bg);
            assert!(ring >= GRAPHIC, "{name}: the focus ring is {ring:.2}:1");
            let wash = contrast_ratio(t.accent_soft, t.ribbon);
            assert!(wash >= 1.15, "{name}: the current-row fill is {wash:.2}:1");
        }
    }

    /// The alignment line is one cobalt: the selection border, the selected header's letters and (in
    /// the light theme) the same colour everywhere it points. The dark theme lifts it so it reads on
    /// the dark chrome, and keeps it blue rather than mixing hues.
    #[test]
    fn the_positioning_line_is_one_cobalt_brighter_in_dark() {
        let (light, dark) = (Tokens::light(), Tokens::dark());
        assert_eq!(light.sel_border, light.accent, "the selection border is the positioning cobalt");
        assert_eq!(light.header_sel_text, light.accent, "so are the selected header's letters");
        assert_eq!(dark.header_sel_text, dark.accent, "the dark selected header keeps the cobalt");
        assert!(luminance_of(dark.accent) > luminance_of(light.accent), "dark mode lifts the cobalt");
        assert!(luminance_of(dark.sel_border) > luminance_of(light.sel_border), "and the selection border with it");
        for (name, c) in [("light", light.sel_border), ("dark", dark.sel_border)] {
            assert!(c.b() > c.g() && c.g() > c.r(), "{name}: the positioning line stays blue, not a mixture");
        }
        // A text selection inside a field wears the same cobalt, not egui's default outline.
        let ctx = egui::Context::default();
        apply(&ctx, false);
        let ring = ctx.style_of(egui::Theme::Light).visuals.selection.stroke;
        assert_eq!(ring, Stroke::new(1.0, light.accent), "the selection ring is the positioning cobalt");
    }

    /// The dark chrome is the same world lifted off black and cooled toward blue, with the page left
    /// white so workbook content keeps its own colours.
    #[test]
    fn dark_chrome_is_lifted_above_black_and_cool() {
        let t = Tokens::dark();
        assert!(luminance_of(t.window) > 0.01, "the backplate is lifted off black");
        assert!(u16::from(t.window.b()) >= u16::from(t.window.r()) + 6, "the dark backplate leans blue: {:?}", t.window);
        assert!(u16::from(t.ribbon.b()) >= u16::from(t.ribbon.r()) + 6, "so does the tool surface: {:?}", t.ribbon);
        assert!(luminance_of(t.ribbon) > luminance_of(t.window), "the tool surface sits above the backplate");
        assert!(luminance_of(t.tab_active) > luminance_of(t.tab_bar), "the active tab is the lighter surface");
        assert_eq!(t.cell_text, Color32::BLACK, "the sheet keeps its own black text");
        assert_eq!(t.grid_bg, Color32::WHITE, "and its white page");
    }

    /// Boundaries stay legible: the hairline that closes the ribbon and separates bars reads on both
    /// the white tool surface and the blue-gray backplate, in both themes.
    #[test]
    fn boundaries_are_visible_on_paper_and_on_the_backplate() {
        for (name, t) in [("light", Tokens::light()), ("dark", Tokens::dark())] {
            let paper = contrast_ratio(t.separator, t.ribbon);
            let plate = contrast_ratio(t.separator, t.window);
            assert!(paper >= 1.3, "{name}: the hairline on paper is {paper:.2}:1");
            assert!(plate >= 1.2, "{name}: the hairline on the backplate is {plate:.2}:1");
        }
        // The shared hairline a plain `ui.separator()` draws is the same token, never egui's grey.
        let ctx = egui::Context::default();
        apply(&ctx, false);
        for theme in [egui::Theme::Light, egui::Theme::Dark] {
            let want = if theme == egui::Theme::Dark { Tokens::dark().separator } else { Tokens::light().separator };
            assert_eq!(ctx.style_of(theme).visuals.widgets.noninteractive.bg_stroke.color, want, "the separator hairline in {theme:?}");
        }
    }
}
/// The font set is the largest fixed allocation the app makes before a document is open (66.7 MB
/// on Windows: 19 faces, of which 53 MB are the six script fallbacks - Chinese 19.7, Japanese 13.8,
/// Hangul 13.5, Devanagari 5.3, Hebrew 0.9, Thai 0.4). This locks the figure so a new face is a
/// deliberate change: the glyph atlas next to it is 1.0 MB, so the bytes are the files themselves.
#[test]
fn the_font_set_stays_inside_its_budget() {
    let fonts = crate::theme::font_definitions();
    let total: usize = fonts.font_data.values().map(|f| (*f.font).as_ref().len()).sum();
    assert!(fonts.font_data.len() <= 20, "one face per role and script: {}", fonts.font_data.len());
    assert!(total <= 70_000_000, "the default font set is {} MB, budget 70", total / 1_000_000);
    // The Latin faces are small; the script fallbacks are what the budget is about.
    let latin: usize = fonts
        .font_data
        .iter()
        .filter(|(name, _)| !name.starts_with("sys-cjk") && **name != "sys-devanagari" && **name != "sys-hebrew" && **name != "sys-thai")
        .map(|(_, f)| (*f.font).as_ref().len())
        .sum();
    assert!(latin < 15_000_000, "the Latin set is {} MB", latin / 1_000_000);
}
