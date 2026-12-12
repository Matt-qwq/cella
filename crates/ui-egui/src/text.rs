//! Shaped cell text: the one text engine the UI owns, the deliberate unshaped fast path, and the
//! measurements and caret geometry the grid and the in-cell editor need.
//!
//! [`cella_engine::core::text`] does the Unicode work (bidi levels and reordering, Arabic
//! joining, Indic reordering, Thai mark positioning, Latin ligatures). This module is the wiring:
//! it owns the one [`TextEngine`], registers the very font faces egui draws cells with — read from
//! the active [`egui::FontDefinitions`], so both engines shape the same bytes, at the same size —
//! and turns a [`ShapedText`] into an [`egui::Galley`] the painter uses.
//!
//! # Why a shaped line is assembled from per-run galleys
//! epaint has no glyph-id drawing API and lays text out without the bidi algorithm (it guesses one
//! direction for the whole string), so a shaped glyph cannot be drawn on its own. What it *can* do
//! is lay out one bidi run's text in that run's own direction — exactly the input the core engine
//! shaped for the run. So each run is laid out here with the same face bytes, pixel size and
//! direction, its glyphs are checked against the engine's advances, and the per-run rows and meshes
//! are folded into **one** galley in the engine's visual run order. One galley per cell keeps every
//! caller working unchanged: the RTL-sheet mirror translates one text shape per cell (several
//! would be shuffled), and underlines, rotation, clipping and `galley.size()` keep meaning what
//! they meant.
//!
//! # Where the faces come from
//! A cell's font is a role family (`fnt:<family>:<weight><slant>`, see
//! [`crate::theme::cell_family`]) whose `FontDefinitions` chain lists the font files egui paints
//! with, primary first. The chain is read from the live [`egui::Context`] each time it changes (a
//! font rebuild, a newly bound workbook font), the first face in chain order that covers every
//! character of the text is registered with the engine, and its bytes are the very ones egui draws
//! with — otherwise the measure and the drawing would disagree.
//!
//! # What is not shaped here
//! The PDF writer's `text_width` still measures with the face's `hmtx` (the PDF *drawing* shapes
//! through the same core engine in its own writer). This module covers the one-line and
//! word-wrapped cell text the grid paints — including rotated cells, which paint the shaped galley
//! turned — chart labels, shape and text-box text, and the in-cell editor's shaped line.
//!
//! # Never crash
//! A family egui has no data for, a font file the engine refuses, a string over the engine's
//! limit, or a run whose shaping epaint would not reproduce all fall back to the unshaped galley
//! after one warning — the drawing path that existed before shaping. Nothing here panics.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use egui::emath::GuiRounding as _;
use egui::{Color32, Context, FontData, FontId, Galley, Painter, Pos2};

use crate::fonts::Synthesis;
use cella_engine::core::text::{Direction, FaceId, FontSize, ShapedText, TextEngine};
use cella_engine::model;

/// How far egui's own layout of a run may differ from the engine's advance for it before the
/// shaped line is abandoned. Both shape the same bytes with HarfBuzz, so the sum matches exactly in
/// practice; this catches a font or engine change that would make the drawing disagree with the
/// measure (the `####` test, AutoFit and the overflow test all measure with the engine).
const MAX_RUN_WIDTH_DRIFT: f32 = 0.05;

/// Characters of a cell's text probed for font coverage. Coverage picks the chain face, so a
/// hostile 32 767-character cell costs a bounded number of `cmap` lookups.
const MAX_COVERAGE_PROBE: usize = 64;

/// Font files one role's chain may contribute. Longer chains (a workbook font, the base faces,
/// eight script fallbacks) are cut: past this the last entries only add replacements.
const MAX_CHAIN_FACES: usize = 12;

/// Distinct shaping warnings remembered, so a repaint loop cannot spam the log.
const MAX_WARNINGS: usize = 32;

/// Whether the shaper can change how `text` draws, so it has to go through the shaped path.
///
/// Conservative on purpose: it answers `false` only for printable ASCII (plus tab) in a paragraph
/// whose base direction is not right-to-left. That text has no bidi controls, no right-to-left or
/// combining characters, and cannot take a contextual form the unshaped path would miss, so the
/// unshaped galley is bit-identical to the shaped one — existing layout, golden and screenshot
/// tests stay valid.
///
/// An RTL paragraph is *not* exempt even for ASCII: rule N2/L1 moves a trailing space or dash to
/// the other end of the line, so `"a "` on a right-to-left sheet is not drawn as stored. When in
/// doubt this answers `true` and the engine decides.
pub fn needs_shaping(text: &str, direction: Direction) -> bool {
    if !direction.is_rtl() && text.bytes().all(|b| b == b'\t' || (0x20..=0x7E).contains(&b)) {
        return false;
    }
    // An RTL paragraph reorders a line only through its neutrals and its strong characters. A line
    // of ASCII digits with single separators between them is one number run — UBA W4/W5 fold a
    // single ES/CS between two EN into EN, so every character ends at the same even level and no
    // reversal touches it: an RTL base direction cannot move a single glyph. Measured on a
    // right-to-left sheet of numbers, the shaped path was 2.4 ms of a 3.1 ms scrolling frame
    // (gaps §30); such a line is drawn unshaped instead.
    !(direction.is_rtl() && is_number_run(text))
}

/// Whether `text` is ASCII digits with single `.,-/` separators between them and nothing else —
/// the one shape an RTL paragraph cannot reorder (see [`needs_shaping`]).
fn is_number_run(text: &str) -> bool {
    let bytes = text.as_bytes();
    if !bytes.first().is_some_and(u8::is_ascii_digit) || !bytes.last().is_some_and(u8::is_ascii_digit) {
        return false;
    }
    let mut after_separator = false;
    for &b in bytes {
        if b.is_ascii_digit() {
            after_separator = false;
        } else if matches!(b, b'.' | b',' | b'-' | b'/' | b':') && !after_separator {
            after_separator = true;
        } else {
            return false;
        }
    }
    true
}

/// The base direction to shape a cell's text with: the text's own first strong character wins
/// (bidi rules P2/P3), and text with none (digits, punctuation, blanks) follows the sheet's
/// right-to-left flag.
pub fn base_direction(text: &str, sheet_rtl: bool) -> Direction {
    if sheet_rtl && first_strong_is_neutral(text) { Direction::Rtl } else { Direction::Auto }
}

/// True when `text` has no strong (L, R or AL) character, so bidi rules P2/P3 derive nothing from
/// it. ASCII fast path: only the Latin letters are strong, every other ASCII character is not.
fn first_strong_is_neutral(text: &str) -> bool {
    !text.chars().any(is_strong)
}

/// A strong (left-to-right, right-to-left or Arabic-letter) character: the ones P2/P3 look at.
/// The ranges are the strong-direction scripts; everything else (digits, punctuation, spaces,
/// symbols) is neutral for the purpose of picking a paragraph direction.
fn is_strong(c: char) -> bool {
    let u = u32::from(c);
    (0x41..=0x5A).contains(&u) // A-Z
        || (0x61..=0x7A).contains(&u) // a-z
        || (0x0590..=0x08FF).contains(&u) // Hebrew, Arabic, Syriac, Thaana, NKo, …
        || (0xFB1D..=0xFDFF).contains(&u) // Hebrew/Arabic presentation forms
        || (0xFE70..=0xFEFF).contains(&u)
        || (0x10800..=0x10FFF).contains(&u) // Cypriot, Phoenician, Kharoshthi, …
        || (0x1E800..=0x1EFFF).contains(&u)
        || (0xC0..=0x24F).contains(&u) // Latin-1 Supplement and Latin Extended letters
        || (0x370..=0x3FF).contains(&u) // Greek
        || (0x400..=0x52F).contains(&u) // Cyrillic
        || (0x900..=0x97F).contains(&u) // Devanagari
}

/// One font face of a role's chain, as epaint holds it.
#[derive(Clone)]
struct ChainFace {
    /// egui's font key, for the warning message and the byte cache.
    key: String,
    /// Identity of the `Arc<FontData>` the bytes came from (a rebuilt font set changes it).
    source: usize,
    bytes: std::sync::Arc<[u8]>,
    index: u32,
    /// Which printable ASCII characters this face maps: bit `c - 0x20` for `c` in 0x20..=0x7E.
    /// Picking the face for a line of ASCII is then one `u128` test instead of a `cmap` parse per
    /// face per cell, which is what the paint path measured.
    ascii: u128,
}

/// The faces one role family resolves to, and the font definitions they were read from.
struct Role {
    /// Hash of the chain's `(key, Arc, index)`, so a font rebuild re-reads the files.
    signature: u64,
    faces: std::sync::Arc<Vec<ChainFace>>,
    /// The pass this chain was last confirmed in: every cell of one frame shares it, so the font
    /// definitions are read once a frame instead of once a cell.
    pass: u64,
    /// Registered faces by chain position: `None` until shaped, `Some(None)` when the engine
    /// refused the bytes (never retried).
    registered: Vec<Option<Option<FaceId>>>,
}

#[derive(Default)]
struct Inner {
    engine: TextEngine,
    roles: HashMap<String, Role>,
    /// Font bytes by `(key, source)`, so a repaint does not copy a 20 MB font again.
    bytes: HashMap<(String, usize), std::sync::Arc<[u8]>>,
    /// Shaping warnings already printed.
    warned: HashSet<String>,
    /// Lines laid out for the subpixel rasterizer, oldest first. `None` is a line this face and
    /// size cannot draw that way, remembered so it is not retried every frame.
    glyph_lines: HashMap<GlyphLineKey, Option<std::sync::Arc<GlyphLine>>>,
    glyph_order: std::collections::VecDeque<GlyphLineKey>,
}

impl Inner {
    fn warn(&mut self, key: &str, message: &str) {
        if self.warned.len() >= MAX_WARNINGS {
            self.warned.clear();
        }
        if self.warned.insert(key.to_owned()) {
            log::warn!("text: {message}");
        }
    }
}

/// Cella's text engine and the faces egui draws cells with.
///
/// One per app ([`crate::SheetApp::text`]): the shaped lines the grid paints, the measures AutoFit
/// and the `####` test use, and the cluster maps the in-cell editor's caret moves through all come
/// from the same engine, so they cannot disagree.
pub struct GridText {
    inner: Mutex<Inner>,
}

impl Default for GridText {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for GridText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let stats = self.lock().engine.cache_stats();
        f.debug_struct("GridText").field("faces", &stats.faces).field("shapes", &stats.shapes).finish()
    }
}

/// One shaped cluster of a paragraph: its source bytes and the pen position after it.
struct Cluster {
    start: usize,
    end: usize,
    /// Pen position after this cluster, in drawing units, in logical order.
    cum: f32,
}

/// The paragraph's clusters in logical order, with the pen position after each. Glyphs inside a
/// cluster (a base and its marks) are summed into that cluster.
fn cluster_prefix(text: &str, shaped: &ShapedText) -> Vec<Cluster> {
    let mut by_start: std::collections::BTreeMap<usize, (usize, f32)> = std::collections::BTreeMap::new();
    for glyph in shaped.glyphs() {
        let start = glyph.cluster_start as usize;
        let end = glyph.cluster_end as usize;
        if start >= end || end > text.len() || !text.is_char_boundary(start) || !text.is_char_boundary(end) {
            continue;
        }
        let e = by_start.entry(start).or_insert((end, 0.0));
        e.0 = e.0.max(end);
        e.1 += glyph.advance;
    }
    let mut cum = 0.0;
    let mut out = Vec::with_capacity(by_start.len());
    for (start, (end, advance)) in by_start {
        cum += advance;
        out.push(Cluster { start, end, cum });
    }
    out
}

/// The pen position just before byte `at` (or of the last cluster that starts before it).
fn width_at(clusters: &[Cluster], at: usize) -> f32 {
    let i = clusters.partition_point(|c| c.start < at);
    if i == 0 { 0.0 } else { clusters.get(i - 1).map(|c| c.cum).unwrap_or(0.0) }
}

/// Longest wrapped cell text the shaper wraps itself; longer text keeps the unshaped wrap (the
/// wrap is recomputed every frame, and a 32,000-character cell must not cost more than it did).
const MAX_WRAP_BYTES: usize = 16_384;

/// Where a paragraph may break: after a space, tab or hyphen, and on either side of a wide
/// (CJK, Hangul, kana, fullwidth) character, which needs no space to break. Positions are byte
/// offsets just past the character, and the end of the paragraph is not a break.
fn break_positions(text: &str) -> Vec<usize> {
    let mut out = Vec::new();
    let mut prev_wide = false;
    for (i, ch) in text.char_indices() {
        let end = i + ch.len_utf8();
        let wide = is_wide(ch);
        if end < text.len() && (prev_wide || wide || matches!(ch, ' ' | '\t' | '-' | '\u{2010}' | '\u{2013}')) {
            out.push(end);
        }
        prev_wide = wide;
    }
    out
}

/// A character that may be broken between (CJK ideographs, kana, Hangul and fullwidth forms).
fn is_wide(c: char) -> bool {
    let u = u32::from(c);
    matches!(
        u,
        0x2E80..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF | 0xFE30..=0xFE4F | 0xFF00..=0xFF60 | 0xFFE0..=0xFFE6 | 0x20000..=0x2FA1F
    )
}

/// One line of cell text, ready to measure and to paint.
pub struct Line {
    /// Width in points: what the `####` overflow test, AutoFit and the editor's size use.
    pub width: f32,
    /// The size the line was laid out at, in points: what a synthesised bold thickens in
    /// proportion to (see [`bold_offset`]).
    pub size: f32,
    /// The single galley the painter draws. For a shaped line its glyphs are in visual order.
    pub galley: std::sync::Arc<Galley>,
    /// The engine's shaping, when the line went through it; `None` on the fast path.
    pub shaped: Option<std::sync::Arc<ShapedText>>,
}

/// The row height a cell's *own* font asks for, in points: ascent plus descent. A row is laid out
/// from this in Excel (11 pt 宋体 and 11 pt Calibri both autofit to 15 pt) and in WPS; epaint instead
/// takes a row's height from the tallest face in it, which for a line holding CJK is the fallback
/// face's larger box.
pub fn cell_line_height(ctx: &Context, font: &FontId) -> f32 {
    let (asc, desc) = font_metrics(ctx, font);
    (asc + desc).max(1.0)
}

/// A one-section layout job at a fixed row height, so a galley's rows are spaced by the cell font
/// and not by whichever face a character happened to resolve to.
fn cell_job(text: &str, font: &FontId, color: Color32, line_height: f32) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    job.append(text, 0.0, egui::TextFormat { font_id: font.clone(), color, line_height: Some(line_height), ..Default::default() });
    job
}

/// The baseline's position inside a laid-out galley, in points: the first row's offset plus the
/// first glyph's baseline. Zero for a galley with no glyph at all.
/// The ink box of a line, `(top, bottom)`, in the galley's own coordinates: the first pixel the
/// glyphs touch and the last one they leave.
///
/// A glyph may reach **above** its galley's box: a CJK face puts its ink 13 px over a baseline the
/// Latin box had 11 px over, so `身` starts 2 px above the top of a box that is only 17.9 px tall.
/// Placing a line by its box therefore leaves those glyphs at, or past, the top of the cell —
/// placing it by this box centres what is actually drawn.
pub fn galley_ink(galley: &Galley) -> (f32, f32) {
    let mut top = f32::INFINITY;
    let mut bottom = f32::NEG_INFINITY;
    for row in &galley.rows {
        for g in &row.glyphs {
            let t = row.pos.y + g.pos.y + g.uv_rect.offset.y;
            top = top.min(t);
            bottom = bottom.max(t + g.uv_rect.size.y);
        }
    }
    if top.is_finite() && bottom >= top { (top, bottom) } else { (0.0, galley.size().y) }
}

pub fn galley_baseline(galley: &Galley) -> f32 {
    galley.rows.first().map_or(0.0, |row| row.pos.y + row.glyphs.first().map_or(0.0, |g| g.pos.y))
}

/// The ascent and descent of the face a font id resolves to, in points -- the box the cell's *own*
/// font asks for, which is what a row is laid out from (Excel: 11 pt 宋体 and 11 pt Calibri both
/// autofit to a 15 pt row). A one-character probe goes through the same layout cache every cell
/// already uses, so this is a lookup, not a layout.
pub fn font_metrics(ctx: &Context, font: &FontId) -> (f32, f32) {
    let probe = ctx.fonts_mut(|f| f.layout_no_wrap("x".to_owned(), font.clone(), Color32::PLACEHOLDER));
    match probe.rows.first().and_then(|r| r.glyphs.first()) {
        Some(g) => (g.font_ascent, (g.font_height - g.font_ascent).max(0.0)),
        None => (font.size * 0.8, font.size * 0.2),
    }
}

impl Line {
    /// The line's height (one row of the font at this size).
    pub fn height(&self) -> f32 {
        self.galley.size().y
    }

    /// Paint the line with its top-left corner at `pos`.
    pub fn paint(&self, painter: &Painter, pos: Pos2, color: Color32) {
        painter.galley(pos, self.galley.clone(), color);
    }

    /// Paint the line, faking the weight or slant its font family has no face for (see
    /// [`paint_galley`]).
    pub fn paint_styled(&self, painter: &Painter, pos: Pos2, color: Color32, synth: Synthesis) {
        paint_galley(painter, pos, &self.galley, self.size, color, synth);
    }

    /// True when the glyphs are not in logical order — right-to-left text, a bidi mix, or a
    /// reordered/merged cluster — so a caret character index does not map straight to an x the way
    /// egui's own text widget assumes, and [`CaretMap`] has to do the mapping.
    pub fn visual_order_differs(&self) -> bool {
        let Some(shaped) = &self.shaped else { return false };
        if shaped.base_direction.is_rtl() || shaped.runs.len() > 1 {
            return true;
        }
        let mut last: Option<u32> = None;
        shaped.glyphs().any(|g| {
            let differs = last.is_some_and(|l| g.cluster_start <= l);
            last = Some(g.cluster_start);
            differs
        })
    }
}

// ------------------------------------------------------------- glyphs for the subpixel rasterizer

/// Distinct lines whose glyph layout is kept for the subpixel rasterizer. A screen holds a few
/// hundred; the rest is headroom for scrolling and for the cells that overflow into each other.
const MAX_GLYPH_LINES: usize = 4_096;

/// Longest line (bytes) the subpixel rasterizer takes. A cell holding more than this is one
/// unreadable line anyway, and it keeps the grayscale path rather than pinning a cache entry.
const MAX_LCD_BYTES: usize = 1_024;

/// One glyph of a line the subpixel rasterizer draws. The pen is advanced by `advance` points, so
/// the drawing sits where the shaped galley put the line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PenGlyph {
    /// Glyph id in the face every character of the line resolved to.
    pub id: u16,
    /// Pen advance in points.
    pub advance: f32,
    /// Attachment shift before drawing, in points (a mark, an asymmetric form).
    pub x: f32,
    /// Vertical attachment shift in points, positive up.
    pub y: f32,
}

/// The face and the glyphs of one line, ready for [`crate::lcd`].
#[derive(Clone, Debug)]
pub struct GlyphLine {
    /// Identity of the face: the chain slot and the file behind it. The rasterizer's cache key.
    pub face: u64,
    /// The very bytes epaint draws the line with.
    pub bytes: std::sync::Arc<[u8]>,
    /// Face index inside the file (a `.ttc` collection holds several).
    pub index: u32,
    /// Glyphs in visual order, left to right.
    pub glyphs: Vec<PenGlyph>,
    /// The line's width in points, as the engine measured it.
    pub width: f32,
}

/// A cached `glyph_line` lookup: everything that can change the answer.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct GlyphLineKey {
    family: egui::FontFamily,
    size_bits: u32,
    direction: Direction,
    text: Box<str>,
}

// ------------------------------------------------------------------ faked weight and slant

/// The shear of a synthesised italic: tan 12°, the slant Windows GDI and DirectWrite give a face
/// that has no italic of its own.
pub const SYNTHETIC_OBLIQUE: f32 = 0.2126;

/// The share of the text size a synthesised bold thickens by.
const SYNTHETIC_BOLD: f32 = 0.045;

/// The smallest offset a synthesised bold uses, in device pixels: a hairline must still be covered.
const MIN_BOLD_PIXELS: f32 = 0.5;

/// How far apart the two passes of a synthesised bold are, in points.
///
/// A point is a pixel at 96 dpi, so this is about 0.65 px on an 11 pt cell at 100% zoom: the
/// thickness Windows paints for a face with no bold. The offset is a share of the text size, which
/// is itself in points, so the *physical* offset follows `pixels_per_point` with the glyphs — at
/// 200% the em is twice as many pixels and so is the offset — and it is the same fraction of the
/// letter at 100%, at 200% and in a zoomed grid. The floor of half a device pixel keeps small text
/// from gaining nothing.
pub fn bold_offset(size: f32, pixels_per_point: f32) -> f32 {
    let size = if size.is_finite() { size.max(0.0) } else { 0.0 };
    let ppp = if pixels_per_point.is_finite() { pixels_per_point.max(0.1) } else { 1.0 };
    (size * SYNTHETIC_BOLD).max(MIN_BOLD_PIXELS / ppp)
}

/// Paint `galley` with its top-left corner at `pos`, faking what the family has no faces for.
///
/// Nothing to fake is egui's own text shape, unchanged. Otherwise the glyphs come from one mesh
/// built here: a synthesised bold is the same quads a fraction of a point to the right (see
/// [`bold_offset`]), a synthesised italic moves each vertex by the height it sits above its row's
/// baseline, and the two combine. The baseline itself does not move, so the pen position, the
/// line's width ([`Line::width`], which the `####` test, AutoFit and Shrink to fit measure) and the
/// cell's rectangle — for clipping and for hit-testing — are exactly what they were.
pub fn paint_galley(painter: &Painter, pos: Pos2, galley: &std::sync::Arc<Galley>, size: f32, color: Color32, synth: Synthesis) {
    paint_galley_rotated(painter, pos, galley, size, color, synth, 0.0);
}

/// [`paint_galley`] for text turned by `angle` radians clockwise about `pos`, as a rotated cell
/// draws it.
pub fn paint_galley_rotated(painter: &Painter, pos: Pos2, galley: &std::sync::Arc<Galley>, size: f32, color: Color32, synth: Synthesis, angle: f32) {
    if synth.is_none() {
        painter.add(egui::epaint::TextShape::new(pos, galley.clone(), color).with_angle(angle));
        return;
    }
    let ppp = painter.pixels_per_point();
    // The rows' quads carry atlas coordinates in texels, like every text shape epaint tessellates;
    // the final mesh needs them normalized, as the tessellator would.
    let uv_scale = painter.fonts(|f| {
        let [w, h] = f.font_image_resolution();
        egui::vec2(1.0 / (w.max(1) as f32), 1.0 / (h.max(1) as f32))
    });
    painter.add(synthetic_mesh(galley, size, pos, color, synth, angle, ppp, uv_scale));
}

/// The galley's glyph quads as one mesh, sheared and doubled according to `synth`.
///
/// Built from the rows' tessellated quads because a text shape can only be moved and turned as a
/// whole: the quads *are* the pixels the regular face drew (their atlas coordinates are rebased on
/// the atlas size the way the tessellator rebases a text shape), so this is a real thick/slanted
/// render of the same glyphs and not a stretched copy.
#[allow(clippy::too_many_arguments)]
pub(crate) fn synthetic_mesh(
    galley: &Galley,
    size: f32,
    pos: Pos2,
    color: Color32,
    synth: Synthesis,
    angle: f32,
    ppp: f32,
    uv_scale: egui::Vec2,
) -> egui::Mesh {
    let bold = if synth.bold { bold_offset(size, ppp) } else { 0.0 };
    let passes: u32 = if synth.bold { 2 } else { 1 };
    let rotator = egui::emath::Rot2::from_angle(angle);
    // A text shape's position is snapped to the pixel grid by the tessellator; the mesh is laid out
    // here instead, so it snaps the same way and the text stays as crisp as it was.
    let origin = pos.round_to_pixels(ppp);
    let mut mesh = egui::Mesh::default();
    for placed in &galley.rows {
        let row = &placed.row;
        let visuals = &row.visuals;
        if visuals.mesh.is_empty() {
            continue;
        }
        mesh.texture_id = visuals.mesh.texture_id;
        // This row's baseline, in galley-local points: the same share of the line height the grid
        // draws its underlines along.
        let baseline = placed.pos.y + row.size.y * 0.82;
        for pass in 0..passes {
            let dx = bold * pass as f32;
            let first = mesh.vertices.len() as u32;
            for v in &visuals.mesh.vertices {
                let mut local = v.pos + placed.pos.to_vec2();
                if synth.italic {
                    local.x += SYNTHETIC_OBLIQUE * (baseline - local.y);
                }
                mesh.vertices.push(egui::epaint::Vertex {
                    pos: origin + rotator * egui::vec2(local.x + dx, local.y),
                    uv: (v.uv.to_vec2() * uv_scale).to_pos2(),
                    color: if v.color == Color32::PLACEHOLDER { color } else { v.color },
                });
            }
            mesh.indices.extend(visuals.mesh.indices.iter().map(|i| i + first));
        }
    }
    mesh
}

impl GridText {
    pub fn new() -> Self {
        Self { inner: Mutex::new(Inner::default()) }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Shape `text` as one line for `font`, in the base direction `direction`, and lay it out for
    /// painting. Never fails: text the shaper cannot help with comes back as the unshaped galley.
    pub fn line(&self, ctx: &Context, font: &FontId, text: &str, direction: Direction, color: Color32) -> Line {
        if needs_shaping(text, direction)
            && let Some(line) = self.shaped_line(ctx, font, text, direction, color)
        {
            return line;
        }
        let line_height = cell_line_height(ctx, font);
        let galley = ctx.fonts_mut(|f| f.layout_job(cell_job(text, font, color, line_height)));
        Line { width: galley.size().x, size: font.size, galley, shaped: None }
    }

    /// The shaped lines a cell's text wraps into at `width` points — one per explicit line break
    /// and one per wrap — or `None` when the text needs no shaping.
    ///
    /// `None` keeps the caller's unshaped `LayoutJob` wrap: printable ASCII (line breaks aside)
    /// has no bidi reordering, no joining and no marks, so its wrap is bit-identical to this one
    /// and existing layout and screenshot tests stay valid.
    ///
    /// A paragraph is shaped once to measure its clusters, then each line is shaped on its own, so
    /// a wrapped line gets the same bidi resolution, joining and mark positioning as a one-line
    /// cell. Line breaks follow spaces, tabs and hyphens, and are allowed between CJK characters;
    /// a single word wider than the cell breaks at the furthest cluster boundary that fits, so a
    /// line always makes progress.
    pub fn wrap(&self, ctx: &Context, font: &FontId, text: &str, direction: Direction, color: Color32, width: f32) -> Option<Vec<Line>> {
        let flat: String = text.chars().filter(|c| *c != '\n' && *c != '\r').collect();
        if width <= 0.0 || flat.is_empty() || text.len() > MAX_WRAP_BYTES || !needs_shaping(&flat, direction) {
            return None;
        }
        let mut out: Vec<Line> = Vec::new();
        for para in text.split('\n') {
            let para = para.strip_suffix('\r').unwrap_or(para);
            if para.is_empty() {
                out.push(self.line(ctx, font, "", direction, color));
                continue;
            }
            // One shaped line when it fits: no wrapping work at all.
            if self.measure(ctx, font, para, direction) <= width {
                out.push(self.line(ctx, font, para, direction, color));
                continue;
            }
            let shaped = self.shape(ctx, font, para, direction)?;
            let clusters = cluster_prefix(para, &shaped);
            let breaks = break_positions(para);
            let mut start = 0usize;
            while start < para.len() {
                let start_w = width_at(&clusters, start);
                let from = breaks.partition_point(|p| *p <= start);
                let fitting = breaks[from..].iter().copied().take_while(|p| width_at(&clusters, *p) - start_w <= width).last();
                let end = match fitting {
                    Some(b) => b,
                    None => {
                        // No break opportunity fits: the furthest cluster end that does. One
                        // cluster always goes on the line, even a cluster wider than the cell.
                        let bounded = clusters
                            .iter()
                            .filter(|c| c.start >= start)
                            .map(|c| c.end)
                            .take_while(|e| width_at(&clusters, *e) - start_w <= width)
                            .last();
                        bounded.or_else(|| clusters.iter().find(|c| c.start >= start).map(|c| c.end)).unwrap_or(para.len())
                    }
                };
                let end = end.clamp(start, para.len());
                out.push(self.line(ctx, font, para.get(start..end).unwrap_or(""), direction, color));
                if end <= start {
                    break;
                }
                start = end;
            }
        }
        Some(out)
    }

    /// The base direction the shaper resolved for the first paragraph of `text`, when it shapes
    /// it. The wrapped path uses it to align general text by its own reading direction.
    pub fn direction_of(&self, ctx: &Context, font: &FontId, text: &str, direction: Direction) -> Option<Direction> {
        let first = text.split('\n').next().unwrap_or(text);
        self.shape(ctx, font, first, direction).map(|s| s.base_direction)
    }

    /// The width of one line, in points, as the grid draws it. This is the measure the `####`
    /// overflow test, Shrink to fit, the editor's size and AutoFit (`theme::cell_text_width`) use.
    pub fn measure(&self, ctx: &Context, font: &FontId, text: &str, direction: Direction) -> f32 {
        if needs_shaping(text, direction)
            && let Some(width) = self.shaped_width(ctx, font, text, direction)
        {
            return width;
        }
        ctx.fonts_mut(|f| f.layout_no_wrap(text.to_owned(), font.clone(), Color32::PLACEHOLDER).size().x)
    }

    /// Cell text width for AutoFit: the shaped width of the line the grid would draw, in points.
    ///
    /// Falls back to [`crate::theme::cell_text_width`] (the unshaped measure) when the role family
    /// has no face this engine can use, so AutoFit still answers on a machine without the font.
    pub fn cell_text_width(&self, ctx: &Context, text: &str, font: &model::Font, exact: bool) -> f32 {
        let family = crate::theme::cell_family(&font.name, font.bold, font.italic);
        let id = FontId::new(font.size * 96.0 / 72.0, family);
        self.measure_for_autofit(ctx, &id, text, exact).unwrap_or_else(|| crate::theme::cell_text_width(ctx, text, font, exact))
    }

    /// The shaped width AutoFit uses for a font family this engine has a face for, or `None` when
    /// the family is not bound to font data (the caller falls back to the plain measure).
    ///
    /// `exact` false adds half a point: AutoFit's quick path promises a measure that is never
    /// narrower than the drawn line, and the shaped width is what the line is drawn at.
    pub fn measure_for_autofit(&self, ctx: &Context, font: &FontId, text: &str, exact: bool) -> Option<f32> {
        // AutoFit has no sheet: a neutral cell is measured as left to right. Only the base direction
        // differs, not the glyphs, so the width is the one the drawn line has up to a trailing blank.
        let direction = base_direction(text, false);
        if !needs_shaping(text, direction) {
            return None;
        }
        self.shaped_width(ctx, font, text, direction).map(|width| if exact { width } else { width + 0.5 })
    }

    /// The engine's width for `text`, or `None` when the UI cannot shape it (no face for the
    /// family, a font the engine refuses, a string over the engine's limit).
    fn shaped_width(&self, ctx: &Context, font: &FontId, text: &str, direction: Direction) -> Option<f32> {
        self.shape(ctx, font, text, direction).map(|s| s.width)
    }

    /// Shape `text` with the face egui would draw the cell with.
    ///
    /// `None` when the line cannot be drawn from the engine's shaping: no family bound to the font
    /// set, no chain face that covers the text (the renderer would substitute a replacement glyph
    /// at another advance, so measure and drawing would disagree), a font the engine refuses, or a
    /// string over the engine's limit.
    fn shape(&self, ctx: &Context, font: &FontId, text: &str, direction: Direction) -> Option<std::sync::Arc<ShapedText>> {
        if text.is_empty() {
            return None;
        }
        let chain = self.chain(ctx, font)?;
        let Some(pick) = pick_face(&chain, text) else {
            // No single chain face covers the whole string: a cell mixing scripts (Han with
            // Arabic, say) would fall back to the unshaped galley and lose the Arabic's joining.
            // Shape each stretch the chain covers with the face that covers it instead.
            return self.shape_segments(&chain, font, text, direction);
        };
        let mut inner = self.lock();
        let face = inner.register(font, &chain[..], pick)?;
        let size = FontSize::em(font.size.max(0.0));
        match inner.engine.shape(text, direction, face, size) {
            Ok(shaped) => Some(shaped),
            Err(err) => {
                inner.warn("shape", &format!("cannot shape {:?} in {font:?}: {err}; drawing it unshaped", clip(text)));
                None
            }
        }
    }

    /// Shape `text` in stretches, each with the chain face that covers it, and join them in the
    /// paragraph's visual order. One face for a whole cell is the common case and never comes
    /// here; a cell that mixes scripts used to be drawn unshaped once no face covered all of it,
    /// which lost Arabic joining and Indic reordering in the parts that had them.
    fn shape_segments(&self, chain: &[ChainFace], font: &FontId, text: &str, direction: Direction) -> Option<std::sync::Arc<ShapedText>> {
        let segments = face_segments(chain, text);
        if segments.len() < 2 {
            return None;
        }
        let base = base_direction(text, direction == Direction::Rtl);
        let size = FontSize::em(font.size.max(0.0));
        let mut inner = self.lock();
        let mut runs: Vec<cella_engine::core::text::GlyphRun> = Vec::new();
        let mut width = 0.0f32;
        let (mut ascent, mut descent) = (0.0f32, 0.0f32);
        let order: Vec<&(usize, usize, usize)> = if base == Direction::Rtl { segments.iter().rev().collect() } else { segments.iter().collect() };
        for (start, end, pick) in order {
            let face = inner.register(font, chain, *pick)?;
            let part = inner.engine.shape(&text[*start..*end], Direction::Auto, face, size).ok()?;
            for run in &part.runs {
                let mut run = run.clone();
                let at = *start as u32;
                run.range = run.range.start.saturating_add(at)..run.range.end.saturating_add(at);
                // The glyph clusters are byte offsets into the *segment* this face shaped; they
                // have to move with the run, or the caret map reads them as offsets into the whole
                // string and the caret cannot reach the last cluster (the shaped-caret tests found
                // `[7, 3, 1]` for "abc אבג": the Hebrew run's clusters stayed at 0/2/4).
                for glyph in &mut run.glyphs {
                    glyph.cluster_start = glyph.cluster_start.saturating_add(at);
                    glyph.cluster_end = glyph.cluster_end.saturating_add(at);
                }
                runs.push(run);
            }
            width += part.width;
            ascent = ascent.max(part.ascent);
            descent = descent.min(part.descent);
        }
        Some(std::sync::Arc::new(ShapedText { runs, base_direction: base, width, ascent, descent }))
    }

    /// The font faces of `font`'s role family, read from egui's live font definitions.
    fn chain(&self, ctx: &Context, font: &FontId) -> Option<std::sync::Arc<Vec<ChainFace>>> {
        let key = font.family.to_string();
        // One read of the font definitions per family per pass: a frame paints hundreds of cells in
        // one family, and cloning its twelve-face chain for each of them was most of what subpixel
        // text cost a scrolling frame.
        let pass = ctx.cumulative_pass_nr();
        if let Some(role) = self.lock().roles.get(&key)
            && role.pass == pass
        {
            return Some(role.faces.clone());
        }
        let data: Vec<(String, std::sync::Arc<FontData>)> = ctx.fonts(|f| {
            let defs = f.definitions();
            let keys = defs.families.get(&font.family)?;
            Some(keys.iter().take(MAX_CHAIN_FACES).filter_map(|k| defs.font_data.get(k).map(|d| (k.clone(), d.clone()))).collect())
        })?;
        if data.is_empty() {
            return None;
        }
        let signature = chain_signature(&data);
        let mut inner = self.lock();
        if let Some(role) = inner.roles.get_mut(&key)
            && role.signature == signature
        {
            role.pass = pass;
            return Some(role.faces.clone());
        }
        let mut faces: Vec<ChainFace> = Vec::with_capacity(data.len());
        for (key, fd) in data {
            let source = std::sync::Arc::as_ptr(&fd) as usize;
            let bytes = match inner.bytes.get(&(key.clone(), source)) {
                Some(b) => b.clone(),
                None => {
                    let bytes: std::sync::Arc<[u8]> = std::sync::Arc::from((*fd.font).as_ref() as &[u8]);
                    inner.bytes.insert((key.clone(), source), bytes.clone());
                    bytes
                }
            };
            let ascii = ascii_coverage(&bytes, fd.index);
            faces.push(ChainFace { key, source, bytes, index: fd.index, ascii });
        }
        // A font rebuild changes every `Arc`, so the byte cache would keep the old files for ever.
        if inner.bytes.len() > 4 * MAX_CHAIN_FACES {
            let live: HashSet<(String, usize)> = faces.iter().map(|f| (f.key.clone(), f.source)).collect();
            inner.bytes.retain(|k, _| live.contains(k));
        }
        let faces = std::sync::Arc::new(faces);
        inner.roles.insert(key.clone(), Role { signature, faces: faces.clone(), registered: Vec::new(), pass });
        if inner.roles.len() > 8 {
            let keep = key.clone();
            inner.roles.retain(|k, _| k == &keep);
        }
        Some(faces)
    }

    /// Shape `text` and lay its runs out as one galley, in visual order.
    fn shaped_line(&self, ctx: &Context, font: &FontId, text: &str, direction: Direction, color: Color32) -> Option<Line> {
        let shaped = self.shape(ctx, font, text, direction)?;
        if shaped.is_empty() {
            return None;
        }
        // The runs, their slices, their widths and whether epaint would shape each the same way.
        let mut runs: Vec<(f32, String, f32, bool)> = Vec::with_capacity(shaped.runs.len());
        let mut x = 0.0;
        for run in &shaped.runs {
            let slice = text.get(run.range.start as usize..run.range.end as usize)?;
            runs.push((x, slice.to_owned(), run.width(), epaint_direction_matches(slice, run.direction())));
            x += run.width();
        }
        // Every run is laid out at the cell font's row height, so the runs of one line share a box
        // whatever face their characters resolved to.
        let (asc, _desc) = font_metrics(ctx, font);
        let line_height = cell_line_height(ctx, font);
        let mut laid_out: Vec<(f32, std::sync::Arc<Galley>)> = Vec::with_capacity(runs.len());
        for (x, slice, engine_width, same_direction) in runs {
            if !same_direction {
                self.lock().warn("direction", &format!("epaint would shape {:?} in another direction; drawing it unshaped", clip(&slice)));
                return None;
            }
            let galley = ctx.fonts_mut(|f| f.layout_job(cell_job(&slice, font, color, line_height)));
            if (galley.size().x - engine_width).abs() > MAX_RUN_WIDTH_DRIFT {
                self.lock().warn(
                    "width",
                    &format!(
                        "the renderer measures {:?} at {} pt but the engine at {engine_width} pt; drawing it unshaped",
                        clip(&slice),
                        galley.size().x
                    ),
                );
                return None;
            }
            laid_out.push((x, galley));
        }
        let base = ctx.fonts_mut(|f| f.layout_job(cell_job(text, font, color, line_height)));
        let galley = combine(base, &laid_out, shaped.width, asc, line_height).or_else(|| {
            self.lock().warn("combine", "the shaped runs cannot be folded into one galley; drawing the text unshaped");
            None
        })?;
        Some(Line { width: shaped.width, size: font.size, galley, shaped: Some(shaped) })
    }

    /// Shape one line for the subpixel rasterizer: the face every character resolves to, and the
    /// glyphs in visual order with their pen positions.
    ///
    /// `None` when the line cannot be drawn this way -- no family bound, no single chain face
    /// covering every character (a mixed-script cell), a string over [`MAX_LCD_BYTES`], or a face
    /// the engine refuses. The caller keeps the grayscale path for it.
    pub fn glyph_line(&self, ctx: &Context, font: &FontId, text: &str, direction: Direction) -> Option<std::sync::Arc<GlyphLine>> {
        if text.is_empty() || text.len() > MAX_LCD_BYTES {
            return None;
        }
        let key = GlyphLineKey { family: font.family.clone(), size_bits: font.size.to_bits(), direction, text: text.into() };
        if let Some(hit) = self.lock().glyph_lines.get(&key) {
            return hit.clone();
        }
        let built = self.build_glyph_line(ctx, font, text, direction);
        let mut inner = self.lock();
        inner.remember_glyph_line(key, built.clone());
        built
    }

    /// The face a line would be drawn with, without shaping it.
    ///
    /// The subpixel rasterizer takes the glyph positions from epaint's own galley for a line that
    /// needs no shaping (printable ASCII: epaint already laid it out, and it is cached), so the
    /// only thing missing is which face to rasterize glyph ids from. Returns the face's identity,
    /// its bytes and its index in the file.
    pub fn line_face(&self, ctx: &Context, font: &FontId, text: &str) -> Option<(u64, std::sync::Arc<[u8]>, u32)> {
        let chain = self.chain(ctx, font)?;
        let pick = pick_face(&chain, text)?;
        let source = chain.get(pick)?;
        Some((face_identity(source), source.bytes.clone(), source.index))
    }

    /// The one shape a line needs for [`crate::lcd`]: which face, and where every glyph goes.
    fn build_glyph_line(&self, ctx: &Context, font: &FontId, text: &str, direction: Direction) -> Option<std::sync::Arc<GlyphLine>> {
        let chain = self.chain(ctx, font)?;
        let pick = pick_face(&chain, text)?;
        let source = chain.get(pick)?;
        let identity = face_identity(source);
        let bytes = source.bytes.clone();
        let index = source.index;
        let mut inner = self.lock();
        let face = inner.register(font, &chain, pick)?;
        let shaped = inner.engine.shape(text, direction, face, FontSize::em(font.size.max(0.0))).ok()?;
        drop(inner);
        if shaped.is_empty() {
            return None;
        }
        let mut glyphs = Vec::with_capacity(shaped.glyph_count());
        for glyph in shaped.glyphs() {
            glyphs.push(PenGlyph { id: glyph.id, advance: glyph.advance, x: glyph.x_offset, y: glyph.y_offset });
        }
        Some(std::sync::Arc::new(GlyphLine { face: identity, bytes, index, glyphs, width: shaped.width }))
    }

    /// The caret geometry of `line` (the shaped one: a plain line needs none).
    pub fn caret_map(&self, text: &str, line: &Line) -> Option<CaretMap> {
        let shaped = line.shaped.clone()?;
        Some(CaretMap::new(text, &shaped))
    }

    /// What the cache holds right now, for tests and for the control channel.
    pub fn cache_stats(&self) -> cella_engine::core::text::CacheStats {
        self.lock().engine.cache_stats()
    }
}

impl Inner {
    /// Remember one line's glyph layout, evicting the oldest half when the cache is full.
    fn remember_glyph_line(&mut self, key: GlyphLineKey, line: Option<std::sync::Arc<GlyphLine>>) {
        if self.glyph_lines.len() >= MAX_GLYPH_LINES {
            let keep = MAX_GLYPH_LINES / 2;
            while self.glyph_lines.len() > keep {
                let Some(old) = self.glyph_order.pop_front() else { break };
                self.glyph_lines.remove(&old);
            }
        }
        if !self.glyph_lines.contains_key(&key) {
            self.glyph_order.push_back(key.clone());
        }
        self.glyph_lines.insert(key, line);
    }

    /// The engine's handle for `chain[pick]`, registered on first use.
    fn register(&mut self, font: &FontId, chain: &[ChainFace], pick: usize) -> Option<FaceId> {
        let key = font.family.to_string();
        let source = chain.get(pick)?;
        if let Some(done) = self.roles.get(&key).and_then(|r| r.registered.get(pick).copied().flatten()) {
            return done;
        }
        let registered = match self.engine.add_face_at(source.bytes.clone(), source.index) {
            Ok(face) => Some(face),
            Err(err) => {
                let message = format!("cannot register the font file for {:?} ({}): {err}", source.key, font.family);
                self.warn("face", &message);
                None
            }
        };
        if let Some(role) = self.roles.get_mut(&key) {
            while role.registered.len() < chain.len() {
                role.registered.push(None);
            }
            if let Some(slot) = role.registered.get_mut(pick) {
                *slot = Some(registered);
            }
        }
        registered
    }
}

/// Whether epaint, laying `slice` out on its own, would shape it in the run's `direction`.
///
/// epaint derives a run's direction from its first strong character and takes left-to-right when
/// there is none (HarfBuzz segment guessing). The bidi rules guarantee that a run at an even level
/// holds no right-to-left strong character and one at an odd level holds no left-to-right one, so
/// the guess only differs for a run of nothing but neutrals at an odd level — which epaint would
/// draw left to right. Answering `false` there falls back to the unshaped galley instead of drawing
/// that run mirrored.
fn epaint_direction_matches(slice: &str, direction: Direction) -> bool {
    !(direction.is_rtl() && first_strong_is_neutral(slice))
}

/// Identity of one chain face: its key, the `Arc` its bytes came from, and the face index. The
/// rasterizer keys glyph coverages by it, so a font rebuild re-rasterizes.
fn face_identity(face: &ChainFace) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    face.key.hash(&mut hasher);
    face.source.hash(&mut hasher);
    face.index.hash(&mut hasher);
    hasher.finish()
}

/// Hash of a chain's identity: the same font files in the same order hash the same.
fn chain_signature(data: &[(String, std::sync::Arc<FontData>)]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for (key, fd) in data {
        key.hash(&mut hasher);
        (std::sync::Arc::as_ptr(fd) as usize).hash(&mut hasher);
        fd.index.hash(&mut hasher);
    }
    hasher.finish()
}

/// The chain face that covers every character of `text`, the earliest on a tie; `None` when no
/// face covers them all (the renderer would substitute glyphs the engine cannot position).
///
/// The probe is bounded ([`MAX_COVERAGE_PROBE`] characters spread over the string), so a hostile
/// 32 767-character cell costs a few dozen `cmap` lookups and not a scan of the whole string.
fn pick_face(chain: &[ChainFace], text: &str) -> Option<usize> {
    // Printable ASCII (and tabs): one bitset test per face, and no font has to be parsed. This is
    // the case the paint path asks for on almost every cell.
    if let Some(mask) = ascii_mask(text) {
        return chain.iter().position(|face| face.ascii & mask == mask);
    }
    let total = text.chars().count();
    let probe: Vec<char> = if total <= MAX_COVERAGE_PROBE {
        text.chars().collect()
    } else {
        let step = total / MAX_COVERAGE_PROBE;
        text.chars().step_by(step.max(1)).take(MAX_COVERAGE_PROBE).collect()
    };
    let mut best: Option<(usize, usize)> = None;
    for (i, face) in chain.iter().enumerate() {
        let covered = coverage(face, &probe);
        if best.is_none_or(|(_, c)| covered > c) {
            best = Some((i, covered));
        }
        if covered == probe.len() {
            return Some(i);
        }
    }
    None
}

/// The text split into stretches by the chain face that covers each character: the earliest face
/// with a glyph, with spaces and punctuation staying in the stretch they follow. Empty when a
/// character has no face at all (the line keeps the unshaped galley, as before).
fn face_segments(chain: &[ChainFace], text: &str) -> Vec<(usize, usize, usize)> {
    use skrifa::MetadataProvider as _;
    let maps: Vec<Option<skrifa::charmap::Charmap<'_>>> =
        chain.iter().map(|face| skrifa::FontRef::from_index(&face.bytes, face.index).ok().map(|font| font.charmap())).collect();
    let mut segments: Vec<(usize, usize, usize)> = Vec::new();
    let mut start = 0usize;
    let mut current: Option<usize> = None;
    for (i, c) in text.char_indices() {
        let Some(k) = maps.iter().position(|m| m.as_ref().is_some_and(|cm| cm.map(c).is_some())) else { return Vec::new() };
        match current {
            None => current = Some(k),
            Some(prev) if prev != k => {
                segments.push((start, i, prev));
                start = i;
                current = Some(k);
            }
            Some(_) => {}
        }
    }
    if let Some(k) = current {
        segments.push((start, text.len(), k));
    }
    segments
}

/// The printable-ASCII bits a line of text needs, or `None` when it holds anything else.
fn ascii_mask(text: &str) -> Option<u128> {
    let mut mask = 0u128;
    for b in text.bytes() {
        if b == b'\t' {
            continue;
        }
        if !(0x20..=0x7E).contains(&b) {
            return None;
        }
        mask |= 1u128 << (b - 0x20);
    }
    Some(mask)
}

/// Which printable ASCII characters a face maps, as a bitset (see `ChainFace::ascii`).
fn ascii_coverage(bytes: &[u8], index: u32) -> u128 {
    use skrifa::MetadataProvider;
    let Ok(font) = skrifa::FontRef::from_index(bytes, index) else { return 0 };
    let charmap = font.charmap();
    let mut bits = 0u128;
    for b in 0x20u8..=0x7E {
        if charmap.map(char::from(b)).is_some() {
            bits |= 1u128 << (b - 0x20);
        }
    }
    bits
}

/// How many of `probe` the face maps to a real glyph. A file that does not parse covers nothing.
fn coverage(face: &ChainFace, probe: &[char]) -> usize {
    use skrifa::MetadataProvider;
    let Ok(font) = skrifa::FontRef::from_index(&face.bytes, face.index) else { return 0 };
    let charmap = font.charmap();
    probe.iter().filter(|c| charmap.map(**c).is_some()).count()
}

/// Fold per-run galleys into one galley, in the order given, with the engine's total width.
///
/// The runs were laid out as single-direction slices, so their rows are already in visual order
/// left to right; translating each one's glyphs and mesh by the run's x gives the whole line.
fn combine(
    base: std::sync::Arc<Galley>,
    runs: &[(f32, std::sync::Arc<Galley>)],
    width: f32,
    baseline: f32,
    height: f32,
) -> Option<std::sync::Arc<Galley>> {
    let mut galley = (*base).clone();
    if galley.rows.len() != 1 {
        return None;
    }
    let first = galley.rows.first()?;
    let mut row = (*first.row).clone();
    if row.glyphs.is_empty() {
        return None;
    }
    row.glyphs.clear();
    let mut mesh = egui::Mesh::default();
    let mut bounds = egui::Rect::NOTHING;
    let mut glyph_vertices = 0usize;
    for (dx, run) in runs {
        let Some(run_row) = run.rows.first() else { continue };
        // Each run sits on the cell font's baseline, not on whatever baseline its own row got: the
        // fallback face of a CJK run has a taller box, and without this its glyphs would ride a
        // couple of points higher than the Latin ones beside them.
        let run_baseline = run_row.pos.y + run_row.glyphs.first().map_or(0.0, |g| g.pos.y);
        let dy = baseline - run_baseline;
        let vert_base = mesh.vertices.len() as u32;
        for v in &run_row.visuals.mesh.vertices {
            mesh.vertices.push(egui::epaint::Vertex { pos: v.pos + egui::vec2(*dx, dy), uv: v.uv, color: v.color });
        }
        glyph_vertices += run_row.visuals.mesh.vertices.len();
        for i in &run_row.visuals.mesh.indices {
            mesh.indices.push(i + vert_base);
        }
        for glyph in &run_row.glyphs {
            let mut shifted = *glyph;
            shifted.pos.x += dx;
            shifted.pos.y += dy;
            shifted.first_vertex += vert_base;
            row.glyphs.push(shifted);
        }
        bounds = bounds.union(run_row.visuals.mesh_bounds.translate(egui::vec2(*dx, dy)));
    }
    let vertices = mesh.vertices.len();
    let indices = mesh.indices.len();
    row.size = egui::vec2(width.max(0.0), height);
    row.visuals = egui::epaint::text::RowVisuals { mesh, mesh_bounds: bounds, glyph_index_start: 0, glyph_vertex_range: 0..glyph_vertices };
    let pos = first.pos;
    galley.rows = vec![egui::epaint::text::PlacedRow { pos, row: std::sync::Arc::new(row), ends_with_newline: false }];
    galley.rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width.max(0.0), height));
    galley.mesh_bounds = bounds;
    galley.num_vertices = vertices;
    galley.num_indices = indices;
    galley.elided = false;
    Some(std::sync::Arc::new(galley))
}

/// A short, printable version of `text` for a log message.
fn clip(text: &str) -> String {
    text.chars().take(24).collect()
}

// ---------------------------------------------------------------------------- caret mapping

/// Where the caret sits in a shaped line, and what a click at an x selects.
///
/// The editor's buffer stays logical: `caret` is a character index into the text. In a shaped line
/// the glyphs are in *visual* order, so character index and x do not agree any more — that is what
/// this map is for. A caret only sits at a cluster edge (a ligature or a base with its mark is one
/// cluster), which is also where a click lands: on the cluster's first byte.
#[derive(Clone, Debug, Default)]
pub struct CaretMap {
    /// Caret positions in visual order: `(character index, x)`, x rising.
    positions: Vec<(usize, f32)>,
    /// The drawn span of every cluster, in visual order: `(first character, one past the last,
    /// x0, x1)`. A selection in mixed-direction text is a set of visual islands built from these.
    spans: Vec<(usize, usize, f32, f32)>,
    /// The text's character count, so the caret can reach the end.
    chars: usize,
    width: f32,
}

impl CaretMap {
    /// Build the map from one shaping: every cluster edge in visual order.
    pub fn new(text: &str, shaped: &ShapedText) -> Self {
        let mut positions: Vec<(usize, f32)> = Vec::new();
        let mut spans: Vec<(usize, usize, f32, f32)> = Vec::new();
        let mut pen = 0.0f32;
        for run in &shaped.runs {
            let rtl = run.direction().is_rtl();
            // A cluster's glyphs are consecutive and share its byte range (a mark, a ligature).
            let mut cluster: Option<(u32, u32, f32, f32)> = None;
            for glyph in &run.glyphs {
                let end = pen + glyph.advance.max(0.0);
                let same = cluster.is_some_and(|(start, _, _, _)| start == glyph.cluster_start);
                if !same {
                    if let Some((start, stop, x0, x1)) = cluster {
                        push_cluster(&mut positions, &mut spans, text, start, stop, x0, x1, rtl);
                    }
                    cluster = Some((glyph.cluster_start, glyph.cluster_end, pen, end));
                } else if let Some((_, stop, x0, x1)) = cluster.as_mut() {
                    *stop = (*stop).max(glyph.cluster_end);
                    *x0 = x0.min(pen);
                    *x1 = x1.max(end);
                }
                pen = end;
            }
            if let Some((start, stop, x0, x1)) = cluster {
                push_cluster(&mut positions, &mut spans, text, start, stop, x0, x1, rtl);
            }
        }
        positions.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
        // One x per character index: at a directional boundary the same logical position has two
        // visual places (the end of the run on the left and the start of the run on the right);
        // the caret takes the right-hand one, so moving rightwards into a run lands at the end of
        // the run's visual span rather than at its far edge.
        let mut rightmost: HashMap<usize, f32> = HashMap::new();
        for (index, x) in positions {
            let slot = rightmost.entry(index).or_insert(x);
            if x > *slot {
                *slot = x;
            }
        }
        let mut positions: Vec<(usize, f32)> = rightmost.into_iter().collect();
        positions.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
        Self { positions, spans, chars: text.chars().count(), width: shaped.width.max(0.0) }
    }

    /// Every caret position in visual order: `(character index, x)` with x rising.
    pub fn visual_positions(&self) -> &[(usize, f32)] {
        &self.positions
    }

    /// The visual spans the selected characters `[lo, hi)` cover, in visual order: the cluster
    /// rectangles a selection highlight is painted into. Empty for an empty selection.
    pub fn selection_spans(&self, lo: usize, hi: usize) -> Vec<(f32, f32)> {
        if lo >= hi {
            return Vec::new();
        }
        self.spans.iter().filter(|(a, b, _, _)| *a < hi && lo < *b).map(|(_, _, x0, x1)| (*x0, *x1)).collect()
    }

    /// The x of the caret at character index `index` (clamped to the text).
    pub fn caret_x(&self, index: usize) -> f32 {
        let index = index.min(self.chars);
        match self.positions.iter().find(|(i, _)| *i == index) {
            Some((_, x)) => *x,
            None => self.nearest(index).1,
        }
    }

    /// The character index the caret moves to one step left or right of `index` through the *visual*
    /// clusters: `→` in Arabic moves towards what reads next, not towards the next stored byte.
    ///
    /// A caret only stops at cluster edges, so a step never lands inside a ligature or between a
    /// base and its mark; at a directional boundary it takes the right-hand side of the boundary
    /// (see [`CaretMap::new`]), which is where a reader moving rightwards arrives.
    pub fn step(&self, index: usize, forward: bool) -> usize {
        let index = index.min(self.chars);
        if self.positions.is_empty() {
            return index;
        }
        let Some(at) = self.positions.iter().position(|(i, _)| *i == index) else {
            // Not on a cluster edge (a caret inside a cluster): step from the nearest one.
            let (i, _) = self.nearest(index);
            return self.step(i, forward);
        };
        let next = if forward { self.positions.get(at + 1) } else { at.checked_sub(1).and_then(|p| self.positions.get(p)) };
        next.map_or(index, |(i, _)| *i)
    }

    /// The character index a click at visual x lands on: the first byte of the cluster under it.
    pub fn index_at_x(&self, x: f32) -> usize {
        let Some((index, _)) = self.positions.iter().min_by(|a, b| (a.1 - x).abs().total_cmp(&(b.1 - x).abs())) else {
            return 0;
        };
        *index
    }

    /// The line's width in points.
    pub fn width(&self) -> f32 {
        self.width
    }

    /// The caret position nearest character index `index` by visual order (for a caret that is
    /// inside a cluster: between a base and its mark).
    fn nearest(&self, index: usize) -> (usize, f32) {
        self.positions
            .iter()
            .min_by(|a, b| a.0.abs_diff(index).cmp(&b.0.abs_diff(index)).then(a.1.total_cmp(&b.1)))
            .map_or((0, 0.0), |(i, x)| (*i, *x))
    }
}

/// Add one cluster's caret edges and its drawn span. The edges go in *visual* order: the left
/// edge first, then the right one. A left-to-right cluster starts at its left edge; a
/// right-to-left one starts at its right edge.
#[allow(clippy::too_many_arguments)]
fn push_cluster(
    out: &mut Vec<(usize, f32)>,
    spans: &mut Vec<(usize, usize, f32, f32)>,
    text: &str,
    start_byte: u32,
    end_byte: u32,
    x0: f32,
    x1: f32,
    rtl: bool,
) {
    let start = text.get(..start_byte as usize).map_or(0, |s| s.chars().count());
    let end = text.get(..end_byte as usize).map_or(start, |s| s.chars().count()).max(start);
    spans.push((start, end, x0, x1));
    if rtl {
        out.push((end, x0));
        out.push((start, x1));
    } else {
        out.push((start, x0));
        out.push((end, x1));
    }
}

/// The glyphs a galley holds as `(char, x, real)`, where `real` is true for a drawn glyph (a
/// zero-width continuation glyph for the rest of a ligature's characters is not drawn).
#[cfg(test)]
fn galley_glyphs(galley: &Galley) -> Vec<(char, f32, bool)> {
    galley.rows.iter().flat_map(|r| r.glyphs.iter().map(|g| (g.chr, g.pos.x, !g.uv_rect.is_nothing()))).collect()
}

/// Font definitions with one extra family bound to `bytes`, for tests that must not depend on an
/// installed face.
#[cfg(test)]
pub(crate) fn test_context(family: &str, bytes: &[u8], index: u32) -> Context {
    let ctx = Context::default();
    let mut defs = egui::FontDefinitions::default();
    let mut fd = FontData::from_owned(bytes.to_vec());
    fd.index = index;
    defs.font_data.insert(family.to_owned(), std::sync::Arc::new(fd));
    let fam = egui::FontFamily::Name(family.into());
    defs.families.insert(fam, vec![family.to_owned()]);
    ctx.set_fonts(defs);
    let mut out = ctx.run_ui(Default::default(), |_ui| {});
    out.textures_delta.clear();
    ctx
}

#[cfg(test)]
mod tests;
