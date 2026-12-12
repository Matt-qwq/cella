# UI controls

This page catalogues the controls Cella draws in its own chrome and the shared function each one
calls. It exists because two rounds of UI polish moved menus, dialog buttons and ribbon cells into
hand-drawn functions, and nothing stopped the next caller from drawing a second visual family
beside them. The numbers live in code and are cited here by constant name, so this page cannot
silently drift from the implementation.

`cargo xtask controls` is the gate: it scans `crates/ui-egui/src` for raw egui widgets on these
surfaces, ratchets against `xtask/controls-baseline.txt`, and `cargo xtask ci` runs it with
`--check`.

## Menu rows

**When to use it.** Anything that behaves like a menu row: the grid's cell, header, object and fill
context menus, the ribbon's dropdowns, the sheet-tab menu, the status bar's figures chooser and a
dialog's list popup. A row is a label, an optional keyboard letter at the right edge, hover and
disabled inks, and optionally a tick column or a submenu arrow.

**Call.** `crate::widgets::menu_row`, `menu_list`, `menu_list_with`, `menu_submenu` and
`menu_separator`, all `pub` in [`widgets.rs`](../crates/ui-egui/src/widgets.rs). Rows are data:
build `MenuRow::new(label, key)` or `MenuRow::checked(label, key, on)` and hand the slice to
`menu_list`; a row whose label is `"-"` becomes `menu_separator`. `key` is the English label the
mnemonic comes from, so a translated label keeps the Latin key. Use `menu_list_with` only when the
host needs each response as it is drawn (the ribbon paints keytip badges there).

**The numbers.** `MENU_ROW_HEIGHT` is every row's height, `MENU_TEXT_INSET` is where the label
starts, `MENU_LETTER_RIGHT` is where the letter's right edge sits from the row's right edge, and
`MENU_LETTER_ROOM` is the air `menu_width` adds after the widest label so a letter can never be
pushed off its column. `menu_width` is the one width every row of a menu shares. `MENU_ARROW_RIGHT`
and `MENU_CHECK_ROOM` are private to the module: a caller that needs the arrow or tick column gets
it from `menu_submenu` or `MenuRow::checked`, not by adding an inset of its own.

**What not to do.** Do not draw a row with `ui.button`, `egui::Button::new` or
`egui::Button::selectable`. Do not size rows to their own labels, use `ui.separator()` in a menu,
place the letter by eye, or re-derive hover/disabled inks: the shared row owns `Tokens::hover`,
`Tokens::text`, `Tokens::text_dim` and `Tokens::text_disabled` for all of it.

## Value lists (`list_row`)

**When to use it.** A single-value list with no letter column: the Font, Number Format and Font
Size dropdowns in the ribbon, and any popup that filters as you type or picks with arrows and
Enter. The row shows the current value on `Tokens::accent_soft`, the hover/keyboard row on
`Tokens::hover`, and an optional right-aligned `detail` preview (the number-format list's sample).

**Call.** `crate::widgets::list_row(ui, label, detail, current, selected, width)`, `pub` in
[`widgets.rs`](../crates/ui-egui/src/widgets.rs). Normally you do not call it directly: use
`ribbon::controls::editable_combo` (Font, Number Format) or `list_combo` (Font Size), which host
the popup and draw every row through `list_row`.

**The numbers.** It shares `MENU_ROW_HEIGHT` and `MENU_TEXT_INSET` with the menu row; the detail
column ends `MENU_TEXT_INSET` from the right edge. The current row's fill is `Tokens::accent_soft`;
the label ink is `Tokens::text` even when current, because the fill says "current", never the
colour of the text.

**Every list goes through it.** The in-cell dropdown (Alt+Down, `grid::list_picker`) sizes its
popup from `MENU_ROW_HEIGHT` and draws with `list_row`; Format Cells' category list and its custom
format list use it; Pick From List uses it. A list is not a menu: no letter column, no check
column.

**A list that ticks several values** — the filter menu's values and its Select All — uses
`crate::widgets::check_row(ui, label, checked, detail, width)`: the menu row with its tick column,
plus an optional right-aligned count. `check_row_width(ui, label)` measures the row when it shares a
line with other controls, as Select All does with its count and the quick actions. A scroll area
that draws these rows sizes them at `MENU_ROW_HEIGHT`, not at a height of its own.

**What not to do.** Do not use `egui::Button::selectable` for a list row: it centres its text and
fills the whole row with the accent, which reads as a pressed button, not a list selection. Do not
colour the current label; do not build a second row height.

## Dialog buttons

**When to use it.** Any button in a dialog, and any row of them: the standard OK/Cancel pair, a
primary action with a ghost secondary, and a report-only dialog's single OK.

**Call.** `crate::widgets::text_button(ui, label, primary, enabled)` is the button itself;
`dialogs::show::dialog_button`, `button_row`, `ok_cancel`, `ok_only` and `ok_cancel_enabled`
([`dialogs/show.rs`](../crates/ui-egui/src/dialogs/show.rs)) wrap it into the dialog row, and they
are `pub(crate)` because the filter popup on the sheet draws that row outside a dialog window. A
task pane's action (Refresh, Delete, Add Watch) uses `text_button` directly: a ghost button, the same
shape as a dialog's Cancel.
`button_row` takes `(label, primary, enabled)` triples with the first at the right edge and
right-aligns them; `ok_cancel` is the usual pair.

**The numbers.** `BUTTON_GAP` is the space above the row. Each button's own geometry (minimum
width, height, corner radius) is literals inside `dialog_button`; there are no `DIALOG_BUTTON_*`
constants yet. The primary fill is `Tokens::accent`; ghost buttons get `Tokens::input_border`. A
disabled primary keeps its shape and drops the accent for `Tokens::hover` + `Tokens::text_dim`,
rather than fading the whole button.

**One pair, everywhere.** Paste Special, Move Chart, the filter popup on the sheet and every form
dialog draw OK/Cancel with `dialog_button`; Paste Special's *Paste Link* is the same ghost button,
because it sits in the same row.

**What not to do.** Do not use `ui.button` or `egui::Button::new` in a dialog. Do not make two
primary buttons in one row, hand-place the row instead of using `button_row` (it owns the gap,
right alignment and order), or fade a disabled button with `disabled_alpha` (the shared button
keeps full-strength ink).

## Ribbon cells

**When to use it.** Every control in a ribbon band: an icon-only cell, an icon with its verb, a
primary cell that spans both rows, a caret or split cell, and a field cell.

**Call.** `Band::new(ui, prefix)`, `band.group(|g| …)`, `g.cell(Cell::new(icon, cmd))`,
`g.pair(top, bottom)` and `band.finish()`, in
[`ribbon/band.rs`](../crates/ui-egui/src/ribbon/band.rs). `Cell` builders add the shape: `.row(0)`
or `.row(1)`, `.label(text)`, `.primary()`, `.caret()`, `.split()`, `.field(label, width, cmd)` and
`.tip(text)`. A group is two rows of cells; `pair` puts one cell over another in a shared column.

**The numbers.** `ROW_H` is each row's height and `BAND_H` is the whole band, derived from `PAD`,
`ROW_H` and `GAP`. A glyph is drawn at `ICON` inside an `ICON_W` slot; a field is `CONTROL_H` tall
with its value `FIELD_TEXT_INSET` in and its chevron `FIELD_CARET_INSET` from the right edge;
between groups a `SEP_W` hairline has `SEP_GAP` either side; the label size is `LABEL`. `GAP`,
`PAD`, `ICON_W`, `CARET_W`, `SPLIT_W`, `SPLIT_GAP`, the `SWATCH_*` values and `EDGE` are private to
the module: pass `.caret()`/`.split()` and let the band size them.

**What not to do.** Do not allocate and paint a ribbon control by hand, draw the group hairline
yourself, set a field height or width that is not `Cell::field`, or skip `.row()` and rely on the
default when the cell belongs on the bottom row. Do not put a raw button inside a ribbon menu: the
menu rows come from `menu_list` / `menu_list_with`.

## Icon-only buttons

**When to use it.** A control whose content is a glyph: `icon_button` for a flat square icon
button, `small_button` when a word sits beside the icon, and `split_button` for a main action plus
an arrow that opens its variants.

**Call.** `crate::widgets::icon_button(ui, Icon::…, color, tip, size)`, `small_button(ui, icon,
label, tip, dropdown)` and `split_button(ui, icon, accent, on, tip)`, in
[`widgets.rs`](../crates/ui-egui/src/widgets.rs). All three translate `tip` and publish it as the
accessible name; `small_button` publishes its label when it has one, its tip when it does not.

**The numbers.** `icon_button` takes its hit size from the caller and paints its glyph box as a
literal inside the function; `small_button` and `split_button` size themselves from literals in
`widgets.rs` (the split's main half and arrow segment included). There are no
`ICON_BUTTON_*`/`SPLIT_*` constants; change the function, not a copy of its numbers.

**What not to do.** Do not use a Unicode glyph as an icon (`"✕"`, `"▲"`, `"▼"`): pass
`icons::Icon`, which is the code-drawn set. Do not use `ui.button` or `ui.small_button` for an
icon-only control, hand-paint hover/pressed (`Tokens::hover`/`Tokens::pressed` belong to the shared
function), or forget `tip`.

## Text fields

**When to use it.** A single-line text field anywhere: a ribbon field (font name, font size, number
format), a dialog form's text or password field.

**Call.** `crate::widgets::text_field(ui, id, label, &mut text, width, password)` draws the frame,
hosts a frameless `TextEdit` inside it, tints the whole box on hover, rings it in the accent on
focus and publishes `label` as the field's accessible name. The ribbon's own fields go through
`ribbon::band::field_frame` (with `paint_field` and `field_caret` inside the module) and
`Cell::field(label, width, cmd)` for the cell, because a band cell is painted into the band rather
than laid out by egui. Dialog forms reach `text_field` through `dialogs::show::form_fields(ui, &mut
Dialog)`, driven by `dialogs::Field::Text`, `Password`, `Number`, `Choice`, `Check` or `Note`, plus
`tabs` and `reserve_height` in the same file
([`dialogs/show.rs`](../crates/ui-egui/src/dialogs/show.rs)). `Field` lives in
[`dialogs.rs`](../crates/ui-egui/src/dialogs.rs).

**The numbers.** `widgets::CONTROL_H` is the one control height and the band's `CONTROL_H` *is* it;
`FIELD_TEXT_INSET` puts a band's value in from the frame and `FIELD_CARET_INSET` centres its
chevron. A dialog's field is 320 px wide, or 64 px for a number. The form's rhythm (4 px label to
field, 10 px field to next label) is a literal in `form_fields`. A `Field::Number` is a `DragValue`
(spin button), not a text field; a multi-line `text` field keeps egui's own four-row box.

**What not to do.** Do not add a bare `egui::TextEdit` to a form body: a `Field::Text` or
`Field::Password` already draws the shared box, and a raw one is 2 px taller with egui's outline
instead of the app's. Do not draw a field frame at another height, put a caret by eye instead of
`field_caret`, or name a field with a label node alone — the label beside a field is a separate
node, so the field itself carries the name (`egui_kittest` fails a test that leaves it unnamed).

## Task panes

**When to use it.** The right-hand panes: Comments, Watch Window, Selection, Queries & Connections,
Format Chart, PivotTable Fields.

**Call.** `panes::show` owns the panel, its title, the close button (`icon_button` with
`Icon::Close`) and the scroll area; each pane is a `fn(app, ui)` under it. A pane's rows are
`list_row`; its actions are `widgets::text_button`; its small icon actions (bring forward, send
backward, delete, expand) are `widgets::icon_button` with `Icon::ChevronUp`, `Icon::Chevron` or
`Icon::Close` — never `"▲"`, `"▼"`, `"✕"` or `"▸"`. A pane's headings are `ui.strong` or the shared
dim note; the rule under the title is the panel's own `ui.separator`.

**PivotTable Fields.** The field list is check rows (`ui.checkbox` with a sample tooltip); each area
lists its fields as rows — the label at the left, `Icon::Chevron` at the right — whose menu is
`widgets::menu_list`, so a pivot field's menu has the same rows, letters and separators as the
cell's menu.

**What not to do.** Do not draw a pane row with `ui.selectable_label` (it fills the accent and reads
as a pressed button), a Unicode glyph as a button's icon, or `ui.button` for an action that belongs
to the app's vocabulary.

## Galleries

A gallery is a block of fixed swatches under a light heading: table styles, cell styles, the border
presets, and anything else that shows a picture of what it applies.

- **`widgets::gallery_cell(ui, size, label, current, draw)`** is one swatch. It takes an exact size,
  paints the content the closure draws, and draws its own edge: `input_border` when idle, the accent
  ring on hover, `accent_soft` when it is the value in force. The label is the swatch's accessible
  name — a gallery is a list of named styles, and a screen reader that cannot name them sees a block
  of colours.
- **`widgets::gallery_section(ui, label, first)`** is the heading. 12 px, `text_dim`, bold, with its
  own space above so the first block is not indented away from the popup's edge.
- **Rows of a fixed count, never `egui::Grid`.** A grid measures its content twice (the first pass
  fixes the column widths, the second paints), and headings laid out in the first pass stay where
  the second no longer wants them. `for row in names.chunks(7) { ui.horizontal(…) }` with exact
  cell sizes lays out once.
- **Names go to the diagram, not beside it.** The border presets are a grid of diagrams four to a
  row with the name on hover (`border_preview::preset_cell`); a gallery of pictures with a column of
  words is a list again.
- Tests: `crates/ui-egui/tests/galleries.rs` (named swatches, a heading between its neighbours) and
  `tests/borders.rs` (every preset applies).

## Colours and type

- **Colours** come from `theme::Tokens` (`Tokens::get(ctx)`), never a literal `Color32` in chrome:
  `text`, `text_dim`, `text_disabled`, `accent`, `accent_soft`, `hover`, `pressed`, `separator`,
  `input_border`, `window`, `menu_bg`. A literal colour in chrome is a bug, with two deliberate
  exceptions in the shared code: the ink on an accent-filled dialog button in `dialog_button`
  (`Color32::BLACK`/`WHITE` chosen from `Tokens::dark`, because the accent's contrast flips with
  the theme), and `Color32::TRANSPARENT`/`PLACEHOLDER` used as a fill sentinel and a measure-only
  layout colour.
- **Type** is `theme::ui_font(size)` for interface text and `theme::ui_bold(size)` for a bold
  interface face. Do not build a `FontId` by hand in chrome; the cell/document families
  (`theme::cell_family`) are for worksheet text.
- **Icons** are `icons::Icon`, painted with `icons::paint`; never a Unicode glyph as an icon. A
  glyph may be content instead — the Insert ▸ Symbol palette shows the characters it inserts, which
  is why those buttons are raw and baselined.
- **Contrast floor.** Every chrome ink (`text`, `text_dim`, `accent`) reads at or above the
  `GRAPHIC` floor on window, ribbon, hover, pressed, tab bar, menu, status bar and header fills, in
  light, dark and high contrast; the header's own ink/fill pairs are measured too. The floor is
  `GRAPHIC` (3.0:1, WCAG's graphical-object minimum) inside
  `theme::tests::every_chrome_ink_reads_on_every_chrome_surface` in
  [`theme.rs`](../crates/ui-egui/src/theme.rs); it is a test-local constant, not a runtime one.

## Not yet covered

- A dialog's full-width section rule is still a raw `ui.separator()` in several dialogs. It is not
  a menu row and no shared function draws it, so `cargo xtask controls` deliberately leaves dialog
  separators out; do not substitute `menu_separator` (a `MENU_ROW_HEIGHT` row with label insets).
- Dialog fields that are not single-line text — a `DragValue` (spin button), a `ComboBox`, a
  multi-line `text` field, the checkboxes — are still drawn by `form_fields` itself. They are named
  (a spin button publishes its label) but they are not `widgets::text_field`, and the gate does not
  scan `egui::TextEdit::`, `egui::DragValue` or `egui::ComboBox` uses.
- `ui.selectable_label` is not scanned (only `egui::Button::selectable` is), so the Data
  Validation combo's option rows are still raw. `ui.small_button` is not scanned either (the gate's
  button patterns are `.button` and `egui::Button::new`), so the panes' glyph small buttons are
  outside it even though the catalogue names `widgets::small_button` as the shared control; they
  carry no accessible name, which is why a panes button with meaning should use `icon_button`.
- Raw buttons outside the scanned surfaces are still raw in places: the panes, the formula bar,
  the pivot and chart panes. The Insert ▸ Symbol palette is inside the ribbon surface and is in
  the baseline because its glyph buttons show the characters they insert, not an icon and a label.
  The gate names the surfaces it covers; a file outside them is not evidence that its buttons are
  shared.
- `egui::Popup::menu` and `egui::containers::menu::SubMenu` are the correct popup hosts and are not
  findings; only `egui::Window::new` / `egui::Area::new` outside the three host files
  (`dialogs/show.rs`, `grid.rs`, `widgets.rs`) are.
