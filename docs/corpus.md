# The pinned corpus

> **Last reviewed:** 2026-12-01 · **Last updated:** 2026-12-01 · **Change:** created — `corpus/pinned.txt` plus
> `cargo xtask corpus --fetch`: eighteen real-world workbooks from Apache POI's test data, pinned by commit
> and sha256-verified before they are read.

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
```

`corpus/pinned.txt` pins the source by **commit** (the bytes cannot move under a tag) and each file
by byte count and sha256. A file that does not match is **refused**, not tested: a corpus that
silently changed would prove nothing. `curl` does the download; on Windows the system proxy (the one
the browser uses, from `Internet Settings`) is passed through, because curl reads only the
environment.

## What a run proves

The last run (2026-12-01, this machine):

```text
18 file(s): 18 opened, 0 failed, 0 warning(s); 18 save/reopen, 0 mismatch(es); foreign readback with python
```

Two files read back as `EMPTY` through openpyxl — `57893-many-merges.xlsx` (50,000 merges and no
values) and `WithTextBox2.xlsx` (a text box on a sheet with no cells). That is what those files are,
not a loss: the same files read as empty through openpyxl before Cella touches them.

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