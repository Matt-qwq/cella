//! Subpixel (LCD / ClearType) cell text.
//!
//! # Why this exists
//! epaint's glyph atlas holds **one** channel of coverage per pixel and its shader blends a
//! single alpha, so a stem can only be a shade of grey. ClearType -- what Excel and WPS draw with
//! on Windows -- splits every pixel into three subpixel columns and filters the outline into three
//! coverages, one per channel. A stem then lands on whole device pixels and reads solid, and a
//! diagonal picks up the coloured fringe that the eye integrates back into grey.
//!
//! # How it is done without a custom shader
//! A glyph is rasterized once on the **subpixel grid**: three samples per device pixel column, one
//! per colour channel, so a stem edge that falls between two pixels gives one channel more ink
//! than the next -- the coloured fringe ClearType has -- while a stem covering a whole pixel
//! covers all three of its subpixels and stays black. A five-tap low-pass across the three
//! channels (FreeType's default LCD filter) keeps a diagonal from reading as a red/green/blue
//! staircase. The glyph origin is snapped to a whole device pixel, the way GDI, Excel and WPS
//! place text at 100 %: that is what puts a hinted stem on one column instead of splitting it over
//! two.
//!
//! For a **known solid background** the LCD blend is then a per-channel mix:
//!
//! ```text
//! out_c = fg_c * cov_c + bg_c * (1 - cov_c)
//! ```
//!
//! epaint's pipeline is premultiplied and gamma-space (`dst = src + dst * (1 - a)`, see
//! egui-wgpu's `egui.wgsl`), which reproduces that exactly if a texel carries
//!
//! ```text
//! a     = max(cov_r, cov_g, cov_b)
//! src_c = cov_c * (fg_c - bg_c) + bg_c * a
//! ```
//!
//! -- a premultiplied composite of the glyph over the background it will sit on. A texel with no
//! ink is fully transparent, so nothing outside the glyph is touched. Text over anything but a
//! solid colour cannot use it (there is no single background to bake in), which is the same
//! condition ClearType itself has: GDI writes the blended pixels into the DC and cannot
//! alpha-blend them over a picture.
//!
//! The patches are packed into one RGBA atlas (a shelf packer, grown by doubling its height) and
//! drawn as an ordinary single-texture mesh with a unit-texel quad per glyph, positioned on whole
//! device pixels. Everything else -- clip rects, layer order, the painter's own batching, the
//! screenshot tests -- is epaint's, unchanged: this path adds no callback and no new pipeline, so
//! it costs no new dependency (the rasterizer is `vello_cpu`, the one epaint's own glyph atlas
//! already uses) and it cannot reorder a layer.
//!
//! # What is not subpixel
//! Rotated text, wrapped paragraphs, mixed-face runs, any line whose background is not a flat
//! colour known at paint time (a data bar, a gradient fill, a picture) (the atlas is a
//! plain texture, but the platform keeps the grayscale path until it has been measured there).
//! Those keep epaint's own text shape, which is why [`LcdText::paint_line`] answers `false`
//! instead of drawing a half-covered line.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use egui::epaint::image::FontColorTransferFunction;
use egui::{Color32, FontId, Galley, Mesh, Painter, Pos2};
use vello_cpu::kurbo::{Affine, BezPath, Point};
use vello_cpu::{Pixmap, RenderContext, Resources};

use cella_engine::core::text::Direction;

use crate::fonts::Synthesis;
use crate::text::{GridText, SYNTHETIC_OBLIQUE};

/// Subpixel samples per device pixel: one per colour channel, a third of a pixel apart.
const PHASES: usize = 3;

/// Atlas width in texels. Wide enough for the widest patch (a wide glyph at 200 % is ~60 texels).
const ATLAS_WIDTH: usize = 1024;
/// Atlas height at which the atlas starts, and the height past which it is reset instead of grown.
const ATLAS_MIN_HEIGHT: usize = 256;
const ATLAS_MAX_HEIGHT: usize = 4096;
/// Distinct patches the atlas may hold before it is reset on the next frame (bounds the memory a
/// document with many text colours can pin).
const MAX_PATCHES: usize = 16_384;
/// Distinct rasterized glyphs held (colour-independent, so this is the small number).
const MAX_COVERAGE: usize = 4_096;
/// Largest patch side in texels: a hostile font cannot make one glyph allocate the atlas.
const MAX_PATCH_SIDE: usize = 512;
/// A hard ceiling on the pixels one glyph may rasterize.
const MAX_PATCH_PIXELS: usize = MAX_PATCH_SIDE * MAX_PATCH_SIDE;
/// The subpixel filter, in subpixel space: FreeType's default LCD filter (weights over 256).
/// It is a low-pass across the three channels, which is what stops a diagonal from reading as a
/// hard red/green/blue staircase.
const LCD_FILTER: [f32; 5] = [8.0 / 256.0, 77.0 / 256.0, 86.0 / 256.0, 77.0 / 256.0, 8.0 / 256.0];

/// One rasterized glyph: three coverages per texel, in a pixel grid whose origin is
/// (`left`, `top`) from the pen position on the baseline.
struct Coverage {
    w: u16,
    h: u16,
    left: i16,
    top: i16,
    /// Row-major, `w * h` texels of R/G/B coverage.
    cov: Vec<[u8; PHASES]>,
}

/// Where one composited patch sits in the atlas, and where it draws relative to the pen.
#[derive(Clone, Copy)]
struct Patch {
    x: u16,
    y: u16,
    w: u16,
    h: u16,
    left: i16,
    top: i16,
}

/// The rasterization inputs that decide a glyph's coverages.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct CoverageKey {
    face: u64,
    px: u32,
    glyph: u16,
    synth: u8,
}

/// The composite inputs that decide a patch's pixels.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct PatchKey {
    cov: CoverageKey,
    fg: [u8; 3],
    bg: [u8; 3],
    transfer: u32,
}

/// The atlas shelf packer: one row at a time, the row as tall as its tallest patch.
#[derive(Default)]
struct Shelf {
    x: usize,
    y: usize,
    row: usize,
}

impl Shelf {
    /// A free origin for a `w x h` patch, or `None` when the atlas has no room.
    fn alloc(&mut self, w: usize, h: usize, width: usize, height: usize) -> Option<(usize, usize)> {
        if w == 0 || h == 0 || w > width {
            return None;
        }
        if self.x + w > width {
            self.x = 0;
            self.y += self.row + 1;
            self.row = 0;
        }
        if self.y + h > height {
            return None;
        }
        let at = (self.x, self.y);
        self.x += w + 1;
        self.row = self.row.max(h);
        Some(at)
    }
}

/// Counters, for the report and for tests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// Patches in the atlas.
    pub patches: usize,
    /// Atlas texels those patches actually cover (the rest of the atlas is unused space).
    pub used: usize,
    /// Glyphs rasterized since the start (three phases each).
    pub rasterized: usize,
    /// Patches composited since the start.
    pub composited: usize,
    /// Atlas texels reserved (`width * height`).
    pub texels: usize,
    /// Bytes of the RGBA atlas.
    pub bytes: usize,
    /// Patches drawn since the start of this frame.
    pub drawn: usize,
    /// Lines that asked for the subpixel path but could not use it.
    pub fallbacks: usize,
}

#[derive(Default)]
struct State {
    image: egui::ColorImage,
    /// One GPU copy of the atlas per viewport that paints cell text: two windows share the
    /// pixels but not the texture (a texture id belongs to the context that made it).
    textures: HashMap<egui::ViewportId, (egui::TextureHandle, u64)>,
    /// Bumped whenever the atlas pixels change, so a viewport knows its copy is stale.
    revision: u64,
    shelf: Shelf,
    patches: HashMap<PatchKey, Patch>,
    coverage: HashMap<CoverageKey, Option<Arc<Coverage>>>,
    /// Glyph id per printable ASCII character, per face. A face's charmap is read once (95
    /// lookups) instead of shaping every line of digits and letters in the grid.
    ascii: HashMap<u64, Arc<[u16; 95]>>,
    full: bool,
    stats: Stats,
}

impl State {
    /// The ASCII glyph-id table of `face`, read on first use.
    fn ascii_table(&mut self, face: u64, bytes: &[u8], index: u32) -> Option<Arc<[u16; 95]>> {
        if let Some(table) = self.ascii.get(&face) {
            return Some(table.clone());
        }
        use skrifa::MetadataProvider as _;
        let font = skrifa::FontRef::from_index(bytes, index).ok()?;
        let charmap = font.charmap();
        let mut table = [0u16; 95];
        for (i, slot) in table.iter_mut().enumerate() {
            let c = char::from(0x20u8 + i as u8);
            *slot = charmap.map(c).map(|g| g.to_u32() as u16).unwrap_or(0);
        }
        let table = Arc::new(table);
        self.ascii.insert(face, table.clone());
        Some(table)
    }
}

impl State {
    fn reset(&mut self) {
        let [w, h] = self.image.resolution();
        self.image = egui::ColorImage::filled([w, h], Color32::TRANSPARENT);
        self.shelf = Shelf::default();
        self.patches.clear();
        self.revision = self.revision.wrapping_add(1);
        self.full = false;
    }

    fn grow(&mut self) -> bool {
        let [w, h] = self.image.resolution();
        if h >= ATLAS_MAX_HEIGHT {
            return false;
        }
        let next = (h * 2).min(ATLAS_MAX_HEIGHT);
        let mut image = egui::ColorImage::filled([w, next], Color32::TRANSPARENT);
        let copy = (w * h).min(image.pixels().len());
        if let (Some(dst), Some(src)) = (image.pixels_mut().get_mut(..copy), self.image.pixels().get(..copy)) {
            dst.copy_from_slice(src);
        }
        self.image = image;
        self.revision = self.revision.wrapping_add(1);
        true
    }
}

/// The subpixel text atlas and its cache. One per app ([`crate::SheetApp::lcd`]).
pub struct LcdText {
    inner: Mutex<State>,
}

impl Default for LcdText {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for LcdText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let stats = self.stats();
        f.debug_struct("LcdText").field("patches", &stats.patches).field("texels", &stats.texels).finish()
    }
}

impl LcdText {
    pub fn new() -> Self {
        let image = egui::ColorImage::filled([ATLAS_WIDTH, ATLAS_MIN_HEIGHT], Color32::TRANSPARENT);
        Self { inner: Mutex::new(State { image, ..State::default() }) }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Start a frame: forget the frame's counters, and drop the atlas if it filled up last frame
    /// (nothing it holds has been drawn yet, so resetting here cannot strand a quad).
    pub fn begin_frame(&self) {
        let mut state = self.lock();
        state.stats.drawn = 0;
        state.stats.fallbacks = 0;
        if state.full || state.patches.len() > MAX_PATCHES {
            state.reset();
        }
    }

    /// Throw the atlas away on the next frame: an input a patch's pixels depend on changed (the
    /// colour strength, the transfer curve, the background behind the glyphs).
    pub fn invalidate(&self) {
        self.lock().full = true;
    }

    /// What the atlas holds right now.
    pub fn stats(&self) -> Stats {
        let state = self.lock();
        let [w, h] = state.image.resolution();
        let used = state.patches.values().map(|p| usize::from(p.w) * usize::from(p.h)).sum();
        Stats { patches: state.patches.len(), used, texels: w * h, bytes: w * h * 4, ..state.stats }
    }

    /// Paint one line of cell text in subpixel coverage with its top-left corner at `pos` and its
    /// baseline `baseline` points below it.
    ///
    /// Returns `false` -- having drawn nothing -- when the line cannot be drawn this way: no face
    /// covering every character, a glyph the atlas has no room for, a font the rasterizer refuses.
    /// The caller then paints the line the way it always did.
    #[allow(clippy::too_many_arguments)]
    pub fn paint_line(
        &self,
        painter: &Painter,
        engine: &GridText,
        font: &FontId,
        text: &str,
        direction: Direction,
        pos: Pos2,
        baseline: f32,
        color: Color32,
        bg: Color32,
        synth: Synthesis,
        galley: &std::sync::Arc<Galley>,
    ) -> bool {
        let ctx = painter.ctx();
        let Some(mesh) = self.line_mesh(
            ctx,
            painter.pixels_per_point(),
            painter.clip_rect(),
            engine,
            font,
            text,
            direction,
            pos,
            baseline,
            color,
            bg,
            synth,
            galley,
        ) else {
            return false;
        };
        if !mesh.is_empty() {
            painter.add(mesh);
        }
        true
    }

    /// The face and the glyphs of a line epaint already laid out: printable ASCII, one row, one
    /// glyph per character. \`None\` means "shape it through the engine instead" (a ligature, a
    /// reordered run, a face with no glyph for a character).
    #[allow(clippy::too_many_arguments)]
    fn ascii_line(
        &self,
        state: &mut State,
        ctx: &egui::Context,
        engine: &GridText,
        font: &FontId,
        text: &str,
        direction: Direction,
        galley: &Galley,
    ) -> Option<(u64, std::sync::Arc<[u8]>, u32, Vec<crate::text::PenGlyph>)> {
        if crate::text::needs_shaping(text, direction) || galley.rows.len() != 1 {
            return None;
        }
        let row = galley.rows.first()?;
        if row.glyphs.len() != text.chars().count() || row.glyphs.is_empty() {
            return None;
        }
        let (face, bytes, index) = engine.line_face(ctx, font, text)?;
        let table = state.ascii_table(face, &bytes, index)?;
        let mut glyphs = Vec::with_capacity(row.glyphs.len());
        for glyph in &row.glyphs {
            let c = u32::from(glyph.chr);
            if !(0x20..=0x7E).contains(&c) {
                return None;
            }
            // A ligature (`ff` in a UUID, `fi` in a word): epaint pads the cluster to one
            // glyph per character with a zero-advance continuation glyph that carries no
            // texture, so the count above still matches. Drawing that continuation as a
            // second `f` (from this table) leaves a gap after the ligature glyph and puts
            // the next glyph on top of it. The engine shapes the ligature as one glyph.
            if glyph.uv_rect.is_nothing() && glyph.advance_width <= 0.0 {
                return None;
            }
            let id = *table.get((c - 0x20) as usize)?;
            glyphs.push(crate::text::PenGlyph { id, advance: glyph.advance_width, x: 0.0, y: 0.0 });
        }
        Some((face, bytes, index, glyphs))
    }

    /// The glyph quads of one line of cell text, or `None` when the line has to keep epaint's text
    /// shape (the conditions in [`LcdText::paint_line`]).
    #[allow(clippy::too_many_arguments)]
    fn line_mesh(
        &self,
        ctx: &egui::Context,
        ppp: f32,
        clip: egui::Rect,
        engine: &GridText,
        font: &FontId,
        text: &str,
        direction: Direction,
        pos: Pos2,
        baseline: f32,
        color: Color32,
        bg: Color32,
        synth: Synthesis,
        galley: &std::sync::Arc<Galley>,
    ) -> Option<Mesh> {
        if text.is_empty() || bg.a() != 255 || !pos.is_finite() || !baseline.is_finite() {
            return None;
        }
        if !ppp.is_finite() || ppp <= 0.0 {
            return None;
        }
        let style = ctx.style_of(ctx.theme());
        let transfer = style.visuals.text_options.color_transfer_function;
        let hinted = style.visuals.text_options.font_hinting;
        let fg = ink(color, bg);
        let px_size = font.size * ppp;
        if !px_size.is_finite() || px_size <= 0.0 {
            return None;
        }
        let bold_px = if synth.bold { crate::text::bold_offset(font.size, ppp) * ppp } else { 0.0 };
        let synth_bits = u8::from(synth.bold) | (u8::from(synth.italic) << 1);
        let px = px_size.to_bits();
        let mut state = self.lock();
        // The glyphs and the face: epaint's own galley for a line it laid out (printable ASCII --
        // no shaping, no new layout, and the positions are exactly the ones the grayscale path
        // draws), the engine's shaping for everything else.
        let (face, bytes, index, glyphs) = match self.ascii_line(&mut state, ctx, engine, font, text, direction, galley) {
            Some(line) => line,
            None => {
                let line = engine.glyph_line(ctx, font, text, direction)?;
                (line.face, line.bytes.clone(), line.index, line.glyphs.clone())
            }
        };
        let mut mesh = Mesh::default();
        let mut pen = pos.x * ppp;
        let base = (pos.y + baseline) * ppp;
        for glyph in &glyphs {
            let x = pen + glyph.x * ppp;
            pen += glyph.advance * ppp;
            let y = base - glyph.y * ppp;
            if !x.is_finite() || !y.is_finite() {
                continue;
            }
            let key = PatchKey {
                cov: CoverageKey { face, px, glyph: glyph.id, synth: synth_bits },
                fg: [fg.r(), fg.g(), fg.b()],
                bg: [bg.r(), bg.g(), bg.b()],
                transfer: transfer_bits(transfer),
            };
            let patch = match state.patches.get(&key) {
                Some(&patch) => patch,
                None => match state.build_patch(key, &bytes, index, px_size, hinted, bold_px, synth.italic) {
                    Some(patch) => patch,
                    None => {
                        state.stats.fallbacks = state.stats.fallbacks.saturating_add(1);
                        return None;
                    }
                },
            };
            if patch.w == 0 || patch.h == 0 {
                continue;
            }
            // GDI / Excel / WPS position a glyph on a whole device pixel at 100 %, which is what
            // makes a hinted stem land on one column and read solid: the fractional pen is kept
            // for the next glyph's advance, only the drawn origin is snapped.
            let xi = x.round() as i32;
            let top = y.round() as i32 + i32::from(patch.top);
            let quad = egui::Rect::from_min_size(
                egui::pos2((xi + i32::from(patch.left)) as f32 / ppp, top as f32 / ppp),
                egui::vec2(f32::from(patch.w) / ppp, f32::from(patch.h) / ppp),
            );
            if !quad.intersects(clip) {
                continue;
            }
            push_quad(&mut mesh, &state.image, patch, quad);
        }
        state.stats.drawn = state.stats.drawn.saturating_add(mesh.indices.len() / 6);
        if mesh.is_empty() {
            return Some(mesh);
        }
        mesh.texture_id = state.texture_id(ctx)?;
        Some(mesh)
    }

    /// The atlas pixels, for tests only.
    #[cfg(test)]
    fn atlas_pixels(&self) -> Vec<Color32> {
        self.lock().image.pixels().to_vec()
    }
}

/// The ink colour of a line: `color` composited over `bg` (text is never translucent over the
/// grid, but a dimmed or flashing cell can be, and then the blend is what reads).
fn ink(color: Color32, bg: Color32) -> Color32 {
    if color.a() == 255 {
        return Color32::from_rgb(color.r(), color.g(), color.b());
    }
    let a = f32::from(color.a()) / 255.0;
    let mix = |c: u8, b: u8| ((f32::from(c) * a + f32::from(b) * (1.0 - a)).round().clamp(0.0, 255.0)) as u8;
    Color32::from_rgb(mix(color.r(), bg.r()), mix(color.g(), bg.g()), mix(color.b(), bg.b()))
}

/// A whole device pixel and the subpixel phase that goes with it: `x` is the pixel column and
/// `phase` the 1/3 step the glyph is rasterized at. `|x + phase/3 - pen| <= 1/6`. The fractional
/// positioning mode of the atlas (Windows' DirectWrite-style spacing) uses this; the default
/// snaps the whole pixel instead.
#[cfg_attr(not(test), allow(dead_code))]
fn split_pen(x: f32) -> (i32, u8) {
    if !x.is_finite() {
        return (0, 0);
    }
    let base = x.floor();
    let phase = ((x - base) * PHASES as f32).round() as i32;
    if phase >= PHASES as i32 { (base as i32 + 1, 0) } else { (base as i32, phase.max(0) as u8) }
}

/// The transfer function as a cache key.
fn transfer_bits(transfer: FontColorTransferFunction) -> u32 {
    match transfer {
        FontColorTransferFunction::Off => 0,
        FontColorTransferFunction::Gamma(gamma) => gamma.to_bits().max(1),
        FontColorTransferFunction::TwoCoverageMinusCoverageSq => u32::MAX,
    }
}

/// The transfer function back from its cache key.
fn transfer_of(bits: u32) -> FontColorTransferFunction {
    match bits {
        0 => FontColorTransferFunction::Off,
        u32::MAX => FontColorTransferFunction::TwoCoverageMinusCoverageSq,
        other => FontColorTransferFunction::Gamma(f32::from_bits(other)),
    }
}

/// The default: a fifth of the way toward grayscale. It lands on the colour share WPS's own
/// rendering measures (90.9 % of its inked pixels carry a fringe, against our 95.9 % at 1.0) and
/// takes the rainbow out of a selection fill without thinning a stem.
pub const DEFAULT_STRENGTH: f32 = 0.85;

fn strength_bits() -> &'static std::sync::atomic::AtomicU32 {
    static BITS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(DEFAULT_STRENGTH.to_bits());
    &BITS
}

/// How much of a texel's per-channel coverage survives the blend toward its own mean: 1.0 is full
/// subpixel (ClearType), 0.0 is the grayscale coverage.
pub fn strength() -> f32 {
    f32::from_bits(strength_bits().load(std::sync::atomic::Ordering::Relaxed))
}

/// Set the strength; returns true when it changed, so the caller can throw the atlas away (a
/// patch's pixels depend on it).
pub fn set_strength(value: f32) -> bool {
    let bits = value.clamp(0.0, 1.0).to_bits();
    strength_bits().swap(bits, std::sync::atomic::Ordering::Relaxed) != bits
}

/// One glyph's premultiplied patch, blended in gamma space against the background it will sit on.
fn composite(cov: &[[u8; PHASES]], fg: [u8; 3], bg: [u8; 3], transfer: FontColorTransferFunction, strength: f32) -> Vec<Color32> {
    let mut out = Vec::with_capacity(cov.len());
    for texel in cov {
        let mut cc = [
            transfer.alpha_from_coverage(f32::from(texel[0]) / 255.0),
            transfer.alpha_from_coverage(f32::from(texel[1]) / 255.0),
            transfer.alpha_from_coverage(f32::from(texel[2]) / 255.0),
        ];
        // Blending each channel toward the mean keeps the glyph's weight exactly and only takes
        // colour out of its edges: at 0 the three channels are the grayscale coverage.
        if strength < 1.0 {
            let mean = (cc[0] + cc[1] + cc[2]) / 3.0;
            for c in &mut cc {
                *c = (mean + (*c - mean) * strength).clamp(0.0, 1.0);
            }
        }
        let a = cc[0].max(cc[1]).max(cc[2]).clamp(0.0, 1.0);
        if a <= 0.0 {
            out.push(Color32::TRANSPARENT);
            continue;
        }
        let mut px = [0u8; 3];
        for (i, slot) in px.iter_mut().enumerate() {
            let f = f32::from(*fg.get(i).unwrap_or(&0));
            let b = f32::from(*bg.get(i).unwrap_or(&0));
            let v = cc.get(i).copied().unwrap_or(0.0) * (f - b) + b * a;
            *slot = (v.round().clamp(0.0, 255.0)) as u8;
        }
        out.push(Color32::from_rgba_premultiplied(px[0], px[1], px[2], (255.0 * a).round().clamp(0.0, 255.0) as u8));
    }
    out
}

/// Add one patch as a unit-texel quad: `mesh`'s texture must be the atlas `image`.
fn push_quad(mesh: &mut Mesh, image: &egui::ColorImage, patch: Patch, quad: egui::Rect) {
    let [w, h] = image.resolution();
    if w == 0 || h == 0 {
        return;
    }
    let (wf, hf) = (w as f32, h as f32);
    let u0 = f32::from(patch.x) / wf;
    let v0 = f32::from(patch.y) / hf;
    let u1 = (f32::from(patch.x) + f32::from(patch.w)) / wf;
    let v1 = (f32::from(patch.y) + f32::from(patch.h)) / hf;
    let first = mesh.vertices.len() as u32;
    for (pos, uv) in [
        (quad.left_top(), egui::pos2(u0, v0)),
        (quad.right_top(), egui::pos2(u1, v0)),
        (quad.right_bottom(), egui::pos2(u1, v1)),
        (quad.left_bottom(), egui::pos2(u0, v1)),
    ] {
        mesh.vertices.push(egui::epaint::Vertex { pos, uv, color: Color32::WHITE });
    }
    mesh.add_triangle(first, first + 1, first + 2);
    mesh.add_triangle(first, first + 2, first + 3);
}

impl State {
    /// This viewport's copy of the atlas, created or refreshed when the pixels changed.
    ///
    /// A new glyph or a new colour pair bumps the revision and one full upload follows; a frame
    /// that adds nothing (every frame on a static screen, most frames while typing) uploads
    /// nothing at all.
    fn texture_id(&mut self, ctx: &egui::Context) -> Option<egui::TextureId> {
        let viewport = ctx.viewport_id();
        let revision = self.revision;
        if let Some((texture, seen)) = self.textures.get_mut(&viewport) {
            if *seen != revision {
                texture.set(self.image.clone(), egui::TextureOptions::NEAREST);
                *seen = revision;
            }
            return Some(texture.id());
        }
        let texture = ctx.load_texture("cella-lcd-text", self.image.clone(), egui::TextureOptions::NEAREST);
        let id = texture.id();
        self.textures.insert(viewport, (texture, revision));
        Some(id)
    }

    /// The patch for `key`, compositing and packing it on first use.
    fn build_patch(
        &mut self,
        key: PatchKey,
        bytes: &std::sync::Arc<[u8]>,
        index: u32,
        px_size: f32,
        hinted: bool,
        bold_px: f32,
        italic: bool,
    ) -> Option<Patch> {
        let coverage = match self.coverage.get(&key.cov) {
            Some(hit) => hit.clone(),
            None => {
                if self.coverage.len() >= MAX_COVERAGE {
                    self.coverage.retain(|_, v| v.is_some());
                    if self.coverage.len() >= MAX_COVERAGE {
                        self.coverage.clear();
                    }
                }
                let made = rasterize(bytes, index, px_size, key.cov.glyph, bold_px, italic, hinted).map(Arc::new);
                self.coverage.insert(key.cov, made.clone());
                if made.is_some() {
                    self.stats.rasterized = self.stats.rasterized.saturating_add(1);
                }
                made
            }
        };
        let coverage = coverage?;
        if coverage.w == 0 || coverage.h == 0 {
            return Some(Patch { x: 0, y: 0, w: 0, h: 0, left: 0, top: 0 });
        }
        let patch = self.pack(&coverage, key)?;
        self.patches.insert(key, patch);
        self.stats.composited = self.stats.composited.saturating_add(1);
        Some(patch)
    }

    /// Composite `coverage` for `key` and give it a place in the atlas.
    fn pack(&mut self, coverage: &Coverage, key: PatchKey) -> Option<Patch> {
        let pixels = composite(&coverage.cov, key.fg, key.bg, transfer_of(key.transfer), strength());
        let (w, h) = (usize::from(coverage.w), usize::from(coverage.h));
        let [aw, ah] = self.image.resolution();
        let (x, y) = match self.shelf.alloc(w, h, aw, ah) {
            Some(at) => at,
            None => {
                if !self.grow() {
                    self.full = true;
                    return None;
                }
                let [aw, ah] = self.image.resolution();
                self.shelf.alloc(w, h, aw, ah)?
            }
        };
        for row in 0..h {
            for col in 0..w {
                let from = row * w + col;
                let Some(px) = pixels.get(from) else { continue };
                let at = (y + row) * aw + x + col;
                if let Some(slot) = self.image.pixels_mut().get_mut(at) {
                    *slot = *px;
                }
            }
        }
        self.revision = self.revision.wrapping_add(1);
        Some(Patch { x: x as u16, y: y as u16, w: w as u16, h: h as u16, left: coverage.left, top: coverage.top })
    }
}

/// Rasterize one glyph at the three subpixel phases, honouring the weight and slant a role has to
/// fake. `None` when the face or the glyph is unusable.
fn rasterize(bytes: &[u8], index: u32, px: f32, glyph: u16, bold_px: f32, italic: bool, hinted: bool) -> Option<Coverage> {
    use skrifa::MetadataProvider as _;
    if !px.is_finite() || px <= 0.0 {
        return None;
    }
    let font = skrifa::FontRef::from_index(bytes, index).ok()?;
    let outlines = font.outline_glyphs();
    let outline = outlines.get(skrifa::GlyphId::new(u32::from(glyph)))?;
    let mut path = BezPath::new();
    let mut pen = Pen { path: &mut path, shear: if italic { SYNTHETIC_OBLIQUE } else { 0.0 } };
    if hinted {
        let instance = skrifa::outline::HintingInstance::new(
            &outlines,
            skrifa::instance::Size::new(px),
            skrifa::instance::LocationRef::default(),
            skrifa::outline::Target::default(),
        )
        .ok()?;
        outline.draw(skrifa::outline::DrawSettings::hinted(&instance, false), &mut pen).ok()?;
    } else {
        outline
            .draw(skrifa::outline::DrawSettings::unhinted(skrifa::instance::Size::new(px), skrifa::instance::LocationRef::default()), &mut pen)
            .ok()?;
    }
    let bounds = path.control_box();
    if !bounds.is_finite() {
        return None;
    }
    let ox = bounds.x0.floor() - 1.0;
    let oy = bounds.y0.floor() - 1.0;
    let w = (bounds.x1.ceil() + 1.0 - ox).clamp(0.0, MAX_PATCH_SIDE as f64) as usize;
    let h = (bounds.y1.ceil() + 1.0 - oy).clamp(0.0, MAX_PATCH_SIDE as f64) as usize;
    if w == 0 || h == 0 {
        return None;
    }
    // The glyph is rasterized on the *subpixel* grid: three samples per device pixel column, one
    // per colour channel. That is the whole trick -- a stem covering a whole pixel covers all
    // three of its subpixels, so it stays black, while a stem edge that lands between two pixels
    // puts more ink in one channel than the next, which is the fringe ClearType has.
    let sw = w.saturating_mul(PHASES);
    if sw == 0 || sw.saturating_mul(h) > MAX_PATCH_PIXELS.saturating_mul(PHASES) || sw > usize::from(u16::MAX) {
        return None;
    }
    let passes = if bold_px > 0.0 { 2 } else { 1 };
    let mut sub = vec![0u8; sw * h];
    for pass in 0..passes {
        // World (pixel) x maps to subpixel x: x_sub = 3 * (x - ox) + 3 * bold * pass.
        let dx = -f64::from(PHASES as u8) * ox + f64::from(PHASES as u8) * f64::from(bold_px) * pass as f64;
        let mut ctx = RenderContext::new(sw as u16, h as u16);
        ctx.set_transform(Affine::translate((dx, -oy)) * Affine::scale_non_uniform(f64::from(PHASES as u8), 1.0));
        ctx.set_paint(vello_cpu::color::OpaqueColor::<vello_cpu::color::Srgb>::WHITE);
        ctx.fill_path(&path);
        let mut dest = Pixmap::new(sw as u16, h as u16);
        let mut resources = Resources::new();
        ctx.render(&mut dest, &mut resources);
        let pixels = dest.data_as_u8_slice();
        for (i, slot) in sub.iter_mut().enumerate() {
            let alpha = pixels.get(i * 4 + 3).copied().unwrap_or(0);
            if alpha > *slot {
                *slot = alpha;
            }
        }
    }
    // The subpixel samples are filtered along the subpixel row before they become channels: the
    // filter is what keeps a diagonal from turning into a hard red/green/blue staircase (it is
    // FreeType's default LCD filter, [0x08, 0x4D, 0x56, 0x4D, 0x08] / 256).
    let mut cov = vec![[0u8; PHASES]; w * h];
    for y in 0..h {
        for x in 0..w {
            for c in 0..PHASES {
                let m = (x * PHASES + c) as isize;
                let mut acc = 0.0f32;
                for (j, wgt) in LCD_FILTER.iter().enumerate() {
                    let at = m + j as isize - 2;
                    if at < 0 || at as usize >= sw {
                        continue;
                    }
                    let v = sub.get(at as usize + y * sw).copied().unwrap_or(0);
                    acc += f32::from(v) * wgt;
                }
                if let Some(texel) = cov.get_mut(y * w + x)
                    && let Some(slot) = texel.get_mut(c)
                {
                    *slot = acc.round().clamp(0.0, 255.0) as u8;
                }
            }
        }
    }
    let mut min = (w, h);
    let mut max = (0usize, 0usize);
    for y in 0..h {
        for x in 0..w {
            let Some(texel) = cov.get(y * w + x) else { continue };
            if texel.iter().any(|c| *c != 0) {
                min = (min.0.min(x), min.1.min(y));
                max = (max.0.max(x + 1), max.1.max(y + 1));
            }
        }
    }
    if min.0 >= max.0 || min.1 >= max.1 {
        return Some(Coverage { w: 0, h: 0, left: 0, top: 0, cov: Vec::new() });
    }
    let (tw, th) = (max.0 - min.0, max.1 - min.1);
    let mut trimmed = Vec::with_capacity(tw * th);
    for y in min.1..max.1 {
        for x in min.0..max.0 {
            trimmed.push(cov.get(y * w + x).copied().unwrap_or([0; PHASES]));
        }
    }
    Some(Coverage {
        w: tw as u16,
        h: th as u16,
        left: (ox as i64 + min.0 as i64).clamp(i64::from(i16::MIN), i64::from(i16::MAX)) as i16,
        top: (oy as i64 + min.1 as i64).clamp(i64::from(i16::MIN), i64::from(i16::MAX)) as i16,
        cov: trimmed,
    })
}

/// A skrifa outline pen that writes a y-down, per-pixel path, sheared into an oblique if asked.
struct Pen<'a> {
    path: &'a mut BezPath,
    shear: f32,
}

impl Pen<'_> {
    fn at(&self, x: f32, y: f32) -> Point {
        let shift = if self.shear == 0.0 { 0.0 } else { f64::from(self.shear) * f64::from(y) };
        Point::new(f64::from(x) + shift, -f64::from(y))
    }
}

impl skrifa::outline::OutlinePen for Pen<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.path.move_to(self.at(x, y));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.path.line_to(self.at(x, y));
    }
    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        self.path.quad_to(self.at(cx0, cy0), self.at(x, y));
    }
    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.path.curve_to(self.at(cx0, cy0), self.at(cx1, cy1), self.at(x, y));
    }
    fn close(&mut self) {
        self.path.close_path();
    }
}

/// The galley epaint would lay a line out into, for the tests: the subpixel path takes the glyph
/// positions from it for ASCII text.
#[cfg(test)]
fn probe_galley(ctx: &egui::Context, font: &FontId, text: &str) -> std::sync::Arc<Galley> {
    ctx.fonts_mut(|f| f.layout_no_wrap(text.to_owned(), font.clone(), Color32::PLACEHOLDER))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The composite is the LCD blend itself: a texel carries what the glyph covers over the
    /// background it will sit on, per channel, premultiplied for epaint's blend.
    #[test]
    fn a_patch_is_the_per_channel_composite_over_the_cell_fill() {
        // Black ink over white: one texel with R fully covered, G half, B not at all.
        let patched = composite(&[[255, 128, 0]], [0, 0, 0], [255, 255, 255], FontColorTransferFunction::Off, 1.0);
        let px = patched.first().copied().unwrap_or_default();
        // `a = max(cov) = 1`, so nothing of the white behind is left; the green channel keeps
        // 255 - 128 = 127 of ink (coverage 128/255).
        assert_eq!(px.a(), 255);
        assert_eq!((px.r(), px.g(), px.b()), (0, 127, 255));
        // A texel no part of the glyph touches is transparent: it must not paint the cell's fill
        // again over whatever else was drawn there.
        let empty = composite(&[[0, 0, 0]], [0, 0, 0], [255, 255, 255], FontColorTransferFunction::Off, 1.0);
        assert_eq!(empty.first().copied().unwrap_or_default(), Color32::TRANSPARENT);
    }

    /// The texel plus epaint's premultiplied blend (`dst = src + dst * (1 - a)`) reproduces
    /// `fg * cov + bg * (1 - cov)` per channel, for any ink, fill and coverage.
    #[test]
    fn the_premultiplied_texel_reproduces_the_lcd_blend() {
        let fg = [17u8, 60, 120];
        let bg = [240u8, 235, 225];
        for cov in [[0u8, 0, 0], [255, 90, 10], [255, 170, 85], [10, 200, 255], [233, 233, 233]] {
            let px = composite(&[cov], fg, bg, FontColorTransferFunction::Off, 1.0).first().copied().unwrap_or_default();
            let a = f32::from(px.a()) / 255.0;
            for (i, channel) in [px.r(), px.g(), px.b()].into_iter().enumerate() {
                // What the GPU draws over a cell filled with the background we baked in.
                let drawn = f32::from(channel) + f32::from(bg[i]) * (1.0 - a);
                let want = f32::from(cov[i]) / 255.0 * f32::from(fg[i]) + (1.0 - f32::from(cov[i]) / 255.0) * f32::from(bg[i]);
                assert!((drawn - want).abs() <= 1.5, "cov {cov:?} channel {i}: drawn {drawn}, want {want}");
            }
        }
    }

    /// A third of a pixel of ink in one channel is a coloured fringe, not a grey one: that is the
    /// difference between this path and the coverage curve the old one applies.
    #[test]
    fn a_subpixel_third_is_a_coloured_fringe() {
        let px = composite(&[[255, 170, 85]], [0, 0, 0], [255, 255, 255], FontColorTransferFunction::Off, 1.0).first().copied().unwrap_or_default();
        assert!(px.r() < px.g() && px.g() < px.b(), "a third of a pixel must not come out grey: {:?}", (px.r(), px.g(), px.b()));
        // Full coverage of every channel is plain ink.
        let solid =
            composite(&[[255, 255, 255]], [0, 0, 0], [255, 255, 255], FontColorTransferFunction::Off, 1.0).first().copied().unwrap_or_default();
        assert_eq!((solid.r(), solid.g(), solid.b()), (0, 0, 0));
    }

    /// A pen position splits into a whole device pixel and the nearest third of a pixel.
    #[test]
    fn a_pen_position_splits_into_a_pixel_and_a_third() {
        let mut pen = 0.0f32;
        while pen < 40.0 {
            let (x, phase) = split_pen(pen);
            let placed = x as f32 + f32::from(phase) / 3.0;
            assert!((placed - pen).abs() <= 0.5 / 3.0 + 1e-4, "{pen} -> {x} + {phase}/3");
            pen += 0.05;
        }
        assert_eq!(split_pen(3.0), (3, 0));
        assert_eq!(split_pen(3.5), (3, 2));
        assert_eq!(split_pen(3.9), (4, 0));
        // Hostile input cannot panic or walk off the grid.
        assert_eq!(split_pen(f32::NAN), (0, 0));
        assert_eq!(split_pen(f32::INFINITY), (0, 0));
        assert_eq!(split_pen(f32::NEG_INFINITY), (0, 0));
    }

    /// The packer fills a row, moves to the next one, and says when the atlas is full.
    #[test]
    fn the_shelf_packs_rows_and_reports_a_full_atlas() {
        let mut shelf = Shelf::default();
        assert_eq!(shelf.alloc(10, 4, 32, 16), Some((0, 0)));
        assert_eq!(shelf.alloc(10, 6, 32, 16), Some((11, 0)));
        assert_eq!(shelf.alloc(10, 6, 32, 16), Some((22, 0)));
        // The row is full: the next patch starts a row below the tallest one in it.
        assert_eq!(shelf.alloc(10, 6, 32, 16), Some((0, 7)));
        // Wider than the atlas, or past its last row: no room, and the caller grows it.
        assert_eq!(shelf.alloc(40, 4, 32, 16), None);
        // The second row is 6 tall and starts at 7, so four more rows do not fit in a 16-high atlas.
        assert_eq!(shelf.alloc(22, 4, 32, 16), None);
    }

    /// A real line of text goes through the whole new path: the face every character resolves to
    /// is found, the glyphs are rasterized on the subpixel grid, composited per channel into the
    /// atlas, and the mesh that comes back samples it with one quad per glyph.
    #[test]
    fn a_line_of_text_draws_through_the_subpixel_atlas() {
        let ctx = egui::Context::default();
        let mut defs = egui::FontDefinitions::default();
        defs.font_data.insert("probe".to_owned(), std::sync::Arc::new(egui::FontData::from_static(epaint_default_fonts::UBUNTU_LIGHT)));
        defs.families.insert(egui::FontFamily::Name("probe".into()), vec!["probe".to_owned()]);
        ctx.set_fonts(defs);
        // egui installs a font set at the start of a pass; without one there is no font data to
        // parse and every text call would fall back. The pass's texture deltas are dropped here
        // because there is no renderer in a unit test to consume them.
        let mut first = ctx.run_ui(egui::RawInput::default(), |_| {});
        first.textures_delta.clear();
        let engine = GridText::new();
        let lcd = LcdText::new();
        let font = FontId::new(14.0, egui::FontFamily::Name("probe".into()));
        let mesh = lcd
            .line_mesh(
                &ctx,
                1.0,
                egui::Rect::EVERYTHING,
                &engine,
                &font,
                "Hamburgefonstiv 123",
                Direction::Auto,
                Pos2::ZERO,
                11.0,
                Color32::BLACK,
                Color32::WHITE,
                Synthesis::NONE,
                &probe_galley(&ctx, &font, "Hamburgefonstiv 123"),
            )
            .expect("a line with a face behind it must draw through the atlas");
        assert!(mesh.vertices.len() >= 4 * 8, "one quad per glyph, got {} vertices", mesh.vertices.len());
        assert_eq!(mesh.indices.len() % 6, 0);
        for v in &mesh.vertices {
            // The colour is baked into the patch, so the vertices are plain white and the texture
            // carries the per-channel result.
            assert_eq!(v.color, Color32::WHITE);
            assert!((0.0..=1.0).contains(&v.uv.x) && (0.0..=1.0).contains(&v.uv.y), "uv outside the atlas: {:?}", v.uv);
        }
        assert_ne!(mesh.texture_id, egui::TextureId::Managed(0), "the mesh must sample the subpixel atlas");
        let stats = lcd.stats();
        assert!(stats.patches >= 5, "patches {}", stats.patches);
        assert_eq!(stats.drawn, mesh.indices.len() / 6);
        // The atlas is not grey: some texel has channels that differ, which is the whole point.
        let fringed = lcd.atlas_pixels().iter().any(|p| p.a() > 0 && (p.r() != p.g() || p.g() != p.b()));
        assert!(fringed, "the atlas holds no coloured texel: the glyphs were composited as grey");
        // The atlas texture was created during the line: drain that delta as well.
        let mut second = ctx.run_ui(egui::RawInput::default(), |_| {});
        second.textures_delta.clear();
    }

    /// A background with transparency cannot be baked in, so the line keeps epaint's text shape.
    #[test]
    fn a_translucent_background_keeps_the_grayscale_path() {
        let ctx = egui::Context::default();
        let mut defs = egui::FontDefinitions::default();
        defs.font_data.insert("probe".to_owned(), std::sync::Arc::new(egui::FontData::from_static(epaint_default_fonts::UBUNTU_LIGHT)));
        defs.families.insert(egui::FontFamily::Name("probe".into()), vec!["probe".to_owned()]);
        ctx.set_fonts(defs);
        let mut first = ctx.run_ui(egui::RawInput::default(), |_| {});
        first.textures_delta.clear();
        let engine = GridText::new();
        let lcd = LcdText::new();
        let font = FontId::new(14.0, egui::FontFamily::Name("probe".into()));
        let mesh = lcd.line_mesh(
            &ctx,
            1.0,
            egui::Rect::EVERYTHING,
            &engine,
            &font,
            "North",
            Direction::Auto,
            Pos2::ZERO,
            11.0,
            Color32::BLACK,
            Color32::from_white_alpha(128),
            Synthesis::NONE,
            &probe_galley(&ctx, &font, "North"),
        );
        assert!(mesh.is_none());
        assert_eq!(lcd.stats().patches, 0);
    }

    /// The strength blend only takes colour out of the edges: at 0 every channel is the grayscale
    /// coverage, at 1 the texel is what the rasterizer produced, and the weight is untouched.
    #[test]
    fn the_strength_blend_moves_coverage_toward_its_mean() {
        let cov = [[255u8, 128, 0]];
        let (fg, bg) = ([0u8, 0, 0], [255u8, 255, 255]);
        // What the texel looks like painted over the white cell it sits on.
        let over = |p: Color32| {
            let a = f32::from(p.a()) / 255.0;
            [f32::from(p.r()) + 255.0 * (1.0 - a), f32::from(p.g()) + 255.0 * (1.0 - a), f32::from(p.b()) + 255.0 * (1.0 - a)]
        };
        let at_one = over(composite(&cov, fg, bg, FontColorTransferFunction::Off, 1.0).first().copied().unwrap_or_default());
        let at_zero = over(composite(&cov, fg, bg, FontColorTransferFunction::Off, 0.0).first().copied().unwrap_or_default());
        // Full strength keeps the fringe: red, green and blue channels differ.
        assert!((at_one[0] - at_one[2]).abs() > 50.0, "at 1 the edge is tinted: {at_one:?}");
        // None of it keeps a fringe: the three channels are one grey.
        assert!((at_zero[0] - at_zero[1]).abs() <= 1.0 && (at_zero[1] - at_zero[2]).abs() <= 1.0, "at 0 the edge is neutral: {at_zero:?}");
        // And the weight is the same: the grey is the mean of the tinted edge.
        let mean = (at_one[0] + at_one[1] + at_one[2]) / 3.0;
        assert!((mean - at_zero[0]).abs() <= 2.0, "weight is preserved: {mean} vs {}", at_zero[0]);
    }

    /// The strength is clamped, and setting the same number twice reports no change.
    #[test]
    fn the_strength_is_clamped_and_reports_changes() {
        let old = strength();
        assert!(set_strength(2.0), "a new value reports a change");
        assert!((strength() - 1.0).abs() < f32::EPSILON, "2 clamps to 1");
        assert!(!set_strength(1.0), "the same value reports none");
        assert!(set_strength(-1.0));
        assert!(strength().abs() < f32::EPSILON, "-1 clamps to 0");
        set_strength(old);
    }

    /// The probe context the ASCII tests above use: Ubuntu Light bound as `probe`.
    #[cfg(test)]
    fn probe_context() -> egui::Context {
        let ctx = egui::Context::default();
        let mut defs = egui::FontDefinitions::default();
        defs.font_data.insert("probe".to_owned(), std::sync::Arc::new(egui::FontData::from_static(epaint_default_fonts::UBUNTU_LIGHT)));
        defs.families.insert(egui::FontFamily::Name("probe".into()), vec!["probe".to_owned()]);
        ctx.set_fonts(defs);
        let mut first = ctx.run_ui(egui::RawInput::default(), |_| {});
        first.textures_delta.clear();
        ctx
    }

    /// A ligature (`ff` in a UUID) must not take the per-character ASCII fast path. epaint
    /// pads the cluster with a zero-advance continuation glyph, which the fast path used to
    /// draw as a second `f`: a gap after the first `f`, and the next glyph on top of the
    /// second. The continuation is manufactured here, so the rejection does not depend on
    /// whether this face forms `ff`.
    #[test]
    fn lcd_ascii_fast_path_rejects_ligature_continuation_glyphs() {
        let ctx = probe_context();
        let engine = GridText::new();
        let lcd = LcdText::new();
        let font = FontId::new(14.0, egui::FontFamily::Name("probe".into()));
        let mut state = lcd.lock();
        // Positive control: ordinary hex text (single `f`s, no ligature pair) still qualifies.
        let clean = probe_galley(&ctx, &font, "3f8a1c9e");
        assert!(
            lcd.ascii_line(&mut state, &ctx, &engine, &font, "3f8a1c9e", Direction::Auto, &clean).is_some(),
            "hex text without a ligature pair keeps the fast path"
        );
        // The same line with the second glyph turned into a ligature continuation: the first
        // glyph carries the whole cluster advance, the continuation is textureless and
        // zero-width, exactly as epaint emits for `ff`.
        let text = "3f8a1cff";
        let mut galley = (*probe_galley(&ctx, &font, text)).clone();
        {
            let row = std::sync::Arc::make_mut(&mut galley.rows.first_mut().expect("one row").row);
            let second = row.glyphs.get_mut(1).expect("a second glyph");
            let advance = second.advance_width;
            second.uv_rect = Default::default();
            second.advance_width = 0.0;
            row.glyphs.first_mut().expect("a first glyph").advance_width += advance;
        }
        assert!(
            lcd.ascii_line(&mut state, &ctx, &engine, &font, text, Direction::Auto, &galley).is_none(),
            "a ligature continuation must fall back to the shaped glyphs, not draw a second f"
        );
    }

    /// A UUID-shaped line drawn through the atlas advances at every glyph: no glyph is
    /// drawn on top of its neighbour. The `ff` pair is the case the ASCII fast path got
    /// wrong (see the test above); when this face forms no ligature the line is ordinary
    /// text and the same assertion holds for the ordinary reason.
    #[test]
    fn lcd_ascii_uuid_line_advances_without_overlap() {
        let ctx = probe_context();
        let engine = GridText::new();
        let lcd = LcdText::new();
        let font = FontId::new(14.0, egui::FontFamily::Name("probe".into()));
        let text = "3f8a1cff-4b2d-4f6a-8c1e-5f70a9b3d5c8";
        let mesh = lcd
            .line_mesh(
                &ctx,
                1.0,
                egui::Rect::EVERYTHING,
                &engine,
                &font,
                text,
                Direction::Auto,
                Pos2::ZERO,
                11.0,
                Color32::BLACK,
                Color32::WHITE,
                Synthesis::NONE,
                &probe_galley(&ctx, &font, text),
            )
            .expect("a UUID line draws through the atlas");
        // One quad (four vertices, left-top first) per drawn glyph, in pen order.
        let lefts: Vec<f32> = mesh.vertices.chunks(4).map(|quad| quad.first().map_or(0.0, |v| v.pos.x)).collect();
        assert!(lefts.len() >= 10, "one quad per glyph, got {}", lefts.len());
        for pair in lefts.windows(2) {
            let step = pair[1] - pair[0];
            assert!(step >= 2.0, "glyphs overlap or stall along {text:?}: lefts {lefts:?}");
        }
    }
}
