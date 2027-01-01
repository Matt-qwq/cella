# SQL queries over worksheet data

Cella runs read-only SQL over the sheets of the open workbook with a bundled in-memory engine
(DuckDB on the desktop build; a build without the `sql-engine` feature says so instead of
pretending). This page describes the user-visible behaviour and the commands behind it.

## Run, preview, then write

`Data ▸ SQL` opens a non-modal editor window. `Run` (or `Ctrl+Enter`, `Cmd+Enter` on macOS) only
previews: it creates no sheet, changes no cell, selection, undo step or save state. A non-empty
selection runs that selection; otherwise the complete statement at the caret runs; with a single
statement the whole text runs. Semicolons inside strings, quoted identifiers, dollar-quoted
strings and comments never split a statement.

The result table is paged in memory (200 rows × 64 columns per page), scrolls both ways, keeps
its header fixed, sorts a whole column as a preview view (stable; blanks last; numbers numeric,
text lexicographic), copies the selected rectangle with or without column names, and shows the
selected cell's full value. NULL, the empty string, zero, booleans and error codes are displayed
differently. Writing uses the full result in the SQL result order, not the preview sort order.

`Write to sheet…` expands the destination (a new or existing sheet and anchor cell), shows the
exact range and how many occupied cells would be overwritten, and writes only after an explicit
confirmation. The write is one transaction and one undo step; a stale preview (the workbook or
the previewed SQL changed since it was taken) cannot be written and has to be run again.
Changes to the editor's SQL, header switch, source mappings or workbook data mark the shown
result stale; moving the target only re-checks that target.

## Saved queries

`Save query…` / `Ctrl+S` saves a recipe (SQL, table mappings, header switch and, for a bound
query, its target and last size) with the workbook. It does not execute the query, write cells,
or save the file to disk. A new query is a definition only and does not take part in refresh
until it is written to a sheet. `Refresh saved`, the Queries & Connections pane, the result
sheet's context menu `Refresh Query`, the Data tab's `Refresh All` and its shortcut all use the
same refresh command and the same feedback: a query that fails leaves the workbook, selection
and history untouched, and the report names the query, the reason and the affected range.
A batch never counts a failed or skipped query as refreshed; the report, per-item results,
attempted count and skip reasons are structured fields as well as readable text.

Saved queries can be starred, renamed, duplicated (as an unbound definition, so two queries do
not fight over one result area), deleted (the result cells stay and undo restores the
definition) and refreshed individually or together. In a batch, a query that reads another
saved query's result sheet runs after it; queries whose result sheets depend on each other in a
cycle are skipped with a reason.

## Trust, conflicts and refresh safety

A query read from a file is untrusted in a new session until the user reviews its source and
target and explicitly authorizes a refresh. Batch refresh skips untrusted queries; opening a
workbook never runs SQL. The workbook's SQL runs in a sandboxed engine: one read-only statement,
no external file access, no network, no extension loading or installation, and the configuration
is locked. Statements that inspect the engine catalogue are refused by the single-statement
reader or fall back to the full source load where relevant.

A refresh may clear or replace only cells this session wrote for that query, proven by a cell
snapshot and a sheet-identity epoch, and only within the difference between the old and new
result rectangles. Hand edits, a deleted and recreated result sheet with the same name, merged
cells, arrays, protected cells, occupied cells in an expanded area, and overlaps with another
saved query's result are conflicts: nothing is changed and the report names the target and
range. A refresh that shrinks or changes column count clears only the stale cells, keeping
styles, comments and everything outside the result; dependent formulas recalculate.

## Isolation and history

Preview tasks run on a worker thread over an immutable snapshot of the workbook. Each tab has at
most one current request; a new run or cancel interrupts the old one, and late or stale results
are discarded. Closing the window, switching workbooks or closing the document cancels the
tasks; temporary results live only in memory, are bounded (1,000,000 cells per preview,
200 rows × 64 columns per page request, 8 results per workbook) and are never written to the
file. A workbook's session history keeps the last 50 runs (consecutive identical runs collapse;
8,000 characters per statement; 256 KB total); oversized statements are reported as omitted,
not truncated. History and favorites of draft text are session state, not workbook data; only
saved query definitions and their favorite flag are stored in the file.

## Commands

All commands work from the control channel, CLI/MCP and the engine tests; programmatic calls
never open dialogs.

| Command | Undo | Purpose |
|---|---|---|
| `data.sqlPreview` | query | Run one read-only statement and return a temporary result id, columns, row count, first page and elapsed time. |
| `data.sqlPreviewPage` | query | Page or sort a stored preview (≤200 rows × ≤64 columns per request); never re-runs the SQL. |
| `data.sqlWriteResult` | yes | Write a complete stored preview to a target as one undo step; refuses stale previews and conflicts. |
| `data.sqlQuery` | yes | Existing explicit write command: compute and write, optionally saving a named recipe. Keeps its `preview` (first 20 rows) field. |
| `data.sqlRefresh` | yes | Refresh one named query (`authorize` for the first refresh of a file query) or every query; returns `refreshed`, `errors`, `queries`, `attempted`, `results`, `skipped`. |
| `data.sqlSave` | yes | Save or update a definition without running it or writing cells. |
| `data.sqlList` | query | List saved queries with target, size, header, tables, bound and authorized state, and favorite flag. |
| `data.sqlTables` | query | List sheets as tables with state, range, row count, columns and sampled column types (`typesSampled`). |
| `data.sqlStar` / `data.sqlRename` / `data.sqlDelete` / `data.sqlDuplicate` | yes | Manage saved queries without touching result cells. |
| `data.sqlHistory` / `data.sqlHistoryRecord` | query | Read/clear the session run history, or record a failed/cancelled run. |

## Workbook file format

Saved SQL queries live in their own versioned part, `xl/cella/sql-queries.json`, separate from
the ordinary Get & Transform queries and model PivotTables so one broken part cannot take the
others down. A workbook with no saved queries writes no such part; removing the last query
removes it on the next save. The reader bounds the part size (8 MB), query count (10,000),
statement length, table mappings, names and result areas, and reports malformed, oversized,
duplicate-name or unknown-version entries as warnings while still opening the workbook. The part
is Cella's own, not an Excel external connection: Excel and WPS will not execute it and may
drop the private part if they rewrite the workbook. The file contains the SQL in plain text and
is shared with whoever receives the workbook; history and preview results are never stored.

Last reviewed: 2027-01-02.
