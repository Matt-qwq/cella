---
name: Cella
description: "A native desktop spreadsheet framed by cool blue-gray tools, a white document page and one cobalt locator."
colors:
  sheet-paper: "#FFFFFF"
  sheet-ink: "#000000"
  backplate: "#E7EDF5"
  tool-surface: "#FFFFFF"
  ink: "#1A2230"
  ink-dim: "#4C5868"
  hairline: "#CBD6E4"
  field-border: "#C7D2E3"
  input-bg: "#FFFFFF"
  cobalt: "#2359C4"
  cobalt-wash: "#D7E3F8"
  selection-border: "#2359C4"
  selection-wash: "#2359C422"
  header-selected: "#D5E1F7"
  danger: "#B3261E"
  gridline: "#E3E8EF"
  backplate-night: "#262C37"
  tool-surface-night: "#2D333E"
  ink-night: "#E9EDF3"
  ink-dim-night: "#B6C0CE"
  hairline-night: "#3D4754"
  field-border-night: "#4E596A"
  input-bg-night: "#1F242D"
  cobalt-night: "#9CC0FF"
  cobalt-wash-night: "#2F425E"
  selection-border-night: "#4F7FF0"
  selection-wash-night: "#4F7FF02A"
  header-selected-night: "#314460"
  danger-night: "#FF8A7A"
typography:
  heading:
    fontFamily: "system-ui"
    fontSize: "18px"
    fontWeight: 700
  body:
    fontFamily: "system-ui"
    fontSize: "13px"
    fontWeight: 400
  label:
    fontFamily: "system-ui"
    fontSize: "12.5px"
    fontWeight: 400
  ribbon-label:
    fontFamily: "system-ui"
    fontSize: "11.5px"
    fontWeight: 400
  small:
    fontFamily: "system-ui"
    fontSize: "11px"
    fontWeight: 400
  active-tab:
    fontFamily: "system-ui"
    fontSize: "13px"
    fontWeight: 700
rounded:
  field: "4px"
  button: "6px"
  menu: "8px"
  dialog: "10px"
spacing:
  hairline: "1px"
  control: "22px"
  menu-row: "20px"
  ribbon-row: "27px"
  ribbon-band: "80px"
  ribbon-rail: "22px"
  title-bar: "38px"
  title-bar-mac: "28px"
  formula-bar: "30px"
  sheet-bar: "32px"
  status-bar: "26px"
  name-box-wide: "118px"
  name-box-mid: "100px"
  name-box-narrow: "88px"
  tab-return-slot: "18px"
components:
  button-primary:
    backgroundColor: "{colors.cobalt}"
    textColor: "{colors.sheet-paper}"
    typography: "{typography.body}"
    rounded: "{rounded.button}"
    padding: "6px 3px"
    height: "28px"
    width: "72px"
  button-ghost:
    backgroundColor: "transparent"
    textColor: "{colors.ink}"
    typography: "{typography.body}"
    rounded: "{rounded.button}"
    padding: "6px 3px"
    height: "28px"
    width: "72px"
  text-field:
    backgroundColor: "{colors.input-bg}"
    textColor: "{colors.ink}"
    typography: "{typography.body}"
    rounded: "{rounded.field}"
    padding: "0 6px"
    height: "22px"
  menu-row:
    backgroundColor: "transparent"
    textColor: "{colors.ink}"
    typography: "{typography.label}"
    height: "20px"
  sheet-tab-active:
    backgroundColor: "{colors.tool-surface}"
    textColor: "{colors.ink}"
    typography: "{typography.active-tab}"
    rounded: "{rounded.field}"
    height: "30px"
    width: "72px"
---

# Design System: Cella

> 2026-12-14 核对。机器可读的值取自 `crates/ui-egui/src/theme.rs` 的 `Tokens`；原生控件共用 `widgets.rs` 与 `docs/ui-controls.md` 的构件。

## Overview

**Creative North Star: “报表校对台”**

Cella 把电子表格放在一张白色文档页上。冷蓝灰底板和白色工具面只围在纸页外，唯一的强调色钴蓝用来把当前工作表、行列标头交点、选区边框、名称框与正在编辑的公式连成一条校对线。它是校对着数字的工作台，不是给工作簿加装饰的封面。

界面是平的：层级来自底板与工具面的差别、1px 细线和 2px 定位线，不来自卡片或投影。工作簿自己的颜色、字体和样式定义优先于界面；切到夜间或高对比，不把白色文档页染黑，也不改写单元格。

**Key Characteristics:**
- 白纸在浅色、深色和高对比下都保持白色；只有工具面随主题改变。
- 钴蓝用于定位、焦点和主操作；不用于装饰，也不刷到工作簿数据上。
- 双行功能带、20px 菜单行、22px 控件高度形成紧凑而可点中的工具密度。
- 状态用形状、线宽或字重再加颜色表达，不依赖单一颜色。
- 公式引用色、批注角标和工作簿数据颜色各自独立；界面主题不碰它们。

## Colors

浅色的白纸 `sheet-paper` 承载数据；`backplate` 是标题栏、标签行和状态栏的冷蓝灰底板；`tool-surface` 是双行功能带与公式栏的白色工具面。正文用深冷墨 `ink`，次要文字用 `ink-dim`，分隔与输入边界用 `hairline` 与 `field-border`。夜间以 `-night` 令牌提供同一组角色，纸面与单元格墨色仍是 `sheet-paper` 与 `sheet-ink`。

### Primary
- **Cobalt**（`cobalt` / `cobalt-night`）：唯一的强调色。活动标签、焦点环、选区边界、名称框的编辑地址和确认按钮都从它取色。夜间用更亮的 `cobalt-night`；选区边界另有更亮的 `selection-border-night`，保证白纸上仍能读到一条定位线。
- **Cobalt wash**（`cobalt-wash` / `cobalt-wash-night`）：选中成组工作表等“有状态但不是当前项”的表面。
- **Selection wash**（`selection-wash` / `selection-wash-night`）：选区内部的低饱和蓝面；活动单元格不铺这层面。

### Neutral
- **White page**（`sheet-paper`）与 **cell ink**（`sheet-ink`）：所有外观模式下都不变。
- **Backplate**（`backplate` / `backplate-night`）：标题栏、标签行、标签条与状态栏。
- **Tool surface**（`tool-surface` / `tool-surface-night`）：双行功能带、公式栏和菜单面。**Input**（`input-bg` / `input-bg-night`）是输入框、名称框和公式字段的填底，夜间比工具面更深。
- **Ink**（`ink` / `ink-night`）与 **ink dim**（`ink-dim` / `ink-dim-night`）：正文与次要文字。**Danger**（`danger` / `danger-night`）只给取消、删除和错误文字，不是第二个强调色。
- **Hairline**（`hairline` / `hairline-night`）与 **field border**（`field-border` / `field-border-night`）：1px 分隔和输入框描边。**Gridline**（`gridline`）在纸页上，浅深色共用。
- **Selected header**（`header-selected` / `header-selected-night`）：被选区穿过的行列标头底色；活动行列的标头再向强调色混入 12%。

高对比是已有的第三种外观：黑色工具面、白色纸页与墨色、青色强调、黄色选区。它不改工作簿颜色；和浅色、夜间共用同一条校对线与同一套构件尺寸。

### Named Rules
**The White Page Rule.** 纸页和单元格墨色不随主题变色；主题只改纸页外的工具面。夜间不是把表格涂黑。

**The One Locator Rule.** 钴蓝的位置线索只说明“在哪里”，不说明“是什么数据”。公式引用保持自己的八色引用板，批注保留红/紫角标，图表系列与单元格填充仍归工作簿；不要让蓝色选区变成唯一可辨的线索。

**The Contrast Against the Fill Rule.** 表头可能是工作簿给出的任意颜色；筛选漏斗、圆点、表头规则线和标头文字都按实际底色选墨，图形标记保持至少 3:1。批注角标属于数据，画在筛选按钮表面之上。

## Typography

**Display Font:** 无展示字体。界面只用运行时选出的系统 UI 字体（`system-ui`），仓库不打包字体；单元格使用工作簿指定的字体。
**Body Font:** 与 UI 字体相同，正文与控件为常规字重。
**Label/Mono Font:** 标签与数字沿用 UI 字体；单元格字体由工作簿决定，不是本设计系统的令牌。

**Character:** 中性、紧密、适合长时间校对；没有品牌展示字形、手写体或装饰性字距。

### Hierarchy
- **Heading**（700，18px）：默认的 egui Heading，如开始对话框的标题。对话框与面板标题为 15px、File 页面标题为 16px、About 标题为 17px，都用 700 字重但不使用这套 18px 样式。
- **Body**（400，13px）：按钮、标签页、公式栏和对话框输入。
- **Label**（400，12.5px）：字段值、状态栏、导航与小按钮。
- **Ribbon label**（400，11.5px）：双行功能带里的动词；标签比正文小，但不换行、不抬高带高。
- **Small**（400，11px）：提示、元信息与说明。活动工作表标签是唯一使用 700 的标签页名；成组用底色、描边和线宽表达，不再加粗。

### Named Rules
**The Workbook Font Rule.** 单元格的字体、字号和字重是工作簿数据；界面主题和设计令牌不替换、不改写它们。没有对应粗体文件时，界面字重可以合成；有真实粗体时用真实粗体。

**The Shared Fallback Rule.** 缺字的界面和单元格使用同一组系统脚本回退字库。某个可变回退字体若默认字重低于常规（例如默认 Thin 的 CJK 字库），装入时把它的 `wght` 固定到 400：在这种环境里，界面中文会从过细回到常规，使用同一回退字库补缺字的单元格字形也随之变粗。这只改内存中回退字体的实例；工作簿字体、字号、字重和样式定义不改写，静态字体和本身不轻于常规的可变字体保持原样。

字号和字重服从 File ▸ Options ▸ Editing 的现有“文字粗细”设置（0–100，默认 50）；界面和单元格共用这套渲染选择，不另设一套字重梯度。界面可用于中文的字体来自系统，不新增字体文件。

## Layout

从上到下是标题栏、功能带标签行与双行功能带、公式栏、工作表、标签条、状态栏。默认窗口为 1440×900，最小 640×420，启动时最大化；标题栏在 macOS 为 28px，其他桌面为 38px。

- **功能带**：两行各 27px，整体 80px，整条白工具面坐在冷蓝灰底板上。现有标签与控件保留，不增加第三行；空间不足时在带内横向分页，每页从控件的边缘开始，并预留 22px 的滚动导轨，绝不画出半个控件。中文 Home 在 1330px 宽、英文在 1470px 宽起整条显示。
- **窗口变窄**：小于 760px 时公式栏、标签条和功能带收紧内边距与图标按钮，名称框降到 88px 档而不挤掉公式；状态栏先省略可选统计项，保留缩放区；工作表标签条保留上一张、下一张、全部工作表和新建表入口。
- **工具面**：标题栏、功能带标签行和状态栏共用冷蓝灰底板；双行功能带和公式栏是白色工具面。没有卡片框，也没有把功能带包住的圆角容器。工作表占据余下的全部空间，不设置窗体内边距。
- **搜索入口**：标题栏宽度到 1200px 才放下带文字的“搜索命令”按钮；更窄时保留放大镜按钮与提示。它打开命令面板，不是一个假的就地输入框。

### Breakpoints
- **≥ 1100px / ≥ 760px**：名称框用 118px / 100px 档；低于 760px 用 88px 档。
- **< 760px**：紧凑的工具栏与状态栏；公式栏保留内容宽度优先。
- **≥ 1200px**：标题栏显示带本地化名称的命令搜索入口。
- **1330px / 1470px**：中文 / 英文 Home 功能带整条显示，不再需要滚动。超过宽度不压缩按钮，只分页。

## Elevation & Depth

默认是平的。区域之间用 1px 细线、底板与工具面的色差和位置分开；选中、活动与正在编辑的状态用 2px 钴蓝边框或规则线表达，不用投影。只有弹出菜单、提示与对话框是浮层：菜单 8px 圆角、弹出阴影为向下 4px、模糊 16px；对话框 10px 圆角、阴影为向下 12px、模糊 32px（两者在浅色使用 40/255 黑，夜间使用 90/255 黑）；工作表纸页没有投影。

界面控件没有渐变式动画（`animation_time = 0`，滚动不缓动）。拖拽落点预览与复制选框的行进线属于已有功能，并继续服从“减少动态效果”设置；不要为状态切换新增淡入或滑动。

### Named Rules
**The Flat Work Surface Rule.** 工具面带和单元格都不漂浮；不要用卡片、投影或玻璃拟态给它们加层级。活动感来自线、形状与位置，不来自抬高。

## Shapes

纸页和单元格是直角矩形；只有工具控件带圆角，离纸面越近越方：字段 4px，按钮 6px，菜单 8px，对话框 10px。工作表标签用 4px 顶角，功能带不设卡面。

线宽本身表达状态：静止边界 1px；选区边框、活动行列标头和活动公式/单元格边框 2px；活动工作表标签下划线 2.5px，成组标签下划线 1px。不要靠加粗装饰线、纸页折角、齿边或撕边来表达“纸张”。

## Components

### Ribbon band
- **Shape:** 白工具面上的扁平双行带，27px 每行、80px 总高（`ribbon-band`）；组间 1px 细线，行内 2px 间隙。
- **Color and type:** 工具面用 `tool-surface`，标签用 `label` 字号 11.5px，主要动作图标在上、动词在下；当前标签用钴蓝下划线，活动行用深墨。
- **Overflow:** 带比窗口宽时保留控件原宽，按控件边缘分页，左右各留 22px 滚动导轨；看不到的控件不接收点击，只有完整控件可点。

### Title bar and command search
- **Shape:** 标题栏高 38px（macOS 28px），与功能带标签行共用冷蓝灰底板；没有第二条系统标题。
- **Command search:** 1200px 及以上显示本地化的“搜索命令”文字按钮；更窄时是 28px 宽的放大镜按钮。标题栏不假装输入框，点击只打开现有的命令搜索对话框。
- **Shortcut display:** 只有 macOS 原生菜单真正绑定的快捷键 `⌘⇧P` 才写进标签与提示；其他平台不显示快捷键。

### Formula bar, Name Box, and cell editor
- **Surface:** 公式栏是白色工具面的延续；收起 30px，展开 72px。名称框与公式字段为 22px 高、4px 圆角、1px 输入边界。
- **Name Box:** 地址用 12.5px 粗体；宽度按可用宽度分档：≥1100px 为 118px，≥760px 为 100px，其余为 88px；选区和长地址不移动公式字段左边界。进入编辑时地址文字改为钴蓝；获得焦点时用 2px 钴蓝环。
- **Editing state:** 公式字段由公式栏接管编辑时用 2px 钴蓝环；取消（`danger`）与确认（`cobalt`）只在编辑时可用，静止时置灰。格内编辑框用 2px 选区边界色，光标按填充色取黑或白。

### Selection, headers, and data marks
- **Headers:** 行列标头分为普通、被选区穿过和活动三态。普通标头保持表头底色；选区穿过用 `header-selected` 底色；活动标头在该底色上混入 12% 强调色，并画一条与选区边框同重的 2px 规则线。整行/整列选中保留规则线；仅被选区穿过的标头不画线。
- **Selection:** 当前区域画 2px 选区边框，内部铺 `selection-wash`；活动单元格不铺色，活动格右下角有 6px 填充柄。选区、名称框的活动地址、公式字段和格内编辑框必须能读成同一条定位线。
- **Reference overlays:** 正在编辑的公式引用保留独立的八色引用板，用 1.5px 轮廓和小方块标记；不要把它们并进钴蓝强调色。选区是 2px 边框加填充柄，引用是细轮廓加角标，两者靠形状区分。
- **Data marks:** 批注角标（普通批注红、线程批注紫）和错误检查角标属于工作簿数据，画在筛选按钮等界面构件之上；筛选漏斗取真实表头底色的对比墨，三态分别是静止、规则已设、已隐藏行，图形对比不低于 3:1。

### Sheet tabs
- **Shape and type:** 标签条高 32px，标签高 30px、4px 顶圆角、13px 字体；只有活动标签用 700。
- **States:** 活动标签用 `tool-surface` 面、1px 边界和 2.5px 钴蓝下划线；成组标签用 `cobalt-wash` 面、1px 钴蓝轮廓和 1px 下划线。用户给工作表设的颜色保留为底部 3px 色带，状态线叠在它上方。
- **Reachability:** 浏览滚出活动标签时，标签视口边缘预留独立 18px 槽（不覆盖或裁掉标签，也不参与标签拖拽），显示“Go To”箭头按钮，把活动标签滚回视野而不切换工作表。

### Status bar
- **Shape:** 26px 高，12.5px 文字；左侧保留就绪/输入/编辑/点选模式、忙碌、计算和错误提示，右侧是统计、无障碍、视图和缩放。
- **Narrow behavior:** 可选统计项先让位给缩放区；缩放百分比、滑块、加减按钮保持完整。状态文字同时带可读名称。

### Menus, buttons, and fields
- **Buttons:** 文本按钮高 28px、圆角 6px、最小宽 72px；主按钮用钴蓝填充，浅色配白字、夜间配黑字；次按钮透明底、1px 输入边界。禁用时保留形状，主按钮退成中性面与次墨色。
- **Fields:** 高 22px、圆角 4px、`input-bg` 填底、1px 输入边界，悬停面变浅，聚焦用强调色描边。名称框和公式字段的编辑态使用 2px 环，普通控件框用 1px 边。
- **Menus:** 所有下拉、右键菜单、筛选值和对话框列表共用 20px 行高、右侧快捷键列、勾选列与统一的展开/禁用墨色；菜单本身 8px 圆角，带弹出阴影。
- **Icons:** UI 图标全部由代码绘制（`icons.rs`）；按钮使用同一套 16 单位网格，不用位图、字体图标或厂商图标。

## Do's and Don'ts

### Do:
- **Do** 用 `Tokens` 的语义令牌和 `widgets.rs` 的共享控件；不要在界面里另写颜色或第二套按钮。
- **Do** 在浅色、夜间和高对比下都保留白色文档页与黑色单元格文字。
- **Do** 用形状、线宽或字重再加颜色表达活动、选区、编辑、成组和筛选状态。
- **Do** 先看真实表头/单元格底色再选标记墨色；图形标记至少保持 3:1。
- **Do** 保留双行功能带高度、20px 菜单行和 22px 控件；中文功能带放不下时滚动分页，不压字、不增高。
- **Do** 用现有系统/工作簿字体和“文字粗细”设置；只为可变回退字体的过细默认字重固定常规实例。
- **Do** 使用代码绘制图标和现有批注角标，让批注与数据标记始终压在界面构件之上。

### Don't:
- **Don't** 在表格上画纸张纹理、撕边、水印或装饰性纸页效果。
- **Don't** 用深色、主题或选中色改写用户的单元格填充、条件格式、图表系列、工作簿主题或字体定义。
- **Don't** 让钴蓝只靠色相区分选区与公式引用、批注角标或用户颜色；不要给数据图表引入“界面蓝”系列。
- **Don't** 用卡片、投影、渐变或新的圆角容器包住功能带与工作表。
- **Don't** 为放进更多内容加高功能带、缩小命中区或删成熟控件。
- **Don't** 在界面里引入厂商图标、截图、模板、字体或新字体文件。
- **Don't** 给外观切换、校对或批注新建常驻侧栏；批注继续使用现有批注入口与面板。
- **Don't** 显示未真正绑定的快捷键，或把按钮画成不会接收输入的就地搜索框；也不要放没有对应实现的占位入口。
- **Don't** 用淡入、滑动或装饰动画表达状态；现有拖拽预览与选区行进线遵守“减少动态效果”。
