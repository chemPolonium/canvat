# canvat 待补齐能力（roxy-can 原生迁移）

评估日期：2026-12-21
评估基线：`canvat` `98fc104`（`v0.6.0`）
目标项目：兄弟仓库 `roxy-can`（正在把浏览器 Standard 工作台主面板迁到 canvat 原生窗口）

## 已接入 / 已确认可用

- 字符网格、区域裁剪、边界规则线、矢量图层（曲线 / 状态条 / 负载条）与
  大字图层（Values 等主面板的数值显示）。
- 虚拟化 `TableState`（Trace / Messages / Statistics / Spec 等）、三态表头排序、
  连续字符格横向滚动、列宽拖拽、行/单元格选择与内置矢量滚动条。
- `SplitState` 可拖拽分栏、`LayerStack` 浮层、`MenuState` / `MenuBarState`/
  `CommandPaletteState`、`TooltipState`、`ConfirmDialog`、`TextInputState`、`SelectState`、
  `OpenFileDialog` / `SaveFileDialog`、`WindowConfig::state_path` 窗口几何持久化、
  精准触控板滚轮与横向滚轮、`RepaintHandle` 后台唤醒。
- BigText 大字号层（`View::big_text` / `big_text_scaled`）已用于主面板大数字；
  终端 / `--dump` 回退为普通字符，原生测试通过 `Buffer::big_texts()` 断言。

## 待改进（非阻塞，canvat 侧修复后 roxy-can 不需要改动）

### 1. BigText 布局缓存的淘汰策略

`window.rs` 的 `big_text_layout` 用 `(text, variant, underline)` 作为键缓存
DirectWrite `IDWriteTextLayout`，当前在 `cache.len() >= BIG_TEXT_CACHE_CAP`（256）时
直接 `cache.clear()`。

- **问题**：roxy-can 的 Values / Panel 数值每秒变化多次，不同数字字符串会持续进入缓存；
  一旦活跃数值字符串超过 256 个，每次插入都会清空整张缓存，把静态标签（单位、标题）
  一起驱逐，随后反复重建全部布局，出现抖动和额外的 DirectWrite 分配。
- **建议**：改为有上限的 LRU（例如 256 / 512 项），命中时更新最近使用时间，只淘汰最旧项；
  或至少按代淘汰（保留最近一帧用到的布局），不要一次清空整表。
- **接口约束**：`View::big_text` / `BigTextOptions` / `Buffer::big_texts()` 的公开语义与
  返回类型保持不变，roxy-can 不需要改动调用点。
- **可选**：若未来允许运行时切换字体 / `cjk_family`，缓存键需带上字体代次并在切换时失效；
  目前只有 DPI 变化会清空，先记录约束即可。

### 2. 按需观察项

- 终端后端与 `--dump` 只渲染 BigText 的字符回退，不显示像素层；原生测试需实际运行窗口
  或断言 `Buffer::big_texts()`，文档已注明即可。
- 原生窗口没有内嵌浏览器字体/主题预设，应用自带调色板；canvat 继续提供 `Theme`
  预设但不强制应用采用。

## 范围边界

- 总线模型、命令执行、快照、观测窗口、工程文件由 `roxy-can` 维护；canvat 只提供
  窗口、输入、表格、矢量/大字绘制与浮层原语。
- Panel 操作页（字符网格画布、`.rxpanel` 导入导出）不在本轮主面板迁移范围内。

## 2026-12-21：Graphic 与表格补齐（基于 v0.7.0）

评估对象：`roxy-can` 原生 Graphic 页与主面板表格。

### 1. `TableStyle` 负责交替行底色

`roxy-can` 目前在主面板表格里自己遍历可见行并用 `View::fill_bg` 画
`row % 2` 交替底色（`draw_data_table`），这属于表格原语而不是应用层职责。

希望 `canvat::TableStyle` 增加整行底色字段（例如 `row_style: Style` /
`row_alt_style: Style`，或 `stripe: Option<Style>`），由 `TableState` 的
绘制辅助/Renderer 负责：绘制范围覆盖整个表格宽度（含未落入单元格的边界
和滚动条轨道外侧），并与 `selected_row_style` 的优先级明确约定（选中行
覆盖交替底色）。roxy-can 接入后删除手写的 `fill_bg` 行循环。

### 2. Graphic 离屏渲染 / PNG 导出

旧 Web Graphic 的相机按钮可把当前图表（曲线、游标、读数、LIVE/HOLD 标记）
导出 PNG。canvat 已有字符格 + 矢量层 + BigText + Image 层的完整 `Buffer`
描述，但 `image` feature 只有解码，没有把 `Buffer` 用 Direct2D/DirectWrite
渲染成像素并编码 PNG 的公开接口。

希望 canvat 提供一个通用、无窗口的离屏渲染入口，例如：

- `render_buffer_rgba(&Buffer, RenderOptions) -> Image`（含 cell 文本、矢量层、
  BigText、Image 层，遵循当前字体/DPI 缩放与主题）；
- 或在 `window` feature 下提供 `screenshot` / `save_png` 辅助，内部复用现有
  Direct2D/DirectWrite 绘制代码，并用现有 `image` feature（或 WIC）编码 PNG。

不包含任何 roxy-can 图表语义；roxy-can 只负责传入已绘制的 `Buffer`。这是
原生 Graphic 恢复 PNG 导出的唯一硬阻塞。

### 3. 可选：像素定位文字层

旧 Web 图表用 9–10px 像素字做密集 Y 轴刻度、游标气泡和 lane 数值；当前
canvat 文字只能落在整字符格上。若希望进一步贴近旧观感，可加一个轻量
`TextLayer` / `vector_text`：指定字符格浮点坐标、字号、粗体、对齐、前景色
和可选底色，用 DirectWrite 渲染，不参与字符格排版；不需要复杂段落/换行。
不是 Graphic 功能补齐的阻塞项，先记为后续增强。

### 4. 无需 canvat 改动即可在 roxy-can 完成

以下已在 roxy-can 原生层用现有 canvat 0.7.0 原语实现：矢量曲线/参考线/
marker、裁剪、`MouseEvent::fx/fy` 游标拖拽与平移、滚轮缩放、Nice 自动
坐标轴（带上下留白与整刻度）、多光标、LIVE/HOLD/Fit、Y 轴模式、搜索过滤、
Reference CSV/log 叠加与 trigger marker。无需把图表控件搬进 canvat。
