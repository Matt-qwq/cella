# Cella 0.13.0

A spreadsheet that opens a million-row, two-million-formula workbook in **2.46 s** where Excel 16
takes 8.64 s and WPS 12.1 takes 11.05 s — and then keeps up while you type.

- **Open:** 70 MB, 1,000,000 rows × 8 columns, 2,000,000 formulas: **2.46 s**. Pasted 6,000,000 cells:
  **1.06 s** (Excel 6.95 s); a whole column inserted in a million rows: **0.017 s** (Excel 0.94 s).
- **Typing:** 0.95 ms from key to frame (p95 1.12 ms), measured on that same million-row sheet.
- **Workbooks keep what they carry:** charts and chart sheets, PivotTables, slicers, timelines,
  conditional formats, tables, comments and a Power Pivot data model survive an open → edit → save,
  and **Excel 16 opens 17 of the 18 real workbooks after Cella has saved them** (the eighteenth is
  refused by Excel as published, before Cella touches it).
- **The small things that make a tool feel alive:** a slow save shows its progress and confirms with a
  toast, a copied range's border marches, an undo marks what it put back, and a Chinese, Japanese or
  Korean input method reaches the cell on its first keystroke instead of losing it.

| Same 70 MB file, same machine (2026-11-23, median of three) | Cella | Excel 16 | WPS 12.1 |
|---|---:|---:|---:|
| Open | **2.46 s** | 8.64 s | 11.05 s |
| Edit → 1M-cell dependency chain | 0.157 s | **0.171 s** | 14.94 s |
| Full recalculation, 2M formulas | 0.307 s | **0.073 s** | — |
| Working set after opening | 857 MB | **577 MB** | 981 MB |

The method, the whole 59-scenario gate and every reproduction command are in
[docs/performance.zh-CN.md](docs/performance.zh-CN.md).

## Installing

- **Windows x64:** `cella-0.13.0-windows-x64-portable.zip` — unpack and run `cella.exe`. The MSI is
  beside it if you want an installer.
- **Unsigned.** Windows SmartScreen will say "unknown publisher"; the binaries are built from the tag
  by [`.github/workflows/windows-package.yml`](.github/workflows/windows-package.yml).
- **Upgrading from an earlier build:** uninstall it first. Cella's MSI UpgradeCode changed on
  2026-11-18, so an older installation is not upgraded over.

## 中文

Excel 之外的一个选择：**打开 70 MB、100 万行 × 8 列、200 万公式的工作簿只要 2.46 秒**（Excel 16 是
8.64 秒，WPS 12.1 是 11.05 秒），而且打开之后打字不卡：按键到出帧 0.95 毫秒。

- 粘贴 600 万单元格 1.06 秒（Excel 6.95 秒）；100 万行里插入一整列 0.017 秒（Excel 0.94 秒）。
- 图表、图表工作表、数据透视表、切片器、时间线、条件格式、表格、批注和 Power Pivot 数据模型，
  在「打开 → 编辑 → 保存」之后都还在；18 个真实工作簿由 Cella 保存之后，有 17 个能被 Excel 16 直接
  打开，剩下那一个是 Excel 自己也不认的原始文件。
- 保存慢的时候有进度条，完成后有提示；复制的区域边框在走；撤销会把改动标出来。
- 完整的方法、59 个性能场景和复现命令见 [docs/performance.zh-CN.md](docs/performance.zh-CN.md)。

Windows x64 提供便携 zip 和 MSI，未签名（SmartScreen 会提示"未知发布者"）。从旧版本升级请先卸载：
MSI 的 UpgradeCode 在 2026-11-18 换过。

本构建未验证：macOS 和 Linux 没有打包；证书签名没有；语料里那一个 `123233_charts.xlsx` 在 Cella
保存之前就开不了，留着当读取测试用。

## Not verified in this build

- **macOS and Linux:** not packaged here; this workflow builds Windows x64 only.
- **Signing:** none. The artifacts are reproducible from the tag and carry a checksum, but no
  publisher certificate.
- **One corpus workbook** (`123233_charts.xlsx`) cannot be opened by Excel at all, before or after
  Cella saves it; it is kept in the corpus as a reader test.
