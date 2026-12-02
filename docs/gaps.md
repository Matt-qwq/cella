# Gaps

> **Last reviewed:** 2026-12-01 · **Last updated:** 2026-12-01 · **Change:** 12-01: **§1's pinned corpus landed** — eighteen real-world
> workbooks pinned by commit and sha256, fetched and verified by `cargo xtask corpus --fetch`
> ([corpus.md](corpus.md)); what is left is running it where a network exists. 12-01: **the ranked list is on hold in favour of the feel
> round** — typing latency, IME composition, caret and selection semantics, font rendering and busy feedback
> ([feel.md](feel.md)); a crash, a lost file or a wrong number still outranks it. 12-01: **§5 — a PDF text item gets one face per run** (an item that mixes
> scripts is split by the face each run needs, and each run is shaped and drawn with its own face, so Han with
> Arabic, Cyrillic or Devanagari in one cell embeds and draws both; a document keeps up to four faces).
> 12-01: **§2 — the page file is folded back to its live pages**
> (a compaction appends the page it rewrote and keeps the old bytes, so a file that has lost most of its
> rows spends more disk on history than on the document; `document.compact` and the save hook now rewrite it
> when the dead bytes are at least the live ones — a million-row sheet that lost 700,000 rows went
> **18.5 → 5.5 MiB in 26 ms**, and the old file stays for the snapshots that still point into it). 12-01: **§2 — a whole-sheet Delete replaces the store instead of copying it** (Clear Contents over the used area collected every cell it meant to empty and wrote each back: **5.41 s** and a second copy of the cells on an 8,000 × 1,000 sheet of eight million cells; it now keeps only the blanks a format still needs and drops a plain store whole — **0.8 ms** wide, **10.3 ms** tall, **13.7 ms** under a bold style band — and the checkbox scan only runs when the workbook has a checkbox style). 11-30: **§4 — the date axis is editable** (`c:dateAx` modelled: `AxisOptions.date`, `base_time_unit` and the unit the major interval counts; read, written, renamed in place when a kept part is patched (`catAx` ↔ `dateAx` with every child kept), set from `chart.setAxis {dateAxis, majorTimeUnit}` and the Format pane's Date axis checkbox and Units list; the plot places its points by their dates, with ticks at the major unit and columns sized by the smallest gap, and **chart templates** (`.crtx`) save and apply, verified in Excel 16). 11-27: **§6 — every seed of the 11-27 soaks fixed (ten across the 200 × 200 and 300 × 200 runs), five defects**: a moved column re-bases its formulas, a full pass evicts only the cells an owner claims, a line edit on one sheet no longer moves another sheet's references, a spill reference reads its anchor, and an aggregate keeps reading a range after its first error (so a range that holds its own cell is `#CIRC!` even when an `#N/A` comes first). 11-27: **§6 the nine seeds of the 200 × 200 soak fixed, four defects** (`sheet.moveColumns` re-bases the formulas it moves; a full pass evicts only the cells the owner claims; a line edit on one sheet no longer moves another sheet's references — a `=SUM(J19:N25)` became `=SUM(J17:N23)`; a spill reference reads its anchor, so a chain made of one and its own anchor is circular for every member). Two of the findings reco... (line truncated to 2000 chars)

Every known shortfall against Excel, one entry each, ranked by user impact (what blocks someone
using Cella for real work first). This is the work list: pick from the top, check the open
PRs first (50 open on 2026-10-10; several already address entries here), and update the entry
when you land work. Estimates are Opus 5.5 agent-hours. Area detail lives in the linked parity
docs; the summary is in [target-app-parity.md](target-app-parity.md).

Kinds: **F** feature · **U** UI/UX · **FF** file format · **H** hardware · **L** localization ·
**P** performance · **S** stability.

## Current focus (2026-12-01): the feel round

**This list is on hold.** Everything below is a true shortfall against Excel and none of it is
withdrawn — but the next work is not here. It is what a user feels on every keystroke: typing
latency, IME composition, caret and selection semantics, font rendering, and the feedback a slow
command gives. That round has its own page, [feel.md](feel.md), its own ruler (`bench_feel`) and its
own budget (p95 ≤ 16 ms a keystroke). Nothing in this file is picked up before its five slices are
closed — except a defect that blocks a user (a crash, a lost file, a wrong number), which still
outranks any plan.

## Closed by the upstream-adoption round (2026-11-16)

Eighteen batches taken from `storytold/gridcraft` v0.19.1 (our fork diverged at v0.11.1). The
table below is what this closed; everything else in this file still stands.

| was open | now |
| --- | --- |
| a workbook's own data store was one string literal in one defined name — past Excel's 255-character literal and 8,192-unit formula limits, and XML-illegal characters were dropped on save | `_gc_<key>_<n>` chunks with an escape for XML-illegal characters; legacy `_sc_*` still read (B1) |
| "Set precision as displayed" was stored and round-tripped but never applied — a `fullPrecision="0"` file computed at full precision | the option rounds typed constants on entry and forces results to their cell's format on every pass (C1) |
| a deeply recursive formula could overflow the native stack, which aborts the process instead of panicking | nesting cap, work budget, LAMBDA fuel and call cap, 896 KiB stack guard: an error value (C2) |
| PivotTable Show Details on a hand-edited (stale) report returned **another cell's** records | refused with "refresh the PivotTable" (E7) |
| no Solver Sensitivity report; no saved Solver models | Sensitivity report (textbook-verified duals, allowables, reduced costs) and `data.solver{Save,Load,Reset}Model` (E7) |
| no WordArt | `insert.wordArt`/`wordArt.set`, ten presets, in-place edit, xlsx round trip (W9) |
| no chart data tables | `c:dTable` modelled, drawn under column/bar/line/area charts (H13) |
| no macro recording, running or trust policy | recorder, runner with one undo step per run and rollback on a failed step, trust policy, `macro.debug` (M11) |
| no form controls | buttons, sliders and spin buttons modelled, round-tripped as ctrlProps + AlternateContent + VML, painted and clickable (C12) |
| the JSON workbook was a raw dump of the live model: a rename changed the format and unknown fields were lost | versioned envelope with retained unknown fields and read caps (J8) |
| every window on a document shared one selection and one active sheet | one view per window (N15) |
| no undo grouping | `group_begin`/`group_end`/`group_rollback`, Undo/Redo refused inside a group (E10) |
| view/outline settings silently reset on open+save (`workbookView` flags, `tabRatio`, `filterPrivacy`, `refMode`, `outlinePr`, `readingOrder`) | all modelled and written back (X1) |
| pre-dynamic-array formulas evaluated as if they were dynamic; Google Sheets exports kept their `__xludf.DUMMYFUNCTION` wrapper | legacy implicit intersection applied on read; the wrapper unwrapped when every function inside is known (X2) |
| numbers had no reference corpus, so rendering divergences were invisible; `B1`/`B2` codes were leniently ignored | 707 upstream golden cases byte-identical, Hijri `B2`, invalid codes rejected (F17) |
| statistics/mathematics, financial and engineering functions were shallower than upstream's (MOD, GCD/LCM, MINVERSE, distributions, LINEST, PMT family, base conversions…) | ported with their Excel-observed tests; `ECMA.CEILING` added (F16, F18) |
| twelve small command ids were missing (`range.move`, `selection.nextCorner`, `formulas.pasteName`/`traceError`, `pivot.options`, `data.outlineSettings`, four `view.show*`, `window.list`) | added, and `formulas.*` now refuses to edit the store's own `_gc_*` chunks (E6) |

Deliberately not taken: `craft-gridcraft-format` and the craftrules shared crates (our own envelope
instead), upstream's `.xls` reader (ours reads charts, shapes, comments, CF, hyperlinks and freeze
panes; theirs does not), its chart writer (we patch unmodelled options through instead of
regenerating), equations on `ratex` (**owner's decision**) and Python cells with `crates/sandbox`
(**owner's decision** — the project has "PY out of scope" recorded).

## Beta blockers

No alpha blockers: every core workflow passes the [alpha gate](roadmap.md#alpha-gate).


### 1. XLSX proven on a local real-world corpus; the pinned corpus remains (FF)
- **Landed (12-01): the pinned corpus.** A local folder of 3,199 workbooks proved the reader once
  (11-03, below) but could not be shared or re-run; `corpus/pinned.txt` now pins **eighteen real-world
  workbooks** from Apache POI's test data by **commit** (the bytes cannot move under a tag) and by
  byte count and sha256 each — a file that does not match is refused rather than tested.
  `cargo xtask corpus --fetch` downloads them (through the system proxy on Windows, where curl sees
  none), verifies every hash and runs the normal corpus: **18 opened, 0 failed, 0 warnings, 18
  save/reopen with zero mismatches**, one file per feature area (pivot, charts, chart sheet,
  conditional formats, tables, validation, comments, dates, hyperlinks, 50,000 merges, shared
  formulas, inline strings, styles, a text box, unicode sheet names, reordered sheets, matrix
  formulas). Apache-2.0, fetched at run time and never committed. [`docs/corpus.md`](corpus.md); the
  manifest has its own test (a path, a short hash, an http prefix or an empty corpus is refused).
- **Landed (12-02): Excel opens what Cella saved, and the run says so.** `--keep <dir>` keeps each
  saved copy under the workbook's own name with a `saved-copies.tsv` of the pairs, and `--excel` opens
  **both files of every pair** in Excel 16 — the published file first as the control — so a file Excel
  already refused cannot be blamed on the writer. With `DisplayAlerts` off, a file that needs repair
  raises a COM error instead of a prompt, so no dialog and no human are involved. Result on the pinned
  corpus (2026-12-02): **17 opened, and the one refusal (`123233_charts.xlsx`) is a file Excel refuses as
  published too.** The check immediately paid for itself: it found that a **chart sheet** was saved with
  a `xdr:graphicFrame` missing its required `xdr:xfrm`, and Excel refused the whole package rather than
  repairing it (`b319560`); `WithChartSheet.xlsx` now opens with its 7 sheets. Run:
  `cargo xtask corpus <dir> --all --keep <out> --excel`.
- **Still missing:** running it in CI. `cargo xtask ci` stays offline — the corpus run is its own
  command in the release checklist, and the CI environment still has to be given a network for it (and
  Excel, for the `--excel` half, which stays a local pre-release run).
- **Landed 11-02 (Excel half):** the owner activated **Excel 16**, and [`cargo xtask oracle`](oracle.md)
  now opens every fixture in Excel as well as WPS: it refreshes every PivotTable, recalculates,
  saves a copy and reads it back, comparing every cell, format, merge, table, CF/DV/chart count
  and defined name with the model. **All five fixtures pass in both applications** — no repair
  prompt, no lost content — including a PivotTable with a grouped numeric field, a value filter
  and a slicer. The probe tolerates only Excel's own localized PivotTable chrome (`Row Labels`,
  `Grand Total`) because Excel re-renders those in its UI language.
- **Landed 11-03 (the real-world corpus run):** a local 9.6 GB synced work folder with 3,199
  workbooks was run through `cargo xtask corpus`: **3,084 readable workbooks opened, no reader
  failure on a valid file, and 635 save → reopen cycles with zero digest mismatches** (the digest
  now covers values, formula text, styles, merges, comments, links, validation/conditional-format
  ranges, tables, names, charts, shapes and pictures). **Excel 16 reopened Cella's copies and
  found them identical**: 12 files compared every formula and constant, 4 more (in-cell picture,
  comments, external links, a 3.4M-cell workbook) matched sheet names/used ranges/cells, and all 37
  readable `.xls` files converted and compared equal in content (one differs only in
  formatting-only columns, exactly as Excel's own `.xls`→`.xlsx` conversion does). The 115 failures
  were 4 invalid/truncated files (openpyxl also refuses them) and 111 password-protected files; 449
  cloud-only placeholders were skipped. Details: `plan/corpus-run-2026-11-03.md` (local).
- **Still missing:** the pinned corpus as a durable, shareable artefact for CI (the repo records no
  corpus URL, and `storytold/craftrules` is private). The run is one command:
  `cargo xtask corpus <dir> [--recursive] [--all] [--keep <dir>]` opens every workbook, prints each
  warning/error, saves/reopens (one in five by default), compares the digest and reads the copy back
  through openpyxl, never writing into the directory; `--keep` keeps the saved copies and a
  `saved-copies.tsv` for an Excel-side check (see [oracle.md](oracle.md#the-corpus-run)). The
  owner's remaining manual checks are [excel-checks.md](excel-checks.md) #7/#8/#10.
- **Impact:** the main format; a repair prompt or silent loss destroys trust.
- **Estimate:** 0–1 h to pin a corpus for CI; the proof itself is met. [file-format-parity.md](file-format-parity.md)

### 2. Large workbooks: what remains of the open/save problem (P, H)
- **Landed (10-24):** the read path streams a worksheet as it decompresses, decodes windows on
  eight threads, packs row bands inside those threads (`BandBatch`), and inflates the next window
  while the last decodes; the write path walks the store once and compresses at level 3. The 118 MB
  report of 31,709,565 cells now opens in 4.1 s (6.1 s on the desktop) at 549 MB of working set and
  saves in 10.8 s; the 1.28 GB report opens in 5.2 s at 569 MB.
- **Landed (10-26):** the store's rows are band-level stripes now (bitmaps, kinds, payloads and
  styles one vector a band with a slice a row) instead of four vectors a row: a range scan costs
  2.9 ns a cell instead of 3.9, packing is 10% cheaper, and the 118 MB report opens in 1.37 s
  holding 155 MiB of cells (191 MiB), digest unchanged; details and the A/B in
  [`roadmap.md`](roadmap.md#m19--cold-paging--6090-h). The 163 MiB first reported was the
  breakdown counting the text and style dictionaries twice, now fixed.
- **Measured (10-26) at 100 million cells:** a 551 MiB, 10-sheet export opens in 6.4 s and holds
  2.4 GB (24 B/cell); its per-band dictionaries are 1.3 GB of that, because every id and amount is
  distinct. Report-shaped data at the same count extrapolates to ~490 MiB. So the M19 acceptance
  (≤ 600 MB) holds at report density and paging is what the unique-key export needs.
- **Landed (10-27): the 100k-dependent edit gate.** An edit of A1 with 100,000 `=$A$1*2` cells costs
  **65–75 ms** against the 100 ms gate (was 245 ms; a full recalculation of the same sheet fell from
  281–289 to 134–147 ms), single-threaded, 0.65–0.75 µs a formula. The pass reads parsed formulas and
  legacy array ranges from the dependency graph instead of rebuilding 100k cells, keeps one `Slot`
  per result (in-progress is an empty value), writes values row-major through
  `CellStore::set_values`, shares each row's `Arc<RowExtras>` in a band copied for undo, charges undo
  from a cached `Formula::expr_bytes`, diffs before looking for legacy array anchors, and reads a
  single-cell reference without an area vector. Details and the phase split in
  [`roadmap.md`](roadmap.md#m18--vectorized-aggregation-kernels--3045-h).
- **Landed (10-27, second round): multi-threaded recalculation of independent formulas.** A pass now
  evaluates its leaves in up to eight shards (one expression/result map each), writes them in row
  order, and repeats for the next layer (up to 16 waves); a whole-column precedent, a dynamic or
  array formula in the dirty set, or iterative calculation keeps the pass sequential, and a spill or
  cycle rolls the parallel results back. `CellStore::set_values` clones touched bands in workers for
  large batches. An edit of A1 with 100,000 `=$A$1*2` cells is **20–25 ms** end to end (was 65–75),
  200k is ~35–42 ms, 500k ~100–132 ms and 1M ~208–277 ms in `_gridcraft-bench/calcbench`; the 100k
  full recalculation is 89–114 ms. Details in [`roadmap.md`](roadmap.md#m18--vectorized-aggregation-kernels--3045-h).
- **Landed (10-28): bulk edits and whole-sheet data commands.** `Calc::cells_changed` used to scan
  a 64×64 block for blocked arrays **per changed cell**; a 10M-cell Remove Duplicates therefore did
  ~40 billion block visits. It now scans the union of the changed blocks once (or keeps the per-cell
  scan when the changed cells are scattered), and the same 10M-cell Remove Duplicates fell from
  **91 s to 12 s** (1M×3: 15.4 → 5.3 s); its recalculation phase went from ~80 s to 1.4 s. Sort on
  the same 1M×10 sheet is **3.2 s** (recalculation 0.02 s) and Fill Down on 1M rows **1.45 s**.
  `data.sort`, `data.removeDuplicates` and `range.setValues` share a **12M-cell cap** (1M×10 fits;
  1M×20 is refused in 1.3 s with a clear error), and `CellStore::style`/Remove Duplicates parse a
  style's number format once rather than once a cell.
- **Landed (10-28): the per-band text index goes away when a band is finished.** The sorted
  pointer→slot index is only needed while cells are being added, so `Band::finish` drops it and the
  first edit rebuilds it; a completed band keeps one `Arc<str>` per distinct text. The 100M-cell
  unique-key export drops from 2,411 to **1,911 MiB** live (texts 640 → 301 MiB; number tables 679 → 519 MiB), digest unchanged.
- **Landed (10-28): cold paging.** Completed bands are compressed into per-sheet `GPB1` page files
  (zlib, fast) and read back through a 4,096-band LRU; the engine pages packages over 200 MB, so the
  55 MB 1M×10 sheet stays live. The 100M-cell export opens with **16.7 MiB live and 183.1 MiB peak**
  (was 1.91 GB live) and 729.5 MiB of compressed pages on disk; its digest is cell-for-cell the same
  with and without paging. The 31.7M report stays live at 49.7 MiB and opens in 1.47 s. Page files
  are removed with the store; a corrupt or truncated page is refused.
- **Landed (10-28): row inserts/deletes are a logical→physical map.** `CellStore::shift_rows`
  changes a segment list instead of moving cells; a gap row gets a fresh physical key when written,
  and reads/iteration/used range/formulas map through. Insert one row above a 1M×20 sheet is
  **3.7 ms command / 35.8 ms commit**, with no cell moved. The formula rewrite no longer walks every
  cell to find none (it reads the store's formula side tables), and iteration skips empty bands.
- **Landed (10-28): the column sibling.** `ColMap` materializes only the used width, allocates a
  fresh physical column for a written insert (or reuses a deleted one), and maps reads/iteration/
  formulas/used range. A column insert at A in the same 1M×20 sheet is **9.8 ms / 42.5 ms commit**,
  no cell moved. Save/reopen tests cover both axes; column-mapped value writes take the
  value-at-a-time path.
- **Landed (10-29): row/column line metadata is a physical-id map too.** `Sheet.rows`/`cols` are a
  `LineMap`: the store's logical→physical runs with the entries in 128-line `Arc` chunks. A row or
  column insert/delete moves runs instead of reindexing every custom height, hidden line or
  outline entry, an undo snapshot shares untouched chunks, and JSON/XLSX still store logical lines.
  Insert inheritance, delete, undo and a mapped-sheet XLSX round trip are covered (model 62,
  engine 419, xlsx 265 tests). The UI also caches the derived `LineIndex`/outline axes per
  `(document, revision, sheet)`, so a 1M-custom-height sheet no longer rebuilds them every frame.
- **Landed 10-29: per-sheet save.** Worksheet XML deflates on a background worker as each sheet
  is written; the archive mixes raw/pre-deflated parts in order, and wasm uses inline/sequential
  paths. The 100M-cell save now peaks at **1,814.3 MiB in 28.42 s** (was 6,049.8 MiB / 26.37 s),
  and `real_117m` at 1,283.9 MiB in 3.48 s; output hashes are unchanged. Only the deferred
  page-file rewrite and post-beta streaming save remain.
- **Landed (10-29): writer ownership.** `ZipOut::add` takes each part `Vec` instead of copying it,
  `write_zip` moves each part into its deflate worker and drops it there, and the zip64 decision is
  taken before compression from a whole-archive bound. Output is byte-identical (37,153 bytes pinned
  by test); a worker panic fails the save instead of writing an empty part. The writer still holds
  every sheet's XML until layout, so per-sheet release (S4b) remains.
- **Landed (10-29): spill beside the document.** A paging read creates the page file in the
  document's folder (temp fallback), with `CELLA_SPILL=temp|off`, a UNC skip, a sanitized name,
  Unix 0600 + unlink-after-open and Windows delete-on-close. A write failure latches spilling off
  while existing pages stay readable; no file means the workbook opens live with one warning.
- **Landed (10-29): byte-budget page cache and uncached save scan.** The decoded-band cache is
  64 MiB by default (`CELLA_PAGE_CACHE_MB` clamped 8–512), shared per page file, charged at
  decode with generation/`Weak` eviction and `PageCacheStats`. `iter_scan`/`visit_scan` decode one
  band at a time without touching it, and the XLSX writer uses that path: a save leaves the
  viewport's cache exactly unchanged and no longer collects a 16k-wide band.
- **Landed (10-29): mapped value writes and packed folds.** `set_values` streams through the row
  map's logical runs and keeps a run-merged parallel plan; 1M values after a row insert write in
  **35 ms** (was 131–135), after a column insert 33 ms (was 116–142). `visit_packed` follows the
  column map's runs, so a dense block is **2.5–3.3 ns/cell** (was 30.6), and the owned/formula gate
  resolves a band once (1M paged rows 0.84 ms, was 9.5). `diff` keeps its documented physical
  contract; `diff_logical` is the O(cells) map-independent diagnostic for tests/fuzz.
- **Landed (11-13): the per-frame and per-cell work.** `CellStore::used_range` is cached (a
  1M-row call was **6.5 ms** and sized both scrollbars every repaint; now 10 ns, grown on write and
  re-walked only when a mutation can shrink it). Conditional-format statistics, chart drawings (with
  the hit regions the click test reads) and sparkline paths live on the grid state keyed by
  (document uid, revision, sheet) and are dropped on any edit — grid paint on a 100k-row data bar
  falls **10.7 → 1.4 ms/frame**. A defined name that stands for cells is a precedent rather than a
  dynamic reference, so an unrelated edit no longer re-seeds every formula that mentions one
  (100k-row name column: **100,000 cells/158 ms → 1 cell/5 µs**), and `Evaluator::name` reads the
  same `NameCache` instead of scanning and re-parsing per cell (**100k evaluations 117 → 76 ms**, at
  parity with the reference written inline: 31 vs 35 ms per 100k-cell edit). `check_arrays` asks
  the store whether the sheet holds a multi-cell array instead of diffing it (**1M-row keystroke
  4.6 → 0.9 ms**). A rebuild hands each formula the tree it parsed back to its cell, and a save
  writes a formula whose file spelling is its own text without rebuilding it (**200k formula cells:
  12 % of a save**, bytes identical). No behaviour change; the engine suite is green again (a stale
  `custom_filter_blanks` had been reading the pre-bitmap hidden flag since `d2c55e7a`).
- **Landed (11-17): a session reports its live heap by part.** `CellStore::memory` → `StoreMemory`
  (bands, stripes, value dictionaries, texts, row extras, formula text and trees, arrays, page
  cache), `Graph::memory`/`Calc::memory` → nodes, areas, the dependents map and its long lists,
  spills, cycles and the name cache, and `Session::memory_report` adding the workbook and the
  history stacks; `crates/engine/examples/memory.rs` prints the table (<1 s at 1M rows) and
  `total == Σ parts` is a test in each crate. The reference workbook (1M × 6, 2M formulas) holds
  **2.56 GB live**: cells 1.27 GB (formula trees 768 MB, text + `Formula` 165 MB, row side tables
  144 MB), the graph 516 MB, the undo stack 738 MB, the journal 42 MB; **1.84 GB reopened**. The
  same change made `Band::heap_bytes` the page cache's decoded-band charge, which had under-counted
  a band (two text-dictionary vectors, overflow vectors, `len` vs `capacity`).
- **Landed (11-17): the precedent index is per sheet and a one-to-one pair.** The 5M-entry
  `Key → Deps` map was the graph's cost — 478.2 MB, 95.6 B an entry, every entry `Deps::One`: it is
  now one table per sheet keyed by `CellRef`, a bare pair for the cell exactly one formula reads, a
  `Vec` from the second on, plus a separate cross-sheet table — **142.6 MB, 28.5 B an entry**.
  `fill.formulas` 3.61–3.85 → 3.13–3.21 s and `fill.chained` 5.24–5.55 → 4.35–4.63 s (a stashed
  same-binary A/B); `rebuild.graph` and `edit.recalc` flat, 154 calc tests green. A sorted arena
  would have been 80 MB and was rejected: a fill inserts out of order, so every insert would
  memmove a megabyte-long tail.
- **Landed (11-17): worksheet rows are built in parallel windows.** The shared string table is
  filled by a pre-pass over row windows in the file's first-use order, then `<sheetData>` is built
  in parallel windows concatenated in row order; per-sheet part numbering and `Out` mutations stay
  serial and in sheet order. The XML build fell from **91 % to 46–49 %** of a save: **save 3.7 →
  2.45 s** at 1M rows, 356 → 211 ms at 100k, package bytes identical (the golden 37,185 B, and a
  test compares 1/2/8 windows on the whole package).
- **Landed (11-17, second wave): formula shape sharing.** A formula's *shape* is its tree with every
  relative reference stored as an offset from the formula's cell, interned once per workbook (keyed
  by the R1C1 print, `Weak` entries) while the cell keeps its exact A1 text (`crates/formula/src/shape.rs`,
  `Formula.shape`, `Reference::range_at`). The evaluator carries the cell it evaluates for, the
  dependency walk and `may_return_array` take a base, the reader interns per read chunk, and fill,
  copy, paste, sort and `edit.autoFill` reuse the `Arc` and print the cell's text: **2M formulas hold
  3 shapes**, a 1M-row autofill costs **0 parses**, trees **768 → 12 MB**, and the workbook went
  **2.90 → 1.17 GB** live (reopened 0.95 GB) once the old per-cell tree was deleted (`Formula`
  72 → 56 → 48 B, `calc::Node` 24 → 16 B). Every scenario improved: save 3.7 → 1.97 s, open
  5.4–5.6 → 4.08 s, fill formulas 2.8 → 2.15 s, recalc 2.3 → 1.81 s, sort 7.9 → 6.85 s, graph
  rebuild 1.7 → 1.25 s. The fuzz's new master invariant (`text == print(expr_at(at))`) caught a real
  bug (a shape anchored at its original cell after a row insert), and three speed regressions found
  by re-measuring the merged tree (a per-evaluation resolve, a save analysing a resolved tree per
  formula, a legacy-`@` analysis per cell) were fixed before recording.
- **Landed (11-17, second wave): the graph's nodes and areas pack.** Node 41 → 33 B a slot (the flag
  byte inside the run's length word, an over-long run unconstructable), the area arena 24 → 20 B
  internally and trimmed to `len + len/4` at the graph's quiescent points: nodes 172.0 → 138.4 MB,
  areas 201.3 → 125.0 MB, `edit.recalc` 2.31 → 1.68 s.
- **Landed (11-17, second wave): the undo step that the budget would drop is kept compressed.** Not a
  byte reduction at 1M (the budget keeps one newest entry, and compressing it turns a 23 ms undo into
  4.99 s, measured), but at 100k rows a depth of **4 → 15 for +13 % bytes**, behind a cost gate
  (`≤ 600 bands`, ≈60 ms of encode) so a refusal costs nothing (`CellStore::spill_retained_against`).
- **Landed (11-17, third wave): a structural edit rewrites once per shape.** `rewrite_all_formulas`
  is now one tree rewrite per (shape, side of the edit) plus a print per changed cell, with a per-cell
  fallback only where a relative reference straddles the edit or a span has one `$` end on the edited
  axis (the design's own `SUM($G$2:G2)` family); `sheet.rename`, `delete_sheet`,
  `formulas.renameName` and `table.rename` go through the same `rewrite_shapes`. Insert a row above
  2M formulas **8.29 → 3.97 s**, delete **8.61 → 3.59 s**, rename a sheet over a 1M-formula column
  **8.58 → 4.86 s**; sort unchanged (it was already shape-level). Proven by a 14-formula × 14-edit
  suite that strips every shape and asserts the two saved packages are **byte identical**, and a
  20k-case proof that the shape-level adjust equals the per-cell one.
- **Landed (11-17, third wave): the graph's node table is per sheet and `CellRef`-keyed** (33 → 25 B
  a slot, `Node` 16 B; a values-only sheet takes no table at all): nodes 138.4 → **104.9 MB**, total
  1.169 → **1.1359 GB**. Ratchet: ≤ 26 B a slot.
- **Landed (11-17, third wave): an undo restores a paged store.** A spilled step records the cells
  `Calc::restore` would have to re-insert (`formula_delta` at spill time), so undo hands back the
  page file instead of decoding it: `edit.undo` 26 ms with **0 pages decoded**, history 241.6 →
  131.9 MB *when it applies*. At 1M the cost gate refuses (the unfitting part is ~10,400 bands ≈ 1 s
  of encode inside the edit — measured at +35 % on `fill.chained`, +40 % on `edit.recalc`), so the
  step stays live and the charge is unchanged; the path is proved by a forced-spill test (paged
  workbook, `last_recalc_cells == 0`, byte-identical save, a sort afterwards not pathological). A sort
  of a paged store used to read a permutation band by band (minutes at 1M) and now takes the sheet
  back into memory first; an audit found every other bulk command band-ordered.
- **Measured 11-17, what is left of the memory bill:** formula text 133.4 MB (the file spelling, the
  JSON envelope, the formula bar and the save's fast path — kept by design; 24 B of struct a formula
  is what remains of the per-cell cost); graph nodes 138.4 MB (a per-sheet node table would take it
  to ≈105 MB and changes 13 call sites) and the area arena 125.0 MB (at 1.25× live by construction);
  the undo stack 241.6 MB *charged* (its own heap is a fraction of that; at 1M the structural answer
  is restoring into a paged store — attach the page file and let the byte-budget page cache decode
  bands on demand — not attempted); the row side table is 72.0 MB (it was 144.0 — the rare part
  boxed and the formula vector sized exactly); the journal's 42 MB of replayed bulk edits (a single huge
  parameter is boxed to a marker now, so the 94 MB base64 case is gone); and a structural
  edit still prints every moved cell's text (S5's floor: one print per moved cell); and the undo of a
  workbook *opened* paged (>200 MiB file) still walks the bands, because such a step never records a
  delta.
- **Landed (11-18): the chained edit, 9-10 % faster** - the last engine cost with a clear shape.
  Two changes, each tested beside the code: the closure's fast path and its generic array path share
  one scalar implementation, and a chained fill keeps eight links in a stack array (`INLINE_CHAIN`)
  instead of a per-formula frame; and the closure pass probes each cell once - the empty-table checks
  hoisted per pass, `SeenCells` bitmaps sized once, a `Vec` with a head index for the queue, no
  per-formula frame in `calculate_at`, and `legacy_of` short-circuited (a bitmap-doubling regression
  of its own was caught by the fuzz and fixed). On the 70 MB reference workbook's edit (999,999
  chained formulas) **0.85/0.83 -> 0.75/0.77 s**, two runs each side of a same-binary A/B; profile
  after: closure 164 ms, eval 408 ms, write 63 ms. Priced and deferred: a value-slot/write-back merge
  (est. -60-100 ms), a dense slot index (-30-40 ms), and for the 2.4x gap to Excel, bytecode
  linearisation (a rewrite of `eval.rs` and `eval/*.rs`).
- **Landed (11-18, round 24): the chained edit 893 -> 646 ms** in the gate's harness, two steps: a
  **dense slot index** (a pass's cells looked up by arithmetic in a per-sheet box table, hash
  fallback when they do not fill their box — 893 -> 665/692 ms, the ~200 ms four million hash probes
  cost) and a **chain run** (a column of running totals accumulated in one loop through the same
  `binary_values` kernel; 999,999 of the edit's 1,000,001 formulas take it, eval 218 -> 179 ms,
  command 712 -> 646 ms). Both same-binary A/Bs, best of three, two runs each side. Iterative
  calculation and any shape with `$`, a name or a function keep the general path; a cycle test holds
  the two to the same values. The chain run measured three times larger in a dev build — the lesson
  (a shortcut that removes work release already removed only shows its real size in release) is in
  `performance.md`. What is left of this edit: closure ~190 ms (1M dependents probes), write-back
  ~70 ms, eval ~179 ms.
- **Landed (11-18): the closure's hash probe is gone — 232.9 -> 27.4 ms at 1M** (same binary,
  the gate harness's `edit.recalc`, 1,000,001 dirty cells; the command 1.25 s -> 539 ms). The retry
  of the reverted dense single-precedent table keeps the maintenance and the sparse fallback and
  rewrites growth: a per-sheet box of `CellRef -> CellRef` slots with an explicit `capacity`, grown
  by **copying once a doubling** of that capacity (never per line), while a cell the box refuses keeps
  the hash entry and one batch in `settle` — **at most one pass over a sheet's entries per command**
  — takes them into the box when the box around all of them is worth its cells. Two measurements
  shaped it: the box refuses a cell more than twice the budget away (that refusal is the whole of the
  last attempt's O(n²)), and a batch rebuild is allowed the cells of the box it replaces, so a sheet
  whose precedents arrive a column at a time keeps its index instead of dumping 5M entries back into
  the hash. 100k `fill.formulas` **155-171 ms** (was 164), 1M **1.30 s**; a 100k link test asserts
  the copy count, not a stopwatch. Memory: two cells a dependent at rest (16 B against ~17 B a hash
  entry), a 16M-cell ceiling a sheet.
- **Landed (11-18, second wave): 646 -> 460 ms.** The slot-table build **66-74 -> 40-47 ms** (a slot
  borrows its shape from the graph instead of cloning an `Arc` a cell, one `Vec<Entry>` instead of
  two parallel vectors, and one sheet-table probe a sheet run instead of a `graph.node` probe a
  cell) and the closure **190 -> 27 ms** (the single-precedent dependents table: 84 % of the phase
  was one hash probe a cell on a cold 34 MB table). `edit.recalc` at 1M **589/596 -> 465/460 ms**,
  and from the start of the round **893 -> 460 ms (-48 %)**. The dependents box was built twice: the
  first attempt copied the box once per new precedent and took a 100k `fill.formulas` to 37.96 s;
  the kept one copies once a doubling of an explicit capacity and is accepted against **100k 154 ms**
  and **1M 1.27/1.28 s**. What is left of the edit: eval 179 ms (chain run), write 70 ms.
- **Landed (11-18, third wave): 460 -> 406-421 ms.** `Sheet::value` rebuilt a `Cell` per read (an
  `Arc<Band>` and an `Arc<Formula>` cloned and dropped — four atomics, a million times for the
  chain's second operand); a value-only path borrows a live band's packed row instead and a paged
  band still decodes. eval **179 -> 116-118 ms**, the command **465/460 -> 421/406 ms**, the fills
  unchanged. The grid paints through the same read, so the display path pays less too. From the
  start of the round: **893 -> 406 ms (-55 %)** against Excel's 0.31 s for the same edit.
- **Landed (11-18, fourth wave): the write-back, 70 -> 45-50 ms.** The pass cloned its results into a
  second list (two temporaries, 48 MB at 1M, a million `Value` clones) before the store saw them;
  it now feeds a batch it owns and reuses, moving each value out of its slot. `edit.recalc`
  **421/406 -> 407/390 ms**. From the start of the round: **893 -> 390-407 ms (-56 %)**, against
  Excel's 0.31 s for the same edit. The store's order check measured 0.55-0.68 ms and stays.
- **The memory line closed at 0.884 GB on 11-18** (from 1.14 GB at the end of 11-17): row side
  tables 144 -> 72 MB, the band's number index 66 -> 33 MB, the journal 42 -> 15 MB; the audits of
  the calc graph's three tables and of the one undo step found structure, not slack, and changed
  nothing. Measured against Excel 16 and WPS 12.1 on the same 70 MB file, with the idle window
  identified as the one part buying nothing (246 MB; **OpenGL was the Windows default** from 11-18 for
  183 MB, 183 MB lighter at the same 144 Hz — until 11-26, when that driver crashed a session; §74).
- **Landed (11-20, round 26): the evaluator is measured, not guessed at anymore.** Per-shape
  **bytecode** was built (compile once per shape, a slot-stack interpreter, every opcode the same
  kernel the tree uses) and equivalence-proven both ways — and sign-tested a **no-win** (−10 %,
  0/8): the per-cell cost is kernel-bound (Host reads and `binary_values`), not traversal-bound,
  so changing the traversal cannot pay. A monomorphized `Host` measured the trait boundary at
  ≤5 ns a cell and reverted with it; comparing at `Sheet::value` to skip unchanged writes costs
  more than the band copy it saves. What the attribution did find: **evicting an undo step freed a
  ~148 MB snapshot inside the edit (120–180 ms of pure destructor)**, so an evicted step now hands
  back to a bounded pending-release queue that later cheap commands drain — the built-case edit
  **778 → 544 ms (−30 %, 8/8 pairs, p=0.0039)**, the gate's aggregate 1M 443 ms; `edit.recalc`
  is unchanged (its scenario pays the eviction in an earlier command). The refuted bytecode stays
  off the default on the branch (`perf/p1-evaluator`, `CELLA_EVAL=bytecode`) with its two-way
  equivalence suite. The remaining measured pools: the model's pricing walk (17–34 ms a command,
  `retained_bytes_against`), the 2M-dirty closure (217–231 ms), and the model store's read/write
  kernel — the old "bytecode linearisation closes the gap to Excel" pricing is withdrawn.
- **Landed (11-21, round 27): three knives, each certified on an idle machine** (eight-pair
  interleaved sign test; `plan/ab-r27-*.csv`). The closure's per-sheet box took the **second**
  dependent of a precedent two formulas read, which used to fall into the hash `many` list and pay
  a cold probe a cell: the 2M-dirty edit **866 → 707 ms (−18.35 %, 8/8, p = 0.0039)**. A `Band`
  now carries a 24-byte copy tag so a snapshot's retained price skips the per-row walk when the
  band provably holds the same rows, with the tag's bytes subtracted from the stripe count so the
  charge and every eviction decision are byte-identical: **−7.23 % built (7/8)**. And the store
  compares the packed row before copying a band (all four write paths), finds a row with one bit
  probe instead of a search over 48-byte headers, and stops double-probing in `set`: **−20.08 %
  built (8/8), −21.40 % reopened (7/8)**; the same-process model A/B moved `value()` 82.6 →
  38.4 ns and `set` 203.8 → 126.1 ns/cell. The same knife was certified on the workload a person
  waits on: **a 6M-cell paste 2,011 → 1,300 ms (−35.36 %, 8/8, p = 0.0039, t = −21.65)** in its
  own paired gate (`plan/bench/ab_paste.ps1`, `crates/engine/examples/paste_bench.rs`; the
  baseline side needed that one example file replayed onto `90c4781` because the harness is new).
  Gate 25/25 after the merge.
- **Measured (11-22, round 35): the close-out, and the one operation where the gap is 16x.** The gate
  is **29/29** on an idle machine (1M: `edit.recalc` 544 ms, `sort.formulas` 2.53 s, `save.xlsx`
  1.80 s, `open.xlsx` 2.83 s; `mem_drift` flat within 0.13 %). Round 34's save cost, A/B on the same
  machine a commit apart (`save_bench`, best of six, three runs a side): **1.59 → 1.63 s, +2.5 %**.
  **F9 on the 70 MB file, against Excel for the first time**: Cella `formulas.calculateNow`
  **1.05 s** (1.03–1.07) against Excel `CalculateFull` **0.064 s** (0.062–0.082) — **16x** — and
  **0.71 s of our 1.05 s is the dependency-graph rebuild** (`rebuild.graph` at 1M in the same gate;
  `formulas.calculateNow` rebuilds before it evaluates), so the **evaluation proper is ~0.34 s
  (≈5x)**. Excel keeps its tree across a recalculation. The old "full recalculation 1.30 s vs Excel
  0.31 s" line is retired: 0.31 s was a different protocol, and the evaluator is not the gap (round
  26 refuted it). **This was the next measured gap and it was a rebuild design question** — the
  candidate list's first item then, not an evaluator rewrite. Round 36 answered it (below).
- **Measured (11-22, round 36): the F9 rebuild is gone — 0.40 s against Excel's 0.072 s (5.6x),
  from 16x.** `Calc::recalc_all_keeping_graph` makes the full pass over the graph every edit already
  maintains; `formulas.calculateNow` calls it, and `Calc::recalc_all` (which still rebuilds) stays
  for structural edits, `fullCalcOnLoad` and the fuzzer's ground truth. Same-file A/B, four
  alternating rounds of three runs a side: **1.046 → 0.406 s (−61.2 %), faster in 12 of 12 runs**;
  the Excel pair was measured interleaved (0.072 s median). The gate grew `f9.calculateNow`
  (100k 82 ms / 180 ms, 1M **832 ms / 1.60 s**) and stands at **31/31**; `Calc::rebuilds` became a
  public diagnostic so the engine test asserts the graph is kept, and a from-scratch rebuild after
  edits that take every graph path is the test's oracle (red first). What is left of F9 is the
  evaluation itself, and round 37's bisect split it: a fresh workbook of the same shape recalculates
  in **414 ms** (the million-deep chain is **104 ms** of it, store-read bound at 60–105 ns a cell),
  and the gate's three whole-column aggregates add **613 / 848 / 773 ms** as they are added — the
  same 139 / 109 / 116 ms they measure on their own. **The aggregate kernels are the pool**, not the
  chain and not the command's wrapper (0.5 ms); that is K1 in `plan/PERF-STAGE-2.md`.
- **Measured (11-23, round 40): the three-way table grows to fifteen actions — and shows four
  places where Cella is behind.** `calc.countif`, `calc.vlookup`, `calc.sumproduct`,
  `struct.insertRow` and `struct.deleteRow` are now in the gate (**41 rows**) and replayed in Excel
  and WPS. On 1M rows: **VLOOKUP 68 ms against Excel's 7.3 (9x)**, **COUNTIF 47 against 17**,
  **SUMPRODUCT 91 against WPS's 62**, and **inserting a row above two million formulas 1.92 s
  against Excel's 0.96 s** (delete 1.90 against 0.87). The first two are the round-39 `XLOOKUP` fix
  not yet applied to `VLOOKUP`/`COUNTIF` (their whole-column paths still materialise the column);
  the row insert rewrites every reference below it where Excel moves rows and adjusts the graph
  incrementally. Each is a round of its own; the gate now refuses to lose ground on any of them.
- **Measured (11-23, round 39): a whole-column `XLOOKUP` stops building the column.**
  `aggregate`'s lookup read `A:A` into an `Array` before comparing anything — 75 ms to build a
  million `Value`s, 45 ms to scan them — so a needle on the first row paid for the whole column.
  The evaluator's reference-returning `xlookup` now answers the narrow shape (a literal text needle
  without wildcards, three arguments, one column each over the same rows) by walking the stored
  cells and returning a reference to the matched row: **`aggregate` 184.7 → 126.7 ms (−31.4 %,
  6/6, p = 0.016)**, **`edit.recalc` 344.5 → 283.2 ms (−17.8 %, 6/6)**; the fast path declines a
  needle from a cell, wildcards, a mode argument, a formula or a spill in the column, and a number
  needle, and a differential test holds both spellings equal. Gate **31/31** (`aggregate` 125 ms /
  11 %, `edit.recalc` 312 ms / 22 %). Against Excel's 50 ms the aggregate is **2.5x** now, from
  3.5x; what is left of it is `SUM` (~55 ms) and `SUMIFS` (~63 ms), one packed pass each. The same
  shape is still open for `MATCH`/`VLOOKUP` over a whole column.
- **Measured (11-22, round 37): a whole-column read stops building a `Cell` a cell — the aggregates
  were the pool.** `edit.recalc` 1M 610 ms and `aggregate` 364 ms were mostly three whole-column
  formulas (139 / 109 / 116 ms each), not the chain (104 ms) and not the command wrapper (0.5 ms).
  `CellStore::visit_values` walks values without a `Cell` (113 → 50 ms a million cells),
  `PassHost::settled_in` stops the block builder asking the store which cells hold formulas, and
  `visit_packed_settled` folds a settled formula column from packed values, and `SUMIFS` now walks
  its criteria and target columns in one pass: **`aggregate` 348 → 175 ms (−49.7 %), `edit.recalc`
  567 → 400 ms (−29.5 %)**, i.e. 6.97x → 3.5x and 4.39x → 3.1x Excel, gate **31/31**. Left:
  the chain's operand read went next (a column cursor: `edit.recalc` 693 → 594 ms, −14.3 %, 6/6),
  and `XLOOKUP`'s million-text scan (~100 ms of the 175) is what remains of the aggregates. The
  values-only edit went before that: the fill now
  reports whether it wrote or replaced a formula (`Band::put` answers it, `Sheet::set_cell_reporting`
  passes it up), so the generic commit's 135 ms probe a million cells is skipped — **`fill.autofill`
  550 → 388 ms (−29.5 %, 6/6)**, pinned by a regression test and the fuzzer. Left: the store write
  273 ms of that 388, the chain's operand read (40–60 ms), the copy-on-write a write pays
  (60–120 ms).
- **Measured (11-22, round 35): the external table re-run in full** (`plan/bench/external_ab.ps1`
  and `f9_ab.ps1`): open **2.69 s** against Excel 8.67 / WPS 10.86; edit **0.270 s** against 0.236 /
  16.36 — the honest "1.1x", not the 4.4x the old documents quoted; memory **WS 879 MB** against
  580 (1.5x) and **private 1,137 MB** against 530 (2.1x), ~110 MB lighter than the 11-21 build
  (988 / 1,249) thanks to round 34. Details: docs/performance.zh-CN.md.
- **Landed (11-21, round 34): the formula text is no longer stored per cell — −108.1 MB.** A
  filled formula's text is `Shape::print_at(at)`, the invariant the shape work already pins, so
  `Formula` is **48 → 32 bytes** and `text` (`Option<Box<String>>`) exists only for a formula with
  no shape (a JSON document's, an unparseable one) or a shape that clamps at its cell. **Live heap
  884.7 → 776.6 MB (−12.2 %)**, reopened 683.8 → 614.4; the `formula text` line 133.4 → 64.0 MB and
  `undo` 212.4 → 173.8 (the snapshot shares the smaller formulas). Reads go through `text_at` /
  `input_text_at`; the XLSX writer prints at save inside its parallel row windows, the JSON writer
  materialises the text into the `Value` tree (package bytes unchanged, the golden test holds) and
  the reader re-interns shapes; equality compares a shape by spelling; the structural rewrite's
  per-cell fallback gained the old positions it needs from `cell_before` (block move, cell
  insert/delete), which fixed a column move that left a reference pointing at the hole and an
  `insertCells` that re-shifted formulas twice. model 172 / calc 174 / xlsx 479 / engine 633 green.
- **Landed (11-21, round 33): the fill's per-command overhead, −27.14 %.** `fill.values`
  was the tightest scenario in the gate (69 % of budget), and attributing it first showed it is
  **a metric, not the user's action**: a hundred `range.setValues` calls spend 34 % of their
  time in per-command overhead and 16 % in the harness's own JSON, while a real fill handle
  (`edit.autoFill`) drags one value down 1M rows in **157 ms**. Two knives on the overhead:
  a one-way `wrote_formula` flag makes `has_formulas` O(1) (the commit's scan 137 → 6 ms,
  and a sort's `detect_formulas` too), and a bulk value write refits only the rows whose height
  can change (autofit 243 → 1.2 ms, with a null that must restore a wrapped cell's height and an
  Alt+Enter text whose new wrapped style must still grow the row). **1M 1,464 → 1,067 ms
  (−27.14 %, 8/8, p = 0.0039)**, 100k −19.84 %, re-certified independently at −23.85 %; gate
  **29/29** and `fill.values` now at 1.29 s (42 %). The gate grew **`fill.autofill`** — the drag
  itself, 1M 449 ms in a workbook already holding eight columns — because the values half of a
  fill had no number at all. `fill.formulas`, `fill.chained` and `edit.recalc` were unchanged and no
  credit is claimed for them.
- **Landed (11-21, round 32): the closure's seeds, −13.33 % more.** A 1M sort hands the dirty
  closure 8M changed cells as seeds, and **6M of them are plain values that can never hold a
  formula node** — each paid a `has_node` probe, 323 of the closure's 541 ms (dependents 143,
  dedupe/queue 75). The sort already knows which cells hold a formula, so it passes that list
  (`Calc::cells_moved_seeded`; every other call site passes `None`): seeds skip the probe, but
  **every seed still has its dependents expanded**, so a moved value's formulas recalculate and a
  covered formula cell is queued even when nothing feeds it. One shape mattered: the list has to
  be filled in **write-back order** — gather's source order scattered the 2M seeds across the
  graph and measured **686 ms, worse than the probes**. Closure **541 → 213 ms**, `sort.formulas`
  **1M 3,360 → 2,912 ms (−13.33 %, 8/8, p = 0.0039)**, 100k 309 → 289; gate 27/27 with
  `sort.formulas` at 3.02 s. Left: dependents expansion 143 ms (a column hash a cell, whole-column
  intervals) and dedupe/queue 75.
- **Landed (11-21, round 31): the sort's formula side, −28.94 %.** The gate only saw a values
  sort, so a new scenario (`sort.formulas`, sorting `A1:H` by column B with the `G`/`H` formulas in
  the block) was added before the work: **4.19 s at 1M** against 1.91 for the values sort, and the
  attribution put **1.66 s of that 2.64 s difference into bookkeeping** (graph re-index 1,170 ms,
  re-printing 487) and 0.36 into real recalculation. A sort now re-indexes **only the addresses
  whose formula shape changed** — a permutation that hands an address back the same shape needs no
  node work at all (pointer identity per row, at most eight patterns, per-cell fallback;
  `Calc::cells_moved`) — and `print_at` stops paying `core::fmt` a reference. **1M `sort.formulas`
  4,613 → 3,278 ms (−28.94 %, 8/8), 100k 421 → 316 (−24.94 %)**, values sort and `edit.recalc` in
  the noise; gate **27/27**, `sort.formulas` at 3.44 s (40 %), embedded 2.13–2.35 → 1.66 s. Left:
  the dirty closure over 8M seeds (591 ms; it cannot tell which changed cells hold no formula),
  `write_cells` (854 ms at the values path's per-cell price), and ~140 ns a formula of `String` +
  `Arc` churn that the one-text-a-cell model implies.

### 75. Sheet tabs select one at a time (U)

**What:** a tab strip has one click meaning (`activate_sheet`), so Delete, Move or Copy, Hide and Tab
Colour act on the tab under the pointer only. Excel and WPS select a group of tabs — Ctrl+click toggles,
Shift+click extends — and apply the operation to the whole group as one undo step. Deleting twelve
monthly sheets is twelve clicks, twelve confirmations and twelve undo entries.

**Fix:** a view-level sheet group in the tab strip; the sheet commands take a `sheets` array (the single
`sheet` key keeps working, so the control channel and MCP are unchanged); one undo entry per batch; the
batch refuses to remove the last visible sheet; the active tab after the batch is the first remaining one
to the right. Cell edits are **not** mirrored into the group in that slice — that is Excel's separate
"group mode" and it belongs in its own round.

**Estimate:** 8–11 h. **Impact:** a daily operation in workbook-per-month and workbook-per-branch files.
