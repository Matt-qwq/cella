# The pinned corpus

> **Last reviewed:** 2026-12-02 · **Last updated:** 2026-12-02 · **Change:** `--keep` and `--excel` — Cella's saved
> copies are kept under their own names and opened in Excel 16, with the published file as the control.

[`cargo xtask corpus <dir>`](../xtask/src/corpus.rs) opens every `.xlsx` in a directory, saves and
reopens a sample, and reads the copy back through openpyxl. It needs a corpus; this is the one to use,
and the one CI can fetch without shipping binaries.

## What it is

Eighteen workbooks authored by other tools (Apache POI's `test-data/spreadsheet`, **Apache-2.0**), one
per feature area: a pivot table, charts and a chart sheet, conditional formats, tables, data
validation, comments, dates and number formats, hyperlinks, 50,000 merges, shared formulas, inline
strings, styles, a text box, unicode sheet names, reordered sheets, and a matrix-formula corpus. They
are fetched at run time and **never committed** (AGENTS.md: no binary fixtures).

## Fetch and run

```text
cargo xtask corpus --fetch              # into target/pinned-corpus
cargo xtask corpus --fetch --all        # save and reopen every file, not one in five
cargo xtask corpus --fetch <dir>        # somewhere else
cargo xtask corpus <dir> --all --keep <out> --excel    # and open both in Excel
```

`corpus/pinned.txt` pins the source by **commit** (the bytes cannot move under a tag) and each file
by byte count and sha256. A file that does not match is **refused**, not tested: a corpus that
silently changed would prove nothing. `curl` does the download; on Windows the system proxy (the one
the browser uses, from `Internet Settings`) is passed through, because curl reads only the
environment.

## What a run proves

The last run (2026-12-02, Excel 16.0 build 20625, this machine):

```text
18 file(s): 18 opened, 0 failed, 0 warning(s); 18 save/reopen, 0 mismatch(es); foreign readback with python
excel: 17 opened; 1 refused as published too, so not our writer's doing
```

Two files read back as `EMPTY` through openpyxl — `57893-many-merges.xlsx` (50,000 merges and no
values) and `WithTextBox2.xlsx` (a text box on a sheet with no cells). That is what those files are,
not a loss: the same files read as empty through openpyxl before Cella touches them.

## Opening the result in Excel (`--keep` and `--excel`)

A save that only Cella can read proves the writer and the reader agree. `--keep <dir>` writes each
saved copy to that directory under the workbook's own name (`0000-123233_charts.xlsx`) and lists the
pairs in `saved-copies.tsv`; `--excel` then opens **both** files of every pair in an installed
spreadsheet application and fails the run when a file the application accepts as published is refused
after Cella saved it. A file it refuses before Cella touched it is reported and passes: the defect is
in the published file, not in the writer.

With `DisplayAlerts` off, an application that needs to repair a file raises a COM error instead of
showing a prompt (measured by truncating a sheet part of a healthy workbook), so the check runs
without a dialog, without a timeout, and without a human. The application's own re-saves stay in
`<dir>/excel-out` for inspection.

Requires Windows, PowerShell and Excel; the corpus run itself stays cross-platform.

## Adding a file

Append `name<TAB>size<TAB>sha256` under the manifest's `url` line, with the size and hash of the file
at that pin. A test (`xtask/src/corpus.rs::manifest_tests`) refuses a name that is not a plain file
name, a size of zero, a short hash, a non-https prefix, and a corpus that has lost its pivot, chart
or comments coverage.

## Limits

- The pin is a commit of someone else's repository. If it ever disappears the corpus needs a new pin;
  the hashes stay valid for the files themselves.
- `cargo xtask ci` stays offline; the corpus run is its own command (`docs/roadmap.md`'s release
  checklist), and a machine without `curl` is told so instead of testing something else.
- Eighteen small workbooks prove feature breadth, not scale; the 1M-row and 100M-cell workbooks are
  built in code by the perf rulers (`cargo xtask perf`, `docs/performance.zh-CN.md`).