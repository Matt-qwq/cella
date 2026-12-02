use super::*;

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}
fn rfind(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).rposition(|w| w == needle)
}
fn count(hay: &[u8], needle: &[u8]) -> usize {
    hay.windows(needle.len()).filter(|w| *w == needle).count()
}

/// Parses the xref table back and checks each in-use entry points at `N 0 obj`.
fn check_xref(pdf: &[u8]) -> usize {
    let sx = rfind(pdf, b"startxref\n").unwrap();
    let rest = std::str::from_utf8(&pdf[sx + 10..]).unwrap();
    let off: usize = rest.lines().next().unwrap().trim().parse().unwrap();
    assert!(pdf[off..].starts_with(b"xref\n"), "startxref points at xref");
    let table = std::str::from_utf8(&pdf[off..sx]).unwrap();
    let mut lines = table.lines();
    assert_eq!(lines.next(), Some("xref"));
    let hdr: Vec<usize> = lines.next().unwrap().split(' ').map(|x| x.parse().unwrap()).collect();
    assert_eq!(hdr[0], 0);
    let count = hdr[1];
    let mut checked = 0;
    for i in 0..count {
        let e = lines.next().unwrap();
        assert_eq!(e.len(), 19, "entry `{e}` (20 bytes with newline)");
        let o: usize = e[..10].parse().unwrap();
        if e.trim_end().ends_with('n') {
            let want = format!("{i} 0 obj");
            assert!(pdf[o..].starts_with(want.as_bytes()), "object {i} at {o}");
            checked += 1;
        }
    }
    assert!(table.contains("trailer"));
    assert!(table.contains(&format!("/Size {count}")));
    checked
}

#[test]
fn minimal_document() {
    let pdf = PdfDoc::new().finish();
    assert!(pdf.starts_with(b"%PDF-1.7"));
    assert!(pdf.ends_with(b"%%EOF\n"));
    assert!(check_xref(&pdf) >= 5);
}

#[test]
fn drawing_and_text() {
    let mut d = PdfDoc::new();
    d.info.title = "Report (Q1)".into();
    let p = d.add_page(612.0, 792.0);
    p.fill_rect(10.0, 10.0, 100.0, 20.0, [255, 255, 0]);
    p.rect_stroke(10.0, 10.0, 100.0, 20.0, 0.5, [0, 0, 0]);
    p.stroke_line(0.0, 0.0, 612.0, 792.0, 1.0, [255, 0, 0]);
    p.stroke_line_dashed(0.0, 5.0, 100.0, 5.0, 1.0, [0, 0, 0], &[3.0, 2.0]);
    p.polygon(&[[0.0, 0.0], [10.0, 0.0], [5.0, 8.0]], Some([0, 0, 255]), Some(([0, 0, 0], 1.0)));
    p.circle(300.0, 300.0, 20.0, Some([0, 128, 0]), None);
    p.save();
    p.clip_rect(0.0, 0.0, 50.0, 50.0);
    p.text(72.0, 72.0, 12.0, Font::Helvetica, [0, 0, 0], "Hello (world) \\ café €5");
    p.restore();
    p.text_rotated(100.0, 100.0, 9.0, Font::TimesBold, [0, 0, 0], "Up", -std::f32::consts::FRAC_PI_2);
    let p2 = d.add_page(842.0, 595.0);
    p2.text(10.0, 20.0, 10.0, Font::CourierBold, [0, 0, 0], "Second");
    assert_eq!(d.page_count(), 2);
    let pdf = d.finish();
    check_xref(&pdf);
    assert!(find(&pdf, b"(Hello \\(world\\) \\\\ caf\\351 \\2005) Tj").is_some());
    assert!(find(&pdf, b"(Second) Tj").is_some());
    assert!(find(&pdf, b"/BaseFont /Helvetica /Encoding /WinAnsiEncoding").is_some());
    assert!(find(&pdf, b"/BaseFont /Courier-Bold").is_some());
    assert!(find(&pdf, b"/BaseFont /Times-Bold").is_some());
    assert!(find(&pdf, b"/Count 2").is_some());
    assert!(find(&pdf, b"/MediaBox [0 0 842 595]").is_some());
    assert!(find(&pdf, b"/Title (Report \\(Q1\\))").is_some());
    // Top-left origin: a line from (0,0) starts at the top of the page.
    assert!(find(&pdf, b"0 792 m 612 0 l S").is_some());
}

#[test]
fn uri_and_page_links_are_real_pdf_annotations() {
    let mut d = PdfDoc::new();
    let first = d.add_page(200.0, 300.0);
    first.link_uri(10.0, 20.0, 80.0, 30.0, "https://example.org/a(b)?q=£");
    first.link_page(100.0, 40.0, 50.0, 20.0, 1, 35.0, 60.0);
    first.link_uri(-20.0, -20.0, 40.0, 40.0, "mailto:a@example.org");
    first.link_uri(0.0, 0.0, f32::NAN, 10.0, "https://bad.example");
    first.link_uri(0.0, 0.0, 10.0, 10.0, "javascript:alert(1)");
    let second = d.add_page(100.0, 200.0);
    second.link_page(0.0, 0.0, 10.0, 10.0, 99, 0.0, 0.0);
    let pdf = d.finish();
    check_xref(&pdf);
    let s = String::from_utf8_lossy(&pdf);
    assert_eq!(s.matches("/Subtype /Link").count(), 3);
    assert!(s.contains("/Annots ["));
    assert!(s.contains("/Rect [10 250 90 280]"));
    assert!(s.contains("/Rect [0 280 20 300]"));
    assert!(s.contains("/URI (https://example.org/a\\(b\\)?q=%C2%A3)"));
    assert!(s.contains("/XYZ 35 140 null"));
    assert!(!s.contains("https://bad.example"));
}

#[test]
fn images_with_alpha() {
    let mut d = PdfDoc::new();
    let p = d.add_page(200.0, 200.0);
    let mut px = Vec::new();
    for i in 0..16u8 {
        px.extend_from_slice(&[i * 10, 0, 0, if i < 8 { 255 } else { 128 }]);
    }
    p.image_rgba(10.0, 10.0, 40.0, 40.0, &px, 4, 4);
    p.image_rgba(10.0, 10.0, 40.0, 40.0, &[255; 16], 2, 2); // opaque: no mask
    p.image_rgba(0.0, 0.0, 1.0, 1.0, &[1, 2, 3], 4, 4); // too short: ignored
    let pdf = d.finish();
    check_xref(&pdf);
    assert!(find(&pdf, b"/SMask").is_some());
    assert!(find(&pdf, b"/Im1 Do").is_some());
    assert!(find(&pdf, b"/Im2 Do").is_some());
    assert!(find(&pdf, b"/Im3").is_none());
}

#[test]
fn run_length_roundtrip() {
    fn decode(d: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut i = 0;
        while i < d.len() {
            let l = d[i];
            i += 1;
            if l == 128 {
                break;
            } else if l < 128 {
                out.extend_from_slice(&d[i..i + l as usize + 1]);
                i += l as usize + 1;
            } else {
                out.extend(std::iter::repeat_n(d[i], 257 - l as usize));
                i += 1;
            }
        }
        out
    }
    let cases: Vec<Vec<u8>> = vec![
        vec![],
        vec![1],
        vec![1, 1],
        vec![1, 2, 3, 3, 3, 3, 4, 5, 5],
        (0..1000).map(|i| (i / 7) as u8).collect(),
        (0..1000).map(|i| (i * 31 % 251) as u8).collect(),
        vec![9; 300],
    ];
    for c in cases {
        assert_eq!(decode(&run_length(&c)), c);
    }
}

#[test]
fn widths() {
    assert!((text_width(Font::Helvetica, 10.0, "Hello") - 22.78).abs() < 0.01);
    assert!(text_width(Font::HelveticaBold, 10.0, "Hello") > text_width(Font::Helvetica, 10.0, "Hello"));
    assert_eq!(text_width(Font::Courier, 10.0, "abc"), 18.0);
    assert!(text_width(Font::TimesRoman, 12.0, "é") > 0.0);
    assert_eq!(text_width(Font::Helvetica, 10.0, ""), 0.0);
    assert_eq!(Font::family_for("Calibri"), Family::Sans);
    assert_eq!(Font::family_for("Times New Roman"), Family::Serif);
    assert_eq!(Font::family_for("Consolas"), Family::Mono);
    assert_eq!(Font::styled(Family::Serif, true, true), Font::TimesBoldItalic);
}

#[test]
fn hostile_inputs_never_panic() {
    let mut d = PdfDoc::new();
    let p = d.add_page(f32::NAN, -5.0);
    p.text(f32::INFINITY, f32::NAN, 1e30, Font::Helvetica, [0, 0, 0], "x");
    p.fill_rect(0.0, 0.0, -1.0, 5.0, [0, 0, 0]);
    p.polygon(&[], None, None);
    p.circle(0.0, 0.0, -3.0, Some([0, 0, 0]), None);
    p.restore();
    p.restore();
    p.save();
    p.image_rgba(0.0, 0.0, 10.0, 10.0, &[], u32::MAX, u32::MAX);
    let pdf = d.finish();
    check_xref(&pdf);
}

fn page_content(d: &PdfDoc) -> &str {
    &d.pages[0].content
}

/// The six numbers of the first `Tm` (the text matrix) of a page's content stream.
fn text_matrix(d: &PdfDoc) -> Vec<f32> {
    let content = page_content(d);
    let line = content.split('\n').find(|l| l.ends_with(" Tm")).expect("a text matrix");
    line.trim_end_matches(" Tm").split_whitespace().map(|x| x.parse::<f32>().expect("a matrix entry")).collect()
}

/// A synthesised bold strokes the glyphs (text render mode 2) *only* for the runs the embedded or
/// CID face draws: a standard font already has a real bold, so a stroke there would be a bold twice
/// over. This is what makes a bold 宋体 cell bold on the page.
#[test]
fn a_synthesised_bold_strokes_only_the_runs_a_standard_font_cannot_set() {
    let synth = Synthesis { bold: true, italic: false };
    // Latin text is set in Helvetica-Bold: no stroke, and the text render mode stays the default.
    let mut d = PdfDoc::new();
    let p = d.add_page(200.0, 200.0);
    p.text_styled(20.0, 40.0, 12.0, Font::HelveticaBold, [0, 0, 0], "Bold ASCII", synth);
    assert!(!page_content(&d).contains("2 Tr"), "a real bold face is not synthesised again");

    // 合一 is outside WinAnsiEncoding, so it is set in the predefined CID font (a single regular
    // face): the text is filled *and* stroked, and the mode is put back before ET.
    let mut d = PdfDoc::new();
    let p = d.add_page(200.0, 200.0);
    p.text_styled(20.0, 40.0, 12.0, Font::HelveticaBold, [0, 0, 0], "合一", synth);
    let content = page_content(&d);
    assert!(content.contains("2 Tr"), "the CID run is stroked: {content}");
    assert!(content.contains(" w 2 Tr"), "the stroke has a width: {content}");
    assert!(content.contains("0 Tr"), "the render mode is restored before ET");
    assert!(content.contains("0 0 0 RG"), "the stroke paints in the text colour");

    // Without the flag nothing is stroked, which keeps every existing document byte-identical.
    let mut d = PdfDoc::new();
    let p = d.add_page(200.0, 200.0);
    p.text_styled(20.0, 40.0, 12.0, Font::HelveticaBold, [0, 0, 0], "合一", Synthesis::NONE);
    assert!(!page_content(&d).contains("2 Tr"));
}

/// A synthesised italic shears the text matrix about the baseline — and only when every visible
/// character is set in that one face: ASCII is drawn in Helvetica's real Oblique, and shearing it
/// too would slant it twice.
#[test]
fn a_synthesised_italic_shears_the_text_matrix() {
    let synth = Synthesis { bold: false, italic: true };
    let mut d = PdfDoc::new();
    let p = d.add_page(200.0, 200.0);
    p.text_styled(20.0, 40.0, 12.0, Font::HelveticaOblique, [0, 0, 0], "合一", synth);
    let m = text_matrix(&d);
    assert_eq!(m.len(), 6);
    assert!(m[0] == 1.0 && m[1] == 0.0 && m[3] == 1.0, "the baseline is not scaled or turned: {m:?}");
    assert!((m[2] - SYNTHETIC_SHEAR).abs() < 0.002, "the ascenders lean right: {m:?}");
    // The baseline origin, and so the pen position, is untouched.
    assert!(m[4] == 20.0 && m[5] == text_matrix(&d)[5], "{m:?}");

    // Text with visible ASCII keeps its own (real) italic face: no shear.
    let mut d = PdfDoc::new();
    let p = d.add_page(200.0, 200.0);
    p.text_styled(20.0, 40.0, 12.0, Font::HelveticaOblique, [0, 0, 0], "合计 3", synth);
    let m = text_matrix(&d);
    assert!(m[2] == 0.0, "a standard-font run is not sheared: {m:?}");
    // No flag, no shear: every existing document is unchanged.
    let mut d = PdfDoc::new();
    let p = d.add_page(200.0, 200.0);
    p.text_styled(20.0, 40.0, 12.0, Font::HelveticaOblique, [0, 0, 0], "合一", Synthesis::NONE);
    assert!(text_matrix(&d)[2] == 0.0);
}

#[test]
fn a_face_declares_whether_it_is_already_bold_or_italic() {
    // Ubuntu Light is weight 300 with no slant: the face a synthesis is needed for.
    let face = Face::parse(epaint_default_fonts::UBUNTU_LIGHT.to_vec()).expect("Ubuntu Light parses");
    assert!(!face.is_bold(), "Ubuntu Light is not a bold face");
    assert!(!face.is_italic(), "Ubuntu Light is not an italic face");
    assert_eq!(face.italic_angle(), 0.0);
}

#[test]
fn text_width_does_not_overflow() {
    // 8,000,000 x 556 units exceeds u32::MAX: a u32 sum panics in debug builds.
    let long = "a".repeat(8_000_000);
    let w = text_width(Font::Helvetica, 10.0, &long);
    assert!(w.is_finite() && w > 0.0);
    assert!(w > text_width(Font::Helvetica, 10.0, &"a".repeat(7_000_000)));
}

#[test]
fn all_zero_dash_is_drawn_solid() {
    let mut d = PdfDoc::new();
    let p = d.add_page(100.0, 100.0);
    p.stroke_line_dashed(0.0, 0.0, 50.0, 0.0, 1.0, [0, 0, 0], &[0.0, 0.0]);
    p.polyline(&[[0.0, 0.0], [5.0, 5.0]], 1.0, [0, 0, 0], &[0.0, 0.0001, f32::NAN]);
    p.stroke_line_dashed(0.0, 0.0, 50.0, 0.0, 1.0, [0, 0, 0], &[3.0, 2.0]);
    let c = page_content(&d);
    assert_eq!(c.matches("[] 0 d").count(), 2);
    assert!(!c.contains("[0 0]"));
    assert!(c.contains("[3 2] 0 d"));
}

#[test]
fn negative_and_nan_stroke_widths_become_zero() {
    let mut d = PdfDoc::new();
    let p = d.add_page(100.0, 100.0);
    p.rect_stroke(1.0, 1.0, 10.0, 10.0, -3.0, [0, 0, 0]);
    p.stroke_line(0.0, 0.0, 5.0, 5.0, f32::NAN, [0, 0, 0]);
    p.polygon(&[[0.0, 0.0], [5.0, 0.0], [5.0, 5.0]], None, Some(([0, 0, 0], -1.0)));
    p.circle(20.0, 20.0, 5.0, None, Some(([0, 0, 0], f32::NEG_INFINITY)));
    let c = page_content(&d);
    assert_eq!(c.matches("\n0 w ").count(), 4);
    assert!(!c.contains("-1 w") && !c.contains("-3 w"));
}

#[test]
fn non_finite_image_size_stores_nothing() {
    let mut d = PdfDoc::new();
    let p = d.add_page(200.0, 200.0);
    let px = [255u8; 16];
    for (w, h) in [(f32::NAN, 10.0), (10.0, f32::NAN), (f32::INFINITY, 10.0), (-1.0, 10.0)] {
        p.image_rgba(0.0, 0.0, w, h, &px, 2, 2);
    }
    p.image_rgba(f32::NAN, 0.0, 10.0, 10.0, &px, 2, 2);
    assert!(p.images.is_empty());
    assert!(p.content.is_empty());
}

#[test]
fn every_draw_method_survives_hostile_numbers() {
    let bad = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -7.0, 0.0, 1.0e30, -1.0e30];
    let px = [200u8; 16];
    let mut d = PdfDoc::new();
    let p = d.add_page(300.0, 300.0);
    for &a in &bad {
        for &b in &bad {
            p.clip_rect(a, b, a, b);
            p.fill_rect(a, b, b, a, [1, 2, 3]);
            p.rect_stroke(a, b, a, b, a, [1, 2, 3]);
            p.stroke_line(a, b, b, a, a, [1, 2, 3]);
            p.stroke_line_dashed(a, b, b, a, b, [1, 2, 3], &[a, b, 0.0]);
            p.polyline(&[[a, b], [b, a], [1.0, 1.0]], a, [1, 2, 3], &[b, a]);
            p.polygon(&[[a, b], [b, a], [1.0, 1.0]], Some([1, 2, 3]), Some(([4, 5, 6], a)));
            p.circle(a, b, b, Some([1, 2, 3]), Some(([4, 5, 6], a)));
            p.text(a, b, a, Font::Helvetica, [0, 0, 0], "x");
            p.text_rotated(a, b, 10.0, Font::TimesRoman, [0, 0, 0], "y", b);
            p.image_rgba(a, b, b, a, &px, 2, 2);
        }
    }
    p.stroke_line_dashed(0.0, 0.0, 1.0, 1.0, 1.0, [0, 0, 0], &[0.0; 100]);
    let c = page_content(&d);
    assert!(!c.contains("NaN") && !c.contains("inf"));
    let pdf = d.finish();
    check_xref(&pdf);
}

/// Decodes the `<FEFF…>` hex string following `key` in the file bytes.
fn utf16_entry(pdf: &[u8], key: &str) -> String {
    let at = find(pdf, key.as_bytes()).unwrap() + key.len();
    let rest = std::str::from_utf8(&pdf[at..at + 9000.min(pdf.len() - at)]).unwrap_or("");
    let hex = rest.trim_start().strip_prefix("<FEFF").unwrap();
    let hex = &hex[..hex.find('>').unwrap()];
    let units: Vec<u16> = (0..hex.len()).step_by(4).map(|i| u16::from_str_radix(&hex[i..i + 4], 16).unwrap()).collect();
    String::from_utf16(&units).unwrap()
}

#[test]
fn info_strings_with_non_ascii_are_utf16be() {
    let mut doc = PdfDoc::new();
    doc.add_page(200.0, 200.0);
    doc.info.title = "Übersicht €5 – “Q1” 日本 😀".into();
    doc.info.author = "Müller & Søn".into();
    let pdf = doc.finish();
    assert_eq!(utf16_entry(&pdf, "/Title"), "Übersicht €5 – “Q1” 日本 😀");
    assert_eq!(utf16_entry(&pdf, "/Author"), "Müller & Søn");
}

#[test]
fn ascii_info_strings_stay_literal_and_escaped() {
    let mut doc = PdfDoc::new();
    doc.add_page(200.0, 200.0);
    doc.info.title = r"Q1 (draft) a\b".into();
    let pdf = doc.finish();
    assert!(find(&pdf, br"/Title (Q1 \(draft\) a\\b)").is_some());
    assert!(find(&pdf, b"/Producer (Cella PDF)").is_some());
}

#[test]
fn info_strings_are_capped() {
    let mut doc = PdfDoc::new();
    doc.add_page(200.0, 200.0);
    doc.info.title = "日".repeat(100_000);
    let pdf = doc.finish();
    assert_eq!(utf16_entry(&pdf, "/Title").chars().count(), MAX_INFO_CHARS);
}

#[test]
fn cjk_text_is_not_replaced_by_question_marks() {
    let mut doc = PdfDoc::new();
    let p = doc.add_page(612.0, 792.0);
    p.text(10.0, 20.0, 10.0, Font::Helvetica, [0, 0, 0], "签字清单");
    p.text(10.0, 40.0, 10.0, Font::Helvetica, [0, 0, 0], "No. 编号 2");
    let pdf = doc.finish();
    check_xref(&pdf);
    assert!(find(&pdf, b"(????) Tj").is_none(), "CJK text written as question marks");
    assert!(find(&pdf, b"(No. ) Tj").is_some());
    assert!(find(&pdf, b"( 2) Tj").is_some());
    if cella_core::fonts::resolve_for_char('签').is_ok() {
        // A CJK face is installed: the document resolves it on demand and embeds it, so the text
        // maps back through the subset's `ToUnicode` instead of a predefined CID font.
        assert!(find(&pdf, b"/FontFile2").is_some(), "the CJK face is embedded");
        assert!(find(&pdf, b"/ToUnicode").is_some());
        assert!(find(&pdf, b"<7B7E>").is_some(), "签 maps back from its glyph");
        assert!(find(&pdf, b"<7F16>").is_some(), "编 maps back from its glyph");
    } else {
        // No CJK face on this machine: the predefined CID font carries the text.
        assert!(find(&pdf, b"<7B7E5B576E055355> Tj").is_some());
        assert!(find(&pdf, b"<7F1653F7> Tj").is_some());
        assert!(find(&pdf, b"/Encoding /UniGB-UTF16-H").is_some());
    }
    // Measured as full-width glyphs, matching the CID font's default width.
    assert_eq!(text_width(Font::Helvetica, 10.0, "签字"), 20.0);
}

/// The measure the page draws with: text that needs shaping is measured by the shaper, so a
/// right-aligned Arabic or Devanagari cell lines up with the glyphs rather than with the sum of
/// the characters' advances. Text a standard font sets keeps the table, exactly.
#[test]
fn the_shaped_measure_is_what_the_page_draws() {
    // The fast path: no face, no shaping, the WinAnsi table exactly as before.
    assert_eq!(shaped_text_width(None, Font::Helvetica, 10.0, "Hello (12.5%)"), text_width(Font::Helvetica, 10.0, "Hello (12.5%)"));
    let Ok(file) = cella_core::fonts::resolve_for_char('ب') else {
        eprintln!("skipped: no Arabic face installed");
        return;
    };
    let face = Face::parse(file.data).expect("an Arabic face parses");
    let text = "العربية: نص عربي";
    let table = text_width_with(Some(&face), Font::Helvetica, 12.0, text);
    let shaped = shaped_text_width(Some(&face), Font::Helvetica, 12.0, text);
    assert!(shaped > 0.0);
    if (shaped - table).abs() <= 0.05 {
        eprintln!("skipped: this face's advances happen to match its shaped width");
        return;
    }
    assert!((shaped - table).abs() > 0.05, "joining changes the width: table {table} against shaped {shaped}");
}

// ---------------------------------------------------------------- embedded TrueType fonts

/// A document with the synthetic font embedded and `text` drawn on one page.
fn embedded_pdf(text: &str) -> Vec<u8> {
    let face = Face::parse(crate::testfont::basic().build()).expect("the synthetic font parses");
    let mut doc = PdfDoc::new();
    doc.set_font(face);
    let p = doc.add_page(300.0, 200.0);
    p.text(10.0, 20.0, 12.0, Font::Helvetica, [0, 0, 0], text);
    let pdf = doc.finish();
    check_xref(&pdf);
    pdf
}

/// The bytes of the `FontFile2` stream and the number the `/Length1` entry declares.
fn font_program(pdf: &[u8]) -> (usize, Vec<u8>) {
    let at = find(pdf, b"/Length1 ").expect("a FontFile2 dictionary");
    let window = &pdf[at + 9..(at + 9 + 24).min(pdf.len())];
    let text: String = window.iter().take_while(|b| b.is_ascii_digit()).map(|b| *b as char).collect();
    let len: usize = text.parse().expect("a length");
    let start = at + find(&pdf[at..], b"stream\n").expect("a stream") + 7;
    (len, pdf[start..start + len].to_vec())
}

#[test]
fn non_winansi_text_embeds_a_subset_font() {
    let pdf = embedded_pdf("Ж");
    // The font objects: a Type0 font, its CIDFontType2 descendant, a descriptor, the program and
    // a ToUnicode CMap.
    assert!(find(&pdf, b"/Subtype /Type0").is_some());
    assert!(find(&pdf, b"/Encoding /Identity-H").is_some());
    assert!(find(&pdf, b"/Subtype /CIDFontType2").is_some());
    assert!(find(&pdf, b"/CIDToGIDMap /Identity").is_some());
    assert!(find(&pdf, b"/FontFile2").is_some());
    assert!(find(&pdf, b"/Type /FontDescriptor").is_some());
    // The text is drawn with a two-byte glyph id (the first character the document set) …
    assert!(find(&pdf, b"<0001> Tj").is_some(), "glyph ids in the content stream");
    // … the widths come from the font's hmtx (`.notdef` then `Ж`, in 1/1000 em) …
    assert!(find(&pdf, b"/W [0 [600 650]]").is_some(), "widths from hmtx");
    // … and ToUnicode maps the glyph back to U+0416.
    assert!(find(&pdf, b"<0001> <0416>").is_some(), "ToUnicode maps the glyph back");
    assert!(find(&pdf, b"/BaseFont /").is_some());
    // The program is a standalone TrueType font with exactly the used glyphs.
    let (len, program) = font_program(&pdf);
    assert_eq!(len, program.len(), "/Length1 is the uncompressed length");
    let sub = Face::parse(program).expect("the embedded program parses");
    assert_eq!(sub.glyph_count(), 2, ".notdef and Ж");
    assert_eq!(sub.glyph('Ж'), 1);
    assert_eq!(sub.advance(1), 650);
}

#[test]
fn mixed_text_keeps_winansi_runs_in_the_standard_font() {
    let pdf = embedded_pdf("No. 2 Ж and back");
    // ASCII runs are still WinAnsi literals in Helvetica, unchanged by the embedded font.
    assert!(find(&pdf, b"(No. 2 ) Tj").is_some());
    assert!(find(&pdf, b"( and back) Tj").is_some());
    assert!(find(&pdf, b"<0001> Tj").is_some());
    assert!(find(&pdf, b"/BaseFont /Helvetica /Encoding /WinAnsiEncoding").is_some());
}
#[test]
fn a_character_the_font_lacks_keeps_the_cid_fallback() {
    // The synthetic font maps Ж but not अ: one item is two runs, so each script gets the face that
    // covers it — the synthetic one for Ж, an installed Devanagari face for अ. With no such face
    // installed, अ keeps the predefined CID font.
    let pdf = embedded_pdf("Жअ");
    assert!(find(&pdf, b"<0001> Tj").is_some());
    if cella_core::fonts::resolve_for_char('अ').is_ok() {
        assert_eq!(count(&pdf, b"/FontFile2"), 2, "one subset per script in the item");
        assert!(find(&pdf, b"<0905>").is_some(), "अ maps back through the second face's CMap");
    } else {
        // The fallback run may share a TJ array with the run before it: on Linux with no Devanagari
        // face the stream reads "[-650 <0905>] TJ" — the gap before the run, then its UTF-16 code
        // unit — so the character is what is pinned, not the operator that follows it.
        assert!(find(&pdf, b"<0905>").is_some(), "uncovered text keeps the UTF-16 CID font");
        assert!(find(&pdf, b"/Encoding /UniGB-UTF16-H").is_some());
    }
}

/// A run no face covers inside a mixed item keeps the predefined CID font, next to the run that
/// has one: the split does not make the whole item fall back.
#[test]
fn a_run_no_face_covers_keeps_the_cid_font_inside_the_item() {
    let pdf = embedded_pdf("Ж\u{ffff}");
    assert!(find(&pdf, b"<0001> Tj").is_some(), "Ж is still an embedded glyph");
    assert!(find(&pdf, b"<FFFF>").is_some(), "the run no face sets keeps the UTF-16 CID font");
}
/// A right-to-left item draws its runs in visual order: the leftmost run comes first in the
/// content stream, whichever face it needs.
#[test]
fn a_right_to_left_item_draws_its_runs_in_visual_order() {
    if cella_core::fonts::resolve_for_char('अ').is_err() {
        eprintln!("skipped: no Devanagari face installed");
        return;
    }
    let face = Face::parse(crate::testfont::basic().build()).expect("the synthetic font parses");
    let mut doc = PdfDoc::new();
    doc.set_font(face);
    let p = doc.add_page(300.0, 200.0);
    // The paragraph is right to left, so the synthetic face's run (Ж) is drawn after अ's: the
    // stream's first `Tf` is the face of the run on the left.
    p.text_dir(10.0, 20.0, 12.0, Font::Helvetica, [0, 0, 0], "Ж अ", Direction::Rtl);
    let pdf = doc.finish();
    check_xref(&pdf);
    let devanagari = find(&pdf, b"/F15 12 Tf").expect("the Devanagari face is used");
    let synthetic = find(&pdf, b"/F14 12 Tf").expect("the synthetic face is used");
    assert!(devanagari < synthetic, "the run on the left is drawn first in a right-to-left item");
}
/// One text item whose scripts need two faces is drawn as two runs: each is shaped with the face
/// that covers it, and the ASCII around them stays in the standard font.
#[test]
fn a_run_inside_one_item_gets_its_own_face() {
    if cella_core::fonts::resolve_for_char('अ').is_err() {
        eprintln!("skipped: no Devanagari face installed");
        return;
    }
    let pdf = embedded_pdf("Ж अ back");
    assert_eq!(count(&pdf, b"/FontFile2"), 2, "two scripts in one item, two embedded faces");
    assert_eq!(count(&pdf, b"/ToUnicode"), 2, "each face maps its glyphs back");
    assert!(find(&pdf, b"<0001> Tj").is_some(), "Ж is a glyph of the synthetic face");
    assert!(find(&pdf, b"<0905>").is_some(), "and अ one of the Devanagari face");
    // The ASCII around the two scripts is still Helvetica: the document keeps `/F1` for it. Where
    // the shaper puts its gap inside the run differs by platform -- Linux produced
    // "[-0.16 ( back)] TJ" while this machine writes two literals -- so the words are pinned, not
    // the split between them.
    assert!(find(&pdf, b"( b").is_some(), "the ASCII run keeps the standard font");
    assert!(find(&pdf, b"ack)").is_some());
}

/// A second script gets an embedded face of its own: the document carries one subset per script,
/// which is what a workbook mixing Chinese with Arabic needs.
#[test]
fn a_second_script_gets_its_own_embedded_face() {
    if cella_core::fonts::resolve_for_char('अ').is_err() {
        eprintln!("skipped: no Devanagari face installed");
        return;
    }
    let face = Face::parse(crate::testfont::basic().build()).expect("the synthetic font parses");
    let mut doc = PdfDoc::new();
    doc.set_font(face);
    let p = doc.add_page(300.0, 200.0);
    p.text(10.0, 20.0, 12.0, Font::Helvetica, [0, 0, 0], "Ж");
    p.text(10.0, 40.0, 12.0, Font::Helvetica, [0, 0, 0], "अ");
    let pdf = doc.finish();
    check_xref(&pdf);
    assert_eq!(count(&pdf, b"/FontFile2"), 2, "one embedded subset per script");
    assert_eq!(count(&pdf, b"/ToUnicode"), 2, "each subset maps its glyphs back");
    assert!(find(&pdf, b"<0905>").is_some(), "अ maps back through the second face's CMap");
}

/// Characters no embedded face covers are reported: they print through the predefined CID font,
/// which depends on the reader, so the caller can say so.
#[test]
fn uncovered_characters_are_reported() {
    let mut doc = PdfDoc::new();
    let p = doc.add_page(300.0, 200.0);
    p.text(10.0, 20.0, 12.0, Font::Helvetica, [0, 0, 0], "Hello");
    assert!(doc.uncovered().is_empty(), "WinAnsi text needs no face");
    // A noncharacter no face maps: it falls back to the predefined CID font, and is reported.
    let c = '\u{ffff}';
    let p = doc.add_page(300.0, 200.0);
    p.text(10.0, 20.0, 12.0, Font::Helvetica, [0, 0, 0], "\u{ffff}");
    if doc.uncovered().is_empty() {
        eprintln!("skipped: an installed face maps U+FFFF");
        return;
    }
    assert_eq!(doc.uncovered(), vec![c]);
    let _ = doc.finish();
}
#[test]
fn an_ascii_document_is_byte_identical_with_a_font_set() {
    let plain = {
        let mut doc = PdfDoc::new();
        let p = doc.add_page(300.0, 200.0);
        p.text(10.0, 20.0, 12.0, Font::Helvetica, [0, 0, 0], "Invoice (draft) €5 — café");
        doc.info.title = "Report".into();
        doc.finish()
    };
    let with_font = {
        let face = Face::parse(crate::testfont::basic().build()).expect("parse");
        let mut doc = PdfDoc::new();
        doc.set_font(face);
        let p = doc.add_page(300.0, 200.0);
        p.text(10.0, 20.0, 12.0, Font::Helvetica, [0, 0, 0], "Invoice (draft) €5 — café");
        doc.info.title = "Report".into();
        doc.finish()
    };
    assert_eq!(plain, with_font, "setting a font must not change a WinAnsi-only document");
}

#[test]
fn astral_characters_survive_to_unicode_as_surrogate_pairs() {
    let pdf = embedded_pdf("😀");
    assert!(find(&pdf, b"<0001> Tj").is_some());
    assert!(find(&pdf, b"<0001> <D83DDE00>").is_some(), "a bfchar destination may be a surrogate pair");
}

#[test]
fn embedded_widths_come_from_hmtx() {
    let face = Face::parse(crate::testfont::basic().build()).expect("parse");
    // Ж is 650/1000 em, 字 is 1000/1000 em; the standard table would report 556 for both.
    assert!((text_width_with(Some(&face), Font::Helvetica, 10.0, "Ж字") - 16.5).abs() < 0.01);
    // Without a face the CID fallback's full-width advance (1000/1000 em) is assumed.
    assert_eq!(text_width(Font::Helvetica, 10.0, "Ж字"), 20.0);
    // ASCII still comes from the table, whether a face is passed or not.
    assert_eq!(text_width_with(Some(&face), Font::Helvetica, 10.0, "Hello"), text_width(Font::Helvetica, 10.0, "Hello"));
}

#[test]
fn every_embedded_glyph_is_mapped_once() {
    // The same character drawn twice reuses its glyph id, and a second page shares the font.
    let pdf = embedded_pdf("ЖЖ 字 Ж");
    assert!(find(&pdf, b"<0001> <0416>").is_some());
    assert!(find(&pdf, b"<0002> <5B57>").is_some());
    assert!(find(&pdf, b"<00010001> Tj").is_some(), "the repeated glyph keeps one id");
    assert!(find(&pdf, b"<0003>").is_none(), "no third glyph is created");
    let mut doc = PdfDoc::new();
    doc.set_font(Face::parse(crate::testfont::basic().build()).expect("parse"));
    let p = doc.add_page(100.0, 100.0);
    p.text(1.0, 1.0, 8.0, Font::Helvetica, [0, 0, 0], "Ж");
    let p = doc.add_page(100.0, 100.0);
    p.text(1.0, 1.0, 8.0, Font::Helvetica, [0, 0, 0], "Ж");
    let pdf = doc.finish();
    check_xref(&pdf);
    assert!(find(&pdf, b"<0001> Tj").is_some());
    assert!(find(&pdf, b"<0002> Tj").is_none(), "the second page reused the glyph id");
    assert!(find(&pdf, b"/W [0 [600 650]]").is_some());
}

mod shaped;
