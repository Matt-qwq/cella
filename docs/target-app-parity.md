# Target-app parity: Cella vs Microsoft Excel

> **Last reviewed:** 2026-12-27 · **Last updated:** 2026-12-27 · **Change:** Limited XLSB formula import, no XLSB writing. 12-26 repair round (22 items) — filter popup, PivotTable field drag-and-drop, the SQL window and `data.sqlTables`, read-only `data.checkDuplicates`, partial-sort warning, split Clear, theme names in the interface language, Find wrap-around, number-format codes, one-band large-rectangle formatting; detail in [ui-parity.md](ui-parity.md), no score below is re-measured. Charts (**a date axis is editable** — `c:dateAx` modelled, read, written and renamed in place when patched, `chart.setAxis {dateAxis, majorTimeUnit}` and a pane checkbox with its Units list, the plot places its points at their dates, **chart templates** (`.crtx`) save and apply, verified in Excel 16, all three titles' and the tick labels' fonts and the gridlines' own lines are modelled, **minor units** (`c:minorUnit`) space the minor gridlines, the chart and plot area fills are modelled, a point label carries its own number format, and the template commands are on the ribbon). Earlier: charts (a data label's **typeface and italic**, and the row's missing list corrected: a chart's `styleN`/`colorsN` parts are already kept byte-identically); §32's range-level style (a 5M-cell blank rectangle formats in ~1 ms, and the file is byte-identical to the materialised version); §6's five calculation defects from the command-sequence soaks, all seeds green. Earlier: the performance line closed (11-18): a 1M × 6 workbook is **0.971 GB** live / 0.77 GB reopened, measured against Excel 16 and WPS 12.1 on one 70 MB file (open 3.3 vs 8.0 / 10.7 s; recalc 0.90 → **0.75 s**, 2.4x behind Excel rather than 2.9x; idle 246 vs 35 / 288 MB) with **OpenGL the Windows default** (183 MB lighter at the same 144 Hz), and a soak-found reference bug fixed. Earlier: minor (**N1 wave 1 + two languages, 11-14**: PivotTable Show Details and the Generate GetPivotData click, chart gridlines per axis (major/minor, x and y) and the legend's overlay and per-entry delete, and a Format pane for shapes and pictures behind `object.format` — catalog 284/299, and `cargo xtask oracle` passes every fixture in Excel 16 and WPS after the changes. **Localization is rescoped to English + Simplified Chinese**: 18 catalogs removed, 1,489 strings and 214/362 command labels translated behind a ratchet and the new `cargo xtask i18n` gate, formula syntax en-US by decision. **#10 out of scope**: the field machines belong upstream, so the stability gate is not ours to close; the release run is what remains. 2026-11-14: the per-cell half of the performance round — `MODE` 2.66 s → 15 ms, `VLOOKUP` 2.9–4.9× / text `MATCH` 7.2×, wildcard `COUNTIF` 2.0×, grid paint 1.60 → 1.07 ms/frame — plus three filter save-fidelity bugs a 150-seed soak found, and a real-app check (20k name formulas: 5 ms per unrelated keystroke, 8 ms for the name's cell; data bars rescale after an edit; `grid_ms` 0.75 ms). 2026-11-13: a **performance round**, every number measured on the owner's machine before and after: `used_range` 6.5 ms → 10 ns per call at 1M rows (it sized both scrollbars every frame), conditional-format statistics and chart/sparkline layouts kept across frames (grid paint 10.7 → 1.4 ms/frame on a 100k-row data bar), a defined name resolved to a static precedent instead of a dynamic reference (a keystroke on a name-formula column: 100,000 cells/158 ms → 1 cell/5 µs) and read from a cache when evaluated (31 ms per 100k names, at parity with an inline reference), the array guard asking the store instead of diffing it (1M-row keystroke 4.6 → 0.9 ms), and the parsed tree handed back to the cell so a save stops rebuilding it (12 % of a save). Round 18: the real-world corpus ran — 3,084 readable workbooks opened with no reader failure, 635 save/reopen with 0 mismatches, Excel 16-identical copies on 16 `.xlsx` files and all 37 readable `.xls` — so #1 is met and only #10 (field machines) plus the release run remain; remaining-to-beta ~8–12 h + 8–12 h. The corpus digest now covers formula text and merges/comments/links/CF/DV/tables/objects, and an `.xls` trailing-styled-column used-range bug is fixed. No score change) · **Target:** Microsoft Excel (Microsoft 365)

This is the authoritative parity assessment. [`ROADMAP.md`](../ROADMAP.md) summarizes it,
and [product-scope.md](product-scope.md) (2026-12-23) owns what the product is for:
the figures here are dated measurements (last reviewed 2026-11-30) kept as history, not a
target of replicating every Excel feature —
[`gaps.md`](gaps.md) lists every shortfall, and the area checklists hold the detail:
[functions](function-parity.md), [charts](chart-parity.md), [file formats](file-format-parity.md),
[UI](ui-parity.md), [hardware](hardware-parity.md), [localization](localization-parity.md). The
generated ribbon checklist is [`parity-checklist.md`](parity-checklist.md).

## Summary

| Number | Value | Kind |
|---|---|---|
| Feature breadth (weighted by use) | **~78%** | estimated from the area table below; anchored on two measurements |
| Ribbon and menu catalog | **280 / 295 (94.9%)** | measured: `cargo xtask parity` (`crates/engine/src/catalog.rs` ∩ registered command ids) |
| Worksheet functions, by name | **514 / 523 (98.3%)** | measured: registered functions vs Microsoft's published function list (method below) |
| Worksheet functions that do real work | **505 / 523 (96.6%)** | measured: excludes 9 stubs (7 CUBE functions, WEBSERVICE, FILTERXML) |
| **Ready for real work** | **~55%** | estimated; written weights below (54.8 computed, re-measured 2026-10-30) |
| **Mainstream practitioner** | **~56%** | estimated; [method](#mainstream-practitioner) (73.6 depth × 0.92 × 0.92 × 0.90 = 56.1) |
| **Essentials user** | **~67%** | estimated; [method](#essentials-user) (82.0 depth × 0.92 × 0.96 × 0.92 = 66.7) |
| Stage | **alpha** | see [Stage](#stage) |
| Remaining to beta | **the release run (8–12 h)**; + 0–1 h if a corpus URL appears | estimated; [roadmap.md](roadmap.md#beta-gates); every gate is met or out of scope. #1 is met by the 11-03 real-world corpus run (3,084 workbooks, 635 saves, 0 mismatches, Excel 16-identical copies) and only its pinned CI corpus is missing; **#10 (the field machines) is out of scope** — those machines belong upstream |
| Remaining to full parity | **~700–1,100 Opus 5.5 agent-hours** | estimated; sum of the rows below |

### Readiness by audience

| Audience | Ready % | Opus 5.5 agent wall-clock hours to ~95% | Work that dominates |
|---|---|---|---|
| Full target (ready for real work) | ~55% | ~600–980 | Get & Transform and the data model, localization (twelve languages), charts depth, file fidelity (`.xls`, corpus, pass-through), PivotTables, collaboration, mobile |
| Mainstream practitioner | ~56% | ~180–285 | File exchange with Excel users (corpus and Excel verification, pass-through, large files, `.xls`, encryption: 63–97 h), common-chart depth (30–45 h), PivotTables (20–30 h), keyboard and interaction (18–28 h), calc correctness and functions (20–33 h) |
| Essentials user | ~67% | ~45–80 | Opening files people send (`.xls` import and saving with a password 24–36 h; macOS Finder open 2–4 h), launch stability (6–10 h), basic chart resize and polish (6–10 h), print and Page Layout (8–12 h), small editing and UI fixes (10–16 h) |

Each tier is a subset of the one above, so its hours are too. Calibrated as in [Effort and
calibration](#effort-and-calibration) (~6–10 h per readiness point for the remaining, verification-heavy
work; single features measured from PRs #66, #100, #101). Parallelism: the full and mainstream
work splits ~65–70% across 4–6 agents by area; the essentials work is mostly small fixes plus one
long `.xls` track, so about half parallelizes (≈30–50 wall-clock hours with three agents).

## What we measured against, and how

- **Target:** Microsoft Excel (Microsoft 365 channel). Version measured: **Excel for Mac
  16.113.4**, installed on the owner's Mac (version read from Spotlight metadata with `mdls`).
  Where Excel for Windows has more (Power Pivot, VBA editor depth, COM add-ins, 3D Maps), the
  Windows feature counts as part of the target.
- **Clean-room limits.** This repo's rule (AGENTS.md, "Non-negotiables") forbids reading anything
  inside the Office bundle, so the bundle's `Info.plist`, `.lproj` folders and resources were
  deliberately **not** inspected, and Excel was not launched for this pass. Excel's file formats,
  functions and features come from Microsoft's public documentation, the owner's earlier
  black-box observation (`plan/excel/observed-ui.md`, local only), and knowledge of the product.
- **Function list:** Microsoft's "Excel functions (alphabetical)" support page, fetched
  2026-10-10 and parsed (506 rows), plus 15 names the page lists under combined entries (FIND/FINDB,
  LEFT/LEFTB, LEN/LENB, MID/MIDB, REPLACE/REPLACEB, RIGHT/RIGHTB, SEARCH/SEARCHB, BETA.INV) and
  COPILOT and PY: **523 functions**. Ours: every `f!(…)` spec in `crates/functions/src/*.rs` plus
  `SPECIAL_FUNCTIONS` in `crates/calc/src/eval.rs` (evaluator special forms), minus the test-only
  `ADD2`: **505**, all of them Excel names.
- **Ribbon catalog:** `crates/engine/src/catalog.rs` (290 unique ids across 15 tabs) against the
  313 command ids registered in `crates/engine/src/cmd/*.rs`, recomputed from source by script and
  identical to the committed `parity-checklist.md`. The catalog is our own transcription of
  Excel's main ribbon tabs; it leaves out most contextual tabs (Picture Format, Shape Format,
  Header & Footer, Sparkline, Slicer, Timeline), the Developer and Help tabs and sub-menu items, so
  89% of it is roughly **60–65% of Excel's full command surface** (estimated).
- **Depth and readiness:** source reading (the model types in `crates/model/src/features.rs`,
  readers and writers in `crates/xlsx/src`, the evaluator), 478 `#[test]` functions, and the
  issue tracker: 60 open issues and 50 open PRs on 2026-10-10, 82 issues filed in total.
- No cargo build or test ran for this pass (disk constraints); numbers come from source.

## Weights

Percentages are weighted by what Excel users actually do, not by item count. Feature-area
weights (sum 100) reflect a typical business, finance and analyst workload: formulas, functions,
editing and formatting dominate; Power Query, VBA and the data model matter to fewer users but
are decisive for those who use them.

Dimension weights for **ready for real work**: features 45, file formats 15, UI/UX 12,
performance 8, stability 8, localization 4, hardware 2, platforms 2, ecosystem 2, AI 2.

## Feature areas

| Area | Weight | Breadth | Ready | Hours | Evidence |
|---|---|---|---|---|---|
| Formula language and calculation | 18 | ~93% | ~78% | 16–24 | A1/R1C1 parser, reference adjustment, dependency-graph recalc, dynamic arrays and `#SPILL!`, `A1#`, LET/LAMBDA and helpers, structured references, names, 3-D references. The five correctness reports (#57 15-digit equality, #133/#139 stale spills, #140 3-D span endpoint deletion, #134 sheet rename and qualified names) are fixed, and recalc shards independent formulas across the machine's threads (100k-dependent edit 20–25 ms). A 595-example, 275-function **documented-value** oracle suite runs through the real calc path (`crates/calc/tests/formula_oracle.rs`, 10-30); no Excel-computed corpus yet, so it pins documented behaviour rather than installed-Excel parity (gap #6) |
| Worksheet functions | 12 | 98.3 (measured) | ~86% | 12–20 | 514 / 523 names, 505 working. Missing: IMAGE plus cloud functions. A documentation-derived oracle suite covers 595 documented examples over 275 functions (10-30); no Excel-computed corpus, because Excel 16 is activated now: the oracle opens/refreshes/re-saves every fixture in it (11-02), and only the corpus half of gate #1 is missing. [function-parity.md](function-parity.md) |
| Editing, navigation, clipboard, fill | 12 | ~92% | ~73% | 14–23 | Point mode, F4, AutoComplete, Paste Special, AutoFill, Flash Fill, Find/Replace, Go To Special. Whole-ribbon key tips landed 10-29 (417 sequences, `Shift+F10` context menus). Bugs: rectangular drag-select (#28), monthly fill (#132), cut across sheets (#128), Insert Copied Cells missing (#21). [ui-parity.md](ui-parity.md) |
| Cell formatting, styles, conditional formatting | 10 | ~95% | ~80% | 8–14 | Full number-format language, borders, 47 cell styles, 60 table styles, all CF rule kinds including data bars, colour scales and icon sets. Gaps: font weights beyond regular/bold (#168), system fonts list (#4), themes |
| Sort, filter, tables, validation, outline | 8 | ~82% | ~70% | 10–16 | Multi-level sort, AutoFilter, Advanced Filter, tables with totals, validation, outline, subtotals, consolidate. Advanced Filter copy-to preserves cells outside its result and rejects worksheet overflow (#1031). Bugs: subtotal header (#131), validation edits (#129), table style panic caught (#130); no slicers on tables |
| PivotTables | 7 | ~70% | ~56% | 20–32 | Insert/Recommended, field list, three layouts, values on rows or columns, date grouping, show-values-as, refresh, calculated fields, XLSX round-trip.**Slicers and timelines landed 10-30:** read into the model (cache field, filtered PivotTables, item values with their selected tiles, caption, style, column count, timeline unit, anchor), written once from the model and driven by `insert.slicer`, `insert.timeline`, `slicer.setSelection/setRange/setStyle/move/delete`, and a selection filters the pivot through its own refresh path in one undo step. A written widget is **placed**: an anchored drawing frame naming the view, one slicers/timelines part per sheet listed in the worksheet, the caches in the workbook, and table slicers written with `x15:tableSlicerCache`; the widgets are **drawn and driven by real input**, a table slicer follows a table/column rename, a report-side filter mirrors onto its slicer, and **a timeline's range handles drag** (either end resizes, the band slides, one undo step). PivotCharts (`insert.pivotChart`) have been in since 10-11. A filter now records its **area** (`PivotFilterArea`), so a page filter on a field that is also on an axis keeps its row above the table. **`GETPIVOTDATA` landed 11-02**: it reads the report's own labels — case-insensitively, numbers by value or shown text, `Grand Total` on either axis, no pairs = the grand total — in every layout, with Σ Values in Rows, subtotals on top or off, and page filters, and the formula depends on the report's written area so a refresh recalculates it. **Number grouping landed 11-02**: a number field groups into half-open buckets from `pivot.group` start/end/interval (whole steps read `0-9`, `<start`/`>end` hold what falls outside), and the cache writes `rangePr startNum`/`endNum`/`groupInterval` with `groupBy="range"`. **Label and value filters landed 11-02**: `pivot.filterByLabel` and `pivot.filterByValue` keep the items whose caption or aggregate matches (twelve and eight operators), evaluated when set and stored as the field's hidden items so report, reopen, refresh and Excel agree. **Calculated items landed 11-02** (`pivot.calculatedItem`: an item of a row or column field computed from that field's own items, sorted last and out of the grand totals, stored in the model and written in Excel's own encoding — the caption as the field's last shared item with `f="1"`, `<item f="1" x>` and `<calculatedItems>` on the cache with the `Field[item]` formula). **Verified in Excel 16 (11-02)**: a grouped-number pivot with a value filter, a written slicer and `Region[East]+Region[West]` opens, refreshes and re-saves with every cell agreeing (localized chrome excepted); Excel keeps the calculated item and recomputes 116,320, and our reader reads Excel's own copy back. Missing: data-model (OLAP) pivots, the "Generate GetPivotData" click option, and a real-world corpus |
| Charts and sparklines | 8 | ~52% | ~55% | 28–42 | 25 chart kinds are created and edited; seven more (3-D bar/line/area/pie, surface, pie of pie/bar of pie, Pareto, filled map) are **kept but not drawn** rather than dropped. Options round-trip, draw and are commands (axis scaling, display units, data labels, error bars, per-point fill/line/marker, trendlines) and an **edit patches the kept part**, so unmodelled chart XML survives instead of being regenerated away; the secondary axis is modelled, written and drawn, and `chart.setSeriesAxis` (plus the Format pane checkbox) moves a series onto it, with combo series read back in `c:order` so an index survives save/reopen. The **Format pane** drives those options per element (chart area, either axis, each series; per-field Auto), including a point's fill, line, marker and marker size and a custom error bar's referenced ranges, and charts, pictures, shapes and slicers **resize from eight handles** (Shift keeps the ratio, Esc cancels, one undo step, the size survives save/reopen). A click on a bar, slice, marker, legend entry or axis label **selects that element** in the pane (the first click selects the chart), because the renderer returns its click regions with its primitives, and a data label's **own font** (typeface, size, bold, italic, colour) is modelled at chart, series and point level and set from the pane. Missing: creating the unmodelled kinds, up/down bars and high-low lines. (A chart's `styleN`/`colorsN` parts are read and written back byte-identically for both classic and chartex charts.) [chart-parity.md](chart-parity.md) |
| Page layout, print, PDF | 5 | ~86% | ~62% | 10–17 | Page setup, print titles, breaks, Page Break Preview, Page Layout view, headers/footers, PDF export and printing. Paper sizes match Japanese Excel: B4/B5/B6 are the JIS sizes, ISO B4/B5/B6 stay reachable by name, and Japanese Postcard (はがき), Japanese Double Postcard (往復はがき), the chou/kaku envelopes and A6 are available. PDF export embeds a subset TrueType face and shapes every run, so Latin Ext, Greek, Cyrillic, Hebrew, Arabic, Devanagari, Thai, CJK and Hangul print in logical order (font coverage is the remaining caveat). Pictures in headers/footers and Different First Page/Odd & Even remain; a PDF `text_width` still measures with `hmtx` and mirrored printing is missing; web print only exports (#141, #143) |
| What-if and analysis | 4 | ~50% | ~40% | 22–35 | Goal Seek, Scenario Manager, data tables, Analysis ToolPak (19 of 19 tools since 11-02, no charts), Solver (Simplex LP, a local nonlinear method and Evolutionary; Answer and Limits reports; no Sensitivity report or options dialog). Missing: Forecast Sheet, Analyze Data |
| Get & Transform, external data, data model | 5 | ~15% | ~10% | 60–100 | Import of CSV/TSV, JSON, HTML. No Power Query editor, no From Web, database or folder sources, no connections or refresh, no relationships or data model, no external workbook links (dropped with a warning) |
| Insert objects | 3 | ~55% | ~45% | 25–40 | Pictures, 8 shape kinds (Excel has ~170), text boxes, WordArt (a transparent shape whose text body carries the no-warp marker, so it round-trips as WordArt), own icon set, ink with Ink to Shape, hyperlinks, checkboxes. Missing: SmartArt, equations, signature line, objects, 3-D models, screenshot, pictures in cells (PR #105) |
| Review, comments, protection, collaboration | 4 | ~55% | ~44% | 32–50 | Threaded comments, notes, spelling (system dictionary), thesaurus, sheet and workbook protection, Allow Edit Ranges with Excel-compatible password hashes (#307). The **accessibility check** lists charts, pictures and shapes without alt text (set from the dialog or `object.setAltText`, written as `xdr:cNvPr/@descr`), tables without a header row, merged cells and default sheet names, and goes to each; the visible cells are an **AccessKit grid** for screen readers, high contrast is a View option, and the status bar shows the issue count (11-02/03). Missing: comment navigation, Show Changes, notes-to-comments conversion, co-authoring. Password-encrypted workbooks **open** (Agile and Standard are read) and **both schemes are written** back with the scheme they had (#11, #7) |
| Automation | 4 | ~30% | ~20% | 12–20 | Recorded, editable Cella scripts (Automate tab). VBA is out of scope by owner decision and is **dropped** when an `.xlsm` is opened (warning shown). No Office Scripts compatibility |
| **Weighted** | 100 | **~78%** | **~64.2%** | **269–433** | |

## Dimensions

| Dimension | Weight | Ready | Hours | Evidence |
|---|---|---|---|---|
| Features | 45 | ~64.2% | 269–433 | Table above |
| File formats | 15 | ~54% | 65–98 | XLSX read/write is broad and large files now open (100M cells with cold paging); output is proven in **Excel 16** on five fixtures and on a 3,084-workbook real-world corpus ([oracle.md](oracle.md)); the pinned corpus remains for CI; a foreign reader (openpyxl) and a foreign application (WPS) read it back intact and already forced one real fix — PivotTable parts written without the `xmlns:r` declaration; `.xls` reads values, formulas, styles, comments, validation, conditional formats (including CF12 colour scales, data bars and icon sets), hyperlinks, panes, pictures, embedded charts, autoshapes and text boxes (charts and shapes verified in Excel 16); [XLSB](xlsb-import.md) imports worksheet data and a small formula subset; ODS imports values only; neither supports writing; no XLS writing, XML Spreadsheet 2003, SYLK, DIF, PRN; VBA dropped. [file-format-parity.md](file-format-parity.md) |
| UI/UX fidelity | 12 | ~58% | 45–72 | Excel-style ribbon, galleries, dialogs, formula bar, status bar; 59 commands with shortcuts vs Excel's 200+; key tips cover the whole ribbon (417 sequences) and `Shift+F10` opens cell and object menus; short context menu; single window. [ui-parity.md](ui-parity.md) |
| Performance | 8 | ~35% (conservative; large-workbook gate met 10-28, re-scored at beta exit) | 20–35 | [Performance](#performance) |
| Stability | 8 | ~62% | 13–22 | Never-crash rules enforced by lint, every command fuzzed with hostile params, random command sequences fuzzed against undo/redo, XLSX round-trip and full-recalc invariants, last-resort guard in `Session::execute`. Field reports: Windows Intel GPU crash (#120), error on close (#117), freeze opening from Finder (#166), screen flashing (#76) |
| Localization | 4 | en + zh-CN | 20–35 | **Two languages ship now (decision 11-14, reaffirmed 11-30 — more may be added later as a verified-catalog project, an idle-time job rather than a promise)**: English and Simplified Chinese, 1,813 entries, 362 of 362 command labels and 451 of 451 `tr()` keys, both behind CI guards (a strict test over the engine's command specs and `cargo xtask i18n` over unwrapped literals **and** keys without an entry); CJK/Thai/Hebrew font fallback, shaping and bidi in place; sheet right-to-left works. Deliberately not localized: formula syntax and number/date formats stay en-US, as in Excel's own Chinese build. [localization-parity.md](localization-parity.md) |
| Hardware | 2 | ~40% | 25–40 | GPU UI via wgpu; recalc uses up to 8 threads for independent formulas; no pen pressure; one window. [hardware-parity.md](hardware-parity.md) |
| Platforms | 2 | ~80% | 30–60 | [Platforms](#platforms) |
| Ecosystem / add-ins | 2 | ~10% | 25–40 | [Ecosystem and AI](#ecosystem-and-ai) |
| AI features | 2 | ~15% | 30–50 | [Ecosystem and AI](#ecosystem-and-ai) |
| **Ready for real work** | 100 | **~55%** (54.8 computed: 0.45 × 64.2 features + the other rows × their weights) | **~627–1,020** | |

How the full number is built: features ready is the weighted mean of the area table (64.0 now);
ready for real work is the weighted mean of this table with the weights written under
[Weights](#weights). **Re-measured 2026-10-30**, the first re-score since 10-11: charts rose from
30% to 55% (options round-trip and are command-driven, an edit patches the kept part instead of
regenerating it, unmodelled kinds are kept, the secondary axis is modelled, and the Format pane
plus eight-handle resize landed), PivotTables from 45% to 56% (slicers and timelines modelled,
written from the model and command-driven), formula language from 72% to 78% (the five correctness
reports closed, recalc is threaded, a documented-value oracle suite runs), functions from 82% to
86% (that suite covers 275 of them), editing from 70% to 73% (key tips cover the whole ribbon),
PDF/print from 55% to 58% (font subsetting exports every script) and review from 40% to 44%
(encryption is written and its integrity verified); file formats, UI/UX and stability each moved
two points on the same evidence. The old 51.6 was 51.6 before and after the 10-10 correction; this
one is a real move.

## Mainstream practitioner

The typical professional Excel user: an analyst, accountant or manager who builds and maintains
models, cleans and summarizes data, makes charts and pivots, and exchanges workbooks with Excel
users every week. Left out: Power Query and the data model, VBA and add-ins, Copilot and cloud
functions, co-authoring and admin, specialist hardware, and languages beyond the user's own
(localization is reported separately).

| Area (weekly use) | Weight | Depth | Basis |
|---|---|---|---|
| Formula language and calculation | 20 | 78 | Feature-area table |
| Common worksheet functions | 15 | 88 | Missing functions are niche (ETS, odd-period bonds, cloud); edge bugs in common ones (#137, #138, #57) |
| Editing, navigation, clipboard, fill | 15 | 73 | Feature-area table |
| Cell formatting, styles, conditional formatting | 13 | 80 | Feature-area table |
| Sort, filter, tables, validation | 10 | 70 | Feature-area table |
| PivotTables (core: fields, layouts, grouping, refresh) | 8 | 64 | Field list, layouts, grouping and refresh; slicers and timelines are modelled, drawn on the sheet and command-driven, and calculated items are written in Excel's encoding (11-02) |
| Charts (column, bar, line, pie, scatter, combo) | 9 | 62 | Common kinds work, survive save, are option-editable from the Format pane and resize from eight handles; unmodelled kinds are kept but not drawn |
| Page layout, print, PDF | 5 | 63 | Every script exports through the shaping engine (coverage caveat) |
| Comments, notes, protection | 3 | 58 | Feature-area table |
| Pictures and shapes | 2 | 45 | Feature-area table |
| **Average depth** | 100 | **73.6** | |

Discounts for what still stops real work:

| Discount | Factor | Evidence |
|---|---|---|
| Interaction fidelity | × 0.92 | 59 command shortcuts vs Excel's 200+; rectangular selection bug (#28); one window (#162); missing horizontal scrollbar report (#176); no extend mode or pane cycling |
| Stability on real machines | × 0.92 | Never-crash lints, fuzzed commands and the `Session::execute` guard; but field reports of a startup crash on Intel UHD (#120), an error on close (#117), a freeze opening from Finder (#166) and screen flashing (#76) |
| File exchange with Excel users | × 0.90 | Excel 16 opens, refreshes, recalculates and re-reads every oracle fixture without repair, and a 3,084-workbook real-world corpus ran with 0 save/reopen mismatches and Excel 16-identical copies (16 `.xlsx`, all 37 readable `.xls`); the pinned corpus is the remaining CI form; the data model/Power Pivot parts are still dropped on save; chartex options and chart details are regenerated; `.xls` opens with charts, pictures and shapes but without OLE objects/controls and not for BIFF5 (validation, conditional formats including colour scales/data bars/icon sets, hyperlinks, panes and pictures are read), and writes as `.xlsx`; RC4 is read but not written (Agile and Standard are). Large files now open (100M cells with cold paging), unmodelled package parts are kept, and encrypted packages are written. Harsher than a drawing app's discount because spreadsheets are exchanged constantly |

**Mainstream practitioner: 73.6 × 0.92 × 0.92 × 0.90 = 56.1 → ~56%** (estimated, re-measured 2026-10-30). Unlike most
apps it is not higher than the full number: Cella's breadth is wide (functions, formatting,
ribbon), so excluding the long tail removes little, while the discounts land on exactly what
mainstream users do every week (exchange files with Excel users).

## Essentials user

Someone who only touches the core: opens a workbook someone sent, types data and simple formulas,
formats, sorts, makes a basic chart, saves and prints. Advanced options, pro workflows and exchange
edge cases are left out, along with everything excluded from the mainstream number.

| Core feature | Weight | Depth | Basis |
|---|---|---|---|
| Typing data, simple formulas, AutoSum (SUM, AVERAGE, arithmetic) | 20 | 89 | Solid; 15-digit equality (#57) is rare at this level |
| Basic formatting: fonts, bold, fills, borders, currency/percent/date formats | 15 | 85 | |
| Copy, paste, fill handle, undo/redo | 15 | 78 | Selection bug (#28), monthly fill (#132) |
| Rows and columns: insert, delete, widths, AutoFit | 10 | 82 | AutoFit fixed (#42, #88); rows auto-fit oversized fonts on open and row formatting (#833) |
| Sort and filter | 10 | 82 | |
| Save, Save As, reopen XLSX | 10 | 85 | |
| A basic chart | 8 | 70 | Created easily; can't be resized (#190) |
| Print and PDF | 7 | 72 | Desktop works; web PDF gives no file or feedback (#141) |
| Find and replace | 5 | 85 | |
| **Average depth** | 100 | **82.0** | |

| Discount | Factor | Evidence |
|---|---|---|
| Launch and stability | × 0.92 | Startup crash on some Intel GPUs (#120), "Issue executing" (#59), error on close (#117) |
| Discoverability and UI clarity | × 0.96 | The Excel-style ribbon is familiar and labelled; system language by default (#31); small gaps (#176 scrollbar, #170 macOS window controls) |
| Opening files people send them | × 0.92 | Double-clicking a workbook in Finder freezes or errors on macOS (#166, #69; drag-and-drop works; fixes in PRs #164, #167); BIFF8 `.xls` files open (charts and pictures are dropped) and encrypted `.xlsx` opens with its password, while BIFF5 and RC4-encrypted `.xls` are refused with a message |

**Essentials user: 82.0 × 0.92 × 0.96 × 0.92 = 66.7 → ~67%** (re-measured 2026-10-30) (estimated).

## User evidence

Counted from all 83 GitHub issues and 109 PRs on 2026-10-10; none of the issues were filed by
the maintainer.

- **Praise:** 3 explicit ("this is brilliant. Tiny fast native binaries", #16; "Thanks for the
  great work on Cella", #61; "i didnt have excel kind app on my macos", #69), plus polite
  thanks in feature requests (#39, #45, #142).
- **"Switched from Excel" reports:** 0. One counter-signal: "without macro support most
  professionals cannot switch from excel" (#6).
- **Issues by kind:** 50 core-path bugs (30 open, 20 closed) and 33 niche or feature requests
  (25 open, 8 closed). 18 of the core-path bugs came from one auditing contributor (coygeek).
- **Contributors:** 104 PRs from 28 people outside the maintainer in five days, which shows
  strong interest but not yet daily use.

## Performance

Excel recalculates on every core (multi-threaded recalculation), streams large files, and handles
1,048,576 × 16,384 sheets with millions of formulas.

| Measure | Cella | Excel | Kind |
|---|---|---|---|
| Sheet size limits | 1,048,576 × 16,384 | same | measured (`crates/core/src/addr.rs`) |
| Recalc threads | up to 8 for independent formulas (native; wasm single-threaded) | all cores | measured (`crates/calc`): leaves wave by wave; arrays, volatile formulas and cycles stay sequential |
| Edit → recalc, with a defined name, 100k dependents | **1 cell, 5 µs** per keystroke (was 100,000 cells, 158 ms); a name that names a cell is a precedent, not a dynamic reference | 1–2 cells | measured 2026-11-13, release probe on 100k rows of `=Rate*A1`; 100k name evaluations 117 → 76 ms and now cost the same as the reference written inline (31 ms vs 35 ms per 100k-cell edit) |
| Edit → recalc, 100k dependents | **20–25 ms** (2026-10-27); target < 100 ms met | tens of ms | measured on the owner's machine, `_gridcraft-bench/formula_bench`, release: 65–75 ms before threading, 245 ms before the round; 1M dependents are 208–277 ms in `calcbench`; a full recalc of the 100k sheet is 89–114 ms |
| Grid scrolling | virtualised, O(log n) geometry with custom row heights | smooth | measured in code |
| Grid paint, data bar over 100k rows | **1.4 ms/frame** (was 10.7): conditional-format statistics, chart layouts and sparkline paths are kept across frames and dropped on the document revision | smooth | measured 2026-11-13, 1200×800 kittest harness, `perf.grid_ms` median of 40 frames |
| Grid paint, per-cell work | **1.07 ms/frame** min (was 1.60; median 2.25 → 1.25) on a 1,600-cell frame: one store lookup per cell instead of two, a memoised font family, borrowed one-line text, a cached digit width, and a borrowed style instead of a clone | smooth | measured 2026-11-14, offscreen 1920×1200, min of 100 frames; the offscreen snapshot is byte-identical |
| `MODE`/`MODE.MULT`, 100k distinct values | **15 ms** (was 2.66 s): counted in a hash map instead of a linear scan over the distinct values seen | 1 scan | measured 2026-11-14, through `Session`; 174–190× on the shaped case, flat on few-distinct input |
| `VLOOKUP`/`MATCH` into a 2,000-row table, 50k formulas | exact **2.9×**, approximate **4.9×**, text `MATCH` **7.2×** faster: the key column is read in place instead of copied per call, and `MATCH`/`XMATCH` try the host's text index before materialising the block | single scan | measured 2026-11-14, through `Session`; `INDEX` control unchanged |
| `COUNTIF`/`SUMIFS` over 200k rows | wildcard `COUNTIF` **2.0×**, `SUMIFS` **1.4×** faster: criteria borrow the cell and tokenise their wildcard pattern once, not per cell | single scan | measured 2026-11-14; a numeric `SUMIF` was already allocation-free and does not move |
| Scrollbar extent (`used_range`), 1M stored rows | **10 ns** per call (was 6.5 ms): the bounding box is grown on write and re-walked only when a mutation can shrink it | immediate | measured 2026-11-13, release probe; the UI asks twice per frame (both scrollbars) |
| Open a large workbook | 100M-cell / 551 MB export: **16.7 MiB live, 183 MiB peak**, 729 MiB compressed pages; 31.7M-cell / 118 MB report: 49.7 MiB live, 1.47 s | opens | measured 2026-10-28, `session_breakdown` / `cell_digest` |
| Row / column structural insert with 2M formulas | insert a row **3.97 s** (was 8.29), delete **3.59 s** (was 8.61), rename a sheet over a 1M-formula column **4.86 s** (was 8.58): the rewrite is one tree per formula *shape* plus one print per moved cell, and the old path is provably reproduced byte for byte | 1–4 s | measured 2026-11-17, same-binary A/B on 1M × 6 with 2M formulas |
| Row / column structural insert, no formulas | 1M×20: row **3.7 ms** command / 35.8 ms commit; column **9.8 ms** / 42.5 ms; zero cells moved | immediate | measured 2026-10-28, `cella-cli` |
| Line metadata, 1M custom heights | `Sheet::clone` **0.13 ms**, insert/delete **0.013/0.007 ms**, 10k inherited lines 0.1 ms; `LineIndex` build 6.6 ms (cached per revision) | immediate | measured 2026-10-29, `_gridcraft-bench/linebench` |
| Mapped value write-back | 1M values: identity 36–42 ms; after a row insert **35 ms** (was 131–135), after a column insert **33 ms** (was 116–142) | immediate | measured 2026-10-29, `_gridcraft-bench` release probe |
| Packed walk / owned gate | Dense block **2.5–3.3 ns/cell** on identity or a mapped column (was 30.6); owned/formula gate over 1M paged rows **0.84 ms** (was 9.5) | fine | measured 2026-10-29, `_gridcraft-bench` release probe |
| Save, 200k formula cells | **12 % faster** (514 → 460 ms of a 7.0 MB save): a formula whose file spelling is its own text is written without rebuilding its tree; bytes unchanged | flat | measured 2026-11-13, release, A/B on one binary, `sha256` identical |
| Save a 1M × 6 / 72 MB workbook | **1.97 s** at 8 threads (100k rows: **178 ms**); the row XML was 91 % of the save and is built in parallel windows with the shared string table resolved by a pre-pass, and a 1M-formula sheet no longer re-spells each formula; package bytes identical | 1–3 s | measured 2026-11-17, the gate harness best of three on an idle machine; 3.7 s before the round |
| Open a 1M × 6 / 72 MB workbook | **4.08 s** (100k rows: 341 ms) — inflate/decode on eight threads, the graph build 1.25 s, and a formula whose every part is certainly one value skips the legacy-`@` analysis | 2–5 s | measured 2026-11-17, the gate harness best of three; 5.4–5.6 s before the round |
| Live heap, 1M × 6 with 2M formulas | **884 MB** — cells 371 MB (formula text 133 MB at 48 B a formula, row side tables 72 MB, formula trees **12 MB** for 2,000,000 formulas, number tables 33, text dictionaries 32), graph 372 MB (dependents box 56, nodes 105, areas 125), undo 212 MB charged, journal 15 MB; **0.683 GB reopened** | not published | measured 2026-11-17, `crates/engine/examples/memory.rs`: arithmetic on lengths, capacities and layouts, not a heap census; `total == Σ parts` is a test per crate. One interned tree per formula *shape*: **3 shapes for 2M formulas**, and a 1M-row autofill costs 0 parses |
| Fill 1M formulas / recalc 1M after one edit | **2.15 s / 1.81 s** (chained running sum 2.98 s); the graph rebuild of the same 2M formulas is 1.25 s | 1–3 s | measured 2026-11-17, the gate harness best of three on an idle machine; 2.8 / 2.3 / 4.0 / 1.7 s before shape sharing |
| Save a large workbook | 31.7M cells: **3.48 s, 1,283.9 MiB peak**; 100M-cell export: **28.42 s, 1,814.3 MiB peak** | should stay flat | measured 2026-10-29, `session_breakdown` release with counting allocator; per-sheet deflate, bytes identical |
| Whole-sheet operations | Bounded: Remove Duplicates on 1M×10 falls from 91 s to 12 s, Sort 3.2 s, Fill Down of 1M rows 1.45 s; sort/remove duplicates/setValues cap at 12M cells (1M×20 refused in 1.3 s) | fine | measured on `max_1048576.xlsx` / `wide_1m_x20.xlsx`, `cella-cli` |

### Measured against Excel and WPS (2026-11-18)

Same file, same machine, values checked cell by cell. `crates/engine/examples/bench` writes
1,000,000 rows x 8 columns with 2,000,000 formulas as a 70,371,330-byte `.xlsx`; Excel 16.0.20527
(Microsoft 365), WPS 12.1.0.25222 and Cella 0.12 each open it, edit B1 and recalculate the sheet.
(WPS is driven through `KET.Application`, which reports itself as "Microsoft Excel 12.0".)

| | Excel 16.0.20527 | WPS 12.1.0.25222 | Cella 0.12 |
|---|---:|---:|---:|
| open the 70 MB workbook | 7.9-8.2 s | 10.7 s | **3.3 s** |
| edit B1 -> 2,000,000 formulas recalculated | **0.31 s** | 15.3 s | 0.90 s (0.75 since) |
| working set after opening | **588 MB** | 987 MB | 1,054 MB |
| private working set | **468 MB** | 864 MB | 1,330 MB |
| working set with no document open | **~35 MB** | 288 MB | 246 MB |
| per-formula evaluation | **0.155 us** | 7.6 us | 0.45 us (0.38 since) |
| G1 / G1000000 / H1000000 after the edit | 0 / 25,999,974 / 23,999,823,993,691 | the same | the same |

Read against the baselines, the document itself costs **553 MB (Excel), 700 MB (WPS) and 808 MB
(Cella)**, so the three engines are within 1.5x of each other and our own accounting (884 MB live,
including 212 MB of undo and 15 MB of journal) is in the right place. Where the rank is clear:

- **Opening is ours by 2.4-3.2x.** Excel and WPS both re-read and rebuild more on load.
- **Recalculation is Excel's.** We are 2.4x behind it on a fully sequential chain (2.9x before the
  round's last change) and 17x ahead of
  WPS, which recalculates this sheet in 15.3 s.
- **Memory is not ours.** Subtract the idle baseline and we are between Excel and WPS; do not, and
  we are last because of the **246 MB the window holds before any document is open**. The same
  build without a window (`cella-cli mcp`, the in-process engine on stdio) sits at **8.1 MB**, so
  that baseline is the window and its backend, not the cell store, and it is the next memory target rather than the
  cell store.

#### Effective memory: what the bytes buy

A byte count alone says nothing: the question is what the memory is doing. The same file gives a
fair pair of measures - bytes per populated cell, and the latency of one edit that a user would
feel (B2 = 2, which changes 999,999 chained H formulas; the three products agree on the result,
H1000000 23,999,823,993,692).

| | Excel 16.0.20527 | WPS 12.1.0.25222 | Cella 0.12 |
|---|---:|---:|---:|
| document memory | **553 MB** | 700 MB | 808 MB |
| bytes per populated cell | **69** | 88 | 101 |
| one edit -> 1,000,000 formulas recomputed | **0.07 s** | 14.8 s | 0.853 s (0.76 since) |
| formulas recomputed per second | **28.6M** | 0.14M | 2.3M (2.6M since) |
| formulas per second per MB | **51.7k** | 0.19k | 2.7k (3.2k since) |

Read against Excel, our 255 MB of extra document memory is **not buying speed** - we are 12x
slower on the same edit - so on this workload we are Pareto-dominated by it except on opening
(3.3 s against 8.0). What our memory does buy, and Excel does not: **an undo of that same
999,999-formula edit** (one step, 212 MB, restored in 27 ms; Excel and WPS expose no undo through
automation at all, and interactively Excel refuses the largest fills), the **exact formula text**
the user typed (133 MB - we write back byte for byte, Excel normalises), a **replayable journal**
for agents (15 MB) and the spill/dynamic-array model. The 372 MB dependency graph buys the same
thing Excel's smaller one does, and is the next place where memory and speed can both improve
rather than trade.

The idle window buys nothing measurable: the same build headless is 8.1 MB and the same
latency. That is the one number to treat as waste.

The "(since)" numbers are the round's last change: the scalar fast path shared by both array
paths and a closure pass that probes each cell once took the same edit to **0.75 s** in the gate
(0.87 before, 0.90 through the control channel) - 2.4x behind Excel rather than 2.9x - and the
effective-memory rows to 0.76 s / 2.6M formulas a second / 3.2k per MB. The Pareto conclusion is
unchanged: Excel recomputes the same chain in 0.07 s.

Caveats: working set includes shared DLL pages, so the private column is the fairer one; our cells
keep the exact A1 text (133 MB) where Excel keeps tokens; the file is our own writer's, so both
readers may be doing work a file from their own writer would not need; WPS may have recalculated
more than the dirty chain. Method and scripts are under `plan/bench/` (gitignored).

Work: the deferred page-file rewrite and post-beta streaming save, then M17 zone maps and the M21
Parquet read half after beta. The 2026-11-17 rounds took the memory ranking down in order: formula
trees (768 → 12 MB, one interned tree per *shape*), the graph (851 → 440 MB: the precedent index
478.2 → 142.6, nodes 172.0 → 138.4, areas 201.3 → 125.0), and the undo charge (737.6 → 265.6 MB;
at 1M rows the budget keeps one newest entry, and the structural answer — restoring into a paged
store instead of live bands — is not attempted). Left: formula text 133 MB (the file spelling, kept
by design), the journal's base64 copy (42–94 MB), and a structural edit still printing every moved
cell's text (the shape work removed the tree per cell, not the print). An undo of a step the budget
keeps live at 1M is 241.6 MB: the paged restore is landed and gated, and spilling that step is what
would cut it, at a measured +35–40 % on the fill and the keystroke. The 2026-11-13 round removed the per-frame work (used range, CF
statistics, chart/sparkline layouts), the per-evaluation name resolution, the per-commit store diff
and the per-formula tree rebuild on save; the remaining cheap wins are `MODE`'s quadratic count,
`VLOOKUP`/`MATCH` copying their key column, and `check_arrays` still walking the store on a sheet
that holds a multi-cell array. The
old streaming/threading/whole-column items are landed; keep the measured workbooks and
`cargo xtask bench` as the regression net.

## Platforms

| Platform | Excel | Cella |
|---|---|---|
| Windows x64 / arm64 | yes | yes (signed MSI and portable zip; also x86) |
| macOS (Apple silicon, Intel) | yes | yes (signed, notarized universal DMG) |
| Web | Excel for the web | yes (WASM; local files, no cloud) |
| iOS / iPadOS / Android | yes | no |
| Linux | no | yes (AppImage, Flatpak, deb, rpm, tarball; x86_64, aarch64, riscv64) |
| FreeBSD | no | yes |

Mobile is the gap (30–60 h for a touch layout over the same engine). Cella is ahead on
Linux, BSD and RISC-V, where Excel doesn't run.

## Ecosystem and AI

- **Add-ins:** Excel has Office JavaScript add-ins, COM/XLL add-ins, VBA, Office Scripts and
  Power Automate. Cella has its own recorded scripts, plus a control channel, MCP server and
  CLI that reach every command. VBA is out of scope (owner decision). A plugin or custom-function
  API (for example LAMBDA libraries and WASM custom functions) is the open-equivalent path: 25–40 h.
- **AI:** Excel has Copilot, the COPILOT() function, Analyze Data, Python in Excel and Flash
  Fill. Cella has Flash Fill and best-in-class agent control (any MCP client can drive every
  command headless or live), but no in-app assistant, no natural-language formulas and no
  Analyze Data. Local-model equivalents: 30–50 h; model choice needs the owner.

## Stage

**Alpha.** All six core workflows in the [alpha gate](roadmap.md#alpha-gate) pass end to end on macOS with save and reopen (two pass with non-blocking fidelity loss). Core workflows exist end to end, but depth, fidelity and file compatibility are rough
(ready ~55%, inside the 40–75% alpha band). The large-workbook gate is met: 100M cells open with
16.7 MiB live, 100k-dependent edits are 20–25 ms, and row/column structural maps are in. Not beta:
the pinned real-world corpus has not been run, a written `.xls` has not been opened in Excel,
RC4 encryption is not written, and the field crash reports wait for their machines. Distance to
beta: ~20 points of readiness and ~25–50 h, itemized in [roadmap.md](roadmap.md#beta-gates).

## Effort and calibration

Hours are **Opus 5.5 agent wall-clock hours**, one agent working sequentially, including tests
and verification.

Calibrated against this repo's history:

- **First pass, 2026-10-05 → 10-07:** M0–M13 (about 72,000 lines of Rust: engine, 478 functions,
  XLSX, UI, charts, PivotTables, PDF, MCP, CLI, web, packaging) landed in commits from 22:09 on
  10-05 to 02:08 on 10-06, built by several parallel agents with work that preceded the first
  commits; we put it at **~50–80 agent-hours** for 0 → ~50% ready, so **~1–1.5 h per point**
  for the broad first pass.
- **Recent single features:** ODS import (#100, +2,232 lines with tests) and XLSB import (#101,
  +1,212 lines) each fit in one agent session of roughly 2–3 h; the linear-recalc fix (#66,
  +477 lines) about 1 h; single-function fixes (ROUND, DATE 1900, SUMIF sizing) 0.3–0.5 h each.
  That is roughly **600–1,000 lines per agent-hour** including tests.
- **Tail factor:** what remains is verification-heavy (Excel as the oracle for files, functions
  and rendering), and much of it is large self-contained subsystems (Power Query, Solver,
  localization, `.xls`). We apply **5–7× the first-pass rate**: ~6–10 h per point of readiness.

**Parallelism:** ~70% of the work splits cleanly by area (functions, charts, pivots, formats,
localization, Power Query) across 4–6 agents with one integrator; with five agents, beta is about
40–60 wall-clock hours away. **Needs a human:** checking our files in Excel (the owner's Mac),
native-speaker review of every language, scope decisions (co-authoring, cloud functions,
in-app AI models, mobile), and Windows hardware for GPU-driver crashes.

## What works today

The inventory carried over from the 2026-10-07 ROADMAP.md, updated for what landed since. Presence, not parity: the tables above grade depth.

- Engine: A1/R1C1 formula parser with reference adjustment, dependency-graph recalculation with
  dynamic arrays (spill + `#SPILL!`), cycle detection, LET/LAMBDA/MAP/REDUCE/SCAN/BYROW/BYCOL/
  MAKEARRAY, structured table references, defined names, INDIRECT/OFFSET/INDEX references,
  505 worksheet functions (478 at M0) (math, statistics and distributions, text and regex, lookup incl.
  XLOOKUP/FILTER/SORT/UNIQUE/VSTACK, dates, financial incl. bonds, engineering incl. complex
  numbers and Bessel, database, information).
- Number formats: Excel's full format-code language (sections, conditions, colours, dates and
  elapsed time, fractions, scientific, accounting fill), General narrowing to column width.
- Files: XLSX read/write (styles, themes, merges, CF, validation, tables, comments, hyperlinks,
  charts, pictures, sparklines, print settings, defined names, shared/array/dynamic formulas),
  CSV/TSV with encoding and delimiter detection, HTML export, JSON; [XLSB](xlsb-import.md) data and limited formula import, ODS values-only import.
- Editing: cell entry with type detection and auto-formats, in-cell and formula-bar editing,
  point mode (click/drag/arrow references), reference colouring, F4 anchor cycling, function
  autocomplete and argument hints, copy/cut/paste and Paste Special (values, formats, transpose,
  operations, link, skip blanks), AutoFill series (numbers, dates, months, weekdays, custom lists,
  text+number), Fill Series, Flash Fill, find/replace with wildcards, Go To / Go To Special,
  undo/redo with history, format painter. Quick selection drags retain their final endpoint;
  the fill handle explains how to fill versus select cells.
- Formatting: fonts, fills, all border styles, alignment (wrap, indent, rotation, merge), number
  formats, 47 cell styles, 60 table styles, conditional formatting (cell rules, text, dates,
  duplicates, top/bottom, averages, data bars, colour scales, icon sets, formulas), automatic
  row heights, autofit, hide/unhide, freeze panes.
  Border presets include visual diagrams; Format Cells previews draft borders before applying.
- Data: sort (multi-level, by colour, custom lists), AutoFilter (values, custom, top 10,
  average, colour), tables with totals rows, remove duplicates, text to columns, data validation
  with error alerts, grouping/outline, subtotals.
- PivotTables: Insert/Recommended PivotTables, field list pane, compact/outline/tabular layouts,
  values on rows or columns, date grouping, sort, filters, show-values-as, refresh, and XLSX round-trip.
- Page layout & print: Page Break Preview, print settings, PDF export and printing.
- What-if: Goal Seek, scenarios, data tables. Spelling (system word list) and thesaurus.
- Draw: pen, highlighter, eraser, ink strokes and Ink to Shape. Task panes: Comments (threaded
  replies, resolve), Watch Window, Selection, Format Chart.
- Charts: column, bar, line, area, pie, doughnut, scatter, bubble, radar, histogram, waterfall,
  funnel, treemap, sunburst, box & whisker, stock and combo charts; sparklines.
- UI (egui): Excel-style title bar with Quick Access Toolbar and AutoSave, the full ribbon with
  galleries (cell styles, table styles, colour palettes, conditional formatting menus),
  contextual Table/Chart Design tabs, formula bar with Name Box, virtualised grid (smooth
  scrolling, zoom, frozen panes, text overflow), sheet tabs (rename, reorder, colour, hide),
  status bar with Sum/Count/Average and zoom, dialogs (Format Cells, Formula Builder, Find and
  Replace, Sort, Name Manager, Data Validation, Paste Special…), command palette, dark mode.
- Agents: every action is an engine command; JSON control channel in the desktop app (pointer,
  keyboard, dialogs, screenshots); MCP server (headless or bridged); CLI (`info`, `convert`,
  `eval`, `cat`, `run`, `commands`, `functions`, `mcp`, `send`).
- Platforms: macOS, Windows, Linux, FreeBSD; web (WASM via trunk). Release workflows for
  signed/notarized macOS universal DMG, signed Windows x64/x86 MSI + zip, Linux AppImage/deb/rpm/
  tar.gz + Flatpak manifest, FreeBSD tarball and a web zip.

## Not measured yet

- Pixel comparison against Excel screenshots (planned; screenshots stay in `plan/excel/`).
- Function results against Excel-computed oracles (a corpus repo is the planned home).
- Recalc and open-time benchmarks on fixed workbooks (no `cargo xtask bench` yet).
- Whether Excel opens our XLSX output without repair, across features.

## Revision history

| Date | Change | Summary |
|---|---|---|
| 2026-12-27 | minor | Documented the XLSB formula subset and cached fallback for other valid formulas. |
| 2026-12-26 | minor | Repair round (22 items), no score change: the filter popup keeps counts clear of long values and offers hover **Only this item**; PivotTable fields drag between the four zones and back to the list to remove, without a tick flash; SQL runs in its own large window over any sheet (`data.sqlTables`), and a failed query clears the old result instead of leaving it; `data.checkDuplicates` reports duplicates read-only before any removal, sorting part of a block warns, and a confirmation after a worksheet switch is refused with its reason; Clear splits into All/Formats/Contents/Comments/Hyperlinks; the seven theme names follow the interface language; Find takes grid copy/paste while open and wraps on Enter; the number-format dropdown applies by format code; align/fill on ≥65,536-cell rectangles take one style band (measured in [performance.zh-CN.md](performance.zh-CN.md)) |
| 2026-11-03 | minor | Real-world corpus run (#1 met): 3,084 readable workbooks, 0 reader failures, 635 saves with 0 mismatches, Excel 16-identical copies (16 `.xlsx` formula by formula; all 37 readable `.xls`). 4 invalid files and 111 encrypted are recorded; 449 cloud placeholders skipped. Remaining-to-beta ~8–12 h (#10) + release. No score change |
| 2026-11-03 | minor | `.xls` shapes and text boxes are read (DrawingML fragment or OfficeArt type/anchor) and verified in Excel 16; `.xls` import is met for beta, leaving OLE objects, controls and chart sheets as full scope. Remaining-to-beta ~11–29 h + release. No score change |
| 2026-11-03 | minor | `.xls` charts are read (kind and variants, series ranges, names, title, legend, anchor) and verified in Excel 16 on a five-kind workbook; remaining-to-beta ~12–30 h + release. RC4 is recorded as not an OOXML cipher: Excel refuses a hand-made RC4 `.xlsx`, so encrypted `.xls` output needs a `.xls` writer. No score change |
| 2026-11-03 | minor | Status sync, no score change: remaining-to-beta corrected from ~150–240 h to ~15–38 h + an 8–12 h release run; function counts refreshed to 514 / 523 names and 505 working; the asset evidence no longer says Excel is unlicensed (Excel 16 verifies every fixture), that slicers are not drawn, or that charts cannot be resized; PDF/print, review and localization rows now reflect shaped export, the screen-reader grid, high contrast, the status-bar accessibility entry and both encryption schemes being written |
| 2026-11-02 | trivial | Analysis ToolPak is complete: Sampling, Random Number Generation (seven distributions, seeded) and Fourier Analysis landed, with the z-Test and both two-factor ANOVAs. No score change (the row's depth estimate already counted the missing tools as partial) |
| 2026-11-02 | trivial | Analysis ToolPak: the z-Test (two sample for means) landed with its report layout and dialog fields (14 of 19 tools). No score change yet — the tool row keeps its depth estimate until the two-factor ANOVAs and the sampling tools land |
| 2026-11-02 | trivial | `.xls` pictures landed: OfficeArt drawings and the workbook's blip store are read into `Image`s with their cell/offset anchors (Excel's placement bits mapped), and a picture round-trips through the `.xlsx` writer with its media. Charts, shapes, controls and vector pictures are skipped with one warning. No score change (the file-formats depth estimate already counted pictures) |
| 2026-11-02 | trivial | `.xls` conditional formats of the CF12 kinds landed: colour scales, data bars and icon sets are read (`CondFmt12` + `CF12`, `CFGradient`/`CFDatabar`/`CFMultistate`, thresholds as `CfValueKind`, colours as `Color`, the 17 ECMA icon-set names), settled against three Excel 16-authored files (which showed Excel's percentile-as-type-7 threshold and its inverted data-bar show-value bit) and compared with the `.xlsx` copies Excel wrote. File formats' depth estimate falls by the CF12 hours (68–102 → 65–98); the percentage stays 54 (a rounding step, not a readiness point) |
| 2026-11-02 | trivial | PivotTable calculated items landed (`pivot.calculatedItem`: a formula over the field's own items, sorted last, out of the grand totals, written in Excel's `f="1"`/`<calculatedItems>` encoding and read back). Verified in Excel 16 — the oracle pivot keeps the definition across open/refresh, recomputes 116,320 and re-saves with every cell equal. No score change: the pivot row keeps its depth estimate until the real-world corpus run (gate #1) and data-model pivots, and the "~70% / ~56% / 20–32" numbers already counted calculated items as missing depth |
| 2026-11-02 | trivial | Gate #1's Excel half is evidence: the owner activated Excel 16 and `cargo xtask oracle` opens/refreshes/re-saves every fixture in it (all five agree; openpyxl readback and WPS remain). No score change yet — the file-exchange row waits for the corpus, and the pivot row for calculated items |
| 2026-11-02 | trivial | PivotTable label and value filters landed (`pivot.filterByLabel`/`pivot.filterByValue`; evaluated when set and stored as the field's hidden items, so the visible report is consistent across reopen, refresh and Excel). No score change — the pivot row keeps its depth estimate until calculated items land |
| 2026-11-02 | trivial | PivotTable number grouping landed (`PivotNumberGroup`, `pivot.group` start/end/interval, half-open buckets, `<start`/`>end` items, `rangePr startNum/endNum/groupInterval groupBy="range"` written and read back). No score change — the pivot row keeps its depth estimate until calculated items and value/label filters land |
| 2026-11-02 | trivial | `GETPIVOTDATA` landed (worksheet functions 514 / 523 names, 505 working; PivotTables lose it from the missing list): it reads the report's own label cells in every layout, matches numbers by value or shown text, names either grand total, depends on the report's written area so a refresh recalculates it, and is in the Insert Function list. No score change — the pivot row keeps its depth estimate until the remaining items land |
| 2026-11-02 | trivial | Gate #1 is owner-blocked (Excel unlicensed) and its non-Excel half now runs through [oracle.md](oracle.md): a foreign reader and a foreign application accept our packages and found a PivotTable part with an undeclared `r:` prefix. No score change — the file-exchange discount already assumed the repair proof is missing |
| 2026-11-02 | trivial | Alt text for charts and shapes with `object.setAltText`, and an accessibility check that covers them (plus tables without headers) and navigates to each issue; a PivotTable filter records its area, so a page filter on an axis field keeps its row; a data label's own font (size, bold, colour) is modelled at the chart, series and point level and set from the pane; a chart element is selected by clicking it; per-point marker size is settable; custom error-bar references are editable in the pane; gate #4 met, no score change |
| 2026-11-02 | trivial | Timeline range handles drag on the sheet (resize either end or slide the band, days snap, one undo step); no score change because the row already counted the modelled range |
| 2026-10-30 | trivial | Corrected the PivotTables row: the widget UI, an editable timeline range and PivotCharts (`insert.pivotChart`, 10-11) are landed, so the remaining list is the timeline handles' drag, calculated items, value/label filters, grouping, GETPIVOTDATA and the page-filter row |
| 2026-10-30 | minor | `.xls` gained validation, conditional formats, hyperlinks and frozen panes (matched to the `.xlsx` reader, spec-derived only); file formats 52% → 54%, hours 70–105 → 68–102 |
| 2026-10-30 | minor | Text is shaped on **both** paths: the grid and in-cell editor draw bidi runs in visual order with a visual caret, and PDF export shapes with cluster-exact `ToUnicode`. Page/print/PDF ready 58% → 62%, localization 10% → 15%, feature breadth 77% → 78%, ready for real work 54.6% → 54.8%; arithmetic recomputed from the tables |
| 2026-10-30 | major | Consolidated re-score after the 10-29/30 wave: ready for real work 51.6 → 54.6 (charts 30 → 55, PivotTables 45 → 56, formula 72 → 78, functions 82 → 86, editing 70 → 73, PDF 55 → 58, review 40 → 44; file formats, UI/UX and stability +2 each), mainstream practitioner 50.6 → 56.1, essentials 63.1 → 66.7, feature breadth 75 → 77, catalog 280/295. Arithmetics recomputed from the tables, not adjusted by hand |
| 2026-10-29 | minor | Large-workbook beta gate met: 100M cells 16.7 MiB live / 183 MiB peak with cold paging, 100k edit 20–25 ms, 1M rows, row and column structural maps; the performance readiness score is left conservative until M20/M19 polish closes and beta re-scores |
| 2026-10-28 | minor | Whole-sheet operations: bulk edits scan blocked arrays once for the union of changed cells; Remove Duplicates on 1M×10 is 12 s (was 91), Sort 3.2 s, Fill Down 1M rows 1.45 s, and sort/remove duplicates/setValues cap at 12M cells (1M×20 refused in 1.3 s) |
| 2026-10-27 | minor | Recalculation performance: independent formulas now run on up to eight threads (leaves wave by wave); the 100k-dependent edit is 20–25 ms end to end (was 65–75 single-threaded, 245 before the round) and 1M is 208–277 ms — the recalculation-threads and `< 100 ms` rows are updated |
| 2026-10-27 | minor | Recalculation performance: the 100k-dependent edit is 65–75 ms (was 245) and a full recalc 134–147 ms (was 281–289), single-threaded — the `< 100 ms` target in the performance table is met |
| 2026-10-21 | minor | Page Setup paper sizes: `B4`/`B5`/`B6` are the JIS sizes Japanese Excel uses (ISO B4/B5/B6 by name), and Japanese Postcard, Japanese Double Postcard, the chou/kaku envelopes and A6 are added; PDF MediaBox and `file.print` follow, and the Size menu lists them |
| 2026-10-18 | trivial | Stale chart notes: all chart kinds survive XLSX round-trip (PRs #158, #161) and trendlines landed |
| 2026-10-16 | minor | Advanced Filter copy-to clears only its actual output and rejects overflow without changing cells (#1031) |
| 2026-10-15 | minor | Row auto-fit: line breaks count only in wrapping cells (Excel: wrap off shows one line, AutoFit gives one line); unwrapped multi-line cells from files no longer grow rows on open (no score change) |
| 2026-10-12 | minor | Essentials AutoFit evidence: rows auto-fit oversized fonts on open and row formatting (#833) |
| 2026-10-12 | minor | Sheet tabs: reveal the selected tab on navigation and resize while preserving manual scrolling (#681); no score change |
| 2026-10-12 | minor | PivotTables: values on rows (Σ Values in Rows at any position, all three layouts; `pivot.moveField` and the field pane move it; `dataOnRows` round-trips) (no score change) |
| 2026-10-11 | minor | Stability: command-sequence fuzz harness (`crates/engine/tests/command_sequence_fuzz.rs`) checks random command sequences against undo/redo, XLSX round-trip, full-recalc and structure invariants; the sequence bugs it found are fixed (no score change) |
| 2026-10-11 | minor | Password-encrypted workbooks open (#11): Essentials file-opening work 24–36 h |
| 2026-10-11 | minor | Worksheet functions 505 / 523 (96.6%; 496 working): ODDFPRICE, ODDFYIELD, ODDLPRICE, ODDLYIELD |
| 2026-10-11 | minor | Worksheet functions 503 / 523 (96.2%; 494 working): PERCENTOF, EUROCONVERT |
| 2026-10-11 | minor | Worksheet functions 502 / 523 (96.0%; 493 working): BAHTTEXT |
| 2026-10-11 | minor | Worksheet functions 502 / 523 (96.0%; 493 working): TRIMRANGE |
| 2026-10-11 | minor | View › Formula Bar and Zoom 100% are engine commands (CLI/MCP); catalog 258 → 260 / 290 (#289) |
| 2026-10-11 | minor | Review › Allow Edit Ranges; catalog 258 → 259 / 290 (#307) |
| 2026-10-11 | minor | PivotTables: calculated fields (`pivot.calculatedField`) |
| 2026-10-11 | minor | PivotTables: PivotCharts (`insert.pivotChart`) |
| 2026-10-10 | minor | Readiness-by-audience table: hours to ~95% for each of the three numbers (full 650–1,050, mainstream 200–310, essentials 60–100). Full number confirmed as the additive weighted sum over the written dimension weights (no change) |
| 2026-10-10 | minor | Added Mainstream practitioner (~50%) and Essentials user (~63%) with written weights and discounts, and user-evidence counts; re-checked the full number after the 10-10 merges (charts 38→30, localization 5→10; still 51.6, ~50%) |
| 2026-10-10 | minor | Stage checked against the new alpha gate (six core workflows, all pass): stays alpha |
| 2026-10-10 | major | Created. Full re-measure against Excel for Mac 16.113.4: functions 501 / 523 measured against Microsoft's list, catalog 258 / 290, breadth ~75%, ready ~50%, alpha; replaces the estimate tables previously in ROADMAP.md and keeps its "Working today" inventory |
