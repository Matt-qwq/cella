# Vendored code: craft-libs

Two of the app's platform pieces were written upstream as shared libraries for the Craft family.
They are **vendored here** (copied, unmodified except for the manifest fields listed below) so this
repository builds without reaching github.com/storytold/craft-libs at build time.

| directory | package | what it does | used by |
|---|---|---|---|
| `print/` | `craft-print` | the system print spooler: CUPS (`lpstat`/`lp`) on Linux and macOS, `Win32_Printer` + `Windows.Data.Pdf` through PowerShell on Windows | `apps/cella/src/print.rs` |
| `ui/` | `craft-ui` | reusable egui widgets; this repository uses only `craft_ui::printing` (printer options and job feedback types) | `crates/ui-egui/src/printing.rs` |

**Source:** `https://github.com/storytold/craft-libs`, revision
`d27646a5f7c8b4fc85d9dd3213b8c88b58e0088d` (the last commit the pinned git dependency resolved to),
directories `crates/print` and `crates/ui`.

**Licence:** MIT OR Apache-2.0 — Copyright (c) 2026 ArtCraft Team and the craft-libs contributors.
The licence texts and the upstream NOTICE are in this directory (`LICENSE-MIT`, `LICENSE-APACHE`,
`NOTICE`), and this repository's `NOTICE` names the two vendored crates.

**What was changed on import (and nothing else):**

- `Cargo.toml`: the fields that were `*.workspace = true` in craft-libs became literals
  (`version = "0.1.0"`, `edition = "2024"`, `license`, `repository`, `rust-version = "1.90"`), and
  `egui = { workspace = true }` became `egui = "0.36"`. The source files are byte-identical.
- `ui/src/printing/tests.rs`, two call sites (2026-11-18): epaint 0.36 asserts in `Drop` that a
  frame's `TexturesDelta` was applied, and a headless test has no renderer to apply it to, so the
  two tests that render text clear the deltas before dropping the output. Without this the crate's
  tests panic under `cargo test --workspace`; nothing outside tests changed.
- `print/src/windows_print.ps1`, the dry run's size check (2026-11-18): `PdfPageRenderOptions`
  takes DIPs, so on a display scaled above 100 % the bitmap comes back multiplied (125 % turns
  1275x1650 into 1594x2063) and the old equality check threw. The dry run now refuses a changed
  *shape* (the ratio must agree within 1 %, the scale within 0.99-4.01), which is what it is for; the
  printed image is drawn at the page's own size either way. Found on a machine whose display scale
  changed between two gate runs, with the same test binary passing before it.
- `ui/src/*/tests.rs` (2026-12-27): egui 0.38 test-code API replacements — `Id::new` became
  `Id::unique` (the deprecated `new` already delegated to `unique`, so ids are unchanged),
  `Ui::id()` became `Ui::scope_id()`, and `icons/tests.rs` reads `ColorImage` through its
  `size()`/`pixels()` methods now that the fields are private. Test code only; nothing outside
  tests changed. The same entry covers the `docking/tests.rs` group-header placeholder: the
  test font set has no U+22EE glyph (epaint 0.38 panics on missing glyphs), so the fixture's
  decorative `⋮` became ASCII `:`; no assertion reads that glyph.

**Updating:** copy the two directories from a newer `craft-libs` revision, re-apply those manifest
edits, and run `cargo check --workspace` plus `cargo xtask layers`. If a newer revision adds crates
or dependencies, add them to the workspace `members` and to `xtask/src/layers.rs`.

**Why vendored rather than rewritten:** the spooler is platform glue (CUPS, PowerShell), and the
widget types are simple data. Vendoring keeps `cargo build` offline-capable and the build
reproducible; replacing them with our own implementation is a separate decision.
