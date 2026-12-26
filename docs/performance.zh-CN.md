# 性能

> **最后核对：** 2026-12-26 · **最后更新：** 2026-12-26 · **变更：** 12-26：大矩形对齐/填色走单条样式带（见“交互延迟”节）。合并——性能只有这一个文件：
> 方法、对比、门禁、帧时间、内存磁盘、复现命令和测量条件都在这里；机器生成的数字由
> `cargo xtask perf-report` 写回下方标记区。

Cella 面向真实数据量（几十万到上百万行），所以大表上的吞吐是产品功能，不是一个宣传数字。
这里每个数字都带测量日期和复现命令；同一台机器每次跑动大约相差 10%，单次运行不算结论。

## 先说结论

- **打开 70 MB / 100 万行 × 8 列 / 200 万公式的文件：2.46 秒**，Excel 16 是 8.64 秒，WPS 12.1 是 11.05 秒。
- **按键到出帧 0.95 毫秒**（p95 1.12 毫秒），100 万行下滚动一帧 2.0 毫秒。
- **100 万行插入一整列 0.017 秒**，Excel 0.941 秒；**粘贴 600 万单元格 1.06 秒**，Excel 6.947 秒。

## 与 Excel、WPS 对比

同一个文件、三款产品、同一台机器：100 万行 × 8 列、200 万公式、70 MB，由 Cella 写出。三者都打开它、
做同一个编辑（`B1 = 3`，触发一条 100 万单元格的依赖链），并执行完整重算；三者答案一致。Excel 与 WPS
通过 COM 驱动。**测量于 2026-11-23，各跑三遍取中位数。**

| 操作（100 万行 × 8 列） | Excel 16.0 | WPS 12.1 | Cella |
|---|---:|---:|---:|
| 打开这个 70 MB 文件 | 8.64 s | 11.05 s | **2.46 s**（Excel 的 3.5 分之一） |
| 编辑 `B1` → 100 万单元格依赖链 | 0.171 s | 14.94 s | 0.157 s |
| 完整重算（F9），200 万公式 | 0.073 s | — | 0.307 s |
| 全表查找替换（100 万单元格） | 13.512 s | 6.886 s | **4.48 s**（Excel 的 3 分之一） |
| 粘贴 600 万单元格 | 6.947 s | 3.881 s | **1.06 s**（Excel 的 6.5 分之一） |
| 在 C 列插入一整列（右移 100 万行） | 0.941 s | 0.497 s | **0.017 s**（Excel 的 55 分之一） |
| 再删掉它 | 1.365 s | 0.452 s | **0.013 s**（Excel 的 105 分之一） |
| 给 600 万单元格加数据条 | 0.165 s | 0.035 s | **0.0011 s** |
| 打开后的工作集内存 | **577 MB** | 981 MB | 857 MB |

范围：Excel 打开 8.63–8.65 s，编辑 0.160–0.192 s，F9 0.064–0.087 s；WPS 打开 10.89–11.26 s，
编辑 14.67–15.20 s（WPS 未参与完整重算这一项）；Cella 打开 2.43–2.49 s，编辑 0.154–0.160 s，
F9 0.304–0.309 s。F9 是交错测的（Excel、Cella、Excel、Cella），两边看到的是同一台机器。

**筛选是设计差异：** Cella 的自动筛选只标记范围、惰性隐藏行（0.0008 s）；Excel 和 WPS 会事先建好
筛选结构和下拉状态（0.059 s / 0.091 s）。清除筛选三者都是 7 毫秒。

## 门禁：59 个场景

每次发版跑 `cargo xtask perf`：100 万行和 10 万行两档，对照 `xtask/perf-budgets.txt`。预算取
「安静一次的两倍」，所以超预算就是真回归，不是噪声。下表由 `cargo xtask perf-report` 写回：

<!-- perf:gate:start -->
> **生成于 2026-12-04**（`77ac4f8`，Cella 0.14.0；windows x86_64；rustc 1.97.1 (8bab26f4f 2026-07-14)）。
> 机器空闲时跑，每个场景取三次中最快的一次。**一边编译一边测不算测量。**

```text

budgets xtask/perf-budgets.txt (scale 1.00)

scenario                 rows    measured     budget      of
------------------  ---------  ----------  ---------  ------
fill.values            100000       98 ms     250 ms     39%
fill.formulas          100000      120 ms     290 ms     41%
fill.chained           100000      160 ms     370 ms     43%
fill.autofill          100000       82 ms     190 ms     43%
aggregate              100000       17 ms     110 ms     15%
calc.countif           100000      4.3 ms      20 ms     22%
calc.vlookup           100000      100 us      30 ms      0%
calc.sumproduct        100000      9.6 ms      40 ms     24%
edit.recalc            100000       33 ms     160 ms     21%
edit.undo              100000      100 us     3.0 ms      3%
f9.calculateNow        100000       54 ms     180 ms     30%
sort.desc              100000      167 ms     580 ms     29%
sort.formulas          100000      240 ms     760 ms     32%
struct.insertRow       100000      186 ms     420 ms     44%
struct.deleteRow       100000      173 ms     420 ms     41%
save.xlsx              100000      150 ms     300 ms     50%
open.xlsx              100000      295 ms     520 ms     57%
rebuild.graph          100000       59 ms     110 ms     54%
open.csv               100000       76 ms     130 ms     59%
filter.apply           100000      100 us     1.0 ms     10%
filter.clear           100000      300 us     1.0 ms     30%
find.replaceAll        100000      441 ms     890 ms     50%
paste.block            100000       86 ms     210 ms     41%
struct.insertColumn     100000      1.0 ms     2.0 ms     50%
struct.deleteColumn     100000      1.0 ms     2.0 ms     50%
cf.apply               100000      100 us     1.0 ms     10%
pivot.refresh          100000       36 ms      80 ms     45%
print.pdf              100000      2.29 s     4.45 s     51%
fill.values           1000000      1.15 s     3.05 s     38%
fill.formulas         1000000      1.02 s     2.55 s     40%
fill.chained          1000000      1.51 s     3.55 s     43%
fill.autofill         1000000      289 ms     885 ms     33%
aggregate             1000000       90 ms     1.15 s      8%
calc.countif          1000000       41 ms     160 ms     26%
calc.vlookup          1000000      900 us     220 ms      0%
calc.sumproduct       1000000       95 ms     240 ms     39%
edit.recalc           1000000      308 ms     1.45 s     21%
edit.undo             1000000      1.5 ms      52 ms      3%
f9.calculateNow       1000000      607 ms     1.60 s     38%
sort.desc             1000000      1.86 s     6.70 s     28%
sort.formulas         1000000      2.57 s     8.65 s     30%
struct.insertRow      1000000      2.10 s     4.80 s     44%
struct.deleteRow      1000000      2.03 s     4.40 s     46%
save.xlsx             1000000      1.89 s     3.40 s     56%
open.xlsx             1000000      2.97 s     5.90 s     50%
rebuild.graph         1000000      763 ms     1.45 s     53%
open.csv              1000000      709 ms     1.25 s     57%
filter.apply          1000000      800 us     1.6 ms     50%
filter.clear          1000000      8.2 ms      15 ms     55%
find.replaceAll       1000000      4.24 s     9.00 s     47%
paste.block           1000000      866 ms     2.15 s     40%
struct.insertColumn    1000000       13 ms      26 ms     52%
struct.deleteColumn    1000000       17 ms      36 ms     47%
cf.apply              1000000      800 us     1.6 ms     50%
pivot.refresh         1000000      344 ms     600 ms     57%
print.pdf             1000000      4.00 s     8.25 s     49%
save.repeat            100000      150 ms     370 ms     41%
save.repeat           1000000      1.70 s     3.20 s     53%
mem_drift              100000      3.5 ms      11 ms     32%

OK: all 59 scenarios within budget (xtask/perf-budgets.txt)

```

内存摘要（完整明细见 `target/performance/memory.txt`）：

```text
  TOTAL                            778087914   100.0%  778.1 MB
the same workbook saved as xlsx (70371330 bytes) and opened again
  TOTAL                            615102988   100.0%  615.1 MB
```
<!-- perf:gate:end -->

## 交互延迟（人真正感觉到的那部分）

大操作是秒表，日常是一下一下敲的。**2026-12-01**，100 万行，release 构建：

| 项目 | 时间 | 工具 |
|---|---|---|
| 一次按键变成一帧 | **0.95 ms**（p50），1.12 ms（p95） | `bench_feel --rows=1000000` |
| 回车提交并重算 | 1.55 ms | 同上 |
| 选中整列的第一帧 | **1.10 ms**（12-01 之前是 57.08 ms） | 同上 |
| 撤销 100 万行之外的编辑 | **1.46 ms** | 同上 |
| 标记这次撤销的那一帧 | 1.33 ms | 同上 |

**2026-12-26，大矩形格式（10000×30，30 万格，首次应用中位数）：**65,536 格以上的矩形做对齐或填色走单条样式带，不再逐格写。空白矩形约 37 ms → 0.003–0.011 ms，稀疏（约 1% 存值）约 37 ms → 0.2 ms，密集约 45 ms → 32–35 ms，混合约 45 ms → 31–32 ms；2,592 项抽查（存值、样式、撤销、重做）全过。边界如实报：密集和混合只快两到三成，且这是同一工作树改前改后的对比，改善不能全归于样式带本身；本轮未与 WPS 对比。

整窗一帧的 CPU 时间（**2026-11-26**，`cargo xtask bench-ui`，各阶段中位数）：

| 阶段 | 中位数 | 预算 | 说明 |
|---|---:|---:|---|
| 空闲 | 1.0 ms | 3.0 ms | 不改变文档的重绘 |
| 滚动一屏 | 2.0 ms | 6.0 ms | 每帧排新的一带行 |
| 跳 6 万行 | 1.7 ms | 8.0 ms | 冷带、新的已用区起点，最坏情况 |
| 按键 | 1.1 ms | 5.0 ms | 打开或延长单元格编辑框 |
| 回车提交 | 15 ms | 250 ms | 写入并重算读它的公式 |
| 撤销 | 3.3 ms | 250 ms | 同一个恢复，反过来 |
| 拖选 | 1.2 ms | 5.0 ms | 按住拖动，选区增长 |

## 内存与磁盘

- 100 万行 × 6 列、200 万公式：**778 MB** 活动堆，存成 `.xlsx` 是 70.4 MB（2026-12-02 生成）。
- 一个 100 万行的表删掉 70 万行后，保存时把页文件折回：**18.5 → 5.5 MiB**，耗时 26 ms。
- 排序运行时文档最多涨 **57.9 MB**（100 万行），整列字体一步涨 1.0 MB。

## 为什么快，五句话

单元格是列式存储加按带位图、共享文本与数字表，不是一格一个对象；一帧只读视口覆盖到的段。
公式编译成带前置区域的图，完整重算走图而不是重新解析文本。每一步撤销是 `Arc` 共享的页文件
快照，撤销只换指针再恢复，不做拷贝。图表、条件格式和透视缓存按文档修订号惰性构建。所有昂贵
路径都由每次发版时的门禁测着，所以一直有数字。

## 自己验证

```text
cargo xtask perf                 # 59 个场景，10 万和 100 万行，对照 xtask/perf-budgets.txt
cargo xtask perf-report          # 把门禁表写回本页的标记区（需要空闲机器）
cargo xtask bench-ui             # 帧时间标尺，写到 target/performance/frames.md
cargo run --release -p cella-ui-egui --example bench_feel -- --rows=1000000   # 输入延迟
cargo xtask corpus --fetch --all # 18 个真实工作簿：打开、保存、再打开、外部解析器回读
```

## 测量条件

- 机器：Windows 11、Ryzen 7 9700X、32 GB；release 构建；跑动之间波动约 10%，表里取多轮中的代表值。
- 对比文件：100 万行 × 8 列、200 万公式、70 MB，由 Cella 写出；三款产品跑同一个文件、同一个编辑、
  同一次完整重算，答案一致。Excel 与 WPS 通过 COM 驱动，F9 交错测量。
- 门禁数字取自空闲机器；完整明细和复现命令见上。
- 本页数字来自 Windows x64；macOS、Linux 与 wasm 的性能另行发布时给出。

## 附：原始明细在哪

文档里只保留能读的数字；机器生成的原始明细不进仓库，用命令重新生成：

- `xtask/bench-commands.md` —— 443 个命令的耗时台账，`cargo xtask bench-commands` 生成，
  `cargo xtask bench-coverage` 会检查它是否覆盖全部命令。
- `target/performance/functions.md`、`shapes.md`、`frames.md` —— 函数、形状三维、帧时间的完整明细。
