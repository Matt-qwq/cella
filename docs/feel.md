# The feel round

> **Last reviewed:** 2026-12-01 · **Last updated:** 2026-12-14 · **Change:** created — the focus moves from
> closing Excel gaps to what a user feels on every keystroke: typing latency, IME composition, caret and
> selection semantics, font rendering, and the feedback a slow operation gives.
> 12-14: the 100 % text curve moved from raw coverage to **0.90** (+5.8 % ink, measured on a four-step
> ladder of the contact sheet) and became a **0–100 weight setting** in File ▸ Options ▸ Editing
> (`options.textWeight`); the Arabic fallback gained Fedora's package folder, where it found no face
> at all.

Performance is no longer the risk (numbers below); **feel is**. Everything here is measured before it is
changed, and every slice lands with the test that pins it. The ranked gap list is on hold — see the
note at the top of [gaps.md](gaps.md).

## Why this round

The throughput numbers are already past what a user can perceive:

| what | measured | budget |
|---|---:|---:|
| idle frame, whole app, 1M rows | **0.91 ms** | 3 ms |
| scroll frame, 1M rows | **1.6 ms** | 6 ms |
| jump (Ctrl+Down / page) | **1.5 ms** | 8 ms |
| grid paint, 1,600-cell frame | **1.07 ms** median | — |
| a keystroke's store work, 1M rows | **0.9 ms** | 16 ms |
| edit with 100,000 dependents | **20–25 ms** | 100 ms |
| 1M-formula recalculation (F9) | **0.41 s** | — |

That last row is the one real wait left, and it is not the typing path: the loop a user runs — key →
editor → engine → paint — has **never been measured end to end**, with autocomplete open, a wide
conditional format and a 120 Hz display. That is what F1 is for.

## The slices

| # | Slice | The user story | Acceptance | Est |
|---|---|---|---|---|
| **F1** | Typing latency, measured | "I type fast and the cell keeps up, whatever the sheet" (measured 12-01: 0.97 ms p50 on the CPU path, one frame in flight since) | a `bench_feel` that types 20 characters, commits and undoes on 1k / 100k / 1M-row sheets, printing per-keystroke and commit-to-repaint percentiles: **p95 ≤ 16 ms** a keystroke, commit **≤ 50 ms** at 100k and **≤ 200 ms** at 1M, 120 Hz frame ≤ 8 ms | 4–6 h |
| **F2** | IME composition | "I type 中文 with the system IME and see what I am composing" | the preedit is drawn at the caret under an underline, a commit replaces it, Esc cancels, in both the in-cell editor and the formula bar; tests inject `Ime` events — **landed 12-01: a commit with no editor opens the edit and lands, a composition opens it too, updates replace each other, and Esc belongs to the composition** (`tests/ime_composition.rs`) | 3–5 h |
| **F3** | Font rendering | "the grid looks like a spreadsheet, not a demo" | a contact sheet (`examples/font_sheet.rs`) **audited 12-01**: seven scripts paint with real glyphs and correct shaping, Arabic gained the fallback face it lacked, and `tests/font_rendering.rs` pins geometry at 1.0/1.25/1.5 pixels per point | 3–4 h |
| **F4** | Caret and selection | "double-click opens the cell, Ctrl+arrow jumps, Home goes to A" | `tests/caret_and_selection.rs` **audited 12-01**: Home/Ctrl+Home, Ctrl+Arrow to the data edge and Alt+Enter were already right; **double-click-to-edit and Shift+Click were dead** (the press had already armed a drag, so the click handler skipped every release after the first) — both fixed and pinned | 4–6 h |
| **F5** | Feedback for slow work | "a 400 ms recalculation tells me it is working" | **landed 12-01**: every command's duration is measured; one that ran over 100 ms is queued, named in the status bar with a spinner for the frame that shows it, and run on the next frame (`tests/busy_indicator.rs`) | 3–4 h |

## F1, first measurement (12-01)

`cargo run --release -p cella-ui-egui --example bench_feel -- --rows=1000000` — a real frame (the app's
own `logic` + `ui` + tessellation, the app's font set, 1400 × 900) whose only input is the keystroke,
on a sheet of a million rows:

| what | p50 | p95 | max |
|---|---:|---:|---:|
| a typed character | **0.97 ms** | **1.45 ms** | 1.84 ms |
| a character in a formula (autocomplete open) | **0.85 ms** | **1.53 ms** | 1.53 ms |
| Enter (the commit) | **1.76 ms** | — | — |
| the first key of an edit | **1.11 ms** | — | — |

So the CPU path a keystroke takes is a millisecond — the delay a user feels was **presentation**:
eframe asks the presentation engine for two frames in flight by default (`SurfaceConfig::
HIGH_THROUGHPUT`), which queues a second frame behind the one being shown — up to 33 ms at 60 Hz
between the key and the glyph. The native window now asks for **one frame in flight**
(`SurfaceConfig::LOW_LATENCY`, `apps/cella/src/main.rs::native_options`), which is what egui-wgpu
recommends for a GUI whose GPU work is small. `crates/ui-egui/tests/typing_latency.rs` pins the
app-side half: a keystroke reaches the editor **in the frame it is sent** (so the first key starts the
edit and lands in it), every later key lands in its own frame, and Enter commits in its own frame.
## F2, what was wrong and what changed (12-01)

A composing IME does not send `Event::Text`: the platform sends `Ime::Preedit` while the candidate
window is up and one `Ime::Commit` with the final characters. egui's `TextEdit` handles both — but only
when one has focus. **With no editor open the grid only listened for `Text`, so the first thing typed
with a Chinese/Japanese/Korean IME reached nothing**: the composition opened no cell and the commit was
dropped. A second defect sat behind it: the editor consumed Esc, so an Esc meant to cancel the
composition cancelled the whole cell edit instead.

Three changes (`grid.rs`, `formula_bar.rs`, `editor.rs`):

- A commit with no editor open starts the cell edit with its characters; a preedit with no editor open
  starts an empty one, so the composition has a home and the IME's next (cumulative) update fills it.
- The editor tracks whether a composition is up, from the frame's own events, and **does not take
  Enter/Esc/Tab while it is** — the candidate window owns them; the next Esc, after the commit,
  cancels the edit as before.
- Enter, Tab and the rest keep their meaning the moment the composition commits (the flag clears in
  the same frame).

`crates/ui-egui/tests/ime_composition.rs` pins four cases: a commit with no editor, a composition
whose updates replace each other, Esc during a composition, and the formula bar's own composition.
## F3, the audit (12-01)

`cargo run --release -p cella-ui-egui --example font_sheet -- target/font_sheet_2x.png` renders the
matrix a workbook uses — Calibri regular/bold/italic, 等线, 宋体, Times New Roman, Arial, Consolas ×
Latin, 简体, 繁體, かな, 한글, العربية, देवनागरी, ไทย — offscreen at any scale. Looked at it: every
script paints its own glyphs at 11–12 pt, Arabic joins and runs right to left, the Devanagari
pre-base matra sits before its base, 宋体's Latin is serif where 等线's is not, and bold and italic
are real faces where the family ships them.

Two findings, both fixed:

- **An offscreen render painted empty boxes for every non-Latin script.** The desktop shell installs
  the font context before the first frame; `snapshot` (and the new sheet) never did, and `--fonts`
  only waits for the catalog to finish scanning — so a CJK snapshot was a picture of tofu. Both
  examples set the context up the way the shell does now, so a snapshot is what the window shows.
- **Arabic had no fallback face** (`sys-cjk-*`, Hangul, Thai, Lao, Hebrew, Devanagari, symbols, and
  no Arabic), so a workbook whose family carries no Arabic drew boxes on a machine with none. A
  `sys-arabic` entry — Segoe UI/Tahoma/Arial on Windows, Geeza Pro on macOS, Noto Sans Arabic or
  DejaVu Sans on Linux — closes it, behind any workbook face that already covers Arabic.

`tests/font_rendering.rs` pins the audit: each of the seven scripts paints glyph geometry in the
grid at 1.0, 1.25 and 1.5 pixels per point, so text cannot silently vanish or stop scaling.

**The grid splits a mixed cell into runs (12-01, the leftover).** A cell whose scripts no single face
covers used to fall back to the unshaped galley — right glyphs, no joining. `text.rs` now splits the
line where the covering face changes (`face_segments`), shapes each stretch with its own face and joins
them in the paragraph's visual order (`shape_segments`), so Han with Arabic keeps the Arabic's joining;
the per-run width check still falls back to the unshaped galley if epaint would draw a run differently.
`a_mixed_line_splits_where_the_covering_face_changes` pins the split.
## F4, the audit (12-01)

`crates/ui-egui/tests/caret_and_selection.rs` drives the gestures a user has in their fingers and
asserts the selection or the editor state. Three were already right — **Home** to column A of the row
and **Ctrl+Home** to the corner, **Ctrl+Arrow** to the last cell of a block and on to the next one,
**Alt+Enter** breaking the line inside a cell — and two were **dead**:

- **Double-click did not edit.** The grid's click handler only ran when the press had left no drag
  armed, and egui arms `Drag::Select` on the press of a drag-sensing widget: the first click worked,
  every release after it was skipped, so the double-click branch below was unreachable.
- **Shift+Click did not extend.** It lives in the same handler, so it was skipped for the same
  reason — a click landed as a plain selection on the new cell.

A new press now clears that leftover state (`app.grid.drag = Drag::None; drag_select = false`), so the
release that follows is a click again: the double-click branch, Shift+Click and a hyperlink click all
see it. The double-click itself keeps its own 450 ms wall-clock timer instead of egui's
`double_clicked()`, which the press-armed selection drag can swallow. The drag, fill-handle and
drag-select paths are unchanged and run their own release branch as before (`drag_cursor`'s ten tests
pin the transient state).
## F5, what a slow command says (12-01)

A command cannot paint while it runs — it is on the UI thread — so the only honest way to show one is
to paint **first** and run on the next frame. The app measures every command it runs and remembers the
ones over 100 ms (`SLOW_COMMAND_MS`); when such a command is asked for again from the UI, the request is
queued, the status bar shows a spinner and the command's name, and `logic()` drains the queue at the
start of the next frame. The frame that put the indicator up is what the window shows while the command
blocks.

- A command under the threshold runs immediately, as before, and one that has become fast is forgotten
  again — the one-frame delay is only ever paid by commands that actually block.
- The known-heavy ones — calculate, sort, subtotal, remove duplicates, advanced filter, sheet move —
  are **seeded**, so even their first run is announced; the first real measurement replaces the seed.
  Any other command's very first slow run is silent until it has been measured once.
- `record_command_time` is public: the perf rulers and tests can teach it a command's cost directly.

Tests: `crates/ui-egui/tests/busy_indicator.rs` — a command that ran long is named on screen and runs
one frame later, a fast command runs immediately, and a command that became fast is not deferred.
## The text weight, after the audit (12-01)

**The report was right, and the cause was measurable.** Cell text is rasterized by egui, and the
theme lightened the antialiased edges with a gamma of 1.4 (a deliberate earlier tuning: without it
text read as a bolded Excel). At 100 % a stem is one pixel wide, so lightening the edges removes
most of the stroke: measured over the same cell region, the 1.4 curve carries **10 % less ink** than
the raw coverage (solid pixels −12 %, soft edge pixels the same), and a magnified crop reads pale
next to a native Windows application. At 200 % the two are indistinguishable — the stems are two or
three pixels wide, so only a thin edge is affected.

The curve now follows the rasterization density (`theme::text_gamma`): **0.90 at 1×** (settled on
12-14, below), 1.2 at 2× and above, and the app re-applies it when the display or the interface
scale changes (`logic` watches `pixels_per_point`; egui rebuilds the glyph atlas when the option
changes).

### The 1× curve, settled at 0.90 (12-14)

Raw coverage was still lighter than what the reference draws. Measured on the contact sheet at
100 %, cropped to one 11 pt line and magnified 3× (`font_sheet --gamma N` renders the same pixels
every run — re-rendering a variant reproduces its PNG byte for byte):

| curve | ink over the same cell region | reads as |
| --- | --- | --- |
| 1.00 (the old 1×) | baseline | stems at 60–75 % alpha, pale next to WPS |
| 0.94 | +3.4 % | closer; the soft edges still thin |
| **0.90 (now)** | **+5.8 %** | solid stems, edges still clean |
| 0.86 | +8.3 % | letterforms start to look bold |

`TEXT_GAMMA_1X` is 0.90, which is weight 50 — the default stop of the Options ▸ Editing slider
(0 = raw coverage, 100 = 0.80). The 2× curve (1.2) and the smooth option (raw coverage) are
unchanged; the old Heavier text switch is weight 90. A half-covered edge gains 4 % alpha instead of
losing it, and test `light_text_is_darker_where_the_pixels_are_dense` pins the constant, the ends and
the direction.

The fallback faces — CJK, Hangul, Thai, Hebrew, Arabic, Devanagari, symbols — are now **rasterized
without hinting** at every density. A hinted CJK stroke at 12 pt is a one-pixel line with its curves
snapped square, which reads spiky next to macOS and Linux, both of which leave those scripts
unhinted; measured on the same cells, the unhinted characters carry fuller, rounder strokes. Latin
keeps its hinting: unhinted Latin at 1× is softer, not crisper (`+3 % ink, +12 % soft edge pixels`).

Two more knobs were measured and **left alone**: turning subpixel binning off changed nothing visible
at 1× (the glyphs are already hinted), and turning hinting off added 3 % more ink but 12 % more soft
edge pixels — softer, not crisper. If the 1× weight still reads wrong, hinting off is the next
experiment; it is one line in the same function.
## Smooth text: the switch (12-01)

Hinted stems are crisper and unhinted outlines are rounder, and which one a person wants is a taste,
not a fact — so File ▸ Options ▸ Editing has **Smooth text rendering (no hinting)**
(`options.softText`, persisted in `ui.json` like the other options). It turns epaint's hinting off
and sets the raw coverage curve; epaint rebuilds its glyph atlas for the change, so it takes effect
on the next pass, with no restart.

What the switch flips, measured on the contact sheet at 100 % (the sheet now carries a size ladder
of 8–20 pt below the face rows):

| dimension | hinted (default) | outlines (switch on) |
| --- | --- | --- |
| Latin 11 pt | stems snapped to the pixel grid, crisper | softer curves, ~3 % more ink |
| CJK 12 pt | already unhinted since 12-01 (`load_fallback`), so the switch changes little | same |
| 8–10 pt | hinting matters most; letters are boxier | rounder and easier to tell apart |
| 14–20 pt | nearly identical | nearly identical |
| 200 % display | nearly identical | nearly identical |

**Text weight** (`options.textWeight`, 0–100, default 50) is the second control, and it is a number
rather than a switch (12-14): the coverage curve runs from the raw antialiased coverage at 0 to 0.80
at 100, and 50 is the 0.90 the 1× curve settled on. It composes with the smooth switch — at 100 % the
smooth switch changes the hinting, not the curve, so the weight still decides the stroke; at 2× and
above the weight does not apply. File ▸ Options ▸ Editing draws the slider with a sample line in the
sheet's own face, and the page's own text redraws while it moves. "Heavier text" was the one-click
version of this (exponent 0.82 = weight 90): `options.boldText` still answers, setting 90 on and 50
off, and the contact sheet renders any stop (`--weight N`, `--soft`).

That last row is the honest limit: at 2× the rasterizer has enough pixels for the difference to
disappear. The switch is for 100 % displays, where it is the whole difference.
## What is already there (do not rebuild)

A survey of the editing path, so this round spends its hours on what is missing:

- **Function autocomplete** — a popup of up to 12 `ƒ NAME` entries, Up/Down, Tab/Enter to accept,
  the highlighted entry's description under the list and on hover (`formula_bar.rs`).
- **Argument hints** — the signature with the current argument in bold, the description below it, and
  `Ctrl+Shift+A` inserting the argument names, both languages (`formula_locale::signature`).
- **Point mode** — coloured references, a keyboard cursor and mouse pointing, and `F4` cycling
  `$` anchors.
- **Cell fonts** — the grid draws the cell's own family, size, weight and slant, with synthesised bold
  and italic where the face has none (`theme::cell_family`, `cell_synthesis`).
- **Column AutoComplete** from the values above the edited cell, behind `options.autoComplete`.
- Name Box, formula-bar expand, status-bar statistics, autofit and the snap grid.

## What this round will not do

Everything on the ranked list: the pinned corpus, Strict Open XML, legacy OLE objects, data-model
pivots beyond reading, fonts shipped per platform, and the large-workbook rest (dependent-chain
parallelism, a per-cell paste kernel). Those stay listed, unfixed, behind this round.

## How it is measured

- `crates/ui-egui/examples/bench_feel.rs` (new): drives a real edit loop through the same input path
  the window does, one sheet per run, and prints the percentiles.
- `cargo run -p cella-ui-egui --example snapshot` for the font contact sheet.
- The existing rulers stay: `cargo xtask bench-ui` (frame), `bench_commands` (per command),
  `cargo xtask perf` (release gate).