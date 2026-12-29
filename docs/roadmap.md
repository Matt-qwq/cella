# Roadmap detail

> **Last reviewed:** 2026-12-28 · **Last updated:** 2026-12-28 · **Change:** Round four closed: [segmented XLSX saves](performance.zh-CN.md#第四轮-xlsx-保存优化) reduced save time and peak memory on both fixtures. Two-pair `COUNTIFS` now scans eligible columns. Round three passed all 12 CI steps. Single-range XLSB aggregates passed targeted checks; engine workbook measurements are available. Equation anchors now follow structural edits. The [execution queue](#execution-queue) supersedes the old wave order.

> **Earlier changes:** On December 1 the [feel round](feel.md) temporarily displaced the beta waves.
> 11-26: the renderer became inspectable, selectable and crash-aware after AMD's OpenGL driver crashed a session (DirectX 12 is the Windows default again; [rendering.md](rendering.md)). Earlier: minor (**round 52: the row-walk quadratic.** The cursor behind `iter_range`, `row`, `row_reader`, `iter_scan`, `visit_values` and a cut's `take_rows` asked the kind and style run stripes for **every cell from the first run**, so a thousand-column row was quadratic: the cut half of a block move cost 1.20 s wide against 0.30 s tall for the same eight million cells. A run position on the cursor: **move 2.03 → 1.11 s, sort 1.81 → 0.83 s, save 1.32 → 0.86 s, copy 852 → 557 ms** — four rows that all walk rows. Round 51's "the cut is the store's per-cell price, so packed rows are next" is retracted; the packed-row change is left as a guess for the write side only. Earlier: **the next stage is the measuring side.** The bench prices 11 of 299 commands (6 of the ~80 that can be pointed at a million rows), so the plan is a per-command timing catalogue (`cargo xtask bench-commands`), a CI check that refuses a command that is neither measured nor excused, the next scenario batches (AutoFilter, find/replace, paste a block, column edits, print/PDF, pivot refresh, conditional formatting) and a separate UI frame-time ruler — the historical round 40 differences were (VLOOKUP 9x, COUNTIF 3x, row insert 2x). Detail in `docs/performance.zh-CN.md` ("What the gate covers"). Earlier: **round 39 stopped a whole-column `XLOOKUP` building its column** (75 ms to build a million `Value`s and 45 ms to scan them became one packed walk that returns a reference): **`aggregate` 184.7 → 126.7 ms (−31.4 %, 6 of 6)**, `edit.recalc` 344.5 → 283.2 ms, the gate at **31/31** (`aggregate` 117 ms, 10 % of its budget) and a fresh external page (F9 0.307 s against Excel's 0.073, 4.2x; the edit **0.157 s against 0.171 — under Excel's for the first time**). Round 38 built the fill's batched column write and **reverted it**: 5 % for 400 lines in the packed store. Earlier: **round 37 killed the per-cell read behind the three aggregates** — the block builder walks values without building a `Cell` (113 → 50 ms a million cells), it asks the pass rather than the store which formulas are pending, a settled formula column folds from packed values (a million-cell `SUM` 139 → ~20 ms), `SUMIFS` walks both of its columns in one pass, a value fill no longer probes a million cells to learn it touched no formula, and the chain reads its operand column through a cursor: **`aggregate` 348 → 175 ms (−49.7 %), `edit.recalc` 567 → 400 → ~340 ms (−29.5 % then −14.3 %), `fill.autofill` 550 → 388 ms (−29.5 %)**, gate **31/31**. Earlier: **round 36 stopped F9 rebuilding the dependency graph** — the graph every edit maintains is now what the pass walks, so **1.046 → 0.406 s on the same file (−61.2 %, faster in 12 of 12 alternating runs)** and **0.40 s against Excel's 0.072 s (5.6x, from 16x)**, with the gate at **31/31** and a new `f9.calculateNow` scenario (100k 82 ms, 1M 832 ms, 52 % of budget). The rebuild stays where it is needed (structural edits, `fullCalcOnLoad`, the fuzzer's ground truth), `Calc::rebuilds` is a public diagnostic the new engine test asserts on, and the next stage's plan — command wrapper cost and aggregate kernels, the 3.6–6.9x the three-way table exposed — was the second performance study. Earlier: **round 35 closed the performance line** — gate **29/29** on an idle machine, round 34's save cost A/B'd at **+2.5 %** (1.59 → 1.63 s), and **F9 measured against Excel on the same file for the first time**: 1.05 s vs 0.064 s (16×), of which **0.71 s is the dependency-graph rebuild** our command does and Excel keeps; the evaluation proper is ~0.34 s (≈5×). Process memory 879 / 1,137 MB against Excel's 580 / 530. **The next measured gap is that rebuild**, not the evaluator. Earlier: **round 34 stopped storing a formula's text per cell** — it is the print of the shared shape at the cell (the invariant the shape work pins), so `Formula` is 48 → 32 bytes and **live heap 884.7 → 776.6 MB (−108.1 MB, −12.2 %)**, reopened 614.4, `formula text` 133.4 → 64.0 MB. The XLSX writer prints at save, the JSON writer materialises the text it always wrote (bytes unchanged), and the structural rewrite's fallback learned the old cell positions it needs. Earlier: **round 33 found the fill's number was a metric, not the drag** (34 % of `fill.values`
is per-command overhead and 16 % the harness's JSON; a real fill handle costs 157 ms at 1M) and
took the overhead −27.14 % (1M 1,464 → 1,067 ms, 8/8); the gate grew `fill.autofill` to protect
the drag itself. Earlier: **round 32 took the closure −13.3 % more** (a sort tells the recalculation which
moved cells hold a formula; closure 541 → 213 ms; 1M `sort.formulas` 2,912 ms) and recorded two
negative audits: the frame average is 1.59 ms with no frame dropped, and the +75 MB/h memory
drift did not reproduce over an hour. Earlier: **round 31 took the formula-body sort −28.9 %** (a new gate scenario first: `sort.formulas` 4.19 s at 1M; then only addresses whose formula shape changed are re-indexed, plus a printer that stops paying `core::fmt`): 1M 4,613 → 3,278 ms, 100k −24.9 %, gate 27/27. Earlier: **round 30 took the 1M sort a further −27.3 %** (gather in source order, and stripe offsets only re-walked when a cell's runs move): gate `sort.desc` 1M **2.06 s**, down from 3.80 s two rounds ago; 100k −18.85 %. Earlier: **round 29 found and fixed a memory regression a performance win had borrowed**: the heap re-measured 1.23 GB against 884 MB, all of it two evicted undo snapshots held for a later command that a stopped user never issues; an idle UI frame now drains them (884.7 MB / undo 212.4), with no change on the command path (sign tests INCONCLUSIVE, gate 25/25). Earlier: **round 28 took the 1M sort −12.6 %** (3,013 → 2,633 ms, 8/8, p=0.0039; 100k −11.4 %): the store's row write probes its band once a cell instead of three times, and a values-only sort skips 6M per-cell graph updates; an in-place permutation was built and reverted (band locality). Gate 25/25. Earlier: **round 27 landed three sign-tested knives**: the closure's second-dependent box (−18.4 % on the 2M-dirty edit), band-copy-tag pricing (−7.2 %), and the store's compare-before-write with a one-bit row find (−20.1 % built, −21.4 % reopened); gate 25/25. Earlier: **round 26 refuted the evaluator by measurement and deferred the undo release**: bytecode built, equivalence-proven, sign-tested a no-win (per-cell cost is kernel-bound); the attribution found the eviction destructor, and evicted undo steps now release on later cheap commands — built-case edit −30 % (8/8, p=0.0039), gate aggregate 443 ms, edit.recalc unchanged. Earlier: **round 25 fixed the soak's three findings and locked the budgets**: the two incremental-vs-full spill divergences and the suppressed-filter row-metadata save bug are fixed with red-first regressions (the 256 × 200 release soak green twice), the perf gate is twice-the-quiet-pass now and grew `mem_drift` and `save.repeat` (25/25 green), and the unmeasured workloads have numbers (pivots, PDF, Parquet, multi-sheet, the 100M paged case — performance.md). Earlier: **round 23 closed the performance line**: 2.90 → **0.971 GB** live (0.77 GB reopened), measured against Excel 16 and WPS 12.1 on one 70 MB file (open 3.3 s vs 8.0 / 10.7; recalc 0.75 s vs 0.31 / 15.3; idle 246 vs 35 / 288 MB), OpenGL the Windows default (183 MB lighter at the same 144 Hz), the 1M chain another −9–10 %, and a soak-found reference bug fixed. Earlier: the product position is recorded (§ Product position, 11-17): depth over breadth, measured against Excel only, upstream no longer tracked (read-only reference), and six things deliberately not built. Previously the memory round (11-17, two waves): byte accounting per part, then formula **shape sharing** — one interned tree per formula shape, 2M formulas → 3 shapes, a 1M-row autofill costs 0 parses, trees 768 → 12 MB — so a 1M × 6 workbook is **2.90 → 1.14 GB** live (reopened 2.18 → 0.95 GB; `Formula` 48 B, `Node` 16 B, no per-cell tree); a structural edit is rewritten once per shape (insert a row above 2M formulas 8.29 → 3.97 s, delete 8.61 → 3.59 s, rename 8.58 → 4.86 s), the graph's node table is per sheet (138.4 → 104.9 MB), and an undo restores a paged store behind a cost gate; with the graph index/packing (478.2 → 142.6 MB, nodes 172 → 138.4, areas 201.3 → 125.0), the parallel worksheet XML build (91 % → 46–49 % of a save) and a gated compressed history step (100k depth 4 → 15), **no scenario is slower**: save 3.7 → 1.97 s, open 5.5 → 4.08 s, recalc 2.3 → 1.81 s, rebuild 1.7 → 1.25 s. Previously minor (**N3.1, the query pipeline, 11-14**: a query is document data, the pipeline is a new L2 crate, eleven `data.query.*` commands load a query's result as a real sheet table, the Parquet reader landed and queries persist in our own `xl/cella/queries.json` part; previously **#10 is out of scope, 11-14**: the field machines behind those crash reports belong upstream, not to this repository, so the stability gate is not ours to close and the local net stays the soak. At that point the release run was still pending. 2026-11-13: **performance round**, measured before and after on one machine — `used_range` cached (6.5 ms → 10 ns at 1M rows; it ran twice per frame), conditional formats / chart layouts / sparkline paths kept across frames (grid paint on a 100k-row data bar 10.7 → 1.4 ms), a static defined name is a precedent not a dynamic reference (100,000-cell recalc per keystroke → 1 cell) and evaluates from a cache (at parity with an inline reference), the array guard asks the store instead of diffing it (1M-row keystroke 4.6 → 0.9 ms), and the parsed tree is handed back to the cell after a rebuild (a formula save stops rebuilding it three times; ~12 % of a save). `custom_filter_blanks` was reading the pre-bitmap hidden flag and is fixed, so the engine suite is green again. Round 18: the real-world corpus ran — 3,084 workbooks opened, 0 reader failures on valid files, 635 save/reopen with 0 mismatches, Excel 16 found the copies identical on 16 `.xlsx` files and all 37 readable `.xls`, so #1 is met in substance; the pinned corpus stays as the CI artefact (0–1 h). `cargo xtask corpus` gained printed warnings/errors, cloud-placeholder skipping, a much stronger digest and `--keep`. A real `.xls` used-range bug (a trailing styled column range) is fixed. At that point only #10 (field machines) and the release run remained) · **Target:** Microsoft Excel (Microsoft 365)

See the [summary](../ROADMAP.md), [gap evidence](gaps.md) and [assessment method](target-app-parity.md).

## Execution queue

**Stage: alpha.** This is the only current development order. Gap rankings, milestone numbers and past waves do not set priorities.

### Development

**Round four closed on 2026-12-28. Only the XLSX save change was retained.**

1. **[Save-only comparison](performance.zh-CN.md#第四轮-xlsx-保存优化).** Eligible single-worker exports send worksheet XML to compression in bounded segments. At 100,000 and 1,000,000 rows, paired median save times fell 23.55% and 24.06%, and process peak RSS fell 16.96% and 18.24%. All five pairs improved at each size on both measures.
2. **No opening gain.** The read candidate was withdrawn. In the final comparison, opening the million-row fixture took 0.55% longer by paired median (only 1/5 pairs improved). Results are limited to these two engine fixtures.
3. **Acceptance.** Saved files were byte-identical at each size. All 24 runs including warm-ups passed verification, and standard full CI passed 12/12 steps.

### December 29 results

**The working-context rounds closed.** Instead of waiting for users to hit silent data damage one command at a time, each editing command is now checked against the contexts it composes with, and the checks stay in the tree.

1. **Filter-hidden rows.** Clear, delete (cells and whole lines), copy/cut/paste, sort (refused at the engine level), fills in all directions, insert-cell shifts and Format Painter skip rows an AutoFilter hides; hand-hidden rows behave normally. Multi-area whole-row/column insertion works in one step.
2. **Merged cells and protection.** No write path lands in a merge's slave cells, and the central protection check compares styles as well as content, so clear-formats, Format Painter and format pastes respect locked cells (including never-stored ones).
3. **Tables and rules.** Typing below a totals-less table expands it; typing right of a table adds a column in the same edit — a typed header name when the header row itself is typed, else a generated `ColumnN` written back into the header cell — with the totals row, a non-text header typing and an already-occupied strip as pinned refusals; whole-table sorts exclude the totals row; conditional-format and validation formulas follow structural edits on both the whole-line and shift-cells paths. Cross-sheet references follow insertions, deletions and renames, and become `#REF!` explicitly when their target is deleted.
4. **Recalculation consistency.** Cycle detection marks the whole evaluation stack — including across suspensions at the nesting limit — so incremental and full recalculation agree. A 200-seed × 200-step release soak passes with zero invariant failures (the earlier run stopped at 30 seeds because seed 29 failed and broke the loop; that failure is fixed and pinned by a regression test).
5. **Menus and dialogs.** Insert Columns to the Right, accelerator letters that match WPS/Excel (F/L/H/D/I/R/V), whole-sheet selections no longer open shift dialogs from any entry point, and dialog flows (filter, sort, remove duplicates) are covered by UI scenario tests.
6. **Acceptance.** New suites: filter 41, merged 20, protected 44, cross-sheet 13, rules 26, tables 10, protection×filter 12, merge×filter 10, daily scenarios 10, UI scenarios 4. Engine library 807/807, calc library 182/182, clippy and fmt clean on both crates. Offline renders of all samples plus a 1,200-row fixture pass.

### Round three results

**Round three closed — full CI passed and workbook stages were measured.**

1. **Build and UI tests — resolved.** Core enables `monochrome_emoji_fonts` only as a development dependency. The `craft-ui` tests now use the current API and ASCII menu placeholders. All 55 UI tests across four suites passed, including the [five previous failures](#outstanding-issues-after-round-two). These were test updates, not changes to production UI behavior.
2. **Full CI — 12/12 steps passed.** The standard command ran without package exclusions, temporary feature injection or relaxed gates.
3. **[Workbook stage measurements](performance.zh-CN.md#第三轮工作簿分段计时) — complete.** Across both sizes, the combined worksheet pipeline accounted for about 87–89% of open and reopen time. Building the output bytes took 99.55% of save time, including XML generation and compression, not compression alone. No production code changed for profiling.

**Investigated in round four:** Separate worksheet inflation from decoding and XML serialization from compression, accounting for overlap and waits.

### Round two results

**Round two closed. Full CI failed.** Follow-up checks found no confirmed new failures. Round three resolved the build and UI test failures listed below.

1. **XLSB arithmetic — targeted checks passed.** [Live formulas](xlsb-import.md) support ordinary cell references (including `$`), integers, decimals, `+`, `-`, `*`, `/`, unary signs and parentheses, including right-nested expressions. The `cella-xlsx` filter `xlsb` passed 15/15 and engine `xlsb_formula` passed 1/1. Unsupported formulas such as powers and percentages retain cached values with a warning that they will not recalculate.
2. **XLSB aggregates — targeted checks passed.** `SUM`, `AVERAGE`, `MIN`, `MAX` and `COUNT` accept only one rectangular range on the same sheet. All five were checked after input edits, recalculation, saving as XLSX and reopening. Multiple arguments and bare ranges keep cached results with a warning that they will not recalculate. No XLSB writing. The `cella-xlsx` XLSB tests passed 18/18, engine library `xlsb` 3/3 and integration `xlsb_formula` 1/1.
3. **[Engine workbook benchmarks](performance.zh-CN.md#bench_e2e) — measured.** All 12 runs passed sample checks at 100,000 and 1,000,000 rows. Input hashes were unchanged. These are not GUI timings or budget checks.
4. **[GUI comparison](performance.zh-CN.md#2026-12-27-启动到首个稳定数据帧).** Median seconds from process launch to the first stable frame showing data (Cella / WPS): 0.855 / 3.085 at 100,000 rows and 6.615 / 15.476 at 1,000,000. Each had five valid runs per file. The final runs were not interleaved; these measurements do not establish a general ranking.
5. **Acceptance — full CI failed.** Supplementary checks are complete. Clippy passed with `craft-ui` excluded and `monochrome_emoji_fonts` temporarily enabled. Connector tests passed 7/7; formatting, documentation and the remaining static checks passed. Two XLSB tests affected by stale shared build artifacts passed after the affected artifacts were cleared.

### Outstanding issues after round two

**Round three update:** The build and UI test failures below are historical and resolved. The workbook phase breakdown is complete.

- **Build and test configuration.** Unmodified `craft-ui` tests produced 37 deprecation diagnostics and two compile errors. The original workspace test command also failed to build. With vendored code excluded, core tests required temporarily enabling `monochrome_emoji_fonts`. These workarounds do not establish a full CI pass.
- **Five UI failures across four suites.** Opening the Sort dialog from command search, IME Enter handling, Chinese PivotTable text and two duplicate-removal cases failed on the working tree both with and without the temporary feature. All five reproduced on HEAD: the Sort dialog test used the shared build directory; the other four used isolated build output.
- **Performance.** Opening (including reopening) and saving took most of the time at one million rows. The phase timings do not identify a code hotspot. No optimization was made on this evidence alone.

### Completed on December 27

**PERF-1 — Two-pair `COUNTIFS` scan.** In addition to the one-pair path, [the evaluator's `countifs_two`](../crates/calc/src/eval/reference_fns.rs) scans two static single-column ranges on the same sheet and rows with literal criteria. It preserves range clipping and evaluation budgets. Dynamic inputs, formula cells and spills use the general path. In the [release probe](../crates/calc/examples/perf_countifs.rs), whole-column evaluation at 1,048,576 rows fell from 21.1 to 1.78 ms sparse and 93.2 to 60.7 ms dense. [Method and memory results](performance.zh-CN.md#countifs) cover all eight value checks, not end-to-end latency. Filters: `countifs_scan` 12/12, `formula_oracle` 9/9, `budgets` 8/8, engine `criteria_scan` 9/9.

**DEV-1 — Limited XLSB formula import.** The first round covered ordinary cell references (including `$`), integers and left-associated multiplication. See [current formula support](xlsb-import.md) for the second-round extension. No XLSB writing. The `xlsb` filter passed 13/13 and engine `xlsb_formula` passed 1/1: `=A1*3` returned 30 after setting A1 to 10, then 12 after saving as XLSX, reopening and setting A1 to 4.

**FIX-1 — Equation anchors.** Inserting three rows at row 1 now moves a move-with-cells equation from B5 to B8. This regression failed before the fix and passed afterwards. [Equations follow the same anchor rules as shapes (`shift_sheet_features`)](../crates/engine/src/cmd/sheet.rs) for row and column inserts and deletions. Checks covered all three modes, undo/redo and XLSX save/reopen. The `equation` filter passed 5/5 and `sheet` passed 80/80; these are separate filters, not additive totals.

### December 26 results and verification

- **Completed in targeted checks:** [22 repairs](../ROADMAP.md#progress-log), a fix for stalled motion, and [external-link fixes](gaps.md#beta-blockers) for workbook positions and file-name binding. The external-link checks covered 141 existing cases and 32 additional cases, not all Excel behavior.
- **Pending verification:** Batched checks are not full CI. `cargo xtask ci` stopped at Clippy in vendored code. The pinned corpus was not rerun. Direct 100k and 1M timings met budgets, but the CPU-limited 100k gate exceeded the save and open budgets. The formal 1M gate and 100M-cell run were not performed.
- **Historical blockers:** The November corpus and release dependencies belong to the old waves. [0.13.0](../ROADMAP.md) shipped December 2; its results do not verify later changes.
- **Product exclusions:** [Product scope](product-scope.md) excludes eleven features from the UI and removes three outright. These are not development tasks.

## Product position (2026-11-17)

Owner's decision, recorded here because it sets the denominator: **depth over breadth.**

Cella is built for **data and agents** — open the files people actually send (`.xlsx`, `.xls`,
encrypted), hold a real data set (the query pipeline, Parquet, the DAX data model), let a program
drive every action (MCP, control channel, CLI), and be fast doing it. English and Simplified
Chinese, deliberately.

> **Scope supersedes the parity reading (2026-12-23):** [product-scope.md](product-scope.md)
> is the authority for what Cella will and will not surface — a deterministic local engine
> with AI-controllable interfaces, AI optional and off by default, and no goal of
> replicating every Excel button. "Measured against Excel only" below stays true as a
> measurement statement; the percentages in [target-app-parity.md](target-app-parity.md)
> are coverage instruments, not a completion target, and the eleven UI-hidden / three
> removed features there are not gaps to close.

- **Measured against Excel only.** The upstream line (`storytold/gridcraft`, forked at v0.11.1) is
  **no longer tracked**: the eighteen-batch adoption round of 11-16 is closed as the last planned
  port, there is no adoption queue and no "parity with upstream" figure, and the histories are not
  merged (284 files were rewritten on both sides of the fork; upstream has since moved its reusable
  layers onto shared `craft-*` crates, so its new code is increasingly glue over dependencies this
  repository deliberately does not take). The `upstream` remote stays configured as a **read-only
  reference** — "has upstream already fixed this?" is a fair input when a user reports a gap — but a
  fix lands here as our own work with our own tests.
- **Not built on purpose:** Python cells (`crates/sandbox`), twelve-language catalogs, real-time collaboration, mobile clients, an in-app assistant.
- **Breadth is filled only where it loses our user**: a real file that fails to open, a chart an
  analyst has to produce, a print that comes out wrong. [gaps.md](gaps.md) records evidence;
  nothing enters it to match a feature count.

<a id="current-focus-2026-12-01-the-motion-round"></a>

## Historical focus: motion (closed December 2)

The round covered animations that carry information — a save that says it is being
written, a copied range whose dashes walk — and nothing else: the widget fades and slides stay off
(`theme::apply` keeps `animation_time = 0`). [Motion](motion.md) has the rules (meaningful, cheap by
construction, reduced-motion aware, interruptible, measured) and the list; M1 (save progress), M2 (copy/cut border), M3 (toast entrance) and M4 (drop preview) landed 12-01; M5 and M6 landed December 2: a flash on what an undo, redo or paste changed, and the save bar's machinery for a big recalculation.

## The feel round, closed

**On December 1, interaction quality took priority over feature coverage.** The five slices
landed the same day — typing latency (one frame in flight), IME composition, the font audit, the two
dead click gestures, and busy feedback — and turned up four defects along the way ([feel.md](feel.md)
has the measurements). Their three leftovers landed the same afternoon:

- **A face per run in the grid**: a cell that mixes scripts is shaped in stretches, each with the
  chain face that covers it, so Han with Arabic keeps the Arabic's joining (the PDF's split, now in
  `text.rs`; the width check still guards it run by run).
- **A shaped `text_width` in the PDF**: centring, right alignment and wrapping measure what the page
  draws (`cella_pdf::shaped_text_width`), so an Arabic or Devanagari cell lines up.
- **A first-run busy seed**: the known-heavy commands (sort, calculate, paste, subtotal, remove
  duplicates, advanced filter, sheet move) say what they are doing the first time too; the first
  real measurement replaces the seed.

**The pinned corpus landed 12-01** ([corpus.md](corpus.md)): eighteen real-world workbooks from
Apache POI's test data, pinned by commit and sha256, fetched and verified by `cargo xtask corpus
--fetch` — 18 opened, 0 failed, 0 warnings, 18 save/reopen with zero mismatches. What is left of §1 is
running it where a network exists (CI stays offline).

The release run followed on December 2 (0.13.0).

| # | Slice | Acceptance | Est |
|---|---|---|---|
| **F1** | Typing latency, measured end to end | a `bench_feel` types, commits and undoes on 1k / 100k / 1M-row sheets: **p95 ≤ 16 ms** a keystroke, commit ≤ 50 ms at 100k and ≤ 200 ms at 1M — **measured 12-01: 0.97 ms p50 / 1.45 ms p95, commit 1.76 ms**, and the window now asks for one frame in flight (was two, up to 33 ms at 60 Hz) | 4–6 h |
| **F2** | IME composition (Chinese/Japanese/Korean) | **landed 12-01**: a commit with no editor opens the edit and lands, a composition opens it, updates replace each other, and Esc belongs to the composition until it commits (`tests/ime_composition.rs`) | 3–5 h |
| **F3** | Font rendering | **landed 12-01**: a contact sheet (`examples/font_sheet.rs`) audited seven scripts (all shaped correctly), Arabic got the fallback face it lacked, and `tests/font_rendering.rs` pins geometry at 1.0/1.25/1.5 pixels per point | 3–4 h |
| **F4** | Caret and selection | **landed 12-01**: `tests/caret_and_selection.rs` — Home/Ctrl+Home, Ctrl+Arrow to a block's edge and Alt+Enter were right; **double-click-to-edit and Shift+Click were dead** (a click left its drag state armed, so the next release skipped the click handler) and now work | 4–6 h |
| **F5** | Feedback for slow work | **landed 12-01**: commands are timed; one that ran over 100 ms is queued, named in the status bar with a spinner for one frame, then run (`tests/busy_indicator.rs`) | 3–4 h |

Already done, so the round does not rebuild it: function autocomplete with descriptions, argument
hints with the current argument in bold, `Ctrl+Shift+A`, point mode with coloured references and `F4`
anchors, the cell's own font family and weight, column AutoComplete, the Name Box, formula-bar expand,
status-bar statistics and autofit. Detail and the why: [feel.md](feel.md).

### Background (2026-11-18): the gates, and how the performance line was closed

**November gate assessment (historical).** The
large-workbook gate is met (100M cells with 16.7 MiB live, threaded recalc, structural edits as
maps), and so are pass-through (#3), charts (#4), all-script text (#5, with a coverage caveat),
calculation correctness (#6), PivotTables (#8) and keyboard access (#9). Round 16 closed the
remaining owner-free work — `.xls` pictures and `CF12` rules, PivotTable calculated items verified
in Excel 16, the Analysis ToolPak at 19/19, keyboard object menus, the status-bar accessibility
entry and shaped wrapped/shape text — and made the owner's Excel day cheap: `cargo xtask oracle`
verifies every fixture in Excel 16 and `cargo xtask corpus <dir>` runs a real corpus in one
command, with `docs/excel-checks.md` as the checklist. Round 17 added `.xls` charts, verified in
Excel 16 by converting a five-kind workbook and reopening it with the same kinds, titles and
anchors, and `.xls` shapes/text boxes by converting five shapes with the same text, fill, line and
position. Round 18 ran a local real-world corpus: 3,084 workbooks opened with no reader failure,
635 save/reopen with zero mismatches, and Excel 16 found Cella's copies identical (16 `.xlsx`
files; all 37 readable `.xls`). The pinned corpus and release checks were pending then.
The field machines behind #10 belonged upstream. The local stability check
stays the soak (`command_sequence_fuzz`: 200 × 200 and 300 × 200 release runs, 60,000 random commands,
**green as of 11-27** — five calculation defects it found are in `gaps` §6, each with a regression test)
plus the fuzz budgets; what
a specific GPU driver does on a machine we do not have is not verifiable from this codebase. `.xls` OLE objects,
controls and chart sheets were outside the beta gate.

**Round 23 (11-18) closed that performance round.** A 1M × 6
workbook with 2M formulas is **2.90 → 0.884 GB** live (reopened 0.683 GB) and no scenario is slower,
and the same 70 MB file was put in front of **Excel 16.0.20527 and WPS 12.1.0.25222**: opening 3.3 s
against 7.9–8.2 and 10.7, recalculating 0.75 s against 0.31 and 15.3, working set 1,054 MB against
588 and 987, idle 246 MB against ~35 and 288. That last row was the one part buying nothing, so
**OpenGL became the Windows default** (183 MB lighter at the same 1.38–1.41 ms paint and 144 Hz;
DirectX 12 the retry path) — for a week: on 11-26 AMD's OpenGL driver crashed on the owner's 112.8 MB
workbook, so DirectX 12 took the default back, and the renderer became a setting with a crash
fallback ([rendering.md](rendering.md)). Two more changes took the 1M chained recalculation 0.85 → 0.75 s
(a shared scalar fast path, an eight-deep inline chain stack, and a closure pass that probes each
cell once), and the soak found one reference bug: Remove Duplicates' row compaction moved a formula
without re-basing its shape, so it read from its old row in memory and from its new one after a
save. Fixed with a regression test.

## Historical beta waves

The December 1 hold ended with the [feel round](feel.md). The table preserves the earlier estimates and dependencies, not current instructions.

| Order | Work | Gap | Hours | Depends / notes |
|---|---|---|---|---|
| **0** | **Close the base**: page-file rewrite (deferred); save streaming (S4c) is post-beta | M19 follow-up | **0** | **Closed 10-29**: S1–S4b landed, M20 is complete and the save peak is measured (100M 28.4 s / 1.81 GiB); the page-file rewrite and streaming save stay deferred post-beta. |
| **0b** | ~~Stability soak and the field crash/freeze list~~ | #10 | 0 | **Out of scope (11-14):** the machines belong upstream. The soak that closed four bugs in this round (10-26, and three save-fidelity ones on 11-13) stays the local net at 150 seeds × 120 steps. |
| **1** | **XLSX corpus + Excel acceptance**: run a real-world corpus; Excel opens our output without repair | #1 | 0–1 | **Met 11-03 on a local real-world corpus**: 3,084 workbooks opened, 0 reader failures on valid files, 635 saves with 0 mismatches, Excel 16-identical copies (16 `.xlsx` compared formula by formula; all 37 readable `.xls` converted and matched). What remains is pinning a corpus for CI (`cargo xtask corpus <dir> --keep` is the run; no URL in the repo, no checkout here). `docs/excel-checks.md` keeps the #7/#8/#10 checks. |
| **1b** | Calculation correctness: 15-digit equality, stale spills, 3-D/name edge cases, iterative calculation | #6 | 0 | **met 10-30**: the five reports are closed, iterative calculation is in, and a 595-example / 275-function documented oracle suite runs through the real calc path. Re-running it against an Excel-computed corpus is counted under #1 |
| **2** | Charts: options round-trip, axes, labels, error bars, per-point formatting, resize | #4 | 0 | **Closed 11-02.** A1 landed 10-29 (model, round-trip, render, four commands), A7 10-29 (an edit patches the kept part; unmodelled kinds kept whole; secondary axis modelled, written, drawn), the Format pane and eight-handle resize 10-30, and on 11-02 per-point marker size, click-to-select of any drawn element and a label's own font at the chart, series and point level. Chartex granularity (its label font, per-point options) and a pane per shape/picture remain, and neither is part of this gate. |
| **2b** | All-script text: Arabic/Devanagari/Thai shaping, bidi | #5 | 0–3 | **Met for beta 10-30/11-02/11-03**: `core::text` shapes every run (unicode-bidi levels + rustybuzz, visual-order runs, logical clusters), and the grid, the in-cell editor, PDF, wrapped cells, chart labels and shape/text-box text all draw through it; WinAnsi bytes stay identical. What remains is coverage (CJK + Arabic in one document, per-platform fonts, per-run fallback), a shaped PDF `text_width` and mirrored printing. |
| **2c** | Keyboard: key tips, shortcut audit, context menus | #9 | 0–6 | **met 10-29**: 417 key-tip sequences, keyboard context menus, six shortcuts; **11-03 added `Shift+F10` on a selected chart/picture/shape** (the same menu the mouse opens, arrows/Enter/Esc, focus stays on the object). Leftovers are the Menu key (upstream) and badges for the View tab's two combo boxes. |
| **3** | `.xls` import and password-protected workbooks | #7 | 0–2 | **Met for beta 11-03**: encryption write (Agile and Standard, with a verified integrity field and an OS CSPRNG), `.xls` styles, comments, validation, conditional formats (including CF12 colour scales, data bars and icon sets), hyperlinks, frozen panes, pictures, embedded charts, shapes and text boxes landed 10-29/30/11-02/11-03; charts and shapes are verified in Excel 16 (same kinds, titles, anchors; same text, fill, line, positions). OLE objects, controls and chart sheets are full scope; BIFF5 is refused; RC4 is not an OOXML cipher, so encrypted `.xls` output waits for a `.xls` writer. |
| **3b** | PivotTables: verified in Excel | #8 | 0 | **Met for beta 11-02.** Slicers and timelines landed 10-30 (model, XLSX, six commands, drawn on the sheet, a selection filters the pivot, a timeline range filters through `slicer.setRange`), the timeline's range handles drag (11-02), and **GETPIVOTDATA**, **number grouping**, **label/value filters** and **calculated items** landed 11-02 (`pivot.calculatedItem` writes Excel's own `f="1"`/`<calculatedItems>` encoding, verified in Excel 16, which keeps the definition and recomputes the item 116,320). The real-world corpus is counted under #1; data-model pivots are full scope. |
| **4** | **Beta exit**: stability soak, all gates green, full `cargo xtask ci`, docs, release, corpus re-run | all | 8–12 | After 0–3b. |
| **Post-beta** | M21 Parquet read half and linked tables (20–30 h) · M17 zone maps (8–12 h) · localization, twelve languages (100–165 h) · Get & Transform/data model (60–100 h) · full chart depth, collaboration, mobile, AI · M22 only if a measured trigger fires | M17/M21/M22 | — | Not beta blockers. Keep the 100M/paging base stable; no native format before a trigger. |

The original waves depended on corpus access and hardware for reproducing field reports.

## Alpha gate

The core workflows a typical Excel user runs every day, checked end to end on the main platform
(macOS desktop), including saving and reopening the work. Any "no", or a "partial" that blocks the
workflow, would make Cella pre-alpha.

| Core workflow | Works end to end? | Evidence | Hours to pass |
|---|---|---|---|
| Build a model: enter data and formulas, recalc, save XLSX, reopen | yes | 505 working functions, dynamic arrays, LET/LAMBDA, names, tables; XLSX round-trip tests (`crates/xlsx/src/tests/roundtrip.rs`). Edge-case bugs (#57 15-digit equality, stale spills #133/#139) give wrong results in specific cases, not in the workflow | 0 (fixes are beta work, gap #6) |
| Open a colleague's XLSX, edit, save, hand it back | yes for the workflow | Typical workbooks open and save with cells, styles, CF, validation, tables, names and pivots; large files now open (100M cells at 16.7 MiB live with cold paging); unmodelled parts are kept on the pass-through path (gap #3), and Excel 16 opens, refreshes and re-reads every oracle fixture without a repair prompt — the real-world corpus is the one unproven part (gap #1). These are beta gates, not alpha blockers | 0 for alpha (gaps #1–#3 are beta gates) |
| Format and present: number formats, styles, conditional formatting, print or PDF | yes | Full number-format language, 47 cell styles, all CF kinds, Page Break Preview, PDF export and printing. PDF carries every script through the shaping engine, with a font-coverage caveat (gap #5) | 0 |
| Analyze: sort, filter, tables, PivotTable | yes | Multi-level sort, AutoFilter, tables with totals, PivotTables with field list, layouts, grouping, refresh and XLSX round-trip. Calculated fields, slicers, timelines, label/value filters and calculated items are in (gap #8); the data model is full scope | 0 |
| Chart the data | partial, not blocking | Column, bar, line, pie, area, scatter, combo, histogram, box, waterfall, funnel, treemap, sunburst and stock charts are created, edited and survive save and reopen; trendlines, axis scaling, data labels, error bars and per-point formatting are drawn, and the Format pane drives them — gate #4 is met, with chartex granularity outside it | 0 for alpha |
| Import and export CSV | yes | Encoding and delimiter detection on read, CSV/TSV write; exports raw rather than displayed values (gap #19) | 0 |

**Passes:** every core workflow works end to end on macOS with save and reopen; the two partial
rows lose fidelity only on less common content (unmodelled XLSX parts, advanced chart options),
which are beta gates, not alpha blockers. Large files now open with cold paging. Ready for real
work ~55% is inside the 40–75% alpha band.

## Beta gates

These criteria and estimates record the historical beta assessment. For current checks see the [execution queue](#execution-queue).

Beta means: ~75% ready for real work, opens and saves XLSX reliably, remaining gaps are known bugs
and edge features. Each gate links its gap.

| Gate | Gap | Status (2026-11-03) | Hours left |
|---|---|---|---|
| XLSX proven on a real-world corpus; Excel opens our output without repair | #1 | **Excel half met 11-02** (the owner activated Excel 16): `cargo xtask oracle` opens every fixture in **Excel**, refreshes every PivotTable, recalculates, saves and re-reads the copy, comparing every cell/format/merge/table/CF/DV/chart count and name — all five fixtures pass in Excel and WPS with no repair and no loss (only Excel's localized PivotTable chrome differs). The package validator still refuses any undeclared namespace prefix. The [pinned corpus](corpus.md) followed on December 1. | Historical |
| Unmodelled XLSX parts preserved on save | #3 | **met 10-29** (slicers, timelines, table query tables, unknown `extLst`, strict package validator); data model and chart `extLst` remain, Excel check folded into #1 | 0 for the gate (the data model and chart `extLst` are post-beta; the Excel check is #1's) |
| 100 MB workbooks open; 1M rows usable; multi-threaded recalc; 100k-edit recalc < 100 ms | #2 | **met 10-28** (M19/M20); the base is closed (save peak measured at 100M cells); the page-file rewrite and streaming save are post-beta | 0 for the gate |
| Charts: kinds and options survive round trip; axes, trendlines, error bars | #4 | **met 11-02**: axis scaling, data labels (including a label's own size, weight and colour at the chart, series and point level), error bars and per-point formatting modelled, round-tripped, drawn and command-driven; an edit patches the kept chart part so unmodelled XML (manual layout, callouts, `dTable`, date-axis units, `extLst`) survives; unmodelled kinds are kept whole; secondary axis modelled, written and drawn, with combo series read back in `c:order`; clicking a bar, slice, marker, legend entry or axis label selects it in the Format pane. What is left is chartex granularity (its label font and per-point options stay with the kept part) and a pane per shape/picture, neither of which the gate asks for | 0 |
| Text in every script renders and exports | #5 | **met 10-30, with a font-coverage caveat**: `cella_core::text` shapes every run (bidi levels, Arabic joining, Devanagari reordering, Thai marks) and **both paths use it** — the grid draws visual-order runs with a visual caret and shaped AutoFit, PDF places glyphs with cluster-exact `ToUnicode` so `pdftotext` returns logical order — while WinAnsi text stays byte-identical. What remains is coverage, not shaping: CJK and Arabic in one document, per-platform font distribution, per-run fallback, a shaped PDF `text_width` and mirrored printing (wrapped cells and chart labels landed 11-02; shape and text-box text 11-03) | 0–3 |
| Calculation correctness bugs closed; iterative calculation | #6 | **met 10-30, with the oracle caveat**: the five correctness reports are closed, iterative calculation landed, and `crates/calc/tests/formula_oracle.rs` pins 595 documented examples over 275 functions through the real calc path — **documentation-derived, not Excel-computed**, so an Excel corpus run stays part of #1 | 0 (the Excel corpus run is counted under #1) |
| `.xls` import, password-protected workbooks | #7 | **partial 11-03**: **Agile and Standard** encryption are both written (Agile with OS-CSPRNG keys and a verified integrity HMAC; Standard as the [MS-OFFCRYPTO] 2.3.2 binary header + AES-128-ECB with no integrity field, which is why damage shows up downstream), the scheme is the caller's choice and is remembered per document; `.xls` reads styles, comments, validation, conditional formats (including **CF12** colour scales, data bars and icon sets, settled against Excel 16-authored files), hyperlinks, frozen panes, **pictures** and **embedded charts** (group kind and variants, series `BRAI` ranges, cached names, title, legend and the `msosptChart` anchor; **verified in Excel 16** — five kinds convert and reopen with the same kinds, titles and anchors). Shapes, OLE objects and chart sheets remain. RC4 is not an OOXML cipher (Excel refuses a hand-made RC4 `.xlsx`; [MS-OFFCRYPTO] 2.3.4.5 requires AES), so encrypted `.xls` output needs a `.xls` writer and is not scheduled | 1–3 |
| PivotTables: slicers, calculated items, verified in Excel | #8 | **met for beta 11-02 (calculated items are the last feature; the real-world corpus is #1's)**: **partial 10-30; timeline drag, GETPIVOTDATA, grouping, filters and calculated items 11-02; the Excel check now runs**: slicers and timelines are modelled, written from the model, placed on the sheet, **drawn and driven by real input** (tiles through `slicer.toggle`, filter button, drag/nudge through `slicer.move` with sub-cell `dx`/`dy`, Delete, context menu, style submenu), a selection filters the pivot through its own refresh path, and a timeline's range handles drag (both ends, or the band, one undo step). A filter records its area now (a page filter on a field that is also on an axis keeps its row; `PivotFilterArea`). **`GETPIVOTDATA` reads a report cell by its field items** — case-insensitive, numbers by value or shown text, `Grand Total` on either axis, no pairs = the grand total — in every layout, with Σ Values in Rows, subtotals and page filters; it depends on the report's written area, so a refresh recalculates it. **Number grouping landed 11-02**: a number field groups into half-open buckets (whole steps read `0-9`, `<start`/`>end` capture what falls outside) set by `pivot.group` start/end/interval, and the cache writes `rangePr startNum`/`endNum`/`groupInterval` with `groupBy="range"`. **Label and value filters landed 11-02**: the field's items are kept or hidden by a caption rule or by an aggregate of a chosen value field, evaluated when set and stored as the field's hidden items. **Calculated items landed 11-02** (`pivot.calculatedItem`: an item of a row or column field computed from that field's own items, sorted last and out of the grand totals, written in Excel's own encoding — the caption as the field's last shared item with `f="1"`, `<item f="1" x>` and `<calculatedItems>` on the cache definition). **Verified in Excel 16 (11-02)**: the grouped-number pivot with a value filter, a slicer and `Region[East]+Region[West]` opens, refreshes and re-saves with every cell agreeing (localized chrome excepted), Excel keeping the calculated item and recomputing 116,320. Missing: data-model (OLAP) pivots, the "Generate GetPivotData" click option and the real-world corpus (#1) | 0 (the corpus is #1's; data-model pivots are full scope) |
| Keyboard: key tips, shortcut audit, context menus | #9 | **met 10-29** (417 sequences, keyboard context menus, six shortcuts; **11-03: `Shift+F10` opens a selected chart/picture/shape menu**; the Menu key itself is blocked upstream, and the View tab's two combo boxes have no badges) | 0–6 |
| Field crashes and freezes closed; autosave/recovery soak | #10 | **partial 10-27/11-02**: the command-sequence soak is green at 500 seeds (release, 10-27) and 100 × 200 steps after the chart/timeline work (debug, 68.3 s, 0 failures, 0 slow); the Windows GPU (#120, #76) and macOS (#117, #166) field reports still need the machines they were reported on | 8–12 |
| **Historical assessment** | | The original beta assessment excluded upstream field machines (#10). The December 2 release included corpus testing. | — |

The [oracle](oracle.md) is not a substitute for the corpus.

## Milestones

| # | Milestone | Status |
|---|---|---|
| M0 | Foundation: core, number formats, formula language, functions, model, calc, XLSX/CSV, engine | done |
| M1 | Excel look: chrome, ribbon, formula bar, grid, tabs, status bar, control channel | done (polish continues) |
| M2 | Formatting completeness | done |
| M3 | Editing power (AutoComplete, spelling, drag-move/copy) | done |
| M4 | Data (advanced filter, consolidate, what-if) | most; Solver refinements and Forecast Sheet options remain; the Analysis ToolPak is 19/19 (11-02); Power Query is M16 |
| M5 | Formulas tab (trace arrows, watch window, evaluate, error checking) | done |
| M6 | Conditional formatting manager parity | done |
| M7 | Charts parity | **gate #4 met 11-02**: axes, data labels with per-level fonts, error bars, per-point formatting, secondary axis, trendlines and round-trip; chartex granularity and a per-shape Format pane remain |
| M8 | Insert & Review | partial; ink, icons, comments pane, alternative text and the accessibility checker in |
| M9 | Page layout & print | most; Page Layout view, PDF export and printing are in; pictures in headers/footers and Different First Page / Odd & Even pages remain |
| M10 | PivotTables, Solver, Analysis ToolPak | PivotTables (slicers, timelines, grouping, filters, calculated items), Solver and the Analysis ToolPak (19/19) are in; Solver reports/options and data-model pivots remain |
| M11 | Automation (record actions, scripts) | done |
| M12 | Performance, accessibility, i18n | performance gate met (10-28) and hardened 11-13/14: per-frame work removed (used range, CF statistics, chart/sparkline layouts), name recalc, the commit-path store diff, the formula tree in a save, then MODE/lookup/criteria and the grid's per-cell tax; the screen-reader grid, high contrast and the status-bar accessibility entry landed 11-02/03; i18n remains; **11-17** added the live-heap accounting (`Session::memory_report`, `examples/memory.rs`), the per-sheet precedent index (478.2 → 142.6 MB), the parallel worksheet build (save 3.7 → 2.45 s) and then **shape sharing** (trees 768 → 12 MB, the per-cell tree deleted, total 2.90 → 1.14 GB, autofill 0 parses, a structural edit rewritten once per shape, a per-sheet node table, and a paged undo), with the graph's nodes/areas packed (172 → 138.4, 201.3 → 125.0 MB) and a gated compressed history step (100k depth 4 → 15) — no scenario slower, and the ranked remainder is in [performance.md](performance.zh-CN.md) |
| M13 | Release & polish | releases shipping (v0.2.0–v0.4.0, signed) |
| M14 | **Beta gates** (table above) | **in progress**: every gate met or out of scope — #1 is met in substance and only its pinned CI corpus is missing, #7 is met for beta, and #10 (the field machines) is out of scope since 11-14. The release followed on December 2. |
| M15 | Localization infrastructure | **rescoped 11-14 to English + Simplified Chinese**: the 18 catalogs that had accumulated are removed, the enum is `En | Zh`, an old `ui.json` falls back to English, and two CI guards keep the Chinese catalog honest. Formula syntax and number formats stay en-US, as in Excel's own Chinese build |
| M16 | Get & Transform, data model | not started |
| M17 | Block statistics (zone maps) for skips and whole-column bounds | planned |
| M18 | Vectorized aggregation kernels | landed (10-24/27): whole-column folds and recalc kernels; remaining work in gaps |
| M19 | Cold paging: bands leave memory when unused | **landed (10-28/29)**: compressed pages, byte-budget cache, uncached save scan, spill beside the document, per-sheet save; page-file rewrite deferred |
| M20 | Append-style structural edits (segments, no whole-sheet shifts) | **complete (10-29)**: logical→physical maps, 3.7 ms row / 9.8 ms column on 1M×20, chunked line metadata, cached UI geometry, page-aware `compact` with `document.compact`/save caller, mapped value writes (35/33 ms per 1M), packed column walk and `diff_logical`; only M19's page-file rewrite/byte budget remain |
| M21 | Parquet / Arrow interchange and linked tables | export half done (10-24); reading/linked tables are post-beta (not a beta gate) |
| M22 | A native working format | deferred with four measured triggers (10-26) |

## Large workbooks: what big-data engineering offers a spreadsheet

Baseline, measured 2026-10-25 on the deployable build, on the machine the work is done on (8
threads, loaded): a **118 MB report of 31,709,565 cells** opens in **1.9 s** without the interface,
holds **191 MiB** of model (**6.0 bytes a cell**) and **549 MB** of working set, and **saves in
10.8 s**; a full recalculation of it takes 3.7 s. (`open` was 4.1 s on 10-24.) A **1.28 GB** workbook of 220,715 cells opens in
3.8 s. (On 10-24 the same report opened in 4.1 s and the 1.28 GB one in 5.2 s; the read path, the
row fitting and the recalculation are what moved.) An empty window is 293 MB of that working set —
GPU driver and interface, not data.

The instruments live beside the fork in `_gridcraft-bench/`: `cell_digest` (every cell's value,
formula and style as one hash — the correctness net for any storage change), `save_probe`,
`session_breakdown`, `memprobe`, `deploy_check.py`, `bench.ps1`.

### Already migrated — do not re-buy it

| Big-data idea | Where it already is |
|---|---|
| Parquet row groups (a block of rows, columnar inside) | `Band`: 64 rows behind an `Arc`, one page |
| Dictionary encoding (values once, small indexes per cell) | per band number and text tables; a cell's payload is a `u16` index |
| Run-length encoding | `Runs` for kinds (0.74 B a cell) and styles (0.14 B a cell) |
| Immutable snapshots and a manifest (Iceberg/Delta) | copy-on-write bands; undo is a few `Arc` pointers |
| Batch-parallel scan | a worksheet decoded window by window on eight threads; bands packed in the workers (`BandBatch`) |
| Compression level as a speed/size dial | zip level 3: a 599 MB worksheet packs in 1.25 s into 74 MB (level 6: 4.29 s, 65 MB) |

### Landed on the way to M17 (10-24)

Two things the numbers asked for before the phase itself, both measured on a
million-row sheet (`_gridcraft-bench/formula_bench`):

| Formula over 1,000,000 cells | before | after |
|---|---|---|
| `SUM(A:A)` | 154 ms | 52 ms |
| `COUNT(A:A)` | 286 ms | 50 ms |
| `AVERAGE(A:A)` | 414 ms | 53 ms |

Of the 52 ms, 6 is the recalculation pass itself (`=1` costs that). The fold now
reads the stored pages directly (`CellStore::visit_packed`,
`Host::visit_aggregate`) instead of building a `Cell` an iteration. The rest is
memory: a row is four heap allocations apart from its neighbours, so the walk is
pointer chasing at DRAM speed — which is what the layout item below is for.

`XLOOKUP` now reads a blank as a zero for an exact search, which took the 1.28 GB
report from 2,463 cells disagreeing with its cached values to 159 (see the
`2026-10-24` revision).

### Landed on the open path (10-25)

Three findings, each from measuring rather than guessing:

| Change | Effect on that report |
|---|---|
| A cell's own `r=` is parsed by a tight loop instead of the general address parser (one per cell) | read 2.2 → 1.9 s |
| `fit_imported_rows` skips a workbook whose styles can never grow a row (no wrap, no larger font) | open 3.0 → 1.9 s |
| The rows region scanned instead of walked event by event (590 MiB/s against 226) | open 1.9 → 1.7 s |
| — | open, all told: **4.1 → 1.7 s**; the 1.28 GB report 5.2 → 3.8 s |

The row fitting was the surprise: it walked every cell of every sheet and called `auto_row_height`
per row on every open, and for a file whose styles cannot make a row taller it could not change
anything.

The decode's XML walk was the next one: a generic event per tag runs at 226 MiB/s a thread, and a
worksheet has one tag per cell. `crates/xlsx/src/rows.rs` now scans the rows region itself —
`memchr` for `<`, a name and attribute loop, text straight into the buffers — at **590 MiB/s**
(measured by `examples/scan_probe.rs` on a 255 MiB sheet, same shape as the report's). The general
walker is kept as `parse_general` and a differential test holds the two against each other on
attribute order, quoting, entities, inline strings, comments, CDATA, prefixed names, a row that never
closes, and the forty-row mixed fixture. Open **1.9 → 1.7 s** for the 118 MB report; the scanner is
2.6× faster but the per-cell work now dominates, which is where the next second is.

`examples/cell_probe.rs` splits that per-cell work on a 255 MiB sheet of the report's shape,
single-threaded, 6M cells:

| step | time | per cell |
|---|---|---|
| scan only | 0.43 s | — |
| + what `decode_cell` does (attribute, number, `Cell`) | 0.59 s | 28 ns |
| + the band packing `pack_row` does | 0.99 s | **68 ns** |

Two guesses died on the measurement, and are recorded so nobody repeats them: a one-entry memo on a
band's number, style and text dictionaries (values repeat across *rows*, not within one, so the memo
almost never hits — the report opened 1.69 → 1.79 s) and skipping the post-row `Runs` compaction
(no measurable difference). What is left is allocation: a row with six cells builds eight small
`Vec`s, so six million cells means seven million allocations. That is the band-stripe layout above,
not a patch.

**First increment (10-25)**: `put_row` builds the row in one pass instead of collecting a
`Vec<(u32, u8, Payload, u16)>` first and walking it — one allocation and one copy per cell less.
Packing 68 → 59 ns a cell in `cell_probe` (0.400 → 0.345 s over 6M cells), the report opens in
1.55 s instead of 1.69, and its cells still digest to `f5b186062e525ec8`. The rest of the 59 ns is
the row's own buffers, which is the stripe layout.

### M17 — Block statistics (zone maps) · 8–12 h

**Scope.** Every band records, per column it touches, `(min, max, last row with a value, count)`.
Two uses: skip bands whose range cannot match a predicate (`COUNTIF`, `SUMIFS`, filters) when a
sheet is sparse in rows or columns, and keep `used_range` in O(bands).

Measured first, and the plan changed: a dense million-row sheet has no band that can be skipped,
and a whole-column reference is *already* clipped to the used range (`Evaluator::trim`), so the
"≥5× on SUMIF" claim in the first draft of this phase was wrong. What zone maps still buy is the
sparse case — the 31.7M-cell report holds 62 cells a row over 16,384 columns — and skipping
predicates on columns that are empty or constant over a band.

**Acceptance.**
- `=SUMIF(A:A,">0",B:B)` on a sheet where most bands cannot match: ≥3× faster than the same
  formula on the build before it, with the dense-sheet case no slower.
- Whole-column semantics match the values Excel cached: the 2,463 differing cells documented for
  the 1.28 GB file go to 0 (`_gridcraft-bench/recalc_check`).
- Memory: ≤ 2 MiB added to the 31.7M-cell model; open time within 5%.
- Digest of that report unchanged.

**Risk.** Computing statistics on read costs time; measure it and, if it does, compute them lazily
for numeric columns only. Rollback is a one-line switch in the band builder.

### M18 — Vectorized aggregation kernels · 30–45 h

**Landed (10-24).** Two changes and one finding.

- `MAX` and `MIN` fold a reference the way `SUM` already did: 105 → 47 ms over a million cells.
- A block of the sheet that this pass can no longer change is built once and shared
  (`Host::range_array`) — no formula in it still to be worked out, no spill over it. Two cuts of
  this guard were wrong and the measurement said so both times: refusing to cache anything on a
  sheet where a `FILTER` had spilled disabled it on every sheet of that report, and treating a
  formula the pass isn't evaluating as "not settled" kept every lookup table unshared.
- A text-key column the pass reads more than once is indexed (case-folded, first and last position)
  so an exact `MATCH` is a lookup instead of a scan of two thousand keys: 0.6 s of that report's
  recalculation.

Together: full recalculation of the 1.28 GB report **8.5 → 3.7 s**.

**Measured, worth keeping.** Only 23,400 of the report's 79,552 formulas are evaluated per pass, and
the function calls inside them total ~1.1 s (`IFERROR(INDEX(…MATCH…MATCH))`; a `MATCH` over 2,000
text keys is 24 µs, a linear scan, which is what an unsorted exact match costs). The rest of the pass
is evaluator plumbing, and a full recalculation runs four to five passes — each re-evaluating the
same formulas because `results` and `pending` start empty every pass. Making later passes incremental
is the next real win here, and it is a change to `Calc::calculate`'s loop, not to a kernel.

**Measured (10-26).** The case behind the <100 ms gate: cells of `=$A$1*2`, then an edit of A1.
The cost is linear and about a microsecond a formula, so the gate sits at ~50,000 dependents today:

| dependents | full recalc | edit A1 | a formula |
|---|---|---|---|
| 10,000 | 19 ms | 11 ms | 1.1 µs |
| 25,000 | 59 ms | 37 ms | 1.5 µs |
| 50,000 | 124 ms | **97 ms** | 1.9 µs |
| 100,000 | 281 ms | **222 ms** | 2.2 µs |

`cells_changed` already recalculates only the dependents, so the cost is the pass itself (graph
lookup, evaluation, storing the value), not the dependency walk. Whole-column references are not part
of it: `SUM(A:A)` folds a million cells in 21.5 ms, and a ten-row used range in 0.0 ms.

**Landed (10-27): the gate is met, single-threaded.** Same harness (`_gridcraft-bench/formula_bench`,
release), same machine, before and after this round:

At **100,000 dependents**: full recalc **134–147 ms** (was 281–289) and an edit of A1 **65–75 ms**
(was 245), **0.65–0.75 µs a formula** (was 2.5); the 50,000-dependents edit is ~33–49 ms.

- The pass reads each formula's parsed expression and legacy array range from the dependency graph
  (`Node::expr`, `Node::legacy`), where `rebuild`/`cells_changed` already put them, instead of
  rebuilding every cell for `expr_arc()`: the pass's `exprs` map is built in ~5.5 ms (was ~25).
  `results` is one `Slot` per formula whose empty value *is* the in-progress state — done and being
  evaluated are a single lookup, and an `in_flight` counter lets a top-level pass skip the cycle
  lookup entirely; the `pending` set is gone because the expression map says what is left.
- Write-back sorts the results row-major and calls `CellStore::set_values`, which rewrites the packed
  value slot in place and leaves the formula and style alone; a kind run moves only when the kind
  changes (number → number does not). A band copied for undo shares each row's `Arc<RowExtras>`
  (formulas and arrays) with the current workbook, which took the band-copy part of the write-back
  from ~17 ms to ~0. Of the 66 ms, 37.6 is evaluation, 13.7 write-back, 5.4 the expression map, 4.5
  the dependency closure, 2.2 undo accounting.
- Undo accounting charges a formula's AST from `Formula::expr_bytes`, counted once when the formula
  is parsed, instead of walking every formula of every band an edit touched: 22 → 2 ms.
- `check_arrays` diffs first and looks for legacy array anchors only at or above the lowest edited
  row: a row-1 edit on a 100k-formula sheet scans one formula instead of 100,000 (6.2 → 0.2 ms).
- The evaluator reads a single-cell reference straight from the host (no one-area `Vec`) and folds a
  one-operator binary without allocating the left-chain work list.

A full recalculation of the same sheet fell from 281–289 to 134–147 ms for the same reasons.

**Landed (10-27, second round): independent formulas on the machine's threads.** An edit of A1 with
100,000 `=$A$1*2` cells is now **20–25 ms** end to end (was 65–75 after the single-threaded round)
and a full recalculation of that sheet **89–114 ms** (was 134–147).

- `Calc::run` first evaluates **leaves** — formulas whose precedent blocks contain no formula the
  pass is also recalculating — in up to eight shards, each with its own expression and result maps;
  the shards return their values in row order, which is the write order. Writing a wave makes its
  dependents leaves, so the pass repeats (up to 16 waves): a layered sheet parallelises level by
  level. A formula with a whole-column precedent, a dynamic/volatile formula, an array or legacy
  formula in the dirty set, or iterative calculation sends the whole pass to the sequential path; a
  spill or cycle seen despite that rolls the parallel results back and disables the parallel path
  until a formula changes.
- `CellStore::set_values` writes a large batch (above 16k values, up to 4M) by cloning the touched
  bands in workers and replacing them only when every worker finishes. On 1M formulas this took the
  write-back from ~113 ms to ~55 ms.
- The dependency closure reserves room for the first seed's dependents (a column of 1M formulas),
  and write values are no longer re-sorted: the shards already produce row order.
- `Graph` remembers which formulas may return arrays (`Node::may_spill`, computed once when the
  formula is parsed) and which are legacy array anchors; the safety check is a set intersection, not
  an AST walk per formula.

Measured in `_gridcraft-bench/calcbench` (release, edit A1; `=$A$1`, `=$A$1*2`, `SUM($A$1:$B$1)`
and `IF($A$1>0,1,2)`):

| dependents | edit before | edit now |
|---|---|---|
| 100,000 | 31–36 ms | **17–23 ms** |
| 200,000 | 86–150 ms | **35–42 ms** |
| 500,000 | 244–404 ms | **100–132 ms** |
| 1,000,000 | 517–843 ms | **208–277 ms** |

A full recalculation of the 1M sheet fell from 1.1–1.8 s to 0.85–1.29 s; its graph rebuild dominates.
The parallel path is not used on the 1.28 GB report (its `FILTER` is an array formula), and the
report checks are unchanged: `cell_digest real_117m.xlsx` is still `f5b186062e525ec8` over
31,709,565 cells, and `recalc_check big_1281m.xlsx` still reports the same 159 cells whose cache
Excel left stale (79,552 formulas; 0 cells only after recalc), with a warm open of 2.5 s and a full
recalculation of 3.6 s.

Remaining: dependent formulas that are not leaves (a chain, or a wave below the 16k threshold after
the last wave) are still evaluated sequentially; a chain cannot be parallelised, and a wide array
formula keeps its whole pass sequential by design.

#### Bulk changes and whole-sheet data commands (10-28)

`Calc::cells_changed` used to look for blocked arrays in the 64×64 block above and to the left of
**every** changed cell. A 10M-cell Remove Duplicates therefore made ~40 billion block visits after
the command itself had finished; that, not the command, was the 91 s. It now scans the union of the
changed blocks once (or keeps the per-cell scan for a few scattered edits), which took the
recalculation phase from ~80 s to **1.4 s**. The same edit, measured on the 1M×10
`max_1048576.xlsx` through `cella-cli` (peak working set in brackets):

| operation, 1M×10 | before | after |
|---|---|---|
| Remove Duplicates, A:J | 91 s (1.28 GB) | **12 s** (1.29 GB) — 1M×3: 15.4 → **5.3 s** |
| Sort, B descending | 3.2 s now (recalc 0.02 s) | |
| Fill Down, column A, 1M rows | 1.45 s (588 MB) | |
| Remove Duplicates / Sort on 1M×20 | — | **refused in 1.3 s** (12M-cell cap) |

`data.sort`, `data.removeDuplicates` and `range.setValues` share a **12M-cell cap** (a 1M×10 sheet
is 10.49M and fits; 1M×20 is 20.97M and is refused with the count and the limit). Fill keeps its
own 5M cap. `CellStore::style` reads a cell's packed style without rebuilding its value and formula,
and Remove Duplicates parses each style's number format once instead of once a cell. Whole-sheet
clear/copy/paste still clone the stored cells; they scale with the data rather than the file, and
are the remaining bulk path to measure.

**Scope.** A range read as column stripes (`&[f64]` plus a validity bitmap, taken straight from a
band's payload stripe) and typed loops for `SUM`, `SUMPRODUCT`, `COUNTIF`, `SUMIFS`, `AVERAGE`,
`MIN`, `MAX`. The scalar evaluator stays the fallback for everything else; nothing changes about
what a formula means.

**Acceptance.**
- `=SUM(A:A)` over 1M numeric cells: ≥10× the scalar path.
- Differential test: 1,000 random ranges, identical results (bit for bit) against the scalar path.
- A 1M-row sheet with 100k formulas: full recalc ≤ 2 s (today: minutes at the per-cell rate).

**Depends on** M17 for the stripes being worth walking.

### The save path, measured (10-25)

Saving the 118 MB report takes **~4.2 s** without the interface (a 1.7 s open, then a save), and it
is two sequential CPU loops and nothing else:

| phase | time | what would move it |
|---|---|---|
| XML generation (`sheet4` 1.53 s, `sheet3` 0.50, `sheet2` 0.22) | **2.25 s** | rows are independent — but `write_cell` mutates `Out` in four places, so the generation cannot run on several threads until each is either filled in a pass of its own (in the same order) or turned into a per-chunk result: `out.sst.index(t)` (line 892), `out.cell_pictures.index(picture)` (813), `out.dynamic_arrays = true` (841) and `out.needs_calc` (879). The first two need a `slot()` read path and a prefill pass over the merged row/cell order; the last two return from the chunk and are OR-ed. Tried, and it lost — see below. |
| deflate (`sheet4` 1.15 s, `sheet3` 0.41, `sheet2` 0.19) | **1.76 s** | **Done, partly**: `ZipOut` writes the container itself and compresses the parts on the machine's threads. 1.76 → 1.18 s — the parts that are not the big sheet (0.6 s together) compress in parallel; `sheet4` is 85% of the bytes and is *one* deflate stream, so it stays serial. Splitting a stream is not possible inside one zip entry, which is where the rest of this second is. |
| everything else (workbook, styles, theme, the zip directory) | ~0.2 s | — |

**Tried: a two-mode walk.** `write_cell` was made read-only (`sst.slot`, `cell_pictures.slot`, two
`&mut bool` flags), the tables were filled by the *same* walk in a "tables only" mode (so the two
passes cannot disagree about which string belongs to which cell), and the rows were then generated
in eight chunks: the big sheet's XML fell from **1.53 s to 0.48 s**, the file came out **byte
identical** (`cmp` against the previous build's own output), and every xlsx test passed.

It was **slower**: 2.5 s against 1.53 s for that sheet, and the whole save did not move. The reason
is in the numbers: the serial walk is 1.3–2 s of the 2.25 s (31.7M cells at ~40 ns each, before any
formatting), so paying it twice to parallelise the cheaper half loses. Parallelising the walk itself
means each worker needs its own shared-string table, whose ids then differ from the serial build's —
an id remap over 628 MB of XML would take back most of the 0.7 s that is left. Reverted; the
measurement is the result.

Both blockers are structural, not micro-optimisation, and each is a round of its own. The same
breakdown re-run after any change here is what to hold it against (a byte-for-byte `cmp` against
the file the previous build wrote is the cleanest acceptance test there is, and the report's cells
must still digest to `f5b186062e525ec8`).

### M19 — Cold paging · 60–90 h

The layout a page is made of was measured on the way to M17: a 64-row band is a vector of `Row`s,
and each `Row` owns four separately allocated vectors. Reading a million single-cell rows therefore
chases four million pointers at ~46 ns a cell, against ~2 ns for the arithmetic. A band that kept
its kinds, payloads and bitmaps in one stripe each would make the same walk sequential, cut the
model by ~90 MiB (the per-row headers are 58 MiB of 191), and make paging a single copy instead of
a thousand. It touches every read and write path, so it is a phase of its own, before or with M19.

**Landed (10-26): the stripes.** `crates/model/src/store.rs` builds a band the way it was
blueprinted: `Band` holds `bits`, `kinds`, `payloads` and `styles` as four band-wide vectors with a
slice per row, and `BandRow` is that slice — `key`, `first`, `bits_at`/`words`,
`cells_at`/`cells`, `kinds_at`/`kind_runs`, `styles_at`/`style_runs` — 48 bytes where the four
`Vec`s cost 108. `kind_at`, `style_at`, `payload_at`, `col_at`, `index_of`, `rank_before` and
`column_span` take `&Band` and read the stripes; `put_row` appends to them; `put` and `take` insert
and remove inside them and move every other row's offsets by what the change added; `finish` gives
the slack back once a band is complete instead of once a row. The kinds and styles stay
run-length encoded, as `(at, len)` slices of the same stripe, and the walks carry a `RunCursor` so a
row's kinds cost one pass rather than one search a cell. **(Round 52: not every walk did — the one
`iter_range`, `row`, `row_reader`, `iter_scan`, `visit_values` and a cut's `take_rows` share,
`PackCursor`, searched the runs per cell, which is quadratic on a thousand-column row and was most of
a wide block move's 1.2 s cut. It carries a `RunPos` per stripe now; `gaps` §39.)**

Measured on a 1,000,000-cell probe (20,000 rows × 50 columns, 20% text, a style every 7th cell), one
machine, one profile, both stores built from the same tree:

| | per-row `Vec`s | stripes | |
|---|---|---|---|
| `set_row` (packing) | 56.2 ns/cell | **50.6** | −10% |
| `BandBatch::set_row` | — | **49.3** | the reader's path |
| `visit_packed` (a range scan) | 3.94 ns/cell | **2.86** | −27% |
| `iter_range` | 13.3 ns/cell | **11.9** | −11% |
| row headers | 2.40 MB | **0.96 MB** | −1.44 MB a million cells, ≈ −45 MiB on the report |
| packed total | 9.32 B/cell | **7.83** | −16% |
| `set` into an existing row | 422 ns | 429 | +2% — the band-wide shift |
| `remove` one cell | 92 ns | 104 | +13%, the same shift |
| clone (an undo snapshot) | 20.5 µs | 16.5 | −20% |

The packing win is smaller than the 59 → 20–25 ns/cell this section hoped for, and the reason is
worth keeping: of the 4 allocations a row used to make and give back, about 6 ns a cell went to them;
the rest of packing is the column sort `set_row` does, `Cell` construction and the band's number
hash, which a layout does not touch. The memory (−45 MiB on the report) and the range scan (−27%)
are what the stripes buy, and the two write paths pay 2–13 ns for the shift — which is what paging
was going to charge anyway.

Then the report itself (the bench crates beside the fork, `_gridcraft-bench/`; a release build):

| | before | after | |
|---|---|---|---|
| `cell_digest` on `real_117m.xlsx` | `f5b186062e525ec8` | **`f5b186062e525ec8`** | 4 sheets, 31,709,565 cells — unchanged |
| 118 MB report: open | 1.55 s | **1.28** | −18% |
| … its model | 191 MiB | **155** | −36 MiB (154.9 MiB of cells; 162.8 was the breakdown counting two dictionaries twice) |
| … peak working set | — | **293** MiB | |
| 1.28 GB report: open / live | 3.9 s / 238 MiB | **3.77 s / 237** | the packing win is CPU, so mostly flat |

The open time moved more than the estimate expected, because packing is 10% of a loop that runs on
eight threads: 0.27 s of the 1.55 s. Verified with the model's 31 tests (including the differential
`packed_walk_matches_iter_range` and a new `stripes_hold_exactly_the_cells_after_an_edit_soup`,
which keeps a `BTreeMap` as the oracle and checks the stripe bookkeeping after each of 3,000 random
edits), `cella-xlsx`'s 262 and `cella-engine`'s 396.

**Measured (10-26) at 100 million cells.** Ten sheets of 1,048,576 × 10 cells — 104,857,600 cells,
551 MiB of XLSX, built by `make_many.py` beside the fork — in a data-export shape: a unique id and
an amount on every row, four text columns drawing on 255 values.

| | |
|---|---|
| model | **2,404 MiB of cells (24.0 B/cell)**; live 2,411 MiB, peak 2,487 MiB |
| open / reopen | 6.4 s / 6.6 s |
| breakdown | row headers 481 MiB, kind stripe 201, payload stripe 201, style stripe 120, bitmaps 80, text table 640, number table and its slots 679, band structs and extras 4 |
| bands | 163,840 |

The difference from the report is not the layout but whether values repeat inside a band of 64 rows.
The report's numbers repeat (6% distinct a band) and cost 4.9 B/cell; this export's do not, so each
band pays its number table in full (4.3 KiB a band against ~385 distinct numbers) and its text table
too (~7 KiB a band against 255 distinct texts: an `Arc` pointer and an index entry each). The
dictionaries are 1,319 MiB of the 2.4 GB; the four stripes are 602, the row headers 481.

So at the report's density 100M cells extrapolate to ~490 MiB — inside the acceptance — and at the
export's density they are 2.4 GB, four times over it. The acceptance is met for report-shaped
workbooks today and not for unique-key exports, which is what paging is for. Two break-evens are
worth taking before it: a band whose numbers are nearly all distinct should keep them inline
(`NUMBER_WIDE` exists, but its trigger is 65,535 distinct in a band, not cost), and the same for
texts (`TEXT_WIDE`). Neither closes a 4× gap on its own.

**Landed (10-28): a finished band drops its text pointer index.** The text table itself has to stay
(a cell's payload is a `u16` slot into it), but the sorted pointer→slot index only exists to find a
text while cells are being added. `Band::finish` now drops it, like the number hash, and the first
edit of that band rebuilds it from the texts it still holds; it also shrinks the number table (its
capacity was rounded up to a power of two, about 1 KiB of slack a band). A completed band therefore
keeps one `Arc<str>` per distinct text instead of also a 16-byte index entry per text. On the
100M-cell export:

| | before | after |
|---|---|---|
| live after open | 2,411 MiB | **1,911 MiB** |
| cells | 2,404 MiB | **1,905** |
| … texts | 640 MiB | **301** |
| open / reopen | 7.50 s / 7.60 s | **6.63 s / 7.06 s** |

The rest of the breakdown after both shrinks: rows 481, numbers 519 (was 679 before the table was
shrunk to fit), kinds and payloads 201 each, styles 120, bitmaps 80. The text table is still 8 bytes
a distinct text for every band, and the number table is 8 bytes a distinct number; paging is what
takes the remaining 1.9 GB below 600 MB. While fixing the table overflow path, a text past the
`u16` slots now stores its own slot in the row's wide table instead of the last text added
(`TEXT_WIDE` had only been right when the text was the one just inserted). Tests: 42 model,
including a finished band rebuilt on edit and the 65,536th text.

**Landed (10-28): bands page to a compressed spill file under an LRU.** A completed band now has a
second home. `CellStore` keeps `bands` (live, edited) and `pages` (spilled); a page is a
self-describing `GPB1` record with the four stripes, the number table, the text table, the style
table and the formulas/arrays side tables, compressed with zlib at the fast level. `enable_paging`
creates one temporary file per sheet; the reader turns it on before the first row of a sheet in a
package larger than 200 MB (`read_xlsx_file_paged`, `read_xlsx_paged`; the engine's 100M export is
551 MB, while the 55 MB `max_1048576.xlsx` and the 118 MB report never enter this path), and every
`insert_batch` spills the bands it just completed. A read goes through `band_arc`: it decodes the
page once and keeps it in a 4,096-band cache (about 2.6M cells, roughly 50 MiB at this density); the
queue evicts the oldest decoded page, so a full-sheet scan cannot grow the working set back to the
live model. An edit materializes only the band it touches. `used_range`, `formulas` and
`has_owned_cells` answer from bounds/flags in the page metadata, without decoding a page that cannot
contain what they ask for.

| measured through `session_breakdown` (release, counting allocator) | 100M-cell export | 31.7M-cell report |
|---|---|---|
| live after open | **16.7 MiB** | **49.7 MiB** |
| peak | **183.1 MiB** | 232.3 MiB |
| open / reopen | 11.58 s / 11.94 s | 1.47 s / 1.49 s |
| page file | 729.5 MiB compressed (1,727.4 raw), 163,840 pages | none (package ≤ 200 MB) |

The 100M digest is `8964dde87c902c00` both with and without paging, cell for cell; the 31.7M
report's `f5b186062e525ec8` is unchanged. A page that does not parse is treated as missing rather
than trusted; the temporary file is removed with the last store that owns it, and a crash leaves a
file that no reopen reads. The B2 1M×10 sheet stays live (it is 55 MB), so Remove Duplicates is still
12 s; only the package-size threshold crosses into paging.

**Byte budget (10-29).** The decoded-band cache now has a byte budget instead of a page count:
**64 MiB** by default (`CELLA_PAGE_CACHE_MB`, clamped 8–512), shared by every clone and undo
snapshot through the page file. A band is charged its measured heap bytes only by the call that
decodes it; `Weak<Page>` + generation make an eviction subtract once, a dead page's charge is
released when it reaches the front, and a single oversize band is kept and reported rather than
thrashing. `PageCacheStats` exposes budget/bytes/entries/hits/misses/evictions/corrupt/
spill-failures/max-entry. Compaction-primed pages are charged and evictable; `Page::decode` stays
uncached. Model tests are **93** (64 store), engine **422**. No peak-memory benchmark was rerun.

**Uncached save scan (10-29).** `CellStore::iter_scan`/`visit_scan` walk the row and column maps
one band and one packed row at a time, decoding paged bands through `Page::decode` instead of the
cache; the XLSX writer now uses it. A save no longer thrashes the viewport's page cache or leaves
the sheet's tail resident, and a 16,384-column band no longer allocates a band-sized `Vec`. A model
test pins that a full scan decodes each band once and leaves `PageCacheStats` exactly unchanged; an
XLSX test pins byte-identical output and unchanged stats after save. Model tests **97**, xlsx
**266** (2 ignored), engine **422**. No save-peak benchmark was run.

**Spill beside the document (10-29).** A paging read now tries the document's folder first and
the system temp directory second, by creating the file (no writability probe); `CELLA_SPILL`
accepts `temp`/`off`, and a Windows UNC folder is skipped. The name is a sanitized stem and a
nonce; Unix creates it `0600` and unlinks the name immediately (the fd survives, so a crash leaves
nothing), Windows uses `FILE_DELETE_ON_CLOSE` with a retry. A first write failure latches spilling
off while pages already written stay readable; if no file can be created the workbook still opens
live with one info-bar warning. `CELLA_PAGE_MB` pins the size threshold for tests. Model tests
**104**, xlsx **268** (2 ignored), engine **423**. The Unix-only assertions are written but were not
run on this Windows machine; no peak-memory benchmark was run.

**Writer ownership (10-29).** The save no longer copies every part into the zip or keeps the whole
uncompressed set alive while the archive is assembled: `ZipOut::add` takes the `Vec`, each part
moves into its deflate worker and is dropped there, and the zip64 decision is taken up front from
a bound that covers both headers, worst-case deflate and the end record. A full-feature workbook
still saves to the same **37,153 bytes** (`sha256 ae15eeb1…`), pinned by a test; a worker panic now
fails the save instead of writing an empty part. `Out` still retains the sheet XMLs until layout
(and `image_part` reads them back), so the writer still holds every sheet's XML: the per-sheet
release (S4b) is the remaining peak, to be done after a measured save peak. Xlsx **271**, engine
**423** tests.

**Per-sheet save (10-29).** Worksheet XML is handed to a background compression worker as each
sheet is written (`Out::part_precompressed`), so only the worker's current XML and the compressed
parts are alive; `write_zip` assembles mixed raw/pre-deflated parts in the same order, with the
zip64 decision taken from uncompressed sizes. On wasm the packer and the parallel deflate are
compiled out (inline deflate, sequential archive), and an end-to-end Node run produced the same
21,491 bytes as the native build. Output is byte-identical: the 100M package hash
`c7aff2d0…` and the 31.7M hash `11174305…` match the base.

Measured (`session_breakdown`, release, counting allocator):

| file | save | save peak | before |
|---|---:|---:|---:|
| `real_117m.xlsx` (31.7M cells) | **3.48 s** | **1,283.9 MiB** | 3.92 s / 1,655.8 MiB |
| `hundred_m.xlsx` (100M cells) | **28.42 s** | **1,814.3 MiB** | 26.37 s / 6,049.8 MiB |

**Landed (12-01): the page file is rewritten when most of it is history.** A compaction appends the
page it rewrote and drops the pages that emptied, so a sheet that lost most of its rows kept a file
the size of the rows it used to have: a million-row sheet that lost 700,000 rows held **18.5 MiB,
12.9 MiB of it dead, for 5.5 MiB of pages**. `CellStore::rewrite_pages` copies the live pages, still
deflated, into a new file (**18.5 → 5.5 MiB in 26 ms**), and `document.compact`/the save hook calls
it once the dead bytes are at least the live ones; the old file stays for the snapshots that still
read it. `gaps` §2.

**Scope (remaining).** Streaming the archive (S4c) and a zip64 streaming writer are post-beta. Bands outside the working set do
leave memory, decompressed when the viewport, calculation or a command touches them, which is the
phase's core. Bands outside the working set
do leave memory, decompressed when the viewport, calculation or a command touches them, which is
the phase's core.

**Acceptance.**
- Working set after opening a 100M-cell workbook ≤ 600 MB, whatever the file size: **16.7 MiB live,
  183.1 MiB peak**, with 729.5 MiB of compressed pages on disk.
- The 31.7M-cell report: open time within 15% of the baseline (1.47 s against 1.37 s on this run),
  paint and edit within 5%.
- Digest unchanged after a cold-then-warm round trip of every sheet: the paged 100M digest matches
  the live one, and the report digest is unchanged.
- A spill file never outlives the document, and a crash leaves no half-written state that a reopen
  would trust: the model test drops the store and checks the file is gone; the codec rejects a
  truncated or corrupt page.

**Risk.** I/O errors, eviction bugs, and a slow first paint after switching sheets. The store treats
a failed page write as “stay live” and a corrupt page as missing, never as cells to overwrite; the
reader's threshold keeps small workbooks out of the path entirely. The remaining work above is the
polish, not the core.

### M20 — Append-style structural edits · 80–120 h

**Scope.** Inserting or deleting rows stops rewriting the sheet. Each sheet keeps a row-mapping
segment list (immutable runs plus a delta), reads resolve a logical row to a physical one, and a
compaction pass folds segments on save or while idle. Today `shift_rows` walks every cell below the
insertion point.

**Landed (10-28): row inserts and deletes are a map.** `CellStore` has a `RowMap` — a sorted list of
logical→physical runs, with an identity fast path that costs no lookup until the first structural
edit. `shift_rows` now changes the map (split the run, shift its logical start, leave every band in
place), so an insert above a million rows is a handful of segments. New rows have no physical row
until something is written into them; that write allocates a fresh physical key above the sheet's
existing rows, and the explicit mapping is kept for reads, `used_range`, `formulas`, iteration and
`visit_packed`. Deletes drop the destination run; the caller (`delete_rows`) has already removed the
cells. `set`, `set_value`, `set_row`, `remove`, `get`, `style`, `contains`, `has`, `iter`,
`iter_range`, `row`, `used_range`, `formula_cells`, `formulas`, `has_owned_cells` and
`visit_packed` all resolve through the map; `serialize`/`Deserialize` save the logical cells, so a
mapped sheet reopens on an identity map. Paged bands stay keyed physically, so a structural edit
does not decode a page.

The other half of the insert cost was unrelated: `rewrite_all_formulas` built its formula list by
walking every cell of every sheet (`cells.iter().filter_map(...)`), so a 20M-cell sheet with no
formulas spent ~300 ms finding none. It now asks the store's formula side tables (`cells.formulas()`),
and `CellStore::iter` walks only bands that exist rather than every logical row.

**Landed (10-28, same round): columns.** `ColMap` is the column sibling: identity until the first
whole-column edit, then sorted logical→physical runs. Unlike rows, its initial run covers only the
sheet's used width, so an inserted column at A allocates physical column 20 on a 20-column sheet
rather than 16,384; a deleted run's physical columns go on a free list. `shift_cols` changes the map;
`get/style/contains/set/set_row/remove/used_range/iter/row/formula_cells/formulas/has_owned_cells`
map through it. Cells in inserted columns are written at a fresh physical key; a column-mapped sheet
uses the value-at-a-time `set_values` path (the logical and physical orders differ), and
`visit_packed` falls back to the logical walk until a physical-column packed walk lands. A column
insert at A in `wide_1m_x20.xlsx` is **9.8 ms command / 42.5 ms commit**, with no cell moved.

Measured on `wide_1m_x20.xlsx` (1M × 20 = 20M cells) through `cella-cli`, deleting the last row
to leave room and then inserting a row at 1:

| | before this round | now |
|---|---|---|
| `home.deleteRows` edit | — | **3.3 ms** (35.8 ms commit incl. recalc) |
| `home.insertRows` edit | — | **3.7 ms** (35.8 ms commit incl. recalc) |
| cells moved by the shift | 20M | **0** (bands unchanged) |

The 1M×10 case is 3.9 / 4.0 ms and 36.8 / 35.7 ms commit. A save/reopen test keeps the values and the
shifted formula, and the model test checks the map, insertion into a gap, delete, iteration and JSON
round trip. Full 414 engine tests, 52 model, 265 xlsx, 86 calc and release fuzz 100×200 stay green.

**Compaction (10-29).** `CellStore::compact()` returns `Compacted` and is **O(1)** when both maps
are identity, covering every clean and freshly opened store. Otherwise it drops live orphan
rows/columns, then visits only the pages a gap can leave an orphan in: row gaps map to band keys,
column gaps test the page's bounds. Each candidate is decoded without priming the page cache;
only a page that actually held an orphan is cloned, re-encoded, appended and replaced by a **new**
`Arc<Page>`, so undo snapshots keep reading their old offsets and cells. Bounds and formula/array
flags are recomputed, `len` is exacted once, and the maps return to identity only when every
candidate was handled. `document.compact` (`noundo`, no menu) and the `file.save` hook (after a
successful Xlsx/Json write, before the saved baseline) call it; other formats and exports do not.
A clean 100M paged store pays the early-out; a decode counter proves a no-op pass visits zero
pages. Model tests are **71** (42 store), engine **422**, xlsx 265. A page-file rewrite, byte budget
and spill placement remain M19.

**Line metadata (10-29).** `Sheet.rows`/`cols` are a `LineMap`: the cell store's logical→physical
runs, with the entries themselves in 128-line `Arc` chunks. An insert or delete moves runs and
renumbers no entry; an undo snapshot clones chunk pointers; a line written into an inserted gap
gets a fresh physical id. JSON and XLSX still read and write logical lines, so files are unchanged;
inserts still inherit the line above (size/style/custom, not hidden/outline/collapsed), deletes drop
their entries, and `moveColumns` follows its insert/move/delete sequence. `LineIndex`, outline,
geometry, sort/filter, clipboard and the file reader/writer all take the logical view; undo
accounting charges only chunks a snapshot does not share. Model tests are 62, engine 419, xlsx 265;
`cargo check --workspace --all-targets` compiles (the UI test suite was not run). Measured on
1M custom row heights (`_gridcraft-bench/linebench`, opt-level 3): `Sheet::clone` **0.13 ms**,
`insert_lines`/`delete_lines` **0.013/0.007 ms**, 10k inherited lines 0.1 ms, and a `LineIndex`
build 6.6 ms (now cached by the UI); a `LineMap::get` on the same map is 0.48 µs.

**UI geometry (10-29).** `GridState` caches the derived `LineIndex` prefix sums and outline axes
per `(document uid, revision, sheet)`; `Geo::new_with_lines`/`Geo::paged_with_lines` consume them.
Scrolling, selection and zoom keep the cache; edits, undo/redo and sheet switches rebuild it. A
sheet with a custom height on every row no longer walks a million lines once or twice a frame.

**Mapped value writes (10-29).** `set_values` now streams through the row map's logical runs
(affine physical rows, one band borrow and one page materialize per run, gaps skipped) and keeps a
run-merged parallel plan; an unsorted batch falls back to value-at-a-time. On 1M formula cells a
1M-value write-back is **35 ms after a row insert** and **33 ms after a column insert** (was
131–135 / 116–142); identity is 36–42 ms. `visit_packed` drives both axes from segment runs, so a
dense block is **2.5–3.3 ns/cell** on identity or a mapped column (was 30.6); a narrow column is
unchanged (per-row bound). `has_owned_cells`/`formula_cells` resolve a band once: the 1M-row paged
gate is **0.84 ms** (was 9.5). `diff` keeps its documented physical contract; the new
`diff_logical` walks logical cells for tests/fuzz only. Model **87**, engine **422**, xlsx 265,
calc 86 tests.

**Remaining.** The M20 base is complete; page-file rewrite and byte accounting defer to M19, beside
spill-beside-document, a byte-budget LRU and a flat-memory save/scan.

**Acceptance (rows and columns).**
- Insert one row above a 1M-row, 20-column sheet: **3.7 ms command / 35.8 ms commit**, below 50 ms;
  no cell moved. Insert one column: **9.8 ms / 42.5 ms**, no cell moved.
- Every existing undo, sort, filter, merge and save test unchanged; the XLSX digest of a mapped
  sheet is the logical one (row and column save/reopen tests cover it).
- Reading a mapped sheet: `get` is one binary lookup over the segments; iteration walks only bands
  that exist; the full suites and the release fuzz stayed unchanged.

**Risk.** Every read path gains a mapping step. It is one branch on the identity fast path and one
binary search after a structural edit; the map is saved nowhere, so a reopened file pays neither.

### M21 — Parquet and Arrow interchange, linked tables · 20–30 h

**Landed (the export half, 10-24).** `file.exportParquet` writes the active sheet (or a `range`) as
Parquet: a column with only whole numbers becomes `INT64`, numbers `DOUBLE`, `TRUE`/`FALSE`
`BOOLEAN`, and anything else `STRING`; blanks are nulls, errors are their text, Snappy-compressed,
one row group per million cells. It is written with the Apache `parquet` crate (`crates/parquet`,
L2, wasm-clean) rather than by hand — the metadata is Thrift.

Measured on the 118 MB report: its 26M-cell sheet exports in ~2.6 s (on top of a 3.2 s open) to
**8.5 MB**, and `pyarrow` — a different implementation — reads it back with the same schema, the
same row count, and the same per-column sums as our own `SUM`. A pandas `groupby` over 289 keys took under a second.

What remains of M21 is the read half — opening a Parquet file, and a linked table that reads row
groups lazily — which needs M19.

**Scope.** Export a sheet or table to Parquet (and to Arrow IPC); open a Parquet file as a sheet;
`data.linkParquet` for a read-only linked table whose row groups map one-to-one onto bands and are
read lazily.

**Acceptance.**
- Export of the 31.7M-cell report ≤ 15 s, file no larger than the xlsx we write today.
- DuckDB `SELECT count(*), sum(col)` on the export equals our own `SUM` over the same range.
- A 100M-row Parquet opened as a linked table: working set ≤ 300 MB, scroll ≥ 30 fps, and `SUM`
  over one column within 3× of the same sum on a native sheet.

**Depends on** M19 for the lazy half. This is the cheapest way to give users real big-data
capability: the data goes to the tools that already do it well, instead of a spreadsheet growing
one.

### M22 — A native working format · deferred, with triggers (10-26)

**Scope.** A block-based, append-friendly primary format that opens by mapping instead of parsing,
saves incrementally, and has no 1,048,576-row ceiling; `.xlsx` becomes the import/export format.

**Decision (10-26, owner: defer).** The condition for building it is that a native format be good
enough to trade interoperability for *and* `.xlsx` bad enough to need trading. Neither holds on the
measurements: the 31.7M-cell report opens in 1.37 s at 155 MiB, the 100M-cell export in 6.4 s, and
no real workbook has hit the row or column cap in a case a sheet split cannot solve. A second format
also costs a second write path forever, while `.xlsx` read and write stay a beta gate either way.
It is reconsidered when one of these is measured:

| Trigger | Threshold |
|---|---|
| Cold paging's spill file needs to be self-describing, versioned, crash-safe and randomly patchable | at M19's acceptance — the spill is then a format whether or not it is called one |
| AutoSave of a 100M-cell workbook takes more than 2 s a save | an incremental save has to buy most of that back |
| Real workbooks hit 1,048,576 rows or 16,384 columns and cannot be split | three independent cases |
| Open time is dominated by parts the document does not need (shared strings, other sheets) | more than half of it, and streaming cannot skip them |

If a trigger fires, the default shape is **one native container (blocks plus a manifest) with
`.xlsx` as the import/export format**, not a replacement for it: interoperability is the product's
floor, and "more than a million rows" is better served by M21's Parquet/Arrow export (20–30 h) than
by a private format (60–100 h).

**Why it was never scheduled.** It contradicts the standing decision against a custom binary format.
That decision was about a *cache* (rebuildable, worthless without the file); a primary format is a
different trade — speed and size against interoperability, and against every tool that reads xlsx.

### Order, and why

Historical design rationale for M17–M22, not the [execution queue](#execution-queue).

1. **M17** — cheapest, fixes a known correctness gap, and pays for the other work with skips.
2. **M21 (export half)** — a week of work that answers "my 30M rows are a nightmare" without a
   single line of query engine: the file goes to DuckDB or pandas, which are built for it.
3. **M18** — the compute side; needs M17's stripes.
4. **M19** — the memory side; the only change that decouples memory from file size.
5. **M20** — the structural side; largest surface, do it last of the five.
6. **M22** only if the owner decides interoperability is worth trading.

### Not doing

| Idea | Why not |
|---|---|
| Whole-table columnar layout (Parquet's shape) | a spreadsheet's locality is a 2D viewport and its hottest operation is a row insert; columnar helps only sort/filter and costs paint, edit and structural edits |
| Distributed or partitioned execution | one user, one machine; block-parallel over threads is the transferable part and is done |
| Vectorized joins and hash aggregation | no table objects to join yet; PivotTables scan their source region and are fast enough at 30M cells |
| MVCC / transaction logs | copy-on-write bands are the simpler equivalent for one writer |

## After beta (ranked)

Historical estimates only. [Product scope](product-scope.md) supersedes the feature list.

| Work | Gap | Hours |
|---|---|---|
| Localization: finish the Chinese catalog (en + zh only, decided 11-14) | #11 | 20–35 |
| Get & Transform and the data model | #12 | 60–100 |
| Solver, Analysis ToolPak, Forecast Sheet | #13 | 22–35 |
| Remaining functions, oracle suite | #15 | 18–30 |
| Collaboration and review | #16 | 35–55 |
| Insert objects | #17 | 25–40 |
| Accessibility | #18 | 12–18 |
| Page Layout view, print polish | #14 | 12–20 |
| Mobile layout | #23 | 30–60 |
| AI features with local models | #22 | 30–50 |
| Plugin / custom-function API | #21 | 25–40 |

## Measuring

- `cargo xtask parity` regenerates [`parity-checklist.md`](parity-checklist.md) (ribbon
  catalog vs registered commands); `cargo xtask ci` checks it is current.
- `cargo test --workspace`: engine, formula, function, XLSX and UI behaviour.
- `cargo run --release -p cella-ui-egui --example snapshot -- --sample sales out.png`: look at
  the UI offscreen.
- Function coverage: the script method in [function-parity.md](function-parity.md). A
  `cargo xtask functions` that diffs the registry against a checked-in Excel name list would make
  it a CI number (1–2 h).
- No `cargo xtask scorecard` or `bench` yet. Until there is: **every performance change ships with
  before and after numbers from the same machine and the same files, and a `cell_digest` of a real
  report before and after** — the 31,194,822-cell bug in M19's predecessor was found by that digest
  and by nothing else in the suite.

## Revision history

| Date | Change | Summary |
|---|---|---|
| 2026-12-28 | minor | Recorded the save-only comparison, unchanged XLSX output and full CI pass. No opening speedup claimed. |
| 2026-12-27 | minor | Opened round four for controlled XLSX performance trials. Recorded the round-three 12-step CI pass and completed workbook profiling. Closed round two with outstanding build and UI failures. Recorded the GUI comparison, full CI failure, single-range XLSB aggregates and engine workbook timings after the arithmetic checks. Opened round two for XLSB expressions, workbook benchmarks, comparison and full CI. Recorded the equation anchor fix, limited XLSB formula import and two-pair `COUNTIFS` measurements. Separated the development order from verification, historical priorities and product exclusions. Recorded the limits of the December 26 checks. |
| 2026-11-21 | minor | **Round 34: the formula text is printed, not stored.** A filled formula's text is
`Shape::print_at(at)` — the invariant the shape work pins — so `Formula` is **48 → 32 bytes** with
text only for formulas a shape cannot spell (JSON-only, unparseable, a clamped reference). **Live
heap 884.7 → 776.6 MB (−108.1 MB, −12.2 %)**, reopened 683.8 → 614.4, `formula text` 133.4 → 64.0,
`undo` 212.4 → 173.8. The XLSX writer prints at save inside the parallel row windows; the JSON
writer materialises the text into the `Value` tree (package bytes unchanged) and a JSON reader
re-interns shapes; equality compares shapes by spelling; `cell_before` gained the block-move and
cell-insert/delete inverses the rewrite fallback needs (two rewrite bugs the tests caught are
pinned). Also: `perf-report` takes best of three (round 33's page published a 3.39 s save that
measures 1.52 s). Docs: performance.md (round 34), gaps §2, ROADMAP |
| 2026-11-21 | minor | **Round 33: the fill.** `fill.values` was the tightest budget; attribution showed only
~45 % of it moves values (16 % is the harness's JSON, 34 % per-command overhead paid 100 times)
while a real drag is 157 ms. A one-way `wrote_formula` flag makes `has_formulas` O(1) (137 → 6 ms)
and a bulk value write only refits rows whose height can change (243 → 1.2 ms): **1M 1,464 →
1,067 ms (−27.14 %, 8/8, p=0.0039)**, 100k −19.84 %, re-certified at −23.85 %. Gate **29/29** with
the new `fill.autofill` scenario (1M 449 ms) |
| 2026-11-21 | minor | **Round 32: the closure's seeds.** 6M of the 8M changed cells a 1M sort
seeds are values that cannot hold a node, each paying a `has_node` probe (323 of 541 ms); the
sort now passes its formula-cell list in write order (source order was 686 ms, worse). Closure
**541 → 213 ms**, 1M `sort.formulas` **3,360 → 2,912 ms (−13.33 %, 8/8, p=0.0039)**, 100k −6.38 %,
gate 27/27. Method: 1M scenarios need `-Repeat 2` (single-pass runs called it a no-win at
σ 615/567). Audits: paint avg 1.59 ms, worst frame 3.94, no drop at 144/60 Hz; +75 MB/h drift
did not reproduce (−32.6 MB/h over an hour) |
| 2026-11-21 | minor | **Round 31: the sort's formula side.** `sort.formulas` added to the gate first (4.19 s at 1M vs the values sort's 1.91); attribution found 1.66 s of the difference is bookkeeping. A sort re-indexes only addresses whose formula shape changed (pointer identity per row; `Calc::cells_moved`) — graph loop 1,170 → 0 ms — and moved formula text prints without `core::fmt`. **1M 4,613 → 3,278 ms (−28.94 %, 8/8), 100k −24.94 %**; gate 27/27, embedded 2.13–2.35 → 1.66 s |\n| 2026-11-21 | minor | **Round 30: the sort's kernels.** Gather reads the body in source order (789 → 228–281 ms) and `Band::put` re-walks stripe offsets only when runs move (write 819 → 445–469 ms): **1M sort 2,656 → 1,931 ms (−27.30 %, 8/8, p=0.0039)**, 100k −18.85 % (8/8). Band-level row rebuild built twice and reverted (750 / 478–580 ms vs 455). Gate 25/25, sort.desc 1M 2.06 s — 3.80 → 2.06 across rounds 28–30 |\n| 2026-11-21 | minor | **Round 29: the borrowed memory.** Heap re-measured 1.23 GB vs 884 MB; the delta was round 26's deferred release holding two evicted snapshots until a later cheap command that a stopped user never sends. `Session::release_deferred` + `SheetApp::release_idle` on the per-frame entry, `MemoryReport.pending_release` split out: **884.7 MB / undo 212.4 / 340.4 MB released**; no command-path change (fill.values −0.91 %, edit.recalc +0.37 %, both INCONCLUSIVE), gate 25/25, engine 624, UI frames 45/45. Headless hosts without a frame loop keep the snapshots unless they call the method — documented |\n| 2026-11-21 | minor | **Round 28: the sort.** Attributed first (gather 626 / write 738 / a 282 ms per-cell graph tail on a formula-free body), then two certified knives: row write probes its band once a cell (738 → 652 ms) and a values-only sort skips the graph update (282 → 12 ms). **1M sort 3,013 → 2,633 ms (−12.62 %, 8/8, p=0.0039)**, 100k −11.42 % (7/8); bystanders in the noise; gate 25/25 with sort.desc at 2.71 s. An in-place cycle permutation was reverted on measurement (2,989 → 3,877 ms) |\n| 2026-11-21 | minor | **Round 27: three knives certified.** The closure's second dependent is a 8 B box slot instead of a hash list (−18.35 %, 8/8, p=0.0039); a band's 24-byte copy tag prices a snapshot without the per-row walk, byte-identical charge (−7.23 % built, 7/8); the store compares the packed row before copying a band, finds a row with one bit probe and stops double-probing in `set` (−20.08 % built 8/8, −21.40 % reopened 7/8), and a 6M-cell paste 2,011 → 1,300 ms (−35.36 %, 8/8, p=0.0039). Gate 25/25, model 170 / calc 172 / engine 620, fuzz 3/3, wasm and lint clean |
| 2026-11-20 | minor | **Round 26: the evaluator refuted by measurement, the undo release deferred.** Bytecode per shape (equivalence-proven) sign-tested a no-win — the per-cell cost is kernel-bound; monomorphized Host ≤5 ns a cell; compare-to-skip-writes costs more than the copy; the real pool was undo bookkeeping: evicted steps release on later cheap commands (built-case edit −30 %, 8/8, p=0.0039; gate aggregate 443 ms; edit.recalc unchanged, its sequence pays the eviction earlier). Old "bytecode linearisation closes the Excel gap" pricing withdrawn; next pools are the model's pricing walk, the 2M closure and the store kernel |
| 2026-11-20 | minor | **Round 25: the soak's three findings fixed, the budgets locked, the unmeasured measured.** Incremental ≡ full again (a partly-covering paste re-lays unblocked arrays; circularity beats an opponent's stored spill), a save writes hidden rows only inside expressible filter ranges (gaps §3's seed-97 case closed to its design question), 256 × 200 green twice; the perf gate re-recorded at twice the quiet pass and grown to 25 scenarios (`mem_drift`, `save.repeat`); pivots, PDF, Parquet, multi-sheet and the 100M paged case have numbers, and the sort-relabel (~0.49 s) and paste P4 triggers are confirmed |
| 2026-11-18 | major | **0.13.0 — the measured-performance round.** 1M × 6 reference workbook **2.90 → 0.884 GB** live (0.683 GB reopened); one chained edit **893 → ~400 ms (−56 %)**; measured against Excel 16 and WPS 12.1; OpenGL the Windows default; the soak-found reference fix; the enamel icon. Nine-step gate green, 22 perf scenarios within budget, oracle green in openpyxl / Excel / WPS |
| 2026-11-18 | minor | **Round 23: the performance line closed.** 1M × 6 live heap 2.90 → 0.971 GB (reopened 0.77 GB); measured against Excel 16 and WPS 12.1 (open 3.3 vs 8.0 / 10.7 s, recalc 0.75 vs 0.31 / 15.3 s, idle 246 vs 35 / 288 MB); OpenGL the Windows default; the 1M chained recalculation 0.85 → 0.75 s; a soak-found shape bug in Remove Duplicates fixed with a regression test |
| 2026-11-14 | minor | 文档纠错：§13 原写「预测工作表还没有 Forecast Start 等选项」是**错的**——季节长度/置信区间/Forecast Start（#785 的 hindcast）/折线或柱状图/统计量/填充缺失/聚合/结束与期数全部早就在，对话框也都在；§14 原写「Different First Page / Odd & Even / 打印区域缺失」同样过时。两处已按实际状态改写，并记下 AllDifferent 在 Simplex（仅二元精确）与 GRG+整数（报 infeasible）的边界 |
| 2026-11-14 | major | **0.12.0.** Six items: SQLite and web connectors (behind an off-by-default `connectors` feature, 46.7 → 54.8 MB), the model pivot's seams (multi-hop dimensions, grouped axes and the Filters area narrow measures), Chinese help for every catalog function (515/515, with a test), real multiple windows on one document (desktop-verified), page order/black-and-white/draft quality plus Solver's AllDifferent and its Options, and window chrome with an icon audit. Decisions recorded: no in-app assistant, no in-app plugin host, no mobile, no co-authoring. The 20×60 soak found a filter command acting on the wrong table (hidden rows came back hand-hidden after a reload); fixed with a regression test. Gate: nine steps green. |
| 2026-11-14 | minor | **Page Setup 缺失的工作表选项**：打印顺序（先向下再向右 / 先向右再向下，页码按打印顺序）、**黑白**（颜色打印为灰度）、**草稿品质**（不打印图表、图片、形状）——三项随文件保存并往返验证，打印路径真正按它们出页，不是只存不用 |
| 2026-11-14 | minor | **Solver 的 AllDifferent（dif，Excel 自己的 code 6）**：一组可变单元格必须两两不同——排班/名册类模型的写法；做成「关系」而不是一堆两两不等式，因为两两不等式会把线性模型变成非线性。差值阈值 1e-3 远高于 1e-6 可行性容差。另外补齐 Solver 选项对话框缺的参数（方法、种群、变异率、随机种子、收敛阈值、保界、保留原值、保存模型、整数最优度） |
| 2026-11-14 | minor | **窗口外观收口（#169/#170/#54/#173）**：窗口边框在一处决定——Windows 保留系统标题栏、应用不再在下面重复工作簿名；macOS 保留标题带、由应用画名字；Linux 由应用自己画标题栏（最小化/还原/关闭 + 边缘拖拽），因为各桌面画的标题栏应用无法匹配。标题栏与功能区标签行合成一个面。图标（全部代码绘制）修了线宽/居中/对称/纸白色在深色背景上的可见性，并新增四个走遍全部图标的测试与一个主题对比度测试 |
| 2026-11-14 | minor | **多窗口（View ▸ New Window 开真正的第二个 OS 窗口，同一份文档）**：引擎持有窗口列表（`WindowId`/`DocWindow`，文档最后一个窗口关闭时文档才关闭），UI 用 `show_viewport_immediate` 每个窗口各画一遍整套界面；滚动位置按窗口记，活动单元格和活动工作表属于文档。桌面实测：开窗前 1 个窗口，开窗后 `Book1` 与 `Book1:2` 两个窗口、同一份工作簿；`ui.screenshot` 仍固定拍主窗口。浏览器版只有一个窗口，命令带原因禁用 |
| 2026-11-14 | minor | 中文函数帮助全覆盖：目录里**每一个**函数（不只是常用的 159 个）都有中文说明，公式提示里的参数名也都有，一个测试遍历目录、发现缺项就失败（单字母参数如 x、A、n 例外） |
| 2026-11-14 | minor | **The model pivot's own seams closed: multi-hop dimensions, grouped axes and the Filters area now narrow measures.** Facts → product → category is a field (four hops, breadth first, loops skipped); a year/quarter/month/number bucket narrows by the members it covers instead of being dropped from the context; and a report filtered to West no longer shows the whole table's numbers — the worst kind of wrong, because the report looked filtered. Backed by `Context::filter_any_of` in `cella-dax`, with a 4,096-member cap so a bucket cannot cost seconds per cell. |
| 2026-11-14 | minor | **SQLite and web connectors, and the dependency decision behind them (owner, 11-14).** A query's source may now be a SQLite file (read-only, one statement, BLOB refused by name) or a URL (30 s, 64 MiB, http/https only, an HTML login page refused as "a web page, not data"); both read on refresh, never on open, and both live behind an off-by-default `connectors` feature so the browser build keeps compiling. Data ▸ Get Data gained **From Database** and a real **From Web**, each creating a query rather than a one-shot import. |
| 2026-11-14 | minor | **Mobile and co-authoring are out of scope, decided (11-14).** Asked and answered: neither is needed. The web build still runs in a tablet browser; there is no touch layout and no collaboration server, and neither is left dangling as "someday". |
| 2026-11-14 | minor | **No in-app plugin host, decided (11-14), and recording repositioned.** An installable extension that adds code existed to give non-programmers a button; an agent does that now, and a host would cost 10–30 MB per platform, a C toolchain everywhere, a browser build without the feature and an interface we could never break. The extension model is therefore the outside-in surface (a program speaking the control channel), and a **script** is what replaces "install my button": automate.scriptFromJournal (plus a button in the Action Journal) turns what already ran into a script — do it once, save the steps, edit them, replay |
| 2026-11-14 | minor | **No in-app assistant, decided (11-14): the agent surface is CLI and MCP.** A model inside the window would need a network client (native-only, so the web build would lose the feature), a key store and a second command runner, and it would invite the one thing the roadmap refuses — AI features that cannot be verified against engine state; an external agent already does it better. What landed instead: the **Agent Control** dialog shows the listening port (or how to start one), the four ways in with copy buttons, a real request and its answer, and the command count; `inspect.whatChanged` answers cell by cell from the saved snapshot; MCP reached **31 tools** with paging, batch and the data platform; and a test proves all 393 commands reachable from the CLI and MCP by id |
| 2026-11-14 | minor | **A table may no longer partly overlap the sheet's AutoFilter.** Found by the command-sequence fuzz after N4 changed the seed sequences: a table placed across a filtered range dropped the filter (the file can hold one there) and the rows that filter had hidden came back **hand-hidden** instead of filter-hidden, so a reload silently changed what a filter meant. A table that sits on or inside the filtered range is still the ordinary case (Excel's conversion); a partial overlap is refused with both ranges named, and a regression test asserts a filtered sheet's hidden rows survive save → reload in the filter bitmap |
| 2026-11-14 | minor | **N4: the four surfaces proved, extensions, and what changed.** A new test walks every one of the 393 commands and asserts each is listed and accepted by the CLI and the MCP server with the same params doc; extensions landed as named command sequences (`ext.*`, Insert ▸ Add-ins) with the same sandbox and trust rules as scripts; and `inspect.whatChanged` answers \"what changed in this sheet\" by diffing against the saved/opened snapshot |
| 2026-11-14 | minor | **N3.4: the PivotTable over the data model.** A report whose source is a model table is computed: the field list is `Table[Column]` (its columns plus one hop along a relationship), a value field may be a **measure** evaluated per cell with the axis members as the filter context (per item, per subtotal, grand total, every layout), a measure that cannot compute is one `#VALUE!` cell, and a measure is refused on a report over a worksheet range with a message saying why. The definition lives in `xl/cella/pivots.json` (a model cache would have to point at the binary `xl/model/*`), so it survives save → reopen → refresh — measured end to end: 22 before saving, 30 after a source change and a refresh |
| 2026-11-14 | minor | **N3.4: a query reads a query, and a bad source is rolled back.** A `query` source takes another query's result with its columns already named (depth-bounded, cycle-detecting, so a clean-then-report pipeline is possible); `setSource` now rolls back a source that does not read back, instead of leaving a query that can never refresh again — a hole the cycle test found |
| 2026-11-14 | minor | **N3.4: the folder connector and the pane's model view.** A `folder` source stacks every file matching a wildcard with a `Source.Name` column (refusing a file whose column count differs, by name); the Queries & Connections pane gained **New query from file…** (the extension picks the source: csv/text/json/xlsx/parquet) and a **Data model** section listing the model's tables (row × column) and every measure as `name = formula` |
| 2026-11-14 | minor | **N3.3: the data model, relationships and measures.** A query can now load into the **data model** instead of a sheet (rows kept in the workbook, capped at 4M cells, cached so a reopened file shows numbers before a refresh), with `data.relationship.add/remove/list` (many→one, refused when it would loop or duplicate) and `data.measure.add/set/remove/list/evaluate`. The measure language is a new crate (`crates/dax`, L2): the DAX subset — `SUM`/`AVERAGE`/`COUNT`/`COUNTA`/`MIN`/`MAX`/`DISTINCTCOUNT` over `Table[Column]`, `CALCULATE` with equality filters, `DIVIDE`, arithmetic, measures referring to measures — evaluated in a filter context that **propagates through relationships** (a filter on `Region[Name]` restricts `Sales` through `Sales[RegionId] → Region[Id]`). It reaches the grid as `=MEASURE("Total", "Region[Name]", "West")`, a Cella function treated as volatile so a model refresh recalculates the cells that read it. 17 DAX tests, 9 engine end-to-end (including save → reopen → the cell still right), 10 model commands, all labels Chinese |
| 2026-11-14 | minor | **N3.2: Queries & Connections, with a preview.** The pane (Data ▸ Queries & Connections, beside Get Data in the ribbon) lists every saved query with its source, the sheet it loads onto, its steps and a ten-row preview of what the pipeline produces; Refresh, Refresh All (which now refreshes the queries before the reports, since a PivotTable can be built on the table a query loads), Delete and per-step Remove all run `data.query.*`. The new **`data.query.preview`** runs the pipeline one step at a time and returns the rows as of the last step that worked plus the index, label and message of the one that failed, so the editor marks a broken step instead of failing the whole preview (a trial `step`/`at` previews a step before it is added). 20 new Chinese entries (the pane, its buttons and all thirteen step labels); three kittest tests render it in both languages |
| 2026-11-14 | minor | **N3.1: the query pipeline (Get & Transform).** A query became document data (`crates/model/src/query.rs`: seven source kinds, thirteen steps, a load destination) with the pipeline in a new L2 crate (`crates/query`, pure: a `Table` and `apply`, 28 tests, every error naming its step index), eleven `data.query.*` commands that run a query and **load it onto a sheet as a real table** (refresh replaces the table when the shape changes, keeps its style, and a step that does not fit is rolled back), the Parquet **reader**, and `xl/cella/queries.json` as our own part (read leniently, dropped when the model has none). 13 end-to-end engine tests including save → reopen → refresh. The editor pane, the folder and data-model loads, relationships and measures, and the Web/SQLite dependency decision are the rest of N3 |
| 2026-11-14 | minor | **N1 wave 3: the pane, the checker's blind spots, and the last English leaves.** The Format pane now covers what had been command-only: a **Gridlines** section (axis picker — value / category / a scatter's X — with major and minor per axis), the legend's **overlay** and **per-series entry delete**, and **chartex charts are no longer refused** (Data Point fill/outline, label font at chart/series/point level), with a refused option showing the reason where the control would be instead of a greyed switch. `cargo xtask i18n` learned the surfaces it was missing — `on_hover_text_at_pointer` (which had hidden a real unwired tooltip), `WidgetInfo::labeled`/`selected`, `ui.link`, `ui.small_button`, `hint_text` — and found **six** English accessibility labels; it also stopped scanning two calls whose argument is a closure or a buffer. And the last run-time-built English is gone: the drag toast's object nouns, the hyperlink tooltip, the page-break labels, the screen-reader grid description (worksheet and chart sheet), the ruler margins, the name-box count (`4 行 x 3 列`), the open-time notice and the border gallery's labels — 16 sites, 15 entries, and a deadlock found on the way (`widgets::tr` inside a `widget_info` closure runs under egui's context lock). Because three waves had now shipped "wrapped in `tr()` but never translated", the checker grew its **second half**: every `tr("…")` key must have a Chinese entry, proved to fail by deleting one. Chinese is 1,739 entries. |
| 2026-11-14 | minor | **N1 wave 2.** **Chartex charts take per-point fills and outlines** (`cx:dataPt/cx:spPr`, drawn on the funnel band, treemap box, waterfall bar, box box and histogram bin) **and a label font at chart, series and point level** (`cx:txPr`, field by field), plus position and the three visibility flags; what chartex has no element for (percentage, separator, per-point text, markers) is still refused with its reason, and a part with unmodelled XML survives an edit byte for byte. **Chart sheets exist**: a workbook's chart sheets open as sheets of their own kind (they used to be kept whole and invisible), activate, rename, move, hide, copy and delete, their tab carries a glyph, the chart fills the viewport with clicks still picking elements, and `chart.moveToSheet` / `chart.moveToObject` move a chart on and off one in a single undo step; page setup, margins, header/footer, printer settings and `extLst` are kept as fragments, and a part whose chart is missing falls back to pass-through rather than being half-modelled. **The Chinese catalog is complete for commands**: 148 of 362 engine command labels were untranslated, now **0** (1,739 entries, the ratchet replaced by a strict assertion), plus the Format pane, object menus, the Backstage file-type list, the notice bar, print alerts, the width/dirty hints and the 30 icon names. `cargo xtask ci` passes all 9 steps and `cargo xtask oracle` passes every fixture in Excel 16 and WPS. |
| 2026-11-30 | minor | **The two-language decision is restated, and the cross-border font work is taken on.** The ADR (11-14) removed the eighteen unverified catalogs; it is reaffirmed as **"two ship now (en + zh-CN), more may be added later"** — a language comes back as a deliberate project (a verified catalog, its variant, its picker entry and the same CI guards), which makes it a good idle-time task rather than a promise, and nothing in the design blocks it. Separately, **the scripts a workbook may hold are engine work, not UI work**: cross-border workbooks that mix Chinese with Arabic are common enough to support, so the PDF's one-face-per-document limit (§5) is being fixed rather than closed as out of scope |
| 2026-11-14 | minor | **N1 wave 1 landed, and localization is rescoped to two languages.** PivotTables get **Show Details** (`pivot.showDetails`: double-click a value, subtotal or grand total and the source rows it was built from land in a new sheet named after the item path, in source order, one undo step, capped at 12M cells with the skipped count reported) and **Generate GetPivotData** (`pivot.getPivotData`: while typing a formula, clicking a report value inserts the `GETPIVOTDATA` call that shows the same number). Charts get **gridlines per axis** (major and minor on the value axis, the category axis and a scatter chart's X; dashed and lighter minor lines, geometric means on a log axis, radar rings, a 400-line cap on a dense category axis) and the legend's **overlay** and **per-entry delete** (stored on the series so it follows a reorder); both are written through the patch path, so unmodelled chart XML survives. Shapes and pictures get their own **Format pane** driven by a new `object.format` command (fill, line, text formatting, position and size, alt text — one undo step, 25 rejection cases leaving the workbook byte-identical), with the pane retitled after the object. Catalog breadth: 280/295 → **284/299 (95.0%)**. Verified: `cargo xtask oracle` passes every fixture in **Excel 16 and WPS** after the chart and pivot changes (open, refresh, recalculate, save, read back). **Localization (decision 11-14): English and Simplified Chinese only.** The 18 catalogs (12,290 lines) are removed with their `Language` variants and `app.language.*` commands, an old `ui.json` saying `"ja"` loads as English with every other preference intact, Chinese covers 1,489 of ~2,200 strings and 214 of 362 command labels, and two CI guards hold the line: a ratchet over the engine's command specs and the new `cargo xtask i18n` step (9 steps in `cargo xtask ci` now) over literals that skip `tr()` — which found the leakage is catalog coverage, not unwrapped strings (there are two, both the brand). Formula syntax and number formats stay en-US, as in Excel's own Chinese build. |
| 2026-11-14 | minor | **The per-cell half of the performance round.** `MODE`/`MODE.MULT` counted values with a linear scan over the distinct ones seen, so `MODE` over 100k distinct values ran ~5·10⁹ comparisons (**2.66 s**); a hash count keyed on normalised bits (keeping the first-occurrence order and the NaN rule) makes it **15 ms**. `VLOOKUP`/`HLOOKUP` copied the whole key column on every call and `MATCH` cloned the haystack before the host's text index could answer: the searches read the array through a borrowed view now (**exact 2.9×, approximate 4.9×, text MATCH 7.2×**), and `XMATCH`/`XLOOKUP` exact mode uses the index too. `criterion::matches` cloned the cell, lowered its text and re-tokenised the wildcard pattern once per visited cell: it borrows the cell and tokenises at parse time (**wildcard `COUNTIF` 2.0×, `SUMIFS` 1.4×**; a numeric `SUMIF` was already allocation-free). The grid's per-cell path stopped cloning a `Cell`/`Style`, formatting a font-family name, copying one-line text and laying out `"0"` for a digit width (**1.60 → 1.07 ms** min per 1,600-cell frame; the offscreen snapshot stays byte-identical). Also: three save-fidelity bugs in filtered sheets that a 150-seed soak found (the hidden bitmap now moves with row inserts/deletes, AutoFit skips a filtered row, and a filter never covers a table's totals row), a stale `custom_filter_blanks` that had read the pre-bitmap flag since `d2c55e7a`, and the `xtask` clippy break that had `cargo xtask ci` red. Verified in the real app: 20k defined-name formulas, an unrelated keystroke 5 ms and an edit of the name's cell 8 ms; a data bar rescales after an edit; `grid_ms` 0.75 ms/frame. |
| 2026-11-13 | minor | **A performance round, measured before and after on one machine.** `CellStore::used_range` is cached (1M rows: 6.5 ms → 10 ns per call); it sized both scrollbars and the status bar on every repaint, and its bulk mutations are re-walked lazily so a clear stays linear. Conditional-format statistics, chart drawings (with the hit regions the click test uses) and sparkline paths are kept on the grid state keyed by (document uid, revision, sheet) and dropped — never patched — on any edit, undo/redo or sheet switch: grid paint on a 100k-row data bar falls 10.7 → 1.4 ms/frame. A defined name that stands for cells is a **precedent**, not a dynamic reference, so an unrelated edit no longer re-seeds every formula that mentions one (100k-row name column: 100,000 cells/158 ms per keystroke → 1 cell/5 µs); `Evaluator::name` reads the same `NameCache` instead of scanning and re-parsing per cell (100k evaluations 117 → 76 ms, now at parity with the reference written inline). `check_arrays` asks the store whether the sheet holds a multi-cell array instead of diffing it, so a 1M-row keystroke falls 4.6 → 0.9 ms. A rebuild hands each formula the tree it parsed back to its cell, and a save writes a formula whose file spelling is its own text without rebuilding it (200k formula cells: ~12 % of the save, bytes identical). No behaviour change; `custom_filter_blanks` was reading the pre-bitmap hidden flag (it broke in `d2c55e7a`), now fixed, so the whole engine suite is green. |
| 2026-11-03 | minor | **The real-world corpus ran (#1 met)**: 3,084 readable workbooks opened, 0 reader failures, 635 save/reopen with 0 mismatches, Excel 16-identical copies (16 `.xlsx` formula by formula; all 37 readable `.xls`). Corpus tool: printed warning/error detail, cloud placeholder skipping, CF-rank/formula-text/merge/comment/table/object digest, `--keep` + manifest. Fixed a non-ASCII path panic, cloud files counted as failures, and an `.xls` trailing styled column range that grew the used range to IV. 4 invalid files (openpyxl also refuses), 111 encrypted and 449 cloud placeholders are accounted for. Beta ~16–24 h (#10 + release) |
| 2026-11-03 | minor | `.xls` shapes: autoshapes and text boxes are read (Excel 2007+'s DrawingML fragment for geometry/fill/line/text, otherwise the OfficeArt type and anchor) and verified in Excel 16 — five shapes keep their text, fill, line and position after conversion. `.xls` import is met for beta; OLE objects, controls and chart sheets are full scope. Beta ~11–29 h + release |
| 2026-11-03 | minor | `.xls` charts: the embedded chart substream is read into model charts (group kind and variants, series `BRAI` ranges, cached names, title, legend, anchor from the `msosptChart` shape), and verified in Excel 16 — a five-kind `.xls` converts and reopens with the same kinds, titles and anchors, and an exported chart renders. RC4 is re-scoped: ECMA-376 Standard requires AES and Excel refuses a hand-made RC4 `.xlsx`, so encrypted `.xls` output waits for a `.xls` writer. #7 → 1–3 h, beta ~20–42 h |
| 2026-11-03 | minor | Status sync after round 16: gate table, execution queue, alpha-gate evidence and milestones brought to what the code does — #2–#6, #8 and #9 met, #5 down to a 0–3 h coverage tail, and the remaining beta work falls to ~15–38 h (#1 corpus, #7 `.xls` charts/RC4, #10 field machines) plus the 8–12 h release run. The "Excel unlicensed" paragraph is replaced by the corpus-only blocker |
| 2026-11-02 | minor | Gate 1: the corpus run is one command (`cargo xtask corpus <dir>`) and `docs/excel-checks.md` is the owner's executable checklist; both tested/green here on a fresh oracle directory. The pinned corpus itself is still missing (craftrules is private) |
| 2026-11-02 | minor | Gate 2b: word-wrapped cells and chart labels are shaped — each wrapped paragraph is measured once, broken at spaces/hyphens/CJK boundaries, and each line shaped and aligned on its own (RTL General text aligns right); chart layout measures labels shaped. Printable ASCII keeps epaint's wrap bit for bit. What remains in #5 is coverage and text boxes, not shaping |
| 2026-11-02 | minor | Gate 3: `.xls` **pictures** landed — OfficeArt (`MSODRAWING` drawings + the workbook's `MSODRAWINGGROUP` blip store), `msosptPictureFrame` shapes with their `pib` and `OfficeArtClientAnchorSheet`, and Excel's placement bits mapped to `AnchorMode` (0x0000 move+size, 0x0002 move only, 0x0003 free-floating). Charts, shapes, controls and EMF/WMF pictures are skipped; malformed drawings never panic. #7 keeps 4–11 h (charts, RC4 write, an Excel run) |
| 2026-11-02 | minor | Gate 3: `.xls` **CF12** rules landed — colour scales, data bars and icon sets read from `CondFmt12`/`CF12` (`rgbTemplateParms` is 16 bytes, `rgbCT` a `CFGradient`/`CFDatabar`/`CFMultistate`; thresholds as `CfValueKind`, colours with RGB/palette/theme tint, the 17 ECMA icon-set names). Settled with Excel 16-authored files, which showed Excel's percentile-as-type-7 literal and its inverted data-bar show-value bit. Three Excel `.xls` files read end-to-end and match Excel's own `.xlsx` copies. #7 falls to 4–11 h, beta ~65–115 h |
| 2026-11-02 | minor | PivotTable calculated items landed (`pivot.calculatedItem`, a formula over the field's own items in Excel's own encoding: the field's last shared item with `f="1"`, `<item f="1" x>`, `<calculatedItems>` on the cache with the `Field[item]` formula; sorted last, out of the grand totals, dropped with its field, its grouping or a lost item). **Verified in Excel 16**: the oracle pivot carries `Region[East]+Region[West]`, Excel keeps the definition across open/refresh, recomputes 116,320 and re-saves with every cell equal. #8 is met for beta (0–1 h, the corpus belongs to #1) and beta is ~68–120 h |
| 2026-11-02 | major | Gate #1's Excel half is met: the owner activated Excel 16 and `cargo xtask oracle` now opens/refreshes/recalculates/saves every fixture in Excel (all five agree; openpyxl and WPS remain). It found and fixed the PivotTable number-group encoding (no `refreshOnLoad`, base values in `sharedItems`, next-boundary tail, min-extent anchoring). Only the corpus (3–6 h), gate #7 and #8's calculated items remain; beta ~70–124 h |
| 2026-11-02 | minor | Gate 3b: number grouping landed (half-open buckets with `<start`/`>end` items, `pivot.group` start/end/interval defaulting to the field's extent, `rangePr startNum/endNum/groupInterval groupBy="range"` in the cache, model + report + save/reopen tests); #8 falls to 2–5 h, beta ~71–127 h |
| 2026-11-02 | minor | Gate 3b: label and value filters landed (`pivot.filterByLabel`, `pivot.filterByValue`; evaluated when set, stored as the field's hidden items so report/reopen/refresh agree, the rule kept in the model and reported by `pivot.fields`); #8 falls to 2–4 h, beta ~71–125 h |
| 2026-11-02 | minor | Gate 3b: `GETPIVOTDATA` landed (reads the report's own labels in every layout, with Σ Values in Rows, subtotals and page filters; depends on the report's written area so a refresh recalculates it; in the Insert Function list); #8 falls to 3–7 h, beta ~72–128 h |
| 2026-11-02 | minor | Gate #1 split and recorded as **blocked at the time** (Excel verification was unavailable; the owner activated it later the same day, see the major row), so `cargo xtask oracle` — openpyxl as a foreign reader, WPS 12.0 as a foreign application that recalculates and re-saves — is the accepted substitute ([oracle.md](oracle.md)). It found a PivotTable part using an undeclared `r:` prefix, which `lxml` and WPS both rejected; fixed, and the package validator now refuses that class (11 saving tests red first). #1 → 3–6 h + the owner's run |
| 2026-11-02 | minor | High contrast (`view.highContrast`, View ▸ Show, keytip WVI): black/white/yellow chrome, yellow selection, egui widgets dark, the sheet's own white page, remembered in `ui.json`. Gap #18 → 1–2 h |
| 2026-11-02 | minor | A screen reader can walk the sheet: the visible cells are an AccessKit grid (value, address, formula, row/column index, the active cell selected and named as the grid's active descendant; frozen panes, scrolling, capped at 2,000 cells, built only while a reader is attached). Gap #18 → 3–5 h (high contrast and a status-bar entry remain); the header row and column are header nodes too |
| 2026-11-02 | minor | Alternative text for charts and shapes written to `xdr:cNvPr/@descr` (escaped) and set by `object.setAltText`; the accessibility check covers charts, pictures, shapes, pictures in cells and tables without a header row, and its dialog goes to each issue and sets alt text inline. Not a beta gate; #18 drops to 8–12 h |
| 2026-11-02 | minor | A PivotTable filter records its area (`PivotFilterArea`), so a page filter on a field that is also on an axis keeps its row and a field moved onto an axis becomes an axis filter. #8 → 4–8 h, beta ~73–129 h |
| 2026-11-02 | minor | A data label's own font (size, bold, colour) is modelled at the chart, series and point level and combines field by field from the point outward; read, written, patched, drawn, settable from `chart.setDataLabels` and the pane, and a chartex label font is refused with its reason. **Gate #4 is met** (chartex granularity and a shape/picture pane are outside it); beta ~73–130 h |
| 2026-11-02 | minor | Clicking a bar, area, slice, marker, data point, legend entry or axis label selects it in the Format pane: the renderer returns its click regions (`Drawing`) so the hit test cannot drift, the first click selects the chart and the next the element, and a clicked point is the Data Point section's point. #4 stays 0–2 h |
| 2026-11-02 | minor | Per-point marker size (2–72 pt) modelled, read, written, patched, drawn and settable from `chart.formatPoint` and the Format pane; custom error-bar references editable in the pane. #4 stays 0–2 h |
| 2026-11-02 | minor | `chart.setSeriesAxis` moves a series to the secondary axis and the Format pane has the checkbox; combo series are read back in `c:order` (a series index is stable across save/reopen) |
| 2026-11-02 | minor | A timeline's range handles drag on the sheet: either end resizes the range, the band itself slides without changing its length, both snap to whole days and stay on the field's axis, one drag is one undo step and Esc restores it; the axis is scanned once per revision and cached. #8 → 4–9 h, beta ~73–132 h |
| 2026-10-30 | minor | A table slicer follows a table rename and a column-header rename (its caption too while it still shows the old name); `insert.slicer` applies the documented `caption`; a filter changed on the PivotTable mirrors onto a connected slicer when every connected report agrees and the labels are tiles. Timeline drag, calculated items and value/label filters remain in #8 |
| 2026-10-30 | major | A whole-column/row fill narrows to its own lines' content (one stray far cell used to make a `Ctrl+D` over two columns write 2.1M cells; soak seed 415 s → 5 s), `pasteSpecial`'s moved-cell lookup is a map (O(cells²) → linear); three time regressions with 10× budgets, and the measured scaling/memory recorded in gaps §2 |
| 2026-10-30 | minor | Chart style/colour parts kept byte-identically (chartex and classic); per-point label prefix proven not expressible and retired; #4 → 0–2 h, beta ~75–134 h |
| 2026-10-30 | trivial | Soak harness: per-seed time budget reported as `slow`, wall clock always printed, full capture file, `CELLA_FUZZ_REPLAY` |
| 2026-10-30 | minor | Table header names get one in-memory rule and the whole header row is reconciled after a structural edit, so the writer's repair can no longer rename a column behind the model's back |
| 2026-10-30 | minor | A spill that feeds its own source is `#CIRC!` with no values (the pass used to oscillate between two states and stop at its round cap, so neither answer was a fixed point), and a `#CIRC!` anchor is re-evaluated when an edit lands where it would spill. Bounded walk ≤4,096 formulas; two regressions |
| 2026-10-30 | major | Recalc correctness after the soak: a `u16` payload index in the cell store wrapped past 65,535 entries on a heavily rewritten row and aliased another cell's text (a **full** recalc caught it); plus circular self-reads marked in the same pass, discarded spills / defined-name readers / used-range readers re-evaluated, and `#SPILL!` after a used-range move. Five direct regressions |
| 2026-10-30 | minor | Remove Duplicates moves a legacy array with the compacted rows (or refuses when a row would cut it); `view.customViews` and `automate.recordActions` record the workbook-level state they write, so a full undo restores names and scripts. Five soak regressions landed as direct tests |
| 2026-10-30 | minor | Standard (ECMA-376) encryption written with the scheme selectable and remembered; verified by our reader, a from-the-spec Python reader and Excel opening the file; #7 → 7–16 h, beta ~77–136 h |
| 2026-10-30 | minor | Timeline date ranges modelled, written (`dateBetween`/`<selection>`) and filtering through the slicer path via `slicer.setRange`, with clamping; unmodellable states still kept raw; #8 → 6–11 h, beta ~79–139 h |
| 2026-10-30 | minor | Slicer/timeline widgets drawn and driven through commands (tiles, filter button, drag with `dx`/`dy`, arrow nudge, Delete, context menu, style submenu); #8 → 8–14 h, beta ~81–142 h |
| 2026-10-30 | minor | Chartex parts patched instead of regenerated, per-point data labels modelled/read/written/drawn/settable; #4 → 1–3 h, beta ~85–147 h |
| 2026-10-30 | minor | `.xls` validation, conditional formats, hyperlinks and frozen panes read from [MS-XLS], matched to the `.xlsx` reader; CF12 and BIFF5 refused with reasons; #7 → 9–19 h, beta ~86–150 h |
| 2026-10-30 | major | Text shaping wired into the grid (visual runs, Devanagari fallback, visual caret, shaped AutoFit) and into PDF export (cluster-exact `ToUnicode`); gate #5 met with a font-coverage caveat, #5 → 0–3 h, beta ~87–152 h |
| 2026-10-30 | minor | Slicers and timelines placed and wired per [MS-XLSX] and table slicers written (#8 → 12–19 h); a written widget is now listed, anchored and bound instead of merely stored |
| 2026-10-30 | major | Encryption hardened (OS CSPRNG, integrity HMAC verified on read, `Corrupted` distinguished, web refuses a password save) and the formula engine gained a 595-example documented oracle suite over 275 functions; gate #6 met with the oracle caveat, #7 down to 10–21 h, beta ~94–162 h |
| 2026-10-30 | major | Chart Format pane and object resize: the pane drives `chart.setAxis`/`setDataLabels`/`setErrorBars`/`formatPoint` with per-field Auto and shows the reason where a control cannot apply; charts, pictures, shapes and slicers resize from eight handles with Shift, a 20 pt minimum, Esc and one undo step per drag, and the size round-trips through XLSX. Gate #4 → 2–6 h, beta ~102–172 h |
| 2026-10-30 | minor | PivotTable slicers and timelines modelled (cache field, filtered pivots, item values and selected tiles, caption, style, column count, timeline unit, anchor), written once from the model and driven by six commands; a selection writes the field's `PivotFilter` and refreshes in one undo step, so it really filters and survives save/reopen. Unmodellable widget content stays byte-identical. Catalog 280/295, gate #8 → 14–22 h, beta ~104–176 h |
| 2026-10-30 | minor | Chart edits patch the kept chart part field by field (`chart_patch.rs`): only the changed element is rewritten, so unmodelled chart XML survives an edit; unmodelled kinds kept whole instead of dropped; secondary axis modelled, written, patched, drawn. Gate #4 → 4–9 h |
| 2026-10-29 | minor | M19 per-sheet save: worksheet XML deflates on a background worker as it is written, `write_zip` mixes raw/pre-deflated parts in order, wasm uses inline/sequential paths; 100M save **28.42 s / 1,814.3 MiB** (was 26.37 s / 6,049.8), 31.7M **3.48 s / 1,283.9 MiB**, byte-identical output; 273 xlsx / 423 engine tests |
| 2026-10-29 | minor | Measured save peak after S4a: 31.7M cells saves in **3.92 s / 1,655.8 MiB peak**, 100M cells in **26.37 s / 6,049.8 MiB peak** (`session_breakdown`, release, counting allocator). The remaining peak is every sheet's XML in `Out.parts` plus the archive; S4b (per-sheet release) is next |
| 2026-10-29 | minor | M19 writer ownership: `ZipOut::add` takes `Vec` parts, each moves into its deflate worker and is dropped there, zip64 is decided from a whole-archive bound before compression; output unchanged (37,153 bytes / `sha256 ae15eeb1…` pinned); 271 xlsx / 423 engine tests. Per-sheet release remains, after a measured save peak |
| 2026-10-29 | minor | M19 spill beside the document: document folder then temp, `CELLA_SPILL=temp|off`, UNC skip, sanitized name, Unix 0600 + unlink-after-open, Windows delete-on-close, write-failure latch and one warning when paging is unavailable; 104 model / 268 xlsx / 423 engine tests |
| 2026-10-29 | minor | M19 uncached save scan: `iter_scan`/`visit_scan` decode one band at a time without touching the page cache, and the XLSX writer uses it (cache stats unchanged, decodes = paged band count, byte-identical output); 97 model / 266 xlsx / 422 engine tests |
| 2026-10-29 | minor | M19 byte-budget page cache: 64 MiB default (`CELLA_PAGE_CACHE_MB` clamped 8–512), per-page-file sharing, decode-time heap charging with generation/`Weak` eviction, `PageCacheStats`, compaction-primed pages charged; 93 model / 422 engine tests; spill placement, save/scan and page-file rewrite remain |
| 2026-10-29 | minor | M20 mapped value writes complete: `set_values` streams through row-map runs with a run-merged parallel plan (1M values: 131→35 ms row insert, 116→33 ms column insert), `visit_packed` follows column runs (30.6→2.5–3.3 ns/cell), the owned/formula gate resolves a band once (9.5→0.84 ms/1M), and `diff_logical` is the map-independent diagnostic; 87 model / 422 engine tests |
| 2026-10-29 | minor | M20 page-aware compaction: O(1) identity early-out, page candidates from map gaps (never a full sweep), snapshot-safe page replacement, `document.compact` (noundo) and a `file.save` hook; 71 model / 422 engine tests; page-file rewrite/byte budget stay in M19 |
| 2026-10-29 | minor | M20 UI line geometry is cached per (document, revision, sheet): scrolling/selection/zoom reuse the `LineIndex` and outline axes, an edit or sheet switch rebuilds them; 26 targeted grid tests. 1M custom heights: clone 0.13 ms, insert/delete 0.013/0.007 ms (`linebench`) |
| 2026-10-29 | minor | M20 line metadata maps through physical ids: chunked `LineMap`, logical JSON/XLSX, inserts inherit and deletes drop entries, undo charges unshared chunks; 62 model / 419 engine / 265 xlsx tests; wave 0 and beta estimate narrow to 20–30 base / ~155–240 |
| 2026-10-29 | minor | M20 compaction at model level: `CellStore::compact` reclaims live orphan rows/columns and normalizes maps; 6 new model tests (52 total); page orphans and a save/idle caller remain |
| 2026-10-29 | major | Roadmap re-planned after M19/M20: current focus, execution queue, parallel plan, beta gate status and post-beta order set; large-workbook gate marked met and the old PR-queue wave folded into the gaps |
| 2026-10-28 | minor | Bulk edits scan blocked arrays once for the union of the changed blocks (Remove Duplicates 1M×10 91 → 12 s, recalc 80 s → 1.4 s); Sort 1M×10 3.2 s, Fill Down 1M rows 1.45 s; `data.sort`/`removeDuplicates`/`setValues` share a 12M-cell cap, 1M×20 refused in 1.3 s; `CellStore::style` fast path |
| 2026-10-28 | major | M20 row and column halves: `CellStore` keeps logical→physical `RowMap` and `ColMap`; inserts/deletes change maps instead of moving cells, gaps allocate physical keys on write, and reads/iteration/formulas/used range map. Row insert above 1M×20 3.7 ms / 35.8 ms commit, column insert 9.8 ms / 42.5 ms, 0 cells moved; formula rewrite and iteration stop walking every cell/empty row. Compaction, line metadata and mapped value writes remain |
| 2026-10-28 | major | M19 cold paging: completed bands are compressed into per-sheet `GPB1` page files, loaded on read through a 4,096-band LRU; the engine pages packages over 200 MB. 100M-cell export: 16.7 MiB live / 183.1 MiB peak / 729.5 MiB compressed pages (11.58 s open), digest unchanged; 31.7M report: 49.7 MiB live, 1.47 s open. Remaining: spill beside document, byte budget, save/scan decode |
| 2026-10-28 | minor | M19 step: a finished band drops its text pointer index and rebuilds it on the first edit; the 100M-cell export falls from 2,411 to 1,911 MiB live (texts 640 → 301 MiB, number-table slack returned), digest unchanged; a text past the u16 slots keeps its own slot |
| 2026-10-27 | minor | Independent formulas recalculate on up to eight threads (wave by wave, leaves only; arrays/volatile/iterative stay sequential): 100k end-to-end edit 65–75 → 20–25 ms, 1M calc 517–843 → 208–277 ms; parallel band value writes (4M cap); `Node::may_spill` and graph safety sets |
| 2026-10-27 | minor | The 100k-dependent edit gate is met single-threaded: 245 → 65–75 ms (full recalculation 281–289 → 134–147 ms) by reading parsed formulas and legacy ranges from the graph, one `Slot` per result (in-progress is an empty value), row-major `CellStore::set_values`, `Arc<RowExtras>` band copies, cached `Formula::expr_bytes` for undo accounting, a diff-first `check_arrays`, and single-cell/one-operator fast paths in the evaluator |
| 2026-10-27 | minor | The trust-track soak is closed: 500 seeds × 200 commands (100,000 commands, release, 49 min) are green. Reopening a file rebuilds spilled arrays from the anchor's `ref` and cached values (a contested area keeps its owner), F9 prefers real spill owners and lets a grow-back owner reclaim its cells, swallowed `#CIRC!` stays explicit, `_sc_*` view-state names are invisible to formulas, table filters and blocked legacy arrays round-trip, and Insert/Delete Cells refuses to cut a merge. The format's `#SPILL!`/`#CALC!`-as-`#VALUE!` cache is still to verify on a licensed Excel |
| 2026-10-26 | minor | M19's band stripes landed in `store.rs`: packing −10%, a range scan −27%, row headers 108 → 48 bytes; on the 118 MB report, open 1.55 → 1.28 s and the model 191 → 163 MiB, `cell_digest` unchanged |
| 2026-10-24 | major | Large-workbook plan: M17 zone maps, M18 vectorized kernels, M19 cold paging, M20 append-style edits, M21 Parquet/Arrow, M22 native format (undecided); baseline numbers from the 10-24 build |
| 2026-10-25 | minor | The band-stripe round is written down to the functions it changes, with its acceptance tests |
| 2026-10-25 | minor | `put_row` in one pass (packing 68 → 59 ns a cell, open 1.69 → 1.55 s) |
| 2026-10-26 | minor | M22 decided: deferred, with four measured triggers and one native container plus `.xlsx` import/export as the shape if one fires; the measurements behind it (1.37 s / 155 MiB for the report, 6.4 s for 100M cells, no row-cap case) are cited |
| 2026-10-26 | minor | M18 section gets the 100k-dependents measurement (223–251 ms an edit, 2.3 µs a formula) and the whole-column reference numbers (21.5 ms `SUM(A:A)` over a million cells, 0.0 ms on a ten-row used range) |
| 2026-10-26 | minor | 100 million cells measured: 2.4 GB of model on a unique-key export (24 B/cell) against ~490 MiB extrapolated at report density; the two per-band dictionaries are 1.3 GB of it and paging is still the answer. `packed_breakdown` stops counting the text and style dictionaries twice (the report measures 155 MiB of cells, not 163) |
| 2026-10-25 | minor | The zip container is written by us now, so the parts compress on several threads: deflate 1.76 → 1.18 s, a save 4.2 → 3.7 s, every part verified to unpack to the same bytes with Python's `zipfile` |
| 2026-10-25 | minor | Parallel sheet XML tried and reverted: the file was byte identical and the formatting 3× faster, but the serial walk that the shared-string table forces is 60% of the cost, so the second pass ate the gain |
| 2026-10-25 | minor | Save path measured: 2.25 s of XML and 1.76 s of deflate, with the two structural blockers (shared-string order, the zip writer) written down |
| 2026-10-25 | minor | `cell_probe` records where the decode's time is (band packing 68 ns a cell, mostly allocation), and two measured dead ends: dictionary memos and skipping compaction |
| 2026-10-25 | minor | Open path: a fast cell-reference parse, no row fitting when a workbook's styles cannot grow a row, and a hand-written row scanner (590 MiB/s against the general walker's 226) — a 118 MB report opens in 1.7 s instead of 4.1, the 1.28 GB one in 3.8 instead of 5.2 |
| 2026-10-24 | minor | `MAX`/`MIN` fold references (105 → 47 ms a million cells); a block no formula can change is built once a pass and shared, and text-key columns get an exact-match index: a full recalculation of the 1.28 GB report 8.5 → 3.7 s |
| 2026-10-24 | minor | Parquet export landed (M21's write half): 26M cells to 8.5 MB in ~2.6 s, verified against pyarrow |
| 2026-10-24 | minor | M17 re-scoped after measuring: whole-column references are already clipped, and `SUM`/`COUNT`/`AVERAGE` now fold the stored pages (154/286/414 → 52/50/53 ms a million cells); the layout cost behind the rest is written into M19 |
| 2026-10-11 | minor | PivotTable calculated fields landed |
| 2026-10-10 | minor | Current focus and M15 updated for the 10-10 merges |
| 2026-10-10 | minor | Added the alpha gate table (six core workflows; passes, stays alpha) |
| 2026-10-10 | major | Created: current focus, beta gates (~160–240 h), milestones moved from ROADMAP.md, post-beta ranking |
