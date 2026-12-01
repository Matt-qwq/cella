# The feel round

> **Last reviewed:** 2026-12-01 · **Last updated:** 2026-12-01 · **Change:** created — the focus moves from
> closing Excel gaps to what a user feels on every keystroke: typing latency, IME composition, caret and
> selection semantics, font rendering, and the feedback a slow operation gives.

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
| **F3** | Font rendering | "the grid looks like a spreadsheet, not a demo" | a snapshot contact sheet — Latin, CJK, mixed, bold, italic at 100 / 125 / 150% zoom — committed as an image test; the cell's own family, size, weight and slant are what is drawn (already true) and the default face resolves on Windows, macOS and Linux | 3–4 h |
| **F4** | Caret and selection | "double-click picks the word, Ctrl+arrow jumps, Home goes to A" | one test per Excel gesture: double-click word, triple-click line, Ctrl/Alt+arrow, Home/End, Shift+click range, drag past the edge auto-scroll, Alt+Enter newline in a cell, F2/Esc, Tab after autocomplete | 4–6 h |
| **F5** | Feedback for slow work | "a 400 ms recalculation tells me it is working" | a busy indicator for any command over 100 ms, with the command named in the status bar, and Esc where a cancel exists; measured by a test that runs a slow command and reads the indicator state | 3–4 h |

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