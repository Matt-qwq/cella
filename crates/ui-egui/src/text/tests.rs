//! Tests for the shaped-text wiring: the fast path, visual run order, measurement, and the caret
//! map the in-cell editor uses.
//!
//! Fonts: the bidi, Latin and robustness tests use the faces compiled into `epaint_default_fonts`
//! bound as a test family, so they run on every machine. Arabic, Hebrew, Devanagari and Thai read
//! the platform's own faces through [`cella_engine::core::fonts`] (the same discovery the app
//! uses) and skip with a printed reason when this machine has no face for the script — never
//! committing a font binary (AGENTS.md).

use super::*;
use cella_engine::core::fonts;
use egui::FontFamily;

/// A family name no test context binds, for the fallback tests.
const MISSING: &str = "Cella No Such Face";

fn ubuntu_context() -> Context {
    test_context("test-ubuntu", epaint_default_fonts::UBUNTU_LIGHT, 0)
}

fn ubuntu_engine() -> GridText {
    GridText::new()
}

fn font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("test-ubuntu".into()))
}

/// A context with a family bound to a script's installed face, or `None` when this machine has no
/// such face (`None` skips the test rather than failing it).
fn script_context(script: fonts::Script, probe: char) -> Option<(Context, FontId, GridText)> {
    let file = fonts::resolve_for_char(probe).ok()?;
    if fonts::Script::of(probe) != Some(script) {
        return None;
    }
    let index = (0..8).find(|i| face_has(&file.data, *i, probe))?;
    let ctx = test_context("test-script", &file.data, index);
    let id = FontId::new(32.0, FontFamily::Name("test-script".into()));
    Some((ctx, id, GridText::new()))
}

/// A context whose one family covers every character of `text`, resolved through the machine's
/// fonts: the face a workbook would really be drawn with, for the tests that assert the painted
/// order (a face without the script draws replacement glyphs and the grid keeps the unshaped
/// path, so those tests need real coverage).
fn covered_context(probe: char, text: &str) -> Option<(Context, FontId, GridText)> {
    let file = fonts::resolve_for_char(probe).ok()?;
    let chars: Vec<char> = text.chars().collect();
    let index = (0..8).find(|i| chars.iter().all(|c| face_has(&file.data, *i, *c)))?;
    let ctx = test_context("test-script", &file.data, index);
    let id = FontId::new(32.0, FontFamily::Name("test-script".into()));
    Some((ctx, id, GridText::new()))
}

/// Whether face `index` of `bytes` has a glyph for `c`.
fn face_has(bytes: &[u8], index: u32, c: char) -> bool {
    use skrifa::MetadataProvider;
    skrifa::FontRef::from_index(bytes, index).is_ok_and(|f| f.charmap().map(c).is_some())
}

/// A chain entry for a catalogued face, with the file's bytes read from disk.
fn chain_face(face: &crate::fonts::Face) -> Option<ChainFace> {
    let bytes: std::sync::Arc<[u8]> = std::fs::read(&face.path).ok()?.into();
    let ascii = super::ascii_coverage(&bytes, face.index);
    Some(ChainFace { key: face.family.clone(), source: 0, bytes, index: face.index, ascii })
}

/// A line that mixes scripts is split where the covering face changes, so each stretch is shaped
/// with a face that has its glyphs: a cell of Han and Arabic used to fall back to the unshaped
/// galley as soon as no single face covered both, losing the Arabic's joining.
#[test]
fn a_mixed_line_splits_where_the_covering_face_changes() {
    let Some(han) = crate::fonts::faces_of("Microsoft YaHei").into_iter().next().as_ref().and_then(chain_face) else {
        eprintln!("skipped: no Han face installed");
        return;
    };
    let Some(arabic) = crate::fonts::faces_of("Segoe UI").into_iter().next().as_ref().and_then(chain_face) else {
        eprintln!("skipped: no Arabic face installed");
        return;
    };
    let chain = vec![han, arabic];
    let text = "中文 عربي";
    let segments = face_segments(&chain, text);
    let slices: Vec<&str> = segments.iter().map(|(a, b, _)| &text[*a..*b]).collect();
    assert_eq!(slices, vec!["中文 ", "عربي"], "the split follows the face, {segments:?}");
    // One script alone is one segment: the ordinary single-face path, untouched.
    assert_eq!(face_segments(&chain, "中文").len(), 1);
    // A character no face has keeps the unshaped fallback rather than a guessed split.
    assert!(face_segments(&chain, "中文 \u{10FFFF}").is_empty());
}

/// The visual order of the source text's runs: what the line reads like when the runs are read
/// left to right (the runs' own edge blanks are trimmed away).
fn visual_slices(text: &str, shaped: &ShapedText) -> Vec<String> {
    shaped
        .runs
        .iter()
        .filter_map(|run| text.get(run.range.start as usize..run.range.end as usize))
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .collect()
}

/// `(char, x)` of the glyphs the painter really draws (a ligature's continuation glyphs are not
/// drawn, so they are left out of a comparison with the source characters).
fn drawn(galley: &Galley) -> Vec<(char, f32)> {
    galley_glyphs(galley).into_iter().filter(|(_, _, real)| *real).map(|(c, x, _)| (c, x)).collect()
}

#[test]
fn the_fast_path_is_printable_ascii_at_left_to_right() {
    // Bit-identical to the unshaped path: nothing the shaper could change.
    for text in ["", "Hello", "SUM(A1:A9)", " 123.5 ", "a\tb", "~!@#$%^&*()_+{}|:\"<>?"] {
        assert!(!needs_shaping(text, Direction::Auto), "{text:?} must keep the unshaped path");
        assert!(!needs_shaping(text, Direction::Ltr), "{text:?} must keep the unshaped path");
    }
    // Combinations the shaper may reorder, join or re-shape: always shaped.
    for text in ["café", "naïve", "אבג", "سلام", "नमस्ते", "ก่", "abc\u{202E}123", "a\u{0301}", "①②"] {
        assert!(needs_shaping(text, Direction::Auto), "{text:?} must be shaped");
    }
    // Control characters are not exempt even inside ASCII.
    assert!(needs_shaping("a\u{0}b", Direction::Auto));
    // A right-to-left paragraph can move even an ASCII blank (rule L1), so ASCII alone is not
    // enough there.
    assert!(needs_shaping("Hello", Direction::Rtl));
    assert!(needs_shaping(" ", Direction::Rtl));
}

#[test]
fn a_neutral_cell_follows_the_sheets_direction() {
    // Text with a strong character decides for itself; digits and punctuation follow the flag.
    assert_eq!(base_direction("abc", false), Direction::Auto);
    assert_eq!(base_direction("abc", true), Direction::Auto);
    assert_eq!(base_direction("אבג", true), Direction::Auto);
    assert_eq!(base_direction("123", false), Direction::Auto);
    assert_eq!(base_direction("123", true), Direction::Rtl);
    assert_eq!(base_direction(" - ", true), Direction::Rtl);
    assert_eq!(base_direction("", true), Direction::Rtl);
}

#[test]
fn bidi_mixed_cell_draws_the_runs_in_visual_order() {
    // The engine's run order is font independent; drawing the whole string needs one face that
    // covers Latin *and* Hebrew, so this asks the machine's fonts for one (Arial, Segoe UI, Tahoma
    // … all cover both) and skips where there is none.
    let text = "abc אבג 123";
    let Some((ctx, id, engine)) = covered_context('א', text) else {
        eprintln!("skipped: no installed face covers {text:?} (set CRAFT_FONTS_DIR to test it)");
        return;
    };
    let line = engine.line(&ctx, &id, text, base_direction(text, false), Color32::BLACK);
    let shaped = line.shaped.clone().expect("mixed-direction text is shaped");
    // The runs the engine returns: Latin, then the digits (an LTR island), then the Hebrew.
    assert_eq!(visual_slices(text, &shaped), ["abc", "123", "אבג"]);
    assert!((line.width - shaped.width).abs() < 0.01, "the line is measured by the shaper");
    // Runs advance by the engine's widths: the digit run starts where the Latin run ended, and
    // the line ends where the engine says it does.
    let latin = shaped.runs.first().expect("a run").width();
    assert!(latin > 0.0);
    // The drawn glyph order is the visual one: the Latin letters, then the digits, then the
    // Hebrew, left to right. The Hebrew glyphs come out in reverse logical order.
    let glyphs = drawn(&line.galley);
    let latin_letters: Vec<char> = glyphs.iter().take(3).map(|(c, _)| *c).collect();
    assert_eq!(latin_letters, ['a', 'b', 'c'], "{glyphs:?}");
    let digits: Vec<char> = glyphs.iter().skip(3).take(3).map(|(c, _)| *c).collect();
    assert_eq!(digits, ['1', '2', '3'], "digits keep their left-to-right reading order: {glyphs:?}");
    let hebrew: Vec<char> = glyphs.iter().skip(6).map(|(c, _)| *c).collect();
    assert_eq!(hebrew, ['ג', 'ב', 'א'], "the Hebrew words are drawn in reverse logical order: {glyphs:?}");
    // Every glyph sits at its engine pen position: the galley is one line, runs in order.
    let xs: Vec<f32> = glyphs.iter().map(|(_, x)| *x).collect();
    assert!(xs.windows(2).all(|w| w[0] <= w[1]), "glyphs advance left to right: {xs:?}");
    assert!((xs.last().copied().unwrap_or(0.0)) < line.width + 0.01);
}

#[test]
fn bidi_rtl_sheet_keeps_latin_and_numbers_reading_left_to_right() {
    let ctx = ubuntu_context();
    let text = "abc 123";
    let engine = ubuntu_engine();
    let line = engine.line(&ctx, &font(24.0), text, base_direction("123", true), Color32::BLACK);
    let shaped = line.shaped.clone().expect("a right-to-left base direction shapes neutral text");
    assert_eq!(shaped.base_direction, Direction::Rtl, "the sheet's flag chose the base direction");
    // Even in a right-to-left paragraph the number and the Latin keep their own (even) levels, so
    // they are drawn left to right; only the order of the chunks changes.
    let digits = shaped.runs.iter().find(|r| text.get(r.range.start as usize..r.range.end as usize).is_some_and(|s| s.contains('1')));
    let digits = digits.expect("a run holding the digits");
    assert!(digits.level.is_multiple_of(2), "a number must stay an LTR island");
    let starts: Vec<u32> = digits.glyphs.iter().map(|g| g.cluster_start).collect();
    assert!(starts.windows(2).all(|w| w[0] < w[1]), "2024 must read left to right: {starts:?}");
    // The drawn line still starts with the visually-leftmost run and advances rightwards.
    let glyphs = drawn(&line.galley);
    let xs: Vec<f32> = glyphs.iter().map(|(_, x)| *x).collect();
    assert!(xs.windows(2).all(|w| w[0] <= w[1]), "runs are painted left to right: {xs:?}");
}

#[test]
fn arabic_word_joins_and_is_measured_shaped() {
    let Some((ctx, id, engine)) = script_context(fonts::Script::Arabic, 'س') else {
        eprintln!("skipped: no installed Arabic face (set CRAFT_FONTS_DIR to test it)");
        return;
    };
    let text = "سلام";
    let line = engine.line(&ctx, &id, text, base_direction(text, false), Color32::BLACK);
    let shaped = line.shaped.clone().expect("Arabic is shaped");
    assert_eq!(shaped.base_direction, Direction::Rtl);
    // Joined forms: the glyph at a letter's cluster is not the isolated form a per-character
    // mapping (the face's cmap) would draw, so the shaper really did the work.
    let face = engine.chain(&ctx, &id).and_then(|c| c.first().cloned()).expect("the test face is in the chain");
    let mut differing = 0;
    for (at, c) in text.char_indices() {
        let joined = shaped.glyphs().find(|g| g.cluster_start as usize == at).map(|g| g.id);
        let isolated = nominal_glyph(&face, c);
        if joined.is_some_and(|j| Some(j) != isolated) {
            differing += 1;
        }
    }
    assert!(differing > 0, "no letter took a contextual form");
    // And the measurement the grid uses is the shaped one — the joined word is narrower than the
    // isolated letters are apart.
    let measured = engine.measure(&ctx, &id, text, Direction::Auto);
    assert!((measured - shaped.width).abs() < 0.01, "measured {measured} vs shaped {}", shaped.width);
    let naive: f32 = text.chars().map(|c| ctx.fonts_mut(|f| f.glyph_width(&id, c))).sum();
    assert!(naive > measured, "the joined word is narrower than the sum of its isolated letters ({measured} vs {naive})");
    // The painted line has one glyph per engine glyph.
    assert_eq!(drawn(&line.galley).len(), shaped.glyph_count());
}

#[test]
fn devanagari_and_thai_are_reordered_and_measured_shaped() {
    let Some((ctx, id, engine)) = script_context(fonts::Script::Devanagari, 'क') else {
        eprintln!("skipped: no installed Devanagari face (set CRAFT_FONTS_DIR to test it)");
        return;
    };
    let text = "क्षि";
    let line = engine.line(&ctx, &id, text, Direction::Ltr, Color32::BLACK);
    let shaped = line.shaped.clone().expect("Devanagari is shaped");
    // The vowel sign is drawn before its base: the drawn width is not the per-character sum.
    let naive: f32 = text.chars().map(|c| ctx.fonts_mut(|f| f.glyph_width(&id, c))).sum();
    assert!((line.width - shaped.width).abs() < 0.01);
    assert!((line.width - naive).abs() > 0.01, "the reordered cluster measures {} but the characters sum to {naive}", line.width);
    // The cluster map is monotonic: the clusters tile the text and caret positions rise to the
    // right.
    let map = engine.caret_map(text, &line).expect("a shaped line has a caret map");
    let xs: Vec<f32> = map.visual_positions().iter().map(|(_, x)| *x).collect();
    assert!(xs.windows(2).all(|w| w[0] <= w[1]), "caret positions rise visually: {xs:?}");
    let mut indexes: Vec<usize> = map.visual_positions().iter().map(|(i, _)| *i).collect();
    indexes.sort_unstable();
    indexes.dedup();
    assert_eq!(indexes.last().copied().unwrap_or(0), text.chars().count());

    // Thai: a tone mark advances nothing, so the drawn width is the base consonant's alone.
    let Some((ctx, id, engine)) = script_context(fonts::Script::Thai, 'ก') else {
        eprintln!("skipped: no installed Thai face (set CRAFT_FONTS_DIR to test it)");
        return;
    };
    let line = engine.line(&ctx, &id, "ก่", Direction::Ltr, Color32::BLACK);
    let shaped = line.shaped.clone().expect("Thai is shaped");
    let advances: Vec<f32> = shaped.glyphs().map(|g| g.advance).collect();
    assert_eq!(advances.len(), 2);
    assert_eq!(advances[1], 0.0, "GPOS positions the tone mark instead of advancing");
    assert!((line.width - advances[0]).abs() < 0.01, "the mark adds no width");
}

#[test]
fn caret_moves_through_visual_clusters_of_mixed_direction_text() {
    let text = "abc אבג";
    let Some((ctx, id, engine)) = covered_context('א', text) else {
        eprintln!("skipped: no installed face covers {text:?} (set CRAFT_FONTS_DIR to test it)");
        return;
    };
    let line = engine.line(&ctx, &id, text, Direction::Auto, Color32::BLACK);
    let map = engine.caret_map(text, &line).expect("a shaped line has a caret map");
    assert!(line.visual_order_differs(), "a bidi mix is not laid out in logical order");
    let chars = text.chars().count();
    // Walking right through the visual clusters reaches the end and never moves backwards on
    // screen; walking left comes back.
    let mut at = 0;
    let mut seen = vec![map.caret_x(at)];
    let mut visited = vec![at];
    for _ in 0..chars {
        let next = map.step(at, true);
        if next == at {
            break;
        }
        at = next;
        visited.push(at);
        seen.push(map.caret_x(at));
    }
    let mut all = visited.clone();
    all.sort_unstable();
    all.dedup();
    assert_eq!(all, (0..=chars).collect::<Vec<_>>(), "every cluster edge is a caret stop: {visited:?}");
    assert!(seen.windows(2).all(|w| w[0] <= w[1]), "the caret moves rightwards through the line: {seen:?}");
    assert!((seen.last().copied().unwrap_or(0.0) - map.caret_x(visited[visited.len() - 1])).abs() < 0.01);
    assert!(seen.last().copied().unwrap_or(0.0) >= line.width - 0.01, "the walk ends at the line's right edge: {seen:?} of {}", line.width);
    let mut back = at;
    for _ in 0..chars {
        let prev = map.step(back, false);
        if prev == back {
            break;
        }
        back = prev;
    }
    assert_eq!(back, 0, "and back to the start");
    // A click lands on the cluster under it: the x of every caret position maps back to that same
    // logical position (a click selects from the cluster's first byte).
    for (index, x) in map.visual_positions() {
        assert_eq!(map.index_at_x(x + 0.1), *index, "a click at {x} must land on {index}");
    }
}

#[test]
fn caret_in_a_right_to_left_word_starts_at_the_right() {
    let Some((ctx, id, engine)) = script_context(fonts::Script::Hebrew, 'א') else {
        eprintln!("skipped: no installed Hebrew face (set CRAFT_FONTS_DIR to test it)");
        return;
    };
    let text = "אבג";
    let line = engine.line(&ctx, &id, text, Direction::Auto, Color32::BLACK);
    let map = engine.caret_map(text, &line).expect("a shaped line has a caret map");
    assert!(line.visual_order_differs());
    // The first logical character is drawn rightmost, so the caret before it is at the right end;
    // the caret after the last character is at the left end.
    assert!((map.caret_x(0) - line.width).abs() < 0.01, "caret 0 at the right: {} vs {}", map.caret_x(0), line.width);
    assert!(map.caret_x(text.chars().count()).abs() < 0.01, "the end of the text is on the left");
    // Typing at caret 0 goes before the first character, however far right that is on screen.
    assert_eq!(map.index_at_x(line.width - 0.5), 0);
}

#[test]
fn autofit_measures_shaped_text_and_ascii_stays_bit_identical() {
    let ctx = ubuntu_context();
    let engine = ubuntu_engine();
    // ASCII: the golden measure is egui's own galley width, unchanged by this wiring, and the
    // shaped path is not even consulted.
    let plain = ctx.fonts_mut(|f| f.layout_no_wrap("Plain ASCII 123".to_owned(), font(24.0), Color32::PLACEHOLDER)).size().x;
    assert_eq!(engine.measure(&ctx, &font(24.0), "Plain ASCII 123", Direction::Auto).to_bits(), plain.to_bits(), "bit-identical");
    assert_eq!(engine.measure_for_autofit(&ctx, &font(24.0), "Plain ASCII 123", true), None, "the fast path keeps egui's measure");

    // A non-Latin cell: AutoFit measures the shaped line, not the sum of the per-character
    // advances (and not the engine's average-glyph estimate).
    // A face for the whole line, not just the first letter: the Arabic face some Linux images
    // resolve has the letters but not the space or the digits, and the shaped measure is only
    // defined when one face can draw every glyph.
    let text = "مبيعات 2024";
    let Some((ctx, id, engine)) = covered_context('س', text) else {
        eprintln!("skipped: no installed Arabic face covers the line (set CRAFT_FONTS_DIR to test it)");
        return;
    };
    let line = engine.line(&ctx, &id, text, Direction::Auto, Color32::BLACK);
    let exact = engine.measure_for_autofit(&ctx, &id, text, true).expect("the family has a face");
    assert!((exact - line.width).abs() < 0.01, "AutoFit measures the drawn width: {exact} vs {}", line.width);
    assert_eq!(engine.measure_for_autofit(&ctx, &id, text, false), Some(exact + 0.5), "the quick path keeps a little slack");
    let naive: f32 = text.chars().map(|c| ctx.fonts_mut(|f| f.glyph_width(&id, c))).sum();
    assert!((exact - naive).abs() > 0.01, "the shaped measure is the shaped one: {exact} vs the naive {naive}");
}

#[test]
fn autofit_falls_back_to_the_plain_measure_without_a_face() {
    // AutoFit's entry point (`Session::text_width`) goes through `cell_text_width`, which looks the
    // role family up in the app's font set: a family the set does not bind answers with the plain
    // measure instead of failing or shaping with bytes the renderer does not have.
    let ctx = ubuntu_context();
    let engine = ubuntu_engine();
    let missing = model::Font { name: "Cella No Such Family".into(), size: 11.0, ..Default::default() };
    let text = "مبيعات 2024";
    assert_eq!(
        engine.cell_text_width(&ctx, text, &missing, true),
        crate::theme::cell_text_width(&ctx, text, &missing, true),
        "the font-less answer is the existing measure"
    );
    assert!(engine.cell_text_width(&ctx, text, &missing, true) > 0.0);
}

#[test]
fn latin_with_accents_keeps_the_plain_editor_path() {
    let ctx = ubuntu_context();
    let engine = ubuntu_engine();
    let line = engine.line(&ctx, &font(24.0), "café", Direction::Auto, Color32::BLACK);
    assert!(line.shaped.is_some(), "non-ASCII text is shaped for painting");
    assert!(!line.visual_order_differs(), "but it is one LTR run in logical order, so the caret needs no map");
    assert!(engine.caret_map("café", &line).is_some());
}

#[test]
fn a_family_the_font_set_does_not_bind_falls_back_to_the_unshaped_galley() {
    let ctx = ubuntu_context();
    let engine = ubuntu_engine();
    // A bound family whose one face has no Arabic: the renderer would draw replacement glyphs at
    // other advances, so the grid must keep the unshaped path instead of the engine's positions.
    let line = engine.line(&ctx, &font(24.0), "سلام", Direction::Auto, Color32::BLACK);
    assert!(line.shaped.is_none(), "no covered face, no shaping");
    assert_eq!(line.galley.rows.len(), 1, "the fallback is a normal one-row galley");
    assert!(line.galley.size().x >= 0.0);
    assert!(engine.measure_for_autofit(&ctx, &font(24.0), "سلام", true).is_none());
    // An unbound family never reaches the engine either (egui itself would panic on it, which is
    // why `theme::cell_family` never names one).
    assert!(engine.shape(&ctx, &FontId::new(24.0, FontFamily::Name(MISSING.into())), "abc", Direction::Auto).is_none());
}

#[test]
fn text_over_the_engines_limit_is_refused_not_shaped() {
    let ctx = ubuntu_context();
    let engine = ubuntu_engine();
    let huge = "س".repeat(cella_engine::core::text::MAX_TEXT_BYTES / 2 + 1);
    // The engine refuses it (never allocates gigabytes) and the UI falls back to the unshaped
    // path; asking for the shape directly is what a `line` call does first.
    assert!(engine.shape(&ctx, &font(11.0), &huge, Direction::Auto).is_none());
}

#[test]
fn the_shaping_warning_log_is_bounded() {
    let mut inner = Inner::default();
    for i in 0..(MAX_WARNINGS * 3) {
        inner.warn(&format!("key-{i}"), "a warning");
    }
    assert!(inner.warned.len() <= MAX_WARNINGS);
}

/// The face's `cmap` glyph for `c`: what a per-character (unshaped) mapping would draw.
fn nominal_glyph(face: &ChainFace, c: char) -> Option<u16> {
    use skrifa::MetadataProvider;
    let font = skrifa::FontRef::from_index(&face.bytes, face.index).ok()?;
    font.charmap().map(c).map(|g| u16::try_from(g.to_u32()).unwrap_or(0))
}

// ---------------------------------------------------------------- faked weight and slant

/// The uv scale the atlas uses, for the mesh tests: the quad coordinates are texels, and the tests
/// only care about the positions.
fn uv_scale() -> egui::Vec2 {
    egui::vec2(1.0 / 1024.0, 1.0 / 1024.0)
}

/// What the paint path hands the renderer: a faked style is one mesh (both passes in one draw
/// call, or a shear), and a style the family has a face for is egui's own text shape — so a real
/// bold is never painted twice either.
#[test]
fn a_faked_style_is_painted_as_one_mesh_and_a_real_one_as_a_text_shape() {
    let ctx = ubuntu_context();
    let engine = ubuntu_engine();
    let line = engine.line(&ctx, &font(16.0), "Hello", Direction::Auto, Color32::BLACK);
    let shapes = |synth| {
        let mut out = ctx.run_ui(Default::default(), |ui| {
            line.paint_styled(&ui.painter().clone(), Pos2::new(4.0, 20.0), Color32::BLACK, synth);
        });
        out.textures_delta.clear();
        out.shapes.iter().map(|s| s.shape.clone()).collect::<Vec<egui::Shape>>()
    };
    let plain = shapes(Synthesis::NONE);
    assert_eq!(plain.len(), 1);
    assert!(matches!(plain.first(), Some(egui::Shape::Text(_))), "nothing to fake is egui's own text shape");

    for synth in [Synthesis { bold: true, italic: false }, Synthesis { bold: false, italic: true }, Synthesis { bold: true, italic: true }] {
        let painted = shapes(synth);
        assert_eq!(painted.len(), 1, "{synth:?}: one shape, {painted:?}");
        let egui::Shape::Mesh(mesh) = &painted[0] else { panic!("{synth:?} is painted as a mesh") };
        assert!(!mesh.vertices.is_empty() && !mesh.indices.is_empty(), "{synth:?} draws glyphs");
        // Normalized atlas coordinates: epaint divides a row's texel coordinates by the atlas
        // size, and a mesh handed to the painter has to be in the same space.
        assert!(mesh.vertices.iter().all(|v| (0.0..=1.0).contains(&v.uv.x) && (0.0..=1.0).contains(&v.uv.y)));
    }
}

#[test]
fn a_synthesised_bold_thickens_in_proportion_to_the_text() {
    // An 11 pt cell at 100% zoom, where a point is a pixel at 96 dpi: inside the 0.5–0.8 px band
    // Windows paints a faked bold in.
    let at_100 = bold_offset(11.0 * 96.0 / 72.0, 1.0);
    assert!((0.5..=0.8).contains(&at_100), "{at_100} pt is not a sub-pixel pass offset");
    // The offset is a share of the em, so a 200% screen (twice the points, twice the pixels) is
    // thickened by the same fraction of the letter.
    let at_200 = bold_offset(2.0 * 11.0 * 96.0 / 72.0, 2.0);
    assert!((at_200 - 2.0 * at_100).abs() < 1e-3, "200% must scale with pixels_per_point: {at_200} vs {at_100}");
    // Tiny text still gains half a device pixel.
    assert!(bold_offset(0.5, 2.0) >= 0.25 - 1e-4);
    assert!(bold_offset(f32::NAN, f32::NAN).is_finite());
}

#[test]
fn a_synthesised_bold_draws_the_glyphs_twice_and_an_italic_shears_them_about_the_baseline() {
    let ctx = ubuntu_context();
    let engine = ubuntu_engine();
    let line = engine.line(&ctx, &font(16.0), "Hello", Direction::Auto, Color32::BLACK);
    let plain = synthetic_mesh(&line.galley, line.size, Pos2::ZERO, Color32::BLACK, Synthesis::NONE, 0.0, 1.0, uv_scale());
    assert!(!plain.vertices.is_empty() && !plain.indices.is_empty(), "the fixture draws glyphs");

    // Bold: the same quads a second time, offset along the line by exactly one bold offset.
    let bold = synthetic_mesh(&line.galley, line.size, Pos2::ZERO, Color32::BLACK, Synthesis { bold: true, italic: false }, 0.0, 1.0, uv_scale());
    let n = plain.vertices.len();
    assert_eq!(bold.vertices.len(), 2 * n, "one extra pass");
    let dx = bold_offset(line.size, 1.0);
    for i in 0..n {
        let (a, b) = (plain.vertices[i], bold.vertices[i + n]);
        assert!((bold.vertices[i].pos.x - a.pos.x).abs() < 1e-4, "the first pass keeps the pen where it was");
        assert!((b.pos.x - a.pos.x - dx).abs() < 1e-4, "the second pass sits {dx} pt to the right");
        assert!((b.pos.y - a.pos.y).abs() < 1e-4, "a bold pass does not move vertically");
    }

    // Italic: each vertex moves by its height above the row's baseline, and nothing else changes.
    let italic = synthetic_mesh(&line.galley, line.size, Pos2::ZERO, Color32::BLACK, Synthesis { bold: false, italic: true }, 0.0, 1.0, uv_scale());
    let row = line.galley.rows.first().expect("one row");
    let baseline = row.pos.y + row.size.y * 0.82;
    assert_eq!(italic.vertices.len(), n, "a shear adds no pass");
    for (a, b) in plain.vertices.iter().zip(&italic.vertices) {
        assert!((b.pos.y - a.pos.y).abs() < 1e-4, "a shear moves no glyph up or down");
        let expected = a.pos.x + SYNTHETIC_OBLIQUE * (baseline - a.pos.y);
        assert!((b.pos.x - expected).abs() < 1e-4, "the shear is proportional to the height above the baseline");
    }
    // The baseline itself is where it was: the pen, the measure and the cell rectangle still fit.
    assert!(plain.vertices.iter().any(|v| (v.pos.y - baseline).abs() < 1.0), "the fixture has glyph pixels at the baseline");
}

// ---------------------------------------------------------------- wrapped text

#[test]
fn wrapped_ascii_keeps_the_unshaped_layout() {
    let ctx = ubuntu_context();
    let engine = ubuntu_engine();
    // No joining, bidi or marks: the caller's LayoutJob wrap is bit-identical and stays.
    assert!(engine.wrap(&ctx, &font(14.0), "a plain ascii sentence that has to wrap", Direction::Auto, Color32::BLACK, 40.0).is_none());
    // Explicit line breaks alone do not force the shaped path either.
    assert!(engine.wrap(&ctx, &font(14.0), "first line\nsecond line", Direction::Ltr, Color32::BLACK, 30.0).is_none());
    // A width past the whole paragraph is one line (still the shaped wrap when it needs shaping).
    assert!(engine.wrap(&ctx, &font(14.0), "abc", Direction::Auto, Color32::BLACK, 0.0).is_none());
}

#[test]
fn wrapped_arabic_is_shaped_line_by_line() {
    let text = "مرحبا بالعالم هذا نص عربي طويل";
    let Some((ctx, id, engine)) = covered_context('م', text) else {
        eprintln!("skipped: no installed Arabic face (set CRAFT_FONTS_DIR to test it)");
        return;
    };
    let width = 60.0;
    let lines = engine.wrap(&ctx, &id, text, Direction::Auto, Color32::BLACK, width).expect("Arabic wraps through the shaper");
    assert!(lines.len() > 1, "{} lines", lines.len());
    let mut shaped_lines = 0;
    for line in &lines {
        match &line.shaped {
            Some(shaped) => {
                shaped_lines += 1;
                assert_eq!(shaped.base_direction, Direction::Rtl);
            }
            // A break can leave a line of ASCII only (a space, a number), which the fast path
            // draws identically; that is not a shaping failure.
            None => assert!(line.galley.text().is_ascii(), "{:?} was not shaped", line.galley.text()),
        }
        // A line fits the width, or holds one unbreakable cluster wider than it.
        assert!(line.width <= width + 32.0, "line is {} pt for a {width} pt column", line.width);
    }
    assert!(shaped_lines > 0, "no line went through the shaper");
    // The lines cover the paragraph: no character lost, none repeated (the source text is kept by
    // each line's galley, and a break keeps its space on the previous line).
    let joined: String = lines.iter().map(|l| l.galley.text().to_string()).collect();
    assert_eq!(joined, text);
}

#[test]
fn a_cjk_paragraph_breaks_between_characters() {
    let text = "中文字符测试中文字符测试";
    let Some((ctx, id, engine)) = covered_context('中', text) else {
        eprintln!("skipped: no installed CJK face (set CRAFT_FONTS_DIR to test it)");
        return;
    };
    // 32 pt characters in a 48 pt column: one glyph per line, more than three lines.
    let lines = engine.wrap(&ctx, &id, text, Direction::Auto, Color32::BLACK, 48.0).expect("CJK wraps through the shaper");
    assert!(lines.len() >= 3, "{} lines", lines.len());
    for line in &lines {
        assert!(line.width <= 48.0 + 32.0, "line is {} pt", line.width);
    }
    let joined: String = lines.iter().map(|l| l.galley.text().to_string()).collect();
    assert_eq!(joined, text);
    // An explicit break is kept as its own line, even where the paragraph would fit.
    let two = engine.wrap(&ctx, &id, "中文\n字", Direction::Auto, Color32::BLACK, 1000.0).expect("shaped");
    assert_eq!(two.len(), 2);
    assert_eq!(two[0].galley.text(), "中文");
    assert_eq!(two[1].galley.text(), "字");
}

#[test]
fn numbers_need_no_shaping_even_in_a_right_to_left_paragraph() {
    // Gaps §30: a right-to-left sheet of numbers paid 14 µs a cell and 2.4 ms of a 1.5 ms scrolling
    // frame for shaping lines that an RTL base direction cannot reorder. UBA W4/W5 fold a single
    // ES/CS between two EN into EN, so these are one number run and draw exactly as the unshaped
    // galley has them — "1-2" must not come back as "2-1".
    for digits in ["1", "42", "1,234", "1,234.56", "2026-11-26", "1/2", "12:30", "3.5-4"] {
        assert!(!needs_shaping(digits, Direction::Rtl), "{digits}");
        assert!(!needs_shaping(digits, Direction::Auto), "{digits}");
    }
    // Not one number run: a space between two numbers takes the paragraph direction (it moves), a
    // trailing or leading separator sits at the line's edge (L1 moves it), and a sign, a currency
    // symbol, a percent or a bracket is a neutral that can be reordered — all keep the shaper.
    for shaped in ["1 2", "1-", "-1", "1.", "+1", "1,2,", "1,,2", "$1", "50%", "(1)", "1 234.5", "١٢٣"] {
        assert!(needs_shaping(shaped, Direction::Rtl), "{shaped}");
    }
    // A plain left-to-right sheet still takes the unshaped fast path for all of them.
    assert!(!needs_shaping("1-2", Direction::Auto));
}
/// A cell's line is placed by its **ink**, not by the cell font's ascent and descent and not by
/// the galley's box. A CJK face puts its ink *above* the box the Latin font sized (13 px over a
/// baseline the Latin box had 11 px over), so box- or baseline-placing left Chinese text touching
/// the top of the row and clipped in a short one. Both lines' ink now ends on the same bottom edge,
/// which is what WPS shows.
#[test]
fn a_cjk_line_and_a_latin_line_sit_in_the_same_box() {
    use cella_engine::model::VAlign;
    // The same two calls the app makes at start: discover the installed faces, then install the
    // families that chain them.
    crate::fonts::catalog();
    let ctx = egui::Context::default();
    crate::SheetApp::setup_context_for_language(&ctx, false, crate::i18n::Language::En);
    // The atlas exists only after a pass, as in the app.
    let mut first = ctx.run_ui(Default::default(), |_ui| {});
    first.textures_delta.clear();
    let family = crate::theme::cell_family("Calibri", false, false);
    let font = FontId::new(14.67, family);
    let engine = GridText::new();
    if cella_engine::core::fonts::resolve_for_char('查').is_err() {
        eprintln!("skipped: no CJK face on this machine");
        return;
    }
    let latin = engine.line(&ctx, &font, "Query", Direction::Auto, Color32::BLACK);
    let cjk = engine.line(&ctx, &font, "查询状态", Direction::Auto, Color32::BLACK);
    let cell_h = cell_line_height(&ctx, &font);
    // epaint rounds a row to whole pixels, so the two may differ by a fraction of one.
    assert!((cjk.height() - latin.height()).abs() < 0.5, "one row height for both scripts: {} vs {}", cjk.height(), latin.height());
    assert!((cjk.height() - cell_h).abs() < 0.5, "and it is the cell font's box: {} vs {cell_h}", cjk.height());
    let rect = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(120.0, 20.0));
    let bottom = rect.bottom() - 0.5;
    let place = |line: &Line| {
        let ink = galley_ink(&line.galley);
        let y = crate::grid::cell_text_y(VAlign::Bottom, rect, ink, 1.0);
        (y + ink.1, y + galley_baseline(&line.galley))
    };
    let (ink_bottom_latin, b_latin) = place(&latin);
    let (ink_bottom_cjk, b_cjk) = place(&cjk);
    assert!((ink_bottom_latin - bottom).abs() < 0.5, "the Latin ink ends at the bottom edge: {ink_bottom_latin}");
    assert!((ink_bottom_cjk - bottom).abs() < 0.5, "and so does the CJK one: {ink_bottom_cjk}");
    assert!(b_cjk >= b_latin - 0.5, "the CJK baseline sits no higher than the Latin one: {b_cjk} vs {b_latin}");
}

/// A wrapped CJK paragraph spaces its lines by the cell font's row height, the same box a Latin
/// paragraph gets. epaint would otherwise take the row from the fallback face, and a Chinese
/// paragraph would be ~40 % airier than the same text in Excel.
#[test]
fn a_wrapped_cjk_paragraph_uses_the_cell_fonts_line_height() {
    crate::fonts::catalog();
    let ctx = egui::Context::default();
    crate::SheetApp::setup_context_for_language(&ctx, false, crate::i18n::Language::En);
    let mut first = ctx.run_ui(Default::default(), |_ui| {});
    first.textures_delta.clear();
    if cella_engine::core::fonts::resolve_for_char('查').is_err() {
        eprintln!("skipped: no CJK face on this machine");
        return;
    }
    let font = FontId::new(14.67, crate::theme::cell_family("Calibri", false, false));
    let engine = GridText::new();
    let h = cell_line_height(&ctx, &font);
    let text = "简体中文输入法与字体排版的一段比较长的说明文字，用来检查换行之后的行距是否按单元格字体的行高排。";
    let lines = engine.wrap(&ctx, &font, text, Direction::Auto, Color32::BLACK, 120.0).expect("a shaped wrap");
    assert!(lines.len() > 1, "the text wraps: {}", lines.len());
    for line in &lines {
        assert!((line.height() - h).abs() < 0.5, "each line is one cell row tall: {} vs {h}", line.height());
    }
}
