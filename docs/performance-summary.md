# Performance, in one page

> **Last reviewed:** 2026-12-02 · **Last updated:** 2026-12-02 · **Change:** created — the summary a person can
> quote, with the date and the command behind every table.

Every number here names when it was measured and how to reproduce it. The detail, the method and
the per-scenario gate live in [performance.md](performance.md), [external-benchmark.md](external-benchmark.md)
and [performance-report.md](performance-report.md); this page is what those add up to.

## Against Excel and WPS

One file, three products, the same machine: 1,000,000 rows × 8 columns, 2,000,000 formulas, 70 MB,
written by Cella. All three opened it, made the same edit (`B1 = 3`, which recalculates a
million-cell chain) and ran a full recalculation; all three agreed on the answer cell. Excel and
WPS were driven through COM. Measured **2026-11-23**, three passes each, medians
([protocol and ranges](external-benchmark.md)).

| operation, 1M rows × 8 columns | Excel 16.0 | WPS 12.1 | Cella |
|---|---:|---:|---:|
| open the 70 MB file | 8.64 s | 11.05 s | **2.46 s** (3.5× Excel) |
| edit `B1` → the 1M-cell dependent chain | 0.171 s | 14.94 s | 0.157 s |
| **full recalculation (F9), 2M formulas** | **0.073 s** | — | 0.307 s (**4× slower**) |
| Replace All over every used cell | 13.512 s | 6.886 s | **4.48 s** (3× Excel) |
| paste 6,000,000 cells | 6.947 s | 3.881 s | **1.06 s** (6.5× Excel) |
| insert a column at C (shift 1M rows) | 0.941 s | 0.497 s | **0.017 s** (55× Excel) |
| delete it again | 1.365 s | 0.452 s | **0.013 s** (105× Excel) |
| apply a data bar to 6,000,000 cells | 0.165 s | 0.035 s | **0.0011 s** |
| working set after opening | **577 MB** | 981 MB | 857 MB |

**Where we lose, said plainly:** a full recalculation is 4× slower than Excel's (0.307 s against
0.073 s on two million formulas), and Excel's working set is smaller. Those are the two rows a
competitor should quote back at us; everything else in the table is ours.

**Read the filter row with care.** Cella's AutoFilter marks the range and hides rows lazily
(0.0008 s); Excel and WPS build the filter structure and dropdown state up front (0.059 s and
0.091 s). That is a design difference, not a speed contest — clearing it is 0.007 s for all three.

## The thing a person feels

A spreadsheet is used a keystroke at a time, so the numbers that matter are the ones you cannot see
in a stopwatch on a big operation. Measured **2026-12-01** at 1,000,000 rows, release build:

| what | time | how |
|---|---|---|
| a keystroke becomes a frame | **0.95 ms** p50, 1.12 ms p95 | `bench_feel --rows=1000000` |
| Enter commits and recalculates | 1.55 ms | same |
| one frame of the whole window, idle | 1.0 ms | `cargo xtask bench-ui` (2026-11-26) |
| one frame while scrolling a page | 2.0 ms | same |
| one frame after a 60,000-row jump | 1.7 ms | same |
| a whole-column selection, first frame | **1.10 ms** (was 57.08 ms before 12-01) | `bench_feel` |
| undo of an edit a million rows down | **1.46 ms** | same |
| the frame that marks that undo | 1.33 ms | same |
| an applied AutoFilter, 1M rows | 0.0008 s | `cargo xtask perf` |

## What it costs in memory and on disk

- **776.6 MB** of live heap for 1,000,000 rows × 6 columns with 2,000,000 formulas, and 70.4 MB for
  the same workbook as `.xlsx` ([the breakdown](performance-report.md), 2026-11-24).
- A million-row sheet that loses 700,000 rows folds its page file back on save: **18.5 → 5.5 MiB**
  in 26 ms (gaps §2, 2026-12-01).

## Why it is fast, in five sentences

Cells are a columnar store with per-band bitmaps and shared text and number tables, not a map of
cell objects; a frame reads only the bands the viewport touches. Formulas compile to a graph with
precedent areas, so a full recalculation walks the graph instead of re-parsing text. Every undo step
is a page-file snapshot shared by `Arc`, so undo costs a pointer swap and a restore, not a copy.
Charts, conditional formats and the pivot caches are built lazily and cached against the document's
revision. And the expensive paths are measured by a gate on every release, so they stay measured.

## How to check any of this yourself

```text
cargo xtask perf                 # the 59-scenario gate at 100k and 1M rows, against xtask/perf-budgets.txt
cargo xtask perf-report          # rewrites docs/performance-report.md with the numbers above
cargo xtask bench-ui             # the frame-time ruler (docs/performance-ui.md)
cargo run --release -p cella-ui-egui --example bench_feel -- --rows=1000000   # typing latency
cargo xtask corpus --fetch --all # 18 real-world workbooks: open, save, reopen, foreign readback
```

## What this page does not claim

- No other machine, no other file. Every number is the development machine (Windows 11,
  Ryzen 7 9700X, 32 GB) and the reference file named above; the run-to-run spread is about 10 %, so
  a single run is not a verdict.
- The Excel and WPS numbers come from **observing** those products through COM on the same file —
  the same protocol, not their best case or ours.
- WPS was not asked for a full recalculation: its edit already takes 15 s on this file.
- Timing on a machine that is building something else is not a measurement. Every table here was
  taken on an idle one.