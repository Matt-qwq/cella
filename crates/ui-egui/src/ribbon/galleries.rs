//! The style galleries: table styles, cell styles, and the swatch painting they share.
//!
//! A gallery is a block of fixed swatches under a light group heading (Light / Medium / Dark,
//! Good-Bad-Neutral / Data and Model / …). Each block is laid out as exact-size cells in rows of
//! a fixed count — never as an `egui::Grid`, which measures its content twice and leaves the
//! headings of the first pass painted where the second pass no longer wants them.

use super::controls::act;

use egui::{Align2, Color32, Rect, Stroke, Ui, Vec2, pos2, vec2};
use serde_json::json;

use crate::SheetApp;
use crate::theme;
use crate::widgets::{self, tr};

/// A table-style swatch: as wide as a table's header and three rows, as tall as the five rows the
/// preview paints.
const TABLE_SWATCH: Vec2 = vec2(56.0, 40.0);
/// A cell-style swatch: the width of "40% - Accent1" at 10 px, the height of one row.
const CELL_SWATCH: Vec2 = vec2(84.0, 24.0);
/// The gaps between swatches, both ways. Small: the swatches are the gallery, not the gaps.
const GAP: f32 = 4.0;

/// A gallery of table styles drawn as mini tables.
pub(super) fn table_gallery(app: &mut SheetApp, ui: &mut Ui, cmd: &str) {
    const COLS: usize = 7;
    ui.set_width(COLS as f32 * (TABLE_SWATCH.x + GAP));
    let Some(wb) = app.session.active().map(|d| d.wb.clone()) else { return };
    let current = current_table_style(app);
    for (k, (fam, n)) in [("Light", 21u32), ("Medium", 28), ("Dark", 11)].into_iter().enumerate() {
        widgets::gallery_section(ui, fam, k == 0);
        for start in (1..=n).step_by(COLS) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = vec2(GAP, GAP);
                for i in start..=(start + COLS as u32 - 1).min(n) {
                    let name = format!("TableStyle{fam}{i}");
                    let current = current.as_deref() == Some(name.as_str());
                    let resp = widgets::gallery_cell(ui, TABLE_SWATCH, &name, current, |ui, r| paint_table_swatch(ui, r, &wb, &name));
                    if resp.on_hover_text(&name).clicked() {
                        act(app, cmd, json!({"style": name}));
                        ui.close();
                    }
                }
            });
            ui.add_space(GAP);
        }
    }
}

/// The five-row preview inside a table-style swatch: the header band, alternating body rows, and
/// three short dashes a row where the text would be.
pub(super) fn paint_table_swatch(ui: &Ui, r: Rect, wb: &cella_engine::model::Workbook, style: &str) {
    let lk = cella_engine::tables::look(style);
    let res = |c: Option<cella_engine::model::Color>| c.and_then(|c| c.resolve(&wb.theme)).map(theme::color32);
    let p = ui.painter();
    p.rect_filled(r, 0.0, Color32::WHITE);
    let rows = 5;
    let rh = r.height() / rows as f32;
    for i in 0..rows {
        let rr = Rect::from_min_size(pos2(r.left(), r.top() + i as f32 * rh), vec2(r.width(), rh));
        let fill = if i == 0 {
            res(lk.header_fill)
        } else if i % 2 == 1 {
            res(lk.band_fill)
        } else {
            res(lk.body_fill)
        };
        if let Some(f) = fill {
            p.rect_filled(rr, 0.0, f);
        }
        if let Some(l) = res(lk.line) {
            p.line_segment([rr.left_bottom(), rr.right_bottom()], Stroke::new(1.0, l));
        }
        // The dashes stand in for the text: brighter in the header, where the style's font colour
        // is the thing being shown.
        let dash = if i == 0 { res(Some(lk.header_font)).unwrap_or(Color32::BLACK) } else { Color32::from_gray(165) };
        for k in 0..3 {
            let x = rr.left() + 4.0 + k as f32 * (r.width() - 8.0) / 3.0;
            p.line_segment([pos2(x, rr.center().y), pos2(x + 9.0, rr.center().y)], Stroke::new(1.0, dash));
        }
    }
}

pub(super) fn cell_style_gallery(app: &mut SheetApp, ui: &mut Ui) {
    const COLS: usize = 6;
    ui.set_width(COLS as f32 * (CELL_SWATCH.x + GAP));
    let Some(wb) = app.session.active().map(|d| d.wb.clone()) else { return };
    let current = current_cell_style(app, &wb);
    let groups: &[(&str, &[&str])] = &[
        ("Good, Bad and Neutral", &["Normal", "Bad", "Good", "Neutral"]),
        ("Data and Model", &["Calculation", "Check Cell", "Explanatory Text", "Input", "Linked Cell", "Note", "Output", "Warning Text"]),
        ("Titles and Headings", &["Heading 1", "Heading 2", "Heading 3", "Heading 4", "Title", "Total"]),
        (
            "Themed Cell Styles",
            &[
                "20% - Accent1",
                "20% - Accent2",
                "20% - Accent3",
                "20% - Accent4",
                "20% - Accent5",
                "20% - Accent6",
                "40% - Accent1",
                "40% - Accent2",
                "40% - Accent3",
                "40% - Accent4",
                "40% - Accent5",
                "40% - Accent6",
                "60% - Accent1",
                "60% - Accent2",
                "60% - Accent3",
                "60% - Accent4",
                "60% - Accent5",
                "60% - Accent6",
                "Accent1",
                "Accent2",
                "Accent3",
                "Accent4",
                "Accent5",
                "Accent6",
            ],
        ),
        ("Number Format", &["Comma", "Comma [0]", "Currency", "Currency [0]", "Percent"]),
    ];
    for (k, (g, names)) in groups.iter().enumerate() {
        widgets::gallery_section(ui, g, k == 0);
        for start in (0..names.len()).step_by(COLS) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = vec2(GAP, GAP);
                for n in &names[start..(start + COLS).min(names.len())] {
                    let st = cella_engine::cmd::format::builtin_cell_style(n, &wb.theme).unwrap_or_default();
                    let on = current.as_deref() == Some(*n);
                    let resp = widgets::gallery_cell(ui, CELL_SWATCH, n, on, |ui, r| paint_cell_swatch(ui, r, &wb, n, &st));
                    if resp.on_hover_text(tr(ui, n)).clicked() {
                        act(app, "home.cellStyle", json!({"name": n}));
                        ui.close();
                    }
                }
            });
            ui.add_space(GAP);
        }
    }
}

/// One cell-style swatch: the style's fill, its bottom rule, and its name in the style's own font,
/// colour and size — the light styles stay light, the accent 60 % ones stay legible on their fill.
pub(super) fn paint_cell_swatch(ui: &Ui, r: Rect, wb: &cella_engine::model::Workbook, name: &str, st: &cella_engine::model::Style) {
    let p = ui.painter();
    let fill = st
        .fill
        .fg
        .resolve(&wb.theme)
        .filter(|_| st.fill.pattern != cella_engine::model::PatternType::None)
        .map(theme::color32)
        .unwrap_or(Color32::WHITE);
    p.rect_filled(r, 0.0, fill);
    if !st.borders.bottom.is_none() {
        let c = st.borders.bottom.color.resolve(&wb.theme).map(theme::color32).unwrap_or(Color32::BLACK);
        p.line_segment([r.left_bottom() + vec2(0.0, -1.5), r.right_bottom() + vec2(0.0, -1.5)], Stroke::new(st.borders.bottom.style.width(), c));
    }
    let col = st.font.color.resolve(&wb.theme).map(theme::color32).unwrap_or(Color32::BLACK);
    let fam = theme::cell_family(&st.font.name, st.font.bold, st.font.italic);
    p.with_clip_rect(r.shrink2(vec2(3.0, 0.0))).text(
        r.left_center() + vec2(5.0, 0.0),
        Align2::LEFT_CENTER,
        tr(ui, name),
        egui::FontId::new((st.font.size).clamp(10.0, 15.0), fam),
        col,
    );
}

/// The style the cell at the selection still carries, by name.
///
/// The workbook stores a style id per cell, not the name it was applied under, so "in force" means
/// "the cell's style is still exactly this one": one edit to a bold or a fill and no swatch is
/// marked. That is a stricter answer than the reference's sticky style name, and an honest one —
/// the alternative is marking a style the cell no longer looks like.
fn current_cell_style(app: &SheetApp, wb: &cella_engine::model::Workbook) -> Option<String> {
    let d = app.session.active()?;
    let sh = d.wb.active()?;
    let style = wb.styles.get(sh.style_id(d.selection.active));
    // A named style shadows the builtin of the same name.
    for (name, named) in &wb.cell_styles {
        if named == style {
            return Some(name.clone());
        }
    }
    CELL_STYLE_NAMES
        .iter()
        .find(|name| cella_engine::cmd::format::builtin_cell_style(name, &wb.theme).as_ref() == Some(style))
        .map(|name| (*name).to_string())
}

/// Every style the Cell Styles gallery offers, in gallery order: the builtins the engine can
/// resolve by name.
const CELL_STYLE_NAMES: [&str; 47] = [
    "Normal",
    "Bad",
    "Good",
    "Neutral",
    "Calculation",
    "Check Cell",
    "Explanatory Text",
    "Input",
    "Linked Cell",
    "Note",
    "Output",
    "Warning Text",
    "Heading 1",
    "Heading 2",
    "Heading 3",
    "Heading 4",
    "Title",
    "Total",
    "20% - Accent1",
    "20% - Accent2",
    "20% - Accent3",
    "20% - Accent4",
    "20% - Accent5",
    "20% - Accent6",
    "40% - Accent1",
    "40% - Accent2",
    "40% - Accent3",
    "40% - Accent4",
    "40% - Accent5",
    "40% - Accent6",
    "60% - Accent1",
    "60% - Accent2",
    "60% - Accent3",
    "60% - Accent4",
    "60% - Accent5",
    "60% - Accent6",
    "Accent1",
    "Accent2",
    "Accent3",
    "Accent4",
    "Accent5",
    "Accent6",
    "Comma",
    "Comma [0]",
    "Currency",
    "Currency [0]",
    "Percent",
];

/// The style of the table the selection sits in, if it sits in one.
fn current_table_style(app: &SheetApp) -> Option<String> {
    let d = app.session.active()?;
    let sh = d.wb.active()?;
    let at = d.selection.active;
    sh.tables.iter().find(|t| t.range.contains(at)).map(|t| t.style.clone())
}
