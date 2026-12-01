# Motion

> **Last reviewed:** 2026-12-01 · **Last updated:** 2026-12-01 · **Change:** created — the round after the feel
> round: the few animations that carry information, designed and measured instead of inherited.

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
  rise make it a message | next |
| **M4** | Fill-handle and drop preview | the outline the drag will land on, drawn before the mouse
  is released | next |
| ~~M5~~ | ~~Chart/table insert~~ | dropped 12-01: it answers no question — the object appearing
  *is* the answer — and it would delay the result by 160 ms | cut |
| **M5** | Undo/redo and paste: mark what changed | "what did that just do?" — a 140 ms flash on the
  range an undo, a redo or a paste touched, once, no motion after | next |
| **M6** | Recalculation progress on a big sheet | "is it still calculating?" — the save bar's
  machinery for F9 when the workbook is large | next |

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

## What was cut, and why (12-01)

**The chart/table insert settle.** It failed the round's first rule: the object appearing is already
the answer to "did it insert?", so 160 ms of fade answers nothing and costs the user 160 ms before
they can see the chart they just made. That is the same objection that turned Excel's animation off
in the first place. Recorded here so it is not proposed again on looks alone.
## What is already there (do not rebuild)

- The F5 machinery: a command that measured slow is deferred one frame and named in the status bar.
- Toasts (`widgets::toast`), the notice bar, and the spinner.
- `theme::apply` keeps `animation_time = 0`: the widget/popup fades stay off.