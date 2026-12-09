//! The ribbon band: one flat strip of two-row controls, shaped like WPS's.
//!
//! Owner request, 2026-12-02: "顶部菜单的 ui 修改成这样，靠齐 wps，excel 的太反人类了". The reference
//! (WPS 365, measured off a 74 px strip) is two rows of small controls, labels under the primary
//! ones, a hairline between groups, and no group names: the control's own verb names it, and a
//! caret means *variants of that action*, never "the action is hidden in here".
//!
//! A band is a row of `Group`s; a group is two rows of `Cell`s, 26 px and 24 px. A primary cell
//! (icon over label) spans both rows. The two rows advance independently, so a group's rows need
//! not line up in columns: that is how the reference fits 排序 above 筛选.

use egui::{Align2, Color32, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::icons::{self, Icon};
use crate::keytips::keytip_table;
use crate::theme::{self, Tokens};
use crate::widgets::tooltip_text;

use super::controls::keytip_at_corner;

/// Heights of the two rows.
pub(super) const ROW_H: [f32; 2] = [27.0, 27.0];
/// The gap between the rows.
const GAP: f32 = 2.0;
/// Space above and below the two rows.
const PAD: f32 = 12.0;
/// The band's height: the reference strip is 74 px, its content running from y 14 to y 64.
pub(super) const BAND_H: f32 = PAD * 2.0 + ROW_H[0] + GAP + ROW_H[1];
/// An icon-only cell: a 16 px glyph with room either side.
const ICON_W: f32 = 25.0;
/// The width of a caret drawn inside its cell.
const CARET_W: f32 = 11.0;
/// The caret segment of a split cell.
const SPLIT_W: f32 = 14.0;
/// The hairline between two groups, and the room either side of it.
const SEP_W: f32 = 1.0;
const SEP_GAP: f32 = 9.0;
/// The label type size: the reference's labels are 11 px.
const LABEL: f32 = 11.5;

/// Every field-like control in the band is this tall, centred in its row: the font box, the size
/// box and the style box used to take their row whole or shrink it by a pixel each, so the three
/// sat at three heights in one line.
pub(super) const CONTROL_H: f32 = 22.0;
/// Space kept at both ends of the band.
const EDGE: f32 = 6.0;

/// What a cell is, which decides its width and how it paints.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// An icon alone: the workhorse of row 1.
    Icon,
    /// Icon then its verb, on one line.
    Verb,
    /// Icon over its verb, spanning both rows: the group's headline action.
    Primary,
    /// A bordered field with an arrow: the font name and the size box.
    Field,
}

/// One cell of a band: a command id, the control that shows it, and where it sits.
pub(crate) struct Cell<'a> {
    icon: Icon,
    cmd: &'a str,
    kind: Kind,
    label: &'a str,
    tip: Option<&'a str>,
    on: Option<bool>,
    row: usize,
    width: Option<f32>,
    caret: bool,
    split: bool,
    swatch: Option<Color32>,
    /// What the caret half is called, when that is not the control's own name (a menu of
    /// presets is a different thing from the action beside it).
    arrow: Option<&'a str>,
}

impl<'a> Cell<'a> {
    /// An icon-only cell that runs `cmd`.
    pub(crate) fn new(icon: Icon, cmd: &'a str) -> Self {
        Self {
            icon,
            cmd,
            kind: Kind::Icon,
            label: "",
            tip: None,
            on: None,
            row: 0,
            width: None,
            caret: false,
            split: false,
            swatch: None,
            arrow: None,
        }
    }

    /// Row 0 (the top) or row 1 (the bottom).
    pub(crate) fn row(mut self, row: usize) -> Self {
        self.row = row.min(1);
        self
    }

    /// The verb shown beside (or under) the icon. Without one the cell is the bare icon.
    pub(crate) fn label(mut self, label: &'a str) -> Self {
        self.label = label;
        if self.kind == Kind::Icon {
            self.kind = Kind::Verb;
        }
        self
    }

    /// Icon over label, spanning both rows: the group's headline action.
    pub(crate) fn primary(mut self) -> Self {
        self.kind = Kind::Primary;
        self
    }

    /// A caret for the command's variants.
    pub(crate) fn caret(mut self) -> Self {
        self.caret = true;
        self
    }

    /// A bordered field showing `label`, `width` px wide: the font name box, the format box. A
    /// field has no glyph of its own, so it takes none.
    pub(crate) fn field(label: &'a str, width: f32, cmd: &'a str) -> Self {
        Self {
            icon: Icon::Chevron,
            cmd,
            kind: Kind::Field,
            label,
            tip: None,
            on: None,
            row: 0,
            width: Some(width),
            caret: false,
            split: false,
            swatch: None,
            arrow: None,
        }
    }

    /// The caret is its own segment: the main half runs the command, the arrow opens a menu.
    pub(crate) fn split(mut self) -> Self {
        self.split = true;
        self.caret = true;
        self
    }

    /// The pressed state of a toggle.
    pub(crate) fn on(mut self, on: bool) -> Self {
        self.on = Some(on);
        self
    }

    /// The tooltip, when it says more than the label does.
    pub(crate) fn tip(mut self, tip: &'a str) -> Self {
        self.tip = Some(tip);
        self
    }

    /// The name of the caret half, when it opens something other than the button's own command
    /// (a menu of border presets is not "Borders").
    pub(crate) fn arrow(mut self, label: &'a str) -> Self {
        self.arrow = Some(label);
        self
    }

    /// A colour rule under the icon, for a fill or font-colour button.
    pub(crate) fn swatch(mut self, colour: Option<Color32>) -> Self {
        self.swatch = colour;
        self
    }

    /// The text for the tooltip and the screen reader: the tip, else the label, else the command.
    fn hint(&self) -> &'a str {
        if let Some(tip) = self.tip {
            return tip;
        }
        if self.label.is_empty() { self.cmd } else { self.label }
    }

    /// Whether the caret gets a segment of its own.
    fn split_segment(&self) -> bool {
        self.split && self.kind != Kind::Primary && self.kind != Kind::Field
    }
}

/// The band being laid out. Place groups in order, then `Band::finish` reserves the space.
pub(crate) struct Band<'a> {
    ui: &'a mut Ui,
    prefix: String,
    origin: Pos2,
    x: f32,
    groups: usize,
    /// The right edge of the last cell actually painted, so the » button can sit beside the
    /// content instead of at the far edge of a gap.
    drawn_right: f32,
    /// The right edge past which a cell is not drawn at all (the » zone). `INFINITY` when the
    /// whole band fits. Set by the ribbon for this frame; the limit itself comes from the last
    /// frame's measurement.
    limit: f32,
}

impl<'a> Band<'a> {
    /// Starts a band at the cursor. `prefix` is the armed keytip prefix ("" when none).
    pub(crate) fn new(ui: &'a mut Ui, prefix: &str) -> Self {
        let origin = pos2(ui.cursor().min.x + EDGE, ui.cursor().min.y);
        let limit = ui.ctx().data(|d| d.get_temp::<f32>(egui::Id::new("ribbon_band_limit"))).unwrap_or(f32::INFINITY);
        Self { ui, prefix: prefix.to_string(), origin, x: origin.x, groups: 0, drawn_right: origin.x, limit }
    }

    /// One group: `f` fills its rows left to right, then the hairline after it is drawn.
    pub(crate) fn group(&mut self, f: impl FnOnce(&mut Group)) {
        let mut x = self.x;
        if self.groups > 0 {
            let t = Tokens::get(self.ui.ctx());
            let line = x + SEP_GAP;
            let top = self.origin.y + PAD + 2.0;
            let bottom = self.origin.y + PAD + ROW_H[0] + GAP + ROW_H[1] - 2.0;
            self.ui.painter().line_segment([pos2(line, top), pos2(line, bottom)], Stroke::new(SEP_W, t.separator));
            x = line + SEP_W + SEP_GAP;
        }
        let limit = self.limit;
        let mut g =
            Group { ui: &mut *self.ui, prefix: &self.prefix, origin: pos2(x, self.origin.y + PAD), row_x: [x, x], cells: 0, limit, drawn_right: x };
        f(&mut g);
        self.x = g.row_x[0].max(g.row_x[1]);
        self.drawn_right = self.drawn_right.max(g.drawn_right);
        self.groups += 1;
    }

    /// Reserve the band in the parent layout, so a scroll area knows how wide it is.
    pub(crate) fn finish(self) -> Rect {
        let w = self.x - self.origin.x + EDGE;
        let drawn = self.drawn_right;
        self.ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("ribbon_band_end"), drawn));
        self.ui.allocate_space(vec2(w, BAND_H)).1
    }
}

/// One group's two rows.
pub(crate) struct Group<'u, 'p> {
    ui: &'u mut Ui,
    prefix: &'p str,
    origin: Pos2,
    row_x: [f32; 2],
    cells: u32,
    /// See [`Band::limit`]: past this x a cell is dropped whole.
    limit: f32,
    /// The right edge of the rightmost cell this group painted.
    drawn_right: f32,
}

impl Group<'_, '_> {
    fn next_id(&mut self, cmd: &str) -> egui::Id {
        self.cells = self.cells.wrapping_add(1);
        self.ui.auto_id_with(("band_cell", self.cells, cmd))
    }

    fn label_width(&self, text: &str) -> f32 {
        if text.is_empty() {
            return 0.0;
        }
        self.ui.painter().layout_no_wrap(text.to_string(), theme::ui_font(LABEL), Color32::WHITE).size().x
    }

    fn cell_width(&self, c: &Cell<'_>) -> f32 {
        let caret = if c.caret { CARET_W } else { 0.0 };
        let segment = if c.split_segment() { SPLIT_W } else { 0.0 };
        match c.kind {
            Kind::Icon => ICON_W + caret + segment,
            Kind::Verb => ICON_W + 2.0 + self.label_width(c.label) + caret + segment + 3.0,
            Kind::Primary => (self.label_width(c.label) + 14.0).max(ICON_W + 8.0) + if c.caret { 4.0 } else { 0.0 },
            Kind::Field => c.width.unwrap_or(120.0),
        }
    }

    /// Take `w` px of `row` and return the rect to paint in.
    fn take(&mut self, row: usize, w: f32, span: bool) -> Rect {
        let row = row.min(1);
        let x = self.row_x[row];
        let y = self.origin.y + if row == 0 { 0.0 } else { ROW_H[0] + GAP };
        let h = if span { ROW_H[0] + GAP + ROW_H[1] } else { ROW_H[row] };
        self.row_x[row] += w;
        if span {
            // A primary cell owns its column in both rows: nothing else may land on it.
            self.row_x[1] = self.row_x[1].max(x + w);
        }
        Rect::from_min_size(pos2(x, y), vec2(w, h))
    }

    fn keytip(&self, c: &Cell<'_>, r: Rect) {
        if let Some(sequence) = keytip_table::control_badge(self.prefix, c.cmd) {
            // On the icon itself, like Excel's stickers: above the cell it landed on the row
            // below, and above the band it landed on the tab strip.
            let icon = match c.kind {
                Kind::Primary => Rect::from_center_size(pos2(r.center().x, r.top() + ROW_H[0] / 2.0), vec2(20.0, 20.0)),
                Kind::Field => return,
                Kind::Icon | Kind::Verb => Rect::from_center_size(pos2(r.left() + ICON_W / 2.0, r.center().y), vec2(20.0, 20.0)),
            };
            keytip_at_corner(self.ui, self.prefix, sequence, icon.center());
        }
    }

    fn name(&self, c: &Cell<'_>, resp: &Response) {
        // The command's own name, without the shortcut's brackets: every other ribbon widget in
        // this window (icon_button, toggle_button, split_button) is named the same way, and the
        // shortcut is what the tooltip adds.
        let (name, enabled) = (crate::widgets::tr(self.ui, c.hint()), self.ui.is_enabled());
        resp.widget_info(|| match c.on {
            Some(on) => egui::WidgetInfo::selected(egui::WidgetType::Button, enabled, on, name),
            None => egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, name),
        });
    }

    /// The cell's own background: pressed for an on toggle, a shadow of a press, then hover.
    fn background(&self, r: Rect, on: bool, hot: bool, pressed: bool) {
        let t = Tokens::get(self.ui.ctx());
        let p = self.ui.painter();
        if on {
            p.rect_filled(r, 4.0, t.pressed);
            p.rect_stroke(r, 4.0, Stroke::new(1.0, t.separator), StrokeKind::Inside);
        } else if pressed {
            p.rect_filled(r, 4.0, t.pressed);
        } else if hot {
            p.rect_filled(r, 4.0, t.hover);
        }
    }

    /// Place one cell: paint it, name it for assistive tech, badge it, and return the response.
    pub(crate) fn cell(&mut self, c: Cell<'_>) -> Response {
        self.place(c).0
    }

    /// A cell whose caret is a separate segment: the main half runs the command, the arrow a menu.
    pub(crate) fn split(&mut self, c: Cell<'_>) -> (Response, Response) {
        let (main, arrow) = self.place(c);
        match arrow {
            Some(a) => (main, a),
            // A cell without a caret segment cannot arise from `split`, but a missing half must
            // not swallow the click: the main response answers for both.
            None => (main.clone(), main),
        }
    }

    fn place(&mut self, c: Cell<'_>) -> (Response, Option<Response>) {
        let w = self.cell_width(&c);
        self.place_at(&c, w)
    }

    /// Two cells in one column: both take the wider of the two widths, so row 0 and row 1 keep the
    /// same column edges (the reference has 排序 over 筛选 and 冻结 over 查找). The widths still come
    /// from the labels, so a longer translation widens the column instead of overlapping it.
    pub(crate) fn pair(&mut self, top: Cell<'_>, bottom: Cell<'_>) -> ((Response, Response), (Response, Response)) {
        let w = self.cell_width(&top).max(self.cell_width(&bottom));
        let a = self.halves(&top, w);
        let b = self.halves(&bottom, w);
        (a, b)
    }

    /// A cell placed at `w`, as `(main, caret)`. A cell without a caret segment answers its own
    /// caret, as `split` does, so a caller never has to unwrap a missing half.
    fn halves(&mut self, c: &Cell<'_>, w: f32) -> (Response, Response) {
        let (main, arrow) = self.place_at(c, w);
        match arrow {
            Some(a) => (main, a),
            None => (main.clone(), main),
        }
    }

    fn place_at(&mut self, c: &Cell<'_>, w: f32) -> (Response, Option<Response>) {
        let span = c.kind == Kind::Primary;
        let r = self.take(c.row, w, span);
        let id = self.next_id(c.cmd);
        // A cell that would run into the » zone is dropped whole: half a glyph beside the button
        // reads as a rendering fault, and the command is in the » menu anyway.
        if r.right() > self.limit {
            let nowhere = Rect::from_min_size(pos2(-1.0e4, -1.0e4), vec2(1.0, 1.0));
            let dead = self.ui.interact(nowhere, id, Sense::hover());
            return (dead.clone(), Some(dead));
        }
        self.drawn_right = self.drawn_right.max(r.right());
        let (main, arrow) = if c.split_segment() {
            let main = Rect::from_min_size(r.min, vec2((r.width() - SPLIT_W).max(1.0), r.height()));
            let arrow = Rect::from_min_max(pos2(main.right(), r.top()), r.max);
            (self.ui.interact(main, id, Sense::click()), Some(self.ui.interact(arrow, id.with("arrow"), Sense::click())))
        } else {
            (self.ui.interact(r, id, Sense::click()), None)
        };
        // A split cell lights up as one control, so either half answers for the background.
        let hot = main.hovered() || arrow.as_ref().is_some_and(|a| a.hovered());
        let pressed = main.is_pointer_button_down_on() || arrow.as_ref().is_some_and(|a| a.is_pointer_button_down_on());
        self.background(r, c.on.unwrap_or(false), hot, pressed);
        if let Some(a) = &arrow
            && hot
        {
            let t = Tokens::get(self.ui.ctx());
            let mid = a.rect.left();
            self.ui.painter().line_segment([pos2(mid, r.top() + 3.0), pos2(mid, r.bottom() - 3.0)], Stroke::new(1.0, t.separator));
        }
        self.paint(c, r, hot);
        self.name(c, &main);
        // The caret half is named for what it opens, when the caller says that is something else.
        let arrow_tip = match c.arrow {
            Some(label) => crate::widgets::tr(self.ui, label),
            None => crate::widgets::tr(self.ui, c.hint()),
        };
        if let Some(a) = &arrow {
            let enabled = self.ui.is_enabled();
            a.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, arrow_tip));
        }
        self.keytip(c, r);
        let tip = tooltip_text(self.ui, c.hint());
        (main.on_hover_text(tip.clone()), arrow.map(|a| a.on_hover_text(arrow_tip)))
    }

    fn paint(&self, c: &Cell<'_>, r: Rect, hot: bool) {
        let t = Tokens::get(self.ui.ctx());
        let colour = if self.ui.is_enabled() { t.text } else { t.text_disabled };
        if c.kind == Kind::Field {
            let visuals = self.ui.style().visuals.clone();
            let looks = if hot { &visuals.widgets.hovered } else { &visuals.widgets.inactive };
            let r = Rect::from_center_size(r.center(), vec2(r.width(), CONTROL_H));
            let shape = egui::epaint::RectShape::new(r, egui::CornerRadius::same(4), looks.weak_bg_fill, looks.bg_stroke, StrokeKind::Inside);
            self.ui.painter().add(shape);
            self.ui.painter().text(pos2(r.left() + 8.0, r.center().y), Align2::LEFT_CENTER, c.label, theme::ui_font(12.5), colour);
            let chevron = Rect::from_center_size(pos2(r.right() - 11.0, r.center().y), vec2(10.0, 10.0));
            icons::paint(self.ui.painter(), chevron, Icon::Chevron, t.text_dim);
            return;
        }
        let (icon_rect, label_rect) = if c.kind == Kind::Primary {
            (
                Rect::from_center_size(pos2(r.center().x, r.top() + ROW_H[0] / 2.0), vec2(16.0, 16.0)),
                Rect::from_min_size(pos2(r.left(), r.top() + ROW_H[0] + GAP), vec2(r.width(), ROW_H[1])),
            )
        } else {
            (
                Rect::from_center_size(pos2(r.left() + ICON_W / 2.0, r.center().y), vec2(16.0, 16.0)),
                Rect::from_min_size(pos2(r.left() + ICON_W + 2.0, r.top()), vec2((r.width() - ICON_W - 2.0).max(0.0), r.height())),
            )
        };
        icons::paint(self.ui.painter(), icon_rect, c.icon, colour);
        if let Some(sw) = c.swatch {
            let y = icon_rect.bottom() + 1.0;
            self.ui.painter().rect_filled(Rect::from_min_size(pos2(icon_rect.left(), y), vec2(icon_rect.width(), 2.5)), 0.0, sw);
        }
        let w = if c.label.is_empty() { 0.0 } else { self.label_width(c.label) };
        let room = if c.caret { CARET_W } else { 0.0 };
        let (x, y) = if c.kind == Kind::Primary {
            (label_rect.center().x - (w + room) / 2.0, label_rect.center().y)
        } else {
            (label_rect.left(), label_rect.center().y)
        };
        if !c.label.is_empty() {
            let galley = self.ui.painter().layout_no_wrap(c.label.to_string(), theme::ui_font(LABEL), colour);
            self.ui.painter().galley(pos2(x, y - galley.size().y / 2.0), galley, colour);
        }
        if c.caret {
            let at = if c.label.is_empty() { pos2(icon_rect.right() + 7.0, y + 1.0) } else { pos2(x + w + 7.0, y + 1.0) };
            icons::paint(self.ui.painter(), Rect::from_center_size(at, vec2(9.0, 9.0)), Icon::Chevron, t.text_dim);
        }
    }

    /// Put a real widget in a cell (the font-size field, which edits text in its own `Ui`).
    pub(crate) fn widget(&mut self, row: usize, w: f32, f: impl FnOnce(&mut Ui, Rect)) -> Rect {
        let r = self.take(row, w, false);
        let mut child = self.ui.new_child(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::left_to_right(egui::Align::Center)));
        f(&mut child, r);
        r
    }

    /// The `Ui` under the band, for a caller that draws something of its own.
    pub(crate) fn ui(&mut self) -> &mut Ui {
        self.ui
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_band_is_two_rows_and_their_padding() {
        // The reference strip is 80 px tall: 12 px of padding, a 27 px row, the 2 px gap, a 27 px
        // row, 12 px of padding.
        assert_eq!(BAND_H, 80.0);
        assert_eq!(PAD * 2.0 + ROW_H[0] + GAP + ROW_H[1], BAND_H);
    }

    /// Runs one group in a real frame and hands back what the closure recorded.
    fn in_band<T>(f: impl FnOnce(&mut Group, &mut Vec<T>)) -> Vec<T> {
        let ctx = egui::Context::default();
        ctx.set_fonts(theme::font_definitions());
        let mut out: Vec<T> = Vec::new();
        // run_ui wants an FnMut; the group's closure runs once per frame, so it is taken once.
        let mut once = Some(f);
        let mut frame = ctx.run_ui(egui::RawInput::default(), |ui| {
            let mut band = Band::new(ui, "");
            band.group(|g| {
                if let Some(f) = once.take() {
                    f(g, &mut out);
                }
            });
        });
        frame.textures_delta.clear(); // nothing consumes the atlas in a headless test
        out
    }

    #[test]
    fn a_primary_cell_spans_both_rows_and_fixes_its_column() {
        let out = in_band(|g, out| {
            let r = g.take(0, 40.0, true);
            out.push((r, g.origin.y, g.row_x[1]));
        });
        let (r, origin_y, row1) = out[0];
        assert_eq!(r.height(), ROW_H[0] + GAP + ROW_H[1]);
        assert_eq!(r.top(), origin_y);
        assert!(row1 >= r.right(), "{row1} vs {}", r.right());
    }

    #[test]
    fn the_second_row_sits_one_row_and_the_gap_below_the_first() {
        let out = in_band(|g, out| {
            g.take(0, 24.0, false);
            out.push((g.take(1, 24.0, false), g.origin.y));
        });
        let (r, origin_y) = out[0];
        assert_eq!(r.top(), origin_y + ROW_H[0] + GAP);
        assert_eq!(r.height(), ROW_H[1]);
    }

    #[test]
    fn a_paired_column_gives_both_rows_the_same_edges() {
        let out = in_band(|g, out| {
            let top = Cell::new(Icon::Filter, "data.filter").label("Filter").tip("Filter");
            let bottom = Cell::new(Icon::Sum, "formulas.autoSum").row(1).label("Sum").tip("Sum");
            let ((a, _), (b, _)) = g.pair(top, bottom);
            out.push((a.rect, b.rect, g.row_x));
        });
        let (a, b, row_x) = out[0];
        assert_eq!(a.left(), b.left(), "the two rows start the column together");
        assert_eq!(a.width(), b.width(), "both cells take the wider of the two widths");
        assert_eq!(row_x[0], row_x[1], "the rows are still level after the pair");
    }

    #[test]
    fn a_paired_column_grows_with_the_longer_label() {
        // The column is measured from the text, not a fixed number: a longer translation widens
        // both rows instead of overlapping the cell beside it.
        let out = in_band(|g, out| {
            let short = Cell::new(Icon::Filter, "data.filter").label("Filter").tip("Filter");
            let long = Cell::new(Icon::Sum, "formulas.autoSum").row(1).label("AutoSum (whole column)").tip("Sum");
            let ((a, _), (b, _)) = g.pair(short, long);
            out.push((a.rect.width(), b.rect.width(), g.label_width("AutoSum (whole column)"), g.label_width("Filter")));
        });
        let (both, also, long_label, short_label) = out[0];
        assert_eq!(both, also);
        assert!(long_label > short_label, "the test needs labels of different lengths");
        assert!(both >= ICON_W + 2.0 + long_label, "the column must hold the longer label: {both} vs {long_label}");
    }

    #[test]
    fn a_cells_tooltip_falls_back_to_its_label_then_its_command() {
        let cell = Cell::new(Icon::Bold, "home.bold");
        assert_eq!(cell.hint(), "home.bold");
        let cell = cell.label("Bold");
        assert_eq!(cell.hint(), "Bold");
        let cell = cell.tip("Bold (Ctrl+B)");
        assert_eq!(cell.hint(), "Bold (Ctrl+B)");
    }

    #[test]
    fn a_primary_label_cell_is_wider_than_its_icon() {
        let out = in_band(|g, out| {
            let icon = g.cell_width(&Cell::new(Icon::Paste, "edit.paste"));
            let primary = g.cell_width(&Cell::new(Icon::Paste, "edit.paste").label("Paste").primary());
            out.push((icon, primary));
        });
        let (icon, primary) = out[0];
        assert_eq!(icon, ICON_W);
        assert!(primary >= ICON_W + 8.0, "the label needs room: {primary}");
    }

    #[test]
    fn a_caret_and_its_own_segment_each_add_room() {
        let out = in_band(|g, out| {
            let plain = g.cell_width(&Cell::new(Icon::SortFilter, "data.sort").label("Sort"));
            let caret = g.cell_width(&Cell::new(Icon::SortFilter, "data.sort").label("Sort").caret());
            let split = g.cell_width(&Cell::new(Icon::SortFilter, "data.sort").label("Sort").split());
            out.push((plain, caret, split));
        });
        let (plain, caret, split) = out[0];
        assert!(caret > plain, "a caret takes room: {caret} vs {plain}");
        assert!(split > caret, "the arrow segment is its own room: {split} vs {caret}");
    }

    #[test]
    fn groups_are_separated_and_the_band_advances() {
        let ctx = egui::Context::default();
        let mut widths = Vec::new();
        let mut frame = ctx.run_ui(egui::RawInput::default(), |ui| {
            let mut band = Band::new(ui, "");
            let start = band.x;
            band.group(|g| {
                g.take(0, ICON_W, false);
            });
            widths.push(band.x - start);
            band.group(|g| {
                g.take(0, ICON_W, false);
            });
            widths.push(band.x - start);
            band.finish();
        });
        frame.textures_delta.clear();
        assert_eq!(widths[0], ICON_W);
        // The second group starts after the hairline and the room either side of it.
        assert_eq!(widths[1], ICON_W + SEP_GAP + SEP_W + SEP_GAP + ICON_W);
    }
}
