# Product scope

> **Last reviewed:** 2026-12-23 · **Last updated:** 2026-12-23 · **Change:** 12-23: scope established as the single authority for what Cella will and will not surface; the parity percentages elsewhere remain measurements, not targets.

This document is the single authority for product scope: what Cella is for, which Excel
features it deliberately does not surface, and which it has removed outright. The roadmaps
and assessments point here; where they read as "reach full Excel parity", this document
supersedes that reading. Historical measurements and evidence are not rewritten.

## Position

Cella is a **native, professional spreadsheet** with three commitments:

1. **A deterministic local engine.** Core calculation, editing and file-format work is
   deterministic and local: the same workbook and the same command produce the same
   result, verifiable on the machine. (Commands whose purpose is file or network access
   are the exception that proves the rule, not the model for the rest.)
2. **An AI-controllable interface.** Actions are commands reachable through the control
   channel, the CLI and MCP, so a person or an agent can drive the application. AI access
   is **optional**: the workbook is **not sent to AI by default**, and there is no in-app
   assistant. This page makes no promise that every command is offline or deterministic —
   only that AI involvement is the user's choice, never a default.
3. **Professional desktop behaviour.** Excel-grade keyboard flow, file compatibility with
   the workbooks people actually receive, and speed on large sheets.

**Not a goal:** replicating every Excel ribbon button. The parity percentages in
[target-app-parity.md](target-app-parity.md) and the generated
[parity-checklist.md](parity-checklist.md) measure breadth against Excel's catalog; they
are instruments, not a completion target. A feature earns a place here by serving the
position above — several Excel features are excluded on purpose, below.

## Out of the user interface, engine retained

These eleven have **no entry point in any user-facing UI**: no ribbon button, menu item,
dialog page, keytip, shortcut or command-search result. Their registration status differs
and the table says which is which — do not read "hidden" as "callable today":

- **Registered today** (engine command exists and stays reachable programmatically):
  `review.thesaurus`, `insert.recommendedCharts`, `insert.recommendedPivotTables`.
- **Not registered today** (no engine command exists; hiding them is a categorisation
  decision so they are not re-added as UI placeholders): the other eight.

| Command id | Excel name | Registered? | Why it is UI-hidden |
|---|---|---|---|
| `review.translate` | Translate | No | Translation is content work an AI agent does better through `cell.get`/`cell.set`. |
| `review.smartLookup` | Smart Lookup | No | Web/entity lookup is agent-side retrieval, not a spreadsheet primitive. |
| `data.analyzeData` | Analyze Data | No | Automatic insight cards are generated analysis; an agent produces them on demand. |
| `review.thesaurus` | Thesaurus | Yes | Synonym lookup is language help an agent gives inline; the spelling dictionary it shares stays (below). |
| `insert.smartArt` | SmartArt | No | Diagram layout is generated content; shapes and text boxes remain. |
| `insert.recommendedCharts` | Recommended Charts | Yes | Chart choice is advice; `insert.chart` remains for every chart type. |
| `insert.recommendedPivotTables` | Recommended PivotTables | Yes | Pivot creation remains (`insert.pivotTable`); only the recommendation surface goes. |
| `data.stocks` | Stocks data type | No | Live market data needs an authoritative service feed, not a built-in button. |
| `data.geography` | Geography data type | No | Same: entity resolution against a maintained service. |
| `insert.map` | Maps (3-D) | No | Heavy geographic rendering has no place in the deterministic core; ordinary charts are unaffected. |
| `insert.object` | Object (OLE) | No | Embedding live OLE objects is a system/COM surface with its own risks; not replicated. |

One auxiliary command is UI-hidden for the same reason without being an Excel catalog
feature: `insert.chartRecommendations` answers chart-type recommendations for
programmatic callers, but its displayed name ("Chart Recommendations" / 「推荐的图表」)
is the hidden Recommended Charts name in both languages, so no search, ribbon or dialog
surface may offer it. The engine keeps it; pivot-side equivalents are the registered
`insert.recommendedPivotTables` above and nothing else — there are no other
recommendation commands.

## Removed outright

These are deleted as features — registration, catalog entry, keytips, UI, implementation,
exclusive strings and tests — so they cannot drift back in as placeholders:

| Command id | Excel name | Note |
|---|---|---|
| `insert.screenshot` | Screenshot | User-facing screen-capture insertion only. Automation screenshots (control channel / MCP `screenshot`) are a different surface and stay. |
| `insert.signatureLine` | Signature Line | A text box and a line do the job; no dedicated command. |
| `draw.inkToShape` | Ink to Shape | Handwriting-to-shapes conversion is gone; pen, eraser, lasso and strokes stay. |

Checked in the baseline and **not** removed: there is no add-in store surface in Cella.
`home.addIns` lists the workbook's own declarative extensions and asks the UI for their
management dialog — that is local management, and it stays, with the `ext.*` commands.
If a store surface is ever proposed, it is a new feature to argue for, not a restoration.

Not to be confused with the removals: picture insertion and clipboard image paste stay;
digital-signature fidelity in file read/write (a passthrough concern) stays; ordinary
charts — including chart kinds kept but not drawn, such as the filled map — stay
untouched; local scripts and extensions stay.

## Generated artifacts and anti-drift

- `crates/engine/src/catalog.rs` is the source for the generated
  [parity-checklist.md](parity-checklist.md) (`cargo xtask parity`). Removed features
  leave the catalog; UI-hidden features stay in it, because the checklist measures the
  engine, not the ribbon. Changing the catalog means regenerating the checklist in the
  same change — never edit the checklist by hand.
- `crates/ui-egui/src/keytips/keytips.json` is the source for the generated keytip table
  and its generated tests (`cargo xtask keytips`). UI-hidden and removed features have no
  keytip entries.
- The UI-hidden list has one source in the UI crate. The regression tests added with
  this scope (and no others are implied) are:
  - `crates/engine/tests/product_scope.rs` — the catalog still lists the eleven hidden
    ids and none of the three removed ids; the three registered hidden commands
    (thesaurus, recommended charts, recommended pivots) still execute in a `Session`;
    the removed engine command (`draw.inkToShape`) is an unknown id; `home.addIns` and
    the local extension commands (`ext.list`/`ext.add`/`ext.run`) still execute.
  - `crates/ui-egui/tests/product_scope_ui.rs` — none of the fifteen scoped ids (11
    hidden + auxiliary `insert.chartRecommendations` + 3 removed) appears in the ribbon,
    the keytip table or the dialogs, while `insert.chart` and `insert.pivotTable`
    remain present. The command-search unit test additionally pins the recommendation
    names absent in English, in Chinese and by id, while local extension management
    (`home.addIns`) stays discoverable.
  Adding a ribbon entry for a hidden id, or a catalog entry for a removed id, must fail
  those tests until this document changes. No test claims an engine command exists for
  the eight never-registered ids above.
- Command labels are engine data localised in the UI (`cargo xtask i18n` gate): a removed
  command loses its label with its registration; a UI-hidden command keeps its label,
  because the control channel and MCP still speak it.

## Revision history

| Date | Change | Summary |
|---|---|---|
| 2026-12-23 | minor | Scope established: local deterministic engine + AI-controllable interface as the position; eleven Excel features hidden from the UI (three registered today, eight never registered), three removed outright (screenshot insertion, signature line, ink-to-shape); no add-in store surface exists in the baseline — `home.addIns` is local extension management and stays; the auxiliary `insert.chartRecommendations` is likewise UI-hidden (same displayed name, engine retained); parity percentages reclassified as measurements, not targets |
