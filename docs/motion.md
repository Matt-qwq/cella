# Motion

> **Last reviewed:** 2026-12-02 · **Last updated:** 2026-12-02 · **Change:** the round is closed — five of the
> six slices landed, one was cut after it failed its own rule, and the recalculation says its size instead of
> pretending to have a progress bar.

## Why this round exists

The theme switches every widget animation off on purpose (`theme::apply`: `animation_time = 0`,
`scroll_animation = none()`). That was right for what Excel animates — a ribbon that fades in, a
dialog that slides, a hover that grows — because a work tool is not a website and a 120 ms fade is
waiting, not polish.

But some motion is not decoration: it says *something is happening* (a save that takes 400 ms) or
*this is the range you copied* (a dashed border that walks, so a still border is not mistaken for a
selection). Those carry information that a still frame cannot, and they are worth their cost — as
long as the cost is measured and the person can turn the movement off.

## The rules (M0)

1. **Motion that means something.** Every entry below replaces a *question the user would ask* ("did
   it save?", "what did I copy?"). Anything that only decorates stays off.
2. **Cheap by construction.** An animation paints only while it is visible, requests repaints at the
   rate it needs (the copy border at 8–16 fps, not 60), and never costs a layout pass: both landed
   animations are a few filled quads and one repeated rect.
3. **Reduced motion is a first-class setting**, not an afterthought: File ▸ Options ▸ Editing ▸
   Reduce motion stops the movement and keeps the information (the border is still there, the
   progress bar still fills).
4. **Interruptible.** An animation never blocks input: the save bar is painted on the frame *before*
   the work blocks, so the window that shows it is the one the screen keeps.
5. **Measured.** Each one has a test that asserts its timing maths and a cost note; the status bar
   animation is inside the 0.3 ms frame budget the perf ruler enforces.

## The list

| | what | what it says | state |
| --- | --- | --- | --- |
| **M1** | Save progress | "this is being written, and it is 35 % done" — a track that fills, with the
  stage named, shown before a save that will block, then a toast when the file is on disk | landed 12-01
| **M2** | Copy/cut border | "this range is on the clipboard" — the dashes march at 16 pt/s, one dash
  every half second | landed 12-01 |
| **M3** | Toast in/out | a toast that appears instantly reads as an error; 120 ms of fade and 6 px of
  rise make it a message | landed 12-01 |
| **M4** | Fill-handle and drop preview | the outline the drag will land on, drawn before the mouse
  is released | landed 12-01 |
| ~~M5~~ | ~~Chart/table insert~~ | dropped 12-01: it answers no question — the object appearing
  *is* the answer — and it would delay the result by 160 ms | cut |
| **M5** | Undo/redo and paste: mark what changed | "what did that just do, and where?" — the view
  goes to the restored selection, an amber tint marks a change that fits on screen, a 22 px marker
  marks one that does not, and the status bar names the range | landed 12-01 |
| **M6** | Recalculation: how much is left | "is it still calculating, and how big was it?" — the
  status bar names the size of the last pass, because the bar itself cannot move | landed 12-02 |

## M1, save progress (12-01)

A command runs on the UI thread, so a save that takes 400 ms freezes the window; the status bar
pill from the feel round (F5) says *that* a command is running, but only after it has been slow
once. A save is announced **before** it blocks when it is likely to: the stored cells say how much
there is to write (150,000 is the threshold), and a command that measured slow last time keeps its
indicator. The bar has a track and a fill — a save knows it has stages — and the frame that puts it
up is the one the screen keeps while the bytes are built. When the file is on disk, a `Saved` toast
confirms it (WPS's check mark, without the dialog).

Small workbooks save in one frame and show nothing: a 16 ms flash is worse than silence.

## M2, copy and cut (12-01)

The border existed and was static. It now walks: `ants_offset` moves the dash offset 16 points a
second over an 8-point period, so one dash travels per half second — slow enough to read as motion,
cheap enough to repaint at 60 ms. Reduced motion parks the offset at zero; the border is unchanged,
only still.

## M3, the toast (12-01)

A toast that appears at full opacity on the frame it is created reads as an error, not a message: the eye
catches a hard edge and calls it a failure. It now arrives over 120 ms of fade and six pixels of rise, stays
2.5 s, and leaves over 180 ms. Every one of those is a function of the toast's age, so a dropped frame changes
nothing — the toast does not jump, it simply skips a step. Reduced motion keeps the toast and its lifetime and
takes away the fade and the rise: it appears, it stays, it goes.

Tests: `the_toast_fades_in_and_out` (born transparent, opaque after the entrance, gone by the end of its life,
monotone in between, and all of it flat under reduced motion).

## M4, drag previews (12-01)

Three drags drew their target the instant the mouse moved: the fill handle's dashed rectangle, the outline of a
range being moved, and the accent line where a column lands. On the first pixel of movement that is wrong — the
outline at full weight says the drop already happened. Each one now arrives over 90 ms, on the same easing
curve as the toast. Under reduced motion the preview is there from the first frame, only still.

The frames for the fill and move cases come from `motion_shot --drag`, which presses on the copied range's
border and moves the pointer before rendering; a headless render has no pointer of its own.
Test: `a_drag_preview_arrives_instead_of_popping` (born at zero, half arrived at half the time, full weight
after 90 ms, monotone, and at once under reduced motion).

## M5, what changed (12-01)

"Where did that undo go?" is a real question on a million rows, and the answer has three parts:

1. **The view goes there.** Undo and redo restore the selection the engine recorded with the edit
   (`d.selection = e.selection`), and the UI sets `ensure_visible`, so the sheet scrolls to the
   changed area instead of leaving it off screen. A paste sets its own selection. This is O(1).
2. **A change that fits on screen** gets an amber tint and outline for 140 ms. Amber on purpose:
   the restored range *is* the selection, and a green flash would be indistinguishable from it.
3. **A change bigger than the window** gets a 22 px amber marker at its top-left corner plus a
   status-bar line for 1.6 s (`Undo A1:A1048576`). The marker is what makes a million-row range
   visible at all: its border is off screen, and tinting the viewport would say "somewhere".

The cost is what makes it usable at scale: the flash paints **one rectangle** (or one 22 px
square), never anything proportional to the range, and asks for frames at 16 ms for 140 ms, then
stops. Nothing scans the changed cells — the range comes from the selection, not from a diff.
Reduced motion turns the fade into a short static marker (the information, without the pulse).

Tests: `undo_marks_what_it_changed` (the flash and the note name the restored cell) and
`a_change_bigger_than_the_window_is_a_marker` (the kind rule); frames for both cases come from
`motion_shot --flash` and `--flash-big`.
### Measured at a million rows (12-01)

`cargo run --release -p cella-ui-egui --example bench_feel -- --rows=1000000`:

| | ms |
| --- | --- |
| undo of an edit 1,000,000 rows down | **1.46** |
| the frame after that undo (flash on) | **1.47** (the first frame re-lays the grid) |
| flash frames, p50 | **0.72** |
| a frame with no flash | **0.58** |
| undo of a whole-column edit | 1.49 |
| the frame after it (marker) | 56.10 |
| the same frame with no flash | 0.64 |

The flash itself is free — 0.1 ms of noise against a 0.58 ms baseline, and the marker case is
identical. The 56 ms is **not** the marker: it is the status bar's statistics, recomputed for a
new revision over a selection of 1,048,576 cells (a whole-column selection costs 57.08 ms on its
own, and the next frame 0.81 ms). So the cost was already there for any whole-column selection;
the undo just puts the user in front of it more often.

**Fixed the same day.** The statistics for a big selection are now measured on a worker thread over
the sheet's `Arc` (which is already an `Arc<Sheet>`, so the clone is free), with the status bar
showing nothing until the answer arrives — a stale Sum is a wrong answer — and a 16 ms repaint
request while the job runs. Selections over empty rows stay on the frame: the threshold counts
*stored* cells inside the selection, so a whole-column selection over a small sheet is still
instant. Measured again at a million rows:

| | before | after |
| --- | --- | --- |
| a whole-column selection, first frame | 57.08 ms | **1.10 ms** |
| undo of a whole-column edit, its frame | 56.10 ms | **1.18 ms** |
| undo of an edit 1,000,000 rows down | 1.46 ms | 1.50 ms |
| the frame after it (marker on) | 1.47 ms | 1.33 ms |
| marker frames, p50 | 0.72 ms | 0.57 ms |

Test: `a_big_selection_is_measured_off_the_frame` (the first call returns nothing, the job is
running, the answer arrives and is cached).
## M6, recalculation (12-02)

"What is it doing, and is it still doing it?" On a million-row sheet a full recalculation (F9) blocks the
window for **892 ms** (`cargo xtask perf --scenario=f9.calculateNow --rows=1000000 --repeat=2`, release
build, 2026-12-02; the edit's own recalculation is 474 ms). Excel shows a filling bar for this because its
calculation runs off the frame. Ours runs on it.

That is the whole design constraint: a bar painted before the pass cannot fill *during* it, so a bar that
appears to fill is showing a number from before the work started. Rather than draw that, the status bar says
the one honest thing available — **how big the last pass was**:

> Recalculating 1,048,576 cells…

The count comes from the engine (`Calc::last_recalc_cells`), so it costs nothing to read; below 10,000 cells
the pass is a frame and the label stays the plain command name (`Calculate Now…`). The number is last time's,
which is the point: the second F9 on a big workbook is the one a person is likely to interrupt.

A moving bar would need the pass to hand the frame back between dependency levels — a resumable or off-thread
recalculation. That is 16–24 h of calculation-engine work and it belongs in the performance list, not here;
when it lands, this label becomes a real progress bar for free.

Test: `a_recalculation_says_how_big_it_is` (the size above the threshold, the plain name below it, and the
count staying with the recalculation rather than leaking onto the next command's label).

## What was cut, and why (12-01)

**The chart/table insert settle.** It failed the round's first rule: the object appearing is already
the answer to "did it insert?", so 160 ms of fade answers nothing and costs the user 160 ms before
they can see the chart they just made. That is the same objection that turned Excel's animation off
in the first place. Recorded here so it is not proposed again on looks alone.
## What is already there (do not rebuild)

- The F5 machinery: a command that measured slow is deferred one frame and named in the status bar.
- Toasts (`widgets::toast`), the notice bar, and the spinner.
- `theme::apply` keeps `animation_time = 0`: the widget/popup fades stay off.