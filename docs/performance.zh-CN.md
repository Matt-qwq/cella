# 性能

> **最后核对：** 2026-12-02 · **最后更新：** 2026-12-02 · **变更：** 合并——性能只有这一个文件：
> 方法、对比、门禁、帧时间、内存磁盘、复现命令和局限都在这里；机器生成的数字由
> `cargo xtask perf-report` 写回下方标记区。

Cella 面向真实数据量（几十万到上百万行），所以大表上的吞吐是产品功能，不是一个宣传数字。
这里每个数字都带测量日期和复现命令；同一台机器每次跑动大约相差 10%，单次运行不算结论。

## 先说结论

- **打开 70 MB / 100 万行 × 8 列 / 200 万公式的文件：2.46 秒**，Excel 16 是 8.64 秒，WPS 12.1 是 11.05 秒。
- **按键到出帧 0.95 毫秒**（p95 1.12 毫秒），100 万行下滚动一帧 2.0 毫秒。
- **完整重算比 Excel 慢 4 倍**（0.307 秒对 0.073 秒）；内存也比 Excel 高（857 MB 对 577 MB）。这两项我们输。

## 与 Excel、WPS 对比

同一个文件、三款产品、同一台机器：100 万行 × 8 列、200 万公式、70 MB，由 Cella 写出。三者都打开它、
做同一个编辑（`B1 = 3`，触发一条 100 万单元格的依赖链），并执行完整重算；三者答案一致。Excel 与 WPS
通过 COM 驱动。**测量于 2026-11-23，各跑三遍取中位数。**

| 操作（100 万行 × 8 列） | Excel 16.0 | WPS 12.1 | Cella |
|---|---:|---:|---:|
| 打开这个 70 MB 文件 | 8.64 s | 11.05 s | **2.46 s**（Excel 的 3.5 分之一） |
| 编辑 `B1` → 100 万单元格依赖链 | 0.171 s | 14.94 s | 0.157 s |
| **完整重算（F9），200 万公式** | **0.073 s** | — | 0.307 s（**慢 4 倍**） |
| 全表查找替换（100 万单元格） | 13.512 s | 6.886 s | **4.48 s**（Excel 的 3 分之一） |
| 粘贴 600 万单元格 | 6.947 s | 3.881 s | **1.06 s**（Excel 的 6.5 分之一） |
| 在 C 列插入一整列（右移 100 万行） | 0.941 s | 0.497 s | **0.017 s**（Excel 的 55 分之一） |
| 再删掉它 | 1.365 s | 0.452 s | **0.013 s**（Excel 的 105 分之一） |
| 给 600 万单元格加数据条 | 0.165 s | 0.035 s | **0.0011 s** |
| 打开后的工作集内存 | **577 MB** | 981 MB | 857 MB |

范围：Excel 打开 8.63–8.65 s，编辑 0.160–0.192 s，F9 0.064–0.087 s；WPS 打开 10.89–11.26 s，
编辑 14.67–15.20 s（WPS 没测 F9，它光编辑就要 15 秒）；Cella 打开 2.43–2.49 s，编辑 0.154–0.160 s，
F9 0.304–0.309 s。F9 是交错测的（Excel、Cella、Excel、Cella），两边看到的是同一台机器。

**筛选那一行要看清：** Cella 的自动筛选只是标记范围、惰性隐藏行（0.0008 s）；Excel 和 WPS 先把筛选
结构和下拉状态建好（0.059 s / 0.091 s）。这是设计差异，不是速度比拼——清除筛选三者都是 7 毫秒。

## 门禁：59 个场景

每次发版跑 `cargo xtask perf`：100 万行和 10 万行两档，对照 `xtask/perf-budgets.txt`。预算取
「安静一次的两倍」，所以超预算就是真回归，不是噪声。下表由 `cargo xtask perf-report` 写回：

<!-- perf:gate:start -->
> **生成于 2026-12-02**（`833ae76`，Cella 0.13.0；windows x86_64；rustc 1.97.1 (8bab26f4f 2026-07-14)）。
> 机器空闲时跑，每个场景取三次中最快的一次。**一边编译一边测不算测量。**

```text

budgets xtask/perf-budgets.txt (scale 1.00)

scenario                 rows    measured     budget      of
------------------  ---------  ----------  ---------  ------
fill.values            100000      104 ms     250 ms     42%
fill.formulas          100000      124 ms     290 ms     43%
fill.chained           100000      164 ms     370 ms     44%
fill.autofill          100000       80 ms     190 ms     42%
aggregate              100000       15 ms     110 ms     14%
calc.countif           100000      3.9 ms      20 ms     20%
calc.vlookup           100000      100 us      30 ms      0%
calc.sumproduct        100000      8.7 ms      40 ms     22%
edit.recalc            100000       34 ms     160 ms     21%
edit.undo              100000      100 us     3.0 ms      3%
f9.calculateNow        100000       59 ms     180 ms     33%
sort.desc              100000      172 ms     580 ms     30%
sort.formulas          100000      253 ms     760 ms     33%
struct.insertRow       100000      180 ms     420 ms     43%
struct.deleteRow       100000      184 ms     420 ms     44%
save.xlsx              100000      159 ms     300 ms     53%
open.xlsx              100000      288 ms     520 ms     55%
rebuild.graph          100000       55 ms     110 ms     50%
open.csv               100000       77 ms     130 ms     59%
filter.apply           100000      100 us     1.0 ms     10%
filter.clear           100000      300 us     1.0 ms     30%
find.replaceAll        100000      439 ms     890 ms     49%
paste.block            100000       89 ms     210 ms     42%
struct.insertColumn     100000      1.0 ms     2.0 ms     50%
struct.deleteColumn     100000      1.0 ms     2.0 ms     50%
cf.apply               100000      100 us     1.0 ms     10%
pivot.refresh          100000       33 ms      80 ms     41%
print.pdf              100000      2.23 s     4.45 s     50%
fill.values           1000000      1.11 s     3.05 s     36%
fill.formulas         1000000      1.02 s     2.55 s     40%
fill.chained          1000000      1.45 s     3.55 s     41%
fill.autofill         1000000      294 ms     885 ms     33%
aggregate             1000000       92 ms     1.15 s      8%
calc.countif          1000000       43 ms     160 ms     27%
calc.vlookup          1000000      900 us     220 ms      0%
calc.sumproduct       1000000       96 ms     240 ms     40%
edit.recalc           1000000      310 ms     1.45 s     21%
edit.undo             1000000      1.6 ms      52 ms      3%
f9.calculateNow       1000000      609 ms     1.60 s     38%
sort.desc             1000000      1.82 s     6.70 s     27%
sort.formulas         1000000      2.72 s     8.65 s     31%
struct.insertRow      1000000      2.14 s     4.80 s     45%
struct.deleteRow      1000000      2.18 s     4.40 s     50%
save.xlsx             1000000      2.09 s     3.40 s     61%
open.xlsx             1000000      3.35 s     5.90 s     57%
rebuild.graph         1000000      776 ms     1.45 s     54%
open.csv              1000000      738 ms     1.25 s     59%
filter.apply          1000000      1.0 ms     1.6 ms     62%
filter.clear          1000000      7.9 ms      15 ms     53%
find.replaceAll       1000000      4.50 s     9.00 s     50%
paste.block           1000000      901 ms     2.15 s     42%
struct.insertColumn    1000000       13 ms      26 ms     50%
struct.deleteColumn    1000000       20 ms      36 ms     54%
cf.apply              1000000      900 us     1.6 ms     56%
pivot.refresh         1000000      358 ms     600 ms     60%
print.pdf             1000000      3.93 s     8.25 s     48%
save.repeat            100000      168 ms     370 ms     45%
save.repeat           1000000      1.78 s     3.20 s     56%
mem_drift              100000      3.7 ms      11 ms     34%

OK: all 59 scenarios within budget (xtask/perf-budgets.txt)

```

内存摘要（完整明细见 `target/performance/memory.txt`）：

```text
  TOTAL                            778087842   100.0%  778.1 MB
the same workbook saved as xlsx (70371330 bytes) and opened again
  TOTAL                            615102940   100.0%  615.1 MB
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

## 这一页不声称的东西

- **只有这一台机器、这一个文件。** 所有数字都是开发机（Windows 11、Ryzen 7 9700X、32 GB）和上文点名的
  参考文件；同一台机器每次跑的波动约 10%，单次运行不算结论。
- **Excel 和 WPS 的数字来自观测**：同一文件、同一协议，通过 COM 驱动，不是它们的最好成绩，也不是我们的。
- **WPS 没有测完整重算**——它光编辑就要 15 秒。
- **一边编译一边测不算测量。** 门禁跑在空闲机器上；2026-12-02 凌晨试过三次，每次都因为同时有编译任务
  占着机器而把保存测成 13–17 秒（正常 1.7 秒），那三次的数据全部作废。
- **macOS、Linux、wasm 没有测。**
- **长跑内存漂移**（一小时以上的会话）没有测。

## 附：原始明细在哪

文档里只保留能读的数字；机器生成的原始明细不进仓库，用命令重新生成：

- `xtask/bench-commands.md` —— 443 个命令的耗时台账，`cargo xtask bench-commands` 生成，
  `cargo xtask bench-coverage` 会检查它是否覆盖全部命令。
- `target/performance/functions.md`、`shapes.md`、`frames.md` —— 函数、形状三维、帧时间的完整明细。
