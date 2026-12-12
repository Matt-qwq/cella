//! Original border diagrams, painted with the same strokes as worksheet cells.

use cella_engine::model::{BorderStyle, Borders, Theme};
use egui::{Color32, Response, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::grid::paint_border;
use crate::theme::{self, Tokens};

/// A preset as a swatch in the borders gallery: the diagram alone, the way Excel and WPS lay these
/// out — a grid of edges, not a column of one-line buttons. The name is the hover text and the
/// accessible name, since the diagram carries no words.
pub(crate) fn preset_cell(ui: &mut Ui, label: &str, preset: &str) -> Response {
    let name = crate::widgets::tr(ui, label);
    crate::widgets::gallery_cell(ui, vec2(28.0, 26.0), name, false, |ui, cell| {
        let t = Tokens::get(ui.ctx());
        let rect = cell.shrink2(vec2(6.0, 5.0));
        for (points, style) in edges_of(preset) {
            if style == BorderStyle::None {
                ui.painter().extend(egui::Shape::dotted_line(
                    &points.map(|p| pos2(rect.left() + p.x * rect.width(), rect.top() + p.y * rect.height())),
                    t.text_disabled,
                    3.0,
                    0.45,
                ));
            } else {
                let points = points.map(|p| pos2(rect.left() + p.x * rect.width(), rect.top() + p.y * rect.height()));
                paint_border(ui.painter(), points, style, t.text);
            }
        }
    })
    .on_hover_text(name)
}

/// The six edges of a preset's diagram, in normalised coordinates of its box: top, bottom, left,
/// right, horizontal inside, vertical inside.
fn edges_of(preset: &str) -> [([egui::Pos2; 2], BorderStyle); 6] {
    use BorderStyle::{Double, None, Thick, Thin};
    let unit = [
        [pos2(0.0, 0.0), pos2(1.0, 0.0)],
        [pos2(0.0, 1.0), pos2(1.0, 1.0)],
        [pos2(0.0, 0.0), pos2(0.0, 1.0)],
        [pos2(1.0, 0.0), pos2(1.0, 1.0)],
        [pos2(0.0, 0.5), pos2(1.0, 0.5)],
        [pos2(0.5, 0.0), pos2(0.5, 1.0)],
    ];
    let styles = match preset {
        "bottom" => [None, Thin, None, None, None, None],
        "top" => [Thin, None, None, None, None, None],
        "left" => [None, None, Thin, None, None, None],
        "right" => [None, None, None, Thin, None, None],
        "all" => [Thin; 6],
        "outside" => [Thin, Thin, Thin, Thin, None, None],
        "thickOutside" => [Thick, Thick, Thick, Thick, None, None],
        "doubleBottom" => [None, Double, None, None, None, None],
        "thickBottom" => [None, Thick, None, None, None, None],
        "topBottom" => [Thin, Thin, None, None, None, None],
        "topThickBottom" => [Thin, Thick, None, None, None, None],
        "topDoubleBottom" => [Thin, Double, None, None, None, None],
        "inside" => [None, None, None, None, Thin, Thin],
        _ => [None; 6],
    };
    std::array::from_fn(|i| (unit[i], styles[i]))
}

/// Preview only reads the dialog draft. A white worksheet surface keeps automatic
/// and explicit border colors faithful in both light and dark application themes.
pub(crate) fn sample(ui: &mut Ui, borders: &Borders, theme: &Theme) {
    ui.add_space(8.0);
    ui.label(crate::widgets::tr(ui, "Preview"));
    let (area, response) = ui.allocate_exact_size(vec2(248.0, 104.0), Sense::hover());
    // Translated outside the closure: a widget_info closure runs while egui holds the context lock,
    // so reading the frame's language in there would deadlock.
    let preview = crate::widgets::tr(ui, "Border preview");
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, preview));
    let t = Tokens::get(ui.ctx());
    ui.painter().rect_filled(area, 4.0, t.grid_bg);
    ui.painter().rect_stroke(area, 4.0, Stroke::new(1.0, t.input_border), StrokeKind::Inside);
    let rect = area.shrink2(vec2(30.0, 20.0));
    let edges = [
        (borders.top, [rect.left_top(), rect.right_top()]),
        (borders.bottom, [rect.left_bottom(), rect.right_bottom()]),
        (borders.left, [rect.left_top(), rect.left_bottom()]),
        (borders.right, [rect.right_top(), rect.right_bottom()]),
        (borders.diag_down, [rect.left_top(), rect.right_bottom()]),
        (borders.diag_up, [rect.left_bottom(), rect.right_top()]),
    ];
    for (line, points) in edges.iter().take(4) {
        if line.is_none() {
            ui.painter().extend(egui::Shape::dotted_line(points, Color32::from_gray(190), 4.0, 0.5));
        }
    }
    for (line, points) in edges {
        if !line.is_none() {
            let color = line.color.resolve(theme).map(theme::color32).unwrap_or(Color32::BLACK);
            paint_border(ui.painter(), points, line.style, color);
        }
    }
}
