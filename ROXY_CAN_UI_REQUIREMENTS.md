# canvat 待补齐能力（roxy-can 原生迁移）

评估日期：2026-12-21
评估基线：`canvat` `98fc104`（`v0.6.0`）
目标项目：兄弟仓库 `roxy-can`（正在把浏览器 Standard 工作台主面板迁到 canvat 原生窗口）

## 已接入 / 已确认可用

- 字符网格、区域裁剪、边界规则线、矢量图层（曲线 / 状态条 / 负载条）与
  大字图层（Values 等主面板的数值显示）。
- 虚拟化 `TableState`（Trace / Messages / Statistics / Spec 等）、三态表头排序、
  连续字符格横向滚动、列宽拖拽、行/单元格选择与内置矢量滚动条。
- `SplitState` 可拖拽分栏（`overlay_divider` 零厚度分隔线本身仅显示、不拦截鼠标；
  悬停/拖动/双击重置仅由固定右上角 3×1 格 `resize_grip` 底条（`render_resize_grip`，中间普通 1×1 `■`）触发，
  可选右键 `grip_menu` 菜单返回动作索引；`grip_pointer_shape` 与通用
  `ResizeAxes` / `pointer_shape` 提供横/竖/四向 resize 光标）、`LayerStack` 浮层、
  `MenuState` / `MenuBarState`/
  `CommandPaletteState`、`TooltipState`、`ConfirmDialog`、`TextInputState`（含鼠标选择交互）、`SelectState`、
  `OpenFileDialog` / `SaveFileDialog`、`WindowConfig::state_path` 窗口几何持久化、
  精准触控板滚轮与横向滚轮、`RepaintHandle` 后台唤醒。
- BigText 大字号层（`View::big_text` / `big_text_scaled`）已用于主面板大数字；
  原生测试通过 `Buffer::big_texts()` 断言。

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

- 原生测试需实际运行窗口或断言 `Buffer::big_texts()`，文档已注明即可。
- 原生窗口没有内嵌浏览器字体/主题预设，应用自带调色板；canvat 继续提供 `Theme`
  预设但不强制应用采用。

## 范围边界

- 总线模型、命令执行、快照、观测窗口、工程文件由 `roxy-can` 维护；canvat 只提供
  窗口、输入、表格、矢量/大字绘制与浮层原语。
- Panel 操作页（字符网格画布、`.rxpanel` 导入导出）不在本轮主面板迁移范围内。

## 2027-01-02：grip 简化为 3×1 底条 + 中间 1×1 `■`，撤销强制宽字符对（基于 0176db8）

- 需求：撤销强制 2 格宽字符对实现，恢复全局普通字符渲染（`■` U+25A0 与 `◼` U+25FC 都按 1 格宽普通字形，不做任何特殊宽度/几何渲染）；`SplitState::resize_grip` 默认改为 3×1 把手：整条底条略异于页眉底色，左/右空格，中间为正常 1×1 渲染的 `■`（U+25A0）配高对比前景；normal/hovered/dragging 只变中间前景（active 保留加粗）；保留公开 helper 供 roxy DockLayout 槽位/列头 grip 复用。
- 全局恢复：移除 `Buffer`/`View`/`Window` 中的 `GRIP_SQUARE`、`write_forced_pair`、`put_forced_wide_glyph`、强制宽字符对清理/裁剪及渲染特判；`■`/`◼` 的普通 `View::print` 各占 1 格，普通字体渲染。新增 `buffer::tests::u25a0_and_u25fc_are_single_width_normal_glyphs` 断言宽度与 1 格输出。
- `SplitState::resize_grip` 几何与外观：
  - `RESIZE_GRIP_WIDTH = 3`；`grip_rect` 返回 3×1：水平 split `(layout.first.right() - 3, layout.first.y, 3, 1)`，垂直 split `(layout.second.right() - 3, layout.second.y, 3, 1)`；collapsed/空/锚定面板宽 `< 3` 返回 `None`；`hit_grip` / `hit_divider` / `hit_divider_mouse` 命中整个 3×1 三格（含小数坐标）。
  - `render_resize_grip(view, grip, ResizeGripState) -> bool`：`grip` 左上 3×1 区域整块填充由底层第一个单元格背景派生的略异底色（浅色背景压暗约 12%，深色背景提亮约 12%；`Color::Reset` 解析为框架默认背景 `DEFAULT_BG`）；左右格写空格（前景 `Reset`），中间格用普通 `View::print` 写 1 格 `■`（U+25A0）；normal/hovered/dragging 只改中间前景并可在 active 加粗，三格底色在所有状态下保持一致；`grip` 宽 `< 3`、高 0 或起点在 view 外返回 `false`。
  - 高对比前景由 `ResizeGripState::fg_on(backing)` 按底条亮度选择：浅色底使用深墨 `#1B2233` / 深青 `#155E75` / 深琥珀 `#92400E`；深色底使用 `#CBD5E1` / `#56CCF2` / `#FFD166`。
  - 公开常量 `RESIZE_GRIP_GLYPH = '■'`（U+25A0）、`RESIZE_GRIP_WIDTH = 3`；`ResizeGripState::{Normal, Hovered, Dragging}`；`SplitState::render_divider` 内部调用同一 `render_resize_grip`，保证默认与宿主自管 grip 一致。
  - roxy-can DockLayout 槽位/列头调用示例：
    ```rust
    use canvat::{Rect, ResizeGripState, render_resize_grip};
    let _ = render_resize_grip(&mut view, Rect::new(x, y, 3, 1), ResizeGripState::Hovered);
    ```
- 测试：重写 `split::tests::render_resize_grip_public_helper_matches_default_look_and_bounds` 与 `overlay_resize_grip_renders_three_cell_strip_and_state_foregrounds`（3×1 底条、左/右空格、中间 `■`、浅/深底色派生与高对比 `fg_on`、normal/hover/drag 仅中间前景/加粗变化且底色一致、相邻格与边界线保持）；更新全部几何/命中/拖拽/重置/优先级/菜单/指针测试为 3×1 坐标（水平 `right-3`、垂直 `right-3`、窄面板 `<3` 返回 `None`、三格命中）；既有其他测试保留通过。
- 文档：更新 `src/split.rs` / `src/lib.rs` rustdoc、`examples/showcase.rs`、README/README.en、CHANGELOG 与本节。

## 2027-01-02：撤销全局 U+25A0 宽字符；grip 改为 2×1 `◼` + 公共 `render_resize_grip`（基于 86e9e43；已被上节 3×1 方案替代）

- 需求：撤销对全局字形宽度表的修改；`■`（U+25A0）与 `◼`（U+25FC）恢复默认 1 格宽（`char_width == 1`、`text_width == 1`、普通 `View::print` 占 1 格、按普通字体字形渲染）；只有右上角 grip 位置把 `◼` 按 2 格宽渲染成方块；同时提供公开可复用 helper，让 roxy-can 自管 DockLayout 槽位/列头 grip 直接调用 canvat 默认实现。
- 全局恢复：
  - 从 `buffer::is_wide` 移除 `0x25A0`：`char_width('■') == 1`、`text_width("■") == 1`、`char_width('◼') == 1`、`text_width("◼") == 1`；普通 `View::print("◼")` / `View::print("■")` 各占 1 格（lead 格普通字符，不写 `'\0'` 续格）。
  - 从 `window.rs` 移除 `■` 的 2 格几何特判，恢复普通字体/DirectWrite fallback 渲染。
  - `Buffer` 内部新增 `GRIP_SQUARE = '◼'` 强制宽字符对支持（仅由 grip helper 写入的 lead `'◼'` + 续格 `'\0'` 触发；普通相邻 `◼` 不触发）：`write_forced_pair` / `View::put_forced_wide_glyph` 以 overlay 语义保留各格底色，覆盖/清理/裁剪/`resize` 截断时保持宽字符对清理一致。
- `SplitState::resize_grip` 与公开 helper：
  - 几何保持 2×1 顶部右上角两格（水平 split `(first.right()-2, first.y)`，垂直 split `(second.right()-2, second.y)`；锚定面板宽 `< 2` / collapsed / 空返回 `None`；`hit_grip`/`hit_divider`/`hit_divider_mouse` 命中两格）。
  - 公开 API（`split` 模块并可 `canvat::` 直接使用）：
    - `RESIZE_GRIP_GLYPH: char = '◼'`（U+25FC）、`RESIZE_GRIP_WIDTH: u16 = 2`
    - `ResizeGripState { Normal, Hovered, Dragging }`，`fg()`（normal `#CBD5E1`、hovered `#56CCF2`、dragging `#FFD166`）与 `style()`（仅前景 + active `BOLD`，背景 `Color::Reset` 透明）
    - `render_resize_grip(view, grip, state) -> bool`：在 `grip` 左上 2×1 写入强制宽字符对（lead `'◼'` + 续格 `'\0'`），原生/离屏绘制为跨 2 格几何方块（`min(2*cell_w, cell_h)` 居中），背景透明保留底层页眉背景；`grip` 宽 `< 2`、高 0 或超出 view 裁剪时返回 `false` 不绘制。
  - `SplitState::render_divider` 内部直接调用 `render_resize_grip`，默认外观与宿主调用 helper 完全一致，不再保留 `■`/`█` 或固定深色底板。
  - roxy-can DockLayout 槽位/列头 grip 调用示例：
    ```rust
    use canvat::{Rect, ResizeGripState, render_resize_grip};
    // normal/hovered/dragging 由宿主交互状态映射
    let _ = render_resize_grip(&mut view, Rect::new(x, y, 2, 1), ResizeGripState::Hovered);
    ```
- 测试：`buffer::tests::black_squares_stay_single_width_and_forced_grip_pair_cleans_up`（`■`/`◼` 1 格宽与普通 print 占 1 格、helper 写 `'◼'`+`'\0'` 并保留背景、覆盖任一半格清理另一半）；`window::tests::offscreen_forced_resize_grip_pair_spans_two_cells_without_bleeding`（帮助函数渲染的两格方块均有像素、左右邻格无渗漏，普通 `◼`/`■` 不写续格）；`split::tests::render_resize_grip_public_helper_matches_default_look_and_bounds`（公开 helper 状态 fg/bold、透明背景、尺寸边界）以及既有 2×1 Split 几何/命中/菜单/渲染测试全部更新并通过。
- 文档：更新 `src/buffer.rs`、`src/window.rs`、`src/split.rs` rustdoc、`src/lib.rs`、`examples/showcase.rs`、README/README.en、CHANGELOG 与本节。

## 2027-01-02：SplitState::resize_grip 默认样式同步为 2×1 `■` 透明底把手（基于 2747161；已被上节替代为 `◼` + 公共 helper）

- 需求：roxy-can 槽位/栏右上角把手默认样式与 canvat `SplitState::resize_grip` 同步：1×1 `█` 改为占用 2×1 字符格的 `■`（U+25A0，已是 2 格宽字符）；`grip_rect` / 命中区改为顶部右上角两格；正常/悬停/拖动状态只改变 `■` 前景（以及 active 加粗），去掉固定深色背景填充，保留底层页眉背景。
- 实现：
  - 几何：`GRIP_GLYPH = '■'`、`GRIP_WIDTH = 2`。`grip_rect(&layout)` 返回 `Rect::new(x, y, 2, 1)`：水平 split 为第一面板右上角两格 `(layout.first.right() - 2, layout.first.y)`，垂直 split 为第二面板右上角两格 `(layout.second.right() - 2, layout.second.y)`；面板为空、collapsed 或锚定面板宽 `< 2` 时返回 `None`。`hit_grip` / `hit_divider` / `hit_divider_mouse` 命中整个 2×1 两格（含小数坐标），`handle_mouse_low_priority` / 拖拽 / 双击重置 / 右键菜单锚点与焦点均随新矩形更新。
  - 外观：移除固定的 `GRIP_BG`（`#0F172A`）背景填充；`GripVisual::style()` 只设置 `fg`，normal 不加粗、hovered/dragging 加粗（normal `#CBD5E1`、hovered `#56CCF2`、dragging `#FFD166`）。`draw_grip_icon` 使用 `View::print` 在把手左上格写单个宽字符 `'■'`（续格 `'\0'` 自动写入），overlay 语义使 `Color::Reset` 背景继承底层页眉/单元格背景（两格不再填固定深色块）；不创建矢量层，原生窗口与离屏渲染同一字符。
  - `GRIP_GLYPH` 在原生 Direct2D 渲染路径通过已有的 U+25A0 几何方块绘制为跨 2 格方块；`SplitState` 的普通 1 格分隔条、菜单与光标逻辑保持不变。
  - `examples/showcase.rs` 文案更新为 `2×1 ■`、透明底色保留页眉；`src/lib.rs`、split rustdoc 与 README/README.en 同步更新。
- 测试：更新 `overlay_resize_grip_is_always_top_right_and_collapsed_or_empty_is_none`（2×1 预期矩形、两格命中、窄面板 `<2` 返回 `None`）、`overlay_resize_grip_hit_is_whole_span_and_line_is_display_only`（两格均命中、左/右/上下邻格不命中）、`overlay_resize_grip_hover_drag_reset_and_capture`、`overlay_resize_grip_priority_ignores_claimed_content_and_keeps_capture` 与 grip 菜单/指针测试中的几何；重写渲染测试为 `overlay_resize_grip_renders_fullwidth_square_and_state_foregrounds`，断言 `char_width('■') == 2`、lead `'■'` + 续格 `'\0'`、normal/hover/drag 仅前景色与加粗变化、两格背景保持底层白色/页眉色（不再是 `#0F172A`）、水平/垂直分割及相邻格与边界线不被覆盖；原有全部 Split 测试保留通过。

## 2027-01-02：`■`（U+25A0）作为 2 格宽全角方块字符（基于 df60b52；已撤销，见上方最新条目）

- 需求：roxy-can 标准工作区槽位/列头右上角 grip 方块从 1 格宽 `█` 改为占用 2 个字符格宽的 `■`（U+25A0，全角方块效果），需要 canvat 在测量、字符格存储、覆盖清理以及离屏/原生 Direct2D+DirectWrite 渲染中统一按 2 格宽处理。
- 实现（采用最直接的宽度规则方案，未新增额外宽字符 API）：
  - `buffer::is_wide` 将 `0x25A0`（`■`）纳入宽字符规则：`char_width('■') == 2`、`text_width("■") == 2`、`text_width("a■b") == 4`。所有依赖 `char_width`/`text_width` 的路径（`View::print` / `print_spans` / `print_clipped` / `print_aligned`、换行、表格自动列宽、`TableColumnSpan::render_text*` 裁剪、输入/编辑器光标与宽字符列映射）自动按 2 格处理。
  - `Buffer` 存储：`View::print` 在 lead 格写入 `'■'`、紧邻下一格写延续标记 `'\0'`，两格使用同一 `Style`；右边界放不下时整字丢弃不写半格；覆盖/填充任一半格会清理另一半并保留原样式（复用既有宽字符清理逻辑）。
  - 原生/离屏渲染：`window.rs` 的 `draw_glyphs` 对 `■` 做几何方块特判（与 `█`/`▀`/`▄`/`▌`/`▐` 同层）：按 `char_width('■') * cell_w` 计算 2 格宽，取 `min(2*cell_w, cell_h)` 作为边长并在两格内水平/竖直居中填充，不依赖字体 fallback 的自然字形宽度/负 bearing；离屏 `render_buffer` 与原生窗口共用 `Gfx::draw_full` 同一路径，保证两格都覆盖、不会渗到左侧/右侧相邻格。
  - `SplitState::resize_grip` 当时仍保持 1×1 格 `█` 把手；随后已同步为 2×1 格 `■` 透明底把手（见上一节 2027-01-02 同步条目）。
- roxy-can 用法：在 2 格宽 grip 区域左上格执行 `view.print(x, y, "■", style)` 即可占用 `x..x+2` 两格（续格 `'\0'`）；需要测量时用 `text_width("■") == 2` / `char_width('■') == 2`；清屏/覆盖沿用现有 `fill_char`/`print` 的宽字符清理行为。若在表格单元格中绘制 `■`，`TableState::render_cell_text*` 会按 2 格宽正确裁剪（跨裁剪边界的 `■` 整字跳过，不画半字）。
- 测试：`buffer::tests::u25a0_black_square_is_a_two_cell_wide_character`（宽度测量、`A■B` 占 1+2+1 格与续格 `'\0'` 同风格、覆盖续格清理 lead 并保留样式、右边界放不下丢弃、`print_aligned` 居中以 2 格计算）；`window::tests::offscreen_u25a0_square_spans_two_cells_without_bleeding`（离屏 `render_buffer` 渲染 `■` 后两格均有像素、第 3/4 格与左侧邻格无渗漏）；既有 `ascii_fast_paths_match_general_behavior` 增加 `char_width('■') == 2` / `text_width` 断言，其余全部测试保留通过。
- 文档：更新 `buffer::char_width` / `View::print` rustdoc、`src/lib.rs`、README/README.en 与 CHANGELOG。

## 2026-12-29：TableState 横向滚动裁剪几何与单元格/表头文本渲染修复（基于 0211ac5）

- 问题（roxy-arxml 实际反馈）：
  1. 列宽超过水平视口（例如自动适配后的长描述列）时，`h_scroll` / 滚动条可继续滚动，但文字停在视口左缘不随列左移：`cell_rect` / `header_cell_rect` / `column_rect` 只提供裁剪后的 `x/w`，宿主按裁剪 `rect` 重新对齐/截断文本，`render_header` 的 `print_aligned` 也有同样问题。
  2. 横向滚动时右列/表头看似叠到左列上：按裁剪宽度做 Center/Right 对齐会让列内容贴着视口边跳动；部分裁剪列若按完整坐标绘制又会侵入固定列；复用 buffer 或未清字符时旧列可能残留。
- `canvat` 新增/修复：
  - 新增公开 `TableColumnSpan { visible: Rect, full_x: i32, full_width: u16, clip_left: u16, clip_right: u16 }` 与 `full_right() -> i32`；`full_x` 为未裁剪列起点（可负/可位于固定列下方），`clip_left + visible.w + clip_right == full_width`。
  - 新增 `TableState::column_span(&layout, col)`（body 列）、`header_cell_span(&layout, col)`（表头格）、`cell_span(&layout, row, col)`（数据单元格；行/列不可见返回 `None`）。原 `column_rect` / `header_cell_rect` / `cell_rect` 仍返回裁剪后的 `visible`。
  - 新增文本绘制 helper：
    - `TableColumnSpan::render_text(view, text, align, style) -> Rect`
    - `TableColumnSpan::render_text_ellipsis(view, text, align, style, ellipsis) -> Rect`
    - `TableState::render_cell_text(view, &layout, row, col, text, style) -> Option<Rect>`（使用该列 `align`）
    - `TableState::render_cell_text_ellipsis(view, &layout, row, col, text, style, ellipsis) -> Option<Rect>`
    行为：先清除 `visible` 首行字符为空格并保留已有单元格样式（背景/选区不丢），按 `full_width` 做 Left/Center/Right 对齐，再按 `clip_left`/`clip_right` 裁剪到 `visible`；宽字符跨越裁剪边界整字跳过（不画半字），不会覆盖固定列；`render_text_ellipsis` 在文本超过完整列宽时将省略号放在完整列右边界并随列一起裁剪。
  - `TableState::render_header` 改用 `header_cell_span` + 完整列宽对齐 + 左右裁剪绘制标题（含 ` ↑` / ` ↓`），不再把标题重新对齐到裁剪后的 header 矩形。
  - `TableState::render_rows` 在应用行底色前用内部 `View::clear_glyphs` 将可见 body + `hbar` 区域字符清为空格（保留原样式），再按行样式着色（`Style::DEFAULT` 行仍保留底层背景）；因此即使复用同一 `Buffer` 逐帧重绘，横向滚动后也不会残留上一帧列文字。`render_cell_text` 也会清除其绘制的可见单元格行。
  - 示例 `examples/showcase.rs` 已改用 `render_cell_text_ellipsis(..., "…")`。
- **roxy-arxml 推荐调用方式**：
  ```rust
  // 每帧 / 表数据变化后：
  let layout = table.layout(area);
  let mut view = buf.view();
  table.render_rows(&mut view, &layout, &table_style); // 清 body 字符并绘行底色
  for row in table.visible_rows() {
      for col in 0..table.column_count() {
          let text = &rows[row][col];
          let style = table.cell_style(row, col, text_style, &table_style);
          table.render_cell_text_ellipsis(&mut view, &layout, row, col, text, style, "…");
      }
  }
  table.render_header(&mut view, &layout, &table_style); // 自动按左右裁剪偏移绘制标题
  table.render_scrollbars(&mut view, &layout, &table_style);

  // 需要自定义绘制（富文本/图标等）时用几何：
  if let Some(span) = table.cell_span(&layout, row, col) {
      // span.visible 为裁剪后的可见矩形；span.full_x / full_width 为完整列几何；
      // span.clip_left 为左侧被裁剪（含固定列遮挡/视口左侧）的格数。
      // 或直接调用 span.render_text(view, text, align, style) / span.render_text_ellipsis(...).
  }
  ```
  `render_cell_text*` 返回 `Some(visible_rect)` 表示已绘制，`None` 表示行/列当前不可见；不要再把 `cell_rect`/`header_cell_rect` 的裁剪后 `x/w` 直接用于对齐或重新截断长文本。
- 测试：新增 `table_column_span_tracks_full_geometry_and_clips_wide_columns`（宽列超过视口，h_scroll 0/3/max 时 `full_x`/`clip_left`/`clip_right`/`visible` 与 `clip_left+visible.w+clip_right==full_width`）、`table_column_spans_tile_viewport_with_fixed_boundary_without_overlap`（固定列边界遮挡计入 `clip_left`，逐偏移可见 span 连续不重叠且 header/body 几何一致）、`table_render_cell_text_and_header_follow_wide_column_scroll`（宽列逐步滚动时 cell/header 文本按偏移正确左移/截断）、`table_render_text_aligns_to_full_column_not_clipped_rect`（Right/Center 在裁剪 rect 上不重新对齐）、`table_column_span_render_text_clips_ellipsis_and_wide_chars`（省略号、宽字符左右裁剪、复写清除旧字符）、`table_horizontal_scroll_fixed_boundary_and_rerender_leave_no_remnants`（固定列与滚动列交界不覆盖，同一 buffer 不清屏跨滚动帧重绘无旧列残留）；原有全部表格测试保留通过。
- 文档：更新 `src/table.rs` 模块 rustdoc 与 `TableColumnSpan` 可运行 doctest、`src/lib.rs`、README/README.en、CHANGELOG 与本节。

## 2026-12-29：TableState 列宽自动适配与表头分隔线双击自动适配（基于 v0.14.0）

- 需求：roxy-arxml 的表格在 `reload_table` 后按各列实际内容宽度自动调整列宽；原生表格上双击表头列分隔线自动适配分隔线左侧列，同时不得干扰原有拖拽调宽、排序、选择与滚动/固定列/虚拟化/竖线行为。
- 新增 `TableState` API：
  - 宿主测量内容宽度并存储：`set_column_content_width(col, width)`、`set_column_content_widths(iter)`（按列顺序匹配，多余忽略、缺少的保持未设置）、`clear_column_content_width(col)`、`clear_column_content_widths()`、`column_content_width(col) -> Option<u16>`。内容宽度由宿主提供，通常取该列可见行文本最大 `canvat::text_width` 并按单元格自绘 padding 加宽；未设置时按表头标题适配。
  - 自动适配：`auto_fit_column_width(col) -> Option<u16>`（只计算不修改）、`auto_fit_column(col) -> bool`、`auto_fit_columns() -> bool`（任一列宽实际变化返回 `true`）。目标宽度 = max(存储的内容宽度, 表头标题显示宽度 + 当前排序指示符 ` ↑`/` ↓` 的 2 格) 夹取到该列 `min_width..=max_width`（范围倒置时以 `min_width` 为准）；通过 `set_column_width` 应用，自动夹取横向滚动偏移；`set_columns` 会清空已存储的内容宽度。
- 表头分隔线双击：`handle_mouse` 在 `TableHit::HeaderResize { col }` 且 `MouseKind::Down(MouseButton::Left)`、`clicks >= 2` 时按同一规则自动适配分隔线左侧列 `col`（不启动/残留拖拽），仅列宽实际变化时返回 `TableEvent::ColumnResized { col, width }`；不会触发排序（`SortChanged`/`SortCleared`）、`HeaderClick` 或单元格选择/激活。单击/拖动仍保持原有拖拽调宽与 ±0.5 格命中，`ColumnResized` 事件语义兼容拖拽与双击自动适配。
- **roxy-arxml 调用示例**：
  ```rust
  // reload_table：构建 columns 与 rows 后
  let mut table = canvat::TableState::new(columns);
  table.set_row_count(rows.len());
  let widths = (0..table.column_count()).map(|col| {
      rows.iter()
          .map(|row| canvat::text_width(&row[col]))
          .max()
          .unwrap_or(0)
  });
  table.set_column_content_widths(widths);
  table.auto_fit_columns();
  // 后续行内容变化：重新测量并 set_column_content_widths(...) 后再 auto_fit_columns()
  ```
  双击表头分隔线时 `TableState::handle_mouse` 直接使用最近存储的内容宽度自动适配左侧列；宿主照常处理返回的 `TableEvent::ColumnResized` 重绘即可。
- 测试：新增 `table_auto_fit_columns_respects_content_header_and_constraints`（仅表头适配、内容/表头取大、min/max 夹取、倒置范围 min 优先、单列 vs 全部、幂等、内容宽度变化后重复适配、清除单列/全部、越界索引）、`table_auto_fit_accounts_for_sort_arrow_and_resets_with_columns`（升/降序箭头 2 格、清除排序、`set_columns` 重置内容宽度）、`table_auto_fit_column_clamps_horizontal_scroll`（缩小列宽后 `hbar` 消失、横向偏移归零）与 `table_double_click_header_resize_auto_fits_left_column_without_side_effects`（完整双击序列、只适配左侧列、重复双击幂等无拖拽、末列右边界、排序/选择保持不变、单击仍启动拖拽调宽）；原有表格全部测试保留通过。
- 文档：更新 `src/table.rs` 模块 rustdoc（含可运行示例）、README/README.en、`examples/showcase.rs`（按样例行测量内容宽度并自动适配，表头提示双击分隔线适配）。

## 2026-12-27：MenuState 多级/级联子菜单（破坏性结果路径，基于 v0.13.0）

- `MenuItem` 新增递归 `Submenu { label, items: Vec<MenuItem>, disabled }` 与构造 `MenuItem::submenu(label, items)`；任意层级嵌套，支持 `MenuItem::disabled()`（禁用子菜单不可展开）、`is_submenu` / `is_submenu_enabled` / `submenu_items` / `is_selectable`；section/separator/hint/danger action 保持原行为，`selectable_count` 计入启用的 action 与 submenu。
- `MenuState` 支持多级级联：
  - `layout(anchor, bounds, max_width, max_rows, placement, gap)` 为所有已展开层级计算几何：子菜单相对父项右侧弹出并与父项行对齐，右侧空间不足自动翻到左侧，上下/左右均夹取在 bounds 内；每层独立 `ScrollState`（同 `max_rows` 限制，超出可滚轮/键盘滚动）。每帧先 `layout` 再 `render` / `handle_mouse`。
  - `render(view, root_rect, &PopupStyle)` 绘制根层与全部已展开子菜单：子菜单项右侧显示 `▸` 箭头；父项在子菜单打开时保持层级高亮；子菜单使用同一 `PopupStyle`/边框/整行高亮。
  - 鼠标 `handle_mouse` 命中通过新 `MenuState::contains_point` 覆盖所有已展开层级；悬停/按下/拖动可用的子菜单项展开子菜单且不激活/关闭父项；指针从父项移入子菜单不会误关闭；移到兄弟项切换或关闭旧子树；仅叶子 action 在 `Up(Left)` 时激活并关闭整条菜单链，禁用项/分隔线/section 不响应；菜单链外部点击/释放关闭；滚轮滚动当前悬停层级。
  - 键盘只作用于当前活动层级：`Up/Down/Home/End/PageUp/PageDown` 与 typeahead 跳过不可用项；`Right`/`Enter`/`Space` 在可用子菜单项上展开并进入子菜单；`Left` 从子菜单返回父层级；`Esc` 逐层关闭（子菜单先关，最后根菜单才返回 `MenuOutcome::Close` 关闭）。根层 `highlighted()` / `scroll_offset()` 保持原语义。
  - 新增检查 API：`MenuState::{active_level, active_highlighted, active_scroll_offset, highlighted_at, scroll_offset_at, level_rect, open_submenu_path, active_path, contains_point, item_at_path}`。
- **破坏性结果 API（alpha）**：新增 `MenuPath`（完整根→叶索引路径：`MenuPath::new([root, child, ...])` / `MenuPath::root(i)` / `root_index()` / `leaf_index()` / `indices()` / `into_indices()`），`MenuOutcome::Activate(MenuPath)`、`DropdownOutcome::Activate(MenuPath)`、`SplitEvent::GripMenuAction(MenuPath)` 以及 `SplitState::handle_grip_menu_key(...) -> Option<MenuPath>`。单级菜单调用方可用 `path.root_index().unwrap()`；showcase 示例已更新。
- **roxy-can 调用示例**：
  ```rust
  let mut menu = canvat::MenuState::new(vec![
      canvat::MenuItem::action("Open"),
      canvat::MenuItem::submenu("Export", vec![
          canvat::MenuItem::action("CSV"),
          canvat::MenuItem::submenu("Image", vec![
              canvat::MenuItem::action("PNG"),
              canvat::MenuItem::action("JPEG"),
          ]),
      ]),
      canvat::MenuItem::submenu("Disabled", vec![canvat::MenuItem::action("Never")]).disabled(),
  ]);
  menu.open();
  let root_rect = menu.layout(anchor, bounds, 28, 8, canvat::PopupPlacement::Below, 0);
  // events: menu.handle_key(Key::Right / Key::Down / Key::Left / Key::Esc ...)
  //         menu.handle_mouse(root_rect, mouse_event)
  match menu.handle_key(key) {
      canvat::MenuOutcome::Activate(path) => {
          assert!(path.indices().len() >= 2); // e.g. Export → Image → PNG = [1, 1, 0]
          let item = menu.item_at_path(&path).unwrap();
          let leaf = item.label().unwrap_or("?");
      }
      canvat::MenuOutcome::Close => { /* root closed */ }
      canvat::MenuOutcome::Changed | canvat::MenuOutcome::Ignored => {}
  }
  menu.render(view, root_rect, &popup_style);
  ```
  `DropdownButton` 返回 `DropdownOutcome::Activate(MenuPath)`；`SplitState` grip 菜单返回 `SplitEvent::GripMenuAction(MenuPath)` / `handle_grip_menu_key -> Option<MenuPath>`。
- 测试：覆盖 4 层 layout（箭头/父项保持高亮/同 PopupStyle 边框）、右边缘自动翻左与上下/窄 bounds 夹取、Right/Enter/Space/Left/Esc 逐层路径与 typeahead/Home/End/Page 仅作用活动层级、悬停/按下/拖动展开子菜单、父→子不误关、兄弟切换/关闭旧子树、叶子激活完整路径、菜单外释放关闭、禁用子菜单/禁用 action 不响应、每层独立滚轮滚动且重复 layout 不回落、DropdownButton 与 SplitState grip 菜单级联路径与子菜单命中；既有全部单级菜单/DropdownButton/Split 测试保留通过。

## 2026-12-26：TableState 横向滚动条按需预留（基于 v0.13.0）

- 问题：`TableState::layout` 在 `reserve_scrollbars=true` 且高度足够时总预留 1 行 `hbar`，即使所有列装得下也在表格底部留下空白行。
- 修复：仅当可滚列实际发生横向溢出（按现有 `fixed_columns` / 可滚列 / `body_w` 语义计算，等价于 `h_scroll_max() > 0`）且高度/宽度满足原有守卫时才预留并绘制 `hbar`；列宽总和装得下时 `hbar` 为空，`body` 与 `vbar` 使用恢复出来的那一行。纵向滚动条 `vbar` 的预留逻辑保持不变；`reserve_scrollbars(false)` 仍不预留横向/纵向车道。
- 溢出判定在 `layout` 内直接由当前 `area`、列宽、`fixed_columns` 与 `body_w` 计算，不读取/依赖上一次 `last_layout`，列宽拖拽或面板尺寸变化在下一次 `layout` 立即生效，不会抖动或滞后一帧；`h_scroll_max()` / 拖拽 / 渲染仍使用同一套语义。
- 测试：新增 `horizontal_scrollbar_reserved_only_on_horizontal_overflow`，覆盖：装得下时 `hbar` 为空、`body`/`vbar` 各恢复 1 行、`render_scrollbars` 只产生 1 个纵向矢量层；固定列+可滚列精确贴边无 `hbar`、仅少 1 格即出现 `hbar` 并压缩 `body`/`vbar`；固定列占满 `body_w` 时无可滚视口不预留；`reserve_scrollbars(false)` 两者皆空且仍可横向滚动；高度不足守卫；列宽改动后下一次 layout 立即在溢出/装得下间切换且多次调用稳定。原有表格测试全部保留通过。

## 2026-12-26：CompletionPopupState 滚轮改为滚动候选列表（基于 v0.13.0）

- 问题：补全弹层中键滚轮原本移动选中项（每次 3 行），用户期望滚轮滚动候选列表而不是移动选择。
- 修复：`CompletionPopupState::handle_mouse` 的 `ScrollUp` / `ScrollDown`（鼠标位于弹层内）现在把可见候选窗口按 `WHEEL_STEP = 3` 行滚动，偏移夹取到 `0..=items.len() - visible_rows`，`selected()` 选中索引保持不变。
- 为避免 `layout()`/`render()` 自动把选中项拉回视口而抵消滚轮滚动，新增内部 `scroll_detached` 标志：滚轮后窗口按 `scroll_offset` 独立显示（选中项可暂时在窗口外）；键盘 Up/Down/PageUp/PageDown、hover/点击/`select()`/`set_items`/`set_max_rows`/`open` 等选择或容量变化会清除该标志并恢复"保持选中项可见"。弹层外滚轮仍返回 `Ignored`，弹层内滚轮仍返回 `Changed`（边界夹取时也消费事件）。
- 测试：断言滚轮后 `selected()` 不变、`scroll_offset()` 3/6/7 夹取与回滚 4/1/0、`layout.first_visible` 与渲染首行 `item07` 随滚动窗口变化、滚动后 hover 选中当前可见项、键盘导航重新拉回选中项、短列表（项数 ≤ 可见行）夹取到 0；更新 README/CHANGELOG/ROXY 与 rustdoc。

## 2026-12-26：TextInputState 焦点状态与失焦静态灰色光标（基于 v0.12.0）

- 问题：roxy-can 的 Graphic/Panel 双 filter 输入框都画相同闪烁光标，无法分辨当前活动输入。
- `TextInputState` 新增一等焦点状态：`set_focused(bool)`、`is_focused()` 与 consuming builder `.focused(bool)`（`TextInputState::new()` 默认聚焦；`TextFieldState::new()` 内部初始化为失焦）。`TextFieldState::{set_focused, is_focused}` 与内部 `TextInputState` 完全同步（不再维护重复 `focused` 字段），`NumericFieldState` 同样委托。
- 聚焦输入：行为保持不变，使用 `TextInputOptions::cursor_style`，按 `blink_half_period` 闪烁。
- 失焦输入（`show_cursor == true`）：自动绘制安静的灰色静态光标，不闪烁且跨 tick 始终可见：
  - 自动推导：灰色墨色优先取 `placeholder_style.fg`（显式色），否则取 `text_style.fg`（Bar/Underline 加 `DIM` 压暗），都未设时回退中性灰 `rgb(128, 128, 128)`；输入底色取 `background.bg` 或 `text_style.bg`，否则继承下层。
  - `CursorShape::Block` 使用柔和灰色填充块（背景色 fg + 灰色 bg）；`Bar` / `Underline` 使用灰色墨色（灰色取自 `text_style.fg` 时按渲染器 `DIM` 同款 55% 压暗，取自显式 `placeholder_style.fg` 时直接使用）。
  - 可选覆盖：`TextInputOptions::unfocused_cursor_style(style)` 可直接指定失焦光标样式；显式 `TextInputOptions::show_cursor(false)` 仍完全隐藏光标。
  - 焦点切换：失焦 → 聚焦时设置内部 `blink_reset_pending`，下次 `render` 以当前 `ticks` 重置 `last_activity_tick`（立即显示聚焦光标后再正常闪烁），`touch(ticks)` 也会清除该标记；失焦期间 `cursor_visible(ticks, half_period)` 恒为 `true`。
- `TextFieldState`：启用的失焦字段现在显示自动灰色静态光标（不再隐藏）；聚焦字段使用 `FieldStyle::cursor` 闪烁；禁用字段清除焦点并隐藏光标。
- **roxy-can 双 filter 输入框应调用**：
  ```rust
  // 初始化（默认聚焦，也可显式失焦）：
  let mut graphic_filter = TextInputState::new().focused(false);
  let mut panel_filter = TextInputState::new().focused(false);

  // 每帧/焦点变化时标记活动输入（只需切换 focus，无需自选灰色）：
  graphic_filter.set_focused(active == FilterPane::Graphic);
  panel_filter.set_focused(active == FilterPane::Panel);

  // 渲染：始终传同一个正常 cursor_style；失焦者自动灰显且不闪烁：
  let opts = TextInputOptions::default()
      .styles(text_style, selection_style, placeholder_style, cursor_style)
      .background(input_bg);
  graphic_filter.render(view, graphic_rect, ticks, &opts);
  panel_filter.render(view, panel_rect, ticks, &opts);

  // 可选：自定义失焦光标样式 / 完全隐藏光标
  // let opts = opts.unfocused_cursor_style(Style::new().fg(bg).bg(muted));
  // let opts = opts.show_cursor(false);
  ```
- 测试：离屏 `Buffer` 断言失焦光标与聚焦 `cursor_style` 不同、跨多个 blink tick 保持可见且样式一致、显式 `show_cursor(false)` 隐藏、`unfocused_cursor_style` 覆盖、`Bar` 形状灰墨；聚焦输入仍用配置样式并随 tick 闪烁；失焦→聚焦重置闪烁相位不继承旧隐藏半周期；`TextFieldState` 启用失焦显示静态灰光标、聚焦闪烁、禁用隐藏；默认无显式色时回退中性灰且与聚焦 reversed 光标不同。现有 224 个单元/渲染测试与 release 构建全部通过。

## 2026-12-26：主题滚动条样式修复（基于 v0.12.0）

- `ScrollbarStyle` 新增 `pub border: Option<Fill>`（默认 `None`）与 `bordered(track, thumb, border)` / `with_border(border)` / `without_border()`。`draw_vertical` / `draw_horizontal` 现在：
  - 先将滚动条车道字符格清为 `track.color`（主题页面背景），避免旧内容/边框漏出；
  - 在同一 `View::vector` 层内绘制轨道填满车道、滑块按 fractional-cell `start`/`size` 等宽长方形（几何与 `BarStyle::draw_thumb` 一致，拖拽/命中范围完全不变）；
  - 如 `border = Some(Fill)`，用 1 设备像素描边外层车道矩形（颜色/透明度来自 border Fill），仅视觉、不缩小命中区域。
- 主题 API：`ThemePalette::scrollbar_style() -> ScrollbarStyle` 与 `Theme::scrollbar_style() -> ScrollbarStyle`（const）：
  - `track = Fill::new(p.background)`（不透明页面背景，不再用 table_row/panel）；
  - `thumb = Fill::new(p.scrollbar_thumb).alpha(0.40)`，新增公开 palette token `scrollbar_thumb` = 原 `scrollbar_track_style.fg`（Orange `#5E5D59` muted、Roxy `#4E586C` muted、Dark `#64738C` dim）。旧 `BarStyle` 轨道以 `alpha=0.65` 半透明绘制，直接改成不透明会明显更暗；先按 0.65 还原、再降到 0.50 后用户仍希望更淡，最终定为 40% 让滚动条更轻更淡：Roxy 合成 `#B2B7C2`（对背景约 1.86:1，淡而可辨）、Orange 合成 `#BCBBB7`（约 1.82:1，克制）、Dark 合成 `#2B3342`（约 1.57:1，配合主题边框在 `#050910` 上仍可见）；
  - `border = Some(Fill::new(p.border))`（Orange/Roxy `#D1CFC5`/`#B9C3D6`，Dark `#6096CD`）。
- `TableStyle` / `TreeStyle` 的旧 `scrollbar_track_style` / `scrollbar_thumb_style` 替换为 `pub scrollbar_style: ScrollbarStyle`；`TableState::render_scrollbars` / `TreeState::render_scrollbar` 直接使用它。`ScrollState::draw_scrollbar`、`ListState::draw_scrollbar`、`ScrollAreaState::{draw_v_scrollbar, draw_h_scrollbar, render_scrollbars}` 以及 `TableState`/`TreeState` 向量滚动条统一接收 `&ScrollbarStyle`；`*_chars` 回退也改为 `&ScrollbarStyle` 并用 `char_track_style()` / `char_thumb_style()` 衍生 `│`/`─`/`█` 配色。
- 双轴滚动条（`ScrollAreaState::render_scrollbars` 与 `TableState::render_scrollbars`）在横+竖都显示时把两者共享的右下角格清为 `style.track.color`，消除角落残余内容；其他命中/拖拽/亚字符滑块精度不变。
- **roxy-can 自定义滚动条应调用**：
  ```rust
  let theme = canvat::Theme::roxy(); // 或 Theme::orange() / Theme::dark()
  let scrollbar = theme.scrollbar_style(); // 或 ThemePalette::roxy().scrollbar_style()
  scroll.draw_scrollbar(view, scrollbar_rect, &scrollbar);
  // 或直接使用 ScrollbarStyle：
  scrollbar.draw_vertical(view, rect, start, size); // 横向用 draw_horizontal(...)
  ```
- 测试：验证 `track == Fill::new(p.background)`（alpha 1.0）、`thumb == Fill::new(旧 track fg).alpha(0.40)`、三套主题精确期望 Fill 与合成色（Roxy `(178,183,194)`、Orange `(188,187,183)`、Dark `(43,51,66)` 且对背景保持可见对比度）、`border == Some(Fill::new(p.border))`；离屏 `Buffer` 实际渲染 Orange/Roxy/Dark 三套主题的 `ScrollState`、`ListState`、`ScrollAreaState`（双轴+corner）、`TableState`（双轴+corner）与 `TreeState`，逐层检查 Fill/Stroke（轨道/滑块/1px 边框颜色）、车道格清为 `p.background`、corner 清为 `p.background`、无残留；`scrollbar.rs` 验证边框 stroke 路径/宽度/颜色与旧 fractional thumb 几何一致；原有拖拽命中/亚字符定位测试全部保留通过。

## 2026-12-26：浅色主题更名 Orange 并新增 Roxy 低饱和冷蓝主题（基于 v0.12.0）

- **破坏性更名（alpha 无兼容别名）**：移除 `Theme::light()` / `ThemePalette::light()`，统一改名为 `Theme::orange()` / `ThemePalette::orange()`；编辑器便捷包装同步更名为 `CodeEditorStyle::orange()` / `SyntaxStyles::orange()`（原 `light()` 移除）；仓库内调用、示例、测试与文档全部更新。`Theme::default()` / `ThemePalette::default()` 仍为深色。
- **新增 Roxy 主题**：`Theme::roxy()` / `ThemePalette::roxy()` 以角色 Roxy（柔和紫蓝发、灰蓝眼、白衬衫、冷色领口、深色缎带）为灵感，保持低饱和、克制的冷蓝 periwinkle 色系，不做高饱和科技蓝：
  - 页面 `#F4F6FB` 雾蓝；状态栏/state_bg `#E9EDF6`；卡片/输入/弹窗/表格主行 `#FFFFFF`；panel_alt `#EDF0F7`；header/button/secondary `#DDE3F0`；表格交替行 `#F4F6FB`；选区 `#C9D2E5`；边框 `#B9C3D6`/`#D8DEEA`；表格网格 `#DCE1EC`。
  - 正文 `#1B2233`，强调文字 `#121826`；可读 muted `#4E586C`（由建议 `#5B657A` 略调深，保证在 `#C9D2E5` 选区及语义浅底上仍 ≥4.5:1）；`#8A93A6` 仅作装饰/非关键；`state_neutral=#8A93A6`。
  - 主按钮深海军蓝 `#1E2840` + 雾白 `#F4F6FB` 文字；hover `#4E5C93`、focus `#56649E` 均为克制 periwinkle 配雾白文字（AA）；禁用控件 `#EDF0F7` 底 + `#4E586C` 且不用 `DIM`，按钮/字段/弹窗禁用与 placeholder 全部保持 AA。
  - 小 accent：periwinkle `#5D6BA8`（hover `#4E5C93`/focus `#56649E`/tint `#DCE2F3`），不填充主按钮；语义色 warning `#9A6A45`/`#F1DED1`、error `#A84E55`/`#F2D9DC`、success `#557D6E`/`#D5E5DF`、info `#5878A8`/`#D8E1F2` 保持柔和语义区分。
  - 8 色 series：`#4C6FA8`/`#5C8874`/`#A07A45`/`#A8545B`/`#7A6CA8`/`#4F8996`/`#9A6289`/`#5A6477`，对 White 行均 ≥3:1 且 OKLab 最小间距 ≥0.05；state_series 使用柔和语义/冷色组合并保持互异与间距。
- **Roxy 派生样式**：`Theme::roxy()` 的 control/table/tree/dialog/tooltip/field/popup/backdrop/markdown 全部由 Roxy palette 派生；dialog 标题、Markdown H1/H2、链接与 bullet 使用可读 periwinkle accent，表格/树选中行用 `#121826` 文本与 `#C9D2E5` 底，字段 cursor 使用 deep navy/pale，焦点 label 使用 `#4E5C93`，错误字段保持 `#A84E55` on White。
- **编辑器派生**：`CodeEditorStyle::roxy()` / `SyntaxStyles::roxy()` 与 `from_theme(&Theme::roxy())` / `from_palette(&ThemePalette::roxy())` 自动派生：背景 `#F4F6FB`、gutter/popup/active line `#FFFFFF`、active gutter/debug line `#EDF0F7`、选区 `#C9D2E5`、搜索高亮 `#DCE2F3`、问题行 `#F2D9DC`、光标/当前匹配/选中弹层项 `#1E2840` 配 `#F4F6FB`、选中弹层 detail `#EDF0F7` on `#1E2840`（AA 12.85:1，与 label 层次不同）、断点 `#A84E55`；语法在 tint/选区上因 periwinkle accent 不足 AA 自动回退可读 Ink `#1B2233`。
- **测试**：新增 `roxy_palette_is_restrained_periwinkle_blue_theme` 等覆盖精确 token、OKLab accent chroma 低饱和限制、允许色集合、正文/muted/禁用/placeholder/按钮/tooltip/弹窗/字段/Markdown/编辑器语法 AA 对比度、实际渲染禁用按钮单元格、无 `DIM`、主按钮非 accent 填充、语义色区分、series/state series 允许色/感知间距/对 White 行 ≥3:1；Orange 主题原有测试继续全通过；`CodeEditorStyle::from_theme` 验证 dark/Orange/Roxy 三套主题与自定义 palette 传播。

## 2026-12-25：SelectState / MultiSelectState 弹层整行背景修复

- 修复 `SelectState::render_popup` 与 `MultiSelectState::render_popup` 只给文字/字形
  上色、整行剩余空格仍为弹层背景的问题：每个选项行现在先用行样式（selected / hover /
  normal）的 `bg` 填满弹层整行宽度（若行样式 `bg` 为 `Color::Reset` 则回退到
  `PopupStyle::background.bg`），再绘制 marker/复选框/文字。
- 弹层边框、搜索行、滚动窗口与键盘/鼠标交互逻辑保持不变；新增离屏 `Buffer` 回归测试，
  断言选中行/悬停行/普通行从弹层左边到右边（含末尾空白格与复选框格）背景全部一致。

## 2026-12-25：语言驱动的 Enter/newline 钩子（基于 v0.12.0）

- canvat `CodeLanguage` 新增可选 `newline_edit(&self, text: &str, caret: usize, tab_width: u16) -> Option<NewlineEdit>`（默认 `None`）；公开 `NewlineEdit { start, end, insert, caret }`（`start..end` 为待替换的字符索引范围，`insert` 为插入文本，`caret` 为相对 `start` 的光标字符偏移）及 `NewlineEdit::insert` / `NewlineEdit::replace` 构造。
- `CodeEditorState` 的 Enter 在单光标下优先调用当前语言钩子并应用返回的替换范围/文本/光标（可替换选区/任意范围）；钩子返回 `None` 或多光标时保持现有通用换行、自动缩进、选区替换逻辑不变。canvat 不内置任何 `{}`/`()`/`[]` 语言专属 Enter 展开规则，也不在编辑器里硬编码 rxcan 花括号行为；`on message BrakeInfo {|}` 按 Enter 展开由 roxy-can 的 `RxcanLanguage` 实现 `newline_edit` 返回 `NewlineEdit` 完成。
- 单元测试：测试语言实现钩子验证插入文本、光标相对定位与范围替换（含选区）；未提供钩子时验证默认 Enter（含选区/多光标）行为不变且括号间 Enter 不展开。

## 2026-12-25：补全弹层选中行 detail 可读性修复（基于 v0.12.0）

- 问题：`CompletionPopupState::render` 绘制选中行 detail 时仍套用未选中 `CompletionPopupStyle::detail`；浅色主题选中行为 Ink `#141413` 背景 + Ivory label，而 detail 仍用 `p.muted` `#5E5D59`，在近黑底上对比不足。
- 修复：`CompletionPopupStyle` 新增公开字段 `selected_detail: Style`（默认 `reversed().italic()`）；`render` 在选中行使用 `style.selected_detail`，未选中行继续使用 `style.detail`。`CodeEditorStyle` 新增 palette 派生的 `popup_selected_detail`（`fg=p.panel_alt`, `bg=p.primary`, italic），`editor_completion_popup_style` 将其传入 `selected_detail`：
  - 浅色：Parchment `#F0EEE6` on Ink `#141413`，对比度 15.87:1（label 为 Ivory `#FAF9F5` 17.5:1，形成层次）。
  - 深色：`#162234` on cyan `#60CAFF`，对比度 8.68:1（label 为 `#050910` 10.82:1）。
  - 未选中行：`popup_detail`（浅色 `#5E5D59` on White 6.59:1；深色 `#96A6BE` on `#101A2A` 7.06:1）仍可读。
- 回归测试：离屏 `Buffer` 实际渲染 `CodeEditorState` 补全弹层（Orange + Roxy + dark），断言选中行 detail 单元格 fg/bg 对比度 ≥4.5、fg 不等于 label fg、不等于旧错误 muted detail 颜色、不等于语义 error 颜色，且未选中行 detail 对比度 ≥4.5；同时更新 `CompletionPopupStyle` 构造测试、主题 palette 派生字段测试、README/CHANGELOG。

## 2026-12-25：可复用 `CompletionPopupState` 补全弹层（基于 v0.12.0）

- 新增公开模块 `canvat::completion`（root 同时 re-export）：
  `CompletionPopupState`、`CompletionPopupStyle`、`CompletionPopupLayout`、
  `CompletionOutcome`、`COMPLETION_MAX_ROWS = 8`、`COMPLETION_MIN_WIDTH = 10`；
  `completion::CompletionItem` 与 `canvat::CompletionItem` 相同。
- 候选与过滤仍归调用方：`CompletionPopupState::new()` 创建关闭态，
  `open(Vec<CompletionItem>)` / `set_items_open(...)` 打开并重置，
  `with_items(...)` 构造即打开，`set_items(...)` 在保持打开/选中/滚动的前提下更新
  过滤结果（空列表自动关闭），`close()` 关闭但保留候选/索引供 Host 读取。
  状态提供 `is_open()`、`items()`、`item(index)`、`selected()`、`selected_item()`、
  `scroll_offset()`、`select(index)`、`max_rows()` / `set_max_rows(u16)`（默认 8）。
- 键盘：`handle_key(KeyEvent) -> CompletionOutcome`，`Up/Down/PageUp/PageDown`
  移动并自动滚动保持选中项可见，`Enter/Tab` 返回 `Accept(index)` 并关闭，`Esc`
  返回 `Close` 并关闭，其他键/带 Ctrl/Alt 返回 `Ignored`。
- 鼠标：`handle_mouse(anchor, bounds, MouseEvent) -> CompletionOutcome`，弹层内
  hover/拖动选择返回 `Changed`、左键点击返回 `Accept(index)` 并关闭、滚轮上下滚动
  可见候选窗口 3 行（选中索引不变，详见 2026-12-26 修订）；弹层外返回 `Ignored`
  （宿主可据此外部点击关闭/透传）。
- 几何/绘制：`layout(anchor, bounds)` / `popup_rect(anchor, bounds) -> Option<Rect>` /
  `hit(anchor, bounds, x, y) -> Option<usize>`；`CompletionPopupLayout` 含
  `rect`/`first_visible`/`visible_rows`/`label_width` 及 `row_rect`/`item_index_at`。
  `render(view, anchor, bounds, &CompletionPopupStyle)` 填背景、绘制候选与 detail、
  整行选中高亮，并用 `View::outline` 在 cell 边界规则层绘制 `border`（不占候选格）；
  默认位于 anchor 下方，空间不足翻到上方并夹取在 bounds 内，宽度自适应并夹取到
  bounds。`CompletionPopupStyle { background, border, selected, selected_detail, detail }` 自带默认值；`selected_detail` 专门用于选中行 detail，默认 reversed+italic；`CodeEditorStyle::popup_selected_detail` 由 palette 派生（浅色 Parchment on Ink，深色 navy on cyan），未选中行 detail 继续用 `detail`。
- Signal Picker（`TextInputState` + 自定义过滤）接入示例：
  ```rust
  let anchor = input.last_rect().map(|r| Rect::new(r.x, r.y, 1, 1)).unwrap_or_default();
  // 或根据 input.cursor_row()/cursor_col() 计算光标格
  let bounds = Rect::new(0, 0, 80, 24);
  if popup.is_open() {
      match popup.handle_key(KeyEvent { key, ctrl, alt, shift }) {
          CompletionOutcome::Accept(index) => {
              let item = popup.item(index).unwrap();
              // 调用方按 item.insert / item.caret 或 index 替换输入文本
              let _ = (&item.insert, item.caret);
          }
          CompletionOutcome::Close => {}
          CompletionOutcome::Changed | CompletionOutcome::Ignored => {}
      }
  }
  let _ = popup.handle_mouse(anchor, bounds, mouse_event);
  // draw:
  let _layout = popup.render(view, anchor, bounds, &CompletionPopupStyle::default());
  let _rect = popup.popup_rect(anchor, bounds); // 也可提前计算用于命中/外部点击关闭
  ```
- `CodeEditorState` 内部补全弹层已重构为复用 `CompletionPopupState`
  （共享绘制/导航/鼠标命中/hover/wheel）；其公开 API、样式字段、快捷键与既有测试保持
  兼容。此次为纯新增原语，无破坏性变更。

## 2026-12-25：Theme::orange() 采用实测 Claude/Anthropic 配色（基于 v0.12.0，重做）

- 浅色配色以实际 Claude/Anthropic UI 实测颜色为准，替换此前错误的近似色（不再使用亮绿 `#3AA76D`、橙底主按钮或 `#B5A89C` 灰字）：
  - 核心中性色：Ink/Charcoal `#141413`（正文与主按钮底）、Ivory `#FAF9F5`（页面底/主按钮文字）、White `#FFFFFF`（抬升卡片/输入/弹窗/tooltip）、Cream `#F5F4ED`、Parchment `#F0EEE6`、Oat `#E8E6DC`、Sand `#DEDCD1`、边框 `#D1CFC5`/`#DEDCD1`、次要文字 `#5E5D59`、Graphite `#30302E`、subtle `#87867F`（仅装饰/非关键）、Mid Gray `#B0AEA5`。
  - 品牌/语义色：Clay `#D97757` 仅小面积 accent，hover `#C6613F` / focus `#C46849`；Sky `#6A9BCC` info；muted Olive `#788C5D` success（禁用亮绿 `#3AA76D`）；Error `#BF4D43`；switch blue `#2C84DB`；pastel `#EBC9B7`/`#BCD1CA`/`#CBCADB`/`#827DBD`/`#629987`。
- 关键交互规则：
  - 主按钮 `control.normal` = Ink `#141413` 底 + Ivory `#FAF9F5` 文字，绝不为 Clay 橙底；hover 使用小面积 Clay hover `#C6613F` + Ink 文字，focus 使用小面积 Clay focus `#C46849` + Ink 文字（均满足 WCAG AA）。
  - 次要/中性按钮使用 Oat `#E8E6DC`（`button`/`secondary`）；禁用控件 `disabled` 使用 Parchment `#F0EEE6` 底 + `#5E5D59` 文字且不使用 `DIM` 修饰，保证禁用按钮清晰可读（danger disabled 同样）。
  - `success` = muted Olive `#788C5D`，不再出现 neon green；`warning`=`#C6613F`、`error`=`#BF4D43`、`info`=`#6A9BCC` 保持语义且避免亮色大面积填充。
  - 可读性第一：正文、次要文字、按钮、禁用按钮、placeholder、表头、tooltip、弹窗、字段错误/帮助、Markdown、编辑器/语法在各自背景上均 ≥4.5:1（图形化断点 ≥3:1）；`dim=#87867F` 仅作装饰/非关键，不承担可读或禁用文本。
- 调色板映射：`background #FAF9F5`、`status_bar/table_alt #F5F4ED`、`panel/input/popup/table_row #FFFFFF`、`panel_alt/state_bg #F0EEE6`、`header/button/secondary #E8E6DC`、`selection_row/border_soft/chart_grid #DEDCD1`、`border #D1CFC5`、`text/strong/primary #141413`、`muted #5E5D59`、`dim #87867F`、`accent #D97757`、`accent_hover #C6613F`、`accent_focus #C46849`、`accent_bg #EBC9B7`、`warning #C6613F`/`warning_bg #EBC9B7`、`error #BF4D43`/`error_bg #EBC9B7`、`success #788C5D`/`success_bg #BCD1CA`、`info #6A9BCC`/`info_bg #CBCADB`、`state_neutral #B0AEA5`、`state_label` Ink bold。`ThemePalette` 新增 `accent_hover`/`accent_focus`；`Theme::dark()` 调色板保持不变，`Theme::default()` 仍为深色。
- 所有浅色派生样式（`control`、table、tree、dialog、tooltip、field、popup、markdown、Backdrop、滚动条、下拉/多选弹层）均按上述映射更新；Clay 不再作为链接/标题/选中文本等低对比文字色，改用 Ink/可读文字色并与下划线/粗体/高亮背景组合。
- `CodeEditorStyle::from_theme` / `from_palette` 与 `SyntaxStyles::from_theme` / `from_palette` 自动跟随新浅色 palette：Ivory 背景、White gutter/当前行/popup、Parchment active gutter/debug line、Sand 选区、pastel `#EBC9B7` 搜索匹配/问题行、Ink 光标/当前匹配/选中弹层项（配 Ivory 前景）、Ink 语法文字（Clay 在浅色下对比度不足自动回退到 Readable Ink，深色仍用 cyan accent）、Error `#BF4D43` 仅作语义断点标记；深色主题保持原深色 palette 并继续从 palette 派生编辑器样式。
- 测试更新：精确实测 Claude token 值校验、所有浅色 palette/editor/syntax 颜色属于实测 Claude 色集、正文/次要/禁用/placeholder/按钮/tooltip/弹窗/字段/Markdown/语法 AA 对比度、实际渲染的禁用按钮单元格颜色与无 `DIM` 校验、主按钮 Ink+Ivory 非 Clay 填充校验、muted Olive success 非亮绿校验、Claude 柔和面层的 surface separation、浅色 series/state series 允许色/感知间距/对 White 行 ≥3:1 对比度、以及 `from_theme(dark/Orange/Roxy)` / 自定义 palette 传播测试。

## 2026-12-24：CodeEditorState 多光标 / 软换行 / 正则搜索（基于 v0.11.0）

- **多光标**：新增公开 `EditorCursor { cursor: usize, anchor: Option<usize> }`
  与 `cursors() -> Vec<EditorCursor>`（含主光标按文档顺序）、`extra_cursors() -> &[EditorCursor]`、
  `cursor_count()`、`set_cursors(&[EditorCursor])`（首项为主光标）、`add_cursor(index)`、
  `add_cursor_selection(anchor, cursor)`、`toggle_cursor(index)`、`clear_extra_cursors()`、
  `selected_texts() -> Vec<String>`。快捷键：代码区 `Alt+Click` 添加/移除额外光标；
  `Ctrl+D` 选择当前词/选区（无选区时先选光标下词）并添加下一个相同匹配；`Ctrl+Alt+↑/↓`
  在上/下一行同显示列添加光标（可连续叠加）；`Esc` 清除额外光标。所有光标同步插入/
  粘贴/退格/Delete/Enter/词删除/替换选区，一次编辑作为一个 undo 组；`undo`/`redo` 恢复
  文本与全部光标/选区。`copy_selection()` 多选区用 `\n` 连接，`cut_selection()` 一次删除
  全部选区；`render` 绘制全部选区与额外光标（`cursor_screen_rect_at(rect, index)` 查询
  任意字符索引光标屏幕矩形），搜索选择/reveal 清空额外光标并保持主光标可见。
- **软换行**：`CodeEditorOptions::soft_wrap: bool`（默认 `false`，不影响现有行为）。
  开启后按 `layout(area).code_area.w` 将逻辑行折成多个视觉行（宽字符/组合簇完整不拆，
  tab 按视觉行列展开）；长行不横向滚动（`scroll_col` 恒为 0，横向滚轮忽略）。上/下/
  PageUp/PageDown、Home/End、鼠标点击/拖拽选区、滚轮/`EditorMetrics::scroll_row`、
  `reveal`、搜索高亮、断点/debug/issue 行背景都映射正确；行号/断点/折叠标记只在逻辑行
  首个视觉行绘制，背景覆盖该逻辑行全部视觉行。`set_options` 切换 `soft_wrap` 时保留顶部
  可见逻辑行并重置横向滚动。
- **正则搜索**：`SearchOptions` 新增 `regex: bool`（默认 `false`，保持原有字面量
  搜索行为）。内置零依赖 Thompson NFA 引擎（线性时间，无灾难性回溯）：支持字面量、`.`（不匹配
  换行）、`[]` 字符类/`[^]`/范围/`\d\w\s` 及大写取反、`(...)` 捕获组/`(?:...)`、
  `|`、行感知 `^`/`$`、`* + ?`（含惰性 `*?`/`+?`/`??`）和转义；非法 regex 不 panic，
  `search_error() -> Option<&str>` 暴露错误，搜索栏追加一行错误提示，同时保留之前的有效
  `search_matches()`/当前匹配，修复前 `replace_current`/`replace_all` 返回 `false`/`0`。
  正则替换支持捕获组展开 `$1`、`${1}`、`$0`/`$&`（整段匹配）与 `$$`（字面 `$`）；搜索栏
  提供可点击 `.*` 按钮（及 `Alt+R`）切换 regex。
- roxy-can 接入示例：
  ```rust
  let mut opts = editor.options();
  opts.soft_wrap = true;
  editor.set_options(opts);
  editor.set_search_options(SearchOptions { regex: true, ..editor.search_options() });
  editor.set_search_query(r"(\w+)=(\d+)");
  editor.set_search_replacement("$1: $2");
  let handled = editor.handle_key(key, ticks, &lang);
  let cursors = editor.cursors(); // 绘制额外光标/选区
  let err = editor.search_error();
  ```

## 2026-12-24：TextInputState Block 光标保留字形（基于 v0.11.0）

- 修复 `CursorShape::Block`（默认输入框光标形状）在 `TextInputState::render`
  中固定打印空格覆盖原字、导致光标闪烁时字被闪没的问题。Block 光标现在读取光标格
  已渲染内容并用 `options.cursor_style` 按 overlay 语义重绘该字形（显式 `fg`/`bg`
  覆盖；`Color::Reset` 继承下层文本/选区/背景颜色；默认 `reversed()` 保持可读）。
- 覆盖场景：ASCII 与选区下字形保留；密码掩码只保留掩码字符（如 `*`），不暴露原文；
  CJK 宽字符在起始列时完整保留宽字形，首格与 `'\0'` 延续格都应用 `cursor_style`；
  多字形 Unicode 簇（如 emoji ZWJ）按簇宽整体重绘；placeholder 不被抹掉；行尾、
  空输入等原本空白格才绘制空格块；闪烁关闭时恢复原字形与样式。`Bar`/`Underline`
  行为保持不变。
- 单测覆盖 ASCII、默认 reversed 颜色继承、中文宽字符首格+延续格、emoji ZWJ 簇、
  选区下光标、窄/宽字符 mask、行尾空白块、空输入、宽/窄 placeholder 以及 blink off
  恢复。

## 2026-12-24：TextInputState 鼠标选择支持（基于 v0.11.0）

- `TextInputState::render` 记录最近渲染的非空矩形，`last_rect() -> Option<Rect>`
  查询（未渲染或最近一次渲染为空矩形时返回 `None`）。
- 新增坐标映射：`index_at_point(rect, x, y)`（含小数坐标）、`index_at(rect, x, y)`
  （整数格）、`index_at_mouse(rect, &event)`（使用 `MouseEvent::fx()/fy()`）。
  按当前单行/多行、`soft_wrap`、`scroll_row`/`scroll_col`、宽字符宽度与
  Unicode cluster 边界映射到最近光标索引；点击字符/宽字形左半取前边界、右半取
  后边界，不会切开宽字符、组合字符/emoji 簇。`rect` 外安全夹取：左外到行首、
  右外到行尾、上外到首行、下外到末行，不 panic。
- 新增鼠标事件 API：`handle_mouse(rect, event, ticks) -> bool` 可由宿主直接转发
  `Event::Mouse`；另有便捷版 `handle_mouse_rendered(event, ticks)` 使用
  `last_rect()`（未渲染时返回 `false`）。`is_mouse_dragging()` 查询拖选状态。
  - 左键 `Down`：定位光标、清除旧选择、记录拖选 anchor、进入拖选状态、
    `touch(ticks)` 重置闪烁并 `ensure_cursor_visible()`；`clicks >= 2` 双击选择
    光标下 ASCII word（字母/数字/下划线，连续空白段同样整段选择；CJK/其他按完整
    Unicode cluster 选择），`clicks >= 3` 三击全选。
  - `Drag(Left)` 与拖选期间的 `Move`：anchor 固定在按下位置，cursor 跟随鼠标更新
    选区并 `ensure_cursor_visible()`；支持正向/反向/跨行拖选，越界按上述规则夹取。
  - `Up(Left)`：结束拖选状态并保留选区，返回 `true`；后续无按键的 `Move` 不改变
    光标/选区。右键/中键/滚轮忽略并返回 `false`。
  - 选区沿用现有 `selection()` / `selected_text()` / `selection_style` 渲染，
    与 `copy_selection` / `cut_selection` / `paste` / `select_all` 直接配合
    （拖选后 `copy_selection()` / `cut_selection()` 返回拖选文本）。
- `TextFieldState::handle_mouse(area, event, ticks)` 与
  `NumericFieldState::handle_mouse(area, event, ticks)` 按字段布局将输入矩形内
  （或进行中的拖选）鼠标事件委托给内部 `TextInputState`；禁用字段忽略事件。
- 示例 `examples/input.rs` 与 `examples/widgets.rs` 已接入输入框鼠标转发：
  I-beam 指针、点击定位、拖动选择、双击选词（宿主可直接照搬）：
  ```rust
  let rect = layout.input; // 与 render 使用的输入框矩形一致
  let _ = input.handle_mouse(rect, m, ctx.ticks);
  // 或 render 后无需重复传 rect：
  let _ = input.handle_mouse_rendered(m, ctx.ticks);
  if let Some(rect) = input.last_rect() {
      let idx = input.index_at_mouse(rect, &m);
  }
  ```
- 单元测试覆盖：`render` 记录/清空 `last_rect`、空文本与普通文本点击、字符左右半
  边界、CJK 宽字符与组合簇、正向/反向/跨行拖选、四向越界夹取、双击选词/标点/
  簇与三击全选、水平 `scroll_col` 与垂直 `scroll_row` 滚动映射、`soft_wrap`
  视觉行映射、`Up` 清理与释放后 `Move` 忽略、右键忽略及 `handle_mouse_rendered`。

## 2026-12-24：复选框矢量框改为直角方框

- 共享 `ChoiceGlyph::Checkbox` 的矢量轮廓从 `stroke_rounded_rect` 改为
  `stroke_rect` 直角方框（0.15/0.15/0.70/0.70 保持不变），对勾折线不变，
  2×1 格槽位、居中、尺寸及 `CheckboxState` / `MultiSelectState` 弹窗勾选行
  共用路径保持一致。`RadioGroupState` 圆形圆环/圆点保持矢量圆形；所有视图/离屏
  统一走矢量渲染，不存在字符回退；已移除 `Buffer::set_vector_glyphs` /
  `Buffer::vector_glyphs` / `View::vector_glyphs`，以及 examples 中的 `--dump`
  模式与 `run_dump` 代码。

## 2026-12-24：SplitState overlay divider 右上角把手（基于 v0.10.13）

- `SplitState::overlay_divider(true)` 零厚度分隔线保持显示用途，本身不拦截鼠标，
  不再使用分隔线两侧 tolerance 命中区域；`overlay_divider_hit_tolerance(f32)` /
  `overlay_hit_tolerance()` 已移除，普通 1 格分隔条的字符绘制与命中行为不变。
- 新增 opt-in `SplitState::resize_grip(true)`（`has_resize_grip()` 查询，默认关闭）：
  固定占用右上角 1×1 格作为唯一拖拽把手：水平 split（竖分隔条）为第一面板右上角
  `(layout.first.right() - 1, layout.first.y)`（竖分隔线顶端左侧一格）；垂直 split
  （横分隔条）为第二面板右上角 `(layout.second.right() - 1, layout.second.y)`
  （横分隔线右端）。不提供左上/右上可选配置；面板为空或 collapsed 时
  `grip_rect` 安全返回 `None`。
- 把手外观简化为单个普通字符 `█`（U+2588 FULL BLOCK，不再使用 `↔`/`↕`、
  矢量底板/边框/多层图形，也不使用 `▣`）：固定 1×1 格内仅写一个 `█`，原生窗口与离屏
  渲染同一个字符，不创建任何 vector 层。使用显式固定不透明底色 `#0F172A` 与固定高对比前景色，不依赖页眉底色
  与 `SplitStyle`：normal `#CBD5E1`、hovered 青色 `#56CCF2`（加粗）、dragging
  琥珀色 `#FFD166`（加粗）；边界规则线仍使用 `SplitStyle` 有效前景色。
- 光标形状：新增 `PointerShape::ResizeAll`（Windows 映射 `IDC_SIZEALL`）与通用
  `ResizeAxes::{Horizontal, Vertical, Both}` + `pointer_shape(axes, ctrl, shift)`
  （或 `PointerShape::for_resize_axes`）：`Horizontal` 始终
  `ResizeHorizontal`、`Vertical` 始终 `ResizeVertical`（忽略 Ctrl/Shift）；
  `Both` 无修饰 `ResizeAll`、Ctrl -> `ResizeVertical`（锁横向）、Shift ->
  `ResizeHorizontal`（锁纵向）、Ctrl+Shift -> `ResizeAll`（约束抵消）。新增
  `SplitState::grip_pointer_shape(ctrl, shift)`：悬停或拖动把手时水平 split
  返回 `ResizeHorizontal`、垂直 split 返回 `ResizeVertical`（单轴不受 Ctrl/Shift
  影响），未悬停/未拖动或右键菜单打开时返回 `Arrow`。roxy-can 在 Move/Drag
  中可直接调用：
  ```rust
  ctx.set_cursor(split.grip_pointer_shape(m.ctrl, m.shift));
  ```
  其他四向/2D 把手可用 `canvat::pointer_shape(ResizeAxes::Both, ctrl, shift)`。
- 把手整格命中（含任意小数坐标）；悬停、开始拖动、双击重置均由把手触发，拖动后
  持续捕获直到松开。`grip_rect(&layout) -> Option<Rect>` 与
  `hit_grip(&layout, event)` 可查询几何/命中；`hit_divider` / `hit_divider_mouse`
  在 overlay 模式下与把手一致（把手关闭时为 `false`）。
- `handle_mouse_low_priority(area, event, content_claimed)` 在把手内忽略
  `content_claimed`（显式把手优先于页眉等控件），把手外仍保持可点击内容优先，
  已开始拖动时无论是否认领都继续捕获。
- 可选右键菜单（默认禁用，roxy-can 暂时可不启用）：`.grip_menu(Vec<MenuItem>)` /
  `set_grip_menu(items)` 复用 `MenuState` / `MenuItem` 语义（支持级联子菜单）；`Down(Right)` 命中把手
  时打开菜单而不开始拖动，选中项通过 `SplitEvent::GripMenuAction(MenuPath)` 或
  `handle_grip_menu_key(key) -> Option<MenuPath>` 交给宿主处理（单级可用 `path.root_index()`）；菜单打开时
  `handle_mouse` / `handle_mouse_low_priority` 经 `MenuState` 路由，`Esc`/点击外部
  关闭，左键拖动与双击重置在菜单关闭时不受影响。`render_grip_menu(view,
  &PopupStyle)` 绘制弹窗，`layout_grip_menu(area)` / `grip_menu_rect()` /
  `is_grip_menu_open()` / `open_grip_menu(area)` / `close_grip_menu()` 管理几何与
  状态，`.grip_menu_max_width` / `.grip_menu_max_rows` / `.grip_menu_placement` /
  `.grip_menu_gap` 调整弹窗布局。roxy-can 只需保留水平分栏第一面板或垂直分栏
  第二面板页眉右上角的 1×1 空位，并把鼠标事件转发给 `SplitState` 即可。

## 2026-12-22：TableState 跨列整行文本矩形 `row_span_rect`（基于 v0.10.10）

展开的信号子行可调用：

```rust
if let Some(rect) = table.row_span_rect(&layout, row) {
    view.print_clipped(
        rect.x,
        rect.y,
        rect.w,
        &format!("  ↳ {}  {}  raw {}  label ...", signal, value, raw),
        style,
    );
}
```

- 返回该可数据行横跨当前可见数据列的整行 `Rect`（从 `layout.body.x`
  到 `layout.body.right()`，即 `body.w` 全宽）：覆盖可见固定列与横向滚动
  裁剪后的可滚列，遵循 `set_row_height`/纵向滚动/body 底部裁剪。
- 不包含纵向滚动条车道 `layout.vbar` 与横向滚动条 `layout.hbar`；
  不可见/越界行返回 `None`。
- 与现有 `TableState::row_rect` 几何一致；无需通用合并单元格网格或修改
  `TableColumn`/命中测试，应用自绘文本即可。

## 2026-12-22：窗口清屏/留白背景色（基于 v0.10.8）

全屏/最大化时角色网格像素尺寸可能小于客户区，网格之外的剩余像素条现在用
可配置背景色清屏，而不是固定 `DEFAULT_BG` 黑色。

- 初始值：`WindowConfig::new(...).background(Color::hex(0x0A0F18))`
  （字段 `WindowConfig::background: Color`，默认 `Color::Reset` →
  框架默认背景，保持旧行为）；`RenderOptions::from_window_config` 同步复制。
- 运行时更新（light/dark 主题切换）：
  `ctx.set_background_color(theme.palette.background)`；`Color::Reset`
  恢复框架默认背景。颜色变化会使帧历史失效并触发一次全量
  `rt.Clear` 重绘，因此全屏/最大化/窗口尺寸变化后的网格外露区域都会用新
  颜色覆盖，不会残留旧色或黑条。
- 单元格 `Style::bg == Color::Reset` 也会解析为该窗口背景色；显式格背景
  不受影响。窗口客户区像素尺寸变化（全屏/最大化/SetWindowPos）也会强制
  全量重绘（target generation 失效）。
- 终端后端忽略该窗口背景色（仍按字符网格输出）。

## 2026-12-22：表格竖线默认仅表头（基于 v0.10.7）

`TableStyle` 新增 `vertical_body_lines: bool`（默认 `false`）：

```rust
pub struct TableStyle {
    // ...existing fields...
    pub vertical_lines: bool,      // 默认 true：总开关 / 表头竖线
    pub vertical_body_lines: bool, // 默认 false：是否也绘制数据区竖线
    pub vertical_line: Line,       // 默认 Line::thin(Color::Reset) / Theme border_soft
}
```

- 默认仅表头绘制竖线：表头列边界与左右边缘（`render_header` /
  `render_vertical_lines`）；数据区默认不绘制任何列内/外竖线，`render_rows`
  默认不产生 rules。
- 显式设置 `vertical_body_lines = true` 且 `vertical_lines = true` 时，
  `render_rows` 才绘制数据区列边界与左右边缘竖线；`vertical_lines = false`
  为总开关，关闭所有表头/数据区竖线。
- 横线/竖线仍使用边界规则层（`View::vline`），不占字符格、不改变列宽与
  文本位置，正确处理固定列、连续横向滚动裁剪、滚动条车道与 region 裁剪。
- `Theme::dark()/orange()/roxy()` 默认 `vertical_lines: true`、
  `vertical_body_lines: false`、`vertical_line: Line::thin(border_soft)`。

## 2026-12-22：Table 列宽拖拽光标与恢复（基于 v0.10.6）

- 已有公共光标 API：`canvat::PointerShape`
  （`Arrow / IBeam / Hand / Crosshair / Wait / ResizeHorizontal /
  ResizeVertical / Hidden`）与 `Context::set_cursor(PointerShape)`；Windows
  原生后端已把 `ResizeHorizontal` 映射为 `IDC_SIZEWE`。新增
  `Context::reset_cursor()` 恢复默认箭头。
- 新增 `TableState::pointer_shape_at(&layout, x, y) -> PointerShape`：
  当 `(x, y)` 命中可拖拽表头列边界（`TableHit::HeaderResize`）或正处于列宽
  拖拽（含鼠标捕获时指针移出表格）返回 `PointerShape::ResizeHorizontal`，
  其余返回 `PointerShape::Arrow`。`TableState::apply_pointer_shape(ctx,
  &layout, x, y)` 可直接写入 `ctx` 光标请求，便于与其他控件光标优先级组合
  时先判断 `pointer_shape_at`。
- 新增 `TableState::cancel_drag()`；`TableState::handle_key(Key::Esc)` 也会
  取消活动拖拽。`MouseKind::Up(Left)` 结束时拖拽自动清除；随后用
  `pointer_shape_at` 即可在离开命中区时回到 `Arrow`。窗口失焦时原生后端
  自动把光标请求重置为 `Arrow`（`WM_ACTIVATE` inactive / `Event::Blur`）。
- 弹窗/表格关闭或失焦时应用可调用 `table.cancel_drag(); ctx.reset_cursor();`
  确保不残留 resize 光标；`examples/p1.rs` 与 `examples/roxy_like.rs` 已更新。

## 2026-12-22：表格竖向边界线（基于 v0.10.5）

`TableStyle` 新增（`TableStyle::default()` 默认开启）：

```rust
pub struct TableStyle {
    // ...existing fields...
    pub vertical_lines: bool, // 默认 true
    pub vertical_line: Line,  // 默认 Line::thin(Color::Reset)
}
```

- `TableState::render_vertical_lines(view, &layout, &style)` 使用边界规则层
  `View::vline` 在单元格边界绘制竖线，绝不打印 `│` 字符、不占列宽、不移动
  文本；`render_rows` 与 `render_header` 会自动调用，现有调用点无需修改。
- 绘制范围：表格左/右边缘 + 每个可见列边界（含固定列与横向滚动裁剪后的
  可见边界），纵向覆盖表头与可见数据 body 行，不到纵向滚动条车道。
- 颜色/粗细：`vertical_line: Line` 可配颜色与 1/2/3px 粗细；`Theme::dark()`
  /`Theme::orange()` 默认使用 `ThemePalette::border_soft` 的细线。
- 关闭：设置 `TableStyle::vertical_lines = false` 即不绘制任何竖线。

## 2026-12-22：原生选择文件夹对话框 `SelectFolderDialog`（基于 v0.10.4）

`roxy-can` Replay setup 的 “Add folder” 可用 `canvat::SelectFolderDialog`
替代手动输入路径（`window` feature + Windows，与 `OpenFileDialog` /
`SaveFileDialog` 采用相同的编译条件，非 Windows / feature 关闭时模块不导出）：

```rust
use canvat::SelectFolderDialog;

let dialog = SelectFolderDialog::new()
    .title("添加 Replay 文件夹")
    .initial_dir(&current_dir)
    .must_exist(true); // 默认 true
match dialog.show(ctx.raw_window_handle())? {
    Some(folder) => {
        // 选择真实文件系统文件夹（IFileOpenDialog + FOS_PICKFOLDERS
        // | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST）
    }
    None => {
        // 用户取消
    }
}
```

- 公开字段：`title: String`、`initial_dir: Option<PathBuf>`、`must_exist: bool`。
- Builder：`new()` / `Default`、`title(impl Into<String>)`、
  `initial_dir(impl Into<PathBuf>)`、`must_exist(bool)`；
  `show(owner: Option<usize>) -> crate::Result<Option<PathBuf>>`，取消返回
  `Ok(None)`。`owner` 传 `ctx.raw_window_handle()` 以保留模态父窗口关系。

## 2026-12-22：统一列表滚轮步长与 ListState 鼠标控件（基于 v0.10.3）

- 公开常量 `canvat::WHEEL_STEP = 3`（同 `ScrollState::WHEEL_STEP` /
  `ListState::WHEEL_STEP`）：列表 / 表格 / 命令面板统一每格 3 行或 3 列。
- `ScrollState` 新增 `hit(rect, x, y) -> Option<usize>`、
  `handle_wheel(MouseEvent) -> bool`、`handle_mouse(area, MouseEvent) -> bool`
  （仅指针位于 `area` 内时处理 `ScrollUp`/`ScrollDown`，每次 3 行），无选中态
  的弹窗列表可直接调用，不再手写 `match ScrollUp/ScrollDown` 与
  `scroll_by(±3)`。
- `ListState` 新增 `ListEvent::{Scrolled, Selected(usize), Activated(usize)}`、
  `handle_mouse(rect, MouseEvent) -> Option<ListEvent>`（滚轮 3 行并保持
  `selected` 可见、左键单击选中、`clicks >= 2` 双击激活）、
  `handle_wheel(MouseEvent) -> bool`、`scroll_to(offset)` / `scroll_by(delta)`
  （夹取偏移并把 `selected` 调整到可见范围）。
- `TableState` 垂直滚轮 3 行、`Shift+滚轮` / 横向滚轮 3 列；
  `CommandPaletteState` 列表滚轮 3 行并保持选中项可见；
  `ScrollAreaState::handle_mouse` 默认滚轮步长改为 3（`handle_wheel(event,
  step)` 仍可显式指定步长）；`MenuState` 保持菜单每格 1 项。

## 2026-12-22：CommandPaletteState 滚轮与 input_mut 重过滤（基于 v0.10.2）

- `CommandPaletteState::handle_mouse(rect, event)` 在列表 `rect` 内支持
  `MouseKind::ScrollUp` / `ScrollDown`：每次滚动一行并保持选中项可见（选区
  仍在视口内时保持不变，被滚出视口时移动到新视口内最近的可用行）；仅在
  滚动偏移或选中项真实变化时返回 `PaletteOutcome::Changed`，越界/列表外/
  空列表返回 `Ignored`。普通 `Move` / `Down(Left)` 行为不变。
- 新增公开 `CommandPaletteState::refilter()`：根据当前 `input` 文本重新过滤，
  不替换文本、不重置光标/选区/组合输入；适合先通过 `input_mut()` 编辑
  （例如逐字输入、粘贴或程序设置文本）后再同步结果。`set_query()` 保持原
  行为（替换文本、光标移到末尾、重新过滤并把选中项保持在视口内）。

```rust
palette.input_mut().insert("abc"); // 或 set_text / handle_key 直接编辑
palette.refilter();                // 保留光标位置，刷新 filtered/selected/scroll
```

## 2026-12-22：菜单整行高亮与分组标题（基于 v0.10.1）

roxy-can 原生菜单截图反馈的两点已在框架菜单原语中修复：

1. **选中项整行背景连续**：`MenuState::render`（以及
   `CommandPaletteState::render`）现在先把选中/高亮项整行内部全宽填充为
   `PopupStyle::selected` 样式，再绘制 label 与右对齐 hint。鼠标 hover、
   键盘高亮与 danger 项选中都走同一整行高亮路径，label 与 hint 之间的空白
   不再断开；默认 `reversed()` 样式同样整行连续。`selected_cell_style`
   等表格/既有样式语义未改动。
2. **分组表达**：新增通用分组标题项
   `MenuItem::section("最近 / Recent")`（别名 `MenuItem::heading`），不可选、
   键盘/typeahead/鼠标 hover/点击/Enter/Space 均跳过，不参与
   `MenuState::selectable_count()`，使用独立 `PopupStyle::section` 样式
   （`Theme` 默认 accent + bold）。`MenuItem::separator()` 使用独立
   `PopupStyle::separator` 样式（`Theme` 默认 border 色）绘制内宽整行 `─`
   规则，分组更明显；布局、最大行数、滚动与 hit testing 保持正确。

```rust
let menu = MenuState::new(vec![
    MenuItem::section("最近 / Recent"),
    MenuItem::action("roxy-demo").disabled(),
    MenuItem::separator(),
    MenuItem::section("工程 / Project"),
    MenuItem::action("保存 Save").hint("Ctrl+S"),
]);
```

`PopupStyle` 新增字段 `section: Style`、`separator: Style`；自定义
`PopupStyle` 字面量时需同步添加（`examples/roxy_like.rs` 已更新并演示分组
标题）。`MenuState::len()` 仍返回全部行（含分组/分隔/禁用），
`selectable_count()` 返回可选启用 action 数。

## 2026-12-22：主题调色板 `ThemePalette`（基于 v0.10.0）

`roxy-can` 原生界面不再需要维护自定义浅/深 hex `Palette`：直接使用
`Theme::orange()` / `Theme::dark()`，通过公开的 `theme.palette: ThemePalette`
取原始 token 自绘面板、按钮、状态栏、弹窗与图表；框架内置的
`control` / `table` / `dialog` / `tooltip` / `field` / `popup` /
`backdrop` / `markdown` 均由同一套调色板派生。

```rust
use canvat::{Style, Theme};

let theme = Theme::dark(); // 或 Theme::orange()
let p = theme.palette;

view.fill_bg(panel_rect, p.panel);
view.fill_bg(status_rect, p.status_bar);
view.fill_bg(button_rect, p.button);
view.print(x, y, "LABEL", p.button_style());
view.print(x, y + 1, "muted", Style::new().fg(p.muted).bg(p.panel));
let selected = p.selection_row_style();
let border = p.border;
let grid = p.chart_grid;
let series = p.series;         // [Color; 8]
let state_colors = p.state_series; // [Color; 8]
let state_bg = p.state_bg;
let state_label = p.state_label;
```

- 背景层级 token：`background`、`status_bar`、`panel`、`panel_alt`、
  `header`、`input`、`popup`、`table_row`、`table_alt`、`button`、
  `selection_row`。
- 边框：`border`、`border_soft`。
- 文本：`text`、`strong`、`muted`、`dim`。
- 语义色：`accent` / `accent_bg`、`warning` / `warning_bg`、
  `error` / `error_bg`、`success` / `success_bg`、`info` / `info_bg`。
- 数据/图表：`chart_grid`、`series: [Color; 8]`、
  `state_series: [Color; 8]`、`state_bg`、`state_neutral`、
  `state_label: Style`。
- 快捷 `Style`：`p.surface(bg)`、`background_style()`、`status_bar_style()`、
  `panel_style()`、`panel_alt_style()`、`header_style()`、`input_style()`、
  `popup_style()`、`table_row_style()`、`table_alt_style()`、
  `button_style()`、`selection_row_style()`。也可单独调用
  `ThemePalette::dark()` / `ThemePalette::orange()`。
- 浅色主题的按钮 normal 背景（`palette.button`）与面板/表格行有明确对比，
  不再白按钮融进白面板；危险按钮、错误字段、选中行等也统一使用语义 token。

## 2026-12-22：可复用像素矢量条原语（基于 v0.9.0）

`roxy-can` 不再需要用字符格手工填充进度条或用字符字形近似滚动条：
`canvat::BarStyle`（`src/bar.rs`）提供统一的方角像素矢量条原语，通过
`View::vector` 在原生窗口 / 离屏 Direct2D 后端以亚字符（fractional cell）
精度绘制；需要字符格渲染时可使用 `ProgressState::render` 或 `*_chars` 辅助。

```rust
use canvat::{BarOrientation, BarSegment, BarStyle, Fill, Color, Style};

// 公共样式：默认颜色与 ScrollbarStyle::default 一致；
// from_styles 与 ScrollbarStyle::from_styles 使用相同的 Reset/DIM 规则。
let bar = BarStyle::from_styles(
    Style::new().fg(Color::hex(0x2E3A50)),
    Style::new().fg(Color::hex(0x3DD68C)),
);
```

- **Trace / 自定义纵向虚拟滚动条**：`BarStyle::draw_thumb(view, rect,
  BarOrientation::Vertical, start, len)`，`start`/`len` 为车道内亚字符单位
  （通常宽度 1 列）。`start`/`len` 会自动夹取到内层车道，`len <= 0.0`
  只画轨道；可用 `.inset(0.25)` 在 1 列车道内绘制更细的滚动条，或用
  `.end_padding(0.5)` 在两端留白。轨迹和滑块颜色直接取 `Fill`，无渐变、
  无圆角。`ScrollState` / `ScrollAreaState` / `TableState` 的内置滚动条
  已委托同一原语（`ScrollbarStyle` 公开 API 保持兼容）；若需要自定义
  轨道/滑块配色，直接用 `BarStyle` 绘制自己的车道即可。
- **Values 进度条 / 状态条**：`draw_progress(view, rect, orientation,
  0.0..=1.0)`，或 `draw_progress_value(view, rect, orientation, value, max)`
  （`0..=max` 自动夹取，非有限值按 0 处理），也可用独立函数
  `progress_ratio(value, max)` 先换算。已有 `ProgressState` 可直接调用
  `ProgressState::render_vector(view, rect, orientation, &BarStyle)`；
  原来的 `ProgressState::render` / `ProgressOptions` 字符格渲染保留，
  用于需要字符格进度条或居中百分比文字时。
- **Replay / Simulation 总时长进度条与多段标记**：`BarStyle::draw_segments`
  在轨道上按顺序绘制任意多个 `BarSegment::new(start, len, fill)`（亚字符
  起点/长度，每段独立夹取到内层车道，不会超界），适合总时长进度、阶段
  配色、事件标记或播放头叠加。例如：

```rust
let timeline = BarStyle::new(
    Fill::new(Color::hex(0x182235)),
    Fill::new(Color::hex(0x5AD2FF)),
);
timeline.draw_segments(
    view,
    Rect::new(x, y, width, 1),
    BarOrientation::Horizontal,
    &[
        BarSegment::new(0.0, 12.5, Fill::new(Color::hex(0x3D7BFF))),
        BarSegment::new(14.0, 9.25, Fill::new(Color::hex(0x3DD68C))),
        BarSegment::new(25.0, 14.75, Fill::new(Color::hex(0xFFC857))),
    ],
);
```

- **注意**：矢量条仅由原生窗口/离屏 Direct2D 渲染；需要字符格渲染时可使用
  `ProgressState::render` 或 `*_chars` 滚动条辅助。示例见 `examples/vector_bar.rs`。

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
