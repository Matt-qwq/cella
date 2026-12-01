# Chart parity

> **Last reviewed:** 2026-11-27 · **Last updated:** 2026-11-27 · **Change:** minor (a data label's typeface and italic: `a:latin@typeface` and `i` on a classic and a chartex part, field-by-field across chart → series → point, in the pane, the grid and the SVG export; the label's fill and callout shape are still unmodelled). Earlier: minor (a chart's data table: the four `c:dTable` flags modelled, read, written and drawn under the plot, with `chart.addElement` `dataTable` and the Format pane's Data Table section) · **Target:** Microsoft Excel (Microsoft 365), Excel for Mac 16.113.4

Excel's chart types and chart elements against Cella. Part of
[target-app-parity.md](target-app-parity.md). **Breadth ~50%, ready ~40%, 25–40 h** (estimated).

Sources: `crates/model/src/features.rs` (`ChartKind`, `Chart`, `Series`, `AxisOptions`,
`LabelOptions`, `ErrorBars`, `PointFormat`), `crates/chart/src` (layout and rendering),
`crates/xlsx/src/chart.rs` (DrawingML chart parts) and `crates/xlsx/src/chart_patch.rs` (patching an
edit into a kept part), the option matrix below, merged PRs #62, #116,
#158 and #161, and issue #190.

## Chart types

| Excel type | Excel subtypes | Cella | Notes |
|---|---|---|---|
| Column | clustered, stacked, 100% stacked, 3-D clustered/stacked/100%, 3-D column | 3 of 7 | no 3-D |
| Bar | clustered, stacked, 100%, 3-D ×3 | 3 of 6 | no 3-D |
| Line | line, stacked, 100% stacked, with markers ×3, 3-D line | 3 of 7 (line, with markers, stacked) | no 100% stacked; smoothed lines landed (#62) |
| Pie | pie, 3-D pie, pie of pie, bar of pie, doughnut | 2 of 5 (pie, doughnut) | no exploded, pie of pie, bar of pie |
| Area | area, stacked, 100%, 3-D ×3 | 2 of 6 | no 100%, no 3-D |
| X Y (scatter) | markers, smooth lines (±markers), straight lines (±markers) | 2 of 5 | no smooth lines |
| Bubble | bubble, 3-D bubble | 1 of 2 | |
| Stock | high-low-close, open-high-low-close, volume-HLC, volume-OHLC | 1 kind | |
| Surface | 3-D surface, wireframe, contour, wireframe contour | 0 of 4 | |
| Radar | radar, with markers, filled | 1 of 3 | |
| Treemap, Sunburst | 1 each | 2 of 2 | |
| Histogram, Pareto | 2 | 1 of 2 | no Pareto |
| Box & Whisker | 1 | 1 of 1 | exclusive (default) and inclusive quartiles per series; XLSX round-trip; `chart.set {quartiles}` changes all series |
| Waterfall, Funnel | 2 | 2 of 2 | written as chartex parts (PR #161); kind survives a round-trip |
| Chart sheets | any chart on a sheet of its own | yes | `chart.moveToSheet` / `chart.moveToObject` (11-14): the tab is present with its glyph, the chart fills the viewport keeping its proportions, clicks still pick elements, and the whole round trip keeps page setup, margins, header/footer and printer settings |
| Filled map | 1 | 0 | needs geographic boundary data (licensing decision) |
| Combo | custom combinations, secondary axis | yes: any series on a secondary axis (`chart.setSeriesAxis`, the Format pane's checkbox, `y2_axis` with its own bounds/unit/log/reverse/crossing/display units/number format), series read back in `c:order`, the two groups sharing one category slot edge to edge and centred (pinned by tests), and **a bar chart's secondary axis keeps the chart horizontal** (`barDir="bar"`, the second value axis along the top as `axPos="t"`). Still open: a stacked group of a combo is written `clustered`, a combo mixing directions (columns + bars) is drawn along the primary group's direction, per-group `gapWidth`/`overlap` are not modelled, and a click on the secondary axis reports the primary one | |
| **Total** | ~60 subtypes | **25 (~42%)** | usage-weighted breadth higher (~65%): column, bar, line, pie and scatter dominate |

## Chart elements and formatting

| Element | Excel | Cella |
|---|---|---|
| Move and resize the chart object | yes | yes (#190): eight handles (corners and edge midpoints) work on charts, pictures, shapes and slicers; a left/top drag carries the anchor, Shift keeps the aspect ratio, a 20-point minimum size holds, Esc cancels the drag and arrow keys nudge (Shift+arrow resizes); the Format Chart Area Size fields stay. Dragging stops at the sheet's top-left |
| Chart title, axis titles | text, linked to cells, full formatting | text, and **all three titles' own fonts** since 11-30 (size, weight, italic, typeface, colour — `c:title/c:tx/c:rich/a:p/a:pPr/a:defRPr`), read, written, patched, drawn and set from `chart.set`'s `titleFont*`/`xTitleFont*`/`yTitleFont*` and the pane. No title is linked to a cell |
| Legend | position, overlay, formatting, per-entry delete | position, **overlay** (`c:legend/c:overlay`, drawn inside the plot area, chartex too) and **per-entry delete** (`c:legendEntry`, stored on the series so it follows a reorder); both read, written, patched and driven by `chart.setLegend`. Formatting is kept XML only |
| Data labels | value, category, series, percentage, from cells, callouts, position, font | value, percentage, series, category and legend key; position, separator, number format; per series; per point shown/deleted. A label's own **font** (size, weight, **italic**, **typeface**, colour) is modelled at the chart, series and point level (`c:dLbls/c:txPr`, `c:dLbl/c:txPr`), read, written, patched and drawn, with the point's field winning over the series' and the chart's field by field; so are its **own box fill** and **callout shape** (rect/rounded) and **text from cells** (`c:strRef`) — all landed 11-27; a point's own **number format** (`c:dLbl/c:numFmt`) landed 12-01. The Format pane's Data Labels and Data Point sections set all of it through `chart.setDataLabels` |
| Gridlines | major/minor per axis, formatting | **major and minor on the value axis, the category axis and a scatter chart's X** (`c:majorGridlines`/`c:minorGridlines` on `valAx`/`catAx`/`dateAx`, radar rings, dashed and lighter minor lines, geometric means on a log axis, 400-line cap on a dense category axis); read, written, patched and driven by `chart.setGridlines`. Line formatting is **modelled since 12-01** as `Chart.x_major_line`/`x_minor_line`/`y_major_line`/`y_minor_line` (colour, width, dash — read from `c:spPr`, written back, patched, set from `chart.formatGridlines` and the pane, drawn) |
| Axis options | min/max/units, log scale, reverse order, crossing point, display units, date axis, number format | min/max, major unit, **minor unit** (`c:minorUnit`, drawing minor gridlines at the fixed interval), log base, reverse order, crossing point, display units (nine built-ins), number format and the **tick labels' own font** (`c:txPr`: size, weight, italic, typeface, colour); read, written and drawn on the value axis, the category axis and the secondary axis. A **date axis** (`c:dateAx`) since 11-30: `AxisOptions.date`, `baseTimeUnit` and the unit the major interval counts are modelled, read, written and patched (the element is **renamed** `catAx` ↔ `dateAx`, every child kept) and set from `chart.setAxis {dateAxis, majorTimeUnit}`; and the plot places its points at their dates, with ticks at the major unit (days, or a calendar month/year step), labels in the axis's number format, and columns as wide as the smallest gap between dates. The Format pane's Format Axis section drives all of it (`chart.setAxis`), showing **Auto** per field, a **Date axis** checkbox and a **Units** list on a date axis, and offers only the fields the axis kind can store |
| Secondary axis | any series | any series through `chart.setSeriesAxis` (the model side of Change Chart Type → Secondary Axis) and the Format pane's Series Options checkbox; the chart becomes a combo and the series can keep or change its kind. Its own bounds, unit, log scale, reverse, crossing, display units and number format are modelled (`y2_axis`; `chart.setAxis` `axis: "y2"`), written and drawn. A combo chart reads its series back in `c:order`, not the file's group order |
| Multi-level category axis (a category range two or more columns wide beside the values: year beside month) | the outer levels grouped under the labels with separators | read (`multiLvlStrRef`), drawn (rows under the labels; columns beside them in bar charts; up to three outer levels), written back with Excel's level caches |
| Trendlines | linear, exponential, logarithmic, polynomial, power, moving average, equation and R² | all six types, several per series, name, forward/backward forecast, set intercept, equation and R² label, line colour/width/dash; read, written and drawn on 2-D column, bar, line, area, scatter and bubble series; `chart.addElement` `trendline` adds/removes them. No Format Trendline pane, label position/number format not kept |
| Error bars | fixed, %, standard deviation/error, custom | each series: fixed, percentage, standard deviation, standard error and custom (plus/minus references or array constants), both/plus/minus directions, end caps on/off; read, written and drawn on 2-D column/bar/line/area/scatter/bubble. The Format pane's Error Bars section sets the four numeric kinds, amount, direction and caps; custom bars need the command. Line colour/width is not modelled (drawn in the series colour) |
| Up/down bars, high-low lines, drop lines, series lines | yes | **missing** |
| Data table under the chart | yes | **column, bar, line and area charts (and compatible combos)**: `ChartDataTable` holds the legend keys, the horizontal and vertical borders and the outline (`c:dTable`, Excel's defaults on), read, written, patched and drawn under the plot — the category labels, the outer levels and the source values formatted with each series' number format, with the series names and keys in a stub beside the value axis. `chart.addElement` `dataTable` (and `chart.set`, `dataTable*`) turns it on or off; the Format pane's Data Table section drives the same command, and a kind without a table in Excel refuses one with its reason. A table that cannot fit (more than 128 categories, more than 32 series, less than half the chart's height) says so instead of shrinking to nothing |
| Per-series / per-point fill, line, marker, effects | Format pane for every element | series colour; per-point fill, line, marker colour and marker size plus label deletion, read, written and drawn (pie, doughnut, treemap, sunburst, column, bar, line, scatter, bubble). **chartex kinds take a point's fill and outline too** (`cx:dataPt/cx:spPr`, drawn on the funnel band, treemap box, waterfall bar, box-and-whisker box and histogram bin) **and a label font at chart, series and point level** (`cx:txPr`, resolved field by field, plus position and the three visibility flags) since 11-14; markers are refused there because no chartex kind draws one. The Format pane's Data Point section sets a point's fill, line, marker and marker size (markers only where they are drawn) and clears the point; clicking a bar, area, slice, marker, data point, legend entry or axis label **on the sheet** selects it in the pane, with Excel's two-step gesture (the first click selects the chart). No effects, pattern fills or a pane for shapes/pictures/slicers |
| Chart area and plot area fill | solid, gradient, picture | **solid fills** since 11-30: the chart area's (`c:chartSpace/c:spPr`) and the plot area's own (`c:plotArea/c:spPr`) — read separately, written, patched, drawn (the plot fill under the gridlines) and set from `chart.set {areaFill, plotFill}` and the pane's two Fill rows. Gradients, picture fills and borders are not modelled |
| Chart styles and colour palettes | ~16 styles × colour sets | style number stored, own palettes |
| Chart sheets | yes | **kept, not editable**: not shown, and written back unchanged in their place on save (#727); left out when a sheet they plot is deleted or renamed. No F11 / Move Chart > New sheet |
| Chart templates (`.crtx`) | yes | `chart.saveTemplate` writes the chart part (and its style/colour parts) as a `.crtx` package; `chart.applyTemplate` reads one through the package's relationships and applies its type and formatting, keeping the chart's data, series names and titles. Verified both ways in Excel 16 (a Cella-written template applied in Excel: type 51 → 4, legend on → off, title and values kept). The Chart Design tab's **Save as Template** and **Apply Template** buttons open the file dialog and pass the path to the commands |
| Recommended Charts | yes | dialog with recommendations from the data's shape (own heuristic) and an All Charts list, live previews (#215) |
| Switch Row/Column, Select Data | yes | yes (Switch on charts read from files landed in #116); Select Data dialog: data range, remove series, Horizontal (Category) Axis Labels (#287). No series add/edit or hidden/empty cell options |
| Sparklines (line, column, win/loss, markers, axis) | yes | line, column, win/loss |
| PivotCharts | yes | Insert ▸ PivotChart (`insert.pivotChart`): bound to a PivotTable's report, rebuilt on refresh and layout changes, `c:pivotSource` round trip; no field buttons, innermost category level only |
| Animation on data change | yes (Windows) | no |


## Option matrix

What Cella models, reads, writes and draws. "Survives" means open → save without editing →
reopen gives the same option (`crates/xlsx/src/tests/chart_options_roundtrip.rs`); "drawn" means
`crates/chart` uses it, so a saved option and the picture agree.

| Option | Fields | Read | Written | Drawn | Notes |
|---|---|---|---|---|---|
| Value-axis bounds | `min`, `max` | yes | `c:scaling/c:min`, `c:max` | yes | a bound on the wrong side, or min ≥ max, is ignored rather than drawn upside down |
| Value-axis major unit | `major_unit` | yes | `c:majorUnit` | yes | a data step, or powers of the base on a log axis; capped at 51 ticks |
| Value-axis log scale | `log_base` (2..=1000) | yes | `c:scaling/c:logBase` | yes | powers of the base become the ticks; non-positive points sit at the low end |
| Value-axis reverse | `reversed` | yes | `c:orientation maxMin` | yes | |
| Value-axis crossing | `crosses`: auto zero / min / max / value | yes | `c:crosses`, `c:crossesAt` | yes | moves the category axis line |
| Value-axis display units | `display_units` (hundreds … trillions) | yes | `c:dispUnits/c:builtInUnit` | yes | labels divided by the factor, the unit named beside the axis |
| Value-axis number format | `number_format` | yes | `c:numFmt sourceLinked="0"` | yes | `sourceLinked="1"` reads as automatic |
| Category-axis reverse | `x_axis.reversed` | yes | `c:orientation maxMin` | yes | mirrors the categories and their labels |
| Category-axis label interval | `x_axis.major_unit` | yes | `c:tickLblSkip` | yes (labels every n-th) | |
| Category-axis bounds | `x_axis.min`, `max` | yes | `c:scaling` | yes | bounds are 1-based category numbers: they crop the shown categories and extend the axis with empty slots past the data (up to 2000 extra); `min ≥ max` is ignored |
| Category-axis crossing | `x_axis.crosses` | yes | `c:crosses`, `c:crossesAt` | yes | a `crossesAt` category puts the value-axis line at that category (Excel's "Crosses at category"), on column and bar charts too; a scatter chart moves its value axis along the numeric X axis |
| Secondary value axis | `y2_axis` (all the value-axis rows above) | yes | the second group's `c:valAx` | yes | labels drawn on the right, its display unit named beside them. Only a chart with a series on the secondary axis has one (`chart.setAxis` refuses otherwise) |
| Category-axis display units / log | — | read as none | not written | no | Excel does not offer these on a category axis |
| Data-label parts | `show_value`, `show_percentage`, `show_series`, `show_category`, `show_legend_key` | yes | `c:dLbls/c:show*` | yes | chart-level, per series and per point (`PointLabel::show_*` overrides one point); whichever flags are set are composed |
| Data-label position | `position` (auto, centre, inside/outside end, base, best fit, four sides) | yes | `c:dLblPos` | yes | `auto` keeps Excel's per-chart default; a point's own `c:dLbl/c:dLblPos` overrides it |
| Data-label separator | `separator` | yes | `c:separator` | yes | default `, ` |
| Data-label number format | `number_format` | yes | `c:numFmt` | yes | else the series' own format |
| Series label visibility | `Series::labels.hidden` | yes (`c:dLbls/c:delete`) | yes | yes | one series hides its labels while the chart keeps theirs; a chart that labels only some series is read this way |
| Per-point label deletion | `Series::points[].no_label` | yes (`dLbls/c:dLbl` and `dPt/c:dLbl`) | `c:dLbls/c:dLbl/c:delete` | yes | written even when labels are off |
| Per-point label text | `Series::point_labels[].text`: rich text or a cell reference (`strRef`) | yes (`c:dLbl/c:tx`) | `c:dLbl/c:tx/c:rich` or `c:strRef` with a one-point cache | yes (a reference resolves to the cell's value) | `chart.setDataLabels` `point` + `text`; the point's own show flags and position travel with it |
| Error bars: kind | fixed, percentage, standard deviation (sample, n−1), standard error, custom | yes | `c:errBars/c:errValType`, `c:val`, `c:plus`, `c:minus` | yes | custom refs and `{…}` constants are resolved like series values |
| Error bars: direction, caps | both / plus / minus, `no_end_cap` | yes | `c:errBarType`, `c:noEndCap` | yes | |
| Error bars: scope | per series | yes | on that series | yes | column, bar, line, area, scatter, bubble (as Excel allows) |
| Per-point fill / line / marker | `fill`, `line`, `marker`, `marker_size` | yes | `c:dPt/c:spPr`, `c:marker` (`c:symbol`, `c:size`, `c:spPr`) | yes | the right slice, bar or marker takes the colour and the marker its size in points (2–72, default 5); markers only on line/scatter/bubble/radar points, as the format stores them; a point's own marker writes even when the series marker is off |
| Unmodelled chart XML | — | kept whole | patched: only the elements an edit touched are rewritten (`crates/xlsx/src/chart_patch.rs`) | — | leader lines, manual layout, title run formatting, date-axis units, minor units and gridline formatting, `extLst`, `printSettings`, `dTable` and error-bar line styles survive an edit as well as an open → save |
| Unmodelled chartex XML | — | kept whole (`Chart::part`, with the hidden `_xlchart.v1.N` names it refers to) | patched: title, legend, gridlines, value-axis scaling, series fill, series data labels and box & whisker quartiles are rewritten in place; every other byte is the file's (`crates/xlsx/src/chartex_patch.rs`) | — | `cx:units`, `cx:binning`, `cx:subtotals`, tick-label formatting, `cx:extLst` and the plot layout survive an edit; per-point `cx:dataLabel` formatting, `cx:dataPt/cx:spPr` and label fonts are patched too since 11-14; a chartex option with no element (percentage labels, a crossing, display units, a value-axis number format, a category-axis option, per-point labels) is refused by the command with a reason |
| Unmodelled chart kinds | 3-D column/bar/line/area/pie, surface, pie of pie, bar of pie, Pareto, filled map | kept whole (`Sheet::kept_charts`) | the part byte for byte, with its drawing frame | no (the frame is kept, the plot is not drawn) | rebuilding one from the 2-D model would silently lose it; opening warns |

Everything else in a classic chart part survives a save, edited or not. What an edit still costs:
a changed chart title, legend, series name, category or value reference, trendline, error-bar
amount, or a re-coloured series rewrites that one element from the model, so formatting stored
*inside* it (rich title runs, legend entry layout, a trendline label's formatting, an error bar's
line style) goes with it. A change the part cannot express — a different chart kind, a different set
of series, or a chartex chart's data reference — regenerates the whole part, which is where
unmodelled XML is still lost. A label's **fill and callout shape** are not modelled: they are kept
while their element is untouched and are lost when that label's font is edited (the typeface, size,
weight, italic and colour that are modelled are written back). A per-point label *prefix/suffix* is not expressible in either
format, so it is not modelled: `c:dLbl` carries a text (a cell reference or rich text, CT_Tx), not
a prefix field, and chartex's `cx:dataLabel` has no text element at all — a custom label is the
point's own text (`PointLabel::text`), as Excel writes one. A kept chartex part's own `cx:chartSpace`
options are patched like a classic part's; the chart's own *style* and *colour* parts (`styleN.xml`,
`colorsN.xml`) are kept with its chart part and written back byte for byte, so a style applied in
Excel survives a save. A part that has to be regenerated — the chart's kind or set of series changed
— drops them and gets Cella's default style. A chartex chart of a kind Cella cannot model is
kept whole (see `KeptChart`), its own style and colour parts with it, and its hidden names are not
re-defined.

A part is patched only when it is a classic chart whose root declares the `c:` prefix, whose series
still match the model one for one, and that is under 4 MB (a hostile or huge part is regenerated
instead). A chart whose groups carry no `axId` (rare) is regenerated when an axis option changes.
A chartex part is patched under the same size and depth caps; its hidden `_xlchart.v1.N` names are
recorded on the kept part, written again with their references, and kept at the index they had when
that index is free.

A kept part also keeps its caches: cell edits do not refresh the `numCache`/`strCache` in a part
written back unchanged or patched, so a viewer that trusts caches (Word, PowerPoint) can show older
values until the chart is edited or Excel recalculates. Excel recalculates chart data on open. A
chart of an unmodelled *kind* keeps its caches the same way: if the sheet's data changed, they are
stale in the saved file, and Excel refreshes them when it opens the workbook.

## XLSX round-trip

Charts are read from and written to DrawingML chart parts. The options in the matrix above are
modelled in both directions. A chart part read from a file is kept (`Chart::part`) and written back
from the file: byte for byte while the chart is untouched, and by patching only the elements an edit
changed when it is edited (`crates/xlsx/src/chart_patch.rs` for classic parts,
`crates/xlsx/src/chartex_patch.rs` for chartex parts; tests in
`crates/xlsx/src/tests/chart_options_roundtrip.rs`). A chartex part's hidden `_xlchart.v1.N` names
are recorded on the kept part and written again with their references. A chart of a kind Cella
cannot model is not read into the model at all: its part and drawing frame are kept whole
(`Sheet::kept_charts`, `crates/xlsx/src/tests/chart_unmodelled_kinds.rs`).

| Difference after save and reopen (kept parts) | Why | Status |
|---|---|---|
| a chartex chart's style and colour parts | Cella used to write its own `styleN.xml`/`colorsN.xml` | **fixed**: a part read from a file keeps its own style and colour parts byte for byte; only a regenerated part (its kind or series changed) is styled from the defaults |
| a secondary value axis left automatic reads back as `crosses: max` | that is Excel's own crossing for a secondary value axis (it keeps the hidden secondary category axis on the right), and it is what a combo chart created here writes | by design (same picture) |

**Measured (10-26).** Each of the 25 kinds created by `insert.chart`, saved, reopened and compared
field by field (`_gridcraft-bench/chart_rt`). Kind, title, legend, data labels, gridlines, axis
titles and every series' name, categories, values and colour survive. What still differs:

| Difference after save and reopen | Why | Status |
|---|---|---|
| a stock chart of 2 series came back as a line chart | the format stores stock only for 3–4 series, and the writer had degraded the rest silently | **fixed**: `insert.chart` and `chart.set` refuse a stock chart without 3 or 4 columns |
| histogram, waterfall, funnel, treemap, sunburst and box & whisker changed style 1 → 2 | they are chartex parts, which have no classic style number; reading one reports 2 | **fixed**: a chartex chart is created at style 2, so the first save changes nothing |
| `source` is `None` after reopening | files don't carry the selection a chart was made from; Switch Row/Column rebuilds it from the series | by design |
| a bubble chart's empty `bubble_sizes` reads back as its values | the writer fills the required bubble size from the values when no size column was given | by design (same picture) |
| a combo chart's series carry no explicit `kind` until they are read back | the reader records the group each series was written as (column, then line) | by design (same picture) |
| a histogram reads back without categories | a histogram bins its values; it has no category axis | by design |

Series data, categories and names may refer to defined names, as dynamic (OFFSET) ranges do:
Excel writes a workbook-scoped name as `[0]!Name` in `<c:f>`. Cella reads it as the bare
name and writes it back with `[0]!`; a sheet-scoped name is written `Sheet!Name`. Excel needs the
qualifier: with a bare name in `<c:f>` it draws the whole chart blank, without a repair prompt
(observed in Excel for Windows, Microsoft 365). External books (`[1]Sheet1!…`) are kept as they
are (#1686). Such series get no `numCache`/`strCache` on save (#1690).

## Work (40–60 h)

1. ~~Chart resizing (#190)~~ **done 10-30**: eight handles on charts, pictures, shapes and slicers,
   Shift keeps the aspect ratio, a 20 pt minimum, Esc cancels, one undo step per drag, arrow-key
   nudging, and the size round-trips through XLSX.
2. ~~Preserve unmodelled chart XML when the chart *is* edited~~ (landed 10-30: field-level
   patching, unmodelled kinds kept whole, secondary-axis options, category bounds and crossing).
3. ~~The Format pane for what the four commands store~~ **done 10-30**: Chart Elements selection,
   Format Axis, Format Data Labels, Error Bars and Data Point, all through the commands, with the
   reason shown where a control cannot apply.
4. ~~Remaining axis and label work: gridline and tick-label formatting, per-point label formatting~~
   **done 12-01** (tick labels' font, both gridline sets' lines, a point's own number format).
5. Error-bar line formatting, Format Trendline pane: 2–4 h.
6. Per-element Format pane parity (shapes, pictures, slicers), smoothed lines, exploded pie,
   pie/bar of pie, 100% variants: 8–12 h.
7. 3-D column/bar/pie/area, surface and contour, Pareto: 8–12 h.
8. PivotChart field buttons (the template ribbon buttons and file dialog landed 12-01): 1–2 h. Filled map: owner decision on
   boundary data.

## Revision history

| Date | Change | Summary |
|---|---|---|
| 2026-11-30 | minor | **The plot area's fill.** `Chart.plot_fill` models `c:plotArea/c:spPr`'s solid fill, read from the plot area itself (the chart space's shape is a separate field), written after the data table, patched in place, set from `chart.set {plotFill}` and the pane, and drawn as a rectangle under the gridlines and the series |
| 2026-11-30 | minor | **The chart area's fill.** `Chart.area_fill` models `c:chartSpace/c:spPr`'s solid fill — read from the chart space itself (not the plot area's own shape), written after the chart in CT_ChartSpace order, patched when it changes, set from `chart.set {areaFill: hex|none}` and the Format pane's Fill row, and painted as the background (the default white when unset) |
| 2026-11-30 | minor | **Minor units.** `AxisOptions.minor_unit` models `c:minorUnit`; value and date axes read it, write it in schema order (a date axis also writes `minorTimeUnit`), patch it, set it through `chart.setAxis {minorUnit}` (refused on a label category axis and a chartex part) and the pane's Minor unit row, and the renderer spaces the minor gridlines at that interval while still skipping the values a major line draws |
| 2026-12-01 | minor | **The rest of the chart element pane, and templates from the ribbon.** Each gridline set carries its own line (`Chart.x_major_line` etc.: colour, width, dash — read, written, patched, set from `chart.formatGridlines` and the pane's Set/colour/width/dash rows and drawn); a point label carries its own number format (`c:dLbl/c:numFmt`, `chart.setDataLabels {point, numberFormat}`, drawn); the Chart Design tab's Save as Template/Apply Template buttons open the file dialog and hand the path to the two template commands; and a data table under a date axis places each column at its date |
| 2026-12-01 | minor | **Tick labels' own font.** `AxisOptions.label_font` models the axis labels' `c:txPr` — read, written before `crossAx`, patched, set from `chart.setAxis`'s `labelFont*` keys and the pane, and drawn in every tick-label primitive on both orientations, with the axis's own size driving the label column and band |
| 2026-11-30 | minor | **Axis-title fonts.** `Chart.x_title_font`/`y_title_font` are read from each axis's `c:title`, written into the axis element by the shared title writer, patched by `patch_axis` when text or font changes, set from `chart.set`'s `xTitleFont*`/`yTitleFont*` (one helper now serves all three titles) and drawn in the two axis-title primitives |
| 2026-11-30 | minor | **The chart title's own font.** `Chart.title_font` (a `LabelFont`) is read from `c:title/c:tx/c:rich/a:p/a:pPr/a:defRPr` (a file that writes `c:txPr` is read too), written back there by the shared `def_rpr_xml` (which the label writer now uses as well), patched when the font changes, set from `chart.set`'s `titleFontSize/titleBold/titleItalic/titleTypeface/titleColor` and the pane's Chart Title rows, and drawn in the title primitive with the theme-resolved colour. A key present and null clears that field; an empty font drops the record |
| 2026-11-30 | minor | **Chart templates.** `chart.saveTemplate` writes a `.crtx` package ([Content_Types].xml, _rels/.rels, chart/chart.xml, plus the chart's own style1/colors1 parts when it was read with them); `chart.applyTemplate` finds the main part through the package's relationships, reads it with the chart reader and applies the template's chart type, style, legend, labels, gridlines, data table, axis options and per-series formatting by position — data, series names, categories and titles stay. Verified in Excel 16 both ways: Excel applied a Cella-written template to a three-series column chart (type 51 → 4, legend off, title and values kept) |
| 2026-11-30 | minor | **A date axis places its points by date.** `ChartData` carries the category cells' numbers (`category_dates`) and the workbook's `date_system`; `DateAxis` maps a serial to an axis fraction (explicit bounds are serials and crop the data) and generates ticks at the major unit, calendar-stepping months and years, labelled with the axis's number format or the unit's default. `Cartesian` centres each category on its date, sizes a column by the smallest gap between dates, draws the ticks as a new `CatAxis::Dated` on both orientations, and fits trendlines against the dates. Text categories and multi-level axes keep the slot layout; a data table keeps its own category row |
| 2026-11-30 | minor | **A date axis is editable.** `AxisOptions` gained `date`, `base_time_unit` and `major_time_unit` (`AxisTimeUnit`: days/months/years); `c:dateAx` is read (`baseTimeUnit`, `majorUnit` + `majorTimeUnit` rather than `tickLblSkip`), written when a part is regenerated and patched in place when one is kept — the element is **renamed** `catAx` ↔ `dateAx` (`Plan::rename`), the category-only children leave and the date ones take their place, with the file's own title, `spPr`, `txPr` and `extLst` untouched. `chart.setAxis {dateAxis, majorTimeUnit}` sets it (refused on a value axis, a scatter/bubble X, a radar, a chartex part; the major unit becomes a whole number of units), the pane has a **Date axis** checkbox and a **Units** list, and `axis_params` keeps both through a reset. The drawing still spaces the categories evenly: laying ticks out by date is what remains |
| 2026-11-27 | minor | **A data label's own box.** `LabelOptions.fill` / `PointLabel.fill` model `c:dLbls/c:spPr` and `c:dLbl/c:spPr`: chart, series and point level, read, written in schema order, patched in place, set from `chart.setDataLabels {fill}` (and `"none"`) and the pane's Label fill rows, and drawn as a rectangle behind the text (two points of padding, 1.3 lines tall). A theme-slot colour round-trips but is not drawn. A chartex `cx:dataLabels` has no `spPr` Cella models, so chartex label boxes are not written; a label's **callout shape** is still missing |
| 2026-11-27 | minor | **A data label's typeface and italic.** The label font carried size, weight and colour; it now carries `a:latin@typeface` and `i` too, on a classic (`c:txPr`) and a chartex (`cx:txPr`) part alike — read, patched, drawn by the grid (the prim takes the family and the italic) and the SVG export (`font-family`/`font-style`), settable from `chart.setDataLabels {fontName, italic}` and the Format pane's two new controls, merging field by field across chart → series → point. A theme reference (`+mn-lt`) and a name past 64 characters are refused rather than stored. What a label still does not model: its **fill** and its **callout shape** (kept with the part while untouched) |
| 2026-11-16 | minor | **Chart data tables** in the upstream-adoption round: `c:dTable` is modelled (`Chart::data_table: Option<ChartDataTable>` with `show_keys`, the three border sets and `outline`), read with each attribute's schema default, written in `CT_DTable` order and patched at `dTable`'s position in the kept part; drawn under column, bar, line and area charts (outer category levels, the category row, one row per series with its legend key and its own number format, blanks kept blank) with a band at most half the chart height and a refusal past 128 columns, 32 series or an 18-pixel column; `chart.addElement` gains the `dataTable` element and the chart format pane a Data Table section. A bar chart's table is a band under the plot, because its categories run down the plot; Excel offers no data table on bar charts at all |
| 2026-11-16 | minor | chart data tables adopted from upstream: `ChartDataTable` (`show_keys`, `horizontal_border`, `vertical_border`, `outline`) on the chart, read from `c:dTable` with Excel's per-attribute defaults, written and patched in the plot area, and drawn under the plot in `crates/chart` — the outer category levels, the category row and one row per series with its own number format, blank cells left blank, the three border sets and the legend keys independent; `chart.addElement` `dataTable` (one command, four flags) and the Format pane's Data Table section; a table too dense or too tall for the chart says so rather than shrinking |
| 2026-11-02 | minor | a label's own font (size, bold, colour) is modelled at the chart, series and point level (`c:txPr` on `dLbls`/`dLbl`), read, written, patched and drawn field by field from the point outward; `chart.setDataLabels {fontSize, bold, color}` sets it and the Data Labels and Data Point sections carry the controls; the typeface, italic and the label's fill stay unmodelled and a chartex label font is refused with its reason |
| 2026-11-02 | minor | a chart element is selected by clicking it: the renderer returns the boxes a click can land on (`Drawing`), so a bar, area, slice (an exact wedge region), marker, data point, legend entry or axis label names its series and point; the first click selects the chart, the next the element, and the Data Point section follows the clicked point |
| 2026-11-02 | minor | per-point marker size (2–72 pt) is modelled on `PointFormat`, read from `c:dPt/c:marker/c:size`, written, patched, drawn at that radius and settable from `chart.formatPoint {markerSize}` and the Format pane; custom error-bar references are editable in the pane, so that item is closed |
| 2026-11-02 | minor | `chart.setSeriesAxis` moves one series to the secondary axis and can change its kind; the Format pane has the checkbox; a secondary line group keeps its markers; combo series are read back in `c:order`, so an index from before a save names the same series after reopen |
| 2026-10-30 | minor | a chart's own `styleN.xml`/`colorsN.xml` are read, kept on its chart part and written back byte for byte — chartex and classic parts, and kept unmodelled chartex kinds — so a style applied in Excel survives an open → save and a patched edit; a part regenerated because the chart's kind or series changed drops them and gets the defaults; per-point label prefix/suffix recorded as not expressible (`c:dLbl`/`cx:dataLabel` carry text, not a prefix), closing that work item |
| 2026-10-30 | minor | chartex parts read from a file are kept and patched element by element (title, legend, gridlines, value-axis scaling, series fill, series data labels, box & whisker quartiles), with their hidden `_xlchart` names written again, so `cx:units`, `cx:binning`, per-point `cx:dataLabel` formatting and `cx:extLst` survive an edit; per-point data-label text (rich text or a `strRef`), position and show flags modelled, read, written, patched and drawn, with `chart.setDataLabels` `point`/`text`; custom error-bar references read from a file verified through read → patch → save (they already survived) |
| 2026-10-30 | major | Format pane and chart resize: a Chart Elements selection (chart area, either axis, each series) with Format Axis (bounds with Auto, major unit, log base, reverse, crossing, display units, number format), Data Labels (five parts, position, separator, format, per series and per point), Error Bars (kind, amount, direction, caps) and Data Point (fill/line/marker, hide label, clear) — every control through a command, with the reason shown where one cannot apply. Charts, pictures, shapes and slicers resize from all eight handles with Shift, a 20 pt minimum, Esc and one undo step per drag, and the size survives save/reopen (`ui-egui` 979 tests) |
| 2026-10-30 | major | Field-level pass-through: an edit is patched into the kept chart part (`crates/xlsx/src/chart_patch.rs`), so manual layouts, date-axis units, minor units and gridline formatting, label callouts and leader lines, error-bar line styles, title-run and legend-entry formatting, series `extLst` and `printSettings` survive it; unmodelled kinds keep their frame and their part; the secondary axis is modelled, written and drawn; category-axis bounds crop or extend the drawn axis |
| 2026-10-30 | major | Axis scaling (bounds, major unit, log, reverse, crossing, display units, number format), data-label options (five parts, position, separator, format, per series and per point), error bars (fixed, %, standard deviation/error, custom; both directions; caps) and per-point fill/line/marker model, round-trip and draw; `chart.setAxis`, `chart.setDataLabels`, `chart.setErrorBars`, `chart.formatPoint`; unedited chart parts are written back byte for byte so unmodelled XML survives; option matrix added |
| 2026-10-26 | minor | Round-trip measured across 25 kinds: a stock chart without 3–4 series is refused instead of saving as a line chart, chartex kinds no longer change style 1 → 2 on the first save; the rest of the diffs are representation or file-format limits, tabulated |
| 2026-10-18 | trivial | Stale notes: stock/combo, treemap/sunburst, box and waterfall kinds survive XLSX round-trip (PRs #158, #161) |
| 2026-10-16 | trivial | Series that refer to defined names (`[0]!Name`, `Sheet!Name`) resolve instead of showing `#NAME?`, and are saved qualified, as Excel needs (#1686) |
| 2026-10-16 | minor | Box & whisker quartiles default to exclusive, honor each series on draw and XLSX round-trip; `chart.set {quartiles}` changes the method (#1453) |
| 2026-10-13 | minor | Multi-level category axes: read, drawn (outer levels under or beside the labels), written back with level caches |
| 2026-10-12 | trivial | chart sheets are kept on save, still not editable (#727) |
| 2026-10-11 | minor | Trendlines: all six types modelled, round-tripped through `c:trendline`, drawn with forecast and equation/R² labels; `chart.addElement` `trendline` |
| 2026-10-11 | minor | PivotCharts (`insert.pivotChart`) |
| 2026-10-11 | minor | Recommended Charts dialog with previews (#215) |
| 2026-10-11 | minor | Select Data dialog with category axis labels; a blank top-left cell makes the first column the categories (#287) |
| 2026-10-10 | minor | Smooth lines (#62) and Switch Row/Column on file charts (#116) landed; chart resize bug (#190) |
| 2026-10-10 | major | Created from a source audit: 25 kinds (25 of ~60 subtypes), element gaps, round-trip loss |
