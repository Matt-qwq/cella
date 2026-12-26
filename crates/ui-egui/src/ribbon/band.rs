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
/// The glyph in an icon slot: the icon set's 16-unit grid drawn at 20 px, the reference's size.
/// The slot keeps 2.5 px either side, so the keytip badge covers the glyph exactly.
const ICON: f32 = 20.0;
/// An icon-only cell: a 20 px glyph with room either side.
const ICON_W: f32 = 25.0;
/// The width of a caret drawn inside its cell.
const CARET_W: f32 = 11.0;
/// The caret segment of a split cell, and the room between the label and its divider.
const SPLIT_W: f32 = 14.0;
const SPLIT_GAP: f32 = 5.0;
/// The colour rule under a fill or font-colour glyph, its width, its height and its gap from
/// the glyph. The glyph is lifted by half the pair, so the pair reads centred in its row.
const SWATCH_W: f32 = 16.0;
const SWATCH_H: f32 = 2.5;
const SWATCH_GAP: f32 = 1.0;
/// The hairline between two groups, and the room either side of it.
const SEP_W: f32 = 1.0;
const SEP_GAP: f32 = 9.0;
/// The label type size: the reference's labels are 11 px.
const LABEL: f32 = 11.5;

/// Every field-like control in the band is this tall, centred in its row: the font box, the size
/// box and the style box used to take their row whole or shrink it by a pixel each, so the three
/// sat at three heights in one line.
/// A band control is as tall as a control anywhere else: the dialog fields use the same number.
pub(super) const CONTROL_H: f32 = crate::widgets::CONTROL_H;
/// A field's value starts this far in from its frame, and its chevron centres this far from the
/// right edge. The font-name box, the font-size editor and the number-format box all use these.
pub(super) const FIELD_TEXT_INSET: f32 = 8.0;
pub(super) const FIELD_CARET_INSET: f32 = 11.0;
/// Space kept at both ends of the band.
const EDGE: f32 = 6.0;
/// The room kept clear at the band's right edge for the ribbon's scroll chevron: its 18 px button,
/// the 2 px inset from the area's edge, and 2 px of air. No cell is painted inside it, and a band
/// that overflows allocates this much trailing air, so the last cell still clears the chevron when
/// the ribbon is scrolled to its end.
pub(super) const RAIL: f32 = 22.0;
/// How far past the measured limit a cell may reach and still be painted: the last page's last
/// cell ends exactly on the rail, and float noise must not take it away.
const LIMIT_SLACK: f32 = 0.5;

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

/// A field's frame: [`CONTROL_H`] tall, centred in `r`, a 4 px corner and the input border. A hot
/// field takes the same hover tint as every button, so hover reads the same on both control types.
pub(super) fn field_frame(ui: &Ui, r: Rect, hot: bool) -> Rect {
    let t = Tokens::get(ui.ctx());
    let frame = Rect::from_center_size(r.center(), vec2(r.width(), CONTROL_H));
    let p = ui.painter();
    if hot {
        p.rect_filled(frame, 4.0, t.hover);
    }
    p.rect_stroke(frame, 4.0, Stroke::new(1.0, t.input_border), StrokeKind::Inside);
    frame
}

/// A field's chevron: 9 px, centred [`FIELD_CARET_INSET`] from the frame's right edge.
pub(super) fn field_caret(ui: &Ui, frame: Rect) {
    let t = Tokens::get(ui.ctx());
    let at = Rect::from_center_size(pos2(frame.right() - FIELD_CARET_INSET, frame.center().y), vec2(9.0, 9.0));
    icons::paint(ui.painter(), at, Icon::Chevron, t.text_dim);
}

/// A field's value: [`FIELD_TEXT_INSET`] in from its frame. Returns the frame it was drawn in, so
/// the font-size editor can place its text box inside the same box.
pub(super) fn paint_field(ui: &Ui, r: Rect, label: &str, hot: bool) -> Rect {
    let t = Tokens::get(ui.ctx());
    let frame = field_frame(ui, r, hot);
    let colour = if ui.is_enabled() { t.text } else { t.text_disabled };
    ui.painter().text(pos2(frame.left() + FIELD_TEXT_INSET, frame.center().y), Align2::LEFT_CENTER, label, theme::ui_font(12.5), colour);
    field_caret(ui, frame);
    frame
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
    /// The right edge past which a cell is not drawn at all (the chevron's rail). `INFINITY` when
    /// the whole band fits. The limit comes from the scroll area's clip rect and the last frame's
    /// natural width, or from the `ribbon_band_limit` override a test may set.
    limit: f32,
    /// Whether the band overflowed its viewport, as the ribbon measured it last frame. An
    /// overflowing band ends with a trailing rail so the last page reaches its last cell.
    overflow: bool,
    /// The left edge past which a cell is not painted either: the left chevron's rail, once the
    /// band is scrolled. `-INFINITY` at the first page, where there is no left chevron.
    left_limit: f32,
    /// Where the band's content starts, in the scroll area's content coordinates. A page snaps to
    /// the control edges measured from here, so scrolled pages begin on a control, not inside one.
    content_origin: f32,
    /// Every cell's left edge in content coordinates, sorted at `finish`: the edges the ribbon's
    /// chevrons page to.
    breaks: Vec<f32>,
    /// The key the measurements are published under (the ribbon stamps its tab; see `Band::new`).
    key: String,
    /// The widest control in the band, published so the ribbon can overlap its pages by it.
    max_cell: f32,
}

impl<'a> Band<'a> {
    /// Starts a band at the cursor. `prefix` is the armed keytip prefix ("" when none).
    pub(crate) fn new(ui: &'a mut Ui, prefix: &str) -> Self {
        let origin = pos2(ui.cursor().min.x + EDGE, ui.cursor().min.y);
        // The band is laid out inside the ribbon's horizontal scroll area, so the visible right
        // edge is the clip rect's. Whether it overflows is answered from the previous frame's
        // natural width — the width is only known once the groups are laid out, the same two-frame
        // pattern the ribbon's chevrons already use for their own measure.
        // Which band this is: the ribbon stamps the tab before it draws, so a band in another
        // surface (the paper view draws one too) keeps its own measurement instead of overwriting
        // the ribbon's.
        let key: String = ui.ctx().data(|d| d.get_temp(egui::Id::unique("ribbon_band_key"))).unwrap_or_default();
        let override_limit = ui.ctx().data(|d| d.get_temp::<f32>(egui::Id::unique("ribbon_band_limit")));
        // The ribbon answers "does the band overflow" from its own content/viewport measure (the
        // previous frame's), so a band that fits never spends its last 22 px on a rail for a
        // chevron that is not there.
        let overflow: bool = ui.ctx().data(|d| d.get_temp(egui::Id::unique("ribbon_band_overflow"))).unwrap_or(false);
        // While the keytip prefixes are armed the band hides nothing: a brace of letters has to be
        // able to reach every command on the tab, including the ones the first page cut off.
        let armed: bool = ui.ctx().data(|d| d.get_temp(egui::Id::unique("ribbon_keytips_armed")).unwrap_or(false));
        // The visible band is the scroll area's viewport, not the clip rect (which a scroll area
        // hands its content wider than the window). The ribbon stamps it each frame as
        // (left, width, scrolled); with no stamp (the paper view's band, the first frame) nothing
        // is hidden. Screen coordinates, so a cell's own rect compares directly.
        let view: Option<(f32, f32, bool)> = ui.ctx().data(|d| d.get_temp(egui::Id::unique("ribbon_band_view")).unwrap_or(None));
        // The window is the last word: whatever the stamped viewport says, the band may not paint
        // past the window's own right edge (minus the rail), because that is what a person sees.
        let window = ui.ctx().content_rect();
        let (limit, left) = match view {
            Some((left, width, scrolled)) if !armed => (
                if overflow { (left + width).min(window.right()) - RAIL } else { f32::INFINITY },
                if scrolled { left.max(window.left()) + RAIL } else { f32::NEG_INFINITY },
            ),
            _ => (f32::INFINITY, f32::NEG_INFINITY),
        };
        let limit = override_limit.unwrap_or(limit);
        // The left chevron owns the same rail once the band is scrolled: a control under it is not
        // painted either, so both ends of a page show whole controls.
        let left_limit = left;
        let content_origin = ui.cursor().min.x;
        Self {
            ui,
            prefix: prefix.to_string(),
            origin,
            x: origin.x,
            groups: 0,
            drawn_right: origin.x,
            limit,
            overflow,
            left_limit,
            content_origin,
            breaks: Vec::new(),
            key,
            max_cell: 0.0,
        }
    }

    /// One group: `f` fills its rows left to right, then the hairline after it is drawn.
    pub(crate) fn group(&mut self, f: impl FnOnce(&mut Group)) {
        let mut x = self.x;
        let separator = if self.groups > 0 {
            let line = x + SEP_GAP;
            x = line + SEP_W + SEP_GAP;
            Some(line)
        } else {
            None
        };
        let limit = self.limit;
        let mut g = Group {
            ui: &mut *self.ui,
            prefix: &self.prefix,
            origin: pos2(x, self.origin.y + PAD),
            row_x: [x, x],
            cells: 0,
            limit,
            left_limit: self.left_limit,
            // Nothing painted yet: a group that paints nothing must not report its own start as
            // the band's painted end (that is how a hidden tail group kept the end at its x).
            drawn_right: f32::NEG_INFINITY,
            painted: 0,
            content_origin: self.content_origin,
            breaks: Vec::new(),
            max_cell: 0.0,
        };
        f(&mut g);
        let drawn = g.drawn_right;
        let painted = g.painted;
        let rows = g.row_x;
        let widest = g.max_cell;
        self.breaks.append(&mut g.breaks);
        drop(g);
        self.max_cell = self.max_cell.max(widest);
        // A hairline only where a group actually painted: a separator with no control after it is a
        // stray line at the edge, and a group the rail dropped kept its layout, not its paint.
        if let Some(line) = separator
            && painted > 0
        {
            let t = Tokens::get(self.ui.ctx());
            let top = self.origin.y + PAD + 2.0;
            let bottom = self.origin.y + PAD + ROW_H[0] + GAP + ROW_H[1] - 2.0;
            self.ui.painter().line_segment([pos2(line, top), pos2(line, bottom)], Stroke::new(SEP_W, t.separator));
        }
        self.x = rows[0].max(rows[1]);
        self.drawn_right = self.drawn_right.max(drawn);
        self.groups += 1;
    }

    /// Reserve the band in the parent layout, so a scroll area knows how wide it is.
    pub(crate) fn finish(self) -> Rect {
        // The natural width is what the controls need; an overflowing band also reserves the rail,
        // so at full scroll the last cell ends a chevron-width before the viewport's edge instead
        // of under it. Both are published for the tests that pin "whole cells, last page reachable".
        let natural = self.x - self.origin.x + EDGE;
        let w = natural + if self.overflow { RAIL } else { 0.0 };
        // No painted cell anywhere (a fully hidden band): report the band's own start.
        let drawn = if self.drawn_right.is_finite() { self.drawn_right } else { self.origin.x };
        let mut breaks = self.breaks;
        breaks.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        breaks.dedup_by(|a, b| (*a - *b).abs() < 0.5);
        let widest = self.max_cell;
        let limit = self.limit;
        let key = self.key.as_str();
        let end_id = egui::Id::unique(("ribbon_band_end", key));
        let breaks_id = egui::Id::unique(("ribbon_band_breaks", key));
        let widest_id = egui::Id::unique(("ribbon_band_max_cell", key));
        let limit_id = egui::Id::unique(("ribbon_band_limit", key));
        self.ui.ctx().data_mut(|d| {
            d.insert_temp(end_id, drawn);
            d.insert_temp(breaks_id, breaks);
            d.insert_temp(widest_id, widest);
            d.insert_temp(limit_id, limit);
        });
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
    /// See [`Band::limit`]: past this x a cell is laid out but not painted.
    limit: f32,
    /// See [`Band::left_limit`]: before this x a cell is laid out but not painted.
    left_limit: f32,
    /// The right edge of the rightmost cell this group painted.
    drawn_right: f32,
    /// How many of this group's cells were actually painted. A group with none draws no hairline:
    /// a separator with no control after it is a stray line at the edge.
    painted: u32,
    /// See [`Band::content_origin`]: this group's cells report their edges relative to it.
    content_origin: f32,
    /// The left edge of every cell this group placed, in content coordinates.
    breaks: Vec<f32>,
    /// The widest control this group placed: two pages must overlap by at least that much.
    max_cell: f32,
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
        // A split cell keeps its caret in the segment past the divider, so it needs the gap and
        // the segment but not the inline caret room; a plain caret is drawn inline after the label.
        let (caret, segment, trailing) = if c.split_segment() {
            // An icon-only split has no word between the glyph and the divider, so the segment
            // starts at the icon slot's edge; a verb keeps at least 5 px of air after its label.
            (0.0, SPLIT_W + if c.kind == Kind::Icon { 0.0 } else { SPLIT_GAP }, 0.0)
        } else {
            (if c.caret { CARET_W } else { 0.0 }, 0.0, 3.0)
        };
        match c.kind {
            Kind::Icon => ICON_W + caret + segment,
            Kind::Verb => ICON_W + 2.0 + self.label_width(c.label) + caret + segment + trailing,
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

    /// Where a cell's glyph sits: centred in its slot, or in the main half of a split cell. A bare
    /// icon in a wide paired column is centred in that column; a cell with a colour rule lifts its
    /// glyph so the glyph and the rule together read centred.
    fn icon_centre(&self, c: &Cell<'_>, r: Rect) -> Pos2 {
        // Only a bare icon lifts for its colour rule: a verb's glyph keeps the label's line.
        let lift = if c.swatch.is_some() && c.label.is_empty() { (SWATCH_GAP + SWATCH_H) / 2.0 } else { 0.0 };
        let y = match c.kind {
            Kind::Primary => r.top() + ROW_H[0] / 2.0,
            _ => r.center().y,
        } - lift;
        let x = match c.kind {
            Kind::Primary => r.center().x,
            Kind::Verb => r.left() + ICON_W / 2.0,
            Kind::Icon if c.split_segment() => r.left() + (r.width() - SPLIT_W) / 2.0,
            // A bare icon owns its 25 px slot; a bare icon alone in a wider paired column centres
            // in the column instead of hugging its left edge.
            Kind::Icon if r.width() > ICON_W + (if c.caret { CARET_W } else { 0.0 }) + 0.5 => r.center().x,
            Kind::Icon | Kind::Field => r.left() + ICON_W / 2.0,
        };
        pos2(x, y)
    }

    fn keytip(&self, c: &Cell<'_>, r: Rect) {
        if let Some(sequence) = keytip_table::control_badge(self.prefix, c.cmd) {
            // On the icon itself, like Excel's stickers: above the cell it landed on the row
            // below, and above the band it landed on the tab strip.
            if c.kind == Kind::Field {
                return;
            }
            let icon = Rect::from_center_size(self.icon_centre(c, r), vec2(ICON, ICON));
            keytip_at_corner(self.ui, self.prefix, sequence, icon.center());
        }
    }

    fn name(&self, c: &Cell<'_>, resp: &Response) {
        // The command's own name, without the shortcut's brackets: every other ribbon widget in
        // this window (icon_button, toggle_button, split_button) is named the same way, and the
        // shortcut is what the tooltip adds.
        let (name, enabled) = (crate::widgets::tr(self.ui, c.hint()), self.ui.is_enabled());
        // A field opens a list or edits a value; announcing it as a button would leave assistive
        // technology (and the tests that drive the theme) with nothing to name it by.
        let role = if c.kind == Kind::Field { egui::Role::ComboBox } else { egui::Role::Button };
        resp.widget_info(|| match c.on {
            Some(on) => egui::WidgetInfo::selected(role, enabled, on, name),
            None => egui::WidgetInfo::labeled(role, enabled, name),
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
        // One column, one decision: the rows share the width, so a column that would run past
        // either rail is hidden in both rather than leaving half a column on screen.
        let right = (self.row_x[0] + w).max(self.row_x[1] + w);
        let hide = right > self.limit + LIMIT_SLACK || self.row_x[0] < self.left_limit - LIMIT_SLACK || self.row_x[1] < self.left_limit - LIMIT_SLACK;
        let a = self.halves_at(&top, w, hide);
        let b = self.halves_at(&bottom, w, hide);
        (a, b)
    }

    /// A cell placed at `w`, as `(main, caret)`. A cell without a caret segment answers its own
    /// caret, as `split` does, so a caller never has to unwrap a missing half.
    fn halves_at(&mut self, c: &Cell<'_>, w: f32, hide: bool) -> (Response, Response) {
        let (main, arrow) = self.place_at_inner(c, w, hide);
        match arrow {
            Some(a) => (main, a),
            None => (main.clone(), main),
        }
    }

    fn place_at(&mut self, c: &Cell<'_>, w: f32) -> (Response, Option<Response>) {
        self.place_at_inner(c, w, false)
    }

    /// Place one cell at `w`. A cell that would run past the rail is laid out, interacted and
    /// named as usual, but not painted: its layout, its id and its accessible name stay, so nothing
    /// shifts and the command is still in the band's own tree (assistive technology and the tests
    /// that drive it keep their handle), while what a person sees is whole controls only. The row
    /// still advances by the cell's width, so the visible prefix keeps exactly the layout it has in
    /// a window that fits and scrolling never re-flows the band.
    fn place_at_inner(&mut self, c: &Cell<'_>, w: f32, hide: bool) -> (Response, Option<Response>) {
        let span = c.kind == Kind::Primary;
        let r = self.take(c.row, w, span);
        let id = self.next_id(c.cmd);
        // Whole cells only: half a word, half a glyph or half a column beside a chevron reads as
        // a rendering fault, and the chevron pages to the rest of the band.
        let hidden = hide || r.right() > self.limit + LIMIT_SLACK || r.left() < self.left_limit - LIMIT_SLACK;
        // Every cell is a place a page may start: the edges go to the ribbon's chevrons, and the
        // widest one tells the ribbon how much overlap two pages need to lose nothing.
        self.breaks.push(r.left() - self.content_origin);
        self.max_cell = self.max_cell.max(r.width());
        if hidden {
            // A control that is not on screen must not take a click, a hover, a tooltip or a screen
            // reader's focus. Its response is anchored on the band's edge all the same: a menu an
            // off-page command opens by shortcut (the paste menu, HFS) lands on screen instead of
            // at a far corner. Sense::hover takes no click and no focus; no name is registered, so
            // the command is absent from the accessibility tree.
            let on_rail = if r.right() > self.limit { self.limit - 12.0 } else { self.left_limit };
            let anchor = Rect::from_min_size(pos2(on_rail.max(0.0), r.top()), vec2(12.0, r.height()));
            let dead = self.ui.interact(anchor, id, Sense::hover());
            return (dead.clone(), Some(dead));
        }
        let (main, arrow) = if c.split_segment() {
            let main = Rect::from_min_size(r.min, vec2((r.width() - SPLIT_W).max(1.0), r.height()));
            let arrow = Rect::from_min_max(pos2(main.right(), r.top()), r.max);
            (self.ui.interact(main, id, Sense::click()), Some(self.ui.interact(arrow, id.with("arrow"), Sense::click())))
        } else {
            (self.ui.interact(r, id, Sense::click()), None)
        };
        self.painted = self.painted.wrapping_add(1);
        self.drawn_right = self.drawn_right.max(r.right());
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
            a.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, arrow_tip));
        }
        self.keytip(c, r);
        let tip = tooltip_text(self.ui, c.hint());
        (main.on_hover_text(tip.clone()), arrow.map(|a| a.on_hover_text(arrow_tip)))
    }

    fn paint(&self, c: &Cell<'_>, r: Rect, hot: bool) {
        let t = Tokens::get(self.ui.ctx());
        let colour = if self.ui.is_enabled() { t.text } else { t.text_disabled };
        if c.kind == Kind::Field {
            paint_field(self.ui, r, c.label, hot);
            return;
        }
        let icon_rect = Rect::from_center_size(self.icon_centre(c, r), vec2(ICON, ICON));
        let label_rect = if c.kind == Kind::Primary {
            Rect::from_min_size(pos2(r.left(), r.top() + ROW_H[0] + GAP), vec2(r.width(), ROW_H[1]))
        } else {
            Rect::from_min_size(pos2(r.left() + ICON_W + 2.0, r.top()), vec2((r.width() - ICON_W - 2.0).max(0.0), r.height()))
        };
        icons::paint(self.ui.painter(), icon_rect, c.icon, colour);
        if let Some(sw) = c.swatch {
            // A rule under the glyph, narrower than it, and inside the row: the glyph was lifted
            // in `icon_centre` by half the rule and its gap, so the pair is what reads centred.
            let y = icon_rect.bottom() + SWATCH_GAP;
            let x = icon_rect.center().x - SWATCH_W / 2.0;
            self.ui.painter().rect_filled(Rect::from_min_size(pos2(x, y), vec2(SWATCH_W, SWATCH_H)), 0.0, sw);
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
            // In a split cell the caret sits in its own segment, centred; elsewhere it follows the
            // label (or the glyph of an icon-only cell) at a small, constant gap.
            let at = if c.split_segment() {
                pos2(r.right() - SPLIT_W / 2.0, r.center().y + 1.0)
            } else if c.label.is_empty() {
                pos2(icon_rect.right() + 7.0, y + 1.0)
            } else {
                pos2(x + w + 7.0, y + 1.0)
            };
            icons::paint(self.ui.painter(), Rect::from_center_size(at, vec2(9.0, 9.0)), Icon::Chevron, t.text_dim);
        }
    }

    /// Put a real widget in a cell (the font-size field, the table-style gallery, which run their
    /// own `Ui`). A widget past either rail is not built at all — the same rule a cell follows, so a
    /// control the band is not showing takes no click, no hover and no focus, and contributes no
    /// accessibility node.
    pub(crate) fn widget(&mut self, row: usize, w: f32, f: impl FnOnce(&mut Ui, Rect)) -> Rect {
        let r = self.take(row, w, false);
        self.breaks.push(r.left() - self.content_origin);
        self.max_cell = self.max_cell.max(r.width());
        let hidden = r.right() > self.limit + LIMIT_SLACK || r.left() < self.left_limit - LIMIT_SLACK;
        if !hidden {
            self.painted = self.painted.wrapping_add(1);
            self.drawn_right = self.drawn_right.max(r.right());
        }
        let mut child = self.ui.new_child(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::left_to_right(egui::Align::Center)));
        if hidden {
            // Still built: the field owns the edit state and the commit-on-blur that runs when it
            // scrolls away, and its keytip needs the widget to exist. It is clipped to nothing and
            // disabled, so it paints nothing, takes no pointer and cannot be focused from the
            // screen; the shortcut path (HFS and friends) still runs its command.
            child.set_clip_rect(Rect::NOTHING);
            child.disable();
        }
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
    fn a_split_verb_keeps_its_divider_five_pixels_past_its_label() {
        // The arrow is a segment of the button, not a glyph drawn over the label: the divider
        // sits SPLIT_GAP after the text and the 14 px segment follows it, so the label never
        // crowds the caret.
        let out = in_band(|g, out| {
            let c = Cell::new(Icon::SortFilter, "data.sort").label("Sort").split();
            let label = g.label_width("Sort");
            let w = g.cell_width(&c);
            let (main, arrow) = g.halves_at(&c, w, false);
            out.push((main.rect, arrow.rect, label));
        });
        let (main, arrow, label) = out[0];
        let text_end = main.left() + ICON_W + 2.0 + label;
        assert_eq!(arrow.left() - main.left(), main.width(), "the arrow starts where the main half ends");
        assert_eq!(arrow.width(), SPLIT_W);
        assert_eq!(main.right() - text_end, SPLIT_GAP, "label to divider");
        const { assert!(SPLIT_GAP >= 4.0, "the reference keeps at least 4 px between the label and the divider") };
    }

    #[test]
    fn an_icon_only_split_has_no_word_to_clear() {
        // U▾, borders▾, the fill and colour buttons: the divider sits on the icon slot's edge,
        // because there is no label between the glyph and the caret.
        let out = in_band(|g, out| {
            let c = Cell::new(Icon::Underline, "home.underline").row(1).split();
            let w = g.cell_width(&c);
            let (main, arrow) = g.halves_at(&c, w, false);
            out.push((main.rect, arrow.rect));
        });
        let (main, arrow) = out[0];
        assert_eq!(main.width(), ICON_W);
        assert_eq!(arrow.width(), SPLIT_W);
    }

    #[test]
    fn a_bare_icon_centres_in_its_slot_and_in_a_wide_paired_column() {
        let out = in_band(|g, out| {
            let narrow = Cell::new(Icon::Redo, "data.reapply");
            let r = g.take(0, ICON_W, false);
            let narrow_centre = g.icon_centre(&narrow, r).x;
            let top = Cell::new(Icon::Sum, "formulas.autoSum").label("AutoSum");
            let bottom = Cell::new(Icon::Redo, "data.reapply").row(1);
            let (_, (_, b)) = g.pair(top, bottom);
            // A cell of the same shape as the bare icon that went into the pair.
            let bare = Cell::new(Icon::Redo, "data.reapply").row(1);
            out.push((narrow_centre, r.center().x, g.icon_centre(&bare, b.rect).x, b.rect.center().x));
        });
        let (narrow_centre, slot_centre, icon_centre, column_centre) = out[0];
        assert_eq!(narrow_centre, slot_centre, "a 25 px slot centres its 20 px glyph");
        assert_eq!(icon_centre, column_centre, "a bare icon centres in a wider paired column");
    }

    #[test]
    fn the_glyph_is_twenty_pixels_inside_a_twenty_five_pixel_slot() {
        // The reference's glyphs are 20 px; the 25 px slot leaves 2.5 px either side, which is
        // also what the 20 px keytip badge covers.
        assert_eq!(ICON, 20.0);
        const { assert!(ICON <= ICON_W, "the glyph must fit its slot") };
    }

    #[test]
    fn a_field_is_control_high_and_keeps_its_width() {
        let out = in_band(|g, out| {
            let r = Rect::from_min_size(pos2(10.0, 20.0), vec2(100.0, ROW_H[0]));
            out.push((r, field_frame(g.ui(), r, false)));
        });
        let (r, frame) = out[0];
        assert_eq!(frame.width(), r.width());
        assert_eq!(frame.height(), CONTROL_H);
        assert_eq!(frame.center(), r.center(), "the frame centres in the row, not on its top");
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

    /// Runs one frame with the rail at `limit` px, the way the ribbon's scroll area sets it.
    fn in_band_limited<T>(limit: f32, f: impl FnOnce(&mut Group, &mut Vec<T>)) -> Vec<T> {
        let ctx = egui::Context::default();
        ctx.set_fonts(theme::font_definitions());
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique("ribbon_band_limit"), limit));
        let mut out: Vec<T> = Vec::new();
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
    fn a_cell_that_would_run_past_the_rail_is_not_painted() {
        // The rail sits where the second cell ends. The third paints nothing and takes no input,
        // but its response is anchored on the rail (a menu it opens by shortcut must land on
        // screen, not at a far corner). The cells that stay do not move (the next test).
        let probe = in_band(|g, out| {
            let mut rights = Vec::new();
            for cmd in ["home.bold", "home.italic", "home.underline"] {
                rights.push(g.cell(Cell::new(Icon::Underline, cmd)).rect.right());
            }
            out.push((rights, g.painted));
        });
        assert_eq!(probe[0].1, 3, "with no rail every cell paints");
        let rail = probe[0].0[1];
        let out = in_band_limited(rail, |g, out| {
            let mut seen = Vec::new();
            for cmd in ["home.bold", "home.italic", "home.underline"] {
                let r = g.cell(Cell::new(Icon::Underline, cmd));
                seen.push((r.rect.right(), r.has_focus(), r.clicked()));
            }
            out.push((seen, g.painted));
        });
        assert_eq!(out[0].1, 2, "two cells paint; the third does not");
        let (right, focused, clicked) = out[0].0[2];
        assert!((right - rail).abs() < 0.5, "the hidden cell answers from the rail, not from its layout: {right} vs {rail}");
        assert!(!focused && !clicked, "and it takes no focus and no click: {focused} {clicked}");
    }

    #[test]
    fn hiding_the_tail_does_not_move_the_cells_that_stay() {
        let cells = |g: &mut Group, out: &mut Vec<f32>| {
            for cmd in ["home.bold", "home.italic", "home.underline"] {
                out.push(g.cell(Cell::new(Icon::Underline, cmd)).rect.left());
            }
        };
        let full = in_band(|g, out| cells(g, out));
        let cut = in_band_limited(full[1] + ICON_W, |g, out| cells(g, out));
        assert_eq!(&cut[..2], &full[..2], "the visible prefix keeps its layout: the rail never re-flows the band");
    }

    #[test]
    fn a_column_that_would_run_past_the_rail_hides_both_rows() {
        // The paired column is measured from its wider label, so the pair makes one decision: the
        // labelled row and the row under it are hidden together, never one half of the column.
        let pair = |g: &mut Group, out: &mut Vec<(f32, f32, bool, u32)>| {
            let ((top, _), (bottom, _)) =
                g.pair(Cell::new(Icon::Paste, "home.paste").label("Paste with a long label"), Cell::new(Icon::Sum, "formulas.autoSum").row(1));
            out.push((top.rect.right(), bottom.rect.right(), top.has_focus() || bottom.has_focus(), g.painted));
        };
        let probe = in_band(|g, out| pair(g, out));
        assert_eq!(probe[0].3, 2, "with no rail the pair paints both halves");
        let rail = probe[0].0 - 1.0;
        let cut = in_band_limited(rail, |g, out| pair(g, out));
        assert_eq!(cut[0].3, 0, "one column, one decision: both halves hidden");
        assert!((cut[0].0 - rail).abs() < 0.5 && (cut[0].1 - rail).abs() < 0.5, "both halves answer from the rail: {cut:?}");
        assert!(!cut[0].2, "and neither takes focus: {cut:?}");
    }

    #[test]
    fn a_group_with_nothing_painted_draws_no_hairline() {
        // A hidden group must not leave its separator behind as a stray line at the edge; the cell
        // itself keeps its place and its name.
        let out = in_band_limited(0.0, |g, out| {
            let r = g.cell(Cell::new(Icon::Underline, "home.bold"));
            out.push((r.rect.right(), r.has_focus(), r.clicked(), g.painted));
        });
        assert_eq!(out[0].3, 0, "nothing painted past a rail at the band's start");
        assert!(out[0].0 > 0.0 && out[0].0 <= 12.5, "the hidden cell answers from a sliver on the band's edge: {}", out[0].0);
        assert!(!out[0].1 && !out[0].2, "and it takes no focus and no click: {} {}", out[0].1, out[0].2);
    }
}
