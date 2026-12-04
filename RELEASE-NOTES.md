# Cella 0.14.0

This release is about the two things people asked for most: a ribbon that reads like the one they
already know, and a way to join and summarise sheets without writing a nest of formulas. `SELECT …
FROM Sheet1 JOIN Sheet2 …` now runs inside the workbook and its answer stays refreshable; the tab
strip and ribbon together are **111 px** instead of 126.

- **Ribbon, rebuilt.** Every tab — Home through Automate, plus the contextual table, chart and
  header/footer tabs — is one flat two-row band: an icon with its name under it, a caret when it
  opens a menu, and a wider cell only where it acts on cells. No more stacked button strips.
- **SQL in the workbook.** Data ▸ SQL runs a query over the sheets (each sheet's used range is a
  table), writes the answer to a sheet, and can save it as a named query that refreshes — from the
  Queries pane, from the toolbar's Refresh All, or from a right-click on its answer.
- **Compare two ranges.** Data ▸ Compare Ranges marks what only the left or only the right list has,
  or walks two same-shaped ranges cell by cell; the ranges can be picked on the sheet.
- **External links.** Edit Links lists the workbooks a file points at, repoints one at another file,
  and breaks one by substituting the values its cache holds.
- **Text reads like the reference.** Cell text is rasterized on a subpixel grid again, with a colour
  strength (default 0.85) that lands on the fringe share the reference application measures.

| | |
|---|---|
| Ribbon chrome, tabs + band | 126 px → **111 px** |
| Home tab, every group, English | 1305 px (fits a 1440-wide window) |
| Subpixel text, cost per frame | +0.16 ms idle, +0.20 ms scrolling, +0.29 ms jumping |
| Ink with subpixel text | +3.6 % (what makes a stem solid, not heavier text) |

## Installing

Windows: `cella-0.14.0-windows-x64.zip` (portable; unzip and run) or the MSI. macOS and Linux
artifacts are built by the packaging scripts; no upgrade step is needed for this version.

## Not verified in this build

The macOS and Linux gates, the pinned corpus and the packaging scripts were **not run** here —
this release was cut on Windows. The browser build is gone: 0.14.0 has no web artifact, and the WASM
code paths were deleted rather than left unbuilt.
