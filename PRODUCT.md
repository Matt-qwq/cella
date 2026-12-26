# Product

<!-- impeccable:product-schema 1 -->

## Platform

adaptive

按 adaptive 记录：产品覆盖多个桌面系统，实际平台为 macOS、Windows、Linux、BSD。界面由 Rust 与 egui 编写，各平台共用同一套界面与交互，不为单个系统单独设计界面；产品形态是原生桌面应用，不以 Web 或移动端为交付平台，也没有移动端客户端。

## Users

主要用户是中文桌面办公人群：在工作电脑上处理本地表格，用中文输入法录入内容，调整排版、筛选数据、切换工作表、查找并执行命令，同时继续使用熟悉的专业快捷键。产品也服务需要处理较大数据集、或通过命令与程序驱动表格的使用者；当前易用性优先级在常见日常办公路径。

## Product Purpose

Cella 是一个独立的开源电子表格，用 Rust 原生实现。它要让人在桌面端打开别人发来的常见表格文件，完成录入、排版、筛选、工作表切换与命令查找，保存后还能被 Excel、WPS 等常用表格软件正确打开，减少日常办公中的操作中断与文件往返损耗。

## Positioning

Cella 是原生专业表格：确定性本地引擎（计算、文件兼容与撤销全部在本机可验证）+ 可由 AI 操控的接口（命令、控制通道、CLI、MCP），AI 可选且默认不外发数据；不以复制全部 Excel 按钮为目标。完整范围口径见单一权威文档 [docs/product-scope.md](docs/product-scope.md)。它不复制厂商界面，也不使用厂商的品牌资产；独立性、开源与原生桌面是这一方向的前提。

## Operating Context

- 主要场景是中文办公环境中的本地桌面工作：中文输入法录入、键盘与鼠标交替操作、多工作表和多工作簿之间切换。
- 文件通常来自同事或外部机构，编辑后再交回；因此打开、保存和往返后的内容一致，与快捷键习惯同样重要。
- 常用动作包括单元格录入与编辑、字体与对齐等排版、筛选、切换工作表、用命令面板查找功能，以及撤销重做。
- 日常操作以本地文件为主，不依赖浏览器；同一套命令还可由命令行、控制通道和 MCP 调用。

## Capabilities and Constraints

- 文件：读写 `.xlsx`（样式、表格、图表、数据透视表、条件格式、数据验证、批注、切片器与时间线，未建模内容尽量原样保留）；读取 `.xls`（含图表与形状，另存为 `.xlsx`）；读写带密码的工作簿、CSV/TSV 与自有 JSON 工作簿；导出 PDF 和打印。`.xls` 不保留 OLE 对象、控件和图表工作表。
- 编辑与排版：录入与编辑单元格，设置字体、对齐、换行、合并、行列尺寸与数字格式，并支持撤销重做。
- 计算与数据：500 多个 Excel 函数、动态数组与溢出、`LET`/`LAMBDA`、表格与结构化引用、迭代计算、多线程重算；排序、自动筛选、高级筛选、查找替换；数据透视表、切片器、时间线。
- 中文输入：系统输入法的组合输入在单元格编辑器和公式栏中显示与提交，Esc 取消组合；界面提供英文和简体中文，公式语法保持 en-US。
- 命令与键盘：用户可见的动作都有对应命令；命令面板可搜索并执行命令；提供键位提示、键盘上下文菜单与跨平台快捷键（macOS 以 Cmd 为主，部分组合保留 Control）。
- 平台约束：原生桌面、Rust + egui、各平台共用界面；不提供移动端客户端。界面层与引擎分层，界面可替换。

## Brand Commitments

- 名称 Cella；独立开源产品，许可为 MIT OR Apache-2.0。
- 本产品不是 ArtCraft 产品，也不带 ArtCraft 标识。
- 易用性可对标 WPS 表格，但不克隆厂商界面，也不引入厂商或第三方的图标、截图、模板等视觉资产；资产使用遵循仓库的归属登记规则。
- 资产使用遵循仓库的归属登记规则。

## Evidence on Hand

- 公开文档：[README.zh-CN.md](README.zh-CN.md)、[docs/architecture.md](docs/architecture.md)、[docs/ui-parity.md](docs/ui-parity.md)、[docs/feel.md](docs/feel.md)、[docs/localization-parity.md](docs/localization-parity.md)、[docs/file-format-parity.md](docs/file-format-parity.md)、[docs/performance.zh-CN.md](docs/performance.zh-CN.md)、[docs/target-app-parity.md](docs/target-app-parity.md)。
- 自动化证据：命令目录与测试覆盖命令、XLSX 往返、输入法组合、无障碍、快捷键；性能门禁与大文件实测；离屏快照可复现界面。
- 仓库不含真实客户的工作簿、客户证言、厂商截图或厂商素材；后续不得虚构这些内容。

## Product Principles

1. 先保住日常路径：录入、排版、筛选、切换工作表、命令查找必须顺畅可用。
2. 键盘不断流：保留专业快捷键，命令可查可执行，主要工作不必逐层翻菜单。
3. 文件能往返：常见表格文件打开、保存、交回不丢内容，文件兼容性优先。
4. 易用性向 WPS 表格看齐，界面和资产保持独立。
5. 原生桌面、共用界面：以同一套界面服务 macOS、Windows、Linux、BSD。

## Accessibility & Inclusion

- 键盘可完成主要操作，提供键位提示、可搜索命令与带可读名称的控件；可访问性树供辅助技术读取。
- 中文输入法组合输入在编辑器和公式栏可用；界面支持英文与简体中文，公式语言为 en-US。
- 未记录 WCAG 等正式无障碍合规标准；已知需求以键盘操作、可读名称和中文录入为主。
