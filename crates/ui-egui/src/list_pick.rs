//! H: Data Validation list source, same-sheet range picker.
//!
//! The dialog's Pick range button sets `d.pick_requested`; the next `dialogs::show` calls
//! [`begin`], and while `d.list_pick` is set [`show`] replaces the dialog for that frame. The
//! picker keeps its own anchor/cursor cells (nothing touches the real selection, undo, journal or
//! data) and paints a visible outline in the grid; a compact floating bar above the grid (never
//! over pickable cells) shows the absolute
//! reference with the shared Use range / Cancel buttons. Click, click-drag, arrows and Shift+arrows
//! move the temporary range; Enter writes only `d.values["formula1"] = "$D$1:$D$3"` and clears the
//! picker — a range that is not one row/one column of at most 10,000 cells is refused in the bar
//! (Use range disabled, Enter a no-op), never truncated or reshaped into a list; Esc clears only the picker and gives the dialog back (the next Esc is the dialog's own
//! cancel). While picking, the grid's own pointer and key handling is intercepted (grid.rs), so
//! the sheet cannot be edited or the selection changed by a stray press, and sheet/workbook
//! switching stays with the dialog: this module never runs an engine command.

use cella_engine::core::{CellRef, MAX_COLS, MAX_ROWS, RangeRef};
use egui::{Key, Modifiers, Pos2, Rect, Stroke, StrokeKind, pos2};

use crate::SheetApp;
use crate::dialogs::Dialog;
use crate::theme::Tokens;

/// Largest list source a pick may produce: one row or one column of at most 10,000 cells.
const MAX_PICK_CELLS: u32 = 10_000;

/// The picker's temporary state for one dialog: the anchor cell where the range started and the
/// cursor (the moving end). Both are cells; rows/columns beyond the sheet are clamped.
#[derive(Clone, Debug)]
pub(crate) struct Pick {
    anchor: CellRef,
    cursor: CellRef,
    /// True after the first click: the range runs anchor..cursor; before the first click the
    /// cursor follows the pointer and the anchor is the cursor.
    has_range: bool,
    /// The current press started on the floating bar: hold-to-drag stays blocked until release
    /// so a press on Use range/Cancel can never become a sheet pick (no click-through).
    bar_press: bool,
    /// The sheet scroll when picking began. Every exit path (confirm or cancel) restores it,
    /// so a picking-time pan does not stick to the sheet the dialog returns to.
    scroll: egui::Vec2,
    /// Keyboard moves set this: the next grid frame scrolls the temporary cursor back into
    /// view, consuming it once (see `take_reveal`). Carried on the pick itself, not in grid
    /// state, so switching sheets cannot leave a stale reveal for another sheet.
    reveal: bool,
    /// (document uid, sheet) the pick started on; reveal and scroll-restore apply only while
    /// that sheet is still the active one.
    sheet: Option<(u64, usize)>,
}

impl Pick {
    /// The one-time reveal request for `sheet`: the cursor, once, if a keyboard move asked
    /// for it on this sheet. A mismatched sheet drops the request instead of carrying it over.
    pub(crate) fn take_reveal(&mut self, sheet: Option<(u64, usize)>) -> Option<CellRef> {
        let reveal = std::mem::take(&mut self.reveal);
        (reveal && self.sheet == sheet).then_some(self.cursor)
    }
}

/// The temporary range exactly as dragged (anchor..cursor, normalised): what the outline paints
/// and what the bar names, never a silently reshaped version of it.
fn raw_range(p: &Pick) -> RangeRef {
    let r0 = p.anchor.row.min(p.cursor.row);
    let r1 = p.anchor.row.max(p.cursor.row);
    let c0 = p.anchor.col.min(p.cursor.col);
    let c1 = p.anchor.col.max(p.cursor.col);
    RangeRef::new(CellRef::new(r0, c0), CellRef::new(r1, c1))
}

/// Why a dragged range cannot become a list source. Shown in the bar; an invalid pick is never
/// confirmed (no `formula1` write, the picker stays open).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PickIssue {
    /// More than one row and more than one column: a list source is one row or one column.
    NotSingleLine,
    /// A single row/column longer than [`MAX_PICK_CELLS`].
    TooManyCells,
}

impl PickIssue {
    fn message(self) -> &'static str {
        match self {
            PickIssue::NotSingleLine => "Pick one row or one column",
            PickIssue::TooManyCells => "Range is over 10,000 cells",
        }
    }
}

/// A pickable range: one row or one column of at most [`MAX_PICK_CELLS`] cells. Anything else is
/// rejected as-is — never truncated to 10,000 and never collapsed from two dimensions to one
/// column — so the user sees the range they actually dragged and the hint that names the problem.
fn validate_range(r: RangeRef) -> Result<RangeRef, PickIssue> {
    let rows = u64::from(r.start.row.max(r.end.row)) - u64::from(r.start.row.min(r.end.row)) + 1;
    let cols = u64::from(r.start.col.max(r.end.col)) - u64::from(r.start.col.min(r.end.col)) + 1;
    if rows > 1 && cols > 1 {
        Err(PickIssue::NotSingleLine)
    } else if rows.saturating_mul(cols) > u64::from(MAX_PICK_CELLS) {
        Err(PickIssue::TooManyCells)
    } else {
        Ok(r)
    }
}

/// The text a confirm would write to `formula1`, or `None` when the pick is invalid. The Use
/// range button's enabled state and the Enter/click confirm path both go through this, so an
/// invalid temporary range cannot be confirmed by mouse or keyboard.
fn confirm_text(p: &Pick) -> Option<String> {
    validate_range(raw_range(p)).ok().map(absolute_ref)
}

/// Whether sheet pointer handling must ignore this press/drag: the pointer is over the floating
/// bar, or the press started on the bar (it stays blocked while held, even dragged off the bar).
/// Restores the scroll the sheet had when picking began (only while that sheet is active).
fn restore_scroll(app: &mut SheetApp, pick: &Pick) {
    if pick.sheet == app.view_key()
        && let Some(v) = app.view_mut()
    {
        v.scroll = pick.scroll;
    }
}

fn bar_blocks(screen_pos: Option<Pos2>, bar_rect: Rect, press_started_on_bar: bool) -> bool {
    press_started_on_bar || screen_pos.is_some_and(|p| bar_rect.contains(p))
}

/// Rectangles to paint for a range: its rect intersected with each pane clip area, positive
/// area only. `Geo::range_panes` returns whole panes (frozen/scrolling quadrants of the cell
/// area), so painting those directly fills quadrant-sized blocks; the selection itself is
/// `range_rect`, clipped per pane like the grid's own drop-target paint (`visible_drop_target`).
fn pane_paint_rects(range_rect: Rect, panes: &[Rect]) -> Vec<Rect> {
    panes.iter().map(|p| range_rect.intersect(*p)).filter(|r| r.is_positive()).collect()
}

/// Estimated floating-bar width used only to clamp its x inside the window.
const BAR_W: f32 = 360.0;

/// Estimated bar height: one row, plus the hint line when the pick is invalid.
fn bar_height(with_issue: bool) -> f32 {
    if with_issue { 60.0 } else { 38.0 }
}

/// Where the floating bar goes: above the grid, over the non-cell chrome strip, never over
/// pickable cells (the old top-left-of-cells spot hid A1..D2, worst at 640x420 @200%). The bar's
/// bottom rests just above the grid's top edge; only when there is no room above the grid at
/// all does it fall back to the window top — still chrome, still not the cells.
fn bar_pos(cells_left: f32, grid_top: f32, safe: Rect, with_issue: bool) -> Pos2 {
    let h = bar_height(with_issue);
    let x = (cells_left + 8.0).clamp(safe.left() + 4.0, (safe.right() - BAR_W).max(safe.left() + 4.0));
    let y = (grid_top - h - 6.0).clamp(safe.top() + 4.0, (safe.bottom() - h).max(safe.top() + 4.0));
    pos2(x, y)
}

/// The absolute reference text shown in the bar and written to `formula1`, e.g. `$D$1:$D$3`.
fn absolute_ref(r: RangeRef) -> String {
    fn col_letters(mut col: u32, out: &mut String) {
        let mut buf = [0u8; 8];
        let mut n = 0usize;
        loop {
            buf[n] = b'A' + (col % 26) as u8;
            n += 1;
            if col < 26 {
                break;
            }
            col = col / 26 - 1;
        }
        for i in (0..n).rev() {
            out.push(buf[i] as char);
        }
    }
    fn abs_cell(c: CellRef, out: &mut String) {
        out.push('$');
        col_letters(c.col, out);
        out.push('$');
        out.push_str(&(c.row + 1).to_string());
    }
    let mut s = String::new();
    abs_cell(r.start, &mut s);
    if r.start != r.end {
        s.push(':');
        abs_cell(r.end, &mut s);
    }
    s
}

fn cell_bounds(c: CellRef) -> CellRef {
    CellRef::new(c.row.min(MAX_ROWS - 1), c.col.min(MAX_COLS - 1))
}

fn move_cursor(p: &mut Pick, dr: i64, dc: i64, extend: bool) {
    let next = CellRef::new(
        (i64::from(p.cursor.row) + dr).clamp(0, i64::from(MAX_ROWS - 1)) as u32,
        (i64::from(p.cursor.col) + dc).clamp(0, i64::from(MAX_COLS - 1)) as u32,
    );
    if extend {
        p.cursor = next;
        p.has_range = true;
    } else if p.has_range {
        p.cursor = next;
    } else {
        p.anchor = next;
        p.cursor = next;
    }
}

/// Starts the picker for the dialog's list Source: a single-cell starting point at the active
/// cell. Keeps the real selection untouched.
pub(crate) fn begin(app: &mut SheetApp, d: &mut Dialog) {
    let start = app.session.active().map(|doc| doc.selection.active).unwrap_or_default();
    let start = cell_bounds(start);
    d.list_pick = Some(Pick {
        anchor: start,
        cursor: start,
        has_range: false,
        bar_press: false,
        scroll: app.view().scroll,
        reveal: false,
        sheet: app.view_key(),
    });
    d.list_error = None;
}

/// Shows the picker for this frame (called instead of the dialog body).
pub(crate) fn show(app: &mut SheetApp, ctx: &egui::Context, d: &mut Dialog) {
    let Some(mut pick) = d.list_pick.take() else { return };
    if d.name != "dataValidation" {
        return;
    }
    // Reuse the geometry the grid built this frame (`grid::show` runs before the dialog, so it
    // is current). Without it (first frame, no sheet) wait for the next frame rather than
    // building a second Geo here with the wrong parameters.
    let Some(geo) = app.grid.geo.clone() else {
        d.list_pick = Some(pick);
        return;
    };
    pick.anchor = cell_bounds(pick.anchor);
    pick.cursor = cell_bounds(pick.cursor);

    // Keyboard: arrows move, Shift+arrows extend, Enter confirms, Esc cancels the picker only.
    // Pointer handling runs after the floating bar below, so the bar's own rect is known this
    // frame and presses on it can be kept out of the sheet pick.
    let rtl = geo.rtl;
    let mut deltas: Vec<(i64, i64, bool)> = Vec::new();
    // Shift+arrows first: egui's `matches_logically` lets a NONE pattern match an event carrying
    // extra Shift, so consuming NONE first swallows Shift+Down as a plain move and the range
    // never extends. Consuming SHIFT first leaves plain arrows for the NONE pass.
    for (mods, extend) in [(Modifiers::SHIFT, true), (Modifiers::NONE, false)] {
        let (up, down, left, right) = ctx.input_mut(|i| {
            (
                i.consume_key(mods, Key::ArrowUp),
                i.consume_key(mods, Key::ArrowDown),
                i.consume_key(mods, Key::ArrowLeft),
                i.consume_key(mods, Key::ArrowRight),
            )
        });
        if up {
            deltas.push((-1, 0, extend));
        }
        if down {
            deltas.push((1, 0, extend));
        }
        if left {
            deltas.push((0, if rtl { 1 } else { -1 }, extend));
        }
        if right {
            deltas.push((0, if rtl { -1 } else { 1 }, extend));
        }
    }
    let moved_by_keys = !deltas.is_empty();
    for (dr, dc, extend) in deltas {
        move_cursor(&mut pick, dr, dc, extend);
    }
    if moved_by_keys {
        // The temporary cursor may now sit outside the visible cells (at 320x210 only a row
        // or so shows): ask the next grid frame to scroll it back into view, and make sure
        // that frame runs even if no further input arrives. Pointer drags cannot leave the
        // visible cells, so they never set this.
        pick.reveal = true;
        ctx.request_repaint();
    }
    let enter = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
    let escape = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));

    // Paint the temporary range exactly as dragged (even when invalid, so the user sees the
    // two-dimensional / over-limit block the hint refuses): fill + 2 px accent outline, clipped.
    let range = raw_range(&pick);
    let issue = validate_range(range).err();
    if let Some(sh) = app.session.active().and_then(|doc| doc.wb.active()) {
        // `range_panes` are whole pane clip areas, not the selection: paint the range rect
        // clipped to each pane (positive area only), mirrored to screen for right-to-left
        // sheets via `mirror_rect` (which swaps left/right itself) and clipped to the cells.
        let full = geo.range_rect(sh, range);
        let clip = geo.mirror_rect(geo.cells);
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("list_pick")));
        let t = Tokens::get(ctx);
        for piece in pane_paint_rects(full, &geo.range_panes(range)) {
            let r = geo.mirror_rect(piece).intersect(clip);
            if r.is_positive() {
                painter.rect_filled(r, 0.0, t.sel_fill.gamma_multiply(0.55));
                painter.rect_stroke(r, 0.0, Stroke::new(2.0, t.sel_border), StrokeKind::Inside);
            }
        }
    }

    // A compact floating bar with the absolute reference and shared Use range / Cancel buttons,
    // clamped inside the window and placed above the grid over the non-cell chrome — never over
    // pickable cells (at 640x420 @200% a bar at the cells' top-left hid A1..D2). An invalid pick
    // disables Use range (shared button) and shows the reason under the row; Enter refuses too.
    let text = absolute_ref(range);
    let safe = ctx.content_rect();
    let at = bar_pos(geo.cells.left(), geo.rect.top(), safe, issue.is_some());
    let t = Tokens::get(ctx);
    let mut confirm = false;
    let mut cancel = false;
    let bar_rect = crate::widgets::floating_action_bar(ctx, egui::Id::unique("cell_list_pick_bar"), at, |ui| {
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(egui::RichText::new(crate::widgets::tr(ui, "Cells:")).color(t.text_dim).size(12.0));
                ui.label(egui::RichText::new(&text).strong().color(t.text).size(13.0));
                if crate::widgets::text_button_compact(ui, crate::widgets::tr(ui, "Use range"), true, issue.is_none()).clicked() {
                    confirm = true;
                }
                if crate::widgets::text_button_compact(ui, crate::widgets::tr(ui, "Cancel"), false, true).clicked() {
                    cancel = true;
                }
            });
            if let Some(issue) = issue {
                ui.label(egui::RichText::new(crate::widgets::tr(ui, issue.message())).color(t.danger).size(12.0));
            }
        });
    });

    // Pointer, after the bar so its rect is known this frame: a press inside the sheet cell area
    // sets the anchor (Shift extends), a drag moves the temporary cursor. A press on the bar —
    // or a drag that started there — is blocked (no click-through onto the cells under the bar),
    // and positions outside `geo.cells` never change the pick. Only anchor/cursor move here;
    // the real selection is untouched (grid.rs intercepts its own handling while picking).
    let before_pointer = (pick.anchor, pick.cursor);
    let pointer = ctx.input(|i| i.pointer.clone());
    let screen_pos = pointer.interact_pos().or(pointer.hover_pos());
    if pointer.primary_pressed() && screen_pos.is_some_and(|p| bar_rect.contains(p)) {
        pick.bar_press = true;
    }
    if !pointer.primary_down() {
        pick.bar_press = false;
    }
    let pos = screen_pos.map(|p| geo.mirror_pos(p));
    let shift = ctx.input(|i| i.modifiers.shift);
    if !bar_blocks(screen_pos, bar_rect, pick.bar_press)
        && let Some(p) = pos
        && geo.in_cells(p)
        && let Some(sh) = app.session.active().and_then(|doc| doc.wb.active())
    {
        let cell = geo.cell_at(sh, p);
        if pointer.primary_pressed() {
            if shift && pick.has_range {
                pick.cursor = cell;
            } else {
                pick.anchor = cell;
                pick.cursor = cell;
                pick.has_range = true;
            }
        } else if pointer.primary_down() && pick.has_range {
            pick.cursor = cell;
        }
    }
    // The outline and bar text above were painted from the pre-pointer range this frame, so a
    // pointer-driven change lands one frame late; schedule that frame explicitly or it may
    // never come when no further input events arrive.
    if (pick.anchor, pick.cursor) != before_pointer {
        ctx.request_repaint();
    }

    // Confirm only a valid pick: Enter or Use range on an invalid (two-dimensional / over-limit)
    // range writes nothing and keeps the picker open on its hint. Esc/Cancel clears only the
    // picker — the dialog, real selection, undo and data are untouched either way. Every exit
    // path (confirm or cancel) restores the pre-pick scroll; a refused confirm does not.
    if confirm || enter {
        if let Some(text) = confirm_text(&pick) {
            restore_scroll(app, &pick);
            d.values.insert("formula1".into(), serde_json::json!(text));
            d.list_pick = None;
        } else {
            d.list_pick = Some(pick);
        }
    } else if cancel || escape {
        restore_scroll(app, &pick);
        d.list_pick = None;
    } else {
        d.list_pick = Some(pick);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pick(anchor: (u32, u32), cursor: (u32, u32)) -> Pick {
        Pick {
            anchor: CellRef::new(anchor.0, anchor.1),
            cursor: CellRef::new(cursor.0, cursor.1),
            has_range: true,
            bar_press: false,
            scroll: egui::Vec2::ZERO,
            reveal: false,
            sheet: None,
        }
    }

    #[test]
    fn single_cell_and_single_line_picks_confirm() {
        assert_eq!(confirm_text(&pick((0, 0), (0, 0))).as_deref(), Some("$A$1"));
        assert_eq!(confirm_text(&pick((0, 3), (2, 3))).as_deref(), Some("$D$1:$D$3"));
        assert_eq!(confirm_text(&pick((4, 1), (4, 3))).as_deref(), Some("$B$5:$D$5"));
        // Exactly at the limit still confirms: one column of 10,000 and one row of 10,000.
        assert!(confirm_text(&pick((0, 0), (9_999, 0))).is_some());
        assert!(confirm_text(&pick((0, 0), (0, 9_999))).is_some());
    }

    #[test]
    fn diagonal_pick_is_rejected_not_collapsed_to_one_column() {
        let p = pick((0, 1), (2, 3));
        // The dragged range stays two-dimensional (painted/nameable as dragged) ...
        let raw = raw_range(&p);
        assert_eq!((raw.start.row, raw.start.col), (0, 1));
        assert_eq!((raw.end.row, raw.end.col), (2, 3));
        // ... validation refuses it and no confirm text exists for mouse or Enter to write.
        assert_eq!(validate_range(raw).err(), Some(PickIssue::NotSingleLine));
        assert_eq!(confirm_text(&p), None);
        // Backwards diagonal ditto, and it wins over the size check.
        let p = pick((10_000, 2), (0, 1));
        assert_eq!(validate_range(raw_range(&p)).err(), Some(PickIssue::NotSingleLine));
        assert_eq!(confirm_text(&p), None);
    }

    #[test]
    fn over_10000_cells_is_rejected_not_truncated() {
        // 10,001 rows / 10,001 cols: refused, not cut down to the first 10,000.
        assert_eq!(validate_range(raw_range(&pick((0, 0), (10_000, 0)))).err(), Some(PickIssue::TooManyCells));
        assert_eq!(confirm_text(&pick((0, 0), (10_000, 0))), None);
        assert_eq!(validate_range(raw_range(&pick((0, 0), (0, 10_000)))).err(), Some(PickIssue::TooManyCells));
        assert_eq!(confirm_text(&pick((5, 5), (5, 10_005))), None);
        // Reversed drag over the limit refuses too (no anchor-side truncation).
        assert_eq!(confirm_text(&pick((10_000, 0), (0, 0))), None);
    }

    #[test]
    fn raw_range_normalises_a_reversed_drag() {
        let raw = raw_range(&pick((3, 2), (0, 5)));
        assert_eq!((raw.start.row, raw.start.col), (0, 2));
        assert_eq!((raw.end.row, raw.end.col), (3, 5));
    }

    #[test]
    fn absolute_ref_uses_letters_past_z() {
        let r = RangeRef::new(CellRef::new(0, 26), CellRef::new(1, 27));
        assert_eq!(absolute_ref(r), "$AA$1:$AB$2");
    }

    #[test]
    fn keyboard_moves_only_the_temporary_cursor() {
        // No range yet: an arrow moves the single temporary cell (anchor follows).
        let mut p = Pick {
            anchor: CellRef::new(2, 2),
            cursor: CellRef::new(2, 2),
            has_range: false,
            bar_press: false,
            scroll: egui::Vec2::ZERO,
            reveal: false,
            sheet: None,
        };
        move_cursor(&mut p, 1, 0, false);
        assert_eq!((p.anchor.row, p.anchor.col), (3, 2));
        assert_eq!((p.cursor.row, p.cursor.col), (3, 2));
        // Extend: anchor stays, cursor end moves — the real selection is never touched here.
        let mut p = pick((2, 2), (2, 2));
        move_cursor(&mut p, 0, 1, true);
        assert_eq!((p.anchor.row, p.anchor.col), (2, 2));
        assert_eq!((p.cursor.row, p.cursor.col), (2, 3));
        // Restart after a range exists: a plain arrow moves only the cursor end.
        move_cursor(&mut p, 1, 0, false);
        assert_eq!((p.anchor.row, p.anchor.col), (2, 2));
        assert_eq!((p.cursor.row, p.cursor.col), (3, 3));
        // Clamped at the sheet corner instead of wrapping or overflowing.
        let mut p = pick((0, 0), (0, 0));
        move_cursor(&mut p, -1, -1, true);
        assert_eq!((p.cursor.row, p.cursor.col), (0, 0));
    }

    #[test]
    fn paint_rects_are_the_range_clipped_to_panes_not_the_panes() {
        // `range_panes` returns whole pane clip areas; painting those paints quadrant-sized
        // blocks. The picker must paint only `range_rect ∩ pane`, positive area only.
        let range = Rect::from_min_max(pos2(100.0, 100.0), pos2(180.0, 140.0));
        let panes = [Rect::from_min_max(pos2(50.0, 50.0), pos2(500.0, 500.0))];
        assert_eq!(pane_paint_rects(range, &panes), [range]);

        // Spanning the frozen/scroll split: two pieces that reassemble the range, neither
        // the size of its pane. (`span`, not `range`, so the touching case below still
        // touches the original range's right edge at x=180.)
        let span = Rect::from_min_max(pos2(150.0, 100.0), pos2(250.0, 140.0));
        let panes = [Rect::from_min_max(pos2(50.0, 50.0), pos2(200.0, 500.0)), Rect::from_min_max(pos2(200.0, 50.0), pos2(500.0, 500.0))];
        let pieces = pane_paint_rects(span, &panes);
        assert_eq!(pieces.len(), 2);
        assert_eq!(pieces.iter().map(|r| r.width()).sum::<f32>(), span.width());
        assert!(pieces.iter().all(|r| r.width() < 300.0 && r.height() == span.height()));

        // Outside every pane, or merely touching an edge (zero-area overlap): nothing paints.
        let away = Rect::from_min_max(pos2(600.0, 600.0), pos2(700.0, 640.0));
        assert!(pane_paint_rects(range, &[away]).is_empty());
        let touching = Rect::from_min_max(pos2(180.0, 100.0), pos2(300.0, 140.0));
        assert!(pane_paint_rects(range, &[touching]).is_empty());
        assert!(pane_paint_rects(range, &[]).is_empty());
    }

    #[test]
    fn bar_sits_above_the_grid_never_over_cells() {
        let safe = Rect::from_min_max(pos2(0.0, 0.0), pos2(800.0, 600.0));
        // Room above the grid: the bar's bottom stays above the grid's top edge (chrome strip),
        // with or without the extra hint line.
        for issue in [false, true] {
            let at = bar_pos(40.0, 200.0, safe, issue);
            assert!(at.y + bar_height(issue) <= 200.0, "bar covers the grid top: {at:?}");
            assert!(at.x >= safe.left());
        }
        // 640x420 @200% (320x210 logical): still above the grid, x clamped inside the window.
        let tiny = Rect::from_min_max(pos2(0.0, 0.0), pos2(320.0, 210.0));
        let at = bar_pos(28.0, 170.0, tiny, true);
        assert!(at.y + bar_height(true) <= 170.0, "bar covers cells at 640@200: {at:?}");
        assert_eq!(at.x, safe.left() + 4.0);
        // No room above the grid at all: fall back to the window top (chrome), not onto A1.
        let at = bar_pos(28.0, 30.0, tiny, false);
        assert_eq!(at.y, tiny.top() + 4.0);
    }

    #[test]
    fn take_reveal_is_one_time_and_bound_to_its_sheet() {
        let mut p = pick((0, 0), (2, 3));
        p.reveal = true;
        p.sheet = Some((7, 1));
        assert_eq!(p.take_reveal(Some((7, 1))), Some(CellRef::new(2, 3)));
        assert_eq!(p.take_reveal(Some((7, 1))), None, "consumed exactly once");
        // Another sheet: no reveal there, and the stale request is dropped, not carried over.
        p.reveal = true;
        assert_eq!(p.take_reveal(Some((7, 2))), None);
        assert!(!p.reveal);
        assert_eq!(p.take_reveal(Some((7, 1))), None);
    }

    #[test]
    fn floating_bar_blocks_presses_and_drags_started_on_it() {
        let bar = Rect::from_min_size(pos2(10.0, 10.0), egui::vec2(200.0, 40.0));
        // Press/drag over the bar (which floats over cells) never reaches the sheet pick.
        assert!(bar_blocks(Some(pos2(20.0, 20.0)), bar, false));
        assert!(!bar_blocks(Some(pos2(300.0, 20.0)), bar, false));
        assert!(!bar_blocks(None, bar, false));
        // A press that started on the bar stays blocked while held, dragged off the bar.
        assert!(bar_blocks(Some(pos2(300.0, 20.0)), bar, true));
    }
}
